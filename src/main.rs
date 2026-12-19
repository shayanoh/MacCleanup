use std::process::ExitCode;

use clap::Parser;
use maccleanup::cli::Cli;

fn main() -> ExitCode {
    // RUST_LOG=maccleanup=debug logs the commands the front end sends. A terminal
    // draws over stderr, so MACCLEANUP_LOG_FILE=<path> writes the log there instead.
    let mut log = env_logger::Builder::from_default_env();
    if let Some(file) =
        std::env::var_os("MACCLEANUP_LOG_FILE").and_then(|p| std::fs::File::create(p).ok())
    {
        log.target(env_logger::Target::Pipe(Box::new(file)));
    }
    log.init();
    match maccleanup::front::run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("maccleanup: {e:#}");
            ExitCode::from(2)
        }
    }
}
