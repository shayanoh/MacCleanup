//! What the page is told. Plain data, serialised as JSON; nothing in it names
//! a path the page could send back (rows carry opaque ids).

use std::ffi::OsStr;

use serde::Serialize;

use super::browse::BrowseView;
use super::dialogs::DialogView;
use super::docker::DockerPageView;
use super::home::HomeView;
use super::lists::ListView;
use super::timemachine::TimeMachineView;
use crate::session::MarkState;

/// Everything the page needs to draw one frame.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Snapshot {
    /// Counts snapshots that differ from the one before.
    pub seq: u64,
    /// The page shown: `"home"`, `"explorer"`, `"tobedeleted"`,
    /// `"time_machine"`, `"docker"` or a list page.
    pub screen: &'static str,
    /// False with `--no-animation`.
    pub animate: bool,
    pub free_now: u64,
    pub notice: Option<String>,
    pub dialog: Option<DialogView>,
    pub status: StatusView,
    pub explorer: ExplorerView,
    /// Only on one of the four list pages.
    pub list: Option<ListView>,
    /// Only on the Docker page.
    pub docker: Option<DockerPageView>,
    /// The Docker page's file browser, in place of `docker` while open.
    pub browse: Option<BrowseView>,
    /// Only on Home.
    pub home: Option<HomeView>,
    /// Only on the Time Machine page.
    pub time_machine: Option<TimeMachineView>,
    pub tray: TrayView,
    pub gauge: GaugeView,
    pub held: HeldView,
}

/// The selection, as the tray shows it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TrayView {
    pub marked: usize,
    /// What deleting everything marked frees; `None` while it is worked out.
    pub frees: Option<u64>,
    /// What the marked tool commands might add on top (an upper bound).
    pub up_to: u64,
    /// Marked Docker removals, and what they free inside Docker (never part
    /// of `frees`).
    pub docker: usize,
    pub docker_frees: Option<u64>,
    /// The VM-disk trim is marked: the most it can give back to the Mac.
    pub trim: Option<u64>,
    /// Marked snapshots. What they would free is never part of `frees`: the
    /// figure is a floor in words (`≥ 2.1 GB` or `not measured`).
    pub snapshots: usize,
    pub snapshot_gain: Option<String>,
    pub snapshot_note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GaugeView {
    pub total: u64,
    pub free_now: u64,
    pub free_start: u64,
    /// What waits in ToBeDeleted.
    pub pending: u64,
}

/// What waits in ToBeDeleted.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HeldView {
    pub items: Vec<HeldItemView>,
    pub disk: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HeldItemView {
    pub id: String,
    pub name: String,
    pub original: String,
    pub size: u64,
    pub disk: u64,
    pub deleted_at: u64,
}

/// What is going on behind the page.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct StatusView {
    pub scanning: bool,
    /// Files counted by the scan so far.
    pub files: u64,
    pub tools: Option<WorkView>,
    pub apps: Option<WorkView>,
    pub building: Option<WorkView>,
    pub fda_missing: bool,
    /// Set when the scan root is not the home folder.
    pub root_note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct WorkView {
    pub phase: String,
    pub done: usize,
    /// 0 when the number of steps is not known.
    pub total: usize,
}

impl WorkView {
    pub(super) fn of(work: &crate::bg::Work, fallback: &str) -> WorkView {
        let s = work.snapshot();
        let phase = if s.phase.is_empty() {
            fallback
        } else {
            &s.phase
        };
        WorkView {
            phase: clean_text(phase),
            done: s.done.min(s.total),
            total: s.total,
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExplorerView {
    /// `"name"`, `"size"`, `"disk"`, `"frees"` or `"modified"`.
    pub sort: &'static str,
    pub reversed: bool,
    pub filter: String,
    pub path: String,
    pub can_go_up: bool,
    pub scanning: bool,
    /// How many rows the folder has; `rows` holds at most [`super::ROW_CAP`].
    pub total_rows: usize,
    pub rows: Vec<RowView>,
    /// A row another page asked the Explorer to select.
    pub focus: Option<Focus>,
    /// The list page this was opened from, to offer the way back.
    pub back: Option<&'static str>,
    /// Where the space of the inspected row would go, while it is listed.
    pub detail: Option<ExplorerDetail>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExplorerDetail {
    /// The row's [`RowView::key`].
    pub key: String,
    pub frees_now: u64,
    pub snapshots: u64,
    pub shared_outside: u64,
    pub shared_inside: u64,
    pub saved: u64,
    /// False while the folder is still being scanned.
    pub complete: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Focus {
    /// The row's [`RowView::key`].
    pub key: String,
    /// Grows with each request, so the page applies each once.
    pub seq: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RowView {
    /// `"<epoch>:<index>"`; the only way the page can name this row.
    pub id: String,
    /// Names this row for the page's own selection and hover: unlike `id` it
    /// survives a relist, unlike `name` no two rows of a folder share it.
    pub key: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub disk: u64,
    pub frees: Option<u64>,
    pub mtime: i64,
    pub mark: MarkView,
    /// A folder the scan has not started yet.
    pub queued: bool,
    /// A folder being counted now, with the files counted so far.
    pub scanning: Option<u64>,
    /// `"safe"`, `"caution"` or `"guard"`; the page never decides this.
    pub safety: &'static str,
    /// A folder's largest sub-folders, for the nested treemap.
    pub kids: Vec<KidView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct KidView {
    pub name: String,
    pub disk: u64,
    pub safety: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MarkView {
    Unmarked,
    Marked,
    /// A folder above it is marked, so it goes with that one.
    Covered,
}

impl From<&MarkState> for MarkView {
    fn from(m: &MarkState) -> MarkView {
        match m {
            MarkState::Unmarked => MarkView::Unmarked,
            MarkState::Marked => MarkView::Marked,
            MarkState::Covered(_) => MarkView::Covered,
        }
    }
}

/// A size as the page's `humanSize` writes it, for figures inside sentences.
pub fn page_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let decimals = usize::from(unit > 0 && value < 100.0);
    format!("{value:.decimals$} {}", UNITS[unit])
}

/// A row key from the raw path, so names that clean alike stay apart.
pub fn row_key(path: &std::path::Path) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(path, &mut hasher);
    format!("{:016x}", std::hash::Hasher::finish(&hasher))
}

/// [`clean_name`] for text that is already a `str`.
pub fn clean_text(text: &str) -> String {
    clean_name(OsStr::new(text))
}

/// A file name that is safe to show: control characters, text-direction
/// overrides (which can make a name read backwards) and bytes that are not
/// UTF-8 become U+FFFD. (The page also never inserts names as markup.)
// shortcut: the terminal app's `ui::clean` is a second copy with another
// replacement character; merge them if the rules must change again.
pub fn clean_name(name: &OsStr) -> String {
    name.to_string_lossy()
        .chars()
        .map(|c| {
            let bidi = matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || bidi { '\u{fffd}' } else { c }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_in_sentences_read_as_the_pages_columns_do() {
        for (bytes, words) in [
            (0, "0 B"),
            (999, "999 B"),
            (1_000, "1.0 KB"),
            (99_940_000, "99.9 MB"),
            (910_000_000, "910 MB"),
            (42_700_000_000, "42.7 GB"),
        ] {
            assert_eq!(super::page_size(bytes), words);
        }
    }
}
