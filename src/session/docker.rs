//! Docker: reading it, what may be marked, the commands that remove what is
//! marked, and looking inside images and volumes.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::docker::analysis::{
    ItemKind, Refusal, TRIM_ITEM, blockers, frees_of_set, removal_order,
};
use crate::docker::browse::BrowseState;
use crate::docker::cli::{DockerCli, vm_disk_allocated};
use crate::docker::model::ItemId;
use crate::docker::state::DockerLoad;
use crate::docker::view::{DKind, DLine, DSection};
use crate::docker::vmtools::BrowseSource;

/// Is this key in the shared selection one of Docker's?
pub fn is_docker_id(id: &str) -> bool {
    ["image:", "container:", "volume:", "cache:", "vm:"]
        .iter()
        .any(|p| id.starts_with(p))
}

/// More than this many removals of one kind (containers, images, build-cache
/// records) are shown as a single review row: the review cannot scroll its
/// commands, and fifty rows would make it impossible to confirm. Volumes are
/// never folded together: each can hold data, so each is named.
const COLLAPSE_ABOVE: usize = 4;

/// Fold long runs of the same kind of removal into one row that still runs
/// every command (`ReviewCommand::group`).
fn collapse_bulk(items: Vec<(ItemKind, ReviewCommand, String)>) -> Vec<ReviewCommand> {
    let mut out: Vec<ReviewCommand> = Vec::new();
    let mut i = 0;
    while i < items.len() {
        let kind = items[i].0;
        let run: Vec<&(ItemKind, ReviewCommand, String)> = items[i..]
            .iter()
            .take_while(|(k, _, _)| *k == kind)
            .collect();
        i += run.len();
        let n = run.len();
        let foldable = matches!(
            kind,
            ItemKind::Container | ItemKind::Image | ItemKind::CacheRecord
        );
        if !foldable || n <= COLLAPSE_ABOVE {
            out.extend(run.iter().map(|(_, c, _)| c.clone()));
            continue;
        }
        let mut head = run[0].1.clone();
        head.up_to = run.iter().map(|(_, c, _)| c.up_to).sum();
        head.group = run[1..]
            .iter()
            .map(|(_, c, _)| (c.id.clone(), c.spec.clone()))
            .collect();
        let names = {
            let first: Vec<&str> = run.iter().take(3).map(|(_, _, n)| n.as_str()).collect();
            format!("{}{}", first.join(", "), if n > 3 { ", ..." } else { "" })
        };
        head.line = match kind {
            ItemKind::Container => format!("docker container rm: {n} containers ({names})"),
            ItemKind::Image => format!("docker image rm: {n} images ({names})"),
            _ => format!("docker builder prune: {n} build-cache records"),
        };
        out.push(head);
    }
    out
}

/// A Docker command as the review shows it: without the context flag
/// (noise) and with long image ids shortened. Only for display: what runs is
/// the spec itself.
pub fn display_line(spec: &crate::catalog::CommandSpec) -> String {
    spec.display()
        .split(' ')
        .filter(|w| !w.starts_with("--context="))
        .map(|w| match w.strip_prefix("sha256:") {
            Some(hex) if hex.len() > 12 => format!("sha256:{}\u{2026}", &hex[..12]),
            _ => w.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Session {
    /// Start (or queue) a read of Docker on a thread.
    pub fn reload_docker(&mut self) {
        if self.dock.job.pending {
            self.dock.stale = true;
            return;
        }
        self.dock.stale = false;
        let runner = Arc::clone(&self.runner);
        let home = self.policy.home().to_path_buf();
        let work = Arc::clone(&self.dock.work);
        work.begin("connecting to Docker", 0);
        self.dock.job.spawn(move || {
            let cli = DockerCli::connect(runner, &home)?;
            let loaded = cli.load(&work)?;
            let vm_tools = crate::docker::vmtools::is_present(&cli);
            Ok(DockerLoad {
                cli,
                loaded,
                vm_tools,
            })
        });
    }

    /// Take in a finished read; ask again if one was queued meanwhile.
    /// `true`: what Docker holds changed, so a view builds its list again.
    pub fn poll_docker(&mut self) -> bool {
        let mut changed = false;
        if self.dock.job.poll() {
            match self.dock.job.value.take() {
                Some(Ok(load)) => {
                    self.dock.accept(load);
                    self.docker_check_removals();
                    // Things that no longer exist cannot stay marked.
                    let analysis = &self.dock.analysis;
                    self.tool_marks.retain(|id| {
                        !is_docker_id(id)
                            || analysis.items.contains_key(id)
                            || id == crate::docker::analysis::TRIM_ITEM
                    });
                    self.docker_trim_housekeeping();
                    self.marks_changed();
                    changed = true;
                }
                Some(Err(e)) => {
                    let docker = &mut self.dock;
                    docker.error = Some(e);
                    docker.read_once = true;
                    docker.load = None;
                    docker.analysis = Default::default();
                    changed = true;
                }
                None => {}
            }
        }
        if self.dock.stale && !self.dock.job.pending {
            self.reload_docker();
        }
        changed
    }

    /// After a cleanup: if Docker still lists something it was asked to
    /// remove, say so instead of letting "ok" stand (a prune filter that
    /// matched nothing, a record an image still holds...).
    pub(crate) fn docker_check_removals(&mut self) {
        self.dock.warning = None;
        let expected = std::mem::take(&mut self.docker_check_gone);
        let a = &self.dock.analysis;
        let still: Vec<String> = expected
            .into_iter()
            .filter_map(|id| a.items.get(&id).map(|f| f.name.clone()))
            .collect();
        if !still.is_empty() {
            let names: Vec<String> = still
                .iter()
                .take(3)
                .map(|n| crate::docker::model::tidy_command(n))
                .collect();
            self.dock.warning = Some(format!(
                "Docker still lists {} item(s) it was asked to remove: {}{}",
                still.len(),
                names.join(", "),
                if still.len() > 3 { ", ..." } else { "" }
            ));
        }
    }

    /// The Docker items in the shared selection.
    pub fn docker_marked(&self) -> BTreeSet<ItemId> {
        self.tool_marks
            .iter()
            .filter(|id| is_docker_id(id))
            .cloned()
            .collect()
    }

    /// What everything marked on the Docker page frees inside Docker.
    pub fn docker_frees(&self) -> Option<u64> {
        let (data, layers) = (self.dock.data()?, self.dock.layers()?);
        Some(frees_of_set(
            &self.dock.analysis,
            data,
            layers,
            &self.docker_marked(),
        ))
    }

    /// `m`: mark the stopped containers the selected image or volume needs
    /// removed first, or unmark them when they are all marked already.
    pub fn docker_mark_needed_by(&mut self, key: &str) {
        let wanted = self.dock.facts(key).is_some_and(|f| {
            f.needs
                .iter()
                .any(|id| self.docker_removable(id) && !self.tool_marks.contains(id))
        });
        self.docker_set_needed(key, wanted);
    }

    fn docker_removable(&self, id: &str) -> bool {
        self.dock.facts(id).is_some_and(|f| f.removable.is_ok())
    }

    /// Mark (or unmark) the containers that must go before `key` can be
    /// removed. Says the wanted outcome, so asking twice changes nothing.
    pub fn docker_set_needed(&mut self, key: &str, marked: bool) {
        let needs: Vec<String> = self
            .dock
            .facts(key)
            .map(|f| f.needs.clone())
            .unwrap_or_default();
        let changed = needs
            .into_iter()
            .filter(|id| match marked {
                true => self.docker_removable(id) && self.tool_marks.insert(id.clone()),
                false => self.tool_marks.remove(id),
            })
            .count();
        if changed == 0 {
            self.notice = Some("Nothing more to mark here".to_string());
            return;
        }
        self.marks_changed();
        self.notice = Some(if marked {
            format!("Marked {changed} container(s) that must go with it")
        } else {
            format!("Unmarked {changed} container(s)")
        });
    }

    pub(crate) fn has_docker_removals(&self) -> bool {
        self.docker_marked().iter().any(|id| id != TRIM_ITEM)
    }

    /// A removal was marked: the VM-disk trim comes along, unless the user
    /// took it off.
    pub(crate) fn docker_marks_added(&mut self) {
        if !self.dock.trim_declined && !self.tool_marks.contains(TRIM_ITEM) {
            self.tool_marks.insert(TRIM_ITEM.to_string());
            self.dock.trim_auto = true;
        }
    }

    /// With no removal left, a trim that only came along goes too, and the
    /// user's earlier "no" is forgotten.
    pub(crate) fn docker_trim_housekeeping(&mut self) {
        if !self.has_docker_removals() {
            if self.dock.trim_auto {
                self.tool_marks.remove(TRIM_ITEM);
            }
            self.dock.trim_auto = false;
            self.dock.trim_declined = false;
        }
    }

    /// The VM-disk trim row, marked or unmarked by the user.
    pub(crate) fn toggle_docker_trim(&mut self) {
        if self.tool_marks.remove(TRIM_ITEM) {
            self.dock.trim_declined = self.has_docker_removals();
            self.dock.trim_auto = false;
        } else {
            self.tool_marks.insert(TRIM_ITEM.to_string());
            self.dock.trim_auto = false;
            self.dock.trim_declined = false;
        }
        self.marks_changed();
    }

    /// The mark key on a line of the Docker list. `shown` are the keys listed
    /// under it: a section band marks those that are safe to take in bulk.
    pub fn toggle_docker_line(&mut self, line: &DLine, shown: &[String]) {
        match line.kind {
            DKind::Section(section) => self.mark_docker_bulk(section, shown),
            DKind::Layer(_) => {
                self.notice = Some("A layer goes with its image: mark the image".to_string());
            }
            _ => self.toggle_docker_item(&line.key),
        }
    }

    pub fn toggle_docker_item(&mut self, key: &str) {
        if key == TRIM_ITEM {
            self.toggle_docker_trim();
            return;
        }
        if self.tool_marks.remove(key) {
            self.docker_trim_housekeeping();
            self.marks_changed();
            return;
        }
        let Some(facts) = self.dock.facts(key) else {
            return;
        };
        match &facts.removable {
            Ok(()) => {}
            Err(Refusal::Running(names)) => {
                self.notice = Some(format!(
                    "In use by running container(s): {}. Stop them in Docker first",
                    names.join(", ")
                ));
                return;
            }
            Err(Refusal::CacheInUse) => {
                self.notice = Some("A build is using this cache record right now".to_string());
                return;
            }
        }
        self.tool_marks.insert(key.to_string());
        self.docker_marks_added();
        self.marks_changed();
    }

    /// The commands that remove what is marked on the Docker page, in the
    /// order they must run, then (when the trim is marked) the build of our
    /// helper image if it is missing and the trim itself.
    pub(crate) fn docker_review_commands(&self) -> Vec<ReviewCommand> {
        let Some(load) = &self.dock.load else {
            return Vec::new();
        };
        let marked = self.docker_marked();
        if marked.is_empty() {
            return Vec::new();
        }
        let (a, data) = (&self.dock.analysis, &load.loaded.data);
        let command = |id: String, spec: crate::catalog::CommandSpec, up_to: u64| ReviewCommand {
            id,
            tool: "Docker".to_string(),
            line: display_line(&spec),
            spec,
            up_to,
            path: PathBuf::new(),
            can_force: false,
            force: false,
            group: Vec::new(),
            warn: None,
        };
        let mut out: Vec<(ItemKind, ReviewCommand, String)> = Vec::new();
        let mut trim = false;
        for id in removal_order(a, &marked) {
            if id == TRIM_ITEM {
                trim = true;
                continue;
            }
            let (Some(spec), Some(facts)) = (
                crate::docker::remove::removal_spec(&load.cli, data, &id),
                a.items.get(&id),
            ) else {
                continue;
            };
            let mut c = command(id.clone(), spec, facts.frees_alone);
            // Say which one it is: a name or a step, not only an id.
            let short: String = id
                .rsplit(':')
                .next()
                .unwrap_or("")
                .chars()
                .take(12)
                .collect();
            match facts.kind {
                ItemKind::Container => {
                    c.line = format!("docker container rm {} ({short})", facts.name);
                }
                ItemKind::CacheRecord => {
                    c.line = format!(
                        "docker builder prune: {} ({short})",
                        crate::docker::model::tidy_command(&facts.name)
                    );
                }
                _ => {}
            }
            out.push((facts.kind, c, facts.name.clone()));
        }
        let mut out = collapse_bulk(out);
        if trim {
            if !load.vm_tools {
                out.push(command(
                    "vm:build".to_string(),
                    crate::docker::vmtools::build_spec(&load.cli),
                    0,
                ));
            }
            out.push(command(
                TRIM_ITEM.to_string(),
                crate::docker::vmtools::trim_spec(&load.cli),
                data.vm_allocated.unwrap_or(0).saturating_sub(data.in_use()),
            ));
        }
        out
    }

    /// What stops the marked Docker items from running: a removal Docker
    /// would refuse because stopped containers hold the item.
    pub(crate) fn docker_problems(&self) -> Vec<String> {
        let a = &self.dock.analysis;
        blockers(a, &self.docker_marked())
            .into_iter()
            .map(|(item, missing)| {
                let name = |id: &String| {
                    a.items
                        .get(id)
                        .map_or_else(|| id.clone(), |f| f.name.clone())
                };
                format!(
                    "{} is held by container(s) {} that are not marked{}",
                    name(&item),
                    missing.iter().map(name).collect::<Vec<_>>().join(", "),
                    self.blocker_hint
                )
            })
            .collect()
    }

    /// Remember what the VM disk file takes, just before Docker commands run.
    pub(crate) fn docker_note_vm_before(&mut self, ids: &[String]) {
        self.docker_vm_before = if ids.iter().any(|id| is_docker_id(id)) {
            vm_disk_allocated(self.policy.home())
        } else {
            None
        };
    }

    /// Remember which Docker items the review is about to remove, so the
    /// next read can say if Docker still lists any of them.
    pub(crate) fn docker_note_expected_gone(&mut self, commands: &[ReviewCommand]) {
        self.docker_expect_gone = commands
            .iter()
            .flat_map(|c| std::iter::once(&c.id).chain(c.group.iter().map(|(id, _)| id)))
            .filter(|id| is_docker_id(id) && !id.starts_with("vm:"))
            .cloned()
            .collect();
    }

    /// After Docker commands ran: the VM disk file before and after, and a
    /// fresh read of Docker.
    pub(crate) fn docker_after_commands(&mut self, ran: bool) -> Option<(u64, u64)> {
        if !ran {
            return None;
        }
        self.docker_check_gone = std::mem::take(&mut self.docker_expect_gone);
        self.reload_docker();
        let before = self.docker_vm_before.take()?;
        Some((before, vm_disk_allocated(self.policy.home()).unwrap_or(0)))
    }

    /// Mark (or unmark) everything in a section that is safe to take in
    /// bulk: dangling images and unused build cache. Volumes never are.
    pub fn mark_docker_bulk(&mut self, section: DSection, shown: &[String]) {
        match section {
            DSection::Volumes => {
                self.notice = Some("Volumes hold data: mark them one at a time".to_string());
                return;
            }
            DSection::VmDisk => {
                self.notice =
                    Some("Mark the Shrink VM disk row itself (space on the row)".to_string());
                return;
            }
            _ => {}
        }
        // Only what is safe to take in bulk, whatever the view passed.
        let ids: Vec<String> = shown
            .iter()
            .filter(|key| {
                self.dock.facts(key).is_some_and(|f| {
                    f.bulk_ok && matches!(f.kind, ItemKind::Image | ItemKind::CacheRecord)
                })
            })
            .cloned()
            .collect();
        if ids.is_empty() {
            self.notice = Some("Nothing here is safe to mark in bulk".to_string());
            return;
        }
        if ids.iter().all(|id| self.tool_marks.contains(id)) {
            for id in &ids {
                self.tool_marks.remove(id);
            }
            self.docker_trim_housekeeping();
        } else {
            self.tool_marks.extend(ids);
            self.docker_marks_added();
        }
        self.marks_changed();
    }

    /// `b` (or Enter on an image or volume with nothing to unfold): look
    /// inside it, read-only. Containers cannot be listed without starting
    /// them, so they are refused.
    pub fn open_browse(&mut self, key: &str, kind: DKind) -> bool {
        let name = self
            .dock
            .facts(key)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        let (source, label) = match kind {
            DKind::Image => (
                BrowseSource::Image(key.strip_prefix("image:").unwrap_or(key).into()),
                format!("image {name}"),
            ),
            DKind::Volume => (BrowseSource::Volume(name.clone()), format!("volume {name}")),
            DKind::Container => {
                self.notice = Some(
                    "A container cannot be listed without starting it: look inside its image or its volumes"
                        .to_string(),
                );
                return false;
            }
            _ => {
                self.notice = Some("Only images and volumes can be looked into".to_string());
                return false;
            }
        };
        let Some(load) = &self.dock.load else {
            return false;
        };
        let (cli, ready) = (load.cli.clone(), load.vm_tools);
        let mut state = BrowseState::new(source, label);
        state.start(&cli, "/", ready);
        self.dock.browse = Some(state);
        true
    }

    pub fn list_dir(&mut self, dir: &str) {
        let Some(load) = &self.dock.load else {
            return;
        };
        let (cli, ready) = (load.cli.clone(), load.vm_tools);
        if let Some(b) = &mut self.dock.browse {
            let ready = ready || b.listed_once;
            b.start(&cli, dir, ready);
        }
    }

    pub fn browse_reload(&mut self) {
        let dir = self.dock.browse.as_ref().map(|b| b.dir.clone());
        if let Some(dir) = dir {
            self.list_dir(&dir);
        }
    }

    pub fn poll_browse(&mut self, filter: &crate::filter::Query) {
        if let Some(b) = &mut self.dock.browse {
            b.poll(filter);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::catalog::command::FakeRunner;
    use crate::testutil::session;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../../tests/fixtures/docker/", $name))
        };
    }

    #[test]
    fn removing_marks_adds_the_trim_and_unmarking_it_is_remembered() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", fixture!("context_inspect.json")),
            ("/_ping", "OK"),
            ("/system/df", fixture!("system_df.json")),
            ("/containers/json?all=1", fixture!("containers.json")),
            (
                "/containers/c0ffee1/json",
                fixture!("container_inspect.json"),
            ),
            ("/images/sha256:aaa1/history", fixture!("history.json")),
            ("/images/sha256:aaa1/json", fixture!("inspect_image.json")),
        ]));
        s.reload_docker();
        for _ in 0..24_000 {
            if s.poll_docker() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let removable: Vec<String> = s
            .dock
            .analysis
            .items
            .iter()
            .filter(|(id, f)| f.removable.is_ok() && !id.starts_with("vm:"))
            .map(|(id, _)| id.clone())
            .take(2)
            .collect();
        let [first, second] = &removable[..] else {
            panic!("the fixtures hold two removable items: {removable:?}");
        };
        s.toggle_docker_item(first);
        assert!(s.tool_marks.contains(TRIM_ITEM), "the trim comes along");
        s.toggle_docker_item(TRIM_ITEM);
        s.toggle_docker_item(second);
        assert!(!s.tool_marks.contains(TRIM_ITEM), "the no is remembered");
        // With no removal left, the no is forgotten.
        s.toggle_docker_item(first);
        s.toggle_docker_item(second);
        s.toggle_docker_item(first);
        assert!(s.tool_marks.contains(TRIM_ITEM));
        s.toggle_docker_item(first);
        assert!(s.tool_marks.is_empty(), "{:?}", s.tool_marks);
    }

    #[test]
    fn a_blocked_review_cannot_take_the_delete_for_good_way_round() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        let fake = Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", fixture!("context_inspect.json")),
            ("/_ping", "OK"),
            ("/system/df", fixture!("system_df.json")),
            ("/containers/json?all=1", fixture!("containers.json")),
        ]));
        s.runner = fake.clone();
        s.reload_docker();
        for _ in 0..24_000 {
            if s.poll_docker() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        s.toggle_docker_item("image:sha256:bbb2");
        s.open_review();
        let id = s.dialog_id;
        s.report_commands_shown(id);
        s.to_irreversible(id);
        assert!(
            matches!(s.dialog, Some(Dialog::Review(_))),
            "{:?}",
            s.dialog
        );
        assert!(s.notice.as_deref().unwrap().contains("old"));
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn setting_needed_twice_changes_nothing_more() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.runner = Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", fixture!("context_inspect.json")),
            ("/_ping", "OK"),
            ("/system/df", fixture!("system_df.json")),
            ("/containers/json?all=1", fixture!("containers.json")),
        ]));
        s.reload_docker();
        for _ in 0..24_000 {
            if s.poll_docker() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let image = "image:sha256:bbb2";
        s.docker_set_needed(image, true);
        let marked = s.tool_marks.clone();
        assert!(marked.contains("container:c0ffee2"), "{marked:?}");
        s.docker_set_needed(image, true);
        assert_eq!(
            s.tool_marks, marked,
            "a second yes adds and removes nothing"
        );
        s.docker_set_needed(image, false);
        assert!(!s.tool_marks.contains("container:c0ffee2"));
        let after = s.tool_marks.clone();
        s.docker_set_needed(image, false);
        assert_eq!(s.tool_marks, after);
        // A line that needs nothing, or does not exist.
        s.docker_set_needed("image:gone", true);
        assert_eq!(s.tool_marks, after);
    }

    #[test]
    fn a_bulk_mark_takes_only_what_is_safe_whatever_the_view_passes() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        s.mark_docker_bulk(DSection::Volumes, &["volume:data".to_string()]);
        assert!(s.tool_marks.is_empty(), "volumes are never taken in bulk");
        s.mark_docker_bulk(DSection::Images, &["image:unknown".to_string()]);
        assert!(s.tool_marks.is_empty(), "unknown ids are not marked");
    }
}
