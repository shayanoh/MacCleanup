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
        let (tx, rx) = mpsc::channel();
        let cancel: Arc<AtomicBool> = Arc::default();
        let policy = Arc::clone(&self.policy);
        let work = Work::new();
        work.begin("looking for large files", 0);
        self.dups = DupState {
            groups: Vec::new(),
            root: Some(dir.clone()),
            work: Arc::clone(&work),
            rx: Some(rx),
            cancel: Arc::clone(&cancel),
        };
        std::thread::spawn(move || {
            let _ = tx.send(find_duplicates(&dir, &policy, &work, &cancel));
        });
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

    fn covered(&self, path: &Path) -> bool {
        self.mark_state(path) != MarkState::Unmarked
    }

    /// Would marking `adding` leave some group with no copy at all?
    pub(crate) fn would_empty_a_group(&self, adding: &Path) -> bool {
        self.dups.groups.iter().any(|g| {
            g.files.iter().any(|f| f.path.starts_with(adding))
                && g.files
                    .iter()
                    .all(|f| f.path.starts_with(adding) || self.covered(&f.path))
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
        let mut moved = false;
        for g in 0..self.dups.groups.len() {
            let group = &self.dups.groups[g];
            if !self.covered(&group.files[group.keep].path) {
                continue;
            }
            let next = group.files.iter().position(|f| !self.covered(&f.path));
            if let Some(next) = next {
                self.dups.groups[g].keep = next;
                moved = true;
            }
        }
        if moved {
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
        self.dups.groups[g].keep = i;
        self.list_is_out_of_date();
    }

    /// Groups the selection would leave with no unchanged copy, as lines for
    /// the review: bulk marks and changes on disk since the search.
    pub(crate) fn duplicate_problems(&self) -> Vec<String> {
        use std::os::unix::fs::MetadataExt;
        self.dups
            .groups
            .iter()
            .filter(|g| g.files.iter().any(|f| self.covered(&f.path)))
            .filter(|g| {
                !g.files.iter().any(|f| {
                    !self.covered(&f.path)
                        && std::fs::symlink_metadata(&f.path)
                            .is_ok_and(|m| m.len() == f.size && m.mtime() == f.mtime)
                })
            })
            .map(|g| {
                format!(
                    "No unchanged copy of {} would be left: unmark one (or search again)",
                    g.files[g.keep].path.display()
                )
            })
            .collect()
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
        let deadline = Instant::now() + Duration::from_secs(20);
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
        let deadline = Instant::now() + Duration::from_secs(20);
        while s.dups.groups[0].files.len() == 3 {
            assert!(Instant::now() < deadline, "the group never shrank");
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        s.forget_duplicates(&home.join("w/b"));
        assert!(s.dups.groups.is_empty(), "one copy is no group");
    }
}
