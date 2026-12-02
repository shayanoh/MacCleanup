//! The Time Machine page as the page is told it. A snapshot is named by an
//! opaque id: no date the page sends reaches a command.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use serde::Serialize;

use super::snapshot::{WorkView, clean_text, page_size};
use super::{Bridge, CommandError, PageName};
use crate::session::Session;
use crate::snapshots::Snapshot as Taken;
use crate::snapshots::describe::{self, Cell, Marked};

/// What the Time Machine page shows, while it is shown.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TimeMachineView {
    /// Empty while the list is unread or could not be read.
    pub headline: String,
    /// What the scan's snapshot figure means, when there is one.
    pub also: Option<String>,
    /// Reading the list, or measuring.
    pub work: Option<WorkView>,
    pub free_now: u64,
    pub free_start: u64,
    /// Free space is still being watched after a delete.
    pub settling: bool,
    /// Time Machine snapshots, and how many are marked.
    pub count: usize,
    pub marked: usize,
    /// Time Machine's oldest first, then the system's.
    pub rows: Vec<SnapRowView>,
    /// Why there is no list.
    pub empty: Option<String>,
    pub failed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SnapRowView {
    /// The only way the page can name this snapshot.
    pub id: String,
    pub when: String,
    pub kind: &'static str,
    pub markable: bool,
    pub marked: bool,
    /// `"blank"`, `"not_measured"`, `"queued"`, `"waiting"`, `"measuring"`
    /// or `"measured"`.
    pub state: &'static str,
    /// The size cell's words.
    pub text: String,
}

fn snapshot_id(s: &Taken) -> String {
    let mut hasher = DefaultHasher::new();
    s.name.hash(&mut hasher);
    format!("s{:016x}", hasher.finish())
}

fn cell_view(cell: Cell) -> (&'static str, String) {
    match cell {
        Cell::Blank => ("blank", "-".into()),
        Cell::NotMeasured => ("not_measured", "not measured".into()),
        Cell::Queued => ("queued", "queued".into()),
        Cell::Waiting => ("waiting", "waiting".into()),
        Cell::Mounting => ("measuring", "mounting\u{2026}".into()),
        Cell::Measuring { files, bytes } => (
            "measuring",
            format!("{} files, {}", describe::count(files), page_size(bytes)),
        ),
        Cell::Measured(h) => ("measured", describe::held_range(&h, page_size)),
    }
}

/// `2 snapshots marked · measured X - Y added up, 1 not measured`.
pub(super) fn marked_note(m: &Marked) -> String {
    let n = m.items;
    let many = if n == 1 { "" } else { "s" };
    let known = match &m.measured {
        None => "not measured".to_string(),
        Some(range) if m.unmeasured == 0 => format!("measured {range} added up"),
        Some(range) => format!("measured {range} added up, {} not measured", m.unmeasured),
    };
    format!("{n} snapshot{many} marked \u{b7} {known}")
}

/// The snapshots among `ids`.
pub(super) fn marked_among(session: &Session, ids: &BTreeSet<String>) -> Option<Marked> {
    describe::marked_words(&session.snaps, ids, page_size)
}

impl Bridge {
    /// The page, if it is shown; the ids it hands out replace the last ones.
    pub(super) fn time_machine_view(&mut self) -> Option<TimeMachineView> {
        if self.page != PageName::TimeMachine {
            return None;
        }
        let s = &self.session;
        self.snap_table = s.snaps.items.clone();
        let rows: Vec<SnapRowView> = s
            .snaps
            .items
            .iter()
            .map(|snap| {
                let (state, text) = cell_view(describe::cell(&s.snaps, snap));
                SnapRowView {
                    id: snapshot_id(snap),
                    when: match &snap.date {
                        Some(date) => describe::when(date),
                        None => clean_text(&snap.name),
                    },
                    kind: describe::kind(snap),
                    markable: snap.date.is_some(),
                    marked: snap.id().is_some_and(|id| s.tool_marks.contains(&id)),
                    state,
                    text,
                }
            })
            .collect();
        let measuring = describe::measuring(&s.snaps, s.tick).map(|m| {
            let queued = match m.queued {
                0 => String::new(),
                n => format!(" \u{b7} {n} queued"),
            };
            format!(
                "measuring {} of {} \u{b7} {}{queued}",
                m.index + 1,
                m.of,
                crate::fmt::duration(Duration::from_secs(m.secs))
            )
        });
        let work = measuring
            .or_else(|| s.snaps.job.pending.then(|| "reading the snapshots".into()))
            .map(|phase| WorkView {
                phase,
                done: 0,
                total: 0,
            });
        let empty = describe::empty(&s.snaps);
        Some(TimeMachineView {
            headline: describe::headline(&s.snaps, page_size),
            also: describe::also_line(s.also_in_snapshots(), page_size),
            work,
            free_now: s.free_now,
            free_start: s.accounting.free_at_start(),
            settling: s.snaps.settle.active(s.tick),
            count: rows.iter().filter(|r| r.markable).count(),
            marked: rows.iter().filter(|r| r.marked).count(),
            rows,
            failed: empty.as_ref().is_some_and(|(_, failed)| *failed),
            empty: empty.map(|(words, _)| clean_text(&words)),
        })
    }

    /// The snapshot an id names, if the last view handed it out.
    fn resolve_snapshot(&self, id: &str) -> Result<Taken, CommandError> {
        self.snap_table
            .iter()
            .find(|s| snapshot_id(s) == id)
            .cloned()
            .ok_or(CommandError::UnknownRow)
    }

    pub(super) fn toggle_snapshot_row(&mut self, id: &str) -> Result<(), CommandError> {
        let snap = self.resolve_snapshot(id)?;
        // A system snapshot is refused in the session's notice.
        self.session.toggle_snapshot(&snap);
        Ok(())
    }

    fn on_time_machine(&self) -> Result<(), CommandError> {
        if self.page == PageName::TimeMachine {
            Ok(())
        } else {
            Err(CommandError::WrongPage)
        }
    }

    pub(super) fn mark_snapshots(&mut self, marked: bool) -> Result<(), CommandError> {
        self.on_time_machine()?;
        self.session.set_all_snapshots(marked);
        Ok(())
    }

    /// Measure one snapshot, or all of them.
    pub(super) fn measure_snapshot(&mut self, id: Option<&str>) -> Result<(), CommandError> {
        self.on_time_machine()?;
        let dates = match id {
            None => self.session.snaps.dates(),
            Some(id) => vec![self.resolve_snapshot(id)?.date.ok_or_else(|| {
                CommandError::Refused("only Time Machine snapshots are measured".into())
            })?],
        };
        self.session.measure(dates);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use super::super::dialogs::dialog_view;
    use super::super::*;
    use crate::catalog::command::FakeRunner;
    use crate::session::FinishInfo;
    use crate::snapshots::Held;
    use crate::testutil::session;

    const OLD: &str = "2026-11-06-020608";
    const NEW: &str = "2026-11-07-032842";

    fn page() -> (tempfile::TempDir, Bridge) {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let dates = format!("Snapshot dates for disk /:\n{NEW}\n{OLD}\n");
        s.runner = Arc::new(FakeRunner::new(&[]).answering(&[
            ("listlocalsnapshotdates", dates.as_str()),
            ("listSnapshots", "|   Name:        com.apple.bless.3D4C\n"),
        ]));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::TimeMachine,
        })
        .unwrap();
        until(&mut b, |s| {
            s.time_machine
                .as_ref()
                .is_some_and(|t| t.work.is_none() && !t.rows.is_empty())
        });
        (dir, b)
    }

    fn until(b: &mut Bridge, done: impl Fn(&Snapshot) -> bool) -> Snapshot {
        for _ in 0..4000 {
            let snap = b.snapshot();
            if done(&snap) {
                return snap;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never got there");
    }

    /// The view without taking in finished work, so a measurement stays running.
    fn view(b: &mut Bridge) -> TimeMachineView {
        b.time_machine_view().expect("time machine")
    }

    fn toggle(b: &mut Bridge, id: &str) -> Result<Outcome, CommandError> {
        b.handle(Command::ToggleMark {
            page: "time_machine".into(),
            id: id.into(),
        })
    }

    fn mark_first_two(b: &mut Bridge) {
        let rows = view(b).rows;
        toggle(b, &rows[0].id).unwrap();
        toggle(b, &rows[1].id).unwrap();
    }

    #[test]
    fn rows_are_oldest_first_and_the_systems_are_kept() {
        let (_d, mut b) = page();
        let snap = b.snapshot();
        assert!(snap.explorer.rows.is_empty());
        let t = snap.time_machine.expect("time machine");
        let rows: Vec<_> = t
            .rows
            .iter()
            .map(|r| (r.when.as_str(), r.markable))
            .collect();
        assert_eq!(
            rows,
            [
                ("2026-11-06 02:06:08", true),
                ("2026-11-07 03:28:42", true),
                ("com.apple.bless.3D4C", false),
            ]
        );
        assert_eq!((t.count, t.marked, t.failed), (2, 0, false));
        assert_eq!(t.rows[0].state, "not_measured");
        assert_eq!((t.rows[2].state, t.rows[2].kind), ("blank", "system, kept"));
        assert!(t.headline.starts_with("2 snapshots"), "{}", t.headline);
        toggle(&mut b, &t.rows[2].id).unwrap();
        assert!(b.session.tool_marks.is_empty());
        assert!(
            b.session
                .notice
                .as_deref()
                .unwrap()
                .contains("Only Time Machine")
        );
    }

    #[test]
    fn a_date_or_an_old_id_is_refused() {
        let (_d, mut b) = page();
        let first = view(&mut b).rows[0].id.clone();
        assert!(!first.contains(OLD), "{first}");
        let key = format!("snapshot:{OLD}");
        for bad in [OLD, key.as_str(), "", "s"] {
            assert_eq!(
                toggle(&mut b, bad),
                Err(CommandError::UnknownRow),
                "{bad:?}"
            );
            let r = b.handle(Command::Measure {
                id: Some(bad.into()),
            });
            assert_eq!(r, Err(CommandError::UnknownRow), "{bad:?}");
        }
        b.session.snaps.items.remove(0);
        view(&mut b);
        assert_eq!(toggle(&mut b, &first), Err(CommandError::UnknownRow));
        assert!(b.session.tool_marks.is_empty());
    }

    #[test]
    fn commands_of_this_page_are_refused_elsewhere() {
        let (_d, mut b) = page();
        let first = view(&mut b).rows[0].id.clone();
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        assert!(toggle(&mut b, &first).is_err());
        for c in [
            Command::MarkSnapshots { marked: true },
            Command::Measure { id: None },
        ] {
            assert_eq!(b.handle(c), Err(CommandError::WrongPage));
        }
        assert!(b.session.tool_marks.is_empty() && !b.session.snaps.measure.pending);
    }

    #[test]
    fn mark_snapshots_twice_stays_marked() {
        let (_d, mut b) = page();
        for _ in 0..2 {
            b.handle(Command::MarkSnapshots { marked: true }).unwrap();
        }
        let t = view(&mut b);
        assert_eq!(t.marked, 2);
        assert!(t.rows[0].marked && t.rows[1].marked && !t.rows[2].marked);
        b.handle(Command::MarkSnapshots { marked: false }).unwrap();
        assert_eq!(view(&mut b).marked, 0);
    }

    #[test]
    fn measuring_one_then_another_queues_it() {
        let (_d, mut b) = page();
        let rows = view(&mut b).rows;
        let measure = |b: &mut Bridge, id: Option<&str>| {
            b.handle(Command::Measure {
                id: id.map(str::to_string),
            })
        };
        measure(&mut b, Some(&rows[0].id)).unwrap();
        measure(&mut b, Some(&rows[1].id)).unwrap();
        let t = view(&mut b);
        assert_eq!(t.rows[0].state, "measuring");
        assert_eq!(t.rows[0].text, "mounting\u{2026}");
        assert_eq!(t.rows[1].state, "queued");
        let work = t.work.expect("work").phase;
        assert!(work.starts_with("measuring 1 of 1 \u{b7} "), "{work}");
        measure(&mut b, None).unwrap();
        assert!(b.session.notice.as_deref().unwrap().contains("Already"));
        assert!(measure(&mut b, Some(&rows[2].id)).is_err());
    }

    #[test]
    fn snapshot_figures_stay_apart_in_the_tray() {
        let (_d, mut b) = page();
        mark_first_two(&mut b);
        let tray = until(&mut b, |s| s.tray.frees.is_some()).tray;
        assert_eq!((tray.marked, tray.snapshots), (2, 2));
        assert_eq!((tray.frees, tray.up_to), (Some(0), 0));
        assert_eq!(tray.snapshot_gain.as_deref(), Some("not measured"));
        assert_eq!(
            tray.snapshot_note.as_deref(),
            Some("2 snapshots marked \u{b7} not measured")
        );
        b.session.snaps.sizes.insert(
            OLD.into(),
            Held {
                low: 2_100_000_000,
                high: 2_500_000_000,
            },
        );
        let tray = b.snapshot().tray;
        assert_eq!(tray.snapshot_gain.as_deref(), Some("\u{2265} 2.1 GB"));
        assert_eq!(
            tray.snapshot_note.as_deref(),
            Some("2 snapshots marked \u{b7} measured 2.1 GB - 2.5 GB added up, 1 not measured")
        );
        assert_eq!(tray.up_to, 0);
    }

    #[test]
    fn a_review_of_snapshots_says_what_each_holds_and_asks_natively() {
        let (_d, mut b) = page();
        mark_first_two(&mut b);
        b.session.snaps.sizes.insert(
            OLD.into(),
            Held {
                low: 1_000_000,
                high: 1_200_000,
            },
        );
        b.handle(Command::OpenReview).unwrap();
        let dialog = b.snapshot().dialog.expect("review");
        let DialogBody::Review(r) = &dialog.body else {
            panic!("{:?}", dialog.body);
        };
        let figures: Vec<_> = r.commands.iter().map(|c| c.figure.as_deref()).collect();
        assert_eq!(
            figures,
            [
                Some("holds about 1.2 MB of its own"),
                Some("size not measured")
            ]
        );
        let s = r.snapshots.as_ref().expect("snapshot figure");
        assert_eq!((s.items, s.only), (2, true));
        assert_eq!(s.measured.as_deref(), Some("1.0 MB - 1.2 MB"));
        assert!(s.note.contains("added up"), "{}", s.note);
        b.session.report_commands_shown(b.session.dialog_id);
        let Ok(Outcome::AskNative(prompt)) = b.handle(Command::Confirm { dialog: dialog.id })
        else {
            panic!("no native question");
        };
        assert!(
            prompt
                .body
                .contains(&format!("tmutil deletelocalsnapshots {OLD}")),
            "{}",
            prompt.body
        );
    }

    #[test]
    fn a_finish_follows_free_space_while_it_settles() {
        let (_d, mut b) = page();
        b.session.open_dialog(Dialog::Finish(FinishInfo {
            moved: Usage::default(),
            emptied: Usage::default(),
            free_before: 10,
            free_after: 11,
            failures: 0,
            first_failure: None,
            commands: Vec::new(),
            retry: Vec::new(),
            started_tick: 0,
            vm_disk: None,
        }));
        let shown =
            |b: &Bridge| match dialog_view(b.session.dialog.as_ref().unwrap(), &b.session).body {
                DialogBody::Finish {
                    free_after,
                    settling,
                    ..
                } => (free_after, settling),
                other => panic!("{other:?}"),
            };
        b.session.free_now = 500;
        assert_eq!(shown(&b), (500, false));
        let tick = b.session.tick;
        b.session.snaps.settle.start(tick, 500);
        b.session.free_now = 900;
        assert_eq!(shown(&b), (900, true));
        assert!(view(&mut b).settling);
    }

    #[test]
    fn rescan_reads_the_list_again() {
        let (_d, mut b) = page();
        b.handle(Command::Rescan { all: true }).unwrap();
        assert!(b.session.snaps.job.pending);
        assert!(b.session.scanner.is_idle(), "the disk was not rescanned");
    }
}
