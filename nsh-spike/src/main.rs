//! THROWAWAY SPIKE: runs the nsh app on the machine's native backend (AppKit
//! on macOS). The session is opened by the app itself, on first use, so that
//! `nsh run --target tui|gpui` (which never call this `main`) work too.
//! `MACCLEANUP_ROOT` is the folder to scan (default: the home folder).

use nsh_platform_macos as platform;

fn main() -> impl std::process::Termination {
    env_logger::init();
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<nsh_app_maccleanup_nsh::App>()),
        platform::AppOptions {
            title: "MacCleanup NSH".to_owned(),
            size: (1180, 780),
            ..Default::default()
        },
    )
}
