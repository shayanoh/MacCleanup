//! What runs after an app bundle was moved away: drop it from Launch Services,
//! remove its Dock tile, restart the Dock once. Every command runs as the user,
//! is listed in the review before `y`, and a failure is one line that never
//! stops the rest. Nothing here touches a file itself.

use std::path::{Path, PathBuf};

use super::command::{CommandRunner, CommandSpec};

/// Id prefix of the review commands this module makes.
pub const PREFIX: &str = "after:";
pub const DOCK_ID: &str = "after:dock";
pub const DOCK_RESTART_ID: &str = "after:dock-restart";
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// Review-command id for unregistering one bundle.
pub fn lsregister_id(bundle: &Path) -> String {
    format!("{PREFIX}lsregister:{}", bundle.display())
}

/// The bundle an `after:lsregister:<path>` id stands for.
pub fn lsregister_bundle(id: &str) -> Option<PathBuf> {
    id.strip_prefix("after:lsregister:").map(PathBuf::from)
}

/// `lsregister -u <bundle>`: forget one bundle, no rebuild of the database.
pub fn lsregister_spec(bundle: &Path) -> CommandSpec {
    let mut spec = CommandSpec::new(LSREGISTER, &["-u"]);
    spec.args.push(bundle.to_string_lossy().into_owned());
    spec
}

pub fn killall_dock_spec() -> CommandSpec {
    CommandSpec::new("/usr/bin/killall", &["Dock"])
}

fn defaults_export() -> CommandSpec {
    CommandSpec::new("/usr/bin/defaults", &["export", "com.apple.dock", "-"])
}

/// Write a whole Dock domain back (standard input). Only ever fed what
/// [`without_tiles`] made from a fresh export.
pub fn dock_import_spec(xml: String) -> CommandSpec {
    let mut spec = CommandSpec::new("/usr/bin/defaults", &["import", "com.apple.dock", "-"]);
    spec.stdin = Some(xml);
    spec
}

/// `file:///Applications/Foo.app/` -> `/Applications/Foo.app`.
fn tile_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.trim_end_matches('/');
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = rest.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let p = PathBuf::from(String::from_utf8(out).ok()?);
    p.is_absolute().then_some(p)
}

/// The Dock plist (XML) with the `persistent-apps` tiles that point at one of
/// `removed` taken out, or `None` when no tile does (or the plist is not as
/// expected). Every other tile and key is kept as read.
pub fn without_tiles(xml: &str, removed: &[PathBuf]) -> Option<String> {
    let mut root = plist::Value::from_reader_xml(xml.as_bytes()).ok()?;
    let apps = root
        .as_dictionary_mut()?
        .get_mut("persistent-apps")?
        .as_array_mut()?;
    let before = apps.len();
    apps.retain(|tile| {
        let url = tile
            .as_dictionary()
            .and_then(|d| d.get("tile-data"))
            .and_then(|t| t.as_dictionary())
            .and_then(|t| t.get("file-data"))
            .and_then(|f| f.as_dictionary())
            .and_then(|f| f.get("_CFURLString"))
            .and_then(|s| s.as_string());
        match url.and_then(tile_path) {
            Some(p) => !removed.contains(&p),
            None => true,
        }
    });
    if apps.len() == before {
        return None;
    }
    let mut out = Vec::new();
    plist::to_writer_xml(&mut out, &root).ok()?;
    String::from_utf8(out).ok()
}

/// Read the Dock domain and make the import for it, if a tile must go.
pub fn dock_edit(runner: &dyn CommandRunner, removed: &[PathBuf]) -> Option<CommandSpec> {
    if removed.is_empty() {
        return None;
    }
    let xml = runner.query(&defaults_export())?;
    without_tiles(&xml, removed).map(dock_import_spec)
}

/// Words for a removed path that needs a restart to stop running.
pub fn restart_reason(path: &Path) -> Option<&'static str> {
    let ext = path.extension().and_then(|e| e.to_str());
    if ext == Some("kext") {
        return Some("a kernel extension");
    }
    if ext == Some("systemextension") {
        return Some("a system extension");
    }
    // A launch daemon's plist is not named: it was stopped with `launchctl
    // bootout` before it moved (the move is refused while it is still
    // loaded), so a restart would only worry. A helper tool may still run.
    let parent = path.parent()?.file_name()?.to_str()?;
    (parent == "PrivilegedHelperTools").then_some("a helper tool")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::command::FakeRunner;

    fn dock_xml(tiles: &[&str]) -> String {
        let items: String = tiles
            .iter()
            .map(|u| {
                format!(
                    "<dict><key>tile-data</key><dict><key>file-data</key><dict><key>_CFURLString</key><string>{u}</string><key>_CFURLStringType</key><integer>15</integer></dict></dict></dict>"
                )
            })
            .collect();
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>autohide</key><true/><key>persistent-apps</key><array>{items}</array></dict></plist>"#
        )
    }

    #[test]
    fn lsregister_unregister_runs_as_user_per_removed_bundle() {
        let s = lsregister_spec(Path::new("/Applications/Foo.app"));
        assert!(s.program.ends_with("/lsregister"));
        assert_eq!(s.args, ["-u", "/Applications/Foo.app"]);
        assert_eq!(
            lsregister_bundle(&lsregister_id(Path::new("/Applications/Foo.app"))),
            Some(PathBuf::from("/Applications/Foo.app"))
        );
        assert_eq!(lsregister_bundle("pnpm:x"), None);
    }

    #[test]
    fn dock_tile_removed_only_when_file_data_points_at_removed_path() {
        let xml = dock_xml(&[
            "file:///Applications/Foo.app/",
            "file:///Applications/Foo.app.old/",
            "file:///Applications/Other%20App.app/",
        ]);
        let out = without_tiles(&xml, &[PathBuf::from("/Applications/Foo.app")]).unwrap();
        assert!(!out.contains("/Applications/Foo.app/<"), "{out}");
        assert!(out.contains("Foo.app.old"));
        assert!(out.contains("Other%20App.app"));
        assert!(out.contains("autohide"), "other keys are kept");
        // An encoded name matches its decoded path.
        let out2 = without_tiles(&xml, &[PathBuf::from("/Applications/Other App.app")]).unwrap();
        assert!(!out2.contains("Other%20App.app"));
        // Nothing to remove: no edit at all.
        assert!(without_tiles(&xml, &[PathBuf::from("/Applications/Nope.app")]).is_none());
        assert!(without_tiles("not a plist", &[PathBuf::from("/Applications/Foo.app")]).is_none());
    }

    #[test]
    fn dock_edit_reads_then_makes_one_import_with_stdin() {
        let xml = dock_xml(&["file:///Applications/Foo.app/"]);
        let r = FakeRunner::new(&[]).answering(&[("defaults export com.apple.dock -", &xml)]);
        let spec = dock_edit(&r, &[PathBuf::from("/Applications/Foo.app")]).unwrap();
        assert_eq!(spec.args, ["import", "com.apple.dock", "-"]);
        assert!(spec.stdin.is_some());
        // A failed read (no answer) is no edit.
        let none = FakeRunner::new(&[]);
        assert!(dock_edit(&none, &[PathBuf::from("/Applications/Foo.app")]).is_none());
        assert!(dock_edit(&r, &[]).is_none());
    }

    #[test]
    fn restart_needed_line_for_daemon_kext_system_extension() {
        // The daemon was stopped by bootout before its plist moved.
        assert!(restart_reason(Path::new("/Library/LaunchDaemons/x.plist")).is_none());
        assert!(restart_reason(Path::new("/Library/PrivilegedHelperTools/x")).is_some());
        assert!(restart_reason(Path::new("/Library/Extensions/X.kext")).is_some());
        assert!(
            restart_reason(Path::new(
                "/Applications/X.app/Contents/Library/E.systemextension"
            ))
            .is_some()
        );
        assert!(restart_reason(Path::new("/Applications/X.app")).is_none());
        assert!(restart_reason(Path::new("/Users/a/Library/LaunchAgents/x.plist")).is_none());
    }
}
