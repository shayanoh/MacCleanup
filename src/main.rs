use std::process::ExitCode;

use clap::Parser;
use maccleanup::cli::Cli;

fn main() -> ExitCode {
    match maccleanup::front::run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("maccleanup: {e:#}");
            ExitCode::from(2)
        }
    }
}
