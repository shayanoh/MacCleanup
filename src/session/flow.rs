//! From marks to a finished delete: the review and its confirmation, the
//! delete and command jobs, ToBeDeleted, and quitting.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::catalog::{CommandSpec, RunControl, is_lock_wait};
use crate::elevate::{ElevateError, Elevator};
use crate::fmt::both_usage;
use crate::jobs::{CommandEvent, CommandJob, DeleteEvent, DeleteJob, DeleteMode, Phase};
use crate::scan::{Node, Space, locate};
use crate::softdelete::{HeldItem, RestorePlan};

/// Something that changed on disk after a cleanup, to be reflected in the scan.
#[derive(Clone, Debug)]
pub(crate) enum Refresh {
    /// Moved away or deleted: drop it from the tree and every total.
    Gone(PathBuf),
    /// Still there but its contents changed (a command ran): scan it again.
    Changed(PathBuf),
}

const SCROLL_TO_COMMANDS: &str =
    "Scroll to the end of the list first: the commands are there (End).";

impl Session {
    /// Read ToBeDeleted again.
    pub fn refresh_held(&mut self) {
        self.held = self.holding.list().unwrap_or_default();
        self.changes.push(Change::Held);
    }

    /// What changed since this was last asked.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    /// Scan the whole root again; `None` if the scanner refused.
    pub fn rescan_everything(&mut self) -> Option<Arc<Node>> {
        let path = self.root.path.clone();
        let root = self.scanner.rescan_all(&path)?;
        self.root = Arc::clone(&root);
        // A new map, not a cleared one: a running build still writes the old.
        self.walked = Default::default();
        self.list_is_out_of_date();
        // "Quit that program, then press r": the open files are asked again.
        self.temp_started = false;
        if self.screen_shown == Screen::Targets {
            self.start_temp_discovery();
        }
        // The same for the installed apps: a program installed or removed
        // since the first look shows up, and the Leftovers follow.
        self.apps_started = false;
        if matches!(self.screen_shown, Screen::Uninstall | Screen::Leftovers) {
            self.start_apps_discovery();
        }
        // Files may have changed: compare them again.
        if self.screen_shown == Screen::Duplicates
            && let Some(root) = self.dups.root.clone()
        {
            self.find_duplicates(root);
        }
        // Locks, running programs and versions in use are read again.
        self.extras_started = false;
        if matches!(self.screen_shown, Screen::Targets | Screen::Runtimes) {
            self.start_extras_discovery();
        }
        Some(root)
    }

    /// Scan one folder again; `None` if the scanner refused.
    pub fn rescan_folder(&mut self, node: &Arc<Node>) -> Option<Arc<Node>> {
        let fresh = self.scanner.rescan_dir(node)?;
        self.list_is_out_of_date();
        Some(fresh)
    }

    /// The scan the list was built from is being replaced.
    pub(crate) fn list_is_out_of_date(&mut self) {
        self.scan_epoch += 1;
        self.targets_synced = false;
    }

    /// Leave the quit warning without quitting. `true` if it was open.
    pub fn dismiss_quit_warning(&mut self) -> bool {
        let open = matches!(self.dialog, Some(Dialog::QuitWarning(_)));
        if open {
            self.dialog = None;
        }
        open
    }

    /// Is something running or being asked? Then nothing else may start: a
    /// second job would drop the first one's results, and a new dialog would
    /// hide what is on screen. Checked here so no front end has to remember.
    fn busy(&mut self) -> bool {
        let busy = self.job.is_some()
            || self.cmd_job.is_some()
            || self.restore_job.is_some()
            || self.dialog.is_some();
        if busy {
            self.notice = Some("Finish what is open first".to_string());
        }
        busy
    }

    /// Open the review of everything marked, if there is anything.
    pub fn open_review(&mut self) {
        if self.busy() {
            return;
        }
        let dropped = self.recheck_app_marks();
        let commands = self.review_commands();
        if self.marks.is_empty() && commands.is_empty() {
            if dropped == 0 {
                self.notice = Some("Nothing marked yet. Press space to mark items.".to_string());
            }
            return;
        }
        let mut items: Vec<ReviewItem> = self
            .marks
            .iter()
            .map(|(path, usage)| ReviewItem {
                path: path.clone(),
                usage: *usage,
                safety: self.policy.classify_real(path),
                needs_admin: !path.starts_with(self.policy.home())
                    && path.parent().is_none_or(|p| !crate::elevate::can_write(p)),
                warn: self.part_warning(path),
                key: crate::elevate::identity_key(path).ok(),
            })
            .collect();
        items.sort_by(|a, b| {
            b.usage
                .disk
                .cmp(&a.usage.disk)
                .then_with(|| a.path.cmp(&b.path))
        });
        let total = items.iter().map(|i| i.usage).sum();
        // The same figure the footer shows, unless it is still being worked out.
        // (never worked out here: that can take long on a big tree, so a
        // review opened mid-calculation fills the figure in when it lands).
        let (space, space_ready) = match (self.set_space.pending, self.set_space.value) {
            (false, Some(j)) => (j.base, true),
            _ => (Space::default(), false),
        };
        let mut problems = self.docker_problems();
        problems.extend(self.receipt_pair_problems());
        problems.extend(self.duplicate_problems());
        self.open_dialog(Dialog::Review(Review {
            items,
            commands,
            total,
            space_ready,
            space,
            problems,
        }));
    }

    /// The warning an app's page puts on this folder (its profile data).
    fn part_warning(&self, path: &Path) -> Option<String> {
        if let Some(e) = self.extras.iter().find(|e| e.path == path) {
            return e.warn.clone();
        }
        let input = self.apps_input.as_ref()?;
        let left = match &input.leftovers {
            crate::catalog::leftovers::LeftoversState::Ready(g) => g.as_slice(),
            _ => &[],
        };
        input
            .installed
            .iter()
            .flat_map(|g| g.parts.iter())
            .chain(left.iter().flat_map(|g| g.parts.iter()))
            .find(|p| p.path == path)
            .and_then(|p| p.warn.clone())
    }

    /// `x`: the review becomes the "delete for good" question.
    pub fn to_irreversible(&mut self, id: DialogId) {
        if id != self.dialog_id {
            return;
        }
        match self.dialog.take() {
            // "Delete for good" is no way round what Docker would refuse.
            Some(Dialog::Review(r)) if !r.problems.is_empty() => {
                self.notice = Some(r.problems[0].clone());
                self.dialog = Some(Dialog::Review(r));
            }
            // The next question does not show the commands, so they must
            // have been seen here.
            Some(Dialog::Review(r)) if !r.commands.is_empty() && !self.commands_shown => {
                self.notice = Some(SCROLL_TO_COMMANDS.to_string());
                self.dialog = Some(Dialog::Review(r));
            }
            Some(Dialog::Review(r)) => {
                let shown = self.commands_shown;
                self.open_dialog(Dialog::Irreversible(r));
                self.commands_shown = shown;
            }
            other => self.dialog = other,
        }
    }

    /// `f`: switch the review's commands that have one to their `--force` form.
    pub fn toggle_force(&mut self) {
        if let Some(Dialog::Review(r)) = &mut self.dialog {
            let mut changed = false;
            for c in r.commands.iter_mut().filter(|c| c.can_force) {
                c.force = !c.force;
                c.refresh_line();
                changed = true;
            }
            // The lines changed, so the end must be shown again.
            if changed {
                self.commands_shown = false;
            }
        }
    }

    /// From the result screen: run the lock-blocked commands again, forced. It
    /// goes through the review like anything else, so it needs a `y`.
    /// `true` if that review opened.
    pub fn retry_forced(&mut self) -> bool {
        let Some(Dialog::Finish(f)) = &self.dialog else {
            return false;
        };
        if f.retry.is_empty() {
            return false;
        }
        let commands = f.retry.clone();
        self.open_dialog(Dialog::Review(Review {
            items: Vec::new(),
            commands,
            total: Usage::default(),
            space_ready: true,
            space: Space::default(),
            problems: Vec::new(),
        }));
        true
    }

    /// `r` in the "run it yourself" dialog: the user ran the commands.
    /// `true`: the front end should read everything again.
    pub fn manual_ran(&mut self) -> bool {
        let Some(Dialog::Manual(m)) = &self.dialog else {
            return false;
        };
        if let Some(id) = m.restore.clone() {
            let usage = self.held.iter().find(|i| i.id == id).map(HeldItem::usage);
            if self.holding.forget_restored(&id).is_ok()
                && let Some(u) = usage
            {
                self.accounting.record_restore(u);
                self.list_is_out_of_date();
            }
        }
        // Slots whose item never arrived are given back.
        let Some(Dialog::Manual(m)) = &self.dialog else {
            return false;
        };
        for r in &m.slots {
            if std::fs::symlink_metadata(&r.payload).is_err() {
                self.holding.unreserve(r);
            } else {
                // Moved by hand with sudo: a restore needs the password too.
                let _ = self.holding.mark_elevated(&r.item.id);
            }
        }
        self.dialog = None;
        // What was moved by hand is gone from the lists too: the marks of
        // paths that no longer exist go and the scan forgets them.
        self.moves_done(Usage::default(), Usage::default());
        self.config_hints.clear();
        self.refresh_held();
        true
    }

    /// Put the held item `id` back where it came from.
    pub fn restore(&mut self, id: &str) {
        if self.busy() {
            return;
        }
        match self.held.iter().find(|i| i.id == id).cloned() {
            Some(item) => match self.holding.restore_plan(&item.id) {
                Ok(RestorePlan::NeedsPassword { from, to, uid, gid }) => {
                    self.open_dialog(Dialog::ConfirmRestore(RestoreTarget {
                        id: item.id.clone(),
                        name: item.held_name.clone(),
                        original: to,
                        from,
                        uid,
                        gid,
                        usage: item.usage(),
                    }));
                }
                Ok(RestorePlan::Direct) => match self.holding.restore(&item.id) {
                    Ok(_) => {
                        self.accounting.record_restore(item.usage());
                        self.list_is_out_of_date();
                        self.notice = Some(format!("Restored {}", item.held_name));
                    }
                    Err(e) => self.notice = Some(e.to_string()),
                },
                Err(e) => self.notice = Some(e.to_string()),
            },
            None => self.notice = Some("That item is no longer in ToBeDeleted".to_string()),
        }
        self.refresh_held();
        self.changes.push(Change::Rows);
    }

    /// Ask whether to delete the held item `id` for good.
    pub fn ask_delete_forever(&mut self, id: &str) {
        if self.busy() {
            return;
        }
        let target = self
            .held
            .iter()
            .find(|i| i.id == id)
            .map(|item| ForeverTarget::Item {
                id: item.id.clone(),
                name: item.held_name.clone(),
                usage: item.usage(),
            });
        match target {
            Some(target) => {
                self.open_dialog(Dialog::ConfirmForever(target));
            }
            None => self.notice = Some("That item is no longer in ToBeDeleted".to_string()),
        }
    }

    /// Ask whether to delete everything held for good.
    pub fn ask_empty_all(&mut self) {
        if self.busy() {
            return;
        }
        if self.held.is_empty() {
            self.notice = Some("ToBeDeleted is empty".to_string());
            return;
        }
        let all = ForeverTarget::All {
            count: self.held.len(),
            usage: self.held.iter().map(HeldItem::usage).sum(),
        };
        self.open_dialog(Dialog::ConfirmForever(all));
    }

    /// Reflect finished cleanups in the scan, one step per tick: what is gone
    /// leaves the tree at once; what changed is scanned again (one folder at a
    /// time, since a scan is running while it happens).
    pub(crate) fn process_refresh(&mut self) {
        // Not under a running job or an open dialog: a scan would slow the job
        // and make the finish screen stutter.
        let busy = self.job.is_some()
            || self.cmd_job.is_some()
            || self.restore_job.is_some()
            || self.dialog.is_some();
        if busy || self.refresh_queue.is_empty() || !self.scanner.is_idle() {
            return;
        }
        let mut changed = false;
        while let Some(item) = self.refresh_queue.pop_front() {
            match item {
                // Gone even if the scan never held it (an app in
                // /Applications): the lists must not keep showing it.
                Refresh::Gone(p) => {
                    self.forget_path(&p);
                    changed = true;
                }
                Refresh::Changed(p) => {
                    self.forget_walked(&p);
                    if std::fs::symlink_metadata(&p).is_err() {
                        changed |= self.forget_path(&p);
                        continue;
                    }
                    let Some(node) = locate(&self.root, &p) else {
                        continue;
                    };
                    if node.path == self.root.path {
                        continue; // the whole scan root: that is a rescan (R)
                    }
                    if let Some(fresh) = self.scanner.rescan_dir(&node) {
                        // Anyone looking inside the old subtree sees the new one.
                        self.changes.push(Change::Replaced(fresh));
                        changed = true;
                        break; // a scan is running now; the rest waits for it
                    }
                }
            }
        }
        if changed {
            self.scan_epoch += 1;
            self.targets_synced = false;
            self.holders_key = None;
            self.changes.push(Change::Rows);
            self.marks_changed();
        }
    }

    /// A path that is gone: leave the tree. A file is not in the tree, so its
    /// folder is counted again instead.
    /// Sizes kept for `path`, what is in it and what holds it are no longer true.
    fn forget_walked(&mut self, path: &Path) {
        let mut kept = self
            .walked
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        kept.retain(|k, _| !k.starts_with(path) && !path.starts_with(k));
        self.walked = Arc::new(std::sync::Mutex::new(kept));
    }

    pub(crate) fn forget_path(&mut self, path: &Path) -> bool {
        self.forget_duplicates(path);
        self.forget_walked(path);
        if let Some(node) = locate(&self.root, path) {
            if node.path == self.root.path {
                return false;
            }
            // Someone inside the folder is moved out to its parent.
            self.changes.push(Change::Gone(node.path.clone()));
            return self.scanner.forget_dir(&node);
        }
        if let Some(parent) = path.parent()
            && locate(&self.root, parent).is_some()
        {
            self.refresh_queue
                .push_back(Refresh::Changed(parent.to_path_buf()));
        }
        false
    }

    /// What the running tool command is doing, for the Working dialog.
    pub fn command_status(&self) -> Option<CommandStatus> {
        let ctl = self.cmd_ctl.as_ref()?;
        Some(CommandStatus {
            elapsed: ctl.elapsed(),
            last_line: ctl.last_line(),
            cancelling: ctl.cancelled(),
        })
    }

    /// For a quit that cannot be cancelled (macOS `terminate:`): block until
    /// no job runs, then quit. A running command is cancelled and the ones
    /// not started are dropped; a running move or permanent delete finishes,
    /// and what it did is booked. Waits for the job to say it is done, never
    /// for a guessed time.
    pub fn finish_now(&mut self) {
        // Nobody will be there to run commands by hand: book no slots for
        // them, and give back booked ones that nothing was moved into.
        self.finishing = true;
        if let Some(Dialog::Manual(m)) = &self.dialog {
            for slot in &m.slots {
                if std::fs::symlink_metadata(&slot.payload).is_err() {
                    self.holding.unreserve(slot);
                }
            }
            self.dialog = None;
        }
        // Commands waiting for a move to finish are never started.
        if self.job.is_some() {
            self.pending_commands.clear();
            self.pending_meta.clear();
        }
        if let Some(ctl) = &self.cmd_ctl {
            ctl.cancel();
        }
        while self.job.is_some() || self.cmd_job.is_some() {
            // Read "ended" before polling: what it sent before ending is then
            // sure to be picked up.
            let delete_ended = self.job.as_ref().is_some_and(DeleteJob::thread_ended);
            let command_ended = self.cmd_job.as_ref().is_some_and(CommandJob::thread_ended);
            self.poll_job();
            self.poll_commands();
            // A thread that ended without saying "finished" never will.
            if delete_ended {
                self.job = None;
            }
            if command_ended {
                self.cmd_job = None;
                self.cmd_ctl = None;
            }
            if self.job.is_some() || self.cmd_job.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        self.quit_after_job = false;
        self.should_quit = true;
    }

    /// Quitting while a delete is running would kill it half-way, so wait
    /// for it to finish first.
    pub fn request_quit(&mut self) {
        if self.cmd_job.is_some() && self.job.is_none() {
            // A tool command is stoppable: stop it, then quit.
            if let Some(ctl) = &self.cmd_ctl {
                ctl.cancel();
            }
            self.quit_after_job = true;
            self.notice = Some("Stopping the command before quitting...".to_string());
        } else if self.job.is_some() || self.cmd_job.is_some() {
            self.quit_after_job = true;
            self.notice = Some("Finishing the delete before quitting...".to_string());
        } else if matches!(self.dialog, Some(Dialog::QuitWarning(_))) || self.held.is_empty() {
            // Nothing waiting in ToBeDeleted, or the user asked twice.
            self.should_quit = true;
        } else {
            let warning = QuitWarning {
                count: self.held.len(),
                usage: self.held.iter().map(HeldItem::usage).sum(),
            };
            self.open_dialog(Dialog::QuitWarning(warning));
        }
    }

    pub fn cancel(&mut self) {
        // Nothing was moved by hand: give the booked slots back.
        if let Some(Dialog::Manual(m)) = &self.dialog {
            for r in &m.slots {
                self.holding.unreserve(r);
            }
        }
        // A move or a delete cannot be cancelled half-way; a running tool
        // command can (it is stopped, and the ones after it are skipped).
        if let Some(Dialog::Deleting(p)) = self.dialog.take() {
            if p.phase == Phase::Command
                && let Some(ctl) = &self.cmd_ctl
            {
                ctl.cancel();
                self.notice = Some("Cancelling the command...".to_string());
            }
            self.dialog = Some(Dialog::Deleting(p));
        }
    }

    /// Say yes to dialog `id`. `false` means it was refused and nothing ran.
    pub fn confirm(&mut self, id: DialogId, consent: Consent) -> bool {
        if id != self.dialog_id {
            return false;
        }
        if consent == Consent::DefaultKey {
            let needs_explicit = match &self.dialog {
                Some(Dialog::Review(r)) => r.needs_y(),
                Some(
                    Dialog::Irreversible(_)
                    | Dialog::ConfirmForever(_)
                    | Dialog::CheckUpdates { .. }
                    | Dialog::ConfirmRestore(_)
                    | Dialog::QuitWarning(_),
                ) => true,
                _ => false,
            };
            if needs_explicit {
                return false;
            }
        }
        // Copies may have changed while the review was open.
        if matches!(
            self.dialog,
            Some(Dialog::Review(_) | Dialog::Irreversible(_))
        ) && let Some(why) = self.duplicate_problems().into_iter().next()
        {
            self.notice = Some(why);
            return false;
        }
        match self.dialog.take() {
            Some(Dialog::QuitWarning(_)) => self.should_quit = true,
            Some(Dialog::Review(r)) if !r.problems.is_empty() => {
                // Docker would refuse part of it: say why, run nothing.
                self.notice = Some(r.problems[0].clone());
                self.dialog = Some(Dialog::Review(r));
                return false;
            }
            Some(Dialog::Review(r)) if !r.commands.is_empty() && !self.commands_shown => {
                // Never run a command that was not on screen: they are at
                // the end of the list.
                self.notice = Some(SCROLL_TO_COMMANDS.to_string());
                self.dialog = Some(Dialog::Review(r));
                return false;
            }
            Some(Dialog::Review(r)) => self.run_delete(r, DeleteMode::SoftOnly),
            Some(Dialog::Irreversible(r)) => self.run_delete(r, DeleteMode::SoftThenEmpty),
            Some(Dialog::ConfirmForever(t)) => self.run_forever(t),
            Some(Dialog::CheckUpdates { .. }) => self.consent_to_updates(),
            Some(Dialog::ConfirmRestore(t)) => self.run_restore(t),
            Some(Dialog::Deleting(p)) => {
                self.dialog = Some(Dialog::Deleting(p));
                return false;
            }
            Some(d @ Dialog::Manual(_)) => {
                self.dialog = Some(d);
                return false;
            }
            Some(Dialog::Finish(_)) | Some(Dialog::Notice(_)) => {}
            None => return false,
        }
        true
    }

    /// The privileged step, built the same way for a delete and a restore.
    fn elevator(&self) -> crate::elevate::OsascriptElevator {
        crate::elevate::OsascriptElevator {
            runner: Arc::clone(&self.runner),
            policy: Arc::clone(&self.policy),
            items_dir: self.holding.dir().join("items"),
            run_programs: crate::catalog::appmgr::Managers::system().port,
        }
    }

    /// Give a root-owned item back to root through the password prompt. The
    /// prompt waits for a person, so it runs on a thread.
    fn run_restore(&mut self, t: RestoreTarget) {
        let elevator = self.elevator();
        let op = crate::elevate::ElevatedOp::Put {
            from: t.from.clone(),
            to: t.original.clone(),
            uid: t.uid,
            gid: t.gid,
        };
        self.notice = Some("Waiting for your password...".to_string());
        let handle = std::thread::spawn(move || elevator.run_batch(&[op]));
        self.restore_job = Some((t, handle));
    }

    /// The restore's prompt finished: the filesystem says whether it worked.
    pub(crate) fn poll_restore(&mut self) {
        if !self
            .restore_job
            .as_ref()
            .is_some_and(|(_, h)| h.is_finished())
        {
            return;
        }
        let Some((t, handle)) = self.restore_job.take() else {
            return;
        };
        let result = handle
            .join()
            .unwrap_or_else(|_| Err(ElevateError::Failed("the restore thread panicked".into())));
        if self.holding.forget_restored(&t.id).is_ok() {
            self.accounting.record_restore(t.usage);
            self.list_is_out_of_date();
            self.notice = Some(format!("Restored {}", t.name));
        } else {
            let reason = match result {
                Err(e) => e.to_string(),
                Ok(()) => "the item is still in ToBeDeleted".to_string(),
            };
            let (from, to) = (t.from.to_string_lossy(), t.original.to_string_lossy());
            self.notice = Some(format!("{} was not restored ({reason})", t.name));
            self.open_dialog(Dialog::Manual(Manual {
                reason,
                // One line, guarded like the script: never into something that
                // appeared at the original place meanwhile.
                lines: vec![format!(
                    "[ ! -e {to} ] && [ ! -L {to} ] && sudo /bin/mv -- {} {to} && sudo /usr/sbin/chown -R {}:{} {to}",
                    shell_quote(&from),
                    t.uid,
                    t.gid,
                    to = shell_quote(&to)
                )],
                copied: false,
                slots: Vec::new(),
                restore: Some(t.id.clone()),
            }));
        }
        self.refresh_held();
        self.changes.push(Change::Rows);
    }

    /// `c` in the "run it yourself" dialog: put the commands on the clipboard.
    pub fn manual_copy(&mut self) {
        let Some(Dialog::Manual(m)) = &mut self.dialog else {
            return;
        };
        let text = m.lines.join("\n");
        let spec = CommandSpec::new("/usr/bin/pbcopy", &[]).with_stdin(&text);
        let ok = self.runner.run(&spec, &RunControl::new()).ok;
        m.copied = ok;
        self.notice = Some(if ok {
            "Copied the commands".to_string()
        } else {
            "Could not copy; select the lines with the mouse".to_string()
        });
    }

    /// After a delete: items outside home that could not be moved get their
    /// exact commands, each against a booked ToBeDeleted slot, so doing it by
    /// hand keeps the soft delete.
    pub(crate) fn open_manual(&mut self, reason: String) {
        let failed = std::mem::take(&mut self.job_failed);
        let user = crate::elevate::current_user().unwrap_or_default();
        let (mut slots, mut lines) = (Vec::new(), Vec::new());
        let daemons = crate::elevate::Elevator::daemons_dir(&self.elevator());
        for path in failed {
            if std::fs::symlink_metadata(&path).is_err() {
                continue;
            }
            let usage = self.job_usage.get(&path).copied().unwrap_or_default();
            if let Ok(r) = self.holding.reserve(&self.policy, &path, usage) {
                // A launch daemon is stopped first, as the password step does:
                // moving its file alone would leave it running without one.
                lines.extend(daemon_stop_line(&path, &daemons));
                lines.push(format!(
                    "sudo /bin/mv -- {} {}",
                    shell_quote(&path.to_string_lossy()),
                    shell_quote(&r.payload.to_string_lossy())
                ));
                lines.push(format!(
                    "sudo /usr/sbin/chown -R {} {}",
                    shell_quote(&user),
                    shell_quote(&r.payload.to_string_lossy())
                ));
                slots.push(r);
            }
        }
        if !slots.is_empty() {
            self.open_dialog(Dialog::Manual(Manual {
                reason,
                lines,
                copied: false,
                slots,
                restore: None,
            }));
        }
    }

    /// The marked tool commands, as the review lists them.
    pub(crate) fn review_commands(&self) -> Vec<ReviewCommand> {
        self.targets
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().map(move |r| (g, r)))
            .filter_map(|(g, r)| match &r.kind {
                crate::targets::RowKind::Command { id, spec, notes }
                    if self.tool_marks.contains(id)
                        && !self.marks.keys().any(|m| r.row.path.starts_with(m)) =>
                {
                    Some(ReviewCommand {
                        id: id.clone(),
                        tool: g.title.clone(),
                        line: spec.display(),
                        spec: spec.clone(),
                        up_to: r.row.frees.unwrap_or(0),
                        path: r.row.path.clone(),
                        can_force: spec.can_force(),
                        force: false,
                        group: Vec::new(),
                        warn: crate::catalog::appmgr::review_warn(id, notes.warn.clone()),
                    })
                }
                _ => None,
            })
            .chain(self.docker_review_commands())
            .chain(self.snap_review_commands())
            .chain(self.after_removal_commands())
            .collect()
    }

    /// An installer receipt is two files; with only one marked, `pkgutil` would
    /// find a broken receipt. The review explains and runs nothing.
    pub(crate) fn receipt_pair_problems(&self) -> Vec<String> {
        use crate::catalog::apppolicy::{RECEIPTS_DIR, receipt_file_id};
        let mut out = Vec::new();
        for path in self.marks.keys() {
            let Some(id) = receipt_file_id(path) else {
                continue;
            };
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let other = if ext == "plist" { "bom" } else { "plist" };
            let sibling = Path::new(RECEIPTS_DIR).join(format!("{id}.{other}"));
            if !self.marks.contains_key(&sibling) {
                out.push(format!(
                    "The installer receipt of {id} is two files: mark both ({id}.{other} is not marked)"
                ));
            }
        }
        out
    }

    /// The marked app bundles (a folder ending `.app`).
    fn marked_bundles(&self) -> Vec<PathBuf> {
        self.marks
            .keys()
            .filter(|p| p.extension().is_some_and(|e| e == "app"))
            .cloned()
            .collect()
    }

    /// What runs after a marked bundle is moved: forget it in Launch Services
    /// and, if the Dock has a tile of it, remove the tile and restart the Dock
    /// once. Listed like any command so it is seen before `y`.
    fn after_removal_commands(&self) -> Vec<ReviewCommand> {
        use crate::catalog::afterremoval as ar;
        let bundles = self.marked_bundles();
        let make =
            |id: String, line: String, spec: CommandSpec, warn: Option<String>| ReviewCommand {
                id,
                tool: "After removal".to_string(),
                line,
                spec,
                up_to: 0,
                path: PathBuf::new(),
                can_force: false,
                force: false,
                group: Vec::new(),
                warn,
            };
        let mut out: Vec<ReviewCommand> = bundles
            .iter()
            .map(|b| {
                let spec = ar::lsregister_spec(b);
                make(ar::lsregister_id(b), spec.display(), spec, None)
            })
            .collect();
        if let Some(spec) = ar::dock_edit(self.runner.as_ref(), &bundles) {
            let mut c = make(
                ar::DOCK_ID.to_string(),
                format!(
                    "{} && {}",
                    spec.display(),
                    ar::killall_dock_spec().display()
                ),
                spec,
                Some("removes the Dock tile of a removed app and restarts the Dock".into()),
            );
            c.group = vec![(ar::DOCK_RESTART_ID.to_string(), ar::killall_dock_spec())];
            out.push(c);
        }
        out
    }

    /// Just before the commands run, the folders have moved (or not): keep an
    /// after-removal command only for a bundle that is really gone, and read
    /// the Dock again so the edit is made from what it is now.
    fn prune_after_removal(&mut self) {
        use crate::catalog::afterremoval as ar;
        let bundles: Vec<PathBuf> = self
            .pending_commands
            .iter()
            .filter_map(|(id, _)| ar::lsregister_bundle(id))
            .collect();
        let gone: Vec<PathBuf> = bundles
            .iter()
            .filter(|b| std::fs::symlink_metadata(b).is_err())
            .cloned()
            .collect();
        let fresh = ar::dock_edit(self.runner.as_ref(), &gone);
        let keep = |id: &str| match ar::lsregister_bundle(id) {
            Some(b) => gone.contains(&b),
            None if id == ar::DOCK_ID || id == ar::DOCK_RESTART_ID => fresh.is_some(),
            None => true,
        };
        self.pending_commands.retain(|(id, _)| keep(id));
        self.pending_meta.retain(|m| keep(&m.id));
        // The Dock edit and the unregistering come first, while the Dock was
        // just read (the other commands can take minutes); the restart of the
        // Dock stays last, once, at the end of the whole review.
        let first = |id: &str| id.starts_with(ar::PREFIX) && id != ar::DOCK_RESTART_ID;
        self.pending_commands
            .sort_by_key(|(id, _)| (!first(id), id == ar::DOCK_RESTART_ID));
        self.pending_meta.sort_by_key(|m| !first(&m.id));
        if let Some(spec) = fresh {
            for (id, s) in &mut self.pending_commands {
                if id == ar::DOCK_ID {
                    *s = spec.clone();
                }
            }
            for m in &mut self.pending_meta {
                if m.id == ar::DOCK_ID {
                    m.spec = spec.clone();
                }
            }
        }
    }

    /// Start the delete on a background thread and show its progress.
    pub(crate) fn run_delete(&mut self, review: Review, mode: DeleteMode) {
        let items: Vec<(PathBuf, Usage)> = review
            .items
            .iter()
            .map(|i| (i.path.clone(), i.usage))
            .collect();
        let phases = if mode == DeleteMode::SoftThenEmpty {
            2
        } else {
            1
        };
        self.job_mode = mode;
        self.job_free_before = self.free_now;
        self.job_failure = None;
        self.last_moves = (Usage::default(), Usage::default(), 0);
        self.cmd_outcomes.clear();
        // A MacPorts removal runs in the password batch, not as the user.
        let (mut runs, mut commands) = (Vec::new(), Vec::new());
        for c in review.commands.iter().cloned() {
            match crate::catalog::appmgr::port_run(&c.id, &c.spec) {
                Some(op) => runs.push(crate::jobs::PortRun {
                    op,
                    bundle: c.path.clone(),
                }),
                None => commands.push(c),
            }
        }
        self.pending_commands = commands
            .iter()
            .flat_map(|c| {
                std::iter::once((c.id.clone(), c.effective_spec())).chain(c.group.iter().cloned())
            })
            .collect();
        self.pending_meta = commands.clone();
        let ids: Vec<String> = commands.iter().map(|c| c.id.clone()).collect();
        self.docker_note_vm_before(&ids);
        self.docker_note_expected_gone(&commands);
        if items.is_empty() && runs.is_empty() {
            self.prune_after_removal();
            if self.pending_commands.is_empty() {
                // Only after-removal commands were listed, and none applies.
                self.pending_meta.clear();
                self.commands_done();
            } else {
                self.start_commands();
            }
            return;
        }
        let items_total: Usage = items.iter().map(|(_, u)| *u).sum();
        self.open_dialog(Dialog::Deleting(DeleteProgress {
            done: 0,
            total: items.len() * phases + runs.len(),
            usage: Usage::default(),
            of: (0..phases).fold(Usage::default(), |acc, _| acc + items_total),
            phase: Phase::Moving,
            current: PathBuf::new(),
        }));
        let expected: std::collections::HashMap<PathBuf, String> = review
            .items
            .iter()
            .filter_map(|i| Some((i.path.clone(), i.key.clone()?)))
            .collect();
        self.job_failed.clear();
        self.job_usage = items.iter().cloned().collect();
        let elevator = Arc::new(self.elevator());
        self.job = Some(DeleteJob::start_checked(
            Arc::clone(&self.holding),
            Arc::clone(&self.policy),
            items,
            mode,
            elevator,
            self.temp_guard(),
            runs,
            expected,
        ));
    }

    /// Drain the running job's events: update the progress dialog and, when
    /// it finishes, record the outcome.
    pub(crate) fn poll_job(&mut self) {
        let events = self.job.as_ref().map(DeleteJob::poll).unwrap_or_default();
        let mut finished = None;
        for event in events {
            match event {
                DeleteEvent::Progress {
                    done,
                    total,
                    usage,
                    of,
                    phase,
                    current,
                } => {
                    if let Some(Dialog::Deleting(p)) = &mut self.dialog {
                        *p = DeleteProgress {
                            done,
                            total,
                            usage,
                            of,
                            phase,
                            current,
                        };
                    }
                }
                DeleteEvent::Failed { path, error } => {
                    if !path.starts_with(self.policy.home()) {
                        self.job_failed.push(path);
                    }
                    if self.job_failure.is_none() {
                        self.job_failure = Some(error);
                    }
                }
                DeleteEvent::Finished {
                    moved,
                    emptied,
                    failures,
                } => finished = Some((moved, emptied, failures)),
            }
        }
        if let Some((moved, emptied, failures)) = finished {
            self.job = None;
            // After-removal commands only for bundles that really moved: when
            // none is left, a refused move still gets its manual-commands dialog.
            self.prune_after_removal();
            if !self.pending_commands.is_empty() {
                // The folders are moved; now the tools' own commands run.
                self.moves_done(moved, emptied);
                self.last_moves = (moved, emptied, failures);
                self.start_commands();
                return;
            }
            let (mode, free_before) = (self.job_mode, self.job_free_before);
            let reason = self.job_failure.clone().unwrap_or_default();
            self.after_delete(mode, moved, emptied, failures, free_before);
            if mode == DeleteMode::SoftOnly && !self.job_failed.is_empty() && !self.finishing {
                self.open_manual(reason);
            }
            if self.quit_after_job {
                self.quit_after_job = false;
                self.request_quit();
            }
        }
    }

    /// Record the outcome of a delete and show the right dialog.
    pub(crate) fn after_delete(
        &mut self,
        mode: DeleteMode,
        moved: Usage,
        emptied: Usage,
        failures: usize,
        free_before: u64,
    ) {
        self.moves_done(moved, emptied);
        let reason = self.job_failure.take();
        let (free_now, tick) = (self.free_now, self.tick);
        let dialog = match mode {
            DeleteMode::SoftThenEmpty | DeleteMode::EmptyHeld => Dialog::Finish(FinishInfo {
                moved,
                emptied,
                free_before,
                free_after: free_now,
                failures,
                first_failure: reason,
                commands: Vec::new(),
                retry: Vec::new(),
                started_tick: tick,
                vm_disk: None,
                hints: std::mem::take(&mut self.config_hints),
            }),
            DeleteMode::SoftOnly => {
                let mut msg = format!(
                    "Moved {} to ToBeDeleted (pending, not freed yet)",
                    both_usage(moved)
                );
                if failures > 0 {
                    msg.push_str(&format!(". {failures} item(s) could not be moved"));
                    if let Some(reason) = reason {
                        msg.push_str(&format!(" ({reason})"));
                    }
                }
                let hints = std::mem::take(&mut self.config_hints);
                if !hints.is_empty() {
                    msg.push_str(&format!(". {}", hints.join("; ")));
                }
                Dialog::Notice(msg)
            }
        };
        self.open_dialog(dialog);
    }

    /// Which of the user's config files still mention the removed paths, as
    /// lines for the finish step (at most five, then a count). Read-only.
    fn hints_for(&self, gone: &[PathBuf]) -> Vec<String> {
        use crate::catalog::confighint::{hint_line, mentions};
        let home = self.policy.home();
        let found = mentions(home, gone);
        let mut lines: Vec<String> = self.leftover_lines(gone);
        if let Some(why) = gone
            .iter()
            .find_map(|p| crate::catalog::afterremoval::restart_reason(p))
        {
            lines.push(format!("Restart the Mac to stop {why} that was removed"));
        }
        lines.extend(found.iter().take(5).map(|(f, r)| hint_line(home, f, r)));
        if found.len() > 5 {
            lines.push(format!("and {} more", found.len() - 5));
        }
        lines
    }

    /// For each removed app bundle: how many other things of that app (known
    /// from its Uninstall group) are still on disk. Reads only the group the
    /// page already holds; the Leftovers page lists them after `R`.
    fn leftover_lines(&self, gone: &[PathBuf]) -> Vec<String> {
        let Some(input) = &self.apps_input else {
            return Vec::new();
        };
        input
            .installed
            .iter()
            .filter(|g| gone.contains(&g.app.path))
            .filter_map(|g| {
                let n = g
                    .parts
                    .iter()
                    .filter(|p| p.path != g.app.path && std::fs::symlink_metadata(&p.path).is_ok())
                    .count();
                (n > 0).then(|| {
                    format!(
                        "{n} {} of {} still on disk (see Leftovers after R)",
                        if n == 1 { "thing" } else { "things" },
                        g.app.name
                    )
                })
            })
            .collect()
    }

    /// Book what a move job did and refresh everything that shows it.
    pub(crate) fn moves_done(&mut self, moved: Usage, emptied: Usage) {
        if moved != Usage::default() {
            self.accounting.record_soft_delete(moved);
        }
        if emptied != Usage::default() {
            self.accounting.record_emptied(emptied);
        }
        // Marks of items that no longer exist were moved; failed ones stay.
        // What moved leaves the scan too, so no row keeps showing it.
        let gone: Vec<PathBuf> = self
            .marks
            .keys()
            .filter(|p| std::fs::symlink_metadata(p).is_err())
            .cloned()
            .collect();
        self.marks
            .retain(|p, _| std::fs::symlink_metadata(p).is_ok());
        // A later call with nothing new (the finish step books again) keeps them.
        if !gone.is_empty() {
            self.config_hints = self.hints_for(&gone);
        }
        self.refresh_queue
            .extend(gone.into_iter().map(Refresh::Gone));
        self.marks_changed();
        self.refresh_free();
        self.refresh_held();
        self.changes.push(Change::Rows);
    }

    /// Run the marked tool commands on a thread and show their progress.
    pub(crate) fn start_commands(&mut self) {
        let specs: Vec<CommandSpec> = self
            .pending_commands
            .iter()
            .map(|(_, spec)| spec.clone())
            .collect();
        self.open_dialog(Dialog::Deleting(DeleteProgress {
            done: 0,
            total: specs.len(),
            usage: Usage::default(),
            of: Usage::default(),
            phase: Phase::Command,
            current: PathBuf::new(),
        }));
        let ctl = RunControl::new();
        self.cmd_ctl = Some(Arc::clone(&ctl));
        self.cmd_job = Some(CommandJob::start(Arc::clone(&self.runner), specs, ctl));
    }

    pub(crate) fn poll_commands(&mut self) {
        let events = self
            .cmd_job
            .as_ref()
            .map(CommandJob::poll)
            .unwrap_or_default();
        for event in events {
            match event {
                CommandEvent::Started { index, total, line } => {
                    if let Some(Dialog::Deleting(p)) = &mut self.dialog {
                        p.done = index;
                        p.total = total;
                        p.phase = Phase::Command;
                        p.current = PathBuf::from(line);
                    }
                }
                CommandEvent::Done {
                    line,
                    ok,
                    cancelled,
                    output_tail,
                } => {
                    let note = output_tail
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())
                        .unwrap_or("")
                        .trim()
                        .chars()
                        .take(100)
                        .collect();
                    self.cmd_outcomes.push(CommandOutcome {
                        line,
                        ok,
                        cancelled,
                        note,
                        lock_wait: !ok && !cancelled && is_lock_wait(&output_tail),
                    });
                    if let Some(Dialog::Deleting(p)) = &mut self.dialog {
                        p.done = self.cmd_outcomes.len();
                    }
                }
                CommandEvent::Finished => self.commands_done(),
            }
        }
    }

    /// Every command has run: forget their marks and show how it went.
    pub(crate) fn commands_done(&mut self) {
        self.cmd_job = None;
        self.cmd_ctl = None;
        let mut docker_ran = false;
        let mut snapshots_ran = false;
        let mut models_ran = false;
        for (id, _) in std::mem::take(&mut self.pending_commands) {
            models_ran |= id.starts_with("ollama:");
            self.forget_update(&id);
            self.ran_commands.insert(id.clone());
            docker_ran |= is_docker_id(&id);
            snapshots_ran |= is_snapshot_id(&id);
            if id == crate::snapshots::ALL_ID {
                // One command took every snapshot: their own marks go with it.
                self.tool_marks.retain(|m| !is_snapshot_id(m));
            }
            self.tool_marks.remove(&id);
        }
        // Ask which models are left, whether or not the removal worked.
        if models_ran {
            self.extras_started = false;
            self.start_extras_discovery();
        }
        // The folders the commands cleaned changed on disk: scan them again
        // (Docker's commands have no folder).
        let changed: Vec<PathBuf> = self
            .pending_meta
            .iter()
            .map(|m| m.path.clone())
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        self.refresh_queue
            .extend(changed.into_iter().map(Refresh::Changed));
        // Commands that failed only because a lock was held, and that have a
        // force variant, can be offered again in their forced form.
        let outcomes = std::mem::take(&mut self.cmd_outcomes);
        let metas = std::mem::take(&mut self.pending_meta);
        let succeeded: u64 = metas
            .iter()
            .zip(&outcomes)
            // What a snapshot holds is no upper bound of what was freed.
            .filter(|(meta, out)| out.ok && !is_snapshot_id(&meta.id))
            .map(|(meta, _)| meta.up_to)
            .sum();
        if succeeded > 0 {
            self.accounting.record_commands(succeeded);
        }
        let retry: Vec<ReviewCommand> = metas
            .into_iter()
            .zip(&outcomes)
            .filter(|(meta, out)| meta.can_force && !meta.force && out.lock_wait)
            .map(|(mut meta, _)| {
                meta.force = true;
                meta.refresh_line();
                meta
            })
            .collect();
        self.marks_changed();
        self.refresh_free();
        self.refresh_held();
        self.changes.push(Change::Rows);
        self.rebuild_targets();
        let vm_disk = self.docker_after_commands(docker_ran);
        if snapshots_ran {
            self.snapshots_deleted();
        }
        let (moved, emptied, failures) = self.last_moves;
        let finish = FinishInfo {
            moved,
            emptied,
            free_before: self.job_free_before,
            free_after: self.free_now,
            failures,
            first_failure: self.job_failure.take(),
            commands: outcomes,
            retry,
            started_tick: self.tick,
            vm_disk,
            hints: std::mem::take(&mut self.config_hints),
        };
        self.open_dialog(Dialog::Finish(finish));
        if self.quit_after_job {
            self.quit_after_job = false;
            self.request_quit();
        }
    }

    /// Permanently delete held items on a background thread, with progress.
    pub(crate) fn run_forever(&mut self, target: ForeverTarget) {
        let items: Vec<HeldItem> = match &target {
            ForeverTarget::Item { id, .. } => {
                self.held.iter().filter(|i| &i.id == id).cloned().collect()
            }
            ForeverTarget::All { .. } => self.held.clone(),
        };
        if items.is_empty() {
            self.refresh_held();
            return;
        }
        self.job_mode = DeleteMode::EmptyHeld;
        self.job_free_before = self.free_now;
        self.job_failure = None;
        self.open_dialog(Dialog::Deleting(DeleteProgress {
            done: 0,
            total: items.len(),
            usage: Usage::default(),
            of: items.iter().map(HeldItem::usage).sum(),
            phase: Phase::Deleting,
            current: PathBuf::new(),
        }));
        self.job = Some(DeleteJob::empty_held(Arc::clone(&self.holding), items));
    }
}

/// `sudo launchctl bootout system/<label>` for a plist of the daemons folder.
fn daemon_stop_line(path: &Path, daemons: &Path) -> Option<String> {
    match crate::elevate::bootout_op(path, daemons)? {
        crate::elevate::ElevatedOp::Bootout { target } => Some(format!(
            "sudo /bin/launchctl bootout {}",
            shell_quote(&target)
        )),
        _ => None,
    }
}

/// `'text'` for a POSIX shell, whatever the text holds.
pub(crate) fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use super::super::*;
    use crate::catalog::command::FakeRunner;
    use crate::safety::Safety;
    use crate::scan::Row;
    use crate::targets::{Group, RowKind, SectionKind, TRow};
    use crate::testutil::session;

    fn poll_until(s: &mut Session, what: &str, done: impl Fn(&Session, &[Change]) -> bool) {
        let mut seen = Vec::new();
        for _ in 0..24_000 {
            seen.extend(s.poll());
            if done(s, &seen) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}: {seen:?}");
    }

    #[test]
    fn quit_waits_for_a_delete_job() {
        let (_dir, home, mut s) = session(&["work/f"]);
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        s.open_review();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        s.request_quit();
        assert!(!s.should_quit, "the delete has not finished");
        // Then the quit goes on: ToBeDeleted holds the item, so it asks.
        poll_until(&mut s, "the quit to go on", |s, _| {
            matches!(s.dialog, Some(Dialog::QuitWarning(_)))
        });
        assert!(!home.join("work").exists());
        assert_eq!(s.holding.list().unwrap().len(), 1);
        assert!(!s.should_quit);
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        assert!(s.should_quit);
    }

    #[test]
    fn poll_reports_the_tree_change_after_a_delete() {
        let (_dir, home, mut s) = session(&["work/sub/f", "other/f"]);
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        s.open_review();
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        let gone = home.join("work");
        poll_until(&mut s, "the finish screen", |s, changes| {
            matches!(s.dialog, Some(Dialog::Notice(_)))
                && changes.iter().any(|c| matches!(c, Change::Held))
        });
        assert!(s.marks.is_empty());
        s.dialog = None; // closed: now the tree catches up
        poll_until(&mut s, "the folder leaving the tree", |_, changes| {
            changes
                .iter()
                .any(|c| matches!(c, Change::Gone(p) if *p == gone))
        });
    }

    #[test]
    fn restore_of_an_unknown_id_is_a_notice() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.restore("123-456");
        assert!(s.notice.is_some());
        s.ask_delete_forever("123-456");
        assert!(s.dialog.is_none(), "nothing to ask about");
    }

    /// A list with one command row per name, all marked.
    fn mark_commands(s: &mut Session, home: &Path, names: &[&str]) {
        let rows = names
            .iter()
            .map(|name| TRow {
                row: Row {
                    name: (*name).into(),
                    path: home.join(name),
                    is_dir: true,
                    size: 0,
                    disk: 0,
                    files: 0,
                    scanning: false,
                    node: None,
                    space: None,
                    frees: Some(0),
                    mtime: 0,
                },
                kind: RowKind::Command {
                    id: (*name).to_string(),
                    spec: CommandSpec::new("/x/tool", &[name]),
                    notes: Default::default(),
                },
                safety: Safety::Safe,
                regen: String::new(),
                note: None,
                kept: false,
                tier: crate::catalog::appfiles::Tier::Certain,
                locked: None,
                shared_with: Vec::new(),
            })
            .collect();
        s.targets.groups = vec![Group {
            title: "tool".to_string(),
            label: "tool".to_string(),
            subtitle: String::new(),
            section: SectionKind::Tools,
            rows,
            open: true,
            bundles: Vec::new(),
            running: false,
            apple: false,
        }];
        s.tool_marks.extend(names.iter().map(|n| n.to_string()));
    }

    fn confirm_review(s: &mut Session) {
        s.open_review();
        s.report_commands_shown(s.dialog_id);
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
    }

    /// Run `finish_now` on a thread, so a hang fails the test instead of it.
    fn finish_within_five_seconds(mut s: Session) -> Session {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            s.finish_now();
            let _ = tx.send(s);
        });
        rx.recv_timeout(Duration::from_secs(120))
            .expect("finish_now did not return")
    }

    #[test]
    fn finish_now_waits_for_the_delete_and_records_it() {
        let (_dir, home, mut s) = session(&["work/f"]);
        assert!(s.toggle_path(home.join("work"), Usage::new(4096, 4096), "work"));
        confirm_review(&mut s);
        let s = finish_within_five_seconds(s);
        assert!(!home.join("work").exists());
        assert_eq!(s.holding.list().unwrap().len(), 1);
        assert_eq!(s.accounting.pending(), Usage::new(4096, 4096));
        assert!(s.job.is_none() && s.should_quit);
    }

    #[test]
    fn finish_now_cancels_the_command_and_skips_the_rest() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        let fake = Arc::new(FakeRunner::new(&[]).waiting_for_cancel());
        s.runner = fake.clone();
        mark_commands(&mut s, &home, &["one", "two"]);
        confirm_review(&mut s);
        poll_until(&mut s, "the first command", |_, _| !fake.calls().is_empty());
        let s = finish_within_five_seconds(s);
        assert_eq!(fake.calls().len(), 1, "the second never started");
        assert!(s.cmd_job.is_none() && s.should_quit);
    }

    #[test]
    fn finish_now_starts_no_command_after_a_move() {
        let (_dir, home, mut s) = session(&["work/f"]);
        let fake = Arc::new(FakeRunner::new(&[]));
        s.runner = fake.clone();
        mark_commands(&mut s, &home, &["one"]);
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        confirm_review(&mut s);
        // Nothing has been polled: the move is still the running job.
        let s = finish_within_five_seconds(s);
        std::thread::sleep(Duration::from_millis(50));
        assert!(fake.calls().is_empty(), "{:?}", fake.calls().len());
        assert!(!home.join("work").exists(), "the move itself finished");
        assert!(s.job.is_none() && s.cmd_job.is_none() && s.should_quit);
        assert!(s.tool_marks.contains("one"), "it did not run");
    }

    #[test]
    fn finish_now_when_idle_returns_at_once() {
        let (_dir, _home, s) = session(&["a.txt"]);
        let s = finish_within_five_seconds(s);
        assert!(s.should_quit);
    }

    #[test]
    fn finish_now_returns_when_a_job_thread_dies() {
        let (_dir, home, mut s) = session(&["a.txt"]);
        // The command thread panics, so it never reports that it finished.
        s.runner = Arc::new(FakeRunner::new(&[]).probing(|_| panic!("job thread dies")));
        mark_commands(&mut s, &home, &["one"]);
        confirm_review(&mut s);
        let s = finish_within_five_seconds(s);
        assert!(s.cmd_job.is_none() && s.should_quit);
    }

    /// `x` must not be a way round "a command that was never on screen".
    #[test]
    fn x_cannot_carry_unshown_commands_to_the_delete_for_good_question() {
        let (_dir, home, mut s) = session(&["work/f"]);
        let fake = Arc::new(FakeRunner::new(&[]));
        s.runner = fake.clone();
        mark_commands(&mut s, &home, &["one"]);
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        s.open_review();
        s.to_irreversible(s.dialog_id);
        assert!(matches!(s.dialog, Some(Dialog::Review(_))));
        assert!(s.notice.is_some());
        std::thread::sleep(Duration::from_millis(50));
        assert!(fake.calls().is_empty() && home.join("work").exists());
        // Once shown, `x` works and the question can be answered.
        s.report_commands_shown(s.dialog_id);
        s.to_irreversible(s.dialog_id);
        assert!(matches!(s.dialog, Some(Dialog::Irreversible(_))));
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        poll_until(&mut s, "the command", |_, _| fake.calls().len() == 1);
    }

    #[test]
    fn forcing_a_command_needs_the_end_shown_again() {
        let (_dir, home, mut s) = session(&["work/f"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        mark_commands(&mut s, &home, &["one"]);
        s.open_review();
        let id = s.dialog_id;
        match &mut s.dialog {
            Some(Dialog::Review(r)) => r.commands[0].can_force = true,
            _ => panic!("no review"),
        }
        s.report_commands_shown(id);
        s.toggle_force();
        assert!(!s.confirm(id, Consent::Explicit));
        assert!(matches!(s.dialog, Some(Dialog::Review(_))));
        s.report_commands_shown(id);
        assert!(s.confirm(id, Consent::Explicit));
    }

    fn dock_with(app: &Path) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>persistent-apps</key><array><dict><key>tile-data</key><dict><key>file-data</key><dict><key>_CFURLString</key><string>file://{}/</string></dict></dict></dict></array></dict></plist>"#,
            app.display()
        )
    }

    #[test]
    fn the_manual_lines_for_a_daemon_stop_it_before_the_move() {
        let d = tempfile::tempdir().unwrap();
        let plist = d.path().join("dev.x.stubborn.plist");
        std::fs::write(
            &plist,
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>dev.x.stubborn</string></dict></plist>"#,
        )
        .unwrap();
        assert_eq!(
            super::daemon_stop_line(&plist, d.path()).as_deref(),
            Some("sudo /bin/launchctl bootout 'system/dev.x.stubborn'")
        );
        // Anything else gets no such line.
        assert_eq!(super::daemon_stop_line(&d.path().join("x"), d.path()), None);
        assert_eq!(
            super::daemon_stop_line(&plist, Path::new("/elsewhere")),
            None
        );
    }

    #[test]
    fn one_receipt_file_marked_without_its_pair_blocks_the_review() {
        use crate::catalog::apppolicy::RECEIPTS_DIR;
        let (_dir, _home, mut s) = session(&["a.txt"]);
        let dir = Path::new(RECEIPTS_DIR);
        s.insert_mark(dir.join("dev.x.pkg.plist"), Usage::default());
        let p = s.receipt_pair_problems();
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("dev.x.pkg.bom"), "{p:?}");
        s.insert_mark(dir.join("dev.x.pkg.bom"), Usage::default());
        assert!(s.receipt_pair_problems().is_empty());
    }

    #[test]
    fn killall_dock_is_listed_in_the_review_commands() {
        let (_dir, home, mut s) = session(&["Foo.app/Contents/x"]);
        let app = home.join("Foo.app");
        let fake = FakeRunner::new(&[])
            .answering(&[("defaults export com.apple.dock -", &dock_with(&app))]);
        s.runner = Arc::new(fake);
        assert!(s.toggle_path(app.clone(), Usage::default(), "Foo.app"));
        s.open_review();
        let Some(Dialog::Review(r)) = &s.dialog else {
            panic!("no review")
        };
        let ids: Vec<&str> = r.commands.iter().map(|c| c.id.as_str()).collect();
        assert!(
            ids.iter().any(|i| i.starts_with("after:lsregister:")),
            "{ids:?}"
        );
        let dock = r
            .commands
            .iter()
            .find(|c| c.id == "after:dock")
            .expect("dock");
        assert_eq!(dock.group[0].1.display(), "killall Dock");
    }

    #[test]
    fn killall_dock_once_at_end_and_only_if_changed() {
        // Tile present: import then one killall, after the lsregister.
        let (_dir, home, mut s) = session(&["Foo.app/Contents/x"]);
        let app = home.join("Foo.app");
        let fake = Arc::new(
            FakeRunner::new(&[])
                .answering(&[("defaults export com.apple.dock -", &dock_with(&app))]),
        );
        s.runner = fake.clone();
        assert!(s.toggle_path(app.clone(), Usage::default(), "Foo.app"));
        confirm_review(&mut s);
        poll_until(&mut s, "the commands", |_, _| fake.calls().len() >= 3);
        let shown: Vec<String> = fake.calls().iter().map(|c| c.display()).collect();
        assert!(!app.exists());
        assert_eq!(
            shown.iter().filter(|c| *c == "killall Dock").count(),
            1,
            "{shown:?}"
        );
        assert!(shown.last().unwrap() == "killall Dock", "{shown:?}");
        assert!(
            shown.iter().any(|c| c.starts_with("lsregister -u")),
            "{shown:?}"
        );

        // No tile: lsregister only, no import and no killall.
        let (_dir, home, mut s) = session(&["Bar.app/Contents/x"]);
        let fake = Arc::new(FakeRunner::new(&[]));
        s.runner = fake.clone();
        assert!(s.toggle_path(home.join("Bar.app"), Usage::default(), "Bar.app"));
        confirm_review(&mut s);
        poll_until(&mut s, "the command", |_, _| !fake.calls().is_empty());
        std::thread::sleep(Duration::from_millis(100));
        let shown: Vec<String> = fake.calls().iter().map(|c| c.display()).collect();
        assert_eq!(shown.len(), 1, "{shown:?}");
        assert!(shown[0].starts_with("lsregister -u"));
    }

    #[test]
    fn dock_edit_runs_before_slow_commands_and_the_restart_is_last() {
        use crate::catalog::afterremoval as ar;
        let (_dir, home, mut s) = session(&["a.txt"]);
        let gone = home.join("Gone.app");
        let fake = FakeRunner::new(&[])
            .answering(&[("defaults export com.apple.dock -", &dock_with(&gone))]);
        s.runner = Arc::new(fake);
        let tool = CommandSpec::new("pnpm", &["store", "prune"]);
        s.pending_commands = vec![
            ("pnpm:store".into(), tool),
            (ar::DOCK_ID.into(), ar::killall_dock_spec()),
            (ar::DOCK_RESTART_ID.into(), ar::killall_dock_spec()),
            (ar::lsregister_id(&gone), ar::lsregister_spec(&gone)),
            ("docker:x".into(), CommandSpec::new("docker", &["rm", "x"])),
        ];
        s.prune_after_removal();
        let ids: Vec<&str> = s.pending_commands.iter().map(|(i, _)| i.as_str()).collect();
        assert_eq!(ids.last(), Some(&ar::DOCK_RESTART_ID), "{ids:?}");
        let pos = |p: &str| ids.iter().position(|i| *i == p).unwrap();
        assert!(pos(ar::DOCK_ID) < pos("pnpm:store"), "{ids:?}");
        assert!(
            pos(&ar::lsregister_id(&gone)) < pos("pnpm:store"),
            "{ids:?}"
        );
        assert!(
            pos("pnpm:store") < pos("docker:x"),
            "tool order kept: {ids:?}"
        );
    }

    #[test]
    fn an_after_removal_command_for_a_bundle_that_did_not_move_is_dropped() {
        let (_dir, home, mut s) = session(&["Foo.app/Contents/x"]);
        let app = home.join("Foo.app");
        let fake = Arc::new(
            FakeRunner::new(&[])
                .answering(&[("defaults export com.apple.dock -", &dock_with(&app))]),
        );
        s.runner = fake.clone();
        s.pending_commands = vec![
            (
                crate::catalog::afterremoval::lsregister_id(&app),
                crate::catalog::afterremoval::lsregister_spec(&app),
            ),
            (
                "after:dock".into(),
                crate::catalog::afterremoval::killall_dock_spec(),
            ),
            (
                "after:dock-restart".into(),
                crate::catalog::afterremoval::killall_dock_spec(),
            ),
        ];
        // The bundle is still there: nothing may run.
        s.prune_after_removal();
        assert!(s.pending_commands.is_empty(), "{:?}", s.pending_commands);
    }

    /// The session itself refuses; a front end need not remember to.
    #[test]
    fn nothing_replaces_a_running_job_or_an_open_dialog() {
        let (_dir, home, mut s) = session(&["a/f", "b/f", "c/f"]);
        let held = s
            .holding
            .move_in(&s.policy, &home.join("c"), Usage::new(1, 1))
            .unwrap();
        s.refresh_held();
        assert!(s.toggle_path(home.join("a"), Usage::new(4096, 4096), "a"));
        confirm_review(&mut s);
        let running = s.dialog_id;
        assert!(s.toggle_path(home.join("b"), Usage::new(4096, 4096), "b"));
        // Nothing has been polled: the first move is still the running job.
        s.open_review();
        s.ask_empty_all();
        s.ask_delete_forever(&held.id);
        s.restore(&held.id);
        assert!(!s.retry_forced());
        assert_eq!(s.dialog_id, running);
        assert!(matches!(s.dialog, Some(Dialog::Deleting(_))));
        assert!(!home.join("c").exists(), "nothing was restored");
        poll_until(&mut s, "the first delete", |s, _| s.job.is_none());
        // Only `a` was deleted by this session; `c` was put there directly.
        assert_eq!(s.accounting.pending().disk, 4096);
        assert!(home.join("b").exists());
        // With a dialog open, the same entry points leave it alone.
        s.dialog = None;
        s.open_review();
        let review = s.dialog_id;
        s.open_review();
        s.ask_empty_all();
        s.ask_delete_forever(&held.id);
        s.restore(&held.id);
        assert_eq!(s.dialog_id, review);
        assert!(!home.join("c").exists());
    }

    #[test]
    fn running_the_manual_commands_by_hand_drops_the_item_from_the_list() {
        let (_dir, home, mut s) = session(&["stuck/f"]);
        let stuck = home.join("stuck");
        assert!(s.toggle_path(stuck.clone(), Usage::new(4096, 4096), "stuck"));
        s.job_usage.insert(stuck.clone(), Usage::new(4096, 4096));
        s.job_failed.push(stuck.clone());
        s.open_manual("test".into());
        let Some(Dialog::Manual(m)) = &s.dialog else {
            panic!("no manual dialog")
        };
        // The person runs the `mv` by hand.
        std::fs::rename(&stuck, &m.slots[0].payload).unwrap();
        assert!(s.manual_ran());
        assert!(
            s.marks.is_empty(),
            "{:?}",
            s.marks.keys().collect::<Vec<_>>()
        );
        assert!(s.config_hints.is_empty());
    }

    #[test]
    fn finish_now_books_no_slot_nobody_will_fill() {
        // A move that failed outside home would open "run it yourself".
        let (_dir, home, mut s) = session(&["work/f", "stuck/f"]);
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        confirm_review(&mut s);
        s.job_failed.push(home.join("stuck"));
        let s = finish_within_five_seconds(s);
        assert_eq!(s.holding.list().unwrap().len(), 1, "only what moved");
    }

    /// An item moved through the password step whose original folder is locked.
    fn locked_elevated_item(s: &mut Session, home: &Path) -> (String, PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let target = home.join("lock/f");
        crate::testutil::write(&target, 10);
        let item = s
            .holding
            .move_in(&s.policy, &target, Usage::new(10, 4096))
            .unwrap();
        s.holding.mark_elevated(&item.id).unwrap();
        std::fs::set_permissions(home.join("lock"), std::fs::Permissions::from_mode(0o555))
            .unwrap();
        s.refresh_held();
        let payload = s.holding.dir().join("items").join(&item.id).join("payload");
        (item.id, target, payload)
    }

    fn unlock(home: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(home.join("lock"), std::fs::Permissions::from_mode(0o755));
    }

    #[test]
    fn restoring_a_root_item_asks_first_and_needs_y() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (_dir, home, mut s) = session(&["x"]);
        let runner = Arc::new(FakeRunner::new(&[]));
        s.runner = runner.clone();
        let (id, _, _) = locked_elevated_item(&mut s, &home);
        s.restore(&id);
        assert!(matches!(s.dialog, Some(Dialog::ConfirmRestore(_))));
        assert!(
            !s.confirm(s.dialog_id, Consent::DefaultKey),
            "Enter never confirms"
        );
        assert!(runner.calls().is_empty(), "no prompt yet");
        unlock(&home);
    }

    #[test]
    fn confirming_a_root_restore_runs_one_put_through_the_prompt() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (_dir, home, mut s) = session(&["x"]);
        let runner = Arc::new(FakeRunner::new(&[]));
        s.runner = runner.clone();
        let (id, target, payload) = locked_elevated_item(&mut s, &home);
        s.restore(&id);
        assert!(s.confirm(s.dialog_id, Consent::Explicit));
        poll_until(&mut s, "the prompt", |s, _| s.restore_job.is_none());
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "/usr/bin/osascript");
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        let rec: Vec<&str> = calls[0].args[3..].iter().map(String::as_str).collect();
        assert_eq!(
            rec,
            [
                "put",
                payload.to_str().unwrap(),
                target.to_str().unwrap(),
                &format!("{uid}:{gid}")
            ]
        );
        unlock(&home);
    }

    #[test]
    fn a_root_restore_the_filesystem_did_not_do_is_reported_not_forgotten() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (_dir, home, mut s) = session(&["x"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        let (id, _, _) = locked_elevated_item(&mut s, &home);
        s.restore(&id);
        s.confirm(s.dialog_id, Consent::Explicit);
        poll_until(&mut s, "the prompt", |s, _| s.restore_job.is_none());
        assert_eq!(s.holding.list().unwrap().len(), 1, "still held");
        assert!(
            s.notice
                .as_deref()
                .is_some_and(|n| n.contains("not restored"))
        );
        unlock(&home);
    }

    /// Every `run` is the user closing the password dialog.
    struct Cancelling;

    impl crate::catalog::CommandRunner for Cancelling {
        fn run(
            &self,
            _: &CommandSpec,
            _: &crate::catalog::RunControl,
        ) -> crate::catalog::CommandResult {
            crate::catalog::CommandResult {
                ok: false,
                cancelled: false,
                output_tail: "execution error: User canceled. (-128)".into(),
            }
        }
        fn query(&self, _: &CommandSpec) -> Option<String> {
            None
        }
        fn available(&self, _: &str) -> bool {
            true
        }
    }

    #[test]
    fn a_cancelled_root_restore_shows_the_manual_commands_and_forgets_after_you_ran_them() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (_dir, home, mut s) = session(&["x"]);
        s.runner = Arc::new(Cancelling);
        let (id, target, payload) = locked_elevated_item(&mut s, &home);
        s.restore(&id);
        s.confirm(s.dialog_id, Consent::Explicit);
        poll_until(&mut s, "the prompt", |s, _| s.restore_job.is_none());
        let Some(Dialog::Manual(m)) = &s.dialog else {
            panic!("expected the manual dialog, got {:?}", s.dialog);
        };
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        assert_eq!(m.lines.len(), 1);
        let (q_from, q_to) = (
            super::shell_quote(payload.to_str().unwrap()),
            super::shell_quote(target.to_str().unwrap()),
        );
        assert_eq!(
            m.lines[0],
            format!(
                "[ ! -e {q_to} ] && [ ! -L {q_to} ] && sudo /bin/mv -- {q_from} {q_to} && sudo /usr/sbin/chown -R {uid}:{gid} {q_to}"
            )
        );
        // "I ran the commands": the payload is back, so the entry goes.
        std::fs::rename(&payload, &target).ok();
        unlock(&home);
        std::fs::rename(&payload, &target).ok();
        assert!(s.manual_ran());
        assert!(s.holding.list().unwrap().is_empty());
    }

    #[test]
    fn items_the_user_moved_by_hand_become_elevated_so_a_restore_asks_the_password() {
        let (_dir, home, mut s) = session(&["stuck/f"]);
        let slot = s
            .holding
            .reserve(&s.policy, &home.join("stuck"), Usage::new(9, 9))
            .unwrap();
        std::fs::rename(home.join("stuck"), &slot.payload).unwrap(); // "sudo mv" done
        let id = slot.item.id.clone();
        s.open_dialog(Dialog::Manual(Manual {
            reason: String::new(),
            lines: Vec::new(),
            copied: false,
            slots: vec![slot],
            restore: None,
        }));
        assert!(s.manual_ran());
        let item = s
            .holding
            .list()
            .unwrap()
            .into_iter()
            .find(|i| i.id == id)
            .unwrap();
        assert!(item.elevated);
    }

    #[test]
    fn a_restore_conflict_is_refused_before_any_prompt() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let (_dir, home, mut s) = session(&["x"]);
        let runner = Arc::new(FakeRunner::new(&[]));
        s.runner = runner.clone();
        let (id, target, _) = locked_elevated_item(&mut s, &home);
        unlock(&home);
        crate::testutil::write(&target, 5);
        std::fs::set_permissions(
            home.join("lock"),
            std::os::unix::fs::PermissionsExt::from_mode(0o555),
        )
        .unwrap();
        s.restore(&id);
        assert!(s.dialog.is_none());
        assert!(runner.calls().is_empty());
        assert!(s.notice.is_some());
        unlock(&home);
    }

    #[test]
    fn finish_now_gives_back_the_slots_of_an_open_manual_dialog() {
        let (_dir, home, mut s) = session(&["stuck/f"]);
        let slot = s
            .holding
            .reserve(&s.policy, &home.join("stuck"), Usage::new(9, 9))
            .unwrap();
        s.open_dialog(Dialog::Manual(Manual {
            reason: String::new(),
            lines: Vec::new(),
            copied: false,
            slots: vec![slot],
            restore: None,
        }));
        let s = finish_within_five_seconds(s);
        assert!(s.holding.list().unwrap().is_empty());
    }
}
