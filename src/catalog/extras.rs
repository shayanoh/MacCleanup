//! Cleanup targets that are neither project output nor a tool's cache: old
//! browser versions and the other rows of milestone 9. Read once per session
//! on the discovery thread; `add_extra_groups` (in `targets`) draws them.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::command::{CommandRunner, CommandSpec};
use super::openfiles::{is_disk_image, mounted_images, read_open_files};
use super::resolve::{Places, resolve_in};
use super::runtimes::safe_name;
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
    /// Where programs are looked for.
    pub(crate) places: &'a Places,
    /// `OLLAMA_HOST`, as the environment has it.
    pub ollama_host: Option<&'a str>,
    /// Unix seconds.
    pub now: i64,
}

/// Every extra row there is on this Mac.
pub fn discover_extras(ctx: &ExtraCtx) -> Vec<Extra> {
    let mut out = old_browser_versions(ctx);
    out.extend(device_support(ctx));
    out.extend(agent_versions(ctx));
    out.extend(installers(ctx));
    out.extend(ai_models(ctx));
    out.extend(firmware(ctx));
    out.extend(vm_caches(ctx));
    out.extend(clipboard_cache(ctx));
    out.extend(device_backups(ctx));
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
                // Only what is older: an update in progress has a newer one.
                let newest = current.file_name().and_then(|n| n.to_str()).map(numbers);
                for (version, old) in folders(&versions) {
                    let used = fs::canonicalize(&old).map_or(true, |o| o == current);
                    if used
                        || !browser_version(&version)
                        || newest.as_ref().is_none_or(|n| numbers(&version) >= *n)
                        || !writable(&versions)
                        || !writable(&old)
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
    let spec =
        CommandSpec::new("/usr/bin/unzip", &["-Z1", zip]).with_timeout(Duration::from_secs(10));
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
    let dirs: Vec<PathBuf> = places.iter().map(|(_, d, _)| d.clone()).collect();
    lock_open(ctx, &mut out, &dirs);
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
        // Versions, not folders: each device model has its own folder.
        let mut kept: Vec<Vec<u64>> = found.iter().map(|f| f.0.0.clone()).collect();
        kept.dedup();
        kept.truncate(DEVICE_KEPT);
        for (_, name, path) in found.into_iter().filter(|f| !kept.contains(&f.0.0)) {
            let mut e = Extra::new(
                SectionKind::DeviceSupport,
                &format!("{platform} device support"),
                name,
                path,
                "rebuilt when a device with that version connects",
            );
            e.note = Some(format!("the newest {DEVICE_KEPT} versions are not listed"));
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

/// A measured folder or file row.
fn found(section: SectionKind, group: &str, name: String, path: PathBuf, regen: &str) -> Extra {
    let mut e = Extra::new(section, group, name, path, regen);
    e.measured = Some(measure(&e.path));
    e
}

/// What is directly in `dir`, links and hidden entries left out, by name.
fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    out.sort();
    out
}

/// Lock the rows whose file a program has open (all of them if unknown).
fn lock_open(ctx: &ExtraCtx, out: &mut [Extra], dirs: &[PathBuf]) {
    if out.is_empty() {
        return;
    }
    let open = read_open_files(ctx.runner, dirs);
    let images = out
        .iter()
        .any(|e| is_disk_image(&e.path))
        .then(|| mounted_images(ctx.runner));
    for e in out {
        e.lock = match &open {
            Some(o) => o.holder_of(&e.path).map(|who| in_use_text(&who)),
            None => Some(CHECK_FAILED.to_string()),
        };
        if e.lock.is_none() && is_disk_image(&e.path) {
            e.lock = match images.as_ref().and_then(Option::as_ref) {
                Some(m) => m.contains(&e.path).then(|| in_use_text("a mounted volume")),
                None => Some(CHECK_FAILED.to_string()),
            };
        }
    }
}

/// `4.7 GB` as `ollama list` writes it (decimal units).
fn listed_size(number: &str, unit: &str) -> Option<u64> {
    let scale: f64 = match unit {
        "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    let n: f64 = number.parse().ok()?;
    (n >= 0.0).then_some((n * scale) as u64)
}

/// The address of a server on this Mac; `None` if `OLLAMA_HOST` points at
/// another machine, whose models are not ours to list or remove.
fn local_host(var: Option<&str>) -> Option<String> {
    let text = var.unwrap_or("").trim();
    let text = text.strip_prefix("http://").unwrap_or(text);
    let text = text.trim_end_matches('/');
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, port)
        }
        _ => (text, "11434"),
    };
    matches!(host, "" | "127.0.0.1" | "localhost" | "0.0.0.0" | "[::1]")
        .then(|| format!("127.0.0.1:{port}"))
}

/// Ollama's models share blobs, so only `ollama rm` may remove one.
fn ollama_models(ctx: &ExtraCtx) -> Vec<Extra> {
    // `ollama list` starts the server if none runs; only ask a running one.
    let Some(host) = local_host(ctx.ollama_host).filter(|_| process_is(ctx, &["ollama"])) else {
        return Vec::new();
    };
    let Some(program) = resolve_in(ctx.home, "ollama", ctx.places)
        .into_iter()
        .next()
        .and_then(|p| p.to_str().map(str::to_string))
    else {
        return Vec::new();
    };
    let list = CommandSpec::new(&program, &["list"])
        .with_timeout(Duration::from_secs(10))
        .with_env("OLLAMA_HOST", &host);
    let Some(text) = ctx.runner.query(&list) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let [name, _id, number, unit, ..] = words[..] else {
            continue;
        };
        // `model:tag`: one colon beyond what a package name may hold.
        if !safe_name(&name.replacen(':', "/", 1)) {
            continue;
        }
        let Some(size) = listed_size(number, unit) else {
            continue;
        };
        let mut e = Extra::new(
            SectionKind::AiModels,
            "Ollama",
            name.to_string(),
            ctx.home.join(".ollama/models").join(name),
            "a registry model can be pulled again",
        );
        e.note = Some("models can share data, so less may be freed".into());
        e.kept = true;
        e.warn = Some("cannot be undone: a model you made yourself cannot be pulled again".into());
        e.command = Some((
            format!("ollama:{name}"),
            CommandSpec::new(&program, &["rm", name]).with_env("OLLAMA_HOST", &host),
        ));
        e.measured = Some(Measured {
            size,
            disk: size,
            frees: size,
            mtime: 0,
        });
        out.push(e);
    }
    out
}

/// Downloaded models, one row each.
pub fn ai_models(ctx: &ExtraCtx) -> Vec<Extra> {
    let row = |group: &str, name: String, path: PathBuf| {
        found(
            SectionKind::AiModels,
            group,
            name,
            path,
            "downloaded again by name",
        )
    };
    let mut out = Vec::new();
    for (folder, path) in folders(&ctx.home.join(".cache/huggingface/hub")) {
        let repo = ["models--", "datasets--", "spaces--"]
            .iter()
            .find_map(|prefix| folder.strip_prefix(prefix));
        if let Some(repo) = repo {
            out.push(row("Hugging Face", repo.replace("--", "/"), path));
        }
    }
    let studio_runs = process_is(ctx, &["LM Studio"]);
    for (publisher, dir) in folders(&ctx.home.join(".lmstudio/models")) {
        for (model, path) in folders(&dir) {
            let mut e = row("LM Studio", format!("{publisher}/{model}"), path);
            e.lock = studio_runs.then(|| in_use_text("LM Studio"));
            // It can hold model files you put there yourself.
            e.kept = true;
            out.push(e);
        }
    }
    for (name, path) in entries(&ctx.home.join(".cache/whisper")) {
        if name.ends_with(".pt") {
            out.push(row("Whisper", name, path));
        }
    }
    out.extend(ollama_models(ctx));
    out
}

fn ipsw_files(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    for (name, path) in entries(dir) {
        if path.is_dir() {
            if depth > 0 {
                ipsw_files(&path, depth - 1, out);
            }
        } else if name.to_ascii_lowercase().ends_with(".ipsw") {
            out.push((name, path));
        }
    }
}

/// Device firmware downloaded to update or restore a phone or a TV.
pub fn firmware(ctx: &ExtraCtx) -> Vec<Extra> {
    let itunes = ctx.home.join("Library/iTunes");
    let mut dirs: Vec<PathBuf> = ["iPhone", "iPad", "iPod", "Apple TV"]
        .iter()
        .map(|d| itunes.join(format!("{d} Software Updates")))
        .collect();
    dirs.extend(
        folders(&ctx.home.join("Library/Group Containers"))
            .into_iter()
            .filter(|(name, _)| name.ends_with(".group.com.apple.configurator"))
            .map(|(_, path)| path),
    );
    let mut files = Vec::new();
    for dir in &dirs {
        // Configurator nests its downloads a few folders down.
        ipsw_files(dir, 6, &mut files);
    }
    let mut out: Vec<Extra> = files
        .into_iter()
        .map(|(name, path)| {
            found(
                SectionKind::Tools,
                "Device firmware",
                name,
                path,
                "downloaded again when needed",
            )
        })
        .collect();
    lock_open(ctx, &mut out, &dirs);
    out
}

/// UTM's caches and Tart's image cache; never a virtual machine.
pub fn vm_caches(ctx: &ExtraCtx) -> Vec<Extra> {
    let mut out = Vec::new();
    if !process_is(ctx, &["UTM", "QEMULauncher"]) {
        let container = "Library/Containers/com.utmapp.UTM/Data";
        for dir in [
            "Library/Caches/com.utmapp.UTM".to_string(),
            format!("{container}/Library/Caches"),
            format!("{container}/tmp"),
        ] {
            for (name, path) in entries(&ctx.home.join(dir)) {
                out.push(found(
                    SectionKind::Tools,
                    "UTM caches",
                    name,
                    path,
                    "rebuilt by UTM",
                ));
            }
        }
    }
    let tart = ctx.home.join(".tart/cache");
    if !process_is(ctx, &["tart"]) && fs::symlink_metadata(&tart).is_ok_and(|m| m.is_dir()) {
        out.push(found(
            SectionKind::Tools,
            "Tart",
            "Tart image cache".into(),
            tart,
            "images are pulled again when needed",
        ));
    }
    out
}

/// What Handoff copied between devices.
pub fn clipboard_cache(ctx: &ExtraCtx) -> Vec<Extra> {
    let dir = ctx.home.join(
        "Library/Group Containers/group.com.apple.coreservices.useractivityd/shared-pasteboard",
    );
    entries(&dir)
        .into_iter()
        .map(|(name, path)| {
            let mut e = found(
                SectionKind::Tools,
                "Handoff clipboard",
                name,
                path,
                "filled again as you copy",
            );
            e.kept = true;
            e.note = Some("can hold what you copied".into());
            e
        })
        .collect()
}

/// `name · iOS version · date`, as far as the backup's `Info.plist` says.
fn backup_label(dir: &Path) -> Option<String> {
    let value = plist::Value::from_file(dir.join("Info.plist")).ok()?;
    let dict = value.as_dictionary()?;
    let mut label = vec![dict.get("Device Name")?.as_string()?.to_string()];
    if let Some(version) = dict.get("Product Version").and_then(|v| v.as_string()) {
        label.push(format!("iOS {version}"));
    }
    if let Some(date) = dict.get("Last Backup Date").and_then(|v| v.as_date()) {
        let text = date.to_xml_format();
        label.push(text.split('T').next().unwrap_or(&text).to_string());
    }
    Some(label.join(" · "))
}

/// Local iPhone and iPad backups.
pub fn device_backups(ctx: &ExtraCtx) -> Vec<Extra> {
    folders(
        &ctx.home
            .join("Library/Application Support/MobileSync/Backup"),
    )
    .into_iter()
    .map(|(udid, path)| {
        let name = backup_label(&path).unwrap_or(udid);
        let mut e = found(
            SectionKind::Tools,
            "Device backups",
            name,
            path,
            "not rebuilt: back the device up again",
        );
        e.kept = true;
        e.warn = Some("may be the only backup of this device".into());
        e
    })
    .collect()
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
            places: &Places::only("".as_ref()),
            ollama_host: None,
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
            places: &Places::only("".as_ref()),
            ollama_host: None,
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
        let rows = downloads(&b, &[("lsof", ""), ("hdiutil", "")]);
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
            places: &Places::only("".as_ref()),
            ollama_host: None,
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
        let rows = downloads(&b, &[("lsof", &held), ("hdiutil", "")]);
        assert!(rows[0].lock.is_some() && rows[1].lock.is_none());
        // The check failing locks everything.
        assert!(downloads(&b, &[]).iter().all(|e| e.lock.is_some()));
    }

    #[test]
    fn icloud_is_kept_and_warned() {
        let b = sandbox();
        write(&b.home.join(ICLOUD_DOWNLOADS).join("a.dmg"), b"x");
        let rows = downloads(&b, &[("lsof", ""), ("hdiutil", "")]);
        assert!(rows[0].kept && rows[0].warn.as_deref().unwrap().contains("iCloud"));
    }

    fn with_runner(b: &Box_, running: &[PathBuf], answers: &[(&str, &str)]) -> Vec<Extra> {
        let runner = FakeRunner::new(&[]).answering(answers);
        let bin = b.home.join("bin");
        discover_extras(&ExtraCtx {
            home: &b.home,
            apps_dirs: &[],
            running,
            runner: &runner,
            places: &Places::only(bin.as_os_str()),
            ollama_host: None,
            now: 4_000_000_000,
        })
    }

    fn put(b: &Box_, files: &[&str]) {
        for f in files {
            write(&b.home.join(f), b"data");
        }
    }

    fn program(b: &Box_, name: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = b.home.join("bin").join(name);
        write(&path, b"#!/bin/sh\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn one_row_per_repo_model_and_file() {
        let b = sandbox();
        put(
            &b,
            &[
                ".cache/huggingface/hub/models--Qwen--Q3/blobs/a",
                ".cache/huggingface/hub/datasets--o--d/blobs/a",
                ".cache/huggingface/hub/version.txt",
                ".lmstudio/models/pub/model-a/w.gguf",
                ".cache/whisper/medium.pt",
                ".cache/whisper/readme.txt",
            ],
        );
        let rows = with_runner(&b, &[], &[]);
        assert_eq!(names(&rows), ["o/d", "Qwen/Q3", "pub/model-a", "medium.pt"]);
        assert!(rows.iter().all(|e| e.section == SectionKind::AiModels));
    }

    const OLLAMA: &str = "NAME  ID  SIZE  MODIFIED\n\
        llama3:latest  365c0bd3c000  4.7 GB  2 weeks ago\n\
        hf.co/a/b:Q4   0123456789ab  512 MB  3 days ago\n\
        -rf            0123456789ab  1 GB    now\n\
        a;rm           0123456789ab  1 GB    now\n";

    #[test]
    fn ollama_rows_are_commands_with_listed_sizes_and_hostile_names_dropped() {
        let b = sandbox();
        program(&b, "ollama");
        let server = [PathBuf::from("/opt/homebrew/bin/ollama")];
        let rows = with_runner(&b, &server, &[("ollama list", OLLAMA)]);
        assert!(rows.iter().all(|e| e.kept && e.warn.is_some()));
        assert_eq!(spec_env(&rows[0]), "127.0.0.1:11434");
        assert!(
            with_runner(&b, &[], &[("ollama list", OLLAMA)]).is_empty(),
            "listing must not start the server"
        );
        assert_eq!(names(&rows), ["llama3:latest", "hf.co/a/b:Q4"]);
        let (id, spec) = rows[0].command.clone().unwrap();
        assert_eq!(id, "ollama:llama3:latest");
        assert_eq!(spec.program, b.home.join("bin/ollama").to_str().unwrap());
        assert_eq!(spec.args, ["rm", "llama3:latest"]);
        assert_eq!(rows[0].measured.unwrap().disk, 4_700_000_000);
        assert_eq!(rows[1].measured.unwrap().disk, 512_000_000);
    }

    #[test]
    fn lm_studio_running_locks() {
        let b = sandbox();
        put(&b, &[".lmstudio/models/pub/m/w.gguf"]);
        let exe = PathBuf::from("/Applications/LM Studio.app/Contents/MacOS/LM Studio");
        assert!(with_runner(&b, &[exe], &[])[0].lock.is_some());
        assert!(with_runner(&b, &[], &[])[0].lock.is_none());
    }

    #[test]
    fn firmware_is_listed_and_locked_when_open() {
        let b = sandbox();
        assert!(with_runner(&b, &[], &[]).is_empty());
        put(
            &b,
            &[
                "Library/iTunes/iPhone Software Updates/a.ipsw",
                "Library/iTunes/iPad Software Updates/b.txt",
                "Library/Group Containers/T.group.com.apple.configurator/x/y/c.ipsw",
            ],
        );
        let rows = with_runner(&b, &[], &[("lsof", "")]);
        assert_eq!(names(&rows), ["a.ipsw", "c.ipsw"]);
        assert!(rows.iter().all(|e| e.lock.is_none()));
        assert!(with_runner(&b, &[], &[]).iter().all(|e| e.lock.is_some()));
    }

    #[test]
    fn utm_and_tart_caches_but_never_tart_vms() {
        let b = sandbox();
        put(
            &b,
            &[
                "Library/Caches/com.utmapp.UTM/img/a",
                "Library/Containers/com.utmapp.UTM/Data/tmp/t/a",
                ".tart/cache/OCIs/a",
                ".tart/vms/mine/disk.img",
            ],
        );
        let rows = with_runner(&b, &[], &[]);
        assert_eq!(names(&rows), ["img", "t", "Tart image cache"]);
        assert!(
            rows.iter()
                .all(|e| !e.path.starts_with(b.home.join(".tart/vms")))
        );
        let running = [
            "/A/UTM.app/Contents/MacOS/UTM".into(),
            "/usr/bin/tart".into(),
        ];
        assert!(with_runner(&b, &running, &[]).is_empty());
    }

    #[test]
    fn the_clipboard_cache_is_kept() {
        let b = sandbox();
        put(
            &b,
            &[
                "Library/Group Containers/group.com.apple.coreservices.useractivityd/shared-pasteboard/items/a",
            ],
        );
        let rows = with_runner(&b, &[], &[]);
        assert_eq!(names(&rows), ["items"]);
        assert!(rows[0].kept);
    }

    fn backup(b: &Box_, plist: &str) -> Extra {
        let dir = b
            .home
            .join("Library/Application Support/MobileSync/Backup/0000-ABC");
        write(&dir.join("Info.plist"), plist.as_bytes());
        with_runner(b, &[], &[]).remove(0)
    }

    #[test]
    fn a_backup_is_labelled_kept_and_warned() {
        let b = sandbox();
        let row = backup(
            &b,
            "<plist version=\"1.0\"><dict>\
             <key>Device Name</key><string>Sam's iPhone</string>\
             <key>Product Version</key><string>18.1</string>\
             <key>Last Backup Date</key><date>2025-03-04T10:00:00Z</date>\
             </dict></plist>",
        );
        assert_eq!(row.name, "Sam's iPhone · iOS 18.1 · 2025-03-04");
        assert!(row.kept);
        assert!(row.warn.unwrap().contains("only backup"));
    }

    #[test]
    fn an_unreadable_plist_still_warns() {
        let b = sandbox();
        let row = backup(&b, "not a plist");
        assert_eq!(row.name, "0000-ABC");
        assert!(row.kept && row.warn.is_some());
    }

    fn spec_env(e: &Extra) -> String {
        let (_, spec) = e.command.clone().unwrap();
        spec.env
            .iter()
            .find(|(k, _)| k == "OLLAMA_HOST")
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    #[test]
    fn only_a_local_ollama_server_is_used() {
        assert_eq!(local_host(None).as_deref(), Some("127.0.0.1:11434"));
        assert_eq!(local_host(Some("")).as_deref(), Some("127.0.0.1:11434"));
        assert_eq!(
            local_host(Some("http://localhost:99")).as_deref(),
            Some("127.0.0.1:99")
        );
        assert_eq!(
            local_host(Some("0.0.0.0")).as_deref(),
            Some("127.0.0.1:11434")
        );
        assert_eq!(local_host(Some("gpu-server")), None);
        assert_eq!(local_host(Some("10.0.0.5:11434")), None);
    }

    #[test]
    fn a_mounted_image_is_locked() {
        let b = sandbox();
        let file = b.home.join("Downloads/a.dmg");
        write(&file, b"x");
        let info = format!(
            "framework       : 1\nimage-path      : {}\n",
            file.display()
        );
        let rows = downloads(&b, &[("lsof", ""), ("hdiutil", &info)]);
        assert!(rows[0].lock.is_some());
        let unknown = downloads(&b, &[("lsof", "")]);
        assert!(unknown[0].lock.is_some(), "a failed check locks images");
    }

    #[test]
    fn every_device_on_a_kept_version_is_kept() {
        let b = sandbox();
        for name in [
            "iPhone14,2 17.2 (1)",
            "iPhone15,2 17.2 (1)",
            "iPad8,1 17.2 (1)",
            "iPhone15,2 17.1 (2)",
            "iPhone15,2 16.0 (3)",
        ] {
            let dir = b.home.join("Library/Developer/Xcode/iOS DeviceSupport");
            write(&dir.join(name).join("a"), b"x");
        }
        assert_eq!(
            names(&run(&b, &[], device_support)),
            ["iPhone15,2 16.0 (3)"]
        );
    }

    #[test]
    fn a_version_newer_than_current_is_not_old() {
        let b = sandbox();
        browser(&b, &["1.0.1", "1.0.2", "1.0.3"], "1.0.2");
        assert_eq!(names(&run(&b, &[], old_browser_versions)), ["Chrome 1.0.1"]);
    }
}
