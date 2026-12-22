//! "Is there a newer version?" for the installed apps: the Updates tab of
//! the Uninstall page. Nothing is sent before the user says yes, and nothing
//! at all without a fetcher (`--offline`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use super::{Dialog, Session};
use crate::bg::Work;
use crate::catalog::appmgr::Managers;
use crate::catalog::apppolicy::is_apple_id;
use crate::catalog::apps::{AppBundle, read_bundle};
use crate::catalog::command::{CommandRunner, CommandSpec};
use crate::updates::fetch::Fetcher;
use crate::updates::version::version_gt;
use crate::updates::{Source, Status, appstore, brew, sparkle};

/// Ids of the upgrade commands in the shared selection.
pub(crate) const BREW_UPGRADE: &str = "brew-up:";

/// One app (or cask) that is not known to be current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateRow {
    /// The app, or the cask's folder when the app is not known.
    pub path: PathBuf,
    pub name: String,
    /// The installed version, when known.
    pub from: String,
    pub status: Status,
    /// The upgrade command (Homebrew only).
    pub command: Option<CommandSpec>,
}

pub(crate) struct UpdatesState {
    fetcher: Option<Arc<dyn Fetcher>>,
    consented: bool,
    pub(crate) checked: bool,
    pub(crate) rows: Arc<Vec<UpdateRow>>,
    pub(crate) work: Arc<Work>,
    rx: Option<mpsc::Receiver<Vec<UpdateRow>>>,
    /// What the question on screen is about.
    asked: Option<Job>,
    /// What `open` could not do, told from its thread.
    open_failed: Option<mpsc::Receiver<String>>,
}

impl Default for UpdatesState {
    fn default() -> UpdatesState {
        UpdatesState {
            fetcher: None,
            consented: false,
            checked: false,
            rows: Arc::default(),
            work: Work::new(),
            rx: None,
            asked: None,
            open_failed: None,
        }
    }
}

/// What one check looks at.
struct Job {
    /// Apps to ask Apple or their own feed about.
    apps: Vec<AppBundle>,
    /// The app a cask installed, by token.
    casks: Vec<(String, AppBundle)>,
}

impl UpdatesState {
    pub(crate) fn checking(&self) -> bool {
        self.rx.is_some()
    }

    pub(crate) fn offline(&self) -> bool {
        self.fetcher.is_none()
    }
}

impl Session {
    /// The network, for update checks. None is set by default.
    pub fn set_fetcher(&mut self, fetcher: Arc<dyn Fetcher>) {
        self.updates.fetcher = Some(fetcher);
    }

    fn update_job(&self) -> Option<Job> {
        let mut job = Job {
            apps: Vec::new(),
            casks: Vec::new(),
        };
        for g in &self.apps_input.as_ref()?.installed {
            let token = g
                .managed
                .as_ref()
                .and_then(|m| m.id.strip_prefix("app:brew:"));
            if let Some(token) = token {
                job.casks.push((token.to_string(), g.app.clone()));
            } else if !is_apple_id(&g.app.id)
                && (appstore::from_app_store(&g.app) || sparkle::feed_of(&g.app).is_some())
            {
                job.apps.push(g.app.clone());
            }
        }
        Some(job)
    }

    /// `u` on the Updates tab: ask first, once per run of the app.
    pub fn check_updates(&mut self) {
        if self.dialog.is_some() || self.updates.checking() {
            return;
        }
        if self.updates.offline() {
            self.notice = Some("Update checks are off (--offline): nothing was sent".into());
            return;
        }
        let Some(job) = self.update_job() else {
            self.notice = Some("Still looking at the installed apps".into());
            return;
        };
        if self.updates.consented {
            self.start_update_check(job);
        } else {
            let store = job
                .apps
                .iter()
                .filter(|a| appstore::from_app_store(a))
                .count();
            let feeds = job.apps.len() - store;
            self.updates.asked = Some(job);
            self.open_dialog(Dialog::CheckUpdates { store, feeds });
        }
    }

    /// The yes to the question above.
    pub(crate) fn consent_to_updates(&mut self) {
        self.updates.consented = true;
        // Exactly what the question counted.
        if let Some(job) = self.updates.asked.take() {
            self.start_update_check(job);
        }
    }

    fn start_update_check(&mut self, job: Job) {
        let Some(fetcher) = self.updates.fetcher.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        let work = Work::new();
        work.begin("checking for updates", job.apps.len());
        self.updates.work = Arc::clone(&work);
        self.updates.rx = Some(rx);
        let runner = Arc::clone(&self.runner);
        let home = self.policy.home().to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(check(job, &home, runner.as_ref(), fetcher.as_ref(), &work));
        });
        self.list_is_out_of_date();
    }

    pub(crate) fn poll_updates(&mut self) {
        let failed = self.updates.open_failed.as_ref().map(|rx| rx.try_recv());
        if let Some(Ok(why)) = failed {
            self.updates.open_failed = None;
            self.notice = Some(why);
        }
        let Some(rx) = &self.updates.rx else { return };
        match rx.try_recv() {
            Ok(rows) => {
                self.updates.checked = true;
                self.updates.rows = Arc::new(rows);
            }
            Err(mpsc::TryRecvError::Empty) => return,
            // What was known stays; nothing new may be claimed.
            Err(mpsc::TryRecvError::Disconnected) => {
                self.notice = Some("The update check failed".into());
            }
        }
        self.updates.rx = None;
        self.list_is_out_of_date();
    }

    /// A cask was upgraded (or the upgrade failed): its row is stale.
    pub(crate) fn forget_update(&mut self, command_id: &str) {
        if let Some(token) = command_id.strip_prefix(BREW_UPGRADE) {
            let gone = |r: &UpdateRow| matches!(&r.status, Status::Update { source: Source::Brew { token: t }, .. } if t == token);
            Arc::make_mut(&mut self.updates.rows).retain(|r| !gone(r));
        }
    }

    /// What `o` opens for a row: a store page, or a listed app.
    fn open_target(&self, path: &Path) -> Option<String> {
        let row = self.updates.rows.iter().find(|r| r.path == path)?;
        match &row.status {
            Status::Update {
                source: Source::AppStore { url },
                ..
            } => Some(url.clone()),
            Status::Update {
                source: Source::Brew { .. },
                ..
            } => None,
            // Never anything but an app: a failed `brew` row has brew's path.
            _ => path
                .extension()
                .is_some_and(|e| e == "app")
                .then(|| path.to_string_lossy().into_owned()),
        }
    }

    /// `o` on a row: the App Store page, or the app so it updates itself.
    /// Only what the last check listed is ever opened.
    pub fn open_update(&mut self, path: &Path) {
        let Some(target) = self.open_target(path) else {
            if self
                .updates
                .rows
                .iter()
                .any(|r| r.command.is_some() && r.path == path)
            {
                self.notice = Some("Mark it (space) and review (d) to upgrade".into());
            }
            return;
        };
        self.spawn_open(target);
    }

    /// Can the app of a listed row be started?
    pub fn has_app(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e == "app")
            && self.updates.rows.iter().any(|r| r.path == path)
    }

    /// The row's app itself, whatever its source (`o` opens a store page).
    pub fn open_app(&mut self, path: &Path) {
        if self.has_app(path) {
            self.spawn_open(path.to_string_lossy().into_owned());
        }
    }

    fn spawn_open(&mut self, target: String) {
        // `open` can take seconds for a cold app: not on this thread.
        let (tx, rx) = mpsc::channel();
        self.updates.open_failed = Some(rx);
        let runner = Arc::clone(&self.runner);
        std::thread::spawn(move || {
            let open = CommandSpec::new("/usr/bin/open", &[&target]);
            if runner.query(&open).is_none() {
                let _ = tx.send(format!("Could not open {target}"));
            }
        });
    }
}

/// The installed version as it is now: apps update themselves after the
/// installed apps were looked up.
fn version_now(app: &AppBundle) -> String {
    read_bundle(&app.path).map_or_else(|| app.version.clone(), |b| b.version)
}

/// The last word of `en_DE@rg=…`-like locale names, when it is a country.
fn region_of(locale: &str) -> Option<String> {
    let after = locale.split('@').next()?.rsplit(['_', '-']).next()?;
    (after.len() == 2 && after.chars().all(|c| c.is_ascii_uppercase())).then(|| after.to_string())
}

/// Runs on its own thread, one request at a time.
fn check(
    job: Job,
    home: &Path,
    runner: &dyn CommandRunner,
    fetcher: &dyn Fetcher,
    work: &Work,
) -> Vec<UpdateRow> {
    let ask = |program: &str, args: &[&str]| runner.query(&CommandSpec::new(program, args));
    let region = ask("/usr/bin/defaults", &["read", "-g", "AppleLocale"])
        .and_then(|l| region_of(&l))
        .unwrap_or_else(|| "US".into());
    let macos = ask("/usr/bin/sw_vers", &["-productVersion"]).unwrap_or_default();
    let mut rows = Vec::new();
    let managers = Managers::system();
    for brew_at in &managers.brew {
        if !runner.available(&brew_at.to_string_lossy()) {
            continue;
        }
        let outdated = match brew::brew_outdated(brew_at, runner) {
            Ok(list) => list,
            Err(why) => {
                rows.push(UpdateRow {
                    path: brew_at.clone(),
                    name: "Homebrew casks".into(),
                    from: String::new(),
                    status: Status::NotChecked(why),
                    command: None,
                });
                continue;
            }
        };
        for (token, newest) in outdated {
            let app = job.casks.iter().find(|(t, _)| *t == token).map(|(_, a)| a);
            let from = app.map(version_now);
            // `--greedy` lists casks whose app already updated itself (and
            // `latest` ones, which cannot be compared).
            let release = newest.split(',').next().unwrap_or_default();
            if from.as_ref().is_some_and(|v| !version_gt(release, v)) {
                continue;
            }
            let room = brew_at.ancestors().nth(2).unwrap_or(Path::new("/"));
            let command =
                CommandSpec::new(&brew_at.to_string_lossy(), &["upgrade", "--cask", &token])
                    .with_cwd(home);
            rows.push(UpdateRow {
                path: app.map_or_else(|| room.join("Caskroom").join(&token), |a| a.path.clone()),
                name: app.map_or_else(|| token.clone(), |a| a.name.clone()),
                from: from.unwrap_or_default(),
                status: Status::Update {
                    newest,
                    source: Source::Brew { token },
                },
                command: Some(command),
            });
        }
    }
    for (at, app) in job.apps.iter().enumerate() {
        work.stage(at, job.apps.len(), &app.name);
        let mut app = app.clone();
        app.version = version_now(&app);
        let app = &app;
        let status = if appstore::from_app_store(app) {
            appstore::app_store(app, &region, fetcher)
        } else {
            sparkle::sparkle(app, &macos, fetcher)
        };
        if status != Status::Current {
            rows.push(UpdateRow {
                path: app.path.clone(),
                name: app.name.clone(),
                from: app.version.clone(),
                status,
                command: None,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::appmgr::ManagedApp;
    use crate::catalog::appsdata::{AppGroup, AppsInput};
    use crate::catalog::command::FakeRunner;
    use crate::catalog::leftovers::LeftoversState;
    use crate::session::Consent;
    use crate::targets::{LineKey, Page, RowKind, SectionKind, TRow};
    use crate::updates::fetch::testing::FakeFetcher;
    use std::time::{Duration, Instant};

    const BREW: &str = "/opt/homebrew/bin/brew";
    const FEED: &[u8] = include_bytes!("../../tests/fixtures/updates/appcast.xml");

    fn app(apps: &Path, name: &str, feed: Option<&str>) -> AppBundle {
        let path = apps.join(format!("{name}.app"));
        std::fs::create_dir_all(path.join("Contents")).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), format!("com.x.{name}").into());
        info.insert("CFBundleShortVersionString".into(), "0.80".into());
        if let Some(url) = feed {
            info.insert("SUFeedURL".into(), url.into());
            info.insert("CFBundleVersion".into(), "100".into());
        }
        plist::Value::Dictionary(info)
            .to_file_xml(path.join("Contents/Info.plist"))
            .unwrap();
        AppBundle {
            executable: path.join("Contents/MacOS").join(name),
            id: format!("com.x.{name}"),
            name: name.into(),
            version: "1.0".into(),
            owner: "u".into(),
            last_used: 0,
            path,
        }
    }

    /// A session that knows a self-updating app and an outdated cask.
    fn setup() -> (tempfile::TempDir, Session, Arc<FakeFetcher>) {
        let (d, home, mut s) = crate::testutil::session(&["x"]);
        let apps = home.join("Applications");
        let group = |app, managed| AppGroup {
            app,
            parts: Vec::new(),
            managed,
        };
        let cask = ManagedApp {
            id: "app:brew:rectangle".into(),
            spec: CommandSpec::new(BREW, &["uninstall", "--cask", "rectangle"]),
        };
        s.apps_input = Some(Arc::new(AppsInput {
            installed: vec![
                group(app(&apps, "Feedy", Some("https://x/appcast.xml")), None),
                group(app(&apps, "Rectangle", None), Some(cask)),
            ],
            leftovers: LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }));
        let json = include_str!("../../tests/fixtures/updates/brew.json");
        s.runner = Arc::new(FakeRunner::new(&["brew"]).answering(&[
            ("outdated", json),
            ("sw_vers", "15.6"),
            ("defaults", "en_DE"),
        ]));
        s.show(crate::session::Screen::Uninstall);
        let fetcher = Arc::new(FakeFetcher::default().answering("appcast", 200, FEED));
        (d, s, fetcher)
    }

    fn wait(s: &mut Session) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while s.updates.checking() || s.targets_building() || !s.targets_synced {
            assert!(Instant::now() < deadline);
            s.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn rows(s: &Session) -> Vec<TRow> {
        s.targets
            .groups
            .iter()
            .filter(|g| g.section == SectionKind::Updates)
            .flat_map(|g| g.rows.clone())
            .collect()
    }

    /// The line of the update row for `path`.
    fn key(s: &Session, path: &Path) -> LineKey {
        let all = crate::filter::parse("");
        s.targets
            .lines(&all, Page::Uninstall)
            .into_iter()
            .filter(|l| s.targets.section_of(*l) == Some(SectionKind::Updates))
            .filter_map(|l| s.targets.key_of(l))
            .find(|k| matches!(k, LineKey::Row { path: p, .. } if p == path))
            .unwrap()
    }

    fn checked() -> (tempfile::TempDir, Session) {
        let (d, mut s, fetcher) = setup();
        s.set_fetcher(fetcher);
        s.check_updates();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        wait(&mut s);
        (d, s)
    }

    #[test]
    fn nothing_is_fetched_before_consent() {
        let (_d, mut s, fetcher) = setup();
        s.set_fetcher(fetcher.clone());
        s.check_updates();
        assert!(matches!(
            s.dialog,
            Some(Dialog::CheckUpdates { store: 0, feeds: 1 })
        ));
        // Enter is not a yes.
        assert!(!s.confirm(s.dialog_id, Consent::DefaultKey));
        assert!(!s.updates.checking());
        assert!(fetcher.asked.lock().unwrap().is_empty());
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        wait(&mut s);
        assert_eq!(*fetcher.asked.lock().unwrap(), ["https://x/appcast.xml"]);
    }

    #[test]
    fn offline_makes_no_call() {
        let (_d, mut s, _fetcher) = setup();
        s.check_updates();
        assert!(s.dialog.is_none() && !s.updates.checking());
        assert!(
            s.notice
                .as_deref()
                .unwrap_or_default()
                .contains("--offline")
        );
    }

    #[test]
    fn brew_row_is_a_command_needing_y() {
        let (_d, mut s) = checked();
        let row = rows(&s).into_iter().find(TRow::is_command).unwrap();
        let RowKind::Command { id, spec, .. } = &row.kind else {
            unreachable!()
        };
        assert_eq!(id, "brew-up:rectangle");
        assert_eq!(spec.display(), "brew upgrade --cask rectangle");
        s.toggle_target(&key(&s, &row.row.path), Page::Uninstall);
        s.open_review();
        assert!(!s.confirm(s.dialog_id, Consent::DefaultKey));
    }

    #[test]
    fn rows_say_may_exist_for_sparkle() {
        let (_d, mut s) = checked();
        let row = rows(&s).into_iter().find(|r| !r.is_command()).unwrap();
        assert!(row.locked.as_deref().unwrap().contains("may exist"),);
        // Never markable: the row is the app itself.
        s.toggle_target(&key(&s, &row.row.path), Page::Uninstall);
        assert!(s.marks.is_empty());
    }

    #[test]
    fn the_region_comes_from_the_locale() {
        assert_eq!(region_of("en_DE@rg=atzzzz").as_deref(), Some("DE"));
        assert_eq!(region_of("zh-Hans-CN").as_deref(), Some("CN"));
        assert_eq!(region_of("en"), None);
    }

    #[test]
    fn o_opens_only_a_store_page_or_an_app() {
        let (_d, mut s) = checked();
        let row = |path: &str, status| UpdateRow {
            path: path.into(),
            name: "n".into(),
            from: String::new(),
            status,
            command: None,
        };
        let failed = Status::NotChecked("brew outdated failed".into());
        s.updates.rows = Arc::new(vec![row("/opt/homebrew/bin/brew", failed.clone())]);
        assert_eq!(s.open_target(Path::new("/opt/homebrew/bin/brew")), None);
        s.updates.rows = Arc::new(vec![row("/Applications/X.app", failed)]);
        let got = s.open_target(Path::new("/Applications/X.app"));
        assert_eq!(got.as_deref(), Some("/Applications/X.app"));
        assert_eq!(s.open_target(Path::new("/Applications/Y.app")), None);
    }

    #[test]
    fn a_cask_older_than_the_installed_app_is_not_an_update() {
        let (_d, mut s, fetcher) = setup();
        // The app updated itself since the lookup of installed apps.
        let path = s.apps_input.as_ref().unwrap().installed[1].app.path.clone();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "com.x.Rectangle".into());
        info.insert("CFBundleShortVersionString".into(), "0.90".into());
        plist::Value::Dictionary(info)
            .to_file_xml(path.join("Contents/Info.plist"))
            .unwrap();
        s.set_fetcher(fetcher);
        s.check_updates();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        wait(&mut s);
        assert!(rows(&s).iter().all(|r| !r.is_command()));
    }

    #[test]
    fn a_check_that_dies_is_not_up_to_date() {
        struct Dies;
        impl Fetcher for Dies {
            fn get(&self, _: &str) -> Result<(u16, Vec<u8>), String> {
                panic!("test: the check thread dies")
            }
        }
        let (_d, mut s, _fetcher) = setup();
        s.set_fetcher(Arc::new(Dies));
        s.check_updates();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        wait(&mut s);
        assert!(!s.updates.checked);
        assert!(s.notice.as_deref().unwrap_or_default().contains("failed"));
    }
}
