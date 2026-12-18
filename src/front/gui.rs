//! The window: nsh's AppKit backend. Only built with `--features gui`.

use anyhow::Result;
use nsh_platform_macos as platform;

/// The icon the Dock and the app switcher show. A process without an app
/// bundle has no icon of its own, and nsh wants a file, so the embedded PNG
/// is written to the temp folder (replaced only when it differs).
fn icon_file() -> Option<std::path::PathBuf> {
    const ICON: &[u8] = include_bytes!("../../icons/icon.png");
    let path = std::env::temp_dir().join("maccleanup-icon.png");
    if std::fs::read(&path).ok().as_deref() != Some(ICON)
        && let Err(e) = std::fs::write(&path, ICON)
    {
        log::warn!("cannot write the Dock icon to {}: {e}", path.display());
        return None;
    }
    Some(path)
}

pub fn run() -> Result<()> {
    // `run_app` returns when the window or the app closes; the exit code it
    // reports is nsh's own and says nothing the session has not.
    let _ = platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<super::app::App>()),
        platform::AppOptions {
            title: "MacCleanup".to_owned(),
            size: (1180, 780),
            icon: icon_file(),
            ..Default::default()
        },
    );
    Ok(())
}
