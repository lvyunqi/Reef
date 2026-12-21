//! Executable entry point of the `reef` compiler.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(reef::driver::run(&args));
}
