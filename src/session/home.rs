//! What Home shows: how the disk is split, the biggest folders and a few
//! reminders. Both front ends draw these figures; neither works them out.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::docker::cli::vm_disk_allocated;
use crate::fmt::SizeWords;
use crate::scan::Space;

/// How many folders Home lists.
pub const HOME_FOLDERS: usize = 5;

/// `Docker.raw` is looked at again after this many ticks (a second).
const VM_READ_EVERY: u64 = 20;

/// The used part of the disk: what was scanned and the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskSplit {
    pub yours: u64,
    /// The part of `yours` that local snapshots also hold.
    pub also: u64,
    pub other: u64,
}

/// Slices that never exceed the used space (a running scan counts clones more
/// than once). All zero when the volume's size is unknown.
pub fn split(total: u64, free: u64, yours: u64, also: u64) -> DiskSplit {
    let used = total.saturating_sub(free);
    let yours = yours.min(used);
    DiskSplit {
        yours,
        also: also.min(yours),
        other: used - yours,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeFolder {
    pub path: PathBuf,
    pub name: OsString,
    pub size: u64,
    pub disk: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReminderKind {
    Snapshots,
    Docker,
    Held,
}

/// Something worth a visit to another page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reminder {
    pub kind: ReminderKind,
    pub bytes: u64,
}

/// `holding` is what the front end calls the ToBeDeleted folder.
pub fn reminder_text(r: &Reminder, size: SizeWords, holding: &str) -> String {
    let n = size(r.bytes);
    match r.kind {
        ReminderKind::Snapshots => format!("{n} of your files are also in snapshots"),
        ReminderKind::Docker => format!("Docker's disk takes {n} on this Mac"),
        ReminderKind::Held => format!("{holding} holds {n}, empty it to free the space"),
    }
}

#[derive(Clone, Debug)]
pub struct HomeSummary {
    pub total: u64,
    pub free: u64,
    pub split: DiskSplit,
    /// Clone-aware figures are in (until then: the scan's running totals).
    pub exact: bool,
    /// The scan root's name, when it is not the home folder.
    pub root_label: Option<String>,
    pub folders: Vec<HomeFolder>,
    pub reminders: Vec<Reminder>,
    pub files: u64,
    pub bytes: u64,
    pub scanned_disk: u64,
    pub scanning: bool,
    pub denied: usize,
}

/// What the figures were worked out for; any change makes them stale.
type Key = (u64, usize, u64, u64);

#[derive(Clone, Default)]
pub struct Figures {
    root: Space,
    folders: Vec<(PathBuf, u64)>,
}

#[derive(Default)]
pub struct HomeState {
    pub(crate) job: Latest<(Key, Figures)>,
    vm_disk: Option<u64>,
    vm_read: Option<u64>,
}

impl Session {
    /// `None` while a scan runs.
    fn home_key(&self) -> Option<Key> {
        let stats = self.scanner.stats();
        self.scanner.is_idle().then(|| {
            let root = Arc::as_ptr(&self.root) as usize;
            (self.scan_epoch, root, stats.files, stats.disk)
        })
    }

    fn home_figures(&self) -> Option<&Figures> {
        let key = self.home_key()?;
        self.home
            .job
            .value
            .as_ref()
            .filter(|(k, _)| *k == key)
            .map(|(_, f)| f)
    }

    /// While Home or Time Machine is shown: keep the figures current.
    pub(crate) fn poll_home(&mut self) {
        if !matches!(self.screen_shown, Screen::Home | Screen::Snapshots) {
            return;
        }
        if self
            .home
            .vm_read
            .is_none_or(|t| self.tick >= t + VM_READ_EVERY)
        {
            self.home.vm_disk = vm_disk_allocated(self.policy.home());
            self.home.vm_read = Some(self.tick);
        }
        self.home.job.poll();
        let Some(key) = self.home_key() else {
            return;
        };
        if self.home.job.pending || self.home_figures().is_some() {
            return;
        }
        let view = self.scanner.view();
        let root = Arc::clone(&self.root);
        self.home.job.spawn(move || {
            let children = root.children();
            let spaces = view.spaces_of(&children);
            let figures = Figures {
                root: view.space_of_set(std::slice::from_ref(&root)),
                folders: children
                    .iter()
                    .zip(spaces)
                    .map(|(n, s)| (n.path.clone(), s.footprint))
                    .collect(),
            };
            (key, figures)
        });
    }

    /// The scan root's own size and the part of it snapshots also hold.
    fn yours_and_also(&self) -> (u64, u64) {
        let (yours, also) = match self.home_figures() {
            Some(f) => (f.root.footprint, f.root.snapshots),
            None => (self.root.disk(), self.root.snapshot_held()),
        };
        (yours, also.min(yours))
    }

    /// Bytes of the files here now that local snapshots also hold.
    pub fn also_in_snapshots(&self) -> u64 {
        self.yours_and_also().1
    }

    pub fn home_summary(&self) -> HomeSummary {
        let figures = self.home_figures();
        let (yours, also) = self.yours_and_also();
        let mut folders: Vec<HomeFolder> = self
            .root
            .children()
            .into_iter()
            .map(|n| {
                let footprint = figures.and_then(|f| {
                    f.folders
                        .iter()
                        .find(|(p, _)| *p == n.path)
                        .map(|(_, d)| *d)
                });
                HomeFolder {
                    path: n.path.clone(),
                    name: n.name.clone(),
                    size: n.size(),
                    disk: footprint.unwrap_or_else(|| n.disk()),
                }
            })
            .collect();
        folders.sort_by(|a, b| b.disk.cmp(&a.disk).then_with(|| a.path.cmp(&b.path)));
        folders.truncate(HOME_FOLDERS);
        let reminders = [
            (ReminderKind::Snapshots, also),
            (ReminderKind::Docker, self.home.vm_disk.unwrap_or(0)),
            (ReminderKind::Held, self.accounting.pending().disk),
        ]
        .into_iter()
        .filter(|(_, bytes)| *bytes > 0)
        .map(|(kind, bytes)| Reminder { kind, bytes })
        .collect();
        let stats = self.scanner.stats();
        HomeSummary {
            total: self.total_space,
            free: self.free_now,
            split: split(self.total_space, self.free_now, yours, also),
            exact: figures.is_some(),
            root_label: (self.root.path != self.policy.home()).then(|| {
                self.root
                    .path
                    .file_name()
                    .unwrap_or(self.root.path.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            }),
            folders,
            reminders,
            files: stats.files,
            bytes: stats.bytes,
            scanned_disk: stats.disk,
            scanning: !self.scanner.is_idle(),
            denied: self.scanner.denied().len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testutil::{clone_file, session, write};

    fn polled(s: &mut Session) -> HomeSummary {
        for _ in 0..24_000 {
            s.poll();
            let h = s.home_summary();
            if h.exact {
                return h;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("Home's figures never came");
    }

    #[test]
    fn split_never_exceeds_the_used_space() {
        let s = split(100, 40, 90, 95);
        assert_eq!((s.yours, s.also, s.other), (60, 60, 0));
        let s = split(100, 40, 20, 5);
        assert_eq!((s.yours, s.also, s.other), (20, 5, 40));
        let s = split(0, 0, 10, 1);
        assert_eq!((s.yours, s.also, s.other), (0, 0, 0));
        // Free space read after the total can be larger for a moment.
        assert_eq!(split(100, 120, 10, 1).other, 0);
    }

    #[test]
    fn cloned_data_is_counted_once_when_idle() {
        // A file, so the home folder is there when the volume is measured.
        let (_d, home, mut s) = session(&["seed"]);
        write(&home.join("a/f"), 1_000_000);
        std::fs::create_dir_all(home.join("b")).unwrap();
        clone_file(&home.join("a/f"), &home.join("b/f"));
        s.rescan_everything().unwrap();
        let h = polled(&mut s);
        assert!(h.split.yours >= 1_000_000, "{}", h.split.yours);
        assert!(h.split.yours < 1_500_000, "{}", h.split.yours);
        assert!(!h.scanning);
    }

    #[test]
    fn the_five_biggest_folders_come_first() {
        let (_d, home, mut s) = session(&["loose.txt"]);
        for (i, name) in ["a", "b", "c", "d", "e", "f", "g"].iter().enumerate() {
            write(&home.join(name).join("x"), (i + 1) * 20_000);
        }
        s.rescan_everything().unwrap();
        let h = polled(&mut s);
        let names: Vec<_> = h.folders.iter().map(|f| f.name.to_str().unwrap()).collect();
        assert_eq!(names, ["g", "f", "e", "d", "c"]);
        assert_eq!(h.folders[0].path, home.join("g"));
        assert!(h.folders[0].size >= 140_000 && h.folders[0].disk > 0);
        assert_eq!(h.root_label, None);
    }

    #[test]
    fn reminders_only_above_zero_and_in_order() {
        let (_d, home, mut s) = session(&["a.txt"]);
        assert!(polled(&mut s).reminders.is_empty());
        write(&home.join(crate::docker::cli::VM_DISK), 8192);
        s.accounting.record_soft_delete(Usage::new(10, 4096));
        s.home = HomeState::default();
        let kinds: Vec<_> = polled(&mut s).reminders.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [ReminderKind::Docker, ReminderKind::Held]);
    }

    #[test]
    fn figures_follow_a_rescan_and_do_not_pile_up() {
        let (_d, home, mut s) = session(&["a/x"]);
        s.poll_home();
        let started = s.home.job.spawned;
        assert_eq!(started, 1);
        for _ in 0..20 {
            s.poll_home();
        }
        let before = polled(&mut s).split.yours;
        assert_eq!(s.home.job.spawned, 1, "nothing changed: no second job");
        write(&home.join("a/y"), 500_000);
        s.rescan_everything().unwrap();
        assert!(s.scanner.wait_idle(Duration::from_secs(120)));
        assert!(polled(&mut s).split.yours >= before + 500_000);
    }

    #[test]
    fn nothing_is_worked_out_while_home_is_not_shown() {
        let (_d, _home, mut s) = session(&["a/x"]);
        s.show(Screen::Explorer);
        for _ in 0..5 {
            s.poll();
        }
        assert_eq!(s.home.job.spawned, 0);
        let h = s.home_summary();
        assert!(!h.exact);
        assert!(h.split.yours > 0, "the tree's running total stands in");
        assert_eq!(h.folders.len(), 1);
    }

    #[test]
    fn reminder_words() {
        fn size(_: u64) -> String {
            "38 GB".to_string()
        }
        let say = |kind| reminder_text(&Reminder { kind, bytes: 1 }, size, "ToBeDeleted");
        assert_eq!(
            say(ReminderKind::Snapshots),
            "38 GB of your files are also in snapshots"
        );
        assert_eq!(
            say(ReminderKind::Docker),
            "Docker's disk takes 38 GB on this Mac"
        );
        assert_eq!(
            say(ReminderKind::Held),
            "ToBeDeleted holds 38 GB, empty it to free the space"
        );
    }
}
