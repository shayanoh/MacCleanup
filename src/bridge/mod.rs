//! The seam between a `Session` and a web page. No window toolkit in here: it
//! turns the session into [`Snapshot`]s and accepts [`Command`]s that name
//! things only by ids the last snapshot handed out, so the page can neither
//! send a path nor reach a rule the session enforces.

mod browse;
mod dialogs;
mod docker;
mod home;
mod lists;
mod snapshot;
mod timemachine;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use thiserror::Error;

use crate::catalog::CommandSpec;
use crate::scan::{Node, Row, row_space};
use crate::session::{
    Change, Consent, Dialog, DialogId, ForeverTarget, Review, ReviewItem, Screen, Session, SortBy,
    cmp_rows,
};
use crate::targets::{LineKey, Page, SectionKind};
use crate::usage::Usage;

pub use browse::{BrowseView, CrumbView, EntryView};
pub use dialogs::SnapshotFigureView;
pub use dialogs::{
    CommandView, DialogBody, DialogView, DockerFigureView, OutcomeView, REVIEW_CAP, ReviewItemView,
    ReviewView,
};
pub use docker::{
    DockerBandView, DockerDetailView, DockerLineView, DockerPageView, DockerStatusView,
    DockerTabView, DockerTotalsView, FreesView, StripView, TextLineView,
};
pub use home::{HomeFolderView, HomeView, ReminderView};
pub use lists::{
    DetailView, GraphGroupView, HolderView, LINE_CAP, LineView, ListView, SpaceViewOut, TabView,
};
pub use snapshot::{
    ExplorerDetail, ExplorerView, Focus, GaugeView, HeldItemView, HeldView, KidView, MarkView,
    RowView, Snapshot, StatusView, TrayView, WorkView, clean_name,
};
pub use timemachine::{SnapRowView, TimeMachineView};

/// Rows sent per snapshot. (shortcut: the first rows only; windows over long
/// folders come with the real Explorer.)
pub const ROW_CAP: usize = 500;

/// The page marks are made on.
const PAGE: &str = "explorer";
/// The ToBeDeleted page.
const HELD_PAGE: &str = "tobedeleted";

/// Longest filter text kept (the rest is cut).
const FILTER_MAX: usize = 200;
/// Only the first rows get their sub-folders: only big tiles show them.
const KIDS_ROWS: usize = 40;
const KIDS_CAP: usize = 12;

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
    /// Search for duplicates and open the page: the folder the Explorer shows,
    /// or (from the Duplicates page) everything that was scanned.
    FindDuplicates,
    /// Ask about newer versions (the Updates tab).
    CheckUpdates,
    /// Open what an update row points at.
    OpenUpdate {
        id: String,
    },
    /// Make this copy the one that stays.
    KeepCopy {
        id: String,
    },
    CancelDuplicates,
    /// Sort by this column; again on the same one reverses.
    SetSort {
        by: SortKey,
    },
    /// Filter the folder shown (fzf-style; empty clears).
    SetFilter {
        text: String,
    },
    Show {
        page: PageName,
    },
    /// Fold or open the group a list line stands for.
    SetFold {
        id: String,
        open: bool,
    },
    FoldAll {
        open: bool,
    },
    /// Show another part of a page that has tabs.
    SetTab {
        tab: String,
    },
    /// Show the details of a list line or an Explorer row, or of none.
    Inspect {
        id: Option<String>,
    },
    /// Mark a row's folder and every folder sharing its data.
    MarkRelated {
        id: String,
    },
    /// Start the app of an update row.
    OpenApp {
        id: String,
    },
    /// Go to an update row's app on the Apps tab.
    ShowInUninstall {
        id: String,
    },
    /// Open the Explorer where a list row's folder is.
    ShowInExplorer {
        id: String,
    },
    /// Time Machine: mark every snapshot, or unmark them all.
    MarkSnapshots {
        marked: bool,
    },
    /// Time Machine: work out what one snapshot (or, with no id, each of
    /// them) holds.
    Measure {
        id: Option<String>,
    },
    /// Open the Explorer inside one of Home's folders.
    OpenHomeFolder {
        id: String,
    },
    /// Scan again: everything, or (in the Explorer) the folder shown.
    Rescan {
        all: bool,
    },
    Restore {
        id: String,
    },
    AskDeleteForever {
        id: String,
    },
    AskEmptyAll,
    /// Docker: mark (or unmark) the containers that must go before an item.
    MarkNeeded {
        id: String,
        marked: bool,
    },
    /// Docker: list the files of an image or volume, read-only.
    LookInside {
        id: String,
    },
    /// In the file browser: a folder, or a crumb above.
    BrowseTo {
        id: String,
    },
    BrowseBack,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    Name,
    Size,
    Disk,
    Frees,
    Modified,
    /// Docker's columns.
    LastUsed,
    Created,
}

impl SortKey {
    /// The Explorer's and the lists' column; Docker's own have none.
    fn column(self) -> Option<SortBy> {
        match self {
            SortKey::Name => Some(SortBy::Name),
            SortKey::Size => Some(SortBy::Size),
            SortKey::Disk => Some(SortBy::Disk),
            SortKey::Frees => Some(SortBy::Frees),
            SortKey::Modified => Some(SortBy::Modified),
            SortKey::LastUsed | SortKey::Created => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Size => "size",
            SortKey::Disk => "disk",
            SortKey::Frees => "frees",
            SortKey::Modified => "modified",
            SortKey::LastUsed => "last_used",
            SortKey::Created => "created",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PageName {
    Home,
    #[serde(rename = "time_machine")]
    TimeMachine,
    Explorer,
    Tobedeleted,
    Caches,
    Runtimes,
    Uninstall,
    Leftovers,
    Docker,
    Duplicates,
}

impl PageName {
    fn name(self) -> &'static str {
        match self {
            PageName::Home => "home",
            PageName::TimeMachine => "time_machine",
            PageName::Explorer => PAGE,
            PageName::Tobedeleted => HELD_PAGE,
            PageName::Caches => "caches",
            PageName::Runtimes => "runtimes",
            PageName::Uninstall => "uninstall",
            PageName::Leftovers => "leftovers",
            PageName::Docker => "docker",
            PageName::Duplicates => "duplicates",
        }
    }

    fn screen(self) -> Screen {
        match self {
            PageName::Home => Screen::Home,
            PageName::TimeMachine => Screen::Snapshots,
            PageName::Explorer => Screen::Explorer,
            PageName::Tobedeleted => Screen::Holding,
            PageName::Caches => Screen::Targets,
            PageName::Runtimes => Screen::Runtimes,
            PageName::Uninstall => Screen::Uninstall,
            PageName::Leftovers => Screen::Leftovers,
            PageName::Docker => Screen::Docker,
            PageName::Duplicates => Screen::Duplicates,
        }
    }

    /// The sections this page lists, if it is a list page.
    fn list(self) -> Option<Page> {
        match self {
            PageName::Home
            | PageName::TimeMachine
            | PageName::Explorer
            | PageName::Tobedeleted
            | PageName::Docker => None,
            PageName::Caches => Some(Page::Caches),
            PageName::Runtimes => Some(Page::Runtimes),
            PageName::Uninstall => Some(Page::Uninstall),
            PageName::Leftovers => Some(Page::Leftovers),
            PageName::Duplicates => Some(Page::Duplicates),
        }
    }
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
    /// What the yes would run or delete. A yes is refused if this no longer
    /// matches, whatever changed it while the question was open.
    pub runs: String,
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
    sort: SortKey,
    reversed: bool,
    /// The column those sort by.
    column: SortBy,
    filter: String,
    page: PageName,
    animate: bool,
    /// The whole volume, for the gauge.
    disk_total: u64,
    /// The ids of held items the last snapshot listed, and which listing.
    held_table: Vec<String>,
    held_epoch: u64,
    /// The list line whose details are wanted.
    inspected: Option<LineKey>,
    /// The Explorer row whose details are wanted.
    looked: Option<PathBuf>,
    /// The part of Caches & Projects shown.
    tab: SectionKind,
    /// The part of Uninstall shown.
    uninstall_tab: SectionKind,
    /// The filter and inspected line of each list page left, by page name.
    places: HashMap<&'static str, (String, Option<LineKey>)>,
    /// The list page the Explorer was opened from, while that way is open.
    back: Option<PageName>,
    /// The folder and row the Explorer was asked to select.
    focus: Option<(PathBuf, Focus)>,
    /// The list line asked for, until the page or its part changes.
    list_focus: Option<Focus>,
    focus_seq: u64,
    /// Full Disk Access is off, so some folders cannot be read.
    fda_missing: bool,
    /// The list lines the last snapshot named.
    line_table: HashMap<String, LineKey>,
    /// The folders Home last listed: all a Home folder id can name.
    home_table: Vec<PathBuf>,
    /// The snapshots Time Machine last listed: all a snapshot id can name.
    snap_table: Vec<crate::snapshots::Snapshot>,
    /// The paths the last snapshot listed: all a row id can name.
    table: Vec<PathBuf>,
    seq: u64,
    last_json: Option<String>,
    /// The folder shown, listed and sorted, and when and how it was read.
    rows: Vec<Row>,
    listed_at: Option<Instant>,
    listed_idle: bool,
    /// Something happened that makes `rows` out of date.
    dirty: bool,
    docker: docker::DockerSide,
    browse: browse::BrowseSide,
}

impl Bridge {
    pub fn new(mut session: Session) -> Bridge {
        session.show(crate::session::Screen::Explorer);
        let root = Arc::clone(&session.root);
        // Only the gauge needs it; 0 draws as unknown.
        let disk_total = crate::volume::total_space(&root.path).unwrap_or(0);
        Bridge {
            session,
            stack: vec![root],
            sort: SortKey::Disk,
            reversed: false,
            column: SortBy::Disk,
            docker: docker::DockerSide::new(),
            browse: browse::BrowseSide::default(),
            filter: String::new(),
            page: PageName::Explorer,
            animate: true,
            disk_total,
            held_table: Vec::new(),
            held_epoch: 0,
            inspected: None,
            looked: None,
            tab: SectionKind::Projects,
            uninstall_tab: SectionKind::Apps,
            places: HashMap::new(),
            back: None,
            focus: None,
            list_focus: None,
            focus_seq: 0,
            fda_missing: false,
            line_table: HashMap::new(),
            table: Vec::new(),
            home_table: Vec::new(),
            snap_table: Vec::new(),
            seq: 0,
            last_json: None,
            rows: Vec::new(),
            listed_at: None,
            listed_idle: false,
            dirty: true,
        }
    }

    /// `--no-animation`.
    pub fn set_fda_missing(&mut self, missing: bool) {
        self.fda_missing = missing;
    }

    pub fn set_animate(&mut self, animate: bool) {
        self.animate = animate;
    }

    /// Take in finished background work without building a snapshot.
    pub fn tick(&mut self) {
        let changes = self.session.poll();
        self.apply(changes);
        self.poll_listing();
    }

    /// The session decided the app should end.
    pub fn should_quit(&self) -> bool {
        self.session.should_quit
    }

    /// Is a move, delete or command still running?
    pub fn busy(&self) -> bool {
        self.session.job.is_some() || self.session.cmd_job.is_some()
    }

    /// The last thing before the process ends, also on a quit that cannot be
    /// cancelled: block until no job runs, then say what the session did.
    pub fn finish_for_exit(&mut self) -> String {
        self.session.finish_now();
        let free = crate::volume::free_space(&self.stack[0].path).unwrap_or(self.session.free_now);
        self.session
            .accounting
            .summary(free)
            .unwrap_or_else(|| "MacCleanup: nothing was deleted this session.".to_string())
    }

    fn current(&self) -> &Arc<Node> {
        &self.stack[self.stack.len() - 1]
    }

    fn explorer_detail(&self, shown: bool) -> Option<ExplorerDetail> {
        let path = self.looked.as_ref().filter(|_| shown)?;
        let row = self.rows.iter().find(|r| r.path == *path)?;
        let (space, complete) = row_space(row)?;
        Some(ExplorerDetail {
            key: snapshot::row_key(path),
            frees_now: space.frees_now,
            snapshots: space.snapshots,
            shared_outside: space.shared_outside,
            shared_inside: space.shared_inside,
            saved: space.saved,
            complete,
        })
    }

    /// Take in finished background work and say what the page should show.
    pub fn snapshot(&mut self) -> Snapshot {
        self.tick();
        let list = self.list_view();
        let focus = self.focus_view();
        let docker = self.docker_view();
        let browse = self.browse_view();
        let home = self.home_view();
        let time_machine = self.time_machine_view();
        // Only the Explorer lists a folder: nothing is read or sent elsewhere.
        let no_folder = list.is_some()
            || docker.is_some()
            || browse.is_some()
            || matches!(self.page, PageName::Home | PageName::TimeMachine);
        if !no_folder {
            self.refresh_rows();
            // A row another page asked for is sent even from beyond the cap.
            if let Some(focus) = &focus
                && let Some(at) = self
                    .rows
                    .iter()
                    .skip(ROW_CAP)
                    .position(|r| snapshot::row_key(&r.path) == focus.key)
            {
                self.rows.swap(ROW_CAP - 1, ROW_CAP + at);
            }
        }
        let rows: &[Row] = if no_folder { &[] } else { &self.rows };
        let table: Vec<PathBuf> = rows.iter().take(ROW_CAP).map(|r| r.path.clone()).collect();
        self.table = table;
        let views = rows
            .iter()
            .take(ROW_CAP)
            .enumerate()
            .map(|(i, r)| RowView {
                id: row_id(&r.path),
                key: snapshot::row_key(&r.path),
                name: clean_name(&r.name),
                is_dir: r.is_dir,
                size: r.size,
                disk: r.disk,
                frees: r.frees,
                mtime: r.mtime,
                mark: (&self.session.mark_state(&r.path)).into(),
                queued: r.queued(),
                scanning: (!r.queued() && r.scanning).then_some(r.files),
                safety: dialogs::safety_name(self.session.policy.classify(&r.path)),
                kids: if i < KIDS_ROWS {
                    self.kids(r)
                } else {
                    Vec::new()
                },
            })
            .collect();
        let total_rows = rows.len();
        let rows_shown = !no_folder;
        let held = self.held_view();
        let detail = self.explorer_detail(rows_shown);
        Snapshot {
            seq: self.seq,
            screen: self.page.name(),
            animate: self.animate,
            free_now: self.session.free_now,
            notice: self.session.notice.as_deref().map(snapshot::clean_text),
            dialog: self
                .session
                .dialog
                .as_ref()
                .map(|d| dialogs::dialog_view(d, &self.session)),
            status: self.status_view(),
            explorer: ExplorerView {
                sort: self.sort.name(),
                reversed: self.reversed,
                filter: self.filter.clone(),
                path: clean_name(self.current().path.as_os_str()),
                can_go_up: self.stack.len() > 1,
                scanning: !self.session.scanner.is_idle(),
                total_rows,
                rows: views,
                focus,
                back: self.back.map(PageName::name),
                detail,
            },
            list,
            docker,
            browse,
            home,
            time_machine,
            tray: self.tray_view(),
            gauge: GaugeView {
                total: self.disk_total,
                free_now: self.session.free_now,
                free_start: self.session.accounting.free_at_start(),
                pending: self.session.accounting.pending().disk,
            },
            held,
        }
    }

    fn change_page(&mut self, page: PageName) {
        // A list page keeps its filter and inspected line for when it is
        // shown again; the Explorer's filter belongs to its folder.
        if page != self.page {
            let filter = std::mem::take(&mut self.filter);
            let inspected = self.inspected.take();
            if self.page.list().is_some() || self.page == PageName::Docker {
                self.places.insert(self.page.name(), (filter, inspected));
            }
            (self.filter, self.inspected) = self.places.remove(page.name()).unwrap_or_default();
            self.line_table.clear();
            self.home_table.clear();
            self.snap_table.clear();
            self.docker.forget_ids();
            self.back = None;
            self.list_focus = None;
        }
        self.page = page;
        self.dirty = true;
        self.session.show(page.screen());
    }

    /// The row asked for, until another folder is shown.
    fn focus_view(&mut self) -> Option<Focus> {
        let here = &self.stack[self.stack.len() - 1].path;
        if self.focus.as_ref().is_some_and(|(dir, _)| dir != here) {
            self.focus = None;
        }
        self.focus.as_ref().map(|(_, f)| f.clone())
    }

    fn status_view(&self) -> StatusView {
        let s = &self.session;
        let root = &self.stack[0].path;
        StatusView {
            scanning: !s.scanner.is_idle(),
            files: s.scanner.stats().files,
            tools: s
                .tools_looking()
                .then(|| WorkView::of(&s.tools_work, "looking for installed tools")),
            apps: s
                .apps_looking()
                .then(|| WorkView::of(&s.apps_work, "looking at the installed apps")),
            building: s
                .dups
                .searching()
                .then(|| WorkView::of(&s.dups.work, "comparing files"))
                .or_else(|| {
                    s.updates
                        .checking()
                        .then(|| WorkView::of(&s.updates.work, "checking for updates"))
                })
                .or_else(|| {
                    s.targets_building()
                        .then(|| WorkView::of(&s.build_work, "building the list"))
                }),
            fda_missing: self.fda_missing,
            root_note: (root != s.policy.home()).then(|| {
                format!(
                    "scan root is {}: only what is under it is listed",
                    clean_name(root.as_os_str())
                )
            }),
        }
    }

    /// Scan again, as `r`/`R` do in the terminal app. A list page is built
    /// from the whole tree, so there it is always everything.
    fn rescan(&mut self, all: bool) {
        match self.page {
            PageName::Tobedeleted => return,
            // The Docker page is not built from the scan: read Docker again.
            PageName::Docker if self.browsing() => return self.session.browse_reload(),
            PageName::Docker => return self.session.reload_docker(),
            PageName::TimeMachine => return self.session.reload_snapshots(),
            _ => {}
        }
        if !self.session.scanner.is_idle() {
            self.session.notice = Some("A scan is still running. Wait for it to finish.".into());
            return;
        }
        if all || self.page != PageName::Explorer || self.stack.len() == 1 {
            let Some(root) = self.session.rescan_everything() else {
                return;
            };
            // Another folder is shown now, so its filter goes.
            if self.page == PageName::Explorer && self.stack.len() > 1 {
                self.filter.clear();
            }
            self.stack = vec![root];
            self.session.notice = Some("Rescanning everything...".into());
        } else {
            let current = Arc::clone(self.current());
            let Some(fresh) = self.session.rescan_folder(&current) else {
                return;
            };
            let name = clean_name(&fresh.name);
            let last = self.stack.len() - 1;
            self.stack[last] = fresh;
            self.session.notice = Some(format!("Rescanning {name}..."));
        }
        self.dirty = true;
    }

    fn kids(&self, row: &Row) -> Vec<KidView> {
        let Some(node) = &row.node else {
            return Vec::new();
        };
        let mut kids: Vec<(u64, Arc<Node>)> = node
            .children()
            .into_iter()
            .map(|n| (n.disk(), n))
            .filter(|(disk, _)| *disk > 0)
            .collect();
        kids.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        kids.truncate(KIDS_CAP);
        kids.into_iter()
            .map(|(disk, n)| KidView {
                name: n.path.file_name().map(clean_name).unwrap_or_default(),
                disk,
                safety: dialogs::safety_name(self.session.policy.classify(&n.path)),
            })
            .collect()
    }

    fn held_view(&mut self) -> HeldView {
        let table: Vec<String> = self.session.held.iter().map(|h| h.id.clone()).collect();
        if table != self.held_table {
            self.held_epoch += 1;
            self.held_table = table;
        }
        HeldView {
            disk: self.session.held.iter().map(|h| h.disk).sum(),
            items: self
                .session
                .held
                .iter()
                .take(ROW_CAP)
                .enumerate()
                .map(|(i, h)| HeldItemView {
                    id: format!("{}:{i}", self.held_epoch),
                    name: snapshot::clean_text(&h.held_name),
                    original: clean_name(h.original.as_os_str()),
                    size: h.size,
                    disk: h.disk,
                    deleted_at: h.deleted_at,
                })
                .collect(),
        }
    }

    /// The held item an id names, if the last snapshot handed it out.
    fn resolve_held(&self, id: &str) -> Result<String, CommandError> {
        let (epoch, index) = parse_id(id)?;
        if epoch != self.held_epoch {
            return Err(CommandError::UnknownRow);
        }
        self.held_table
            .get(index)
            .cloned()
            .ok_or(CommandError::UnknownRow)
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

    /// Forget what was sent, so the next `snapshot_if_changed` returns one.
    pub fn resend(&mut self) {
        self.last_json = None;
    }

    /// Run a command from the page. Nothing changes when it is refused.
    pub fn handle(&mut self, command: Command) -> Result<Outcome, CommandError> {
        if self.session.should_quit && matches!(command, Command::Confirm { .. }) {
            return Err(quitting());
        }
        // Like the terminal app: an old notice goes away with the next act.
        self.session.notice = None;
        self.session.notice_shown = None; // the same words again get 5 s again
        if let Command::Confirm { dialog } = command {
            let id = self.dialog_named(dialog)?;
            // Docker would refuse part of it: do not even ask.
            self.not_blocked()?;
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
    /// about and would still do the same. The only place `Consent::Explicit`
    /// is given.
    pub fn confirm_after_native(&mut self, asked: &NativePrompt) -> Result<(), CommandError> {
        // A job started now would be cut off by the exit.
        if self.session.should_quit {
            return Err(quitting());
        }
        let id = self.dialog_named(asked.dialog)?;
        if self.native_prompt(id).map(|p| p.runs) != Some(asked.runs.clone()) {
            return Err(CommandError::Refused(
                "what would run changed; look at it again".into(),
            ));
        }
        if self.session.confirm(id, Consent::Explicit) {
            Ok(())
        } else {
            Err(self.refused("that needs the commands to be seen first"))
        }
    }

    /// Refuses a review that holds something Docker would refuse.
    fn not_blocked(&self) -> Result<(), CommandError> {
        match &self.session.dialog {
            Some(Dialog::Review(r) | Dialog::Irreversible(r)) => match r.problems.first() {
                Some(why) => Err(CommandError::Refused(snapshot::clean_text(why))),
                None => Ok(()),
            },
            _ => Ok(()),
        }
    }

    /// Words for the native question when the dialog needs an explicit yes.
    fn native_prompt(&self, id: DialogId) -> Option<NativePrompt> {
        let (title, body, runs) = match self.session.dialog.as_ref()? {
            Dialog::Review(r) if r.needs_y() && r.commands.is_empty() => (
                "Move with your password?".to_string(),
                format!(
                    "{} item(s) move to “To Be Deleted”. macOS will ask for your password for the ones you cannot move yourself.{}",
                    r.items.len(),
                    listing(&r.items)
                ),
                will_run(r),
            ),
            Dialog::Review(r) if r.needs_y() => (
                "Run these commands?".to_string(),
                format!(
                    "{} folder(s) move to “To Be Deleted” and {} command(s) run. Commands cannot be undone.{}{}",
                    r.items.len(),
                    command_count(r),
                    listing(&r.items),
                    command_listing(r)
                ),
                will_run(r),
            ),
            Dialog::Irreversible(r) => (
                "Delete for good?".to_string(),
                format!(
                    "{} item(s), {} on disk, are deleted now. This cannot be undone.{}{}",
                    r.items.len(),
                    crate::fmt::human_size(r.total.disk),
                    listing(&r.items),
                    command_listing(r)
                ),
                will_run(r),
            ),
            Dialog::ConfirmForever(target) => match target {
                ForeverTarget::Item { id, name, usage } => (
                    "Delete for good?".to_string(),
                    format!(
                        "{} ({}) in “To Be Deleted” is deleted now. This cannot be undone.",
                        snapshot::clean_text(name),
                        crate::fmt::human_size(usage.disk)
                    ),
                    format!("held {id}"),
                ),
                ForeverTarget::All { count, usage } => (
                    "Delete for good?".to_string(),
                    format!(
                        "All {count} item(s) in “To Be Deleted” ({}) are deleted now. This cannot be undone.",
                        crate::fmt::human_size(usage.disk)
                    ),
                    format!("all {count}"),
                ),
            },
            Dialog::CheckUpdates { store, feeds } => (
                "Check for updates?".to_string(),
                crate::bridge::dialogs::update_question(*store, *feeds),
                format!("updates {store} {feeds}"),
            ),
            Dialog::ConfirmRestore(t) => (
                "Restore with your password?".to_string(),
                format!(
                    "{} goes back to {} and is given back to its owner. macOS asks for your password.",
                    snapshot::clean_text(&t.name),
                    snapshot::clean_text(&t.original.to_string_lossy())
                ),
                format!("restore {}", t.id),
            ),
            Dialog::QuitWarning(w) => (
                "Quit and leave items waiting?".to_string(),
                format!(
                    "{} item(s), {}, are still waiting in “To Be Deleted”.",
                    w.count,
                    crate::fmt::human_size(w.usage.disk)
                ),
                "quit".to_string(),
            ),
            _ => return None,
        };
        Some(NativePrompt {
            dialog: id.raw(),
            title,
            body,
            runs,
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
                self.filter.clear();
                self.dirty = true;
                Ok(())
            }
            Command::Up => {
                if self.stack.len() > 1 {
                    self.stack.pop();
                    self.filter.clear();
                    self.dirty = true;
                }
                Ok(())
            }
            Command::ToggleMark { page, id } => {
                if self.page == PageName::TimeMachine {
                    if page != self.page.name() {
                        return Err(CommandError::WrongPage);
                    }
                    return self.toggle_snapshot_row(&id);
                }
                if self.page == PageName::Docker {
                    if page != self.page.name() {
                        return Err(CommandError::WrongPage);
                    }
                    return self.toggle_docker(&id);
                }
                if let Some(list) = self.page.list() {
                    if page != self.page.name() {
                        return Err(CommandError::WrongPage);
                    }
                    let key = self.resolve_line(&id)?;
                    // What cannot be marked is said in the session's notice.
                    self.session.toggle_target(&key, list);
                    return Ok(());
                }
                if page != PAGE || self.page != PageName::Explorer {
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
            Command::FindDuplicates => {
                let dir = match self.page {
                    PageName::Explorer => self.stack.last(),
                    PageName::Duplicates => self.stack.first(),
                    _ => return Err(CommandError::WrongPage),
                };
                let Some(dir) = dir.map(|n| n.path.clone()) else {
                    return Err(CommandError::UnknownRow);
                };
                self.session.find_duplicates(dir);
                self.handle(Command::Show {
                    page: PageName::Duplicates,
                })
                .map(|_| ())
            }
            Command::KeepCopy { id } => {
                if self.page != PageName::Duplicates {
                    return Err(CommandError::WrongPage);
                }
                let LineKey::Row { path, .. } = self.resolve_line(&id)? else {
                    return Err(CommandError::UnknownRow);
                };
                self.session.keep_duplicate(&path);
                Ok(())
            }
            Command::CheckUpdates => {
                if self.page != PageName::Uninstall {
                    return Err(CommandError::WrongPage);
                }
                self.not_blocked()?;
                self.session.check_updates();
                Ok(())
            }
            Command::OpenUpdate { id } => {
                if self.page != PageName::Uninstall {
                    return Err(CommandError::WrongPage);
                }
                let LineKey::Row { path, .. } = self.resolve_line(&id)? else {
                    return Err(CommandError::UnknownRow);
                };
                self.session.open_update(&path);
                Ok(())
            }
            Command::OpenApp { id } => {
                let path = self.update_path(&id)?;
                self.session.open_app(&path);
                Ok(())
            }
            Command::ShowInUninstall { id } => self.show_in_uninstall(&id),
            Command::CancelDuplicates => {
                self.session.cancel_duplicates();
                Ok(())
            }
            Command::CommandsShown { dialog } => {
                let id = self.dialog_named(dialog)?;
                self.session.report_commands_shown(id);
                Ok(())
            }
            Command::ToIrreversible { dialog } => {
                let id = self.dialog_named(dialog)?;
                self.not_blocked()?;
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
                if self.browsing() {
                    return Err(CommandError::Refused(
                        "nothing is deleted from the file browser".into(),
                    ));
                }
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
            Command::SetSort { by } => {
                if self.browsing() {
                    return self.sort_browse(by);
                }
                if self.page == PageName::Docker {
                    return self.sort_docker(by);
                }
                let column = by
                    .column()
                    .ok_or_else(|| CommandError::Refused("this page has no such column".into()))?;
                self.reversed = by == self.sort && !self.reversed;
                (self.sort, self.column) = (by, column);
                self.session.list_sort = column;
                self.session.targets.sort(column);
                self.dirty = true;
                Ok(())
            }
            Command::SetFilter { text } => {
                let text = text.chars().take(FILTER_MAX).collect();
                if self.browsing() {
                    self.filter_browse(text);
                } else {
                    self.filter = text;
                    self.dirty = true;
                }
                Ok(())
            }
            Command::Show { page } => {
                self.browse_back();
                self.change_page(page);
                if page == PageName::Tobedeleted {
                    self.session.refresh_held();
                }
                Ok(())
            }
            Command::SetFold { id, open } if self.page == PageName::Docker => {
                self.fold_docker(&id, open)
            }
            Command::SetFold { id, open } => self.set_fold(&id, open),
            Command::SetTab { tab } if self.page == PageName::Docker => self.set_docker_tab(&tab),
            Command::SetTab { tab } => self.set_tab(&tab),
            Command::Inspect { id } if self.page == PageName::Docker => {
                self.inspect_docker(id.as_deref())
            }
            Command::Inspect { id } if self.page == PageName::Explorer => {
                self.looked = id.map(|id| self.resolve(&id)).transpose()?;
                Ok(())
            }
            Command::Inspect { id } => self.inspect(id.as_deref()),
            Command::MarkNeeded { id, marked } => self.mark_needed(&id, marked),
            Command::LookInside { id } => self.look_inside(&id),
            Command::BrowseTo { id } => self.browse_to(&id),
            Command::BrowseBack => {
                self.browse_back();
                Ok(())
            }
            Command::MarkRelated { id } => self.mark_related(&id),
            Command::ShowInExplorer { id } => self.show_in_explorer(&id),
            Command::OpenHomeFolder { id } => self.open_home_folder(&id),
            Command::MarkSnapshots { marked } => self.mark_snapshots(marked),
            Command::Measure { id } => self.measure_snapshot(id.as_deref()),
            Command::Rescan { all } => {
                self.rescan(all);
                Ok(())
            }
            Command::FoldAll { open } => {
                if self.page == PageName::Docker {
                    self.fold_all_docker(open);
                    return Ok(());
                }
                if self.page.list().is_none() {
                    return Err(CommandError::WrongPage);
                }
                self.session.set_all_groups_open(open);
                Ok(())
            }
            Command::Restore { id } => {
                let held = self.resolve_held(&id)?;
                self.session.restore(&held);
                self.dirty = true;
                // The session says what happened; a busy one says why not.
                match self.session.held.iter().any(|h| h.id == held) {
                    false => Ok(()),
                    true => Err(self.refused("that could not be restored")),
                }
            }
            Command::AskDeleteForever { id } => {
                let held = self.resolve_held(&id)?;
                self.session.ask_delete_forever(&held);
                self.asked_forever()
            }
            Command::AskEmptyAll => {
                self.session.ask_empty_all();
                self.asked_forever()
            }
        }
    }

    /// The path a row id names, if the last snapshot handed it out.
    fn resolve(&self, id: &str) -> Result<PathBuf, CommandError> {
        self.table
            .iter()
            .find(|path| row_id(path) == id)
            .cloned()
            .ok_or(CommandError::UnknownRow)
    }

    fn asked_forever(&self) -> Result<(), CommandError> {
        if matches!(self.session.dialog, Some(Dialog::ConfirmForever(_))) {
            Ok(())
        } else {
            Err(self.refused("nothing to delete now"))
        }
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
        self.session.update_marked_sizes(&rows);
        // A protected entry cannot be deleted, so deleting it frees nothing,
        // whatever it holds: say so before sorting by it, as the pages show it.
        for r in rows
            .iter_mut()
            .filter(|r| self.session.policy.classify(&r.path) == crate::safety::Safety::Protected)
        {
            r.frees = Some(0);
        }
        if !self.filter.is_empty() {
            let query = crate::filter::parse(&self.filter);
            rows.retain(|r| query.matches(&r.name.to_string_lossy()).is_some());
        }
        let column = self.column;
        rows.sort_by(|a, b| cmp_rows(column, a, b));
        if self.reversed {
            rows.reverse();
        }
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

/// Names the row itself, not its place: a running scan reorders the list all
/// the time, and the page's list is always a little old.
fn row_id(path: &std::path::Path) -> String {
    format!("r{}", snapshot::row_key(path))
}

/// `"<epoch>:<index>"`.
fn parse_id(id: &str) -> Result<(u64, usize), CommandError> {
    let (epoch, index) = id.split_once(':').ok_or(CommandError::UnknownRow)?;
    match (epoch.parse(), index.parse()) {
        (Ok(e), Ok(i)) => Ok((e, i)),
        _ => Err(CommandError::UnknownRow),
    }
}

/// Paths named in the native question: it is the one list the page cannot fake.
const PROMPT_PATHS: usize = 8;
/// Command lines named there; the rest are only counted.
const PROMPT_COMMANDS: usize = 20;

fn listing(items: &[ReviewItem]) -> String {
    let mut text = String::from("\n");
    for item in items.iter().take(PROMPT_PATHS) {
        text.push('\n');
        text.push_str(&clean_name(item.path.as_os_str()));
    }
    if items.len() > PROMPT_PATHS {
        text.push_str(&format!("\nand {} more", items.len() - PROMPT_PATHS));
    }
    text
}

/// Every command a review would run, in its forced form if chosen, with the
/// ones grouped under one row; `true` marks a forced one.
fn effective_commands(r: &Review) -> impl Iterator<Item = (bool, CommandSpec)> + '_ {
    r.commands.iter().flat_map(|c| {
        std::iter::once((c.force, c.effective_spec()))
            .chain(c.group.iter().map(|(_, spec)| (false, spec.clone())))
    })
}

fn command_count(r: &Review) -> usize {
    effective_commands(r).count()
}

/// One line per command with the install that runs it. Forced ones come first
/// and say so at the start, so neither a cut list nor a long line hides them.
fn command_listing(r: &Review) -> String {
    let mut commands: Vec<(bool, CommandSpec)> = effective_commands(r).collect();
    if commands.is_empty() {
        return String::new();
    }
    commands.sort_by_key(|(forced, _)| !forced);
    let mut text = String::from("\n");
    for (forced, spec) in commands.iter().take(PROMPT_COMMANDS) {
        text.push('\n');
        if *forced {
            text.push_str("[--force] ");
        }
        text.push_str(&snapshot::clean_text(&format!(
            "{}  via {}",
            spec.display(),
            spec.program
        )));
    }
    if let Some(rest) = commands.get(PROMPT_COMMANDS..).filter(|r| !r.is_empty()) {
        let forced = rest.iter().filter(|(f, _)| *f).count();
        text.push_str(&format!(
            "\nand {} more ({forced} of them forced)",
            rest.len()
        ));
    }
    text
}

/// What a yes to this review would do, with no figure that fills in later.
fn will_run(r: &Review) -> String {
    let items: Vec<&std::path::Path> = r.items.iter().map(|i| i.path.as_path()).collect();
    let commands: Vec<(bool, CommandSpec)> = effective_commands(r).collect();
    format!("{items:?} {commands:?}")
}

fn quitting() -> CommandError {
    CommandError::Refused("the app is quitting".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::RunControl;
    use crate::catalog::command::FakeRunner;
    use crate::jobs::Phase;
    use crate::scan::Space;
    use crate::session::MarkState;
    use crate::session::ReviewCommand;
    use crate::session::{DeleteProgress, Dialog, FinishInfo};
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
            assert!(!r.id.contains(&r.name) && !r.id.contains('/'), "{}", r.id);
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

    fn look(b: &mut Bridge, id: &str) -> Result<(), CommandError> {
        b.handle(Command::Inspect {
            id: Some(id.to_string()),
        })
        .map(|_| ())
    }

    #[test]
    fn inspecting_an_explorer_row_says_where_its_space_goes() {
        let (_d, _home, mut b) = bridge(&["a.txt", "dir/b.txt"]);
        assert_eq!(b.snapshot().explorer.detail, None);
        for name in ["dir", "a.txt"] {
            let snap = b.snapshot();
            look(&mut b, &id_of(&snap, name)).unwrap();
            let snap = b.snapshot();
            let row = snap.explorer.rows.iter().find(|r| r.name == name).unwrap();
            let d = snap.explorer.detail.expect("details");
            assert_eq!(d.key, row.key, "{name}");
            assert!(d.complete, "{name}");
            assert_eq!(
                d.frees_now + d.snapshots + d.shared_inside + d.shared_outside,
                row.disk,
                "{name}"
            );
        }
        b.handle(Command::Inspect { id: None }).unwrap();
        assert_eq!(b.snapshot().explorer.detail, None);
    }

    #[test]
    fn an_inspected_row_that_left_the_list_has_no_details() {
        let (_d, _home, mut b) = bridge(&["a.txt", "dir/b.txt"]);
        let snap = b.snapshot();
        look(&mut b, &id_of(&snap, "dir")).unwrap();
        assert!(b.snapshot().explorer.detail.is_some());
        b.handle(Command::SetFilter { text: "txt".into() }).unwrap();
        assert_eq!(b.snapshot().explorer.detail, None);
    }

    #[test]
    fn inspecting_an_unknown_explorer_id_is_refused() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        b.snapshot();
        assert_eq!(look(&mut b, "r0123"), Err(CommandError::UnknownRow));
    }

    fn working(b: &mut Bridge, phase: Phase) -> serde_json::Value {
        b.session.dialog = Some(Dialog::Deleting(DeleteProgress {
            done: 0,
            total: 2,
            usage: Default::default(),
            of: Default::default(),
            phase,
            current: PathBuf::from("uv cache clean"),
        }));
        serde_json::to_value(b.snapshot()).unwrap()["dialog"].clone()
    }

    #[test]
    fn a_running_command_says_how_long_and_why_it_waits() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let ctl = RunControl::new();
        ctl.begin();
        ctl.set_line("Cache is currently in-use, waiting for other uv processes");
        b.session.cmd_ctl = Some(ctl);
        let d = working(&mut b, Phase::Command);
        assert_eq!(d["phase"], "command");
        assert_eq!(d["running"], "0s");
        assert!(d["hint"].as_str().unwrap().contains("uv"), "{d}");
        b.session.cmd_ctl = None;
        let d = working(&mut b, Phase::Moving);
        assert!(d["running"].is_null() && d["hint"].is_null(), "{d}");
    }

    #[test]
    fn the_result_says_what_the_session_has_freed() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        b.snapshot();
        b.session.dialog = Some(Dialog::Finish(FinishInfo {
            moved: Default::default(),
            emptied: Default::default(),
            free_before: 0,
            free_after: 0,
            failures: 0,
            first_failure: None,
            commands: Vec::new(),
            retry: Vec::new(),
            started_tick: 0,
            vm_disk: None,
            hints: Vec::new(),
        }));
        b.session.free_now = b.session.accounting.free_at_start() + 5;
        let d = serde_json::to_value(b.snapshot()).unwrap()["dialog"].clone();
        let freed = b.session.accounting.freed(b.session.free_now);
        assert_eq!(d["kind"], "finish");
        assert_eq!(d["freed"].as_u64(), Some(freed));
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

    /// While a scan runs the rows change places twice a second: a click on the
    /// list the page still shows must reach the row it was made on.
    #[test]
    fn a_row_id_still_names_its_row_after_the_list_changes() {
        let (_d, home, mut b) = bridge(&["a.txt", "dir/b.txt"]);
        let snap = b.snapshot();
        let (file, dir) = (id_of(&snap, "a.txt"), id_of(&snap, "dir"));
        std::fs::write(home.join("big.bin"), vec![1; 1 << 20]).unwrap();
        b.handle(Command::SetSort { by: SortKey::Name }).unwrap();
        b.snapshot();
        b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id: file,
        })
        .unwrap();
        assert!(b.session.marks.contains_key(&home.join("a.txt")));
        b.handle(Command::OpenFolder { id: dir }).unwrap();
        assert_eq!(b.current().path, home.join("dir"));
    }

    #[test]
    fn a_protected_folder_frees_nothing_and_sorts_by_that() {
        let (_d, _home, mut b) = bridge(&["Documents/a.txt", "one/b.txt", "two/c.txt"]);
        b.snapshot();
        b.handle(Command::SetSort { by: SortKey::Frees }).unwrap();
        let rows = b.snapshot().explorer.rows;
        let docs = rows.iter().find(|r| r.name == "Documents").unwrap();
        assert_eq!(docs.safety, "guard");
        assert_eq!(docs.frees, Some(0));
        assert_eq!(
            rows.last().map(|r| r.name.as_str()),
            Some("Documents"),
            "{rows:?}"
        );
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
        assert!(matches!(dialog.body, DialogBody::Irreversible(_)));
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
        assert!(matches!(
            b.snapshot().dialog.unwrap().body,
            DialogBody::Irreversible(_)
        ));
    }

    #[test]
    fn confirm_after_native_runs_it() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let p = ask(&mut b);
        b.confirm_after_native(&p).unwrap();
        // The move ran (a job now holds the dialog or it already finished).
        for _ in 0..6000 {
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
        let asked = ask(&mut b);
        // The dialog is replaced while the native question is open.
        b.handle(Command::Cancel).unwrap();
        b.handle(Command::OpenReview).unwrap();
        assert_eq!(
            b.confirm_after_native(&asked),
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
        for _ in 0..6000 {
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
        for _ in 0..6000 {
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
        assert!(matches!(d.body, DialogBody::QuitWarning { .. }));
        let r = b.handle(Command::Confirm { dialog: d.id });
        let Ok(Outcome::AskNative(p)) = r else {
            panic!("{r:?}");
        };
        assert!(!b.session.should_quit);
        b.confirm_after_native(&p).unwrap();
        assert!(b.session.should_quit);
    }

    #[test]
    fn finish_for_exit_waits_for_the_job_and_summarises() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let id = b.snapshot().dialog.unwrap().id;
        b.handle(Command::Confirm { dialog: id }).unwrap();
        let summary = b.finish_for_exit();
        assert!(!b.busy());
        assert!(b.should_quit());
        assert!(!home.join("a.txt").exists());
        assert!(!summary.contains("nothing was deleted"), "{summary}");
    }

    #[test]
    fn names_that_look_alike_get_their_own_keys_that_survive_a_resort() {
        let (_d, _home, mut b) = bridge(&["a\u{1}", "a\u{2}"]);
        let first = b.snapshot().explorer.rows;
        assert_eq!(first[0].name, first[1].name);
        assert_ne!(first[0].key, first[1].key);
        b.handle(Command::SetSort { by: SortKey::Name }).unwrap();
        let mut again: Vec<_> = b
            .snapshot()
            .explorer
            .rows
            .into_iter()
            .map(|r| r.key)
            .collect();
        let mut keys: Vec<_> = first.into_iter().map(|r| r.key).collect();
        again.sort();
        keys.sort();
        assert_eq!(again, keys);
    }

    fn spec(program: &str, args: &[&str]) -> CommandSpec {
        CommandSpec::new(program, args)
    }

    fn forcible(program: &str, n: usize) -> ReviewCommand {
        let mut s = spec(program, &["cache", "clean", &n.to_string()]);
        s.force_args = vec!["--force".to_string()];
        let mut c = review_command(s);
        c.can_force = true;
        c
    }

    fn review_command(s: CommandSpec) -> ReviewCommand {
        ReviewCommand {
            id: s.display(),
            tool: "tool".into(),
            line: s.display(),
            spec: s,
            up_to: 0,
            path: PathBuf::from("/nowhere"),
            can_force: false,
            force: false,
            group: Vec::new(),
            warn: None,
        }
    }

    /// A review dialog holding exactly these, with a runner that runs nothing.
    fn command_review(b: &mut Bridge, items: Vec<ReviewItem>, commands: Vec<ReviewCommand>) {
        b.session.runner = Arc::new(FakeRunner::new(&[]));
        b.session.open_dialog(Dialog::Review(Review {
            items,
            commands,
            total: Usage::default(),
            space_ready: false,
            space: Space::default(),
            problems: Vec::new(),
        }));
    }

    /// Show the commands, say yes in the page, and take the native question.
    fn ask(b: &mut Bridge) -> NativePrompt {
        let dialog = b.snapshot().dialog.unwrap().id;
        b.handle(Command::CommandsShown { dialog }).unwrap();
        match b.handle(Command::Confirm { dialog }) {
            Ok(Outcome::AskNative(p)) => p,
            other => panic!("no question: {other:?}"),
        }
    }

    #[test]
    fn the_question_names_each_command_and_its_program() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let commands =
            ["/a/bin/pnpm", "/b/bin/pnpm"].map(|p| review_command(spec(p, &["store", "prune"])));
        command_review(&mut b, Vec::new(), commands.into());
        let p = ask(&mut b);
        assert!(
            p.body.contains("pnpm store prune  via /a/bin/pnpm"),
            "{}",
            p.body
        );
        assert!(
            p.body.contains("pnpm store prune  via /b/bin/pnpm"),
            "{}",
            p.body
        );
        assert_eq!(p.title, "Run these commands?");
    }

    #[test]
    fn forced_commands_come_first_and_a_cut_list_counts_them() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let mut commands: Vec<_> = (0..25).map(|n| forcible("/bin/uv", n)).collect();
        for c in commands.iter_mut().skip(22) {
            c.force = true;
        }
        command_review(&mut b, Vec::new(), commands);
        let p = ask(&mut b);
        let first = p.body.lines().find(|l| l.contains(" via ")).unwrap();
        assert!(first.starts_with("[--force] "), "{}", p.body);
        assert_eq!(p.body.lines().filter(|l| l.contains(" via ")).count(), 20);
        assert!(
            p.body.contains("and 5 more (0 of them forced)"),
            "{}",
            p.body
        );

        let mut commands: Vec<_> = (0..25).map(|n| forcible("/bin/uv", n)).collect();
        for c in &mut commands {
            c.force = true;
        }
        command_review(&mut b, Vec::new(), commands);
        let p = ask(&mut b);
        assert!(
            p.body.contains("and 5 more (5 of them forced)"),
            "{}",
            p.body
        );
    }

    #[test]
    fn commands_grouped_under_one_row_are_each_named_and_counted() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let mut c = review_command(spec("/bin/docker", &["builder", "prune", "one"]));
        c.group = vec![(
            "two".into(),
            spec("/bin/docker", &["builder", "prune", "two"]),
        )];
        command_review(&mut b, Vec::new(), vec![c]);
        let p = ask(&mut b);
        assert!(
            p.body.contains("builder prune two  via /bin/docker"),
            "{}",
            p.body
        );
        assert!(p.body.contains("2 command(s) run"), "{}", p.body);
    }

    #[test]
    fn a_yes_is_refused_when_force_changed_while_it_was_asked() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        command_review(&mut b, Vec::new(), vec![forcible("/bin/uv", 1)]);
        let p = ask(&mut b);
        b.handle(Command::ToggleForce).unwrap();
        // Without this the commands-shown gate would refuse on its own.
        b.handle(Command::CommandsShown { dialog: p.dialog })
            .unwrap();
        assert!(matches!(
            b.confirm_after_native(&p),
            Err(CommandError::Refused(_))
        ));
        assert!(b.session.cmd_job.is_none() && b.session.job.is_none());
        assert!(matches!(b.session.dialog, Some(Dialog::Review(_))));
    }

    #[test]
    fn an_unchanged_question_confirms_even_after_figures_fill_in() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        command_review(&mut b, Vec::new(), vec![forcible("/bin/uv", 1)]);
        let p = ask(&mut b);
        if let Some(Dialog::Review(r)) = &mut b.session.dialog {
            r.space_ready = true;
            r.total = Usage::new(5, 5);
        }
        b.snapshot();
        assert_eq!(b.confirm_after_native(&p), Ok(()));
    }

    #[test]
    fn a_password_only_review_is_not_called_a_command_review() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        let item = ReviewItem {
            path: home.join("a.txt"),
            usage: Usage::new(1, 1),
            safety: crate::safety::Safety::Caution,
            needs_admin: true,
            warn: None,
            key: None,
        };
        command_review(&mut b, vec![item], Vec::new());
        let p = ask(&mut b);
        assert_eq!(p.title, "Move with your password?");
        assert!(!p.body.contains("command"), "{}", p.body);
    }

    #[test]
    fn the_irreversible_question_lists_the_commands_too() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        command_review(&mut b, Vec::new(), vec![forcible("/bin/uv", 7)]);
        let dialog = b.snapshot().dialog.unwrap().id;
        b.handle(Command::CommandsShown { dialog }).unwrap();
        b.handle(Command::ToIrreversible { dialog }).unwrap();
        let p = ask(&mut b);
        assert!(
            p.body.contains("uv cache clean 7  via /bin/uv"),
            "{}",
            p.body
        );
    }

    #[test]
    fn bidi_in_a_program_path_is_cleaned_in_the_question() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let c = review_command(spec("/bin/\u{202e}uv", &["cache", "clean"]));
        command_review(&mut b, Vec::new(), vec![c]);
        let p = ask(&mut b);
        assert!(!p.body.contains('\u{202e}'), "{:?}", p.body);
        assert_eq!(
            b.snapshot().dialog.map(|d| match d.body {
                DialogBody::Review(r) => r.commands[0].program.contains('\u{202e}'),
                _ => true,
            }),
            Some(false)
        );
    }

    #[test]
    fn the_native_question_names_what_goes() {
        let files: Vec<String> = (0..12).map(|i| format!("f{i:02}")).collect();
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        let (_d, home, mut b) = bridge(&files);
        for f in &files {
            mark(&mut b, f);
        }
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let dialog = b.snapshot().dialog.unwrap().id;
        let Ok(Outcome::AskNative(p)) = b.handle(Command::Confirm { dialog }) else {
            panic!("no question");
        };
        let listed = files
            .iter()
            .filter(|f| p.body.contains(&home.join(f).display().to_string()))
            .count();
        assert_eq!(listed, PROMPT_PATHS, "{}", p.body);
        assert!(p.body.contains("and 4 more"), "{}", p.body);
    }

    #[test]
    fn the_question_for_one_held_item_names_it_and_not_the_rest() {
        let (_d, _home, mut b) = bridge(&["a.txt", "b.txt"]);
        move_away(&mut b, &["a.txt", "b.txt"]);
        let item = b.snapshot().held.items[0].clone();
        b.handle(Command::AskDeleteForever { id: item.id }).unwrap();
        let dialog = b.snapshot().dialog.unwrap().id;
        let Ok(Outcome::AskNative(p)) = b.handle(Command::Confirm { dialog }) else {
            panic!("no question");
        };
        assert!(p.body.starts_with(&item.name), "{}", p.body);
    }

    #[test]
    fn a_yes_after_quitting_was_decided_runs_nothing() {
        let (_d, home, mut b) = bridge(&["a.txt"]);
        mark(&mut b, "a.txt");
        b.handle(Command::OpenReview).unwrap();
        let review = b.snapshot().dialog.unwrap().id;
        b.handle(Command::ToIrreversible { dialog: review })
            .unwrap();
        let p = ask(&mut b);
        let id = p.dialog;
        b.session.should_quit = true;
        assert!(matches!(
            b.confirm_after_native(&p),
            Err(CommandError::Refused(_))
        ));
        assert!(matches!(
            b.handle(Command::Confirm { dialog: id }),
            Err(CommandError::Refused(_))
        ));
        assert!(b.session.job.is_none() && home.join("a.txt").exists());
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
    fn names(snap: &Snapshot) -> Vec<&str> {
        snap.explorer.rows.iter().map(|r| r.name.as_str()).collect()
    }

    /// Soft-delete the named rows and dismiss the result.
    fn move_away(b: &mut Bridge, names: &[&str]) {
        for n in names {
            mark(b, n);
        }
        b.handle(Command::OpenReview).unwrap();
        let id = b.snapshot().dialog.unwrap().id;
        b.handle(Command::Confirm { dialog: id }).unwrap();
        for _ in 0..6000 {
            let snap = b.snapshot();
            if b.session.job.is_none() {
                // Dismiss the result, if one is showing.
                if let Some(d) = snap.dialog {
                    b.handle(Command::Confirm { dialog: d.id }).unwrap();
                }
                b.snapshot();
                assert!(!b.session.held.is_empty(), "nothing was moved");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the move did not finish");
    }

    #[test]
    fn sort_reorders_rows_and_repeating_reverses() {
        let (_d, _home, mut b) = bridge(&["bb", "aa", "cc"]);
        b.handle(Command::SetSort { by: SortKey::Name }).unwrap();
        let snap = b.snapshot();
        assert_eq!(names(&snap), ["aa", "bb", "cc"]);
        assert_eq!(
            (snap.explorer.sort, snap.explorer.reversed),
            ("name", false)
        );
        let old = id_of(&snap, "aa");
        b.handle(Command::SetSort { by: SortKey::Name }).unwrap();
        assert_eq!(names(&b.snapshot()), ["cc", "bb", "aa"]);
        // The id still names the same row, wherever it moved.
        b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id: old,
        })
        .unwrap();
        assert!(b.session.marks.keys().all(|p| p.ends_with("aa")));
        assert_eq!(b.session.marks.len(), 1);
    }

    #[test]
    fn filter_runs_here_is_cut_and_clears_on_another_folder() {
        let (_d, _home, mut b) = bridge(&["apple", "banana", "dir/x"]);
        b.handle(Command::SetFilter { text: "ban".into() }).unwrap();
        assert_eq!(names(&b.snapshot()), ["banana"]);
        b.handle(Command::SetFilter {
            text: "z".repeat(999),
        })
        .unwrap();
        assert_eq!(b.snapshot().explorer.filter.len(), FILTER_MAX);
        b.handle(Command::SetFilter { text: "dir".into() }).unwrap();
        let id = id_of(&b.snapshot(), "dir");
        b.handle(Command::OpenFolder { id }).unwrap();
        assert_eq!(b.snapshot().explorer.filter, "");
    }

    #[test]
    fn a_row_names_its_kids_and_safety() {
        let (_d, _home, mut b) = bridge(&["dir/sub/x"]);
        let snap = b.snapshot();
        let row = &snap.explorer.rows[0];
        assert_eq!(row.kids.len(), 1);
        assert_eq!(row.kids[0].name, "sub");
        assert!(["safe", "caution", "guard"].contains(&row.safety));
    }

    #[test]
    fn review_body_lists_items_and_cleans_names() {
        let (_d, _home, mut b) = bridge(&["new\nline", "a\u{202e}b"]);
        let ids: Vec<String> = b
            .snapshot()
            .explorer
            .rows
            .iter()
            .map(|r| r.id.clone())
            .collect();
        for id in ids {
            b.handle(Command::ToggleMark {
                page: "explorer".into(),
                id,
            })
            .unwrap();
        }
        b.handle(Command::OpenReview).unwrap();
        let v = serde_json::to_value(b.snapshot()).unwrap();
        assert_eq!(v["dialog"]["kind"], "review");
        assert_eq!(v["tray"]["marked"], 2);
        let items = v["dialog"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        for i in items {
            let path = i["path"].as_str().unwrap();
            assert!(!path.chars().any(|c| c.is_control() || c == '\u{202e}'));
        }
    }

    #[test]
    fn held_items_are_listed_and_restored_by_id() {
        let (_d, home, mut b) = bridge(&["a.txt", "b.txt"]);
        move_away(&mut b, &["a.txt"]);
        b.handle(Command::Show {
            page: PageName::Tobedeleted,
        })
        .unwrap();
        let snap = b.snapshot();
        assert_eq!(snap.screen, "tobedeleted");
        assert_eq!(snap.held.items.len(), 1);
        assert!(snap.gauge.pending > 0);
        let id = snap.held.items[0].id.clone();
        for bad in ["0:0", "x", "999:0"] {
            let r = b.handle(Command::Restore { id: bad.into() });
            assert_eq!(r, Err(CommandError::UnknownRow), "{bad}");
        }
        b.handle(Command::Restore { id: id.clone() }).unwrap();
        assert!(home.join("a.txt").exists());
        b.snapshot();
        assert_eq!(
            b.handle(Command::Restore { id }),
            Err(CommandError::UnknownRow)
        );
    }

    #[test]
    fn delete_forever_asks_natively() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        move_away(&mut b, &["a.txt"]);
        let id = b.snapshot().held.items[0].id.clone();
        b.handle(Command::AskDeleteForever { id }).unwrap();
        let d = b.snapshot().dialog.unwrap();
        assert!(d.needs_y);
        let r = b.handle(Command::Confirm { dialog: d.id });
        assert!(matches!(r, Ok(Outcome::AskNative(_))), "{r:?}");
        assert_eq!(b.snapshot().held.items.len(), 1);
        b.handle(Command::Cancel).unwrap();
        b.handle(Command::AskEmptyAll).unwrap();
        assert!(b.snapshot().dialog.unwrap().needs_y);
    }

    #[test]
    fn marking_is_refused_on_the_held_page() {
        let (_d, _home, mut b) = bridge(&["a.txt"]);
        let id = id_of(&b.snapshot(), "a.txt");
        b.handle(Command::Show {
            page: PageName::Tobedeleted,
        })
        .unwrap();
        let r = b.handle(Command::ToggleMark {
            page: "explorer".into(),
            id,
        });
        assert_eq!(r, Err(CommandError::WrongPage));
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
        assert!(matches!(
            b.snapshot().dialog.unwrap().body,
            DialogBody::Notice { .. }
        ));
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
