//! Outdated casks, as Homebrew itself reports them.

use std::path::Path;
use std::time::Duration;

use crate::catalog::command::{CommandRunner, CommandSpec};
use crate::catalog::runtimes::safe_name;

/// `(token, newest version)` for each outdated cask.
///
/// Without brew's own update, which would take longer than a query may: the
/// list is as of the last `brew update`.
pub fn brew_outdated(
    brew: &Path,
    runner: &dyn CommandRunner,
) -> Result<Vec<(String, String)>, String> {
    let spec = CommandSpec::new(
        &brew.to_string_lossy(),
        &["outdated", "--cask", "--greedy", "--json=v2"],
    )
    .with_env("HOMEBREW_NO_AUTO_UPDATE", "1")
    .with_timeout(Duration::from_secs(60));
    let out = runner.query(&spec).ok_or("brew outdated failed")?;
    let json: serde_json::Value =
        serde_json::from_str(&out).map_err(|_| "brew gave no readable list")?;
    let casks = json["casks"]
        .as_array()
        .ok_or("brew gave no list of casks")?;
    Ok(casks
        .iter()
        .filter_map(|c| {
            let token = c["name"].as_str().filter(|t| safe_name(t))?;
            let newest = c["current_version"].as_str()?;
            Some((token.to_string(), newest.to_string()))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    const ASK: &str = "brew outdated --cask --greedy --json=v2";

    #[test]
    fn parses_outdated_casks() {
        let json = include_str!("../../tests/fixtures/updates/brew.json");
        let runner = FakeRunner::new(&["/b/brew"]).answering(&[(ASK, json)]);
        // A token that could not be a command argument is dropped.
        assert_eq!(
            brew_outdated(Path::new("/b/brew"), &runner).unwrap(),
            [("rectangle".to_string(), "0.84".to_string())]
        );
    }

    #[test]
    fn broken_json_is_an_error() {
        for answer in ["{", "{}", ""] {
            let runner = FakeRunner::new(&["/b/brew"]).answering(&[(ASK, answer)]);
            assert!(
                brew_outdated(Path::new("/b/brew"), &runner).is_err(),
                "{answer}"
            );
        }
    }
}
