//! The Time Machine page's list navigation on the App. The snapshots
//! themselves are `session::snapshots`.

use super::*;

impl App {
    /// Every tick: take in a finished read and keep the cursor on the list.
    pub(super) fn poll_snapshots(&mut self) {
        let first = !self.snaps.loaded;
        if !self.session.poll_snapshots() {
            return;
        }
        // The first read puts the cursor on the first snapshot, not the heading.
        if first && !self.snaps.items.is_empty() {
            self.snap_cursor = 1;
        }
        self.snap_cursor = self.snap_cursor.min(self.snaps.items.len());
    }

    /// Space: mark or unmark the selected snapshot (on the heading: all).
    pub(super) fn toggle_snapshot_mark(&mut self) {
        if self.snap_cursor == 0 {
            self.mark_all_snapshots();
        } else if let Some(snap) = self.snaps.at(self.snap_cursor).cloned() {
            self.toggle_snapshot(&snap);
        }
    }

    /// `m` / `M`: estimate what the selected (or every) snapshot would free.
    pub(super) fn measure_snapshots(&mut self, all: bool) {
        if self.screen != Screen::Snapshots {
            return;
        }
        let dates: Vec<String> = if all || self.snap_cursor == 0 {
            self.snaps.dates()
        } else {
            self.snaps
                .at(self.snap_cursor)
                .and_then(|s| s.date.clone())
                .into_iter()
                .collect()
        };
        self.measure(dates);
    }

    pub(super) fn snap_move(&mut self, delta: i64) {
        self.snap_cursor = step(self.snap_cursor, delta, self.snaps.rows());
    }

    pub(super) fn snap_click(&mut self, row: usize) {
        let idx = self.snap_offset + row;
        if idx < self.snaps.rows() {
            self.snap_cursor = idx;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;
    use crate::testutil::{Env, env, settle};

    const DATES: &str = "Snapshot dates for disk /:\n2026-11-07-032842\n2026-11-06-020608\n";
    const SYSTEM: &str = "|   Name:        com.apple.bless.3D4C\n";

    fn runner() -> Arc<FakeRunner> {
        Arc::new(
            FakeRunner::new(&[])
                .answering(&[("listlocalsnapshotdates", DATES), ("listSnapshots", SYSTEM)]),
        )
    }

    fn wait(app: &mut App) {
        for _ in 0..2000 {
            app.update(Action::Tick);
            if !app.snaps.job.pending && !app.snaps.stale {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("snapshot read did not finish");
    }

    fn loaded(fake: Arc<FakeRunner>) -> Env {
        let mut e = env(&[("a.txt", 10)]);
        e.app.runner = fake;
        e.app.update(Action::GoTo(Screen::Snapshots));
        wait(&mut e.app);
        e
    }

    #[test]
    fn snapshots_page_lists_what_the_runner_reports() {
        let e = loaded(runner());
        let names: Vec<_> = e.app.snaps.items.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "com.apple.TimeMachine.2026-11-06-020608.local",
                "com.apple.TimeMachine.2026-11-07-032842.local",
                "com.apple.bless.3D4C",
            ],
            "Time Machine's oldest first, then the system's"
        );
        assert!(e.app.snaps.error.is_none());
    }

    #[test]
    fn a_silent_tmutil_shows_an_error_and_no_rows() {
        let e = loaded(Arc::new(FakeRunner::new(&[])));
        assert!(e.app.snaps.items.is_empty());
        assert!(e.app.snaps.error.is_some());
    }

    #[test]
    fn space_marks_a_time_machine_snapshot_and_refuses_a_system_one() {
        let mut e = loaded(runner());
        e.app.update(Action::ToggleMark);
        assert!(e.app.tool_marks.contains("snapshot:2026-11-06-020608"));
        e.app.update(Action::ToggleMark);
        assert!(e.app.tool_marks.is_empty(), "again unmarks");
        e.app.snap_cursor = 3;
        e.app.update(Action::ToggleMark);
        assert!(e.app.tool_marks.is_empty());
        assert!(e.app.notice.as_deref().unwrap().contains("Time Machine"));
    }

    #[test]
    fn space_on_the_heading_marks_every_time_machine_snapshot() {
        let mut e = loaded(runner());
        assert_eq!(e.app.snap_cursor, 1, "the first read starts on a snapshot");
        e.app.update(Action::Up);
        assert_eq!(e.app.snap_cursor, 0, "the heading is the row above");
        e.app.update(Action::ToggleMark);
        assert_eq!(e.app.tool_marks.len(), 2, "never the system snapshot");
        e.app.update(Action::ToggleMark);
        assert!(e.app.tool_marks.is_empty(), "again unmarks all");
    }

    #[test]
    fn a_marks_all_then_unmarks_all() {
        let mut e = loaded(runner());
        e.app.update(Action::SnapMarkAll);
        assert_eq!(e.app.tool_marks.len(), 2, "never the system snapshot");
        e.app.update(Action::SnapMarkAll);
        assert!(e.app.tool_marks.is_empty());
    }

    #[test]
    fn review_deletes_marked_snapshots_oldest_first_and_rereads_afterwards() {
        let fake = runner();
        let mut e = loaded(fake.clone());
        e.app.update(Action::SnapMarkAll);
        e.app.update(Action::OpenReview);
        match &e.app.dialog {
            Some(crate::app::Dialog::Review(r)) => {
                let lines: Vec<_> = r.commands.iter().map(|c| c.line.as_str()).collect();
                assert_eq!(
                    lines,
                    [
                        "tmutil deletelocalsnapshots 2026-11-06-020608",
                        "tmutil deletelocalsnapshots 2026-11-07-032842"
                    ]
                );
            }
            other => panic!("expected a review: {other:?}"),
        }
        crate::testutil::show_review(&mut e.app);
        e.app.update(Action::Confirm);
        settle(&mut e.app);
        let ran: Vec<String> = fake
            .calls()
            .iter()
            .filter(|c| c.display().contains("deletelocalsnapshots"))
            .map(|c| c.display())
            .collect();
        assert_eq!(ran.len(), 2, "{ran:?}");
        assert!(e.app.tool_marks.is_empty());
        assert!(
            e.app.snaps.settle.active(e.app.tick),
            "free space is watched after a delete"
        );
    }

    #[test]
    fn a_mark_whose_snapshot_vanished_is_dropped_on_reread() {
        let mut e = loaded(runner());
        e.app
            .tool_marks
            .insert("snapshot:2020-01-01-000000".to_string());
        e.app.update(Action::Rescan);
        wait(&mut e.app);
        assert!(e.app.tool_marks.is_empty());
    }

    #[test]
    fn m_without_snapshots_only_says_so() {
        let mut e = loaded(Arc::new(FakeRunner::new(&[])));
        e.app.update(Action::SnapMeasure { all: false });
        assert!(e.app.notice.as_deref().unwrap().contains("No Time Machine"));
        assert!(!e.app.snaps.measure.pending);
    }

    #[test]
    fn m_while_measuring_queues_the_next_snapshot_and_runs_it_after() {
        let fake = Arc::new(
            FakeRunner::new(&[])
                .answering(&[
                    (
                        "listlocalsnapshotdates",
                        "2001-01-01-010101\n2001-01-01-020202",
                    ),
                    ("listSnapshots", ""),
                ])
                .slow(std::time::Duration::from_millis(300)),
        );
        let mut e = loaded(fake);
        e.app.update(Action::SnapMeasure { all: false });
        assert!(e.app.snaps.measure.pending);
        e.app.update(Action::Down);
        e.app.update(Action::SnapMeasure { all: false });
        assert_eq!(e.app.snaps.queue, ["2001-01-01-020202"]);
        assert!(e.app.notice.as_deref().unwrap().contains("Queued"));
        e.app.update(Action::SnapMeasure { all: false });
        assert!(e.app.notice.as_deref().unwrap().contains("Already"));
        for _ in 0..4000 {
            e.app.update(Action::Tick);
            if e.app.snaps.sizes.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            e.app.snaps.sizes.len(),
            2,
            "both measured, one after the other"
        );
        assert!(e.app.snaps.queue.is_empty());
    }

    #[test]
    fn the_digit_for_time_machine_is_its_menu_position() {
        let n = SIDEBAR
            .iter()
            .position(|s| s.label == "Time Machine")
            .unwrap()
            + 1;
        let mut e = env(&[("a.txt", 10)]);
        e.app.runner = runner();
        e.app.update(Action::Menu(n));
        assert_eq!(e.app.screen, Screen::Snapshots);
    }
}
