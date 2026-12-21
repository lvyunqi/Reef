//! Executable entry point of the `reef` compiler.

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    std::process::exit(reef::driver::run_os(&args));
}
