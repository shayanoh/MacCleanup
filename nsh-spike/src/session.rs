//! The one `Bridge` of the process, made the first time the app asks for it.
//! nsh's own runners (`nsh run`, `--target tui`) mount `App` without calling
//! our `main`, so nothing may depend on `main` having set the session up.

use std::sync::{Mutex, OnceLock};

use maccleanup::accounting::Accounting;
use maccleanup::bridge::{Bridge, Command, PageName, Snapshot};
use maccleanup::safety::Policy;
use maccleanup::scan::Scanner;
use maccleanup::session::Session;
use maccleanup::softdelete::Holding;
use maccleanup::{perms, startup, volume};

static BRIDGE: OnceLock<Result<Mutex<Bridge>, String>> = OnceLock::new();

fn open() -> Result<Mutex<Bridge>, String> {
    // `MACCLEANUP_ROOT` is the scan root; `nsh run` cannot pass arguments.
    let root = std::env::var_os("MACCLEANUP_ROOT").map(std::path::PathBuf::from);
    let paths = startup::resolve(root.as_deref(), None).map_err(|e| format!("{e:#}"))?;
    let holding = Holding::open(paths.holding_dir.clone())
        .map_err(|e| format!("cannot create {}: {e}", paths.holding_dir.display()))?;
    let policy = Policy::new(&paths.home, &paths.holding_dir);
    let scanner = Scanner::new(Scanner::default_threads());
    let scan_root = scanner.scan_root(&paths.root);
    let free =
        volume::free_space(&paths.root).map_err(|e| format!("cannot read free space: {e}"))?;
    let mut session = Session::new(scanner, scan_root, policy, holding, Accounting::new(free));
    session.set_temp_roots(maccleanup::catalog::tempfiles::temp_roots(&paths.home));
    let mut bridge = Bridge::new(session);
    bridge
        .handle(Command::Show {
            page: PageName::Home,
        })
        .map_err(|e| format!("cannot show Home: {e:?}"))?;
    bridge.set_fda_missing(perms::full_disk_access_missing(&paths.home));
    Ok(Mutex::new(bridge))
}

/// Why the session could not start, if it could not.
pub fn error() -> Option<String> {
    BRIDGE.get_or_init(open).as_ref().err().cloned()
}

fn with<T>(f: impl FnOnce(&mut Bridge) -> T) -> Option<T> {
    let bridge = BRIDGE.get_or_init(open).as_ref().ok()?;
    // A poisoned lock means a panic elsewhere; the page then just stops updating.
    let mut guard = bridge.lock().ok()?;
    Some(f(&mut guard))
}

/// What the session says now: one poll step, then a snapshot if it changed.
pub fn step() -> Option<Snapshot> {
    with(|b| {
        b.tick();
        b.snapshot_if_changed()
    })
    .flatten()
}

/// Ask the session for something; a refusal is its rule talking, not an error.
pub fn send(command: Command) {
    if let Some(Err(e)) = with(|b| b.handle(command)) {
        log::warn!("the session refused: {e:?}");
    }
}
