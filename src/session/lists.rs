//! The list screens' data: asking the installed tools and reading the apps
//! once, and building the list from the scan on a thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use super::*;
use crate::catalog::appsdata::{AppsInput, discover_apps};
use crate::catalog::discover_tools;
use crate::catalog::resolve::Places;
use crate::catalog::runtimes::discover_slow;
use crate::targets::{BuildSource, Page, Targets};

/// Why a list has no lines. Every front end words it itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListEmpty {
    /// Still being read; `apps` if it is the installed apps.
    Busy {
        apps: bool,
    },
    NoMatch,
    /// The leftovers could not be looked for, and why.
    Nothing(String),
    NothingFound,
    NothingToClean,
    Scanning,
    LookingForTools,
}

impl Session {
    /// Why the list of `page` is empty.
    pub fn list_empty(&self, page: Page, filtering: bool) -> ListEmpty {
        if filtering {
            return ListEmpty::NoMatch;
        }
        if self.apps_looking() || self.targets_building() {
            return ListEmpty::Busy {
                apps: self.apps_looking(),
            };
        }
        match (page, &self.targets.leftovers_note) {
            (Page::Leftovers, Some(why)) => ListEmpty::Nothing(why.clone()),
            (Page::Uninstall | Page::Leftovers, _) => ListEmpty::NothingFound,
            _ if self.tools_looking() => ListEmpty::LookingForTools,
            _ if self.scanner.is_idle() => ListEmpty::NothingToClean,
            _ => ListEmpty::Scanning,
        }
    }

    /// A front end now shows `screen`: start whatever it needs and has not
    /// been read yet. What was read stays until something changes it or a
    /// rescan is asked for.
    pub fn show(&mut self, screen: Screen) {
        self.screen_shown = screen;
        match screen {
            Screen::Targets | Screen::Runtimes => {
                self.start_discovery();
                self.build_if_out_of_date();
            }
            Screen::Uninstall | Screen::Leftovers => {
                self.start_apps_discovery();
                self.build_if_out_of_date();
            }
            // A read that failed is tried again: Docker may be running now.
            Screen::Docker => {
                if !self.dock.job.pending && (!self.dock.read_once || self.dock.error.is_some()) {
                    self.reload_docker();
                }
            }
            Screen::Snapshots => {
                if !self.snaps.job.pending && (!self.snaps.loaded || self.snaps.error.is_some()) {
                    self.reload_snapshots();
                }
            }
            Screen::Home | Screen::Explorer | Screen::DockerFiles | Screen::Holding => {}
        }
    }

    fn build_if_out_of_date(&mut self) {
        // A running build that is out of date already says so when it lands.
        if !self.targets_synced && !self.targets_job.pending {
            self.rebuild_targets();
        }
    }

    /// Where the Uninstall and Leftovers pages look for apps (tests point
    /// this at a sandbox).
    pub fn set_app_roots(&mut self, roots: Vec<PathBuf>, lib: PathBuf) {
        self.apps_roots = roots;
        self.apps_lib = lib;
        self.apps_managers = crate::catalog::appmgr::Managers::default();
    }

    /// Fold or open the group named `key`; it stays so across rebuilds.
    pub fn set_group_open(&mut self, key: &str, open: bool) {
        if open {
            self.closed_groups.remove(key);
        } else {
            self.closed_groups.insert(key.to_string());
        }
        for g in self.targets.groups.iter_mut().filter(|g| g.key() == key) {
            g.open = open;
        }
    }

    /// Fold or open every group.
    pub fn set_all_groups_open(&mut self, open: bool) {
        let keys: Vec<String> = self.targets.groups.iter().map(|g| g.key()).collect();
        for key in keys {
            self.set_group_open(&key, open);
        }
    }

    /// Is the look for installed tools still running?
    pub fn tools_looking(&self) -> bool {
        self.tools_rx.is_some()
    }

    /// Ask the installed tools where their caches are, once, on a thread.
    pub(crate) fn start_discovery(&mut self) {
        if self.tools_started {
            return;
        }
        self.tools_started = true;
        let (tx, rx) = mpsc::channel();
        let runner = Arc::clone(&self.runner);
        let home = self.policy.home().to_path_buf();
        let work = Arc::clone(&self.tools_work);
        work.begin("looking for installed tools", 0);
        std::thread::spawn(move || {
            let tools = discover_tools(&home, runner.as_ref(), &work);
            let extra = discover_slow(&home, runner.as_ref(), &Places::from_env());
            let _ = tx.send((tools, extra));
        });
        self.tools_rx = Some(rx);
    }

    /// Read the installed apps and the leftovers once, on a thread.
    pub(crate) fn start_apps_discovery(&mut self) {
        if self.apps_started {
            return;
        }
        self.apps_started = true;
        let (tx, rx) = mpsc::channel();
        let runner = Arc::clone(&self.runner);
        let home = self.policy.home().to_path_buf();
        let (roots, lib, managers) = (
            self.apps_roots.clone(),
            self.apps_lib.clone(),
            self.apps_managers.clone(),
        );
        let work = Arc::clone(&self.apps_work);
        work.begin("starting", 0);
        std::thread::spawn(move || {
            let _ = tx.send(discover_apps(
                &home,
                &lib,
                &roots,
                &managers,
                runner.as_ref(),
                &work,
            ));
        });
        self.apps_rx = Some(rx);
    }

    pub(crate) fn poll_apps(&mut self) {
        let Some(rx) = &self.apps_rx else { return };
        match rx.try_recv() {
            Ok(input) => {
                self.policy
                    .allow_outside(outside_parts(&input, self.policy.home()));
                self.apps_input = Some(Arc::new(input));
                self.apps_rx = None;
                self.rebuild_targets();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.apps_rx = None,
        }
    }

    /// Is the look for installed apps still running?
    pub fn apps_looking(&self) -> bool {
        self.apps_rx.is_some()
    }

    pub(crate) fn poll_discovery(&mut self) {
        let Some(rx) = &self.tools_rx else { return };
        match rx.try_recv() {
            Ok((entries, extra)) => {
                self.tool_entries = entries;
                self.runtime_extra = extra;
                self.tools_rx = None;
                self.rebuild_targets();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.tools_rx = None,
        }
    }

    /// Build the list again from the scan on a thread (it walks the whole
    /// scan tree and reads the clone tables). The result is picked up by the
    /// next tick; the cursor stays on the same line.
    pub fn rebuild_targets(&mut self) {
        // One build at a time: starting another would make the running one
        // stale, so with a steady stream of requests nothing would ever land.
        // Remember the request and build again when the running one is done.
        if self.targets_job.pending {
            self.targets_stale = true;
            return;
        }
        self.targets_stale = false;
        let src = BuildSource {
            root: Arc::clone(&self.root),
            home: self.policy.home().to_path_buf(),
            view: self.scanner.view(),
            scan_idle: self.scanner.is_idle(),
            policy: Arc::clone(&self.policy),
            entries: self.tool_entries.clone(),
            runtime_extra: self.runtime_extra.clone(),
            ran: self.ran_commands.clone(),
            closed: self.closed_groups.clone(),
            apps: self.apps_input.clone(),
            temp: self.temp_input.clone(),
        };
        let work = Arc::clone(&self.build_work);
        work.begin("starting", 3);
        let epoch = self.scan_epoch;
        self.targets_job.spawn(move || {
            let idle = src.scan_idle;
            (Targets::build(&src, &work), idle, epoch)
        });
    }

    /// Take in a finished list build, if there is one. `true`: `targets` was
    /// replaced, so line positions from before no longer hold.
    pub fn poll_targets(&mut self) -> bool {
        let landed = self.targets_job.poll();
        if self.targets_stale && !self.targets_job.pending {
            self.rebuild_targets();
        }
        if !landed {
            return false;
        }
        let Some((mut built, idle, epoch)) = self.targets_job.value.take() else {
            return false;
        };
        // Folds and sorting may have changed while it was being built.
        for g in &mut built.groups {
            g.open = !self.closed_groups.contains(&g.key());
        }
        built.sort(self.list_sort);
        self.targets = built;
        // Current only if the scan was finished and nothing changed since.
        self.targets_synced = idle && epoch == self.scan_epoch;
        true
    }

    /// How many list builds have been started (to catch a request storm).
    pub fn targets_job_spawned(&self) -> u64 {
        self.targets_job.spawned
    }

    /// Is the list still being built?
    pub fn targets_building(&self) -> bool {
        self.targets_job.pending
    }
}

/// The places the Uninstall and Leftovers pages may offer: the parts of apps
/// that are not Apple's, and of leftover groups. Outside the home folder this
/// is the only way anything is offered; inside it, it also lets an app's own
/// preferences file through the otherwise protected `~/Library/Preferences`.
fn outside_parts(input: &AppsInput, _home: &Path) -> Vec<PathBuf> {
    use crate::catalog::apppolicy::is_apple_id;
    use crate::catalog::leftovers::LeftoversState;
    let mut out: Vec<PathBuf> = input
        .installed
        .iter()
        .filter(|g| !is_apple_id(&g.app.id))
        .flat_map(|g| g.parts.iter().map(|p| p.path.clone()))
        .collect();
    if let LeftoversState::Ready(found) = &input.leftovers {
        out.extend(
            found
                .iter()
                .flat_map(|g| g.parts.iter().map(|p| p.path.clone())),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::catalog::command::FakeRunner;
    use crate::testutil::session;

    fn finish_discovery(s: &mut Session) {
        for _ in 0..4000 {
            s.poll_discovery();
            s.poll_targets();
            if !s.tools_looking() && !s.targets_building() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("discovery did not finish");
    }

    fn settle(s: &mut Session) {
        for _ in 0..4000 {
            s.poll();
            if s.scanner.is_idle()
                && s.targets_synced
                && !s.tools_looking()
                && !s.targets_building()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the list did not settle");
    }

    #[test]
    fn what_leaves_from_outside_the_scan_puts_the_list_out_of_date() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        settle(&mut s);
        s.show(Screen::Explorer);
        // An app in /Applications, say: moved, and in no scanned folder.
        let gone = std::path::PathBuf::from("/nowhere/Applications/Foo.app");
        s.refresh_queue.push_back(Refresh::Gone(gone));
        s.process_refresh();
        assert!(!s.targets_synced);
    }

    #[test]
    fn a_restore_puts_the_list_out_of_date() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        settle(&mut s);
        s.show(Screen::Explorer);
        let held = s
            .holding
            .move_in(&s.policy, &home.join("a.txt"), Default::default())
            .unwrap();
        s.refresh_held();
        assert!(s.targets_synced);
        s.restore(&held.id);
        assert!(home.join("a.txt").exists());
        assert!(!s.targets_synced);
    }

    #[test]
    fn coming_back_to_a_built_list_builds_nothing() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        settle(&mut s);
        let built = s.targets_job_spawned();
        for screen in [
            Screen::Explorer,
            Screen::Runtimes,
            Screen::Home,
            Screen::Targets,
        ] {
            s.show(screen);
        }
        assert_eq!(s.targets_job_spawned(), built);
    }

    #[test]
    fn a_rescan_made_elsewhere_reaches_the_list_on_the_next_visit() {
        let (_dir, home, mut s) = session(&["d/a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        settle(&mut s);
        for whole in [true, false] {
            s.show(Screen::Explorer);
            let built = s.targets_job_spawned();
            if whole {
                assert!(s.rescan_everything().is_some());
            } else {
                let folder = s.root.subdir(&home.join("d")).unwrap();
                assert!(s.rescan_folder(&folder).is_some());
            }
            while !s.scanner.is_idle() {
                std::thread::sleep(Duration::from_millis(5));
            }
            s.show(Screen::Targets);
            assert!(s.targets_job_spawned() > built, "whole: {whole}");
            settle(&mut s);
        }
    }

    #[test]
    fn docker_and_snapshots_are_read_once_unless_that_failed() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.dock.read_once = true;
        s.snaps.loaded = true;
        s.show(Screen::Docker);
        s.show(Screen::Snapshots);
        assert!(!s.dock.job.pending && !s.snaps.job.pending);
        s.dock.error = Some(crate::docker::cli::DockerError::NotRunning);
        s.snaps.error = Some("no tmutil".into());
        s.show(Screen::Docker);
        s.show(Screen::Snapshots);
        assert!(s.dock.job.pending && s.snaps.job.pending);
    }

    #[test]
    fn showing_a_list_starts_discovery_once() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        let fake = Arc::new(FakeRunner::new(&[]));
        s.runner = fake.clone();
        s.show(Screen::Targets);
        assert!(s.tools_looking());
        finish_discovery(&mut s);
        let asked = fake.calls().len();
        s.show(Screen::Targets);
        s.show(Screen::Runtimes);
        assert!(!s.tools_looking(), "the tools are asked once");
        finish_discovery(&mut s);
        assert_eq!(fake.calls().len(), asked);
    }

    #[test]
    fn an_empty_list_does_not_say_nothing_was_found_while_tools_are_asked() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        assert!(s.tools_looking());
        // The list build is over; the tools have not answered yet.
        for _ in 0..4000 {
            s.poll_targets();
            if !s.targets_building() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        for page in [Page::Caches, Page::Runtimes] {
            assert_eq!(s.list_empty(page, false), ListEmpty::LookingForTools);
        }
        finish_discovery(&mut s);
        assert_eq!(s.list_empty(Page::Caches, false), ListEmpty::NothingToClean);
    }

    #[test]
    fn a_fold_is_remembered_across_builds() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.set_group_open("Tools:uv", false);
        assert!(s.closed_groups.contains("Tools:uv"));
        s.set_group_open("Tools:uv", true);
        assert!(s.closed_groups.is_empty());
    }
}
