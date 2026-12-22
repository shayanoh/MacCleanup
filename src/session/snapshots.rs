//! Time Machine snapshots: reading and measuring them on threads, marking
//! them, and the review commands that delete them. Free space is watched
//! after a delete (`Settle`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::*;
use crate::snapshots::{self, Held, Progress, Settle, Snapshot};

/// Is this key in the shared selection a snapshot's?
pub fn is_snapshot_id(id: &str) -> bool {
    id == snapshots::ALL_ID
        || id
            .strip_prefix("snapshot:")
            .is_some_and(snapshots::valid_date)
}

/// What a measuring job hands back: each date with its size or the reason it failed.
pub type Measured = Vec<(String, Result<Held, String>)>;

pub struct SnapState {
    pub job: Latest<Result<Vec<Snapshot>, String>>,
    pub items: Vec<Snapshot>,
    pub error: Option<String>,
    /// The first read has come back.
    pub loaded: bool,
    /// A reread was asked for while one was running.
    pub stale: bool,
    /// Estimated bytes each Time Machine snapshot holds, by date. Present
    /// only after the user measured it (a minute on a big disk).
    pub sizes: HashMap<String, Held>,
    pub measure: Latest<Measured>,
    pub cancel: Arc<AtomicBool>,
    pub measuring: Vec<String>,
    /// Dates asked for while a measurement ran; they run next, in order.
    pub queue: Vec<String>,
    /// The tick the running measurement began on (for its elapsed time).
    pub started_tick: u64,
    /// Files looked at and bytes found so far by the running measurement.
    pub progress: Arc<Progress>,
    pub settle: Settle,
}

impl SnapState {
    pub fn new() -> SnapState {
        SnapState {
            job: Latest::new(),
            items: Vec::new(),
            error: None,
            loaded: false,
            stale: false,
            sizes: HashMap::new(),
            measure: Latest::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            measuring: Vec::new(),
            queue: Vec::new(),
            started_tick: 0,
            progress: Progress::new(),
            settle: Settle::default(),
        }
    }

    /// The snapshot on list row `row`; `None` on the heading (row 0), which
    /// stands for all of them.
    pub fn at(&self, row: usize) -> Option<&Snapshot> {
        row.checked_sub(1).and_then(|i| self.items.get(i))
    }

    /// How many list rows there are: the heading and one per snapshot.
    pub fn rows(&self) -> usize {
        self.items.len() + 1
    }

    /// Sum of the sizes measured so far, and how many Time Machine snapshots
    /// they cover.
    pub fn measured_total(&self) -> (Held, usize) {
        // A measurement can land after its snapshot has gone.
        let listed = self.dates();
        listed
            .iter()
            .filter_map(|d| self.sizes.get(d))
            .fold((Held::default(), 0), |(a, n), h| {
                let sum = Held {
                    low: a.low + h.low,
                    high: a.high + h.high,
                };
                (sum, n + 1)
            })
    }

    pub fn dates(&self) -> Vec<String> {
        self.items.iter().filter_map(|s| s.date.clone()).collect()
    }
}

impl Default for SnapState {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    /// Read the snapshots on a thread (queued if one is already running).
    pub fn reload_snapshots(&mut self) {
        if self.snaps.job.pending {
            self.snaps.stale = true;
            return;
        }
        self.snaps.stale = false;
        let runner = Arc::clone(&self.runner);
        self.snaps.job.spawn(move || snapshots::load(&*runner));
    }

    /// Every tick: take in finished reads and measurements, and watch free
    /// space while it settles after a delete. `true`: the list was read again.
    pub fn poll_snapshots(&mut self) -> bool {
        let landed = self.snaps.job.poll();
        if landed {
            match self.snaps.job.value.clone() {
                Some(Ok(list)) => {
                    self.snaps.error = None;
                    self.snaps.items = list;
                    let dates = self.snaps.dates();
                    self.snaps.sizes.retain(|d, _| dates.contains(d));
                    self.snaps.queue.retain(|d| dates.contains(d));
                    // A mark of a snapshot that is gone cannot run.
                    self.tool_marks.retain(|id| {
                        !is_snapshot_id(id) || dates.iter().any(|d| id.ends_with(d.as_str()))
                    });
                    self.marks_changed();
                }
                Some(Err(e)) => {
                    self.snaps.items.clear();
                    self.snaps.error = Some(e);
                    // Nothing listed can be reviewed, so nothing stays marked.
                    self.tool_marks.retain(|id| !is_snapshot_id(id));
                    self.marks_changed();
                }
                None => {}
            }
            self.snaps.loaded = true;
        }
        if !self.snaps.job.pending && self.snaps.stale {
            self.reload_snapshots();
        }
        if self.snaps.measure.poll() {
            let done = self.snaps.measure.value.take().unwrap_or_default();
            self.snaps.measuring.clear();
            let mut failed = None;
            for (date, result) in done {
                match result {
                    Ok(bytes) => {
                        self.snaps.sizes.insert(date, bytes);
                    }
                    Err(e) => failed = Some(e),
                }
            }
            if let Some(e) = failed {
                self.notice = Some(format!("Could not measure: {e}"));
            }
            // What was asked for meanwhile runs next.
            if !self.snaps.queue.is_empty() {
                let next = std::mem::take(&mut self.snaps.queue);
                self.start_measure(next);
            }
        }
        if self.snaps.settle.active(self.tick) {
            if self.tick.is_multiple_of(5) {
                self.refresh_free();
            }
            self.snaps.settle.observe(self.tick, self.free_now);
        }
        landed
    }

    /// Mark or unmark one listed snapshot for deletion.
    pub fn toggle_snapshot(&mut self, snap: &Snapshot) {
        if !self.snaps.items.contains(snap) {
            return;
        }
        let Some(id) = snap.id() else {
            self.notice = Some("Only Time Machine snapshots can be deleted here".to_string());
            return;
        };
        if !self.tool_marks.remove(&id) {
            self.tool_marks.insert(id);
        }
        self.marks_changed();
    }

    /// `a`: mark every Time Machine snapshot, or unmark them all when they are.
    pub fn mark_all_snapshots(&mut self) {
        let all = self
            .snaps
            .items
            .iter()
            .filter_map(Snapshot::id)
            .all(|id| self.tool_marks.contains(&id));
        self.set_all_snapshots(!all);
    }

    /// Mark (or unmark) every Time Machine snapshot.
    pub fn set_all_snapshots(&mut self, marked: bool) {
        let ids: Vec<String> = self.snaps.items.iter().filter_map(Snapshot::id).collect();
        if ids.is_empty() {
            return;
        }
        if marked {
            self.tool_marks.extend(ids);
        } else {
            for id in &ids {
                self.tool_marks.remove(id);
            }
        }
        self.marks_changed();
    }

    /// Estimate what these snapshots would free (queued if one is running).
    pub fn measure(&mut self, dates: Vec<String>) {
        if dates.is_empty() {
            self.notice = Some("No Time Machine snapshot to measure".to_string());
            return;
        }
        let busy = self.snaps.measure.pending;
        let new: Vec<String> = dates
            .into_iter()
            .filter(|d| !self.snaps.measuring.contains(d) && !self.snaps.queue.contains(d))
            .collect();
        if new.is_empty() {
            self.notice = Some("Already measuring or queued".to_string());
        } else if busy {
            self.notice = Some(format!(
                "Queued {} snapshot(s): they run after the one being measured",
                new.len()
            ));
            self.snaps.queue.extend(new);
        } else {
            self.start_measure(new);
        }
    }

    /// Start measuring `dates`, one after the other, on a thread.
    pub(crate) fn start_measure(&mut self, dates: Vec<String>) {
        let runner = Arc::clone(&self.runner);
        let every = self.snaps.dates();
        let progress = Arc::clone(&self.snaps.progress);
        progress.start(0, dates.len() as u64);
        let cancel = Arc::new(AtomicBool::new(false));
        self.snaps.cancel = Arc::clone(&cancel);
        self.snaps.measuring = dates.clone();
        self.snaps.started_tick = self.tick;
        self.snaps.measure.spawn(move || {
            let of = dates.len() as u64;
            dates
                .into_iter()
                .enumerate()
                .map(|(i, d)| {
                    progress.start(i as u64, of);
                    let r = snapshots::measure(&*runner, &d, &every, &progress, &cancel);
                    (d, r)
                })
                .collect()
        });
    }

    /// The marked snapshots as review commands, oldest first.
    pub(crate) fn snap_review_commands(&self) -> Vec<ReviewCommand> {
        // Every listed Time Machine snapshot is marked (two or more): one
        // command takes them all, and says it also takes any made since the
        // list was read. With fewer marked, each goes by its date, so the
        // review lists exactly what runs.
        let listed: Vec<String> = self.snaps.items.iter().filter_map(Snapshot::id).collect();
        if listed.len() >= 2 && listed.iter().all(|id| self.tool_marks.contains(id)) {
            let spec = snapshots::delete_all_spec();
            return vec![ReviewCommand {
                id: snapshots::ALL_ID.to_string(),
                tool: "Time Machine".to_string(),
                line: spec.display(),
                spec,
                up_to: 0,
                path: PathBuf::new(),
                can_force: false,
                force: false,
                group: Vec::new(),
                warn: Some(
                    "Deletes every Time Machine snapshot on this disk, including any taken since this list was read"
                        .to_string(),
                ),
            }];
        }
        self.snaps
            .items
            .iter()
            .filter_map(|s| {
                let (id, date) = (s.id()?, s.date.as_deref()?);
                if !self.tool_marks.contains(&id) {
                    return None;
                }
                let spec = snapshots::delete_spec(date)?;
                Some(ReviewCommand {
                    id,
                    tool: "Time Machine".to_string(),
                    line: spec.display(),
                    spec,
                    up_to: self.snaps.sizes.get(date).map_or(0, |h| h.high),
                    path: PathBuf::new(),
                    can_force: false,
                    force: false,
                    group: Vec::new(),
                    warn: None,
                })
            })
            .collect()
    }

    /// Snapshot commands ran: read the list again and watch free space.
    pub(crate) fn snapshots_deleted(&mut self) {
        self.reload_snapshots();
        self.snaps.settle.start(self.tick, self.free_now);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::testutil::session;

    #[test]
    fn setting_all_snapshots_states_the_wanted_outcome() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.snaps.items = vec![crate::snapshots::Snapshot {
            name: "com.apple.TimeMachine.2026-01-01-000000.local".to_string(),
            date: Some("2026-01-01-000000".to_string()),
        }];
        s.tool_marks.insert("store".to_string());
        s.set_all_snapshots(true);
        s.set_all_snapshots(true);
        assert_eq!(s.tool_marks.len(), 2);
        s.set_all_snapshots(false);
        assert_eq!(s.tool_marks.iter().collect::<Vec<_>>(), ["store"]);
    }

    #[test]
    fn a_snapshot_that_is_gone_loses_its_mark() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.tool_marks
            .insert("snapshot:2026-01-01-000000".to_string());
        s.tool_marks.insert("store".to_string());
        s.snaps.job.spawn(|| Ok(Vec::new()));
        for _ in 0..24_000 {
            if s.poll_snapshots() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(s.snaps.loaded);
        assert_eq!(s.tool_marks.iter().collect::<Vec<_>>(), ["store"]);
    }

    const A: &str = "2026-01-01-000000";

    fn one(s: &mut crate::session::Session) {
        s.snaps.items = vec![crate::snapshots::Snapshot {
            name: format!("com.apple.TimeMachine.{A}.local"),
            date: Some(A.to_string()),
        }];
    }

    fn landed(s: &mut crate::session::Session) {
        for _ in 0..24_000 {
            if s.poll_snapshots() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the list did not land");
    }

    const B: &str = "2026-01-02-000000";

    fn two(s: &mut crate::session::Session) {
        let snap = |d: &str| crate::snapshots::Snapshot {
            name: format!("com.apple.TimeMachine.{d}.local"),
            date: Some(d.to_string()),
        };
        s.snaps.items = vec![
            snap(A),
            snap(B),
            // One of the system's: listed, never markable, not in the count.
            crate::snapshots::Snapshot {
                name: "com.apple.os.update-ABC".to_string(),
                date: None,
            },
        ];
    }

    #[test]
    fn all_snapshots_marked_are_one_command_that_says_it_takes_later_ones_too() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        two(&mut s);
        s.set_all_snapshots(true);
        let cmds = s.snap_review_commands();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].id, "snapshot:all");
        assert!(crate::session::is_snapshot_id(&cmds[0].id));
        assert_eq!(cmds[0].line, "tmutil deletelocalsnapshots /");
        assert!(cmds[0].group.is_empty());
        assert!(
            cmds[0]
                .warn
                .as_deref()
                .is_some_and(|w| w.contains("any taken since")),
            "{:?}",
            cmds[0].warn
        );
    }

    #[test]
    fn some_snapshots_marked_stay_one_command_each() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        two(&mut s);
        s.tool_marks.insert(format!("snapshot:{A}"));
        let cmds = s.snap_review_commands();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].line, format!("tmutil deletelocalsnapshots {A}"));
        assert_eq!(cmds[0].warn, None);
    }

    #[test]
    fn a_single_snapshot_is_deleted_by_its_date_even_when_all_are_marked() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        one(&mut s);
        s.set_all_snapshots(true);
        let cmds = s.snap_review_commands();
        assert_eq!(cmds[0].line, format!("tmutil deletelocalsnapshots {A}"));
    }

    #[test]
    fn a_measurement_of_a_snapshot_that_is_gone_is_not_counted() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        one(&mut s);
        let held = crate::snapshots::Held { low: 10, high: 20 };
        s.snaps.sizes.insert(A.to_string(), held);
        s.snaps.sizes.insert("2025-12-31-000000".to_string(), held);
        assert_eq!(s.snaps.measured_total(), (held, 1));
    }

    #[test]
    fn marks_go_when_the_list_cannot_be_read() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        one(&mut s);
        s.tool_marks.insert(format!("snapshot:{A}"));
        s.tool_marks.insert("store".to_string());
        s.snaps.job.spawn(|| Err("no tmutil".to_string()));
        landed(&mut s);
        assert_eq!(s.tool_marks.iter().collect::<Vec<_>>(), ["store"]);
    }

    #[test]
    fn what_a_snapshot_holds_is_not_added_to_the_exit_summary() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = std::sync::Arc::new(crate::catalog::command::FakeRunner::new(&[]));
        one(&mut s);
        s.snaps.sizes.insert(
            A.to_string(),
            crate::snapshots::Held {
                low: 1_000_000,
                high: 2_000_000,
            },
        );
        s.set_all_snapshots(true);
        s.open_review();
        let id = s.dialog_id;
        s.report_commands_shown(id);
        s.confirm(id, crate::session::Consent::Explicit);
        for _ in 0..24_000 {
            s.poll();
            if matches!(s.dialog, Some(crate::session::Dialog::Finish(_))) {
                let summary = s.accounting.summary(s.free_now).unwrap_or_default();
                assert!(!summary.contains("tool commands"), "{summary}");
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no finish");
    }
}
