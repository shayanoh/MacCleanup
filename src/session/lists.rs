//! The list screens' data: asking the installed tools and reading the apps
//! once, and building the list from the scan on a thread.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use super::*;
use crate::catalog::apps::running_executables;
use crate::catalog::appsdata::{AppsInput, discover_apps};
use crate::catalog::discover_tools;
use crate::catalog::extras::{ExtraCtx, discover_extras};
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
        if page == Page::Duplicates && !self.targets_building() {
            return ListEmpty::Nothing(
                match (self.dups.searching(), &self.dups.root) {
                    _ if self.dups.refused.is_some() => self.dups.refused.unwrap_or_default(),
                    (true, _) => "still comparing files",
                    (false, None) => "press u in the Explorer to search the folder shown",
                    (false, Some(_)) => "no file of 5 MiB or more has a copy here",
                }
                .to_string(),
            );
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
                if screen == Screen::Targets {
                    self.start_temp_discovery();
                }
                self.build_if_out_of_date();
            }
            Screen::Duplicates => self.build_if_out_of_date(),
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
        self.start_extras_discovery();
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
            let mut tools = discover_tools(&home, runner.as_ref(), &work);
            let extra_caches = crate::catalog::rules::kudu_entries(&home, &tools);
            tools.extend(extra_caches);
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
        let (roots, lib, managers, temp_roots) = (
            self.apps_roots.clone(),
            self.apps_lib.clone(),
            self.apps_managers.clone(),
            self.temp_roots.clone(),
        );
        let work = Arc::clone(&self.apps_work);
        work.begin("starting", 0);
        std::thread::spawn(move || {
            let _ = tx.send(discover_apps(
                &home,
                &lib,
                &roots,
                &managers,
                &temp_roots,
                runner.as_ref(),
                &work,
            ));
        });
        self.apps_rx = Some(rx);
    }

    /// Read the extra targets on their own thread: sizing models and backups
    /// is slow and must not hold back the tools. Once, until `r` or a model
    /// removal asks again.
    pub(crate) fn start_extras_discovery(&mut self) {
        if self.extras_started {
            return;
        }
        self.extras_started = true;
        let (tx, rx) = mpsc::channel();
        let runner = Arc::clone(&self.runner);
        let home = self.policy.home().to_path_buf();
        let apps_dirs = self.browser_dirs.clone();
        std::thread::spawn(move || {
            let host = std::env::var("OLLAMA_HOST").ok();
            let _ = tx.send(discover_extras(&ExtraCtx {
                home: &home,
                apps_dirs: &apps_dirs,
                running: &running_executables(runner.as_ref()),
                runner: runner.as_ref(),
                places: &crate::catalog::resolve::Places::from_env(),
                ollama_host: host.as_deref(),
                now: std::time::UNIX_EPOCH
                    .elapsed()
                    .map_or(0, |d| d.as_secs() as i64),
            }));
        });
        self.extras_rx = Some(rx);
    }

    pub(crate) fn poll_extras(&mut self) {
        let Some(rx) = &self.extras_rx else { return };
        match rx.try_recv() {
            Ok(extras) => {
                self.extras_rx = None;
                self.extras = Arc::new(extras);
                self.sync_temp_allowed();
                self.list_is_out_of_date();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.extras_rx = None,
        }
    }

    /// The app folders searched for old browser versions.
    pub fn set_browser_dirs(&mut self, dirs: Vec<PathBuf>) {
        self.browser_dirs = dirs;
    }

    /// The folders the Temporary files and Logs sections look in.
    pub fn set_temp_roots(&mut self, roots: Vec<crate::catalog::tempfiles::TempRoot>) {
        self.temp_roots = roots;
    }

    /// Read the temporary, cache and log folders once, on a thread.
    pub(crate) fn start_temp_discovery(&mut self) {
        if self.temp_started || self.temp_roots.is_empty() {
            return;
        }
        self.temp_started = true;
        let (tx, rx) = mpsc::channel();
        let runner = Arc::clone(&self.runner);
        let roots = self.temp_roots.clone();
        std::thread::spawn(move || {
            // SAFETY: getuid has no preconditions.
            let uid = unsafe { libc::getuid() };
            let _ = tx.send(crate::catalog::tempfiles::discover_temp(
                &roots,
                runner.as_ref(),
                uid,
            ));
        });
        self.temp_rx = Some(rx);
    }

    pub(crate) fn poll_temp(&mut self) {
        let Some(rx) = &self.temp_rx else { return };
        match rx.try_recv() {
            Ok(input) => {
                self.temp_input = Some(Arc::new(input));
                self.sync_temp_allowed();
                self.temp_rx = None;
                self.rebuild_targets();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.temp_rx = None,
        }
    }

    /// For the delete job: which of the listed temporary entries are open
    /// right now (asked on the job thread, not here).
    pub(crate) fn temp_guard(&self) -> crate::jobs::InUse {
        use crate::catalog::openfiles::read_open_files;
        use crate::catalog::tempfiles::{CHECK_FAILED, in_use_text};
        let mut listed: std::collections::HashSet<PathBuf> = self
            .temp_input
            .iter()
            .flat_map(|t| t.entries.iter().map(|e| e.path.clone()))
            .collect();
        // An app's own temp entries are asked again before moving too.
        for g in self.apps_input.iter().flat_map(|a| a.installed.iter()) {
            listed.extend(g.parts.iter().filter(|p| p.temp).map(|p| p.path.clone()));
        }
        listed.extend(self.extra_folders());
        let runner = Arc::clone(&self.runner);
        let duplicates = self.duplicate_guard();
        Arc::new(move |paths| {
            let changed = duplicates(paths);
            let mine: Vec<PathBuf> = paths
                .iter()
                .filter(|p| listed.contains(*p))
                .cloned()
                .collect();
            if mine.is_empty() {
                return changed;
            }
            use crate::catalog::openfiles::{is_disk_image, mounted_images};
            let images = mine
                .iter()
                .any(|p| is_disk_image(p))
                .then(|| mounted_images(runner.as_ref()));
            let mounted: Vec<(PathBuf, String)> = mine
                .iter()
                .filter(|p| is_disk_image(p))
                .filter_map(|p| match images.as_ref().and_then(Option::as_ref) {
                    Some(m) => m
                        .contains(p)
                        .then(|| (p.clone(), in_use_text("a mounted volume"))),
                    None => Some((p.clone(), CHECK_FAILED.to_string())),
                })
                .collect();
            let mut busy: Vec<(PathBuf, String)> = match read_open_files(runner.as_ref(), &mine) {
                None => mine
                    .into_iter()
                    .map(|p| (p, CHECK_FAILED.to_string()))
                    .collect(),
                Some(open) => mine
                    .into_iter()
                    .filter_map(|p| open.holder_of(&p).map(|who| (p, in_use_text(&who))))
                    .collect(),
            };
            busy.extend(mounted);
            busy.extend(changed);
            busy
        })
    }

    pub(crate) fn poll_apps(&mut self) {
        let Some(rx) = &self.apps_rx else { return };
        match rx.try_recv() {
            Ok(input) => {
                self.policy
                    .allow_outside(outside_parts(&input, self.policy.home()));
                self.apps_input = Some(Arc::new(input));
                self.sync_temp_allowed();
                self.apps_rx = None;
                self.rebuild_targets();
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.apps_rx = None,
        }
    }

    /// The folders and files the extra targets move (command rows move nothing).
    fn extra_folders(&self) -> impl Iterator<Item = PathBuf> {
        self.extras
            .iter()
            .filter(|e| e.command.is_none())
            .map(|e| e.path.clone())
    }

    /// The temporary entries the policy offers: the Temporary files list's,
    /// the ones an app's group lists and the extra targets. Never escalated.
    fn sync_temp_allowed(&self) {
        let mut v: Vec<PathBuf> = self
            .temp_input
            .iter()
            .flat_map(|t| t.entries.iter().map(|e| e.path.clone()))
            .collect();
        for g in self.apps_input.iter().flat_map(|a| a.installed.iter()) {
            v.extend(g.parts.iter().filter(|p| p.temp).map(|p| p.path.clone()));
        }
        v.extend(self.extra_folders());
        self.policy.allow_temp(v);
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
            extras: Arc::clone(&self.extras),
            dups: Arc::new(self.dups.groups.clone()),
            dups_root: self.dups.root.clone(),
            updates: Arc::clone(&self.updates.rows),
            walked: Arc::clone(&self.walked),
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
        .flat_map(|g| g.parts.iter().filter(|p| !p.temp).map(|p| p.path.clone()))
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
    use crate::targets::SectionKind;
    use crate::testutil::session;

    fn finish_discovery(s: &mut Session) {
        for _ in 0..24_000 {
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
        for _ in 0..24_000 {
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
    fn nothing_is_rescanned_until_the_finish_screen_is_gone() {
        let (_dir, _home, mut s) = session(&["a/b.txt"]);
        let gone = std::path::PathBuf::from("/nowhere/Applications/Foo.app");
        s.refresh_queue.push_back(Refresh::Gone(gone));
        s.after_delete(
            crate::jobs::DeleteMode::SoftThenEmpty,
            Usage::default(),
            Usage::default(),
            0,
            0,
        );
        assert!(matches!(s.dialog, Some(Dialog::Finish(_))));
        s.process_refresh();
        assert_eq!(s.refresh_queue.len(), 1, "waits for the finish screen");
        s.dialog = None;
        s.process_refresh();
        assert!(s.refresh_queue.is_empty());
    }

    #[test]
    fn a_notice_goes_away_after_five_seconds() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.notice = Some("something happened".into());
        s.poll();
        assert!(s.notice.is_some());
        // as if it had been on screen that long
        let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(6);
        s.notice_shown.as_mut().expect("timed").1 = long_ago;
        s.poll();
        assert_eq!(s.notice, None);
        // a new one gets its own five seconds
        s.notice = Some("another".into());
        s.poll();
        assert_eq!(s.notice.as_deref(), Some("another"));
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
        for _ in 0..24_000 {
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

    /// A `FakeRunner` that also counts the `lsof` questions (`calls` only
    /// records `run`).
    struct Counting {
        inner: FakeRunner,
        lsof: std::sync::atomic::AtomicUsize,
    }

    impl crate::catalog::CommandRunner for Counting {
        fn run(
            &self,
            spec: &crate::catalog::CommandSpec,
            ctl: &crate::catalog::RunControl,
        ) -> crate::catalog::CommandResult {
            self.inner.run(spec, ctl)
        }
        fn query(&self, spec: &crate::catalog::CommandSpec) -> Option<String> {
            if spec.program.ends_with("lsof") {
                self.lsof.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            self.inner.query(spec)
        }
        fn available(&self, program: &str) -> bool {
            self.inner.available(program)
        }
    }

    fn lsof_asked(c: &Counting) -> usize {
        c.lsof.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// A sandbox "temporary folder" outside home with a free entry and a busy
    /// one (a program has a file in it open).
    fn with_temp_folder(s: &mut Session, dir: &Path) -> (PathBuf, Arc<Counting>) {
        use crate::catalog::tempfiles::{TempKind, TempRoot};
        let root = dir.canonicalize().unwrap().join("outside");
        crate::testutil::write(&root.join("free/f"), 2_000_000);
        crate::testutil::write(&root.join("busy/f"), 2_000_000);
        let lsof = format!("p7\ncSafari\nn{}\n", root.join("busy/f").display());
        let fake = Arc::new(Counting {
            inner: FakeRunner::new(&[]).answering(&[("lsof", &lsof)]),
            lsof: Default::default(),
        });
        s.runner = fake.clone();
        s.set_temp_roots(vec![TempRoot {
            path: root.clone(),
            kind: TempKind::Temp,
            label: "outside".into(),
        }]);
        (root, fake)
    }

    fn wait_for_temp_rows(s: &mut Session) {
        for _ in 0..24_000 {
            s.poll();
            if s.targets
                .groups
                .iter()
                .any(|g| g.section == SectionKind::Temp)
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the temporary folders never reached the list");
    }

    fn write_app(apps: &Path, name: &str, id: &str) {
        let contents = apps.join(format!("{name}.app/Contents"));
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleName</key><string>{name}</string><key>CFBundleExecutable</key><string>{name}</string></dict></plist>"#
            ),
        )
        .unwrap();
    }

    fn wait_apps(s: &mut Session) {
        // Generous: see `bridge::lists::tests::WAIT`.
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(120) {
            s.poll();
            if !s.apps_looking() && !s.targets_building() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the app list never settled");
    }

    fn app_titles(s: &Session) -> Vec<String> {
        s.targets
            .groups
            .iter()
            .filter(|g| g.section == SectionKind::Apps)
            .map(|g| g.title.clone())
            .collect()
    }

    #[test]
    fn showing_the_page_does_not_re_read_but_r_does() {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let base = dir.path().canonicalize().unwrap();
        let apps = base.join("Applications");
        write_app(&apps, "Toy", "com.example.toy");
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.set_app_roots(vec![apps.clone()], base.join("lib"));
        s.show(Screen::Uninstall);
        wait_apps(&mut s);
        assert_eq!(app_titles(&s), ["Toy"]);
        // A new app appears; showing the page again must not read it.
        write_app(&apps, "Other", "com.example.other");
        s.show(Screen::Explorer);
        s.show(Screen::Uninstall);
        wait_apps(&mut s);
        assert_eq!(app_titles(&s), ["Toy"], "pages are read once");
        // `r` asks again, and the page says it is reading while it runs.
        assert!(s.rescan_everything().is_some());
        assert!(s.apps_looking(), "reading apps shows at once");
        while !s.scanner.is_idle() {
            std::thread::sleep(Duration::from_millis(5));
        }
        wait_apps(&mut s);
        let mut t = app_titles(&s);
        t.sort();
        assert_eq!(t, ["Other", "Toy"]);
    }

    fn group_of(app: PathBuf, others: &[PathBuf]) -> crate::catalog::appsdata::AppGroup {
        use crate::catalog::appfiles::{AppPart, Tier};
        let part = |path: PathBuf| AppPart {
            path,
            label: "x".into(),
            shared_vendor: false,
            outside_home: false,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        };
        let mut parts = vec![part(app.clone())];
        parts.extend(others.iter().cloned().map(part));
        crate::catalog::appsdata::AppGroup {
            app: crate::catalog::apps::AppBundle {
                path: app,
                id: "com.foo.bar".into(),
                name: "Foo".into(),
                version: String::new(),
                executable: PathBuf::new(),
                owner: "u".into(),
                last_used: 0,
            },
            parts,
            managed: None,
        }
    }

    #[test]
    fn a_folder_outside_the_scan_is_walked_once_until_a_rescan() {
        let (dir, home, mut s) = session(&["a.txt"]);
        let part = dir.path().canonicalize().unwrap().join("outside");
        std::fs::create_dir_all(&part).unwrap();
        std::fs::write(part.join("one"), vec![0u8; 1000]).unwrap();
        s.apps_started = true; // the input below stands in for the discovery
        s.apps_input = Some(std::sync::Arc::new(crate::catalog::appsdata::AppsInput {
            installed: vec![group_of(
                home.join("Applications/Foo.app"),
                std::slice::from_ref(&part),
            )],
            leftovers: crate::catalog::leftovers::LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }));
        let size = |s: &mut Session| {
            s.rebuild_targets();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
            while !s.poll_targets() {
                assert!(std::time::Instant::now() < end);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            s.targets
                .groups
                .iter()
                .flat_map(|g| &g.rows)
                .find(|r| r.row.path == part)
                .map(|r| r.row.size)
        };
        let first = size(&mut s).expect("listed");
        std::fs::write(part.join("two"), vec![0u8; 5000]).unwrap();
        assert_eq!(size(&mut s), Some(first), "not walked again");
        s.scanner.wait_idle(std::time::Duration::from_secs(120));
        s.rescan_everything().unwrap();
        assert_eq!(size(&mut s), Some(first + 5000), "a rescan reads again");
    }

    #[test]
    fn finish_line_counts_things_still_on_disk() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        let (cache, prefs) = (home.join("Library/Caches/com.foo.bar"), home.join("prefs"));
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&prefs).unwrap();
        let app = home.join("Applications/Foo.app");
        s.apps_input = Some(std::sync::Arc::new(crate::catalog::appsdata::AppsInput {
            installed: vec![group_of(app.clone(), &[cache, prefs.clone()])],
            leftovers: crate::catalog::leftovers::LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }));
        // The bundle is gone, the prefs folder moved too, the cache stays.
        std::fs::remove_dir_all(&prefs).unwrap();
        s.insert_mark(app, Usage::default());
        s.moves_done(Usage::default(), Usage::default());
        assert_eq!(
            s.config_hints,
            ["1 thing of Foo still on disk (see Leftovers after R)"]
        );
    }

    #[test]
    fn a_removed_helper_tool_says_a_restart_is_needed_but_a_daemon_plist_does_not() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        s.insert_mark(
            home.join("Library/PrivilegedHelperTools/x"),
            Usage::default(),
        );
        s.insert_mark(home.join("Library/LaunchDaemons/x.plist"), Usage::default());
        s.moves_done(Usage::default(), Usage::default());
        assert_eq!(s.config_hints.len(), 1, "{:?}", s.config_hints);
        assert!(s.config_hints[0].starts_with("Restart the Mac"));
        assert!(s.config_hints[0].contains("helper tool"));
    }

    #[test]
    fn no_line_when_nothing_left() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        let app = home.join("Applications/Foo.app");
        s.apps_input = Some(std::sync::Arc::new(crate::catalog::appsdata::AppsInput {
            installed: vec![group_of(app.clone(), &[])],
            leftovers: crate::catalog::leftovers::LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }));
        s.insert_mark(app, Usage::default());
        s.moves_done(Usage::default(), Usage::default());
        assert!(s.config_hints.is_empty());
    }

    #[test]
    fn a_config_file_that_mentions_a_moved_path_is_named_in_the_finish_step() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        std::fs::write(
            home.join(".zshrc"),
            "export PATH=\"$HOME/tools/foo/bin:$PATH\"\n",
        )
        .unwrap();
        // A marked folder that is gone by the time the move job reports.
        s.insert_mark(home.join("tools/foo"), Usage::default());
        s.insert_mark(home.join("tools/other"), Usage::default());
        s.moves_done(Usage::default(), Usage::default());
        let want = format!(
            "~/.zshrc still mentions {}",
            home.join("tools/foo").display()
        );
        assert_eq!(s.config_hints.len(), 1);
        assert_eq!(s.config_hints[0], want);
        // The finish dialog takes the lines and clears them.
        s.after_delete(
            crate::jobs::DeleteMode::SoftThenEmpty,
            Usage::default(),
            Usage::default(),
            0,
            0,
        );
        let Some(Dialog::Finish(f)) = &s.dialog else {
            panic!("no finish dialog");
        };
        assert_eq!(f.hints.len(), 1);
        assert_eq!(f.hints[0], want);
        assert!(s.config_hints.is_empty());
    }

    #[test]
    fn bulk_mark_takes_certain_only_and_likely_marks_one_by_one() {
        use crate::catalog::appfiles::Tier;
        let (dir, home, mut s) = session(&[
            "Library/Application Support/Google/Chrome/Default/Login Data",
            "Library/Caches/com.google.Chrome/c.bin",
        ]);
        let base = dir.path().canonicalize().unwrap();
        let apps = base.join("Applications");
        write_app(&apps, "Google Chrome", "com.google.Chrome");
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.set_app_roots(vec![apps], base.join("lib"));
        s.show(Screen::Uninstall);
        wait_apps(&mut s);
        let g = s
            .targets
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        let tier_of = |p: &Path| g.rows.iter().find(|r| r.row.path == p).map(|r| r.tier);
        let profile = home.join("Library/Application Support/Google/Chrome");
        let cache = home.join("Library/Caches/com.google.Chrome");
        assert_eq!(tier_of(&profile), Some(Tier::Likely));
        assert_eq!(tier_of(&cache), Some(Tier::Certain));
        // The group's own mark takes the Certain rows and leaves the Likely one.
        let group = crate::targets::LineKey::Group(g.key());
        let row = |p: &Path| crate::targets::LineKey::Row {
            group: g.key(),
            path: p.to_path_buf(),
            command: None,
        };
        let (profile_key, cache_key) = (row(&profile), row(&cache));
        s.toggle_target(&group, Page::Uninstall);
        assert!(
            s.marks.contains_key(&cache),
            "a Certain row is marked in bulk"
        );
        assert!(!s.marks.contains_key(&profile), "a Likely row is not");
        // One by one it can be marked and unmarked.
        s.toggle_target(&profile_key, Page::Uninstall);
        assert!(s.marks.contains_key(&profile));
        s.toggle_target(&profile_key, Page::Uninstall);
        assert!(!s.marks.contains_key(&profile));
        let _ = cache_key;
    }

    #[test]
    fn a_profile_folder_is_skipped_by_bulk_marks_and_its_review_needs_y() {
        use crate::session::types::Consent;
        let (dir, home, mut s) =
            session(&["Library/Application Support/Google/Chrome/Default/Login Data"]);
        let base = dir.path().canonicalize().unwrap();
        let apps = base.join("Applications");
        write_app(&apps, "Google Chrome", "com.google.Chrome");
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.set_app_roots(vec![apps], base.join("lib"));
        s.show(Screen::Uninstall);
        wait_apps(&mut s);
        let g = s
            .targets
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        let profile = home.join("Library/Application Support/Google/Chrome");
        let row = g
            .rows
            .iter()
            .find(|r| r.row.path == profile)
            .expect("profile row");
        assert!(row.kept, "bulk marks skip it");
        assert!(row.note.as_deref().unwrap().contains("logins"));
        // Marked by hand it can be reviewed, but Enter never confirms.
        let key = crate::targets::LineKey::Row {
            group: g.key(),
            path: profile.clone(),
            command: None,
        };
        s.toggle_target(&key, Page::Uninstall);
        assert!(s.marks.contains_key(&profile));
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review");
        };
        assert!(r.items.iter().any(|i| i.warn.is_some()));
        assert!(r.needs_y());
        assert!(
            !s.confirm(s.dialog_id, Consent::DefaultKey),
            "Enter never confirms"
        );
        assert!(s.dialog.is_some());
    }

    #[test]
    fn a_device_backup_can_only_be_confirmed_with_y() {
        use crate::session::types::Consent;
        let (_d, home, mut s) =
            session(&["Library/Application Support/MobileSync/Backup/0000-AB/Manifest.db"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        let group = loop {
            s.poll();
            let found = s
                .targets
                .groups
                .iter()
                .find(|g| g.title == "Device backups");
            if let Some(g) = found {
                break g.key();
            }
            assert!(std::time::Instant::now() < deadline, "no backup row");
            std::thread::sleep(Duration::from_millis(5));
        };
        let path = home.join("Library/Application Support/MobileSync/Backup/0000-AB");
        let key = crate::targets::LineKey::Row {
            group,
            path: path.clone(),
            command: None,
        };
        s.toggle_target(&key, Page::Caches);
        assert!(s.marks.contains_key(&path), "it can be marked by hand");
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review");
        };
        assert!(r.needs_y());
        assert!(!s.confirm(s.dialog_id, Consent::DefaultKey));
    }

    #[test]
    fn r_reads_the_extra_targets_again() {
        let (_d, home, mut s) = session(&["Library/Application Support/MobileSync/Backup/A/x"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Targets);
        let wait = |s: &mut Session, wanted: usize| {
            let deadline = std::time::Instant::now() + Duration::from_secs(120);
            loop {
                s.poll();
                let rows = s
                    .targets
                    .groups
                    .iter()
                    .find(|g| g.title == "Device backups")
                    .map_or(0, |g| g.rows.len());
                if rows == wanted {
                    return;
                }
                assert!(std::time::Instant::now() < deadline, "{rows} rows");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait(&mut s, 1);
        let second = home.join("Library/Application Support/MobileSync/Backup/B");
        std::fs::create_dir_all(second).unwrap();
        assert!(s.scanner.wait_idle(Duration::from_secs(120)));
        assert!(s.rescan_everything().is_some());
        wait(&mut s, 2);
    }

    #[test]
    fn r_on_another_page_leaves_the_apps_unread_until_shown() {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let base = dir.path().canonicalize().unwrap();
        s.set_app_roots(vec![base.join("Applications")], base.join("lib"));
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.show(Screen::Explorer);
        assert!(s.rescan_everything().is_some());
        assert!(!s.apps_looking(), "nothing is read for a page nobody shows");
        s.show(Screen::Uninstall);
        assert!(s.apps_looking());
    }

    #[test]
    fn an_apps_temp_entries_are_listed_locked_when_open_and_never_escalated() {
        use crate::catalog::tempfiles::{TempKind, TempRoot};
        let (dir, _home, mut s) = session(&["a.txt"]);
        let base = dir.path().canonicalize().unwrap();
        let apps = base.join("Applications");
        let contents = apps.join("Toy.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::write(
            contents.join("Info.plist"),
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>"#,
                "<key>CFBundleIdentifier</key><string>com.example.toy</string>",
                "<key>CFBundleName</key><string>Toy</string>",
                "<key>CFBundleExecutable</key><string>Toy</string></dict></plist>",
            ),
        )
        .unwrap();
        let root = base.join("outside");
        crate::testutil::write(&root.join("com.example.toy/f"), 2_000_000);
        crate::testutil::write(&root.join("com.example.toy.busy/f"), 2_000_000);
        crate::testutil::write(&root.join("com.example.toyx/f"), 2_000_000);
        let lsof = format!(
            "p7\ncToy\nn{}\n",
            root.join("com.example.toy.busy/f").display()
        );
        s.runner = Arc::new(FakeRunner::new(&[]).answering(&[("lsof", &lsof)]));
        s.set_temp_roots(vec![TempRoot {
            path: root.clone(),
            kind: TempKind::Temp,
            label: "outside".into(),
        }]);
        s.set_app_roots(vec![apps], base.join("lib"));
        s.show(Screen::Uninstall);
        for _ in 0..24_000 {
            s.poll();
            if !s.apps_looking()
                && !s.targets_building()
                && s.targets
                    .groups
                    .iter()
                    .any(|g| g.section == SectionKind::Apps)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let g = s
            .targets
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        let row = |name: &str| g.rows.iter().find(|r| r.row.path == root.join(name));
        let free = row("com.example.toy").expect("the entry named by the id");
        let busy = row("com.example.toy.busy").expect("id.something");
        assert!(row("com.example.toyx").is_none(), "no dot, no match");
        assert!(free.locked.is_none() && free.kept, "never bulk-marked");
        assert!(busy.locked.as_deref().is_some_and(|l| l.contains("Toy")));
        for r in [free, busy] {
            assert!(
                s.policy.is_temp_entry(&r.row.path),
                "never reaches the elevator"
            );
            assert_ne!(
                s.policy.classify(&r.row.path),
                crate::safety::Safety::Protected
            );
        }
        let key = |p: PathBuf| crate::targets::LineKey::Row {
            group: g.key(),
            path: p,
            command: None,
        };
        // The delete job asks again, though the Caches page was never shown.
        assert!(s.temp_input.is_none());
        let guard = s.temp_guard();
        let busy_now = guard(&[root.join("com.example.toy.busy")]);
        assert_eq!(busy_now.len(), 1, "an app's temp entry is guarded too");
        let (kf, kb) = (
            key(root.join("com.example.toy")),
            key(root.join("com.example.toy.busy")),
        );
        s.toggle_target(&kb, Page::Uninstall);
        assert!(s.marks.is_empty(), "the busy entry refuses");
        s.toggle_target(&kf, Page::Uninstall);
        assert!(s.marks.contains_key(&root.join("com.example.toy")));
    }

    #[test]
    fn showing_caches_reads_the_temp_folders_once() {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let (_root, fake) = with_temp_folder(&mut s, dir.path());
        s.show(Screen::Targets);
        wait_for_temp_rows(&mut s);
        s.show(Screen::Explorer);
        s.show(Screen::Targets);
        let asked = lsof_asked(&fake);
        assert_eq!(asked, 1, "lsof is asked once, not at every visit");
    }

    #[test]
    fn listed_temp_entries_are_markable_and_a_locked_one_is_not() {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let (root, _fake) = with_temp_folder(&mut s, dir.path());
        s.show(Screen::Targets);
        wait_for_temp_rows(&mut s);
        let g = s
            .targets
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Temp)
            .unwrap();
        let key = |name: &str| crate::targets::LineKey::Row {
            group: g.key(),
            path: root.join(name),
            command: None,
        };
        let (free, busy) = (key("free"), key("busy"));
        s.toggle_target(&busy, Page::Caches);
        assert!(s.marks.is_empty(), "the busy entry refuses");
        s.toggle_target(&free, Page::Caches);
        assert!(s.marks.contains_key(&root.join("free")));
    }

    #[test]
    fn a_rescan_reads_the_open_files_again() {
        let (dir, _home, mut s) = session(&["a.txt"]);
        let (_root, fake) = with_temp_folder(&mut s, dir.path());
        s.show(Screen::Targets);
        wait_for_temp_rows(&mut s);
        assert!(s.rescan_everything().is_some());
        while !s.scanner.is_idle() {
            std::thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..24_000 {
            s.poll();
            let asked = lsof_asked(&fake);
            if asked == 2 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("lsof was not asked again after the rescan");
    }

    #[test]
    fn the_delete_guard_reports_only_listed_entries_that_are_open() {
        let (dir, home, mut s) = session(&["a.txt"]);
        let (root, _fake) = with_temp_folder(&mut s, dir.path());
        s.show(Screen::Targets);
        wait_for_temp_rows(&mut s);
        let guard = s.temp_guard();
        let got = guard(&[root.join("free"), root.join("busy"), home.join("a.txt")]);
        assert_eq!(
            got,
            vec![(root.join("busy"), "in use by Safari".to_string())],
            "a path the list never offered is not asked about"
        );
    }
}
