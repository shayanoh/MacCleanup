//! The front end. nsh draws one app in the terminal (the default) or, with
//! `--gui` in a build made with `--features gui`, in an AppKit window. The
//! session core (`crate::session`, `crate::bridge`) knows nothing of it.

mod app;
mod browse;
mod confetti;
mod dialogs;
#[cfg(test)]
mod dialogs_tests;
mod docker;
mod explorer;
mod fonts;
mod footer;
#[cfg(feature = "gui")]
mod gui;
mod held;
mod home;
mod icons;
mod inspector;
mod keys;
mod list;
mod progress;
mod quit;
mod session;
mod theme;
mod timemachine;
mod treemap;
mod tui;
mod tui_input;
mod ui;

use std::io::IsTerminal;

use anyhow::{Context, Result, bail};

use crate::accounting::Accounting;
use crate::bridge::{Bridge, Command, PageName};
use crate::cli::Cli;
use crate::safety::Policy;
use crate::scan::Scanner;
use crate::session::Session;
use crate::softdelete::Holding;
use crate::{perms, startup, volume};

/// Opens the session over the folder to explore, on Home, as both front ends
/// did before.
fn open(cli: &Cli, paths: startup::Paths) -> Result<Bridge> {
    let holding = Holding::open(paths.holding_dir.clone())
        .with_context(|| format!("cannot create {}", paths.holding_dir.display()))?;
    let policy = Policy::new(&paths.home, &paths.holding_dir);
    let scanner = Scanner::new(Scanner::default_threads());
    let root = scanner.scan_root(&paths.root);
    let free = volume::free_space(&paths.root).context("cannot read the free disk space")?;
    let mut session = Session::new(scanner, root, policy, holding, Accounting::new(free));
    session.set_temp_roots(crate::catalog::tempfiles::temp_roots(&paths.home));
    session.set_browser_dirs(crate::catalog::appsdata::default_roots(&paths.home));
    if !cli.offline {
        session.set_fetcher(crate::updates::fetch::HttpFetcher::new());
    }
    let mut bridge = Bridge::new(session);
    bridge
        .handle(Command::Show {
            page: PageName::Home,
        })
        .context("cannot show Home")?;
    bridge.set_animate(!cli.no_animation);
    bridge.set_fda_missing(perms::full_disk_access_missing(&paths.home));
    Ok(bridge)
}

/// Runs the app until the session agrees to quit, then prints what it did.
pub fn run(cli: Cli) -> Result<()> {
    if cli.gui && !cfg!(feature = "gui") {
        bail!(
            "this build has no window; install it with `cargo install maccleanup --features gui`"
        );
    }
    // A bad folder is reported first, then the terminal is checked, both
    // before anything is created on disk.
    let paths = startup::resolve(cli.root(), cli.holding_dir.as_deref())?;
    if !cli.gui && !(std::io::stdout().is_terminal() && std::io::stdin().is_terminal()) {
        bail!("MacCleanup needs an interactive terminal (or --gui for the window)");
    }
    icons::set_ascii(cli.ascii);
    session::install(open(&cli, paths)?);
    quit::watch_signals().context("cannot watch for signals")?;
    #[cfg(feature = "gui")]
    let result = if cli.gui { gui::run() } else { tui::run() };
    #[cfg(not(feature = "gui"))]
    let result = tui::run();
    // The terminal is restored now: say what this session did.
    session::finish(&mut std::io::stdout());
    result
}
