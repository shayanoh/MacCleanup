//! The window: nsh's AppKit backend. Only built with `--features gui`.

use anyhow::Result;
use nsh_platform_macos as platform;

pub fn run() -> Result<()> {
    // `run_app` returns when the window or the app closes; the exit code it
    // reports is nsh's own and says nothing the session has not.
    let _ = platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<super::app::App>()),
        platform::AppOptions {
            title: "MacCleanup".to_owned(),
            size: (1180, 780),
            ..Default::default()
        },
    );
    Ok(())
}
