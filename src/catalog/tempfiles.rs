//! Temporary files, per-user caches and logs outside the home folder (and the
//! logs inside it): which entries to offer, and which of them are in use.
//!
//! Only entries the current user owns, in a folder the user can write, are
//! listed, so nothing here ever needs a password. Open files are asked once
//! with `lsof` (`catalog/openfiles.rs`); a failed check locks everything.

use std::collections::HashMap;
use std::ffi::c_int;
use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::command::CommandRunner;
use super::openfiles::read_open_files;
use crate::scan::Row;

/// An entry changed within this many seconds counts as being written: bulk
/// marks leave it alone.
pub const RECENT_SECS: i64 = 24 * 3600;

/// Shown when `lsof` could not answer: nothing is offered as free to move.
pub const CHECK_FAILED: &str = "could not check which files are open";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TempKind {
    Temp,
    Logs,
}

/// A folder whose direct children are offered.
#[derive(Clone, Debug)]
pub struct TempRoot {
    pub path: PathBuf,
    pub kind: TempKind,
    pub label: String,
}

/// One child of a root, with what the discovery learned about it.
#[derive(Clone, Debug)]
pub struct TempEntry {
    pub path: PathBuf,
    pub kind: TempKind,
    pub root_label: String,
    /// Apple's own data, rebuilt on demand: marked only by hand. The text
    /// says what to expect.
    pub hand_only: Option<&'static str>,
    /// Why it cannot be marked now: `in use by <program>`.
    pub locked: Option<String>,
}

#[derive(Clone, Default)]
pub struct TempInput {
    pub entries: Vec<TempEntry>,
    /// Sizes measured by the first list build, kept until the folders are
    /// read again (`r`): a list build runs every half second during a scan
    /// and must not walk thousands of entries each time.
    pub measured: Arc<Mutex<HashMap<PathBuf, Row>>>,
}

impl TempInput {
    pub fn new(entries: Vec<TempEntry>) -> TempInput {
        TempInput {
            entries,
            measured: Arc::default(),
        }
    }
}

/// A path from `confstr` (`_CS_DARWIN_USER_*_DIR`), resolved.
fn confstr_path(name: c_int) -> Option<PathBuf> {
    let mut buf = [0u8; 1024];
    // SAFETY: `buf` is valid for `buf.len()` bytes for the call.
    let n = unsafe { libc::confstr(name, buf.as_mut_ptr().cast(), buf.len()) };
    if n == 0 || n > buf.len() {
        return None;
    }
    let text = std::str::from_utf8(&buf[..n - 1]).ok()?;
    PathBuf::from(text.trim_end_matches('/'))
        .canonicalize()
        .ok()
}

/// The folders this feature looks in. Found, not typed: the per-user ones
/// differ for every user.
pub fn temp_roots(home: &Path) -> Vec<TempRoot> {
    let mut roots = vec![TempRoot {
        path: PathBuf::from("/private/tmp"),
        kind: TempKind::Temp,
        label: "/private/tmp".into(),
    }];
    if let Some(path) = confstr_path(libc::_CS_DARWIN_USER_TEMP_DIR) {
        roots.push(TempRoot {
            path,
            kind: TempKind::Temp,
            label: "Temporary folder".into(),
        });
    }
    roots.push(TempRoot {
        path: PathBuf::from("/private/var/tmp"),
        kind: TempKind::Temp,
        label: "/private/var/tmp".into(),
    });
    if let Some(path) = confstr_path(libc::_CS_DARWIN_USER_CACHE_DIR) {
        roots.push(TempRoot {
            path,
            kind: TempKind::Temp,
            label: "Per-user caches".into(),
        });
    }
    let logs = home.join("Library/Logs");
    roots.push(TempRoot {
        path: logs.join("DiagnosticReports"),
        kind: TempKind::Logs,
        label: "Crash reports".into(),
    });
    roots.push(TempRoot {
        path: logs,
        kind: TempKind::Logs,
        label: "~/Library/Logs".into(),
    });
    roots.push(TempRoot {
        path: PathBuf::from("/Library/Logs/DiagnosticReports"),
        kind: TempKind::Logs,
        label: "System crash reports".into(),
    });
    roots.retain(|r| r.path.is_dir());
    roots
}

/// What a row says when a program has it open.
pub fn in_use_text(who: &str) -> String {
    format!(
        "in use by {}",
        if who.is_empty() { "a program" } else { who }
    )
}

/// The filter: may this child be offered at all? Not a symlink, socket,
/// FIFO or device (tmux, ssh-agent and Postgres sockets live here); owned by
/// the user; not a pid or lock file; not a simulator's live state (the
/// Runtimes page owns that).
pub fn offer(name: &str, md: &Metadata, uid: u32) -> bool {
    let ft = md.file_type();
    if !(ft.is_dir() || ft.is_file()) || md.uid() != uid {
        return false;
    }
    if [".pid", ".lock", ".sock"].iter().any(|s| name.ends_with(s)) {
        return false;
    }
    !name.starts_with("com.apple.CoreSimulator.")
}

/// Does this folder directly hold a socket or a FIFO? Such a folder is a
/// program's rendezvous point (`com.apple.launchd.*` holds the ssh-agent and
/// XQuartz sockets, tmux keeps its socket in `tmux-<uid>`): removing it cuts
/// a running program off.
pub fn holds_socket(dir: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.flatten()
            .any(|e| e.file_type().is_ok_and(|t| t.is_socket() || t.is_fifo()))
    })
}

/// Apple's data that is rebuilt on demand: listed, never bulk-marked.
pub fn hand_only_note(name: &str) -> Option<&'static str> {
    if name.starts_with("com.apple.") {
        Some("Apple's own cache: rebuilt on demand, the first start is slower")
    } else if name == "SpeechModelCache" {
        Some("Apple's speech models: downloaded again when needed")
    } else {
        None
    }
}

/// List the entries of every root and ask once which are open.
pub fn discover_temp(roots: &[TempRoot], runner: &dyn CommandRunner, uid: u32) -> TempInput {
    let root_paths: Vec<PathBuf> = roots.iter().map(|r| r.path.clone()).collect();
    let open = read_open_files(runner, &root_paths);
    let mut entries = Vec::new();
    for root in roots {
        if !crate::elevate::can_write(&root.path) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&root.path) else {
            continue;
        };
        let mut children: Vec<_> = rd.flatten().collect();
        children.sort_by_key(|e| e.file_name());
        for e in children {
            let path = e.path();
            // A root that is also a child of another root (the crash reports
            // inside ~/Library/Logs) is listed under its own name.
            if root_paths.contains(&path) {
                continue;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(md) = path.symlink_metadata() else {
                continue;
            };
            if !offer(&name, &md, uid) || (md.is_dir() && holds_socket(&path)) {
                continue;
            }
            let locked = match &open {
                None => Some(CHECK_FAILED.to_string()),
                Some(open) => open.holder_of(&path).map(|who| in_use_text(&who)),
            };
            entries.push(TempEntry {
                hand_only: hand_only_note(&name),
                path,
                kind: root.kind,
                root_label: root.label.clone(),
                locked,
            });
        }
    }
    TempInput::new(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn uid() -> u32 {
        // SAFETY: getuid has no preconditions.
        unsafe { libc::getuid() }
    }

    fn root(dir: &Path, kind: TempKind) -> TempRoot {
        TempRoot {
            path: dir.to_path_buf(),
            kind,
            label: "test root".into(),
        }
    }

    fn md(p: &Path) -> Metadata {
        p.symlink_metadata().unwrap()
    }

    #[test]
    fn offer_drops_symlinks_sockets_pid_lock_files_and_foreign_owners() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        fs::write(d.join("ok.txt"), "x").unwrap();
        fs::create_dir(d.join("okdir")).unwrap();
        std::os::unix::fs::symlink("/etc", d.join("link")).unwrap();
        let _sock = std::os::unix::net::UnixListener::bind(d.join("s")).unwrap();
        for f in ["a.pid", "a.lock", "a.sock"] {
            fs::write(d.join(f), "").unwrap();
        }
        assert!(offer("ok.txt", &md(&d.join("ok.txt")), uid()));
        assert!(offer("okdir", &md(&d.join("okdir")), uid()));
        assert!(!offer("link", &md(&d.join("link")), uid()), "symlink");
        assert!(!offer("s", &md(&d.join("s")), uid()), "socket");
        for f in ["a.pid", "a.lock", "a.sock"] {
            assert!(!offer(f, &md(&d.join(f)), uid()), "{f}");
        }
        assert!(
            !offer("ok.txt", &md(&d.join("ok.txt")), uid() + 1),
            "someone else's"
        );
    }

    #[test]
    fn a_folder_holding_a_socket_is_not_offered() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        fs::create_dir(base.join("com.apple.launchd.X")).unwrap();
        let _sock =
            std::os::unix::net::UnixListener::bind(base.join("com.apple.launchd.X/s")).unwrap();
        fs::create_dir(base.join("plain")).unwrap();
        fs::write(base.join("plain/f"), "x").unwrap();
        let runner = FakeRunner::new(&[]).answering(&[("lsof", "")]);
        let got = discover_temp(&[root(&base, TempKind::Temp)], &runner, uid());
        let names: Vec<_> = got
            .entries
            .iter()
            .map(|e| e.path.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["plain"]);
    }

    #[test]
    fn offer_drops_core_simulator_state() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("com.apple.CoreSimulator.SimDevice.ABC");
        fs::create_dir(&p).unwrap();
        assert!(!offer(
            "com.apple.CoreSimulator.SimDevice.ABC",
            &md(&p),
            uid()
        ));
    }

    #[test]
    fn discover_skips_a_root_the_user_cannot_write() {
        let t = tempfile::tempdir().unwrap();
        let ro = t.path().join("ro");
        fs::create_dir(&ro).unwrap();
        fs::write(ro.join("f"), "x").unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
        let runner = FakeRunner::new(&[]).answering(&[("lsof", "")]);
        let got = discover_temp(&[root(&ro, TempKind::Temp)], &runner, uid());
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(got.entries.is_empty());
    }

    #[test]
    fn discover_locks_an_entry_with_an_open_file_and_names_the_process() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        fs::create_dir_all(base.join("busy")).unwrap();
        fs::write(base.join("busy/log"), "x").unwrap();
        fs::write(base.join("idle"), "x").unwrap();
        let answer = format!("p9\ncSafari\nn{}\n", base.join("busy/log").display());
        let runner = FakeRunner::new(&[]).answering(&[("lsof", &answer)]);
        let got = discover_temp(&[root(&base, TempKind::Logs)], &runner, uid());
        let find = |n: &str| got.entries.iter().find(|e| e.path.ends_with(n)).unwrap();
        assert_eq!(find("busy").locked.as_deref(), Some("in use by Safari"));
        assert_eq!(find("idle").locked, None);
        assert_eq!(find("idle").kind, TempKind::Logs);
    }

    #[test]
    fn a_failed_lsof_locks_every_entry() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("a"), "x").unwrap();
        let runner = FakeRunner::new(&[]);
        let got = discover_temp(&[root(t.path(), TempKind::Temp)], &runner, uid());
        assert_eq!(got.entries.len(), 1);
        assert_eq!(got.entries[0].locked.as_deref(), Some(CHECK_FAILED));
    }

    #[test]
    fn apple_and_speech_model_entries_are_hand_only() {
        assert!(hand_only_note("com.apple.quicklook.ThumbnailsAgent").is_some());
        assert!(hand_only_note("SpeechModelCache").is_some());
        assert!(hand_only_note("clang").is_none());
        assert!(hand_only_note("node-compile-cache").is_none());
    }

    #[test]
    fn a_root_inside_another_root_is_not_also_an_entry() {
        let t = tempfile::tempdir().unwrap();
        let logs = t.path().canonicalize().unwrap();
        fs::create_dir(logs.join("DiagnosticReports")).unwrap();
        fs::write(logs.join("DiagnosticReports/crash.ips"), "x").unwrap();
        fs::write(logs.join("app.log"), "x").unwrap();
        let runner = FakeRunner::new(&[]).answering(&[("lsof", "")]);
        let roots = [
            root(&logs, TempKind::Logs),
            root(&logs.join("DiagnosticReports"), TempKind::Logs),
        ];
        let got = discover_temp(&roots, &runner, uid());
        let names: Vec<_> = got
            .entries
            .iter()
            .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["app.log", "crash.ips"]);
    }

    #[test]
    fn temp_roots_has_the_cache_and_temp_folders_and_not_the_siblings() {
        let home = tempfile::tempdir().unwrap();
        let roots = temp_roots(home.path());
        let labels: Vec<_> = roots.iter().map(|r| r.label.as_str()).collect();
        assert!(labels.contains(&"/private/tmp"));
        for r in &roots {
            let last = r.path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(last != "0" && last != "X", "{}", r.path.display());
        }
    }

    /// Read-only report on this machine: `cargo test real_temp_report --
    /// --ignored --nocapture`.
    #[test]
    #[ignore = "reads the real temporary folders and runs lsof"]
    fn real_temp_report() {
        use crate::catalog::command::SystemRunner;
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let roots = temp_roots(&home);
        for r in &roots {
            println!("root {:<22} {}", r.label, r.path.display());
        }
        let started = std::time::Instant::now();
        // SAFETY: getuid has no preconditions.
        let got = discover_temp(&roots, &SystemRunner, unsafe { libc::getuid() });
        println!("{} entries in {:?}", got.entries.len(), started.elapsed());
        for e in &got.entries {
            if e.locked.is_some() || e.hand_only.is_some() {
                println!(
                    "  {:<22} {:<40} locked={:?} hand_only={}",
                    e.root_label,
                    e.path.file_name().unwrap().to_string_lossy(),
                    e.locked,
                    e.hand_only.is_some()
                );
            }
        }
    }
}
