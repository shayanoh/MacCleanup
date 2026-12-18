//! Signals ask to quit the way the close button does (the old terminal app
//! and the Tauri shell did the same): the session decides.

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// Starts a thread that turns SIGINT, SIGTERM and SIGHUP into quit requests.
pub fn watch_signals() -> std::io::Result<()> {
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP])?;
    std::thread::spawn(move || {
        for _ in signals.forever() {
            super::session::request_quit();
        }
    });
    Ok(())
}
