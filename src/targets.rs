//! The Caches & Projects list: project artifacts grouped by project, tool
//! caches grouped by tool, each as a [`Row`] with the same numbers the
//! Explorer shows.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::bg::Work;
use crate::catalog::appfiles::Tier;
use crate::catalog::appsdata::AppsInput;
use crate::catalog::extras::Extra;
use crate::catalog::leftovers::LeftoversState;
use crate::catalog::resolve::Places;
use crate::catalog::runtimes::{RuntimeEntry, discover_runtimes};
use crate::catalog::split::{SplitKind, split};
use crate::catalog::tempfiles::{RECENT_SECS, TempInput, TempKind};
use crate::catalog::{ArtifactKind, CommandSpec, Mode, ToolEntry, detect_artifacts};
use crate::dups::DupGroup;
use crate::filter::Query;
use crate::safety::{Policy, Safety};
use crate::scan::{Node, Row, SpaceView, file_space, locate};
use crate::session::{SortBy, UpdateRow, cmp_rows};
use crate::updates::{Source, Status};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Projects,
    Tools,
    Installers,
    DeviceSupport,
    AgentVersions,
    AiModels,
    NodeVersions,
    NodeGlobals,
    PackageManagers,
    PythonVersions,
    UvTools,
    RustToolchains,
    /// The extra targets of a toolchain (`rustup target remove`).
    RustTargets,
    CargoBinaries,
    PnpmGlobals,
    AndroidSdk,
    Simulators,
    /// Installed apps and their folders (the Uninstall page).
    Apps,
    /// Apps with a newer version (a tab of the Uninstall page).
    Updates,
    /// Folders of apps that are gone (the Leftovers page).
    Leftovers,
    /// Copies of one file, on the Duplicates page.
    Duplicates,
    /// Entries of the temporary and per-user cache folders.
    Temp,
    /// Log files and crash reports.
    Logs,
}

/// The screen a section is listed on: Caches & Projects or Packages & runtimes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Caches,
    Runtimes,
    Uninstall,
    Leftovers,
    Duplicates,
}

impl SectionKind {
    pub fn page(self) -> Page {
        match self {
            SectionKind::Projects
            | SectionKind::Tools
            | SectionKind::Installers
            | SectionKind::Temp
            | SectionKind::Logs => Page::Caches,
            SectionKind::Apps | SectionKind::Updates => Page::Uninstall,
            SectionKind::Leftovers => Page::Leftovers,
            SectionKind::Duplicates => Page::Duplicates,
            _ => Page::Runtimes,
        }
    }

    /// The heading of the section.
    pub fn title(self) -> &'static str {
        match self {
            SectionKind::Projects => "PROJECTS",
            SectionKind::Tools => "TOOLS & CACHES",
            SectionKind::Installers => "INSTALLERS",
            SectionKind::DeviceSupport => "XCODE DEVICE SUPPORT",
            SectionKind::AgentVersions => "OLD AGENT VERSIONS",
            SectionKind::AiModels => "LOCAL AI MODELS",
            SectionKind::NodeVersions => "NODE VERSIONS",
            SectionKind::NodeGlobals => "NODE GLOBAL PACKAGES",
            SectionKind::PnpmGlobals => "PNPM GLOBAL PACKAGES",
            SectionKind::PackageManagers => "PACKAGE MANAGERS (COREPACK)",
            SectionKind::PythonVersions => "PYTHON (UV)",
            SectionKind::UvTools => "UV TOOLS",
            SectionKind::RustToolchains => "RUST TOOLCHAINS",
            SectionKind::RustTargets => "RUST TARGETS",
            SectionKind::CargoBinaries => "CARGO BINARIES",
            SectionKind::AndroidSdk => "ANDROID SDK",
            SectionKind::Simulators => "IOS SIMULATORS",
            SectionKind::Apps => "INSTALLED APPS",
            SectionKind::Updates => "UPDATES",
            SectionKind::Leftovers => "LEFT BEHIND BY REMOVED APPS",
            SectionKind::Duplicates => "DUPLICATE FILES",
            SectionKind::Temp => "TEMPORARY FILES",
            SectionKind::Logs => "LOGS & CRASH REPORTS",
        }
    }

    /// A short fixed name for the section.
    pub fn key(self) -> &'static str {
        match self {
            SectionKind::Projects => "projects",
            SectionKind::Tools => "tools",
            SectionKind::Installers => "installers",
            SectionKind::DeviceSupport => "device_support",
            SectionKind::AgentVersions => "agent_versions",
            SectionKind::AiModels => "ai_models",
            SectionKind::NodeVersions => "node_versions",
            SectionKind::NodeGlobals => "node_globals",
            SectionKind::PnpmGlobals => "pnpm_globals",
            SectionKind::PackageManagers => "package_managers",
            SectionKind::PythonVersions => "python_versions",
            SectionKind::UvTools => "uv_tools",
            SectionKind::RustToolchains => "rust_toolchains",
            SectionKind::RustTargets => "rust_targets",
            SectionKind::CargoBinaries => "cargo_binaries",
            SectionKind::AndroidSdk => "android_sdk",
            SectionKind::Simulators => "simulators",
            SectionKind::Apps => "apps",
            SectionKind::Updates => "updates",
            SectionKind::Leftovers => "leftovers",
            SectionKind::Duplicates => "duplicates",
            SectionKind::Temp => "temp",
            SectionKind::Logs => "logs",
        }
    }

    /// Sections in the order they are listed.
    pub const ALL: [SectionKind; 23] = [
        SectionKind::Projects,
        SectionKind::Tools,
        SectionKind::Installers,
        SectionKind::DeviceSupport,
        SectionKind::AgentVersions,
        SectionKind::AiModels,
        SectionKind::NodeVersions,
        SectionKind::NodeGlobals,
        SectionKind::PnpmGlobals,
        SectionKind::PackageManagers,
        SectionKind::PythonVersions,
        SectionKind::UvTools,
        SectionKind::RustToolchains,
        SectionKind::RustTargets,
        SectionKind::CargoBinaries,
        SectionKind::AndroidSdk,
        SectionKind::Simulators,
        SectionKind::Apps,
        SectionKind::Updates,
        SectionKind::Leftovers,
        SectionKind::Temp,
        SectionKind::Logs,
        SectionKind::Duplicates,
    ];
}

#[derive(Clone, Debug)]
pub enum RowKind {
    /// A folder that is moved to ToBeDeleted.
    Folder,
    /// Cleaned by the tool's own command (never moved).
    Command {
        id: String,
        spec: CommandSpec,
        notes: Box<CommandNotes>,
    },
}

/// What a command row says about itself beyond its command.
#[derive(Clone, Debug, Default)]
pub struct CommandNotes {
    /// Shown in the review: what removing it may disturb.
    pub warn: Option<String>,
    /// Why it cannot be marked now (a running simulator).
    pub refuse: Option<String>,
}

/// One row: the Explorer's [`Row`] plus what only this screen knows.
#[derive(Clone)]
pub struct TRow {
    pub row: Row,
    pub kind: RowKind,
    pub safety: Safety,
    /// How it comes back after cleaning.
    pub regen: String,
    pub note: Option<String>,
    /// A final product (a built program) that bulk marks leave alone: it is
    /// deleted only when the user marks that row itself.
    pub kept: bool,
    /// How sure we are the row belongs to its app (Uninstall); `Certain`
    /// everywhere else. Anything else is also `kept` and shows its word.
    pub tier: Tier,
    /// Why the row cannot be marked now (an Apple app, a running app).
    pub locked: Option<String>,
    /// Bundles of the other installed apps that use this folder too; it can
    /// be marked only when all of them are marked.
    pub shared_with: Vec<PathBuf>,
}

impl TRow {
    pub fn is_command(&self) -> bool {
        matches!(self.kind, RowKind::Command { .. })
    }
}

#[derive(Clone)]
pub struct Group {
    pub title: String,
    /// The short name the graph shows: the project folder's name, or the tool.
    pub label: String,
    pub subtitle: String,
    pub section: SectionKind,
    pub rows: Vec<TRow>,
    pub open: bool,
    /// The app bundles of an Uninstall group (to see if the app is running).
    pub bundles: Vec<PathBuf>,
    /// The app is running now (shown on the group, its rows are dimmed).
    pub running: bool,
    /// One of Apple's own apps: listed, never removable.
    pub apple: bool,
}

/// Titles are unique except for apps: two copies of one app share a name,
/// so an app group is also named by its first bundle.
fn group_key(section: SectionKind, title: &str, bundles: &[PathBuf]) -> String {
    match bundles.first() {
        Some(bundle) => format!("{section:?}:{title}:{}", bundle.display()),
        None => format!("{section:?}:{title}"),
    }
}

impl Group {
    /// Stable key naming the group across rebuilds (its fold, its lines).
    pub fn key(&self) -> String {
        group_key(self.section, &self.title, &self.bundles)
    }

    /// The rows that are not inside another row of the group: a folder and
    /// the folder inside it both show, but their bytes count once.
    fn outer_rows(&self) -> impl Iterator<Item = &TRow> {
        self.rows.iter().filter(|r| {
            !self
                .rows
                .iter()
                .any(|o| o.row.path != r.row.path && r.row.path.starts_with(&o.row.path))
        })
    }

    /// What a locked row says about itself, in both front ends: `running`,
    /// `Apple's`, or (temporary files) who holds it: `in use by Safari`.
    pub fn lock_tag(&self, t: &TRow) -> Option<String> {
        let why = t.locked.as_ref()?;
        Some(if self.running {
            "running".to_string()
        } else if self.apple {
            "Apple's".to_string()
        } else {
            why.clone()
        })
    }

    pub fn size(&self) -> u64 {
        self.outer_rows().map(|r| r.row.size).sum()
    }

    pub fn disk(&self) -> u64 {
        self.outer_rows().map(|r| r.row.disk).sum()
    }

    /// A group is only as safe as its least safe row.
    pub fn safety(&self) -> Safety {
        if self.rows.iter().all(|t| t.safety == Safety::Safe) {
            Safety::Safe
        } else {
            Safety::Caution
        }
    }

    /// Where `query` matched the group's name inside its title, as character
    /// positions. The name is the end of the title (`~/dev/` + name).
    pub fn title_hits(&self, query: &Query) -> Vec<usize> {
        if query.is_empty() || !self.title.ends_with(&self.label) {
            return Vec::new();
        }
        let shift = self.title.chars().count() - self.label.chars().count();
        query
            .matches(&self.label)
            .unwrap_or_default()
            .into_iter()
            .map(|p| p + shift)
            .collect()
    }

    /// Sum of the rows' own Frees (None while any is unknown).
    pub fn frees(&self) -> Option<u64> {
        self.outer_rows().map(|r| r.row.frees).sum()
    }

    /// The group as a pseudo-row, so groups sort by the same keys as rows
    /// and draw their totals in the same columns.
    pub fn as_row(&self) -> Row {
        Row {
            name: self.title.clone().into(),
            path: PathBuf::new(),
            is_dir: true,
            size: self.size(),
            disk: self.disk(),
            files: 0,
            scanning: false,
            node: None,
            space: None,
            frees: self.frees(),
            mtime: self.rows.iter().map(|r| r.row.mtime).max().unwrap_or(0),
        }
    }
}

/// How big a line is drawn: by the sorted column where that is a size.
pub fn weight(sort: SortBy, r: &Row) -> u64 {
    match sort {
        SortBy::Size => r.size,
        SortBy::Frees if r.frees.is_some_and(|f| f > 0) => r.frees.unwrap_or(0),
        _ => r.disk,
    }
}

/// One line of the flattened list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Section(SectionKind),
    Group(usize),
    Row { group: usize, row: usize },
}

/// Names a line across rebuilds of the list (indices do not survive one).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LineKey {
    Section(SectionKind),
    Group(String),
    /// A folder can be listed in several groups, and a command row can share
    /// its folder with a folder row, so the path alone does not name a row.
    Row {
        group: String,
        path: PathBuf,
        command: Option<String>,
    },
}

#[derive(Clone, Default)]
pub struct Targets {
    pub groups: Vec<Group>,
    /// Why the Leftovers page lists nothing (Spotlight is off), if so.
    pub leftovers_note: Option<String>,
}

/// A candidate before it becomes a row.
struct Cand {
    path: PathBuf,
    /// The scanned folder; `None` for a single file (a built binary).
    node: Option<Arc<Node>>,
    /// Does this folder split into intermediate files and products?
    split: Option<SplitKind>,
    /// A product: bulk marks leave it alone.
    kept: bool,
    /// Lower wins when two candidates share a path (tools before artifacts).
    priority: u8,
    section: SectionKind,
    group: String,
    label: String,
    subtitle: String,
    /// A workspace member (its project folder is below the group's root).
    member: bool,
    name: String,
    kind: RowKind,
    regen: String,
    note: Option<String>,
}

/// Sizes of a folder or file that is not in the scan tree (outside home).
/// Plain allocated bytes; clone sharing is not looked at (an app in
/// `/Applications` is rarely a clone).
fn walk_row(path: &Path, name: String) -> Option<Row> {
    use std::os::unix::fs::MetadataExt;
    let md = std::fs::symlink_metadata(path).ok()?;
    let (mut size, mut disk, mut files, mut mtime) = (0u64, 0u64, 0u64, md.mtime());
    let is_dir = md.is_dir();
    let mut stack = vec![path.to_path_buf()];
    if !is_dir {
        stack.clear();
        size = md.len();
        disk = md.blocks() * 512;
        files = 1;
    }
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(m) = e.path().symlink_metadata() else {
                continue;
            };
            size += m.len();
            disk += m.blocks() * 512;
            mtime = mtime.max(m.mtime());
            if m.is_dir() {
                stack.push(e.path());
            } else {
                files += 1;
            }
        }
    }
    Some(Row {
        name: name.into(),
        path: path.to_path_buf(),
        is_dir,
        size,
        disk,
        files,
        scanning: false,
        node: None,
        space: None,
        // Outside the scan: plain allocated bytes, clones are not looked at.
        frees: Some(disk),
        mtime,
    })
}

/// A row for a place of an app: from the scan tree when it is in it,
/// otherwise by walking it.
/// Sizes of the places outside the scan tree. Walking them is slow and the list
/// is built again often (twice a second during a scan), so what was walked is
/// kept until the session says it changed.
pub type Walked = Arc<Mutex<HashMap<PathBuf, Row>>>;

fn place_row(walked: &Walked, root: &Arc<Node>, path: &Path, name: String) -> Option<Row> {
    match locate(root, path) {
        Some(node) => Some(Row {
            name: name.into(),
            path: path.to_path_buf(),
            is_dir: true,
            size: node.size(),
            disk: node.disk(),
            files: node.files(),
            scanning: !node.is_done(),
            mtime: node.mtime(),
            node: Some(node),
            space: None,
            frees: None,
        }),
        None => {
            let lock = || walked.lock().unwrap_or_else(|p| p.into_inner());
            let kept = lock().get(path).cloned();
            match kept {
                // moved away: it leaves the list
                Some(row) if path.symlink_metadata().is_ok() => Some(Row {
                    name: name.into(),
                    ..row
                }),
                Some(_) => None,
                None => {
                    let row = walk_row(path, name)?;
                    lock().insert(path.to_path_buf(), row.clone());
                    Some(row)
                }
            }
        }
    }
}

/// A place of an app, with what bulk marks and marking need to know.
struct PartSpec {
    path: PathBuf,
    label: String,
    why: String,
    /// Skipped by bulk marks: outside home (but not the app itself), or a
    /// vendor folder other apps use.
    bulk_skip: bool,
    tier: Tier,
    shared_with: Vec<PathBuf>,
    /// This one place is in use (a temporary entry a program has open).
    lock: Option<String>,
    /// Removed with a package manager's command instead of a move.
    command: Option<(String, crate::catalog::CommandSpec)>,
}

struct GroupSpec {
    section: SectionKind,
    title: String,
    subtitle: String,
    last_used: i64,
    lock: Option<String>,
    running: bool,
    apple: bool,
    bundles: Vec<PathBuf>,
    parts: Vec<PartSpec>,
}

/// Add the Uninstall and Leftovers groups. Returns the note for an empty
/// Leftovers page.
fn add_app_groups(
    groups: &mut Vec<Group>,
    apps: &AppsInput,
    src: &BuildSource,
    closed: &HashSet<String>,
    work: &Work,
) -> Option<String> {
    use crate::catalog::apppolicy::is_apple_id;
    use crate::catalog::apps::vendor_of;
    use rayon::prelude::*;
    let mut specs: Vec<GroupSpec> = Vec::new();
    for g in &apps.installed {
        // What can run: the bundles and a launcher's real payload, by their
        // real paths (`ps` reports those, not the symlink we listed).
        let bundles: Vec<PathBuf> = g
            .parts
            .iter()
            .filter(|p| p.label == "app" || p.label == "payload")
            .map(|p| p.path.canonicalize().unwrap_or_else(|_| p.path.clone()))
            .collect();
        let running = apps
            .running
            .iter()
            .any(|r| bundles.iter().any(|b| r.starts_with(b)));
        let lock = if is_apple_id(&g.app.id) {
            Some(format!("{} is one of Apple's own apps", g.app.name))
        } else if running {
            Some(format!("{} is running: quit it first", g.app.name))
        } else {
            None
        };
        let shares_id = apps.installed.iter().any(|o| {
            o.app.path != g.app.path
                && o.app.id.eq_ignore_ascii_case(&g.app.id)
                && !g.app.id.is_empty()
        });
        let steam = crate::catalog::appfiles::steam_shortcut(&g.app);
        let vendor = vendor_of(&g.app.id);
        let partners: Vec<PathBuf> = apps
            .installed
            .iter()
            .filter(|o| o.app.path != g.app.path && vendor_of(&o.app.id) == vendor)
            .map(|o| o.app.path.clone())
            .collect();
        specs.push(GroupSpec {
            section: SectionKind::Apps,
            title: g.app.name.clone(),
            // Several copies of one app: each says its version and its folder.
            subtitle: match (shares_id, g.app.path.parent()) {
                (true, Some(dir)) => format!("{} · {}", g.app.version, dir.display()),
                _ => g.app.version.clone(),
            },
            last_used: g.app.last_used,
            lock,
            running,
            apple: is_apple_id(&g.app.id),
            bundles,
            parts: g
                .parts
                .iter()
                .map(|p| PartSpec {
                    path: p.path.clone(),
                    label: p.label.clone(),
                    why: match &p.warn {
                        Some(w) => w.clone(),
                        None if steam.is_some() && p.label == "app" && p.path == g.app.path => {
                            "Steam shortcut: the game's files are Steam's, only this shortcut is removed".to_string()
                        }
                        None if shares_id && p.label == "app" => {
                            "another install shares this id: only this bundle is removed"
                                .to_string()
                        }
                        None => p.label.clone(),
                    },
                    bulk_skip: (p.outside_home && p.label != "app") || p.shared_vendor || p.kept(),
                    lock: p.locked.clone(),
                    tier: p.tier,
                    shared_with: if p.shared_vendor {
                        partners.clone()
                    } else {
                        Vec::new()
                    },
                    command: g
                        .managed
                        .as_ref()
                        .filter(|_| p.label == "app" && p.path == g.app.path)
                        .map(|m| (m.id.clone(), m.spec.clone())),
                })
                .collect(),
        });
    }
    let mut note = None;
    match &apps.leftovers {
        LeftoversState::Ready(found) => {
            for g in found {
                specs.push(GroupSpec {
                    section: SectionKind::Leftovers,
                    title: g.id.clone(),
                    subtitle: String::new(),
                    last_used: 0,
                    lock: None,
                    running: false,
                    apple: false,
                    bundles: Vec::new(),
                    parts: g
                        .parts
                        .iter()
                        .map(|p| PartSpec {
                            path: p.path.clone(),
                            label: p.label.clone(),
                            why: std::iter::once(&g.reason)
                                .chain(&g.note)
                                .chain(&p.warn)
                                .map(String::as_str)
                                .collect::<Vec<_>>()
                                .join("; "),
                            bulk_skip: p.outside_home || p.kept() || g.note.is_some(),
                            tier: p.tier,
                            lock: None,
                            shared_with: Vec::new(),
                            command: None,
                        })
                        .collect(),
                });
            }
        }
        LeftoversState::Unavailable(why) => note = Some(why.clone()),
    }
    // Measure every place on the walk pool, never on rayon's global pool.
    let jobs: Vec<(usize, usize)> = specs
        .iter()
        .enumerate()
        .flat_map(|(si, s)| (0..s.parts.len()).map(move |pi| (si, pi)))
        .collect();
    work.stage(0, jobs.len(), "measuring the folders of apps");
    let rows: Vec<Option<Row>> = crate::bg::walk_pool().install(|| {
        jobs.par_iter()
            .map(|&(si, pi)| {
                let p = &specs[si].parts[pi];
                let name = p
                    .path
                    .file_name()
                    .map_or_else(|| p.label.clone(), |n| n.to_string_lossy().into_owned());
                let row = place_row(&src.walked, &src.root, &p.path, name);
                work.step();
                row
            })
            .collect()
    });
    // Folders inside the scanned home: the clone- and snapshot-aware numbers,
    // once the scan has finished (until then their Frees stays "...").
    let mut space_of: std::collections::HashMap<usize, crate::scan::Space> = Default::default();
    if src.scan_idle {
        work.begin("working out what deleting each folder frees", 0);
        let with_node: Vec<(usize, Arc<Node>)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, r.as_ref()?.node.clone()?)))
            .collect();
        let nodes: Vec<Arc<Node>> = with_node.iter().map(|(_, n)| Arc::clone(n)).collect();
        for ((i, _), sp) in with_node.iter().zip(src.view.spaces_of(&nodes)) {
            space_of.insert(*i, sp);
        }
    }
    for (si, spec) in specs.into_iter().enumerate() {
        let mut trows = Vec::new();
        for (pi, p) in spec.parts.into_iter().enumerate() {
            let idx = jobs.iter().position(|&j| j == (si, pi)).unwrap_or(0);
            let Some(mut row) = rows[idx].clone() else {
                continue;
            };
            if let Some(sp) = space_of.get(&idx) {
                row.space = Some(*sp);
                row.disk = sp.footprint;
                row.frees = Some(sp.frees_now);
            }
            if spec.section == SectionKind::Apps {
                row.mtime = spec.last_used; // "Opened" belongs to the app
            }
            trows.push(TRow {
                row,
                kind: match p.command {
                    Some((id, spec)) => RowKind::Command {
                        id,
                        spec,
                        notes: Box::default(),
                    },
                    None => RowKind::Folder,
                },
                safety: src.policy.classify(&p.path),
                regen: format!("{} of {}", p.label, spec.title),
                note: Some(p.why),
                kept: p.bulk_skip || spec.lock.is_some() || p.lock.is_some(),
                tier: p.tier,
                locked: spec.lock.clone().or(p.lock),
                shared_with: p.shared_with,
            });
        }
        if trows.is_empty() {
            continue;
        }
        let key = group_key(spec.section, &spec.title, &spec.bundles);
        groups.push(Group {
            open: !closed.contains(&key),
            label: spec.title.clone(),
            title: spec.title,
            subtitle: spec.subtitle,
            section: spec.section,
            rows: trows,
            bundles: spec.bundles,
            running: spec.running,
            apple: spec.apple,
        });
    }
    note
}

/// Entries smaller than this on disk are not listed: a temporary folder holds
/// thousands of tiny ones (the real `$TMPDIR` has over five thousand).
const MIN_TEMP_DISK: u64 = 1 << 20;

/// Add the Temporary files and Logs groups: one group per folder looked in.
fn add_temp_groups(
    groups: &mut Vec<Group>,
    temp: &TempInput,
    src: &BuildSource,
    closed: &HashSet<String>,
    work: &Work,
) {
    use rayon::prelude::*;
    work.stage(0, temp.entries.len(), "measuring temporary files");
    let rows: Vec<Option<Row>> = crate::bg::walk_pool().install(|| {
        temp.entries
            .par_iter()
            .map(|e| {
                let name = e
                    .path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let row = place_row(&src.walked, &src.root, &e.path, name);
                work.step();
                row
            })
            .collect()
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    // Entries in the scanned home get the clone-aware numbers once the scan
    // is idle (the logs folder); the others are plain walks.
    let mut space_of: std::collections::HashMap<usize, crate::scan::Space> = Default::default();
    if src.scan_idle {
        let with_node: Vec<(usize, Arc<Node>)> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((i, r.as_ref()?.node.clone()?)))
            .collect();
        let nodes: Vec<Arc<Node>> = with_node.iter().map(|(_, n)| Arc::clone(n)).collect();
        for ((i, _), sp) in with_node.iter().zip(src.view.spaces_of(&nodes)) {
            space_of.insert(*i, sp);
        }
    }
    // (kind, folder name) in the order the folders were found.
    let mut order: Vec<(TempKind, String)> = Vec::new();
    let mut body: std::collections::HashMap<(TempKind, String), (Vec<TRow>, usize)> =
        Default::default();
    for (i, (e, row)) in temp.entries.iter().zip(rows).enumerate() {
        let Some(mut row) = row else { continue };
        if let Some(sp) = space_of.get(&i) {
            row.space = Some(*sp);
            row.disk = sp.footprint;
            row.frees = Some(sp.frees_now);
        }
        let key = (e.kind, e.root_label.clone());
        if !body.contains_key(&key) {
            order.push(key.clone());
        }
        let slot = body.entry(key).or_default();
        if !row.scanning && row.disk < MIN_TEMP_DISK {
            slot.1 += 1;
            continue;
        }
        let recent = row.mtime > now - RECENT_SECS;
        slot.0.push(TRow {
            safety: src.policy.classify(&e.path),
            regen: format!("recreated by the program that needs it ({})", e.root_label),
            note: e.hand_only.map(str::to_string),
            kept: recent || e.hand_only.is_some() || e.locked.is_some(),
            tier: Tier::Certain,
            locked: e.locked.clone(),
            shared_with: Vec::new(),
            kind: RowKind::Folder,
            row,
        });
    }
    for key in order {
        let (rows, hidden) = body.remove(&key).unwrap_or_default();
        if rows.is_empty() {
            continue;
        }
        let (kind, title) = key;
        let section = match kind {
            TempKind::Temp => SectionKind::Temp,
            TempKind::Logs => SectionKind::Logs,
        };
        groups.push(Group {
            open: !closed.contains(&group_key(section, &title, &[])),
            label: title.clone(),
            subtitle: match hidden {
                0 => String::new(),
                1 => "1 small item not listed".to_string(),
                n => format!("{n} small items not listed"),
            },
            title,
            section,
            rows,
            bundles: Vec::new(),
            running: false,
            apple: false,
        });
    }
}

fn project_kind(k: ArtifactKind) -> &'static str {
    match k {
        ArtifactKind::NodeModules | ArtifactKind::Next | ArtifactKind::Turbo => "Node",
        ArtifactKind::RustTarget => "Rust",
        ArtifactKind::DartTool | ArtifactKind::FlutterBuild => "Flutter",
        ArtifactKind::Pods => "CocoaPods",
        ArtifactKind::XcodeBuild => "Xcode",
        ArtifactKind::GradleBuild | ArtifactKind::GradleCache => "Gradle",
        ArtifactKind::MavenTarget => "Maven",
        ArtifactKind::SwiftBuild => "Swift",
        ArtifactKind::PythonBuild | ArtifactKind::PythonDist => "Python",
    }
}

/// `~/dev/shop` for paths under home, the full path otherwise.
pub fn display_path(home: &Path, p: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~/{}", rel.to_string_lossy()),
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

/// A build folder that splits becomes one candidate per part; anything else
/// (or a folder with nothing recognisable inside) stays as it is.
fn expand_split(c: Cand) -> Vec<Cand> {
    let parts = match (&c.split, &c.node, &c.kind) {
        (Some(kind), Some(node), RowKind::Folder) => split(*kind, node),
        _ => Vec::new(),
    };
    if parts.is_empty() {
        return vec![c];
    }
    parts
        .into_iter()
        .map(|p| Cand {
            // A project's rows are named from the project root; a tool's rows
            // from the tool's own folder.
            name: if c.section == SectionKind::Projects {
                format!("{}/{}", c.name, p.name)
            } else {
                p.name
            },
            regen: if p.kept {
                "a finished product, kept unless you mark this row; rebuilt by the next build"
                    .to_string()
            } else {
                "intermediate files, recreated by the next build".to_string()
            },
            path: p.path,
            node: p.node,
            split: None,
            kept: p.kept,
            priority: c.priority,
            section: c.section,
            group: c.group.clone(),
            label: c.label.clone(),
            subtitle: c.subtitle.clone(),
            member: c.member,
            kind: RowKind::Folder,
            note: c.note.clone(),
        })
        .collect()
}

/// The Explorer-style row for a candidate: a scanned folder, or a single file.
/// Why a copy that shares its blocks cannot be marked.
const SHARES: &str = "already shares disk space: deleting it would free nothing";

/// What the last update check found, grouped by where the answer came from.
/// A brew row is its upgrade command; every other row is the app itself and
/// is locked, so no mark can queue the app for removal.
fn add_update_groups(groups: &mut Vec<Group>, rows: &[UpdateRow], src: &BuildSource) {
    const TITLES: [&str; 4] = [
        "Homebrew casks",
        "Mac App Store",
        "Apps that update themselves",
        "Not checked",
    ];
    let mut by_kind: [Vec<TRow>; 4] = Default::default();
    for u in rows {
        let (kind, words, why) = match &u.status {
            Status::Update { newest, source } => {
                let words = format!("{}  {} -> {newest}", u.name, u.from);
                match source {
                    Source::Brew { .. } => (0, words, None),
                    Source::AppStore { .. } => (
                        1,
                        words,
                        Some("update in the App Store: o opens it".to_string()),
                    ),
                    Source::Sparkle { notes } => {
                        let notes = notes
                            .as_ref()
                            .map_or(String::new(), |n| format!("; notes: {n}"));
                        let why = format!("an update may exist: o opens the app{notes}");
                        (2, words, Some(why))
                    }
                }
            }
            Status::NotChecked(why) => (
                3,
                format!("{}  {}", u.name, u.from),
                Some(format!("not checked: {why}")),
            ),
            Status::Current => continue,
        };
        let row = Row {
            name: words.into(),
            path: u.path.clone(),
            is_dir: true,
            size: 0,
            disk: 0,
            files: 0,
            scanning: false,
            node: None,
            space: None,
            frees: Some(0),
            mtime: 0,
        };
        let kind_of_row = match (&u.status, &u.command) {
            (
                Status::Update {
                    source: Source::Brew { token },
                    ..
                },
                Some(spec),
            ) => RowKind::Command {
                id: format!("brew-up:{token}"),
                spec: spec.clone(),
                notes: Box::new(CommandNotes {
                    warn: None,
                    refuse: None,
                }),
            },
            _ => RowKind::Folder,
        };
        by_kind[kind].push(TRow {
            row,
            kind: kind_of_row,
            safety: Safety::Caution,
            regen: String::new(),
            note: None,
            kept: false,
            tier: Tier::Certain,
            locked: why,
            shared_with: Vec::new(),
        });
    }
    for (title, rows) in TITLES.into_iter().zip(by_kind) {
        if rows.is_empty() {
            continue;
        }
        groups.push(Group {
            title: title.into(),
            label: title.into(),
            subtitle: String::new(),
            section: SectionKind::Updates,
            rows,
            open: !src.closed.contains(title),
            bundles: Vec::new(),
            running: false,
            apple: false,
        });
    }
}

/// One group per set of equal files. The kept copy and the ones sharing its
/// blocks are `kept`, so a header mark takes every other copy.
fn add_duplicate_groups(
    groups: &mut Vec<Group>,
    dups: &[DupGroup],
    root: Option<&Path>,
    src: &BuildSource,
) {
    for d in dups {
        let Some(kept) = d.files.get(d.keep) else {
            continue;
        };
        let title = kept
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let rows = d
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let name = root
                    .and_then(|r| f.path.strip_prefix(r).ok())
                    .unwrap_or(&f.path);
                let shares = d.shares(i).then(|| SHARES.to_string());
                let note = match (i == d.keep, &shares) {
                    (true, None) => Some("this copy is kept (o on another to change)".to_string()),
                    (true, Some(why)) => Some(format!("this copy is kept; it {why}")),
                    (_, why) => why.clone(),
                };
                TRow {
                    safety: src.policy.classify(&f.path),
                    regen: "gone for good once To Be Deleted is emptied".to_string(),
                    note,
                    kept: i == d.keep || shares.is_some(),
                    tier: Tier::Certain,
                    locked: shares,
                    shared_with: Vec::new(),
                    kind: RowKind::Folder,
                    row: Row {
                        name: name.as_os_str().to_os_string(),
                        path: f.path.clone(),
                        is_dir: false,
                        size: f.size,
                        disk: f.disk,
                        files: 1,
                        scanning: false,
                        node: None,
                        space: None,
                        // The kept copy stays, a shared one gives nothing back.
                        frees: Some(if i == d.keep || d.shares(i) {
                            0
                        } else {
                            f.disk
                        }),
                        mtime: f.mtime,
                    },
                }
            })
            .collect();
        let group_name = format!("{title} ({})", kept.path.display());
        groups.push(Group {
            open: !src
                .closed
                .contains(&group_key(SectionKind::Duplicates, &group_name, &[])),
            label: title,
            title: group_name,
            subtitle: format!("{} copies", d.files.len()),
            section: SectionKind::Duplicates,
            rows,
            bundles: Vec::new(),
            running: false,
            apple: false,
        });
    }
}

/// Add the extra targets' groups, in the order they were found.
fn add_extra_groups(groups: &mut Vec<Group>, extras: &[Extra], src: &BuildSource) {
    let mut order: Vec<(SectionKind, &str)> = Vec::new();
    let mut body: std::collections::HashMap<(SectionKind, &str), Vec<TRow>> = Default::default();
    for e in extras {
        let row = match e.measured {
            Some(m) if e.command.is_some() || e.path.symlink_metadata().is_ok() => Some(Row {
                name: e.name.clone().into(),
                path: e.path.clone(),
                is_dir: !e.path.is_file(),
                size: m.size,
                disk: m.disk,
                files: 0,
                scanning: false,
                node: None,
                space: None,
                frees: Some(m.frees),
                mtime: m.mtime,
            }),
            Some(_) => None,
            None => place_row(&src.walked, &src.root, &e.path, e.name.clone()),
        };
        let Some(row) = row else { continue };
        let key = (e.section, e.group.as_str());
        if !body.contains_key(&key) {
            order.push(key);
        }
        body.entry(key).or_default().push(TRow {
            safety: src.policy.classify(&e.path),
            regen: e.regen.clone(),
            note: match (&e.note, &e.warn) {
                (Some(n), Some(w)) => Some(format!("{n}; {w}")),
                (n, w) => n.clone().or_else(|| w.clone()),
            },
            kept: e.kept || e.lock.is_some(),
            tier: Tier::Certain,
            locked: e.lock.clone(),
            shared_with: Vec::new(),
            kind: match &e.command {
                Some((id, spec)) => RowKind::Command {
                    id: id.clone(),
                    spec: spec.clone(),
                    notes: Box::new(CommandNotes {
                        warn: e.warn.clone(),
                        refuse: e.lock.clone(),
                    }),
                },
                None => RowKind::Folder,
            },
            row,
        });
    }
    for key in order {
        let (section, title) = key;
        groups.push(Group {
            open: !src.closed.contains(&group_key(section, title, &[])),
            label: title.to_string(),
            title: title.to_string(),
            subtitle: String::new(),
            section,
            rows: body.remove(&key).unwrap_or_default(),
            bundles: Vec::new(),
            running: false,
            apple: false,
        });
    }
}

fn row_for(c: &Cand, space: Option<crate::scan::Space>) -> Option<Row> {
    match &c.node {
        Some(node) => Some(Row {
            name: c.name.clone().into(),
            path: c.path.clone(),
            is_dir: true,
            size: node.size(),
            disk: space.map_or_else(|| node.disk(), |s| s.footprint),
            files: node.files(),
            scanning: !node.is_done(),
            node: Some(Arc::clone(node)),
            space,
            frees: space.map(|s| s.frees_now),
            mtime: node.mtime(),
        }),
        None => {
            use std::os::unix::fs::MetadataExt;
            let md = std::fs::symlink_metadata(&c.path).ok()?;
            let sp = file_space(&c.path).ok();
            Some(Row {
                name: c.name.clone().into(),
                path: c.path.clone(),
                is_dir: false,
                size: md.len(),
                disk: sp.map_or(md.blocks() * 512, |s| s.footprint),
                files: 1,
                scanning: false,
                node: None,
                space: sp,
                frees: sp.map(|s| s.frees_now),
                mtime: md.mtime(),
            })
        }
    }
}

/// Everything a list build reads, gathered so it can move to a thread.
pub struct BuildSource {
    pub root: Arc<Node>,
    pub home: PathBuf,
    pub view: SpaceView,
    /// Was the scan finished when the build was asked for?
    pub scan_idle: bool,
    pub policy: Arc<Policy>,
    pub entries: Vec<ToolEntry>,
    /// Runtime rows found once by the slow discovery (simulators).
    pub runtime_extra: Vec<RuntimeEntry>,
    /// Ids of commands that ran this session: a runtime row whose folder is
    /// still there after its command ran becomes a folder move.
    pub ran: HashSet<String>,
    pub closed: HashSet<String>,
    /// Apps and leftovers, once the Uninstall or Leftovers page asked for them.
    pub apps: Option<Arc<AppsInput>>,
    /// The temporary, cache and log folders' entries, once discovered.
    pub temp: Option<Arc<TempInput>>,
    /// Old browser versions and the other extra targets, once discovered.
    pub extras: Arc<Vec<Extra>>,
    /// The duplicate groups found, and the folder searched.
    pub dups: Arc<Vec<DupGroup>>,
    pub dups_root: Option<PathBuf>,
    pub updates: Arc<Vec<UpdateRow>>,
    pub walked: Walked,
}

impl Targets {
    pub fn build(src: &BuildSource, work: &Work) -> Targets {
        let BuildSource {
            root,
            home,
            view,
            scan_idle,
            policy,
            entries,
            runtime_extra,
            ran,
            closed,
            apps,
            temp,
            extras,
            dups,
            dups_root,
            updates,
            walked: _,
        } = src;
        let (home, scan_idle) = (home.as_path(), *scan_idle);
        work.stage(0, 3, "listing tool caches");
        let mut cands: Vec<Cand> = Vec::new();
        for e in entries {
            let Some(node) = locate(root, &e.path) else {
                continue;
            };
            cands.push(Cand {
                path: e.path.clone(),
                node: Some(node),
                split: (e.id == "xcode-derived" && e.mode == Mode::Folder)
                    .then_some(SplitKind::DerivedData),
                kept: false,
                priority: 0,
                section: SectionKind::Tools,
                group: e.tool.clone(),
                label: e.tool.clone(),
                subtitle: String::new(),
                member: false,
                name: e.label.clone(),
                kind: match &e.mode {
                    Mode::Folder => RowKind::Folder,
                    Mode::Command(spec) => RowKind::Command {
                        id: e.id.clone(),
                        spec: spec.clone(),
                        notes: Box::default(),
                    },
                },
                regen: e.regen.clone(),
                note: e.note.clone(),
            });
        }
        work.stage(1, 3, "finding project folders");
        let artifacts = detect_artifacts(root);
        let mut project_roots: Vec<PathBuf> = artifacts.iter().map(|c| c.root.clone()).collect();
        project_roots.sort();
        project_roots.dedup();
        for c in artifacts {
            cands.push(Cand {
                // Named relative to the root project: "apps/web/node_modules".
                name: c.path.strip_prefix(&c.root).map_or_else(
                    |_| c.kind.label().to_string(),
                    |rel| rel.to_string_lossy().into_owned(),
                ),
                path: c.path,
                node: Some(c.node),
                split: c.kind.split_kind(),
                kept: c.kind.keeps_by_default(),
                priority: 1,
                section: SectionKind::Projects,
                group: display_path(home, &c.root),
                label: c
                    .root
                    .file_name()
                    .map_or_else(|| "~".to_string(), |n| n.to_string_lossy().into_owned()),
                subtitle: project_kind(c.kind).to_string(),
                member: c.project != c.root,
                kind: RowKind::Folder,
                regen: c.kind.regen().to_string(),
                note: None,
            });
        }
        // Installed runtimes and their packages (the Packages & runtimes page).
        for r in discover_runtimes(home, &Places::from_env(), &project_roots)
            .into_iter()
            .chain(runtime_extra.iter().cloned())
        {
            let e = r.entry;
            // A folder in the scan, or a single file (a cargo binary).
            let node = locate(root, &e.path);
            if node.is_none() && !e.path.is_file() {
                continue;
            }
            // Its command ran and the folder is still there: move it instead.
            let left_behind = match &e.mode {
                Mode::Command(spec)
                    if ran.contains(&e.id) && node.as_ref().is_none_or(|n| n.size() > 0) =>
                {
                    Some(spec.display())
                }
                _ => None,
            };
            cands.push(Cand {
                path: e.path,
                node,
                split: None,
                kept: false,
                priority: 0,
                section: r.section,
                label: e.tool.clone(),
                group: e.tool,
                subtitle: String::new(),
                member: false,
                name: e.label,
                kind: match e.mode {
                    _ if left_behind.is_some() => RowKind::Folder,
                    Mode::Folder => RowKind::Folder,
                    Mode::Command(spec) => RowKind::Command {
                        id: e.id,
                        spec,
                        notes: Box::new(CommandNotes {
                            warn: r.warn,
                            refuse: r.refuse,
                        }),
                    },
                },
                regen: e.regen,
                note: match left_behind {
                    Some(cmd) => Some(format!(
                        "left behind by `{cmd}`: this row now moves the folder to ToBeDeleted"
                    )),
                    None => e.note,
                },
            });
        }

        // One folder, one row: the outer folder wins, and on the same path
        // the tool registry wins over a project artifact.
        cands.retain(|c| policy.classify(&c.path) != Safety::Protected);
        cands.sort_by(|a, b| {
            a.path
                .components()
                .count()
                .cmp(&b.path.components().count())
                .then(a.priority.cmp(&b.priority))
                .then_with(|| a.path.cmp(&b.path))
        });
        // The outer folder only wins within its own page, and a global package
        // sits inside its Node version's folder on purpose (and a Rust target
        // inside its toolchain's).
        let mut kept: HashSet<(Page, PathBuf)> = HashSet::new();
        cands.retain(|c| {
            let page = c.section.page();
            let nested_ok = matches!(
                c.section,
                SectionKind::NodeGlobals | SectionKind::RustTargets
            );
            if !nested_ok
                && c.path
                    .ancestors()
                    .any(|a| kept.contains(&(page, a.to_path_buf())))
            {
                return false;
            }
            kept.insert((page, c.path.clone()));
            true
        });

        // Build folders that hold products: one row per intermediate folder,
        // and one per product, so the products can be kept.
        let cands: Vec<Cand> = cands.into_iter().flat_map(expand_split).collect();

        // Numbers: one pass over the clone tables when the scan is idle.
        work.stage(2, 3, "reading space numbers");
        let idle = scan_idle;
        let nodes: Vec<Arc<Node>> = cands.iter().filter_map(|c| c.node.clone()).collect();
        let node_spaces = if idle {
            view.spaces_of(&nodes)
        } else {
            Vec::new()
        };
        // Which entry of `node_spaces` belongs to which candidate.
        let mut next_node = 0usize;
        let spaces: Vec<Option<crate::scan::Space>> = cands
            .iter()
            .map(|c| {
                if c.node.is_some() {
                    next_node += 1;
                    node_spaces.get(next_node - 1).copied()
                } else {
                    None
                }
            })
            .collect();

        let mut groups: Vec<Group> = Vec::new();
        // What each project group holds, to write its subtitle at the end.
        let mut ecos: std::collections::HashMap<
            String,
            (std::collections::BTreeSet<String>, bool),
        > = std::collections::HashMap::new();
        for (i, c) in cands.into_iter().enumerate() {
            let Some(row) = row_for(&c, spaces[i]) else {
                continue; // a file that vanished since the scan
            };
            if c.section == SectionKind::Projects {
                let e = ecos.entry(c.group.clone()).or_default();
                e.0.insert(c.subtitle.clone());
                e.1 |= c.member;
            }
            let trow = TRow {
                row,
                kind: c.kind,
                safety: policy.classify(&c.path),
                regen: c.regen,
                note: c.note,
                kept: c.kept,
                tier: Tier::Certain,
                locked: None,
                shared_with: Vec::new(),
            };
            match groups
                .iter_mut()
                .find(|g| g.section == c.section && g.title == c.group)
            {
                Some(g) => g.rows.push(trow),
                None => groups.push(Group {
                    open: !closed.contains(&group_key(c.section, &c.group, &[])),
                    title: c.group,
                    label: c.label,
                    subtitle: c.subtitle,
                    section: c.section,
                    rows: vec![trow],
                    bundles: Vec::new(),
                    running: false,
                    apple: false,
                }),
            }
        }
        // "Node", "Node + Rust", "Node workspace": what the project holds.
        for g in groups
            .iter_mut()
            .filter(|g| g.section == SectionKind::Projects)
        {
            if let Some((kinds, member)) = ecos.get(&g.title) {
                g.subtitle = kinds.iter().cloned().collect::<Vec<_>>().join(" + ");
                if *member {
                    g.subtitle.push_str(" workspace");
                }
            }
        }
        let mut leftovers_note = None;
        if let Some(apps) = apps {
            leftovers_note = add_app_groups(&mut groups, apps, src, closed, work);
        }
        if let Some(temp) = temp {
            add_temp_groups(&mut groups, temp, src, closed, work);
        }
        add_extra_groups(&mut groups, extras, src);
        add_duplicate_groups(&mut groups, dups, dups_root.as_deref(), src);
        add_update_groups(&mut groups, updates, src);
        let mut t = Targets {
            groups,
            leftovers_note,
        };
        t.sort(SortBy::Disk);
        work.stage(3, 3, "done");
        t
    }

    /// Order rows inside each group, and groups inside each section, by the
    /// same key the Explorer uses. Sections keep their fixed order.
    pub fn sort(&mut self, by: SortBy) {
        for g in &mut self.groups {
            g.rows.sort_by(|a, b| cmp_rows(by, &a.row, &b.row));
        }
        self.groups.sort_by(|a, b| {
            let section = |g: &Group| {
                SectionKind::ALL
                    .iter()
                    .position(|s| *s == g.section)
                    .unwrap_or(0)
            };
            section(a)
                .cmp(&section(b))
                .then_with(|| cmp_rows(by, &a.as_row(), &b.as_row()))
        });
    }

    /// The section a line is listed under.
    pub fn section_of(&self, line: Line) -> Option<SectionKind> {
        match line {
            Line::Section(kind) => Some(kind),
            Line::Group(g) | Line::Row { group: g, .. } => self.groups.get(g).map(|g| g.section),
        }
    }

    /// The name of `line`, if it is in this list.
    pub fn key_of(&self, line: Line) -> Option<LineKey> {
        Some(match line {
            Line::Section(k) => LineKey::Section(k),
            Line::Group(g) => LineKey::Group(self.groups.get(g)?.key()),
            Line::Row { group, row } => {
                let g = self.groups.get(group)?;
                let r = g.rows.get(row)?;
                LineKey::Row {
                    group: g.key(),
                    path: r.row.path.clone(),
                    command: match &r.kind {
                        RowKind::Command { id, .. } => Some(id.clone()),
                        RowKind::Folder => None,
                    },
                }
            }
        })
    }

    /// Where `key` is now; `None` if nothing has exactly that name any more.
    pub fn resolve(&self, key: &LineKey) -> Option<Line> {
        match key {
            LineKey::Section(k) => self
                .groups
                .iter()
                .any(|g| g.section == *k)
                .then_some(Line::Section(*k)),
            LineKey::Group(name) => self
                .groups
                .iter()
                .position(|g| g.key() == *name)
                .map(Line::Group),
            LineKey::Row { group, .. } => {
                let g = self.groups.iter().position(|g| g.key() == *group)?;
                (0..self.groups[g].rows.len())
                    .map(|row| Line::Row { group: g, row })
                    .find(|l| self.key_of(*l).as_ref() == Some(key))
            }
        }
    }

    pub fn row(&self, group: usize, row: usize) -> &TRow {
        &self.groups[group].rows[row]
    }

    pub fn find(&self, path: &Path) -> Option<(usize, usize)> {
        self.groups.iter().enumerate().find_map(|(g, grp)| {
            grp.rows
                .iter()
                .position(|r| r.row.path == path)
                .map(|r| (g, r))
        })
    }

    /// The visible lines: section bands, group headers, and the rows of open
    /// groups.
    ///
    /// A filter works on groups as well as items, whatever the folds say:
    /// - a group whose *name* matches (`uv`, a project's folder name) is shown
    ///   with all its items;
    /// - otherwise only its items that match are shown, and a group with none
    ///   is hidden;
    /// - several terms may be spread over the group name and the item name
    ///   (`mac node_modules`).
    ///
    /// Only the name is matched, not the group's path, so `dev` does not pick
    /// up every project below `~/dev`.
    pub fn lines(&self, filter: &Query, page: Page) -> Vec<Line> {
        let filtering = !filter.is_empty();
        let mut out = Vec::new();
        for section in SectionKind::ALL.into_iter().filter(|s| s.page() == page) {
            let mut body = Vec::new();
            for (gi, g) in self
                .groups
                .iter()
                .enumerate()
                .filter(|(_, g)| g.section == section)
            {
                // Each term matches the group's name or the item's name, so a
                // group whose name matches shows all its items, and an
                // exclusion (`!next`) still hides the items it names.
                let hits: Vec<usize> = g
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        !filtering
                            || filter.matches_fields(&[
                                g.label.as_str(),
                                r.row.name.to_string_lossy().as_ref(),
                            ])
                    })
                    .map(|(i, _)| i)
                    .collect();
                if filtering && hits.is_empty() {
                    continue;
                }
                body.push(Line::Group(gi));
                if g.open || filtering {
                    body.extend(hits.into_iter().map(|row| Line::Row { group: gi, row }));
                }
            }
            if !body.is_empty() {
                out.push(Line::Section(section));
                out.extend(body);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CommandSpec;
    use crate::catalog::{Mode, ToolEntry};
    use crate::filter;
    use crate::scan::Scanner;
    use crate::session::SortBy;
    use crate::testutil::{clone_file, write};
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    struct Sandbox {
        _d: tempfile::TempDir,
        home: PathBuf,
        scanner: Scanner,
        root: Arc<crate::scan::Node>,
        hold: PathBuf,
    }

    fn sandbox(setup: impl FnOnce(&Path)) -> Sandbox {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap().join("home");
        std::fs::create_dir_all(&home).unwrap();
        setup(&home);
        let scanner = Scanner::new(2);
        let root = scanner.scan_root(&home);
        assert!(scanner.wait_idle(Duration::from_secs(120)));
        let hold = d.path().join("hold");
        Sandbox {
            _d: d,
            home,
            scanner,
            root,
            hold,
        }
    }

    fn entry(home: &Path, id: &str, tool: &str, rel: &str, mode: Mode) -> ToolEntry {
        ToolEntry {
            id: id.to_string(),
            tool: tool.to_string(),
            label: id.to_string(),
            path: home.join(rel),
            regen: "again".to_string(),
            mode,
            note: None,
        }
    }

    fn source(s: &Sandbox, entries: &[ToolEntry], closed: HashSet<String>) -> BuildSource {
        BuildSource {
            walked: Default::default(),
            root: Arc::clone(&s.root),
            home: s.home.clone(),
            view: s.scanner.view(),
            scan_idle: s.scanner.is_idle(),
            policy: Arc::new(Policy::new(&s.home, &s.hold)),
            entries: entries.to_vec(),
            runtime_extra: Vec::new(),
            ran: HashSet::new(),
            closed,
            apps: None,
            temp: None,
            extras: Default::default(),
            dups: Default::default(),
            dups_root: None,
            updates: Default::default(),
        }
    }

    fn build(s: &Sandbox, entries: &[ToolEntry]) -> Targets {
        Targets::build(&source(s, entries, HashSet::new()), &Work::new())
    }

    fn project(home: &Path) {
        write(&home.join("shop/package.json"), 10);
        write(&home.join("shop/node_modules/a/i.js"), 30_000);
        write(&home.join("shop/.next/c"), 10_000);
        write(&home.join("api/Cargo.toml"), 10);
        write(&home.join("api/target/debug/x"), 90_000);
        write(&home.join("Library/Caches/Spotify/blob"), 50_000);
    }

    fn temp_entry(
        path: PathBuf,
        kind: crate::catalog::tempfiles::TempKind,
    ) -> crate::catalog::tempfiles::TempEntry {
        crate::catalog::tempfiles::TempEntry {
            path,
            kind,
            root_label: "test root".into(),
            hand_only: None,
            locked: None,
        }
    }

    /// Build with these temp entries (the files must exist outside home).
    fn build_temp(s: &Sandbox, entries: Vec<crate::catalog::tempfiles::TempEntry>) -> Targets {
        let mut src = source(s, &[], HashSet::new());
        src.temp = Some(Arc::new(crate::catalog::tempfiles::TempInput::new(entries)));
        Targets::build(&src, &Work::new())
    }

    fn outside(s: &Sandbox, rel: &str, bytes: usize) -> PathBuf {
        let p =
            s._d.path()
                .canonicalize()
                .unwrap()
                .join("outside")
                .join(rel);
        write(&p, bytes);
        p
    }

    fn temp_row<'a>(t: &'a Targets, name: &str) -> (&'a Group, &'a TRow) {
        t.groups
            .iter()
            .flat_map(|g| g.rows.iter().map(move |r| (g, r)))
            .find(|(_, r)| r.row.name.to_string_lossy() == name)
            .unwrap_or_else(|| panic!("no row {name}"))
    }

    #[test]
    fn temp_entries_become_rows_in_two_sections() {
        use crate::catalog::tempfiles::TempKind::{Logs, Temp};
        let s = sandbox(|_| {});
        let a = outside(&s, "tmp/big", 2_000_000);
        let b = outside(&s, "logs/app.log", 2_000_000);
        let t = build_temp(&s, vec![temp_entry(a, Temp), temp_entry(b, Logs)]);
        assert_eq!(titles(&t, SectionKind::Temp), ["test root"]);
        assert_eq!(titles(&t, SectionKind::Logs), ["test root"]);
        assert!(SectionKind::Temp.page() == Page::Caches);
    }

    #[test]
    fn a_locked_entry_keeps_the_holder_in_its_lock() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let a = outside(&s, "tmp/busy", 2_000_000);
        let mut e = temp_entry(a, Temp);
        e.locked = Some("in use by Safari".into());
        let t = build_temp(&s, vec![e]);
        let (g, r) = temp_row(&t, "busy");
        assert_eq!(r.locked.as_deref(), Some("in use by Safari"));
        assert_eq!(g.lock_tag(r).as_deref(), Some("in use by Safari"));
        assert!(r.kept, "a locked row is never bulk-marked");
    }

    #[test]
    fn an_entry_newer_than_24_hours_is_kept_and_an_older_one_is_not() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let fresh = outside(&s, "tmp/fresh", 2_000_000);
        let old = outside(&s, "tmp/old", 2_000_000);
        let three_days = std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(three_days)
            .unwrap();
        let t = build_temp(&s, vec![temp_entry(fresh, Temp), temp_entry(old, Temp)]);
        assert!(temp_row(&t, "fresh").1.kept);
        assert!(!temp_row(&t, "old").1.kept);
    }

    #[test]
    fn hand_only_entries_are_kept_and_carry_their_note() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let a = outside(&s, "tmp/SpeechModelCache", 2_000_000);
        let mut e = temp_entry(a, Temp);
        e.hand_only = Some("downloaded again");
        let t = build_temp(&s, vec![e]);
        let (_, r) = temp_row(&t, "SpeechModelCache");
        assert!(r.kept);
        assert_eq!(r.note.as_deref(), Some("downloaded again"));
    }

    #[test]
    fn an_entry_that_vanished_is_skipped() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let gone = s._d.path().canonicalize().unwrap().join("outside/tmp/gone");
        let t = build_temp(&s, vec![temp_entry(gone, Temp)]);
        assert!(titles(&t, SectionKind::Temp).is_empty());
    }

    #[test]
    fn a_second_build_does_not_walk_the_entries_again() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let a = outside(&s, "tmp/big", 2_000_000);
        let input = Arc::new(crate::catalog::tempfiles::TempInput::new(vec![temp_entry(
            a.clone(),
            Temp,
        )]));
        let walked = Walked::default(); // the session keeps it between builds
        let build = |input: &Arc<crate::catalog::tempfiles::TempInput>| {
            let mut src = source(&s, &[], HashSet::new());
            src.temp = Some(Arc::clone(input));
            src.walked = Arc::clone(&walked);
            Targets::build(&src, &Work::new())
        };
        let first = build(&input);
        std::fs::write(&a, b"x").unwrap(); // changes under the list's feet
        let second = build(&input);
        let size = |t: &Targets| temp_row(t, "big").1.row.size;
        assert_eq!(
            size(&first),
            size(&second),
            "read once, until r reads again"
        );
        std::fs::remove_file(&a).unwrap();
        assert!(
            titles(&build(&input), SectionKind::Temp).is_empty(),
            "a moved entry still leaves the list"
        );
    }

    #[test]
    fn small_entries_are_hidden_and_counted() {
        use crate::catalog::tempfiles::TempKind::Temp;
        let s = sandbox(|_| {});
        let big = outside(&s, "tmp/big", 2_000_000);
        let tiny = outside(&s, "tmp/tiny", 10);
        let t = build_temp(&s, vec![temp_entry(big, Temp), temp_entry(tiny, Temp)]);
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Temp)
            .unwrap();
        assert_eq!(g.rows.len(), 1);
        assert_eq!(g.subtitle, "1 small item not listed");
    }

    fn titles(t: &Targets, section: SectionKind) -> Vec<String> {
        t.groups
            .iter()
            .filter(|g| g.section == section)
            .map(|g| g.title.clone())
            .collect()
    }

    #[test]
    fn groups_projects_by_folder_and_tools_by_tool() {
        let s = sandbox(project);
        let e = entry(
            &s.home,
            "spotify",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        let mut p = titles(&t, SectionKind::Projects);
        p.sort();
        assert_eq!(p, ["~/api", "~/shop"]);
        assert_eq!(titles(&t, SectionKind::Tools), ["App caches"]);
        let shop = t.groups.iter().find(|g| g.title == "~/shop").unwrap();
        let mut names: Vec<_> = shop
            .rows
            .iter()
            .map(|r| r.row.name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, [".next", "node_modules"]);
        assert_eq!(shop.subtitle, "Node");
    }

    #[test]
    fn groups_have_a_short_label_for_the_graph() {
        let s = sandbox(project);
        let e = entry(
            &s.home,
            "spotify",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        let label = |title: &str| {
            t.groups
                .iter()
                .find(|g| g.title == title)
                .unwrap()
                .label
                .clone()
        };
        assert_eq!(label("~/shop"), "shop");
        assert_eq!(label("~/api"), "api");
        assert_eq!(label("App caches"), "App caches");
    }

    #[test]
    fn workspace_members_are_listed_under_the_root_project() {
        let s = sandbox(|h| {
            write(&h.join("mono/package.json"), 10);
            write(&h.join("mono/pnpm-workspace.yaml"), 10);
            write(&h.join("mono/node_modules/a/i.js"), 30_000);
            write(&h.join("mono/apps/web/package.json"), 10);
            write(&h.join("mono/apps/web/node_modules/a/i.js"), 20_000);
            write(&h.join("mono/src-tauri/Cargo.toml"), 10);
            write(&h.join("mono/src-tauri/target/x"), 10_000);
            write(&h.join("other/package.json"), 10);
            write(&h.join("other/node_modules/a/i.js"), 5_000);
        });
        let t = build(&s, &[]);
        let mut titles = titles(&t, SectionKind::Projects);
        titles.sort();
        assert_eq!(
            titles,
            ["~/mono", "~/other"],
            "members do not get groups of their own"
        );
        let mono = t.groups.iter().find(|g| g.title == "~/mono").unwrap();
        assert_eq!(mono.label, "mono");
        let mut names: Vec<_> = mono
            .rows
            .iter()
            .map(|r| r.row.name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            ["apps/web/node_modules", "node_modules", "src-tauri/target"]
        );
        assert!(
            mono.subtitle.contains("Node") && mono.subtitle.contains("Rust"),
            "{}",
            mono.subtitle
        );
        assert!(mono.subtitle.contains("workspace"), "{}", mono.subtitle);
        let other = t.groups.iter().find(|g| g.title == "~/other").unwrap();
        assert_eq!(other.subtitle, "Node");
    }

    fn exe(path: &Path, bytes: usize) {
        use std::os::unix::fs::PermissionsExt;
        write(path, bytes);
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn rust_project(h: &Path) {
        write(&h.join("api/Cargo.toml"), 10);
        for profile in ["debug", "release"] {
            write(&h.join(format!("api/target/{profile}/deps/f")), 40_000);
            write(
                &h.join(format!("api/target/{profile}/incremental/f")),
                20_000,
            );
            exe(&h.join(format!("api/target/{profile}/myapp")), 8_000);
        }
        write(&h.join("api/target/release/bundle/dmg/a.dmg"), 9_000);
    }

    fn names_of(t: &Targets, title: &str) -> Vec<(String, bool, bool)> {
        let g = t.groups.iter().find(|g| g.title == title).unwrap();
        let mut v: Vec<_> = g
            .rows
            .iter()
            .map(|r| {
                (
                    r.row.name.to_string_lossy().into_owned(),
                    r.kept,
                    r.row.is_dir,
                )
            })
            .collect();
        v.sort();
        v
    }

    #[test]
    fn a_rust_target_lists_intermediate_folders_and_the_binaries_separately() {
        let s = sandbox(rust_project);
        let t = build(&s, &[]);
        assert_eq!(
            names_of(&t, "~/api"),
            [
                ("target/debug/deps".to_string(), false, true),
                ("target/debug/incremental".to_string(), false, true),
                ("target/debug/myapp".to_string(), true, false),
                ("target/release/bundle".to_string(), true, true),
                ("target/release/deps".to_string(), false, true),
                ("target/release/incremental".to_string(), false, true),
                ("target/release/myapp".to_string(), true, false),
            ]
        );
    }

    #[test]
    fn a_binary_row_has_the_files_own_numbers_and_a_kept_marker() {
        let s = sandbox(rust_project);
        let t = build(&s, &[]);
        let g = t.groups.iter().find(|g| g.title == "~/api").unwrap();
        let bin = g
            .rows
            .iter()
            .find(|r| r.row.name == "target/release/myapp")
            .unwrap();
        assert!(!bin.row.is_dir && bin.row.node.is_none());
        assert_eq!(bin.row.size, 8_000);
        assert!(bin.row.disk >= 8_000);
        assert_eq!(
            bin.row.frees,
            Some(bin.row.disk),
            "a plain file frees what it holds"
        );
        assert!(bin.regen.contains("kept"), "{}", bin.regen);
    }

    #[test]
    fn a_target_that_cannot_be_split_is_still_one_row() {
        let s = sandbox(|h| {
            write(&h.join("api/Cargo.toml"), 10);
            write(&h.join("api/target/x"), 10_000);
        });
        let t = build(&s, &[]);
        assert_eq!(names_of(&t, "~/api"), [("target".to_string(), false, true)]);
    }

    #[test]
    fn a_dist_folder_is_one_kept_row() {
        let s = sandbox(|h| {
            write(&h.join("py/pyproject.toml"), 10);
            write(&h.join("py/build/lib/x"), 5_000);
            write(&h.join("py/dist/pkg.whl"), 5_000);
        });
        let t = build(&s, &[]);
        assert_eq!(
            names_of(&t, "~/py"),
            [
                ("build".to_string(), false, true),
                ("dist".to_string(), true, true)
            ]
        );
    }

    #[test]
    fn derived_data_is_split_into_products_and_intermediates() {
        let s = sandbox(|h| {
            write(
                &h.join(
                    "Library/Developer/Xcode/DerivedData/App-abc/Build/Products/Debug/App.app/App",
                ),
                9_000,
            );
            write(
                &h.join(
                    "Library/Developer/Xcode/DerivedData/App-abc/Build/Intermediates.noindex/x",
                ),
                4_000,
            );
            write(
                &h.join("Library/Developer/Xcode/DerivedData/App-abc/Logs/l"),
                100,
            );
        });
        let e = entry(
            &s.home,
            "xcode-derived",
            "Xcode",
            "Library/Developer/Xcode/DerivedData",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        assert_eq!(
            names_of(&t, "Xcode"),
            [
                (
                    "App-abc/Build/Intermediates.noindex".to_string(),
                    false,
                    true
                ),
                ("App-abc/Build/Products".to_string(), true, true),
                ("App-abc/Logs".to_string(), false, true),
            ]
        );
    }

    #[test]
    fn workspace_members_with_split_output_keep_root_relative_names() {
        let s = sandbox(|h| {
            write(&h.join("mono/package.json"), 10);
            write(&h.join("mono/pnpm-workspace.yaml"), 10);
            write(&h.join("mono/src-tauri/Cargo.toml"), 10);
            write(&h.join("mono/src-tauri/target/release/deps/f"), 9_000);
            exe(&h.join("mono/src-tauri/target/release/app"), 5_000);
        });
        let t = build(&s, &[]);
        assert_eq!(
            names_of(&t, "~/mono"),
            [
                ("src-tauri/target/release/app".to_string(), true, false),
                ("src-tauri/target/release/deps".to_string(), false, true),
            ]
        );
    }

    #[test]
    fn registry_wins_over_an_artifact_on_the_same_path() {
        let s = sandbox(project);
        let e = entry(&s.home, "nm", "Mine", "shop/node_modules", Mode::Folder);
        let t = build(&s, &[e]);
        let shop = t.groups.iter().find(|g| g.title == "~/shop").unwrap();
        assert!(shop.rows.iter().all(|r| r.row.name != "node_modules"));
        assert_eq!(titles(&t, SectionKind::Tools), ["Mine"]);
    }

    #[test]
    fn a_candidate_inside_another_is_absorbed() {
        let s = sandbox(|h| {
            write(&h.join("Library/Caches/Big/proj/package.json"), 10);
            write(&h.join("Library/Caches/Big/proj/node_modules/x"), 10_000);
        });
        let e = entry(
            &s.home,
            "big",
            "App caches",
            "Library/Caches/Big",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        let all: Vec<_> = t.groups.iter().flat_map(|g| g.rows.iter()).collect();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].row.path, s.home.join("Library/Caches/Big"));
    }

    #[test]
    fn row_numbers_match_the_scan_and_frees_is_what_deleting_it_alone_frees() {
        let s = sandbox(|h| {
            write(&h.join("Library/Caches/Store/f"), 200_000);
            clone_file(
                &h.join("Library/Caches/Store/f"),
                &h.join("proj/node_modules/f"),
            );
            write(&h.join("proj/package.json"), 10);
        });
        let e = entry(
            &s.home,
            "store",
            "Tool",
            "Library/Caches/Store",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        let store = &t.groups.iter().find(|g| g.title == "Tool").unwrap().rows[0];
        let nm = &t.groups.iter().find(|g| g.title == "~/proj").unwrap().rows[0];
        for r in [store, nm] {
            assert!(r.row.space.is_some());
            assert_eq!(r.row.disk, r.row.space.unwrap().footprint);
            assert_eq!(
                r.row.frees,
                Some(0),
                "the other holder keeps the data alive"
            );
            assert!(!r.row.scanning);
        }
        assert_eq!(store.row.size, 200_000);
    }

    #[test]
    fn a_cache_that_may_hold_offline_data_is_caution_and_still_listed() {
        let s = sandbox(|h| {
            write(&h.join("Library/Caches/Spotify/blob"), 50_000);
            write(&h.join("Library/Caches/Plain/blob"), 50_000);
        });
        let entries = [
            entry(
                &s.home,
                "spotify",
                "App caches",
                "Library/Caches/Spotify",
                Mode::Folder,
            ),
            entry(
                &s.home,
                "plain",
                "App caches",
                "Library/Caches/Plain",
                Mode::Folder,
            ),
        ];
        let t = build(&s, &entries);
        let rows = &t
            .groups
            .iter()
            .find(|g| g.title == "App caches")
            .unwrap()
            .rows;
        let safety = |n: &str| rows.iter().find(|r| r.row.name == n).unwrap().safety;
        assert_eq!(safety("spotify"), Safety::Caution);
        assert_eq!(safety("plain"), Safety::Safe);
    }

    #[test]
    fn command_rows_carry_their_spec() {
        let s = sandbox(project);
        let spec = CommandSpec::new("/x/pnpm", &["store", "prune"]);
        let e = entry(
            &s.home,
            "pnpm-store:v11",
            "pnpm",
            "Library/Caches/Spotify",
            Mode::Command(spec.clone()),
        );
        let t = build(&s, &[e]);
        let row = &t.groups.iter().find(|g| g.title == "pnpm").unwrap().rows[0];
        match &row.kind {
            RowKind::Command { id, spec: got, .. } => {
                assert_eq!(id, "pnpm-store:v11");
                assert_eq!(got, &spec);
            }
            RowKind::Folder => panic!("expected a command row"),
        }
    }

    #[test]
    fn an_entry_outside_the_scan_or_protected_is_not_listed() {
        let s = sandbox(|h| {
            write(&h.join("Library/Keychains/proj/package.json"), 10);
            write(&h.join("Library/Keychains/proj/node_modules/x"), 10);
        });
        let gone = entry(
            &s.home,
            "gone",
            "Tool",
            "Library/Caches/Missing",
            Mode::Folder,
        );
        let t = build(&s, &[gone]);
        assert!(
            t.groups.is_empty(),
            "{:?}",
            t.groups.iter().map(|g| &g.title).collect::<Vec<_>>()
        );
    }

    #[test]
    fn sorting_orders_rows_in_each_group_and_groups_by_total() {
        let s = sandbox(project);
        let mut t = build(&s, &[]);
        t.sort(SortBy::Disk);
        // api (90 KB) outweighs shop (40 KB).
        assert_eq!(titles(&t, SectionKind::Projects), ["~/api", "~/shop"]);
        let shop = t.groups.iter().find(|g| g.title == "~/shop").unwrap();
        assert_eq!(shop.rows[0].row.name, "node_modules");
        t.sort(SortBy::Name);
        assert_eq!(titles(&t, SectionKind::Projects), ["~/api", "~/shop"]);
        let shop = t.groups.iter().find(|g| g.title == "~/shop").unwrap();
        assert_eq!(shop.rows[0].row.name, ".next");
    }

    #[test]
    fn sections_stay_in_fixed_order_under_every_sort() {
        let s = sandbox(project);
        let e = entry(
            &s.home,
            "spotify",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let mut t = build(&s, &[e]);
        for by in [SortBy::Name, SortBy::Size, SortBy::Disk, SortBy::Frees] {
            t.sort(by);
            let lines = t.lines(&filter::parse(""), Page::Caches);
            let sections: Vec<_> = lines
                .iter()
                .filter_map(|l| match l {
                    Line::Section(k) => Some(*k),
                    _ => None,
                })
                .collect();
            assert_eq!(
                sections,
                [SectionKind::Projects, SectionKind::Tools],
                "{by:?}"
            );
            assert!(matches!(lines[0], Line::Section(SectionKind::Projects)));
        }
    }

    #[test]
    fn a_closed_group_hides_its_rows_but_a_filter_shows_the_matches() {
        let s = sandbox(project);
        let closed: HashSet<String> = [format!("{:?}:~/shop", SectionKind::Projects)].into();
        let t = Targets::build(&source(&s, &[], closed), &Work::new());
        let rows = |q: &str| {
            t.lines(&filter::parse(q), Page::Caches)
                .iter()
                .filter(|l| matches!(l, Line::Row { .. }))
                .count()
        };
        assert_eq!(rows(""), 1, "only api/target is visible");
        assert_eq!(
            rows("next"),
            1,
            "the filter overrides the fold and shows .next"
        );
    }

    /// The rows `lines` shows for a filter, as `group title / row name`.
    fn shown(t: &Targets, q: &str) -> Vec<String> {
        t.lines(&filter::parse(q), Page::Caches)
            .iter()
            .filter_map(|l| match *l {
                Line::Row { group, row } => Some(format!(
                    "{}/{}",
                    t.groups[group].title,
                    t.row(group, row).row.name.to_string_lossy()
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_filter_that_matches_a_group_shows_all_its_items() {
        let s = sandbox(|h| {
            project(h);
            write(&h.join("other/package.json"), 10);
            write(&h.join("other/node_modules/a"), 5_000);
        });
        let t = build(&s, &[]);
        let mut got = shown(&t, "shop");
        got.sort();
        assert_eq!(
            got,
            ["~/shop/.next", "~/shop/node_modules"],
            "both of shop's items, though neither is named shop"
        );
        // Another group's items are not dragged in.
        assert!(!shown(&t, "shop").iter().any(|r| r.contains("other")));
    }

    #[test]
    fn a_tools_name_shows_that_tools_caches() {
        let s = sandbox(|h| {
            project(h);
            write(&h.join("Library/Caches/Spotify/blob"), 10_000);
            write(&h.join(".cache/uv/wheels/x"), 5_000);
            write(&h.join("Library/Caches/pip/y"), 4_000);
        });
        let mut uv = entry(&s.home, "uv", "uv", ".cache/uv", Mode::Folder);
        uv.label = "cache".to_string();
        let mut pip = entry(&s.home, "pip", "pip", "Library/Caches/pip", Mode::Folder);
        pip.label = "cache".to_string();
        let spot = entry(
            &s.home,
            "spot",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let t = build(&s, &[uv, pip, spot]);
        assert_eq!(shown(&t, "uv"), ["uv/cache"], "only uv's caches");
        assert_eq!(shown(&t, "pip"), ["pip/cache"]);
    }

    #[test]
    fn an_item_name_still_shows_just_the_matching_items_of_other_groups() {
        let s = sandbox(project);
        let t = build(&s, &[]);
        assert_eq!(shown(&t, "next"), ["~/shop/.next"]);
        assert_eq!(shown(&t, "node_modules"), ["~/shop/node_modules"]);
    }

    #[test]
    fn terms_combine_across_the_group_and_its_items() {
        let s = sandbox(|h| {
            project(h);
            write(&h.join("other/package.json"), 10);
            write(&h.join("other/node_modules/a"), 5_000);
            write(&h.join("other/.next/a"), 5_000);
        });
        let t = build(&s, &[]);
        assert_eq!(shown(&t, "shop next"), ["~/shop/.next"]);
        assert_eq!(shown(&t, "other node_modules"), ["~/other/node_modules"]);
        assert!(shown(&t, "shop nothingelse").is_empty());
    }

    #[test]
    fn an_exclusion_still_hides_the_items_it_names_inside_a_matching_group() {
        let s = sandbox(project);
        let t = build(&s, &[]);
        assert_eq!(shown(&t, "shop !next"), ["~/shop/node_modules"]);
        assert!(
            shown(&t, "!shop").is_empty() || !shown(&t, "!shop").iter().any(|r| r.contains("shop"))
        );
    }

    #[test]
    fn a_letters_cannot_be_borrowed_from_the_group_and_the_item_for_one_term() {
        let s = sandbox(|h| {
            project(h);
            write(&h.join("Library/Caches/Spotify/blob"), 10_000);
        });
        let e = entry(
            &s.home,
            "spot",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        // "api" is not in "App caches" nor in "Spotify" on its own.
        assert!(
            shown(&t, "api").iter().all(|r| !r.contains("App caches")),
            "{:?}",
            shown(&t, "api")
        );
    }

    #[test]
    fn a_matching_group_is_shown_open_even_if_it_was_folded() {
        let s = sandbox(project);
        let closed: HashSet<String> = [format!("{:?}:~/shop", SectionKind::Projects)].into();
        let t = Targets::build(&source(&s, &[], closed), &Work::new());
        assert!(!t.groups.iter().find(|g| g.title == "~/shop").unwrap().open);
        assert_eq!(shown(&t, "shop").len(), 2);
    }

    #[test]
    fn a_groups_path_does_not_match_only_its_name() {
        let s = sandbox(|h| {
            write(&h.join("dev/zzz/package.json"), 10);
            write(&h.join("dev/zzz/node_modules/a"), 5_000);
        });
        let t = build(&s, &[]);
        assert!(
            shown(&t, "dev").is_empty(),
            "dev is in the path, not the name"
        );
        assert_eq!(shown(&t, "zzz").len(), 1);
    }

    #[test]
    fn the_matching_group_header_stays_visible_with_its_section() {
        let s = sandbox(project);
        let t = build(&s, &[]);
        let lines = t.lines(&filter::parse("shop"), Page::Caches);
        assert!(matches!(lines[0], Line::Section(SectionKind::Projects)));
        assert!(matches!(lines[1], Line::Group(_)));
        assert_eq!(lines.len(), 4, "section, group, two items: {lines:?}");
    }

    #[test]
    fn a_filter_hides_groups_and_sections_without_matches() {
        let s = sandbox(project);
        let e = entry(
            &s.home,
            "spotify",
            "App caches",
            "Library/Caches/Spotify",
            Mode::Folder,
        );
        let t = build(&s, &[e]);
        let lines = t.lines(&filter::parse("spotify"), Page::Caches);
        assert!(
            lines
                .iter()
                .all(|l| !matches!(l, Line::Section(SectionKind::Projects)))
        );
        assert!(
            lines
                .iter()
                .any(|l| matches!(l, Line::Section(SectionKind::Tools)))
        );
        assert!(t.lines(&filter::parse("zzzz"), Page::Caches).is_empty());
    }

    #[test]
    fn find_locates_a_row_by_path() {
        let s = sandbox(project);
        let t = build(&s, &[]);
        let (g, r) = t.find(&s.home.join("api/target")).unwrap();
        assert_eq!(t.row(g, r).row.name, "target");
        assert!(t.find(&s.home.join("nope")).is_none());
    }

    // --- Uninstall and Leftovers pages ---

    use crate::catalog::appfiles::AppPart;
    use crate::catalog::apps::AppBundle;
    use crate::catalog::appsdata::{AppGroup, AppsInput};
    use crate::catalog::leftovers::{LeftoverGroup, LeftoversState};

    fn bundle(path: &Path, id: &str, name: &str, last_used: i64) -> AppBundle {
        AppBundle {
            path: path.to_path_buf(),
            id: id.to_string(),
            name: name.to_string(),
            version: "1.0".to_string(),
            executable: path.join("Contents/MacOS").join(name),
            owner: "u".to_string(),
            last_used,
        }
    }

    fn part(path: PathBuf, label: &str) -> AppPart {
        AppPart {
            path,
            label: label.to_string(),
            shared_vendor: false,
            outside_home: false,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        }
    }

    fn with_apps(s: &Sandbox, apps: AppsInput) -> Targets {
        let mut src = source(s, &[], HashSet::new());
        src.apps = Some(Arc::new(apps));
        Targets::build(&src, &Work::new())
    }

    fn no_apps() -> AppsInput {
        AppsInput {
            installed: Vec::new(),
            leftovers: LeftoversState::Ready(Vec::new()),
            running: Vec::new(),
        }
    }

    #[test]
    fn a_likely_leftover_is_kept_out_of_bulk_marks_and_says_its_warning() {
        let s = sandbox(|h| write(&h.join("Library/Application Support/Gone/x"), 100));
        let mut p = part(
            s.home.join("Library/Application Support/Gone"),
            "listed by Homebrew cask `gone`",
        );
        p.tier = Tier::Likely;
        p.warn = Some("Profile data: careful".into());
        let t = with_apps(
            &s,
            AppsInput {
                leftovers: LeftoversState::Ready(vec![LeftoverGroup {
                    id: "gone".into(),
                    reason: "gone is not installed".into(),
                    note: None,
                    parts: vec![p],
                }]),
                ..no_apps()
            },
        );
        let row = &t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Leftovers)
            .unwrap()
            .rows[0];
        assert!(row.kept, "a header mark must not take it");
        assert!(row.note.as_deref().unwrap().contains("Profile data"));
    }

    #[test]
    fn extra_rows_keep_their_warning_lock_and_kept_flag() {
        let s = sandbox(|h| {
            write(&h.join("Library/X/plain/a"), 100);
            write(&h.join("Library/X/held/a"), 100);
        });
        let extra = |name: &str| Extra {
            section: SectionKind::Tools,
            group: "Things".into(),
            name: name.into(),
            path: s.home.join("Library/X").join(name),
            regen: "again".into(),
            note: None,
            kept: false,
            warn: None,
            lock: None,
            command: None,
            measured: None,
        };
        let mut held = extra("held");
        held.kept = true;
        held.lock = Some("in use by x".into());
        held.warn = Some("careful".into());
        let mut src = source(&s, &[], HashSet::new());
        src.extras = Arc::new(vec![extra("plain"), held, extra("gone")]);
        let t = Targets::build(&src, &Work::new());
        let g = t.groups.iter().find(|g| g.title == "Things").unwrap();
        assert_eq!(g.rows.len(), 2, "a row whose folder is gone is not listed");
        let by = |n: &str| g.rows.iter().find(|r| &*r.row.name == n).unwrap();
        assert!(!by("plain").kept && by("plain").locked.is_none());
        let held = by("held");
        assert!(held.kept && held.locked.is_some());
        assert!(held.note.as_deref().unwrap().contains("careful"));
    }

    #[test]
    fn a_steam_shortcut_says_the_games_files_are_steams() {
        let s = sandbox(|h| {
            write(&h.join("Applications/Portal.app/Contents/MacOS/Portal"), 10);
        });
        std::fs::write(
            s.home.join("Applications/Portal.app/Contents/MacOS/Portal"),
            b"#!/bin/sh\nopen steam://run/620\n",
        )
        .unwrap();
        let a = bundle(
            &s.home.join("Applications/Portal.app"),
            "com.valve.portal",
            "Portal",
            5,
        );
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![AppGroup {
                    managed: None,
                    parts: vec![part(a.path.clone(), "app")],
                    app: a,
                }],
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        assert!(
            g.rows[0]
                .note
                .as_deref()
                .unwrap_or("")
                .contains("Steam shortcut")
        );
    }

    #[test]
    fn details_say_another_install_shares_this_id() {
        let s = sandbox(|h| {
            write(&h.join("Applications/Foo.app/Contents/x"), 100);
            write(&h.join("Other/Foo.app/Contents/x"), 100);
        });
        let a = bundle(
            &s.home.join("Applications/Foo.app"),
            "com.foo.app",
            "Foo",
            5,
        );
        let b = bundle(&s.home.join("Other/Foo.app"), "com.foo.app", "Foo", 5);
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![
                    AppGroup {
                        managed: None,
                        parts: vec![part(a.path.clone(), "app")],
                        app: a,
                    },
                    AppGroup {
                        managed: None,
                        parts: vec![part(b.path.clone(), "app")],
                        app: b,
                    },
                ],
                ..no_apps()
            },
        );
        for g in t.groups.iter().filter(|g| g.section == SectionKind::Apps) {
            assert!(
                g.rows.iter().all(|r| r
                    .note
                    .as_deref()
                    .unwrap_or("")
                    .contains("another install shares this id")),
                "{:?}",
                g.rows.iter().map(|r| &r.note).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn copies_of_one_app_are_told_apart_by_version_and_folder() {
        let s = sandbox(|h| {
            write(&h.join("Applications/Foo.app/Contents/x"), 100);
            write(&h.join("Other/Foo.app/Contents/x"), 100);
            write(&h.join("Applications/Solo.app/Contents/x"), 100);
        });
        let mk = |p: &str, id: &str, n: &str| {
            let b = bundle(&s.home.join(p), id, n, 5);
            AppGroup {
                managed: None,
                parts: vec![part(b.path.clone(), "app")],
                app: b,
            }
        };
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![
                    mk("Applications/Foo.app", "com.foo.app", "Foo"),
                    mk("Other/Foo.app", "com.foo.app", "Foo"),
                    mk("Applications/Solo.app", "com.solo.app", "Solo"),
                ],
                ..no_apps()
            },
        );
        let subs: Vec<(String, String)> = t
            .groups
            .iter()
            .filter(|g| g.section == SectionKind::Apps)
            .map(|g| (g.title.clone(), g.subtitle.clone()))
            .collect();
        let dir = |p: &str| format!("1.0 · {}", s.home.join(p).display());
        assert!(
            subs.contains(&("Foo".into(), dir("Applications"))),
            "{subs:?}"
        );
        assert!(subs.contains(&("Foo".into(), dir("Other"))), "{subs:?}");
        assert!(subs.contains(&("Solo".into(), "1.0".into())), "{subs:?}");
    }

    #[test]
    fn uninstall_page_lists_app_group_with_parts() {
        let s = sandbox(|h| {
            write(&h.join("Applications/Foo.app/Contents/x"), 100);
            write(&h.join("Library/Caches/com.foo.app/c"), 50);
        });
        let app = bundle(
            &s.home.join("Applications/Foo.app"),
            "com.foo.app",
            "Foo",
            5,
        );
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![AppGroup {
                    managed: None,
                    parts: vec![
                        part(app.path.clone(), "app"),
                        part(s.home.join("Library/Caches/com.foo.app"), "Caches"),
                    ],
                    app,
                }],
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        assert_eq!(g.title, "Foo");
        assert_eq!(g.rows.len(), 2);
        assert!(
            g.rows.iter().all(|r| r.row.mtime == 5),
            "Last used is the app's"
        );
        let q = crate::filter::parse("");
        assert!(
            t.lines(&q, Page::Uninstall)
                .contains(&Line::Section(SectionKind::Apps))
        );
        assert!(
            !t.lines(&q, Page::Caches)
                .contains(&Line::Section(SectionKind::Apps))
        );
    }

    #[test]
    fn leftovers_page_lists_groups_by_id() {
        let s = sandbox(|h| write(&h.join("Library/Caches/com.gone.app/c"), 10));
        let t = with_apps(
            &s,
            AppsInput {
                leftovers: LeftoversState::Ready(vec![LeftoverGroup {
                    id: "com.gone.app".into(),
                    parts: vec![part(s.home.join("Library/Caches/com.gone.app"), "Caches")],
                    reason: "no app with id com.gone.app is installed".into(),
                    note: None,
                }]),
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Leftovers)
            .unwrap();
        assert_eq!(g.title, "com.gone.app");
        assert!(g.rows[0].note.as_deref().unwrap().contains("com.gone.app"));
        assert!(
            t.lines(&crate::filter::parse(""), Page::Leftovers)
                .contains(&Line::Section(SectionKind::Leftovers))
        );
    }

    #[test]
    fn a_shared_sdk_leftover_is_kept_with_its_reason_and_still_markable_by_hand() {
        let s = sandbox(|h| write(&h.join("Library/Caches/com.crashlytics.data/c"), 10));
        let t = with_apps(
            &s,
            AppsInput {
                leftovers: LeftoversState::Ready(vec![LeftoverGroup {
                    id: "com.crashlytics.data".into(),
                    parts: vec![part(
                        s.home.join("Library/Caches/com.crashlytics.data"),
                        "Caches",
                    )],
                    reason: "no app with id com.crashlytics.data is installed".into(),
                    note: Some(crate::catalog::sdkids::SHARED_SDK_NOTE.into()),
                }]),
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Leftovers)
            .unwrap();
        let r = &g.rows[0];
        assert!(r.kept, "bulk marks skip it");
        assert!(r.locked.is_none(), "one by one still works");
        assert!(r.note.as_deref().unwrap().contains("shared SDK data"));
    }

    #[test]
    fn a_folder_inside_another_row_counts_once_in_the_group_total() {
        let s = sandbox(|h| {
            write(&h.join("Library/Application Support/V/payload/f"), 1000);
        });
        let outer = s.home.join("Library/Application Support/V");
        let inner = outer.join("payload");
        let app = bundle(&outer, "com.v.a", "V", 1);
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![AppGroup {
                    managed: None,
                    app,
                    parts: vec![part(outer.clone(), "Vendor folder"), part(inner, "payload")],
                }],
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        assert_eq!(g.rows.len(), 2, "both rows are listed");
        let outer_row = g.rows.iter().find(|r| r.row.path == outer).unwrap();
        assert_eq!(g.size(), outer_row.row.size, "but the bytes count once");
    }

    #[test]
    fn payload_and_symlinked_bundles_count_for_the_running_check() {
        let s = sandbox(|h| {
            write(&h.join("real/A.app/Contents/x"), 10);
            write(&h.join("Library/Application Support/V/payload/y"), 10);
        });
        std::fs::create_dir_all(s.home.join("Applications")).unwrap();
        let link = s.home.join("Applications/A.app");
        std::os::unix::fs::symlink(s.home.join("real/A.app"), &link).unwrap();
        let payload = s.home.join("Library/Application Support/V/payload");
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![AppGroup {
                    managed: None,
                    app: bundle(&link, "com.v.a", "A", 1),
                    parts: vec![part(link.clone(), "app"), part(payload.clone(), "payload")],
                }],
                // What `ps` shows: the real path of the program inside the payload.
                running: vec![payload.join("prog")],
                leftovers: LeftoversState::Ready(Vec::new()),
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        assert!(
            g.rows.iter().all(|r| r.locked.is_some()),
            "running payload locks the group"
        );
        assert!(g.running && !g.apple, "and the group says it is running");
        assert!(
            g.bundles
                .contains(&s.home.join("real/A.app").canonicalize().unwrap())
        );
    }

    #[test]
    fn leftovers_note_is_kept_when_unavailable() {
        let s = sandbox(|_| {});
        let t = with_apps(
            &s,
            AppsInput {
                leftovers: LeftoversState::Unavailable("Spotlight is off".into()),
                ..no_apps()
            },
        );
        assert_eq!(t.leftovers_note.as_deref(), Some("Spotlight is off"));
    }

    #[test]
    fn outside_home_app_row_is_shown_but_protected() {
        let s = sandbox(|_| {});
        let outside = tempfile::tempdir().unwrap();
        let bundle_path = outside.path().canonicalize().unwrap().join("Foo.app");
        write(&bundle_path.join("Contents/x"), 1000);
        let app = bundle(&bundle_path, "com.foo.app", "Foo", 0);
        let t = with_apps(
            &s,
            AppsInput {
                installed: vec![AppGroup {
                    managed: None,
                    parts: vec![part(bundle_path.clone(), "app")],
                    app,
                }],
                ..no_apps()
            },
        );
        let g = t
            .groups
            .iter()
            .find(|g| g.section == SectionKind::Apps)
            .unwrap();
        assert_eq!(g.rows[0].safety, Safety::Protected);
        assert!(g.rows[0].row.size >= 1000, "walked: {}", g.rows[0].row.size);
    }

    #[test]
    fn never_opened_sorts_as_oldest() {
        let s = sandbox(|h| {
            write(&h.join("A/a"), 10);
            write(&h.join("B/b"), 10);
        });
        let (a, b) = (s.home.join("A"), s.home.join("B"));
        let mut t = with_apps(
            &s,
            AppsInput {
                installed: vec![
                    AppGroup {
                        managed: None,
                        app: bundle(&a, "com.a.a", "Never", 0),
                        parts: vec![part(a, "app")],
                    },
                    AppGroup {
                        managed: None,
                        app: bundle(&b, "com.b.b", "Recent", 100),
                        parts: vec![part(b, "app")],
                    },
                ],
                ..no_apps()
            },
        );
        t.sort(SortBy::Modified);
        let order: Vec<_> = t
            .groups
            .iter()
            .filter(|g| g.section == SectionKind::Apps)
            .map(|g| g.title.as_str())
            .collect();
        assert_eq!(order, ["Recent", "Never"]);
    }
}

/// Timing check on a big clone-heavy tree. Slow, so it only runs on request:
/// `cargo test --release stress_ -- --ignored --nocapture`
#[cfg(test)]
mod stress {
    use super::*;
    use crate::scan::Scanner;
    use std::time::{Duration, Instant};

    fn clonefile(from: &std::path::Path, to: &std::path::Path) {
        use std::os::unix::ffi::OsStrExt;
        let f = std::ffi::CString::new(from.as_os_str().as_bytes()).unwrap();
        let t = std::ffi::CString::new(to.as_os_str().as_bytes()).unwrap();
        let rc = unsafe { libc::clonefile(f.as_ptr(), t.as_ptr(), 0) };
        assert_eq!(rc, 0, "clonefile failed (needs APFS)");
    }

    #[test]
    #[ignore]
    fn stress_one_build_on_a_clone_heavy_tree() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap().join("home");
        let (projects, pkgs, files) = (12usize, 300usize, 8usize);
        std::fs::create_dir_all(home.join("Library/Caches/Store")).unwrap();
        // A store of package files, cloned into every project's node_modules.
        for p in 0..pkgs {
            let dir = home.join("Library/Caches/Store").join(format!("pkg{p}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in 0..files {
                std::fs::write(dir.join(format!("f{f}.js")), vec![b'x'; 5000]).unwrap();
            }
        }
        for proj in 0..projects {
            let root = home.join(format!("dev/proj{proj}"));
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("package.json"), "{}").unwrap();
            for p in 0..pkgs {
                let dir = root.join(format!("node_modules/pkg{p}"));
                std::fs::create_dir_all(&dir).unwrap();
                for f in 0..files {
                    clonefile(
                        &home.join(format!("Library/Caches/Store/pkg{p}/f{f}.js")),
                        &dir.join(format!("f{f}.js")),
                    );
                }
            }
        }
        let scanner = Scanner::new(8);
        let t = Instant::now();
        let root = scanner.scan_root(&home);
        assert!(scanner.wait_idle(Duration::from_secs(600)));
        println!("scan: {:?}", t.elapsed());
        let policy = Policy::new(&home, &d.path().join("hold"));
        let entries = [ToolEntry {
            id: "store".into(),
            tool: "Tool".into(),
            label: "Store".into(),
            path: home.join("Library/Caches/Store"),
            regen: String::new(),
            mode: Mode::Folder,
            note: None,
        }];
        let src = BuildSource {
            walked: Default::default(),
            root: Arc::clone(&root),
            home: home.clone(),
            view: scanner.view(),
            scan_idle: true,
            policy: Arc::new(policy),
            entries: entries.to_vec(),
            runtime_extra: Vec::new(),
            ran: HashSet::new(),
            closed: HashSet::new(),
            apps: None,
            temp: None,
            extras: Default::default(),
            dups: Default::default(),
            dups_root: None,
            updates: Default::default(),
        };
        let work = Work::new();
        let t = Instant::now();
        let built = Targets::build(&src, &work);
        println!(
            "build: {:?} for {} rows ({} clone files)",
            t.elapsed(),
            built.groups.iter().map(|g| g.rows.len()).sum::<usize>(),
            projects * pkgs * files
        );
        let t = Instant::now();
        let sp = scanner.space(&root);
        println!(
            "space(root) as the Explorer asks on the UI thread: {:?} ({sp:?})",
            t.elapsed()
        );
    }

    /// Look at real projects (read-only): `MC_REAL_ROOTS=dir1:dir2 cargo test
    /// --release real_projects -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_projects_listing() {
        let Some(roots) = std::env::var_os("MC_REAL_ROOTS") else {
            return;
        };
        let home = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
        for root in std::env::split_paths(&roots) {
            let scanner = Scanner::new(8);
            let t = Instant::now();
            let node = scanner.scan_root(&root);
            assert!(scanner.wait_idle(Duration::from_secs(900)));
            let scan = t.elapsed();
            let policy = Policy::new(&home, &home.join("ToBeDeleted-test-nonexistent"));
            let src = BuildSource {
                walked: Default::default(),
                root: Arc::clone(&node),
                home: home.clone(),
                view: scanner.view(),
                scan_idle: true,
                policy: Arc::new(policy),
                entries: Vec::new(),
                runtime_extra: Vec::new(),
                ran: HashSet::new(),
                closed: HashSet::new(),
                apps: None,
                temp: None,
                extras: Default::default(),
                dups: Default::default(),
                dups_root: None,
                updates: Default::default(),
            };
            let t = Instant::now();
            let built = Targets::build(&src, &Work::new());
            println!(
                "== {} (scan {scan:?}, build {:?})",
                root.display(),
                t.elapsed()
            );
            if built.groups.is_empty() {
                println!("   (nothing listed)");
            }
            for g in &built.groups {
                println!("   {} [{}] {} rows", g.title, g.subtitle, g.rows.len());
                for r in g.rows.iter().take(14) {
                    println!(
                        "      {}{}  {} (frees {:?})",
                        r.row.name.to_string_lossy(),
                        if r.kept { " (kept)" } else { "" },
                        crate::fmt::human_size(r.row.disk),
                        r.row.frees.map(crate::fmt::human_size)
                    );
                }
                if g.rows.len() > 14 {
                    println!("      ... and {} more", g.rows.len() - 14);
                }
            }
        }
    }
}
