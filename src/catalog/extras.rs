//! Cleanup targets that are neither project output nor a tool's cache: old
//! browser versions and the other rows of milestone 9. Read once per session
//! on the discovery thread; `add_extra_groups` (in `targets`) draws them.

use std::fs;
use std::path::{Path, PathBuf};

use super::command::{CommandRunner, CommandSpec};
use super::openfiles::read_open_files;
use super::tempfiles::{CHECK_FAILED, in_use_text};
use crate::safety::ICLOUD_DOWNLOADS;
use crate::scan::file_space;
use crate::targets::SectionKind;

/// One row, before it becomes a list row.
#[derive(Clone, Debug)]
pub struct Extra {
    pub section: SectionKind,
    pub group: String,
    pub name: String,
    pub path: PathBuf,
    pub regen: String,
    pub note: Option<String>,
    /// Not taken by a bulk mark.
    pub kept: bool,
    /// Said in the review, which then needs `y`.
    pub warn: Option<String>,
    /// Why it cannot be marked now.
    pub lock: Option<String>,
    /// Removed by this command (id, command) instead of a move.
    pub command: Option<(String, CommandSpec)>,
    /// Size, on disk and frees, when the list build should not measure it:
    /// outside the home folder, or a command with no folder of its own.
    pub measured: Option<Measured>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    pub size: u64,
    pub disk: u64,
    pub frees: u64,
    pub mtime: i64,
}

impl Extra {
    /// A plain folder or file row; the targets set what else they know.
    fn new(section: SectionKind, group: &str, name: String, path: PathBuf, regen: &str) -> Extra {
        Extra {
            section,
            group: group.to_string(),
            name,
            path,
            regen: regen.to_string(),
            note: None,
            kept: false,
            warn: None,
            lock: None,
            command: None,
            measured: None,
        }
    }
}

pub struct ExtraCtx<'a> {
    pub home: &'a Path,
    /// Where app bundles are looked for.
    pub apps_dirs: &'a [PathBuf],
    /// Executables of running processes.
    pub running: &'a [PathBuf],
    pub runner: &'a dyn CommandRunner,
    /// Unix seconds.
    pub now: i64,
}

/// Every extra row there is on this Mac.
pub fn discover_extras(ctx: &ExtraCtx) -> Vec<Extra> {
    let mut out = old_browser_versions(ctx);
    out.extend(device_support(ctx));
    out.extend(agent_versions(ctx));
    out.extend(installers(ctx));
    out
}

/// The names and paths of the real sub-folders of `dir`, sorted by name.
fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .collect();
    out.sort();
    out
}

/// What a folder outside the scan holds. `frees` counts only blocks no clone
/// or hard link shares, so it is never more than a delete gives back.
fn measure(dir: &Path) -> Measured {
    use std::os::unix::fs::MetadataExt;
    let mut m = Measured::default();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(md) = fs::symlink_metadata(&path) else {
            continue;
        };
        m.mtime = m.mtime.max(md.mtime());
        m.size += md.len();
        m.disk += md.blocks() * 512;
        m.frees += file_space(&path).map_or(0, |s| s.frees_now);
        if md.is_dir() {
            stack.extend(
                fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path()),
            );
        }
    }
    m
}

fn writable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|c| {
        // SAFETY: a valid NUL-terminated path.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    })
}

/// `159.0.8154.113`: three or more dot-separated numbers.
fn browser_version(name: &str) -> bool {
    let parts: Vec<&str> = name.split('.').collect();
    parts.len() >= 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Chromium-style browsers keep the previous version inside the app so that a
/// window already open survives an update.
pub fn old_browser_versions(ctx: &ExtraCtx) -> Vec<Extra> {
    let mut out = Vec::new();
    for dir in ctx.apps_dirs.iter().filter(|d| !d.starts_with("/System")) {
        for (app_file, app) in folders(dir) {
            let Some(app_name) = app_file.strip_suffix(".app") else {
                continue;
            };
            let real = fs::canonicalize(&app).unwrap_or_else(|_| app.clone());
            if ctx
                .running
                .iter()
                .any(|r| r.starts_with(&real) || r.starts_with(&app))
            {
                continue;
            }
            for (framework, path) in folders(&app.join("Contents/Frameworks")) {
                if !framework.ends_with(" Framework.framework") {
                    continue;
                }
                let versions = path.join("Versions");
                // Without a `Current` we can read, nothing says which is used.
                let Ok(current) = fs::canonicalize(versions.join("Current")) else {
                    continue;
                };
                for (version, old) in folders(&versions) {
                    let used = fs::canonicalize(&old).map_or(true, |o| o == current);
                    if used || !browser_version(&version) || !writable(&versions) || !writable(&old)
                    {
                        continue;
                    }
                    let mut e = Extra::new(
                        SectionKind::Tools,
                        "Old browser versions",
                        format!("{app_name} {version}"),
                        old.clone(),
                        "not needed: the app runs its current version",
                    );
                    e.measured = Some(measure(&old));
                    out.push(e);
                }
            }
        }
    }
    out
}

/// The newest symbols of each platform that stay.
const DEVICE_KEPT: usize = 2;
/// Agent versions kept besides the one in use.
const AGENT_KEPT: usize = 1;

const INSTALLER_EXTENSIONS: &[&str] = &["dmg", "pkg", "mpkg", "iso", "xip", "zip"];
/// An installer this new may not have been used yet.
const INSTALLER_RECENT_SECS: i64 = 7 * 24 * 60 * 60;
/// `SF_DATALESS`: iCloud holds the bytes, this Mac does not.
const DATALESS: u32 = 0x4000_0000;
const MAIL_DOWNLOADS: &str = "Library/Containers/com.apple.mail/Data/Library/Mail Downloads";

/// Installers directly in `dir` or one folder down.
fn installer_files(dir: &Path, deeper: bool, out: &mut Vec<PathBuf>) {
    use std::os::macos::fs::MetadataExt;
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(md) = fs::symlink_metadata(&path) else {
            continue;
        };
        if md.is_symlink() || entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let wanted = extension.as_deref().is_some_and(|e| {
            // A folder is an installer only as a package bundle.
            INSTALLER_EXTENSIONS.contains(&e) && (md.is_file() || matches!(e, "pkg" | "mpkg"))
        });
        if wanted && md.st_flags() & DATALESS == 0 {
            out.push(path);
        } else if md.is_dir() && deeper {
            installer_files(&path, false, out);
        }
    }
}

/// Does this archive hold an app or a package at its top? Its listing only.
fn zip_holds_app(runner: &dyn CommandRunner, zip: &Path) -> bool {
    let Some(zip) = zip.to_str() else {
        return false;
    };
    let spec = CommandSpec::new("/usr/bin/unzip", &["-Z1", zip])
        .with_timeout(std::time::Duration::from_secs(10));
    runner.query(&spec).is_some_and(|listing| {
        listing.lines().any(|line| match line.split_once('/') {
            Some((top, _)) => top.ends_with(".app") || top.ends_with(".pkg"),
            None => line.ends_with(".pkg"),
        })
    })
}

/// Disk images, packages and archived apps left where they were downloaded.
pub fn installers(ctx: &ExtraCtx) -> Vec<Extra> {
    let places = [
        ("Downloads", ctx.home.join("Downloads"), true),
        (
            "iCloud Drive Downloads",
            ctx.home.join(ICLOUD_DOWNLOADS),
            true,
        ),
        // Mail files each attachment in its own folder.
        ("Mail Downloads", ctx.home.join(MAIL_DOWNLOADS), true),
    ];
    let mut out = Vec::new();
    for (group, dir, deeper) in &places {
        let mut files = Vec::new();
        installer_files(dir, *deeper, &mut files);
        files.sort();
        for path in files {
            let is_zip = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
            if is_zip && !zip_holds_app(ctx.runner, &path) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let mut e = Extra::new(
                SectionKind::Installers,
                group,
                name.into_owned(),
                path.clone(),
                "download it again if you need it",
            );
            let m = measure(&e.path);
            e.measured = Some(m);
            if ctx.now.saturating_sub(m.mtime) < INSTALLER_RECENT_SECS {
                e.kept = true;
                e.note = Some("changed in the last 7 days".into());
            }
            if *group == "iCloud Drive Downloads" {
                e.kept = true;
                e.warn =
                    Some("In iCloud Drive: removing it removes it from all your devices".into());
            }
            out.push(e);
        }
    }
    if !out.is_empty() {
        let dirs: Vec<PathBuf> = places.iter().map(|(_, d, _)| d.clone()).collect();
        let open = read_open_files(ctx.runner, &dirs);
        for e in &mut out {
            e.lock = match &open {
                Some(o) => o.holder_of(&e.path).map(|who| in_use_text(&who)),
                None => Some(CHECK_FAILED.to_string()),
            };
        }
    }
    out
}

/// Every number in a name, so `2.1.9` sorts before `2.1.10`.
fn numbers(text: &str) -> Vec<u64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}

fn process_is(ctx: &ExtraCtx, names: &[&str]) -> bool {
    ctx.running.iter().any(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| names.contains(&n))
    })
}

/// `17.2 (21C62)` or `iPhone15,2 17.0 (21A329)`: the OS version, then the build.
fn os_version(name: &str) -> Option<(Vec<u64>, String)> {
    let mut words = name.split_whitespace();
    let version = words.find(|w| w.contains('.') && w.starts_with(|c: char| c.is_ascii_digit()))?;
    Some((numbers(version), words.next().unwrap_or("").to_string()))
}

/// The debug symbols Xcode copies from each device and OS version it has seen.
pub fn device_support(ctx: &ExtraCtx) -> Vec<Extra> {
    if process_is(ctx, &["Xcode", "xcodebuild"]) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for platform in ["iOS", "macOS", "watchOS", "tvOS", "visionOS", "xrOS"] {
        let dir = ctx
            .home
            .join("Library/Developer/Xcode")
            .join(format!("{platform} DeviceSupport"));
        let mut found: Vec<_> = folders(&dir)
            .into_iter()
            .filter_map(|(name, path)| Some((os_version(&name)?, name, path)))
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, name, path) in found.into_iter().skip(DEVICE_KEPT) {
            let mut e = Extra::new(
                SectionKind::DeviceSupport,
                &format!("{platform} device support"),
                name,
                path,
                "rebuilt when a device with that version connects",
            );
            e.note = Some(format!("the newest {DEVICE_KEPT} are not listed"));
            e.measured = Some(measure(&e.path));
            out.push(e);
        }
    }
    out
}

/// Versions of command-line agents that update themselves and keep the old
/// ones: the one the command points at stays, and the newest other.
pub fn agent_versions(ctx: &ExtraCtx) -> Vec<Extra> {
    let mut out = Vec::new();
    for (agent, store) in [
        ("claude", ".local/share/claude/versions"),
        ("cursor-agent", ".local/share/cursor-agent/versions"),
        ("copilot", ".copilot/pkg/universal"),
    ] {
        let Ok(dir) = fs::canonicalize(ctx.home.join(store)) else {
            continue;
        };
        // Without a link into the store, nothing says which version is used.
        let Ok(used) = fs::canonicalize(ctx.home.join(".local/bin").join(agent)) else {
            continue;
        };
        if !used.starts_with(&dir)
            || process_is(ctx, &[agent])
            || ctx.running.iter().any(|p| p.starts_with(&dir))
        {
            continue;
        }
        let mut found: Vec<_> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
            .filter(|(name, path)| !numbers(name).is_empty() && !used.starts_with(path))
            .collect();
        found.sort_by_key(|(name, _)| std::cmp::Reverse(numbers(name)));
        for (version, path) in found.into_iter().skip(AGENT_KEPT) {
            let mut e = Extra::new(
                SectionKind::AgentVersions,
                agent,
                version,
                path,
                "downloaded again only if you go back to it",
            );
            e.note = Some("the version in use and one before it are not listed".into());
            e.measured = Some(measure(&e.path));
            out.push(e);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    struct Box_ {
        _d: tempfile::TempDir,
        home: PathBuf,
        apps: PathBuf,
    }

    fn sandbox() -> Box_ {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, apps) = (root.join("home"), root.join("Applications"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&apps).unwrap();
        Box_ { _d: d, home, apps }
    }

    fn write(path: &Path, text: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn browser(b: &Box_, versions: &[&str], current: &str) -> PathBuf {
        let dir = b
            .apps
            .join("Chrome.app/Contents/Frameworks/Chrome Framework.framework/Versions");
        for v in versions {
            write(&dir.join(v).join("lib"), &[7u8; 5000]);
        }
        std::os::unix::fs::symlink(current, dir.join("Current")).unwrap();
        dir
    }

    fn run<T>(b: &Box_, running: &[PathBuf], f: impl Fn(&ExtraCtx) -> T) -> T {
        let runner = FakeRunner::new(&[]);
        f(&ExtraCtx {
            home: &b.home,
            apps_dirs: std::slice::from_ref(&b.apps),
            running,
            runner: &runner,
            now: 4_000_000_000,
        })
    }

    fn names(rows: &[Extra]) -> Vec<&str> {
        rows.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn one_row_per_old_version_and_never_the_current_one() {
        let b = sandbox();
        browser(&b, &["1.0.1", "1.0.2", "1.0.3", "A"], "1.0.3");
        let rows = run(&b, &[], old_browser_versions);
        assert_eq!(names(&rows), ["Chrome 1.0.1", "Chrome 1.0.2"]);
        assert!(rows.iter().all(|e| e.measured.unwrap().disk >= 4096));
    }

    #[test]
    fn nothing_while_the_app_runs_or_without_current() {
        let b = sandbox();
        let dir = browser(&b, &["1.0.1", "1.0.2"], "1.0.2");
        let exe = b.apps.join("Chrome.app/Contents/MacOS/Chrome");
        assert!(run(&b, &[exe], old_browser_versions).is_empty());
        fs::remove_file(dir.join("Current")).unwrap();
        assert!(run(&b, &[], old_browser_versions).is_empty());
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_not_offered() {
        use std::os::unix::fs::PermissionsExt;
        let b = sandbox();
        let dir = browser(&b, &["1.0.1", "1.0.2"], "1.0.2");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let rows = run(&b, &[], old_browser_versions);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn version_order_is_numeric() {
        assert!(numbers("2.1.9") < numbers("2.1.10"));
    }

    fn symbols(b: &Box_) {
        for (platform, name) in [
            ("iOS", "16.4 (20E247)"),
            ("iOS", "iPhone15,2 17.10 (21H1)"),
            ("iOS", "17.2 (21C62)"),
            ("iOS", "not a version"),
            ("watchOS", "9.0 (20R1)"),
        ] {
            let dir = b.home.join("Library/Developer/Xcode");
            write(
                &dir.join(format!("{platform} DeviceSupport/{name}/Symbols/a")),
                b"x",
            );
        }
    }

    #[test]
    fn keeps_newest_two_per_platform() {
        let b = sandbox();
        symbols(&b);
        assert_eq!(names(&run(&b, &[], device_support)), ["16.4 (20E247)"]);
    }

    #[test]
    fn nothing_while_xcode_runs() {
        let b = sandbox();
        symbols(&b);
        for exe in ["/A/Xcode.app/Contents/MacOS/Xcode", "/usr/bin/xcodebuild"] {
            assert!(run(&b, &[exe.into()], device_support).is_empty(), "{exe}");
        }
    }

    fn agent(b: &Box_, link: Option<&str>) -> PathBuf {
        let store = b.home.join(".local/share/claude/versions");
        for v in ["2.1.8", "2.1.9", "2.1.10", "2.1.11"] {
            write(&store.join(v), b"binary");
        }
        if let Some(v) = link {
            let bin = b.home.join(".local/bin");
            fs::create_dir_all(&bin).unwrap();
            std::os::unix::fs::symlink(store.join(v), bin.join("claude")).unwrap();
        }
        store
    }

    #[test]
    fn keeps_link_target_and_one_more() {
        let b = sandbox();
        let store = agent(&b, Some("2.1.10"));
        assert_eq!(names(&run(&b, &[], agent_versions)), ["2.1.9", "2.1.8"]);
        assert!(run(&b, &[store.join("2.1.8")], agent_versions).is_empty());
        assert!(run(&b, &["/usr/local/bin/claude".into()], agent_versions).is_empty());
    }

    #[test]
    fn no_link_offers_nothing() {
        let b = sandbox();
        agent(&b, None);
        assert!(run(&b, &[], agent_versions).is_empty());
    }

    fn downloads(b: &Box_, answers: &[(&str, &str)]) -> Vec<Extra> {
        let runner = FakeRunner::new(&[]).answering(answers);
        installers(&ExtraCtx {
            home: &b.home,
            apps_dirs: &[],
            running: &[],
            runner: &runner,
            now: 4_000_000_000,
        })
    }

    #[test]
    fn finds_each_extension_one_folder_down_not_two() {
        let b = sandbox();
        for f in [
            "a.dmg",
            "b.PKG",
            "c.iso",
            "d.xip",
            "sub/e.mpkg",
            "sub/deep/f.dmg",
            "g.txt",
        ] {
            write(&b.home.join("Downloads").join(f), b"x");
        }
        write(&b.home.join(MAIL_DOWNLOADS).join("123/h.dmg"), b"x");
        let rows = downloads(&b, &[("lsof", "")]);
        assert_eq!(
            names(&rows),
            ["a.dmg", "b.PKG", "c.iso", "d.xip", "e.mpkg", "h.dmg"]
        );
        assert!(rows.iter().all(|e| !e.kept && e.lock.is_none()));
    }

    #[test]
    fn zip_without_app_not_offered() {
        let b = sandbox();
        write(&b.home.join("Downloads/a.zip"), b"x");
        assert!(downloads(&b, &[("unzip", "docs/read.me\nphoto.jpg"), ("lsof", "")]).is_empty());
        for listing in ["Foo.app/Contents/x", "Setup.pkg"] {
            let rows = downloads(&b, &[("unzip", listing), ("lsof", "")]);
            assert_eq!(names(&rows), ["a.zip"], "{listing}");
        }
    }

    #[test]
    fn recent_is_kept() {
        let b = sandbox();
        write(&b.home.join("Downloads/a.dmg"), b"x");
        let runner = FakeRunner::new(&[]).answering(&[("lsof", "")]);
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let rows = installers(&ExtraCtx {
            home: &b.home,
            apps_dirs: &[],
            running: &[],
            runner: &runner,
            now,
        });
        assert!(rows[0].kept);
    }

    #[test]
    fn open_file_is_locked() {
        let b = sandbox();
        let file = b.home.join("Downloads/a.dmg");
        write(&file, b"x");
        write(&b.home.join("Downloads/b.dmg"), b"x");
        let held = format!("p1\ncFinder\nn{}\n", file.display());
        let rows = downloads(&b, &[("lsof", &held)]);
        assert!(rows[0].lock.is_some() && rows[1].lock.is_none());
        // The check failing locks everything.
        assert!(downloads(&b, &[]).iter().all(|e| e.lock.is_some()));
    }

    #[test]
    fn icloud_is_kept_and_warned() {
        let b = sandbox();
        write(&b.home.join(ICLOUD_DOWNLOADS).join("a.dmg"), b"x");
        let rows = downloads(&b, &[("lsof", "")]);
        assert!(rows[0].kept && rows[0].warn.as_deref().unwrap().contains("iCloud"));
    }
}
