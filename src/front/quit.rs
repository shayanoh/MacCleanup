//! Signals ask to quit the way the close button does (the old terminal app
//! and the Tauri shell did the same): the session decides. Two cases it
//! cannot decide: a terminal that went away (SIGHUP), and a front end whose
//! loop is stuck and never sees the request.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// How long the update loop may be silent after a quit was asked before the
/// process ends without it.
const STUCK_AFTER: Duration = Duration::from_millis(1500);

fn since_start() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

static LAST_BEAT: AtomicU64 = AtomicU64::new(0);

/// The update loop calls this every tick: proof that the front end turns.
pub fn beat() {
    LAST_BEAT.store(since_start(), Ordering::Relaxed);
}

fn silent_for(span: Duration) -> bool {
    since_start().saturating_sub(LAST_BEAT.load(Ordering::Relaxed)) >= span.as_millis() as u64
}

/// The terminal is gone (or the loop cannot act): nobody can be asked and
/// there is nothing to draw on. Running work still ends the way a quit that
/// cannot be cancelled ends it (a delete is never cut half-way), then the
/// process goes, with the status a hang-up gives.
fn hang_up() -> ! {
    super::session::finish(&mut std::io::sink());
    super::tui::restore();
    std::process::exit(129)
}

/// Starts a thread that turns SIGINT and SIGTERM into quit requests, and
/// SIGHUP into [`hang_up`].
pub fn watch_signals() -> std::io::Result<()> {
    let mut signals = Signals::new([SIGINT, SIGTERM, SIGHUP])?;
    beat();
    std::thread::spawn(move || {
        for signal in signals.forever() {
            if signal == SIGHUP {
                hang_up();
            }
            super::session::request_quit();
            // A loop that is stuck (a terminal that vanished leaves crossterm
            // spinning in a read that never ends) cannot act on the request.
            std::thread::spawn(|| {
                std::thread::sleep(STUCK_AFTER);
                if silent_for(STUCK_AFTER) {
                    hang_up();
                }
            });
        }
    });
    Ok(())
}
