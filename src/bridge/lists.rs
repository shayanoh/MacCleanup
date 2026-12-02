//! The four cleanup lists as the page sees them: `Targets::lines` with
//! everything the terminal app draws on each line, named by opaque ids.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;

use super::dialogs::safety_name;
use super::snapshot::{MarkView, clean_name, clean_text};
use super::{Bridge, CommandError};
use crate::session::{ListEmpty, MarkState};
use crate::targets::{Group, Line, LineKey, Page, RowKind, SectionKind, weight};

/// Lines sent per snapshot; the page says how many more there are.
// shortcut: no windowing; add it if a long Uninstall list makes the page stutter.
pub const LINE_CAP: usize = 5000;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ListView {
    pub sort: &'static str,
    pub reversed: bool,
    pub filter: String,
    /// Everything listed on this page, whatever the folds and the filter.
    pub items: usize,
    pub size: u64,
    pub disk: u64,
    /// Item rows among the lines.
    pub shown: usize,
    pub lines: Vec<LineView>,
    /// Lines beyond [`LINE_CAP`].
    pub more: usize,
    /// Why there are no lines, in words.
    pub empty: Option<String>,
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
        /// The cleanup command, for a row that is not a folder move.
        command: Option<String>,
        regen: String,
        mark: MarkView,
        /// `"running"` or `"apple"`: it cannot be marked.
        locked: Option<&'static str>,
        kept: bool,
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
        let shown = lines
            .iter()
            .filter(|l| matches!(l, Line::Row { .. }))
            .count();
        let more = lines.len().saturating_sub(LINE_CAP);
        lines.truncate(LINE_CAP);
        let mut table = HashMap::new();
        let mut views = Vec::with_capacity(lines.len());
        for line in lines {
            let Some(key) = self.session.targets.key_of(line) else {
                continue;
            };
            let id = line_id(&key);
            views.push(match line {
                Line::Section(kind) => self.section_line(id.clone(), kind),
                Line::Group(g) => self.group_line(id.clone(), g, &query),
                Line::Row { group, row } => self.row_line(id.clone(), group, row, &query),
            });
            table.insert(id, key);
        }
        self.line_table = table;
        let empty = views.is_empty().then(|| self.empty_words(page));
        let on_page = || self.groups_of(page);
        Some(ListView {
            sort: self.sort.name(),
            reversed: self.reversed,
            filter: self.filter.clone(),
            items: on_page().map(|g| g.rows.len()).sum(),
            size: on_page().map(Group::size).sum(),
            disk: on_page().map(Group::disk).sum(),
            shown,
            lines: views,
            more,
            empty,
        })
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
        let marked = groups()
            .flat_map(|g| g.rows.iter())
            .filter(|r| self.session.row_mark(r) == MarkState::Marked)
            .count();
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
        let sort = self.sort.column();
        let total: u64 = g.rows.iter().map(|x| weight(sort, &x.row)).sum();
        let queued = r.queued();
        let command = match &t.kind {
            RowKind::Command { spec, .. } => Some(clean_text(&spec.display())),
            RowKind::Folder => None,
        };
        LineView::Row {
            id,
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
            locked: t
                .locked
                .as_ref()
                .map(|_| if g.running { "running" } else { "apple" }),
            kept: t.kept,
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

    pub(crate) fn settle(b: &mut Bridge) {
        for _ in 0..4000 {
            b.snapshot();
            if !b.session.tools_looking() && !b.session.targets_building() {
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
        assert!(b.session.scanner.wait_idle(Duration::from_secs(20)));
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
}
