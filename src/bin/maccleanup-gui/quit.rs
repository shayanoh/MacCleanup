//! Every way out of the app (spec section 12). The close button, the menu's
//! Quit, Ctrl-C and the signals ask the session, which may defer or warn. The
//! Dock's Quit and `terminate:` cannot be cancelled: they are held in
//! `RunEvent::Exit` until no job runs.

use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use maccleanup::bridge::{Bridge, Command};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use tauri::{AppHandle, Runtime};

const LOOK_EVERY: Duration = Duration::from_millis(100);

/// A poisoned lock must not stop a quit from finishing the delete.
fn lock(bridge: &Mutex<Bridge>) -> MutexGuard<'_, Bridge> {
    bridge.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ask to quit. A running delete finishes first; items in ToBeDeleted bring up
/// the warning (a second ask quits).
pub fn request(bridge: &Mutex<Bridge>) {
    // Quit is never refused.
    let _ = lock(bridge).handle(Command::Quit);
}

/// Exit once the session says so, and let signals ask. Neither needs a page
/// that still works.
pub fn watch<R: Runtime>(app: AppHandle<R>, bridge: Arc<Mutex<Bridge>>) -> std::io::Result<()> {
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP])?;
    let asked = Arc::clone(&bridge);
    std::thread::spawn(move || {
        for _ in signals.forever() {
            request(&asked);
        }
    });
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(LOOK_EVERY);
            let quit = {
                let mut b = lock(&bridge);
                b.tick();
                b.should_quit()
            };
            if quit {
                app.exit(0);
                return;
            }
        }
    });
    Ok(())
}

/// The work of `RunEvent::Exit`, once. Nothing here may panic when the
/// terminal is gone, so no `println!`.
pub fn finish(bridge: &Mutex<Bridge>, done: &AtomicBool, out: &mut dyn Write) {
    if done.swap(true, Ordering::SeqCst) {
        return;
    }
    let mut b = lock(bridge);
    if b.busy() {
        let _ = writeln!(
            out,
            "MacCleanup: finishing the running work before quitting..."
        );
        let _ = out.flush();
    }
    let summary = b.finish_for_exit();
    let _ = writeln!(out, "{summary}");
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glue::tests::sandbox;

    #[test]
    fn finish_runs_once_and_a_dead_terminal_does_not_panic() {
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        }
        let (_dir, _home, shared) = sandbox();
        let done = AtomicBool::new(false);
        finish(&shared.bridge, &done, &mut Gone);
        let mut out = Vec::new();
        finish(&shared.bridge, &done, &mut out);
        assert!(out.is_empty(), "printed twice");
    }

    #[test]
    fn a_quit_request_with_nothing_held_sets_should_quit() {
        let (_dir, _home, shared) = sandbox();
        request(&shared.bridge);
        assert!(shared.bridge.lock().unwrap().should_quit());
    }
}
