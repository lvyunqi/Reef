//! Executable entry point of the `reef` compiler.

/// Ignores `SIGXFSZ` on Linux x86-64, where writing a regular file past
/// `RLIMIT_FSIZE` raises the signal (default action: terminate) before the
/// write's `EFBIG` error is returned. With it ignored, a size-limited write
/// takes the ordinary error path: `--help` exits 1 with a driver error, a
/// usage error keeps status 2 even when stderr rejects the message, and a
/// failed object write reports a driver error after cleaning its scratch
/// directory (REQ-080, REQ-086, REQ-087). The disposition is inherited by
/// the linker child `cc`, which then also sees `EFBIG` instead of dying by
/// signal.
///
/// This is the only `unsafe` in the compiler package: the library keeps
/// `#![forbid(unsafe_code)]`, and the call only sets a signal disposition
/// before any other thread exists.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn ignore_sigxfsz() {
    const SIGXFSZ: i32 = 25;
    const SIG_IGN: usize = 1;
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // SAFETY: `signal` is the C library function; `SIGXFSZ` (25) and
    // `SIG_IGN` (1) are the Linux x86-64 values, and the process is still
    // single-threaded at this point.
    unsafe {
        signal(SIGXFSZ, SIG_IGN);
    }
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn ignore_sigxfsz() {}

fn main() {
    ignore_sigxfsz();
    // The driver catches panics; quiet the default panic hook so a caught
    // internal error becomes one clean driver-error line (REQ-078).
    let _ = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(reef::driver::run_os(&args));
}
