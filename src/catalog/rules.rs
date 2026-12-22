//! The rule catalog (`data/catalog/`, refreshed by `scripts/sync-catalog.py`):
//! Homebrew's cask data and Kudu's cache rules, compiled in. The data only
//! names candidates; the path rules here, `Policy` and the usual checks decide.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

use super::appfiles::{AppPart, BIG_VENDORS, PROFILE_WARN, Tier, shares_id};
use super::apppolicy::is_apple_id;
use super::apps::{AppBundle, InstalledIndex, plain_component, squash, vendor_of};
use super::appsdata::AppGroup;
use super::leftovers::{
    LeftoverGroup, MIN_IDLE_DAYS, id_of, plist_program, program_gone, touched_since,
};
use super::receipts::ReceiptSet;
use super::sdkids::{
    PROTECTED_VENDOR_NOTE, SHARED_SDK_NOTE, brew_service, shared_sdk, vendor_protected,
};
use super::tools::{Mode, ToolEntry};
use crate::safety::keeps_offline_data;

const CASKS: &str = include_str!("../../data/catalog/casks.jsonl");

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Cask {
    #[serde(rename = "t")]
    pub token: String,
    /// App bundle file names.
    #[serde(rename = "a", default)]
    pub apps: Vec<String>,
    #[serde(rename = "q", default)]
    pub quit: Vec<String>,
    #[serde(rename = "p", default)]
    pub pkgutil: Vec<String>,
    #[serde(rename = "l", default)]
    pub launchctl: Vec<String>,
    #[serde(rename = "z", default)]
    pub zap: Vec<String>,
}

fn lines<T: serde::de::DeserializeOwned>(text: &str) -> Vec<T> {
    text.lines()
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(x) => Some(x),
            Err(e) => {
                log::warn!("catalog line skipped: {e}");
                None
            }
        })
        .collect()
}

/// Every shipped cask, parsed once.
pub fn casks() -> &'static [Cask] {
    static CACHE: OnceLock<Vec<Cask>> = OnceLock::new();
    CACHE.get_or_init(|| lines(CASKS))
}

const KUDU: &str = include_str!("../../data/catalog/kudu-darwin.jsonl");

/// One of Kudu's cache rules.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct KuduRule {
    pub id: String,
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "p")]
    pub paths: Vec<String>,
}

pub fn kudu() -> &'static [KuduRule] {
    static CACHE: OnceLock<Vec<KuduRule>> = OnceLock::new();
    CACHE.get_or_init(|| lines(KUDU))
}

/// The one glob in the middle of a path: a Chromium browser's extra profiles.
const PROFILES: &str = "/Profile */";

fn expand_kudu(pattern: &str, roots: &Roots) -> Vec<PathBuf> {
    let Some((base, rest)) = pattern.split_once(PROFILES) else {
        return expand(pattern, roots);
    };
    let Some(base_dir) = base.strip_prefix("~/") else {
        return Vec::new();
    };
    let Ok(rd) = fs::read_dir(roots.home.join(base_dir)) else {
        return Vec::new();
    };
    let mut profiles: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("Profile ") && !n.contains('*'))
        .collect();
    profiles.sort();
    profiles
        .iter()
        .flat_map(|p| expand(&format!("{base}/{p}/{rest}"), roots))
        .collect()
}

/// Kudu names some things we treat more carefully elsewhere, or not at all:
/// Apple's caches, Xcode's device symbols and device firmware.
fn left_to_others(path: &Path) -> bool {
    path.components().any(|c| {
        let c = c.as_os_str().to_string_lossy();
        c.starts_with("com.apple.")
            || c.ends_with("DeviceSupport")
            || c.ends_with("Software Updates")
            // The Logs section lists these, keeping recent and open ones.
            || c == "Logs"
    })
}

fn kudu_entries_from(rules: &[KuduRule], home: &Path, have: &[ToolEntry]) -> Vec<ToolEntry> {
    // Kudu's rules name home folders only; `lib` is never asked for.
    let roots = Roots {
        home,
        lib: Path::new("/Library"),
    };
    let mut out: Vec<ToolEntry> = Vec::new();
    for rule in rules {
        // Apps that keep downloads or media in their caches are left to the
        // app-cache rows, which warn about it.
        if keeps_offline_data(&rule.id) || keeps_offline_data(&rule.name) {
            continue;
        }
        for path in rule
            .paths
            .iter()
            .filter(|p| p.starts_with("~/"))
            .flat_map(|p| expand_kudu(p, &roots))
        {
            let covered = have
                .iter()
                .chain(&out)
                .any(|e| path.starts_with(&e.path) || e.path.starts_with(&path));
            if covered || left_to_others(&path) {
                continue;
            }
            let rel = path
                .strip_prefix(home)
                .map_or_else(|_| String::new(), |r| r.display().to_string());
            let label: Vec<&str> = rel.rsplit('/').take(2).collect();
            out.push(ToolEntry {
                id: format!("kudu:{}:{rel}", rule.id),
                tool: rule.name.clone(),
                label: label.into_iter().rev().collect::<Vec<_>>().join("/"),
                path,
                regen: "downloaded or rebuilt by the app when it needs it".to_string(),
                mode: Mode::Folder,
                note: Some("named by Kudu's cleanup rules".to_string()),
            });
        }
    }
    out
}

/// Application cache folders Kudu's rules name that no tool entry covers.
pub fn kudu_entries(home: &Path, have: &[ToolEntry]) -> Vec<ToolEntry> {
    kudu_entries_from(kudu(), home, have)
}

/// Where `~` and `/Library` point (a sandbox in tests).
#[derive(Clone, Copy, Debug)]
pub struct Roots<'a> {
    pub home: &'a Path,
    pub lib: &'a Path,
}

const SYSTEM_LIBRARY: &[&str] = &[
    "Application Support",
    "Caches",
    "Preferences",
    "LaunchAgents",
    "LaunchDaemons",
    "PrivilegedHelperTools",
    "PreferencePanes",
    "Logs",
];
/// Trees of `~/Library` the data may never name: synced folders (a move there
/// removes the file from every device) and credentials or messages.
const NEVER_LIBRARY: &[&str] = &[
    "Accounts",
    "Calendars",
    "CloudStorage",
    "Keychains",
    "Mail",
    "Messages",
    "Mobile Documents",
    "Safari",
];
const SECRET_DIRS: &[&str] = &[".ssh", ".gnupg", ".aws", ".kube"];
const MIN_DOT_NAME: usize = 5;
const MIN_GLOB_PREFIX: usize = 5;

/// The base folder and the components below it, if the pattern has a shape
/// that may be offered. A `*` is allowed in the last component only, after at
/// least [`MIN_GLOB_PREFIX`] literal characters.
fn shape<'a, 'p>(pattern: &'p str, roots: &Roots<'a>) -> Option<(&'a Path, Vec<&'p str>)> {
    let (base, rest, home) = if let Some(rest) = pattern.strip_prefix("~/") {
        (roots.home, rest, true)
    } else {
        (roots.lib, pattern.strip_prefix("/Library/")?, false)
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let (last, parents) = parts.split_last()?;
    if parts.iter().any(|p| matches!(*p, "" | "." | ".."))
        || parents.iter().any(|p| p.contains('*'))
        || (last.contains('*') && last.split('*').next()?.chars().count() < MIN_GLOB_PREFIX)
    {
        return None;
    }
    let first = parts[0];
    let ok = if !home {
        parts.len() >= 2 && SYSTEM_LIBRARY.contains(&first)
    } else {
        match first {
            "Library" => parts.len() >= 3 && !NEVER_LIBRARY.contains(&parts[1]),
            ".config" | ".cache" => parts.len() >= 2,
            ".local" => parts.len() >= 3 && parts[1] == "share",
            ".Trash" => false,
            _ => {
                first.starts_with('.')
                    && !SECRET_DIRS.contains(&first)
                    && first.chars().count() > MIN_DOT_NAME
            }
        }
    };
    ok.then_some((base, parts))
}

/// `*` matching on one file name.
fn matches_name(pattern: &str, name: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(last) = pieces.pop() else {
        return rest.is_empty();
    };
    for piece in pieces {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Is `dir` really where it says, below `base`, with no link on the way?
fn unlinked(base: &Path, dir: &Path) -> bool {
    let (Ok(rel), Ok(real_base), Ok(real)) = (
        dir.strip_prefix(base),
        fs::canonicalize(base),
        fs::canonicalize(dir),
    ) else {
        return false;
    };
    real == real_base.join(rel)
}

/// The existing paths a catalog pattern names. A path that is a link is
/// returned as the link; a path reached through a linked folder is not
/// returned at all.
pub fn expand(pattern: &str, roots: &Roots) -> Vec<PathBuf> {
    let Some((base, parts)) = shape(pattern, roots) else {
        return Vec::new();
    };
    let Some((last, parents)) = parts.split_last() else {
        return Vec::new();
    };
    let dir = parents.iter().fold(base.to_path_buf(), |d, p| d.join(p));
    if !last.contains('*') {
        let path = dir.join(last);
        return if fs::symlink_metadata(&path).is_ok() && unlinked(base, &dir) {
            vec![path]
        } else {
            Vec::new()
        };
    }
    if !unlinked(base, &dir) {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| matches_name(last, n))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Words in a folder name that mean a browser, mail or password manager.
const PROFILE_WORDS: &[&str] = &[
    "chrome",
    "chromium",
    "firefox",
    "microsoft edge",
    "edgemac",
    "brave",
    "opera",
    "vivaldi",
    "company.thebrowser",
    "safari",
    "mail",
    "thunderbird",
    "outlook",
    "1password",
    "agilebits",
    "bitwarden",
    "lastpass",
    "dashlane",
    "keepass",
    "wallet",
    "keychain",
    "bitcoin",
    "monero",
    "wasabi",
    "electrum",
    "exodus",
    "ethereum",
];
/// Library folders that hold nothing of the user's own.
const DISPOSABLE: &[&str] = &["Caches", "Logs", "Saved Application State", "HTTPStorages"];

/// Does this path likely hold a browser, mail or password-manager profile?
pub fn is_profile_data(path: &Path, roots: &Roots) -> bool {
    let Ok(rel) = path
        .strip_prefix(roots.home)
        .or_else(|_| path.strip_prefix(roots.lib))
    else {
        return false;
    };
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let disposable = parts
        .iter()
        .take(2)
        .any(|p| DISPOSABLE.iter().any(|d| d.eq_ignore_ascii_case(p)));
    !disposable
        && parts
            .iter()
            .any(|p| PROFILE_WORDS.iter().any(|w| p.contains(w)))
}

/// The casks that describe one app: the one whose Caskroom entry the app came
/// from; else those naming one of its ids (`quit`) or receipts (`pkgutil`),
/// narrowed to those that also name the bundle. Never matched by name alone.
pub fn cask_matches<'a>(
    casks: &'a [Cask],
    ids: &BTreeSet<String>,
    receipt_ids: &BTreeSet<String>,
    token: Option<&str>,
    bundle_file: &str,
) -> Vec<&'a Cask> {
    // A cask we know by its Caskroom entry wins; one we do not ship says
    // nothing, and no sibling stands in for it.
    if let Some(t) = token {
        return casks.iter().filter(|c| c.token == t).collect();
    }
    let found: Vec<&Cask> = casks
        .iter()
        .filter(|c| {
            c.quit.iter().any(|q| ids.contains(q))
                || c.pkgutil.iter().any(|p| receipt_ids.contains(p))
        })
        .collect();
    let named: Vec<&Cask> = found
        .iter()
        .copied()
        .filter(|c| c.apps.iter().any(|a| a.eq_ignore_ascii_case(bundle_file)))
        .collect();
    match named.len() {
        0 if found.len() > 1 => Vec::new(),
        0 => found,
        _ => named,
    }
}

/// What a cask's zap paths and launch labels name on this disk. Apple's names
/// are never taken, whatever the data says.
fn cask_paths(cask: &Cask, roots: &Roots) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = cask.zap.iter().flat_map(|z| expand(z, roots)).collect();
    for label in cask.launchctl.iter().filter(|l| plain_component(l)) {
        let file = format!("{label}.plist");
        for dir in [
            roots.lib.join("LaunchDaemons"),
            roots.lib.join("LaunchAgents"),
            roots.home.join("Library/LaunchAgents"),
        ] {
            let path = dir.join(&file);
            if fs::symlink_metadata(&path).is_ok() {
                out.push(path);
            }
        }
    }
    out.retain(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| !n.starts_with("com.apple."))
    });
    out.sort();
    out.dedup();
    out
}

fn catalog_part(path: PathBuf, token: &str, roots: &Roots) -> AppPart {
    let warn = if is_profile_data(&path, roots) {
        PROFILE_WARN.to_string()
    } else {
        format!("Listed by Homebrew cask `{token}`; check that it is not data you want")
    };
    AppPart {
        label: format!("listed by Homebrew cask `{token}`"),
        outside_home: !path.starts_with(roots.home),
        path,
        shared_vendor: false,
        temp: false,
        locked: None,
        tier: Tier::Likely,
        warn: Some(warn),
    }
}

/// An app's own ids: its bundle id and its helpers' under it.
fn ids_of(app: &AppBundle) -> BTreeSet<String> {
    let child = format!("{}.", app.id);
    std::iter::once(app.id.clone())
        .chain(
            super::apps::nested_bundles(&app.path)
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| id.starts_with(&child)),
        )
        .collect()
}

/// Add to each installed app what its cask lists. A cask that two bundles
/// match says nothing about either; an app that shares its id gets nothing.
pub fn add_catalog_parts(
    installed: &mut [AppGroup],
    casks: &[Cask],
    siblings: &[AppBundle],
    receipts: &ReceiptSet,
    roots: &Roots,
) {
    let matches: Vec<Vec<&Cask>> = installed
        .iter()
        .map(|g| {
            let a = &g.app;
            if is_apple_id(&a.id) || shares_id(a, siblings) {
                return Vec::new();
            }
            let ids = ids_of(a);
            let receipt_ids = receipts
                .receipts
                .iter()
                .filter(|r| !r.is_apple() && r.belongs_to(&a.path, &ids))
                .map(|r| r.id.clone())
                .collect();
            let token = g
                .managed
                .as_ref()
                .and_then(|m| m.id.strip_prefix("app:brew:"));
            let file = a.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            cask_matches(casks, &ids, &receipt_ids, token, file)
        })
        .collect();
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for c in matches.iter().flatten() {
        *uses.entry(c.token.as_str()).or_default() += 1;
    }
    let found: Vec<Vec<(PathBuf, &str)>> = matches
        .iter()
        .map(|m| {
            m.iter()
                .filter(|c| uses[c.token.as_str()] == 1)
                .flat_map(|c| {
                    cask_paths(c, roots)
                        .into_iter()
                        .map(|p| (p, c.token.as_str()))
                })
                .collect()
        })
        .collect();
    let mut wanted: HashMap<&Path, usize> = HashMap::new();
    for (path, _) in found.iter().flatten() {
        *wanted.entry(path.as_path()).or_default() += 1;
    }
    let theirs: Vec<Vec<PathBuf>> = installed
        .iter()
        .map(|g| g.parts.iter().map(|p| p.path.clone()).collect())
        .collect();
    for (i, (group, paths)) in installed.iter_mut().zip(&found).enumerate() {
        for (path, token) in paths {
            let shared = wanted[path.as_path()] > 1
                || theirs
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j != i && overlaps(path, other))
                || of_another_app(path, &group.app, siblings);
            if !shared && !group.parts.iter().any(|p| path.starts_with(&p.path)) {
                group.parts.push(catalog_part(path.clone(), token, roots));
            }
        }
    }
}

/// Is this path named for another installed app: its id, or a folder called
/// after its vendor (`Application Support/Microsoft`)?
fn of_another_app(path: &Path, own: &AppBundle, all: &[AppBundle]) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    let id = id_of(name).map(|i| i.to_ascii_lowercase());
    let child_of =
        |child: &str, parent: &str| child == parent || child.starts_with(&format!("{parent}."));
    let own_id = own.id.to_ascii_lowercase();
    if id.as_deref().is_some_and(|i| child_of(i, &own_id)) {
        return false;
    }
    all.iter().filter(|a| a.path != own.path).any(|a| {
        let other = a.id.to_ascii_lowercase();
        id.as_deref().is_some_and(|i| child_of(i, &other))
            || other
                .split('.')
                .nth(1)
                .is_some_and(|v| v.eq_ignore_ascii_case(name))
    })
}

/// Could a cask's id stand for something here? Homebrew writes patterns
/// (`org.virtualbox.pkg.*`); one we cannot evaluate counts as present, because
/// only a proven absence may call something a leftover.
fn may_be_present(pattern: &str, known: &[String]) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    if pattern.contains(['(', '|', '/', '[', '?', '+', '^', '$', '\\']) {
        return true;
    }
    let Some((prefix, _)) = pattern.split_once('*') else {
        return known.contains(&pattern);
    };
    prefix.len() < MIN_GLOB_PREFIX || known.iter().any(|id| id.starts_with(prefix))
}

/// Is anything the cask describes on this Mac? By its Caskroom entry, its ids,
/// its receipts or the names of its bundles.
fn cask_installed(
    c: &Cask,
    index: &InstalledIndex,
    known: &[String],
    tokens: &BTreeSet<String>,
) -> bool {
    tokens.contains(&c.token)
        || c.quit
            .iter()
            .chain(&c.pkgutil)
            .any(|id| may_be_present(id, known) || index.has_id(id))
        || c.apps.iter().any(|name| {
            index.apps.iter().any(|a| {
                a.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        })
}

fn overlaps(path: &Path, others: &[PathBuf]) -> bool {
    others
        .iter()
        .any(|o| path.starts_with(o) || o.starts_with(path))
}

/// Could something that is installed still own this path? A launch item counts
/// only when its program is gone, and a file named by id is left alone while
/// its vendor still has an app (the same proof our own leftovers need).
fn still_used(path: &Path, index: &InstalledIndex) -> bool {
    let launch_item = path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|d| d == "LaunchAgents" || d == "LaunchDaemons");
    if launch_item && !plist_program(path).is_some_and(|prog| program_gone(&prog, index)) {
        return true;
    }
    path.file_name()
        .and_then(|n| n.to_str())
        .and_then(id_of)
        .is_some_and(|id| {
            index.has_id(&id)
                || index.vendor_has_app(&id) && !BIG_VENDORS.contains(&vendor_of(&id).as_str())
        })
}

/// Leftover groups for casks whose app is not installed. `listed` holds the
/// paths installed apps already have: those are never leftovers.
#[allow(clippy::too_many_arguments)]
pub fn add_catalog_leftovers(
    found: &mut Vec<LeftoverGroup>,
    casks: &[Cask],
    index: &InstalledIndex,
    listed: &[PathBuf],
    receipts: &ReceiptSet,
    roots: &Roots,
    running: &[PathBuf],
    tokens: &BTreeSet<String>,
    now: i64,
) {
    if !index.spotlight_ok {
        return;
    }
    let known: Vec<String> = receipts
        .receipts
        .iter()
        .map(|r| &r.id)
        .chain(index.apps.iter().map(|a| &a.id))
        .chain(&index.nested_ids)
        .map(|id| id.to_ascii_lowercase())
        .collect();
    let (here, gone): (Vec<&Cask>, Vec<&Cask>) = casks
        .iter()
        .partition(|c| cask_installed(c, index, &known, tokens));
    // Our own leftovers' rule: dot-folders, `~/.config` and SDKs are often
    // used without the app (command-line tools), so only per-app places count.
    let sdk = roots.home.join("Library/Android");
    let per_app = |p: &Path| {
        (p.starts_with(roots.home.join("Library")) || p.starts_with(roots.lib))
            && !p.starts_with(&sdk)
    };
    let mut taken: Vec<PathBuf> = here.iter().flat_map(|c| cask_paths(c, roots)).collect();
    taken.extend(listed.iter().cloned());
    taken.extend(
        found
            .iter()
            .flat_map(|g| g.parts.iter().map(|p| p.path.clone())),
    );
    let idle_before = now - MIN_IDLE_DAYS * 86_400;
    for cask in gone {
        // Without an id nothing proves the app is gone; a partial receipt
        // list cannot prove a package is.
        if cask.quit.is_empty() && cask.pkgutil.is_empty()
            || !cask.pkgutil.is_empty() && !receipts.ok
        {
            continue;
        }
        let squashed = squash(&cask.token);
        if index
            .unreadable
            .iter()
            .any(|u| squashed.contains(u.as_str()))
        {
            continue;
        }
        let parts: Vec<AppPart> = cask_paths(cask, roots)
            .into_iter()
            .filter(|p| per_app(p) && !overlaps(p, &taken) && !still_used(p, index))
            .filter(|p| !index.claims(p))
            .map(|p| catalog_part(p, &cask.token, roots))
            .collect();
        let ids: Vec<String> = cask
            .quit
            .iter()
            .chain(&cask.pkgutil)
            .chain(&cask.launchctl)
            .cloned()
            .chain(
                parts
                    .iter()
                    .filter_map(|p| id_of(p.path.file_name()?.to_str()?)),
            )
            .collect();
        if ids.iter().any(|i| brew_service(i)) {
            continue;
        }
        if parts.is_empty()
            || touched_since(&parts, idle_before)
            || running
                .iter()
                .any(|r| parts.iter().any(|p| r.starts_with(&p.path)))
        {
            continue;
        }
        taken.extend(parts.iter().map(|p| p.path.clone()));
        found.push(LeftoverGroup {
            id: cask.token.clone(),
            reason: format!(
                "Homebrew's data lists these as {}'s; {} is not installed",
                cask.token, cask.token
            ),
            note: ids
                .iter()
                .find_map(|i| {
                    if shared_sdk(i) {
                        Some(SHARED_SDK_NOTE)
                    } else {
                        vendor_protected(i).then_some(PROTECTED_VENDOR_NOTE)
                    }
                })
                .map(str::to_string),
            parts,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib) = (root.join("home"), root.join("Library"));
        for f in [
            "home/Library/Caches/com.foo.app/x",
            "home/Library/Preferences/com.foo.app.plist",
            "home/Library/Preferences/com.foo.app.helper.plist",
            "home/Documents/keep",
            "home/.ssh/id",
            "home/.foorc",
            "Library/LaunchDaemons/com.foo.plist",
        ] {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        (d, home, lib)
    }

    #[test]
    fn shipped_file_parses_and_is_not_empty() {
        assert_eq!(casks().len(), CASKS.lines().count());
        assert!(casks().len() > 1000);
        assert!(casks().iter().all(|c| !c.token.is_empty()));
    }

    #[test]
    fn every_shipped_path_has_an_allowed_shape() {
        let roots = Roots {
            home: Path::new("/h"),
            lib: Path::new("/l"),
        };
        for c in casks() {
            for z in &c.zap {
                assert!(shape(z, &roots).is_some(), "{}: {z}", c.token);
            }
        }
    }

    #[test]
    fn expand_finds_literal_and_last_component_glob() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("~/Library/Caches/com.foo.app", &r),
            [home.join("Library/Caches/com.foo.app")]
        );
        assert_eq!(
            expand("~/Library/Preferences/com.foo.*.plist", &r),
            [
                home.join("Library/Preferences/com.foo.app.helper.plist"),
                home.join("Library/Preferences/com.foo.app.plist")
            ]
        );
        assert_eq!(expand("~/.foorc", &r), [home.join(".foorc")]);
        assert!(expand("~/Library/Caches/com.gone", &r).is_empty());
    }

    #[test]
    fn expand_drops_dotdot_relative_outside_roots_mid_glob_and_broad_glob() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        for p in [
            "~/Library/Caches/../../Documents",
            "Library/Caches/com.foo.app",
            "~/Documents/keep",
            "/usr/local/x",
            "~/Library/*/com.foo.app",
            "~/Library/Caches/*",
            "~/Library/Preferences/com.*",
            "~/Library/Caches",
        ] {
            assert!(expand(p, &r).is_empty(), "{p}");
        }
    }

    #[test]
    fn expand_drops_secret_dirs() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        for p in ["~/.ssh", "~/.ssh/id", "~/.gnupg", "~/.aws", "~/.kube"] {
            assert!(expand(p, &r).is_empty(), "{p}");
        }
    }

    #[test]
    fn expand_maps_library_to_the_given_lib() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("/Library/LaunchDaemons/com.foo.plist", &r),
            [lib.join("LaunchDaemons/com.foo.plist")]
        );
    }

    #[test]
    fn expand_returns_a_link_itself_and_never_goes_through_one() {
        let (_d, home, lib) = sandbox();
        std::os::unix::fs::symlink(
            home.join("Documents"),
            home.join("Library/Caches/com.linked"),
        )
        .unwrap();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("~/Library/Caches/com.linked", &r),
            [home.join("Library/Caches/com.linked")]
        );
        assert!(expand("~/Library/Caches/com.linked/keep", &r).is_empty());
    }

    #[test]
    fn profile_data_paths_are_flagged() {
        let r = Roots {
            home: Path::new("/h"),
            lib: Path::new("/l"),
        };
        for p in [
            "/h/Library/Application Support/Google/Chrome",
            "/h/Library/Containers/com.apple.mail",
            "/h/Library/Group Containers/2BUA8C4S2C.com.1password",
        ] {
            assert!(is_profile_data(Path::new(p), &r), "{p}");
        }
        for p in [
            "/h/Library/Caches/Google/Chrome",
            "/h/Library/Application Support/Code",
        ] {
            assert!(!is_profile_data(Path::new(p), &r), "{p}");
        }
    }
}

#[cfg(test)]
mod match_tests {
    use super::*;
    use crate::catalog::appfiles::{AppPart, Tier};
    use crate::catalog::appmgr::ManagedApp;
    use crate::catalog::apps::{AppBundle, InstalledIndex};
    use crate::catalog::appsdata::AppGroup;
    use crate::catalog::command::CommandSpec;
    use crate::catalog::receipts::{Receipt, ReceiptSet};

    const LATER: i64 = 4_000_000_000;

    fn cask(token: &str, quit: &[&str], zap: &[&str]) -> Cask {
        Cask {
            token: token.into(),
            quit: quit.iter().map(|s| s.to_string()).collect(),
            zap: zap.iter().map(|s| s.to_string()).collect(),
            ..Cask::default()
        }
    }

    fn app(path: &str, id: &str) -> AppBundle {
        AppBundle {
            path: path.into(),
            id: id.into(),
            name: id.into(),
            version: String::new(),
            executable: PathBuf::new(),
            owner: "u".into(),
            last_used: 0,
        }
    }

    fn group(path: &str, id: &str) -> AppGroup {
        AppGroup {
            app: app(path, id),
            parts: Vec::new(),
            managed: None,
        }
    }

    struct Env {
        _d: tempfile::TempDir,
        home: PathBuf,
        lib: PathBuf,
    }

    fn env(files: &[&str]) -> Env {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib) = (root.join("home"), root.join("Library"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&lib).unwrap();
        for f in files {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        Env { _d: d, home, lib }
    }

    impl Env {
        fn roots(&self) -> Roots<'_> {
            Roots {
                home: &self.home,
                lib: &self.lib,
            }
        }
    }

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn tokens(m: &[&Cask]) -> Vec<String> {
        m.iter().map(|c| c.token.clone()).collect()
    }

    fn receipt(id: &str) -> Receipt {
        Receipt {
            id: id.into(),
            install_location: "/Applications".into(),
            installed: 1,
            version: "1".into(),
            volume: "/".into(),
            files: Vec::new(),
            dropped: 0,
        }
    }

    #[test]
    fn matches_by_quit_id_pkgutil_or_token_and_never_by_name() {
        let mut pkg = cask("by-pkg", &[], &[]);
        pkg.pkgutil = vec!["com.foo.pkg".into()];
        let mut named = cask("by-name", &[], &[]);
        named.apps = vec!["Foo.app".into()];
        let casks = [cask("by-quit", &["com.foo"], &[]), pkg, named];
        let m = |ids: &[&str], r: &[&str], t: Option<&str>| {
            tokens(&cask_matches(&casks, &set(ids), &set(r), t, "Foo.app"))
        };
        assert_eq!(m(&["com.foo"], &[], None), ["by-quit"]);
        assert_eq!(m(&["com.x"], &["com.foo.pkg"], None), ["by-pkg"]);
        assert_eq!(m(&["com.x"], &[], Some("by-name")), ["by-name"]);
        assert_eq!(m(&["com.foo"], &[], Some("by-pkg")), ["by-pkg"]);
        assert!(m(&["com.x"], &[], None).is_empty());
    }

    #[test]
    fn of_several_matches_the_one_naming_the_bundle_wins() {
        let mut a = cask("foo", &["com.foo"], &[]);
        a.apps = vec!["Foo.app".into()];
        let mut b = cask("foo@beta", &["com.foo"], &[]);
        b.apps = vec!["Foo Beta.app".into()];
        let casks = [a, b];
        let got = cask_matches(&casks, &set(&["com.foo"]), &set(&[]), None, "Foo.app");
        assert_eq!(tokens(&got), ["foo"]);
    }

    #[test]
    fn catalog_rows_are_likely_warned_and_skip_bulk_marks() {
        let e = env(&[
            "home/Library/Application Support/Foo/x",
            "home/Library/Application Support/Google/Chrome/x",
            "Library/LaunchDaemons/com.foo.helper.plist",
        ]);
        let mut c = cask(
            "foo",
            &["com.foo"],
            &[
                "~/Library/Application Support/Foo",
                "~/Library/Application Support/Google/Chrome",
            ],
        );
        c.launchctl = vec!["com.foo.helper".into()];
        let mut installed = [group("/Applications/Foo.app", "com.foo")];
        add_catalog_parts(
            &mut installed,
            &[c],
            &[],
            &ReceiptSet::default(),
            &e.roots(),
        );
        let parts = &installed[0].parts;
        assert_eq!(parts.len(), 3, "{parts:?}");
        for p in parts {
            assert_eq!(p.tier, Tier::Likely);
            assert!(p.kept() && p.warn.is_some(), "{p:?}");
        }
        assert!(
            parts
                .iter()
                .any(|p| p.outside_home && p.path.ends_with("com.foo.helper.plist"))
        );
        let chrome = parts.iter().find(|p| p.path.ends_with("Chrome")).unwrap();
        assert_eq!(chrome.warn.as_deref(), Some(PROFILE_WARN));
    }

    #[test]
    fn apple_named_and_already_listed_paths_are_not_added() {
        let e = env(&[
            "home/Library/Preferences/com.apple.foo.plist",
            "home/Library/Caches/com.foo/x",
        ]);
        let c = cask(
            "foo",
            &["com.foo"],
            &[
                "~/Library/Preferences/com.apple.foo.plist",
                "~/Library/Caches/com.foo",
            ],
        );
        let mut installed = [group("/Applications/Foo.app", "com.foo")];
        installed[0].parts.push(AppPart {
            path: e.home.join("Library/Caches/com.foo"),
            label: "Caches".into(),
            shared_vendor: false,
            outside_home: false,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        });
        add_catalog_parts(
            &mut installed,
            &[c],
            &[],
            &ReceiptSet::default(),
            &e.roots(),
        );
        assert_eq!(installed[0].parts.len(), 1);
    }

    #[test]
    fn two_installed_bundles_drop_the_cask_and_shared_ids_get_nothing() {
        let e = env(&["home/Library/Caches/com.foo.x/y"]);
        let c = [cask(
            "foo",
            &["com.a", "com.b"],
            &["~/Library/Caches/com.foo.x"],
        )];
        let mut two = [
            group("/Applications/A.app", "com.a"),
            group("/Applications/B.app", "com.b"),
        ];
        add_catalog_parts(&mut two, &c, &[], &ReceiptSet::default(), &e.roots());
        assert!(two.iter().all(|g| g.parts.is_empty()));

        let c = [cask("foo", &["com.a"], &["~/Library/Caches/com.foo.x"])];
        let mut one = [group("/Applications/A.app", "com.a")];
        let sibling = app("/Applications/A beta.app", "com.a");
        add_catalog_parts(&mut one, &c, &[sibling], &ReceiptSet::default(), &e.roots());
        assert!(one[0].parts.is_empty());
    }

    #[test]
    fn brew_owned_app_gets_zap_rows_and_its_command_has_no_zap() {
        let e = env(&["home/Library/Caches/com.foo.x/y"]);
        let c = [cask("foo", &[], &["~/Library/Caches/com.foo.x"])];
        let mut g = [group("/Applications/Foo.app", "com.foo")];
        let spec = CommandSpec::new("/opt/homebrew/bin/brew", &["uninstall", "--cask", "foo"]);
        g[0].managed = Some(ManagedApp {
            id: "app:brew:foo".into(),
            spec,
        });
        add_catalog_parts(&mut g, &c, &[], &ReceiptSet::default(), &e.roots());
        assert_eq!(g[0].parts.len(), 1);
        let m = g[0].managed.as_ref().unwrap();
        assert!(!m.spec.args.iter().any(|a| a == "--zap"));
    }

    fn index(ids: &[(&str, &str)]) -> InstalledIndex {
        InstalledIndex {
            apps: ids.iter().map(|(p, i)| app(p, i)).collect(),
            spotlight_ok: true,
            ..InstalledIndex::default()
        }
    }

    fn leftovers(e: &Env, casks: &[Cask], idx: &InstalledIndex, now: i64) -> Vec<String> {
        let mut found = Vec::new();
        let receipts = ReceiptSet {
            receipts: vec![receipt("com.here.pkg")],
            ok: true,
        };
        add_catalog_leftovers(
            &mut found,
            casks,
            idx,
            &[],
            &receipts,
            &e.roots(),
            &[],
            &set(&[]),
            now,
        );
        found.into_iter().map(|g| g.id).collect()
    }

    #[test]
    fn an_uninstalled_cask_becomes_a_group_unless_recent() {
        let e = env(&["home/Library/Caches/com.foo.x/y"]);
        let c = [cask("foo", &["com.foo"], &["~/Library/Caches/com.foo.x"])];
        assert_eq!(leftovers(&e, &c, &index(&[]), LATER), ["foo"]);
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        assert!(leftovers(&e, &c, &index(&[]), now).is_empty());
    }

    #[test]
    fn an_installed_id_receipt_or_name_or_no_id_suppresses_it() {
        let e = env(&["home/Library/Caches/com.foo.x/y"]);
        let zap = &["~/Library/Caches/com.foo.x"];
        let c = [cask("foo", &["com.foo"], zap)];
        let installed = index(&[("/Applications/Foo.app", "com.foo")]);
        assert!(leftovers(&e, &c, &installed, LATER).is_empty());
        let mut pkg = cask("foo", &[], zap);
        pkg.pkgutil = vec!["com.here.pkg".into()];
        assert!(leftovers(&e, &[pkg], &index(&[]), LATER).is_empty());
        let mut named = cask("foo", &["com.foo"], zap);
        named.apps = vec!["Bar.app".into()];
        let bar = index(&[("/Applications/Bar.app", "com.bar")]);
        assert!(leftovers(&e, &[named], &bar, LATER).is_empty());
        assert!(leftovers(&e, &[cask("foo", &[], zap)], &index(&[]), LATER).is_empty());
    }

    #[test]
    fn a_launch_item_whose_program_still_exists_is_not_a_leftover() {
        let e = env(&["home/bin/updater", "home/Library/Caches/com.gone.x/y"]);
        let dir = e.home.join("Library/LaunchAgents");
        fs::create_dir_all(&dir).unwrap();
        for (name, program) in [("live", "bin/updater"), ("dead", "bin/nothing")] {
            fs::write(
                dir.join(format!("com.other.{name}.plist")),
                format!(
                    r#"<?xml version="1.0"?><plist version="1.0"><dict><key>Program</key><string>{}</string></dict></plist>"#,
                    e.home.join(program).display()
                ),
            )
            .unwrap();
        }
        let mut c = cask("gone", &["com.gone"], &["~/Library/Caches/com.gone.x"]);
        c.launchctl = vec!["com.other.live".into(), "com.other.dead".into()];
        let mut found = Vec::new();
        let receipts = ReceiptSet::default();
        add_catalog_leftovers(
            &mut found,
            &[c],
            &index(&[]),
            &[],
            &receipts,
            &e.roots(),
            &[],
            &set(&[]),
            LATER,
        );
        let names: Vec<_> = found[0]
            .parts
            .iter()
            .map(|p| p.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["com.gone.x", "com.other.dead.plist"]);
    }

    #[test]
    fn a_file_named_for_an_installed_apps_vendor_is_not_a_leftover() {
        let e = env(&["home/Library/Preferences/com.vendor.tool.plist"]);
        let c = [cask(
            "gone",
            &["com.gone"],
            &["~/Library/Preferences/com.vendor.tool.plist"],
        )];
        let idx = index(&[("/Applications/V.app", "com.vendor.app")]);
        assert!(leftovers(&e, &c, &idx, LATER).is_empty());
    }

    #[test]
    fn a_wildcard_id_that_something_installed_fits_means_installed() {
        let e = env(&["Library/Application Support/VirtualBox/x"]);
        let mut c = cask(
            "virtualbox",
            &[],
            &["/Library/Application Support/VirtualBox"],
        );
        for id in ["com.here.*", "org.x.(a|b).pkg", "co*"] {
            c.pkgutil = vec![id.into()];
            assert!(
                leftovers(&e, &[c.clone()], &index(&[]), LATER).is_empty(),
                "{id}"
            );
        }
        c.pkgutil = vec!["org.gone.pkg.*".into()];
        assert_eq!(leftovers(&e, &[c], &index(&[]), LATER), ["virtualbox"]);
    }

    #[test]
    fn caskroom_running_and_a_partial_receipt_list_suppress_a_leftover() {
        let e = env(&["home/Library/Caches/com.foo.x/y"]);
        let c = [cask("foo", &["com.foo"], &["~/Library/Caches/com.foo.x"])];
        let run = |tokens: &[&str], running: &[PathBuf], c: &[Cask], ok: bool| {
            let mut found = Vec::new();
            let receipts = ReceiptSet {
                receipts: Vec::new(),
                ok,
            };
            let (idx, roots) = (index(&[]), e.roots());
            add_catalog_leftovers(
                &mut found,
                c,
                &idx,
                &[],
                &receipts,
                &roots,
                running,
                &set(tokens),
                LATER,
            );
            found.len()
        };
        assert_eq!(run(&[], &[], &c, true), 1);
        assert_eq!(run(&["foo"], &[], &c, true), 0);
        assert_eq!(
            run(&[], &[e.home.join("Library/Caches/com.foo.x/y")], &c, true),
            0
        );
        let mut pkg = c[0].clone();
        pkg.pkgutil = vec!["com.gone.pkg".into()];
        assert_eq!(run(&[], &[], &[pkg], false), 0);
    }

    #[test]
    fn leftovers_take_library_places_only_and_say_who_needs_care() {
        let e = env(&[
            "home/Library/Android/sdk/x",
            "home/.android/x",
            "home/Library/Caches/com.malwarebytes.x/y",
        ]);
        let c = [cask(
            "malwarebytes",
            &["com.malwarebytes.mbam"],
            &[
                "~/Library/Android/sdk",
                "~/.android",
                "~/Library/Caches/com.malwarebytes.x",
            ],
        )];
        let mut found = Vec::new();
        let receipts = ReceiptSet::default();
        add_catalog_leftovers(
            &mut found,
            &c,
            &index(&[]),
            &[],
            &receipts,
            &e.roots(),
            &[],
            &set(&[]),
            LATER,
        );
        assert_eq!(found[0].parts.len(), 1, "{:?}", found[0].parts);
        assert!(found[0].note.is_some(), "the vendor's own uninstaller");
    }

    #[test]
    fn synced_and_credential_folders_are_never_taken() {
        let e = env(&[
            "home/Library/Mobile Documents/iCloud~com~x/y",
            "home/Library/CloudStorage/Dropbox/y",
            "home/Library/Keychains/login/y",
        ]);
        for p in [
            "~/Library/Mobile Documents/iCloud~com~x",
            "~/Library/CloudStorage/Dropbox",
            "~/Library/Keychains/login",
        ] {
            assert!(expand(p, &e.roots()).is_empty(), "{p}");
        }
    }

    #[test]
    fn uninstall_drops_paths_another_installed_app_uses() {
        let e = env(&[
            "Library/LaunchDaemons/com.ms.licensing.plist",
            "home/Library/Application Support/Microsoft/x",
            "home/Library/Preferences/com.other.app.plist",
            "home/Library/Caches/com.ms.word.extra/x",
        ]);
        let mut word = cask(
            "word",
            &["com.ms.word"],
            &[
                "~/Library/Application Support/Microsoft",
                "~/Library/Preferences/com.other.app.plist",
                "~/Library/Caches/com.ms.word.extra",
            ],
        );
        word.launchctl = vec!["com.ms.licensing".into()];
        let mut excel = cask("excel", &["com.ms.excel"], &[]);
        excel.launchctl = vec!["com.ms.licensing".into()];
        let mut installed = [
            group("/Applications/Word.app", "com.ms.word"),
            group("/Applications/Excel.app", "com.microsoft.excel"),
        ];
        installed[1].app.id = "com.ms.excel".into();
        let siblings = [
            app("/Applications/Word.app", "com.ms.word"),
            app("/Applications/Excel.app", "com.ms.excel"),
            app("/Applications/Other.app", "com.other.app"),
            app("/Applications/Teams.app", "com.microsoft.teams"),
        ];
        add_catalog_parts(
            &mut installed,
            &[word, excel],
            &siblings,
            &ReceiptSet::default(),
            &e.roots(),
        );
        let names: Vec<_> = installed[0]
            .parts
            .iter()
            .map(|p| p.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["com.ms.word.extra"]);
    }

    #[test]
    fn a_path_an_installed_cask_lists_is_shared() {
        let e = env(&["home/Library/Caches/com.vendor.shared/y"]);
        let zap = &["~/Library/Caches/com.vendor.shared"];
        let c = [
            cask("gone", &["com.gone"], zap),
            cask("here", &["com.here"], zap),
        ];
        let idx = index(&[("/Applications/Here.app", "com.here")]);
        assert!(leftovers(&e, &c, &idx, LATER).is_empty());
    }
}

#[cfg(test)]
mod kudu_tests {
    use super::*;
    use crate::catalog::tools::{Mode, ToolEntry};

    fn home(dirs: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap();
        for p in dirs {
            fs::create_dir_all(home.join(p)).unwrap();
        }
        (d, home)
    }

    fn rule(id: &str, p: &[&str]) -> KuduRule {
        KuduRule {
            id: id.into(),
            name: id.to_uppercase(),
            paths: p.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn lists_existing_folders_and_expands_chromium_profiles() {
        let (_d, home) = home(&[
            "Library/Application Support/Google/Chrome/Default/Cache",
            "Library/Application Support/Google/Chrome/Profile 2/Cache",
            "Library/Application Support/Google/Chrome/Guest/Cache",
        ]);
        let rules = [rule(
            "chrome",
            &[
                "~/Library/Application Support/Google/Chrome/Default/Cache",
                "~/Library/Application Support/Google/Chrome/Profile */Cache",
                "~/Library/Application Support/Google/Chrome/ShaderCache",
            ],
        )];
        let got = kudu_entries_from(&rules, &home, &[]);
        let paths: Vec<_> = got
            .iter()
            .map(|e| e.path.strip_prefix(&home).unwrap().display().to_string())
            .collect();
        assert_eq!(
            paths,
            [
                "Library/Application Support/Google/Chrome/Default/Cache",
                "Library/Application Support/Google/Chrome/Profile 2/Cache",
            ]
        );
        assert!(
            got.iter()
                .all(|e| e.tool == "CHROME" && e.mode == Mode::Folder)
        );
    }

    #[test]
    fn skips_covered_apple_device_support_and_firmware_folders() {
        let (_d, home) = home(&[
            "Library/Caches/pip/http",
            "Library/Caches/com.apple.nsurlsessiond",
            "Library/Developer/Xcode/iOS DeviceSupport",
            "Library/iTunes/iPhone Software Updates",
        ]);
        let rules = [rule(
            "x",
            &[
                "~/Library/Caches/pip",
                "~/Library/Caches/com.apple.nsurlsessiond",
                "~/Library/Developer/Xcode/iOS DeviceSupport",
                "~/Library/iTunes/iPhone Software Updates",
            ],
        )];
        let have = [ToolEntry {
            id: "pip".into(),
            tool: "pip".into(),
            label: "http".into(),
            path: home.join("Library/Caches/pip/http"),
            regen: String::new(),
            mode: Mode::Folder,
            note: None,
        }];
        assert!(kudu_entries_from(&rules, &home, &have).is_empty());
    }

    #[test]
    fn the_shipped_rules_parse() {
        assert!(kudu().len() > 50);
    }
}
