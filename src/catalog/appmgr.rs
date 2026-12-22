//! Apps that a package manager installed are removed with the manager's own
//! command (`brew uninstall --cask`, `port uninstall`), not by moving files.

use std::fs;
use std::path::{Path, PathBuf};

use super::apps::AppBundle;
use super::command::{CommandRunner, CommandSpec};
use super::runtimes::safe_name;
use crate::elevate::ElevatedOp;

#[derive(Clone, Debug)]
pub struct ManagedApp {
    /// Id in the shared selection: `app:brew:<token>` / `app:port:<name>`.
    pub id: String,
    pub spec: CommandSpec,
}

/// Where the managers live; tests point these at a sandbox.
#[derive(Clone, Debug, Default)]
pub struct Managers {
    pub caskrooms: Vec<PathBuf>,
    pub brew: Vec<PathBuf>,
    pub port: Vec<PathBuf>,
}

impl Managers {
    /// The casks Homebrew has installed, by their Caskroom folder names.
    pub fn cask_tokens(&self) -> std::collections::BTreeSet<String> {
        self.caskrooms
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|rd| rd.flatten())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    }

    pub fn system() -> Managers {
        Managers {
            caskrooms: vec![
                PathBuf::from("/opt/homebrew/Caskroom"),
                PathBuf::from("/usr/local/Caskroom"),
            ],
            brew: vec![
                PathBuf::from("/opt/homebrew/bin/brew"),
                PathBuf::from("/usr/local/bin/brew"),
            ],
            port: vec![PathBuf::from("/opt/local/bin/port")],
        }
    }
}

fn first_available(candidates: &[PathBuf], runner: &dyn CommandRunner) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|p| runner.available(&p.to_string_lossy()))
        .cloned()
}

/// The cask that installed this app: a `<token>/<version>/<App>.app` entry in
/// a Caskroom whose name is the bundle's file name.
fn cask_token(app: &Path, caskrooms: &[PathBuf]) -> Option<String> {
    let file = app.file_name()?;
    for room in caskrooms {
        let Ok(tokens) = fs::read_dir(room) else {
            continue;
        };
        for t in tokens.flatten() {
            let Ok(versions) = fs::read_dir(t.path()) else {
                continue;
            };
            for v in versions.flatten() {
                if fs::symlink_metadata(v.path().join(file)).is_ok() {
                    return Some(t.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    None
}

/// The line the review shows under a MacPorts removal.
pub const PORT_NOTE: &str = "asks for your password; cannot be cancelled once started";

/// `port uninstall <name>` as a step of the password batch, only for the
/// exact command `detect` builds for a MacPorts app (no other arguments).
pub fn port_run(id: &str, spec: &CommandSpec) -> Option<ElevatedOp> {
    let name = id.strip_prefix("app:port:").filter(|n| !n.is_empty())?;
    let plain = spec.args == ["uninstall", name] && spec.force_args.is_empty();
    plain.then(|| ElevatedOp::Run {
        program: PathBuf::from(&spec.program),
        name: name.to_string(),
    })
}

/// A command's own warning plus, for a MacPorts removal, what the password
/// step means.
pub fn review_warn(id: &str, own: Option<String>) -> Option<String> {
    if !id.starts_with("app:port:") {
        return own;
    }
    Some(match own {
        Some(w) => format!("{w}; {PORT_NOTE}"),
        None => PORT_NOTE.to_string(),
    })
}

/// Where MacPorts installs the apps of its ports.
const MACPORTS_APPLICATIONS: &str = "/Applications/MacPorts";

/// The uninstall command for an app that a manager installed, if any. A
/// missing manager program means "not a manager app".
pub fn detect(
    app: &AppBundle,
    home: &Path,
    managers: &Managers,
    runner: &dyn CommandRunner,
) -> Option<ManagedApp> {
    // MacPorts puts its apps in `/Applications/MacPorts` (owned by root); an
    // older setup may own them by the `macports` user.
    let ports_app = app.owner == "macports" || app.path.starts_with(MACPORTS_APPLICATIONS);
    if ports_app && let Some(port) = first_available(&managers.port, runner) {
        // `port provides` names files, not folders: ask about the bundle's
        // own Info.plist, and only believe an answer about that very file.
        let file = app.path.join("Contents/Info.plist");
        let out = runner.query(&CommandSpec::new(
            &port.to_string_lossy(),
            &["provides", &file.to_string_lossy()],
        ))?;
        let (said, name) = out.rsplit_once(" is provided by:")?;
        if said.trim() != file.to_string_lossy() {
            return None;
        }
        let name = name.trim().to_string();
        if safe_name(&name) && !name.contains('/') {
            return Some(ManagedApp {
                id: format!("app:port:{name}"),
                spec: CommandSpec::new(&port.to_string_lossy(), &["uninstall", &name])
                    .with_cwd(home),
            });
        }
        return None;
    }
    let brew = first_available(&managers.brew, runner)?;
    let token = cask_token(&app.path, &managers.caskrooms)?;
    (safe_name(&token) && !token.contains('/')).then(|| ManagedApp {
        id: format!("app:brew:{token}"),
        spec: CommandSpec::new(&brew.to_string_lossy(), &["uninstall", "--cask", &token])
            .with_cwd(home),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    fn app(path: &str, owner: &str) -> AppBundle {
        AppBundle {
            path: path.into(),
            id: "com.x.y".into(),
            name: "Foo".into(),
            version: String::new(),
            executable: PathBuf::new(),
            owner: owner.into(),
            last_used: 0,
        }
    }

    fn room(token: &str) -> (tempfile::TempDir, Managers) {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir_all(d.path().join(token).join("1.0/Foo.app")).unwrap();
        let m = Managers {
            caskrooms: vec![d.path().to_path_buf()],
            brew: vec!["/opt/homebrew/bin/brew".into()],
            port: vec!["/opt/local/bin/port".into()],
        };
        (d, m)
    }

    #[test]
    fn a_port_command_becomes_a_run_op_for_the_password_step() {
        let m = Managers::system();
        let r = FakeRunner::new(&["port"]).answering(&[(
            "provides",
            "/Applications/Foo.app/Contents/Info.plist is provided by: foo-app",
        )]);
        let got = detect(
            &app("/Applications/Foo.app", "macports"),
            Path::new("/h"),
            &m,
            &r,
        )
        .unwrap();
        assert_eq!(
            port_run(&got.id, &got.spec),
            Some(ElevatedOp::Run {
                program: "/opt/local/bin/port".into(),
                name: "foo-app".into()
            })
        );
    }

    #[test]
    fn only_a_plain_port_uninstall_is_a_run_op() {
        let mk = |args: &[&str]| CommandSpec::new("/opt/local/bin/port", args);
        assert_eq!(port_run("app:brew:foo", &mk(&["uninstall", "foo"])), None);
        assert_eq!(
            port_run("app:port:foo", &mk(&["uninstall", "bar"])),
            None,
            "name differs"
        );
        assert_eq!(
            port_run("app:port:foo", &mk(&["uninstall", "foo", "-f"])),
            None
        );
        assert_eq!(port_run("app:port:foo", &mk(&["install", "foo"])), None);
        assert_eq!(port_run("app:port:", &mk(&["uninstall", ""])), None);
    }

    #[test]
    fn the_review_row_for_port_says_it_cannot_be_cancelled() {
        let warn = review_warn("app:port:foo", None).unwrap();
        assert!(warn.contains("password") && warn.contains("cannot be cancelled"));
        let both = review_warn("app:port:foo", Some("own note".into())).unwrap();
        assert!(both.contains("own note") && both.contains("password"));
        assert_eq!(review_warn("app:brew:foo", None), None);
        assert_eq!(
            review_warn("app:brew:foo", Some("x".into())).as_deref(),
            Some("x")
        );
    }

    #[test]
    fn brew_cask_app_becomes_command_row() {
        let (_d, m) = room("foo");
        let r = FakeRunner::new(&["brew"]);
        let got = detect(
            &app("/Applications/Foo.app", "u"),
            Path::new("/home"),
            &m,
            &r,
        )
        .unwrap();
        assert_eq!(got.id, "app:brew:foo");
        assert_eq!(
            got.spec.full(),
            "/opt/homebrew/bin/brew uninstall --cask foo"
        );
    }

    #[test]
    fn port_owned_app_becomes_command_row() {
        let m = Managers::system();
        let r = FakeRunner::new(&["port"]).answering(&[(
            "provides",
            "/Applications/Foo.app/Contents/Info.plist is provided by: foo-app",
        )]);
        let got = detect(
            &app("/Applications/Foo.app", "macports"),
            Path::new("/h"),
            &m,
            &r,
        )
        .unwrap();
        assert_eq!(got.id, "app:port:foo-app");
        assert_eq!(got.spec.full(), "/opt/local/bin/port uninstall foo-app");
    }

    #[test]
    fn an_app_in_the_macports_folder_is_found_though_root_owns_it() {
        let m = Managers::system();
        let ok = "/Applications/MacPorts/Foo.app/Contents/Info.plist is provided by: foo-app";
        let r = FakeRunner::new(&["port"]).answering(&[("provides", ok)]);
        let a = app("/Applications/MacPorts/Foo.app", "root");
        assert_eq!(
            detect(&a, Path::new("/h"), &m, &r).unwrap().id,
            "app:port:foo-app"
        );
        // An answer about another file is not believed.
        let other = FakeRunner::new(&["port"]).answering(&[(
            "provides",
            "/Applications/Other.app/Contents/Info.plist is provided by: foo-app",
        )]);
        assert!(detect(&a, Path::new("/h"), &m, &other).is_none());
        // An app elsewhere owned by root is not asked about at all.
        let plain = app("/Applications/Foo.app", "root");
        assert!(detect(&plain, Path::new("/h"), &m, &r).is_none());
    }

    #[test]
    fn unsafe_token_is_refused() {
        let (_d, m) = room("foo; rm -rf");
        let r = FakeRunner::new(&["brew"]);
        assert!(detect(&app("/Applications/Foo.app", "u"), Path::new("/h"), &m, &r).is_none());
        let (_d2, m2) = room("--force");
        assert!(detect(&app("/Applications/Foo.app", "u"), Path::new("/h"), &m2, &r).is_none());
    }

    #[test]
    fn missing_brew_means_plain_folder_row() {
        let (_d, m) = room("foo");
        let r = FakeRunner::new(&[]);
        assert!(detect(&app("/Applications/Foo.app", "u"), Path::new("/h"), &m, &r).is_none());
    }

    #[test]
    fn app_not_in_any_caskroom_is_plain() {
        let (_d, m) = room("foo");
        let r = FakeRunner::new(&["brew"]);
        assert!(
            detect(
                &app("/Applications/Other.app", "u"),
                Path::new("/h"),
                &m,
                &r
            )
            .is_none()
        );
    }
}
