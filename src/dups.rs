//! Duplicate files under one folder: by size, then the first bytes, then the
//! whole content. Names, dates and similarity are never evidence.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use crate::bg::Work;
use crate::safety::{Policy, Safety};
use crate::scan::clone_facts;

// Tunables for the duplicate finder. Change them here only.
/// Files smaller than this are never looked at: below it the groups are many
/// and the gain small.
pub const MIN_DUPLICATE_BYTES: u64 = 5 * 1024 * 1024;
/// Which copy of a group stays unmarked when the group is first shown.
pub const KEEP_DEFAULT: Keep = Keep::Oldest;
/// Bytes hashed in the cheap second stage before a full hash.
pub const HEADER_HASH_BYTES: usize = 64 * 1024;

/// `SF_DATALESS`: the bytes are in the cloud; reading would download them.
const DATALESS: u32 = 0x4000_0000;

/// Build output and installed dependencies: each project needs its own copy.
const PROGRAM_FOLDERS: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "dist",
    "venv",
    "vendor",
    "Pods",
    "DerivedData",
];

/// Folders macOS shows as one file: their insides are never looked at.
const PACKAGES: &[&str] = &[
    "app",
    "framework",
    "bundle",
    "plugin",
    "kext",
    "photoslibrary",
    "photolibrary",
    "musiclibrary",
    "tvlibrary",
    "aplibrary",
    "fcpbundle",
    "imovielibrary",
    "logicx",
    "band",
    "rtfd",
    "key",
    "pages",
    "numbers",
    "xcodeproj",
    "xcarchive",
    "pkg",
    "mpkg",
    "sparsebundle",
    "vmwarevm",
    "pvm",
    "utm",
    "xcassets",
    "lrlibrary",
    "lrdata",
    "scriv",
    "backupbundle",
    "appex",
    "xpc",
    "git",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Oldest,
    Newest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupFile {
    pub path: PathBuf,
    pub size: u64,
    pub disk: u64,
    pub mtime: i64,
    /// The nanoseconds past `mtime`, to notice a later edit.
    pub nanos: i64,
    /// An earlier file of the group with the same blocks (clone or hard link).
    pub shares_with: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupGroup {
    pub files: Vec<DupFile>,
    /// The copy that stays.
    pub keep: usize,
}

impl DupGroup {
    /// Does copy `i` have its blocks in common with another copy? Deleting
    /// such a copy frees nothing.
    pub fn shares(&self, i: usize) -> bool {
        let owner = |i: usize| self.files[i].shares_with.unwrap_or(i);
        (0..self.files.len()).any(|j| j != i && owner(j) == owner(i))
    }

    /// What removing all copies but one would free: files that share blocks
    /// count once.
    pub fn reclaimable(&self) -> u64 {
        let owners = self
            .files
            .iter()
            .filter(|f| f.shares_with.is_none())
            .count() as u64;
        let disk = self.files.first().map_or(0, |f| f.disk);
        owners.saturating_sub(1) * disk
    }
}

/// Why `root` is never searched: it is, or lies inside, something skipped.
pub fn why_not(root: &Path, home: &Path) -> Option<&'static str> {
    if root.starts_with(home.join("Library")) {
        return Some("the Library folder is never searched");
    }
    // Only what is below home counts: the way to it is not the user's choice.
    let top = if root.starts_with(home) {
        home
    } else {
        Path::new("/")
    };
    root.ancestors()
        .take_while(|a| *a != top)
        .any(|a| skipped_folder(a, home))
        .then_some("packages, hidden folders and build folders are never searched")
}

struct Found {
    file: DupFile,
    inode: (u64, u64),
}

fn skipped_folder(path: &Path, home: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.starts_with('.')
        || PROGRAM_FOLDERS.contains(&name)
        || path == home.join("Library")
        || path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| PACKAGES.iter().any(|p| e.eq_ignore_ascii_case(p)))
        // A virtualenv by any name.
        || path.join("pyvenv.cfg").is_file()
}

/// Every file big enough to look at, on the root's volume only.
fn walk(root: &Path, policy: &Policy, work: &Work, cancel: &AtomicBool) -> Vec<Found> {
    use std::os::macos::fs::MetadataExt as _;
    use std::os::unix::fs::MetadataExt as _;
    let home = policy.home();
    let mut out = Vec::new();
    let Ok(top) = fs::symlink_metadata(root) else {
        return out;
    };
    if why_not(root, home).is_some() {
        return out;
    }
    // shortcut: one thread lists the folders; go parallel if it shows.
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(md) = fs::symlink_metadata(&path) else {
                continue;
            };
            if md.is_dir() {
                if md.dev() == top.dev() && !skipped_folder(&path, home) {
                    stack.push(path);
                }
            } else if md.is_file()
                && md.len() >= MIN_DUPLICATE_BYTES
                && md.st_flags() & DATALESS == 0
                && policy.classify(&path) != Safety::Protected
            {
                work.step();
                out.push(Found {
                    file: DupFile {
                        path,
                        size: md.len(),
                        disk: md.blocks() * 512,
                        mtime: md.mtime(),
                        nanos: md.mtime_nsec(),
                        shares_with: None,
                    },
                    inode: (md.dev(), md.ino()),
                });
            }
        }
    }
    out
}

/// Hash of the first `limit` bytes; `None` if unreadable or cancelled.
fn hash(path: &Path, limit: u64, cancel: &AtomicBool) -> Option<blake3::Hash> {
    let mut file = File::open(path).ok()?.take(limit);
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return Some(hasher.finalize());
        }
        hasher.update(&buf[..n]);
    }
}

/// Split each group by the hash of its files' first `limit` bytes.
fn refine(
    groups: Vec<Vec<Found>>,
    limit: u64,
    work: &Work,
    cancel: &AtomicBool,
) -> Vec<Vec<Found>> {
    let total = groups.iter().map(Vec::len).sum();
    work.stage(0, total, "comparing files");
    let mut out = Vec::new();
    for group in groups {
        let hashed: Vec<(Option<blake3::Hash>, Found)> = crate::bg::walk_pool().install(|| {
            group
                .into_par_iter()
                .map(|f| {
                    let h = hash(&f.file.path, limit, cancel);
                    work.step();
                    (h, f)
                })
                .collect()
        });
        let mut by: HashMap<blake3::Hash, Vec<Found>> = HashMap::new();
        for (h, f) in hashed {
            if let Some(h) = h {
                by.entry(h).or_default().push(f);
            }
        }
        out.extend(by.into_values().filter(|g| g.len() > 1));
    }
    out
}

/// Order a group by path, note which copies share blocks, pick the kept one.
fn finish(mut group: Vec<Found>) -> DupGroup {
    group.sort_by(|a, b| a.file.path.cmp(&b.file.path));
    let mut inodes: HashMap<(u64, u64), usize> = HashMap::new();
    let mut clones: HashMap<u64, usize> = HashMap::new();
    let mut files = Vec::new();
    for (i, mut found) in group.into_iter().enumerate() {
        let clone = clone_facts(&found.file.path).filter(|f| f.refcnt > 1);
        found.file.shares_with = inodes
            .get(&found.inode)
            .or_else(|| clone.and_then(|c| clones.get(&c.clone_id)))
            .copied();
        inodes.entry(found.inode).or_insert(i);
        if let Some(c) = clone {
            clones.entry(c.clone_id).or_insert(i);
        }
        files.push(found.file);
    }
    let mut group = DupGroup { files, keep: 0 };
    // A copy that shares blocks is the kept one if there is one: removing it
    // would free nothing anyway.
    let shared: Vec<usize> = (0..group.files.len())
        .filter(|i| group.shares(*i))
        .collect();
    let pool = if shared.is_empty() {
        (0..group.files.len()).collect()
    } else {
        shared
    };
    let by_age = |i: &usize| (group.files[*i].mtime, *i);
    let keep = match KEEP_DEFAULT {
        Keep::Oldest => pool.into_iter().min_by_key(by_age),
        Keep::Newest => pool.into_iter().max_by_key(by_age),
    };
    group.keep = keep.unwrap_or(0);
    group
}

/// The groups under `root`, the largest gain first; nothing if cancelled.
pub fn find_duplicates(
    root: &Path,
    policy: &Policy,
    work: &Work,
    cancel: &AtomicBool,
) -> Vec<DupGroup> {
    work.begin("looking for large files", 0);
    let mut by_size: HashMap<u64, Vec<Found>> = HashMap::new();
    for found in walk(root, policy, work, cancel) {
        by_size.entry(found.file.size).or_default().push(found);
    }
    let same_size = by_size.into_values().filter(|g| g.len() > 1).collect();
    let same_start = refine(same_size, HEADER_HASH_BYTES as u64, work, cancel);
    let same = refine(same_start, u64::MAX, work, cancel);
    if cancel.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let mut groups: Vec<DupGroup> = same.into_iter().map(finish).collect();
    groups.sort_by(|a, b| {
        b.reclaimable()
            .cmp(&a.reclaimable())
            .then_with(|| a.files[0].path.cmp(&b.files[0].path))
    });
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIG: usize = MIN_DUPLICATE_BYTES as usize;

    fn home() -> (tempfile::TempDir, PathBuf, Policy) {
        let d = tempfile::tempdir().unwrap();
        let home = d.path().canonicalize().unwrap().join("home");
        fs::create_dir_all(&home).unwrap();
        let policy = Policy::new(&home, &home.join("held"));
        (d, home, policy)
    }

    fn put(path: &Path, fill: u8, len: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![fill; len]).unwrap();
    }

    fn find(root: &Path, policy: &Policy) -> Vec<DupGroup> {
        find_duplicates(root, policy, &Work::new(), &AtomicBool::new(false))
    }

    fn names(g: &DupGroup) -> Vec<String> {
        g.files
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn equal_content_is_a_group_and_equal_size_alone_is_not() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 1, BIG);
        put(&home.join("w/sub/b"), 1, BIG);
        put(&home.join("w/c"), 2, BIG);
        // Differs only past the header.
        let mut late = vec![1u8; BIG];
        late[BIG - 1] = 9;
        fs::write(home.join("w/d"), late).unwrap();
        let groups = find(&home.join("w"), &policy);
        assert_eq!(groups.len(), 1);
        assert_eq!(names(&groups[0]), ["a", "b"]);
        assert!(groups[0].reclaimable() >= MIN_DUPLICATE_BYTES);
    }

    #[test]
    fn a_clone_pair_reclaims_nothing() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 3, BIG);
        let ok = std::process::Command::new("/bin/cp")
            .arg("-c")
            .args([home.join("w/a"), home.join("w/b")])
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let g = &find(&home, &policy)[0];
        assert_eq!(g.files[1].shares_with, Some(0));
        assert_eq!(g.reclaimable(), 0);
    }

    #[test]
    fn a_hard_link_reclaims_nothing() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 4, BIG);
        fs::hard_link(home.join("w/a"), home.join("w/b")).unwrap();
        let g = &find(&home, &policy)[0];
        assert_eq!(g.files[1].shares_with, Some(0));
        assert_eq!(g.reclaimable(), 0);
    }

    #[test]
    fn below_the_minimum_is_ignored() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 1, BIG - 1);
        put(&home.join("w/b"), 1, BIG - 1);
        assert!(find(&home, &policy).is_empty());
    }

    #[test]
    fn packages_libraries_and_protected_are_skipped() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 1, BIG);
        for other in [
            "w/X.app/Contents/b",
            "w/P.photoslibrary/b",
            "w/.git/b",
            "w/node_modules/b",
            "Library/b",
            ".ssh/b",
        ] {
            put(&home.join(other), 1, BIG);
        }
        std::os::unix::fs::symlink(home.join("w/a"), home.join("w/link")).unwrap();
        assert!(find(&home, &policy).is_empty());
        assert!(find(&home.join("Library"), &policy).is_empty());
    }

    #[test]
    fn cancel_stops() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 1, BIG);
        put(&home.join("w/b"), 1, BIG);
        let groups = find_duplicates(&home, &policy, &Work::new(), &AtomicBool::new(true));
        assert!(groups.is_empty());
    }

    #[test]
    fn the_oldest_is_kept() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 1, BIG);
        put(&home.join("w/b"), 1, BIG);
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        File::options()
            .write(true)
            .open(home.join("w/b"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(find(&home, &policy)[0].keep, 1);
    }

    #[test]
    fn program_files_and_insides_of_packages_are_never_searched() {
        let (_d, home, policy) = home();
        for f in [
            ".cache/a",
            "p/.venv/a",
            "p/env/a",
            "p/target/a",
            "p/build/a",
            "p/repo.git/a",
            "L.fcpbundle/ev/a",
            "L.fcpbundle/ev/b",
        ] {
            put(&home.join(f), 1, BIG);
        }
        std::fs::write(home.join("p/env/pyvenv.cfg"), "x").unwrap();
        assert!(find(&home, &policy).is_empty());
        for root in ["L.fcpbundle/ev", "p/target", "Library"] {
            assert!(why_not(&home.join(root), &home).is_some(), "{root}");
        }
        assert!(why_not(&home.join("p"), &home).is_none());
        assert!(find(&home.join("L.fcpbundle/ev"), &policy).is_empty());
    }

    #[test]
    fn the_kept_copy_is_one_that_shares_blocks() {
        let (_d, home, policy) = home();
        put(&home.join("w/a"), 5, BIG);
        put(&home.join("w/b"), 5, BIG);
        fs::hard_link(home.join("w/b"), home.join("w/c")).unwrap();
        let g = &find(&home, &policy)[0];
        assert!(g.shares(g.keep) && !g.shares(0));
    }
}
