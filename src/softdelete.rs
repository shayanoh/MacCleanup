use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::safety::{Policy, Safety};
use crate::usage::Usage;

#[derive(Debug, Error)]
pub enum HoldError {
    #[error("{0:?} is protected and cannot be deleted")]
    Protected(PathBuf),
    #[error("{0:?} is on a different volume than the ToBeDeleted folder")]
    CrossVolume(PathBuf),
    #[error("{0:?} already exists, so the item cannot be restored there")]
    Conflict(PathBuf),
    #[error("no held item with id {0:?}")]
    NotFound(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Paths are stored as raw bytes so non-UTF-8 names survive the manifest.
mod path_bytes {
    use super::*;

    // serde's `with` passes `&PathBuf` (the field type), so the signature must match.
    #[allow(clippy::ptr_arg)]
    pub fn serialize<S: serde::Serializer>(p: &PathBuf, s: S) -> Result<S::Ok, S::Error> {
        p.as_os_str().as_bytes().serialize(s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<PathBuf, D::Error> {
        let bytes = Vec::<u8>::deserialize(d)?;
        Ok(PathBuf::from(OsString::from_vec(bytes)))
    }
}

/// A holding slot that is booked (manifest entry written) but not yet filled.
#[derive(Clone, Debug)]
pub struct Reserved {
    pub item: HeldItem,
    /// Where the moved item must end up.
    pub payload: PathBuf,
    item_dir: PathBuf,
}

/// One soft-deleted item. The payload lives at `<dir>/items/<id>/payload`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldItem {
    pub id: String,
    #[serde(with = "path_bytes")]
    pub original: PathBuf,
    /// Display name only (lossy); the real file is always `payload`.
    pub held_name: String,
    pub size: u64,
    /// Bytes allocated on disk (0 in manifests written before this was tracked).
    #[serde(default)]
    pub disk: u64,
    /// Seconds since the Unix epoch.
    pub deleted_at: u64,
    /// Owner, group and permission bits of the item's top level, read before
    /// it was moved (0 in manifests written before this was tracked). The
    /// elevated move gives the copy to the user, so this is the only record
    /// of who owned it.
    #[serde(default)]
    pub uid: u32,
    #[serde(default)]
    pub gid: u32,
    #[serde(default)]
    pub mode: u32,
    /// The move needed the password, so a restore needs it too.
    #[serde(default)]
    pub elevated: bool,
}

impl HeldItem {
    pub fn usage(&self) -> Usage {
        Usage::new(self.size, self.disk)
    }
}

/// How an item goes back: by us, or through the password prompt because it
/// was root's and its folder is not ours to write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestorePlan {
    Direct,
    NeedsPassword {
        from: PathBuf,
        to: PathBuf,
        uid: u32,
        gid: u32,
    },
}

/// The soft-delete holding folder (default `~/ToBeDeleted`).
pub struct Holding {
    dir: PathBuf,
    lock: Mutex<()>,
}

/// Exclusive access to the manifest, against other threads and other
/// processes. Fields drop in this order: the file lock goes first.
struct ManifestGuard<'a> {
    _file: fs::File,
    _thread: std::sync::MutexGuard<'a, ()>,
}

/// Live totals for a permanent delete in progress, readable from another
/// thread while the delete runs.
#[derive(Default)]
pub struct DeleteCounters {
    pub files: AtomicU64,
    bytes: AtomicU64,
    disk: AtomicU64,
}

impl DeleteCounters {
    fn add(&self, md: &fs::Metadata) {
        self.files.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(md.len(), Ordering::Relaxed);
        self.disk.fetch_add(md.blocks() * 512, Ordering::Relaxed);
    }

    /// Bytes and on-disk bytes removed so far.
    pub fn usage(&self) -> Usage {
        Usage::new(
            self.bytes.load(Ordering::Relaxed),
            self.disk.load(Ordering::Relaxed),
        )
    }
}

/// Remove a file or a whole folder tree, counting what goes. Folders are
/// emptied in parallel. Symlinks are removed as links, never followed.
fn remove_tree(path: &Path, counters: &DeleteCounters) -> io::Result<()> {
    let md = fs::symlink_metadata(path)?;
    if !md.is_dir() {
        fs::remove_file(path)?;
        counters.add(&md);
        return Ok(());
    }
    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            subdirs.push(entry.path());
        } else {
            let md = entry.metadata()?;
            fs::remove_file(entry.path())?;
            counters.add(&md);
        }
    }
    subdirs
        .par_iter()
        .try_for_each(|dir| remove_tree(dir, counters))?;
    fs::remove_dir(path)
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn new_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // The process id keeps two copies of the app from making the same id.
    format!(
        "{nanos}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn map_rename_error(e: io::Error, path: &Path) -> HoldError {
    if e.raw_os_error() == Some(libc::EXDEV) {
        HoldError::CrossVolume(path.to_path_buf())
    } else {
        HoldError::Io(e)
    }
}

impl Holding {
    pub fn open(dir: PathBuf) -> io::Result<Holding> {
        fs::create_dir_all(dir.join("items"))?;
        let holding = Holding {
            dir,
            lock: Mutex::new(()),
        };
        // Only a missing manifest needs the write lock; an existing one is
        // read-only safe (a read-only folder must not stop the app).
        if !holding.manifest_path().exists() {
            let _g = holding.guard()?;
            if !holding.manifest_path().exists() {
                holding.write_manifest(&[])?;
            }
        }
        Ok(holding)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Hold this around every read-modify-write of the manifest.
    // shortcut: waits without a time limit; another copy stopped (Ctrl-Z) in
    // the middle of a write would stall this one. Use `try_lock` if seen.
    fn guard(&self) -> io::Result<ManifestGuard<'_>> {
        let thread = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("manifest.lock"))?;
        file.lock()?;
        Ok(ManifestGuard {
            _file: file,
            _thread: thread,
        })
    }

    /// Shared lock for readers, which need no write access. `None` when the
    /// lock file was never created: nobody can be writing under it.
    fn guard_read(&self) -> io::Result<Option<ManifestGuard<'_>>> {
        let thread = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let file = match fs::File::open(self.dir.join("manifest.lock")) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        file.lock_shared()?;
        Ok(Some(ManifestGuard {
            _file: file,
            _thread: thread,
        }))
    }

    fn manifest_path(&self) -> PathBuf {
        self.dir.join("manifest.json")
    }

    fn read_manifest(&self) -> io::Result<Vec<HeldItem>> {
        match fs::read(self.manifest_path()) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn write_manifest(&self, items: &[HeldItem]) -> io::Result<()> {
        let tmp = self.dir.join("manifest.json.tmp");
        let bytes = serde_json::to_vec_pretty(items).map_err(io::Error::other)?;
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, self.manifest_path())
    }

    /// Ids are digits and dashes only, so they can never escape `items/`.
    fn item_dir(&self, id: &str) -> Result<PathBuf, HoldError> {
        let valid = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if !valid {
            return Err(HoldError::NotFound(id.to_string()));
        }
        Ok(self.dir.join("items").join(id))
    }

    /// Move `path` into the holding folder. Refuses protected paths, the
    /// holding folder itself, and anything on another volume.
    pub fn move_in(
        &self,
        policy: &Policy,
        path: &Path,
        usage: Usage,
    ) -> Result<HeldItem, HoldError> {
        let reserved = self.reserve(policy, path, usage)?;
        if let Err(e) = fs::rename(path, &reserved.payload) {
            self.unreserve(&reserved);
            return Err(map_rename_error(e, path));
        }
        Ok(reserved.item)
    }

    /// Everything `move_in` does before the rename: the checks, the item
    /// folder and the manifest entry. The caller then moves `path` to
    /// `payload` (by itself or through an elevated command) and, if that
    /// fails, calls [`unreserve`](Self::unreserve).
    pub fn reserve(
        &self,
        policy: &Policy,
        path: &Path,
        usage: Usage,
    ) -> Result<Reserved, HoldError> {
        if policy.classify_real(path) == Safety::Protected {
            return Err(HoldError::Protected(path.to_path_buf()));
        }
        let name = path
            .file_name()
            .ok_or_else(|| HoldError::Protected(path.to_path_buf()))?;
        // Defense in depth: never move the holding folder or anything inside it.
        let real = path
            .parent()
            .and_then(|p| p.canonicalize().ok())
            .map(|p| p.join(name));
        if let (Some(real), Ok(held)) = (real, self.dir.canonicalize())
            && (real.starts_with(&held) || held.starts_with(&real))
        {
            return Err(HoldError::Protected(path.to_path_buf()));
        }
        let top = fs::symlink_metadata(path)?;
        // A folder that contains a protected item cannot be moved as a whole.
        if let Some(inner) = policy.protected_descendant(path) {
            return Err(HoldError::Protected(inner));
        }

        let id = new_id();
        let item_dir = self.item_dir(&id)?;
        fs::create_dir(&item_dir)?;
        let item = HeldItem {
            id,
            original: path.to_path_buf(),
            held_name: name.to_string_lossy().into_owned(),
            size: usage.size,
            disk: usage.disk,
            deleted_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            uid: top.uid(),
            gid: top.gid(),
            mode: top.mode() & 0o7777,
            elevated: false,
        };
        // Record the item BEFORE moving it: if the process dies in between,
        // the leftover is a stale entry the user can delete, never an
        // untracked payload nobody can see or empty.
        let recorded = self.guard().and_then(|_g| {
            let mut items = self.read_manifest()?;
            items.push(item.clone());
            self.write_manifest(&items)
        });
        if let Err(e) = recorded {
            let _ = fs::remove_dir(&item_dir);
            return Err(HoldError::Io(e));
        }
        Ok(Reserved {
            payload: item_dir.join("payload"),
            item_dir,
            item,
        })
    }

    /// Undo a [`reserve`](Self::reserve) whose move did not happen.
    pub fn unreserve(&self, r: &Reserved) {
        // If the list cannot be locked, a stale entry stays: it can be deleted.
        if let Ok(_g) = self.guard()
            && let Ok(mut items) = self.read_manifest()
        {
            items.retain(|i| i.id != r.item.id);
            let _ = self.write_manifest(&items);
        }
        let _ = fs::remove_dir(&r.item_dir);
    }

    /// Note that an item's move needed the password.
    pub fn mark_elevated(&self, id: &str) -> Result<(), HoldError> {
        self.item_dir(id)?;
        let _g = self.guard()?;
        let mut items = self.read_manifest()?;
        let item = items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| HoldError::NotFound(id.to_string()))?;
        item.elevated = true;
        self.write_manifest(&items)?;
        Ok(())
    }

    pub fn list(&self) -> io::Result<Vec<HeldItem>> {
        let _g = self.guard_read()?;
        self.read_manifest()
    }

    pub fn total(&self) -> io::Result<Usage> {
        Ok(self.list()?.iter().map(HeldItem::usage).sum())
    }

    /// Look before restoring: a conflict is refused here, before any prompt,
    /// and an item that went through the password step into a folder we
    /// cannot write needs it again.
    pub fn restore_plan(&self, id: &str) -> Result<RestorePlan, HoldError> {
        let item_dir = self.item_dir(id)?;
        let item = {
            let _g = self.guard_read()?;
            self.read_manifest()?
                .into_iter()
                .find(|i| i.id == id)
                .ok_or_else(|| HoldError::NotFound(id.to_string()))?
        };
        if fs::symlink_metadata(&item.original).is_ok() {
            return Err(HoldError::Conflict(item.original));
        }
        if !item.elevated {
            return Ok(RestorePlan::Direct);
        }
        // Its owner is root's business: the folder it goes into must still be
        // the real folder, not gone and not a link, or root's move could land
        // somewhere else.
        let parent = item.original.parent().filter(|p| p.is_absolute());
        let real = parent.and_then(|p| p.canonicalize().ok());
        let parent = match (parent, real) {
            (Some(p), None) if fs::symlink_metadata(p).is_err() => {
                return Err(HoldError::Io(io::Error::other(
                    "its folder no longer exists",
                )));
            }
            (Some(p), Some(r)) if r == p => p,
            _ => {
                return Err(HoldError::Io(io::Error::other(
                    "its folder is a link now; restore it by hand",
                )));
            }
        };
        // Back to its owner takes the password unless it was ours already
        // and we can write the folder.
        // SAFETY: getuid has no preconditions.
        let ours = item.uid == unsafe { libc::getuid() };
        Ok(if ours && crate::elevate::can_write(parent) {
            RestorePlan::Direct
        } else {
            RestorePlan::NeedsPassword {
                from: item_dir.join("payload"),
                to: item.original,
                uid: item.uid,
                gid: item.gid,
            }
        })
    }

    /// After a restore done by someone else (root, through the prompt): drop
    /// the entry, but only when the payload really left its slot and the
    /// original is there.
    pub fn forget_restored(&self, id: &str) -> Result<(), HoldError> {
        let item_dir = self.item_dir(id)?;
        let _g = self.guard()?;
        let mut items = self.read_manifest()?;
        let pos = items
            .iter()
            .position(|i| i.id == id)
            .ok_or_else(|| HoldError::NotFound(id.to_string()))?;
        let moved = fs::symlink_metadata(item_dir.join("payload")).is_err()
            && fs::symlink_metadata(&items[pos].original).is_ok();
        if !moved {
            return Err(HoldError::Io(io::Error::other("not restored")));
        }
        let _ = fs::remove_dir(&item_dir);
        items.remove(pos);
        self.write_manifest(&items)?;
        Ok(())
    }

    /// Put an item back where it came from.
    pub fn restore(&self, id: &str) -> Result<PathBuf, HoldError> {
        let item_dir = self.item_dir(id)?;
        let _g = self.guard()?;
        let mut items = self.read_manifest()?;
        let pos = items
            .iter()
            .position(|i| i.id == id)
            .ok_or_else(|| HoldError::NotFound(id.to_string()))?;
        let original = items[pos].original.clone();
        if fs::symlink_metadata(&original).is_ok() {
            return Err(HoldError::Conflict(original));
        }
        if let Some(parent) = original.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(item_dir.join("payload"), &original)
            .map_err(|e| map_rename_error(e, &original))?;
        let _ = fs::remove_dir(&item_dir);
        items.remove(pos);
        self.write_manifest(&items)?;
        Ok(original)
    }

    /// Permanently delete one held item. Returns what it held.
    pub fn delete_forever(&self, id: &str) -> Result<Usage, HoldError> {
        self.delete_forever_with(id, &DeleteCounters::default())
    }

    /// Like [`delete_forever`](Self::delete_forever), but publishes live
    /// progress through `counters`. The manifest lock is not held while the
    /// files are removed, so other threads can keep listing the folder.
    pub fn delete_forever_with(
        &self,
        id: &str,
        counters: &DeleteCounters,
    ) -> Result<Usage, HoldError> {
        let item_dir = self.item_dir(id)?;
        let usage = {
            let _g = self.guard()?;
            self.read_manifest()?
                .iter()
                .find(|i| i.id == id)
                .map(HeldItem::usage)
                .ok_or_else(|| HoldError::NotFound(id.to_string()))?
        };
        match remove_tree(&item_dir, counters) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(HoldError::Io(e)),
        }
        let _g = self.guard()?;
        let mut items = self.read_manifest()?;
        items.retain(|i| i.id != id);
        self.write_manifest(&items)?;
        Ok(usage)
    }

    /// Permanently delete everything held. Returns what was removed.
    pub fn empty(&self) -> Result<Usage, HoldError> {
        let ids: Vec<String> = self.list()?.into_iter().map(|i| i.id).collect();
        let mut total = Usage::default();
        for id in ids {
            total += self.delete_forever(&id)?;
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safety::Policy;
    use crate::usage::Usage;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    struct Sandbox {
        _dir: TempDir,
        home: PathBuf,
        policy: Policy,
        holding: Holding,
    }

    fn sandbox() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap().join("home");
        fs::create_dir_all(&home).unwrap();
        let holding_dir = home.join("ToBeDeleted");
        let holding = Holding::open(holding_dir.clone()).unwrap();
        let policy = Policy::new(&home, &holding_dir);
        Sandbox {
            _dir: dir,
            home,
            policy,
            holding,
        }
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn elevated_item(s: &Sandbox, lock_parent: bool) -> (HeldItem, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let target = s.home.join("sys/file.plist");
        write(&target, "x");
        let item = s
            .holding
            .move_in(&s.policy, &target, Usage::new(1, 4096))
            .unwrap();
        s.holding.mark_elevated(&item.id).unwrap();
        if lock_parent {
            fs::set_permissions(s.home.join("sys"), fs::Permissions::from_mode(0o555)).unwrap();
        }
        (item, target)
    }

    #[test]
    fn restore_plan_is_direct_for_a_plain_item() {
        let s = sandbox();
        let t = s.home.join("plain");
        write(&t, "x");
        let item = s.holding.move_in(&s.policy, &t, Usage::new(1, 1)).unwrap();
        assert_eq!(
            s.holding.restore_plan(&item.id).unwrap(),
            RestorePlan::Direct
        );
    }

    #[test]
    fn restore_plan_asks_for_the_password_when_elevated_and_the_parent_is_locked() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let s = sandbox();
        let (item, target) = elevated_item(&s, true);
        let plan = s.holding.restore_plan(&item.id).unwrap();
        let payload = s.holding.dir().join("items").join(&item.id).join("payload");
        assert_eq!(
            plan,
            RestorePlan::NeedsPassword {
                from: payload,
                to: target,
                uid: unsafe { libc::getuid() },
                gid: unsafe { libc::getgid() },
            }
        );
    }

    #[test]
    fn restore_plan_is_direct_when_elevated_but_the_parent_is_writable() {
        let s = sandbox();
        let (item, _) = elevated_item(&s, false);
        assert_eq!(
            s.holding.restore_plan(&item.id).unwrap(),
            RestorePlan::Direct
        );
    }

    #[test]
    fn restore_plan_refuses_an_elevated_item_whose_folder_is_gone() {
        let s = sandbox();
        let (item, _) = elevated_item(&s, false);
        fs::remove_dir(s.home.join("sys")).unwrap();
        let err = s.holding.restore_plan(&item.id).unwrap_err();
        assert!(err.to_string().contains("no longer exists"), "{err}");
    }

    #[test]
    fn restore_plan_refuses_an_elevated_item_whose_folder_became_a_link() {
        let s = sandbox();
        let (item, _) = elevated_item(&s, false);
        fs::remove_dir(s.home.join("sys")).unwrap();
        fs::create_dir(s.home.join("elsewhere")).unwrap();
        symlink(s.home.join("elsewhere"), s.home.join("sys")).unwrap();
        let err = s.holding.restore_plan(&item.id).unwrap_err();
        assert!(err.to_string().contains("link"), "{err}");
    }

    #[test]
    fn restore_plan_asks_for_the_password_when_the_item_was_not_ours_even_in_a_writable_folder() {
        let s = sandbox();
        let (item, target) = elevated_item(&s, false);
        // The manifest says root owned it (what an elevated move of a root item records).
        let mut v: serde_json::Value =
            serde_json::from_slice(&fs::read(s.holding.manifest_path()).unwrap()).unwrap();
        v[0]["uid"] = 0.into();
        v[0]["gid"] = 80.into();
        fs::write(s.holding.manifest_path(), serde_json::to_vec(&v).unwrap()).unwrap();
        let plan = s.holding.restore_plan(&item.id).unwrap();
        assert!(
            matches!(plan, RestorePlan::NeedsPassword { to, uid: 0, gid: 80, .. } if to == target)
        );
    }

    #[test]
    fn restore_plan_refuses_a_conflict_before_any_prompt() {
        let s = sandbox();
        let (item, target) = elevated_item(&s, false);
        write(&target, "someone made a new one");
        assert!(matches!(
            s.holding.restore_plan(&item.id),
            Err(HoldError::Conflict(_))
        ));
        // A symlink in the way counts too.
        fs::remove_file(&target).unwrap();
        symlink("/nonexistent", &target).unwrap();
        assert!(matches!(
            s.holding.restore_plan(&item.id),
            Err(HoldError::Conflict(_))
        ));
    }

    #[test]
    fn restore_plan_for_an_unknown_or_bad_id_is_an_error() {
        let s = sandbox();
        assert!(s.holding.restore_plan("123-456").is_err());
        assert!(s.holding.restore_plan("../x").is_err());
    }

    #[test]
    fn forget_restored_drops_the_entry_only_when_the_move_really_happened() {
        let s = sandbox();
        let (item, target) = elevated_item(&s, false);
        // Payload still in its slot: nothing to forget.
        assert!(s.holding.forget_restored(&item.id).is_err());
        assert_eq!(s.holding.list().unwrap().len(), 1);
        // Someone (root, through the prompt) moved it back.
        let slot = s.holding.dir().join("items").join(&item.id);
        fs::rename(slot.join("payload"), &target).unwrap();
        s.holding.forget_restored(&item.id).unwrap();
        assert!(s.holding.list().unwrap().is_empty());
        assert!(!slot.exists());
    }

    #[test]
    fn an_old_manifest_without_owner_fields_loads_and_restores_as_before() {
        let s = sandbox();
        let target = s.home.join("data/file.txt");
        write(&target, "x");
        let item = s
            .holding
            .move_in(&s.policy, &target, Usage::new(1, 4096))
            .unwrap();
        // Rewrite the manifest the way a build before this one wrote it.
        let mut v: serde_json::Value =
            serde_json::from_slice(&fs::read(s.holding.manifest_path()).unwrap()).unwrap();
        for e in v.as_array_mut().unwrap() {
            for k in ["uid", "gid", "mode", "elevated"] {
                e.as_object_mut().unwrap().remove(k);
            }
        }
        fs::write(s.holding.manifest_path(), serde_json::to_vec(&v).unwrap()).unwrap();
        let listed = s.holding.list().unwrap();
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].elevated);
        assert_eq!((listed[0].uid, listed[0].gid, listed[0].mode), (0, 0, 0));
        assert_eq!(s.holding.restore(&item.id).unwrap(), target);
        assert!(target.exists());
    }

    #[test]
    fn a_new_entry_records_owner_group_and_mode_of_the_top_level() {
        use std::os::unix::fs::PermissionsExt;
        let s = sandbox();
        let target = s.home.join("data/file.txt");
        write(&target, "x");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        let item = s
            .holding
            .move_in(&s.policy, &target, Usage::new(1, 4096))
            .unwrap();
        let listed = &s.holding.list().unwrap()[0];
        assert_eq!(listed.id, item.id);
        assert_eq!(listed.uid, unsafe { libc::getuid() });
        assert_eq!(listed.gid, unsafe { libc::getgid() });
        assert_eq!(listed.mode, 0o640, "permission bits only, no type bits");
        assert!(!listed.elevated);
    }

    #[test]
    fn the_elevated_flag_round_trips_for_that_item_only() {
        let s = sandbox();
        let (a, b) = (s.home.join("a"), s.home.join("b"));
        write(&a, "x");
        write(&b, "x");
        let ia = s.holding.move_in(&s.policy, &a, Usage::new(1, 1)).unwrap();
        let ib = s.holding.move_in(&s.policy, &b, Usage::new(1, 1)).unwrap();
        s.holding.mark_elevated(&ia.id).unwrap();
        let by_id = |id: &str| {
            s.holding
                .list()
                .unwrap()
                .into_iter()
                .find(|i| i.id == id)
                .unwrap()
        };
        assert!(by_id(&ia.id).elevated);
        assert!(!by_id(&ib.id).elevated);
        assert!(s.holding.mark_elevated("999-999").is_err(), "unknown id");
        assert!(s.holding.mark_elevated("../x").is_err(), "bad id");
    }

    #[test]
    fn an_older_reader_ignores_the_new_fields() {
        #[derive(serde::Deserialize)]
        struct Old {
            id: String,
            size: u64,
        }
        let s = sandbox();
        let f = s.home.join("f");
        write(&f, "x");
        s.holding.move_in(&s.policy, &f, Usage::new(1, 1)).unwrap();
        let old: Vec<Old> =
            serde_json::from_slice(&fs::read(s.holding.manifest_path()).unwrap()).unwrap();
        assert_eq!((old.len(), old[0].size), (1, 1));
        assert!(!old[0].id.is_empty());
    }

    #[test]
    fn new_ids_carry_the_process_id() {
        let id = new_id();
        let pid = std::process::id().to_string();
        assert_eq!(id.split('-').nth(1), Some(pid.as_str()), "{id}");
    }

    #[test]
    fn two_holdings_on_one_folder_lose_no_entries() {
        // Two `Holding`s have separate mutexes, like two processes.
        let s = sandbox();
        let other = Holding::open(s.holding.dir().to_path_buf()).unwrap();
        let files: Vec<PathBuf> = (0..200).map(|i| s.home.join(format!("f{i}"))).collect();
        files.iter().for_each(|f| write(f, "x"));
        std::thread::scope(|scope| {
            for (holding, half) in [(&s.holding, &files[..100]), (&other, &files[100..])] {
                let policy = &s.policy;
                scope.spawn(move || {
                    for f in half {
                        holding.move_in(policy, f, Usage::default()).unwrap();
                    }
                });
            }
        });
        assert_eq!(s.holding.list().unwrap().len(), 200);
    }

    #[test]
    fn unlockable_list_refuses_the_move() {
        let s = sandbox();
        let lock = s.holding.dir().join("manifest.lock");
        let _ = fs::remove_file(&lock);
        fs::create_dir(&lock).unwrap();
        let file = s.home.join("keep");
        write(&file, "x");
        let got = s.holding.move_in(&s.policy, &file, Usage::default());
        assert!(matches!(got, Err(HoldError::Io(_))), "{got:?}");
        assert!(file.exists(), "nothing may move without the list");
        assert_eq!(
            fs::read_dir(s.holding.dir().join("items")).unwrap().count(),
            0
        );
    }

    /// Makes `dir` read-only (and its lock file); puts it back on drop.
    fn make_read_only(dir: &Path) -> impl Drop + use<> {
        use std::os::unix::fs::PermissionsExt;
        struct Restore(PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
                let _ = fs::set_permissions(
                    self.0.join("manifest.lock"),
                    fs::Permissions::from_mode(0o644),
                );
            }
        }
        fs::set_permissions(dir.join("manifest.lock"), fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o555)).unwrap();
        Restore(dir.to_path_buf())
    }

    #[test]
    fn read_only_holding_still_lists() {
        if unsafe { libc::geteuid() } == 0 {
            return; // root ignores permissions
        }
        let s = sandbox();
        let file = s.home.join("a");
        write(&file, "hello");
        s.holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        let dir = s.holding.dir().to_path_buf();
        let _restore = make_read_only(&dir);
        let h = Holding::open(dir).unwrap();
        assert_eq!(h.list().unwrap().len(), 1);
        assert_eq!(h.total().unwrap().size, 5);
    }

    #[test]
    fn read_only_holding_refuses_a_move() {
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let s = sandbox();
        let file = s.home.join("keep");
        write(&file, "x");
        let dir = s.holding.dir().to_path_buf();
        // the lock file must exist for the chmod; a first list creates it
        drop(s.holding.guard().unwrap());
        let _restore = make_read_only(&dir);
        let h = Holding::open(dir).unwrap();
        let got = h.move_in(&s.policy, &file, Usage::default());
        assert!(got.is_err(), "{got:?}");
        assert!(file.exists());
    }

    #[test]
    fn acting_on_an_item_the_other_holding_deleted_is_an_error() {
        let s = sandbox();
        let other = Holding::open(s.holding.dir().to_path_buf()).unwrap();
        let file = s.home.join("gone");
        write(&file, "x");
        s.holding
            .move_in(&s.policy, &file, Usage::default())
            .unwrap();
        let id = s.holding.list().unwrap()[0].id.clone();
        other.delete_forever(&id).unwrap();
        assert!(matches!(
            s.holding.restore(&id),
            Err(HoldError::NotFound(_))
        ));
        assert!(matches!(
            s.holding.delete_forever(&id),
            Err(HoldError::NotFound(_))
        ));
        assert!(!file.exists(), "nothing may be restored");
    }

    #[test]
    fn move_and_list() {
        let s = sandbox();
        let file = s.home.join("proj/a.txt");
        write(&file, "hello");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        assert!(!file.exists());
        let items = s.holding.list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original, file);
        assert_eq!(items[0].id, item.id);
        assert_eq!(s.holding.total().unwrap(), Usage::new(5, 5));
    }

    #[test]
    fn protected_is_refused() {
        let s = sandbox();
        let docs = s.home.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        let err = s
            .holding
            .move_in(&s.policy, &docs, Usage::new(0, 0))
            .unwrap_err();
        assert!(matches!(err, HoldError::Protected(_)), "{err:?}");
        assert!(docs.exists());
        assert!(s.holding.list().unwrap().is_empty());
    }

    #[test]
    fn cannot_move_holding_into_itself() {
        let s = sandbox();
        let dir = s.holding.dir().to_path_buf();
        let err = s
            .holding
            .move_in(&s.policy, &dir, Usage::new(0, 0))
            .unwrap_err();
        assert!(matches!(err, HoldError::Protected(_)), "{err:?}");
        assert!(dir.exists());
    }

    #[test]
    fn missing_path_is_an_io_error() {
        let s = sandbox();
        fs::create_dir_all(s.home.join("proj")).unwrap();
        let err = s
            .holding
            .move_in(&s.policy, &s.home.join("proj/nope"), Usage::new(0, 0))
            .unwrap_err();
        assert!(matches!(err, HoldError::Io(_)), "{err:?}");
    }

    #[test]
    fn symlink_moves_link_not_target() {
        let s = sandbox();
        let real = s.home.join("proj/real");
        write(&real, "data");
        let link = s.home.join("proj/l");
        symlink(&real, &link).unwrap();
        s.holding
            .move_in(&s.policy, &link, Usage::new(4, 4))
            .unwrap();
        assert!(fs::symlink_metadata(&link).is_err(), "link should be gone");
        assert_eq!(fs::read_to_string(&real).unwrap(), "data");
    }

    #[test]
    fn restore_roundtrip() {
        let s = sandbox();
        let file = s.home.join("proj/a.txt");
        write(&file, "hello");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        let back = s.holding.restore(&item.id).unwrap();
        assert_eq!(back, file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello");
        assert!(s.holding.list().unwrap().is_empty());
    }

    #[test]
    fn directory_roundtrip() {
        let s = sandbox();
        let dir = s.home.join("proj/build");
        write(&dir.join("x/y.txt"), "deep");
        let item = s
            .holding
            .move_in(&s.policy, &dir, Usage::new(4, 4))
            .unwrap();
        assert!(!dir.exists());
        s.holding.restore(&item.id).unwrap();
        assert_eq!(fs::read_to_string(dir.join("x/y.txt")).unwrap(), "deep");
    }

    #[test]
    fn restore_conflict() {
        let s = sandbox();
        let file = s.home.join("proj/a.txt");
        write(&file, "old");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(3, 3))
            .unwrap();
        write(&file, "new");
        let err = s.holding.restore(&item.id).unwrap_err();
        assert!(matches!(err, HoldError::Conflict(_)), "{err:?}");
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(s.holding.list().unwrap().len(), 1);
    }

    #[test]
    fn restore_recreates_missing_parent() {
        let s = sandbox();
        let file = s.home.join("proj/sub/a.txt");
        write(&file, "hello");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        fs::remove_dir_all(s.home.join("proj")).unwrap();
        s.holding.restore(&item.id).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello");
    }

    #[test]
    fn same_name_items_do_not_collide() {
        let s = sandbox();
        let x = s.home.join("x/a.txt");
        let y = s.home.join("y/a.txt");
        write(&x, "from x");
        write(&y, "from y");
        let ix = s.holding.move_in(&s.policy, &x, Usage::new(6, 6)).unwrap();
        let iy = s.holding.move_in(&s.policy, &y, Usage::new(6, 6)).unwrap();
        assert_ne!(ix.id, iy.id);
        s.holding.restore(&iy.id).unwrap();
        s.holding.restore(&ix.id).unwrap();
        assert_eq!(fs::read_to_string(&x).unwrap(), "from x");
        assert_eq!(fs::read_to_string(&y).unwrap(), "from y");
    }

    #[test]
    fn delete_forever_and_empty() {
        let s = sandbox();
        let a = s.home.join("p/a.txt");
        let b = s.home.join("p/b.txt");
        let keep = s.home.join("p/keep.txt");
        write(&a, "aaaa");
        write(&b, "bb");
        write(&keep, "untouched");
        let ia = s.holding.move_in(&s.policy, &a, Usage::new(4, 4)).unwrap();
        s.holding.move_in(&s.policy, &b, Usage::new(2, 2)).unwrap();

        assert_eq!(s.holding.delete_forever(&ia.id).unwrap(), Usage::new(4, 4));
        assert_eq!(s.holding.list().unwrap().len(), 1);
        assert_eq!(s.holding.empty().unwrap(), Usage::new(2, 2));
        assert!(s.holding.list().unwrap().is_empty());
        assert_eq!(s.holding.total().unwrap(), Usage::new(0, 0));
        assert_eq!(fs::read_to_string(&keep).unwrap(), "untouched");
        let leftovers = fs::read_dir(s.holding.dir().join("items")).unwrap().count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn unknown_id_is_not_found() {
        let s = sandbox();
        for id in ["nope", "../escape", "", "a/b"] {
            assert!(matches!(s.holding.restore(id), Err(HoldError::NotFound(_))));
            assert!(matches!(
                s.holding.delete_forever(id),
                Err(HoldError::NotFound(_))
            ));
        }
    }

    #[test]
    fn cross_volume_error_mapping() {
        let p = Path::new("/a/b");
        let e = io::Error::from_raw_os_error(libc::EXDEV);
        assert!(matches!(map_rename_error(e, p), HoldError::CrossVolume(_)));
        let e = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(matches!(map_rename_error(e, p), HoldError::Io(_)));
    }

    #[test]
    fn manifest_survives_reopen() {
        let s = sandbox();
        let file = s.home.join("proj/a.txt");
        write(&file, "hello");
        s.holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        let again = Holding::open(s.holding.dir().to_path_buf()).unwrap();
        let items = again.list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original, file);
    }

    #[test]
    fn non_utf8_original_path_roundtrips() {
        use std::os::unix::ffi::OsStrExt;
        let s = sandbox();
        let name = std::ffi::OsStr::from_bytes(&[0x66, 0x80, 0x6f]);
        let file = s.home.join("proj").join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        if fs::write(&file, b"x").is_err() {
            eprintln!("skipping: filesystem rejects non-UTF-8 names");
            return;
        }
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(1, 1))
            .unwrap();
        let again = Holding::open(s.holding.dir().to_path_buf()).unwrap();
        assert_eq!(again.list().unwrap()[0].original, file);
        again.restore(&item.id).unwrap();
        assert!(file.exists());
    }

    #[test]
    fn reserve_writes_manifest_before_any_move_and_unreserve_removes_it() {
        let s = sandbox();
        let file = s.home.join("p/f");
        write(&file, "data");
        let r = s
            .holding
            .reserve(&s.policy, &file, Usage::new(4, 4))
            .unwrap();
        assert!(file.exists(), "reserve moves nothing");
        assert_eq!(s.holding.list().unwrap().len(), 1, "entry written first");
        assert!(r.payload.ends_with("payload"));
        assert!(!r.payload.exists());
        s.holding.unreserve(&r);
        assert!(s.holding.list().unwrap().is_empty());
        assert!(!r.payload.parent().unwrap().exists(), "slot folder removed");
    }

    #[test]
    fn folder_containing_protected_is_refused() {
        let s = sandbox();
        let cfg = s.home.join(".config");
        write(&cfg.join("gcloud/creds"), "secret");
        write(&cfg.join("other/file"), "x");
        let err = s
            .holding
            .move_in(&s.policy, &cfg, Usage::new(7, 7))
            .unwrap_err();
        match err {
            HoldError::Protected(p) => assert_eq!(p, cfg.join("gcloud")),
            other => panic!("expected Protected, got {other:?}"),
        }
        assert!(cfg.join("gcloud/creds").exists(), "nothing may be moved");
        assert!(s.holding.list().unwrap().is_empty());
    }

    #[test]
    fn manifest_has_no_stale_entry_when_rename_fails() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return; // root ignores directory permissions
        }
        struct Restore(PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
            }
        }
        let s = sandbox();
        let locked = s.home.join("locked");
        write(&locked.join("f"), "x");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        let _restore = Restore(locked.clone());
        let err = s
            .holding
            .move_in(&s.policy, &locked.join("f"), Usage::new(1, 1))
            .unwrap_err();
        assert!(matches!(err, HoldError::Io(_)), "{err:?}");
        assert!(s.holding.list().unwrap().is_empty());
        let leftovers = fs::read_dir(s.holding.dir().join("items")).unwrap().count();
        assert_eq!(leftovers, 0);
        assert!(locked.join("f").exists());
    }

    #[test]
    fn manifest_entry_is_written_before_the_move() {
        // A crash between the two steps must never leave an untracked payload:
        // the entry exists first, so an interrupted move shows up as a stale
        // entry (deletable) rather than an invisible folder.
        let s = sandbox();
        let file = s.home.join("p/a.txt");
        write(&file, "hello");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(5, 5))
            .unwrap();
        let payload = s.holding.dir().join("items").join(&item.id).join("payload");
        assert!(payload.exists());
        // Simulate the interrupted state: entry present, payload missing.
        fs::remove_file(&payload).unwrap();
        assert_eq!(s.holding.list().unwrap().len(), 1);
        assert_eq!(
            s.holding.delete_forever(&item.id).unwrap(),
            Usage::new(5, 5)
        );
        assert!(s.holding.list().unwrap().is_empty());
    }

    #[test]
    fn on_disk_size_is_remembered_separately() {
        let s = sandbox();
        let file = s.home.join("p/a.txt");
        write(&file, "hello");
        let item = s
            .holding
            .move_in(&s.policy, &file, Usage::new(5, 4096))
            .unwrap();
        assert_eq!((item.size, item.disk), (5, 4096));
        assert_eq!(item.usage(), Usage::new(5, 4096));
        assert_eq!(s.holding.total().unwrap(), Usage::new(5, 4096));
        let again = Holding::open(s.holding.dir().to_path_buf()).unwrap();
        assert_eq!(again.list().unwrap()[0].disk, 4096);
        assert_eq!(
            s.holding.delete_forever(&item.id).unwrap(),
            Usage::new(5, 4096)
        );
    }

    #[test]
    fn old_manifest_without_disk_still_loads() {
        let s = sandbox();
        let dir = s.holding.dir().to_path_buf();
        let old = r#"[{"id":"1-1","original":[47,120],"held_name":"x","size":9,"deleted_at":1}]"#;
        fs::write(dir.join("manifest.json"), old).unwrap();
        let again = Holding::open(dir).unwrap();
        let items = again.list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].size, items[0].disk), (9, 0));
    }

    fn tree(root: &Path, files: &[(&str, usize)]) {
        for (rel, n) in files {
            write(&root.join(rel), &"x".repeat(*n));
        }
    }

    #[test]
    fn remove_tree_removes_everything_and_counts() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("d");
        tree(&d, &[("a", 100), ("b/c", 200), ("b/e/f", 300)]);
        fs::create_dir_all(d.join("empty")).unwrap();
        let counters = DeleteCounters::default();
        remove_tree(&d, &counters).unwrap();
        assert!(!d.exists());
        assert_eq!(counters.files.load(Ordering::Relaxed), 3);
        assert_eq!(counters.usage().size, 600);
        assert!(counters.usage().disk >= 600);
    }

    #[test]
    fn remove_tree_does_not_follow_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        tree(&outside, &[("keep", 10), ("sub/keep2", 10)]);
        let d = dir.path().join("d");
        fs::create_dir_all(&d).unwrap();
        symlink(&outside, d.join("dirlink")).unwrap();
        symlink(outside.join("keep"), d.join("filelink")).unwrap();
        remove_tree(&d, &DeleteCounters::default()).unwrap();
        assert!(!d.exists());
        assert!(outside.join("keep").exists());
        assert!(outside.join("sub/keep2").exists());
    }

    #[test]
    fn remove_tree_handles_wide_and_deep_trees() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("d");
        for i in 0..40 {
            for j in 0..25 {
                write(&d.join(format!("w{i}/n/m/f{j}")), "x");
            }
        }
        let counters = DeleteCounters::default();
        remove_tree(&d, &counters).unwrap();
        assert!(!d.exists());
        assert_eq!(counters.files.load(Ordering::Relaxed), 1000);
    }

    #[test]
    fn remove_tree_reports_errors_and_keeps_going_safely() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        struct Restore(PathBuf);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().join("d");
        tree(&d, &[("locked/f", 5)]);
        let locked = d.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        let _restore = Restore(locked.clone());
        assert!(remove_tree(&d, &DeleteCounters::default()).is_err());
        assert!(
            locked.join("f").exists(),
            "nothing deleted that could not be"
        );
    }

    #[test]
    fn delete_forever_with_counts_the_files_removed() {
        let s = sandbox();
        let folder = s.home.join("proj/build");
        tree(&folder, &[("a", 10), ("b/c", 20), ("b/d", 30)]);
        let item = s
            .holding
            .move_in(&s.policy, &folder, Usage::new(60, 4096 * 3))
            .unwrap();
        let counters = DeleteCounters::default();
        let freed = s.holding.delete_forever_with(&item.id, &counters).unwrap();
        assert_eq!(freed, Usage::new(60, 4096 * 3));
        assert_eq!(counters.files.load(Ordering::Relaxed), 3);
        assert_eq!(counters.usage().size, 60);
        assert!(s.holding.list().unwrap().is_empty());
    }
}
