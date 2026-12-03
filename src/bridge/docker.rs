//! The Docker page as the web page sees it: `DockerView::lines`, one tab per
//! section, the VM disk as a strip, and `docker::describe` for every figure
//! and sentence. Lines are named by a hash of their key.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::Serialize;

use super::dialogs::safety_name;
use super::lists::{GraphGroupView, LINE_CAP};
use super::snapshot::{TrayView, WorkView, clean_text, page_size};
use super::timemachine::{marked_among, marked_note};
use super::{Bridge, CommandError, PageName, SortKey};
use crate::docker::analysis::TRIM_ITEM;
use crate::docker::describe::{self, Detail, RowFrees};
use crate::docker::view::{DKind, DLine, DSection, DSort, DockerView};
use crate::filter::Query;
use crate::fmt::ago;

const TABS: [(&str, &str, DSection); 3] = [
    ("images", "Images", DSection::Images),
    ("volumes", "Volumes", DSection::Volumes),
    ("cache", "Build cache", DSection::BuildCache),
];

/// What the GUI remembers about the Docker page.
pub(super) struct DockerSide {
    view: DockerView,
    /// The first good read has decided what starts open.
    opened: bool,
    tab: DSection,
    /// The key of the line whose details are wanted.
    inspected: Option<String>,
    /// The lines the last snapshot named, by id.
    table: HashMap<String, DLine>,
    /// The keys listed under the band, in order: what it marks in bulk.
    shown: Vec<String>,
}

impl DockerSide {
    pub(super) fn new() -> DockerSide {
        DockerSide {
            view: DockerView::new(&Default::default()),
            opened: false,
            tab: DSection::Images,
            inspected: None,
            table: HashMap::new(),
            shown: Vec::new(),
        }
    }

    pub(super) fn forget_ids(&mut self) {
        self.table.clear();
        self.shown.clear();
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerPageView {
    pub status: DockerStatusView,
    /// The VM disk; not filtered, and absent only when none was found.
    pub strip: Option<StripView>,
    pub tabs: Vec<DockerTabView>,
    pub tab: &'static str,
    /// Absent while the tab has no lines.
    pub band: Option<DockerBandView>,
    pub lines: Vec<DockerLineView>,
    /// Lines beyond [`LINE_CAP`].
    pub more: usize,
    /// Why there are no lines, in words.
    pub empty: Option<String>,
    pub sort: &'static str,
    pub reversed: bool,
    pub filter: String,
    pub graph: Vec<GraphGroupView>,
    pub detail: Option<DockerDetailView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerStatusView {
    /// A read of Docker is running.
    pub reading: Option<WorkView>,
    pub error: Option<String>,
    pub warning: Option<String>,
    pub totals: Option<DockerTotalsView>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerTotalsView {
    pub images: usize,
    pub volumes: usize,
    pub cache: usize,
    pub in_use: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct StripView {
    pub id: String,
    pub text: String,
    /// The most a trim can give back.
    pub up_to: u64,
    pub marked: bool,
    /// It came along with marked removals.
    pub auto: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerTabView {
    pub key: &'static str,
    pub title: &'static str,
    /// By kind, as the terminal's sections count; while filtering, those kept.
    pub items: usize,
    pub size: u64,
    pub marked: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerBandView {
    pub id: String,
    pub title: &'static str,
    pub count: usize,
    pub size: u64,
    pub marked: usize,
    pub frees: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FreesView {
    None,
    Shared,
    Exact { bytes: u64 },
    AtMost { bytes: u64 },
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerLineView {
    pub id: String,
    pub depth: u8,
    /// `"image"`, `"layer"`, `"container"`, `"volume"` or `"cache"`.
    pub kind: &'static str,
    pub name: String,
    pub hits: Vec<usize>,
    pub tags: Vec<&'static str>,
    pub safety: &'static str,
    pub open: Option<bool>,
    pub markable: bool,
    pub marked: bool,
    /// Docker would refuse to remove it (or it is a layer).
    pub refused: bool,
    pub size: Option<u64>,
    pub frees: FreesView,
    pub last_used: String,
    /// `last_used` is worked out from containers.
    pub proxy: bool,
    pub created: String,
    /// Part of the tab, 0..=1, for a top-level item.
    pub share: Option<f64>,
    pub can_look: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DockerDetailView {
    pub id: String,
    pub title: String,
    pub safety: &'static str,
    pub lines: Vec<TextLineView>,
    pub markable: bool,
    pub marked: bool,
    pub refused: bool,
    pub can_look: bool,
    /// Are the containers it needs removed first all marked? `None`: it
    /// needs none.
    pub needed: Option<bool>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TextLineView {
    /// `"heading"`, `"id"`, `"text"`, `"dim"`, `"warn"`, `"good"`, `"bad"`,
    /// `"marked"` or `"blank"`.
    pub tone: &'static str,
    pub text: String,
}

fn line_id(key: &str) -> String {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    format!("d{:016x}", hasher.finish())
}

fn kind_name(kind: DKind) -> &'static str {
    match kind {
        DKind::Section(_) => "section",
        DKind::Image => "image",
        DKind::Layer(_) => "layer",
        DKind::Container => "container",
        DKind::Volume => "volume",
        DKind::Cache => "cache",
        DKind::Trim => "trim",
    }
}

fn can_look(kind: DKind) -> bool {
    matches!(kind, DKind::Image | DKind::Volume)
}

fn sort_name(sort: DSort) -> &'static str {
    match sort {
        DSort::Name => "name",
        DSort::Size => "size",
        DSort::Frees => "frees",
        DSort::LastUsed => "last_used",
        DSort::Created => "created",
    }
}

fn trim_line() -> DLine {
    DLine {
        depth: 1,
        key: TRIM_ITEM.to_string(),
        kind: DKind::Trim,
        open: None,
    }
}

/// Where a section's band is among the lines.
fn band_at(lines: &[DLine], section: DSection) -> Option<usize> {
    lines.iter().position(|l| l.kind == DKind::Section(section))
}

impl Bridge {
    fn docker_lines(&self, query: &Query) -> Vec<DLine> {
        let dock = &self.session.dock;
        match &dock.load {
            Some(l) => {
                self.docker
                    .view
                    .lines(&dock.analysis, &l.loaded.data, &l.loaded.layers, query)
            }
            None => Vec::new(),
        }
    }

    /// The Docker page, if it is shown. Remembers the ids handed out.
    pub(super) fn docker_view(&mut self) -> Option<DockerPageView> {
        if self.page != PageName::Docker || self.browsing() {
            return None;
        }
        if !self.docker.opened && self.session.dock.load.is_some() {
            let (sort, reversed) = (self.docker.view.sort, self.docker.view.reversed);
            self.docker.view = DockerView::new(&self.session.dock.analysis);
            (self.docker.view.sort, self.docker.view.reversed) = (sort, reversed);
            self.docker.opened = true;
        }
        let query = crate::filter::parse(&self.filter);
        let all = self.docker_lines(&query);
        let marked = self.session.docker_marked();
        let tabs = TABS
            .iter()
            .map(|&(key, title, section)| {
                let figures = describe::section_figures(&self.session.dock, &marked, section);
                let items = if query.is_empty() {
                    figures.count
                } else {
                    let kind = match section {
                        DSection::Images => DKind::Image,
                        DSection::Volumes => DKind::Volume,
                        _ => DKind::Cache,
                    };
                    all.iter().filter(|l| l.kind == kind).count()
                };
                DockerTabView {
                    key,
                    title,
                    items,
                    size: figures.size,
                    marked: figures.marked,
                }
            })
            .collect();
        let &(tab, title, section) = TABS
            .iter()
            .find(|(_, _, s)| *s == self.docker.tab)
            .unwrap_or(&TABS[0]);
        let at = band_at(&all, section);
        let mut body: Vec<usize> = at
            .map(|at| {
                (at + 1..all.len())
                    .take_while(|&i| all[i].depth > 0)
                    .collect()
            })
            .unwrap_or_default();
        let more = body.len().saturating_sub(LINE_CAP);
        body.truncate(LINE_CAP);

        let mut table = HashMap::new();
        let band = at.map(|at| {
            let figures = describe::section_figures(&self.session.dock, &marked, section);
            let id = line_id(&all[at].key);
            table.insert(id.clone(), all[at].clone());
            DockerBandView {
                id,
                title,
                count: figures.count,
                size: figures.size,
                marked: figures.marked,
                frees: figures.frees,
            }
        });
        let totals = describe::share_totals(&all, &self.session.dock.analysis);
        let now = crate::fmt::now_secs();
        let lines: Vec<DockerLineView> = body
            .iter()
            .filter_map(|&i| {
                let view = self.docker_line(&all[i], totals[i], &query, now)?;
                table.insert(view.id.clone(), all[i].clone());
                Some(view)
            })
            .collect();
        let graph = at
            .map(|at| describe::graph_lines(&all, &self.session.dock.analysis, at))
            .unwrap_or_default()
            .into_iter()
            .filter(|i| body.contains(i))
            .map(|i| self.docker_graph(&all[i]))
            .collect();
        let strip = self.strip_view();
        if let Some(s) = &strip {
            table.insert(s.id.clone(), trim_line());
        }
        self.docker.shown = body.iter().map(|&i| all[i].key.clone()).collect();
        self.docker.table = table;

        let dock = &self.session.dock;
        let empty = lines.is_empty().then(|| {
            if all.iter().any(|l| l.kind != DKind::Trim && l.depth > 0) {
                if query.is_empty() {
                    "(nothing here)".to_string()
                } else {
                    "(nothing matches the filter)".to_string()
                }
            } else {
                clean_text(&describe::empty_reason(dock, !query.is_empty(), "\u{2026}"))
            }
        });
        let status = DockerStatusView {
            reading: dock
                .job
                .pending
                .then(|| WorkView::of(&dock.work, "reading Docker")),
            error: dock.error.as_ref().map(|e| clean_text(&e.message())),
            warning: dock.warning.as_deref().map(clean_text),
            totals: dock.data().map(|d| DockerTotalsView {
                images: d.images.len(),
                volumes: d.volumes.len(),
                cache: d.cache.len(),
                in_use: d.in_use(),
            }),
        };
        let detail = self.docker_detail(&marked, now);
        Some(DockerPageView {
            status,
            strip,
            tabs,
            tab,
            band,
            lines,
            more,
            empty,
            sort: sort_name(self.docker.view.sort),
            reversed: self.docker.view.reversed,
            filter: self.filter.clone(),
            graph,
            detail,
        })
    }

    fn docker_line(
        &self,
        line: &DLine,
        total: u64,
        query: &Query,
        now: i64,
    ) -> Option<DockerLineView> {
        let row = describe::row_facts(&self.session.dock, line)?;
        Some(DockerLineView {
            id: line_id(&line.key),
            depth: line.depth,
            kind: kind_name(line.kind),
            hits: query.matches(&row.label).unwrap_or_default(),
            // Cleaning keeps one character per character, so the hits fit.
            name: clean_text(&row.label),
            tags: row.tags,
            safety: safety_name(row.safety),
            open: line.open,
            markable: row.markable,
            marked: self.session.tool_marks.contains(&line.key),
            refused: row.refused,
            size: row.size,
            frees: match row.frees {
                RowFrees::None => FreesView::None,
                RowFrees::Shared => FreesView::Shared,
                RowFrees::Exact(bytes) => FreesView::Exact { bytes },
                RowFrees::AtMost(bytes) => FreesView::AtMost { bytes },
            },
            last_used: row
                .last_used
                .map_or_else(|| "-".to_string(), |(t, _)| ago(now, t)),
            proxy: row.last_used.is_some_and(|(t, proxy)| proxy && t > 0),
            created: row.created.map_or_else(|| "-".to_string(), |t| ago(now, t)),
            share: (line.depth == 1)
                .then(|| (row.size.unwrap_or(0) as f64 / total.max(1) as f64).min(1.0)),
            can_look: can_look(line.kind),
        })
    }

    fn docker_graph(&self, line: &DLine) -> GraphGroupView {
        let id = line_id(&line.key);
        let facts = self.session.dock.facts(&line.key);
        let size = facts.map_or(0, |f| f.size);
        GraphGroupView {
            label: describe::row_facts(&self.session.dock, line)
                .map(|r| clean_text(&r.label))
                .unwrap_or_default(),
            size,
            disk: size,
            frees: facts.map(|f| f.frees_alone),
            weight: size,
            safety: facts.map_or("caution", |f| safety_name(describe::safety_of(f))),
            marked: self.session.tool_marks.contains(&line.key),
            selected: self.docker.inspected.as_deref() == Some(line.key.as_str()),
            id,
        }
    }

    /// The selection, with Docker's part apart: space freed inside Docker is
    /// not space freed on the Mac.
    pub(super) fn tray_view(&self) -> TrayView {
        let s = &self.session;
        let marked = s.docker_marked();
        let trim = marked.contains(TRIM_ITEM);
        let docker = marked.len() - usize::from(trim);
        let snaps = marked_among(s, &s.tool_marks);
        TrayView {
            marked: s.marks.len() + s.tool_marks.len(),
            frees: s.joint_frees(),
            up_to: s.tools_up_to(),
            docker,
            docker_frees: (docker > 0).then(|| s.docker_frees()).flatten(),
            trim: trim.then(|| s.dock.facts(TRIM_ITEM).map_or(0, |f| f.frees_alone)),
            snapshots: snaps.as_ref().map_or(0, |m| m.items),
            snapshot_gain: snaps.as_ref().map(|m| match m.measured {
                Some(_) => format!("\u{2265} {}", page_size(m.low)),
                None => "not measured".into(),
            }),
            snapshot_note: snaps.as_ref().map(marked_note),
        }
    }

    fn strip_view(&self) -> Option<StripView> {
        let dock = &self.session.dock;
        let facts = dock.facts(TRIM_ITEM)?;
        Some(StripView {
            id: line_id(TRIM_ITEM),
            text: clean_text(&describe::vm_text(dock.data()?, page_size)?),
            up_to: facts.frees_alone,
            marked: self.session.tool_marks.contains(TRIM_ITEM),
            auto: dock.trim_auto,
        })
    }

    fn docker_detail(
        &self,
        marked: &std::collections::BTreeSet<String>,
        now: i64,
    ) -> Option<DockerDetailView> {
        let id = line_id(self.docker.inspected.as_deref()?);
        // Folded away, filtered out, in another tab or gone: nothing to show.
        let line = self.docker.table.get(&id)?;
        let row = describe::row_facts(&self.session.dock, line)?;
        let mut title = None;
        let mut safety = row.safety;
        let mut lines = Vec::new();
        let dock = &self.session.dock;
        for detail in describe::details(dock, marked, line, now, "\u{b7}", "\u{2026}", page_size) {
            let (tone, text) = match detail {
                Detail::Title { name, safety: s } => {
                    (title, safety) = (Some(name), s);
                    continue;
                }
                // A layer has no title of its own: its first heading is it.
                Detail::Heading(t) if title.is_none() && lines.is_empty() => {
                    title = Some(t);
                    continue;
                }
                Detail::Heading(t) => ("heading", t),
                Detail::Id(t) => ("id", t),
                Detail::Text(t) => ("text", t),
                Detail::Dim(t) => ("dim", t),
                Detail::Warn(t) => ("warn", t),
                Detail::Good(t) => ("good", t),
                Detail::Bad(t) => ("bad", t),
                Detail::Marked(t) => ("marked", t),
                Detail::Needs(names) => (
                    "warn",
                    format!("remove these containers first: {}", names.join(", ")),
                ),
                Detail::SectionHint => continue,
                Detail::Blank => ("blank", String::new()),
            };
            lines.push(TextLineView {
                tone,
                text: clean_text(&text),
            });
        }
        let needed = dock
            .facts(&line.key)
            .filter(|f| !f.needs.is_empty() && f.removable.is_ok())
            .map(|f| f.needs.iter().all(|n| self.session.tool_marks.contains(n)));
        Some(DockerDetailView {
            id,
            title: clean_text(&title.unwrap_or(row.label)),
            safety: safety_name(safety),
            lines,
            markable: row.markable,
            marked: self.session.tool_marks.contains(&line.key),
            refused: row.refused,
            can_look: can_look(line.kind),
            needed,
        })
    }

    /// The line an id names, if the last snapshot handed it out.
    pub(super) fn resolve_docker(&self, id: &str) -> Result<DLine, CommandError> {
        self.docker
            .table
            .get(id)
            .cloned()
            .ok_or(CommandError::UnknownRow)
    }

    pub(super) fn toggle_docker(&mut self, id: &str) -> Result<(), CommandError> {
        let line = self.resolve_docker(id)?;
        // What cannot be marked is said in the session's notice.
        self.session.toggle_docker_line(&line, &self.docker.shown);
        Ok(())
    }

    pub(super) fn mark_needed(&mut self, id: &str, marked: bool) -> Result<(), CommandError> {
        if self.page != PageName::Docker {
            return Err(CommandError::WrongPage);
        }
        let line = self.resolve_docker(id)?;
        self.session.docker_set_needed(&line.key, marked);
        Ok(())
    }

    pub(super) fn fold_docker(&mut self, id: &str, open: bool) -> Result<(), CommandError> {
        let line = self.resolve_docker(id)?;
        if line.open.is_none() {
            return Err(CommandError::Refused("that line does not fold".into()));
        }
        self.docker.view.set_open(&line.key, open);
        Ok(())
    }

    pub(super) fn fold_all_docker(&mut self, open: bool) {
        let query = crate::filter::parse(&self.filter);
        if let Some(l) = &self.session.dock.load {
            let (data, layers) = (&l.loaded.data, &l.loaded.layers);
            self.docker
                .view
                .fold_all(open, &self.session.dock.analysis, data, layers, &query);
        }
    }

    pub(super) fn set_docker_tab(&mut self, key: &str) -> Result<(), CommandError> {
        let Some(&(_, _, section)) = TABS.iter().find(|(k, _, _)| *k == key) else {
            return Err(CommandError::Refused("there is no such tab".into()));
        };
        self.docker.tab = section;
        Ok(())
    }

    pub(super) fn inspect_docker(&mut self, id: Option<&str>) -> Result<(), CommandError> {
        self.docker.inspected = id
            .map(|id| self.resolve_docker(id))
            .transpose()?
            .map(|l| l.key);
        Ok(())
    }

    /// Sort by a column; again on the same one reverses.
    pub(super) fn sort_docker(&mut self, by: SortKey) -> Result<(), CommandError> {
        let sort = match by {
            SortKey::Name => DSort::Name,
            SortKey::Size => DSort::Size,
            SortKey::Frees => DSort::Frees,
            SortKey::LastUsed => DSort::LastUsed,
            SortKey::Created => DSort::Created,
            SortKey::Disk | SortKey::Modified => {
                return Err(CommandError::Refused("this page has no such column".into()));
            }
        };
        let view = &mut self.docker.view;
        view.reversed = sort == view.sort && !view.reversed;
        view.sort = sort;
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use tempfile::TempDir;

    use super::*;
    use crate::bridge::{Bridge, Command, CommandError, DialogBody, Outcome, PageName, SortKey};
    use crate::catalog::command::FakeRunner;
    use crate::docker::analysis::TRIM_ITEM;
    use crate::testutil::session;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../../tests/fixtures/docker/", $name))
        };
    }

    pub(in crate::bridge) const CONTEXT: &str = fixture!("context_inspect.json");

    fn healthy() -> Arc<FakeRunner> {
        Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", CONTEXT),
            ("/_ping", "OK"),
            ("/system/df", fixture!("system_df.json")),
            ("/containers/json?all=1", fixture!("containers.json")),
            (
                "/containers/c0ffee1/json",
                fixture!("container_inspect.json"),
            ),
            ("/images/sha256:aaa1/history", fixture!("history.json")),
            ("/images/sha256:aaa1/json", fixture!("inspect_image.json")),
        ]))
    }

    fn wait(b: &mut Bridge) {
        for _ in 0..4000 {
            b.snapshot();
            if !b.session.dock.job.pending && !b.session.dock.stale {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("docker read did not finish");
    }

    /// A bridge on the Docker page, everything read, with a VM disk file.
    pub(in crate::bridge) fn docker_with(runner: Arc<FakeRunner>) -> (TempDir, Bridge) {
        let (d, home, mut s) = session(&["a.txt"]);
        let raw = home.join("Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw");
        std::fs::create_dir_all(raw.parent().unwrap()).unwrap();
        std::fs::write(raw, vec![1u8; 8192]).unwrap();
        s.runner = runner;
        let mut b = Bridge::new(s);
        b.handle(Command::Show {
            page: PageName::Docker,
        })
        .unwrap();
        wait(&mut b);
        (d, b)
    }

    fn docker() -> (TempDir, Bridge) {
        docker_with(healthy())
    }

    pub(in crate::bridge) fn view(b: &mut Bridge) -> DockerPageView {
        b.snapshot().docker.expect("the Docker page")
    }

    fn tab(b: &mut Bridge, key: &str) -> DockerPageView {
        b.handle(Command::SetTab { tab: key.into() }).unwrap();
        view(b)
    }

    pub(in crate::bridge) fn id_of(v: &DockerPageView, name: &str) -> String {
        v.lines
            .iter()
            .find(|l| l.name == name)
            .unwrap_or_else(|| panic!("no line {name}: {:?}", names(v)))
            .id
            .clone()
    }

    fn names(v: &DockerPageView) -> Vec<&str> {
        v.lines.iter().map(|l| l.name.as_str()).collect()
    }

    fn mark(b: &mut Bridge, id: &str) -> Result<(), CommandError> {
        b.handle(Command::ToggleMark {
            page: "docker".into(),
            id: id.into(),
        })
        .map(|_| ())
    }

    fn marks(b: &Bridge) -> Vec<&str> {
        b.session.tool_marks.iter().map(String::as_str).collect()
    }

    #[test]
    fn tabs_list_what_docker_view_lists() {
        let (_d, mut b) = docker();
        let load = b.session.dock.load.clone().unwrap();
        let all = crate::docker::view::DockerView::new(&b.session.dock.analysis).lines(
            &b.session.dock.analysis,
            &load.loaded.data,
            &load.loaded.layers,
            &crate::filter::parse(""),
        );
        for (key, section) in [
            ("images", "section:images"),
            ("volumes", "section:volumes"),
            ("cache", "section:cache"),
        ] {
            let want: Vec<String> = all
                .iter()
                .skip_while(|l| l.key != section)
                .skip(1)
                .take_while(|l| l.depth > 0)
                .map(|l| line_id(&l.key))
                .collect();
            let v = tab(&mut b, key);
            assert_eq!(v.tab, key);
            assert!(!want.is_empty(), "{key}");
            let got: Vec<String> = v.lines.iter().map(|l| l.id.clone()).collect();
            assert_eq!(got, want, "{key}");
        }
        assert!(matches!(
            b.handle(Command::SetTab { tab: "vm".into() }),
            Err(CommandError::Refused(_))
        ));
    }

    #[test]
    fn tab_and_band_figures_count_by_kind() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let volumes = b.session.dock.data().unwrap().volumes.len();
        let listed = tab(&mut b, "volumes");
        assert_eq!(v.tabs[1].items, volumes, "held volumes count too");
        assert!(listed.lines.len() < volumes, "{:?}", names(&listed));
        assert_eq!(listed.band.unwrap().count, volumes);
    }

    #[test]
    fn unknown_and_other_page_ids_are_refused() {
        let (_d, mut b) = docker();
        let image = view(&mut b).lines[0].id.clone();
        assert_eq!(mark(&mut b, "nope"), Err(CommandError::UnknownRow));
        assert_eq!(
            b.handle(Command::ToggleMark {
                page: "caches".into(),
                id: image.clone(),
            }),
            Err(CommandError::WrongPage)
        );
        tab(&mut b, "volumes");
        assert_eq!(mark(&mut b, &image), Err(CommandError::UnknownRow));
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        assert!(b.snapshot().docker.is_none());
        assert!(mark(&mut b, &image).is_err());
        assert!(b.session.tool_marks.is_empty());
    }

    #[test]
    fn an_id_survives_a_reload_and_a_gone_one_is_refused() {
        let (_d, mut b) = docker();
        let id = id_of(&view(&mut b), "old");
        b.handle(Command::Inspect {
            id: Some(id.clone()),
        })
        .unwrap();
        b.handle(Command::Rescan { all: false }).unwrap();
        wait(&mut b);
        let v = view(&mut b);
        assert_eq!(id_of(&v, "old"), id);
        assert_eq!(v.detail.map(|d| d.id), Some(id.clone()));
        mark(&mut b, &id).unwrap();
        // Docker lost everything: the old id names nothing and no mark stays.
        b.session.runner = Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", CONTEXT),
            ("/_ping", "OK"),
            (
                "/system/df",
                r#"{"LayersSize":0,"Images":[],"Volumes":[],"BuildCache":[]}"#,
            ),
            ("/containers/json?all=1", "[]"),
        ]));
        b.handle(Command::Rescan { all: false }).unwrap();
        wait(&mut b);
        let v = view(&mut b);
        assert!(v.lines.is_empty() && v.detail.is_none());
        assert!(!marks(&b).contains(&"container:c0ffee2"), "{:?}", marks(&b));
        assert_eq!(mark(&mut b, &id), Err(CommandError::UnknownRow));
    }

    #[test]
    fn a_band_marks_only_the_bulk_safe_and_volumes_refuse() {
        let (_d, mut b) = docker();
        let band = tab(&mut b, "cache").band.unwrap();
        mark(&mut b, &band.id).unwrap();
        assert_eq!(marks(&b), ["cache:child1", "cache:root1", TRIM_ITEM]);
        assert_eq!(view(&mut b).band.unwrap().marked, 2);
        mark(&mut b, &band.id).unwrap();
        assert!(marks(&b).is_empty(), "again unmarks");
        let band = tab(&mut b, "volumes").band.unwrap();
        mark(&mut b, &band.id).unwrap();
        assert!(marks(&b).is_empty());
        assert!(
            b.session
                .notice
                .as_deref()
                .unwrap()
                .contains("one at a time")
        );
    }

    #[test]
    fn a_layer_and_a_running_containers_image_refuse_with_the_reason() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let image = id_of(&v, "web:latest");
        assert!(v.lines.iter().find(|l| l.id == image).unwrap().refused);
        mark(&mut b, &image).unwrap();
        assert!(b.session.notice.as_deref().unwrap().contains("web-1"));
        b.handle(Command::SetFold {
            id: image,
            open: true,
        })
        .unwrap();
        let v = view(&mut b);
        let layer = v.lines.iter().find(|l| l.kind == "layer").unwrap().clone();
        assert!(!layer.markable && !layer.can_look && layer.open.is_none());
        mark(&mut b, &layer.id).unwrap();
        assert!(b.session.notice.as_deref().unwrap().contains("layer"));
        assert!(b.session.tool_marks.is_empty());
        assert!(matches!(
            b.handle(Command::SetFold {
                id: layer.id,
                open: true
            }),
            Err(CommandError::Refused(_))
        ));
    }

    #[test]
    fn the_strip_stays_under_any_filter() {
        let (_d, mut b) = docker();
        b.handle(Command::SetFilter {
            text: "zzzznothing".into(),
        })
        .unwrap();
        let v = view(&mut b);
        assert!(v.lines.is_empty() && v.band.is_none());
        assert_eq!(v.empty.as_deref(), Some("(nothing matches the filter)"));
        assert!(v.tabs.iter().all(|t| t.items == 0), "{:?}", v.tabs);
        let strip = v.strip.expect("the strip is not filtered");
        assert!(!strip.marked && strip.text.starts_with("VM disk"));
        mark(&mut b, &strip.id).unwrap();
        assert!(view(&mut b).strip.unwrap().marked);
    }

    #[test]
    fn the_trim_comes_along_and_a_no_is_kept() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let strip = v.strip.clone().unwrap().id;
        let old = id_of(&v, "old");
        mark(&mut b, &old).unwrap();
        let s = view(&mut b).strip.unwrap();
        assert!(s.marked && s.auto);
        mark(&mut b, &strip).unwrap();
        let v = tab(&mut b, "cache");
        mark(&mut b, &v.lines.iter().find(|l| !l.refused).unwrap().id).unwrap();
        let s = view(&mut b).strip.unwrap();
        assert!(!s.marked && !s.auto, "the no is kept");
    }

    #[test]
    fn mark_needed_twice_is_one_mark() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let image = v
            .lines
            .iter()
            .find(|l| l.kind == "image" && !l.refused)
            .expect("the dangling image")
            .id
            .clone();
        let needed = |b: &mut Bridge, marked| {
            b.handle(Command::MarkNeeded {
                id: image.clone(),
                marked,
            })
            .unwrap();
        };
        b.handle(Command::Inspect {
            id: Some(image.clone()),
        })
        .unwrap();
        assert_eq!(view(&mut b).detail.unwrap().needed, Some(false));
        needed(&mut b, true);
        needed(&mut b, true);
        assert_eq!(marks(&b), ["container:c0ffee2"]);
        assert_eq!(view(&mut b).detail.unwrap().needed, Some(true));
        needed(&mut b, false);
        needed(&mut b, false);
        assert!(marks(&b).is_empty());
    }

    #[test]
    fn folds_and_sort_are_dockers_own() {
        let (_d, mut b) = docker();
        let open = view(&mut b).lines.len();
        b.handle(Command::FoldAll { open: false }).unwrap();
        let folded = view(&mut b).lines.len();
        assert!(folded < open, "{folded} < {open}");
        b.handle(Command::FoldAll { open: true }).unwrap();
        assert!(view(&mut b).lines.len() > folded);
        b.handle(Command::FoldAll { open: false }).unwrap();
        let first = view(&mut b);
        assert_eq!((first.sort, first.reversed), ("size", false));
        let by = |b: &mut Bridge, by| b.handle(Command::SetSort { by });
        by(&mut b, SortKey::Size).unwrap();
        let turned = view(&mut b);
        assert!(turned.reversed);
        let mut want: Vec<&str> = names(&first);
        want.reverse();
        assert_eq!(names(&turned), want);
        by(&mut b, SortKey::LastUsed).unwrap();
        let v = view(&mut b);
        assert_eq!((v.sort, v.reversed), ("last_used", false));
        assert!(matches!(
            by(&mut b, SortKey::Disk),
            Err(CommandError::Refused(_))
        ));
        b.handle(Command::Show {
            page: PageName::Explorer,
        })
        .unwrap();
        assert!(matches!(
            by(&mut b, SortKey::Created),
            Err(CommandError::Refused(_))
        ));
    }

    #[test]
    fn leaving_and_coming_back_keeps_tab_filter_folds_and_inspected_line() {
        let (_d, mut b) = docker();
        let v = tab(&mut b, "cache");
        let id = v.lines[0].id.clone();
        b.handle(Command::SetFilter { text: "a".into() }).unwrap();
        view(&mut b);
        b.handle(Command::Inspect {
            id: Some(id.clone()),
        })
        .unwrap();
        for page in [PageName::Explorer, PageName::Docker] {
            b.handle(Command::Show { page }).unwrap();
        }
        wait(&mut b);
        let v = view(&mut b);
        assert_eq!((v.tab, v.filter.as_str()), ("cache", "a"));
        assert_eq!(v.detail.map(|d| d.id), Some(id));
    }

    #[test]
    fn columns_graph_and_details_come_from_the_shared_description() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let old = v.lines.iter().find(|l| l.name == "old").unwrap();
        assert_eq!((old.kind, old.size, old.share), ("container", None, None));
        assert_eq!(old.frees, FreesView::None);
        assert!(old.tags.contains(&"stopped"), "{:?}", old.tags);
        let web = v.lines.iter().find(|l| l.name == "web:latest").unwrap();
        assert!(web.can_look && web.size.is_some() && web.share.is_some());
        assert!(v.graph.iter().any(|g| g.id == web.id && g.disk > 0));
        assert!(v.graph.iter().all(|g| v.lines.iter().any(|l| l.id == g.id)));
        let id = web.id.clone();
        b.handle(Command::Inspect { id: Some(id) }).unwrap();
        let d = view(&mut b).detail.unwrap();
        assert_eq!(d.title, "web:latest");
        assert!(d.can_look && d.needed.is_none());
        assert!(d.lines.iter().any(|l| l.tone == "bad"), "{:?}", d.lines);
        let totals = view(&mut b).status.totals.unwrap();
        assert!(totals.images > 0 && totals.in_use > 0);
    }

    #[test]
    fn docker_not_running_gives_the_reason_and_no_lines() {
        let (_d, mut b) = docker_with(Arc::new(
            FakeRunner::new(&["docker"]).answering(&[("context inspect", CONTEXT)]),
        ));
        let v = view(&mut b);
        assert!(v.lines.is_empty() && v.band.is_none() && v.strip.is_none());
        let why = v.status.error.expect("a reason");
        assert_eq!(v.empty, Some(why));
        assert!(v.status.totals.is_none());
    }

    #[test]
    fn docker_stopping_while_the_page_is_open_leaves_nothing_to_mark() {
        let (_d, mut b) = docker();
        let old = id_of(&view(&mut b), "old");
        b.session.runner =
            Arc::new(FakeRunner::new(&["docker"]).answering(&[("context inspect", CONTEXT)]));
        b.session.reload_docker();
        for _ in 0..4000 {
            b.session.poll_docker();
            if b.session.dock.error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // The page still shows the old list: its ids must name nothing now.
        let _ = mark(&mut b, &old);
        assert!(marks(&b).is_empty(), "{:?}", marks(&b));
        let v = view(&mut b);
        assert!(v.status.error.is_some());
        assert!(v.lines.is_empty() && v.strip.is_none() && v.detail.is_none());
        assert_eq!(mark(&mut b, &old), Err(CommandError::UnknownRow));
    }

    #[test]
    fn a_mark_made_before_docker_stopped_runs_nothing() {
        let (_d, mut b) = docker();
        let old = id_of(&view(&mut b), "old");
        mark(&mut b, &old).unwrap();
        b.session.runner =
            Arc::new(FakeRunner::new(&["docker"]).answering(&[("context inspect", CONTEXT)]));
        b.session.reload_docker();
        for _ in 0..4000 {
            b.session.poll_docker();
            if b.session.dock.error.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = b.handle(Command::OpenReview);
        if let Some(DialogBody::Review(r)) = b.snapshot().dialog.map(|d| d.body) {
            assert!(r.commands.is_empty(), "{:?}", r.commands);
        }
    }

    fn finish(b: &mut Bridge) -> DialogBody {
        for _ in 0..4000 {
            if let Some(d) = b.snapshot().dialog
                && matches!(d.body, DialogBody::Finish { .. })
            {
                return d.body;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the commands did not finish");
    }

    #[test]
    fn docker_marks_show_their_own_figure_in_the_tray() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let strip = v.strip.clone().unwrap();
        mark(&mut b, &strip.id).unwrap();
        let tray = b.snapshot().tray;
        assert_eq!((tray.docker, tray.docker_frees), (0, None));
        assert_eq!(tray.trim, Some(strip.up_to));
        mark(&mut b, &id_of(&v, "old")).unwrap();
        let tray = b.snapshot().tray;
        assert_eq!((tray.marked, tray.docker), (2, 1));
        assert_eq!(tray.docker_frees, b.session.docker_frees());
        for _ in 0..2000 {
            if b.snapshot().tray.frees == Some(0) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!(
            "Docker space was counted as the Mac's: {:?}",
            b.snapshot().tray
        );
    }

    #[test]
    fn a_docker_only_review_says_what_it_frees_inside_docker() {
        let (_d, mut b) = docker();
        let old = id_of(&view(&mut b), "old");
        mark(&mut b, &old).unwrap();
        b.handle(Command::OpenReview).unwrap();
        let Some(DialogBody::Review(r)) = b.snapshot().dialog.map(|d| d.body) else {
            panic!("no review");
        };
        let docker = r.docker.expect("a Docker figure");
        assert_eq!((docker.items, docker.only), (1, true));
        assert_eq!(docker.frees, b.session.docker_frees());
        assert!(docker.trim.is_some() && r.problems.is_empty());
    }

    #[test]
    fn snapshots_beside_docker_add_nothing_for_the_mac() {
        let (_d, mut b) = docker();
        let old = id_of(&view(&mut b), "old");
        mark(&mut b, &old).unwrap();
        let taken = crate::snapshots::Snapshot {
            name: "com.apple.TimeMachine.2026-11-06-020608.local".into(),
            date: Some("2026-11-06-020608".into()),
        };
        b.session.tool_marks.insert(taken.id().unwrap());
        b.session.snaps.items.push(taken);
        b.handle(Command::OpenReview).unwrap();
        let Some(DialogBody::Review(r)) = b.snapshot().dialog.map(|d| d.body) else {
            panic!("no review");
        };
        assert!(r.docker.expect("a Docker figure").only);
        assert!(!r.snapshots.expect("a snapshot figure").only);
    }

    #[test]
    fn a_review_with_a_blocker_asks_nothing() {
        let (_d, mut b) = docker();
        let v = view(&mut b);
        let image = v
            .lines
            .iter()
            .find(|l| l.kind == "image" && !l.refused)
            .unwrap()
            .id
            .clone();
        mark(&mut b, &image).unwrap();
        b.handle(Command::OpenReview).unwrap();
        let d = b.snapshot().dialog.unwrap();
        let DialogBody::Review(r) = &d.body else {
            panic!("no review");
        };
        assert!(r.problems[0].contains("old"), "{:?}", r.problems);
        assert!(!r.problems[0].contains("m marks"), "no terminal key");
        b.handle(Command::CommandsShown { dialog: d.id }).unwrap();
        for command in [
            Command::Confirm { dialog: d.id },
            Command::ToIrreversible { dialog: d.id },
        ] {
            let refused = b.handle(command).unwrap_err();
            assert!(refused.to_string().contains("old"), "{refused}");
        }
        assert!(!b.busy());
    }

    #[test]
    fn finish_carries_the_vm_disk() {
        let (_d, mut b) = docker();
        let old = id_of(&view(&mut b), "old");
        mark(&mut b, &old).unwrap();
        b.handle(Command::OpenReview).unwrap();
        let d = b.snapshot().dialog.unwrap();
        b.handle(Command::CommandsShown { dialog: d.id }).unwrap();
        let Outcome::AskNative(asked) = b.handle(Command::Confirm { dialog: d.id }).unwrap() else {
            panic!("a command needs the native question");
        };
        assert!(asked.body.contains("container rm"), "{}", asked.body);
        b.confirm_after_native(&asked).unwrap();
        let DialogBody::Finish { vm_disk, .. } = finish(&mut b) else {
            unreachable!()
        };
        let (before, after) = vm_disk.expect("Docker commands ran");
        assert!(before >= 8192 && after >= 8192);
    }

    #[test]
    fn names_are_cleaned() {
        let df = "{\"LayersSize\":0,\"Images\":[],\"Volumes\":[],\"BuildCache\":[\
            {\"ID\":\"r1\",\"Type\":\"regular\",\"Description\":\"echo \\u202e<b>\\u0007\",\
            \"InUse\":false,\"Shared\":false,\"Size\":5,\
            \"CreatedAt\":\"2026-10-23T14:51:03Z\",\"LastUsedAt\":\"2026-10-23T15:00:23Z\",\
            \"UsageCount\":1}]}";
        let (_d, mut b) = docker_with(Arc::new(FakeRunner::new(&["docker"]).answering(&[
            ("context inspect", CONTEXT),
            ("/_ping", "OK"),
            ("/system/df", df),
            ("/containers/json?all=1", "[]"),
        ])));
        let v = tab(&mut b, "cache");
        let line = &v.lines[0];
        assert!(line.name.contains("<b>"), "{}", line.name);
        let id = line.id.clone();
        b.handle(Command::Inspect { id: Some(id) }).unwrap();
        let d = view(&mut b).detail.unwrap();
        let everything = format!("{} {:?} {}", d.title, d.lines, v.graph[0].label);
        for bad in ['\u{202e}', '\u{7}'] {
            assert!(!line.name.contains(bad) && !everything.contains(bad));
            assert!(!everything.contains(&bad.escape_debug().to_string()));
        }
    }
}
