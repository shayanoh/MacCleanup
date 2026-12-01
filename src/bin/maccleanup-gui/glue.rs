//! Tauri commands over the bridge. Everything here is plain functions on a
//! `Mutex<Bridge>`, so it is tested without a window.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use maccleanup::bridge::{Bridge, Command, Snapshot};
use tauri::State;
use tauri::ipc::Channel;

/// Snapshots go out at most this often.
const SNAPSHOT_EVERY: Duration = Duration::from_millis(100);

pub struct Shared(pub Arc<Mutex<Bridge>>);

/// Run one command from the page.
pub fn dispatch(bridge: &Mutex<Bridge>, command: Command) -> Result<(), String> {
    // Phase 2a cannot finish a quit while a delete runs, so a delete must not
    // be startable from the window yet (wired in phase 2b).
    if matches!(command, Command::Confirm { .. }) {
        return Err("confirming is not available in this build".to_string());
    }
    let mut bridge = bridge
        .lock()
        .map_err(|_| "the app is in a bad state".to_string())?;
    bridge.handle(command).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn command(state: State<'_, Shared>, cmd: Command) -> Result<(), String> {
    dispatch(&state.0, cmd)
}

/// Send the page every snapshot that differs from the last, from a thread of
/// its own. It ends when the page goes away.
#[tauri::command]
pub fn start_snapshots(state: State<'_, Shared>, on_snapshot: Channel<Snapshot>) {
    let bridge = Arc::clone(&state.0);
    std::thread::spawn(move || {
        loop {
            // The lock is held for one poll only.
            let next = bridge.lock().ok().and_then(|mut b| b.snapshot_if_changed());
            if let Some(snap) = next
                && on_snapshot.send(snap).is_err()
            {
                return;
            }
            std::thread::sleep(SNAPSHOT_EVERY);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use maccleanup::accounting::Accounting;
    use maccleanup::safety::Policy;
    use maccleanup::scan::Scanner;
    use maccleanup::session::Session;
    use maccleanup::softdelete::Holding;

    fn sandbox() -> (tempfile::TempDir, Mutex<Bridge>) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let home = base.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("a.txt"), vec![b'x'; 4096]).unwrap();
        let scanner = Scanner::new(2);
        let root = scanner.scan_root(&home);
        assert!(scanner.wait_idle(Duration::from_secs(20)));
        let policy = Policy::new(&home, &base.join("hold"));
        let holding = Holding::open(base.join("hold")).unwrap();
        let session = Session::new(scanner, root, policy, holding, Accounting::new(0));
        (dir, Mutex::new(Bridge::new(session)))
    }

    #[test]
    fn confirm_is_not_reachable_from_the_page() {
        let (_dir, bridge) = sandbox();
        let r = dispatch(
            &bridge,
            Command::Confirm {
                dialog: 1,
                explicit: true,
            },
        );
        assert!(r.is_err());
    }

    #[test]
    fn other_commands_reach_the_bridge_and_errors_become_text() {
        let (_dir, bridge) = sandbox();
        assert!(dispatch(&bridge, Command::Up).is_ok());
        let err = dispatch(
            &bridge,
            Command::OpenFolder {
                id: "nope".to_string(),
            },
        )
        .unwrap_err();
        assert!(err.contains("not in the last list"), "{err}");
    }
}
