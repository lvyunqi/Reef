//! Executable entry point of the `reef` compiler.

fn main() {
    // The driver catches panics; quiet the default panic hook so a caught
    // internal error becomes one clean driver-error line (REQ-078).
    let _ = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(reef::driver::run_os(&args));
}
