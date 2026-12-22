//! Data folders of large apps that no id rule finds: the folder is named after
//! the product, not after the bundle id (`Application Support/Google/Chrome`).
//!
//! Data only: exact paths below `~/Library`, written by hand. An app matches
//! only when its bundle id *equals* an entry's id (ignoring case). Release
//! channels (Beta, Canary) have ids of their own and are never matched by a
//! prefix, because their folders are different folders.
//!
//! Every entry was checked on a real Mac (the app's id and the folder);
//! anything not checked is not here (see `docs/features.md`).

/// One folder below `~/Library`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownFolder {
    /// Relative path, at least two components, never `..`, never a dot name.
    pub rel: &'static str,
    /// The user's own data (logins, history, settings): kept out of bulk
    /// marks and asked about with `y`. Caches are not profile data.
    pub profile: bool,
}

struct KnownApp {
    id: &'static str,
    folders: &'static [KnownFolder],
}

const fn profile(rel: &'static str) -> KnownFolder {
    KnownFolder { rel, profile: true }
}

const fn cache(rel: &'static str) -> KnownFolder {
    KnownFolder {
        rel,
        profile: false,
    }
}

const TABLE: &[KnownApp] = &[
    KnownApp {
        id: "com.google.Chrome",
        folders: &[
            profile("Application Support/Google/Chrome"),
            cache("Caches/Google/Chrome"),
        ],
    },
    KnownApp {
        id: "com.microsoft.edgemac",
        folders: &[profile("Application Support/Microsoft Edge")],
    },
    KnownApp {
        id: "com.microsoft.VSCode",
        folders: &[profile("Application Support/Code")],
    },
    KnownApp {
        id: "DJI.Assistant",
        folders: &[profile(
            "Preferences/com.dji-dji-assistant-2-all.Accounts.plist",
        )],
    },
    KnownApp {
        id: "com.spotify.client",
        folders: &[profile("Application Support/Spotify")],
    },
];

/// Ids shorter than this never match (a short id would match too much).
const MIN_ID: usize = 5;

/// The folders the table knows for this app id; empty when it is not there.
pub fn folders_for(app_id: &str) -> Vec<KnownFolder> {
    if app_id.len() < MIN_ID {
        return Vec::new();
    }
    TABLE
        .iter()
        .filter(|k| k.id.len() >= MIN_ID && k.id.eq_ignore_ascii_case(app_id))
        .flat_map(|k| k.folders.iter().copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dji_assistant_has_its_oddly_named_file() {
        let f = folders_for("DJI.Assistant");
        assert_eq!(f.len(), 1);
        assert!(
            f[0].rel
                .ends_with("com.dji-dji-assistant-2-all.Accounts.plist")
        );
    }

    #[test]
    fn anchored_match_found() {
        let f = folders_for("com.google.Chrome");
        assert_eq!(f.len(), 2);
        assert!(
            f.iter()
                .any(|f| f.profile && f.rel.ends_with("Google/Chrome"))
        );
        assert!(f.iter().any(|f| !f.profile && f.rel.starts_with("Caches")));
    }

    #[test]
    fn case_difference_in_id_matches_once() {
        assert_eq!(
            folders_for("COM.GOOGLE.CHROME"),
            folders_for("com.google.Chrome")
        );
        assert_eq!(folders_for("com.google.chrome").len(), 2);
    }

    #[test]
    fn com_evil_chrome_refused() {
        for id in [
            "com.evil.com.google.Chrome",
            "xcom.google.Chrome",
            "com.google.Chrome.beta",
            "com.google.Chrome.canary",
            "com.google.Chromex",
            "com.google",
        ] {
            assert!(folders_for(id).is_empty(), "{id}");
        }
    }

    #[test]
    fn id_shorter_than_5_refused() {
        for id in ["", "a", "com.", "abcd"] {
            assert!(folders_for(id).is_empty(), "{id:?}");
        }
    }

    #[test]
    fn never_attaches_vendor_folder_dotfile_or_library_root() {
        for k in TABLE {
            assert!(k.id.len() >= MIN_ID && k.id.contains('.'), "{}", k.id);
            for f in k.folders {
                let parts: Vec<&str> = f.rel.split('/').collect();
                assert!(parts.len() >= 2, "{} is a library root", f.rel);
                assert!(
                    parts
                        .iter()
                        .all(|p| !p.is_empty() && !p.starts_with('.') && *p != ".."),
                    "{}",
                    f.rel
                );
                assert!(!f.rel.starts_with('/'), "{}", f.rel);
                // `Application Support/Google` (the vendor folder) is never an entry.
                assert!(
                    !matches!(
                        f.rel,
                        "Application Support/Google" | "Application Support/Microsoft"
                    ),
                    "{}",
                    f.rel
                );
            }
        }
    }
}
