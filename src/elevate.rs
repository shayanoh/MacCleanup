//! Moving root-owned items into the ToBeDeleted folder through the system's
//! own password prompt. This app never asks for, reads or stores a password:
//! `osascript` shows macOS's dialog, and we only learn whether it succeeded.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;

use crate::catalog::{CommandRunner, CommandSpec, RunControl};
use crate::safety::{Policy, Safety};

/// One item to move with administrator rights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElevatedMove {
    pub from: PathBuf,
    /// The holding slot's payload path (see `Holding::reserve`).
    pub to: PathBuf,
    /// `identity_key(from)` read when the item was booked; the script refuses
    /// to move an object that is not the one the review listed.
    pub key: String,
}

/// Which object a path is right now: device, inode, birth time and type, from
/// `lstat` (never follows a symlink). Not size or mtime: a running helper
/// writing into a folder must not make the item look swapped. The text is the
/// same as `stat -f '%d:%i:%B:%HT'` prints inside the script.
pub fn identity_key(path: &Path) -> Result<String, ElevateError> {
    use std::os::unix::fs::MetadataExt;
    let fail = |e: std::io::Error| ElevateError::Failed(format!("cannot identify {path:?}: {e}"));
    let md = std::fs::symlink_metadata(path).map_err(fail)?;
    let born = md
        .created()
        .map_err(fail)?
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let kind = if md.file_type().is_symlink() {
        "Symbolic Link"
    } else if md.is_dir() {
        "Directory"
    } else if md.is_file() {
        "Regular File"
    } else {
        return Err(ElevateError::Failed(format!(
            "refused {path:?}: not a file, folder or link"
        )));
    };
    Ok(format!("{}:{}:{born}:{kind}", md.dev(), md.ino()))
}

/// The shapes `identity_key` makes; anything else never reaches the script.
fn valid_key(key: &str) -> bool {
    let mut parts = key.split(':');
    let nums = (0..3).all(|_| {
        parts
            .next()
            .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    nums && matches!(
        (parts.next(), parts.next()),
        (Some("Directory" | "Regular File" | "Symbolic Link"), None)
    )
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ElevateError {
    #[error("the password prompt was cancelled")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

/// The seam for the privileged step; tests use a fake.
pub trait Elevator: Send + Sync {
    /// Move every item, then give the moved copies to the current user.
    /// `Ok` means the batch ran; the caller checks each item afterwards.
    fn move_all(&self, moves: &[ElevatedMove]) -> Result<(), ElevateError>;
}

/// Used when no elevation is wanted (plain `DeleteJob::start`).
pub struct NoElevator;

impl Elevator for NoElevator {
    fn move_all(&self, _: &[ElevatedMove]) -> Result<(), ElevateError> {
        Err(ElevateError::Failed(
            "needs administrator rights".to_string(),
        ))
    }
}

/// Can this process write into the folder (`access(W_OK)`)?
pub fn can_write(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `c` is a valid NUL-terminated path for the duration of the call.
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

/// The login name of the current user.
pub fn current_user() -> Option<String> {
    // SAFETY: getpwuid returns static storage or null; copied out at once.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return None;
        }
        Some(
            std::ffi::CStr::from_ptr((*pw).pw_name)
                .to_string_lossy()
                .into_owned(),
        )
    }
}

/// The script is constant. The data arrives as separate `argv` items and is
/// shell-quoted with AppleScript's `quoted form of`, so no name can break out.
const SCRIPT: &str = r#"on run argv
set owner to item 1 of argv
set cmds to {}
repeat with i from 2 to (count of argv) by 3
set f to item i of argv
set t to item (i + 1) of argv
set k to item (i + 2) of argv
set end of cmds to "[ \"$(/usr/bin/stat -f '%d:%i:%B:%HT' " & quoted form of f & ")\" = " & quoted form of k & " ] && /bin/mv -- " & quoted form of f & " " & quoted form of t & " && /usr/sbin/chown -R " & quoted form of owner & " " & quoted form of t
end repeat
set AppleScript's text item delimiters to "; "
do shell script (cmds as text) with administrator privileges
end run"#;

pub struct OsascriptElevator {
    pub runner: Arc<dyn CommandRunner>,
    pub policy: Arc<Policy>,
    /// `<holding>/items`: every destination must be `<items>/<id>/payload`.
    pub items_dir: PathBuf,
}

fn plain_absolute(p: &Path) -> bool {
    p.is_absolute() && !p.components().any(|c| matches!(c, Component::ParentDir))
}

fn safe_user(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

impl OsascriptElevator {
    /// Last look before root is involved. A failure refuses the whole batch.
    fn validate(&self, m: &ElevatedMove) -> Result<(), ElevateError> {
        let bad = |why: &str| ElevateError::Failed(format!("refused {:?}: {why}", m.from));
        if !plain_absolute(&m.from) || !plain_absolute(&m.to) {
            return Err(bad("paths must be absolute without .."));
        }
        if self.policy.classify_real(&m.from) == Safety::Protected {
            return Err(bad("protected"));
        }
        if !valid_key(&m.key) {
            return Err(bad("no identity key"));
        }
        let ok_to = m.to.parent().and_then(Path::parent) == Some(self.items_dir.as_path())
            && m.to.file_name().is_some_and(|n| n == "payload");
        if !ok_to {
            return Err(bad("destination is not a holding slot"));
        }
        Ok(())
    }
}

impl Elevator for OsascriptElevator {
    fn move_all(&self, moves: &[ElevatedMove]) -> Result<(), ElevateError> {
        if moves.is_empty() {
            return Ok(());
        }
        // Use the real location of the item's folder: a symlink swapped in
        // after the check must not redirect the privileged move.
        let mut resolved = Vec::with_capacity(moves.len());
        for m in moves {
            let name = m.from.file_name();
            let parent = m.from.parent().and_then(|p| p.canonicalize().ok());
            let (Some(parent), Some(name)) = (parent, name) else {
                return Err(ElevateError::Failed(format!(
                    "refused {:?}: its folder cannot be resolved",
                    m.from
                )));
            };
            resolved.push(ElevatedMove {
                from: parent.join(name),
                to: m.to.clone(),
                key: m.key.clone(),
            });
        }
        let moves = &resolved[..];
        for m in moves {
            self.validate(m)?;
        }
        let user = current_user()
            .filter(|u| safe_user(u))
            .ok_or_else(|| ElevateError::Failed("cannot tell who is logged in".to_string()))?;
        let mut args: Vec<String> = vec!["-e".into(), SCRIPT.into(), user];
        for m in moves {
            args.push(m.from.to_string_lossy().into_owned());
            args.push(m.to.to_string_lossy().into_owned());
            args.push(m.key.clone());
        }
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        // The user may take a while to type the password.
        let spec =
            CommandSpec::new("/usr/bin/osascript", &refs).with_timeout(Duration::from_secs(600));
        let res = self.runner.run(&spec, &RunControl::new());
        if res.ok {
            Ok(())
        } else if res.cancelled
            || res.output_tail.contains("-128")
            || res.output_tail.to_lowercase().contains("user canceled")
        {
            Err(ElevateError::Cancelled)
        } else {
            Err(ElevateError::Failed(res.output_tail))
        }
    }
}

#[cfg(test)]
pub use fake::FakeElevator;

#[cfg(test)]
mod fake {
    use super::*;
    use std::sync::Mutex;

    /// Does the moves itself (as the test user) and records each batch.
    pub struct FakeElevator {
        pub batches: Mutex<Vec<Vec<ElevatedMove>>>,
        pub result: Mutex<Result<(), ElevateError>>,
        pub really_move: bool,
        /// Runs once at the start of `move_all` (a test swaps an item here,
        /// after it was booked and before "the password was typed").
        pub before: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl FakeElevator {
        pub fn moving() -> FakeElevator {
            FakeElevator {
                batches: Mutex::new(Vec::new()),
                result: Mutex::new(Ok(())),
                really_move: true,
                before: Mutex::new(None),
            }
        }

        pub fn failing(e: ElevateError) -> FakeElevator {
            FakeElevator {
                batches: Mutex::new(Vec::new()),
                result: Mutex::new(Err(e)),
                really_move: false,
                before: Mutex::new(None),
            }
        }
    }

    impl Elevator for FakeElevator {
        fn move_all(&self, moves: &[ElevatedMove]) -> Result<(), ElevateError> {
            if let Some(f) = self.before.lock().unwrap().take() {
                f();
            }
            self.batches.lock().unwrap().push(moves.to_vec());
            let r = self.result.lock().unwrap().clone();
            if r.is_ok() && self.really_move {
                for m in moves {
                    // Like the script: an object that is not the booked one stays.
                    if identity_key(&m.from).ok().as_deref() != Some(m.key.as_str()) {
                        continue;
                    }
                    // Act like root: the parent folder is not writable for us.
                    use std::os::unix::fs::PermissionsExt;
                    if let Some(parent) = m.from.parent() {
                        let _ = std::fs::set_permissions(
                            parent,
                            std::fs::Permissions::from_mode(0o755),
                        );
                    }
                    std::fs::rename(&m.from, &m.to)
                        .map_err(|e| ElevateError::Failed(e.to_string()))?;
                }
            }
            r
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    fn elevator(runner: Arc<FakeRunner>) -> (tempfile::TempDir, OsascriptElevator, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let base = d.path().canonicalize().unwrap();
        let home = base.join("home");
        let hold = base.join("hold");
        std::fs::create_dir_all(home.join("x")).unwrap();
        std::fs::create_dir_all(hold.join("items/1")).unwrap();
        let policy = Policy::new(&home, &hold);
        policy.allow_outside(vec!["/Applications".into()]);
        let e = OsascriptElevator {
            runner,
            policy: Arc::new(policy),
            items_dir: hold.join("items"),
        };
        (d, e, base)
    }

    #[test]
    fn identity_key_is_stable_for_same_object() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        std::fs::write(&f, "x").unwrap();
        let k = identity_key(&f).unwrap();
        assert_eq!(k, identity_key(&f).unwrap());
        assert!(k.ends_with(":Regular File"), "{k}");
    }

    #[test]
    fn identity_key_differs_for_swapped_symlink() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("app");
        std::fs::create_dir(&dir).unwrap();
        let before = identity_key(&dir).unwrap();
        let moved = d.path().join("app-real");
        std::fs::rename(&dir, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &dir).unwrap();
        let after = identity_key(&dir).unwrap();
        assert_ne!(before, after);
        assert!(after.ends_with(":Symbolic Link"), "{after}");
    }

    #[test]
    fn identity_key_ignores_contents_changes() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("app");
        std::fs::create_dir(&dir).unwrap();
        let before = identity_key(&dir).unwrap();
        std::fs::write(dir.join("log"), "a running helper wrote this").unwrap();
        assert_eq!(before, identity_key(&dir).unwrap());
    }

    #[test]
    fn identity_key_of_a_missing_path_is_an_error() {
        assert!(identity_key(Path::new("/nonexistent/nowhere")).is_err());
    }

    #[test]
    fn script_checks_key_before_mv() {
        let guard = SCRIPT
            .find("stat -f '%d:%i:%B:%HT'")
            .expect("guard in script");
        let mv = SCRIPT.find("/bin/mv").unwrap();
        assert!(guard < mv, "the identity check must come before the move");
    }

    #[test]
    fn argv_carries_the_key_after_each_pair() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let weird = PathBuf::from("/Applications/-n It's\nApp.app");
        let m = ElevatedMove {
            from: weird,
            to: base.join("hold/items/1/payload"),
            key: "16777223:42:1700000000:Directory".into(),
        };
        e.move_all(std::slice::from_ref(&m)).unwrap();
        let args = &runner.calls()[0].args;
        // -e SCRIPT user from to key
        assert_eq!(args.len(), 6);
        assert_eq!(args[5], m.key);
    }

    #[test]
    fn a_malformed_key_is_refused_before_the_prompt() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        for key in [
            "",
            "1:2:3",
            "a:b:c:Directory",
            "1:2:3:Directory\n; rm -rf /",
        ] {
            let m = ElevatedMove {
                from: "/Applications/Foo.app".into(),
                to: base.join("hold/items/1/payload"),
                key: key.into(),
            };
            assert!(e.move_all(&[m]).is_err(), "{key:?}");
        }
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn script_receives_paths_as_argv() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let weird = PathBuf::from("/Applications/It's \"a\" $(rm -rf ~) `x`\nApp.app");
        let m = ElevatedMove {
            from: weird.clone(),
            to: base.join("hold/items/1/payload"),
            key: "1:2:3:Directory".into(),
        };
        e.move_all(std::slice::from_ref(&m)).unwrap();
        let call = &runner.calls()[0];
        assert_eq!(call.program, "/usr/bin/osascript");
        assert!(call.args.contains(&weird.to_string_lossy().into_owned()));
        assert!(call.args.contains(&m.to.to_string_lossy().into_owned()));
        // The script text is constant and does not contain the data.
        let script = &call.args[1];
        assert!(!script.contains("rm -rf") && !script.contains("Applications"));
        assert!(script.contains("with administrator privileges"));
        assert!(script.contains("quoted form of"));
    }

    #[test]
    fn revalidation_refuses_protected_or_relative_paths() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let to = base.join("hold/items/1/payload");
        for from in [
            "relative/Foo.app",
            "/Applications/Safari.app",
            "/etc/hosts",
            "/Applications/../etc/hosts",
        ] {
            let m = ElevatedMove {
                from: from.into(),
                to: to.clone(),
                key: "1:2:3:Directory".into(),
            };
            assert!(e.move_all(&[m]).is_err(), "{from}");
        }
        let bad_to = ElevatedMove {
            from: "/Applications/Foo.app".into(),
            to: "/tmp/elsewhere".into(),
            key: "1:2:3:Directory".into(),
        };
        assert!(e.move_all(&[bad_to]).is_err());
        assert!(runner.calls().is_empty(), "nothing reached osascript");
    }

    /// A runner whose every command fails with this text.
    struct Failing(&'static str);

    impl CommandRunner for Failing {
        fn run(&self, _: &CommandSpec, _: &RunControl) -> crate::catalog::CommandResult {
            crate::catalog::CommandResult {
                ok: false,
                cancelled: false,
                output_tail: self.0.to_string(),
            }
        }
        fn query(&self, _: &CommandSpec) -> Option<String> {
            None
        }
        fn available(&self, _: &str) -> bool {
            true
        }
    }

    #[test]
    fn cancel_maps_to_cancelled_and_other_errors_to_failed() {
        for (text, want) in [
            (
                "execution error: User canceled. (-128)",
                ElevateError::Cancelled,
            ),
            (
                "mv: Permission denied",
                ElevateError::Failed("mv: Permission denied".into()),
            ),
        ] {
            let (_d, mut e, base) = elevator(Arc::new(FakeRunner::new(&[])));
            e.runner = Arc::new(Failing(text));
            let m = ElevatedMove {
                from: "/Applications/Foo.app".into(),
                to: base.join("hold/items/1/payload"),
                key: "1:2:3:Directory".into(),
            };
            assert_eq!(e.move_all(&[m]), Err(want));
        }
    }
}
