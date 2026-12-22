//! What the Uninstall and Leftovers pages need, gathered once on a thread.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::appfiles::{AppPart, Tier, parts_of, wrappers};
use super::appmgr::{ManagedApp, Managers, detect};
use super::apppolicy::is_apple_id;
use super::apps::{AppBundle, build_index_with, running_executables, squash, walk_bundles};
use super::command::CommandRunner;
use super::leftovers::{LeftoverGroup, LeftoversState, find_leftovers_with_receipts};
use super::rules::{Roots, add_catalog_leftovers, add_catalog_parts, casks};
use crate::bg::Work;

/// One installed app and the places that belong to it.
#[derive(Clone, Debug)]
pub struct AppGroup {
    pub app: AppBundle,
    pub parts: Vec<AppPart>,
    /// Installed by a package manager: removed with its own command.
    pub managed: Option<ManagedApp>,
}

#[derive(Clone, Debug)]
pub struct AppsInput {
    pub installed: Vec<AppGroup>,
    pub leftovers: LeftoversState,
    /// Executable paths of running processes.
    pub running: Vec<PathBuf>,
}

/// The folders that are searched for apps.
pub fn default_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/System/Applications"),
    ]
}

pub const USR_LOCAL_LABEL: &str = "Installed outside the usual folders (/usr/local)";
pub const USR_LOCAL_WARN: &str =
    "Put in /usr/local by this app's installer; other software may use it too";

/// The places an app's installer receipts add (launch items, helpers, the
/// shared folders the installer wrote into). The receipt's own `.plist` and
/// `.bom` are not offered yet: they are root's, behind the system folder rule.
fn receipt_parts(
    a: &AppBundle,
    set: &super::receipts::ReceiptSet,
    lib: &Path,
    have: &[AppPart],
) -> Vec<AppPart> {
    use super::receipts::{Places, parts_for_app};
    let mut ids: BTreeSet<String> = std::iter::once(a.id.clone()).collect();
    let child = format!("{}.", a.id);
    ids.extend(
        super::apps::nested_bundles(&a.path)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|id| id.starts_with(&child)),
    );
    let places = Places {
        lib,
        applications: Path::new("/Applications"),
        receipts_dir: Path::new("/private/var/db/receipts"),
    };
    let Some(found) = parts_for_app(a, &ids, set, places) else {
        return Vec::new();
    };
    let part = |path: PathBuf, label: &str, kept: bool, warn: Option<&str>| AppPart {
        path,
        label: label.to_string(),
        shared_vendor: false,
        outside_home: true,
        temp: false,
        locked: None,
        tier: if kept { Tier::Likely } else { Tier::Certain },
        warn: warn.map(str::to_string),
    };
    let mut out = Vec::new();
    // `/Library`'s parent is `/`: the same place in a sandbox.
    let usr_local = lib
        .parent()
        .map_or_else(|| PathBuf::from("/usr/local"), |p| p.join("usr/local"));
    // Files the installer put in /usr/local, kept and warned about.
    let (own, others): (
        Vec<&super::receipts::Receipt>,
        Vec<&super::receipts::Receipt>,
    ) = set.receipts.iter().partition(|r| {
        !r.is_apple()
            && (ids.iter().any(|i| i.eq_ignore_ascii_case(&r.id))
                || r.app_bundles().contains(&a.path))
    });
    if set.ok {
        for r in own {
            for p in super::receipts::usr_local_parts(r, &others, &usr_local) {
                if !have.iter().any(|x| x.path == p) && !out.iter().any(|x: &AppPart| x.path == p) {
                    out.push(part(p, USR_LOCAL_LABEL, true, Some(USR_LOCAL_WARN)));
                }
            }
        }
    }
    for p in found.strict {
        if !have.iter().any(|x| x.path == p) {
            out.push(part(p, "Installer items", false, None));
        }
    }
    for p in found.other {
        if !have.iter().any(|x| x.path == p) && p != a.path {
            out.push(part(
                p,
                "Other files this installer put down",
                true,
                Some("Put down by this app's installer; other software may use it too"),
            ));
        }
    }
    // The receipt's two files, moved together or not at all; never
    // `pkgutil --forget`, so a restore brings it back exactly.
    for p in found.receipt_files {
        if !have.iter().any(|x| x.path == p) {
            out.push(part(
                p,
                "Installer receipt",
                false,
                Some("macOS forgets this package was installed; both files go together, and a restore from To Be Deleted brings it back"),
            ));
        }
    }
    out
}

/// Read the apps, their folders and the leftovers. Slow (it asks Spotlight and
/// walks `/Applications`): call it on a thread.
pub fn discover_apps(
    home: &Path,
    lib: &Path,
    roots: &[PathBuf],
    managers: &Managers,
    temp_roots: &[super::tempfiles::TempRoot],
    runner: &dyn CommandRunner,
    work: &Work,
) -> AppsInput {
    let mut index = build_index_with(roots, runner, work);
    // Installer receipts, read once for every app (`pkgutil`, a few calls).
    // They also name apps the scan did not find (another folder, Spotlight off).
    work.begin("reading installer receipts (pkgutil)", 0);
    let receipts = super::receipts::read_receipts(runner, None);
    let from_receipts = super::receipts::bundles_for_index(&receipts, &index.apps);
    index.apps.extend(from_receipts);
    index.groups = declared_groups(&index.apps);
    work.begin("checking which programs are running", 0);
    let running = running_executables(runner);
    let absorbed: BTreeSet<PathBuf> = index
        .apps
        .iter()
        .flat_map(|a| wrappers(a, &index.apps).into_iter().map(|w| w.path.clone()))
        .collect();
    let listed: Vec<&AppBundle> = index
        .apps
        .iter()
        // macOS's own apps stay out of the list; wrapper bundles are shown
        // inside the app they belong to.
        .filter(|a| !a.path.starts_with("/System") && !absorbed.contains(&a.path))
        .filter(|a| !is_apple_id(&a.id) || a.path.starts_with("/Applications"))
        .collect();
    let total = listed.len();
    // The per-user temporary folders, read once for every app (one `lsof`).
    // SAFETY: getuid has no preconditions.
    let temp = super::tempfiles::discover_temp(temp_roots, runner, unsafe { libc::getuid() });
    // One app's folders are independent of the next one's: look at them on
    // the walk pool, in parallel. The order of `listed` is kept.
    use rayon::prelude::*;
    work.begin("finding the folders of the apps", total);
    let mut installed: Vec<AppGroup> = crate::bg::walk_pool().install(|| {
        listed
            .into_par_iter()
            .map(|a| {
                let mut parts = parts_of(a, &index.apps, home, lib);
                let alone = !super::appfiles::shares_id(a, &index.apps);
                if !is_apple_id(&a.id) && alone {
                    parts.extend(receipt_parts(a, &receipts, lib, &parts));
                }
                if !is_apple_id(&a.id) && alone && super::apps::plain_component(&a.id) {
                    for p in super::appfiles::temp_parts(&a.id, &temp) {
                        if !parts.iter().any(|x| x.path == p.path) {
                            parts.push(p);
                        }
                    }
                }
                let group = AppGroup {
                    parts,
                    managed: detect(a, home, managers, runner),
                    app: a.clone(),
                };
                work.step();
                group
            })
            .collect()
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mut leftovers =
        find_leftovers_with_receipts(&index, home, lib, &running, now, work, &receipts);
    work.begin("matching Homebrew's cask data", 0);
    let roots = Roots { home, lib };
    add_catalog_parts(&mut installed, casks(), &index.apps, &receipts, &roots);
    if let LeftoversState::Ready(found) = &mut leftovers {
        let listed: Vec<PathBuf> = installed
            .iter()
            .flat_map(|g| g.parts.iter().map(|p| p.path.clone()))
            .collect();
        add_catalog_leftovers(
            found,
            casks(),
            &index,
            &listed,
            &receipts,
            &roots,
            &running,
            &managers.cask_tokens(),
            now,
        );
        adopt_by_name(&mut installed, found);
    }
    AppsInput {
        installed,
        leftovers,
        running,
    }
}

/// The group names (lowercase) that installed apps and the programs inside
/// them declare in their signatures.
fn declared_groups(apps: &[AppBundle]) -> BTreeSet<String> {
    use rayon::prelude::*;
    crate::bg::walk_pool().install(|| {
        apps.par_iter()
            .flat_map_iter(|a| {
                std::iter::once(a.path.clone())
                    .chain(
                        walk_bundles(&a.path)
                            .into_iter()
                            .filter(|b| !b.resource)
                            .map(|b| b.path),
                    )
                    .filter_map(|p| super::entitlements::app_groups(&p))
                    .flatten()
                    .map(|g| g.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            })
            .collect()
    })
}

/// Takes back from the leftovers what an installed app already lists, and what
/// is named like one (`com.freecad.FreeCAD` for FreeCAD.app): the latter moves
/// under that app as "by name", so no bulk mark takes it.
fn adopt_by_name(installed: &mut [AppGroup], found: &mut Vec<LeftoverGroup>) {
    let listed: BTreeSet<PathBuf> = installed
        .iter()
        .flat_map(|g| g.parts.iter().map(|p| p.path.clone()))
        .collect();
    for g in found.iter_mut() {
        g.parts.retain(|p| !listed.contains(&p.path));
    }
    found.retain(|g| {
        if g.parts.is_empty() {
            return false;
        }
        let last = squash(g.id.rsplit('.').next().unwrap_or_default());
        // Short names match too much; outside the home folder stays as it is.
        if last.len() < 5 || g.parts.iter().any(|p| p.outside_home) {
            return true;
        }
        let owner = installed.iter_mut().find(|a| {
            let stem = a.app.path.file_stem().map(|s| s.to_string_lossy());
            squash(&a.app.name) == last || stem.is_some_and(|s| squash(&s) == last)
        });
        let Some(owner) = owner else { return true };
        owner.parts.extend(g.parts.iter().cloned().map(|mut p| {
            p.tier = Tier::ByName;
            p.label = format!("{}, matched by name", p.label);
            p
        }));
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::{FakeRunner, SystemRunner};

    fn info_plist(id: &str, volume: &Path, loc: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><plist version="1.0"><dict><key>install-location</key><string>{loc}</string><key>install-time</key><integer>1</integer><key>pkg-version</key><string>1</string><key>pkgid</key><string>{id}</string><key>volume</key><string>{}</string></dict></plist>"#,
            volume.display()
        )
    }

    #[test]
    fn a_leftover_named_like_an_installed_app_moves_to_it_by_name() {
        let part = |path: &str, outside: bool| AppPart {
            path: path.into(),
            label: "Preferences".into(),
            shared_vendor: false,
            outside_home: outside,
            temp: false,
            locked: None,
            tier: Tier::Certain,
            warn: None,
        };
        let group = |id: &str, parts| LeftoverGroup {
            id: id.into(),
            parts,
            reason: String::new(),
            note: None,
        };
        let mut installed = vec![AppGroup {
            app: AppBundle {
                path: "/Applications/FreeCAD.app".into(),
                id: "org.freecad.FreeCAD".into(),
                name: "FreeCAD_1.1".into(),
                version: String::new(),
                executable: PathBuf::new(),
                owner: "u".into(),
                last_used: 0,
            },
            parts: Vec::new(),
            managed: None,
        }];
        let mut found = vec![
            group("com.freecad.FreeCAD", vec![part("/h/a", false)]),
            group("com.other.freecad", vec![part("/Library/x", true)]),
            group("com.freecad.FreeCADx", vec![part("/h/b", false)]),
            group("com.listed.thing", vec![part("/h/listed", false)]),
        ];
        installed[0].parts.push(part("/h/listed", false));
        adopt_by_name(&mut installed, &mut found);
        assert_eq!(installed[0].parts.len(), 2);
        assert_eq!(installed[0].parts[1].tier, Tier::ByName);
        assert_eq!(installed[0].parts[1].label, "Preferences, matched by name");
        // Outside the home folder, or another name: left alone.
        let left: Vec<_> = found.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(left, ["com.other.freecad", "com.freecad.FreeCADx"]);
    }

    #[test]
    fn many_apps_are_looked_up_in_parallel_in_their_own_order() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib, apps) = (root.join("home"), root.join("Library"), root.join("Apps"));
        std::fs::create_dir_all(home.join("Library")).unwrap();
        for i in 0..40 {
            let c = apps.join(format!("App{i:02}.app/Contents"));
            std::fs::create_dir_all(&c).unwrap();
            std::fs::write(
                c.join("Info.plist"),
                format!(
                    r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.many.app{i:02}</string><key>CFBundleName</key><string>App{i:02}</string></dict></plist>"#
                ),
            )
            .unwrap();
            let cache = home.join(format!("Library/Caches/com.many.app{i:02}"));
            std::fs::create_dir_all(&cache).unwrap();
        }
        let work = Work::new();
        let input = discover_apps(
            &home,
            &lib,
            &[apps],
            &Managers::system(),
            &[],
            &FakeRunner::new(&[]),
            &work,
        );
        let ids: Vec<&str> = input.installed.iter().map(|g| g.app.id.as_str()).collect();
        assert_eq!(ids.len(), 40, "{ids:?}");
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert_eq!(ids, sorted, "the order of the index is kept");
        // Each app got its own cache folder, none another's.
        for g in &input.installed {
            let cache = g.parts.iter().find(|p| p.label == "Caches").unwrap();
            assert!(cache.path.ends_with(&g.app.id), "{:?}", cache.path);
        }
    }

    #[test]
    fn an_app_outside_the_scan_roots_is_listed_from_its_receipt() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib) = (root.join("home"), root.join("Library"));
        std::fs::create_dir_all(home.join("Library")).unwrap();
        let elsewhere = root.join("Other/Applications");
        let contents = elsewhere.join("Kratos.app/Contents");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(contents.join("Info.plist"), r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.foo.kratos</string><key>CFBundleName</key><string>Kratos</string></dict></plist>"#).unwrap();
        let list = r#"<?xml version="1.0"?><plist version="1.0"><array><string>com.foo.kratos.pkg</string></array></plist>"#;
        let runner = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", list),
            (
                "--pkg-info-plist com.foo.kratos.pkg",
                &info_plist("com.foo.kratos.pkg", &root, "Other/Applications"),
            ),
            (
                "--files com.foo.kratos.pkg",
                "Kratos.app\nKratos.app/Contents/Info.plist\n",
            ),
        ]);
        // The scan roots do not include `Other/Applications`.
        let input = discover_apps(
            &home,
            &lib,
            &[root.join("Applications")],
            &Managers::system(),
            &[],
            &runner,
            &Work::new(),
        );
        assert!(input.installed.iter().any(|g| g.app.id == "com.foo.kratos"));
    }

    #[test]
    fn an_apps_receipt_adds_its_launch_items_and_a_kept_shared_folder() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib, apps) = (
            root.join("home"),
            root.join("Library"),
            root.join("Applications"),
        );
        std::fs::create_dir_all(home.join("Library")).unwrap();
        let contents = apps.join("Kratos.app/Contents");
        std::fs::create_dir_all(contents.join("MacOS")).unwrap();
        std::fs::write(contents.join("Info.plist"), r#"<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.foo.kratos</string><key>CFBundleName</key><string>Kratos</string><key>CFBundleExecutable</key><string>Kratos</string></dict></plist>"#).unwrap();
        std::fs::create_dir_all(root.join("usr/local/mysql-8.0/bin")).unwrap();
        std::fs::write(root.join("usr/local/mysql-8.0/bin/mysqld"), b"x").unwrap();
        for f in [
            "LaunchDaemons/com.foo.kratos-helper.plist",
            "Application Support/KratosCo/x",
        ] {
            std::fs::create_dir_all(lib.join(f).parent().unwrap()).unwrap();
            std::fs::write(lib.join(f), b"x").unwrap();
        }
        let list = r#"<?xml version="1.0"?><plist version="1.0"><array><string>com.foo.kratos.pkg</string></array></plist>"#;
        let runner = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", list),
            ("--pkg-info-plist com.foo.kratos.pkg", &info_plist("com.foo.kratos.pkg", &root, "")),
            ("--files com.foo.kratos.pkg", "Applications/Kratos.app\nusr/local/mysql-8.0/bin/mysqld\nLibrary/LaunchDaemons/com.foo.kratos-helper.plist\nLibrary/Application Support/KratosCo/x\n"),
        ]);
        let input = discover_apps(
            &home,
            &lib,
            &[apps],
            &Managers::system(),
            &[],
            &runner,
            &Work::new(),
        );
        let g = input
            .installed
            .iter()
            .find(|g| g.app.id == "com.foo.kratos")
            .unwrap();
        let by = |l: &str| g.parts.iter().find(|p| p.label == l);
        let item = by("Installer items").expect("launch item");
        assert!(
            item.path.ends_with("com.foo.kratos-helper.plist") && item.outside_home && !item.kept()
        );
        // The earlier "kept" parts are Likely; a strict receipt item is Certain.
        assert_eq!(item.tier, Tier::Certain);
        let usr = by(USR_LOCAL_LABEL).expect("/usr/local folder");
        assert_eq!(usr.tier, Tier::Likely);
        assert!(
            usr.path.ends_with("usr/local/mysql-8.0")
                && usr.kept()
                && usr.warn.is_some()
                && usr.outside_home
        );
        let other = by("Other files this installer put down").expect("shared folder");
        assert!(
            other.path.ends_with("Application Support/KratosCo")
                && other.kept()
                && other.warn.is_some()
        );
    }

    /// Read-only report on this machine: `cargo test real_machine_report --
    /// --ignored --nocapture`. Prints what the Uninstall and Leftovers pages
    /// would list; changes nothing.
    #[test]
    #[ignore = "reads the real /Applications, ~/Library and Spotlight"]
    fn real_machine_report() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let input = discover_apps(
            &home,
            Path::new("/Library"),
            &default_roots(&home),
            &Managers::system(),
            &[],
            &SystemRunner,
            &Work::new(),
        );
        println!("{} installed apps", input.installed.len());
        let filter = std::env::var("APP").unwrap_or_else(|_| "Fusion".into());
        for g in input
            .installed
            .iter()
            .filter(|g| g.app.name.contains(&filter))
        {
            println!(
                "== {} ({}) {:?}",
                g.app.name,
                g.app.id,
                g.managed.as_ref().map(|m| &m.id)
            );
            for p in &g.parts {
                println!(
                    "   {:<18} shared={} outside={}  {}",
                    p.label,
                    p.shared_vendor,
                    p.outside_home,
                    p.path.display()
                );
            }
        }
        match &input.leftovers {
            LeftoversState::Ready(found) => {
                println!("{} leftover groups", found.len());
                for g in found {
                    println!("== {} ({} parts)", g.id, g.parts.len());
                    for p in g.parts.iter().take(4) {
                        println!("   {:<18} {}", p.label, p.path.display());
                    }
                }
            }
            LeftoversState::Unavailable(w) => println!("leftovers unavailable: {w}"),
        }
    }
}
