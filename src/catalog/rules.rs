//! The rule catalog (`data/catalog/`, refreshed by `scripts/sync-catalog.py`):
//! Homebrew's cask data and Kudu's cache rules, compiled in. The data only
//! names candidates; the path rules here, `Policy` and the usual checks decide.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::Deserialize;

const CASKS: &str = include_str!("../../data/catalog/casks.jsonl");

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Cask {
    #[serde(rename = "t")]
    pub token: String,
    /// App bundle file names.
    #[serde(rename = "a", default)]
    pub apps: Vec<String>,
    #[serde(rename = "q", default)]
    pub quit: Vec<String>,
    #[serde(rename = "p", default)]
    pub pkgutil: Vec<String>,
    #[serde(rename = "l", default)]
    pub launchctl: Vec<String>,
    #[serde(rename = "z", default)]
    pub zap: Vec<String>,
}

fn lines<T: serde::de::DeserializeOwned>(text: &str) -> Vec<T> {
    text.lines()
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(x) => Some(x),
            Err(e) => {
                log::warn!("catalog line skipped: {e}");
                None
            }
        })
        .collect()
}

/// Every shipped cask, parsed once.
pub fn casks() -> &'static [Cask] {
    static CACHE: OnceLock<Vec<Cask>> = OnceLock::new();
    CACHE.get_or_init(|| lines(CASKS))
}

/// Where `~` and `/Library` point (a sandbox in tests).
#[derive(Clone, Copy, Debug)]
pub struct Roots<'a> {
    pub home: &'a Path,
    pub lib: &'a Path,
}

const SYSTEM_LIBRARY: &[&str] = &[
    "Application Support",
    "Caches",
    "Preferences",
    "LaunchAgents",
    "LaunchDaemons",
    "PrivilegedHelperTools",
    "PreferencePanes",
    "Logs",
];
const SECRET_DIRS: &[&str] = &[".ssh", ".gnupg", ".aws", ".kube"];
const MIN_DOT_NAME: usize = 5;
const MIN_GLOB_PREFIX: usize = 5;

/// The base folder and the components below it, if the pattern has a shape
/// that may be offered. A `*` is allowed in the last component only, after at
/// least [`MIN_GLOB_PREFIX`] literal characters.
fn shape<'a, 'p>(pattern: &'p str, roots: &Roots<'a>) -> Option<(&'a Path, Vec<&'p str>)> {
    let (base, rest, home) = if let Some(rest) = pattern.strip_prefix("~/") {
        (roots.home, rest, true)
    } else {
        (roots.lib, pattern.strip_prefix("/Library/")?, false)
    };
    let parts: Vec<&str> = rest.split('/').collect();
    let (last, parents) = parts.split_last()?;
    if parts.iter().any(|p| matches!(*p, "" | "." | ".."))
        || parents.iter().any(|p| p.contains('*'))
        || (last.contains('*') && last.split('*').next()?.chars().count() < MIN_GLOB_PREFIX)
    {
        return None;
    }
    let first = parts[0];
    let ok = if !home {
        parts.len() >= 2 && SYSTEM_LIBRARY.contains(&first)
    } else {
        match first {
            "Library" => parts.len() >= 3,
            ".config" | ".cache" => parts.len() >= 2,
            ".local" => parts.len() >= 3 && parts[1] == "share",
            ".Trash" => false,
            _ => {
                first.starts_with('.')
                    && !SECRET_DIRS.contains(&first)
                    && first.chars().count() > MIN_DOT_NAME
            }
        }
    };
    ok.then_some((base, parts))
}

/// `*` matching on one file name.
fn matches_name(pattern: &str, name: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(last) = pieces.pop() else {
        return rest.is_empty();
    };
    for piece in pieces {
        match rest.find(piece) {
            Some(at) => rest = &rest[at + piece.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// Is `dir` really where it says, below `base`, with no link on the way?
fn unlinked(base: &Path, dir: &Path) -> bool {
    let (Ok(rel), Ok(real_base), Ok(real)) = (
        dir.strip_prefix(base),
        fs::canonicalize(base),
        fs::canonicalize(dir),
    ) else {
        return false;
    };
    real == real_base.join(rel)
}

/// The existing paths a catalog pattern names. A path that is a link is
/// returned as the link; a path reached through a linked folder is not
/// returned at all.
pub fn expand(pattern: &str, roots: &Roots) -> Vec<PathBuf> {
    let Some((base, parts)) = shape(pattern, roots) else {
        return Vec::new();
    };
    let Some((last, parents)) = parts.split_last() else {
        return Vec::new();
    };
    let dir = parents.iter().fold(base.to_path_buf(), |d, p| d.join(p));
    if !unlinked(base, &dir) {
        return Vec::new();
    }
    if !last.contains('*') {
        let path = dir.join(last);
        return if fs::symlink_metadata(&path).is_ok() {
            vec![path]
        } else {
            Vec::new()
        };
    }
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| matches_name(last, n))
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Words in a folder name that mean a browser, mail or password manager.
const PROFILE_WORDS: &[&str] = &[
    "chrome",
    "chromium",
    "firefox",
    "microsoft edge",
    "edgemac",
    "brave",
    "opera",
    "vivaldi",
    "company.thebrowser",
    "safari",
    "mail",
    "thunderbird",
    "outlook",
    "1password",
    "agilebits",
    "bitwarden",
    "lastpass",
    "dashlane",
    "keepass",
];
/// Library folders that hold nothing of the user's own.
const DISPOSABLE: &[&str] = &["Caches", "Logs", "Saved Application State", "HTTPStorages"];

/// Does this path likely hold a browser, mail or password-manager profile?
pub fn is_profile_data(path: &Path, roots: &Roots) -> bool {
    let Ok(rel) = path
        .strip_prefix(roots.home)
        .or_else(|_| path.strip_prefix(roots.lib))
    else {
        return false;
    };
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let disposable = parts
        .iter()
        .take(2)
        .any(|p| DISPOSABLE.iter().any(|d| d.eq_ignore_ascii_case(p)));
    !disposable
        && parts
            .iter()
            .any(|p| PROFILE_WORDS.iter().any(|w| p.contains(w)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (home, lib) = (root.join("home"), root.join("Library"));
        for f in [
            "home/Library/Caches/com.foo.app/x",
            "home/Library/Preferences/com.foo.app.plist",
            "home/Library/Preferences/com.foo.app.helper.plist",
            "home/Documents/keep",
            "home/.ssh/id",
            "home/.foorc",
            "Library/LaunchDaemons/com.foo.plist",
        ] {
            let p = root.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        (d, home, lib)
    }

    #[test]
    fn shipped_file_parses_and_is_not_empty() {
        assert_eq!(casks().len(), CASKS.lines().count());
        assert!(casks().len() > 1000);
        assert!(casks().iter().all(|c| !c.token.is_empty()));
    }

    #[test]
    fn every_shipped_path_has_an_allowed_shape() {
        let roots = Roots {
            home: Path::new("/h"),
            lib: Path::new("/l"),
        };
        for c in casks() {
            for z in &c.zap {
                assert!(shape(z, &roots).is_some(), "{}: {z}", c.token);
            }
        }
    }

    #[test]
    fn expand_finds_literal_and_last_component_glob() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("~/Library/Caches/com.foo.app", &r),
            [home.join("Library/Caches/com.foo.app")]
        );
        assert_eq!(
            expand("~/Library/Preferences/com.foo.*.plist", &r),
            [
                home.join("Library/Preferences/com.foo.app.helper.plist"),
                home.join("Library/Preferences/com.foo.app.plist")
            ]
        );
        assert_eq!(expand("~/.foorc", &r), [home.join(".foorc")]);
        assert!(expand("~/Library/Caches/com.gone", &r).is_empty());
    }

    #[test]
    fn expand_drops_dotdot_relative_outside_roots_mid_glob_and_broad_glob() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        for p in [
            "~/Library/Caches/../../Documents",
            "Library/Caches/com.foo.app",
            "~/Documents/keep",
            "/usr/local/x",
            "~/Library/*/com.foo.app",
            "~/Library/Caches/*",
            "~/Library/Preferences/com.*",
            "~/Library/Caches",
        ] {
            assert!(expand(p, &r).is_empty(), "{p}");
        }
    }

    #[test]
    fn expand_drops_secret_dirs() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        for p in ["~/.ssh", "~/.ssh/id", "~/.gnupg", "~/.aws", "~/.kube"] {
            assert!(expand(p, &r).is_empty(), "{p}");
        }
    }

    #[test]
    fn expand_maps_library_to_the_given_lib() {
        let (_d, home, lib) = sandbox();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("/Library/LaunchDaemons/com.foo.plist", &r),
            [lib.join("LaunchDaemons/com.foo.plist")]
        );
    }

    #[test]
    fn expand_returns_a_link_itself_and_never_goes_through_one() {
        let (_d, home, lib) = sandbox();
        std::os::unix::fs::symlink(
            home.join("Documents"),
            home.join("Library/Caches/com.linked"),
        )
        .unwrap();
        let r = Roots {
            home: &home,
            lib: &lib,
        };
        assert_eq!(
            expand("~/Library/Caches/com.linked", &r),
            [home.join("Library/Caches/com.linked")]
        );
        assert!(expand("~/Library/Caches/com.linked/keep", &r).is_empty());
    }

    #[test]
    fn profile_data_paths_are_flagged() {
        let r = Roots {
            home: Path::new("/h"),
            lib: Path::new("/l"),
        };
        for p in [
            "/h/Library/Application Support/Google/Chrome",
            "/h/Library/Containers/com.apple.mail",
            "/h/Library/Group Containers/2BUA8C4S2C.com.1password",
        ] {
            assert!(is_profile_data(Path::new(p), &r), "{p}");
        }
        for p in [
            "/h/Library/Caches/Google/Chrome",
            "/h/Library/Application Support/Code",
        ] {
            assert!(!is_profile_data(Path::new(p), &r), "{p}");
        }
    }
}
