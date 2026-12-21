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

/// One step of the batch behind the password prompt. The set is fixed; the
/// script ignores any other word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElevatedOp {
    /// `launchctl bootout system/<label>`: stop a launch daemon first.
    Bootout { target: String },
    /// Move an item into its holding slot, then give the copy to the user.
    Mv(ElevatedMove),
    /// Restore: move a slot's payload back and give it `uid:gid`.
    Put {
        from: PathBuf,
        to: PathBuf,
        uid: u32,
        gid: u32,
    },
    /// `<program> uninstall <name>` as root (MacPorts).
    Run { program: PathBuf, name: String },
}

/// The seam for the privileged step; tests use a fake.
pub trait Elevator: Send + Sync {
    /// Run every op in order behind one prompt. `Ok` means the batch ran;
    /// the caller checks the filesystem for each item afterwards.
    fn run_batch(&self, ops: &[ElevatedOp]) -> Result<(), ElevateError>;

    /// Move every item, then give the moved copies to the current user.
    fn move_all(&self, moves: &[ElevatedMove]) -> Result<(), ElevateError> {
        let ops: Vec<ElevatedOp> = moves.iter().cloned().map(ElevatedOp::Mv).collect();
        self.run_batch(&ops)
    }

    /// Where launch daemons live (tests point this at a sandbox).
    fn daemons_dir(&self) -> PathBuf {
        PathBuf::from("/Library/LaunchDaemons")
    }

    /// Called before an item is moved: stop it when it is a launch agent
    /// (no root needed). Never fails the move.
    fn stop_agent(&self, _item: &Path) {}
}

/// Used when no elevation is wanted (plain `DeleteJob::start`).
pub struct NoElevator;

impl Elevator for NoElevator {
    fn run_batch(&self, _: &[ElevatedOp]) -> Result<(), ElevateError> {
        Err(ElevateError::Failed(
            "needs administrator rights".to_string(),
        ))
    }
}

fn safe_label(l: &str) -> bool {
    !l.is_empty()
        && l.len() <= 200
        && !l.starts_with('-')
        && l.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// The `Label` of a launch plist, read as data (never run). A symlink, a
/// file over 1 MiB, anything that is not a plist or a label with odd
/// characters gives `None`.
pub fn daemon_label(plist: &Path) -> Option<String> {
    let md = std::fs::symlink_metadata(plist).ok()?;
    if !md.is_file() || md.len() > 1 << 20 {
        return None;
    }
    let value = plist::Value::from_file(plist).ok()?;
    let label = value.as_dictionary()?.get("Label")?.as_string()?;
    safe_label(label).then(|| label.to_string())
}

/// The `Bootout` for an item that is a launch plist directly inside
/// `daemons_dir`; `None` for anything else (agents need no root).
pub fn bootout_op(item: &Path, daemons_dir: &Path) -> Option<ElevatedOp> {
    if item.parent()? != daemons_dir || item.extension()? != "plist" {
        return None;
    }
    Some(ElevatedOp::Bootout {
        target: format!("system/{}", daemon_label(item)?),
    })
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

/// The script is constant. The data arrives as separate `argv` items (four
/// per record: op, a, b, key) and is shell-quoted with AppleScript's
/// `quoted form of`, so no name can break out. A word that is not one of the
/// four ops does nothing. `L` is set by a `bootout` whose daemon is still
/// loaded; the next `mv` then leaves its item.
const SCRIPT: &str = r#"on run argv
set owner to item 1 of argv
set cmds to {}
repeat with i from 2 to (count of argv) by 4
set op to item i of argv
set a to item (i + 1) of argv
set b to item (i + 2) of argv
set k to item (i + 3) of argv
if op is "bootout" then
set end of cmds to "/bin/launchctl bootout " & quoted form of a & " >/dev/null 2>&1; if /bin/launchctl print " & quoted form of a & " >/dev/null 2>&1; then L=1; else L=0; fi"
else if op is "mv" then
set end of cmds to "[ \"${L:-0}\" = 0 ] && [ \"$(/usr/bin/stat -f '%d:%i:%B:%HT' " & quoted form of a & ")\" = " & quoted form of k & " ] && /bin/mv -- " & quoted form of a & " " & quoted form of b & " && /usr/sbin/chown -R " & quoted form of owner & " " & quoted form of b & "; L=0"
else if op is "put" then
set end of cmds to "[ ! -e " & quoted form of b & " ] && [ ! -L " & quoted form of b & " ] && /bin/mv -- " & quoted form of a & " " & quoted form of b & " && /usr/sbin/chown -R " & quoted form of k & " " & quoted form of b
else if op is "run" then
set end of cmds to quoted form of a & " uninstall " & quoted form of b
end if
end repeat
set AppleScript's text item delimiters to "; "
do shell script (cmds as text) with administrator privileges
end run"#;

pub struct OsascriptElevator {
    pub runner: Arc<dyn CommandRunner>,
    pub policy: Arc<Policy>,
    /// `<holding>/items`: every destination must be `<items>/<id>/payload`.
    pub items_dir: PathBuf,
    /// The only programs a `Run` may start (resolved by the app manager
    /// lookup); empty refuses every `Run`.
    pub run_programs: Vec<PathBuf>,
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
    fn is_slot_payload(&self, p: &Path) -> bool {
        p.parent().and_then(Path::parent) == Some(self.items_dir.as_path())
            && p.file_name().is_some_and(|n| n == "payload")
    }

    /// The folder of an item resolved to its real location: a symlink swapped
    /// in after the check must not redirect the privileged move.
    fn resolved(p: &Path) -> Result<PathBuf, ElevateError> {
        let parent = p.parent().and_then(|d| d.canonicalize().ok());
        match (parent, p.file_name()) {
            (Some(parent), Some(name)) => Ok(parent.join(name)),
            _ => Err(ElevateError::Failed(format!(
                "refused {p:?}: its folder cannot be resolved"
            ))),
        }
    }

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
        if !self.is_slot_payload(&m.to) {
            return Err(bad("destination is not a holding slot"));
        }
        Ok(())
    }

    /// Check one op and return it in the form that goes to the script (paths
    /// resolved).
    fn checked(&self, op: &ElevatedOp) -> Result<ElevatedOp, ElevateError> {
        match op {
            ElevatedOp::Bootout { target } => {
                let ok = target.strip_prefix("system/").is_some_and(safe_label);
                if !ok {
                    return Err(ElevateError::Failed(format!("refused bootout {target:?}")));
                }
                Ok(op.clone())
            }
            ElevatedOp::Mv(m) => {
                let m = ElevatedMove {
                    from: Self::resolved(&m.from)?,
                    ..m.clone()
                };
                self.validate(&m)?;
                Ok(ElevatedOp::Mv(m))
            }
            ElevatedOp::Put { from, to, uid, gid } => {
                let bad =
                    |why: &str| ElevateError::Failed(format!("refused restore {to:?}: {why}"));
                if !plain_absolute(from) || !plain_absolute(to) {
                    return Err(bad("paths must be absolute without .."));
                }
                if !self.is_slot_payload(from) {
                    return Err(bad("source is not a holding slot"));
                }
                // A folder on the way that is a link would send root's move
                // somewhere else.
                if to.parent().and_then(|d| d.canonicalize().ok()).as_deref() != to.parent() {
                    return Err(bad("its folder is a link or does not exist"));
                }
                let to = Self::resolved(to)?;
                // The place it came from was allowed when it was moved; now
                // only Apple's and the system's stay out (nothing has found
                // the app again after a restart). Inside home, the usual rules.
                let refused = if to.starts_with(self.policy.home()) {
                    self.policy.classify_real(&to) == Safety::Protected
                } else {
                    crate::catalog::apppolicy::is_apple_path(&to)
                };
                if refused {
                    return Err(bad("protected"));
                }
                Ok(ElevatedOp::Put {
                    from: from.clone(),
                    to,
                    uid: *uid,
                    gid: *gid,
                })
            }
            ElevatedOp::Run { program, name } => {
                let bad = |why: &str| ElevateError::Failed(format!("refused {program:?}: {why}"));
                let plain_file = std::fs::symlink_metadata(program)
                    .map(|m| m.file_type().is_file())
                    .unwrap_or(false);
                if !self.run_programs.contains(program) || !plain_file {
                    return Err(bad("not a program the manager lookup found"));
                }
                if !crate::catalog::runtimes::safe_name(name) || name.contains('/') {
                    return Err(bad("unsafe package name"));
                }
                Ok(op.clone())
            }
        }
    }
}

impl Elevator for OsascriptElevator {
    fn run_batch(&self, ops: &[ElevatedOp]) -> Result<(), ElevateError> {
        if ops.is_empty() {
            return Ok(());
        }
        let ops = ops
            .iter()
            .map(|op| self.checked(op))
            .collect::<Result<Vec<_>, _>>()?;
        let user = current_user()
            .filter(|u| safe_user(u))
            .ok_or_else(|| ElevateError::Failed("cannot tell who is logged in".to_string()))?;
        let mut args: Vec<String> = vec!["-e".into(), SCRIPT.into(), user];
        let text = |p: &Path| p.to_string_lossy().into_owned();
        for op in &ops {
            let record: [String; 4] = match op {
                ElevatedOp::Bootout { target } => [
                    "bootout".into(),
                    target.clone(),
                    String::new(),
                    String::new(),
                ],
                ElevatedOp::Mv(m) => ["mv".into(), text(&m.from), text(&m.to), m.key.clone()],
                ElevatedOp::Put { from, to, uid, gid } => {
                    ["put".into(), text(from), text(to), format!("{uid}:{gid}")]
                }
                ElevatedOp::Run { program, name } => {
                    ["run".into(), text(program), name.clone(), String::new()]
                }
            };
            args.extend(record);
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

    fn stop_agent(&self, item: &Path) {
        let Some(dir) = item.parent() else { return };
        let agent_dirs = [
            self.policy.home().join("Library/LaunchAgents"),
            PathBuf::from("/Library/LaunchAgents"),
        ];
        if !agent_dirs.iter().any(|d| d == dir) || item.extension().is_none_or(|e| e != "plist") {
            return;
        }
        let Some(label) = daemon_label(item) else {
            return;
        };
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { libc::getuid() };
        let target = format!("gui/{uid}/{label}");
        // A failure (not loaded, no GUI session) never stops the move.
        let spec = CommandSpec::new("/bin/launchctl", &["bootout", &target])
            .with_timeout(Duration::from_secs(20));
        let _ = self.runner.run(&spec, &RunControl::new());
    }
}

#[cfg(test)]
pub use fake::FakeElevator;

#[cfg(test)]
mod fake {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Does the moves itself (as the test user) and records each batch.
    pub struct FakeElevator {
        pub batches: Mutex<Vec<Vec<ElevatedOp>>>,
        pub result: Mutex<Result<(), ElevateError>>,
        pub really_move: bool,
        /// Runs once at the start of `run_batch` (a test swaps an item here,
        /// after it was booked and before "the password was typed").
        pub before: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        /// Runs once after the moves (an updater recreating the original).
        pub after: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        pub daemons: Mutex<PathBuf>,
        /// A daemon whose `bootout` did not stop it: its `Mv` is skipped.
        pub still_loaded: AtomicBool,
        /// Every path `stop_agent` was asked about.
        pub stopped: Mutex<Vec<PathBuf>>,
    }

    impl FakeElevator {
        fn with(result: Result<(), ElevateError>, really_move: bool) -> FakeElevator {
            FakeElevator {
                batches: Mutex::new(Vec::new()),
                result: Mutex::new(result),
                really_move,
                before: Mutex::new(None),
                after: Mutex::new(None),
                daemons: Mutex::new(PathBuf::from("/Library/LaunchDaemons")),
                still_loaded: AtomicBool::new(false),
                stopped: Mutex::new(Vec::new()),
            }
        }

        pub fn moving() -> FakeElevator {
            FakeElevator::with(Ok(()), true)
        }

        pub fn failing(e: ElevateError) -> FakeElevator {
            FakeElevator::with(Err(e), false)
        }
    }

    impl Elevator for FakeElevator {
        fn run_batch(&self, ops: &[ElevatedOp]) -> Result<(), ElevateError> {
            if let Some(f) = self.before.lock().unwrap().take() {
                f();
            }
            self.batches.lock().unwrap().push(ops.to_vec());
            let r = self.result.lock().unwrap().clone();
            if r.is_ok() && self.really_move {
                let mut loaded = false;
                for op in ops {
                    match op {
                        ElevatedOp::Bootout { .. } => {
                            loaded = self.still_loaded.load(Ordering::SeqCst);
                        }
                        ElevatedOp::Mv(m) => {
                            let skip = std::mem::take(&mut loaded);
                            // Like the script: a loaded daemon or an object
                            // that is not the booked one stays.
                            if skip || identity_key(&m.from).ok().as_deref() != Some(m.key.as_str())
                            {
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
                        ElevatedOp::Put { .. } | ElevatedOp::Run { .. } => {}
                    }
                }
                if let Some(f) = self.after.lock().unwrap().take() {
                    f();
                }
            }
            r
        }

        fn daemons_dir(&self) -> PathBuf {
            self.daemons.lock().unwrap().clone()
        }

        fn stop_agent(&self, item: &Path) {
            self.stopped.lock().unwrap().push(item.to_path_buf());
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
            run_programs: Vec::new(),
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
        // -e SCRIPT user, then op from to key
        assert_eq!(args.len(), 7);
        assert_eq!(args[3], "mv");
        assert_eq!(args[6], m.key);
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

    fn slot(base: &Path) -> PathBuf {
        base.join("hold/items/1/payload")
    }

    fn mv(from: &str, base: &Path) -> ElevatedOp {
        ElevatedOp::Mv(ElevatedMove {
            from: from.into(),
            to: slot(base),
            key: "1:2:3:Directory".into(),
        })
    }

    #[test]
    fn script_has_exactly_four_ops() {
        assert_eq!(SCRIPT.matches("op is \"").count(), 4);
        for op in ["bootout", "mv", "put", "run"] {
            assert!(SCRIPT.contains(&format!("op is \"{op}\"")), "{op}");
        }
    }

    #[test]
    fn argv_is_four_items_per_record_with_bootout_before_mv() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let ops = [
            ElevatedOp::Bootout {
                target: "system/com.example.d".into(),
            },
            mv("/Applications/Foo.app", &base),
        ];
        e.run_batch(&ops).unwrap();
        let args = &runner.calls()[0].args;
        // -e SCRIPT user, then op a b key twice
        assert_eq!(args.len(), 3 + 8);
        assert_eq!(args[3], "bootout");
        assert_eq!(args[4], "system/com.example.d");
        assert_eq!(args[7], "mv");
    }

    #[test]
    fn bootout_target_must_be_a_system_label() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, _base) = elevator(runner.clone());
        for t in [
            "system/a b",
            "system/../x",
            "gui/501/x",
            "system/-x",
            "system/",
            "system/a/b",
        ] {
            let op = ElevatedOp::Bootout { target: t.into() };
            assert!(e.run_batch(&[op]).is_err(), "{t}");
        }
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn put_needs_a_slot_payload_and_a_plain_allowed_destination() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let put = |from: PathBuf, to: &str| ElevatedOp::Put {
            from,
            to: to.into(),
            uid: 0,
            gid: 0,
        };
        assert!(
            e.run_batch(&[put(slot(&base), "/Applications/Foo.app")])
                .is_ok()
        );
        for bad in [
            put(base.join("elsewhere"), "/Applications/Foo.app"),
            put(slot(&base), "/System/Applications/Mail.app"),
            put(slot(&base), "/Applications/../etc/hosts"),
            put(slot(&base), "relative"),
        ] {
            assert!(e.run_batch(&[bad]).is_err());
        }
        assert_eq!(runner.calls().len(), 1);
    }

    #[test]
    fn put_to_an_outside_home_original_needs_no_seeded_allow_list() {
        // After a restart nothing has found the app again: the allow list is empty.
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        e.policy.allow_outside(Vec::new());
        let put = |to: &str| ElevatedOp::Put {
            from: slot(&base),
            to: to.into(),
            uid: 0,
            gid: 0,
        };
        assert!(e.run_batch(&[put("/Applications/Foo.app")]).is_ok());
        assert!(
            e.run_batch(&[put("/Library/LaunchDaemons/x.plist")])
                .is_ok()
        );
        for bad in [
            "/System/Library/x",
            "/usr/bin/x",
            "/Library/Apple/x",
            "/bin/sh",
        ] {
            assert!(e.run_batch(&[put(bad)]).is_err(), "{bad}");
        }
    }

    #[test]
    fn put_refuses_when_the_original_parent_is_a_symlink() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (_d, e, base) = elevator(runner.clone());
        let home = base.join("home");
        std::fs::create_dir_all(home.join("real")).unwrap();
        std::os::unix::fs::symlink(home.join("real"), home.join("link")).unwrap();
        let op = |to: PathBuf| ElevatedOp::Put {
            from: slot(&base),
            to,
            uid: 0,
            gid: 0,
        };
        assert!(e.run_batch(&[op(home.join("link/Foo.app"))]).is_err());
        assert!(e.run_batch(&[op(home.join("real/Foo.app"))]).is_ok());
        assert_eq!(runner.calls().len(), 1);
    }

    #[test]
    fn run_needs_a_listed_program_a_safe_name_and_no_symlink() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (d, mut e, _base) = elevator(runner.clone());
        let real = d.path().join("port");
        std::fs::write(&real, "#!/bin/sh\n").unwrap();
        let link = d.path().join("portlink");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let run = |p: &Path, n: &str| ElevatedOp::Run {
            program: p.into(),
            name: n.into(),
        };
        assert!(
            e.run_batch(&[run(&real, "wget")]).is_err(),
            "not listed yet"
        );
        e.run_programs = vec![real.clone(), link.clone()];
        assert!(e.run_batch(&[run(&real, "wget")]).is_ok());
        assert!(e.run_batch(&[run(&link, "wget")]).is_err(), "symlink");
        for bad in ["", "-f", "a b", "a;b", "../x"] {
            assert!(e.run_batch(&[run(&real, bad)]).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn label_comes_from_the_plist_not_the_file_name() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("misleading-name.plist");
        std::fs::write(
            &f,
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>com.example.real</string></dict></plist>"#,
        )
        .unwrap();
        assert_eq!(daemon_label(&f).as_deref(), Some("com.example.real"));
    }

    #[test]
    fn a_bad_plist_gives_no_label() {
        let d = tempfile::tempdir().unwrap();
        let body = |l: &str| {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>{l}</string></dict></plist>"#
            )
        };
        for (name, text) in [
            ("junk.plist", "not a plist at all".to_string()),
            ("empty.plist", body("")),
            ("dash.plist", body("-rf")),
            ("space.plist", body("a b")),
            ("slash.plist", body("a/b")),
        ] {
            let f = d.path().join(name);
            std::fs::write(&f, text).unwrap();
            assert_eq!(daemon_label(&f), None, "{name}");
        }
        let real = d.path().join("ok.plist");
        std::fs::write(&real, body("com.example.ok")).unwrap();
        let link = d.path().join("link.plist");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(daemon_label(&link), None, "a symlink is not read");
        assert_eq!(daemon_label(&d.path().join("missing.plist")), None);
    }

    #[test]
    fn bootout_op_only_for_the_daemons_folder() {
        let d = tempfile::tempdir().unwrap();
        let daemons = d.path().join("LaunchDaemons");
        let agents = d.path().join("LaunchAgents");
        std::fs::create_dir_all(&daemons).unwrap();
        std::fs::create_dir_all(&agents).unwrap();
        let text = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>com.example.d</string></dict></plist>"#;
        std::fs::write(daemons.join("x.plist"), text).unwrap();
        std::fs::write(agents.join("x.plist"), text).unwrap();
        assert_eq!(
            bootout_op(&daemons.join("x.plist"), &daemons),
            Some(ElevatedOp::Bootout {
                target: "system/com.example.d".into()
            })
        );
        assert_eq!(bootout_op(&agents.join("x.plist"), &daemons), None);
        assert_eq!(bootout_op(&daemons.join("x.txt"), &daemons), None);
    }

    #[test]
    fn a_launch_agent_is_stopped_as_the_user() {
        let runner = Arc::new(FakeRunner::new(&[]));
        let (d, e, _base) = elevator(runner.clone());
        let agents = d
            .path()
            .canonicalize()
            .unwrap()
            .join("home/Library/LaunchAgents");
        std::fs::create_dir_all(&agents).unwrap();
        let f = agents.join("x.plist");
        std::fs::write(
            &f,
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>Label</key><string>com.example.a</string></dict></plist>"#,
        )
        .unwrap();
        e.stop_agent(&f);
        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, "/bin/launchctl");
        let uid = unsafe { libc::getuid() };
        assert_eq!(
            calls[0].args,
            vec!["bootout".to_string(), format!("gui/{uid}/com.example.a")]
        );
        // Not an agent: nothing runs.
        e.stop_agent(&d.path().join("home/x/other.plist"));
        assert_eq!(runner.calls().len(), 1);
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
