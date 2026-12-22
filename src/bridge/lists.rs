//! The four cleanup lists as the page sees them: `Targets::lines` with
//! everything the terminal app draws on each line, named by opaque ids.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::PageName;
use super::dialogs::safety_name;
use super::snapshot::{Focus, MarkView, clean_name, clean_text, row_key};
use super::{Bridge, CommandError};
use crate::session::{ListEmpty, MarkState};
use crate::targets::{Group, Line, LineKey, Page, RowKind, SectionKind, weight};

/// Lines sent per snapshot; the page says how many more there are.
// shortcut: no windowing; add it if a long Uninstall list makes the page stutter.
pub const LINE_CAP: usize = 5000;

/// One part of a page that is shown a part at a time.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TabView {
    /// [`SectionKind::key`].
    pub key: &'static str,
    pub title: &'static str,
    /// Its items; while filtering, those the filter keeps.
    pub items: usize,
    pub disk: u64,
    pub marked: usize,
}

/// Caches & Projects is shown one section at a time.
const UNINSTALL_TABS: [(SectionKind, &str); 2] = [
    (SectionKind::Apps, "Apps"),
    (SectionKind::Updates, "Updates"),
];

const CACHES_TABS: [(SectionKind, &str); 5] = [
    (SectionKind::Projects, "Projects"),
    (SectionKind::Tools, "Tools & caches"),
    (SectionKind::Installers, "Installers"),
    (SectionKind::Temp, "Temporary files"),
    (SectionKind::Logs, "Logs & reports"),
];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ListView {
    pub sort: &'static str,
    pub reversed: bool,
    pub filter: String,
    /// The page's parts, if it has any, and the one shown.
    pub tabs: Vec<TabView>,
    pub tab: Option<&'static str>,
    /// Everything listed in this tab (or page), whatever folds and filter.
    pub items: usize,
    pub size: u64,
    pub disk: u64,
    /// Item rows among the lines.
    pub shown: usize,
    pub lines: Vec<LineView>,
    /// Lines beyond [`LINE_CAP`].
    pub more: usize,
    /// What the page covers (Duplicates).
    pub note: Option<String>,
    /// Why there are no lines, in words.
    pub empty: Option<String>,
    /// The inspected row, while it is among the lines.
    pub detail: Option<DetailView>,
    /// A line another part of the page asked to have selected.
    pub focus: Option<Focus>,
    /// The groups among the lines, for the graph.
    pub graph: Vec<GraphGroupView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GraphGroupView {
    /// The id of the group's header line.
    pub id: String,
    pub label: String,
    pub size: u64,
    pub disk: u64,
    pub frees: Option<u64>,
    /// How big to draw it: by the sorted column where that is a size.
    pub weight: u64,
    pub safety: &'static str,
    pub marked: bool,
    /// It, or a row of it, is the inspected line.
    pub selected: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DetailView {
    pub id: String,
    pub name: String,
    pub path: String,
    pub safety: &'static str,
    pub regen: String,
    pub note: Option<String>,
    pub command: Option<String>,
    /// The install that runs the command.
    pub program: Option<String>,
    pub mark: MarkView,
    /// Why it cannot be marked.
    pub locked: Option<String>,
    pub space: SpaceViewOut,
    /// What deleting everything marked frees.
    pub set_frees: Option<u64>,
    pub any_marked: bool,
    /// Other folders that also hold this data.
    pub holders: Vec<HolderView>,
    pub can_relate: bool,
    /// An update row's app can be started, and is on the Apps tab.
    pub app: bool,
    pub in_uninstall: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SpaceViewOut {
    Measured {
        frees_now: u64,
        snapshots: u64,
        shared_outside: u64,
        shared_inside: u64,
        saved: u64,
    },
    /// Outside the scanned folder: a plain size, clones not checked.
    Outside {
        disk: u64,
    },
    Scanning {
        files: u64,
    },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct HolderView {
    pub path: String,
    pub disk: u64,
    pub mark: MarkView,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LineView {
    Section {
        id: String,
        section: &'static str,
        title: &'static str,
        disk: u64,
        marked: usize,
        /// What the section's marks free; `None` while it is worked out.
        frees: Option<u64>,
        /// The home folder is still scanning, so Frees is not filled in yet.
        waiting: bool,
    },
    Group {
        id: String,
        title: String,
        subtitle: String,
        /// Characters of the title the filter matched.
        hits: Vec<usize>,
        open: bool,
        items: usize,
        marked: usize,
        size: u64,
        disk: u64,
        frees: Option<u64>,
        mtime: i64,
        apple: bool,
        running: bool,
    },
    Row {
        id: String,
        name: String,
        hits: Vec<usize>,
        safety: &'static str,
        is_dir: bool,
        /// The folder holding it is in the scan: the Explorer can show it.
        can_show: bool,
        /// The cleanup command, for a row that is not a folder move.
        command: Option<String>,
        regen: String,
        mark: MarkView,
        /// Why it cannot be marked, as the row says it: `running`, `Apple's`,
        /// or who holds it (`in use by Safari`).
        locked: Option<String>,
        kept: bool,
        /// An update row whose app can be started.
        app: bool,
        /// How sure we are the row is the app's (`likely`, `by name`); none for
        /// a certain one. Worded here, so both front ends say the same.
        tier: Option<&'static str>,
        queued: bool,
        /// Files counted so far, while the folder is being scanned.
        scanning: Option<u64>,
        size: u64,
        disk: u64,
        frees: Option<u64>,
        mtime: i64,
        /// The row's part of its group, 0..=1.
        share: f64,
    },
}

/// An id that names the same line across rebuilds of the list.
fn line_id(key: &LineKey) -> String {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    format!("l{:016x}", hasher.finish())
}

/// Turn the order round inside each section: its groups, and the rows of each.
/// The sections stay where they are.
fn reversed(lines: Vec<Line>) -> Vec<Line> {
    fn flush(out: &mut Vec<Line>, groups: &mut Vec<Vec<Line>>) {
        for mut block in groups.drain(..).rev() {
            block[1..].reverse();
            out.append(&mut block);
        }
    }
    let mut out = Vec::with_capacity(lines.len());
    let mut groups: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        match line {
            Line::Section(_) => {
                flush(&mut out, &mut groups);
                out.push(line);
            }
            Line::Group(_) => groups.push(vec![line]),
            Line::Row { .. } => match groups.last_mut() {
                Some(block) => block.push(line),
                None => out.push(line),
            },
        }
    }
    flush(&mut out, &mut groups);
    out
}

impl Bridge {
    /// The list of the page shown, if it is a list page. Remembers the ids
    /// handed out.
    pub(super) fn list_view(&mut self) -> Option<ListView> {
        let page = self.page.list()?;
        let query = crate::filter::parse(&self.filter);
        let mut lines = self.session.targets.lines(&query, page);
        if self.reversed {
            lines = reversed(lines);
        }
        let part = self.part_of(page);
        let (tabs, tab) = if let Some((all, part)) = part {
            let tabs = self.tab_views(all, &lines, !query.is_empty());
            let on_page = !lines.is_empty();
            let targets = &self.session.targets;
            lines.retain(|l| targets.section_of(*l) == Some(part));
            (tabs, Some((part.key(), on_page)))
        } else {
            (Vec::new(), None)
        };
        let shown = lines
            .iter()
            .filter(|l| matches!(l, Line::Row { .. }))
            .count();
        let more = lines.len().saturating_sub(LINE_CAP);
        lines.truncate(LINE_CAP);
        let mut table = HashMap::new();
        let mut views = Vec::with_capacity(lines.len());
        let mut graph = Vec::new();
        for line in lines {
            let Some(key) = self.session.targets.key_of(line) else {
                continue;
            };
            let id = line_id(&key);
            if let Line::Group(g) = line {
                graph.push(self.graph_group(id.clone(), g, &key));
            }
            views.push(match line {
                Line::Section(kind) => self.section_line(id.clone(), kind),
                Line::Group(g) => self.group_line(id.clone(), g, &query),
                Line::Row { group, row } => self.row_line(id.clone(), group, row, &query),
            });
            table.insert(id, key);
        }
        self.line_table = table;
        let empty = views.is_empty().then(|| match tab {
            _ if part.is_some_and(|p| p.1 == SectionKind::Updates) && query.is_empty() => {
                self.updates_words()
            }
            // The page has something, just not in this tab.
            Some((_, true)) if query.is_empty() => "(nothing here: see the other tab)".into(),
            Some((_, true)) => "(nothing matches the filter)".into(),
            _ => self.empty_words(page),
        });
        let detail = self.detail_view(page);
        let on_page = || {
            self.groups_of(page)
                .filter(|g| part.is_none_or(|p| g.section == p.1))
        };
        Some(ListView {
            sort: self.sort.name(),
            reversed: self.reversed,
            filter: self.filter.clone(),
            tabs,
            tab: tab.map(|(key, _)| key),
            items: on_page().map(|g| g.rows.len()).sum(),
            size: on_page().map(Group::size).sum(),
            disk: on_page().map(Group::disk).sum(),
            shown,
            lines: views,
            more,
            note: (page == Page::Duplicates)
                .then(|| self.duplicates_note())
                .flatten(),
            empty,
            detail,
            focus: self.list_focus.clone(),
            graph,
        })
    }

    /// The tabs of a page that has them, and the one shown.
    fn part_of(&self, page: Page) -> Option<(&'static [(SectionKind, &'static str)], SectionKind)> {
        match page {
            Page::Caches => Some((&CACHES_TABS, self.tab)),
            Page::Uninstall => Some((&UNINSTALL_TABS, self.uninstall_tab)),
            _ => None,
        }
    }

    fn updates_words(&self) -> String {
        let u = &self.session.updates;
        if u.offline() {
            "(--offline: update checks are turned off)"
        } else if u.checking() {
            "(checking)"
        } else if u.checked {
            "(everything that could be checked is up to date)"
        } else {
            "press u or Check for updates"
        }
        .into()
    }

    fn tab_views(
        &self,
        all: &[(SectionKind, &'static str)],
        lines: &[Line],
        filtering: bool,
    ) -> Vec<TabView> {
        let targets = &self.session.targets;
        all.iter()
            .map(|&(kind, title)| {
                let groups = || targets.groups.iter().filter(move |g| g.section == kind);
                let items = if filtering {
                    lines
                        .iter()
                        .filter(|l| matches!(l, Line::Row { .. }))
                        .filter(|l| targets.section_of(**l) == Some(kind))
                        .count()
                } else {
                    groups().map(|g| g.rows.len()).sum()
                };
                TabView {
                    key: kind.key(),
                    title,
                    items,
                    disk: groups().map(Group::disk).sum(),
                    marked: self.marked_in(kind),
                }
            })
            .collect()
    }

    pub(super) fn set_tab(&mut self, key: &str) -> Result<(), CommandError> {
        let Some((all, _)) = self.page.list().and_then(|p| self.part_of(p)) else {
            return Err(CommandError::WrongPage);
        };
        let Some(&(kind, _)) = all.iter().find(|(k, _)| k.key() == key) else {
            return Err(CommandError::Refused("there is no such tab".into()));
        };
        if self.page == PageName::Caches {
            self.tab = kind;
        } else {
            self.uninstall_tab = kind;
            self.list_focus = None;
        }
        Ok(())
    }

    /// Rows of one section that are marked themselves.
    fn marked_in(&self, kind: SectionKind) -> usize {
        self.session
            .targets
            .groups
            .iter()
            .filter(|g| g.section == kind)
            .flat_map(|g| g.rows.iter())
            .filter(|r| self.session.row_mark(r) == MarkState::Marked)
            .count()
    }

    fn graph_group(&self, id: String, group: usize, key: &LineKey) -> GraphGroupView {
        let g = &self.session.targets.groups[group];
        let totals = g.as_row();
        let selected = match (&self.inspected, key) {
            (Some(LineKey::Group(a) | LineKey::Row { group: a, .. }), LineKey::Group(b)) => a == b,
            _ => false,
        };
        GraphGroupView {
            id,
            label: clean_text(&g.label),
            size: totals.size,
            disk: totals.disk,
            frees: totals.frees,
            weight: weight(self.column, &totals),
            safety: safety_name(g.safety()),
            marked: self.session.group_marked(g),
            selected,
        }
    }

    fn detail_view(&mut self, page: Page) -> Option<DetailView> {
        let key = self.inspected.clone()?;
        let id = line_id(&key);
        // Folded away, filtered out or gone: nothing to show.
        if !self.line_table.contains_key(&id) {
            return None;
        }
        let Some(Line::Row { group, row }) = self.session.targets.resolve(&key) else {
            return None;
        };
        let path = self.session.targets.row(group, row).row.path.clone();
        self.session.request_holders(&path);
        let s = &self.session;
        let t = s.targets.row(group, row);
        let r = &t.row;
        let (command, program) = match &t.kind {
            RowKind::Command { spec, .. } => (
                Some(clean_text(&spec.display())),
                Some(clean_text(&spec.program)),
            ),
            RowKind::Folder => (None, None),
        };
        let space = match r.space {
            Some(sp) => SpaceViewOut::Measured {
                frees_now: sp.frees_now,
                snapshots: sp.snapshots,
                shared_outside: sp.shared_outside,
                shared_inside: sp.shared_inside,
                saved: sp.saved,
            },
            None if r.node.is_none() => SpaceViewOut::Outside { disk: r.disk },
            None => SpaceViewOut::Scanning {
                files: s.scanner.stats().files,
            },
        };
        let app =
            self.session.targets.groups[group].section == SectionKind::Updates && s.has_app(&path);
        let in_uninstall = app && self.app_line(&path).is_some();
        Some(DetailView {
            app,
            in_uninstall,
            id,
            name: clean_name(&r.name),
            path: clean_name(r.path.as_os_str()),
            safety: safety_name(t.safety),
            regen: clean_text(&t.regen),
            note: t.note.as_deref().map(clean_text),
            command,
            program,
            mark: (&s.row_mark(t)).into(),
            locked: t.locked.as_deref().map(clean_text),
            space,
            set_frees: s.joint_frees(),
            any_marked: !s.marks.is_empty() || !s.tool_marks.is_empty(),
            holders: s
                .holders_view(&r.path)
                .into_iter()
                .map(|h| HolderView {
                    path: clean_text(&crate::targets::display_path(s.policy.home(), &h.path)),
                    disk: h.usage.disk,
                    mark: (&h.state).into(),
                })
                .collect(),
            can_relate: page == Page::Caches,
        })
    }

    pub(super) fn inspect(&mut self, id: Option<&str>) -> Result<(), CommandError> {
        if self.page.list().is_none() {
            return Err(CommandError::WrongPage);
        }
        self.inspected = id.map(|id| self.resolve_line(id)).transpose()?;
        Ok(())
    }

    pub(super) fn mark_related(&mut self, id: &str) -> Result<(), CommandError> {
        if self.page.list() != Some(Page::Caches) {
            return Err(CommandError::WrongPage);
        }
        let key = self.resolve_line(id)?;
        self.session.mark_related(&key);
        Ok(())
    }

    /// The app's path of a line of the Uninstall page.
    pub(super) fn update_path(&mut self, id: &str) -> Result<PathBuf, CommandError> {
        if self.page != PageName::Uninstall {
            return Err(CommandError::WrongPage);
        }
        match self.resolve_line(id)? {
            LineKey::Row { path, .. } => Ok(path),
            _ => Err(CommandError::UnknownRow),
        }
    }

    /// The key of the app's own row on the Apps tab.
    fn app_line(&self, path: &Path) -> Option<LineKey> {
        let group = self.session.targets.groups.iter().find(|g| {
            g.section == SectionKind::Apps && g.rows.iter().any(|r| r.row.path == path)
        })?;
        Some(LineKey::Row {
            group: group.key(),
            path: path.to_path_buf(),
            command: None,
        })
    }

    pub(super) fn show_in_uninstall(&mut self, id: &str) -> Result<(), CommandError> {
        let path = self.update_path(id)?;
        let Some(key) = self.app_line(&path) else {
            self.session.notice = Some("That app is not in the Uninstall list".into());
            return Ok(());
        };
        let LineKey::Row { group, .. } = &key else {
            return Ok(());
        };
        self.session.set_group_open(group, true);
        self.uninstall_tab = SectionKind::Apps;
        self.filter.clear();
        self.focus_seq += 1;
        self.list_focus = Some(Focus {
            key: line_id(&key),
            seq: self.focus_seq,
        });
        self.inspected = Some(key);
        self.dirty = true;
        Ok(())
    }

    /// Open the Explorer on the folder holding the row, with the row named.
    pub(super) fn show_in_explorer(&mut self, id: &str) -> Result<(), CommandError> {
        if self.page.list().is_none() {
            return Err(CommandError::WrongPage);
        }
        let key = self.resolve_line(id)?;
        let Some(Line::Row { group, row }) = self.session.targets.resolve(&key) else {
            return Err(CommandError::Refused("only an item can be shown".into()));
        };
        let path = self.session.targets.row(group, row).row.path.clone();
        let chain = path
            .parent()
            .and_then(|dir| crate::scan::chain_to(&self.stack[0], dir));
        let Some(chain) = chain else {
            self.session.notice = Some("That folder is not in the scan".into());
            return Ok(());
        };
        let from = self.page;
        self.stack = chain;
        self.change_page(PageName::Explorer);
        self.back = Some(from);
        self.focus_seq += 1;
        self.focus = Some((
            self.current().path.clone(),
            Focus {
                key: row_key(&path),
                seq: self.focus_seq,
            },
        ));
        Ok(())
    }

    fn duplicates_note(&self) -> Option<String> {
        let dups = &self.session.dups;
        let root = dups.root.as_deref()?;
        let shown = clean_text(&crate::targets::display_path(
            self.session.policy.home(),
            root,
        ));
        let what = if root == self.stack[0].path {
            format!("The whole scan ({shown}) is compared")
        } else {
            format!("Only copies inside {shown} are compared: press u here for the whole scan")
        };
        Some(format!(
            "{what}. Never compared: files under 5 MiB, ~/Library, hidden and build folders, packages, other disks, files only in iCloud."
        ))
    }

    fn empty_words(&self, page: Page) -> String {
        match self.session.list_empty(page, !self.filter.is_empty()) {
            ListEmpty::Busy { apps: true } => "Looking at your installed apps".into(),
            ListEmpty::Busy { apps: false } => "Building the list".into(),
            ListEmpty::NoMatch => "(nothing matches the filter)".into(),
            ListEmpty::Nothing(why) => format!("(nothing is listed: {})", clean_text(&why)),
            ListEmpty::NothingFound => "(nothing found)".into(),
            ListEmpty::NothingToClean => "(nothing to clean was found in the scan)".into(),
            ListEmpty::Scanning => "(scanning…)".into(),
            ListEmpty::LookingForTools => "(looking for installed tools…)".into(),
        }
    }

    fn groups_of(&self, page: Page) -> impl Iterator<Item = &Group> {
        self.session
            .targets
            .groups
            .iter()
            .filter(move |g| g.section.page() == page)
    }

    fn section_line(&self, id: String, kind: SectionKind) -> LineView {
        let groups = || {
            self.session
                .targets
                .groups
                .iter()
                .filter(move |g| g.section == kind)
        };
        let marked = self.marked_in(kind);
        LineView::Section {
            id,
            section: kind.key(),
            title: kind.title(),
            disk: groups().map(Group::disk).sum(),
            marked,
            frees: if marked == 0 {
                None
            } else {
                self.session.section_frees(kind)
            },
            waiting: matches!(kind, SectionKind::Apps | SectionKind::Leftovers)
                && !self.session.scanner.is_idle(),
        }
    }

    fn group_line(&self, id: String, group: usize, query: &crate::filter::Query) -> LineView {
        let g = &self.session.targets.groups[group];
        let totals = g.as_row();
        LineView::Group {
            id,
            title: clean_text(&g.title),
            subtitle: clean_text(&g.subtitle),
            // Cleaning keeps one character per character, so these still fit.
            hits: g.title_hits(query),
            open: g.open,
            items: g.rows.len(),
            marked: g
                .rows
                .iter()
                .filter(|r| self.session.row_mark(r) == MarkState::Marked)
                .count(),
            size: totals.size,
            disk: totals.disk,
            frees: totals.frees,
            mtime: totals.mtime,
            apple: g.apple,
            running: g.running,
        }
    }

    fn row_line(
        &self,
        id: String,
        group: usize,
        row: usize,
        query: &crate::filter::Query,
    ) -> LineView {
        let g = &self.session.targets.groups[group];
        let t = &g.rows[row];
        let r = t.row.live();
        let sort = self.column;
        let total: u64 = g.rows.iter().map(|x| weight(sort, &x.row)).sum();
        let queued = r.queued();
        let command = match &t.kind {
            RowKind::Command { spec, .. } => Some(clean_text(&spec.display())),
            RowKind::Folder => None,
        };
        let can_show = (r.path.parent()).is_some_and(|d| d.starts_with(&self.stack[0].path));
        LineView::Row {
            id,
            can_show,
            app: g.section == SectionKind::Updates && self.session.has_app(&r.path),
            name: clean_name(&r.name),
            hits: query.matches(&r.name.to_string_lossy()).unwrap_or_default(),
            safety: safety_name(t.safety),
            is_dir: r.is_dir,
            // A command's figure is an upper bound, so it always has one.
            frees: if command.is_some() {
                Some(r.frees.unwrap_or(0))
            } else {
                r.frees
            },
            command,
            regen: clean_text(&t.regen),
            mark: (&self.session.row_mark(t)).into(),
            locked: g.lock_tag(t).map(|tag| clean_text(&tag)),
            kept: t.kept,
            tier: t.tier.word(),
            queued,
            scanning: (!queued && r.scanning).then_some(r.files),
            size: r.size,
            disk: r.disk,
            mtime: r.mtime,
            share: (weight(sort, &r) as f64 / total.max(1) as f64).min(1.0),
        }
    }

    /// The line an id names, if the last snapshot handed it out.
    pub(super) fn resolve_line(&self, id: &str) -> Result<LineKey, CommandError> {
        self.line_table
            .get(id)
            .cloned()
            .ok_or(CommandError::UnknownRow)
    }

    pub(super) fn set_fold(&mut self, id: &str, open: bool) -> Result<(), CommandError> {
        match self.resolve_line(id)? {
            LineKey::Group(group) | LineKey::Row { group, .. } => {
                self.session.set_group_open(&group, open);
                Ok(())
            }
            LineKey::Section(_) => Err(CommandError::Refused("a section does not fold".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use crate::bridge::{Bridge, Command, CommandError, PageName, SortKey};
    use crate::catalog::command::FakeRunner;
    use crate::targets::{Group, RowKind, SectionKind, TRow};
    use crate::testutil::session;

    /// Generous: the whole suite shares the walk pool, and a CI runner is slow
    /// (an app lookup that takes 0.1 s alone took 14 s beside the other tests).
    pub(crate) const WAIT: Duration = Duration::from_secs(120);

    pub(crate) fn settle(b: &mut Bridge) {
        let start = std::time::Instant::now();
        while start.elapsed() < WAIT {
            b.snapshot();
            let s = &b.session;
            if !s.tools_looking() && !s.targets_building() && !s.dups.searching() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the list did not arrive");
    }

    fn caches() -> (TempDir, PathBuf, Bridge) {
        let (d, home, mut s) = session(&[
            "proj/package.json",
            "proj/node_modules/x/a.js",
            "web/package.json",
            "web/node_modules/y/b.js",
        ]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Caches,
        })
        .unwrap();
        settle(&mut b);
        (d, home, b)
    }

    fn view(b: &mut Bridge) -> ListView {
        b.snapshot().list.expect("a list page")
    }

    fn id_of_row(v: &ListView, wanted: &str) -> String {
        let mut group = "";
        for line in &v.lines {
            match line {
                LineView::Group { title, .. } => group = title,
                LineView::Row { id, .. } if group.ends_with(wanted) => return id.clone(),
                _ => {}
            }
        }
        panic!("no row under {wanted}");
    }

    fn id_of_group(v: &ListView, wanted: &str) -> String {
        v.lines
            .iter()
            .find_map(|l| match l {
                LineView::Group { id, title, .. } if title.ends_with(wanted) => Some(id.clone()),
                _ => None,
            })
            .expect("group")
    }

    fn section_id(v: &ListView) -> String {
        v.lines
            .iter()
            .find_map(|l| match l {
                LineView::Section { id, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("section")
    }

    fn rows(v: &ListView) -> usize {
        v.lines
            .iter()
            .filter(|l| matches!(l, LineView::Row { .. }))
            .count()
    }

    fn mark(b: &mut Bridge, page: &str, id: &str) -> Result<(), CommandError> {
        b.handle(Command::ToggleMark {
            page: page.into(),
            id: id.into(),
        })
        .map(|_| ())
    }

    fn folder_row(path: &Path) -> TRow {
        TRow {
            row: crate::scan::Row {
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
            safety: crate::safety::Safety::Safe,
            regen: String::new(),
            note: None,
            kept: false,
            tier: crate::catalog::appfiles::Tier::Certain,
            locked: None,
            shared_with: Vec::new(),
        }
    }

    fn group(title: &str, bundle: Option<&str>, rows: Vec<TRow>) -> Group {
        Group {
            title: title.to_string(),
            label: title.to_string(),
            subtitle: String::new(),
            section: SectionKind::Tools,
            rows,
            open: true,
            bundles: bundle.map(PathBuf::from).into_iter().collect(),
            running: false,
            apple: false,
        }
    }

    /// Put a hand-made list in place and keep the session from rebuilding it.
    fn hand_made(b: &mut Bridge, groups: Vec<Group>) -> ListView {
        b.session.targets.groups = groups;
        b.session.targets_synced = true;
        view(b)
    }

    #[test]
    fn the_caches_lines_are_the_sessions_lines() {
        let (_d, _home, mut b) = caches();
        let v = view(&mut b);
        let own = b
            .session
            .targets
            .lines(&crate::filter::parse(""), crate::targets::Page::Caches);
        assert_eq!(v.lines.len(), own.len());
        assert!(matches!(
            v.lines[0],
            LineView::Section {
                section: "projects",
                ..
            }
        ));
        assert_eq!(rows(&v), 2);
        assert_eq!((v.items, v.shown, v.more), (2, 2, 0));
        assert!(v.disk > 0);
    }

    #[test]
    fn only_the_page_shown_is_sent() {
        let (_d, _home, mut b) = caches();
        let snap = b.snapshot();
        assert_eq!(snap.screen, "caches");
        assert!(snap.list.is_some() && snap.explorer.rows.is_empty());
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        let snap = b.snapshot();
        assert!(snap.list.is_none() && !snap.explorer.rows.is_empty());
    }

    #[test]
    fn a_line_id_survives_a_rebuild_and_a_resort() {
        let (_d, home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        b.session.rebuild_targets();
        b.handle(Command::SetSort { by: SortKey::Name }).unwrap();
        settle(&mut b);
        mark(&mut b, "caches", &id).unwrap();
        assert_eq!(
            b.session.marks.keys().collect::<Vec<_>>(),
            [&home.join("web/node_modules")]
        );
    }

    #[test]
    fn an_unknown_or_other_page_id_is_refused() {
        let (_d, _home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        assert_eq!(mark(&mut b, "caches", "x"), Err(CommandError::UnknownRow));
        assert_eq!(mark(&mut b, "explorer", &id), Err(CommandError::WrongPage));
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        settle(&mut b);
        assert_eq!(mark(&mut b, "runtimes", &id), Err(CommandError::UnknownRow));
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn marking_a_row_a_group_and_a_section() {
        let (_d, _home, mut b) = caches();
        let v = view(&mut b);
        mark(&mut b, "caches", &id_of_row(&v, "web")).unwrap();
        assert_eq!(b.session.marks.len(), 1);
        mark(&mut b, "caches", &id_of_row(&v, "web")).unwrap();
        mark(&mut b, "caches", &id_of_group(&v, "proj")).unwrap();
        assert_eq!(b.session.marks.len(), 1);
        mark(&mut b, "caches", &section_id(&v)).unwrap();
        assert_eq!(b.session.marks.len(), 2);
        let snap = b.snapshot();
        assert_eq!(snap.tray.marked, 2);
        assert!(matches!(
            snap.list.unwrap().lines[0],
            LineView::Section { marked: 2, .. }
        ));
    }

    #[test]
    fn folding_says_the_state_wanted() {
        let (_d, _home, mut b) = caches();
        let id = id_of_group(&view(&mut b), "web");
        for _ in 0..2 {
            b.handle(Command::SetFold {
                id: id.clone(),
                open: false,
            })
            .unwrap();
        }
        assert_eq!(rows(&view(&mut b)), 1);
        b.handle(Command::FoldAll { open: false }).unwrap();
        assert_eq!(rows(&view(&mut b)), 0);
        b.handle(Command::FoldAll { open: true }).unwrap();
        assert_eq!(rows(&view(&mut b)), 2);
        let section = section_id(&view(&mut b));
        assert!(matches!(
            b.handle(Command::SetFold {
                id: section,
                open: false
            }),
            Err(CommandError::Refused(_))
        ));
    }

    #[test]
    fn the_filter_runs_here_highlights_and_clears_on_another_page() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::SetFilter { text: "web".into() }).unwrap();
        let v = view(&mut b);
        assert_eq!((v.shown, v.items, v.filter.as_str()), (1, 2, "web"));
        assert!(v.lines.iter().any(
            |l| matches!(l, LineView::Group { title, hits, .. } if {
                let marked: String = hits.iter().filter_map(|i| title.chars().nth(*i)).collect();
                marked == "web"
            })
        ));
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        assert_eq!(view(&mut b).filter, "");
    }

    fn two_parts(b: &mut Bridge, home: &Path) -> ListView {
        let mut project = group("~/web", None, vec![folder_row(&home.join("web"))]);
        project.section = SectionKind::Projects;
        let tool = group("npm", None, vec![folder_row(&home.join("npm"))]);
        hand_made(b, vec![project, tool])
    }

    fn titles(v: &ListView) -> Vec<&str> {
        v.lines
            .iter()
            .filter_map(|l| match l {
                LineView::Group { title, .. } => Some(title.as_str()),
                _ => None,
            })
            .collect()
    }

    fn set_tab(b: &mut Bridge, tab: &str) -> Result<(), CommandError> {
        b.handle(Command::SetTab { tab: tab.into() }).map(|_| ())
    }

    #[test]
    fn caches_is_split_into_projects_and_tools() {
        let (_d, home, mut b) = caches();
        let v = two_parts(&mut b, &home);
        let tabs: Vec<_> = v.tabs.iter().map(|t| (t.key, t.title, t.items)).collect();
        assert_eq!(
            tabs,
            [
                ("projects", "Projects", 1),
                ("tools", "Tools & caches", 1),
                ("installers", "Installers", 0),
                ("temp", "Temporary files", 0),
                ("logs", "Logs & reports", 0)
            ]
        );
        assert_eq!(v.tab, Some("projects"));
        assert_eq!(titles(&v), ["~/web"]);
        assert_eq!((v.graph.len(), v.items, v.shown, v.disk), (1, 1, 1, 4096));
        set_tab(&mut b, "tools").unwrap();
        let v = view(&mut b);
        assert_eq!((v.tab, titles(&v)), (Some("tools"), vec!["npm"]));
        assert_eq!(v.graph[0].label, "npm");
        for bad in ["", "apps", "nope"] {
            assert!(set_tab(&mut b, bad).is_err(), "{bad:?}");
        }
        assert_eq!(view(&mut b).tab, Some("tools"));
    }

    #[test]
    fn a_mark_in_the_other_tab_is_counted_on_it() {
        let (_d, home, mut b) = caches();
        let v = two_parts(&mut b, &home);
        mark(&mut b, "caches", &id_of_row(&v, "web")).unwrap();
        set_tab(&mut b, "tools").unwrap();
        let v = view(&mut b);
        assert_eq!(
            v.tabs.iter().map(|t| t.marked).collect::<Vec<_>>(),
            [1, 0, 0, 0, 0]
        );
    }

    #[test]
    fn a_tab_with_nothing_says_where_to_look() {
        let (_d, home, mut b) = caches();
        two_parts(&mut b, &home);
        b.handle(Command::SetFilter { text: "npm".into() }).unwrap();
        let v = view(&mut b);
        assert_eq!(v.empty.as_deref(), Some("(nothing matches the filter)"));
        assert_eq!(
            v.tabs.iter().map(|t| t.items).collect::<Vec<_>>(),
            [0, 1, 0, 0, 0]
        );
    }

    #[test]
    fn only_caches_has_tabs() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        let v = view(&mut b);
        assert!(v.tabs.is_empty() && v.tab.is_none());
        assert_eq!(set_tab(&mut b, "tools"), Err(CommandError::WrongPage));
    }

    #[test]
    fn uninstall_has_an_updates_tab() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Uninstall,
        })
        .unwrap();
        set_tab(&mut b, "updates").unwrap();
        let v = view(&mut b);
        let tabs: Vec<_> = v.tabs.iter().map(|t| t.key).collect();
        assert_eq!((tabs, v.tab), (vec!["apps", "updates"], Some("updates")));
        // No fetcher was set, as with --offline.
        assert!(v.empty.unwrap().contains("--offline"));
        b.handle(Command::CheckUpdates).unwrap();
        assert!(b.session.dialog.is_none());
        // The other page keeps its own tab.
        b.handle(Command::Show {
            page: PageName::Caches,
        })
        .unwrap();
        assert_eq!(view(&mut b).tab, Some("projects"));
        assert_eq!(
            b.handle(Command::CheckUpdates),
            Err(CommandError::WrongPage)
        );
    }

    #[test]
    fn show_in_explorer_offers_the_way_back_and_the_list_is_as_it_was() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::SetFilter { text: "web".into() }).unwrap();
        let id = id_of_row(&view(&mut b), "web");
        inspect(&mut b, &id);
        assert!(view(&mut b).detail.is_some());
        b.handle(Command::ShowInExplorer { id: id.clone() })
            .unwrap();
        assert_eq!(b.snapshot().explorer.back, Some("caches"));
        // Moving about in the Explorer keeps the way back, and its own filter.
        assert_eq!(b.snapshot().explorer.filter, "");
        b.handle(Command::Up).unwrap();
        assert_eq!(b.snapshot().explorer.back, Some("caches"));
        b.handle(Command::Show {
            page: PageName::Caches,
        })
        .unwrap();
        let v = view(&mut b);
        assert_eq!(v.filter, "web");
        assert_eq!(v.detail.map(|d| d.id), Some(id));
        // Back by hand: the offer is gone.
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        assert_eq!(b.snapshot().explorer.back, None);
    }

    #[test]
    fn only_a_row_inside_the_scan_can_be_shown() {
        let (_d, home, mut b) = caches();
        settle(&mut b);
        let mut g = group(
            "g",
            None,
            vec![
                folder_row(&home.join("web")),
                folder_row(Path::new("/Applications/Toy.app")),
            ],
        );
        g.section = SectionKind::Projects;
        let v = hand_made(&mut b, vec![g]);
        let flags: Vec<bool> = v
            .lines
            .iter()
            .filter_map(|l| match l {
                LineView::Row { can_show, .. } => Some(*can_show),
                _ => None,
            })
            .collect();
        assert_eq!(flags.iter().filter(|f| **f).count(), 1, "{:?}", v.lines);
        assert_eq!(flags.len(), 2);
    }

    #[test]
    fn another_page_takes_the_way_back_away() {
        let (_d, _home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        b.handle(Command::ShowInExplorer { id }).unwrap();
        for page in [PageName::Tobedeleted, PageName::Explorer] {
            b.handle(Command::Show { page }).unwrap();
        }
        assert_eq!(b.snapshot().explorer.back, None);
    }

    #[test]
    fn uninstall_lists_sandbox_apps() {
        let (d, home, mut s) = session(&[
            "Library/Application Support/com.example.toy/data",
            "Library/Caches/com.example.toy/c",
        ]);
        let apps = d.path().canonicalize().unwrap().join("Applications");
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
        s.runner = Arc::new(FakeRunner::new(&[]));
        s.set_app_roots(vec![apps.clone()], apps.with_file_name("lib"));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Uninstall,
        })
        .unwrap();
        // Synced too: a list built mid-scan may not have the app yet.
        let start = std::time::Instant::now();
        while b.session.apps_looking() || !b.session.targets_synced {
            assert!(start.elapsed() < WAIT, "the app list did not arrive");
            b.snapshot();
            std::thread::sleep(Duration::from_millis(5));
        }
        settle(&mut b);
        let v = view(&mut b);
        mark(&mut b, "uninstall", &id_of_group(&v, "Toy")).unwrap();
        for part in ["Application Support", "Caches"] {
            let folder = home.join("Library").join(part).join("com.example.toy");
            assert!(
                b.session.marks.contains_key(&folder),
                "{part}: {:?}",
                v.lines
            );
        }
        assert!(home.join("Library/Caches/com.example.toy/c").exists());
    }

    fn command_row(path: &Path, id: &str) -> TRow {
        let mut t = folder_row(path);
        t.kind = RowKind::Command {
            id: id.into(),
            spec: crate::catalog::CommandSpec::new("/opt/x/tool", &["remove"]),
            notes: Default::default(),
        };
        t
    }

    #[test]
    fn a_marked_node_version_refuses_its_packages_with_a_notice() {
        let (_d, home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        settle(&mut b);
        let one = |title: &str, section, id: &str| {
            let mut g = group(title, None, vec![command_row(&home.join(title), id)]);
            g.section = section;
            g
        };
        let v = hand_made(
            &mut b,
            vec![
                one("version", SectionKind::NodeVersions, "node:fnm:22.0.0"),
                one(
                    "package",
                    SectionKind::NodeGlobals,
                    "node-global:fnm:22.0.0:pnpm",
                ),
            ],
        );
        mark(&mut b, "runtimes", &id_of_row(&v, "version")).unwrap();
        mark(&mut b, "runtimes", &id_of_row(&v, "package")).unwrap();
        let notice = b.snapshot().notice.expect("a notice");
        assert!(notice.contains("removed with its Node version"), "{notice}");
        assert_eq!(b.session.tool_marks.len(), 1);
    }

    #[test]
    fn a_running_app_cannot_be_marked() {
        let (_d, home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Uninstall,
        })
        .unwrap();
        settle(&mut b);
        let mut row = folder_row(&home.join("web"));
        row.locked = Some("Toy is running".into());
        let mut g = group("Toy", None, vec![row]);
        g.section = SectionKind::Apps;
        g.running = true;
        let v = hand_made(&mut b, vec![g]);
        mark(&mut b, "uninstall", &id_of_row(&v, "Toy")).unwrap();
        let snap = b.snapshot();
        assert_eq!(snap.notice.as_deref(), Some("Toy is running"));
        assert_eq!(snap.tray.marked, 0);
        assert!(snap.list.unwrap().lines.iter().any(|l| matches!(
            l,
            LineView::Row {
                locked: Some(l),
                ..
            } if l == "running"
        )));
    }

    #[test]
    fn tier_word_is_in_the_snapshot_for_both_front_ends() {
        use crate::catalog::appfiles::Tier;
        let (_d, home, mut b) = caches();
        let mut likely = folder_row(&home.join("a"));
        likely.kept = true;
        likely.tier = Tier::Likely;
        let mut by_name = folder_row(&home.join("b"));
        by_name.kept = true;
        by_name.tier = Tier::ByName;
        let certain = folder_row(&home.join("c"));
        let mut g = group("App", None, vec![likely, by_name, certain]);
        g.section = SectionKind::Projects;
        let v = hand_made(&mut b, vec![g]);
        let tiers: Vec<Option<&str>> = v
            .lines
            .iter()
            .filter_map(|l| match l {
                LineView::Row { tier, .. } => Some(*tier),
                _ => None,
            })
            .collect();
        assert_eq!(tiers, [Some("likely"), Some("by name"), None]);
    }

    #[test]
    fn a_temp_row_says_who_holds_it() {
        let (_d, home, mut b) = caches();
        let mut row = folder_row(&home.join("web"));
        row.locked = Some("in use by Safari".into());
        row.kept = true;
        let mut g = group("Temporary folder", None, vec![row]);
        g.section = SectionKind::Temp;
        set_tab(&mut b, "temp").unwrap();
        let v = hand_made(&mut b, vec![g]);
        assert_eq!(v.tab, Some("temp"));
        let line = v
            .lines
            .iter()
            .find(|l| matches!(l, LineView::Row { .. }))
            .expect("a row");
        assert!(matches!(
            line,
            LineView::Row { locked: Some(l), kept: true, .. } if l == "in use by Safari"
        ));
        assert!(v.lines.iter().any(|l| matches!(
            l,
            LineView::Section {
                section: "temp",
                title: "TEMPORARY FILES",
                ..
            }
        )));
    }

    #[test]
    fn reversing_keeps_sections_in_place() {
        use crate::targets::Line::{Group as G, Row, Section};
        let r = |group, row| Row { group, row };
        let lines = vec![
            Section(SectionKind::Projects),
            G(0),
            r(0, 0),
            r(0, 1),
            G(1),
            Section(SectionKind::Tools),
            G(2),
            r(2, 0),
        ];
        assert_eq!(
            reversed(lines),
            vec![
                Section(SectionKind::Projects),
                G(1),
                G(0),
                r(0, 1),
                r(0, 0),
                Section(SectionKind::Tools),
                G(2),
                r(2, 0),
            ]
        );
    }

    #[test]
    fn copies_with_one_title_and_a_folder_in_two_groups_get_their_own_ids() {
        let (_d, home, mut b) = caches();
        set_tab(&mut b, "tools").unwrap();
        let shared = home.join("web");
        let v = hand_made(
            &mut b,
            vec![
                group(
                    "App",
                    Some("/Applications/App.app"),
                    vec![folder_row(&shared)],
                ),
                group("App", Some("/Users/x/App.app"), vec![folder_row(&shared)]),
            ],
        );
        let ids: std::collections::HashSet<String> = v
            .lines
            .iter()
            .map(|l| match l {
                LineView::Section { id, .. }
                | LineView::Group { id, .. }
                | LineView::Row { id, .. } => id.clone(),
            })
            .collect();
        assert_eq!(ids.len(), 5);
        let first = id_of_row(&v, "App");
        mark(&mut b, "caches", &first).unwrap();
        let marked = view(&mut b)
            .lines
            .iter()
            .filter(|l| {
                matches!(
                    l,
                    LineView::Row {
                        mark: MarkView::Marked,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(marked, 2);
    }

    #[test]
    fn odd_titles_are_cleaned() {
        let (_d, home, mut b) = caches();
        let v = hand_made(
            &mut b,
            vec![group(
                "a\u{202e}b\nc",
                None,
                vec![folder_row(&home.join("web"))],
            )],
        );
        let json = serde_json::to_string(&v).unwrap();
        assert!(
            !json.contains('\u{202e}') && !json.contains("\\n"),
            "{json}"
        );
    }

    #[test]
    fn an_empty_list_says_why() {
        let (_d, _home, mut s) = session(&["proj/package.json", "proj/node_modules/x/a.js"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Caches,
        })
        .unwrap();
        assert_eq!(view(&mut b).empty.as_deref(), Some("Building the list"));
        settle(&mut b);
        assert_eq!(view(&mut b).empty, None);
        b.handle(Command::SetFilter {
            text: "zzzz".into(),
        })
        .unwrap();
        assert_eq!(
            view(&mut b).empty.as_deref(),
            Some("(nothing matches the filter)")
        );
    }

    #[test]
    fn leftovers_without_spotlight_say_so() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Leftovers,
        })
        .unwrap();
        settle(&mut b);
        b.session.targets.groups.clear();
        b.session.targets.leftovers_note = Some("Spotlight is off".into());
        b.session.targets_synced = true;
        // Hand-made state: keep the apps lookup and the list build out of it.
        b.session.apps_rx = None;
        assert_eq!(
            view(&mut b).empty.as_deref(),
            Some("(nothing is listed: Spotlight is off)")
        );
    }

    #[test]
    fn rescan_picks_up_a_new_file() {
        let (_d, home, s) = session(&["a.txt"]);
        let mut b = Bridge::new(s);
        std::fs::write(home.join("new.txt"), b"x").unwrap();
        b.handle(Command::Rescan { all: false }).unwrap();
        assert!(b.session.scanner.wait_idle(Duration::from_secs(120)));
        let names: Vec<String> = b
            .snapshot()
            .explorer
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert!(names.contains(&"new.txt".to_string()), "{names:?}");
    }

    #[test]
    fn rescan_while_scanning_only_says_so() {
        let (_d, home, s) = session(&["a.txt"]);
        for i in 0..3000 {
            std::fs::create_dir_all(home.join(format!("many/{i}"))).unwrap();
        }
        let mut b = Bridge::new(s);
        b.handle(Command::Rescan { all: true }).unwrap();
        let root = Arc::clone(&b.session.root);
        assert!(!b.session.scanner.is_idle(), "the scan is still running");
        b.handle(Command::Rescan { all: true }).unwrap();
        assert!(Arc::ptr_eq(&root, &b.session.root), "no second scan");
        assert_eq!(
            b.snapshot().notice.as_deref(),
            Some("A scan is still running. Wait for it to finish.")
        );
    }

    #[test]
    fn the_disk_access_warning_reaches_the_page() {
        let (_d, _home, mut b) = caches();
        assert!(!b.snapshot().status.fda_missing);
        b.set_fda_missing(true);
        let status = b.snapshot().status;
        assert!(status.fda_missing && !status.scanning);
        assert_eq!(status.root_note, None);
        assert!(status.tools.is_none() && status.apps.is_none() && status.building.is_none());
    }

    fn inspect(b: &mut Bridge, id: &str) {
        b.handle(Command::Inspect {
            id: Some(id.to_string()),
        })
        .unwrap();
    }

    #[test]
    fn inspecting_a_row_gives_its_details() {
        let (_d, home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        assert_eq!(view(&mut b).detail, None);
        inspect(&mut b, &id);
        let d = view(&mut b).detail.expect("details");
        assert_eq!(
            (d.id.as_str(), d.name.as_str()),
            (id.as_str(), "node_modules")
        );
        assert_eq!(d.path, home.join("web/node_modules").display().to_string());
        assert!(d.can_relate && !d.any_marked);
        assert_eq!(
            (d.mark, d.locked, d.command),
            (MarkView::Unmarked, None, None)
        );
        assert!(
            matches!(d.space, SpaceViewOut::Measured { .. }),
            "{:?}",
            d.space
        );
        b.handle(Command::Inspect { id: None }).unwrap();
        assert_eq!(view(&mut b).detail, None);
    }

    #[test]
    fn details_vanish_with_the_line() {
        let (_d, _home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        inspect(&mut b, &id);
        b.handle(Command::SetFilter {
            text: "proj".into(),
        })
        .unwrap();
        assert_eq!(view(&mut b).detail, None);
        b.handle(Command::SetFilter { text: "".into() }).unwrap();
        assert!(view(&mut b).detail.is_some(), "the line is back");
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        assert_eq!(view(&mut b).detail, None);
        b.handle(Command::Show {
            page: PageName::Caches,
        })
        .unwrap();
        settle(&mut b);
        assert!(view(&mut b).detail.is_some(), "the page kept it");
        b.session.targets.groups.clear();
        b.session.targets_synced = true;
        assert_eq!(view(&mut b).detail, None);
    }

    /// Two projects whose build folders share one cloned file.
    fn cloned() -> (TempDir, PathBuf, Bridge) {
        let (d, home, mut b) = caches();
        crate::testutil::write(&home.join("proj/node_modules/big"), 1 << 20);
        crate::testutil::clone_file(
            &home.join("proj/node_modules/big"),
            &home.join("web/node_modules/big"),
        );
        b.handle(Command::Rescan { all: true }).unwrap();
        assert!(b.session.scanner.wait_idle(Duration::from_secs(120)));
        settle(&mut b);
        (d, home, b)
    }

    fn holders(b: &mut Bridge) -> Vec<HolderView> {
        for _ in 0..24_000 {
            settle(b);
            if let Some(d) = view(b).detail
                && !d.holders.is_empty()
            {
                return d.holders;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no related folders");
    }

    #[test]
    fn holders_arrive_and_mark_related_marks_them() {
        let (_d, home, mut b) = cloned();
        let id = id_of_row(&view(&mut b), "web");
        inspect(&mut b, &id);
        let found = holders(&mut b);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].path.ends_with("proj/node_modules"), "{found:?}");
        assert_eq!(found[0].mark, MarkView::Unmarked);
        b.handle(Command::MarkRelated { id: id.clone() }).unwrap();
        assert_eq!(
            b.session.marks.keys().collect::<Vec<_>>(),
            [
                &home.join("proj/node_modules"),
                &home.join("web/node_modules")
            ]
        );
        assert_eq!(holders(&mut b)[0].mark, MarkView::Marked);
    }

    #[test]
    fn mark_related_is_only_for_caches() {
        let (_d, _home, mut b) = caches();
        b.handle(Command::Show {
            page: PageName::Runtimes,
        })
        .unwrap();
        assert_eq!(
            b.handle(Command::MarkRelated { id: "x".into() })
                .unwrap_err(),
            CommandError::WrongPage
        );
        assert!(b.session.marks.is_empty());
    }

    #[test]
    fn a_row_past_the_cap_is_still_sent_when_it_was_asked_for() {
        let (_d, home, mut b) = caches();
        // more, and bigger, neighbours than the Explorer sends
        for i in 0..=super::super::ROW_CAP {
            std::fs::write(home.join(format!("web/big{i:04}")), vec![0u8; 64 * 1024]).unwrap();
        }
        b.session.rescan_everything().unwrap();
        assert!(
            b.session
                .scanner
                .wait_idle(std::time::Duration::from_secs(120))
        );
        b.stack = vec![Arc::clone(&b.session.root)];
        let id = id_of_row(&view(&mut b), "web");
        b.handle(Command::ShowInExplorer { id }).unwrap();
        let snap = b.snapshot();
        assert_eq!(snap.explorer.rows.len(), super::super::ROW_CAP);
        let key = snap.explorer.focus.expect("focus").key;
        assert!(snap.explorer.rows.iter().any(|r| r.key == key));
    }

    /// Uninstall with one app that has an update, on its Updates tab.
    fn updates() -> (TempDir, Bridge, PathBuf) {
        use crate::catalog::appsdata::{AppGroup, AppsInput};
        use crate::updates::{Source, Status};
        let (d, home, mut s) = session(&["Applications/Foo.app/Contents/x"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        let app = home.join("Applications/Foo.app");
        s.apps_started = true; // the input below stands in for the discovery
        s.apps_input = Some(Arc::new(AppsInput {
            installed: vec![AppGroup {
                app: crate::catalog::apps::AppBundle {
                    path: app.clone(),
                    id: "com.x.foo".into(),
                    name: "Foo".into(),
                    version: "1".into(),
                    executable: app.join("Contents/MacOS/Foo"),
                    owner: "u".into(),
                    last_used: 0,
                },
                parts: vec![crate::catalog::appfiles::AppPart {
                    path: app.clone(),
                    label: "app".into(),
                    shared_vendor: false,
                    outside_home: false,
                    temp: false,
                    locked: None,
                    tier: crate::catalog::appfiles::Tier::Certain,
                    warn: None,
                }],
                managed: None,
            }],
            leftovers: crate::catalog::leftovers::LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }));
        s.updates.rows = Arc::new(vec![crate::session::UpdateRow {
            path: app.clone(),
            name: "Foo".into(),
            from: "1".into(),
            status: Status::Update {
                newest: "2".into(),
                source: Source::Sparkle { notes: None },
            },
            command: None,
        }]);
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Uninstall,
        })
        .unwrap();
        settle(&mut b);
        b.handle(Command::SetTab {
            tab: "updates".into(),
        })
        .unwrap();
        (d, b, app)
    }

    fn update_row(v: &ListView) -> String {
        v.lines
            .iter()
            .find_map(|l| match l {
                LineView::Row { id, app: true, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("an update row with an app")
    }

    #[test]
    fn an_update_row_opens_its_app() {
        let (_d, mut b, app) = updates();
        let id = update_row(&view(&mut b));
        b.handle(Command::OpenApp { id }).unwrap();
        // the fake runner answers no query, so the notice names what was opened
        let wanted = format!("Could not open {}", app.display());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
        while b.session.notice.as_deref() != Some(wanted.as_str()) {
            assert!(std::time::Instant::now() < end, "{:?}", b.session.notice);
            b.session.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn an_update_row_is_shown_in_uninstall_unfolded_and_past_the_filter() {
        let (_d, mut b, _app) = updates();
        let id = update_row(&view(&mut b));
        b.handle(Command::Inspect {
            id: Some(id.clone()),
        })
        .unwrap();
        assert!(view(&mut b).detail.expect("detail").in_uninstall);
        b.handle(Command::SetFilter { text: "Foo".into() }).unwrap();
        b.handle(Command::ShowInUninstall { id }).unwrap();
        let v = view(&mut b);
        assert_eq!(v.tab, Some("apps"));
        assert_eq!(v.filter, "");
        let focus = v.focus.expect("focus");
        let row = v
            .lines
            .iter()
            .find(|l| matches!(l, LineView::Row { id, .. } if *id == focus.key));
        assert!(row.is_some(), "the app's row is listed and open");
        assert_eq!(v.detail.expect("detail").id, focus.key);
    }

    #[test]
    fn show_in_explorer_opens_the_parent_and_names_the_row() {
        let (_d, home, mut b) = caches();
        let id = id_of_row(&view(&mut b), "web");
        b.handle(Command::ShowInExplorer { id }).unwrap();
        let snap = b.snapshot();
        assert_eq!(snap.screen, "explorer");
        assert!(snap.explorer.path.ends_with("web"));
        let row = snap
            .explorer
            .rows
            .iter()
            .find(|r| r.name == "node_modules")
            .unwrap();
        let focus = snap.explorer.focus.expect("focus");
        assert_eq!(focus.key, row.key);
        b.handle(Command::Up).unwrap();
        assert_eq!(b.snapshot().explorer.focus, None);
        assert!(
            home.join("web/node_modules").exists(),
            "nothing was touched"
        );
    }

    #[test]
    fn the_graph_is_the_groups_shown() {
        let (_d, home, mut b) = caches();
        let v = view(&mut b);
        assert_eq!(v.graph.len(), 2);
        let web = v.graph.iter().find(|g| g.label == "web").expect("web");
        assert_eq!(web.id, id_of_group(&v, "web"));
        assert_eq!(
            (web.safety, web.marked, web.selected),
            ("safe", false, false)
        );
        assert!(web.disk > 0 && web.weight == web.disk);
        let row = id_of_row(&v, "web");
        inspect(&mut b, &row);
        mark(&mut b, "caches", &row).unwrap();
        let v = view(&mut b);
        let web = v.graph.iter().find(|g| g.label == "web").expect("web");
        assert!(web.marked && web.selected);
        // A folded group is still shown; a filtered one is not.
        inspect(&mut b, &web.id.clone());
        b.handle(Command::FoldAll { open: false }).unwrap();
        b.handle(Command::SetFilter { text: "web".into() }).unwrap();
        let v = view(&mut b);
        assert_eq!(v.graph.len(), 1);
        assert!(v.graph[0].selected && v.detail.is_none());
        assert!(home.join("web/node_modules").exists());
    }

    #[test]
    fn the_duplicates_page_says_what_it_covers_and_can_search_everything() {
        let (_d, home, mut s) = session(&["w/x.txt", "v/y.txt"]);
        s.runner = Arc::new(FakeRunner::new(&[]));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        b.snapshot();
        let w = b.table.iter().find(|p| p.ends_with("w")).cloned().unwrap();
        b.handle(Command::OpenFolder {
            id: super::super::row_id(&w),
        })
        .unwrap();
        b.handle(Command::FindDuplicates).unwrap();
        settle(&mut b);
        let note = view(&mut b).note.expect("a note");
        assert!(
            note.starts_with("Only copies inside ~/w are compared"),
            "{note}"
        );
        // from the Duplicates page the same command takes the whole scan
        b.handle(Command::FindDuplicates).unwrap();
        settle(&mut b);
        assert_eq!(b.session.dups.root.as_deref(), Some(home.as_path()));
        let note = view(&mut b).note.expect("a note");
        assert!(note.starts_with("The whole scan (~) is compared"), "{note}");
    }

    #[test]
    fn the_duplicates_page_lists_the_copies_and_o_moves_the_kept_one() {
        let (_d, home, mut s) = session(&["w/x.txt"]);
        let data = vec![7u8; crate::dups::MIN_DUPLICATE_BYTES as usize];
        for f in ["w/a", "w/b"] {
            std::fs::write(home.join(f), &data).unwrap();
        }
        s.runner = Arc::new(FakeRunner::new(&[]));
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        b.handle(Command::FindDuplicates).unwrap();
        settle(&mut b);
        let v = view(&mut b);
        assert_eq!(rows(&v), 2);
        let other = v
            .lines
            .iter()
            .filter_map(|l| match l {
                LineView::Row { id, .. } => Some(id.clone()),
                _ => None,
            })
            .nth(1)
            .unwrap();
        b.handle(Command::KeepCopy { id: other }).unwrap();
        let g = &b.session.dups.groups[0];
        assert_eq!(g.keep, 1);
        // The group's header takes every copy but the kept one.
        settle(&mut b);
        let v = view(&mut b);
        let header = v
            .lines
            .iter()
            .find_map(|l| match l {
                LineView::Group { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap();
        b.handle(Command::ToggleMark {
            page: "duplicates".into(),
            id: header,
        })
        .unwrap();
        let marked: Vec<_> = b.session.marks.keys().cloned().collect();
        assert_eq!(marked, [home.join("w/a")]);
    }
}
