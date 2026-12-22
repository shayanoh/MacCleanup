//! Everything that is true whichever front end looks: the selection, the
//! lists, the dialogs and the work in progress. No terminal and no window
//! code belongs here (`tests/session_is_ui_free.rs` checks).

mod docker;
mod dups;
mod updates;
pub use updates::UpdateRow;
mod flow;
mod home;
pub use home::*;
mod lists;
pub use lists::ListEmpty;
mod marks;
mod poll;
mod snapshots;
mod types;

pub use docker::{display_line, is_docker_id};
pub(crate) use flow::Refresh;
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
use crate::catalog::{CommandRunner, CommandSpec, RunControl, SystemRunner};
use crate::jobs::{CommandJob, DeleteJob, DeleteMode};
use crate::safety::Policy;
use crate::scan::{Node, Scanner};
use crate::softdelete::{HeldItem, Holding};
use crate::targets::Targets;
use crate::usage::Usage;
use crate::volume;

/// What the discovery thread sends back: tool caches and slow runtime rows.
pub(crate) type Discovered = (Vec<ToolEntry>, Vec<RuntimeEntry>);

pub struct Session {
    /// `finish_now` is running: the app is on its way out.
    pub(crate) finishing: bool,
    /// What changed since a front end last asked.
    pub(crate) changes: Vec<Change>,
    pub(crate) held: Vec<HeldItem>,
    pub(crate) job: Option<DeleteJob>,
    /// A restore waiting on the password prompt.
    pub(crate) restore_job: Option<(
        RestoreTarget,
        std::thread::JoinHandle<Result<(), crate::elevate::ElevateError>>,
    )>,
    /// Items outside home that the last job could not move, and their sizes.
    pub(crate) job_failed: Vec<PathBuf>,
    pub(crate) job_usage: std::collections::HashMap<PathBuf, Usage>,
    pub(crate) job_mode: DeleteMode,
    pub(crate) job_free_before: u64,
    pub(crate) job_failure: Option<String>,
    pub(crate) quit_after_job: bool,
    pub(crate) cmd_job: Option<CommandJob>,
    /// The running command's output and cancel switch.
    pub(crate) cmd_ctl: Option<Arc<RunControl>>,
    /// What the commands in `pending_commands` were in the review.
    pub(crate) pending_meta: Vec<ReviewCommand>,
    /// Ids and commands waiting to run (or running) after the moves.
    pub(crate) pending_commands: Vec<(String, CommandSpec)>,
    pub(crate) cmd_outcomes: Vec<CommandOutcome>,
    pub(crate) last_moves: (Usage, Usage, usize),
    /// "`~/.zshrc` still mentions `<path>`" for what the last moves removed;
    /// the finish step shows and clears it.
    pub(crate) config_hints: Vec<String>,
    /// Cleanups waiting to be reflected in the scan, one at a time.
    pub(crate) refresh_queue: std::collections::VecDeque<Refresh>,
    /// The screen a front end last showed.
    pub(crate) screen_shown: Screen,
    /// The order a new list build is put in (set by the front end).
    pub(crate) list_sort: SortBy,
    pub(crate) tools_rx: Option<mpsc::Receiver<Discovered>>,
    /// Runtime rows that need a slow command, found once (simulators).
    pub(crate) runtime_extra: Vec<RuntimeEntry>,
    /// The extra cleanup targets, read with the tools.
    pub(crate) extras: Arc<Vec<crate::catalog::extras::Extra>>,
    /// Where the extra targets look for browser apps. Empty until a front
    /// end sets it, so tests never read real folders.
    pub(crate) browser_dirs: Vec<std::path::PathBuf>,
    /// The Duplicates page.
    pub(crate) dups: dups::DupState,
    pub(crate) updates: updates::UpdatesState,
    pub(crate) extras_rx: Option<mpsc::Receiver<Vec<crate::catalog::extras::Extra>>>,
    pub(crate) extras_started: bool,
    /// Ids of commands that ran this session (see `BuildSource::ran`).
    pub(crate) ran_commands: HashSet<String>,
    pub(crate) tools_started: bool,
    /// Apps and leftovers for the Uninstall and Leftovers pages (read once).
    pub(crate) apps_input: Option<Arc<AppsInput>>,
    pub(crate) apps_rx: Option<mpsc::Receiver<AppsInput>>,
    pub(crate) apps_started: bool,
    /// The temporary, cache and log folders' entries (read once on a thread).
    pub(crate) temp_input: Option<Arc<crate::catalog::tempfiles::TempInput>>,
    pub(crate) temp_rx: Option<mpsc::Receiver<crate::catalog::tempfiles::TempInput>>,
    pub(crate) temp_started: bool,
    /// The folders the Temporary files and Logs sections look in. Empty until a
    /// front end sets them (`set_temp_roots`): tests never read real folders.
    pub(crate) temp_roots: Vec<crate::catalog::tempfiles::TempRoot>,
    /// What the apps lookup is doing right now (shown while it runs).
    pub(crate) apps_work: Arc<Work>,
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
    pub(crate) build_work: Arc<Work>,
    pub(crate) walked: crate::targets::Walked,
    pub(crate) tools_work: Arc<Work>,
    /// What the Docker VM disk file took on the Mac before Docker commands ran.
    pub(crate) docker_vm_before: Option<u64>,
    /// What a front end adds to a blocker's words: how to mark what is
    /// missing, in its own terms.
    pub(crate) blocker_hint: &'static str,
    /// Docker items the running review removes, and (once its commands are
    /// done) the ones the next read must no longer list.
    pub(crate) docker_expect_gone: Vec<String>,
    pub(crate) docker_check_gone: Vec<String>,
    /// The folder the scan started at (replaced by a rescan of everything).
    pub(crate) root: Arc<Node>,
    pub(crate) holding: Arc<Holding>,
    pub(crate) tick: u64,
    pub(crate) notice: Option<String>,
    /// The notice on screen and since when (it goes after `NOTICE_SECS`).
    pub(crate) notice_shown: Option<(String, std::time::Instant)>,
    /// The id of the dialog last opened.
    pub(crate) dialog_id: DialogId,
    /// The view reported that this dialog's last command was on screen.
    pub(crate) commands_shown: bool,
    pub(crate) set_exact: bool,
    pub(crate) holders_key: Option<PathBuf>,
    // Read directly by tests/ and main.rs, so they stay `pub`. The GUI binary
    // never holds a `Session`: it uses `bridge::Bridge`.
    /// Tool caches found by asking the installed tools (empty until looked up).
    pub tool_entries: Vec<ToolEntry>,
    /// The local Time Machine snapshots and what is known about them.
    pub snaps: SnapState,
    /// What Docker holds, as last read.
    pub dock: crate::docker::state::DockerState,
    pub scanner: Scanner,
    pub policy: Arc<Policy>,
    pub runner: Arc<dyn CommandRunner>,
    pub accounting: Accounting,
    pub free_now: u64,
    /// The size of the scan root's volume; 0 if it could not be read.
    pub(crate) total_space: u64,
    pub(crate) home: HomeState,
    pub should_quit: bool,
    pub dialog: Option<Dialog>,
    /// Marked paths with their size and on-disk size (kept live while scanning).
    pub marks: BTreeMap<PathBuf, Usage>,
    /// Tool commands marked for the review (the second kind of selection).
    pub tool_marks: BTreeSet<String>,
    /// The Caches & Projects list: built groups, the visible lines and the cursor.
    pub targets: Targets,
    /// Set-wise space of the whole selection, worked out on a thread.
    pub set_space: Latest<JointSpace>,
    /// Folders sharing data with the selected row, worked out on a thread.
    pub holders: Latest<(PathBuf, Vec<PathBuf>)>,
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
        let total_space = volume::total_space(&root.path).unwrap_or(0);
        let apps_roots = crate::catalog::appsdata::default_roots(policy.home());
        let mut session = Session {
            finishing: false,
            changes: Vec::new(),
            held: Vec::new(),
            job: None,
            job_failed: Vec::new(),
            job_usage: std::collections::HashMap::new(),
            job_mode: DeleteMode::SoftOnly,
            job_free_before: 0,
            job_failure: None,
            quit_after_job: false,
            cmd_job: None,
            cmd_ctl: None,
            pending_meta: Vec::new(),
            pending_commands: Vec::new(),
            restore_job: None,
            cmd_outcomes: Vec::new(),
            last_moves: (Usage::default(), Usage::default(), 0),
            config_hints: Vec::new(),
            refresh_queue: std::collections::VecDeque::new(),
            screen_shown: Screen::Home,
            list_sort: SortBy::Disk,
            tool_entries: Vec::new(),
            tools_rx: None,
            runtime_extra: Vec::new(),
            extras: Arc::default(),
            browser_dirs: Vec::new(),
            dups: Default::default(),
            updates: Default::default(),
            extras_rx: None,
            extras_started: false,
            ran_commands: HashSet::new(),
            tools_started: false,
            apps_input: None,
            apps_rx: None,
            apps_started: false,
            temp_input: None,
            temp_rx: None,
            temp_started: false,
            temp_roots: Vec::new(),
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
            walked: Default::default(),
            tools_work: Work::new(),
            snaps: SnapState::new(),
            dock: crate::docker::state::DockerState::new(),
            docker_vm_before: None,
            blocker_hint: "",
            docker_expect_gone: Vec::new(),
            docker_check_gone: Vec::new(),
            root,
            scanner,
            policy: Arc::new(policy),
            holding: Arc::new(holding),
            runner: Arc::new(SystemRunner),
            accounting,
            free_now,
            total_space,
            home: HomeState::default(),
            tick: 0,
            notice: None,
            notice_shown: None,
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
