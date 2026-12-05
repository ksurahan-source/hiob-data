use std::{env, io, process::ExitCode};
fn main() -> io::Result<ExitCode> {
    ownership::audit_cli::run(env::args().skip(1), io::stdout().lock()).map(ExitCode::from)
}
