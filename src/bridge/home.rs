//! Home as the page is told it. Folders are named by opaque ids; every figure
//! and sentence comes from the session.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::snapshot::{page_size, row_key};
use super::{Bridge, CommandError, PageName, clean_name};
use crate::session::{ReminderKind, reminder_text};

/// What Home shows, while it is shown.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HomeView {
    /// The whole volume; 0 when unknown.
    pub total: u64,
    pub free: u64,
    /// The scan root's part of the used space.
    pub yours: u64,
    pub yours_label: String,
    /// The part of `yours` that local snapshots also hold.
    pub also: u64,
    pub other: u64,
    pub scanning: bool,
    pub files: u64,
    pub bytes: u64,
    pub disk: u64,
    /// Folders the scan could not read.
    pub denied: usize,
    pub folders: Vec<HomeFolderView>,
    pub reminders: Vec<ReminderView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HomeFolderView {
    /// The only way the page can name this folder.
    pub id: String,
    pub name: String,
    pub size: u64,
    pub disk: u64,
    /// Of the biggest folder's on-disk size, 0 to 1.
    pub share: f64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ReminderView {
    /// `"time_machine"`, `"docker"` or `"tobedeleted"`.
    pub page: &'static str,
    pub text: String,
}

fn folder_id(path: &Path) -> String {
    format!("h{}", row_key(path))
}

impl Bridge {
    /// Home, if it is shown; the ids it hands out replace the last ones.
    pub(super) fn home_view(&mut self) -> Option<HomeView> {
        if self.page != PageName::Home {
            return None;
        }
        let h = self.session.home_summary();
        self.home_table = h.folders.iter().map(|f| f.path.clone()).collect();
        let biggest = h.folders.iter().map(|f| f.disk).max().unwrap_or(0);
        Some(HomeView {
            total: h.total,
            free: h.free,
            yours: h.split.yours,
            yours_label: h
                .root_label
                .map_or_else(|| "your folder".to_string(), |n| clean_name(n.as_ref())),
            also: h.split.also,
            other: h.split.other,
            scanning: h.scanning,
            files: h.files,
            bytes: h.bytes,
            disk: h.scanned_disk,
            denied: h.denied,
            folders: h
                .folders
                .iter()
                .map(|f| HomeFolderView {
                    id: folder_id(&f.path),
                    name: clean_name(&f.name),
                    size: f.size,
                    disk: f.disk,
                    share: f.disk as f64 / biggest.max(1) as f64,
                })
                .collect(),
            reminders: h
                .reminders
                .iter()
                .map(|r| ReminderView {
                    page: match r.kind {
                        ReminderKind::Snapshots => PageName::TimeMachine,
                        ReminderKind::Docker => PageName::Docker,
                        ReminderKind::Held => PageName::Tobedeleted,
                    }
                    .name(),
                    text: reminder_text(r, page_size, "To Be Deleted"),
                })
                .collect(),
        })
    }

    /// Open the Explorer inside one of Home's folders.
    pub(super) fn open_home_folder(&mut self, id: &str) -> Result<(), CommandError> {
        let path: PathBuf = self
            .home_table
            .iter()
            .find(|path| folder_id(path) == id)
            .cloned()
            .ok_or(CommandError::UnknownRow)?;
        let Some(chain) = crate::scan::chain_to(&self.stack[0], &path) else {
            self.session.notice = Some("That folder is not in the scan any more".into());
            return Ok(());
        };
        self.stack = chain;
        self.change_page(PageName::Explorer);
        self.back = Some(PageName::Home);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::testutil::session;

    fn home(files: &[&str]) -> (tempfile::TempDir, PathBuf, Bridge) {
        let (dir, home, s) = session(files);
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Home,
        })
        .unwrap();
        (dir, home, b)
    }

    fn folder_id(b: &mut Bridge, name: &str) -> String {
        let view = b.snapshot().home.expect("home");
        view.folders
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("no folder {name}"))
            .id
            .clone()
    }

    #[test]
    fn home_is_sent_only_while_shown_and_lists_no_folder() {
        let (_d, _home, mut b) = home(&["big/a.bin", "loose.txt"]);
        let snap = b.snapshot();
        assert_eq!(snap.screen, "home");
        assert!(snap.explorer.rows.is_empty() && snap.list.is_none());
        let view = snap.home.expect("home");
        assert_eq!(view.yours_label, "your folder");
        assert_eq!(view.folders.len(), 1);
        assert_eq!(view.folders[0].name, "big");
        assert_eq!(view.folders[0].share, 1.0);
        assert!(
            !view.folders[0].id.contains("big"),
            "{}",
            view.folders[0].id
        );
        assert!(view.yours <= view.total && view.also <= view.yours);
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        assert!(b.snapshot().home.is_none());
        b.handle(Command::Show {
            page: PageName::TimeMachine,
        })
        .unwrap();
        let snap = b.snapshot();
        assert_eq!(snap.screen, "time_machine");
        assert!(snap.home.is_none() && snap.explorer.rows.is_empty());
    }

    #[test]
    fn a_home_folder_opens_in_the_explorer_with_the_way_back() {
        let (_d, _home, mut b) = home(&["big/inner/a.bin"]);
        let id = folder_id(&mut b, "big");
        b.handle(Command::OpenHomeFolder { id }).unwrap();
        let snap = b.snapshot();
        assert_eq!(
            (snap.screen, snap.explorer.back),
            ("explorer", Some("home"))
        );
        assert!(snap.explorer.path.ends_with("big"));
        assert_eq!(snap.explorer.rows[0].name, "inner");
        b.handle(Command::Up).unwrap();
        assert!(b.snapshot().explorer.path.ends_with("home"));
    }

    #[test]
    fn an_unknown_or_old_folder_id_is_refused() {
        let (_d, root, mut b) = home(&["big/a.bin"]);
        let id = folder_id(&mut b, "big");
        let path = root.join("big").to_string_lossy().into_owned();
        for bad in ["", "h", "h0000000000000000", path.as_str()] {
            let r = b.handle(Command::OpenHomeFolder { id: bad.into() });
            assert_eq!(r, Err(CommandError::UnknownRow), "{bad:?}");
        }
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        let r = b.handle(Command::OpenHomeFolder { id });
        assert_eq!(r, Err(CommandError::UnknownRow));
    }

    #[test]
    fn held_reminder_says_to_be_deleted_with_spaces() {
        let (_d, _home, mut b) = home(&["a.txt"]);
        b.session
            .accounting
            .set_pending(Usage::new(4_000_000, 4_200_000));
        let view = b.snapshot().home.expect("home");
        let held = view
            .reminders
            .iter()
            .find(|r| r.page == "tobedeleted")
            .expect("reminder");
        assert_eq!(
            held.text,
            "To Be Deleted holds 4.2 MB, empty it to free the space"
        );
    }

    #[test]
    fn rescan_on_home_scans_everything() {
        let (_d, root, mut b) = home(&["big/a.bin"]);
        // Deeper in the Explorer first: Home's Rescan must not mean "that folder".
        let id = folder_id(&mut b, "big");
        b.handle(Command::OpenHomeFolder { id }).unwrap();
        b.handle(Command::Show {
            page: PageName::Home,
        })
        .unwrap();
        std::fs::write(root.join("new.bin"), b"x").unwrap();
        b.handle(Command::Rescan { all: false }).unwrap();
        assert_eq!(b.stack.len(), 1);
        assert_eq!(
            b.snapshot().notice.as_deref(),
            Some("Rescanning everything...")
        );
    }
}
