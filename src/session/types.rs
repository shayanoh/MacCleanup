//! Plain data both front ends show.

use crate::targets::SectionKind;
use std::path::PathBuf;
use std::sync::Arc;

use crate::catalog::CommandSpec;
use crate::jobs::Phase;
use crate::safety::Safety;
use crate::scan::{Node, Row, Space};
use crate::usage::Usage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Explorer,
    Targets,
    /// Packages & runtimes: the same list as `Targets`, showing the other sections.
    Runtimes,
    /// Installed apps with their folders: the same list as `Targets`.
    Uninstall,
    /// Folders of apps that are gone: the same list as `Targets`.
    Leftovers,
    Docker,
    /// Local Time Machine snapshots.
    Snapshots,
    /// Looking inside a Docker image or volume (opened from the Docker page).
    DockerFiles,
    Holding,
    /// Duplicate files under one folder.
    Duplicates,
}

impl Screen {
    /// The screens that show the shared Caches & Projects style list.
    pub fn is_list(self) -> bool {
        matches!(
            self,
            Screen::Targets
                | Screen::Runtimes
                | Screen::Uninstall
                | Screen::Leftovers
                | Screen::Duplicates
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    /// Allocated bytes on disk (the default; this is what a delete frees).
    Disk,
    /// What deleting the entry frees right now (clone- and snapshot-aware).
    Frees,
    /// Logical size.
    Size,
    /// Newest modification time inside (most recent first).
    Modified,
    Name,
}

#[derive(Clone, Debug)]
pub struct ReviewItem {
    pub path: PathBuf,
    pub usage: Usage,
    pub safety: Safety,
    /// Outside home in a folder we cannot write to: moving it will ask for
    /// the password (through the system's own prompt).
    pub needs_admin: bool,
    /// Said under it: the user's own data (a browser profile). A review with
    /// one needs `y` to confirm.
    pub warn: Option<String>,
    /// What this path was when the review listed it (`elevate::identity_key`):
    /// the move refuses a different object at the same path.
    pub key: Option<String>,
}

/// A tool's own cleanup command in the review.
#[derive(Clone, Debug)]
pub struct ReviewCommand {
    pub id: String,
    pub tool: String,
    /// `pnpm store prune`
    pub line: String,
    pub spec: CommandSpec,
    /// The most it might free (what deleting its folder alone would).
    pub up_to: u64,
    /// The folder this command cleans (its numbers are refreshed afterwards).
    pub path: PathBuf,
    /// The command has a `--force` variant (uv's in-use check can be skipped).
    pub can_force: bool,
    /// The user chose the forced form for this run.
    pub force: bool,
    /// More commands of the same kind that run right after this one and are
    /// shown as part of this row (`(id, spec)`): a bulk mark of fifty build
    /// cache records is one reviewable row, not fifty.
    pub group: Vec<(String, CommandSpec)>,
    /// What running it may disturb (the default Node, a pinned version).
    pub warn: Option<String>,
}

impl ReviewCommand {
    /// What will really run: the forced form if the user chose it.
    pub fn effective_spec(&self) -> CommandSpec {
        if self.force {
            self.spec.forced()
        } else {
            self.spec.clone()
        }
    }

    pub(crate) fn refresh_line(&mut self) {
        self.line = self.effective_spec().display();
    }
}

/// How one cleanup command ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutcome {
    pub line: String,
    pub ok: bool,
    /// Stopped by the user, or never started because of that.
    pub cancelled: bool,
    /// The last line the command printed.
    pub note: String,
    /// It failed (or stalled) waiting for a lock another process holds.
    pub lock_wait: bool,
}

#[derive(Clone, Debug)]
pub struct Review {
    pub items: Vec<ReviewItem>,
    /// Tool commands to run after the folders are moved.
    pub commands: Vec<ReviewCommand>,
    pub total: Usage,
    /// False while the set-wise numbers are still being worked out.
    pub space_ready: bool,
    /// Where the marked items' disk space would go: freed now, held by
    /// snapshots, or shared with clones and hard links that stay.
    pub space: Space,
    /// Things that stop it from running (Docker would refuse part of it);
    /// while there are any, confirming only explains them.
    pub problems: Vec<String>,
}

impl Review {
    /// Does confirming need an explicit `y` (Enter never confirms)? Tool
    /// commands cannot be undone, and a password prompt must not come as a
    /// surprise.
    pub fn needs_y(&self) -> bool {
        !self.commands.is_empty() || self.items.iter().any(|i| i.needs_admin || i.warn.is_some())
    }

    /// Lines of the review's scrolling list: one per folder, then the
    /// commands block (a blank line, a heading, and per command its line, its
    /// "via" line, and one more each for a warning and for a force hint).
    pub fn body_len(&self) -> usize {
        let commands = if self.commands.is_empty() {
            0
        } else {
            2 + self
                .commands
                .iter()
                .map(|c| 2 + usize::from(c.warn.is_some()) + usize::from(c.can_force))
                .sum::<usize>()
        };
        self.items.len() + commands
    }
}

#[derive(Clone, Debug)]
pub struct DeleteProgress {
    pub done: usize,
    pub total: usize,
    /// Bytes processed so far, and the expected grand total.
    pub usage: Usage,
    pub of: Usage,
    pub phase: Phase,
    pub current: PathBuf,
}

#[derive(Clone, Debug)]
pub struct FinishInfo {
    pub moved: Usage,
    pub emptied: Usage,
    pub free_before: u64,
    pub free_after: u64,
    pub failures: usize,
    /// Why the first item failed, if any did.
    pub first_failure: Option<String>,
    /// How each tool command ended (empty when none ran).
    pub commands: Vec<CommandOutcome>,
    /// Commands that failed on a lock and can be run again with `--force`.
    pub retry: Vec<ReviewCommand>,
    /// App tick when the finish screen opened (drives the count-up).
    pub started_tick: u64,
    /// What the Docker VM disk file took on the Mac before and after the
    /// Docker commands (allocated bytes); `None` when none ran.
    pub vm_disk: Option<(u64, u64)>,
    /// Config files that still mention what was removed (read-only hints).
    pub hints: Vec<String>,
}

/// What the quit warning tells the user is still waiting in ToBeDeleted.
#[derive(Clone, Debug)]
pub struct QuitWarning {
    pub count: usize,
    pub usage: Usage,
}

/// What a "delete for good" confirmation applies to.
#[derive(Clone, Debug)]
pub enum ForeverTarget {
    Item {
        id: String,
        name: String,
        usage: Usage,
    },
    All {
        count: usize,
        usage: Usage,
    },
}

/// A restore that needs the password: what the question names.
#[derive(Clone, Debug)]
pub struct RestoreTarget {
    pub id: String,
    pub name: String,
    pub original: PathBuf,
    pub from: PathBuf,
    pub uid: u32,
    pub gid: u32,
    pub usage: Usage,
}

/// How a confirmation was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    /// The default key (Enter) or button.
    DefaultKey,
    /// An act that only means "yes" (`y`).
    Explicit,
}

/// Names one dialog that was shown, so a late confirmation cannot reach
/// whatever replaced it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DialogId(pub(super) u64);

impl DialogId {
    /// The number a page carries; a wrong one is harmless, `confirm` compares it.
    pub fn raw(self) -> u64 {
        self.0
    }

    pub fn from_raw(raw: u64) -> DialogId {
        DialogId(raw)
    }
}

#[derive(Clone, Debug)]
pub enum Dialog {
    /// Quit was requested while ToBeDeleted still holds something.
    QuitWarning(QuitWarning),
    Review(Review),
    Irreversible(Review),
    ConfirmForever(ForeverTarget),
    /// The first update check of a run: what would be sent, and to whom.
    CheckUpdates {
        store: usize,
        feeds: usize,
    },
    /// Restoring a root-owned item asks for the password again.
    ConfirmRestore(RestoreTarget),
    Deleting(DeleteProgress),
    Finish(FinishInfo),
    Notice(String),
    /// The password prompt did not work out: the exact commands to run by hand.
    Manual(Manual),
}

/// The "run it yourself" dialog for items that need administrator rights.
#[derive(Clone, Debug)]
pub struct Manual {
    /// Why the automatic way did not work.
    pub reason: String,
    /// The commands, one per line.
    pub lines: Vec<String>,
    pub copied: bool,
    pub(crate) slots: Vec<crate::softdelete::Reserved>,
    /// The held item these commands restore (forgotten once they were run).
    pub(crate) restore: Option<String>,
}

/// A running tool command as the Working dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandStatus {
    /// How long the current command has run.
    pub elapsed: Option<std::time::Duration>,
    /// The last line it printed (uv says it is waiting for a lock there).
    pub last_line: String,
    /// The user asked it to stop.
    pub cancelling: bool,
}

/// Whether a path is in the selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkState {
    Unmarked,
    Marked,
    /// A folder above it is marked, so it goes with that one.
    Covered(PathBuf),
}

/// Another folder that shares data with the selected row.
#[derive(Clone, Debug)]
pub struct Holder {
    pub path: PathBuf,
    pub usage: Usage,
    pub state: MarkState,
}

/// Where the space of everything marked would go, as a set.
#[derive(Clone, Copy, Debug, Default)]
pub struct JointSpace {
    /// The marked folders and files only.
    pub base: Space,
    /// The same plus the folders behind marked tool commands.
    pub with_tools: Space,
    /// What the marks take from each list section on its own, indexed by the
    /// section's place in [`SectionKind::ALL`].
    pub sections: [Space; SectionKind::ALL.len()],
}

/// The order the explorer (and every screen like it) puts rows in: biggest
/// first for the size columns, A to Z for names; ties fall back to the rest.
pub fn cmp_rows(by: SortBy, a: &Row, b: &Row) -> std::cmp::Ordering {
    match by {
        SortBy::Disk => b
            .disk
            .cmp(&a.disk)
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.name.cmp(&b.name)),
        SortBy::Frees => b
            .frees
            .unwrap_or(0)
            .cmp(&a.frees.unwrap_or(0))
            .then_with(|| b.disk.cmp(&a.disk))
            .then_with(|| a.name.cmp(&b.name)),
        SortBy::Modified => b
            .mtime
            .cmp(&a.mtime)
            .then_with(|| b.disk.cmp(&a.disk))
            .then_with(|| a.name.cmp(&b.name)),
        SortBy::Size => b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)),
        SortBy::Name => a
            .name
            .to_string_lossy()
            .to_lowercase()
            .cmp(&b.name.to_string_lossy().to_lowercase()),
    }
}

/// What `Session::poll` (or an action) changed, for a front end to catch up.
#[derive(Clone)]
pub enum Change {
    /// This folder left the scan tree.
    Gone(PathBuf),
    /// This folder was scanned again: here is its new subtree.
    Replaced(Arc<Node>),
    /// Folder listings may differ.
    Rows,
    /// `targets` was replaced.
    List,
    /// ToBeDeleted was read again.
    Held,
    /// What Docker holds was read again.
    Docker,
    /// The snapshots were read again.
    Snapshots,
    /// Look up again what shares data with the selected row.
    Holders,
}

impl std::fmt::Debug for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Change::Gone(p) => write!(f, "Gone({p:?})"),
            Change::Replaced(n) => write!(f, "Replaced({:?})", n.path),
            Change::Rows => f.write_str("Rows"),
            Change::List => f.write_str("List"),
            Change::Held => f.write_str("Held"),
            Change::Docker => f.write_str("Docker"),
            Change::Snapshots => f.write_str("Snapshots"),
            Change::Holders => f.write_str("Holders"),
        }
    }
}

#[cfg(test)]
mod raw_id_tests {
    use super::*;

    #[test]
    fn dialog_id_round_trips_through_raw() {
        for n in [0, 1, 42, u64::MAX] {
            assert_eq!(DialogId::from_raw(n).raw(), n);
        }
        assert_eq!(DialogId::from_raw(7), DialogId(7));
    }
}
