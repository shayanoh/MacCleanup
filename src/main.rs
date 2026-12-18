use std::process::ExitCode;

use clap::Parser;
use maccleanup::cli::Cli;

fn main() -> ExitCode {
    // RUST_LOG=maccleanup=debug prints the commands the window sends (stderr).
    env_logger::init();
    match maccleanup::front::run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("maccleanup: {e:#}");
            ExitCode::from(2)
        }
    }
}
