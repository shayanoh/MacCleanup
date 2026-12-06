//! The desktop front end (built with `--features gui`).

mod dock;
mod glue;
mod menu;
mod native;
mod quit;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use clap::Parser;
use maccleanup::accounting::Accounting;
use maccleanup::bridge::{Bridge, Command, PageName};
use maccleanup::safety::Policy;
use maccleanup::scan::Scanner;
use maccleanup::session::Session;
use maccleanup::softdelete::Holding;
use maccleanup::{perms, startup, volume};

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
    let mut session = Session::new(scanner, root, policy, holding, Accounting::new(free));
    session.set_temp_roots(maccleanup::catalog::tempfiles::temp_roots(&paths.home));
    let mut bridge = Bridge::new(session);
    // The app opens on Home, as the terminal app does.
    bridge
        .handle(Command::Show {
            page: PageName::Home,
        })
        .context("cannot show Home")?;
    bridge.set_animate(!cli.no_animation);
    bridge.set_fda_missing(perms::full_disk_access_missing(&paths.home));
    let shared = glue::Shared::new(bridge);
    let bridge = Arc::clone(&shared.bridge);
    let on_menu = Arc::clone(&shared.bridge);
    let watched = Arc::clone(&shared.bridge);
    let on_close = Arc::clone(&shared.bridge);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared)
        .menu(menu::build)
        .on_menu_event(move |_app, event| {
            if event.id() == menu::QUIT {
                quit::request(&on_menu);
            }
        })
        .on_window_event(move |_window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                quit::request(&on_close);
            }
        })
        .setup(move |app| {
            dock::set_icon();
            quit::watch(app.handle().clone(), watched)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            glue::command,
            glue::start_snapshots
        ])
        .build(tauri::generate_context!())
        .context("cannot start the window")?;

    let finished = AtomicBool::new(false);
    app.run(move |_app, event| match event {
        // No window left but nobody called `exit`: ask the session instead.
        tauri::RunEvent::ExitRequested {
            api, code: None, ..
        } => {
            api.prevent_exit();
            quit::request(&bridge);
        }
        // Also after `terminate:` (Dock Quit), where nothing after `run` runs.
        tauri::RunEvent::Exit => quit::finish(&bridge, &finished, &mut std::io::stdout()),
        _ => {}
    });
    Ok(())
}
