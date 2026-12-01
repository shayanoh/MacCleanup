//! What the page is told. Plain data, serialised as JSON; nothing in it names
//! a path the page could send back (rows carry opaque ids).

use std::ffi::OsStr;

use serde::Serialize;

use crate::session::{Dialog, MarkState};

/// Everything the page needs to draw one frame.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Snapshot {
    /// Counts snapshots that differ from the one before.
    pub seq: u64,
    /// The page shown (only `"explorer"` for now).
    pub screen: &'static str,
    pub free_now: u64,
    pub notice: Option<String>,
    pub dialog: Option<DialogView>,
    pub explorer: ExplorerView,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DialogView {
    /// Commands about this dialog carry this number back.
    pub id: u64,
    pub kind: &'static str,
    /// Confirming needs an explicit act, not the default button.
    pub needs_y: bool,
    pub items: usize,
    pub commands: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExplorerView {
    pub path: String,
    pub can_go_up: bool,
    pub scanning: bool,
    /// How many rows the folder has; `rows` holds at most [`super::ROW_CAP`].
    pub total_rows: usize,
    pub rows: Vec<RowView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RowView {
    /// `"<epoch>:<index>"`; the only way the page can name this row.
    pub id: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub disk: u64,
    pub frees: Option<u64>,
    pub mtime: i64,
    pub mark: MarkView,
    /// A folder the scan has not started yet.
    pub queued: bool,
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

pub(super) fn dialog_view(dialog: &Dialog, id: u64) -> DialogView {
    let (kind, needs_y, items, commands) = match dialog {
        Dialog::QuitWarning(_) => ("quit_warning", true, 0, 0),
        Dialog::Review(r) => ("review", r.needs_y(), r.items.len(), r.commands.len()),
        Dialog::Irreversible(r) => ("irreversible", true, r.items.len(), r.commands.len()),
        Dialog::ConfirmForever(_) => ("confirm_forever", true, 0, 0),
        Dialog::Deleting(_) => ("deleting", false, 0, 0),
        Dialog::Finish(_) => ("finish", false, 0, 0),
        Dialog::Notice(_) => ("notice", false, 0, 0),
        Dialog::Manual(_) => ("manual", false, 0, 0),
    };
    DialogView {
        id,
        kind,
        needs_y,
        items,
        commands,
    }
}
