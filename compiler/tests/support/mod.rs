//! Shared helpers for the integration tests.
//!
//! Every test works in its own temporary directory so that a build never
//! touches the repository, and builds are given paths relative to that
//! directory so that diagnostics and trap messages are stable.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A temporary directory that is removed when the value is dropped.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Creates a uniquely named temporary directory under the system
    /// temporary directory.
    ///
    /// `create_dir` fails when the name exists, so a directory left behind by
    /// an interrupted earlier run is skipped rather than reused with stale
    /// contents.
    pub fn new(tag: &str) -> TempDir {
        loop {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "reef-test-{}-{}-{}",
                std::process::id(),
                tag,
                id
            ));
            match fs::create_dir(&path) {
                Ok(()) => return TempDir { path },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create temporary directory {}: {error}", path.display()),
            }
        }
    }

    /// The directory path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path of `name` inside the directory.
    pub fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// The names of the entries in the directory, sorted.
    pub fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.path)
            .expect("read temporary directory")
            .map(|entry| {
                entry
                    .expect("read directory entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// The directory holding the source fixtures.
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// Copies a fixture into `dir` and returns the file name to pass to `reef
/// build`.
pub fn copy_fixture(dir: &TempDir, name: &str) -> String {
    let source = fixtures().join(name);
    let bytes = fs::read(&source)
        .unwrap_or_else(|error| panic!("read fixture {}: {error}", source.display()));
    fs::write(dir.join(name), bytes).expect("write fixture copy");
    name.to_string()
}

/// Writes `source` to `name` inside `dir` and returns the file name.
pub fn write_source(dir: &TempDir, name: &str, source: &str) -> String {
    fs::write(dir.join(name), source).expect("write source file");
    name.to_string()
}

/// The result of one `reef` or compiled-program invocation.
pub struct Run {
    /// Standard output, undecoded.
    pub stdout: Vec<u8>,
    /// Standard error, undecoded.
    pub stderr: Vec<u8>,
    /// The exit status, or -1 when the process was ended by a signal.
    pub status: i32,
}

impl Run {
    fn from_output(output: Output) -> Run {
        Run {
            stdout: output.stdout,
            stderr: output.stderr,
            status: output.status.code().unwrap_or(-1),
        }
    }

    /// Standard output as text, requiring valid UTF-8.
    pub fn out(&self) -> &str {
        std::str::from_utf8(&self.stdout).expect("standard output is valid UTF-8")
    }

    /// Standard error as text, requiring valid UTF-8.
    pub fn err(&self) -> &str {
        std::str::from_utf8(&self.stderr).expect("standard error is valid UTF-8")
    }

    /// Standard output as lines, without the trailing empty element.
    pub fn out_lines(&self) -> Vec<&str> {
        let text = self.out();
        if text.is_empty() {
            Vec::new()
        } else {
            text.strip_suffix('\n')
                .unwrap_or(text)
                .split('\n')
                .collect()
        }
    }

    /// Standard error as lines, without the trailing empty element.
    pub fn err_lines(&self) -> Vec<&str> {
        let text = self.err();
        if text.is_empty() {
            Vec::new()
        } else {
            text.strip_suffix('\n')
                .unwrap_or(text)
                .split('\n')
                .collect()
        }
    }
}

/// Runs `reef` in `dir` with `args`.
pub fn reef(dir: &TempDir, args: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_reef"))
        .current_dir(dir.path())
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run reef {args:?}: {error}"));
    Run::from_output(output)
}

/// Runs `reef build` on `input`, writing the program to `output`.
pub fn build(dir: &TempDir, input: &str, output: &str) -> Run {
    reef(dir, &["build", input, "-o", output])
}

/// Builds `input` to `output`, requiring silence and a zero exit status.
pub fn build_ok(dir: &TempDir, input: &str, output: &str) {
    let run = build(dir, input, output);
    assert_eq!(run.status, 0, "build of {input} failed:\n{}", run.err());
    assert_eq!(run.out(), "", "build of {input} wrote to standard output");
    assert_eq!(run.err(), "", "build of {input} wrote to standard error");
    assert!(
        dir.join(output).is_file(),
        "build of {input} did not create {output}"
    );
}

/// Builds `input`, requiring a failed build, and returns the run.
pub fn build_fails(dir: &TempDir, input: &str, output: &str) -> Run {
    let run = build(dir, input, output);
    assert_eq!(
        run.status,
        1,
        "build of {input} did not fail:\n{}",
        run.err()
    );
    assert_eq!(run.out(), "", "failed build wrote to standard output");
    run
}

/// Runs a compiled program.
///
/// `exec` can fail with `ETXTBSY` when another test thread forked while this
/// binary was being written, because the child inherited the write descriptor
/// for a moment. That is a property of the test harness, not of the program, so
/// the launch is retried until the descriptor is gone.
pub fn run_program(path: &Path) -> Run {
    let mut attempts = 0;
    let output = loop {
        match Command::new(path).output() {
            Ok(output) => break output,
            Err(error) => {
                attempts += 1;
                let busy = error.kind() == std::io::ErrorKind::ExecutableFileBusy;
                if !busy || attempts > 100 {
                    panic!("run {}: {error}", path.display());
                }
                std::thread::yield_now();
            }
        }
    };
    Run::from_output(output)
}

/// Runs a compiled program and waits at most `timeout` for it to finish.
///
/// Returns `None` when the program is still running at the deadline; the
/// child is then killed and reaped. A repaired loop whose counter would be
/// reset on every pass fails this wait instead of hanging the test job.
pub fn run_program_with_timeout(path: &Path, timeout: Duration) -> Option<Run> {
    use std::io::Read;
    use std::process::Stdio;
    use std::time::Instant;

    let mut attempts = 0;
    let mut child = loop {
        match Command::new(path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => break child,
            Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                attempts += 1;
                if attempts > 100 {
                    panic!("run {}: {error}", path.display());
                }
                std::thread::yield_now();
            }
            Err(error) => panic!("run {}: {error}", path.display()),
        }
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_end(&mut stdout);
                }
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_end(&mut stderr);
                }
                return Some(Run {
                    stdout,
                    stderr,
                    status: status.code().unwrap_or(-1),
                });
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(error) => panic!("wait {}: {error}", path.display()),
        }
    }
}

/// Runs a compiled program with an empty environment.
///
/// Like [`run_program`], the launch is retried while the kernel reports the
/// executable as busy: another test thread may have forked with the file's
/// write descriptor open for a moment. An empty environment also removes
/// `PATH`, which is what the REQ-083 and REQ-084 tests need.
pub fn run_program_without_environment(path: &Path) -> std::process::Output {
    let mut attempts = 0;
    loop {
        match Command::new(path).env_clear().output() {
            Ok(output) => return output,
            Err(error) => {
                attempts += 1;
                let busy = error.kind() == std::io::ErrorKind::ExecutableFileBusy;
                if !busy || attempts > 100 {
                    panic!("run {}: {error}", path.display());
                }
                std::thread::yield_now();
            }
        }
    }
}

/// Copies a fixture, builds it to `prog`, runs it, and returns the run.
pub fn build_and_run_fixture(name: &str) -> Run {
    let dir = TempDir::new(&name.replace('.', "-"));
    let input = copy_fixture(&dir, name);
    build_ok(&dir, &input, "prog");
    run_program(&dir.join("prog"))
}

/// Writes a one-off source, builds it to `prog`, runs it, and returns the run.
pub fn build_and_run_source(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let input = write_source(&dir, "case.rf", source);
    build_ok(&dir, &input, "prog");
    run_program(&dir.join("prog"))
}
