//! The folders and files that belong to one installed app.

use std::fs;
use std::path::{Path, PathBuf};

use super::apps::{AppBundle, vendor_of};

/// How a part came to belong to an app. Only `Certain` is taken by a bulk
/// mark; the others are marked one by one and say their tier in the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tier {
    /// An exact id, a receipt's launch item, a program path, an entitlement.
    #[default]
    Certain,
    /// Container metadata, the known-apps table, a receipt's other files,
    /// `/usr/local`, a shared app group.
    Likely,
    /// A guarded form of the app's name.
    ByName,
}

impl AppPart {
    /// Not taken by a bulk mark: anything but a `Certain` part.
    pub fn kept(&self) -> bool {
        self.tier != Tier::Certain
    }
}

impl Tier {
    /// The word the list shows; `None` for `Certain`.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Tier::Certain => None,
            Tier::Likely => Some("likely"),
            Tier::ByName => Some("by name"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPart {
    pub path: PathBuf,
    /// What it is: `app`, `payload`, `Caches`, ...
    pub label: String,
    /// A vendor folder that other installed apps of the vendor use too.
    pub shared_vendor: bool,
    /// Lives outside the home folder (likely needs the password to move).
    pub outside_home: bool,
    /// A per-user entry of a temporary folder: allowed through the temp
    /// rules, never escalated.
    pub temp: bool,
    /// Why it cannot be marked now (`in use by <program>`).
    pub locked: Option<String>,
    /// How sure we are it is this app's; anything but `Certain` is skipped by
    /// bulk marks and drawn with its tier word.
    pub tier: Tier,
    /// Said in the review, and the review then needs `y`: a folder of the
    /// user's own data (a browser profile).
    pub warn: Option<String>,
}

/// What the review says under a known app's profile folder.
pub const PROFILE_WARN: &str = "Profile data: logins, history and settings of this app. Moved to ToBeDeleted, but you lose them if you empty it";

/// Vendors whose ids span unrelated apps: their vendor-wide folders are never
/// attached to one app (their per-app folders still match by full id).
pub const BIG_VENDORS: &[&str] = &[
    "com.google",
    "com.microsoft",
    "com.adobe",
    "org.mozilla",
    "com.jetbrains",
];

/// `UBF8T346G9.com.microsoft.teams` → `com.microsoft.teams`: drops a leading
/// 10-character team id.
pub fn strip_team_id(name: &str) -> &str {
    match name.split_once('.') {
        Some((team, rest))
            if team.len() == 10
                && team
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) =>
        {
            rest
        }
        _ => name,
    }
}

/// The folder a launcher script runs the real app from (`destfolder="..."`),
/// when it is inside `~/Library`. The script is read as text, never run.
pub fn launcher_target(app: &AppBundle, home_lib: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let mut text = String::new();
    fs::File::open(&app.executable)
        .ok()?
        .take(64 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    let line = text.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("destfolder=")?;
        Some(rest.trim_matches('"').trim_matches('\'').to_string())
    })?;
    let p = PathBuf::from(line);
    (p.is_absolute() && p.starts_with(home_lib) && !p.components().any(|c| c.as_os_str() == ".."))
        .then_some(p)
}

/// How many leading dot-separated parts two ids share.
fn shared_segments(a: &str, b: &str) -> usize {
    a.split('.')
        .zip(b.split('.'))
        .take_while(|(x, y)| x.eq_ignore_ascii_case(y))
        .count()
}

/// Sibling bundles in the same folder that belong to this app (Fusion's
/// "Service Utility" and "Remove ..." bundles): their ids share at least four
/// leading parts with the app's, and their longer names contain its name.
/// (`com.google.Chrome` and `com.google.Chrome.canary` share three: separate
/// apps.)
pub fn wrappers<'a>(app: &AppBundle, siblings: &'a [AppBundle]) -> Vec<&'a AppBundle> {
    let n = app.name.to_lowercase();
    siblings
        .iter()
        .filter(|s| s.path != app.path && s.path.parent() == app.path.parent())
        .filter(|s| shared_segments(&s.id, &app.id) >= 4)
        .filter(|s| {
            let sn = s.name.to_lowercase();
            sn.len() > n.len() && sn.contains(&n)
        })
        .collect()
}

fn push_if_exists(out: &mut Vec<AppPart>, path: PathBuf, label: &str, outside_home: bool) {
    if fs::symlink_metadata(&path).is_ok() && !out.iter().any(|p| p.path == path) {
        out.push(AppPart {
            path,
            label: label.to_string(),
            shared_vendor: false,
            outside_home,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        });
    }
}

/// Entries of `dir` whose name starts with `prefix`.
fn starting_with(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Entries of the per-user temporary and cache folders named by the app's id
/// (`<id>` or `<id>.<something>`), from the temp discovery: it already keeps
/// out what is not yours, sockets, links, pid and lock files.
pub fn temp_parts(id: &str, temp: &super::tempfiles::TempInput) -> Vec<AppPart> {
    let child = format!("{id}.");
    temp.entries
        .iter()
        .filter(|e| {
            e.path
                .file_name()
                .map(|n| n.to_string_lossy())
                .is_some_and(|n| n == id || n.starts_with(&child))
        })
        .map(|e| AppPart {
            path: e.path.clone(),
            label: "Temporary files".to_string(),
            shared_vendor: false,
            outside_home: true,
            temp: true,
            locked: e.locked.clone(),
            tier: Tier::Certain,
            warn: None,
        })
        .collect()
}

/// The id a sandbox container says it belongs to: `MCMMetadataIdentifier` in
/// the plist macOS keeps inside it. A regular file only (never a link), at most
/// 1 MiB; anything unreadable or without the key is `None`.
pub fn container_identifier(dir: &Path) -> Option<String> {
    const CAP: u64 = 1 << 20;
    let file = dir.join(".com.apple.containermanagerd.metadata.plist");
    let meta = fs::symlink_metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > CAP {
        return None;
    }
    let v = plist::Value::from_file(&file).ok()?;
    let id = v
        .as_dictionary()?
        .get("MCMMetadataIdentifier")?
        .as_string()?;
    super::apps::plain_component(id).then(|| id.to_string())
}

/// UUID-named folders of `~/Library/Containers` whose metadata names one of
/// the app's ids (its own, or a helper nested in the bundle).
fn uuid_container_parts(app: &AppBundle, hl: &Path, out: &mut Vec<AppPart>) {
    // The app's id and its own helpers (`<id>.something`); a framework's
    // helper (`org.sparkle-project.*`) belongs to every app that embeds it.
    let child = format!("{}.", app.id);
    let ids: Vec<String> = std::iter::once(app.id.clone())
        .chain(
            super::apps::nested_bundles(&app.path)
                .into_iter()
                .map(|(id, _)| id)
                .filter(|id| id.starts_with(&child)),
        )
        .collect();
    for (name, path) in entries(&hl.join("Containers")) {
        if is_uuid(&name) && container_identifier(&path).is_some_and(|c| ids.contains(&c)) {
            push_if_exists(out, path, "Containers", false);
        }
    }
}

/// The folders of a large app that are named after the product, from the
/// table in `knownapps`. Only folders that exist; a profile folder is kept
/// out of bulk marks and carries the review's warning.
fn known_parts(id: &str, hl: &Path, out: &mut Vec<AppPart>) {
    for f in super::knownapps::folders_for(id) {
        let path = hl.join(f.rel);
        if !f.profile {
            push_if_exists(out, path, "Caches", false);
        } else if fs::symlink_metadata(&path).is_ok() {
            // The name rule may have found it first: it becomes profile data.
            out.retain(|p| p.path != path);
            out.push(AppPart {
                path,
                label: "Profile data".to_string(),
                shared_vendor: false,
                outside_home: false,
                temp: false,
                locked: None,
                tier: Tier::Likely,
                warn: Some(PROFILE_WARN.to_string()),
            });
        }
    }
}

/// Shortest program name or id used to match by name (the `s-s-h` case).
pub const MIN_NAME: usize = 5;

/// Entries of `dir` as (name, path), sorted; empty when it cannot be read.
fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<(String, PathBuf)> = rd
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    v.sort();
    v
}

/// `2026-12-16...`: a date where a crash report puts it after the program name.
fn starts_with_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 10
        && b[..10].iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            _ => c.is_ascii_digit(),
        })
}

/// `FA4B16EA-1111-2222-3333-444455556666`.
pub fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// Folders whose bundles are matched by their own id, not by their name.
const PLUGIN_DIRS: &[&str] = &[
    "PreferencePanes",
    "Internet Plug-Ins",
    "QuickLook",
    "Services",
    "Screen Savers",
    "Spotlight",
    "Components",
    "Audio/Plug-Ins/Components",
    "Audio/Plug-Ins/VST",
    "Audio/Plug-Ins/VST3",
    "Audio/Plug-Ins/Digidesign",
];

/// Plug-in bundles whose own `CFBundleIdentifier` is the app's id or one of
/// its children (`<id>.something`). The file name is never evidence.
fn plugin_parts(id: &str, home: &Path, lib: &Path, out: &mut Vec<AppPart>) {
    let child = format!("{id}.");
    for (base, outside) in [(home.join("Library"), false), (lib.to_path_buf(), true)] {
        for dir in PLUGIN_DIRS {
            for (_, path) in entries(&base.join(dir)) {
                let Some(found) = super::apps::bundle_id(&path) else {
                    continue;
                };
                if found == id || found.starts_with(&child) {
                    push_if_exists(out, path, "Plug-in", outside);
                }
            }
        }
    }
}

/// Locations named only by the exact id or by the exact name of the program
/// (diagnostic and crash reports, recent documents, autosave, SDK folders).
/// Each rule is an equality or a fixed shape; nothing is a substring match.
fn exact_name_parts(id: &str, exes: &[String], home: &Path, lib: &Path, out: &mut Vec<AppPart>) {
    let hl = home.join("Library");
    for (base, outside) in [(&hl, false), (&lib.to_path_buf(), true)] {
        for sub in ["Logs/DiagnosticReports", "Logs/DiagnosticReports/Retired"] {
            for (name, path) in entries(&base.join(sub)) {
                let mine = exes.iter().any(|x| {
                    name.strip_prefix(x.as_str())
                        .and_then(|r| r.strip_prefix('_'))
                        .is_some_and(starts_with_date)
                });
                if mine {
                    push_if_exists(out, path, "Diagnostic reports", outside);
                }
            }
        }
        for (name, path) in entries(&base.join("Application Support/CrashReporter")) {
            let mine = exes.iter().any(|x| {
                name.strip_prefix(x.as_str())
                    .and_then(|r| r.strip_prefix('_'))
                    .and_then(|r| r.strip_suffix(".plist"))
                    .is_some_and(is_uuid)
            });
            if mine {
                push_if_exists(out, path, "Crash reporter", outside);
            }
        }
    }
    // The recent-documents lists are named by the lowercased id.
    let lower = id.to_lowercase();
    let recent = hl.join(
        "Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments",
    );
    for (name, path) in entries(&recent) {
        if name == format!("{lower}.sfl2") || name == format!("{lower}.sfl3") {
            push_if_exists(out, path, "Recent documents", false);
        }
    }
    let exact = [
        (
            hl.join("Caches/com.apple.nsurlsessiond/Downloads").join(id),
            "Downloads",
        ),
        (
            hl.join("Application Support/Autosave Information").join(id),
            "Autosave",
        ),
        (hl.join("Autosave Information").join(id), "Autosave"),
        (
            hl.join("Caches/com.plausiblelabs.crashreporter.data")
                .join(id),
            "SDK data",
        ),
        (hl.join("Caches/com.crashlytics.data").join(id), "SDK data"),
        (hl.join("Caches").join(format!("{id}.ShipIt")), "ShipIt"),
        (
            hl.join("SyncedPreferences").join(format!("{id}.plist")),
            "Synced preferences",
        ),
    ];
    for (path, label) in exact {
        push_if_exists(out, path, label, false);
    }
}

/// Release channels some apps put after their id in a folder name
/// (`com.qoder.app.stable`). A closed list: any other word is not evidence.
const CHANNELS: &[&str] = &["stable", "beta", "nightly", "preview", "dev", "canary"];

/// The program a launch-item plist runs: `Program`, else the first of
/// `ProgramArguments`. Read as data, never run. `None` for anything but a
/// regular file of at most 1 MiB with an absolute program path.
pub fn launch_program(plist: &Path) -> Option<PathBuf> {
    const CAP: u64 = 1 << 20;
    let meta = fs::symlink_metadata(plist).ok()?;
    if !meta.is_file() || meta.len() > CAP {
        return None;
    }
    let v = plist::Value::from_file(plist).ok()?;
    let d = v.as_dictionary()?;
    let program = d
        .get("Program")
        .and_then(|p| p.as_string())
        .or_else(|| d.get("ProgramArguments")?.as_array()?.first()?.as_string())?;
    let path = PathBuf::from(program);
    path.is_absolute().then_some(path)
}

/// `path` with every link resolved, also when its last part does not exist
/// (the folder is resolved and the name added back).
fn resolved(path: &Path) -> Option<PathBuf> {
    if let Ok(p) = fs::canonicalize(path) {
        return Some(p);
    }
    let name = path.file_name()?;
    Some(fs::canonicalize(path.parent()?).ok()?.join(name))
}

/// Browsers' native-messaging folders under `Application Support`.
const NATIVE_HOST_DIRS: &[&str] = &[
    "Google/Chrome/NativeMessagingHosts",
    "Chromium/NativeMessagingHosts",
    "Microsoft Edge/NativeMessagingHosts",
    "BraveSoftware/Brave-Browser/NativeMessagingHosts",
    "Mozilla/NativeMessagingHosts",
];

/// The `path` a native-messaging manifest names. Regular file of at most
/// 64 KiB, parsed as JSON data, never run or shell-parsed; absolute only.
fn manifest_path(file: &Path) -> Option<PathBuf> {
    const CAP: u64 = 64 << 10;
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || meta.len() > CAP {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let p = PathBuf::from(v.get("path")?.as_str()?);
    p.is_absolute().then_some(p)
}

/// Native-messaging manifests whose host program is inside the app's bundle
/// (links resolved), whatever the manifest is called.
fn native_host_parts(app: &AppBundle, hl: &Path, lib: &Path, out: &mut Vec<AppPart>) {
    let Some(bundle) = resolved(&app.path) else {
        return;
    };
    for (base, outside) in [
        (hl.join("Application Support"), false),
        (lib.join("Application Support"), true),
    ] {
        for rel in NATIVE_HOST_DIRS {
            for (name, path) in entries(&base.join(rel)) {
                if name.ends_with(".json")
                    && manifest_path(&path)
                        .and_then(|prog| resolved(&prog))
                        .is_some_and(|prog| prog.starts_with(&bundle))
                {
                    push_if_exists(out, path, "Browser integration", outside);
                }
            }
        }
    }
}

/// Launch items of the user and of `/Library` that run a program inside the
/// app's bundle, whatever the item's file is called.
fn launch_item_parts(app: &AppBundle, hl: &Path, lib: &Path, out: &mut Vec<AppPart>) {
    let Some(bundle) = resolved(&app.path) else {
        return;
    };
    for (dir, label, outside) in [
        (hl.join("LaunchAgents"), "LaunchAgents", false),
        (lib.join("LaunchAgents"), "LaunchAgents", true),
        (lib.join("LaunchDaemons"), "LaunchDaemons", true),
    ] {
        for (name, path) in entries(&dir) {
            if !name.ends_with(".plist") {
                continue;
            }
            let inside = launch_program(&path)
                .and_then(|prog| resolved(&prog))
                .is_some_and(|prog| prog.starts_with(&bundle));
            if inside {
                push_if_exists(out, path, label, outside);
            }
        }
    }
}

/// The Steam game number when the app is only a shortcut: its launcher is a
/// script (`#!`, at most 1 MiB) that opens `steam://run/<n>`. Read as text,
/// never run.
pub fn steam_shortcut(app: &AppBundle) -> Option<u64> {
    use std::io::Read;
    const CAP: u64 = 1 << 20;
    // A FIFO would block the open for ever: look before opening.
    if !fs::metadata(&app.executable).ok()?.is_file() {
        return None;
    }
    let mut f = fs::File::open(&app.executable).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut head = [0u8; 2];
    f.read_exact(&mut head).ok()?;
    if &head != b"#!" {
        return None;
    }
    let mut bytes = Vec::new();
    // Only the first MiB is read: a longer script is judged by that part.
    f.take(CAP).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let rest = text.split_once("steam://run/")?.1;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// The names an app bundle goes by.
#[derive(Clone, Debug, Default)]
pub struct BundleNames {
    pub bundle_name: Option<String>,
    pub display_name: Option<String>,
    /// The bundle's file name without `.app`.
    pub file_stem: String,
}

/// Words that name a kind of folder, not a product: never a name to match.
const GENERIC_NAMES: &[&str] = &[
    "library",
    "data",
    "cache",
    "caches",
    "shared",
    "common",
    "support",
    "resources",
    "application support",
    "applications",
    "logs",
    "preferences",
    "documents",
];

/// The forms of an app's own names that a folder can be called: each name as
/// it is, with the spaces removed, and with them turned into `-` or `_`. A
/// guarded set: at least `MIN_NAME` characters, one plain path component, no
/// leading dot, and never a generic word. A trailing version is dropped only
/// when `CFBundleName` itself lacks it (`Alfred 4` goes by `Alfred`).
pub fn name_variants(info: &BundleNames) -> std::collections::BTreeSet<String> {
    let mut bases: Vec<String> = Vec::new();
    for n in [
        info.bundle_name.as_deref(),
        info.display_name.as_deref(),
        Some(info.file_stem.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        bases.push(n.to_string());
        // `Alfred 4` -> `Alfred` only when the bundle name is that shorter name.
        if let (Some(bn), Some((head, tail))) = (info.bundle_name.as_deref(), n.rsplit_once(' '))
            && head == bn
            && !tail.is_empty()
            && tail.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            bases.push(head.to_string());
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for b in bases {
        for v in [
            b.clone(),
            b.replace(' ', ""),
            b.replace(' ', "-"),
            b.replace(' ', "_"),
        ] {
            let ok = super::apps::plain_component(&v)
                && !v.starts_with('.')
                && v.chars().count() >= MIN_NAME
                && !GENERIC_NAMES.contains(&v.to_lowercase().as_str());
            if ok {
                out.insert(v);
            }
        }
    }
    out
}

/// What the app's own `Info.plist` calls it (the app's `name` when absent).
fn bundle_names_of(app: &AppBundle) -> BundleNames {
    let (bundle_name, display_name) = super::apps::plist_names(&app.path);
    BundleNames {
        bundle_name,
        display_name: display_name.or_else(|| Some(app.name.clone())),
        file_stem: app
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Folders in four places of `~/Library` named exactly like one of the app's
/// own names (`Application Support`, `Caches`, `Logs`, and `Saved Application
/// State` as `<name>.savedState`). Weak evidence: tier `ByName`, so never
/// taken by a bulk mark. Case is ignored, as the disk does.
fn name_variant_parts(app: &AppBundle, hl: &Path, out: &mut Vec<AppPart>) {
    let variants = name_variants(&bundle_names_of(app));
    if variants.is_empty() {
        return;
    }
    let lower: Vec<String> = variants.iter().map(|v| v.to_lowercase()).collect();
    for (dir, suffix) in [
        ("Application Support", ""),
        ("Caches", ""),
        ("Logs", ""),
        ("Saved Application State", ".savedState"),
    ] {
        for (name, path) in entries(&hl.join(dir)) {
            let Some(stem) = name.strip_suffix(suffix) else {
                continue;
            };
            if lower.iter().any(|v| *v == stem.to_lowercase())
                && fs::symlink_metadata(&path).is_ok()
                && !out.iter().any(|p| p.path == path)
            {
                out.push(AppPart {
                    path,
                    label: format!("{dir}, matched by name"),
                    shared_vendor: false,
                    outside_home: false,
                    temp: false,
                    locked: None,
                    tier: Tier::ByName,
                    warn: None,
                });
            }
        }
    }
}

/// Another installed bundle has the same id (`Xcode` and `Xcode-beta`): what
/// the id names is not this bundle's alone. Equality, ignoring case.
pub fn shares_id(app: &AppBundle, siblings: &[AppBundle]) -> bool {
    !app.id.is_empty()
        && siblings
            .iter()
            .any(|s| s.path != app.path && s.id.eq_ignore_ascii_case(&app.id))
}

/// The app's folders in `Group Containers`. With the groups its signature
/// declares (`Some`), exactly the folders with those names; a folder not named
/// after the app's own id may be shared with another app, so it is kept out of
/// bulk marks and carries a warning. Without them (`None`: unsigned, damaged,
/// no groups declared) the old rule: the name minus its team id is the id or
/// `group.<id>`. Apple's own groups are never attached.
fn group_container_parts(id: &str, hl: &Path, groups: Option<&[String]>, out: &mut Vec<AppPart>) {
    for (name, path) in entries(&hl.join("Group Containers")) {
        let bare = strip_team_id(&name);
        let own = bare == id || bare == format!("group.{id}");
        let listed = match groups {
            Some(list) => list.contains(&name),
            None => own,
        };
        if !listed || bare.starts_with("group.com.apple.") || bare.starts_with("com.apple.") {
            continue;
        }
        if own || groups.is_none() {
            push_if_exists(out, path, "Group Containers", false);
        } else if fs::symlink_metadata(&path).is_ok() && !out.iter().any(|p| p.path == path) {
            out.push(AppPart {
                path,
                label: "Group Containers".to_string(),
                shared_vendor: false,
                outside_home: false,
                temp: false,
                locked: None,
                tier: Tier::Likely,
                warn: Some(SHARED_GROUP_WARN.to_string()),
            });
        }
    }
}

/// The review's warning for an app group that is not named after the app.
const SHARED_GROUP_WARN: &str =
    "App group declared by this app's signature; other apps of the same developer may use it too";

/// Every place named by one exact id (the app's, or a helper's of its own).
fn id_parts(id: &str, hl: &Path, lib: &Path, out: &mut Vec<AppPart>) {
    for dir in [
        "Caches",
        "Containers",
        "HTTPStorages",
        "WebKit",
        "Application Scripts",
    ] {
        push_if_exists(out, hl.join(dir).join(id), dir, false);
    }
    push_if_exists(
        out,
        hl.join("Application Support").join(id),
        "Application Support",
        false,
    );
    push_if_exists(
        out,
        hl.join("Preferences").join(format!("{id}.plist")),
        "Preferences",
        false,
    );
    for p in starting_with(&hl.join("Preferences/ByHost"), &format!("{id}.")) {
        push_if_exists(out, p, "Preferences", false);
    }
    push_if_exists(
        out,
        hl.join("Saved Application State")
            .join(format!("{id}.savedState")),
        "Saved State",
        false,
    );
    push_if_exists(
        out,
        hl.join("Cookies").join(format!("{id}.binarycookies")),
        "Cookies",
        false,
    );
    for p in starting_with(&hl.join("LaunchAgents"), &format!("{id}.")) {
        push_if_exists(out, p, "LaunchAgents", false);
    }
    // /Library: needs the password to change.
    push_if_exists(
        out,
        lib.join("Application Support").join(id),
        "Application Support",
        true,
    );
    push_if_exists(out, lib.join("Caches").join(id), "Caches", true);
    push_if_exists(
        out,
        lib.join("Preferences").join(format!("{id}.plist")),
        "Preferences",
        true,
    );
    for dir in ["LaunchAgents", "LaunchDaemons", "PrivilegedHelperTools"] {
        for p in starting_with(&lib.join(dir), &format!("{id}."))
            .into_iter()
            .chain(
                starting_with(&lib.join(dir), id)
                    .into_iter()
                    .filter(|p| p.file_name().is_some_and(|f| f == id)),
            )
        {
            push_if_exists(out, p, dir, true);
        }
    }
}

/// Everything that belongs to `app`: its bundle, wrapper bundles, the
/// per-app folders in `~/Library` and `/Library` (`lib`), a launcher
/// script's payload, and the vendor folder.
pub fn parts_of(app: &AppBundle, siblings: &[AppBundle], home: &Path, lib: &Path) -> Vec<AppPart> {
    let hl = home.join("Library");
    let (id, name) = (app.id.as_str(), app.name.as_str());
    // An empty or slash-carrying id/name would turn `Caches/<id>` into the
    // whole `Caches` folder: such an app gets only its own bundle.
    if !super::apps::plain_component(id) || !super::apps::plain_component(name) {
        let mut only = Vec::new();
        push_if_exists(
            &mut only,
            app.path.clone(),
            "app",
            !app.path.starts_with(home),
        );
        return only;
    }
    let mut out = Vec::new();
    push_if_exists(
        &mut out,
        app.path.clone(),
        "app",
        !app.path.starts_with(home),
    );
    // The same id twice: nothing the id names is this bundle's alone.
    if shares_id(app, siblings) {
        return out;
    }
    for w in wrappers(app, siblings) {
        push_if_exists(&mut out, w.path.clone(), "app", !w.path.starts_with(home));
    }
    if let Some(p) = launcher_target(app, &hl) {
        push_if_exists(&mut out, p, "payload", false);
    }
    // The app's id and its own helpers' ids (`<id>.something`, from nested
    // bundles) name the same folders; a framework's helper does not count.
    let child = format!("{id}.");
    let mut ids = vec![id.to_string()];
    for (nid, _) in super::apps::nested_bundles(&app.path) {
        if nid.starts_with(&child) && super::apps::plain_component(&nid) && !ids.contains(&nid) {
            ids.push(nid);
        }
    }
    // The main app reads its signature's groups; helpers keep the name rule.
    let groups = super::entitlements::app_groups(&app.path);
    for (n, i) in ids.iter().enumerate() {
        id_parts(i, &hl, lib, &mut out);
        group_container_parts(
            i,
            &hl,
            if n == 0 { groups.as_deref() } else { None },
            &mut out,
        );
    }
    for dir in ["Application Support", "Caches"] {
        for ch in CHANNELS {
            push_if_exists(
                &mut out,
                hl.join(dir).join(format!("{id}.{ch}")),
                dir,
                false,
            );
        }
    }
    launch_item_parts(app, &hl, lib, &mut out);
    native_host_parts(app, &hl, lib, &mut out);
    push_if_exists(
        &mut out,
        hl.join("Application Support").join(name),
        "Application Support",
        false,
    );
    push_if_exists(&mut out, hl.join("Logs").join(name), "Logs", false);
    push_if_exists(
        &mut out,
        lib.join("Application Support").join(name),
        "Application Support",
        true,
    );
    // Program names: the app's own and its helpers' (shortcut: one more walk
    // of the bundle per app; reuse the index's walk if discovery gets slow).
    // Only the app's own program: a helper's name (`Installer`, `Updater`,
    // `Python`) is shared by many apps and by Apple's own programs.
    let exes: Vec<String> = app
        .executable
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .into_iter()
        .filter(|x| x.chars().count() >= MIN_NAME && super::apps::plain_component(x))
        .collect();
    exact_name_parts(id, &exes, home, lib, &mut out);
    plugin_parts(id, home, lib, &mut out);
    uuid_container_parts(app, &hl, &mut out);
    known_parts(id, &hl, &mut out);
    // Last of the name rules: whatever an exact rule found keeps its tier.
    name_variant_parts(app, &hl, &mut out);
    // The vendor folder (`Application Support/Autodesk`).
    let vendor = vendor_of(id);
    if !BIG_VENDORS.contains(&vendor.as_str())
        && let Some(vname) = vendor.split('.').nth(1)
    {
        let shared = siblings.iter().any(|s| {
            s.path != app.path
                && vendor_of(&s.id) == vendor
                && !wrappers(app, siblings).iter().any(|w| w.path == s.path)
        });
        if let Ok(rd) = fs::read_dir(hl.join("Application Support")) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().to_lowercase() == vname
                    && !out.iter().any(|p| p.path == e.path())
                {
                    out.push(AppPart {
                        path: e.path(),
                        label: "Vendor folder".to_string(),
                        shared_vendor: shared,
                        outside_home: false,
                        temp: false,
                        locked: None,
                        tier: Tier::Certain,
                        warn: None,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(path: &Path, id: &str, name: &str) -> AppBundle {
        AppBundle {
            path: path.to_path_buf(),
            id: id.to_string(),
            name: name.to_string(),
            version: String::new(),
            executable: path.join("Contents/MacOS").join(name),
            owner: "u".into(),
            last_used: 0,
        }
    }

    struct Env {
        _d: tempfile::TempDir,
        home: PathBuf,
        lib: PathBuf,
    }

    fn env() -> Env {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap().join("home");
        let lib = d.path().canonicalize().unwrap().join("lib");
        fs::create_dir_all(home.join("Library")).unwrap();
        fs::create_dir_all(&lib).unwrap();
        Env { _d: d, home, lib }
    }

    fn mk(p: &Path) {
        fs::create_dir_all(p).unwrap();
    }

    fn labels(parts: &[AppPart]) -> Vec<String> {
        parts
            .iter()
            .map(|p| p.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn files(parts: &[AppPart]) -> Vec<String> {
        let mut v = labels(parts);
        v.sort();
        v
    }

    fn all(e: &Env, a: &AppBundle) -> Vec<AppPart> {
        parts_of(a, std::slice::from_ref(a), &e.home, &e.lib)
    }

    fn touch(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }

    fn kratos(e: &Env) -> AppBundle {
        let a = app(
            &e.home.join("Applications/Kratos.app"),
            "com.foo.kratos",
            "Kratos",
        );
        mk(&a.path);
        a
    }

    #[test]
    fn diagnostic_report_starts_with_exe_then_date() {
        let e = env();
        let a = kratos(&e);
        let hd = e.home.join("Library/Logs/DiagnosticReports");
        let ld = e.lib.join("Logs/DiagnosticReports");
        for f in [
            "Kratos_2026-12-16-203839_Mac.diag",
            "Kratos_2026-12-16-203839_Mac.ips",
            "Retired/Kratos_2026-01-02-000000_Mac.ips",
        ] {
            touch(&hd.join(f));
        }
        touch(&ld.join("Kratos_2026-12-16-203839_Mac.crash"));
        // Not ours: another program that only contains or starts like it.
        for f in [
            "Kratos2_2026-12-16-203839_Mac.diag",
            "Kratos_notadate_Mac.diag",
            "xKratos_2026-12-16-203839_Mac.diag",
            "Kratos.diag",
        ] {
            touch(&hd.join(f));
        }
        let parts = all(&e, &a);
        let reports: Vec<&AppPart> = parts
            .iter()
            .filter(|p| p.label == "Diagnostic reports")
            .collect();
        assert_eq!(reports.len(), 4, "{reports:?}");
        assert_eq!(
            reports.iter().filter(|p| p.outside_home).count(),
            1,
            "the /Library one"
        );
    }

    #[test]
    fn crash_reporter_plist_exe_underscore_uuid() {
        let e = env();
        let a = kratos(&e);
        let uuid = "FA4B16EA-1111-2222-3333-444455556666";
        let home_dir = e.home.join("Library/Application Support/CrashReporter");
        touch(&home_dir.join(format!("Kratos_{uuid}.plist")));
        touch(&e.lib.join(format!(
            "Application Support/CrashReporter/Kratos_{uuid}.plist"
        )));
        for bad in [
            "Kratos_notauuid.plist",
            "Kratos_FA4B16EA-1111-2222-3333-44445555666.plist",
            "Other_FA4B16EA-1111-2222-3333-444455556666.plist",
        ] {
            touch(&home_dir.join(bad));
        }
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts
            .iter()
            .filter(|p| p.label == "Crash reporter")
            .collect();
        assert_eq!(got.len(), 2, "{got:?}");
    }

    #[test]
    fn recent_documents_sfl_lowercased_id_sfl2_and_sfl3() {
        let e = env();
        let a = app(
            &e.home.join("Applications/Kratos.app"),
            "com.Foo.Kratos",
            "Kratos",
        );
        mk(&a.path);
        let d = e.home.join("Library/Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments");
        touch(&d.join("com.foo.kratos.sfl2"));
        touch(&d.join("com.foo.kratos.sfl3"));
        touch(&d.join("com.foo.kratos2.sfl3"));
        touch(&d.join("com.foo.kratos.sfl4"));
        let parts = all(&e, &a);
        let got = files(
            &parts
                .iter()
                .filter(|p| p.label == "Recent documents")
                .cloned()
                .collect::<Vec<_>>(),
        );
        assert_eq!(got, ["com.foo.kratos.sfl2", "com.foo.kratos.sfl3"]);
    }

    #[test]
    fn a_case_only_difference_gives_one_part_not_two() {
        let e = env();
        let a = app(
            &e.home.join("Applications/Kratos.app"),
            "com.Foo.Kratos",
            "Kratos",
        );
        mk(&a.path);
        let d = e.home.join("Library/Application Support/com.apple.sharedfilelist/com.apple.LSSharedFileList.ApplicationRecentDocuments");
        touch(&d.join("com.foo.kratos.sfl3"));
        let parts = all(&e, &a);
        assert_eq!(
            parts
                .iter()
                .filter(|p| p.label == "Recent documents")
                .count(),
            1
        );
    }

    #[test]
    fn nsurlsessiond_downloads_exact_id() {
        let e = env();
        let a = kratos(&e);
        let d = e
            .home
            .join("Library/Caches/com.apple.nsurlsessiond/Downloads");
        mk(&d.join("com.foo.kratos"));
        mk(&d.join("com.foo.kratos2"));
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts.iter().filter(|p| p.label == "Downloads").collect();
        assert_eq!(got.len(), 1);
        assert!(got[0].path.ends_with("Downloads/com.foo.kratos"));
    }

    #[test]
    fn autosave_information_exact_id_both_places() {
        let e = env();
        let a = kratos(&e);
        mk(&e
            .home
            .join("Library/Application Support/Autosave Information/com.foo.kratos"));
        mk(&e.home.join("Library/Autosave Information/com.foo.kratos"));
        mk(&e.home.join("Library/Autosave Information/com.foo.kratosx"));
        let parts = all(&e, &a);
        assert_eq!(parts.iter().filter(|p| p.label == "Autosave").count(), 2);
    }

    #[test]
    fn sdk_per_id_subfolder_only() {
        let e = env();
        let a = kratos(&e);
        let c = e.home.join("Library/Caches");
        mk(&c.join("com.plausiblelabs.crashreporter.data/com.foo.kratos"));
        mk(&c.join("com.plausiblelabs.crashreporter.data/other.id"));
        mk(&c.join("com.crashlytics.data/com.foo.kratos"));
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts.iter().filter(|p| p.label == "SDK data").collect();
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(
            parts
                .iter()
                .all(|p| p.path != c.join("com.crashlytics.data")),
            "never the shared SDK folder itself"
        );
    }

    #[test]
    fn shipit_and_synced_preferences_exact() {
        let e = env();
        let a = kratos(&e);
        mk(&e.home.join("Library/Caches/com.foo.kratos.ShipIt"));
        mk(&e.home.join("Library/Caches/com.foo.kratos.ShipItx"));
        touch(
            &e.home
                .join("Library/SyncedPreferences/com.foo.kratos.plist"),
        );
        touch(
            &e.home
                .join("Library/SyncedPreferences/com.foo.kratosx.plist"),
        );
        let parts = all(&e, &a);
        assert_eq!(parts.iter().filter(|p| p.label == "ShipIt").count(), 1);
        assert_eq!(
            parts
                .iter()
                .filter(|p| p.label == "Synced preferences")
                .count(),
            1
        );
    }

    #[test]
    fn a_short_program_name_matches_no_reports() {
        let e = env();
        let a = app(
            &e.home.join("Applications/Dash.app"),
            "com.foo.dash",
            "Dash",
        );
        mk(&a.path);
        touch(
            &e.home
                .join("Library/Logs/DiagnosticReports/Dash_2026-12-16-203839_Mac.diag"),
        );
        assert!(all(&e, &a).iter().all(|p| p.label != "Diagnostic reports"));
    }

    fn bundle(dir: &Path, name: &str, id: &str) {
        let info = dir.join(name).join("Contents/Info.plist");
        fs::create_dir_all(info.parent().unwrap()).unwrap();
        let text = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>"#
        );
        fs::write(info, text).unwrap();
    }

    #[test]
    fn plugin_bundle_with_matching_identifier_found() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library");
        bundle(
            &hl.join("PreferencePanes"),
            "Whatever.prefPane",
            "com.foo.kratos",
        );
        bundle(
            &hl.join("Audio/Plug-Ins/VST3"),
            "K.vst3",
            "com.foo.kratos.vst",
        );
        bundle(
            &e.lib.join("Internet Plug-Ins"),
            "K.plugin",
            "com.foo.kratos",
        );
        bundle(&hl.join("QuickLook"), "K.qlgenerator", "com.foo.kratos.ql");
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts
            .iter()
            .filter(|p| {
                p.path.to_string_lossy().contains("Whatever")
                    || p.path.ends_with("K.vst3")
                    || p.path.ends_with("K.plugin")
                    || p.path.ends_with("K.qlgenerator")
            })
            .collect();
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(
            got.iter().filter(|p| p.outside_home).count(),
            1,
            "only /Library's"
        );
    }

    #[test]
    fn a_file_name_alone_is_not_evidence() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library");
        // Named like the app, but its own id says it is someone else's.
        bundle(
            &hl.join("PreferencePanes"),
            "Kratos.prefPane",
            "com.other.thing",
        );
        bundle(
            &hl.join("PreferencePanes"),
            "K2.prefPane",
            "com.foo.kratosx",
        );
        bundle(&hl.join("PreferencePanes"), "K3.prefPane", "com.foo");
        assert!(
            all(&e, &a)
                .iter()
                .all(|p| !p.path.to_string_lossy().contains("prefPane"))
        );
    }

    #[test]
    fn an_unreadable_info_plist_is_skipped() {
        let e = env();
        let a = kratos(&e);
        let dir = e.home.join("Library/Services/Broken.service/Contents");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Info.plist"), b"\x00\x01 not a plist").unwrap();
        fs::create_dir_all(e.home.join("Library/Services/NoPlist.service")).unwrap();
        assert!(
            all(&e, &a)
                .iter()
                .all(|p| !p.path.to_string_lossy().contains(".service"))
        );
    }

    #[test]
    fn a_plain_file_in_a_plugin_folder_is_skipped() {
        let e = env();
        let a = kratos(&e);
        touch(&e.home.join("Library/Components/com.foo.kratos"));
        assert!(
            all(&e, &a)
                .iter()
                .all(|p| !p.path.to_string_lossy().contains("Components"))
        );
    }

    fn temp_input(
        e: &Env,
        names: &[&str],
        open: &str,
    ) -> (PathBuf, crate::catalog::tempfiles::TempInput) {
        use crate::catalog::command::FakeRunner;
        use crate::catalog::tempfiles::{TempKind, TempRoot, discover_temp};
        let root = e.home.parent().unwrap().join("T");
        for n in names {
            touch(&root.join(n).join("f"));
        }
        let runner = FakeRunner::new(&[]).answering(&[("lsof", open)]);
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        let r = TempRoot {
            path: root.clone(),
            kind: TempKind::Temp,
            label: "t".into(),
        };
        (root, discover_temp(&[r], &runner, uid))
    }

    #[test]
    fn entry_named_id_or_id_dot_something_found() {
        let e = env();
        let (root, t) = temp_input(
            &e,
            &[
                "com.foo.kratos",
                "com.foo.kratos.helper",
                "com.foo.kratosx",
                "other",
            ],
            "",
        );
        let got = temp_parts("com.foo.kratos", &t);
        let names = files(&got);
        assert_eq!(
            names,
            ["com.foo.kratos", "com.foo.kratos.helper"],
            "{root:?}"
        );
        assert!(
            got.iter()
                .all(|p| p.temp && p.outside_home && p.locked.is_none())
        );
    }

    #[test]
    fn id_prefix_without_dot_not_found() {
        let e = env();
        let (_r, t) = temp_input(&e, &["com.foo.kratosx", "com.foo.krato"], "");
        assert!(temp_parts("com.foo.kratos", &t).is_empty());
    }

    #[test]
    fn locked_entry_is_shown_locked() {
        let e = env();
        let (root, t) = temp_input(&e, &["com.foo.kratos"], "");
        // Same entry, but a program has it open.
        let runner = crate::catalog::command::FakeRunner::new(&[]).answering(&[(
            "lsof",
            &format!("p42\ncKratosHelper\nn{}/com.foo.kratos/f\n", root.display()),
        )]);
        let r = crate::catalog::tempfiles::TempRoot {
            path: root,
            kind: crate::catalog::tempfiles::TempKind::Temp,
            label: "t".into(),
        };
        // SAFETY: getuid has no preconditions.
        let t2 = crate::catalog::tempfiles::discover_temp(&[r], &runner, unsafe { libc::getuid() });
        let got = temp_parts("com.foo.kratos", &t2);
        assert_eq!(got.len(), 1);
        assert!(
            got[0]
                .locked
                .as_deref()
                .is_some_and(|l| l.contains("KratosHelper")),
            "{:?}",
            got[0].locked
        );
        drop(t);
    }

    #[test]
    fn socket_entries_and_a_folder_holding_one_are_not_offered() {
        let e = env();
        let root = e.home.parent().unwrap().join("T");
        mk(&root.join("com.foo.kratos.d"));
        let _s = std::os::unix::net::UnixListener::bind(root.join("com.foo.kratos.d/s")).unwrap();
        let _s2 = std::os::unix::net::UnixListener::bind(root.join("com.foo.kratos")).unwrap();
        let runner = crate::catalog::command::FakeRunner::new(&[]).answering(&[("lsof", "")]);
        let r = crate::catalog::tempfiles::TempRoot {
            path: root,
            kind: crate::catalog::tempfiles::TempKind::Temp,
            label: "t".into(),
        };
        // SAFETY: getuid has no preconditions.
        let t = crate::catalog::tempfiles::discover_temp(&[r], &runner, unsafe { libc::getuid() });
        assert!(temp_parts("com.foo.kratos", &t).is_empty());
    }

    fn container(base: &Path, uuid: &str, id: &str) -> PathBuf {
        let d = base.join("Library/Containers").join(uuid);
        fs::create_dir_all(&d).unwrap();
        let text = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>MCMMetadataIdentifier</key><string>{id}</string></dict></plist>"#
        );
        fs::write(d.join(".com.apple.containermanagerd.metadata.plist"), text).unwrap();
        d
    }

    #[test]
    fn uuid_container_joins_app_by_identifier() {
        let e = env();
        let a = kratos(&e);
        let c = container(
            &e.home,
            "FA4B16EA-1111-2222-3333-444455556666",
            "com.foo.kratos",
        );
        container(
            &e.home,
            "AAAAAAAA-1111-2222-3333-444455556666",
            "com.other.thing",
        );
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts.iter().filter(|p| p.label == "Containers").collect();
        assert_eq!(got.len(), 1, "{got:?}");
        assert_eq!(got[0].path, c);
    }

    #[test]
    fn nested_helper_identifier_joins_too() {
        let e = env();
        let a = kratos(&e);
        bundle(
            &a.path.join("Contents/Library/LoginItems"),
            "H.app",
            "com.foo.kratos.helper",
        );
        let c = container(
            &e.home,
            "FA4B16EA-1111-2222-3333-444455556666",
            "com.foo.kratos.helper",
        );
        assert!(all(&e, &a).iter().any(|p| p.path == c));
    }

    fn kratos_with_extension(e: &Env) -> AppBundle {
        let a = kratos(e);
        bundle(
            &a.path.join("Contents/PlugIns"),
            "Share.appex",
            "com.foo.kratos.share",
        );
        bundle(
            &a.path.join("Contents/XPCServices"),
            "Svc.xpc",
            "com.foo.kratos.svc",
        );
        a
    }

    #[test]
    fn containers_group_containers_application_scripts_use_nested_ids() {
        let e = env();
        let a = kratos_with_extension(&e);
        let hl = e.home.join("Library");
        let want = [
            hl.join("Containers/com.foo.kratos.share"),
            hl.join("Application Scripts/com.foo.kratos.share"),
            hl.join("Group Containers/ABCDEFGHIJ.com.foo.kratos.share"),
            hl.join("Group Containers/group.com.foo.kratos.share"),
            hl.join("Caches/com.foo.kratos.svc"),
            hl.join("Preferences/com.foo.kratos.share.plist"),
        ];
        for p in &want {
            mk(p);
        }
        let got = all(&e, &a);
        for p in &want {
            assert!(got.iter().any(|g| &g.path == p), "{p:?} missing in {got:?}");
        }
    }

    #[test]
    fn xpc_and_extension_ids_count() {
        let e = env();
        let a = kratos_with_extension(&e);
        let hl = e.home.join("Library");
        mk(&hl.join("HTTPStorages/com.foo.kratos.svc"));
        mk(&hl.join("Saved Application State/com.foo.kratos.share.savedState"));
        let got = all(&e, &a);
        assert!(
            got.iter()
                .any(|g| g.path.ends_with("HTTPStorages/com.foo.kratos.svc"))
        );
        assert!(got.iter().any(|g| {
            g.path
                .ends_with("Saved Application State/com.foo.kratos.share.savedState")
        }));
    }

    #[test]
    fn no_substring_leak_from_a_nested_id() {
        let e = env();
        let a = kratos_with_extension(&e);
        let hl = e.home.join("Library");
        let leaks = [
            hl.join("Containers/com.foo.kratos.sharex"),
            hl.join("Application Scripts/xcom.foo.kratos.share"),
            hl.join("Caches/com.foo.kratos.svc2"),
            hl.join("Group Containers/ABCDEFGHIJ.com.foo.kratos.shar"),
        ];
        for p in &leaks {
            mk(p);
        }
        let got = all(&e, &a);
        for p in &leaks {
            assert!(got.iter().all(|g| &g.path != p), "{p:?} must not belong");
        }
    }

    #[test]
    fn a_frameworks_nested_id_does_not_claim_its_folders() {
        let e = env();
        let a = kratos(&e);
        bundle(
            &a.path
                .join("Contents/Frameworks/Sparkle.framework/Versions/B"),
            "Updater.app",
            "org.sparkle-project.Sparkle.Updater",
        );
        let c = e
            .home
            .join("Library/Caches/org.sparkle-project.Sparkle.Updater");
        mk(&c);
        assert!(all(&e, &a).iter().all(|g| g.path != c));
    }

    fn launch_item(dir: &Path, name: &str, body: &str) -> PathBuf {
        let p = dir.join(name);
        fs::create_dir_all(dir).unwrap();
        fs::write(
            &p,
            format!(
                r#"<?xml version="1.0"?><plist version="1.0"><dict><key>Label</key><string>x</string>{body}</dict></plist>"#
            ),
        )
        .unwrap();
        p
    }

    fn program_args(path: &Path) -> String {
        format!(
            "<key>ProgramArguments</key><array><string>{}</string><string>--go</string></array>",
            path.display()
        )
    }

    #[test]
    fn plist_whose_program_is_inside_bundle_belongs_to_app() {
        let e = env();
        let a = kratos(&e);
        let exe = a.path.join("Contents/MacOS/kratosd");
        touch(&exe);
        let hl = e.home.join("Library/LaunchAgents");
        let by_args = launch_item(&hl, "weird-name.plist", &program_args(&exe));
        let by_program = launch_item(
            &e.lib.join("LaunchDaemons"),
            "other-name.plist",
            &format!("<key>Program</key><string>{}</string>", exe.display()),
        );
        let got = all(&e, &a);
        let agent = got.iter().find(|p| p.path == by_args).expect("agent");
        assert!(!agent.outside_home);
        let daemon = got.iter().find(|p| p.path == by_program).expect("daemon");
        assert!(daemon.outside_home && daemon.label == "LaunchDaemons");
    }

    #[test]
    fn program_outside_bundle_not_attached() {
        let e = env();
        let a = kratos(&e);
        let other = e.home.join("bin/tool");
        touch(&other);
        let sibling = e.home.join("Applications/Kratos.app.backup/x");
        touch(&sibling);
        let hl = e.home.join("Library/LaunchAgents");
        let p1 = launch_item(&hl, "a.plist", &program_args(&other));
        let p2 = launch_item(&hl, "b.plist", &program_args(&sibling));
        let got = all(&e, &a);
        assert!(got.iter().all(|p| p.path != p1 && p.path != p2));
    }

    #[test]
    fn program_through_symlink_resolved_with_canonicalize() {
        let e = env();
        let a = kratos(&e);
        let real = a.path.join("Contents/MacOS/kratosd");
        touch(&real);
        let outside_target = e.home.join("elsewhere/tool");
        touch(&outside_target);
        // A link in the app that points out of it: the program is not the app's.
        let link_out = a.path.join("Contents/MacOS/out");
        std::os::unix::fs::symlink(&outside_target, &link_out).unwrap();
        // A link outside that points into the app: the program is the app's.
        let link_in = e.home.join("bin/kratosd");
        fs::create_dir_all(link_in.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&real, &link_in).unwrap();
        let hl = e.home.join("Library/LaunchAgents");
        let out = launch_item(&hl, "out.plist", &program_args(&link_out));
        let inn = launch_item(&hl, "in.plist", &program_args(&link_in));
        let got = all(&e, &a);
        assert!(got.iter().all(|p| p.path != out), "points out of the app");
        assert!(got.iter().any(|p| p.path == inn), "points into the app");
    }

    #[test]
    fn unreadable_plist_is_skipped() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library/LaunchAgents");
        fs::create_dir_all(&hl).unwrap();
        fs::write(hl.join("junk.plist"), b"\x00 not a plist").unwrap();
        fs::write(hl.join("big.plist"), vec![b' '; 2 << 20]).unwrap();
        launch_item(&hl, "noprogram.plist", "");
        launch_item(
            &hl,
            "relative.plist",
            "<key>Program</key><string>kratosd</string>",
        );
        let got = all(&e, &a);
        assert!(got.iter().all(|p| p.label != "LaunchAgents"), "{got:?}");
    }

    #[test]
    fn launch_program_reads_program_then_first_argument() {
        let d = tempfile::tempdir().unwrap();
        let both = launch_item(
            d.path(),
            "both.plist",
            "<key>Program</key><string>/a/b</string><key>ProgramArguments</key><array><string>/c/d</string></array>",
        );
        assert_eq!(launch_program(&both), Some(PathBuf::from("/a/b")));
        let args = launch_item(
            d.path(),
            "args.plist",
            "<key>ProgramArguments</key><array><string>/c/d</string></array>",
        );
        assert_eq!(launch_program(&args), Some(PathBuf::from("/c/d")));
        assert_eq!(launch_program(&d.path().join("missing.plist")), None);
    }

    fn manifest(dir: &Path, name: &str, path: &Path) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        fs::write(
            &p,
            format!(
                r#"{{"name":"x","type":"stdio","path":"{}"}}"#,
                path.display()
            ),
        )
        .unwrap();
        p
    }

    #[test]
    fn manifest_path_inside_bundle_found() {
        let e = env();
        let a = kratos(&e);
        let host = a.path.join("Contents/MacOS/host");
        touch(&host);
        let chrome = e
            .home
            .join("Library/Application Support/Google/Chrome/NativeMessagingHosts");
        let m = manifest(&chrome, "com.vendor.host.json", &host);
        let sys = manifest(
            &e.lib
                .join("Application Support/Mozilla/NativeMessagingHosts"),
            "other-name.json",
            &host,
        );
        let got = all(&e, &a);
        let home_part = got.iter().find(|p| p.path == m).expect("home manifest");
        assert!(!home_part.outside_home && home_part.label == "Browser integration");
        assert!(
            got.iter()
                .find(|p| p.path == sys)
                .expect("library")
                .outside_home
        );
    }

    #[test]
    fn path_outside_not_found() {
        let e = env();
        let a = kratos(&e);
        let other = e.home.join("tools/host");
        touch(&other);
        let dir = e
            .home
            .join("Library/Application Support/Microsoft Edge/NativeMessagingHosts");
        let m = manifest(&dir, "a.json", &other);
        let rel = dir.join("rel.json");
        fs::write(&rel, r#"{"path":"host"}"#).unwrap();
        let got = all(&e, &a);
        assert!(got.iter().all(|p| p.path != m && p.path != rel));
    }

    #[test]
    fn symlinked_manifest_refused() {
        let e = env();
        let a = kratos(&e);
        let host = a.path.join("Contents/MacOS/host");
        touch(&host);
        let real = manifest(&e.home.join("elsewhere"), "real.json", &host);
        let dir = e
            .home
            .join("Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts");
        fs::create_dir_all(&dir).unwrap();
        let link = dir.join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(all(&e, &a).iter().all(|p| p.path != link));
    }

    #[test]
    fn over_64_kib_refused_and_invalid_json_skipped() {
        let e = env();
        let a = kratos(&e);
        let host = a.path.join("Contents/MacOS/host");
        touch(&host);
        let dir = e
            .home
            .join("Library/Application Support/Chromium/NativeMessagingHosts");
        fs::create_dir_all(&dir).unwrap();
        let big = dir.join("big.json");
        fs::write(
            &big,
            format!(
                r#"{{"path":"{}","pad":"{}"}}"#,
                host.display(),
                "x".repeat(70_000)
            ),
        )
        .unwrap();
        let bad = dir.join("bad.json");
        fs::write(&bad, b"{ not json").unwrap();
        let notstr = dir.join("num.json");
        fs::write(&notstr, br#"{"path":5}"#).unwrap();
        let got = all(&e, &a);
        assert!(
            got.iter()
                .all(|p| p.path != big && p.path != bad && p.path != notstr)
        );
    }

    #[test]
    fn firefox_under_mozilla_and_library_both_read() {
        let e = env();
        let a = kratos(&e);
        let host = a.path.join("Contents/MacOS/host");
        touch(&host);
        let m1 = manifest(
            &e.home
                .join("Library/Application Support/Mozilla/NativeMessagingHosts"),
            "ff.json",
            &host,
        );
        let m2 = manifest(
            &e.lib
                .join("Application Support/Mozilla/NativeMessagingHosts"),
            "ff2.json",
            &host,
        );
        let got = all(&e, &a);
        assert!(got.iter().any(|p| p.path == m1) && got.iter().any(|p| p.path == m2));
    }

    #[test]
    fn id_dot_stable_in_application_support_and_caches_found() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library");
        let want = [
            hl.join("Application Support/com.foo.kratos.stable"),
            hl.join("Caches/com.foo.kratos.beta"),
            hl.join("Caches/com.foo.kratos.canary"),
        ];
        for p in &want {
            mk(p);
        }
        let got = all(&e, &a);
        for p in &want {
            assert!(got.iter().any(|g| &g.path == p), "{p:?}");
        }
    }

    #[test]
    fn id_dot_stablex_not_found() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library");
        let no = [
            hl.join("Application Support/com.foo.kratos.stablex"),
            hl.join("Application Support/xcom.foo.kratos.stable"),
            hl.join("Application Support/com.foo.kratos.stable.old"),
            hl.join("Caches/com.foo.kratos.Stable"),
        ];
        for p in &no {
            mk(p);
        }
        let got = all(&e, &a);
        for p in &no {
            assert!(got.iter().all(|g| &g.path != p), "{p:?}");
        }
    }

    #[test]
    fn unknown_channel_word_not_found() {
        let e = env();
        let a = kratos(&e);
        let p = e
            .home
            .join("Library/Application Support/com.foo.kratos.insiders");
        mk(&p);
        assert!(all(&e, &a).iter().all(|g| g.path != p));
    }

    #[test]
    fn other_places_not_widened() {
        let e = env();
        let a = kratos(&e);
        let hl = e.home.join("Library");
        let no = [
            hl.join("Logs/com.foo.kratos.stable"),
            hl.join("Containers/com.foo.kratos.stable"),
            e.lib.join("Application Support/com.foo.kratos.stable"),
        ];
        for p in &no {
            mk(p);
        }
        let got = all(&e, &a);
        // Containers/<id>.stable is the one a helper-id rule might find; it
        // must not come from the channel list.
        assert!(got.iter().all(|g| g.path != no[0] && g.path != no[2]));
    }

    fn second_install(e: &Env, dir: &str, id: &str) -> AppBundle {
        let b = app(&e.home.join(dir).join("Kratos Beta.app"), id, "Kratos Beta");
        mk(&b.path);
        b
    }

    #[test]
    fn two_bundles_one_id_each_plan_is_bundle_plus_own_contents() {
        let e = env();
        let a = kratos(&e);
        let b = second_install(&e, "Other", "com.foo.kratos");
        let hl = e.home.join("Library");
        mk(&hl.join("Caches/com.foo.kratos"));
        mk(&hl.join("Containers/com.foo.kratos"));
        touch(&hl.join("Logs/DiagnosticReports/Kratos_2026-12-16-203839_Mac.diag"));
        let sib = [a.clone(), b.clone()];
        for me in [&a, &b] {
            let got = parts_of(me, &sib, &e.home, &e.lib);
            assert_eq!(got.len(), 1, "{got:?}");
            assert_eq!(got[0].path, me.path);
            assert_eq!(got[0].label, "app");
        }
    }

    #[test]
    fn same_id_in_other_case_still_shares() {
        let e = env();
        let a = kratos(&e);
        let b = second_install(&e, "Other", "COM.FOO.KRATOS");
        mk(&e.home.join("Library/Caches/com.foo.kratos"));
        assert!(shares_id(&a, &[a.clone(), b]));
        assert_eq!(
            parts_of(
                &a,
                &[a.clone(), second_install(&e, "O2", "com.foo.Kratos")],
                &e.home,
                &e.lib
            )
            .len(),
            1
        );
    }

    #[test]
    fn vendor_shared_test_is_separate_from_same_id_guard() {
        let e = env();
        let a = kratos(&e);
        // Same vendor, different id: id folders stay, the guard is not on.
        let b = second_install(&e, "Other", "com.foo.kratos.beta");
        mk(&e.home.join("Library/Caches/com.foo.kratos"));
        assert!(!shares_id(&a, &[a.clone(), b.clone()]));
        let got = parts_of(&a, &[a.clone(), b], &e.home, &e.lib);
        assert!(
            got.iter()
                .any(|p| p.path.ends_with("Caches/com.foo.kratos"))
        );
    }

    fn script_app(e: &Env, name: &str, text: &[u8]) -> AppBundle {
        let a = app(
            &e.home.join("Applications").join(format!("{name}.app")),
            &format!("com.valvesoftware.{}", name.replace(' ', "")),
            name,
        );
        mk(&a.path.join("Contents/MacOS"));
        fs::write(&a.executable, text).unwrap();
        a
    }

    #[test]
    fn launcher_with_steam_run_url_labelled() {
        let e = env();
        let a = script_app(&e, "Portal 2", b"#!/bin/sh\nopen steam://run/620\n");
        assert_eq!(steam_shortcut(&a), Some(620));
    }

    #[test]
    fn other_script_unchanged() {
        let e = env();
        let a = script_app(
            &e,
            "Other",
            b"#!/bin/sh\nopen https://example.com/steam://run/x\n",
        );
        assert_eq!(steam_shortcut(&a), None);
        let b = script_app(&e, "NotScript", b"steam://run/620 but not a script");
        assert_eq!(
            steam_shortcut(&b),
            None,
            "a binary or text without #! is not read as a script"
        );
        let c = script_app(
            &e,
            "Big",
            &[
                b"#!/bin/sh\n".as_slice(),
                &vec![b'#'; 2 << 20],
                b"\nopen steam://run/1\n",
            ]
            .concat(),
        );
        assert_eq!(steam_shortcut(&c), None, "past the 1 MiB cap");
        let d = script_app(&e, "NoDigits", b"#!/bin/sh\nopen steam://run/abc\n");
        assert_eq!(steam_shortcut(&d), None);
    }

    #[test]
    fn steam_folders_never_offered_and_size_is_the_shortcuts_own() {
        let e = env();
        let a = script_app(&e, "Portal 2", b"#!/bin/sh\nopen steam://run/620\n");
        let hl = e.home.join("Library");
        for d in [
            "Application Support/Steam/steamapps/common/Portal 2",
            "Application Support/Steam",
            "Application Support/Portal 2",
        ] {
            touch(&hl.join(d).join("game.bin"));
        }
        let got = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        assert!(
            got.iter()
                .all(|p| !p.path.components().any(|c| c.as_os_str() == "Steam")),
            "{got:?}"
        );
        assert!(got.iter().any(|p| p.path == a.path), "the shortcut itself");
    }

    fn names(bundle: Option<&str>, display: Option<&str>, stem: &str) -> BundleNames {
        BundleNames {
            bundle_name: bundle.map(String::from),
            display_name: display.map(String::from),
            file_stem: stem.to_string(),
        }
    }

    fn set(v: &[&str]) -> std::collections::BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn foo_bar_gives_foobar_foo_dash_bar_foo_underscore_bar() {
        let got = name_variants(&names(Some("Foo Bar Baz"), None, "Foo Bar Baz"));
        assert_eq!(
            got,
            set(&["Foo Bar Baz", "FooBarBaz", "Foo-Bar-Baz", "Foo_Bar_Baz"])
        );
    }

    #[test]
    fn alfred_4_gives_alfred_only_when_name_lacks_version() {
        let got = name_variants(&names(Some("Alfred"), Some("Alfred 4"), "Alfred 4"));
        assert!(got.contains("Alfred") && got.contains("Alfred 4") && got.contains("Alfred4"));
        // The bundle name itself carries the version: no shorter name is invented.
        let kept = name_variants(&names(Some("Alfred 4"), Some("Alfred 4"), "Alfred 4"));
        assert!(!kept.contains("Alfred"), "{kept:?}");
        // No bundle name at all: nothing is stripped either.
        let none = name_variants(&names(None, Some("Alfred 4"), "Alfred 4"));
        assert!(!none.contains("Alfred"), "{none:?}");
    }

    #[test]
    fn refuses_library_data_cache_shared_common_support_resources() {
        for w in [
            "Library",
            "Data",
            "Cache",
            "Caches",
            "Shared",
            "Common",
            "Support",
            "Resources",
            "LIBRARY",
            "Application Support",
        ] {
            assert!(
                name_variants(&names(Some(w), Some(w), w)).is_empty() || w == "Application Support",
                "{w}"
            );
        }
        // Generic words are refused even when long enough.
        assert!(name_variants(&names(Some("Resources"), None, "Resources")).is_empty());
        assert!(name_variants(&names(Some("Support"), None, "Support")).is_empty());
    }

    #[test]
    fn refuses_under_5_characters() {
        assert!(name_variants(&names(Some("Zoom"), Some("Zoom"), "Zoom")).is_empty());
        assert!(!name_variants(&names(Some("Slack"), None, "Slack")).is_empty());
        // A short form made by squashing is refused too: "A B C" -> "ABC".
        assert!(
            name_variants(&names(Some("A B C D"), None, "A B C D"))
                .iter()
                .all(|v| v.chars().count() >= MIN_NAME)
        );
    }

    fn named(e: &Env, name: &str) -> AppBundle {
        let a = app(
            &e.home.join("Applications").join(format!("{name}.app")),
            "com.zed.fooapp",
            name,
        );
        mk(&a.path);
        a
    }

    #[test]
    fn variants_match_exact_names_in_four_places_as_by_name() {
        let e = env();
        let a = named(&e, "Foo Bar");
        let hl = e.home.join("Library");
        let want = [
            hl.join("Application Support/FooBar"),
            hl.join("Caches/foo-bar"),
            hl.join("Logs/Foo_Bar"),
            hl.join("Saved Application State/foobar.savedState"),
        ];
        for p in &want {
            mk(p);
        }
        let got = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        for p in &want {
            let part = got
                .iter()
                .find(|g| &g.path == p)
                .unwrap_or_else(|| panic!("{p:?} missing"));
            assert_eq!(part.tier, Tier::ByName);
            assert!(part.label.contains("matched by name"), "{}", part.label);
            assert!(part.kept());
        }
    }

    #[test]
    fn never_a_substring_and_no_dot_folders_and_only_four_places() {
        let e = env();
        let a = named(&e, "Foo Bar");
        let hl = e.home.join("Library");
        let no = [
            hl.join("Application Support/FooBar Extras"),
            hl.join("Caches/xFooBar"),
            e.home.join(".foobar"),
            e.home.join(".config/foobar"),
            hl.join("Preferences/FooBar"),
            hl.join("Containers/FooBar"),
            e.lib.join("Application Support/FooBar"),
        ];
        for p in &no {
            mk(p);
        }
        let got = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        for p in &no {
            assert!(got.iter().all(|g| &g.path != p), "{p:?} must not belong");
        }
    }

    #[test]
    fn case_insensitive_match_yields_one_part() {
        let e = env();
        let a = named(&e, "Foo Bar");
        let hl = e.home.join("Library");
        // The exact-name rule and a variant (a different case) find one folder.
        mk(&hl.join("Application Support/Foo Bar"));
        let got = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        let n = got
            .iter()
            .filter(|g| g.path.ends_with("Application Support/Foo Bar"))
            .count();
        assert_eq!(n, 1);
        assert!(
            got.iter()
                .find(|g| g.path.ends_with("Application Support/Foo Bar"))
                .is_some_and(|p| p.tier == Tier::Certain),
            "the exact name keeps its stronger tier"
        );
    }

    #[test]
    fn unreadable_plist_and_missing_key_are_none() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        assert_eq!(container_identifier(dir), None, "no file");
        let f = dir.join(".com.apple.containermanagerd.metadata.plist");
        fs::write(&f, b"\x00 not a plist").unwrap();
        assert_eq!(container_identifier(dir), None, "garbage");
        fs::write(&f, r#"<?xml version="1.0"?><plist version="1.0"><dict><key>Other</key><string>x</string></dict></plist>"#).unwrap();
        assert_eq!(container_identifier(dir), None, "no key");
        fs::write(&f, vec![b' '; 2 << 20]).unwrap();
        assert_eq!(container_identifier(dir), None, "over the size cap");
    }

    #[test]
    fn symlinked_metadata_file_refused() {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real.plist");
        fs::write(&real, r#"<?xml version="1.0"?><plist version="1.0"><dict><key>MCMMetadataIdentifier</key><string>com.foo.kratos</string></dict></plist>"#).unwrap();
        let c = d.path().join("c");
        fs::create_dir(&c).unwrap();
        std::os::unix::fs::symlink(&real, c.join(".com.apple.containermanagerd.metadata.plist"))
            .unwrap();
        assert_eq!(container_identifier(&c), None);
    }

    #[test]
    fn a_container_not_named_by_a_uuid_is_not_read() {
        let e = env();
        let a = kratos(&e);
        let c = container(&e.home, "not-a-uuid", "com.foo.kratos");
        assert!(all(&e, &a).iter().all(|p| p.path != c));
    }

    fn chrome(e: &Env) -> AppBundle {
        let a = app(
            &e.home.join("Applications/Google Chrome.app"),
            "com.google.Chrome",
            "Google Chrome",
        );
        mk(&a.path);
        a
    }

    #[test]
    fn a_known_apps_profile_folder_is_kept_and_warned_and_its_cache_is_plain() {
        let e = env();
        let a = chrome(&e);
        let hl = e.home.join("Library");
        mk(&hl.join("Application Support/Google/Chrome/Default"));
        mk(&hl.join("Caches/Google/Chrome"));
        let parts = all(&e, &a);
        let profile = parts
            .iter()
            .find(|p| p.label == "Profile data")
            .expect("profile row");
        assert!(profile.kept());
        assert_eq!(profile.tier, Tier::Likely, "known-apps profile data");
        assert!(
            profile
                .warn
                .as_deref()
                .is_some_and(|w| w.contains("logins")),
            "{:?}",
            profile.warn
        );
        assert!(profile.path.ends_with("Application Support/Google/Chrome"));
        let cache = parts
            .iter()
            .find(|p| p.path.ends_with("Caches/Google/Chrome"))
            .unwrap();
        assert!(!cache.kept() && cache.warn.is_none());
    }

    #[test]
    fn missing_folder_not_added_and_the_vendor_folder_never_is() {
        let e = env();
        let a = chrome(&e);
        mk(&e.home.join("Library/Application Support/Google/Other"));
        let parts = all(&e, &a);
        assert!(parts.iter().all(|p| p.label != "Profile data"));
        assert!(
            parts
                .iter()
                .all(|p| p.path != e.home.join("Library/Application Support/Google"))
        );
    }

    #[test]
    fn id_difference_in_case_gives_one_profile_row() {
        let e = env();
        let a = app(
            &e.home.join("Applications/Google Chrome.app"),
            "com.Google.CHROME",
            "Google Chrome",
        );
        mk(&a.path);
        mk(&e.home.join("Library/Application Support/Google/Chrome"));
        let parts = all(&e, &a);
        assert_eq!(
            parts.iter().filter(|p| p.label == "Profile data").count(),
            1
        );
    }

    #[test]
    fn profile_folder_is_kept_even_when_the_name_rule_found_it_first() {
        let e = env();
        // Name = the folder's name, so `Application Support/<name>` finds it first.
        let a = app(
            &e.home.join("Applications/Spotify.app"),
            "com.spotify.client",
            "Spotify",
        );
        mk(&a.path);
        mk(&e.home.join("Library/Application Support/Spotify"));
        let parts = all(&e, &a);
        let p = parts
            .iter()
            .find(|p| p.path.ends_with("Application Support/Spotify"))
            .unwrap();
        assert_eq!(p.label, "Profile data");
        assert!(p.kept() && p.warn.is_some());
        assert_eq!(
            parts
                .iter()
                .filter(|p| p.path.ends_with("Application Support/Spotify"))
                .count(),
            1
        );
    }

    #[test]
    fn a_helper_named_installer_does_not_claim_other_programs_reports() {
        let e = env();
        let a = kratos(&e);
        // A Sparkle-style helper inside the app.
        let h = a
            .path
            .join("Contents/Frameworks/Sparkle.framework/Installer.app/Contents");
        fs::create_dir_all(&h).unwrap();
        fs::write(h.join("Info.plist"), r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.sparkle-project.Sparkle.Installer</string><key>CFBundleExecutable</key><string>Installer</string></dict></plist>"#).unwrap();
        touch(
            &e.home
                .join("Library/Logs/DiagnosticReports/Installer_2026-12-16-203839_Mac.diag"),
        );
        touch(
            &e.home
                .join("Library/Logs/DiagnosticReports/Kratos_2026-12-16-203839_Mac.diag"),
        );
        let parts = all(&e, &a);
        let got: Vec<&AppPart> = parts
            .iter()
            .filter(|p| p.label == "Diagnostic reports")
            .collect();
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].path.to_string_lossy().contains("Kratos_"));
    }

    #[test]
    fn a_shared_framework_helper_id_does_not_claim_a_uuid_container() {
        let e = env();
        let a = kratos(&e);
        bundle(
            &a.path.join("Contents/Frameworks"),
            "Sparkle.app",
            "org.sparkle-project.Sparkle",
        );
        let c = container(
            &e.home,
            "FA4B16EA-1111-2222-3333-444455556666",
            "org.sparkle-project.Sparkle",
        );
        assert!(all(&e, &a).iter().all(|p| p.path != c));
    }

    #[test]
    fn finds_standard_library_folders() {
        let e = env();
        let hl = e.home.join("Library");
        let a = app(&e.home.join("Applications/Foo.app"), "com.foo.app", "Foo");
        mk(&a.path);
        for d in [
            "Caches/com.foo.app",
            "Containers/com.foo.app",
            "HTTPStorages/com.foo.app",
            "Application Support/Foo",
        ] {
            mk(&hl.join(d));
        }
        for f in [
            "Preferences/com.foo.app.plist",
            "Saved Application State/com.foo.app.savedState",
        ] {
            mk(hl.join(f).parent().unwrap());
            fs::write(hl.join(f), b"x").unwrap();
        }
        let n = labels(&parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib));
        for want in [
            "Foo.app",
            "com.foo.app",
            "Foo",
            "com.foo.app.plist",
            "com.foo.app.savedState",
        ] {
            assert!(n.iter().any(|x| x == want), "{want} missing in {n:?}");
        }
    }

    #[test]
    fn an_empty_name_never_expands_to_a_whole_library_folder() {
        let e = env();
        mk(&e.home.join("Library/Caches/something"));
        let mut a = app(&e.home.join("Applications/Foo.app"), "com.foo.app", "");
        mk(&a.path);
        let parts = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        assert_eq!(parts.len(), 1, "{parts:?}");
        a.name = "a/b".into();
        assert_eq!(
            parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib).len(),
            1
        );
    }

    #[test]
    fn strip_team_id_table() {
        assert_eq!(
            strip_team_id("UBF8T346G9.com.microsoft.teams"),
            "com.microsoft.teams"
        );
        assert_eq!(strip_team_id("com.foo.app"), "com.foo.app");
        assert_eq!(strip_team_id("group.com.foo"), "group.com.foo");
    }

    fn gparts(e: &Env, id: &str, groups: Option<&[&str]>) -> Vec<AppPart> {
        let list: Option<Vec<String>> = groups.map(|g| g.iter().map(|s| s.to_string()).collect());
        let mut out = Vec::new();
        group_container_parts(id, &e.home.join("Library"), list.as_deref(), &mut out);
        out
    }

    #[test]
    fn name_in_entitlement_list_attached() {
        let e = env();
        let gc = e.home.join("Library/Group Containers");
        mk(&gc.join("group.org.vendor.shared"));
        mk(&gc.join("ABCDEFGHIJ.com.foo.kratos"));
        let got = gparts(
            &e,
            "com.foo.kratos",
            Some(&["group.org.vendor.shared", "ABCDEFGHIJ.com.foo.kratos"]),
        );
        let shared = got
            .iter()
            .find(|p| p.path.ends_with("group.org.vendor.shared"))
            .expect("listed group");
        assert!(
            shared.kept() && shared.warn.is_some(),
            "another app may share a group that is not the app's own name"
        );
        let own = got
            .iter()
            .find(|p| p.path.ends_with("ABCDEFGHIJ.com.foo.kratos"))
            .expect("own");
        assert!(
            !own.kept() && own.warn.is_none(),
            "named after the app's own id: plain"
        );
    }

    #[test]
    fn name_not_in_list_not_attached() {
        let e = env();
        let gc = e.home.join("Library/Group Containers");
        mk(&gc.join("group.org.vendor.other"));
        mk(&gc.join("group.org.vendor.shared"));
        let got = gparts(&e, "com.foo.kratos", Some(&["group.org.vendor.shared"]));
        assert_eq!(got.len(), 1);
        assert!(got[0].path.ends_with("group.org.vendor.shared"));
    }

    #[test]
    fn entitlement_replaces_strip_team_id_when_readable() {
        let e = env();
        let gc = e.home.join("Library/Group Containers");
        mk(&gc.join("ABCDEFGHIJ.com.foo.kratos"));
        mk(&gc.join("ZZZZZZZZZZ.com.foo.kratos"));
        let got = gparts(&e, "com.foo.kratos", Some(&["ABCDEFGHIJ.com.foo.kratos"]));
        assert_eq!(
            got.len(),
            1,
            "the other team's folder is not in the list: {got:?}"
        );
        // The name rule still runs where the signature could not be read.
        let old = gparts(&e, "com.foo.kratos", None);
        assert_eq!(old.len(), 2);
    }

    #[test]
    fn a_group_of_apple_is_never_attached() {
        let e = env();
        let gc = e.home.join("Library/Group Containers");
        mk(&gc.join("group.com.apple.notes"));
        mk(&gc.join("group.com.apple.notes.import"));
        let got = gparts(
            &e,
            "com.foo.kratos",
            Some(&["group.com.apple.notes", "group.com.apple.notes.import"]),
        );
        assert!(got.is_empty(), "{got:?}");
    }

    #[test]
    fn group_container_team_id_stripped() {
        let e = env();
        let gc = e.home.join("Library/Group Containers");
        mk(&gc.join("UBF8T346G9.com.foo.app"));
        mk(&gc.join("ABCDEFGHIJ.group.com.foo.app"));
        mk(&gc.join("UBF8T346G9.com.other"));
        let a = app(&e.home.join("Applications/Foo.app"), "com.foo.app", "Foo");
        let parts = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        let got = labels(&parts);
        assert!(got.contains(&"UBF8T346G9.com.foo.app".to_string()));
        assert!(got.contains(&"ABCDEFGHIJ.group.com.foo.app".to_string()));
        assert!(!got.contains(&"UBF8T346G9.com.other".to_string()));
    }

    #[test]
    fn launcher_script_destfolder_joins_group() {
        let e = env();
        let payload = e
            .home
            .join("Library/Application Support/Autodesk/webdeploy/production/b43a");
        mk(&payload);
        let a = app(
            &e.home.join("Applications/Autodesk Fusion.app"),
            "com.autodesk.fusion",
            "Autodesk Fusion",
        );
        mk(a.executable.parent().unwrap());
        fs::write(
            &a.executable,
            format!(
                "#!/bin/sh\nrealApp=\"Autodesk Fusion\"\ndestfolder=\"{}\"\n",
                payload.display()
            ),
        )
        .unwrap();
        let parts = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        assert!(
            parts
                .iter()
                .any(|p| p.path == payload && p.label == "payload")
        );
        // A destfolder outside ~/Library is ignored.
        fs::write(&a.executable, "destfolder=\"/etc\"\n").unwrap();
        assert!(launcher_target(&a, &e.home.join("Library")).is_none());
    }

    #[test]
    fn vendor_folder_needs_two_segments_and_name_match() {
        let e = env();
        mk(&e.home.join("Library/Application Support/Autodesk"));
        let a = app(
            &e.home.join("Applications/Fusion.app"),
            "com.autodesk.fusion",
            "Fusion",
        );
        let other = app(
            &e.home.join("Applications/Maya.app"),
            "com.autodesk.maya",
            "Maya",
        );
        let alone = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        let v = alone.iter().find(|p| p.label == "Vendor folder").unwrap();
        assert!(!v.shared_vendor);
        let both = parts_of(&a, &[a.clone(), other], &e.home, &e.lib);
        assert!(
            both.iter()
                .find(|p| p.label == "Vendor folder")
                .unwrap()
                .shared_vendor
        );
    }

    #[test]
    fn big_vendors_never_attach_vendor_folder() {
        let e = env();
        mk(&e.home.join("Library/Application Support/Google"));
        mk(&e.home.join("Library/Application Support/Microsoft"));
        for (id, n) in [
            ("com.google.Chrome", "Chrome"),
            ("com.microsoft.Word", "Word"),
        ] {
            let a = app(&e.home.join(format!("Applications/{n}.app")), id, n);
            assert!(
                !parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib)
                    .iter()
                    .any(|p| p.label == "Vendor folder")
            );
        }
    }

    #[test]
    fn wrapper_bundles_in_same_dir_join_and_the_main_app_is_not_one() {
        let e = env();
        let dir = e.home.join("Applications");
        let base = "com.autodesk.dls.streamer.scriptapp";
        let a = app(
            &dir.join("Autodesk Fusion.app"),
            &format!("{base}.Autodesk-Fusion"),
            "Autodesk Fusion",
        );
        let w = app(
            &dir.join("Remove Autodesk Fusion.app"),
            &format!("{base}.Remove-Autodesk-Fusion"),
            "Remove Autodesk Fusion",
        );
        let unrelated = app(&dir.join("Other.app"), "com.autodesk.other", "Other");
        for x in [&a, &w, &unrelated] {
            mk(&x.path);
        }
        let sib = [a.clone(), w.clone(), unrelated];
        let n = labels(&parts_of(&a, &sib, &e.home, &e.lib));
        assert!(n.contains(&"Remove Autodesk Fusion.app".to_string()));
        assert!(!n.contains(&"Other.app".to_string()));
        assert_eq!(
            wrappers(&a, &sib).len(),
            1,
            "the remover is a wrapper of the app"
        );
        assert!(wrappers(&w, &sib).is_empty(), "never the other way round");
    }

    #[test]
    fn chrome_canary_is_not_a_wrapper_of_chrome() {
        let dir = PathBuf::from("/Applications");
        let a = app(
            &dir.join("Google Chrome.app"),
            "com.google.Chrome",
            "Google Chrome",
        );
        let c = app(
            &dir.join("Google Chrome Canary.app"),
            "com.google.Chrome.canary",
            "Google Chrome Canary",
        );
        assert!(wrappers(&a, &[a.clone(), c]).is_empty());
    }

    #[test]
    fn library_items_outside_home_are_flagged() {
        let e = env();
        mk(&e.lib.join("LaunchDaemons"));
        fs::write(e.lib.join("LaunchDaemons/com.foo.app.helper.plist"), b"x").unwrap();
        let a = app(&e.home.join("Applications/Foo.app"), "com.foo.app", "Foo");
        let parts = parts_of(&a, std::slice::from_ref(&a), &e.home, &e.lib);
        let p = parts.iter().find(|p| p.label == "LaunchDaemons").unwrap();
        assert!(p.outside_home);
    }

    #[test]
    fn never_follows_symlinks_out_of_launcher_target() {
        let e = env();
        let a = app(&e.home.join("Applications/Foo.app"), "com.foo.app", "Foo");
        mk(a.executable.parent().unwrap());
        fs::write(&a.executable, "destfolder=\"/Users/x/Library/../../etc\"\n").unwrap();
        assert!(launcher_target(&a, &e.home.join("Library")).is_none());
    }
}
