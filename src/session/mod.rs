//! Everything that is true whichever front end looks: the selection, the
//! lists, the dialogs and the work in progress. No terminal and no window
//! code belongs here (`tests/session_is_ui_free.rs` checks).

mod docker;
mod lists;
mod marks;
mod snapshots;
mod types;

pub use docker::{display_line, is_docker_id};
pub use snapshots::{Measured, SnapState, is_snapshot_id};
pub use types::*;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use crate::accounting::Accounting;
use crate::bg::{Latest, Work};
use crate::catalog::ToolEntry;
use crate::catalog::appsdata::AppsInput;
use crate::catalog::runtimes::RuntimeEntry;
use crate::catalog::{CommandRunner, SystemRunner};
use crate::safety::Policy;
use crate::scan::{Node, Scanner};
use crate::softdelete::Holding;
use crate::targets::Targets;
use crate::usage::Usage;
use crate::volume;

pub struct Session {
    /// The screen a front end last showed.
    pub screen_shown: Screen,
    /// The order a new list build is put in (set by the front end).
    pub list_sort: SortBy,
    /// Tool caches found by asking the installed tools (empty until looked up).
    pub tool_entries: Vec<ToolEntry>,
    pub(crate) tools_rx: Option<mpsc::Receiver<(Vec<ToolEntry>, Vec<RuntimeEntry>)>>,
    /// Runtime rows that need a slow command, found once (simulators).
    pub(crate) runtime_extra: Vec<RuntimeEntry>,
    /// Ids of commands that ran this session (see `BuildSource::ran`).
    pub(crate) ran_commands: HashSet<String>,
    pub(crate) tools_started: bool,
    /// Apps and leftovers for the Uninstall and Leftovers pages (read once).
    pub(crate) apps_input: Option<Arc<AppsInput>>,
    pub(crate) apps_rx: Option<mpsc::Receiver<AppsInput>>,
    pub(crate) apps_started: bool,
    /// What the apps lookup is doing right now (shown while it runs).
    pub apps_work: Arc<Work>,
    /// Where installed apps are looked for, and the system `/Library`.
    pub(crate) apps_roots: Vec<std::path::PathBuf>,
    pub(crate) apps_lib: std::path::PathBuf,
    pub(crate) apps_managers: crate::catalog::appmgr::Managers,
    /// Keys of the groups the user folded (kept across rebuilds).
    pub(crate) closed_groups: HashSet<String>,
    pub(crate) targets_synced: bool,
    /// The list being built on a thread (a full walk of the scan tree).
    pub(crate) targets_job: Latest<(Targets, bool, u64)>,
    /// Bumped whenever the scan data changes under the list (a cleanup was
    /// reflected in the tree); a build from before that is not up to date.
    pub(crate) scan_epoch: u64,
    /// Something changed while a build ran: build once more when it lands.
    pub(crate) targets_stale: bool,
    /// What the list build and the tool lookup are doing (for progress bars).
    pub build_work: Arc<Work>,
    pub tools_work: Arc<Work>,
    /// The local Time Machine snapshots and what is known about them.
    pub snaps: SnapState,
    /// What Docker holds, as last read.
    pub dock: crate::docker::state::DockerState,
    /// What the Docker VM disk file took on the Mac before Docker commands ran.
    pub(crate) docker_vm_before: Option<u64>,
    /// Docker items the running review removes, and (once its commands are
    /// done) the ones the next read must no longer list.
    pub(crate) docker_expect_gone: Vec<String>,
    pub(crate) docker_check_gone: Vec<String>,
    /// The folder the scan started at (replaced by a rescan of everything).
    pub root: Arc<Node>,
    pub scanner: Scanner,
    pub policy: Arc<Policy>,
    pub holding: Arc<Holding>,
    pub runner: Arc<dyn CommandRunner>,
    pub accounting: Accounting,
    pub free_now: u64,
    pub tick: u64,
    pub notice: Option<String>,
    pub should_quit: bool,
    pub dialog: Option<Dialog>,
    /// The id of the dialog last opened.
    pub dialog_id: DialogId,
    /// The view reported that this dialog's last command was on screen.
    pub(crate) commands_shown: bool,
    /// Marked paths with their size and on-disk size (kept live while scanning).
    pub marks: BTreeMap<PathBuf, Usage>,
    /// Tool commands marked for the review (the second kind of selection).
    pub tool_marks: BTreeSet<String>,
    /// The Caches & Projects list: built groups, the visible lines and the cursor.
    pub targets: Targets,
    /// Set-wise space of the whole selection, worked out on a thread.
    pub set_space: Latest<JointSpace>,
    pub(crate) set_exact: bool,
    /// Folders sharing data with the selected row, worked out on a thread.
    pub holders: Latest<(PathBuf, Vec<PathBuf>)>,
    pub(crate) holders_key: Option<PathBuf>,
}

impl Session {
    pub fn new(
        scanner: Scanner,
        root: Arc<Node>,
        policy: Policy,
        holding: Holding,
        mut accounting: Accounting,
    ) -> Session {
        // Items left in ToBeDeleted by earlier sessions are pending too.
        accounting.set_pending(holding.total().unwrap_or_default());
        let free_now = volume::free_space(&root.path).unwrap_or(0);
        let apps_roots = crate::catalog::appsdata::default_roots(policy.home());
        let mut session = Session {
            screen_shown: Screen::Home,
            list_sort: SortBy::Disk,
            tool_entries: Vec::new(),
            tools_rx: None,
            runtime_extra: Vec::new(),
            ran_commands: HashSet::new(),
            tools_started: false,
            apps_input: None,
            apps_rx: None,
            apps_started: false,
            apps_work: Work::new(),
            apps_roots,
            apps_lib: std::path::PathBuf::from("/Library"),
            apps_managers: crate::catalog::appmgr::Managers::system(),
            closed_groups: HashSet::new(),
            targets_synced: false,
            targets_job: Latest::new(),
            scan_epoch: 0,
            targets_stale: false,
            build_work: Work::new(),
            tools_work: Work::new(),
            snaps: SnapState::new(),
            dock: crate::docker::state::DockerState::new(),
            docker_vm_before: None,
            docker_expect_gone: Vec::new(),
            docker_check_gone: Vec::new(),
            root,
            scanner,
            policy: Arc::new(policy),
            holding: Arc::new(holding),
            runner: Arc::new(SystemRunner),
            accounting,
            free_now,
            tick: 0,
            notice: None,
            should_quit: false,
            dialog: None,
            dialog_id: DialogId::default(),
            commands_shown: false,
            marks: BTreeMap::new(),
            tool_marks: BTreeSet::new(),
            targets: Targets::default(),
            set_space: Latest::new(),
            set_exact: true,
            holders: Latest::new(),
            holders_key: None,
        };
        session.set_space.set_now(JointSpace::default());
        session
    }

    pub(crate) fn refresh_free(&mut self) {
        if let Ok(free) = volume::free_space(&self.root.path) {
            self.free_now = free;
        }
    }

    /// Show a new dialog. The only way to do so: it gets a fresh id and
    /// nothing of it counts as shown yet.
    pub(crate) fn open_dialog(&mut self, dialog: Dialog) -> DialogId {
        self.dialog_id = DialogId(self.dialog_id.0 + 1);
        self.commands_shown = false;
        self.dialog = Some(dialog);
        self.dialog_id
    }

    /// The view has drawn dialog `id` with its last command on screen.
    pub fn report_commands_shown(&mut self, id: DialogId) {
        if id == self.dialog_id {
            self.commands_shown = true;
        }
    }
}
