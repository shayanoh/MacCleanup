//! The seam between a `Session` and a web page. No window toolkit in here: it
//! turns the session into [`Snapshot`]s and accepts [`Command`]s that name
//! things only by ids the last snapshot handed out, so the page can neither
//! send a path nor reach a rule the session enforces.

mod snapshot;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use thiserror::Error;

use crate::scan::{Node, Row};
use crate::session::{Change, Consent, Dialog, DialogId, Session, SortBy, cmp_rows};
use crate::usage::Usage;

pub use snapshot::{DialogView, ExplorerView, MarkView, RowView, Snapshot, clean_name};

/// Rows sent per snapshot. (shortcut: the first rows only; windows over long
/// folders come with the real Explorer.)
pub const ROW_CAP: usize = 500;

/// The one page a snapshot shows so far.
const PAGE: &str = "explorer";

/// While the scan runs the listing is read again this often (the terminal app
/// does the same, every 10 ticks); once it is idle, only when something changed.
const RELIST_WHILE_SCANNING: Duration = Duration::from_millis(500);

/// What the page may ask for.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    OpenFolder {
        id: String,
    },
    Up,
    ToggleMark {
        page: String,
        id: String,
    },
    /// The page drew the last command of this dialog.
    CommandsShown {
        dialog: u64,
    },
    ToIrreversible {
        dialog: u64,
    },
    /// The page's yes button. A dialog that needs an explicit yes is not
    /// confirmed by this: the bridge answers [`Outcome::AskNative`] and the
    /// glue asks in a native dialog (the page cannot claim consent).
    Confirm {
        dialog: u64,
    },
    /// Review everything marked.
    OpenReview,
    /// Close the dialog (a running delete keeps going).
    Cancel,
    ToggleForce,
    RetryForced,
    ManualCopy,
    ManualRan,
    /// Every way out of the window ends here.
    Quit,
}

/// What a handled command asks of the glue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Ask in a native dialog; if the answer is yes, call
    /// [`Bridge::confirm_after_native`] with the same dialog.
    AskNative(NativePrompt),
}

/// The words of a native confirmation, built here so the page cannot write them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePrompt {
    pub dialog: u64,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommandError {
    #[error("that row is not in the last list")]
    UnknownRow,
    #[error("that command is for another page")]
    WrongPage,
    #[error("that dialog is not the one showing")]
    StaleDialog,
    #[error("{0}")]
    Refused(String),
}

/// A session and the page's view of it.
pub struct Bridge {
    session: Session,
    /// The folders from the scan root down to the one shown.
    stack: Vec<Arc<Node>>,
    sort: SortBy,
    /// The paths the last snapshot listed, in order, and which listing it was.
    table: Vec<PathBuf>,
    epoch: u64,
    seq: u64,
    last_json: Option<String>,
    /// The folder shown, listed and sorted, and when and how it was read.
    rows: Vec<Row>,
    listed_at: Option<Instant>,
    listed_idle: bool,
    /// Something happened that makes `rows` out of date.
    dirty: bool,
}

impl Bridge {
    pub fn new(mut session: Session) -> Bridge {
        session.show(crate::session::Screen::Explorer);
        let root = Arc::clone(&session.root);
        Bridge {
            session,
            stack: vec![root],
            sort: SortBy::Disk,
            table: Vec::new(),
            epoch: 0,
            seq: 0,
            last_json: None,
            rows: Vec::new(),
            listed_at: None,
            listed_idle: false,
            dirty: true,
        }
    }

    fn current(&self) -> &Arc<Node> {
        &self.stack[self.stack.len() - 1]
    }

    /// Take in finished background work and say what the page should show.
    pub fn snapshot(&mut self) -> Snapshot {
        let changes = self.session.poll();
        self.apply(changes);
        self.refresh_rows();
        let rows = &self.rows;
        let table: Vec<PathBuf> = rows.iter().take(ROW_CAP).map(|r| r.path.clone()).collect();
        // Ids stay valid while the listing does not change.
        if table != self.table {
            self.epoch += 1;
            self.table = table;
        }
        let views = rows
            .iter()
            .take(ROW_CAP)
            .enumerate()
            .map(|(i, r)| RowView {
                id: format!("{}:{i}", self.epoch),
                name: clean_name(&r.name),
                is_dir: r.is_dir,
                size: r.size,
                disk: r.disk,
                frees: r.frees,
                mtime: r.mtime,
                mark: (&self.session.mark_state(&r.path)).into(),
                queued: r.queued(),
            })
            .collect();
        Snapshot {
            seq: self.seq,
            screen: PAGE,
            free_now: self.session.free_now,
            notice: self.session.notice.clone(),
            dialog: self
                .session
                .dialog
                .as_ref()
                .map(|d| snapshot::dialog_view(d, self.session.dialog_id.raw())),
            explorer: ExplorerView {
                path: clean_name(self.current().path.as_os_str()),
                can_go_up: self.stack.len() > 1,
                scanning: !self.session.scanner.is_idle(),
                total_rows: rows.len(),
                rows: views,
            },
        }
    }

    /// Like [`snapshot`](Self::snapshot), but `None` when nothing the page
    /// shows changed since the last one returned.
    // shortcut: compares the whole JSON; use dirty flags if this shows in a profile.
    pub fn snapshot_if_changed(&mut self) -> Option<Snapshot> {
        let mut snap = self.snapshot();
        // `seq` counts changes, so it is not part of what is compared.
        snap.seq = 0;
        let json = serde_json::to_string(&snap).ok()?;
        if self.last_json.as_deref() == Some(json.as_str()) {
            return None;
        }
        self.last_json = Some(json);
        self.seq += 1;
        snap.seq = self.seq;
        Some(snap)
    }

    /// Run a command from the page. Nothing changes when it is refused.
    pub fn handle(&mut self, command: Command) -> Result<Outcome, CommandError> {
        // Like the terminal app: an old notice goes away with the next act.
        self.session.notice = None;
        if let Command::Confirm { dialog } = command {
            let id = self.dialog_named(dialog)?;
            if let Some(prompt) = self.native_prompt(id) {
                return Ok(Outcome::AskNative(prompt));
            }
            return if self.session.confirm(id, Consent::DefaultKey) {
                Ok(Outcome::Done)
            } else {
                Err(self.refused("that cannot be confirmed now"))
            };
        }
        self.apply_command(command).map(|()| Outcome::Done)
    }

    /// The native yes arrived: confirm the dialog if it is still the one asked
    /// about. The only place `Consent::Explicit` is given.
    pub fn confirm_after_native(&mut self, dialog: u64) -> Result<(), CommandError> {
        let id = self.dialog_named(dialog)?;
        if self.session.confirm(id, Consent::Explicit) {
            Ok(())
        } else {
            Err(self.refused("that needs the commands to be seen first"))
        }
    }

    /// Words for the native question when the dialog needs an explicit yes.
    fn native_prompt(&self, id: DialogId) -> Option<NativePrompt> {
        let (title, body) = match self.session.dialog.as_ref()? {
            Dialog::Review(r) if r.needs_y() => (
                "Run these commands?".to_string(),
                format!(
                    "{} folder(s) go to ToBeDeleted and {} command(s) run. Commands cannot be undone.",
                    r.items.len(),
                    r.commands.len()
                ),
            ),
            Dialog::Irreversible(r) => (
                "Delete for good?".to_string(),
                format!(
                    "{} item(s), {} on disk, are deleted now. This cannot be undone.",
                    r.items.len(),
                    crate::fmt::human_size(r.total.disk)
                ),
            ),
            Dialog::ConfirmForever(_) => (
                "Delete for good?".to_string(),
                "What is in ToBeDeleted is deleted now. This cannot be undone.".to_string(),
            ),
            Dialog::QuitWarning(w) => (
                "Quit and leave items in ToBeDeleted?".to_string(),
                format!(
                    "{} item(s), {}, are still waiting in ToBeDeleted.",
                    w.count,
                    crate::fmt::human_size(w.usage.disk)
                ),
            ),
            _ => return None,
        };
        Some(NativePrompt {
            dialog: id.raw(),
            title,
            body,
        })
    }

    fn apply_command(&mut self, command: Command) -> Result<(), CommandError> {
        match command {
            Command::OpenFolder { id } => {
                let path = self.resolve(&id)?;
                let node = self
                    .current()
                    .subdir(&path)
                    .ok_or_else(|| CommandError::Refused("that is not a folder".into()))?;
                self.stack.push(node);
                self.dirty = true;
                Ok(())
            }
            Command::Up => {
                if self.stack.len() > 1 {
                    self.stack.pop();
                    self.dirty = true;
                }
                Ok(())
            }
            Command::ToggleMark { page, id } => {
                if page != PAGE {
                    return Err(CommandError::WrongPage);
                }
                let path = self.resolve(&id)?;
                let row = self
                    .rows
                    .iter()
                    .find(|r| r.path == path)
                    .cloned()
                    .ok_or(CommandError::UnknownRow)?;
                let name = clean_name(&row.name);
                let usage = Usage::new(row.size, row.disk);
                if self.session.toggle_path(row.path, usage, &name) {
                    Ok(())
                } else {
                    Err(self.refused("that cannot be marked"))
                }
            }
            Command::CommandsShown { dialog } => {
                let id = self.dialog_named(dialog)?;
                self.session.report_commands_shown(id);
                Ok(())
            }
            Command::ToIrreversible { dialog } => {
                let id = self.dialog_named(dialog)?;
                self.session.to_irreversible(id);
                // Anything but the new question means the session said no
                // (the review's commands were not seen, or it was no review).
                if matches!(self.session.dialog, Some(Dialog::Irreversible(_))) {
                    Ok(())
                } else {
                    Err(self.refused("that needs the commands to be seen first"))
                }
            }
            Command::Confirm { .. } => unreachable!("handled in `handle`"),
            Command::OpenReview => {
                self.session.open_review();
                if matches!(self.session.dialog, Some(Dialog::Review(_))) {
                    Ok(())
                } else {
                    Err(self.refused("nothing marked"))
                }
            }
            Command::Cancel => {
                self.session.cancel();
                Ok(())
            }
            Command::ToggleForce => {
                self.session.toggle_force();
                Ok(())
            }
            Command::RetryForced => {
                if self.session.retry_forced() {
                    Ok(())
                } else {
                    Err(self.refused("nothing to retry"))
                }
            }
            Command::ManualCopy => {
                self.session.manual_copy();
                Ok(())
            }
            Command::ManualRan => {
                if self.session.manual_ran() {
                    self.dirty = true;
                    Ok(())
                } else {
                    Err(self.refused("no such dialog"))
                }
            }
            Command::Quit => {
                self.session.request_quit();
                Ok(())
            }
        }
    }

    /// The path a row id names, if the last snapshot handed it out.
    fn resolve(&self, id: &str) -> Result<PathBuf, CommandError> {
        let (epoch, index) = id.split_once(':').ok_or(CommandError::UnknownRow)?;
        let epoch: u64 = epoch.parse().map_err(|_| CommandError::UnknownRow)?;
        let index: usize = index.parse().map_err(|_| CommandError::UnknownRow)?;
        if epoch != self.epoch {
            return Err(CommandError::UnknownRow);
        }
        self.table
            .get(index)
            .cloned()
            .ok_or(CommandError::UnknownRow)
    }

    /// The id of the dialog showing, if the page named that one.
    fn dialog_named(&self, raw: u64) -> Result<DialogId, CommandError> {
        let id = DialogId::from_raw(raw);
        if self.session.dialog.is_some() && id == self.session.dialog_id {
            Ok(id)
        } else {
            Err(CommandError::StaleDialog)
        }
    }

    /// The session's own reason when it gave one.
    fn refused(&self, fallback: &str) -> CommandError {
        CommandError::Refused(
            self.session
                .notice
                .clone()
                .unwrap_or_else(|| fallback.to_string()),
        )
    }

    /// Read the folder shown again when it can have changed. Listing stats
    /// every entry, so it is not done on every snapshot (the lock is held).
    fn refresh_rows(&mut self) {
        let idle = self.session.scanner.is_idle();
        let due = self.dirty
            || self.listed_at.is_none()
            // The scan just finished: sizes and "frees" are exact now.
            || (idle && !self.listed_idle)
            || (!idle && self.listed_at.is_some_and(|t| t.elapsed() >= RELIST_WHILE_SCANNING));
        if !due {
            return;
        }
        let node = Arc::clone(self.current());
        let mut rows = self.session.scanner.list_children(&node);
        rows.sort_by(|a, b| cmp_rows(self.sort, a, b));
        self.session.update_marked_sizes(&rows);
        self.rows = rows;
        self.listed_at = Some(Instant::now());
        self.listed_idle = idle;
        self.dirty = false;
    }

    /// Keep the folder shown real when the tree under it changes.
    fn apply(&mut self, changes: Vec<Change>) {
        if !changes.is_empty() {
            self.dirty = true;
        }
        for change in changes {
            match change {
                // The folder (or one above it) was moved away.
                Change::Gone(path) => {
                    if let Some(i) = self.stack.iter().position(|n| n.path == path) {
                        self.stack.truncate(i.max(1));
                    }
                }
                // The subtree was scanned again: look at the new one.
                Change::Replaced(fresh) => {
                    if let Some(i) = self.stack.iter().position(|n| n.path == fresh.path) {
                        self.stack[i] = fresh;
                        self.stack.truncate(i + 1);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::MarkState;
    use crate::testutil::session;

    fn bridge(files: &[&str]) -> (tempfile::TempDir, PathBuf, Bridge) {
        let (dir, home, s) = session(files);
        (dir, home, Bridge::new(s))
    }

    fn id_of(snap: &Snapshot, name: &str) -> String {
        snap.explorer
            .rows
            .iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no row {name}"))
            .id
            .clone()
    }

    fn mark(b: &mut Bridge, name: &str) {
        let snap = b.snapshot();
        let id = id_of(&snap, name);
        b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id,
        })
        .unwrap();
    }

    #[test]
    fn snapshot_lists_the_folder_with_opaque_ids() {
        let (_d, _home, mut b) = bridge(&["a.txt", "dir/b.txt"]);
        let snap = b.snapshot();
        let names: Vec<_> = snap.explorer.rows.iter().map(|r| r.name.as_str()).collect();
        assert!(
            names.contains(&"a.txt") && names.contains(&"dir"),
            "{names:?}"
        );
        assert_eq!(snap.explorer.total_rows, 2);
        for r in &snap.explorer.rows {
            let (e, i) = r.id.split_once(':').unwrap();
            assert!(
                e.parse::<u64>().is_ok() && i.parse::<usize>().is_ok(),
                "{}",
                r.id
            );
        }
    }

    #[test]
    fn snapshot_json_has_the_shape_the_page_expects() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let v = serde_json::to_value(b.snapshot()).unwrap();
        assert_eq!(v["screen"], "explorer");
        assert!(v["dialog"].is_null());
        assert_eq!(v["explorer"]["rows"][0]["mark"], "unmarked");
        assert_eq!(v["explorer"]["can_go_up"], false);
    }

    #[test]
    fn unknown_row_id_is_refused_and_changes_nothing() {
        let (_d, _home, mut b) = bridge(&["a.txt", "dir/b.txt"]);
        let old = id_of(&b.snapshot(), "dir");
        for bad in [
            "x", "", "1:", ":1", "a:b", "0:0", "999:0", "1:99999", "1:-1",
        ] {
            let r = b.handle(Command::OpenFolder { id: bad.into() });
            assert_eq!(r, Err(CommandError::UnknownRow), "{bad:?}");
        }
        assert_eq!(b.stack.len(), 1);
        // An id from before the listing changed no longer works.
        b.handle(Command::OpenFolder { id: old.clone() }).unwrap();
        b.snapshot();
        assert_eq!(
            b.handle(Command::OpenFolder { id: old }),
            Err(CommandError::UnknownRow)
        );
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn a_path_is_not_an_id() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        b.snapshot();
        let path = home.join("a.txt").to_string_lossy().into_owned();
        let r = b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id: path,
        });
        assert_eq!(r, Err(CommandError::UnknownRow));
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn toggle_mark_on_the_wrong_page_is_refused() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let id = id_of(&b.snapshot(), "a.txt");
        let r = b.handle(Command::ToggleMark {
            page: "docker".into(),
            id,
        });
        assert_eq!(r, Err(CommandError::WrongPage));
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn marking_goes_through_the_session_and_shows_in_the_next_snapshot() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        assert_eq!(b.session.mark_state(&home.join("a.txt")), MarkState::Marked);
        let snap = b.snapshot();
        assert_eq!(snap.explorer.rows[0].mark, MarkView::Marked);
        mark(&mut b, "a.txt");
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn a_stale_dialog_id_confirms_nothing() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.session.open_review();
        let first = b.snapshot().dialog.unwrap().id;
        b.session.cancel();
        b.session.open_review();
        let second = b.snapshot().dialog.unwrap().id;
        assert_ne!(first, second);
        let r = b.handle(Command::Confirm { dialog: first });
        assert_eq!(r, Err(CommandError::StaleDialog));
        assert!(home.join("a.txt").exists());
        assert!(b.session.dialog.is_some());
    }

    #[test]
    fn confirm_of_an_irreversible_dialog_asks_native_and_does_not_run() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let dialog = b.snapshot().dialog.unwrap();
        assert_eq!(dialog.kind, "irreversible");
        // The old review id no longer works.
        assert_eq!(
            b.handle(Command::Confirm { dialog: review }),
            Err(CommandError::StaleDialog)
        );
        let r = b.handle(Command::Confirm { dialog: dialog.id });
        assert!(
            matches!(&r, Ok(Outcome::AskNative(p)) if p.dialog == dialog.id),
            "{r:?}"
        );
        assert!(home.join("a.txt").exists());
        assert_eq!(b.snapshot().dialog.unwrap().kind, "irreversible");
    }

    #[test]
    fn confirm_after_native_runs_it() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let id = b.snapshot().dialog.unwrap().id;
        b.confirm_after_native(id).unwrap();
        // The move ran (a job now holds the dialog or it already finished).
        for _ in 0..200 {
            b.snapshot();
            if !home.join("a.txt").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!home.join("a.txt").exists());
    }

    #[test]
    fn confirm_after_native_with_a_stale_id_does_nothing() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let asked = b.snapshot().dialog.unwrap().id;
        // The dialog is replaced while the native question is open.
        b.handle(Command::Cancel).unwrap();
        b.handle(Command::OpenReview).unwrap();
        assert_eq!(
            b.confirm_after_native(asked),
            Err(CommandError::StaleDialog)
        );
        assert!(home.join("a.txt").exists());
    }

    #[test]
    fn plain_soft_review_confirms_without_native() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let id = b.snapshot().dialog.unwrap().id;
        assert_eq!(b.handle(Command::Confirm { dialog: id }), Ok(Outcome::Done));
        for _ in 0..200 {
            b.snapshot();
            if !home.join("a.txt").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!home.join("a.txt").exists());
    }

    #[test]
    fn a_page_cannot_confirm_a_quit_warning_alone() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let id = b.snapshot().dialog.unwrap().id;
        b.handle(Command::Confirm { dialog: id }).unwrap();
        for _ in 0..200 {
            b.snapshot();
            if !home.join("a.txt").exists() && b.session.job.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Dismiss the finish dialog; something is now waiting in ToBeDeleted.
        let fin = b.snapshot().dialog.map(|d| d.id);
        if let Some(fin) = fin {
            b.handle(Command::Confirm { dialog: fin }).unwrap();
        }
        b.handle(Command::Quit).unwrap();
        let d = b.snapshot().dialog.expect("quit warning");
        assert_eq!(d.kind, "quit_warning");
        let r = b.handle(Command::Confirm { dialog: d.id });
        assert!(matches!(r, Ok(Outcome::AskNative(_))), "{r:?}");
        assert!(!b.session.should_quit);
        b.confirm_after_native(d.id).unwrap();
        assert!(b.session.should_quit);
    }

    #[test]
    fn open_review_with_nothing_marked_is_refused() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let r = b.handle(Command::OpenReview);
        assert!(matches!(r, Err(CommandError::Refused(_))), "{r:?}");
        assert!(b.session.dialog.is_none());
    }

    #[test]
    fn quit_with_nothing_held_quits() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        b.handle(Command::Quit).unwrap();
        assert!(b.session.should_quit);
    }

    #[test]
    fn odd_names_serialise_and_are_cleaned() {
        let (_d, _home, mut b) = bridge(&["ctl\u{7}x", "<img src=x onerror=alert(1)>"]);
        let json = serde_json::to_string(&b.snapshot()).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        for r in v["explorer"]["rows"].as_array().unwrap() {
            let name = r["name"].as_str().unwrap();
            assert!(!name.chars().any(char::is_control), "{name:?}");
        }
        // Escaping is the page's job; the text arrives as it is.
        assert!(json.contains("<img src=x onerror=alert(1)>"));
        use std::os::unix::ffi::OsStrExt;
        let bad = clean_name(std::ffi::OsStr::from_bytes(b"bad\xffname\n"));
        assert_eq!(bad, "bad\u{fffd}name\u{fffd}");
    }

    #[test]
    fn unchanged_session_gives_no_second_snapshot() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let first = b.snapshot_if_changed().unwrap();
        let again = b.snapshot_if_changed();
        assert!(again.is_none(), "{first:?}\n{again:?}");
        mark(&mut b, "a.txt");
        let next = b.snapshot_if_changed().unwrap();
        assert!(next.seq > first.seq);
    }

    #[test]
    fn opened_folder_that_disappears_moves_to_the_parent() {
        let (_d, home, mut b) = bridge(&["dir/b.txt"]);
        let id = id_of(&b.snapshot(), "dir");
        b.handle(Command::OpenFolder { id }).unwrap();
        assert!(b.snapshot().explorer.can_go_up);
        b.apply(vec![Change::Gone(home.join("dir"))]);
        let snap = b.snapshot();
        assert!(!snap.explorer.can_go_up);
        assert!(snap.explorer.rows.iter().any(|r| r.name == "dir"));
    }

    #[test]
    fn opening_a_file_is_refused_and_up_at_the_top_does_nothing() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let id = id_of(&b.snapshot(), "a.txt");
        let r = b.handle(Command::OpenFolder { id });
        assert!(matches!(r, Err(CommandError::Refused(_))));
        b.handle(Command::Up).unwrap();
        assert_eq!(b.stack.len(), 1);
    }
    #[test]
    fn commands_shown_reaches_the_session_only_for_the_dialog_showing() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.session.open_review();
        let id = b.snapshot().dialog.unwrap().id;
        assert_eq!(
            b.handle(Command::CommandsShown { dialog: id + 1 }),
            Err(CommandError::StaleDialog)
        );
        assert!(!b.session.commands_shown);
        b.handle(Command::CommandsShown { dialog: id }).unwrap();
        assert!(b.session.commands_shown);
    }

    #[test]
    fn to_irreversible_on_something_that_is_no_review_is_refused() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let id = b.session.open_dialog(Dialog::Notice("hello".into()));
        let r = b.handle(Command::ToIrreversible { dialog: id.raw() });
        assert!(matches!(r, Err(CommandError::Refused(_))), "{r:?}");
        assert_eq!(b.snapshot().dialog.unwrap().kind, "notice");
    }

    #[test]
    fn an_old_notice_does_not_outlive_the_next_command() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        b.session.notice = Some("old".into());
        assert_eq!(b.snapshot().notice.as_deref(), Some("old"));
        b.handle(Command::Up).unwrap();
        assert_eq!(b.snapshot().notice, None);
    }

    #[test]
    fn text_direction_overrides_are_cleaned_from_names() {
        let name = std::ffi::OsStr::new("a\u{202e}txt.exe");
        assert_eq!(clean_name(name), "a\u{fffd}txt.exe");
    }
}
