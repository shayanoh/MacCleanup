//! After a removal: which of the user's config files still mention a removed
//! path (a `PATH` line, an alias, a `source` line). Read-only and small: a fixed
//! list of files, at most 1 MiB each, text only. Only the file's name and the
//! removed path come out, never a line of the file; nothing is ever edited.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Config files of the home folder worth looking at, relative to it.
pub const CONFIG_FILES: &[&str] = &[
    ".zshrc",
    ".zprofile",
    ".zshenv",
    ".bash_profile",
    ".bashrc",
    ".profile",
    ".config/fish/config.fish",
    ".gitconfig",
    ".config/git/config",
    ".npmrc",
    ".ssh/config",
    ".tmux.conf",
    ".vimrc",
];

/// The most of a file that is read.
const CAP: u64 = 1 << 20;

/// A file's text, when it is a regular file (or a link that stays inside the
/// home folder) of at most 1 MiB holding valid UTF-8.
fn read_config(path: &Path, home: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    let real = if meta.file_type().is_symlink() {
        let target = fs::canonicalize(path).ok()?;
        if !target.starts_with(fs::canonicalize(home).ok()?) {
            return None;
        }
        target
    } else {
        path.to_path_buf()
    };
    let meta = fs::metadata(&real).ok()?;
    if !meta.is_file() || meta.len() > CAP {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(&real)
        .ok()?
        .take(CAP)
        .read_to_end(&mut bytes)
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// The ways a path is written in a shell file: absolute, `~/...`, `$HOME/...`.
fn spellings(removed: &Path, home: &Path) -> Vec<String> {
    let abs = removed.to_string_lossy().into_owned();
    let mut v = vec![abs];
    if let Ok(rel) = removed.strip_prefix(home)
        && !rel.as_os_str().is_empty()
    {
        let rel = rel.to_string_lossy();
        v.push(format!("~/{rel}"));
        v.push(format!("$HOME/{rel}"));
    }
    v
}

/// Does `text` mention `needle` as a whole path (the next character does not
/// continue a name: `/Apps/Foo.app` is not in `/Apps/Foo.app2`)?
fn mentions_path(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| {
        text[i + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')))
    })
}

/// (config file, removed path) pairs: the file mentions the path. Files are
/// looked at in the order of [`CONFIG_FILES`]; each pair once.
pub fn mentions(home: &Path, removed: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    // A path that is only a root (`/`, the home folder) says nothing.
    let removed: Vec<&PathBuf> = removed
        .iter()
        .filter(|p| p.is_absolute() && p.components().count() > 2 && p.as_path() != home)
        .collect();
    if removed.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for rel in CONFIG_FILES {
        let file = home.join(rel);
        let Some(text) = read_config(&file, home) else {
            continue;
        };
        for r in &removed {
            if spellings(r, home).iter().any(|s| mentions_path(&text, s)) {
                out.push((file.clone(), (*r).clone()));
            }
        }
    }
    out
}

/// The line the finish step shows: `~/.zshrc still mentions /Applications/Foo.app`.
pub fn hint_line(home: &Path, file: &Path, removed: &Path) -> String {
    let file = match file.strip_prefix(home) {
        Ok(rel) => format!("~/{}", rel.to_string_lossy()),
        Err(_) => file.to_string_lossy().into_owned(),
    };
    format!("{file} still mentions {}", removed.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let h = d.path().canonicalize().unwrap().join("home");
        fs::create_dir_all(&h).unwrap();
        (d, h)
    }

    #[test]
    fn mention_found_prints_file_and_path_only() {
        let (_d, h) = home();
        fs::write(
            h.join(".zshrc"),
            "export PATH=\"/Applications/Foo.app/Contents/bin:$PATH\"\nalias x=ls\n",
        )
        .unwrap();
        fs::write(h.join(".gitconfig"), "[user]\nname = x\n").unwrap();
        let got = mentions(&h, &[PathBuf::from("/Applications/Foo.app")]);
        assert_eq!(
            got,
            [(h.join(".zshrc"), PathBuf::from("/Applications/Foo.app"))]
        );
    }

    #[test]
    fn contents_never_in_output() {
        let (_d, h) = home();
        fs::write(h.join(".zshrc"), "secret_token=abc123 /opt/Foo/bin\n").unwrap();
        let got = mentions(&h, &[PathBuf::from("/opt/Foo")]);
        assert_eq!(got.len(), 1);
        let line = hint_line(&h, &got[0].0, &got[0].1);
        assert_eq!(line, "~/.zshrc still mentions /opt/Foo");
        assert!(!line.contains("secret"));
    }

    #[test]
    fn home_relative_spellings_count() {
        let (_d, h) = home();
        fs::write(
            h.join(".zshrc"),
            "source ~/tools/foo/env.sh\nsource $HOME/tools/bar/env.sh\n",
        )
        .unwrap();
        let got = mentions(
            &h,
            &[
                h.join("tools/foo"),
                h.join("tools/bar"),
                h.join("tools/baz"),
            ],
        );
        assert_eq!(got.len(), 2, "{got:?}");
    }

    #[test]
    fn a_longer_name_is_not_a_mention() {
        let (_d, h) = home();
        fs::write(
            h.join(".zshrc"),
            "/Applications/Foo.app2/bin /Applications/Foo.application\n",
        )
        .unwrap();
        assert!(mentions(&h, &[PathBuf::from("/Applications/Foo.app")]).is_empty());
    }

    #[test]
    fn file_over_1_mib_skipped() {
        let (_d, h) = home();
        let mut big = "/opt/Foo\n".to_string();
        big.push_str(&"#".repeat(1 << 20));
        fs::write(h.join(".zshrc"), big).unwrap();
        assert!(mentions(&h, &[PathBuf::from("/opt/Foo")]).is_empty());
    }

    #[test]
    fn non_utf8_file_skipped() {
        let (_d, h) = home();
        let mut bytes = b"/opt/Foo\n".to_vec();
        bytes.push(0xff);
        fs::write(h.join(".zshrc"), bytes).unwrap();
        assert!(mentions(&h, &[PathBuf::from("/opt/Foo")]).is_empty());
    }

    #[test]
    fn never_edits() {
        let (_d, h) = home();
        let f = h.join(".zshrc");
        fs::write(&f, "/opt/Foo\n").unwrap();
        let before = (
            fs::read(&f).unwrap(),
            fs::metadata(&f).unwrap().modified().unwrap(),
        );
        let _ = mentions(&h, &[PathBuf::from("/opt/Foo")]);
        let after = (
            fs::read(&f).unwrap(),
            fs::metadata(&f).unwrap().modified().unwrap(),
        );
        assert_eq!(before, after);
    }

    #[test]
    fn symlinked_config_read_but_not_followed_outside_home() {
        let (d, h) = home();
        let inside = h.join("dotfiles/zshrc");
        fs::create_dir_all(inside.parent().unwrap()).unwrap();
        fs::write(&inside, "/opt/Foo\n").unwrap();
        std::os::unix::fs::symlink(&inside, h.join(".zshrc")).unwrap();
        let outside = d.path().canonicalize().unwrap().join("elsewhere");
        fs::write(&outside, "/opt/Foo\n").unwrap();
        std::os::unix::fs::symlink(&outside, h.join(".gitconfig")).unwrap();
        let got = mentions(&h, &[PathBuf::from("/opt/Foo")]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, h.join(".zshrc"));
    }

    #[test]
    fn a_root_like_path_says_nothing() {
        let (_d, h) = home();
        fs::write(h.join(".zshrc"), "/ /Applications $HOME ~\n").unwrap();
        let got = mentions(
            &h,
            &[
                PathBuf::from("/"),
                PathBuf::from("/Applications"),
                h.clone(),
            ],
        );
        assert!(got.is_empty(), "{got:?}");
    }
}
