//! The Duplicates page's state and its one rule: a group always keeps a copy.
//! Marks go into the shared selection like everything else.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use super::*;
use crate::bg::Work;
use crate::dups::{DupGroup, find_duplicates};
use crate::usage::Usage;

/// What was searched and what was found.
pub(crate) struct DupState {
    pub groups: Vec<DupGroup>,
    /// Groups of earlier searches that still have a marked copy: no longer
    /// listed, but the rule holds for them.
    guards: Vec<DupGroup>,
    /// Why the folder asked for was not searched.
    pub refused: Option<&'static str>,
    /// The folder of the last search.
    pub root: Option<PathBuf>,
    pub work: Arc<Work>,
    rx: Option<mpsc::Receiver<Vec<DupGroup>>>,
    cancel: Arc<AtomicBool>,
}

impl Default for DupState {
    fn default() -> DupState {
        DupState {
            groups: Vec::new(),
            guards: Vec::new(),
            refused: None,
            root: None,
            work: Work::new(),
            rx: None,
            cancel: Arc::default(),
        }
    }
}

impl DupState {
    pub fn searching(&self) -> bool {
        self.rx.is_some()
    }
}

impl Session {
    /// Search `dir` for duplicate files; a running search is dropped.
    pub fn find_duplicates(&mut self, dir: PathBuf) {
        self.cancel_duplicates();
        let guards = self.retire_duplicates();
        if let Some(why) = crate::dups::why_not(&dir, self.policy.home()) {
            self.dups = DupState {
                guards,
                refused: Some(why),
                ..DupState::default()
            };
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel: Arc<AtomicBool> = Arc::default();
        let policy = Arc::clone(&self.policy);
        let work = Work::new();
        work.begin("looking for large files", 0);
        self.dups = DupState {
            guards,
            root: Some(dir.clone()),
            work: Arc::clone(&work),
            rx: Some(rx),
            cancel: Arc::clone(&cancel),
            ..DupState::default()
        };
        std::thread::spawn(move || {
            let _ = tx.send(find_duplicates(&dir, &policy, &work, &cancel));
        });
    }

    /// Take the listed groups off the page at once (a row without its group
    /// would have no guard) and hand back those still to be guarded.
    fn retire_duplicates(&mut self) -> Vec<DupGroup> {
        let gone = self.gone_folders();
        let mut all = std::mem::take(&mut self.dups.guards);
        all.append(&mut self.dups.groups);
        all.retain(|g| g.files.iter().any(|f| self.gone(&f.path, &gone)));
        self.targets
            .groups
            .retain(|g| g.section != crate::targets::SectionKind::Duplicates);
        self.list_is_out_of_date();
        all
    }

    /// Stop a running search.
    pub fn cancel_duplicates(&mut self) {
        self.dups.cancel.store(true, Ordering::Relaxed);
        if self.dups.rx.take().is_some() {
            self.dups.root = None;
        }
    }

    pub(crate) fn poll_dups(&mut self) {
        let Some(rx) = &self.dups.rx else { return };
        match rx.try_recv() {
            Ok(groups) => {
                self.dups.groups = groups;
                self.dups.rx = None;
                self.list_is_out_of_date();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.dups.rx = None,
        }
    }

    /// The group and place of a listed copy.
    fn duplicate_at(&self, path: &Path) -> Option<(usize, usize)> {
        self.dups.groups.iter().enumerate().find_map(|(g, group)| {
            let i = group.files.iter().position(|f| f.path == path)?;
            Some((g, i))
        })
    }

    /// The folders marked command rows would empty (`go clean -modcache`).
    fn gone_folders(&self) -> Vec<PathBuf> {
        self.targets
            .groups
            .iter()
            .flat_map(|g| g.rows.iter())
            .filter(|r| {
                matches!(&r.kind, crate::targets::RowKind::Command { id, .. }
                if self.tool_marks.contains(id))
            })
            .map(|r| r.row.path.clone())
            .collect()
    }

    /// Would what is marked now remove `path`?
    fn gone(&self, path: &Path, commands: &[PathBuf]) -> bool {
        self.mark_state(path) != MarkState::Unmarked || commands.iter().any(|c| path.starts_with(c))
    }

    /// Would marking `adding` leave some group with no copy at all?
    pub(crate) fn would_empty_a_group(&self, adding: &Path) -> bool {
        let commands = self.gone_folders();
        self.dups.groups.iter().chain(&self.dups.guards).any(|g| {
            g.files.iter().any(|f| f.path.starts_with(adding))
                && g.files
                    .iter()
                    .all(|f| f.path.starts_with(adding) || self.gone(&f.path, &commands))
        })
    }

    /// `space` on a copy.
    pub fn toggle_duplicate(&mut self, path: &Path) {
        let Some((g, i)) = self.duplicate_at(path) else {
            return;
        };
        let file = self.dups.groups[g].files[i].clone();
        if file.shares_with.is_some() && !self.marks.contains_key(path) {
            self.notice = Some(
                "This copy already shares its disk space: deleting it would free nothing"
                    .to_string(),
            );
            return;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.toggle_path(file.path, Usage::new(file.size, file.disk), &name);
    }

    /// A kept copy that was marked (by any key or click) hands the role on.
    pub(crate) fn rekeep_duplicates(&mut self) {
        let commands = self.gone_folders();
        let moves: Vec<(usize, usize)> = self
            .dups
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| self.gone(&g.files[g.keep].path, &commands))
            .filter_map(|(at, g)| {
                let next = g
                    .files
                    .iter()
                    .position(|f| !self.gone(&f.path, &commands))?;
                Some((at, next))
            })
            .collect();
        for (at, next) in &moves {
            self.dups.groups[*at].keep = *next;
        }
        if !moves.is_empty() {
            self.list_is_out_of_date();
        }
    }

    /// `o`: this copy is the one that stays.
    pub fn keep_duplicate(&mut self, path: &Path) {
        let Some((g, i)) = self.duplicate_at(path) else {
            return;
        };
        if self.marks.contains_key(path) {
            self.toggle_path(path.to_path_buf(), Usage::default(), "");
        }
        if self.gone(path, &self.gone_folders()) {
            self.notice = Some("A marked folder holds this copy: it cannot be the kept one".into());
            return;
        }
        self.dups.groups[g].keep = i;
        self.list_is_out_of_date();
    }

    /// What the selection would do wrong to a group, as lines for the review.
    /// Read from the disk each time: files change after a search.
    pub(crate) fn duplicate_problems(&self) -> Vec<String> {
        let commands = self.gone_folders();
        self.dups
            .groups
            .iter()
            .chain(&self.dups.guards)
            .filter_map(|g| check(g, &|p| self.gone(p, &commands)))
            .collect()
    }

    /// The same check for the delete job, asked just before the move.
    pub(crate) fn duplicate_guard(&self) -> impl Fn(&[PathBuf]) -> Vec<(PathBuf, String)> + use<> {
        let commands = self.gone_folders();
        let marked: std::collections::BTreeSet<PathBuf> =
            self.marks.keys().cloned().chain(commands).collect();
        let groups: Vec<DupGroup> = self
            .dups
            .groups
            .iter()
            .chain(&self.dups.guards)
            .cloned()
            .collect();
        move |paths| {
            let gone = |p: &Path| p.ancestors().any(|a| marked.contains(a));
            paths
                .iter()
                .filter_map(|path| {
                    groups
                        .iter()
                        .filter(|g| g.files.iter().any(|f| f.path.starts_with(path)))
                        .find_map(|g| check(g, &gone))
                        .map(|why| (path.clone(), why))
                })
                .collect()
        }
    }

    /// `path` left the disk: take it out of its group.
    pub(crate) fn forget_duplicates(&mut self, path: &Path) {
        for group in &mut self.dups.groups {
            let kept = group.files.get(group.keep).map(|f| f.path.clone());
            while let Some(at) = group.files.iter().position(|f| f.path.starts_with(path)) {
                group.files.remove(at);
                // Its first sharer now owns the blocks.
                let mut heir = None;
                for (i, f) in group.files.iter_mut().enumerate() {
                    match f.shares_with {
                        Some(o) if o == at => {
                            f.shares_with = heir;
                            heir = heir.or(Some(i));
                        }
                        Some(o) if o > at => f.shares_with = Some(o - 1),
                        _ => {}
                    }
                }
            }
            group.keep = group
                .files
                .iter()
                .position(|f| Some(&f.path) == kept.as_ref())
                .unwrap_or(0);
        }
        let before = self.dups.groups.len();
        self.dups.groups.retain(|g| g.files.len() > 1);
        if before > 0 {
            self.list_is_out_of_date();
        }
    }
}

/// Still the file that was compared?
fn unchanged(f: &crate::dups::DupFile) -> bool {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(&f.path)
        .is_ok_and(|m| m.len() == f.size && m.mtime() == f.mtime && m.mtime_nsec() == f.nanos)
}

/// Why this group must not lose the copies `gone` names, if it must not.
fn check(g: &DupGroup, gone: &dyn Fn(&Path) -> bool) -> Option<String> {
    let (going, staying): (Vec<_>, Vec<_>) = g.files.iter().partition(|f| gone(&f.path));
    if going.is_empty() {
        return None;
    }
    if let Some(f) = going.iter().find(|f| f.path.exists() && !unchanged(f)) {
        return Some(format!(
            "{} changed since the search: unmark it or search again",
            f.path.display()
        ));
    }
    (!staying.iter().any(|f| unchanged(f))).then(|| {
        format!(
            "No unchanged copy of {} would be left: unmark one (or search again)",
            g.files[g.keep].path.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dups::MIN_DUPLICATE_BYTES;
    use crate::session::types::Consent;
    use std::time::{Duration, Instant};

    /// Three equal files (`w/a`, `w/b`, `w/sub/c`) and the search run.
    fn searched() -> (tempfile::TempDir, PathBuf, Session) {
        let (d, home, mut s) = crate::testutil::session(&["w/x.txt"]);
        let data = vec![7u8; MIN_DUPLICATE_BYTES as usize];
        for f in ["w/a", "w/b", "w/sub/c"] {
            let path = home.join(f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, &data).unwrap();
        }
        search(&mut s, home.join("w"));
        (d, home, s)
    }

    fn search(s: &mut Session, dir: PathBuf) {
        s.find_duplicates(dir);
        let deadline = Instant::now() + Duration::from_secs(120);
        while s.dups.searching() {
            assert!(Instant::now() < deadline, "the search never ended");
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn every_copy_cannot_be_marked() {
        let (_d, home, mut s) = searched();
        for f in ["w/a", "w/b", "w/sub/c"] {
            s.toggle_duplicate(&home.join(f));
        }
        assert_eq!(s.marks.len(), 2);
        // Nor by a folder that holds the last one.
        assert!(!s.toggle_path(home.join("w/sub"), Usage::default(), "sub"));
        assert!(!s.marks.contains_key(&home.join("w/sub")));
    }

    #[test]
    fn marking_the_kept_copy_keeps_another_and_o_moves_it() {
        let (_d, _home, mut s) = searched();
        let kept = |s: &Session| {
            let g = &s.dups.groups[0];
            g.files[g.keep].path.clone()
        };
        let first = kept(&s);
        s.toggle_duplicate(&first);
        assert_ne!(kept(&s), first);
        s.keep_duplicate(&first);
        assert_eq!(kept(&s), first);
        assert!(s.marks.is_empty());
    }

    #[test]
    fn a_review_that_would_leave_no_copy_runs_nothing() {
        let (_d, home, mut s) = searched();
        // A bulk mark does not pass through `toggle_path`.
        for f in ["w/a", "w/b", "w/sub/c"] {
            s.insert_mark(home.join(f), Usage::new(1, 1));
        }
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review");
        };
        assert_eq!(r.problems.len(), 1);
        assert!(!s.confirm(s.dialog_id, Consent::Explicit));
    }

    #[test]
    fn a_changed_kept_copy_stops_the_review() {
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/b"));
        s.toggle_duplicate(&home.join("w/sub/c"));
        std::fs::write(home.join("w/a"), b"something else").unwrap();
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review");
        };
        assert_eq!(r.problems.len(), 1);
    }

    #[test]
    fn a_copy_sharing_blocks_is_not_markable() {
        let (_d, home, mut s) = searched();
        std::fs::hard_link(home.join("w/a"), home.join("w/z")).unwrap();
        search(&mut s, home.join("w"));
        s.toggle_duplicate(&home.join("w/z"));
        assert!(s.marks.is_empty());
        assert!(s.notice.as_deref().unwrap().contains("shares"));
    }

    #[test]
    fn a_deleted_file_leaves_its_group() {
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/sub/c"));
        s.open_review();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        let deadline = Instant::now() + Duration::from_secs(120);
        while s.dups.groups[0].files.len() == 3 {
            assert!(Instant::now() < deadline, "the group never shrank");
            // the tree is only updated once the result box is closed
            if matches!(s.dialog, Some(Dialog::Finish(_) | Dialog::Notice(_))) {
                s.dialog = None;
            }
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        s.forget_duplicates(&home.join("w/b"));
        assert!(s.dups.groups.is_empty(), "one copy is no group");
    }

    fn problems_of(s: &mut Session) -> Vec<String> {
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review");
        };
        r.problems.clone()
    }

    #[test]
    fn a_new_or_stopped_search_drops_the_old_rows_at_once() {
        let (_d, home, mut s) = searched();
        s.show(Screen::Duplicates);
        let listed = |s: &Session| {
            let dups = crate::targets::SectionKind::Duplicates;
            s.targets.groups.iter().any(|g| g.section == dups)
        };
        let deadline = Instant::now() + Duration::from_secs(120);
        while !listed(&s) {
            assert!(Instant::now() < deadline);
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        s.find_duplicates(home.join("w"));
        s.cancel_duplicates();
        assert!(!listed(&s), "a row without a group has no guard");
    }

    #[test]
    fn marked_groups_stay_guarded_after_another_search() {
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/b"));
        s.toggle_duplicate(&home.join("w/sub/c"));
        std::fs::create_dir_all(home.join("other")).unwrap();
        search(&mut s, home.join("other"));
        assert!(!s.toggle_path(home.join("w/a"), Usage::default(), "a"));
    }

    #[test]
    fn a_marked_copy_edited_after_the_search_is_a_problem() {
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/b"));
        std::fs::write(home.join("w/b"), b"my new text").unwrap();
        assert_eq!(problems_of(&mut s).len(), 1);
    }

    #[test]
    fn confirm_and_the_delete_job_look_again() {
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/b"));
        s.toggle_duplicate(&home.join("w/sub/c"));
        assert!(problems_of(&mut s).is_empty());
        std::fs::remove_file(home.join("w/a")).unwrap();
        let guard = s.temp_guard();
        assert_eq!(guard(&[home.join("w/b")]).len(), 1);
        assert!(!s.confirm(s.dialog_id, Consent::Explicit));
        assert!(home.join("w/b").exists());
    }

    #[test]
    fn a_marked_command_counts_as_removing_its_folder() {
        use crate::catalog::command::CommandSpec;
        use crate::targets::{CommandNotes, Group, RowKind, SectionKind, TRow};
        let (_d, home, mut s) = searched();
        s.toggle_duplicate(&home.join("w/b"));
        s.toggle_duplicate(&home.join("w/sub/c"));
        let mut row = TRow {
            row: crate::scan::Row {
                name: "cache".into(),
                path: home.join("w/a"),
                is_dir: false,
                size: 1,
                disk: 1,
                files: 0,
                scanning: false,
                node: None,
                space: None,
                frees: Some(1),
                mtime: 0,
            },
            kind: RowKind::Command {
                id: "cargo:x".into(),
                spec: CommandSpec::new("x", &["rm"]),
                notes: Box::new(CommandNotes {
                    warn: None,
                    refuse: None,
                }),
            },
            safety: crate::safety::Safety::Caution,
            regen: String::new(),
            note: None,
            kept: false,
            tier: crate::catalog::appfiles::Tier::Certain,
            locked: None,
            shared_with: Vec::new(),
        };
        row.kept = false;
        s.targets.groups = vec![Group {
            title: "g".into(),
            label: "g".into(),
            subtitle: String::new(),
            section: SectionKind::Tools,
            rows: vec![row],
            open: true,
            bundles: Vec::new(),
            running: false,
            apple: false,
        }];
        s.tool_marks.insert("cargo:x".into());
        assert_eq!(s.duplicate_problems().len(), 1);
    }
}
