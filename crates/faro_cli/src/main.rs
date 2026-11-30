use std::io;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    faro_cli::run(std::env::args(), &mut stdout, &mut stderr)
}
