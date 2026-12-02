//! The desktop front end (built with `--features gui`).

mod glue;
mod native;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::Parser;
use maccleanup::accounting::Accounting;
use maccleanup::bridge::Bridge;
use maccleanup::safety::Policy;
use maccleanup::scan::Scanner;
use maccleanup::session::Session;
use maccleanup::softdelete::Holding;
use maccleanup::{startup, volume};

/// The desktop version of MacCleanup.
#[derive(Parser, Debug)]
#[command(name = "maccleanup-gui", version, about)]
struct Cli {
    /// Folder to explore (default: your home folder).
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Folder that holds soft-deleted items (default: ~/ToBeDeleted).
    #[arg(long)]
    holding_dir: Option<PathBuf>,

    /// Turn off animations.
    #[arg(long)]
    no_animation: bool,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // The same exit code the terminal app gives for a start-up error.
        Err(e) => {
            eprintln!("maccleanup-gui: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let paths = startup::resolve(cli.path.as_deref(), cli.holding_dir.as_deref())?;
    let holding = Holding::open(paths.holding_dir.clone())
        .with_context(|| format!("cannot create {}", paths.holding_dir.display()))?;
    let policy = Policy::new(&paths.home, &paths.holding_dir);
    let scanner = Scanner::new(Scanner::default_threads());
    let root = scanner.scan_root(&paths.root);
    let free = volume::free_space(&paths.root).context("cannot read the free disk space")?;
    let session = Session::new(scanner, root, policy, holding, Accounting::new(free));
    // `--no-animation` is read by the page in phase 2b.
    let _ = cli.no_animation;
    let shared = glue::Shared::new(Bridge::new(session));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            glue::command,
            glue::start_snapshots
        ])
        .run(tauri::generate_context!())
        .context("cannot start the window")
}
