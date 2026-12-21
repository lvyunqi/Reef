//! Command line driver and build pipeline of the `reef` compiler.
//!
//! [`run`] parses the command line and dispatches to the subcommand. [`build`]
//! runs the pipeline for one source file: read, lex, parse, check, generate
//! an object file with Cranelift, and link it with the system linker driver
//! `cc`. Usage errors exit with status 2; failed builds exit with status 1.

use std::fs;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};

use crate::diag::Diagnostic;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use crate::{codegen, link};
use crate::{hir, lexer, parser, sema};

/// Short usage summary printed by `reef --help`.
const TOP_USAGE: &str = "usage: reef build <file.rf> [-o <output>] [--error-format=text|json]\n       reef --version\n       reef --help";

/// Usage summary for `reef build`.
const BUILD_USAGE: &str = "usage: reef build <file.rf> [-o <output>] [--error-format=text|json]";

/// Runs the command line with operating-system argument values.
///
/// This is the entry point `main` uses: an argument that is not valid UTF-8
/// is a usage error (exit status 2) instead of a panic.
pub fn run_os(args: &[std::ffi::OsString]) -> i32 {
    let mut utf8 = Vec::with_capacity(args.len());
    for arg in args {
        match arg.to_str() {
            Some(text) => utf8.push(text.to_string()),
            None => return usage_error("argument is not valid UTF-8", TOP_USAGE),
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
                return usage_error(&format!("unexpected argument `{}`", args[1]), TOP_USAGE);
            }
            if first == "--help" {
                println!("{TOP_USAGE}");
            } else {
                println!("reef {}", env!("CARGO_PKG_VERSION"));
            }
            0
        }
        "build" => build(&args[1..]),
        other if other.starts_with('-') => {
            usage_error(&format!("unknown option `{other}`"), TOP_USAGE)
        }
        other => usage_error(&format!("unknown subcommand `{other}`"), TOP_USAGE),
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
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        if argument == "--help" {
            if args.len() > index + 1 {
                return usage_error(
                    &format!("unexpected argument `{}`", args[index + 1]),
                    BUILD_USAGE,
                );
            }
            println!("{BUILD_USAGE}");
            return 0;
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
        if argument == "-o" {
            if output.is_some() {
                return usage_error("option `-o` given more than once", BUILD_USAGE);
            }
            let Some(value) = args.get(index + 1) else {
                return usage_error("missing value for `-o`", BUILD_USAGE);
            };
            if value.starts_with('-') {
                return usage_error("missing value for `-o`", BUILD_USAGE);
            }
            output = Some(value.as_str());
            index += 2;
            continue;
        }
        if let Some(value) = argument.strip_prefix("-o") {
            if output.is_some() {
                return usage_error("option `-o` given more than once", BUILD_USAGE);
            }
            if value.is_empty() || value.starts_with('-') {
                return usage_error("missing value for `-o`", BUILD_USAGE);
            }
            output = Some(value);
            index += 1;
            continue;
        }
        if let Some(value) = argument.strip_prefix("--error-format=") {
            if error_format.is_some() {
                return usage_error("option `--error-format` given more than once", BUILD_USAGE);
            }
            if value != "text" && value != "json" {
                return usage_error(
                    &format!("unknown error format `{value}` (expected `text` or `json`)"),
                    BUILD_USAGE,
                );
            }
            error_format = Some(value);
            index += 1;
            continue;
        }
        if argument == "--error-format" {
            return usage_error(
                "missing value for `--error-format` (use `--error-format=text|json`)",
                BUILD_USAGE,
            );
        }
        if argument.starts_with('-') {
            return usage_error(&format!("unknown option `{argument}`"), BUILD_USAGE);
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
    compile(input, output, json)
}

/// Reports a usage error and returns the usage exit status.
fn usage_error(message: &str, usage: &str) -> i32 {
    eprintln!("error: {message}");
    eprintln!("{usage}");
    2
}

/// Reports a driver error and returns the failed-build exit status.
fn driver_error(message: &str) -> i32 {
    eprintln!("error: {message}");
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

/// Runs the build pipeline for one source file.
fn compile(input: &str, output: &str, json: bool) -> i32 {
    if same_file(input, output) {
        return driver_error(&format!(
            "output path `{output}` is the same file as the input `{input}`"
        ));
    }
    let outcome = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let source = match fs::read_to_string(input) {
            Ok(source) => source,
            Err(error) => return driver_error(&format!("cannot read `{input}`: {error}")),
        };
        let tokens = match lexer::lex(&source) {
            Ok(tokens) => tokens,
            Err(diagnostic) => return report(&diagnostic, input, json),
        };
        let program = match parser::parse(&tokens) {
            Ok(program) => program,
            Err(diagnostic) => return report(&diagnostic, input, json),
        };
        let checked = match sema::check(&program) {
            Ok(checked) => checked,
            Err(diagnostic) => return report(&diagnostic, input, json),
        };
        emit(&checked, input, output)
    }));
    match outcome {
        Ok(status) => status,
        Err(_) => {
            let _ = std::io::stderr().flush();
            driver_error("internal error: the compiler failed unexpectedly")
        }
    }
}

/// Lowers a checked program to an object file and links it at `output`.
///
/// The backend and the system linker driver target Linux x86-64 only; on
/// any other host the build fails with a driver error instead.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn emit(checked: &hir::Program, input: &str, output: &str) -> i32 {
    let object = match codegen::generate(checked, input) {
        Ok(object) => object,
        Err(message) => return driver_error(&format!("code generation failed: {message}")),
    };
    if let Err(message) = link::link(&object, output) {
        return driver_error(&message);
    }
    0
}

/// Reports that this host has no supported backend.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn emit(_checked: &hir::Program, _input: &str, _output: &str) -> i32 {
    driver_error("unsupported host: Reef targets Linux x86-64 only")
}

/// Writes one diagnostic to standard error and returns the failed-build status.
fn report(diagnostic: &Diagnostic, file: &str, json: bool) -> i32 {
    let rendered = if json {
        diagnostic.render_json(file)
    } else {
        diagnostic.render_text(file)
    };
    eprint!("{rendered}");
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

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
