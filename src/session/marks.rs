//! The one selection (`marks`, `tool_marks`): the rules for putting things
//! in it, and what it would free as a set.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::scan::{Node, Row, Space, file_space, locate};
use crate::targets::{Line, LineKey, Page, SectionKind, TRow};
use crate::usage::Usage;

impl Session {
    /// Total of everything marked, logical and on disk.
    pub fn marked(&self) -> Usage {
        self.marks.values().copied().sum()
    }

    /// Toggle one path in the shared selection, with the reasons it may be
    /// refused. Returns true if the selection changed.
    pub fn toggle_path(&mut self, path: PathBuf, usage: Usage, name: &str) -> bool {
        if self.marks.remove(&path).is_some() {
            self.marks_changed();
            return true;
        }
        if !self.policy.can_mark(&path) {
            self.notice = Some(format!("{name} is protected and cannot be deleted"));
            return false;
        }
        if path.ancestors().any(|a| self.marks.contains_key(a)) {
            self.notice = Some(format!("{name} is already covered by a marked folder"));
            return false;
        }
        if self.would_empty_a_group(&path) {
            self.notice = Some(format!(
                "{name} holds the last copy of a duplicate: one copy stays"
            ));
            return false;
        }
        self.insert_mark(path, usage);
        self.marks_changed();
        true
    }

    /// Put a path in the selection (a marked folder swallows marks inside it).
    pub(crate) fn insert_mark(&mut self, path: PathBuf, usage: Usage) {
        // What is inside `path` sorts right after it.
        let inside: Vec<PathBuf> = self
            .marks
            .range(path.clone()..)
            .take_while(|(m, _)| m.starts_with(&path))
            .map(|(m, _)| m.clone())
            .collect();
        for m in inside {
            self.marks.remove(&m);
        }
        self.marks.insert(path, usage);
    }

    /// A listing was read again: marked entries in it take its sizes.
    pub fn update_marked_sizes(&mut self, rows: &[Row]) {
        for r in rows {
            if let Some(usage) = self.marks.get_mut(&r.path) {
                *usage = Usage::new(r.size, r.disk);
            }
        }
    }

    /// Is this path in the selection, covered by it, or not?
    pub fn mark_state(&self, path: &Path) -> MarkState {
        if self.marks.contains_key(path) {
            return MarkState::Marked;
        }
        // By the path's own ancestors: lists can hold thousands of marks.
        match path.ancestors().find(|a| self.marks.contains_key(*a)) {
            Some(parent) => MarkState::Covered(parent.to_path_buf()),
            None => MarkState::Unmarked,
        }
    }

    /// The same for a Caches & Projects row (command rows are marked by id).
    pub fn row_mark(&self, t: &TRow) -> MarkState {
        match &t.kind {
            crate::targets::RowKind::Folder => self.mark_state(&t.row.path),
            crate::targets::RowKind::Command { id, .. } => {
                if self.tool_marks.contains(id) {
                    MarkState::Marked
                } else {
                    match self.mark_state(&t.row.path) {
                        MarkState::Covered(p) => MarkState::Covered(p),
                        _ => MarkState::Unmarked,
                    }
                }
            }
        }
    }

    /// Is every folder a header mark would take from `g` marked? (The graph
    /// shows such a group as marked.)
    pub fn group_marked(&self, g: &crate::targets::Group) -> bool {
        let mut folders = g
            .rows
            .iter()
            .filter(|t| !t.is_command() && !t.kept)
            .peekable();
        folders.peek().is_some() && folders.all(|t| self.row_mark(t) != MarkState::Unmarked)
    }

    /// A Node version that is marked removes its global packages too, and a
    /// marked Rust toolchain its targets, so the marks of those are dropped:
    /// nothing runs twice.
    pub(crate) fn drop_globals_of_marked_versions(&mut self) {
        let versions: Vec<String> = self
            .tool_marks
            .iter()
            .filter_map(|id| {
                id.strip_prefix("node:")
                    .map(|r| format!("node-global:{r}:"))
                    .or_else(|| {
                        id.strip_prefix("rustup:")
                            .map(|t| format!("rustup-target:{t}:"))
                    })
            })
            .collect();
        self.tool_marks
            .retain(|id| !versions.iter().any(|p| id.starts_with(p.as_str())));
    }

    /// The marked Node version (or Rust toolchain) a global package (or a
    /// target) would be removed with.
    pub(crate) fn version_covering(&self, id: &str) -> Option<String> {
        let key = if let Some(rest) = id.strip_prefix("node-global:") {
            let mut parts = rest.splitn(3, ':');
            let (manager, version) = (parts.next()?, parts.next()?);
            format!("node:{manager}:{version}")
        } else {
            let rest = id.strip_prefix("rustup-target:")?;
            format!("rustup:{}", rest.split(':').next()?)
        };
        self.tool_marks.contains(&key).then_some(key)
    }

    /// On the Runtimes page a group or section header marks every command row
    /// beneath it that can be marked (an iOS version selects all its
    /// simulators); again unmarks them. Left out: rows that refuse (a running
    /// simulator), rows under a marked folder, and packages of a marked Node
    /// version (they go with it). Caches & Projects never marks commands in
    /// bulk: there each command is a cleanup the user picks on purpose.
    pub(crate) fn mark_bulk_commands(
        &mut self,
        page: Page,
        keep: impl Fn(usize, &crate::targets::Group) -> bool,
    ) {
        if !matches!(
            page,
            crate::targets::Page::Runtimes | crate::targets::Page::Uninstall
        ) {
            return;
        }
        let (mut ids, mut refused) = (Vec::new(), 0);
        for (_, g) in self
            .targets
            .groups
            .iter()
            .enumerate()
            .filter(|(i, g)| keep(*i, g))
        {
            for r in &g.rows {
                let crate::targets::RowKind::Command { id, notes, .. } = &r.kind else {
                    continue;
                };
                if notes.refuse.is_some() || r.locked.is_some() {
                    refused += 1;
                } else if r.kept {
                    // Picked by hand only.
                    continue;
                } else if !matches!(self.mark_state(&r.row.path), MarkState::Covered(_))
                    && self.version_covering(id).is_none()
                {
                    ids.push(id.clone());
                }
            }
        }
        if ids.is_empty() {
            if refused > 0 {
                self.notice = Some(format!("{refused} item(s) here cannot be marked right now"));
            }
            return;
        }
        if ids.iter().all(|id| self.tool_marks.contains(id)) {
            for id in &ids {
                self.tool_marks.remove(id);
            }
        } else {
            self.tool_marks.extend(ids);
        }
        self.drop_globals_of_marked_versions();
        self.marks_changed();
    }

    /// A locked row, or a folder other installed apps still use, cannot be
    /// marked; say why. Unmarking is always allowed.
    pub(crate) fn row_blocked(&mut self, t: &TRow, name: &str) -> bool {
        if self.marks.contains_key(&t.row.path) {
            return false;
        }
        if let Some(why) = &t.locked {
            self.notice = Some(why.clone());
            return true;
        }
        if !t.shared_with.is_empty()
            && !t
                .shared_with
                .iter()
                .all(|b| self.mark_state(b) != MarkState::Unmarked)
        {
            self.notice = Some(format!(
                "{name} is used by other installed apps of the same vendor: mark all of them first"
            ));
            return true;
        }
        false
    }

    /// When the review opens: unmark what became unsafe since it was marked
    /// (an app that started running, a shared folder whose other apps are no
    /// longer marked). Returns how many marks were dropped.
    pub(crate) fn recheck_app_marks(&mut self) -> usize {
        let apps = self
            .targets
            .groups
            .iter()
            .any(|g| g.section == SectionKind::Apps);
        if !apps || self.marks.is_empty() {
            return 0;
        }
        let running = crate::catalog::apps::running_executables(self.runner.as_ref());
        let mut drop: Vec<(PathBuf, String)> = Vec::new();
        for g in self
            .targets
            .groups
            .iter()
            .filter(|g| g.section == SectionKind::Apps)
        {
            let is_running = running
                .iter()
                .any(|r| g.bundles.iter().any(|b| r.starts_with(b)));
            for r in &g.rows {
                if !self.marks.contains_key(&r.row.path) {
                    continue;
                }
                if is_running {
                    drop.push((r.row.path.clone(), format!("{} is running", g.title)));
                } else if !r.shared_with.is_empty()
                    && !r
                        .shared_with
                        .iter()
                        .all(|b| self.mark_state(b) != MarkState::Unmarked)
                {
                    drop.push((
                        r.row.path.clone(),
                        "a shared folder is used by an app that is not marked".to_string(),
                    ));
                }
            }
        }
        for (p, _) in &drop {
            self.marks.remove(p);
        }
        if let Some((_, why)) = drop.first() {
            self.notice = Some(format!("Unmarked {} item(s): {why}", drop.len()));
            self.marks_changed();
        }
        drop.len()
    }

    /// Mark or unmark what `key` names on `page`: a row, or every row under
    /// a header. A key that no longer names anything does nothing.
    pub fn toggle_target(&mut self, key: &LineKey, page: Page) {
        match self.targets.resolve(key) {
            Some(Line::Row { group, row }) => {
                let t = self.targets.row(group, row).clone();
                let name = t.row.name.to_string_lossy().into_owned();
                match &t.kind {
                    crate::targets::RowKind::Folder => {
                        if self.row_blocked(&t, &name) {
                            return;
                        }
                        self.toggle_path(
                            t.row.path.clone(),
                            Usage::new(t.row.size, t.row.disk),
                            &name,
                        );
                    }
                    crate::targets::RowKind::Command { id, notes, .. } => {
                        if !self.tool_marks.contains(id)
                            && let Some(why) = notes.refuse.as_ref().or(t.locked.as_ref())
                        {
                            self.notice = Some(why.clone());
                            return;
                        }
                        if !self.tool_marks.remove(id) {
                            if let MarkState::Covered(_) = self.mark_state(&t.row.path) {
                                self.notice =
                                    Some(format!("{name} is already covered by a marked folder"));
                                return;
                            }
                            if self.version_covering(id).is_some() {
                                let with = if id.starts_with("rustup-target:") {
                                    "toolchain"
                                } else {
                                    "Node version"
                                };
                                self.notice = Some(format!("{name} is removed with its {with}"));
                                return;
                            }
                            self.tool_marks.insert(id.clone());
                            self.drop_globals_of_marked_versions();
                        }
                        self.marks_changed();
                    }
                }
            }
            Some(Line::Group(g)) => {
                let items = self.folder_rows_of(|gi, _| gi == g);
                self.mark_many(items);
                self.mark_bulk_commands(page, |gi, _| gi == g);
                self.note_left_out(|gi, _| gi == g);
            }
            Some(Line::Section(kind)) => {
                let items = self.folder_rows_of(|_, grp| grp.section == kind);
                self.mark_many(items);
                self.mark_bulk_commands(page, |_, grp| grp.section == kind);
                self.note_left_out(|_, grp| grp.section == kind);
            }
            None => {}
        }
    }

    /// After a header mark on the Uninstall or Leftovers page: say what the
    /// mark left out and why (a running or Apple app, folders outside home or
    /// shared with other apps), so a header never seems to do nothing.
    pub(crate) fn note_left_out(&mut self, keep: impl Fn(usize, &crate::targets::Group) -> bool) {
        let (mut locked, mut apps, mut left) = (Vec::new(), 0usize, 0usize);
        for (_, g) in self.targets.groups.iter().enumerate().filter(|(i, g)| {
            matches!(g.section, SectionKind::Apps | SectionKind::Leftovers) && keep(*i, g)
        }) {
            apps += 1;
            if let Some(why) = g.rows.iter().find_map(|r| r.locked.clone()) {
                locked.push(why);
            } else {
                left += g.rows.iter().filter(|r| r.kept && !r.is_command()).count();
            }
        }
        let mut parts: Vec<String> = Vec::new();
        match locked.len() {
            0 => {}
            1 if apps == 1 => parts.push(locked[0].clone()),
            n => parts.push(format!(
                "{n} app(s) are running or Apple's own and cannot be marked"
            )),
        }
        if left > 0 {
            parts.push(format!(
                "{left} folder(s) outside your home or shared with other apps were left out: mark them one by one"
            ));
        }
        if !parts.is_empty() {
            self.notice = Some(parts.join(". "));
        }
    }

    /// The folder rows (never command rows) of the groups `keep` accepts.
    pub(crate) fn folder_rows_of(
        &self,
        keep: impl Fn(usize, &crate::targets::Group) -> bool,
    ) -> Vec<(PathBuf, Usage)> {
        self.targets
            .groups
            .iter()
            .enumerate()
            .filter(|(i, g)| keep(*i, g))
            .flat_map(|(_, g)| g.rows.iter())
            // Commands and finished products are never swept up by a bulk mark.
            .filter(|r| !r.is_command() && !r.kept && r.locked.is_none())
            .map(|r| (r.row.path.clone(), Usage::new(r.row.size, r.row.disk)))
            .collect()
    }

    /// Bulk toggle: if everything is already in, take it out; otherwise put
    /// in whatever is allowed and not yet covered.
    pub(crate) fn mark_many(&mut self, items: Vec<(PathBuf, Usage)>) {
        if items.is_empty() {
            return;
        }
        let all_in = items
            .iter()
            .all(|(p, _)| self.mark_state(p) != MarkState::Unmarked);
        if all_in {
            for (p, _) in &items {
                self.marks.remove(p);
            }
        } else {
            for (p, u) in items {
                if self.mark_state(&p) == MarkState::Unmarked && self.policy.can_mark(&p) {
                    self.insert_mark(p, u);
                }
            }
        }
        self.marks_changed();
    }

    /// Ask for fresh set-wise numbers after the selection changed.
    pub fn marks_changed(&mut self) {
        self.rekeep_duplicates();
        if self.marks.is_empty() && self.tool_marks.is_empty() {
            self.set_space.set_now(JointSpace::default());
            self.set_exact = true;
            return;
        }
        let inputs = self.joint_inputs();
        let view = self.scanner.view();
        self.set_exact = self.scanner.is_idle();
        self.set_space.spawn(move || joint_of(&view, inputs));
    }

    /// What the set-wise calculation needs, copied so a thread can use it.
    fn joint_inputs(&self) -> JointInputs {
        let root = &self.root;
        let (mut nodes, mut files) = (Vec::new(), Vec::new());
        for (p, u) in &self.marks {
            match locate(root, p) {
                Some(n) => nodes.push(n),
                None => files.push((p.clone(), *u)),
            }
        }
        // Folders behind marked tool commands (unless a marked folder covers them).
        let tool_nodes = self
            .targets
            .groups
            .iter()
            .flat_map(|g| g.rows.iter())
            .filter(|r| match &r.kind {
                crate::targets::RowKind::Command { id, .. } => {
                    self.tool_marks.contains(id)
                        && !r.row.path.ancestors().any(|a| self.marks.contains_key(a))
                }
                _ => false,
            })
            .filter_map(|r| r.row.node.clone())
            .collect();
        JointInputs {
            sections: SectionKind::ALL.map(|kind| self.section_marks(kind)),
            nodes,
            files,
            tool_nodes,
        }
    }

    /// What the marks take from one section: every marked path that is a row
    /// of it or lies inside one, and every row of it inside a marked folder
    /// (the row, not the folder above). Outermost only.
    fn section_marks(&self, kind: SectionKind) -> Picked {
        let mut found: BTreeMap<PathBuf, Usage> = BTreeMap::new();
        if !self.marks.is_empty() {
            let rows = self
                .targets
                .groups
                .iter()
                .filter(|g| g.section == kind)
                .flat_map(|g| g.rows.iter());
            for r in rows {
                let row = Usage::new(r.row.size, r.row.disk);
                // The row and what is marked inside it sort together.
                for (p, u) in self
                    .marks
                    .range(r.row.path.clone()..)
                    .take_while(|(p, _)| p.starts_with(&r.row.path))
                {
                    let usage = if *p == r.row.path { row } else { *u };
                    found.insert(p.clone(), usage);
                }
                let mut above = r.row.path.ancestors().skip(1);
                if above.any(|a| self.marks.contains_key(a)) {
                    found.insert(r.row.path.clone(), row);
                }
            }
        }
        // Sorted by path, so a folder comes before what is inside it.
        let mut outer: Vec<PathBuf> = Vec::new();
        let mut picked = Picked::default();
        for (p, u) in found {
            if outer.last().is_some_and(|o| p.starts_with(o)) {
                continue;
            }
            outer.push(p.clone());
            match locate(&self.root, &p) {
                Some(n) => picked.nodes.push(n),
                None => picked.files.push((p, u)),
            }
        }
        picked
    }

    /// What deleting everything marked frees, as a set; `None` while it is
    /// being worked out.
    pub fn joint_frees(&self) -> Option<u64> {
        if self.set_space.pending {
            return None;
        }
        self.set_space.value.map(|j| j.base.frees_all())
    }

    /// The joint figure for the marked folders of one section.
    pub fn section_frees(&self, section: SectionKind) -> Option<u64> {
        if self.set_space.pending {
            return None;
        }
        let at = SectionKind::ALL.iter().position(|k| *k == section)?;
        self.set_space.value.map(|j| j.sections[at].frees_all())
    }

    /// What the marked tool commands might add on top (an upper bound).
    pub fn tools_up_to(&self) -> u64 {
        if self.tool_marks.is_empty() {
            return 0;
        }
        self.set_space.value.map_or(0, |j| {
            j.with_tools.frees_all().saturating_sub(j.base.frees_all())
        })
    }

    /// Look up which other folders share data with the selected row.
    pub fn request_holders(&mut self, path: &Path) {
        let Some((g, r)) = self.targets.find(path) else {
            return;
        };
        let t = self.targets.row(g, r);
        let path = path.to_path_buf();
        if self.holders_key.as_ref() == Some(&path) {
            return;
        }
        let Some(node) = t.row.node.clone() else {
            return;
        };
        self.holders_key = Some(path.clone());
        let candidates: Vec<PathBuf> = self
            .targets
            .groups
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| r.row.path.clone()))
            .filter(|p| *p != path)
            .collect();
        let view = self.scanner.view();
        self.holders.spawn(move || {
            let mut out: BTreeSet<PathBuf> = BTreeSet::new();
            for dir in view.sharers(&node) {
                // Name the listed row that holds it, or the folder itself.
                let owner = candidates.iter().find(|c| dir.starts_with(c));
                out.insert(owner.cloned().unwrap_or(dir));
            }
            out.remove(&path);
            (path, out.into_iter().take(50).collect())
        });
    }

    /// The related folders of the selected row, with their sizes and marks.
    pub fn holders_view(&self, of: &Path) -> Vec<Holder> {
        let Some((key, paths)) = &self.holders.value else {
            return Vec::new();
        };
        if key != of {
            return Vec::new();
        }
        paths
            .iter()
            .map(|p| {
                let usage = match self.targets.find(p) {
                    Some((g, r)) => {
                        let row = &self.targets.row(g, r).row;
                        Usage::new(row.size, row.disk)
                    }
                    None => locate(&self.root, p)
                        .map_or_else(Usage::default, |n| Usage::new(n.size(), n.disk())),
                };
                Holder {
                    path: p.clone(),
                    usage,
                    state: self.mark_state(p),
                }
            })
            .collect()
    }

    /// `m`: mark the folder `key` names and every folder that shares its data.
    pub fn mark_related(&mut self, key: &LineKey) {
        let mut changed = 0;
        let mut todo: Vec<(PathBuf, Usage)> = Vec::new();
        let Some(Line::Row { group, row }) = self.targets.resolve(key) else {
            return;
        };
        let t = self.targets.row(group, row);
        let of = t.row.path.clone();
        if !t.is_command() {
            todo.push((of.clone(), Usage::new(t.row.size, t.row.disk)));
        }
        todo.extend(
            self.holders_view(&of)
                .into_iter()
                .map(|h| (h.path, h.usage)),
        );
        for (p, u) in &todo {
            if self.mark_state(p) == MarkState::Unmarked && self.policy.can_mark(p) {
                self.insert_mark(p.clone(), *u);
                changed += 1;
            }
        }
        if changed > 0 {
            self.marks_changed();
            self.notice = Some(format!("Marked {changed} related folder(s)"));
            return;
        }
        // Everything related is already marked: pressing `m` again undoes it.
        let undone = todo
            .iter()
            .filter(|(p, _)| self.marks.remove(p).is_some())
            .count();
        if undone > 0 {
            self.marks_changed();
            self.notice = Some(format!("Unmarked {undone} related folder(s)"));
        } else {
            self.notice = Some("Nothing more to mark here".to_string());
        }
    }
}

/// Move `pos` by `delta` within `0..len` (len 0 stays 0), without overflow.
/// Marked things to measure together: scanned folders, and what lies outside
/// the scan tree.
#[derive(Default)]
struct Picked {
    nodes: Vec<Arc<Node>>,
    files: Vec<(PathBuf, Usage)>,
}

struct JointInputs {
    sections: [Picked; SectionKind::ALL.len()],
    nodes: Vec<Arc<Node>>,
    files: Vec<(PathBuf, Usage)>,
    tool_nodes: Vec<Arc<Node>>,
}

/// Add what lies outside the scan. A folder there counts as the size it was
/// measured at: asking the file system would give the folder entry alone.
fn add_outside(mut sp: Space, files: &[(PathBuf, Usage)]) -> Space {
    for (f, usage) in files {
        let measured = Space {
            footprint: usage.disk,
            frees_now: usage.disk,
            ..Space::default()
        };
        sp = sp
            + if f.is_dir() {
                measured
            } else {
                file_space(f).unwrap_or(measured)
            };
    }
    sp
}

fn joint_of(view: &crate::scan::SpaceView, inputs: JointInputs) -> JointSpace {
    let base = add_outside(view.space_of_set(&inputs.nodes), &inputs.files);
    // An empty section costs nothing: no pass over the clone tables.
    let sections = inputs.sections.map(|p| {
        if p.nodes.is_empty() && p.files.is_empty() {
            Space::default()
        } else {
            add_outside(view.space_of_set(&p.nodes), &p.files)
        }
    });
    let mut all = inputs.nodes.clone();
    all.extend(inputs.tool_nodes.iter().cloned());
    let with_tools = add_outside(view.space_of_set(&outermost(all)), &inputs.files);
    JointSpace {
        base,
        with_tools,
        sections,
    }
}

/// Keep only the outermost of a set of folders (drop any inside another).
fn outermost(mut nodes: Vec<Arc<Node>>) -> Vec<Arc<Node>> {
    nodes.sort_by_key(|n| n.path.components().count());
    let mut kept: Vec<Arc<Node>> = Vec::new();
    for n in nodes {
        if !kept.iter().any(|k| n.path.starts_with(&k.path)) {
            kept.push(n);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_header_never_marks_a_kept_command() {
        use crate::catalog::command::CommandSpec;
        use crate::targets::{CommandNotes, Group, Page, RowKind, SectionKind, TRow};
        let (_d, home, mut s) = crate::testutil::session(&["a"]);
        let row = |id: &str, kept: bool| TRow {
            row: crate::scan::Row {
                name: id.into(),
                path: home.join(id),
                is_dir: false,
                size: 1,
                disk: 1,
                files: 0,
                scanning: false,
                node: None,
                space: None,
                frees: Some(1),
                mtime: 0,
            },
            kind: RowKind::Command {
                id: id.into(),
                spec: CommandSpec::new("x", &["rm"]),
                notes: Box::new(CommandNotes {
                    warn: None,
                    refuse: None,
                }),
            },
            safety: crate::safety::Safety::Caution,
            regen: String::new(),
            note: None,
            kept,
            tier: crate::catalog::appfiles::Tier::Certain,
            locked: None,
            shared_with: Vec::new(),
        };
        s.targets.groups = vec![Group {
            title: "Ollama".into(),
            label: "Ollama".into(),
            subtitle: String::new(),
            section: SectionKind::AiModels,
            rows: vec![row("ollama:mine", true), row("cargo:x", false)],
            open: true,
            bundles: Vec::new(),
            running: false,
            apple: false,
        }];
        s.mark_bulk_commands(Page::Runtimes, |_, _| true);
        assert_eq!(s.tool_marks.iter().collect::<Vec<_>>(), ["cargo:x"]);
    }

    use super::*;
    use crate::safety::Safety;
    use crate::targets::{Group, RowKind};
    use crate::testutil::session;

    fn folder_row(path: &Path) -> TRow {
        TRow {
            row: Row {
                name: path.file_name().unwrap().to_os_string(),
                path: path.to_path_buf(),
                is_dir: true,
                size: 4096,
                disk: 4096,
                files: 1,
                scanning: false,
                node: None,
                space: None,
                frees: Some(4096),
                mtime: 0,
            },
            kind: RowKind::Folder,
            safety: Safety::Safe,
            regen: String::new(),
            note: None,
            kept: false,
            tier: crate::catalog::appfiles::Tier::Certain,
            locked: None,
            shared_with: Vec::new(),
        }
    }

    fn group(title: &str, rows: Vec<TRow>) -> Group {
        Group {
            title: title.to_string(),
            label: title.to_string(),
            subtitle: String::new(),
            section: SectionKind::Tools,
            rows,
            open: true,
            bundles: Vec::new(),
            running: false,
            apple: false,
        }
    }

    fn row_key(s: &Session, group: usize, row: usize) -> LineKey {
        s.targets.key_of(Line::Row { group, row }).unwrap()
    }

    /// The owner's rule: a mark belongs to the folder, not to the line it was
    /// made on.
    #[test]
    fn a_folder_listed_in_two_groups_is_marked_in_both() {
        let (_dir, home, mut s) = session(&["Vendor/f"]);
        let shared = home.join("Vendor");
        s.targets.groups = vec![
            group("App A", vec![folder_row(&shared)]),
            group("App B", vec![folder_row(&shared)]),
        ];
        let (a, b) = (row_key(&s, 0, 0), row_key(&s, 1, 0));
        assert!(a != b, "the two lines have their own names");
        s.toggle_target(&a, Page::Caches);
        for g in 0..2 {
            let state = s.row_mark(s.targets.row(g, 0));
            assert_eq!(state, MarkState::Marked, "group {g}");
        }
        assert_eq!(s.marks.len(), 1, "deleted once, so listed once in a review");
        // Reached through the other group, the same key press takes it off.
        s.toggle_target(&b, Page::Caches);
        for g in 0..2 {
            let state = s.row_mark(s.targets.row(g, 0));
            assert_eq!(state, MarkState::Unmarked, "group {g}");
        }
        assert!(s.marks.is_empty());
    }

    #[test]
    fn a_key_picks_the_line_it_names_not_the_first_with_that_path() {
        let (_dir, home, mut s) = session(&["Vendor/f"]);
        let shared = home.join("Vendor");
        let mut locked = folder_row(&shared);
        locked.locked = Some("in use".to_string());
        s.targets.groups = vec![
            group("App A", vec![locked]),
            group("App B", vec![folder_row(&shared)]),
        ];
        let (a, b) = (row_key(&s, 0, 0), row_key(&s, 1, 0));
        s.toggle_target(&a, Page::Caches);
        assert!(s.marks.is_empty(), "the locked line refuses");
        assert_eq!(s.notice.as_deref(), Some("in use"));
        s.toggle_target(&b, Page::Caches);
        assert!(s.marks.contains_key(&shared));
    }

    #[test]
    fn a_key_that_names_nothing_any_more_changes_nothing() {
        let (_dir, home, mut s) = session(&["Vendor/f"]);
        s.targets.groups = vec![group("App A", vec![folder_row(&home.join("Vendor"))])];
        let key = row_key(&s, 0, 0);
        s.targets.groups = vec![group("App B", vec![folder_row(&home.join("Vendor"))])];
        s.toggle_target(&key, Page::Caches);
        assert!(s.marks.is_empty() && s.tool_marks.is_empty());
    }

    #[test]
    fn a_protected_path_is_refused_and_a_parent_swallows_its_children() {
        let (_dir, home, mut s) = session(&["Documents/x", "work/a/f"]);
        assert!(!s.toggle_path(home.join("Documents"), Usage::default(), "Documents"));
        assert!(s.marks.is_empty() && s.notice.is_some());
        assert!(s.toggle_path(home.join("work/a"), Usage::default(), "a"));
        assert!(s.toggle_path(home.join("work"), Usage::default(), "work"));
        assert_eq!(s.marks.keys().collect::<Vec<_>>(), [&home.join("work")]);
    }

    /// Two copies of one app give two groups with the same name.
    #[test]
    fn groups_with_one_name_are_still_told_apart() {
        let (_dir, home, mut s) = session(&["A/f", "B/f"]);
        let mut first = group("App", vec![folder_row(&home.join("A"))]);
        first.bundles = vec![PathBuf::from("/Applications/App.app")];
        let mut second = group("App", vec![folder_row(&home.join("B"))]);
        second.bundles = vec![home.join("Applications/App.app")];
        s.targets.groups = vec![first, second];
        let header = s.targets.key_of(Line::Group(1)).unwrap();
        s.toggle_target(&header, Page::Caches);
        assert_eq!(s.marks.keys().collect::<Vec<_>>(), [&home.join("B")]);
        s.marks.clear();
        s.toggle_target(&row_key(&s, 1, 0), Page::Caches);
        assert_eq!(s.marks.keys().collect::<Vec<_>>(), [&home.join("B")]);
    }

    fn settle(s: &mut Session) {
        for _ in 0..24_000 {
            s.set_space.poll();
            if !s.set_space.pending {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the space figures did not arrive");
    }

    fn section(kind: SectionKind, title: &str, rows: Vec<TRow>) -> Group {
        Group {
            section: kind,
            ..group(title, rows)
        }
    }

    /// What one folder of the sandbox frees on its own.
    fn alone(s: &mut Session, path: &Path) -> u64 {
        s.marks.clear();
        s.insert_mark(path.to_path_buf(), Usage::new(1, 1));
        s.marks_changed();
        settle(s);
        let frees = s.joint_frees().unwrap();
        s.marks.clear();
        frees
    }

    #[test]
    fn each_section_counts_only_its_own_marks() {
        let (_dir, home, mut s) = session(&["a/f", "a/g", "b/f"]);
        let (a, b) = (home.join("a"), home.join("b"));
        let (a_disk, b_disk) = (alone(&mut s, &a), alone(&mut s, &b));
        assert!(a_disk > b_disk && b_disk > 0);
        s.targets.groups = vec![
            section(SectionKind::NodeVersions, "node", vec![folder_row(&a)]),
            section(SectionKind::UvTools, "uv", vec![folder_row(&b)]),
        ];
        s.insert_mark(a, Usage::new(1, 1));
        s.insert_mark(b, Usage::new(1, 1));
        s.marks_changed();
        settle(&mut s);
        assert_eq!(s.section_frees(SectionKind::NodeVersions), Some(a_disk));
        assert_eq!(s.section_frees(SectionKind::UvTools), Some(b_disk));
        assert_eq!(s.section_frees(SectionKind::Projects), Some(0));
    }

    #[test]
    fn a_marked_parent_counts_only_the_rows_under_it() {
        let (_dir, home, mut s) = session(&["x/a/f", "x/other/f", "x/other/g"]);
        let inner = home.join("x/a");
        let a_disk = alone(&mut s, &inner);
        s.targets.groups = vec![section(SectionKind::Tools, "t", vec![folder_row(&inner)])];
        s.insert_mark(home.join("x"), Usage::new(1, 1));
        s.marks_changed();
        settle(&mut s);
        assert_eq!(s.section_frees(SectionKind::Tools), Some(a_disk));
        assert!(s.joint_frees().unwrap() > a_disk);
    }

    #[test]
    fn a_marked_folder_outside_the_scan_counts_its_row_size() {
        let (_dir, _home, mut s) = session(&["a.txt"]);
        let outside = tempfile::tempdir().unwrap();
        let app = outside.path().join("App.app");
        std::fs::create_dir(&app).unwrap();
        let mut row = folder_row(&app);
        row.row.disk = 1_000_000;
        s.targets.groups = vec![section(SectionKind::Apps, "App", vec![row])];
        s.insert_mark(app, Usage::new(900_000, 1_000_000));
        s.marks_changed();
        settle(&mut s);
        assert_eq!(s.section_frees(SectionKind::Apps), Some(1_000_000));
        assert_eq!(s.joint_frees(), Some(1_000_000));
    }
}
