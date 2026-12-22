//! Installer receipts, read with `pkgutil` (never `--file-info`, never
//! `--forget`): which package installed which files, and when.
//!
//! A receipt is evidence about an installed app, never a list to delete: the
//! callers apply their own rules to what a receipt names. Everything here is
//! read once on the discovery thread, through the [`CommandRunner`].

use std::path::{Component, Path, PathBuf};

use super::command::{CommandRunner, CommandSpec};

const PKGUTIL: &str = "/usr/sbin/pkgutil";

/// One installed package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    /// `volume` joined with the receipt's `install-location` (which pkgutil
    /// gives relative to the volume: `Applications`, or empty for `/`).
    pub install_location: PathBuf,
    /// Unix seconds.
    pub installed: i64,
    pub version: String,
    pub volume: PathBuf,
    /// Relative to `install_location`, normalised. Entries that were absolute,
    /// held `..`, were not valid UTF-8 or held a control character are not here.
    pub files: Vec<PathBuf>,
    /// How many entries were dropped for those reasons.
    pub dropped: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ReceiptSet {
    pub receipts: Vec<Receipt>,
    /// False when any `pkgutil` call failed or could not be read: nothing may
    /// then be judged "not there", because the list may be partial.
    pub ok: bool,
}

/// Package ids are a name: letters, digits and `. _ + -`, not starting with a
/// dash (it would be an option to `pkgutil`).
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

fn plist_of(text: &str) -> Option<plist::Value> {
    plist::Value::from_reader(std::io::Cursor::new(text.as_bytes())).ok()
}

fn ask(runner: &dyn CommandRunner, args: &[&str]) -> Option<String> {
    runner.query(&CommandSpec::new(PKGUTIL, args))
}

/// Normalise one `--files` line: relative, no `..`, no control characters, no
/// replacement character (the mark of bytes that were not UTF-8).
fn clean_entry(line: &str) -> Option<PathBuf> {
    if line.is_empty()
        || line.contains('\u{FFFD}')
        || line.chars().any(char::is_control)
        || line.starts_with('/')
    {
        return None;
    }
    let mut out = PathBuf::new();
    for c in Path::new(line).components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn read_one(runner: &dyn CommandRunner, id: &str) -> Option<Receipt> {
    let info = plist_of(&ask(runner, &["--pkg-info-plist", id])?)?;
    let d = info.as_dictionary()?;
    // The receipt must say it is the one asked for.
    if d.get("pkgid")?.as_string()? != id {
        return None;
    }
    let volume = PathBuf::from(d.get("volume").and_then(|v| v.as_string()).unwrap_or("/"));
    let rel = d
        .get("install-location")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    let rel = clean_entry(rel).unwrap_or_default();
    if !volume.is_absolute() {
        return None;
    }
    let listing = ask(runner, &["--files", id])?;
    let (mut files, mut dropped) = (Vec::new(), 0usize);
    for line in listing.lines().filter(|l| !l.is_empty()) {
        match clean_entry(line) {
            Some(p) => files.push(p),
            None => dropped += 1,
        }
    }
    Some(Receipt {
        id: id.to_string(),
        install_location: volume.join(rel),
        installed: d
            .get("install-time")
            .and_then(|v| v.as_signed_integer())
            .unwrap_or(0),
        version: d
            .get("pkg-version")
            .and_then(|v| v.as_string())
            .unwrap_or("")
            .to_string(),
        volume,
        files,
        dropped,
    })
}

/// Read the receipts (all, or only the named ids). Four workers at a time; one
/// failed call sets `ok` to false. // shortcut: read again each session, add a
/// cache if startup is slow.
pub fn read_receipts(runner: &dyn CommandRunner, only: Option<&[String]>) -> ReceiptSet {
    let Some(list) = ask(runner, &["--pkgs-plist"]).and_then(|t| plist_of(&t)) else {
        return ReceiptSet::default();
    };
    let Some(all) = list.as_array() else {
        return ReceiptSet::default();
    };
    let ids: Vec<&str> = all
        .iter()
        .filter_map(|v| v.as_string())
        .filter(|id| valid_id(id))
        .filter(|id| only.is_none_or(|o| o.iter().any(|x| x == id)))
        .collect();
    const WORKERS: usize = 4;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failed = std::sync::atomic::AtomicBool::new(false);
    let done: std::sync::Mutex<Vec<(usize, Option<Receipt>)>> = Default::default();
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(ids.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(id) = ids.get(i) else { break };
                    // One failure already makes the answer "incomplete": stop asking.
                    if failed.load(std::sync::atomic::Ordering::SeqCst) {
                        break;
                    }
                    let r = read_one(runner, id);
                    if r.is_none() {
                        failed.store(true, std::sync::atomic::Ordering::SeqCst);
                    }
                    done.lock().unwrap_or_else(|e| e.into_inner()).push((i, r));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(i, _)| *i);
    let ok =
        !failed.load(std::sync::atomic::Ordering::SeqCst) && done.iter().all(|(_, r)| r.is_some());
    ReceiptSet {
        receipts: done.into_iter().filter_map(|(_, r)| r).collect(),
        ok,
    }
}

/// Where the receipt rules look (the real places, or a sandbox in tests).
#[derive(Clone, Copy)]
pub struct Places<'a> {
    /// `/Library`
    pub lib: &'a Path,
    /// `/Applications`
    pub applications: &'a Path,
    /// `/private/var/db/receipts`
    pub receipts_dir: &'a Path,
}

impl Places<'static> {
    pub fn system() -> Places<'static> {
        Places {
            lib: Path::new("/Library"),
            applications: Path::new("/Applications"),
            receipts_dir: Path::new("/private/var/db/receipts"),
        }
    }
}

/// Folders below `/Library` whose direct children an installer may own.
const OTHER_LIB_DIRS: &[&str] = &[
    "Application Support",
    "Preferences",
    "PreferencePanes",
    "Internet Plug-Ins",
    "Caches",
    "Frameworks",
    "Java/JavaVirtualMachines",
];

/// What an app's receipts add. Every path exists and came out of a fixed rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReceiptParts {
    /// Launch items and helper tools named by the app's id: the same
    /// confidence as the id rules.
    pub strict: Vec<PathBuf>,
    /// Top-level entries the installer put in shared places: listed but kept
    /// out of bulk marks, with a warning.
    pub other: Vec<PathBuf>,
    /// The receipt's own `.plist` and `.bom`.
    pub receipt_files: Vec<PathBuf>,
    /// Entries left out because another package lists them too.
    pub shared: usize,
}

/// Does `name` start with `id` and then end, or continue after `.` or `-`?
fn at_id_boundary(name: &str, id: &str) -> bool {
    name.len() >= id.len()
        && name.is_char_boundary(id.len())
        && name[..id.len()].eq_ignore_ascii_case(id)
        && matches!(name[id.len()..].chars().next(), None | Some('.' | '-'))
}

impl Receipt {
    pub(super) fn belongs_to(
        &self,
        app_path: &Path,
        ids: &std::collections::BTreeSet<String>,
    ) -> bool {
        ids.iter().any(|i| i.eq_ignore_ascii_case(&self.id))
            || self.app_bundles().iter().any(|b| b == app_path)
    }

    /// Every file as an absolute path.
    pub fn absolute_files(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .map(|f| self.install_location.join(f))
            .collect()
    }

    /// The `.app` bundles this package installed: the outermost folder named
    /// `*.app` of each listed entry. A receipt without one gives none.
    pub fn app_bundles(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for f in &self.files {
            let mut rel = PathBuf::new();
            for c in f.components() {
                rel.push(c);
                if rel
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with(".app"))
                {
                    let p = self.install_location.join(&rel);
                    if !out.contains(&p) {
                        out.push(p);
                    }
                    break;
                }
            }
        }
        out
    }

    /// Apple's own package (`com.apple.*`).
    pub fn is_apple(&self) -> bool {
        super::apppolicy::is_apple_id(&self.id)
    }
}

/// Installed apps the receipts name that `known` does not have: every
/// non-Apple receipt's `.app` that exists as a real folder directly in an
/// `Applications` folder (or one folder down). The id is read from the
/// bundle's own `Info.plist`, never from the receipt. A failed read adds
/// nothing.
pub fn bundles_for_index(
    set: &ReceiptSet,
    known: &[super::apps::AppBundle],
) -> Vec<super::apps::AppBundle> {
    if !set.ok {
        return Vec::new();
    }
    let mut out: Vec<super::apps::AppBundle> = Vec::new();
    for r in set.receipts.iter().filter(|r| !r.is_apple()) {
        for bundle in r.app_bundles() {
            let real = std::fs::symlink_metadata(&bundle).is_ok_and(|m| m.is_dir());
            if !real
                || !in_applications(&bundle)
                || known.iter().chain(out.iter()).any(|a| a.path == bundle)
            {
                continue;
            }
            if let Some(app) = super::apps::read_bundle(&bundle) {
                out.push(app);
            }
        }
    }
    out
}

/// Is this bundle directly in an `Applications` folder, or one folder down?
/// Only such a bundle is trusted to say the app is gone: a helper deep in
/// someone's support folder says nothing about the app.
fn in_applications(bundle: &Path) -> bool {
    let name_is = |p: Option<&Path>| {
        p.and_then(|p| p.file_name())
            .is_some_and(|n| n == "Applications")
    };
    let parent = bundle.parent();
    name_is(parent) || name_is(parent.and_then(|p| p.parent()))
}

/// Receipts whose app is gone: every bundle they installed is missing (also
/// from the user's own Applications folder), no installed app has the
/// receipt's id or a bundle of that file name, and no unreadable bundle could
/// be it. Only receipts for the startup volume that name at least one bundle
/// and are not Apple's are ever judged, and only when the whole list was read.
pub fn orphaned<'a>(
    set: &'a ReceiptSet,
    index: &super::apps::InstalledIndex,
    home_apps: &[PathBuf],
) -> Vec<&'a Receipt> {
    if !set.ok {
        return Vec::new();
    }
    set.receipts
        .iter()
        .filter(|r| !r.is_apple() && r.volume == Path::new("/"))
        .filter(|r| {
            let bundles = r.app_bundles();
            !bundles.is_empty()
                && bundles.iter().all(|b| in_applications(b))
                && !index.has_id(&r.id)
                && bundles.iter().all(|b| {
                    let Some(name) = b.file_name() else {
                        return false;
                    };
                    let stem = b.file_stem().map(|s| s.to_string_lossy().into_owned());
                    std::fs::symlink_metadata(b).is_err()
                        && home_apps
                            .iter()
                            .all(|h| std::fs::symlink_metadata(h.join(name)).is_err())
                        && !index.apps.iter().any(|a| {
                            a.path
                                .file_name()
                                .is_some_and(|n| n.eq_ignore_ascii_case(name))
                        })
                        && !stem
                            .map(|s| super::apps::squash(&s))
                            .is_some_and(|s| !s.is_empty() && index.unreadable.contains(&s))
                })
        })
        .collect()
}

/// Standard folders of `/usr/local`: never offered themselves, only what is
/// directly inside them.
const USR_STD: &[&str] = &[
    "bin", "sbin", "etc", "lib", "include", "share", "opt", "var",
];

/// Homebrew's own places under `/usr/local`: never offered.
const USR_BREW: &[&str] = &["Cellar", "Caskroom", "Homebrew", "Frameworks"];

/// What an installer put in `/usr/local`, from its receipt: a file or link
/// directly inside a standard folder, or a real folder directly inside one or
/// directly under `/usr/local` (`mysql-8.0`, `share/doc`). Never the standard
/// folders, Homebrew's places, a link into them, a formula's name from
/// `Cellar`, or anything another receipt lists. Every path exists.
pub fn usr_local_parts(r: &Receipt, others: &[&Receipt], usr_local: &Path) -> Vec<PathBuf> {
    let formulas: Vec<std::ffi::OsString> = std::fs::read_dir(usr_local.join("Cellar"))
        .map(|rd| rd.flatten().map(|e| e.file_name()).collect())
        .unwrap_or_default();
    let other_files: Vec<PathBuf> = others.iter().flat_map(|o| o.absolute_files()).collect();
    let mut out: Vec<PathBuf> = Vec::new();
    for file in r.absolute_files() {
        let Ok(rest) = file.strip_prefix(usr_local) else {
            continue;
        };
        let names: Vec<&std::ffi::OsStr> = rest
            .components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(n),
                _ => None,
            })
            .collect();
        let Some(first) = names.first().and_then(|n| n.to_str()) else {
            continue;
        };
        if USR_BREW.contains(&first) {
            continue;
        }
        let std_dir = USR_STD.contains(&first);
        let entry = if std_dir {
            match names.get(1) {
                Some(n) => usr_local.join(first).join(n),
                None => continue, // the standard folder itself
            }
        } else {
            usr_local.join(first)
        };
        if entry
            .file_name()
            .is_some_and(|n| formulas.iter().any(|f| f == n))
            && std_dir
        {
            continue; // a Homebrew formula's link or folder
        }
        let Ok(meta) = std::fs::symlink_metadata(&entry) else {
            continue;
        };
        let ok = if meta.is_dir() && std_dir {
            // A folder inside a standard folder (`share/doc`, `lib/pkgconfig`)
            // is shared with everything else that installs there.
            false
        } else if meta.file_type().is_symlink() {
            // Only directly inside a standard folder, and not into Homebrew's places.
            std_dir
                && std::fs::read_link(&entry).is_ok_and(|t| {
                    !t.components().any(|c| {
                        matches!(c, Component::Normal(n) if n.to_str().is_some_and(|n| USR_BREW.contains(&n)))
                    })
                })
        } else if meta.is_dir() {
            true
        } else {
            std_dir && meta.is_file()
        };
        if ok && !other_files.iter().any(|f| f.starts_with(&entry)) && !out.contains(&entry) {
            out.push(entry);
        }
    }
    out.sort();
    out
}

/// What the receipts of `app` add: launch items and helper tools at an id
/// boundary, the shared places the installer wrote into, and the receipt
/// itself. A receipt belongs to the app when it lists the app's bundle at the
/// path found, or has the same id as the app (or a helper in it).
/// `others` are the receipts that do not belong to it; `complete` says the
/// whole list was read (without that nothing is called "not shared").
pub fn parts_for_app(
    app: &super::apps::AppBundle,
    ids: &std::collections::BTreeSet<String>,
    set: &ReceiptSet,
    places: Places<'_>,
) -> Option<ReceiptParts> {
    let own: Vec<&Receipt> = set
        .receipts
        .iter()
        .filter(|r| !r.is_apple() && r.belongs_to(&app.path, ids))
        .collect();
    if own.is_empty() {
        return None;
    }
    Some(collect_parts(&own, ids, set, &app.path, places))
}

/// Words that say which product this is: the app's own name and the id parts
/// after the vendor (`com.microsoft.word.pkg` gives `word`, not `microsoft`).
fn name_tokens(own: &[&Receipt], app_path: &Path) -> Vec<String> {
    const GENERIC: &[&str] = &[
        "pkg",
        "app",
        "installer",
        "mac",
        "macos",
        "osx",
        "setup",
        "install",
    ];
    let mut t: Vec<String> = Vec::new();
    if let Some(stem) = app_path.file_stem() {
        t.push(super::apps::squash(&stem.to_string_lossy()));
    }
    for r in own {
        for seg in r.id.split('.').skip(2) {
            let s = super::apps::squash(seg);
            if s.len() >= 4 && !GENERIC.contains(&s.as_str()) {
                t.push(s);
            }
        }
    }
    t.retain(|s| s.len() >= 4);
    t.sort();
    t.dedup();
    t
}

/// Does the entry's name carry one of the product words?
fn related(entry: &Path, tokens: &[String]) -> bool {
    let name = super::apps::squash(
        &entry
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    );
    !name.is_empty() && tokens.iter().any(|t| name.contains(t.as_str()))
}

/// Is this entry an app bundle, or a folder with one just inside it (or one
/// more folder down)?
fn holds_app(entry: &Path) -> bool {
    let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
    if is_app(entry) {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(entry) else {
        return false;
    };
    rd.flatten().any(|e| {
        let p = e.path();
        is_app(&p)
            || (p.is_dir()
                && std::fs::read_dir(&p)
                    .is_ok_and(|rd2| rd2.flatten().any(|e2| is_app(&e2.path()))))
    })
}

/// The rules of [`parts_for_app`] for receipts already chosen. `app_path` is
/// the bundle (it may be gone): it is never offered as an "other" entry.
pub fn collect_parts(
    own: &[&Receipt],
    ids: &std::collections::BTreeSet<String>,
    set: &ReceiptSet,
    app_path: &Path,
    places: Places<'_>,
) -> ReceiptParts {
    let others: Vec<&Receipt> = set
        .receipts
        .iter()
        .filter(|r| !own.iter().any(|o| o.id == r.id))
        .collect();
    let other_files: Vec<PathBuf> = others.iter().flat_map(|r| r.absolute_files()).collect();
    let tokens = name_tokens(own, app_path);
    let mut parts = ReceiptParts::default();
    let push = |v: &mut Vec<PathBuf>, p: PathBuf| {
        if std::fs::symlink_metadata(&p).is_ok() && !v.contains(&p) {
            v.push(p);
        }
    };
    for r in own {
        for file in r.absolute_files() {
            // Launch items and helpers directly inside their folders.
            for dir in ["LaunchAgents", "LaunchDaemons", "PrivilegedHelperTools"] {
                let Ok(rest) = file.strip_prefix(places.lib.join(dir)) else {
                    continue;
                };
                let mut comps = rest.components();
                let (Some(Component::Normal(name)), None) = (comps.next(), comps.next()) else {
                    continue;
                };
                let name = name.to_string_lossy();
                let name = name.strip_suffix(".plist").unwrap_or(&name);
                if ids.iter().any(|i| at_id_boundary(name, i)) {
                    push(&mut parts.strict, file.clone());
                }
            }
            // The first level under a shared folder.
            let roots = std::iter::once(places.applications.to_path_buf())
                .chain(OTHER_LIB_DIRS.iter().map(|d| places.lib.join(d)));
            for root in roots {
                let Ok(rest) = file.strip_prefix(&root) else {
                    continue;
                };
                let Some(Component::Normal(first)) = rest.components().next() else {
                    continue;
                };
                let entry = root.join(first);
                if app_path == entry || app_path.starts_with(&entry) || entry.starts_with(app_path)
                {
                    continue; // the app itself is its own row
                }
                // Never an app (the suite's other apps), a folder that holds
                // one, or something that does not carry this product's name
                // (a vendor folder other products of the vendor use).
                if holds_app(&entry) || !related(&entry, &tokens) {
                    continue;
                }
                if !set.ok || other_files.iter().any(|f| f.starts_with(&entry)) {
                    parts.shared += 1;
                    continue;
                }
                push(&mut parts.other, entry);
            }
        }
        // Both files or neither: a receipt with one of its two files is
        // broken for `pkgutil`, so a lone file is never offered.
        let pair: Vec<PathBuf> = ["plist", "bom"]
            .iter()
            .map(|ext| places.receipts_dir.join(format!("{}.{ext}", r.id)))
            .collect();
        if pair.iter().all(|p| std::fs::symlink_metadata(p).is_ok()) {
            for p in pair {
                push(&mut parts.receipt_files, p);
            }
        }
    }
    parts.strict.sort();
    parts.other.sort();
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;
    use std::sync::Mutex;

    const PKGS: &str = include_str!("../../tests/fixtures/pkgutil/pkgs.plist");

    fn fixtures() -> FakeRunner {
        FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
            (
                "--pkg-info-plist com.google.pkg.Keystone",
                include_str!("../../tests/fixtures/pkgutil/info_keystone.plist"),
            ),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_nodes.plist"),
            ),
            (
                "--pkg-info-plist com.apple.pkg.CoreTypes",
                include_str!("../../tests/fixtures/pkgutil/info_apple.plist"),
            ),
            (
                "--files com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/files_edge.txt"),
            ),
            (
                "--files com.google.pkg.Keystone",
                include_str!("../../tests/fixtures/pkgutil/files_keystone.txt"),
            ),
            (
                "--files org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/files_nodes.txt"),
            ),
            (
                "--files com.apple.pkg.CoreTypes",
                include_str!("../../tests/fixtures/pkgutil/files_apple.txt"),
            ),
        ])
    }

    fn get<'a>(s: &'a ReceiptSet, id: &str) -> &'a Receipt {
        s.receipts
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn parses_ids_and_info() {
        let s = read_receipts(&fixtures(), None);
        assert!(s.ok);
        assert_eq!(s.receipts.len(), 4);
        let e = get(&s, "com.microsoft.edgemac");
        assert_eq!(e.version, "107.0.1418.56");
        assert_eq!(e.installed, 1669532474);
        assert_eq!(e.volume, Path::new("/"));
    }

    #[test]
    fn files_are_joined_to_install_location() {
        let s = read_receipts(&fixtures(), None);
        let e = get(&s, "com.microsoft.edgemac");
        assert_eq!(e.install_location, Path::new("/Applications"));
        assert!(e.absolute_files().contains(&PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/Info.plist"
        )));
        let k = get(&s, "com.google.pkg.Keystone");
        assert_eq!(
            k.install_location,
            Path::new("/"),
            "empty means the volume root"
        );
        assert!(k.absolute_files().contains(&PathBuf::from(
            "/Library/LaunchAgents/com.google.keystone.agent.plist"
        )));
        assert_eq!(
            get(&s, "org.example.nodes").install_location,
            Path::new("/usr/local")
        );
    }

    #[test]
    fn only_asks_for_the_named_ids() {
        let s = read_receipts(&fixtures(), Some(&["org.example.nodes".to_string()]));
        assert_eq!(s.receipts.len(), 1);
        assert_eq!(s.receipts[0].id, "org.example.nodes");
    }

    #[test]
    fn hostile_entries_dropped() {
        let hostile = "good/file\n/etc/passwd\n../../escape\nok/../../x\nbad\u{FFFD}name\nnew\tline\nfine.app\n";
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_nodes.plist"),
            ),
            ("--files org.example.nodes", hostile),
        ]);
        let s = read_receipts(&r, Some(&["org.example.nodes".to_string()]));
        let n = get(&s, "org.example.nodes");
        assert_eq!(
            n.files,
            [PathBuf::from("good/file"), PathBuf::from("fine.app")]
        );
        assert_eq!(n.dropped, 5);
    }

    #[test]
    fn hostile_ids_are_never_passed_to_pkgutil() {
        let plist = r#"<?xml version="1.0"?><plist version="1.0"><array><string>--forget</string><string>a b</string><string>-x</string><string>org.ok.id</string></array></plist>"#;
        struct Rec(FakeRunner, Mutex<Vec<String>>);
        impl CommandRunner for Rec {
            fn run(
                &self,
                s: &CommandSpec,
                c: &crate::catalog::RunControl,
            ) -> crate::catalog::CommandResult {
                self.0.run(s, c)
            }
            fn query(&self, s: &CommandSpec) -> Option<String> {
                self.1.lock().unwrap().push(s.full());
                self.0.query(s)
            }
            fn available(&self, p: &str) -> bool {
                self.0.available(p)
            }
        }
        let rec = Rec(
            FakeRunner::new(&[]).answering(&[("--pkgs-plist", plist)]),
            Mutex::default(),
        );
        let _ = read_receipts(&rec, None);
        let asked = rec.1.lock().unwrap().join("\n");
        assert!(
            !asked.contains("--forget") && !asked.contains("a b") && !asked.contains(" -x"),
            "{asked}"
        );
        assert!(asked.contains("org.ok.id"));
        assert!(
            !asked.contains("--file-info"),
            "pkgutil_file_info_is_never_used"
        );
    }

    #[test]
    fn receipt_without_bundle_has_no_app_bundles() {
        let s = read_receipts(&fixtures(), None);
        assert!(get(&s, "com.google.pkg.Keystone").app_bundles().is_empty());
        assert_eq!(
            get(&s, "com.microsoft.edgemac").app_bundles(),
            [PathBuf::from("/Applications/Microsoft Edge.app")]
        );
    }

    #[test]
    fn apple_receipts_flagged() {
        let s = read_receipts(&fixtures(), None);
        assert!(get(&s, "com.apple.pkg.CoreTypes").is_apple());
        assert!(!get(&s, "com.microsoft.edgemac").is_apple());
    }

    #[test]
    fn any_failed_call_sets_ok_false() {
        // The list works, one files call does not.
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
        ]);
        let s = read_receipts(&r, None);
        assert!(!s.ok);
        // The list itself failing: nothing, and not ok.
        let none = read_receipts(&FakeRunner::new(&[]), None);
        assert!(!none.ok && none.receipts.is_empty());
        // Garbage instead of a plist.
        let junk = read_receipts(
            &FakeRunner::new(&[]).answering(&[("--pkgs-plist", "not xml")]),
            None,
        );
        assert!(!junk.ok && junk.receipts.is_empty());
    }

    struct Box_ {
        _d: tempfile::TempDir,
        lib: PathBuf,
        apps: PathBuf,
        rec: PathBuf,
    }

    fn sandbox() -> Box_ {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (lib, apps, rec) = (
            root.join("Library"),
            root.join("Applications"),
            root.join("receipts"),
        );
        for p in [&lib, &apps, &rec] {
            std::fs::create_dir_all(p).unwrap();
        }
        Box_ {
            _d: d,
            lib,
            apps,
            rec,
        }
    }

    impl Box_ {
        fn places(&self) -> Places<'_> {
            Places {
                lib: &self.lib,
                applications: &self.apps,
                receipts_dir: &self.rec,
            }
        }
        fn touch(&self, p: &Path) {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        /// A receipt rooted at the sandbox, listing these paths relative to it.
        fn receipt(&self, id: &str, files: &[&str]) -> Receipt {
            let root = self.lib.parent().unwrap().to_path_buf();
            Receipt {
                id: id.into(),
                install_location: root,
                installed: 0,
                version: String::new(),
                volume: PathBuf::from("/"),
                files: files.iter().map(PathBuf::from).collect(),
                dropped: 0,
            }
        }
    }

    fn app_at(path: &Path, id: &str) -> crate::catalog::apps::AppBundle {
        crate::catalog::apps::AppBundle {
            path: path.to_path_buf(),
            id: id.into(),
            name: "Kratos".into(),
            version: String::new(),
            executable: path.join("Contents/MacOS/Kratos"),
            owner: "u".into(),
            last_used: 0,
        }
    }

    fn ids(v: &[&str]) -> std::collections::BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn set(r: Vec<Receipt>, ok: bool) -> ReceiptSet {
        ReceiptSet { receipts: r, ok }
    }

    #[test]
    fn strict_part_found_at_id_boundary() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        for f in [
            "Library/LaunchAgents/com.foo.kratos.agent.plist",
            "Library/LaunchDaemons/com.foo.kratos-helper.plist",
            "Library/LaunchDaemons/com.foo.kratos.plist",
            "Library/PrivilegedHelperTools/com.foo.kratos.helper",
            "Library/LaunchAgents/com.foo.kratosx.plist",
            "Library/LaunchAgents/com.foo.krato.plist",
        ] {
            b.touch(&b.lib.parent().unwrap().join(f));
        }
        let r = b.receipt(
            "com.foo.kratos.pkg",
            &[
                "Library/LaunchAgents/com.foo.kratos.agent.plist",
                "Library/LaunchDaemons/com.foo.kratos-helper.plist",
                "Library/LaunchDaemons/com.foo.kratos.plist",
                "Library/PrivilegedHelperTools/com.foo.kratos.helper",
                "Library/LaunchAgents/com.foo.kratosx.plist",
                "Library/LaunchAgents/com.foo.krato.plist",
            ],
        );
        let p = parts_for_app(
            &app,
            &ids(&["com.foo.kratos", "com.foo.kratos.pkg"]),
            &set(vec![r], true),
            b.places(),
        )
        .unwrap();
        let mut names: Vec<String> = p
            .strict
            .iter()
            .map(|x| x.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "com.foo.kratos-helper.plist",
                "com.foo.kratos.agent.plist",
                "com.foo.kratos.helper",
                "com.foo.kratos.plist",
            ],
            "id_x_not_found: kratosx and krato are not ours"
        );
    }

    #[test]
    fn a_receipt_of_another_app_gives_nothing() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        let r = b.receipt(
            "com.other.pkg",
            &["Library/LaunchAgents/com.foo.kratos.agent.plist"],
        );
        assert!(
            parts_for_app(
                &app,
                &ids(&["com.foo.kratos"]),
                &set(vec![r], true),
                b.places()
            )
            .is_none()
        );
    }

    #[test]
    fn belongs_by_listing_the_bundle_at_the_path_found() {
        let b = sandbox();
        let bundle = b.apps.join("Kratos.app");
        b.touch(&bundle.join("Contents/Info.plist"));
        let app = app_at(&bundle, "com.foo.kratos");
        let r = b.receipt(
            "com.vendor.installer",
            &[
                "Applications/Kratos.app",
                "Applications/Kratos.app/Contents/Info.plist",
            ],
        );
        assert!(
            parts_for_app(
                &app,
                &ids(&["com.foo.kratos"]),
                &set(vec![r], true),
                b.places()
            )
            .is_some()
        );
        // The same name somewhere else is another app.
        let elsewhere = app_at(
            &b.lib.parent().unwrap().join("Other/Kratos.app"),
            "com.foo.kratos2",
        );
        let r2 = b.receipt("com.vendor.installer", &["Applications/Kratos.app"]);
        assert!(
            parts_for_app(
                &elsewhere,
                &ids(&["com.foo.kratos2"]),
                &set(vec![r2], true),
                b.places()
            )
            .is_none()
        );
    }

    #[test]
    fn other_part_is_listed_and_a_shared_one_is_skipped_and_counted() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        let root = b.lib.parent().unwrap().to_path_buf();
        b.touch(&b.lib.join("Application Support/Kratos/data"));
        b.touch(&b.lib.join("Application Support/KratosVendor/x"));
        b.touch(&b.lib.join("Fonts/f.ttf"));
        b.touch(&b.lib.join("Frameworks/KratosKit.framework/x"));
        let mine = b.receipt(
            "com.foo.kratos",
            &[
                "Library/Application Support/Kratos/data",
                "Library/Application Support/KratosVendor/x",
                "Library/Fonts/f.ttf",
                "Library/Frameworks/KratosKit.framework/x",
            ],
        );
        let theirs = b.receipt(
            "com.vendor.other",
            &["Library/Application Support/KratosVendor/x"],
        );
        let sh = b.receipt(
            "com.vendor.fw",
            &["Library/Frameworks/KratosKit.framework/x"],
        );
        let p = parts_for_app(
            &app,
            &ids(&["com.foo.kratos"]),
            &set(vec![mine, theirs, sh], true),
            b.places(),
        )
        .unwrap();
        assert_eq!(
            p.other,
            [b.lib.join("Application Support/Kratos")],
            "fonts are not offered; vendor and framework are shared"
        );
        assert_eq!(p.shared, 2);
        let _ = root;
    }

    #[test]
    fn an_incomplete_list_offers_no_other_part() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        b.touch(&b.lib.join("Application Support/Kratos/data"));
        let mine = b.receipt(
            "com.foo.kratos",
            &["Library/Application Support/Kratos/data"],
        );
        let p = parts_for_app(
            &app,
            &ids(&["com.foo.kratos"]),
            &set(vec![mine], false),
            b.places(),
        )
        .unwrap();
        assert!(p.other.is_empty());
        assert_eq!(p.shared, 1);
    }

    #[test]
    fn receipt_files_join_as_last_part_and_only_when_they_exist() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        b.touch(&b.rec.join("com.foo.kratos.plist"));
        let mine = b.receipt("com.foo.kratos", &[]);
        let lone = parts_for_app(
            &app,
            &ids(&["com.foo.kratos"]),
            &set(vec![mine.clone()], true),
            b.places(),
        )
        .unwrap();
        assert!(lone.receipt_files.is_empty(), "no .bom: no lone .plist");
        b.touch(&b.rec.join("com.foo.kratos.bom"));
        let p = parts_for_app(
            &app,
            &ids(&["com.foo.kratos"]),
            &set(vec![mine], true),
            b.places(),
        )
        .unwrap();
        assert_eq!(
            p.receipt_files,
            [
                b.rec.join("com.foo.kratos.plist"),
                b.rec.join("com.foo.kratos.bom")
            ],
            "both files, as a pair"
        );
    }

    #[test]
    fn hostile_receipt_paths_only_ever_give_existing_fixed_rule_paths() {
        let b = sandbox();
        let app = app_at(&b.apps.join("Kratos.app"), "com.foo.kratos");
        // Entries that were cleaned (no `..`, no absolute) can only land under the receipt's
        // own install location; none of these lies in a rule folder.
        let mine = b.receipt(
            "com.foo.kratos",
            &[
                "etc/passwd",
                "System/Library/x",
                "Library/Preferences/../../etc",
            ],
        );
        let p = parts_for_app(
            &app,
            &ids(&["com.foo.kratos"]),
            &set(vec![mine], true),
            b.places(),
        )
        .unwrap();
        assert!(p.strict.is_empty() && p.other.is_empty(), "{p:?}");
    }

    fn index_of(apps: &[(&str, &str)]) -> crate::catalog::apps::InstalledIndex {
        crate::catalog::apps::InstalledIndex {
            apps: apps
                .iter()
                .map(|(p, id)| app_at(Path::new(p), id))
                .collect(),
            spotlight_ok: true,
            ..Default::default()
        }
    }

    /// A receipt that installed `<sandbox>/Applications/Kratos.app` (gone).
    fn gone_app_receipt(b: &Box_, id: &str) -> Receipt {
        b.receipt(
            id,
            &[
                "Applications/Kratos.app",
                "Applications/Kratos.app/Contents/Info.plist",
            ],
        )
    }

    #[test]
    fn orphan_needs_every_bundle_missing() {
        let b = sandbox();
        let r = gone_app_receipt(&b, "com.foo.kratos.pkg");
        let s = set(vec![r.clone()], true);
        assert_eq!(orphaned(&s, &index_of(&[]), &[]).len(), 1);
        b.touch(&b.apps.join("Kratos.app/Contents/Info.plist"));
        assert!(
            orphaned(&s, &index_of(&[]), &[]).is_empty(),
            "the bundle is still there"
        );
    }

    #[test]
    fn app_moved_to_user_applications_is_not_orphan() {
        let b = sandbox();
        let s = set(vec![gone_app_receipt(&b, "com.foo.kratos.pkg")], true);
        let home_apps = b.lib.parent().unwrap().join("home/Applications");
        b.touch(&home_apps.join("Kratos.app/Contents/Info.plist"));
        assert!(orphaned(&s, &index_of(&[]), &[home_apps]).is_empty());
    }

    #[test]
    fn index_has_bundle_id_or_file_name_means_not_orphan() {
        let b = sandbox();
        let s = set(vec![gone_app_receipt(&b, "com.foo.kratos.pkg")], true);
        // The same id installed somewhere else.
        assert!(
            orphaned(
                &s,
                &index_of(&[("/Volumes/X/K.app", "com.foo.kratos.pkg")]),
                &[]
            )
            .is_empty()
        );
        // The same file name somewhere else.
        assert!(
            orphaned(
                &s,
                &index_of(&[("/Volumes/X/Kratos.app", "com.other.thing")]),
                &[]
            )
            .is_empty()
        );
        // An unreadable bundle with that name might be it.
        let mut idx = index_of(&[]);
        idx.unreadable = vec!["kratos".into()];
        assert!(orphaned(&s, &idx, &[]).is_empty());
    }

    #[test]
    fn receipt_without_bundle_apple_and_other_volume_never_judged() {
        let b = sandbox();
        let none = b.receipt("com.foo.tool", &["usr/local/bin/tool"]);
        let apple = gone_app_receipt(&b, "com.apple.pkg.Thing");
        let mut other_vol = gone_app_receipt(&b, "com.foo.usb");
        other_vol.volume = PathBuf::from("/Volumes/USB");
        let s = set(vec![none, apple, other_vol], true);
        assert!(orphaned(&s, &index_of(&[]), &[]).is_empty());
    }

    #[test]
    fn a_failed_read_judges_nothing() {
        let b = sandbox();
        let s = set(vec![gone_app_receipt(&b, "com.foo.kratos.pkg")], false);
        assert!(orphaned(&s, &index_of(&[]), &[]).is_empty());
    }

    fn ul(b: &Box_) -> PathBuf {
        b.lib.parent().unwrap().join("usr/local")
    }

    fn ul_receipt(b: &Box_, id: &str, files: &[&str]) -> Receipt {
        let mut r = b.receipt(id, files);
        r.install_location = ul(b);
        r
    }

    fn usr(b: &Box_, r: &Receipt, others: &[Receipt]) -> Vec<PathBuf> {
        let refs: Vec<&Receipt> = others.iter().collect();
        usr_local_parts(r, &refs, &ul(b))
    }

    #[test]
    fn file_in_usr_local_bin_offered() {
        let b = sandbox();
        b.touch(&ul(&b).join("bin/mytool"));
        b.touch(&ul(&b).join("etc/mytool.conf"));
        let r = ul_receipt(
            &b,
            "org.example.tool",
            &["bin", "bin/mytool", "etc/mytool.conf"],
        );
        let got = usr(&b, &r, &[]);
        assert_eq!(
            got,
            [ul(&b).join("bin/mytool"), ul(&b).join("etc/mytool.conf")]
        );
    }

    #[test]
    fn mysql_folder_offered() {
        let b = sandbox();
        b.touch(&ul(&b).join("mysql-8.0/bin/mysqld"));
        b.touch(&ul(&b).join("share/doc/mysql/x"));
        let r = ul_receipt(
            &b,
            "com.mysql.server",
            &["mysql-8.0/bin/mysqld", "share/doc/mysql/x"],
        );
        let got = usr(&b, &r, &[]);
        assert_eq!(
            got,
            [ul(&b).join("mysql-8.0")],
            "a folder inside a standard folder (share/doc) is shared with everything else"
        );
    }

    #[test]
    fn standard_folder_never_offered() {
        let b = sandbox();
        for d in [
            "bin", "etc", "lib", "share", "include", "opt", "var", "sbin",
        ] {
            b.touch(&ul(&b).join(d).join("keep"));
        }
        let r = ul_receipt(
            &b,
            "org.example.tool",
            &[
                "bin", "etc", "lib", "share", "include", "opt", "var", "sbin", "bin/keep",
            ],
        );
        let got = usr(&b, &r, &[]);
        assert_eq!(
            got,
            [ul(&b).join("bin/keep")],
            "the file yes, never the standard folders"
        );
    }

    #[test]
    fn homebrew_paths_never_offered() {
        let b = sandbox();
        let u = ul(&b);
        b.touch(&u.join("Cellar/wget/1.0/bin/wget"));
        b.touch(&u.join("Caskroom/x/y"));
        b.touch(&u.join("Homebrew/x"));
        std::fs::create_dir_all(u.join("bin")).unwrap();
        std::os::unix::fs::symlink(u.join("Cellar/wget/1.0/bin/wget"), u.join("bin/wget")).unwrap();
        b.touch(&u.join("opt/wget/x"));
        let r = ul_receipt(
            &b,
            "org.example.tool",
            &[
                "Cellar/wget/1.0/bin/wget",
                "Caskroom/x/y",
                "Homebrew/x",
                "bin/wget",
                "opt/wget/x",
            ],
        );
        assert!(usr(&b, &r, &[]).is_empty(), "{:?}", usr(&b, &r, &[]));
    }

    #[test]
    fn shared_path_skipped() {
        let b = sandbox();
        b.touch(&ul(&b).join("bin/shared"));
        b.touch(&ul(&b).join("mysql/x"));
        let r = ul_receipt(&b, "org.example.tool", &["bin/shared", "mysql/x"]);
        let other = ul_receipt(&b, "org.other", &["bin/shared", "mysql/y"]);
        assert!(usr(&b, &r, &[other]).is_empty());
    }

    #[test]
    fn symlink_escape_out_of_usr_local_refused() {
        let b = sandbox();
        let outside = b.lib.parent().unwrap().join("somewhere");
        b.touch(&outside.join("data"));
        std::fs::create_dir_all(ul(&b)).unwrap();
        // A "folder" that is a link out: never offered as a folder.
        std::os::unix::fs::symlink(&outside, ul(&b).join("mysql")).unwrap();
        let r = ul_receipt(&b, "org.example.tool", &["mysql/data"]);
        assert!(usr(&b, &r, &[]).is_empty());
    }

    #[test]
    fn a_missing_path_and_usr_local_itself_are_never_offered() {
        let b = sandbox();
        std::fs::create_dir_all(ul(&b)).unwrap();
        let r = ul_receipt(&b, "org.example.tool", &["", "bin/gone"]);
        assert!(usr(&b, &r, &[]).is_empty());
    }

    #[test]
    fn a_suite_receipt_does_not_offer_the_other_apps_of_the_suite() {
        let b = sandbox();
        let word = app_at(&b.apps.join("Word.app"), "com.vendor.word");
        b.touch(&b.apps.join("Word.app/Contents/Info.plist"));
        b.touch(&b.apps.join("Excel.app/Contents/Info.plist"));
        b.touch(&b.apps.join("Utilities/Other.app/Contents/Info.plist"));
        b.touch(&b.apps.join("WordTools/readme"));
        let r = b.receipt(
            "com.vendor.suite",
            &[
                "Applications/Word.app",
                "Applications/Excel.app",
                "Applications/Utilities/Other.app",
                "Applications/WordTools/readme",
            ],
        );
        let p = parts_for_app(
            &word,
            &ids(&["com.vendor.word", "com.vendor.suite"]),
            &set(vec![r], true),
            b.places(),
        )
        .unwrap();
        assert_eq!(
            p.other,
            [b.apps.join("WordTools")],
            "no other app, no folder that holds one"
        );
    }

    #[test]
    fn a_vendor_folder_is_not_the_apps_even_when_the_receipt_lists_it() {
        let b = sandbox();
        let word = app_at(&b.apps.join("Word.app"), "com.microsoft.word");
        b.touch(&b.lib.join("Application Support/Microsoft/x"));
        b.touch(&b.lib.join("Application Support/Word/x"));
        let r = b.receipt(
            "com.microsoft.word.pkg",
            &[
                "Applications/Word.app",
                "Library/Application Support/Microsoft/x",
                "Library/Application Support/Word/x",
            ],
        );
        let p = parts_for_app(
            &word,
            &ids(&["com.microsoft.word", "com.microsoft.word.pkg"]),
            &set(vec![r], true),
            b.places(),
        )
        .unwrap();
        assert_eq!(p.other, [b.lib.join("Application Support/Word")]);
    }

    #[test]
    fn reading_stops_after_the_first_failed_call() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Count(FakeRunner, AtomicUsize);
        impl CommandRunner for Count {
            fn run(
                &self,
                s: &CommandSpec,
                c: &crate::catalog::RunControl,
            ) -> crate::catalog::CommandResult {
                self.0.run(s, c)
            }
            fn query(&self, s: &CommandSpec) -> Option<String> {
                self.1.fetch_add(1, Ordering::SeqCst);
                self.0.query(s)
            }
            fn available(&self, p: &str) -> bool {
                self.0.available(p)
            }
        }
        let ids: String = (0..200)
            .map(|i| format!("<string>org.x.p{i}</string>"))
            .collect();
        let list =
            format!(r#"<?xml version="1.0"?><plist version="1.0"><array>{ids}</array></plist>"#);
        let c = Count(
            FakeRunner::new(&[]).answering(&[("--pkgs-plist", &list)]),
            AtomicUsize::new(0),
        );
        let s = read_receipts(&c, None);
        assert!(!s.ok);
        assert!(
            c.1.load(Ordering::SeqCst) < 30,
            "{}",
            c.1.load(Ordering::SeqCst)
        );
    }

    #[test]
    fn a_receipt_judged_only_by_a_helper_bundle_is_not_orphaned() {
        let b = sandbox();
        let r = b.receipt(
            "com.vendor.pkg",
            &[
                "Library/Application Support/Vendor/Helper.app",
                "Library/Application Support/Vendor/Helper.app/Contents",
            ],
        );
        assert!(orphaned(&set(vec![r], true), &index_of(&[]), &[]).is_empty());
        // The same receipt for a bundle in Applications, or one folder down, is judged.
        let r2 = b.receipt("com.vendor.pkg", &["Applications/Sub/Kratos.app"]);
        assert_eq!(orphaned(&set(vec![r2], true), &index_of(&[]), &[]).len(), 1);
    }

    fn real_app(dir: &Path, name: &str, id: &str) -> PathBuf {
        let app = dir.join(format!("{name}.app"));
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string><key>CFBundleName</key><string>{name}</string></dict></plist>"#
            ),
        )
        .unwrap();
        app
    }

    #[test]
    fn app_outside_scan_roots_added_from_receipt() {
        let b = sandbox();
        let elsewhere =
            b._d.path()
                .canonicalize()
                .unwrap()
                .join("Volumes-ish/Applications");
        let app = real_app(&elsewhere, "Kratos", "com.foo.kratos");
        let r = Receipt {
            install_location: elsewhere.clone(),
            ..b.receipt(
                "com.foo.kratos.pkg",
                &["Kratos.app", "Kratos.app/Contents/Info.plist"],
            )
        };
        let added = bundles_for_index(&set(vec![r], true), &[]);
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].path, app);
    }

    #[test]
    fn id_read_from_the_bundles_own_info_plist() {
        let b = sandbox();
        let app = real_app(&b.apps, "Kratos", "com.other.realid");
        let r = b.receipt("com.foo.differentpkg", &["Applications/Kratos.app"]);
        let added = bundles_for_index(&set(vec![r], true), &[]);
        assert_eq!(added[0].id, "com.other.realid");
        assert_eq!(added[0].path, app);
    }

    #[test]
    fn receipt_for_missing_bundle_adds_nothing() {
        let b = sandbox();
        let r = b.receipt("com.foo.kratos.pkg", &["Applications/Gone.app"]);
        assert!(bundles_for_index(&set(vec![r], true), &[]).is_empty());
    }

    #[test]
    fn apple_receipts_skipped_and_known_bundles_not_repeated() {
        let b = sandbox();
        let app = real_app(&b.apps, "Kratos", "com.foo.kratos");
        let apple = b.receipt("com.apple.pkg.Kratos", &["Applications/Kratos.app"]);
        assert!(bundles_for_index(&set(vec![apple], true), &[]).is_empty());
        let r = b.receipt("com.foo.kratos.pkg", &["Applications/Kratos.app"]);
        let known = [app_at(&app, "com.foo.kratos")];
        assert!(bundles_for_index(&set(vec![r], true), &known).is_empty());
    }

    #[test]
    fn a_helper_bundle_deep_in_support_folders_is_not_an_app() {
        let b = sandbox();
        real_app(
            &b.lib.join("Application Support/Vendor"),
            "Helper",
            "com.foo.helper",
        );
        let r = b.receipt(
            "com.foo.pkg",
            &["Library/Application Support/Vendor/Helper.app"],
        );
        assert!(bundles_for_index(&set(vec![r], true), &[]).is_empty());
    }

    #[test]
    fn failed_pkgutil_leaves_index_unchanged() {
        let b = sandbox();
        real_app(&b.apps, "Kratos", "com.foo.kratos");
        let r = b.receipt("com.foo.kratos.pkg", &["Applications/Kratos.app"]);
        assert!(bundles_for_index(&set(vec![r], false), &[]).is_empty());
    }

    #[test]
    fn a_bundle_added_from_a_receipt_is_not_an_orphan() {
        let b = sandbox();
        let app = real_app(&b.apps, "Kratos", "com.foo.kratos");
        let r = b.receipt("com.foo.kratos.pkg", &["Applications/Kratos.app"]);
        let s = set(vec![r], true);
        let mut idx = index_of(&[]);
        idx.apps.extend(bundles_for_index(&s, &idx.apps));
        assert!(idx.apps.iter().any(|a| a.path == app));
        assert!(orphaned(&s, &idx, &[]).is_empty());
    }

    #[test]
    fn a_receipt_that_names_another_id_is_refused() {
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
            ("--files org.example.nodes", "x\n"),
        ]);
        let s = read_receipts(&r, Some(&["org.example.nodes".to_string()]));
        assert!(!s.ok && s.receipts.is_empty());
    }
}
