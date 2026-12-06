//! What both front ends say about Time Machine snapshots. Sizes are worded by
//! the caller's [`SizeWords`].
//!
//! Two figures that must never be mixed up: the bytes of files that exist now
//! and are also in a snapshot (deleting the snapshot does not free them), and
//! a measured snapshot's own data (what deleting that one alone frees).

use std::collections::BTreeSet;

use super::{Held, Snapshot};
use crate::fmt::SizeWords;
use crate::session::{SnapState, is_snapshot_id};

/// `2026-11-07-032842` shown as `2026-11-07 03:28:42`.
pub fn when(date: &str) -> String {
    match date.split('-').collect::<Vec<_>>().as_slice() {
        [y, m, d, t] if t.len() == 6 && t.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{y}-{m}-{d} {}:{}:{}", &t[0..2], &t[2..4], &t[4..6])
        }
        _ => date.to_string(),
    }
}

/// `730 MB - 1.2 GB`, or one size when both ends read the same.
pub fn held_range(h: &Held, size: SizeWords) -> String {
    let (lo, hi) = (size(h.low), size(h.high));
    if lo == hi { lo } else { format!("{lo} - {hi}") }
}

/// `950`, `12k`, `3.1M`: a file count in a few characters.
pub fn count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{}k", n / 1_000),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

pub fn kind(s: &Snapshot) -> &'static str {
    if s.date.is_some() {
        "Time Machine"
    } else {
        "system, kept"
    }
}

/// What a snapshot's size cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// A system snapshot: never measured.
    Blank,
    NotMeasured,
    Queued,
    /// In the running measurement, not reached yet.
    Waiting,
    /// Being measured, nothing walked yet.
    Mounting,
    Measuring {
        files: u64,
        bytes: u64,
    },
    Measured(Held),
}

pub fn cell(state: &SnapState, s: &Snapshot) -> Cell {
    let Some(date) = &s.date else {
        return Cell::Blank;
    };
    if state.queue.contains(date) {
        return Cell::Queued;
    }
    if state.measuring.contains(date) {
        let (index, _) = state.progress.position();
        if state.measuring.get(index as usize) != Some(date) {
            return Cell::Waiting;
        }
        return match state.progress.files() {
            0 => Cell::Mounting,
            files => Cell::Measuring {
                files,
                bytes: state.progress.held().low,
            },
        };
    }
    state
        .sizes
        .get(date)
        .map_or(Cell::NotMeasured, |h| Cell::Measured(*h))
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "snapshot" } else { "snapshots" }
}

/// What deleting the snapshots gives back, as far as it is known. Adding
/// measured ones up is a floor: data two of them share is in neither.
pub fn headline(state: &SnapState, size: SizeWords) -> String {
    let all = state.dates().len();
    if all == 0 {
        // Not read yet, or the listing failed: nothing can be claimed.
        return if state.loaded && state.error.is_none() {
            "no Time Machine snapshot".to_string()
        } else {
            String::new()
        };
    }
    let (sum, measured) = state.measured_total();
    if measured == 0 {
        return format!(
            "{all} {} \u{b7} what deleting them frees is not measured yet",
            plural(all)
        );
    }
    if all == 1 {
        return format!(
            "1 snapshot \u{b7} deleting it frees about {}",
            held_range(&sum, size)
        );
    }
    format!(
        "measured {measured} of {all}: about {} added up; deleting them can free more (data two share is in neither)",
        held_range(&sum, size)
    )
}

/// What the scan's snapshot figure means. `bytes` is
/// `Session::also_in_snapshots`.
pub fn also_line(bytes: u64, size: SizeWords) -> Option<String> {
    (bytes > 0).then(|| {
        format!(
            "{} of your files are also in snapshots: deleting those files frees nothing until the snapshots are gone",
            size(bytes)
        )
    })
}

/// How the running measurement is getting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measuring {
    /// From 0.
    pub index: u64,
    pub of: u64,
    pub files: u64,
    pub bytes: u64,
    pub secs: u64,
    pub queued: usize,
}

pub fn measuring(state: &SnapState, tick: u64) -> Option<Measuring> {
    state.measure.pending.then(|| {
        let (index, of) = state.progress.position();
        Measuring {
            index,
            of: of.max(1),
            files: state.progress.files(),
            bytes: state.progress.held().low,
            secs: tick.saturating_sub(state.started_tick) / 20,
            queued: state.queue.len(),
        }
    })
}

/// Why there is no list: the words, and whether they report a failure.
pub fn empty(state: &SnapState) -> Option<(String, bool)> {
    if !state.items.is_empty() {
        return None;
    }
    Some(match (&state.error, state.loaded) {
        (Some(e), _) => (e.clone(), true),
        (None, true) => (
            "No local snapshots. macOS makes them hourly while Time Machine is on.".to_string(),
            false,
        ),
        (None, false) => ("Reading the snapshots...".to_string(), false),
    })
}

/// The marked snapshots, for a selection summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub items: usize,
    /// The measured ones added up, as a range.
    pub measured: Option<String>,
    /// The low end of that sum: a floor of what deleting them frees.
    pub low: u64,
    pub unmeasured: usize,
}

pub fn marked_words(state: &SnapState, ids: &BTreeSet<String>, size: SizeWords) -> Option<Marked> {
    // The delete-all command stands for every listed Time Machine snapshot.
    let dates: Vec<&str> = if ids.contains(crate::snapshots::ALL_ID) {
        state
            .items
            .iter()
            .filter_map(|s| s.date.as_deref())
            .collect()
    } else {
        ids.iter()
            .filter(|id| is_snapshot_id(id))
            .filter_map(|id| id.strip_prefix("snapshot:"))
            .collect()
    };
    if dates.is_empty() {
        return None;
    }
    let held: Vec<&Held> = dates.iter().filter_map(|d| state.sizes.get(*d)).collect();
    let sum = held.iter().fold(Held::default(), |a, h| Held {
        low: a.low + h.low,
        high: a.high + h.high,
    });
    Some(Marked {
        items: dates.len(),
        measured: (!held.is_empty()).then(|| held_range(&sum, size)),
        low: sum.low,
        unmeasured: dates.len() - held.len(),
    })
}

/// What a review says beside the command that deletes snapshot `id`; `None`
/// when `id` is not a snapshot's.
pub fn command_figure(state: &SnapState, id: &str, size: SizeWords) -> Option<String> {
    if id == crate::snapshots::ALL_ID {
        let n = state.items.iter().filter(|s| s.id().is_some()).count();
        return Some(format!("all {n} listed now, and any taken since"));
    }
    let date = id
        .strip_prefix("snapshot:")
        .filter(|_| is_snapshot_id(id))?;
    Some(match state.sizes.get(date) {
        Some(h) => format!("holds about {} of its own", size(h.high)),
        None => "size not measured".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::Relaxed;

    use super::*;

    fn size(b: u64) -> String {
        format!("{b}B")
    }

    fn snap(date: &str) -> Snapshot {
        Snapshot {
            name: format!("com.apple.TimeMachine.{date}.local"),
            date: Some(date.to_string()),
        }
    }

    const A: &str = "2026-01-01-000000";
    const B: &str = "2026-01-02-000000";
    const C: &str = "2026-01-03-000000";

    fn state() -> SnapState {
        let mut s = SnapState::new();
        s.items = vec![snap(A), snap(B), snap(C)];
        s.items.push(Snapshot {
            name: "com.apple.bless.1".to_string(),
            date: None,
        });
        s.loaded = true;
        s
    }

    fn held(low: u64, high: u64) -> Held {
        Held { low, high }
    }

    #[test]
    fn the_headline_says_what_is_known() {
        let mut s = state();
        assert_eq!(
            headline(&s, size),
            "3 snapshots \u{b7} what deleting them frees is not measured yet"
        );
        s.sizes.insert(A.into(), held(100, 150));
        s.sizes.insert(B.into(), held(200, 200));
        assert_eq!(
            headline(&s, size),
            "measured 2 of 3: about 300B - 350B added up; deleting them can free more (data two share is in neither)"
        );
        s.sizes.clear();
        s.items.truncate(1);
        assert_eq!(
            headline(&s, size),
            "1 snapshot \u{b7} what deleting them frees is not measured yet"
        );
        s.items.clear();
        assert_eq!(headline(&s, size), "no Time Machine snapshot");
    }

    #[test]
    fn a_single_measured_snapshot_has_nothing_to_add_up() {
        let mut s = state();
        s.items.truncate(1);
        s.sizes.insert(A.into(), held(100, 150));
        assert_eq!(
            headline(&s, size),
            "1 snapshot \u{b7} deleting it frees about 100B - 150B"
        );
    }

    #[test]
    fn the_headline_claims_nothing_before_the_list_is_known() {
        let mut s = SnapState::new();
        assert_eq!(headline(&s, size), "");
        s.loaded = true;
        s.error = Some("boom".into());
        assert_eq!(headline(&s, size), "");
        s.error = None;
        assert_eq!(headline(&s, size), "no Time Machine snapshot");
    }

    #[test]
    fn the_also_line_is_only_there_with_something_to_say() {
        assert_eq!(also_line(0, size), None);
        assert_eq!(
            also_line(5, size).unwrap(),
            "5B of your files are also in snapshots: deleting those files frees nothing until the snapshots are gone"
        );
    }

    #[test]
    fn a_marked_command_says_what_the_snapshot_holds_of_its_own() {
        let mut s = state();
        s.sizes.insert(A.into(), held(100, 150));
        let say = |s: &SnapState, id: &str| command_figure(s, id, size);
        assert_eq!(
            say(&s, &format!("snapshot:{A}")).unwrap(),
            "holds about 150B of its own"
        );
        assert_eq!(
            say(&s, &format!("snapshot:{B}")).unwrap(),
            "size not measured"
        );
        assert_eq!(say(&s, "store"), None);
    }

    #[test]
    fn the_delete_all_command_says_how_many_and_that_later_ones_go_too() {
        let s = state();
        let n = s.items.iter().filter(|i| i.id().is_some()).count();
        assert_eq!(
            command_figure(&s, "snapshot:all", size).unwrap(),
            format!("all {n} listed now, and any taken since")
        );
    }

    #[test]
    fn the_delete_all_command_counts_every_listed_snapshot() {
        let mut s = state();
        s.sizes.insert(A.into(), held(100, 150));
        let ids: BTreeSet<String> = ["snapshot:all".to_string()].into();
        let m = marked_words(&s, &ids, size).unwrap();
        let n = s.items.iter().filter(|i| i.date.is_some()).count();
        assert_eq!((m.items, m.unmeasured, m.low), (n, n - 1, 100));
    }

    #[test]
    fn marked_snapshots_are_added_up_apart_from_unmeasured_ones() {
        let mut s = state();
        s.sizes.insert(A.into(), held(100, 150));
        let ids: BTreeSet<String> = [A, B]
            .iter()
            .map(|d| format!("snapshot:{d}"))
            .chain(["store".to_string()])
            .collect();
        let m = marked_words(&s, &ids, size).unwrap();
        assert_eq!((m.items, m.unmeasured, m.low), (2, 1, 100));
        assert_eq!(m.measured.as_deref(), Some("100B - 150B"));
        assert_eq!(marked_words(&s, &BTreeSet::new(), size), None);
    }

    #[test]
    fn each_row_is_in_one_state() {
        let mut s = state();
        let system = s.items[3].clone();
        assert_eq!(cell(&s, &system), Cell::Blank);
        assert_eq!(cell(&s, &snap(A)), Cell::NotMeasured);
        s.measuring = vec![A.into(), B.into()];
        s.queue = vec![C.into()];
        s.progress.start(0, 2);
        assert_eq!(cell(&s, &snap(A)), Cell::Mounting);
        assert_eq!(cell(&s, &snap(B)), Cell::Waiting);
        assert_eq!(cell(&s, &snap(C)), Cell::Queued);
        s.progress.files.store(12, Relaxed);
        s.progress.low.store(7, Relaxed);
        assert_eq!(
            cell(&s, &snap(A)),
            Cell::Measuring {
                files: 12,
                bytes: 7
            }
        );
        s.measuring.clear();
        s.queue.clear();
        s.sizes.insert(A.into(), held(1, 2));
        assert_eq!(cell(&s, &snap(A)), Cell::Measured(held(1, 2)));
    }

    #[test]
    fn words_for_dates_ranges_and_an_empty_list() {
        assert_eq!(when("2026-11-07-032842"), "2026-11-07 03:28:42");
        assert_eq!(when("junk"), "junk");
        assert_eq!(held_range(&held(5, 5), size), "5B");
        assert_eq!(held_range(&held(5, 9), size), "5B - 9B");
        assert_eq!(
            (count(950), count(12_000), count(3_100_000)),
            ("950".into(), "12k".into(), "3.1M".into())
        );
        let mut s = SnapState::new();
        assert_eq!(
            empty(&s),
            Some(("Reading the snapshots...".to_string(), false))
        );
        s.loaded = true;
        assert!(empty(&s).unwrap().0.starts_with("No local snapshots."));
        s.error = Some("boom".into());
        assert_eq!(empty(&s), Some(("boom".to_string(), true)));
        assert_eq!(empty(&state()), None);
    }
}
