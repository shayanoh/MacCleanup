//! Leftovers: folders that belong to an app that is no longer installed.
//! A group is listed only with positive evidence (see the design doc, "Leftover
//! evidence"); when unsure, nothing is listed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::appfiles::{AppPart, BIG_VENDORS, Tier, strip_team_id};
use super::apppolicy::is_apple_id;
use super::apps::{InstalledIndex, vendor_of};
use crate::bg::Work;

#[derive(Clone, Debug)]
pub struct LeftoverGroup {
    pub id: String,
    pub parts: Vec<AppPart>,
    /// Why it is listed (shown in the details pane).
    pub reason: String,
    /// Said under the reason when something else may use the data: shared
    /// SDK ids. Such a group is listed but never bulk-marked.
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub enum LeftoversState {
    Ready(Vec<LeftoverGroup>),
    /// Nothing is listed, and this says why.
    Unavailable(String),
}

/// Does the text look like a reverse-DNS bundle id (`com.foo.app`)?
fn id_shaped(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() >= 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        && parts[0].len() <= 6
        && parts[0].chars().all(|c| c.is_ascii_lowercase())
}

/// The bundle id a per-app file or folder name stands for, if any.
pub(super) fn id_of(name: &str) -> Option<String> {
    let mut n = strip_team_id(name);
    for suffix in [".plist", ".savedState", ".binarycookies"] {
        if let Some(s) = n.strip_suffix(suffix) {
            n = s;
        }
    }
    let n = n
        .strip_prefix("group.")
        .or_else(|| n.strip_prefix("groups."))
        .unwrap_or(n);
    // Temporary files (`...binarycookies_tmp_597_0.dat`) are not app ids.
    (id_shaped(n) && !n.contains("_tmp_")).then(|| n.to_string())
}

/// The program a launchd plist starts, from `Program` or `ProgramArguments[0]`.
pub(super) fn plist_program(path: &Path) -> Option<PathBuf> {
    let v = plist::Value::from_file(path).ok()?;
    let d = v.as_dictionary()?;
    let prog = d
        .get("Program")
        .and_then(|p| p.as_string())
        .or_else(|| d.get("ProgramArguments")?.as_array()?.first()?.as_string())?;
    Some(PathBuf::from(prog))
}

/// A container with nothing in it but its own metadata file.
fn is_container_stub(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else {
        return false;
    };
    let names: Vec<_> = rd.flatten().map(|e| e.file_name()).collect();
    names.len() == 1 && names[0] == ".com.apple.containermanagerd.metadata.plist"
}

/// Is a launch item's program really gone? Only "not found" means gone: a
/// program in a folder we may not read is still there, one on a volume that is
/// not mounted is only away, and one inside an app bundle that is on disk or in
/// the index belongs to an app that exists.
pub(super) fn program_gone(prog: &Path, index: &InstalledIndex) -> bool {
    if let Ok(rest) = prog.strip_prefix("/Volumes")
        && let Some(volume) = rest.components().next()
        && fs::symlink_metadata(Path::new("/Volumes").join(volume)).is_err()
    {
        return false;
    }
    for anc in prog.ancestors() {
        let is_app = anc.extension().is_some_and(|x| x == "app");
        if is_app && (fs::symlink_metadata(anc).is_ok() || index.apps.iter().any(|a| a.path == anc))
        {
            return false;
        }
    }
    matches!(
        fs::metadata(prog),
        Err(ref e) if e.kind() == std::io::ErrorKind::NotFound
    )
}

fn add_part(
    groups: &mut BTreeMap<String, LeftoverGroup>,
    id: String,
    path: PathBuf,
    label: &str,
    outside: bool,
) {
    let why = format!("no app with id {id} is installed");
    add_part_why(groups, id, path, label, outside, why);
}

fn add_part_why(
    groups: &mut BTreeMap<String, LeftoverGroup>,
    id: String,
    path: PathBuf,
    label: &str,
    outside: bool,
    why: String,
) {
    let g = groups
        .entry(id.to_ascii_lowercase())
        .or_insert_with(|| LeftoverGroup {
            note: None,
            reason: why,
            id,
            parts: Vec::new(),
        });
    if !g.parts.iter().any(|p| p.path == path) {
        g.parts.push(AppPart {
            path,
            label: label.to_string(),
            shared_vendor: false,
            outside_home: outside,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        });
    }
}

/// Folders looked through, plus the launch items: the steps of the progress bar.
const LOOK_STEPS: usize = 12;

/// A group that anything touched this recently is still in use by something
/// (an app we did not see, a service): never listed.
pub const MIN_IDLE_DAYS: i64 = 30;

/// Newest modification time (Unix seconds) among the top-level parts.
pub(super) fn touched_since(parts: &[AppPart], since: i64) -> bool {
    use std::os::unix::fs::MetadataExt;
    let recent = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.mtime() >= since);
    // macOS and Finder rewrite these on their own; they say nothing about use.
    let system = |n: &std::ffi::OsStr| {
        n == ".DS_Store" || n == ".com.apple.containermanagerd.metadata.plist"
    };
    let mut stack: Vec<PathBuf> = parts.iter().map(|p| p.path.clone()).collect();
    if stack.iter().any(|p| recent(p)) {
        return true;
    }
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if system(&e.file_name()) {
                continue;
            }
            let p = e.path();
            if recent(&p) {
                return true;
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(p);
            }
        }
    }
    false
}

/// Fold `a.b.c.helper` groups into `a.b.c` when both are leftovers.
fn merge_children(groups: BTreeMap<String, LeftoverGroup>) -> Vec<LeftoverGroup> {
    let keys: Vec<String> = groups.keys().cloned().collect();
    let parent_of = |k: &str| {
        keys.iter()
            .filter(|p| p.as_str() != k && k.starts_with(&format!("{p}.")))
            .min_by_key(|p| p.len())
            .cloned()
    };
    let mut out: BTreeMap<String, LeftoverGroup> = BTreeMap::new();
    let mut children: Vec<(String, LeftoverGroup)> = Vec::new();
    for (k, g) in groups {
        match parent_of(&k) {
            Some(p) => children.push((p, g)),
            None => {
                out.insert(k, g);
            }
        }
    }
    for (p, g) in children {
        if let Some(parent) = out.get_mut(&p) {
            for part in g.parts {
                if !parent.parts.iter().any(|x| x.path == part.path) {
                    parent.parts.push(part);
                }
            }
        }
    }
    out.into_values().collect()
}

pub fn find_leftovers(
    index: &InstalledIndex,
    home: &Path,
    lib: &Path,
    running: &[PathBuf],
    now: i64,
) -> LeftoversState {
    find_leftovers_with(index, home, lib, running, now, &Work::new())
}

/// `YYYY-MM-DD` of a Unix time (civil-from-days).
fn ymd(secs: i64) -> String {
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Parts of installer receipts whose app is gone, added to `groups`: the
/// launch items at an id boundary and the first-level entries of shared
/// places, never what another receipt lists.
fn add_receipt_groups(
    groups: &mut BTreeMap<String, LeftoverGroup>,
    index: &InstalledIndex,
    home: &Path,
    lib: &Path,
    set: &super::receipts::ReceiptSet,
) {
    use super::receipts::{Places, collect_parts, orphaned};
    let home_apps = [home.join("Applications")];
    let places = Places {
        lib,
        applications: Path::new("/Applications"),
        receipts_dir: Path::new("/private/var/db/receipts"),
    };
    for r in orphaned(set, index, &home_apps) {
        let bundles = r.app_bundles();
        let Some(bundle) = bundles.first() else {
            continue;
        };
        let ids = std::collections::BTreeSet::from([r.id.clone()]);
        let found = collect_parts(&[r], &ids, set, bundle, places);
        let why = format!(
            "receipt {} installed {} on {}; the app is gone",
            r.id,
            bundle
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            ymd(r.installed)
        );
        for p in found.strict {
            add_part_why(
                groups,
                r.id.clone(),
                p,
                "Installer items",
                true,
                why.clone(),
            );
        }
        let usr_local = lib
            .parent()
            .map_or_else(|| PathBuf::from("/usr/local"), |p| p.join("usr/local"));
        let others: Vec<&super::receipts::Receipt> =
            set.receipts.iter().filter(|o| o.id != r.id).collect();
        for p in super::receipts::usr_local_parts(r, &others, &usr_local) {
            add_part_why(
                groups,
                r.id.clone(),
                p,
                super::appsdata::USR_LOCAL_LABEL,
                true,
                why.clone(),
            );
            if let Some(part) = groups
                .get_mut(&r.id.to_ascii_lowercase())
                .and_then(|g| g.parts.last_mut())
            {
                part.tier = Tier::Likely;
                part.warn = Some(super::appsdata::USR_LOCAL_WARN.into());
            }
        }
        for p in found.other {
            add_part_why(
                groups,
                r.id.clone(),
                p,
                "Other files this installer put down",
                true,
                why.clone(),
            );
            if let Some(part) = groups
                .get_mut(&r.id.to_ascii_lowercase())
                .and_then(|g| g.parts.last_mut())
            {
                part.tier = Tier::Likely;
                part.warn =
                    Some("Put down by this installer; other software may use it too".into());
            }
        }
    }
}

/// [`find_leftovers`], saying which folder it is looking in.
pub fn find_leftovers_with(
    index: &InstalledIndex,
    home: &Path,
    lib: &Path,
    running: &[PathBuf],
    now: i64,
    work: &Work,
) -> LeftoversState {
    // Without receipts nothing is judged by them.
    find_leftovers_with_receipts(
        index,
        home,
        lib,
        running,
        now,
        work,
        &super::receipts::ReceiptSet::default(),
    )
}

/// [`find_leftovers_with`] that also looks at installer receipts whose app is
/// gone.
pub fn find_leftovers_with_receipts(
    index: &InstalledIndex,
    home: &Path,
    lib: &Path,
    running: &[PathBuf],
    now: i64,
    work: &Work,
    receipts: &super::receipts::ReceiptSet,
) -> LeftoversState {
    if !index.spotlight_ok {
        return LeftoversState::Unavailable(
            "Spotlight did not list the installed apps (it may be switched off), so leftovers \
             cannot be told apart from data of apps that are still installed"
                .to_string(),
        );
    }
    let mut groups: BTreeMap<String, LeftoverGroup> = BTreeMap::new();
    let allowed = |id: &str| {
        !is_apple_id(id)
            && !index.has_id(id)
            && !index.has_resources_under(id)
            && !(index.vendor_has_app(id) && !BIG_VENDORS.contains(&vendor_of(id).as_str()))
    };
    let hl = home.join("Library");
    for (i, dir) in [
        "Caches",
        "Containers",
        "Group Containers",
        "HTTPStorages",
        "WebKit",
        "Application Scripts",
        "Preferences",
        "Preferences/ByHost",
        "Saved Application State",
        "Cookies",
        "Application Support",
    ]
    .into_iter()
    .enumerate()
    {
        work.stage(
            i,
            LOOK_STEPS,
            &format!("looking for leftovers in ~/Library/{dir}"),
        );
        let Ok(rd) = fs::read_dir(hl.join(dir)) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let base = if dir.ends_with("ByHost") {
                // `com.foo.app.<uuid>.plist`: keep the id part only when the
                // whole name is not id-shaped on its own.
                name.rsplitn(3, '.')
                    .last()
                    .map(str::to_string)
                    .unwrap_or(name.clone())
            } else {
                name.clone()
            };
            // A UUID-named container says whose it is inside.
            if dir == "Containers" && super::appfiles::is_uuid(&name) {
                if let Some(id) = super::appfiles::container_identifier(&e.path())
                    .and_then(|c| id_of(&c))
                    .filter(|id| allowed(id))
                {
                    add_part_why(
                        &mut groups,
                        id.clone(),
                        e.path(),
                        dir,
                        false,
                        format!(
                            "its container metadata names {id}, and no app with that id is installed"
                        ),
                    );
                }
                continue;
            }
            let Some(id) = id_of(&base) else { continue };
            if allowed(&id) {
                if dir == "Containers" && is_container_stub(&e.path()) {
                    let why = format!(
                        "an empty container (only its metadata is left) of {id}, and no app with that id is installed"
                    );
                    add_part_why(&mut groups, id, e.path(), "Containers (empty)", false, why);
                } else {
                    add_part(&mut groups, id, e.path(), dir, false);
                }
            }
        }
    }
    work.stage(
        LOOK_STEPS - 1,
        LOOK_STEPS,
        "looking for leftovers among launch daemons and helper tools",
    );
    // Launch items whose program is gone, and helper tools named like them.
    for (dir, base) in [
        ("LaunchAgents", hl.join("LaunchAgents")),
        ("LaunchAgents", lib.join("LaunchAgents")),
        ("LaunchDaemons", lib.join("LaunchDaemons")),
    ] {
        let Ok(rd) = fs::read_dir(&base) else {
            continue;
        };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = id_of(&name) else { continue };
            let Some(prog) = plist_program(&e.path()) else {
                continue;
            };
            // Only "not found" means gone: a program in a folder we may not
            // read is still there.
            let gone = program_gone(&prog, index);
            if allowed(&id) && gone && !super::sdkids::brew_service(&id) {
                let outside = !e.path().starts_with(home);
                add_part(&mut groups, id, e.path(), dir, outside);
            }
        }
    }
    if let Ok(rd) = fs::read_dir(lib.join("PrivilegedHelperTools")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(id) = id_of(&name)
                && groups.contains_key(&id.to_ascii_lowercase())
            {
                add_part(&mut groups, id, e.path(), "PrivilegedHelperTools", true);
            }
        }
    }
    add_receipt_groups(&mut groups, index, home, lib, receipts);
    let idle_before = now - MIN_IDLE_DAYS * 86_400;
    for g in groups.values_mut() {
        g.parts.retain(|p| !index.claims(&p.path));
    }
    groups.retain(|_, g| !g.parts.is_empty() && !touched_since(&g.parts, idle_before));
    // Nothing a running process executes from, and nothing that might belong
    // to an app whose Info.plist could not be read.
    groups.retain(|_, g| {
        let squashed = super::apps::squash(&g.id);
        !running
            .iter()
            .any(|r| g.parts.iter().any(|p| r.starts_with(&p.path)))
            && !index
                .unreadable
                .iter()
                .any(|u| squashed.contains(u.as_str()))
    });
    groups.retain(|_, g| !super::sdkids::brew_service(&g.id));
    let mut found = merge_children(groups);
    for g in &mut found {
        if super::sdkids::shared_sdk(&g.id) {
            g.note = Some(super::sdkids::SHARED_SDK_NOTE.to_string());
        } else if super::sdkids::vendor_protected(&g.id) {
            g.note = Some(super::sdkids::PROTECTED_VENDOR_NOTE.to_string());
        }
    }
    LeftoversState::Ready(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::apps::AppBundle;

    /// "Now" for tests: far after the files the tests just created.
    const LATER: i64 = 4_000_000_000;

    struct Env {
        _d: tempfile::TempDir,
        home: PathBuf,
        lib: PathBuf,
    }

    fn env() -> Env {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib) = (root.join("home"), root.join("lib"));
        fs::create_dir_all(home.join("Library")).unwrap();
        fs::create_dir_all(&lib).unwrap();
        Env { _d: d, home, lib }
    }

    fn mk(p: &Path) {
        fs::create_dir_all(p).unwrap();
    }

    fn touch(p: &Path) {
        mk(p.parent().unwrap());
        fs::write(p, b"x").unwrap();
    }

    fn index(ids: &[&str], nested: &[&str], ok: bool) -> InstalledIndex {
        InstalledIndex {
            apps: ids
                .iter()
                .map(|id| AppBundle {
                    path: format!("/Applications/{id}.app").into(),
                    id: id.to_string(),
                    name: id.to_string(),
                    version: String::new(),
                    executable: PathBuf::new(),
                    owner: "u".into(),
                    last_used: 0,
                })
                .collect(),
            nested_ids: nested.iter().map(|s| s.to_string()).collect(),
            spotlight_ok: ok,
            unreadable: Vec::new(),
            ..Default::default()
        }
    }

    fn ready(s: LeftoversState) -> Vec<LeftoverGroup> {
        match s {
            LeftoversState::Ready(g) => g,
            LeftoversState::Unavailable(w) => panic!("unavailable: {w}"),
        }
    }

    fn run(e: &Env, idx: &InstalledIndex) -> Vec<LeftoverGroup> {
        ready(find_leftovers(idx, &e.home, &e.lib, &[], LATER))
    }

    fn uuid_container(e: &Env, uuid: &str, id: &str) -> PathBuf {
        let d = e.home.join("Library/Containers").join(uuid);
        fs::create_dir_all(&d).unwrap();
        let text = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>MCMMetadataIdentifier</key><string>{id}</string></dict></plist>"#
        );
        fs::write(d.join(".com.apple.containermanagerd.metadata.plist"), text).unwrap();
        d
    }

    fn ids(g: Vec<LeftoverGroup>) -> Vec<String> {
        g.into_iter().map(|g| g.id).collect()
    }

    #[test]
    fn a_group_folder_an_installed_app_declares_is_not_a_leftover() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("Group Containers/ABCDE12345.com.gone.shared"));
        mk(&hl.join("Application Scripts/group.com.gone.shared"));
        mk(&hl.join("Caches/com.gone.shared"));
        let mut idx = index(&[], &[], true);
        idx.groups = ["abcde12345.com.gone.shared", "group.com.gone.shared"]
            .map(String::from)
            .into();
        let g = run(&e, &idx);
        // Only the folder no signature names stays listed.
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].parts.len(), 1);
        assert_eq!(g[0].parts[0].path, hl.join("Caches/com.gone.shared"));
    }

    #[test]
    fn an_id_above_a_resource_bundle_is_installed() {
        let e = env();
        mk(&e.home.join("Library/Caches/com.vendor.office"));
        mk(&e.home.join("Library/Caches/com.vendor.offi"));
        let mut idx = index(&[], &[], true);
        idx.resource_ids = ["com.vendor.Office.PaywallResources".to_string()].into();
        assert_eq!(ids(run(&e, &idx)), ["com.vendor.offi"]);
    }

    #[test]
    fn a_recent_file_inside_keeps_a_group_out_but_system_metadata_does_not() {
        let e = env();
        let hl = e.home.join("Library/Caches");
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let age = |p: &Path| {
            fs::File::open(p).unwrap().set_modified(old).unwrap();
        };
        let used = hl.join("com.gone.used");
        touch(&used.join("a/b/fresh"));
        age(&used.join("a/b"));
        age(&used.join("a"));
        age(&used);
        let dead = hl.join("com.gone.dead");
        touch(&dead.join(".DS_Store"));
        touch(&dead.join(".com.apple.containermanagerd.metadata.plist"));
        age(&dead);
        let g = ready(find_leftovers(
            &index(&[], &[], true),
            &e.home,
            &e.lib,
            &[],
            now,
        ));
        assert_eq!(ids(g), ["com.gone.dead"]);
    }

    #[test]
    fn leftover_from_uuid_container_passes_same_checks_as_named() {
        let e = env();
        let u = "FA4B16EA-1111-2222-3333-444455556666";
        let c = uuid_container(&e, u, "com.gone.thing");
        // Not installed -> listed, with the reason that names the metadata.
        let g = run(&e, &index(&[], &[], true));
        let found = g.iter().find(|g| g.id == "com.gone.thing").expect("listed");
        assert_eq!(found.parts[0].path, c);
        assert!(
            found.reason.contains("container") && found.reason.contains("com.gone.thing"),
            "{}",
            found.reason
        );
        // Installed -> not listed. Apple's -> not listed. Not id-shaped -> not listed.
        assert!(
            run(&e, &index(&["com.gone.thing"], &[], true))
                .iter()
                .all(|g| g.id != "com.gone.thing")
        );
        uuid_container(&e, "AAAAAAAA-1111-2222-3333-444455556666", "com.apple.foo");
        uuid_container(&e, "BBBBBBBB-1111-2222-3333-444455556666", "nodots");
        let ids: Vec<String> = run(&e, &index(&[], &[], true))
            .into_iter()
            .map(|g| g.id)
            .collect();
        assert_eq!(ids, ["com.gone.thing"]);
    }

    #[test]
    fn a_running_program_or_a_recent_touch_keeps_a_uuid_container_out() {
        let e = env();
        let c = uuid_container(&e, "FA4B16EA-1111-2222-3333-444455556666", "com.gone.thing");
        // Recent: "now" just after the files exist.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let recent = ready(find_leftovers(
            &index(&[], &[], true),
            &e.home,
            &e.lib,
            &[],
            now,
        ));
        assert!(recent.iter().all(|g| g.id != "com.gone.thing"), "{c:?}");
    }

    #[test]
    fn crashlytics_data_group_is_noted_and_a_lookalike_is_not() {
        let e = env();
        mk(&e.home.join("Library/Caches/com.crashlytics.data"));
        mk(&e.home.join("Library/Caches/com.crashlytics2.data"));
        let g = run(&e, &index(&[], &[], true));
        let sdk = g.iter().find(|g| g.id == "com.crashlytics.data").unwrap();
        assert_eq!(
            sdk.note.as_deref(),
            Some(crate::catalog::sdkids::SHARED_SDK_NOTE)
        );
        let other = g.iter().find(|g| g.id == "com.crashlytics2.data").unwrap();
        assert!(other.note.is_none());
    }

    fn receipt(id: &str, root: &Path, files: &[&str]) -> crate::catalog::receipts::Receipt {
        crate::catalog::receipts::Receipt {
            id: id.into(),
            install_location: root.to_path_buf(),
            installed: 1_700_000_000,
            version: "1".into(),
            volume: PathBuf::from("/"),
            files: files.iter().map(PathBuf::from).collect(),
            dropped: 0,
        }
    }

    fn with_receipts(
        e: &Env,
        r: Vec<crate::catalog::receipts::Receipt>,
        ok: bool,
    ) -> Vec<LeftoverGroup> {
        let set = crate::catalog::receipts::ReceiptSet { receipts: r, ok };
        ready(find_leftovers_with_receipts(
            &index(&[], &[], true),
            &e.home,
            &e.lib,
            &[],
            LATER,
            &Work::new(),
            &set,
        ))
    }

    #[test]
    fn receipt_only_group_is_listed_with_its_reason_and_surviving_paths() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        touch(&e.lib.join("Application Support/KratosCo/x"));
        touch(&e.lib.join("LaunchDaemons/com.foo.kratos-helper.plist"));
        let r = receipt(
            "com.foo.kratos",
            &root,
            &[
                "Applications/Kratos.app",
                "lib/Application Support/KratosCo/x",
                "lib/LaunchDaemons/com.foo.kratos-helper.plist",
            ],
        );
        let g = with_receipts(&e, vec![r], true);
        let found = g.iter().find(|g| g.id == "com.foo.kratos").expect("listed");
        assert!(
            found.reason.contains("receipt")
                && found.reason.contains("Kratos.app")
                && found.reason.contains("2023-11-14"),
            "{}",
            found.reason
        );
        assert!(found.parts.iter().all(|p| p.outside_home));
        assert!(
            found
                .parts
                .iter()
                .any(|p| p.path.ends_with("KratosCo") && p.kept())
        );
        assert!(
            found
                .parts
                .iter()
                .any(|p| p.path.ends_with("com.foo.kratos-helper.plist") && !p.kept())
        );
    }

    #[test]
    fn a_gone_apps_usr_local_folder_is_listed_kept() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        touch(&root.join("usr/local/mysql-8.0/bin/mysqld"));
        let r = receipt(
            "com.mysql.server",
            &root,
            &["Applications/MySQL.app", "usr/local/mysql-8.0/bin/mysqld"],
        );
        let g = with_receipts(&e, vec![r], true);
        let found = g
            .iter()
            .find(|g| g.id == "com.mysql.server")
            .expect("listed");
        assert!(
            found
                .parts
                .iter()
                .any(|p| p.path.ends_with("usr/local/mysql-8.0") && p.kept() && p.warn.is_some())
        );
    }

    #[test]
    fn leftovers_page_does_not_use_name_variants() {
        let e = env();
        let hl = e.home.join("Library");
        // Named like an app's own name, but with no id to show it is a leftover.
        touch(&hl.join("Application Support/FooBar/x"));
        touch(&hl.join("Caches/foo-bar/x"));
        let g = with_receipts(&e, vec![], true);
        assert!(g.is_empty(), "{g:?}");
    }

    #[test]
    fn failed_pkgutil_lists_nothing() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        touch(&e.lib.join("Application Support/KratosCo/x"));
        let r = receipt(
            "com.foo.kratos",
            &root,
            &[
                "Applications/Kratos.app",
                "lib/Application Support/KratosCo/x",
            ],
        );
        assert!(with_receipts(&e, vec![r], false).is_empty());
    }

    #[test]
    fn path_listed_by_a_live_receipt_never_a_leftover() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        touch(&e.lib.join("Application Support/Shared/x"));
        let gone = receipt(
            "com.foo.kratos",
            &root,
            &[
                "Applications/Kratos.app",
                "lib/Application Support/Shared/x",
            ],
        );
        let live = receipt(
            "com.vendor.live",
            &root,
            &["lib/Application Support/Shared/x"],
        );
        assert!(with_receipts(&e, vec![gone, live], true).is_empty());
    }

    #[test]
    fn a_receipt_group_with_nothing_left_on_disk_is_not_listed() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        let r = receipt(
            "com.foo.kratos",
            &root,
            &[
                "Applications/Kratos.app",
                "lib/Application Support/KratosCo/x",
            ],
        );
        assert!(with_receipts(&e, vec![r], true).is_empty());
    }

    #[test]
    fn surviving_receipt_paths_pass_the_idle_check() {
        let e = env();
        let root = e.lib.parent().unwrap().to_path_buf();
        touch(&e.lib.join("Application Support/KratosCo/x"));
        let r = receipt(
            "com.foo.kratos",
            &root,
            &[
                "Applications/Kratos.app",
                "lib/Application Support/KratosCo/x",
            ],
        );
        let set = crate::catalog::receipts::ReceiptSet {
            receipts: vec![r],
            ok: true,
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let g = ready(find_leftovers_with_receipts(
            &index(&[], &[], true),
            &e.home,
            &e.lib,
            &[],
            now,
            &Work::new(),
            &set,
        ));
        assert!(g.is_empty(), "touched just now: still in use");
    }

    #[test]
    fn unavailable_when_spotlight_not_ok() {
        let e = env();
        match find_leftovers(&index(&[], &[], false), &e.home, &e.lib, &[], LATER) {
            LeftoversState::Unavailable(w) => assert!(w.contains("Spotlight")),
            _ => panic!("expected unavailable"),
        }
    }

    #[test]
    fn lists_folder_named_by_uninstalled_id_and_groups_it() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("Caches/com.gone.app"));
        touch(&hl.join("Preferences/com.gone.app.plist"));
        mk(&hl.join("Saved Application State/com.gone.app.savedState"));
        let g = run(&e, &index(&["com.other.app"], &[], true));
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "com.gone.app");
        assert_eq!(g[0].parts.len(), 3);
        assert!(g[0].reason.contains("com.gone.app"));
    }

    #[test]
    fn ignores_ids_of_installed_or_nested_helpers() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("Caches/com.foo.app"));
        mk(&hl.join("Caches/com.foo.helper"));
        assert!(run(&e, &index(&["com.foo.app"], &["com.foo.helper"], true)).is_empty());
    }

    #[test]
    fn name_only_folders_are_never_leftovers() {
        let e = env();
        mk(&e.home.join("Library/Application Support/Some App"));
        mk(&e.home.join("Library/Application Support/Autodesk"));
        assert!(run(&e, &index(&[], &[], true)).is_empty());
    }

    #[test]
    fn apple_ids_are_never_leftovers() {
        let e = env();
        mk(&e.home.join("Library/Caches/com.apple.Safari"));
        assert!(run(&e, &index(&[], &[], true)).is_empty());
    }

    #[test]
    fn small_vendor_with_an_installed_app_is_hidden_but_big_vendor_is_not() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("HTTPStorages/com.Autodesk.streamer"));
        mk(&hl.join("Caches/com.microsoft.teams"));
        let g = run(
            &e,
            &index(
                &[
                    "com.autodesk.dls.streamer.scriptapp.Autodesk-Fusion",
                    "com.microsoft.Word",
                ],
                &[],
                true,
            ),
        );
        let ids: Vec<_> = g.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["com.microsoft.teams"]);
    }

    #[test]
    fn a_group_with_a_running_program_inside_is_skipped() {
        let e = env();
        let dir = e.home.join("Library/Caches/com.run.app");
        mk(&dir);
        let running = vec![dir.join("helper")];
        let s = find_leftovers(&index(&[], &[], true), &e.home, &e.lib, &running, LATER);
        assert!(ready(s).is_empty());
    }

    #[test]
    fn data_of_an_app_with_an_unreadable_plist_is_not_called_a_leftover() {
        let e = env();
        mk(&e.home.join("Library/Caches/com.vendor.broken-app"));
        mk(&e.home.join("Library/Caches/com.other.thing"));
        let mut idx = index(&[], &[], true);
        idx.unreadable = vec!["brokenapp".to_string()];
        let g = run(&e, &idx);
        let ids: Vec<_> = g.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, ["com.other.thing"]);
    }

    #[test]
    fn apple_group_ids_and_data_of_installed_products_are_not_leftovers() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("Group Containers/243LU875E5.groups.com.apple.podcasts"));
        mk(&hl.join("Group Containers/group.is.workflow.shortcuts"));
        touch(&hl.join("Preferences/org.cups.PrintingPrefs.plist"));
        touch(&hl.join("Preferences/com.google.drivefs.settings.plist"));
        mk(&hl.join("Containers/com.microsoft.teams2.agent"));
        let idx = index(&["com.google.drivefs", "com.microsoft.teams2"], &[], true);
        assert!(
            run(&e, &idx).is_empty(),
            "{:?}",
            run(&e, &idx).iter().map(|g| &g.id).collect::<Vec<_>>()
        );
    }

    fn daemon(path: &Path, program: &str) {
        mk(path.parent().unwrap());
        let mut d = plist::Dictionary::new();
        d.insert("Label".into(), "x".into());
        d.insert(
            "ProgramArguments".into(),
            plist::Value::Array(vec![program.into()]),
        );
        plist::Value::Dictionary(d).to_file_xml(path).unwrap();
    }

    const META: &str = ".com.apple.containermanagerd.metadata.plist";

    #[test]
    fn container_with_only_metadata_plist_offered_size_zero() {
        let e = env();
        let c = e.home.join("Library/Containers/com.gone.stub");
        touch(&c.join(META));
        let g = run(&e, &index(&[], &[], true));
        let part = &g
            .iter()
            .find(|g| g.id == "com.gone.stub")
            .expect("listed")
            .parts[0];
        assert_eq!(part.path, c, "one row for the folder itself");
        assert!(part.label.contains("empty"), "{}", part.label);
    }

    #[test]
    fn any_other_entry_makes_it_a_normal_container() {
        let e = env();
        let c = e.home.join("Library/Containers/com.gone.real");
        touch(&c.join(META));
        touch(&c.join("Data/Library/x"));
        let d = e.home.join("Library/Containers/com.gone.twofiles");
        touch(&d.join(META));
        touch(&d.join("readme"));
        let g = run(&e, &index(&[], &[], true));
        for id in ["com.gone.real", "com.gone.twofiles"] {
            let part = &g.iter().find(|g| g.id == id).expect("listed").parts[0];
            assert_eq!(part.label, "Containers", "{id}");
        }
    }

    #[test]
    fn removed_by_moving_the_folder() {
        // The part is the folder: the delete job moves it like any folder, no
        // special operation exists for stubs.
        let e = env();
        let c = e.home.join("Library/Containers/com.gone.stub");
        touch(&c.join(META));
        let g = run(&e, &index(&[], &[], true));
        let part = &g[0].parts[0];
        assert!(part.path.is_dir() && !part.outside_home);
    }

    #[test]
    fn protected_vendor_item_listed_dimmed_with_vendor_uninstaller_reason() {
        let e = env();
        daemon(
            &e.lib.join("LaunchDaemons/com.crowdstrike.falcon.plist"),
            "/nonexistent/falcond",
        );
        touch(&e.lib.join("PrivilegedHelperTools/com.crowdstrike.falcon"));
        // A lookalike is an ordinary leftover.
        daemon(
            &e.lib.join("LaunchDaemons/com.crowdstrikes.other.plist"),
            "/nonexistent/x",
        );
        let g = run(&e, &index(&[], &[], true));
        let falcon = g
            .iter()
            .find(|g| g.id == "com.crowdstrike.falcon")
            .expect("listed");
        assert!(
            falcon
                .note
                .as_deref()
                .unwrap()
                .contains("vendor's own uninstaller")
        );
        let other = g
            .iter()
            .find(|g| g.id == "com.crowdstrikes.other")
            .expect("lookalike");
        assert!(other.note.is_none());
    }

    #[test]
    fn sh_brew_and_homebrew_mxcl_never_listed() {
        let e = env();
        daemon(
            &e.home
                .join("Library/LaunchAgents/homebrew.mxcl.postgresql.plist"),
            "/nonexistent/pg",
        );
        daemon(
            &e.lib.join("LaunchDaemons/sh.brew.thing.plist"),
            "/nonexistent/t",
        );
        mk(&e.home.join("Library/Caches/homebrew.mxcl.redis"));
        assert!(run(&e, &index(&[], &[], true)).is_empty());
    }

    #[test]
    fn program_on_unmounted_volume_not_listed() {
        let e = env();
        daemon(
            &e.lib.join("LaunchDaemons/com.gone.disk.plist"),
            "/Volumes/ZZ-not-mounted-volume/helper",
        );
        assert!(run(&e, &index(&[], &[], true)).is_empty());
        // On a mounted volume a missing program still means gone.
        let mounted = fs::read_dir("/Volumes")
            .unwrap()
            .flatten()
            .next()
            .map(|d| d.path());
        if let Some(v) = mounted {
            daemon(
                &e.lib.join("LaunchDaemons/com.gone.mounted.plist"),
                v.join("definitely-missing-helper").to_str().unwrap(),
            );
            let g = run(&e, &index(&[], &[], true));
            assert!(g.iter().any(|g| g.id == "com.gone.mounted"), "{g:?}");
        }
    }

    #[test]
    fn program_inside_a_bundle_that_exists_or_is_indexed_is_not_gone() {
        let e = env();
        let bundle = e.lib.join("Foo.app");
        mk(&bundle.join("Contents/MacOS"));
        daemon(
            &e.lib.join("LaunchDaemons/com.pres.helper.plist"),
            bundle.join("Contents/MacOS/missing").to_str().unwrap(),
        );
        let elsewhere = e.lib.join("Bar.app");
        daemon(
            &e.lib.join("LaunchDaemons/com.idx.helper.plist"),
            elsewhere.join("Contents/MacOS/x").to_str().unwrap(),
        );
        daemon(
            &e.lib.join("LaunchDaemons/com.vanished.helper.plist"),
            e.lib.join("Baz.app/Contents/MacOS/x").to_str().unwrap(),
        );
        let mut idx = index(&[], &[], true);
        idx.apps.push(AppBundle {
            path: elsewhere,
            id: "com.idx.helper".into(),
            name: "Bar".into(),
            version: String::new(),
            executable: PathBuf::new(),
            owner: "u".into(),
            last_used: 0,
        });
        let ids: Vec<String> = run(&e, &idx).into_iter().map(|g| g.id).collect();
        assert_eq!(ids, ["com.vanished.helper"], "{ids:?}");
    }

    #[test]
    fn launch_daemon_listed_only_when_program_missing() {
        let e = env();
        let live = e.lib.join("bin_live");
        touch(&live);
        daemon(
            &e.lib.join("LaunchDaemons/com.gone.helper.plist"),
            "/nonexistent/helper",
        );
        daemon(
            &e.lib.join("LaunchDaemons/com.live.helper.plist"),
            live.to_str().unwrap(),
        );
        touch(&e.lib.join("PrivilegedHelperTools/com.gone.helper"));
        let g = run(&e, &index(&[], &[], true));
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].id, "com.gone.helper");
        assert_eq!(g[0].parts.len(), 2);
        assert!(g[0].parts.iter().all(|p| p.outside_home));
    }

    #[test]
    fn recently_touched_groups_are_not_listed() {
        let e = env();
        mk(&e.home.join("Library/Caches/com.busy.app"));
        let idx = index(&[], &[], true);
        // "Now" is the moment of creation: the folder is brand new.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let fresh = ready(find_leftovers(&idx, &e.home, &e.lib, &[], now));
        assert!(fresh.is_empty(), "touched today means still in use");
        let old = ready(find_leftovers(
            &idx,
            &e.home,
            &e.lib,
            &[],
            now + 31 * 86_400,
        ));
        assert_eq!(old.len(), 1);
    }

    #[test]
    fn helper_ids_fold_into_the_main_group_and_temp_files_are_ignored() {
        let e = env();
        let hl = e.home.join("Library");
        mk(&hl.join("Caches/com.gone.app"));
        mk(&hl.join("Caches/com.gone.app.helper"));
        mk(&hl.join("HTTPStorages/com.gone.app.perplexityd"));
        touch(&hl.join("Cookies/com.gone.other.binarycookies_tmp_597_0.dat"));
        let g = run(&e, &index(&[], &[], true));
        assert_eq!(
            g.len(),
            1,
            "{:?}",
            g.iter().map(|g| &g.id).collect::<Vec<_>>()
        );
        assert_eq!(g[0].id, "com.gone.app");
        assert_eq!(g[0].parts.len(), 3);
    }
}
