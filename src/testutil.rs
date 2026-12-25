//! Shared helpers for unit tests: a sandbox home and a session over it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::TempDir;

use crate::accounting::Accounting;
use crate::safety::Policy;
use crate::scan::Scanner;
use crate::softdelete::Holding;

/// A scanned sandbox home and a session over it, with no front end.
pub fn session(files: &[&str]) -> (TempDir, PathBuf, crate::session::Session) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    let home = base.join("home");
    for f in files {
        write(&home.join(f), 4096);
    }
    let hold = base.join("hold");
    let scanner = Scanner::new(2);
    let root = scanner.scan_root(&home);
    assert!(
        scanner.wait_idle(Duration::from_secs(120)),
        "scan timed out"
    );
    let policy = Policy::new(&home, &hold);
    let holding = Holding::open(hold).unwrap();
    let mut session =
        crate::session::Session::new(scanner, root, policy, holding, Accounting::new(0));
    // The defaults are the Mac's own apps: walking those (several Xcodes on a CI
    // runner) holds the shared walk pool for minutes and starves other tests.
    session.set_app_roots(vec![base.join("Applications")], base.join("lib"));
    (dir, home, session)
}

#[test]
fn the_sandbox_session_reads_no_real_apps() {
    let (dir, _home, s) = session(&[]);
    let base = dir.path().canonicalize().unwrap();
    assert!(s.apps_roots.iter().all(|r| r.starts_with(&base)));
    assert!(s.apps_lib.starts_with(&base));
}

pub fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
}

/// An APFS clone (`cp -c`) of `from` at `to`. Panics if the volume cannot clone.
pub fn clone_file(from: &Path, to: &Path) {
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    let ok = std::process::Command::new("cp")
        .arg("-c")
        .arg(from)
        .arg(to)
        .status()
        .unwrap()
        .success();
    assert!(ok, "cp -c failed: this test needs an APFS volume");
}
