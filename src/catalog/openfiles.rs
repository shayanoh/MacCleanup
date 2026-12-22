//! Which files are open right now, and by which program (`lsof`).
//!
//! A folder with one open file is in use: moving it would leave the program
//! writing into ToBeDeleted. The answer covers open files, working
//! directories and memory-mapped files of the processes the user may see.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::command::{CommandRunner, CommandSpec};

/// How long `lsof` may take before the check counts as failed.
const LSOF_TIMEOUT: Duration = Duration::from_secs(30);

/// Open paths under the roots that were asked about, sorted, with the name of
/// the program that holds each.
#[derive(Clone, Debug, Default)]
pub struct OpenFiles {
    held: Vec<(PathBuf, String)>,
}

impl OpenFiles {
    /// The program that has `path`, or anything inside it, open. Matches by
    /// path components: a file in `/tmp/foobar` does not hold `/tmp/foo`.
    pub fn holder_of(&self, path: &Path) -> Option<String> {
        let at = self.held.partition_point(|(p, _)| p.as_path() < path);
        self.held[at..]
            .iter()
            .take_while(|(p, _)| p.starts_with(path))
            .map(|(_, name)| name.clone())
            .next()
    }
}

/// Read `lsof -F pcn` output: `p` starts a process, `c` names it, `n` is an
/// open path. Names that are not absolute paths (pipes, sockets) and paths
/// outside `under` are dropped.
pub fn parse_lsof(text: &str, under: &[PathBuf]) -> OpenFiles {
    let mut held = Vec::new();
    let mut who = String::new();
    for line in text.lines() {
        let Some(rest) = line.get(1..) else { continue };
        match line.as_bytes().first() {
            Some(b'p') => who.clear(),
            Some(b'c') => who = rest.to_string(),
            Some(b'n') => {
                let path = Path::new(rest);
                if path.is_absolute() && under.iter().any(|root| path.starts_with(root)) {
                    held.push((path.to_path_buf(), who.clone()));
                }
            }
            _ => {}
        }
    }
    held.sort();
    OpenFiles { held }
}

/// Ask `lsof` once. `None` means the check failed (no `lsof`, a timeout):
/// the caller must then treat everything as in use.
pub fn read_open_files(runner: &dyn CommandRunner, under: &[PathBuf]) -> Option<OpenFiles> {
    let spec = CommandSpec::new("/usr/sbin/lsof", &["-nP", "+c", "0", "-F", "pcn"])
        .with_timeout(LSOF_TIMEOUT);
    runner.query(&spec).map(|text| parse_lsof(&text, under))
}

/// An image `lsof` can miss while mounted: its holder is another user's.
pub fn is_disk_image(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dmg") || e.eq_ignore_ascii_case("iso"))
}

/// The image files attached right now (`hdiutil info`); `None` = unknown.
pub fn mounted_images(runner: &dyn CommandRunner) -> Option<Vec<PathBuf>> {
    let spec = CommandSpec::new("/usr/bin/hdiutil", &["info"]).with_timeout(LSOF_TIMEOUT);
    runner.query(&spec).map(|text| {
        text.lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim() == "image-path").then(|| PathBuf::from(value.trim()))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    fn roots() -> Vec<PathBuf> {
        vec!["/private/tmp".into(), "/private/var/tmp".into()]
    }

    #[test]
    fn parse_keeps_only_paths_under_the_roots() {
        let text = "p1\ncSafari\nn/private/tmp/a/f\nn->0x1\nnpipe\nn/etc/hosts\n\
                    p2\ncGoogle Chrome Helper\nn/private/var/tmp/x y/z\n";
        let open = parse_lsof(text, &roots());
        assert_eq!(
            open.holder_of(Path::new("/private/tmp/a")).as_deref(),
            Some("Safari")
        );
        assert_eq!(
            open.holder_of(Path::new("/private/var/tmp/x y")).as_deref(),
            Some("Google Chrome Helper")
        );
        assert_eq!(open.holder_of(Path::new("/etc")), None);
        assert_eq!(open.held.len(), 2, "pipes and outside paths are dropped");
    }

    #[test]
    fn holder_matches_by_components() {
        let open = parse_lsof("p1\ncvim\nn/private/tmp/foobar/f\n", &roots());
        assert_eq!(open.holder_of(Path::new("/private/tmp/foo")), None);
        assert_eq!(
            open.holder_of(Path::new("/private/tmp/foobar")).as_deref(),
            Some("vim")
        );
        assert_eq!(
            open.holder_of(Path::new("/private/tmp/foobar/f"))
                .as_deref(),
            Some("vim"),
            "the file itself"
        );
    }

    #[test]
    fn one_program_with_many_files_is_named_once() {
        let text = "p1\ncnode\nn/private/tmp/d/a\nn/private/tmp/d/b\n";
        let open = parse_lsof(text, &roots());
        assert_eq!(
            open.holder_of(Path::new("/private/tmp/d")).as_deref(),
            Some("node")
        );
    }

    #[test]
    fn read_returns_none_when_lsof_fails() {
        let runner = FakeRunner::new(&[]);
        assert!(read_open_files(&runner, &roots()).is_none());
    }

    #[test]
    fn the_command_is_lsof_with_full_names() {
        let runner = FakeRunner::new(&[]).answering(&[("/usr/sbin/lsof -nP +c 0 -F pcn", "")]);
        let open = read_open_files(&runner, &roots()).expect("the fake answered");
        assert!(open.held.is_empty());
    }
}
