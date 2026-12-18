//! Tauri commands over the bridge. Everything here is plain functions on a
//! `Mutex<Bridge>`, so it is tested without a window.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use maccleanup::bridge::{Bridge, Command, NativePrompt, Outcome, Snapshot};
use tauri::State;
use tauri::ipc::Channel;

/// Snapshots go out at most this often.
const SNAPSHOT_EVERY: Duration = Duration::from_millis(100);

#[derive(Clone)]
pub struct Shared {
    pub bridge: Arc<Mutex<Bridge>>,
    /// A native question is open: only one at a time.
    pub asking: Arc<AtomicBool>,
    /// The page now listening; changed only while the bridge is locked.
    pub page: Arc<AtomicU64>,
}

impl Shared {
    pub fn new(bridge: Bridge) -> Shared {
        Shared {
            bridge: Arc::new(Mutex::new(bridge)),
            asking: Arc::new(AtomicBool::new(false)),
            page: Arc::new(AtomicU64::new(0)),
        }
    }
}

/// Shows a native yes/no question and waits for the answer.
pub trait Asker: Send + Sync {
    fn ask(&self, prompt: &NativePrompt) -> bool;
}

/// Run one command from the page. The bridge lock is never held while the
/// native question is open (the answer can take as long as the person likes).
pub fn dispatch(shared: &Shared, asker: &dyn Asker, command: Command) -> Result<(), String> {
    let lock_err = || "the app is in a bad state".to_string();
    let outcome = shared
        .bridge
        .lock()
        .map_err(|_| lock_err())?
        .handle(command)
        .map_err(|e| e.to_string())?;
    let Outcome::AskNative(prompt) = outcome else {
        return Ok(());
    };
    if shared.asking.swap(true, Ordering::SeqCst) {
        return Err("a confirmation is already open".to_string());
    }
    let yes = {
        // Cleared even if the question panics.
        let _open = Open(&shared.asking);
        asker.ask(&prompt)
    };
    if !yes {
        return Ok(());
    }
    shared
        .bridge
        .lock()
        .map_err(|_| lock_err())?
        .confirm_after_native(&prompt)
        .map_err(|e| e.to_string())
}

struct Open<'a>(&'a AtomicBool);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The real question: a native dialog (see `native.rs`).
pub struct NativeAsker(pub tauri::AppHandle);

/// `async`: a plain command runs on the main thread, where waiting for the
/// native question freezes the app (the dialog needs that thread to appear).
#[tauri::command(async)]
pub fn command(
    state: State<'_, Shared>,
    app: tauri::AppHandle,
    cmd: Command,
) -> Result<(), String> {
    dispatch(&state, &NativeAsker(app), cmd)
}

/// A page started listening: it has seen nothing, and any earlier one is gone
/// (a reload does not make `Channel::send` fail).
fn subscribe(shared: &Shared) -> u64 {
    let Ok(mut bridge) = shared.bridge.lock() else {
        return 0;
    };
    bridge.resend();
    shared.page.fetch_add(1, Ordering::SeqCst) + 1
}

/// `None` once another page listens; `Some(None)` when nothing changed. The
/// lock is held for one poll only.
fn next_snapshot(shared: &Shared, page: u64) -> Option<Option<Snapshot>> {
    let mut bridge = shared.bridge.lock().ok()?;
    (shared.page.load(Ordering::SeqCst) == page).then(|| bridge.snapshot_if_changed())
}

/// Send the page every snapshot that differs from the last, from a thread of
/// its own. It ends when another page starts listening.
#[tauri::command]
pub fn start_snapshots(state: State<'_, Shared>, on_snapshot: Channel<Snapshot>) {
    let shared = state.inner().clone();
    let page = subscribe(&shared);
    std::thread::spawn(move || {
        while let Some(next) = next_snapshot(&shared, page) {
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
pub(crate) mod tests {
    use super::*;
    use maccleanup::accounting::Accounting;
    use maccleanup::safety::Policy;
    use maccleanup::scan::Scanner;
    use maccleanup::session::Session;
    use maccleanup::softdelete::Holding;

    struct Answer(bool, std::sync::atomic::AtomicUsize);
    impl Asker for Answer {
        fn ask(&self, _: &NativePrompt) -> bool {
            self.1.fetch_add(1, Ordering::SeqCst);
            self.0
        }
    }
    fn answer(yes: bool) -> Answer {
        Answer(yes, std::sync::atomic::AtomicUsize::new(0))
    }

    pub(crate) fn sandbox() -> (tempfile::TempDir, std::path::PathBuf, Shared) {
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
        (dir, home, Shared::new(Bridge::new(session)))
    }

    /// Marks a.txt, opens the review and moves to the irreversible question.
    fn irreversible(shared: &Shared) -> u64 {
        let mut b = shared.bridge.lock().unwrap();
        let id = b.snapshot().explorer.rows[0].id.clone();
        b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id,
        })
        .unwrap();
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        b.snapshot().dialog.unwrap().id
    }

    #[test]
    fn no_in_the_native_dialog_runs_nothing() {
        let (_dir, home, shared) = sandbox();
        let id = irreversible(&shared);
        let a = answer(false);
        dispatch(&shared, &a, Command::Confirm { dialog: id }).unwrap();
        assert_eq!(a.1.load(Ordering::SeqCst), 1);
        assert!(home.join("a.txt").exists());
        assert!(!shared.asking.load(Ordering::SeqCst));
    }

    #[test]
    fn after_no_and_cancel_nothing_scans_and_unmarking_works_at_once() {
        let (_dir, home, shared) = sandbox();
        let id = irreversible(&shared);
        let a = answer(false);
        dispatch(&shared, &a, Command::Confirm { dialog: id }).unwrap();
        dispatch(&shared, &a, Command::Cancel).unwrap();
        let mut b = shared.bridge.lock().unwrap();
        for _ in 0..20 {
            let snap = b.snapshot();
            assert!(!snap.status.scanning && snap.dialog.is_none());
        }
        let snap = b.snapshot();
        assert_eq!(snap.tray.marked, 1);
        b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id: snap.explorer.rows[0].id.clone(),
        })
        .unwrap();
        assert_eq!(b.snapshot().tray.marked, 0);
        assert!(home.join("a.txt").exists());
    }

    #[test]
    fn yes_in_the_native_dialog_runs_it() {
        let (_dir, home, shared) = sandbox();
        let id = irreversible(&shared);
        dispatch(&shared, &answer(true), Command::Confirm { dialog: id }).unwrap();
        for _ in 0..200 {
            shared.bridge.lock().unwrap().snapshot();
            if !home.join("a.txt").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!home.join("a.txt").exists());
    }

    #[test]
    fn a_second_confirm_while_one_is_open_is_refused() {
        let (_dir, home, shared) = sandbox();
        let id = irreversible(&shared);
        shared.asking.store(true, Ordering::SeqCst);
        let a = answer(true);
        let err = dispatch(&shared, &a, Command::Confirm { dialog: id }).unwrap_err();
        assert!(err.contains("already open"), "{err}");
        assert_eq!(a.1.load(Ordering::SeqCst), 0);
        assert!(home.join("a.txt").exists());
    }

    #[test]
    fn other_commands_reach_the_bridge_and_errors_become_text() {
        let (_dir, _home, shared) = sandbox();
        let a = answer(false);
        assert!(dispatch(&shared, &a, Command::Up).is_ok());
        let err = dispatch(
            &shared,
            &a,
            Command::OpenFolder {
                id: "nope".to_string(),
            },
        )
        .unwrap_err();
        assert!(err.contains("not in the last list"), "{err}");
    }

    #[test]
    fn a_question_that_panics_does_not_block_the_next_one() {
        struct Broken;
        impl Asker for Broken {
            fn ask(&self, _: &NativePrompt) -> bool {
                panic!("the dialog went away");
            }
        }
        let (_dir, _home, shared) = sandbox();
        let id = irreversible(&shared);
        let run = std::panic::AssertUnwindSafe(|| {
            dispatch(&shared, &Broken, Command::Confirm { dialog: id })
        });
        assert!(std::panic::catch_unwind(run).is_err());
        assert!(!shared.asking.load(Ordering::SeqCst));
    }

    #[test]
    fn a_new_page_gets_a_snapshot_and_the_old_sender_ends() {
        let (_dir, _home, shared) = sandbox();
        let old = subscribe(&shared);
        assert!(matches!(next_snapshot(&shared, old), Some(Some(_))));
        let new = subscribe(&shared);
        assert!(next_snapshot(&shared, old).is_none());
        // Nothing changed, but the new page has not seen anything yet.
        assert!(matches!(next_snapshot(&shared, new), Some(Some(_))));
    }

    #[test]
    fn the_command_that_asks_runs_off_the_main_thread() {
        // Only a window could show the freeze, so pin the attribute.
        assert!(include_str!("glue.rs").contains("#[tauri::command(async)]\npub fn command("));
    }
}
