//! What both programs work out before they start: the home folder, the folder
//! to explore and the ToBeDeleted folder. The messages are the ones people see.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub struct Paths {
    pub home: PathBuf,
    pub root: PathBuf,
    pub holding_dir: PathBuf,
}

/// `root` and `holding_dir` are what the command line gave (if anything).
pub fn resolve(root: Option<&Path>, holding_dir: Option<&Path>) -> Result<Paths> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| !h.as_os_str().is_empty())
        .context("the HOME environment variable is not set")?;
    let home = home
        .canonicalize()
        .with_context(|| format!("cannot read your home folder {}", home.display()))?;

    let root = root.map(PathBuf::from).unwrap_or_else(|| home.clone());
    let root = root
        .canonicalize()
        .with_context(|| format!("cannot read {}", root.display()))?;
    if !root.is_dir() {
        bail!("{} is not a folder", root.display());
    }
    let holding_dir = holding_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join("ToBeDeleted"));
    if holding_dir.exists() && !holding_dir.is_dir() {
        bail!("{} exists but is not a folder", holding_dir.display());
    }
    Ok(Paths {
        home,
        root,
        holding_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_not_a_root_and_a_file_is_not_a_holding_folder() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, "x").unwrap();
        let err = resolve(Some(&file), None).err().unwrap();
        assert!(err.to_string().contains("is not a folder"), "{err}");
        let err = resolve(Some(dir.path()), Some(&file)).err().unwrap();
        assert!(
            err.to_string().contains("exists but is not a folder"),
            "{err}"
        );
        let err = resolve(Some(&dir.path().join("missing")), None)
            .err()
            .unwrap();
        assert!(err.to_string().contains("cannot read"), "{err}");
    }

    #[test]
    fn the_folder_to_explore_is_made_absolute() {
        let dir = tempfile::tempdir().unwrap();
        let paths = resolve(Some(dir.path()), None).unwrap();
        assert_eq!(paths.root, dir.path().canonicalize().unwrap());
        assert!(paths.holding_dir.ends_with("ToBeDeleted"));
    }
}
