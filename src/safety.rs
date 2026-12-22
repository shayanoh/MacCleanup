use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Safety {
    /// Rebuildable or disposable (caches, logs, build artifacts).
    Safe,
    /// Inside the home folder but needs a human decision.
    Caution,
    /// Never offered for deletion.
    Protected,
}

/// The hard-coded deny-list. Everything outside the home folder is protected;
/// inside it, sensitive folders are protected and only known-disposable
/// locations are `Safe`.
#[derive(Clone, Debug)]
pub struct Policy {
    home: PathBuf,
    holding: PathBuf,
    /// Extra folders whose children count as app locations (tests only: the
    /// real ones are `/Applications` and `/Library`, which tests cannot use).
    extra_roots: Vec<PathBuf>,
    /// Paths outside home that the Uninstall and Leftovers pages found for an
    /// app (and everything inside them). Nothing else outside home is ever
    /// offered, whatever its name.
    allowed: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
    /// Entries of the temporary, per-user cache and log folders that the
    /// Caches & Projects page listed (and everything inside them). Apple-named
    /// ones are in it too: they are rebuilt on demand and listed hand-only.
    temp_allowed: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
}

const PROTECTED_TOP_LEVEL: &[&str] = &[
    "Library",
    "Documents",
    "Desktop",
    "Pictures",
    "Movies",
    "Music",
    "Applications",
    "Public",
];

/// `~/Library` folders that are protected themselves (but not their children).
const PROTECTED_LIBRARY_SELF: &[&str] = &[
    "Keychains",
    "Preferences",
    "Mobile Documents",
    "Application Support",
    "Containers",
    "Group Containers",
    "Mail",
    "Messages",
    "Safari",
    "Cookies",
    "Accounts",
    "Calendars",
    "Photos",
    "Metadata",
];

/// App data folders inside `~/Library/Containers` and `~/Library/Group
/// Containers` that are protected including everything inside.
const PROTECTED_APP_DATA: &[(&str, &str)] = &[
    ("Containers", "com.docker.docker"),
    ("Group Containers", "group.com.docker"),
];

/// `~/Library` folders that are protected including everything inside.
const PROTECTED_LIBRARY_TREE: &[&str] = &[
    "Keychains",
    "Preferences",
    "Mobile Documents",
    "Mail",
    "Messages",
    "Safari",
    "Cookies",
    "Accounts",
    "Calendars",
];

/// iCloud Drive's Downloads, under the home folder.
pub const ICLOUD_DOWNLOADS: &str = "Library/Mobile Documents/com~apple~CloudDocs/Downloads";

const PROTECTED_SECRET_DIRS: &[&str] = &[".ssh", ".gnupg", ".aws", ".kube"];
const PROTECTED_SUFFIXES: &[&str] = &[".photoslibrary", ".sparsebundle", ".sparseimage"];
const SAFE_DIR_NAMES: &[&str] = &["node_modules", ".next", ".turbo", "DerivedData"];

/// App cache folders that can hold more than rebuildable scraps: offline
/// music, saved media, downloaded models, synced files. Matched as lowercase
/// fragments of the folder name (bundle ids included).
const OFFLINE_DATA_HINTS: &[&str] = &[
    // Music, video, reading and chat apps that keep downloads or media.
    "spotify",
    "telegram",
    "keepcoder",
    "whatsapp",
    "signal",
    "netflix",
    "plex",
    "audible",
    "kindle",
    "deezer",
    "tidal",
    "soundcloud",
    "podcast",
    "com.apple.music",
    "com.apple.tv",
    "steam",
    // Sync clients: the cache can be the only local copy of a file.
    "dropbox",
    "onedrive",
    "drivefs",
    "pcloud",
    "syncthing",
    "lightroom",
    // Downloaded machine-learning models: large and slow to fetch again.
    "huggingface",
    "whisper",
    "torch",
    "lm-studio",
    "ollama",
    "mlx",
    "transformers",
    "gpt4all",
    "diffusers",
    "modelscope",
];

/// Does a cache folder with this name probably hold offline downloads or
/// saved media that is slow or impossible to get back? Such folders may still
/// be deleted, but they are never shown as safe. A hint counts only where a
/// word starts (`plex` matches `com.plexapp.x`, not `perplexity`).
pub fn keeps_offline_data(name: &str) -> bool {
    let name = name.to_lowercase();
    OFFLINE_DATA_HINTS.iter().any(|hint| {
        name.match_indices(hint).any(|(at, _)| {
            name[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
        })
    })
}

/// Canonicalize as much of `path` as exists, then append the rest unchanged.
fn canonicalize_lenient(path: &Path) -> PathBuf {
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    let mut tail: Vec<&OsStr> = Vec::new();
    let mut cur = path;
    loop {
        match cur.parent() {
            Some(parent) => {
                if let Some(name) = cur.file_name() {
                    tail.push(name);
                }
                if let Ok(mut base) = parent.canonicalize() {
                    for name in tail.iter().rev() {
                        base.push(name);
                    }
                    return base;
                }
                cur = parent;
            }
            None => return path.to_path_buf(),
        }
    }
}

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

impl Policy {
    pub fn new(home: &Path, holding: &Path) -> Policy {
        Policy {
            home: canonicalize_lenient(home),
            holding: canonicalize_lenient(holding),
            extra_roots: Vec::new(),
            allowed: Default::default(),
            temp_allowed: Default::default(),
        }
    }

    /// Did the Uninstall/Leftovers pages find this path (or a folder above it)
    /// for a non-Apple app?
    fn found_for_an_app(&self, path: &Path) -> bool {
        let allowed = self.allowed.lock().unwrap_or_else(|e| e.into_inner());
        Self::listed(&allowed, path) && !crate::catalog::apppolicy::is_apple_path(path)
    }

    /// Is `path` one of the found paths, or inside one? A receipt file must
    /// itself be listed: no folder above it may stand for it.
    fn listed(allowed: &[PathBuf], path: &Path) -> bool {
        if crate::catalog::apppolicy::receipt_file_id(path).is_some() {
            return allowed.iter().any(|a| a == path);
        }
        allowed.iter().any(|a| path.starts_with(a))
    }

    /// Replace the set of outside-home paths this feature found. Apple's and
    /// the system's paths stay protected even inside it.
    pub fn allow_outside(&self, paths: Vec<PathBuf>) {
        *self.allowed.lock().unwrap_or_else(|e| e.into_inner()) = paths;
    }

    /// Replace the set of temporary-folder entries the list found. Kept apart
    /// from [`allow_outside`](Self::allow_outside): the two pages replace
    /// their own sets and neither may drop the other's.
    pub fn allow_temp(&self, paths: Vec<PathBuf>) {
        *self.temp_allowed.lock().unwrap_or_else(|e| e.into_inner()) = paths;
    }

    /// Did the Temporary files list offer this path (or a folder above it)?
    /// Such an entry is never escalated: it is yours, in a folder you can write.
    pub fn is_temp_entry(&self, path: &Path) -> bool {
        self.temp_allowed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|a| path.starts_with(a))
    }

    /// Treat the children of `root` as app locations outside home (tests).
    #[cfg(test)]
    pub fn with_extra_root(mut self, root: &Path) -> Policy {
        self.extra_roots.push(canonicalize_lenient(root));
        self
    }

    /// The home folder this policy protects around.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// Lexical classification of an absolute path (no filesystem access).
    pub fn classify(&self, path: &Path) -> Safety {
        if !path.is_absolute() || has_parent_dir(path) {
            return Safety::Protected;
        }
        // The holding folder, anything inside it, and anything containing it.
        if path.starts_with(&self.holding) || self.holding.starts_with(path) {
            return Safety::Protected;
        }
        let Ok(rel) = path.strip_prefix(&self.home) else {
            if self
                .extra_roots
                .iter()
                .any(|r| path.starts_with(r) && path != r.as_path())
            {
                return Safety::Caution;
            }
            if self
                .temp_allowed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .any(|a| path.starts_with(a))
            {
                return Safety::Caution;
            }
            // Outside home only what the Uninstall/Leftovers pages found for an
            // app is offered (and what is inside it), never Apple's or the
            // system's.
            let allowed = self.allowed.lock().unwrap_or_else(|e| e.into_inner());
            if Self::listed(&allowed, path) && !crate::catalog::apppolicy::is_apple_path(path) {
                return Safety::Caution;
            }
            return Safety::Protected;
        };
        let comps: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if comps.is_empty() {
            return Safety::Protected; // home itself
        }
        if comps
            .iter()
            .any(|c| PROTECTED_SUFFIXES.iter().any(|s| c.ends_with(s)))
        {
            return Safety::Protected;
        }
        let first = comps[0].as_str();
        if comps.len() == 1 && PROTECTED_TOP_LEVEL.contains(&first) {
            return Safety::Protected;
        }
        if PROTECTED_SECRET_DIRS.contains(&first) {
            return Safety::Protected;
        }
        if first == ".config" && comps.get(1).map(String::as_str) == Some("gcloud") {
            return Safety::Protected;
        }
        if first == "Library" && comps.len() >= 2 {
            let second = comps[1].as_str();
            if comps.len() == 2 && PROTECTED_LIBRARY_SELF.contains(&second) {
                return Safety::Protected;
            }
            // Preferences, Cookies and the like are protected as a whole, but
            // a file the Uninstall/Leftovers pages found for one app (its
            // `com.foo.app.plist`) can go with that app. Apple's never can.
            if PROTECTED_LIBRARY_TREE.contains(&second) {
                // An installer the Installers list found in iCloud Drive's
                // Downloads: that file and nothing else.
                let icloud = self.home.join(ICLOUD_DOWNLOADS);
                if path != icloud && path.starts_with(&icloud) && self.is_temp_entry(path) {
                    return Safety::Caution;
                }
                return if comps.len() >= 3 && self.found_for_an_app(path) {
                    Safety::Caution
                } else {
                    Safety::Protected
                };
            }
            // Docker Desktop's VM disk lives here: it is only ever shrunk
            // through Docker itself, never deleted as a file.
            if comps.len() >= 3
                && PROTECTED_APP_DATA
                    .iter()
                    .any(|(folder, name)| second == *folder && comps[2] == *name)
            {
                return Safety::Protected;
            }
        }

        // A cache that may hold offline downloads or saved media: deletable,
        // but never shown as safe.
        let app_cache = if first == "Library" && comps.len() >= 3 && comps[1] == "Caches" {
            Some(comps[2].as_str())
        } else if first == ".cache" && comps.len() >= 2 {
            Some(comps[1].as_str())
        } else {
            None
        };
        if app_cache.is_some_and(keeps_offline_data) {
            return Safety::Caution;
        }

        // Known-disposable locations.
        if first == "Library" && comps.len() >= 3 && matches!(comps[1].as_str(), "Caches" | "Logs")
        {
            return Safety::Safe;
        }
        if first == ".cache" && comps.len() >= 2 {
            return Safety::Safe;
        }
        if first == ".npm" {
            return Safety::Safe;
        }
        if comps.iter().any(|c| SAFE_DIR_NAMES.contains(&c.as_str())) {
            return Safety::Safe;
        }
        Safety::Caution
    }

    /// Classify using the real location: the parent directory is resolved
    /// through symlinks, the final component is not (so a symlink is judged
    /// as the link itself, never as its target).
    pub fn classify_real(&self, path: &Path) -> Safety {
        if !path.is_absolute() || has_parent_dir(path) {
            return Safety::Protected;
        }
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Safety::Protected;
        };
        match parent.canonicalize() {
            Ok(real_parent) => self.classify(&real_parent.join(name)),
            Err(_) => Safety::Protected,
        }
    }

    /// If `path` is a folder that contains something on the deny-list (for
    /// example `~/.config` holding `gcloud`), return that protected path.
    /// Moving or deleting such a folder would take the protected item with it.
    /// Known-disposable (`Safe`) folders are not walked, and symlinks inside
    /// are never followed.
    pub fn protected_descendant(&self, path: &Path) -> Option<PathBuf> {
        let (parent, name) = (path.parent()?, path.file_name()?);
        let real = parent.canonicalize().ok()?.join(name);
        if self.classify(&real) == Safety::Safe {
            return None;
        }
        if !fs::symlink_metadata(&real).ok()?.is_dir() {
            return None;
        }
        let mut stack = vec![real];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let child = entry.path();
                if self.classify(&child) == Safety::Protected {
                    return Some(child);
                }
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    stack.push(child);
                }
            }
        }
        None
    }

    pub fn can_mark(&self, path: &Path) -> bool {
        self.classify_real(path) != Safety::Protected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use tempfile::TempDir;

    struct Sandbox {
        _dir: TempDir,
        home: PathBuf,
        holding: PathBuf,
        policy: Policy,
    }

    fn sandbox() -> Sandbox {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap().join("home");
        fs::create_dir_all(&home).unwrap();
        let holding = home.join("ToBeDeleted");
        fs::create_dir_all(&holding).unwrap();
        let policy = Policy::new(&home, &holding);
        Sandbox {
            _dir: dir,
            home,
            holding,
            policy,
        }
    }

    #[test]
    fn only_a_listed_file_in_icloud_downloads_is_offered() {
        let home = Path::new("/Users/x");
        let policy = Policy::new(home, Path::new("/Users/x/held"));
        let dir = home.join(ICLOUD_DOWNLOADS);
        let listed = dir.join("a.dmg");
        let elsewhere = home.join("Library/Mobile Documents/other/b.dmg");
        policy.allow_temp(vec![listed.clone(), elsewhere.clone(), dir.clone()]);
        assert_eq!(policy.classify(&listed), Safety::Caution);
        assert_eq!(policy.classify(&elsewhere), Safety::Protected);
        assert_eq!(policy.classify(&dir), Safety::Protected);
        policy.allow_temp(Vec::new());
        assert_eq!(policy.classify(&listed), Safety::Protected);
    }

    #[test]
    fn a_receipt_pair_is_offered_only_when_listed_and_nothing_else_in_its_folder() {
        let s = sandbox();
        let f = |n: &str| PathBuf::from(format!("/private/var/db/receipts/{n}"));
        for n in ["dev.x.pkg.plist", "dev.x.pkg.bom", "com.apple.pkg.A.plist"] {
            assert_eq!(s.policy.classify(&f(n)), Safety::Protected, "unlisted {n}");
        }
        // Even a listed Apple receipt (a bug elsewhere) stays protected.
        s.policy.allow_outside(vec![
            f("dev.x.pkg.plist"),
            f("dev.x.pkg.bom"),
            f("com.apple.pkg.A.plist"),
            PathBuf::from("/private/var/db/receipts"),
        ]);
        assert_eq!(s.policy.classify(&f("dev.x.pkg.plist")), Safety::Caution);
        assert_eq!(s.policy.classify(&f("dev.x.pkg.bom")), Safety::Caution);
        assert_eq!(
            s.policy.classify(&f("com.apple.pkg.A.plist")),
            Safety::Protected
        );
        assert_eq!(s.policy.classify(&f("dev.y.pkg.plist")), Safety::Protected);
    }

    #[test]
    fn usr_local_is_offered_only_for_what_a_receipt_listed() {
        let s = sandbox();
        for p in [
            "/usr/local",
            "/usr/local/mysql-8.0",
            "/usr/local/bin/other",
            "/usr/localx",
        ] {
            assert_eq!(s.policy.classify(Path::new(p)), Safety::Protected, "{p}");
        }
        s.policy
            .allow_outside(vec![PathBuf::from("/usr/local/mysql-8.0")]);
        assert_eq!(
            s.policy.classify(Path::new("/usr/local/mysql-8.0")),
            Safety::Caution
        );
        assert_eq!(
            s.policy
                .classify(Path::new("/usr/local/mysql-8.0/bin/mysqld")),
            Safety::Caution
        );
        for p in [
            "/usr/local",
            "/usr/local/bin/other",
            "/usr/bin/ls",
            "/usr/localx",
        ] {
            assert_eq!(s.policy.classify(Path::new(p)), Safety::Protected, "{p}");
        }
    }

    #[test]
    fn outside_home_is_protected() {
        let s = sandbox();
        let sibling = s.home.parent().unwrap().join("sibling");
        for p in [
            PathBuf::from("/System/Library"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/"),
            sibling,
        ] {
            assert_eq!(s.policy.classify(&p), Safety::Protected, "{p:?}");
        }
    }

    #[test]
    fn home_and_top_level_user_folders_are_protected() {
        let s = sandbox();
        for name in ["", "Library", "Documents", "Desktop", "Pictures", "Movies"] {
            let p = s.home.join(name);
            assert_eq!(s.policy.classify(&p), Safety::Protected, "{p:?}");
        }
        assert_eq!(
            s.policy.classify(&s.home.join("Documents/notes.txt")),
            Safety::Caution
        );
    }

    #[test]
    fn caches_that_may_hold_offline_data_are_not_shown_as_safe() {
        let s = sandbox();
        let h = &s.home;
        for rel in [
            "Library/Caches/com.spotify.client",
            "Library/Caches/Spotify/PersistentCache/x",
            "Library/Caches/ru.keepcoder.Telegram",
            "Library/Caches/Telegram Desktop",
            "Library/Caches/net.whatsapp.WhatsApp",
            "Library/Caches/com.netflix.Netflix",
            "Library/Caches/com.plexapp.plexmediaserver",
            "Library/Caches/com.apple.Music",
            "Library/Caches/com.apple.podcasts",
            "Library/Caches/com.getdropbox.dropbox",
            ".cache/huggingface/hub/models--x",
            ".cache/whisper/medium.pt",
            ".cache/torch",
            ".cache/lm-studio",
        ] {
            assert_eq!(s.policy.classify(&h.join(rel)), Safety::Caution, "{rel}");
            // Deletion is never denied; the folder has to exist to be resolved.
            fs::create_dir_all(h.join(rel)).unwrap();
            assert!(s.policy.can_mark(&h.join(rel)), "never denied: {rel}");
        }
    }

    #[test]
    fn ordinary_rebuildable_caches_stay_safe() {
        let s = sandbox();
        let h = &s.home;
        for rel in [
            "Library/Caches/Homebrew",
            "Library/Caches/go-build",
            "Library/Caches/pip",
            "Library/Caches/com.google.Chrome",
            ".cache/uv",
            ".npm/_cacache",
        ] {
            assert_eq!(s.policy.classify(&h.join(rel)), Safety::Safe, "{rel}");
        }
    }

    #[test]
    fn offline_data_hint_ignores_case_and_matches_bundle_ids() {
        for name in [
            "Spotify",
            "spotify",
            "com.spotify.client",
            "ru.keepcoder.Telegram",
            "com.plexapp.plexmediaserver",
            "SteamPlayer",
            "steam",
            "org.signalapp.Signal",
            "huggingface",
            "mlx",
            "transformers",
            "gpt4all",
            "diffusers",
            "modelscope",
            "pCloud Drive",
            "com.getdropbox.dropbox",
        ] {
            assert!(keeps_offline_data(name), "{name}");
        }
        for name in ["Homebrew", "go-build", "", "uv"] {
            assert!(!keeps_offline_data(name), "{name}");
        }
    }

    #[test]
    fn offline_data_hint_matches_the_start_of_a_word_not_any_substring() {
        // These only contain a hint in the middle of a word.
        for name in [
            "ai.perplexity.mac",
            "Complex",
            "com.example.Mastorch",
            "Designal",
        ] {
            assert!(!keeps_offline_data(name), "{name}");
        }
    }

    #[test]
    fn library_sensitive_dirs_protected() {
        let s = sandbox();
        let lib = s.home.join("Library");
        assert_eq!(
            s.policy.classify(&lib.join("Keychains/login.keychain-db")),
            Safety::Protected
        );
        assert_eq!(s.policy.classify(&lib.join("Mail/x")), Safety::Protected);
        assert_eq!(
            s.policy.classify(&lib.join("Application Support")),
            Safety::Protected
        );
        assert_eq!(
            s.policy.classify(&lib.join("Application Support/Foo")),
            Safety::Caution
        );
    }

    #[test]
    fn secrets_protected() {
        let s = sandbox();
        assert_eq!(
            s.policy.classify(&s.home.join(".ssh/id_rsa")),
            Safety::Protected
        );
        assert_eq!(
            s.policy.classify(&s.home.join(".config/gcloud/creds")),
            Safety::Protected
        );
    }

    #[test]
    fn vault_images_protected() {
        let s = sandbox();
        for rel in [
            "Pictures/Photos Library.photoslibrary",
            "Pictures/Photos Library.photoslibrary/database/x",
            "x/Vault.sparseimage",
            "x/Library.sparsebundle",
        ] {
            let p = s.home.join(rel);
            assert_eq!(s.policy.classify(&p), Safety::Protected, "{p:?}");
        }
    }

    #[test]
    fn known_caches_are_safe() {
        let s = sandbox();
        for rel in [
            "Library/Caches/com.foo",
            "Library/Logs/x.log",
            ".cache/uv",
            ".npm",
            "proj/node_modules",
            "proj/.next",
            "proj/.turbo",
            "proj/DerivedData",
        ] {
            let p = s.home.join(rel);
            assert_eq!(s.policy.classify(&p), Safety::Safe, "{p:?}");
        }
    }

    #[test]
    fn holding_folder_protected() {
        let s = sandbox();
        assert_eq!(s.policy.classify(&s.holding), Safety::Protected);
        assert_eq!(
            s.policy.classify(&s.holding.join("items/1/a")),
            Safety::Protected
        );
    }

    #[test]
    fn docker_desktop_data_is_protected() {
        let s = sandbox();
        for rel in [
            "Library/Containers/com.docker.docker",
            "Library/Containers/com.docker.docker/Data",
            "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw",
            "Library/Group Containers/group.com.docker",
            "Library/Group Containers/group.com.docker/settings-store.json",
        ] {
            assert_eq!(
                s.policy.classify(&s.home.join(rel)),
                Safety::Protected,
                "{rel}"
            );
        }
        // Another app's container is not touched by this rule.
        assert_ne!(
            s.policy
                .classify(&s.home.join("Library/Containers/com.other.app/Data/x")),
            Safety::Protected
        );
    }

    #[test]
    fn folder_holding_docker_raw_is_refused_whole() {
        let s = sandbox();
        let dir = s
            .home
            .join("Library/Containers/com.docker.docker/Data/vms/0/data");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Docker.raw"), b"x").unwrap();
        let outer = s.home.join("Library/Containers/com.docker.docker");
        assert!(!s.policy.can_mark(&outer));
        assert_eq!(
            s.policy.protected_descendant(&dir),
            Some(dir.join("Docker.raw"))
        );
    }

    #[test]
    fn ancestor_of_holding_is_protected() {
        let s = sandbox();
        let holding = s.home.join("work/hold");
        fs::create_dir_all(&holding).unwrap();
        let policy = Policy::new(&s.home, &holding);
        assert_eq!(policy.classify(&s.home.join("work")), Safety::Protected);
        assert_eq!(policy.classify(&s.home.join("other")), Safety::Caution);
    }

    #[test]
    fn relative_and_dotdot_paths_protected() {
        let s = sandbox();
        assert_eq!(s.policy.classify(&PathBuf::from("foo")), Safety::Protected);
        assert_eq!(s.policy.classify(&s.home.join("../x")), Safety::Protected);
        assert_eq!(
            s.policy.classify_real(&PathBuf::from("foo")),
            Safety::Protected
        );
        assert!(!s.policy.can_mark(&PathBuf::from("foo")));
    }

    #[test]
    fn similar_prefix_is_not_a_match() {
        let s = sandbox();
        // "Library2" must not be treated as "Library".
        assert_eq!(
            s.policy.classify(&s.home.join("Library2/x")),
            Safety::Caution
        );
    }

    #[test]
    fn symlink_into_protected_parent_refused() {
        let s = sandbox();
        let caches = s.home.join("Library/Caches");
        fs::create_dir_all(&caches).unwrap();
        fs::create_dir_all(s.home.join("Documents")).unwrap();
        symlink(s.home.join("Documents"), caches.join("link")).unwrap();

        // The link itself is judged as a link inside Caches.
        assert_eq!(s.policy.classify_real(&caches.join("link")), Safety::Safe);
        // Going through the link lands in Documents, which is not Safe.
        assert_eq!(
            s.policy.classify_real(&caches.join("link/notes.txt")),
            Safety::Caution
        );

        // A symlink that escapes home is protected.
        let outside = s.home.parent().unwrap().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(s.home.join("proj")).unwrap();
        symlink(&outside, s.home.join("proj/escape")).unwrap();
        assert_eq!(
            s.policy.classify_real(&s.home.join("proj/escape/file")),
            Safety::Protected
        );
        assert!(!s.policy.can_mark(&s.home.join("proj/escape/file")));
    }

    #[test]
    fn protected_descendant_found_in_caution_folder() {
        let s = sandbox();
        let creds = s.home.join(".config/gcloud/creds");
        fs::create_dir_all(creds.parent().unwrap()).unwrap();
        fs::write(&creds, "secret").unwrap();
        assert_eq!(
            s.policy.protected_descendant(&s.home.join(".config")),
            Some(s.home.join(".config/gcloud"))
        );
    }

    #[test]
    fn vault_inside_a_project_is_found() {
        let s = sandbox();
        let vault = s.home.join("proj/Photos.photoslibrary");
        fs::create_dir_all(vault.join("database")).unwrap();
        assert_eq!(
            s.policy.protected_descendant(&s.home.join("proj")),
            Some(vault)
        );
    }

    #[test]
    fn plain_folder_has_no_protected_descendant() {
        let s = sandbox();
        fs::create_dir_all(s.home.join("proj/a/b")).unwrap();
        fs::write(s.home.join("proj/a/b/c.txt"), "x").unwrap();
        assert_eq!(s.policy.protected_descendant(&s.home.join("proj")), None);
        // A plain file has no descendants.
        assert_eq!(
            s.policy
                .protected_descendant(&s.home.join("proj/a/b/c.txt")),
            None
        );
    }

    #[test]
    fn safe_folders_skip_the_walk() {
        let s = sandbox();
        let nested = s.home.join("proj/node_modules/pkg/.ssh");
        fs::create_dir_all(&nested).unwrap();
        // node_modules is known-disposable (Safe); the walk is skipped.
        assert_eq!(
            s.policy
                .protected_descendant(&s.home.join("proj/node_modules")),
            None
        );
    }

    #[test]
    fn symlinks_inside_are_not_followed() {
        let s = sandbox();
        fs::create_dir_all(s.home.join(".ssh")).unwrap();
        fs::create_dir_all(s.home.join("proj")).unwrap();
        symlink(s.home.join(".ssh"), s.home.join("proj/link")).unwrap();
        assert_eq!(s.policy.protected_descendant(&s.home.join("proj")), None);
    }

    #[test]
    fn missing_path_has_no_protected_descendant() {
        let s = sandbox();
        assert_eq!(s.policy.protected_descendant(&s.home.join("nope")), None);
    }
}

#[cfg(test)]
mod app_location_tests {
    use super::*;

    #[test]
    fn an_apps_own_preferences_file_can_go_with_the_app_but_nothing_else_in_preferences() {
        let home = Path::new("/Users/x");
        let p = Policy::new(home, Path::new("/Users/x/hold"));
        let prefs = home.join("Library/Preferences");
        for f in [
            "com.foo.app.plist",
            "com.other.plist",
            ".GlobalPreferences.plist",
        ] {
            assert_eq!(p.classify(&prefs.join(f)), Safety::Protected, "{f}");
        }
        p.allow_outside(vec![
            prefs.join("com.foo.app.plist"),
            prefs.join("com.apple.thing.plist"),
            home.join("Library/Cookies/com.foo.app.binarycookies"),
        ]);
        assert_eq!(
            p.classify(&prefs.join("com.foo.app.plist")),
            Safety::Caution
        );
        assert_eq!(
            p.classify(&home.join("Library/Cookies/com.foo.app.binarycookies")),
            Safety::Caution
        );
        assert_eq!(
            p.classify(&prefs.join("com.other.plist")),
            Safety::Protected
        );
        assert_eq!(
            p.classify(&prefs.join("com.apple.thing.plist")),
            Safety::Protected,
            "Apple's stays protected even if listed"
        );
        assert_eq!(p.classify(&prefs), Safety::Protected, "the folder itself");
    }

    #[test]
    fn policy_allows_only_what_was_found_for_an_app() {
        let p = Policy::new(Path::new("/Users/x"), Path::new("/Users/x/hold"));
        assert_eq!(
            p.classify(Path::new("/Applications/Foo.app")),
            Safety::Protected,
            "nothing outside home is offered until a page found it"
        );
        p.allow_outside(vec![
            "/Applications/Foo.app".into(),
            "/Applications/Safari.app".into(),
        ]);
        assert_eq!(
            p.classify(Path::new("/Applications/Foo.app")),
            Safety::Caution
        );
        assert_eq!(
            p.classify(Path::new("/Applications/Foo.app/Contents/MacOS")),
            Safety::Caution,
            "what is inside an allowed app goes with it"
        );
        assert_eq!(
            p.classify(Path::new("/Applications/Bar.app")),
            Safety::Protected
        );
        assert_eq!(
            p.classify(Path::new("/Library/Preferences/.GlobalPreferences.plist")),
            Safety::Protected
        );
        assert_eq!(p.classify(Path::new("/etc/hosts")), Safety::Protected);
        assert_eq!(
            p.classify(Path::new("/Applications/Safari.app")),
            Safety::Protected,
            "Apple's apps stay protected even if listed"
        );
        assert_eq!(
            p.classify(Path::new("/Applications/Foo.app/../Safari.app")),
            Safety::Protected
        );
    }

    #[test]
    fn listed_temp_entries_are_offered_as_caution() {
        let (home, holding) = (Path::new("/home/u"), Path::new("/home/u/hold"));
        let p = Policy::new(home, holding);
        let entry = Path::new("/private/var/folders/xx/C/com.apple.thumbs");
        assert_eq!(
            p.classify(entry),
            Safety::Protected,
            "not before it is listed"
        );
        p.allow_temp(vec![entry.into()]);
        assert_eq!(
            p.classify(entry),
            Safety::Caution,
            "Apple-named, but listed"
        );
        assert_eq!(p.classify(&entry.join("db/file")), Safety::Caution);
    }

    #[test]
    fn unlisted_siblings_and_the_root_stay_protected() {
        let p = Policy::new(Path::new("/home/u"), Path::new("/home/u/hold"));
        p.allow_temp(vec!["/private/tmp/listed".into()]);
        assert_eq!(p.classify(Path::new("/private/tmp")), Safety::Protected);
        assert_eq!(
            p.classify(Path::new("/private/tmp/other")),
            Safety::Protected
        );
        assert_eq!(
            p.classify(Path::new("/private/tmp/listedx")),
            Safety::Protected
        );
    }

    #[test]
    fn allow_temp_does_not_replace_the_apps_set() {
        let p = Policy::new(Path::new("/home/u"), Path::new("/home/u/hold"));
        p.allow_outside(vec!["/Applications/Foo.app".into()]);
        p.allow_temp(vec!["/private/tmp/listed".into()]);
        assert_eq!(
            p.classify(Path::new("/Applications/Foo.app")),
            Safety::Caution
        );
        assert_eq!(
            p.classify(Path::new("/private/tmp/listed")),
            Safety::Caution
        );
        p.allow_outside(Vec::new());
        assert_eq!(
            p.classify(Path::new("/private/tmp/listed")),
            Safety::Caution
        );
    }
}
