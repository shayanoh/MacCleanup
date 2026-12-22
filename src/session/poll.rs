//! One step of everything that runs in the background.

use std::time::{Duration, Instant};

use super::*;

/// How long a notice stays on screen.
const NOTICE: Duration = Duration::from_secs(5);

impl Session {
    /// Call every 50 ms. Takes in finished work and says what changed, in the
    /// order it happened.
    pub fn poll(&mut self) -> Vec<Change> {
        self.tick += 1;
        self.poll_job();
        self.poll_restore();
        self.poll_commands();
        if self.tick.is_multiple_of(20) {
            self.refresh_free();
        }
        self.poll_discovery();
        self.poll_extras();
        self.poll_dups();
        self.poll_updates();
        self.poll_apps();
        self.poll_temp();
        self.process_refresh();
        self.expire_notice();
        self.poll_home();
        if self.poll_targets() {
            self.changes.push(Change::List);
        }
        if self.poll_docker() {
            self.changes.push(Change::Docker);
        }
        if self.poll_snapshots() {
            self.changes.push(Change::Snapshots);
        }
        if self.set_space.poll() || !self.set_space.pending {
            // A review opened while the numbers were being worked out.
            if let (Some(Dialog::Review(r)), Some(j)) = (&mut self.dialog, self.set_space.value)
                && !r.space_ready
                && !self.set_space.pending
            {
                r.space = j.base;
                r.space_ready = true;
            }
        }
        self.holders.poll();
        if self.scanner.is_idle() && !self.set_exact && !self.set_space.pending {
            // The scan finished since the numbers were worked out: redo them.
            self.marks_changed();
            self.holders_key = None;
            self.changes.push(Change::Holders);
        }
        if self.screen_shown.is_list() {
            let idle = self.scanner.is_idle();
            if (!idle && self.tick.is_multiple_of(10)) || (idle && !self.targets_synced) {
                self.rebuild_targets();
            }
        }
        self.take_changes()
    }

    /// A notice stays for [`NOTICE`], then makes room again.
    fn expire_notice(&mut self) {
        let Some(text) = &self.notice else {
            self.notice_shown = None;
            return;
        };
        match &self.notice_shown {
            Some((shown, since)) if shown == text => {
                if since.elapsed() >= NOTICE {
                    self.notice = None;
                    self.notice_shown = None;
                }
            }
            _ => self.notice_shown = Some((text.clone(), Instant::now())),
        }
    }
}
