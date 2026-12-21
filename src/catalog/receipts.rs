//! Installer receipts, read with `pkgutil` (never `--file-info`, never
//! `--forget`): which package installed which files, and when.
//!
//! A receipt is evidence about an installed app, never a list to delete: the
//! callers apply their own rules to what a receipt names. Everything here is
//! read once on the discovery thread, through the [`CommandRunner`].

use std::path::{Component, Path, PathBuf};

use super::command::{CommandRunner, CommandSpec};

const PKGUTIL: &str = "/usr/sbin/pkgutil";

/// One installed package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: String,
    /// `volume` joined with the receipt's `install-location` (which pkgutil
    /// gives relative to the volume: `Applications`, or empty for `/`).
    pub install_location: PathBuf,
    /// Unix seconds.
    pub installed: i64,
    pub version: String,
    pub volume: PathBuf,
    /// Relative to `install_location`, normalised. Entries that were absolute,
    /// held `..`, were not valid UTF-8 or held a control character are not here.
    pub files: Vec<PathBuf>,
    /// How many entries were dropped for those reasons.
    pub dropped: usize,
}

#[derive(Clone, Debug, Default)]
pub struct ReceiptSet {
    pub receipts: Vec<Receipt>,
    /// False when any `pkgutil` call failed or could not be read: nothing may
    /// then be judged "not there", because the list may be partial.
    pub ok: bool,
}

/// Package ids are a name: letters, digits and `. _ + -`, not starting with a
/// dash (it would be an option to `pkgutil`).
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

fn plist_of(text: &str) -> Option<plist::Value> {
    plist::Value::from_reader(std::io::Cursor::new(text.as_bytes())).ok()
}

fn ask(runner: &dyn CommandRunner, args: &[&str]) -> Option<String> {
    runner.query(&CommandSpec::new(PKGUTIL, args))
}

/// Normalise one `--files` line: relative, no `..`, no control characters, no
/// replacement character (the mark of bytes that were not UTF-8).
fn clean_entry(line: &str) -> Option<PathBuf> {
    if line.is_empty()
        || line.contains('\u{FFFD}')
        || line.chars().any(char::is_control)
        || line.starts_with('/')
    {
        return None;
    }
    let mut out = PathBuf::new();
    for c in Path::new(line).components() {
        match c {
            Component::Normal(n) => out.push(n),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

fn read_one(runner: &dyn CommandRunner, id: &str) -> Option<Receipt> {
    let info = plist_of(&ask(runner, &["--pkg-info-plist", id])?)?;
    let d = info.as_dictionary()?;
    // The receipt must say it is the one asked for.
    if d.get("pkgid")?.as_string()? != id {
        return None;
    }
    let volume = PathBuf::from(d.get("volume").and_then(|v| v.as_string()).unwrap_or("/"));
    let rel = d
        .get("install-location")
        .and_then(|v| v.as_string())
        .unwrap_or("");
    let rel = clean_entry(rel).unwrap_or_default();
    if !volume.is_absolute() {
        return None;
    }
    let listing = ask(runner, &["--files", id])?;
    let (mut files, mut dropped) = (Vec::new(), 0usize);
    for line in listing.lines().filter(|l| !l.is_empty()) {
        match clean_entry(line) {
            Some(p) => files.push(p),
            None => dropped += 1,
        }
    }
    Some(Receipt {
        id: id.to_string(),
        install_location: volume.join(rel),
        installed: d
            .get("install-time")
            .and_then(|v| v.as_signed_integer())
            .unwrap_or(0),
        version: d
            .get("pkg-version")
            .and_then(|v| v.as_string())
            .unwrap_or("")
            .to_string(),
        volume,
        files,
        dropped,
    })
}

/// Read the receipts (all, or only the named ids). Four workers at a time; one
/// failed call sets `ok` to false. // shortcut: read again each session, add a
/// cache if startup is slow.
pub fn read_receipts(runner: &dyn CommandRunner, only: Option<&[String]>) -> ReceiptSet {
    let Some(list) = ask(runner, &["--pkgs-plist"]).and_then(|t| plist_of(&t)) else {
        return ReceiptSet::default();
    };
    let Some(all) = list.as_array() else {
        return ReceiptSet::default();
    };
    let ids: Vec<&str> = all
        .iter()
        .filter_map(|v| v.as_string())
        .filter(|id| valid_id(id))
        .filter(|id| only.is_none_or(|o| o.iter().any(|x| x == id)))
        .collect();
    const WORKERS: usize = 4;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done: std::sync::Mutex<Vec<(usize, Option<Receipt>)>> = Default::default();
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(ids.len()) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(id) = ids.get(i) else { break };
                    let r = read_one(runner, id);
                    done.lock().unwrap_or_else(|e| e.into_inner()).push((i, r));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(i, _)| *i);
    let ok = done.iter().all(|(_, r)| r.is_some());
    ReceiptSet {
        receipts: done.into_iter().filter_map(|(_, r)| r).collect(),
        ok,
    }
}

impl Receipt {
    /// Every file as an absolute path.
    pub fn absolute_files(&self) -> Vec<PathBuf> {
        self.files
            .iter()
            .map(|f| self.install_location.join(f))
            .collect()
    }

    /// The `.app` bundles this package installed: the outermost folder named
    /// `*.app` of each listed entry. A receipt without one gives none.
    pub fn app_bundles(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for f in &self.files {
            let mut rel = PathBuf::new();
            for c in f.components() {
                rel.push(c);
                if rel
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().ends_with(".app"))
                {
                    let p = self.install_location.join(&rel);
                    if !out.contains(&p) {
                        out.push(p);
                    }
                    break;
                }
            }
        }
        out
    }

    /// Apple's own package (`com.apple.*`).
    pub fn is_apple(&self) -> bool {
        super::apppolicy::is_apple_id(&self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;
    use std::sync::Mutex;

    const PKGS: &str = include_str!("../../tests/fixtures/pkgutil/pkgs.plist");

    fn fixtures() -> FakeRunner {
        FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
            (
                "--pkg-info-plist com.google.pkg.Keystone",
                include_str!("../../tests/fixtures/pkgutil/info_keystone.plist"),
            ),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_nodes.plist"),
            ),
            (
                "--pkg-info-plist com.apple.pkg.CoreTypes",
                include_str!("../../tests/fixtures/pkgutil/info_apple.plist"),
            ),
            (
                "--files com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/files_edge.txt"),
            ),
            (
                "--files com.google.pkg.Keystone",
                include_str!("../../tests/fixtures/pkgutil/files_keystone.txt"),
            ),
            (
                "--files org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/files_nodes.txt"),
            ),
            (
                "--files com.apple.pkg.CoreTypes",
                include_str!("../../tests/fixtures/pkgutil/files_apple.txt"),
            ),
        ])
    }

    fn get<'a>(s: &'a ReceiptSet, id: &str) -> &'a Receipt {
        s.receipts
            .iter()
            .find(|r| r.id == id)
            .unwrap_or_else(|| panic!("no {id}"))
    }

    #[test]
    fn parses_ids_and_info() {
        let s = read_receipts(&fixtures(), None);
        assert!(s.ok);
        assert_eq!(s.receipts.len(), 4);
        let e = get(&s, "com.microsoft.edgemac");
        assert_eq!(e.version, "107.0.1418.56");
        assert_eq!(e.installed, 1669532474);
        assert_eq!(e.volume, Path::new("/"));
    }

    #[test]
    fn files_are_joined_to_install_location() {
        let s = read_receipts(&fixtures(), None);
        let e = get(&s, "com.microsoft.edgemac");
        assert_eq!(e.install_location, Path::new("/Applications"));
        assert!(e.absolute_files().contains(&PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/Info.plist"
        )));
        let k = get(&s, "com.google.pkg.Keystone");
        assert_eq!(
            k.install_location,
            Path::new("/"),
            "empty means the volume root"
        );
        assert!(k.absolute_files().contains(&PathBuf::from(
            "/Library/LaunchAgents/com.google.keystone.agent.plist"
        )));
        assert_eq!(
            get(&s, "org.example.nodes").install_location,
            Path::new("/usr/local")
        );
    }

    #[test]
    fn only_asks_for_the_named_ids() {
        let s = read_receipts(&fixtures(), Some(&["org.example.nodes".to_string()]));
        assert_eq!(s.receipts.len(), 1);
        assert_eq!(s.receipts[0].id, "org.example.nodes");
    }

    #[test]
    fn hostile_entries_dropped() {
        let hostile = "good/file\n/etc/passwd\n../../escape\nok/../../x\nbad\u{FFFD}name\nnew\tline\nfine.app\n";
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_nodes.plist"),
            ),
            ("--files org.example.nodes", hostile),
        ]);
        let s = read_receipts(&r, Some(&["org.example.nodes".to_string()]));
        let n = get(&s, "org.example.nodes");
        assert_eq!(
            n.files,
            [PathBuf::from("good/file"), PathBuf::from("fine.app")]
        );
        assert_eq!(n.dropped, 5);
    }

    #[test]
    fn hostile_ids_are_never_passed_to_pkgutil() {
        let plist = r#"<?xml version="1.0"?><plist version="1.0"><array><string>--forget</string><string>a b</string><string>-x</string><string>org.ok.id</string></array></plist>"#;
        struct Rec(FakeRunner, Mutex<Vec<String>>);
        impl CommandRunner for Rec {
            fn run(
                &self,
                s: &CommandSpec,
                c: &crate::catalog::RunControl,
            ) -> crate::catalog::CommandResult {
                self.0.run(s, c)
            }
            fn query(&self, s: &CommandSpec) -> Option<String> {
                self.1.lock().unwrap().push(s.full());
                self.0.query(s)
            }
            fn available(&self, p: &str) -> bool {
                self.0.available(p)
            }
        }
        let rec = Rec(
            FakeRunner::new(&[]).answering(&[("--pkgs-plist", plist)]),
            Mutex::default(),
        );
        let _ = read_receipts(&rec, None);
        let asked = rec.1.lock().unwrap().join("\n");
        assert!(
            !asked.contains("--forget") && !asked.contains("a b") && !asked.contains(" -x"),
            "{asked}"
        );
        assert!(asked.contains("org.ok.id"));
        assert!(
            !asked.contains("--file-info"),
            "pkgutil_file_info_is_never_used"
        );
    }

    #[test]
    fn receipt_without_bundle_has_no_app_bundles() {
        let s = read_receipts(&fixtures(), None);
        assert!(get(&s, "com.google.pkg.Keystone").app_bundles().is_empty());
        assert_eq!(
            get(&s, "com.microsoft.edgemac").app_bundles(),
            [PathBuf::from("/Applications/Microsoft Edge.app")]
        );
    }

    #[test]
    fn apple_receipts_flagged() {
        let s = read_receipts(&fixtures(), None);
        assert!(get(&s, "com.apple.pkg.CoreTypes").is_apple());
        assert!(!get(&s, "com.microsoft.edgemac").is_apple());
    }

    #[test]
    fn any_failed_call_sets_ok_false() {
        // The list works, one files call does not.
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist com.microsoft.edgemac",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
        ]);
        let s = read_receipts(&r, None);
        assert!(!s.ok);
        // The list itself failing: nothing, and not ok.
        let none = read_receipts(&FakeRunner::new(&[]), None);
        assert!(!none.ok && none.receipts.is_empty());
        // Garbage instead of a plist.
        let junk = read_receipts(
            &FakeRunner::new(&[]).answering(&[("--pkgs-plist", "not xml")]),
            None,
        );
        assert!(!junk.ok && junk.receipts.is_empty());
    }

    #[test]
    fn a_receipt_that_names_another_id_is_refused() {
        let r = FakeRunner::new(&[]).answering(&[
            ("--pkgs-plist", PKGS),
            (
                "--pkg-info-plist org.example.nodes",
                include_str!("../../tests/fixtures/pkgutil/info_edge.plist"),
            ),
            ("--files org.example.nodes", "x\n"),
        ]);
        let s = read_receipts(&r, Some(&["org.example.nodes".to_string()]));
        assert!(!s.ok && s.receipts.is_empty());
    }
}
