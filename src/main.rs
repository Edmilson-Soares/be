use std::process::ExitCode;

fn main() -> ExitCode {
    be::driver::cli::run(std::env::args().skip(1).collect())
}
