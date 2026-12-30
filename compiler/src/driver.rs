//! Command line driver and build pipeline of the `reef` compiler.
//!
//! [`run`] parses the command line and dispatches to the subcommand. [`build`]
//! runs the pipeline for one source file: read, lex, parse, check, generate
//! an object file with Cranelift, and link it with the system linker driver
//! `cc`. Usage errors exit with status 2; failed builds exit with status 1.

use std::fs;
use std::io::Write;
use std::panic::AssertUnwindSafe;
#[cfg(not(unix))]
use std::path::{Path, PathBuf};

use crate::diag::Diagnostic;
use crate::edition::Edition;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use crate::{codegen, link};
use crate::{hir, lexer, parser, sema};

/// Short usage summary printed by `reef --help`.
const TOP_USAGE: &str = "usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]\n       reef --version\n       reef --help";

/// Usage summary for `reef build`.
const BUILD_USAGE: &str =
    "usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]";

/// Runs the command line with operating-system argument values.
///
/// This is the entry point `main` uses: an argument that is not valid UTF-8
/// is a usage error (exit status 2) instead of a panic. The usage that is
/// printed depends on the subcommand the non-UTF-8 argument belongs to: once
/// the first argument is `build`, the error uses the one-line build usage
/// (REQ-085), even when the invalid argument is the subcommand-adjacent
/// path or option value.
pub fn run_os(args: &[std::ffi::OsString]) -> i32 {
    let build_command = args.first().is_some_and(|first| first == "build");
    let usage = if build_command {
        BUILD_USAGE
    } else {
        TOP_USAGE
    };
    let mut utf8 = Vec::with_capacity(args.len());
    for arg in args {
        match arg.to_str() {
            Some(text) => utf8.push(text.to_string()),
            None => return usage_error("argument is not valid UTF-8", usage),
        }
    }
    run(&utf8)
}

/// Parses the command line and runs the requested action.
///
/// `args` are the arguments after the program name. The return value is the
/// process exit status: 0 for success or help, 2 for a usage error, and 1 for
/// a failed build.
pub fn run(args: &[String]) -> i32 {
    let Some(first) = args.first() else {
        return usage_error("missing subcommand", TOP_USAGE);
    };
    match first.as_str() {
        "--help" | "--version" => {
            if args.len() > 1 {
                return usage_error(
                    &format!(
                        "unexpected argument `{}`",
                        crate::diag::escape_text(&args[1])
                    ),
                    TOP_USAGE,
                );
            }
            let text = if first == "--help" {
                format!("{TOP_USAGE}\n")
            } else {
                format!("reef {}\n", env!("CARGO_PKG_VERSION"))
            };
            match write_stdout(&text) {
                Ok(()) => 0,
                Err(error) => driver_error(&format!("cannot write to standard output: {error}")),
            }
        }
        "build" => build(&args[1..]),
        other if other.starts_with('-') => usage_error(
            &format!("unknown option `{}`", crate::diag::escape_text(other)),
            TOP_USAGE,
        ),
        other => usage_error(
            &format!("unknown subcommand `{}`", crate::diag::escape_text(other)),
            TOP_USAGE,
        ),
    }
}

/// Runs `reef build` with the arguments that follow the subcommand name.
///
/// A usage error is reported before any stage runs and exits with status 2.
/// Otherwise the pipeline reads `input`, compiles it, and links the result
/// at `output` (default `a.out`).
pub fn build(args: &[String]) -> i32 {
    let mut input: Option<&str> = None;
    let mut output: Option<&str> = None;
    let mut error_format: Option<&str> = None;
    let mut edition: Option<Edition> = None;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        if argument == "--help" {
            if args.len() > index + 1 {
                return usage_error(
                    &format!(
                        "unexpected argument `{}`",
                        crate::diag::escape_text(&args[index + 1])
                    ),
                    BUILD_USAGE,
                );
            }
            return build_help();
        }
        if argument == "--" {
            let rest = &args[index + 1..];
            if rest.len() == 1 && !rest[0].starts_with('-') && input.is_none() {
                input = Some(rest[0].as_str());
                index = args.len();
                continue;
            }
            return usage_error(
                "`--` must be followed by exactly one input path",
                BUILD_USAGE,
            );
        }
        match build_option(args, index, &mut output, &mut error_format, &mut edition) {
            Ok(0) => {}
            Ok(advance) => {
                index += advance;
                continue;
            }
            Err(code) => return code,
        }
        if argument.starts_with('-') {
            return usage_error(
                &format!("unknown option `{}`", crate::diag::escape_text(argument)),
                BUILD_USAGE,
            );
        }
        if input.is_some() {
            return usage_error("more than one input path", BUILD_USAGE);
        }
        input = Some(argument);
        index += 1;
    }
    let Some(input) = input else {
        return usage_error("missing input path", BUILD_USAGE);
    };
    let output = output.unwrap_or("a.out");
    let json = error_format == Some("json");
    compile(input, output, json, edition.unwrap_or(Edition::M1))
}

/// The `--help` text for `reef build`, written to standard output; a failed
/// write is reported as a driver error.
fn build_help() -> i32 {
    match write_stdout(&format!("{BUILD_USAGE}\n")) {
        Ok(()) => 0,
        Err(error) => driver_error(&format!("cannot write to standard output: {error}")),
    }
}

/// Parses the option forms at `args[index]`: `-o VALUE`, `-oVALUE`,
/// `--error-format=TEXT|json`, `--edition=m1|m2` and the bare
/// `--error-format`. Returns how many arguments the option consumed, `0`
/// when the argument is not an option form handled here (including a
/// positional argument or an unknown `-` argument, which `build()`
/// reports), or the usage-error exit status.
fn build_option<'a>(
    args: &'a [String],
    index: usize,
    output: &mut Option<&'a str>,
    error_format: &mut Option<&'a str>,
    edition: &mut Option<Edition>,
) -> Result<usize, i32> {
    let argument = args[index].as_str();
    if argument == "-o" {
        if output.is_some() {
            return Err(usage_error("option `-o` given more than once", BUILD_USAGE));
        }
        let Some(value) = args.get(index + 1) else {
            return Err(usage_error("missing value for `-o`", BUILD_USAGE));
        };
        if value.starts_with('-') {
            return Err(usage_error("missing value for `-o`", BUILD_USAGE));
        }
        *output = Some(value.as_str());
        return Ok(2);
    }
    if let Some(value) = argument.strip_prefix("-o") {
        if output.is_some() {
            return Err(usage_error("option `-o` given more than once", BUILD_USAGE));
        }
        if value.is_empty() || value.starts_with('-') {
            return Err(usage_error("missing value for `-o`", BUILD_USAGE));
        }
        *output = Some(value);
        return Ok(1);
    }
    if let Some(value) = argument.strip_prefix("--error-format=") {
        if error_format.is_some() {
            return Err(usage_error(
                "option `--error-format` given more than once",
                BUILD_USAGE,
            ));
        }
        if value != "text" && value != "json" {
            return Err(usage_error(
                &format!(
                    "unknown error format `{}` (expected `text` or `json`)",
                    crate::diag::escape_text(value)
                ),
                BUILD_USAGE,
            ));
        }
        *error_format = Some(value);
        return Ok(1);
    }
    if argument == "--error-format" {
        return Err(usage_error(
            "missing value for `--error-format` (use `--error-format=text|json`)",
            BUILD_USAGE,
        ));
    }
    if let Some(value) = argument.strip_prefix("--edition=") {
        if edition.is_some() {
            return Err(usage_error(
                "option `--edition` given more than once",
                BUILD_USAGE,
            ));
        }
        let Some(selected) = Edition::parse(value) else {
            return Err(usage_error(
                &format!(
                    "unknown edition `{}` (expected `m1` or `m2`)",
                    crate::diag::escape_text(value)
                ),
                BUILD_USAGE,
            ));
        };
        *edition = Some(selected);
        return Ok(1);
    }
    if argument == "--edition" {
        return Err(usage_error(
            "missing value for `--edition` (use `--edition=m1|m2`)",
            BUILD_USAGE,
        ));
    }
    Ok(0)
}

/// Writes `text` to standard output and flushes it.
///
/// A failed write is returned so the caller reports it as a driver error
/// instead of a panic (REQ-078, REQ-080).
///
/// The write does not go through Rust's buffered `Stdout`, whose write
/// treats an EBADF (a closed descriptor, a missing Windows console handle,
/// or a descriptor opened read-only) as success. A duplicate of the standard
/// output descriptor or handle is wrapped in a `File` so the operating
/// system's real error is reported: a missing or unwritable standard output
/// is a driver error, never a silent success.
fn write_stdout(text: &str) -> std::io::Result<()> {
    #[cfg(unix)]
    let owned = {
        use std::os::fd::AsFd;
        std::io::stdout().as_fd().try_clone_to_owned()?
    };
    #[cfg(windows)]
    let owned = {
        use std::os::windows::io::AsHandle;
        std::io::stdout().as_handle().try_clone_to_owned()?
    };
    #[cfg(not(any(unix, windows)))]
    let owned = {
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(text.as_bytes())?;
        return stdout.flush();
    };
    #[cfg(any(unix, windows))]
    {
        let mut file = std::fs::File::from(owned);
        file.write_all(text.as_bytes())?;
        file.flush()
    }
}

/// Writes `text` to standard error and ignores a failed write.
///
/// The original exit status is kept when the stream cannot take the bytes,
/// and no further report is sent to the same failed stream (REQ-070, REQ-077).
fn write_stderr(text: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = stderr.write_all(text.as_bytes());
    let _ = stderr.flush();
}

/// Reports a usage error and returns the usage exit status.
fn usage_error(message: &str, usage: &str) -> i32 {
    write_stderr(&format!("error: {message}\n{usage}\n"));
    2
}

/// Reports a driver error and returns the failed-build exit status.
fn driver_error(message: &str) -> i32 {
    write_stderr(&format!("error: {message}\n"));
    1
}

/// Returns whether `output` names the same file as `input`.
///
/// Both sides are resolved through the filesystem so that relative paths,
/// `./` prefixes and equivalent spellings compare equal. On Unix the
/// comparison uses the device and inode numbers, so a bind mount of the same
/// directory cannot bypass it. A missing output file is resolved through its
/// parent directory.
#[cfg(unix)]
fn same_file(input: &str, output: &str) -> bool {
    use std::os::unix::fs::MetadataExt;

    let input_metadata = match fs::metadata(input) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    let output_metadata = match fs::metadata(output) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    (input_metadata.dev(), input_metadata.ino()) == (output_metadata.dev(), output_metadata.ino())
}

#[cfg(not(unix))]
fn same_file(input: &str, output: &str) -> bool {
    let input_path = match fs::canonicalize(input) {
        Ok(path) => path,
        Err(_) => return false,
    };
    match fs::canonicalize(output) {
        Ok(path) => path == input_path,
        Err(_) => {
            let output_path = PathBuf::from(output);
            let Some(name) = output_path.file_name() else {
                return false;
            };
            let parent = match output_path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            fs::canonicalize(parent)
                .map(|dir| dir.join(name) == input_path)
                .unwrap_or(false)
        }
    }
}

/// Stack size of the thread that runs the build pipeline.
///
/// Parsing and type checking follow the expression tree recursively, so a
/// deeply nested program needs more stack than the default main-thread stack
/// provides. Rust's own compiler runs its work on a thread with a large stack
/// for the same reason. 64 MiB raises the practical nesting limit well beyond
/// anything a source file normally contains; a program deep enough to exhaust
/// it still ends the process, because a Rust stack overflow cannot be caught.
const PIPELINE_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The result of the build pipeline, as a value so that the thread running it
/// never writes to standard error.
///
/// Rust's standard error lock is reentrant within one thread, so writing from
/// the pipeline thread would deadlock a library caller that holds the lock
/// while calling [`build`]. The caller renders the outcome instead.
enum Outcome {
    /// The build finished with this process exit status.
    ///
    /// A host without the backend reports an error instead of a status, so
    /// this variant is unused there.
    #[cfg_attr(
        not(all(target_os = "linux", target_arch = "x86_64")),
        allow(dead_code)
    )]
    Status(i32),
    /// A source diagnostic, rendered by the caller.
    Diagnostic(Box<Diagnostic>),
    /// A driver error message, written by the caller.
    Error(String),
}

/// Runs the build pipeline for one source file.
///
/// The pipeline runs on its own thread so that a deeply nested expression tree
/// cannot overflow the stack of the caller. The outcome is reported on the
/// calling thread; a failure to start the thread is itself a driver error.
fn compile(input: &str, output: &str, json: bool, edition: Edition) -> i32 {
    if same_file(input, output) {
        return driver_error(&format!(
            "output path `{}` is the same file as the input `{}`",
            crate::diag::escape_text(output),
            crate::diag::escape_text(input)
        ));
    }
    let source_path = input.to_string();
    let output_path = output.to_string();
    let worker = std::thread::Builder::new()
        .name("reef-pipeline".to_string())
        .stack_size(PIPELINE_STACK_SIZE)
        .spawn(move || pipeline(&source_path, &output_path, edition));
    let outcome = match worker {
        Ok(handle) => match handle.join() {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = std::io::stderr().flush();
                return driver_error("internal error: the compiler failed unexpectedly");
            }
        },
        Err(error) => {
            return driver_error(&format!("cannot start the compiler thread: {error}"));
        }
    };
    match outcome {
        Outcome::Status(status) => status,
        Outcome::Diagnostic(diagnostic) => report(&diagnostic, input, json),
        Outcome::Error(message) => driver_error(&message),
    }
}

/// Runs the stages of the build pipeline in order and reports the outcome.
///
/// The `Edition` argument is the profile selected for the whole invocation:
/// the lexer, the parser and the checker read it directly, and later stages
/// keep the M1 rules until an M2 rule with its own recorded decision changes
/// them.
fn pipeline(input: &str, output: &str, edition: Edition) -> Outcome {
    guard_pipeline(|| {
        let source = match fs::read_to_string(input) {
            Ok(source) => source,
            Err(error) => {
                return Outcome::Error(format!(
                    "cannot read `{}`: {error}",
                    crate::diag::escape_text(input)
                ));
            }
        };
        let tokens = match lexer::lex_with_edition(&source, edition) {
            Ok(tokens) => tokens,
            Err(diagnostic) => return Outcome::Diagnostic(Box::new(diagnostic)),
        };
        let program = match parser::parse_with_edition(&tokens, edition) {
            Ok(program) => program,
            Err(diagnostic) => return Outcome::Diagnostic(Box::new(diagnostic)),
        };
        let checked = match sema::check_with_edition(&program, edition) {
            Ok(checked) => checked,
            Err(diagnostic) => return Outcome::Diagnostic(Box::new(diagnostic)),
        };
        if let Err(detail) = sema::verify_hir_program(&checked) {
            return Outcome::Error(format!("internal error: {detail}"));
        }
        emit(&checked, input, output)
    })
}

/// Runs `body` and turns a panic into the single internal-error outcome.
///
/// REQ-078: an unexpected internal failure is reported as one driver error
/// that mentions an internal error, never as panic output or a backtrace.
fn guard_pipeline(body: impl FnOnce() -> Outcome) -> Outcome {
    match std::panic::catch_unwind(AssertUnwindSafe(body)) {
        Ok(outcome) => outcome,
        Err(_) => Outcome::Error("internal error: the compiler failed unexpectedly".to_string()),
    }
}

/// Lowers a checked program to an object file and links it at `output`.
///
/// The backend and the system linker driver target Linux x86-64 only; on
/// any other host the build fails with a driver error instead.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn emit(checked: &hir::Program, input: &str, output: &str) -> Outcome {
    let object = match codegen::generate(checked, input) {
        Ok(object) => object,
        Err(message) => return Outcome::Error(format!("code generation failed: {message}")),
    };
    if let Err(message) = link::link(&object, output) {
        return Outcome::Error(message);
    }
    Outcome::Status(0)
}

/// Reports that this host has no supported backend.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn emit(_checked: &hir::Program, _input: &str, _output: &str) -> Outcome {
    Outcome::Error("unsupported host: Reef targets Linux x86-64 only".to_string())
}

/// Writes one diagnostic to standard error and returns the failed-build status.
fn report(diagnostic: &Diagnostic, file: &str, json: bool) -> i32 {
    let rendered = if json {
        diagnostic.render_json(file)
    } else {
        diagnostic.render_text(file)
    };
    write_stderr(&rendered);
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::codes;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    // The pipeline reports its outcome as a value instead of writing it while
    // it runs, so the thread that holds the standard-error lock cannot deadlock
    // against the pipeline thread.
    #[test]
    fn the_pipeline_reports_a_diagnostic_instead_of_writing_it() {
        let directory = temporary_directory("reef-pipeline");
        let input = directory.join("bad.rf");
        std::fs::write(&input, "fn main() { let x: Int = true; }\n").expect("write source");
        let input = input.to_string_lossy().into_owned();
        let outcome = pipeline(&input, "out", Edition::M1);
        let _ = std::fs::remove_dir_all(&directory);
        match outcome {
            Outcome::Diagnostic(diagnostic) => {
                assert_eq!(diagnostic.code, codes::E1101, "a type mismatch is E1101");
            }
            Outcome::Status(status) => panic!("the pipeline reported status {status}"),
            Outcome::Error(message) => panic!("the pipeline reported the error {message}"),
        }
    }

    /// A uniquely named temporary directory for one test.
    fn temporary_directory(tag: &str) -> std::path::PathBuf {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!("{tag}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create temporary directory");
        directory
    }

    // REQ-078: an unexpected internal failure becomes one internal-error
    // outcome, so the caller reports a driver error, not panic output.
    #[test]
    fn guard_pipeline_turns_a_panic_into_the_internal_error_outcome() {
        let outcome = guard_pipeline(|| -> Outcome { panic!("simulated internal failure") });
        match outcome {
            Outcome::Error(message) => assert_eq!(
                message, "internal error: the compiler failed unexpectedly",
                "the internal error wording is part of REQ-078"
            ),
            Outcome::Status(status) => panic!("a panic reported status {status}"),
            Outcome::Diagnostic(diagnostic) => {
                panic!("a panic reported diagnostic {}", diagnostic.code)
            }
        }
    }

    #[test]
    fn run_does_not_replace_the_process_panic_hook() {
        let called = Arc::new(AtomicBool::new(false));
        let flag = called.clone();
        std::panic::set_hook(Box::new(move |_| {
            flag.store(true, Ordering::SeqCst);
        }));
        let _ = run(&["--version".to_string()]);
        let _ = std::panic::catch_unwind(|| panic!("hook probe"));
        assert!(
            called.load(Ordering::SeqCst),
            "driver::run replaced the process panic hook"
        );
        let _ = std::panic::take_hook();
    }
}
