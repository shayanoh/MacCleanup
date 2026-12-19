//! The one `Bridge` of the process. nsh mounts `App` without arguments, so
//! the session the front end talks to is installed here first and read from
//! anywhere. Every other module only asks and never decides: what may be
//! marked, confirmed or deleted stays in `maccleanup::session`.

use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::bridge::{Bridge, Command, NativePrompt, Outcome, Snapshot};

static BRIDGE: OnceLock<Mutex<Bridge>> = OnceLock::new();

/// Installs the session. A second call keeps the first and says so.
pub fn install(bridge: Bridge) {
    if BRIDGE.set(Mutex::new(bridge)).is_err() {
        log::warn!("the session was installed twice; the first one stays");
        return;
    }
    if let Err(e) = std::thread::Builder::new()
        .name("maccleanup-snapshots".into())
        .spawn(build_snapshots)
    {
        log::error!("cannot start the snapshot thread: {e}");
    }
}

/// A poisoned lock must not stop a quit from finishing the delete.
fn lock() -> Option<MutexGuard<'static, Bridge>> {
    Some(BRIDGE.get()?.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The newest snapshot the builder thread made and the page has not taken yet.
static LATEST: Mutex<Option<Snapshot>> = Mutex::new(None);

/// What the session says now, if it changed since the last call. Cheap: the
/// work is done by the builder thread, because building a list's snapshot can
/// take longer than the page's 50 ms tick and the page must keep answering keys.
pub fn step() -> Option<Snapshot> {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// One poll step every 50 ms and a snapshot when something changed (the old
/// Tauri shell did the same on its own thread).
fn build_snapshots() {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let Some(mut b) = lock() else { continue };
        b.tick();
        if let Some(snap) = b.snapshot_if_changed() {
            drop(b);
            *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
        }
    }
}

/// Ask the session for something; a refusal is its rule talking, not an error.
pub fn send(command: Command) {
    ask(command);
}

/// [`send`], with what the session answered: `Some(Outcome::AskNative(..))`
/// means it wants the user's explicit yes before it acts. Ask in words (see
/// `dialogs`) and answer with [`confirm_native`].
pub fn ask(command: Command) -> Option<Outcome> {
    log::debug!("command {command:?}");
    match lock().map(|mut b| b.handle(command))? {
        Ok(outcome) => Some(outcome),
        Err(e) => {
            log::warn!("the session refused: {e:?}");
            None
        }
    }
}

/// The user said yes to what `prompt` asked. The session refuses it if what it
/// would run changed while the question was open.
pub fn confirm_native(prompt: &NativePrompt) {
    if let Some(Err(e)) = lock().map(|mut b| b.confirm_after_native(prompt)) {
        log::warn!("the session refused the yes: {e:?}");
    }
}

/// Every way out of the app ends here (the close button, Cmd+Q, Ctrl+C, a
/// signal): the session may defer it while a delete runs or warn first.
pub fn request_quit() {
    // Quit is never refused.
    let _ = lock().map(|mut b| b.handle(Command::Quit));
}

/// Whether the session has agreed to quit.
pub fn should_quit() -> bool {
    lock().is_some_and(|b| b.should_quit())
}

/// The last word, once: finishes running work and returns the summary to print.
pub fn finish(out: &mut dyn std::io::Write) {
    let Some(mut b) = lock() else { return };
    if b.busy() {
        let _ = writeln!(
            out,
            "MacCleanup: finishing the running work before quitting..."
        );
        let _ = out.flush();
    }
    let _ = writeln!(out, "{}", b.finish_for_exit());
    let _ = out.flush();
}
