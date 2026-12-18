//! The window: nsh's AppKit backend. Only built with `--features gui`.

use anyhow::Result;
use nsh_platform_macos as platform;

const ICON: &[u8] = include_bytes!("../../icons/icon.png");

/// The icon the Dock and the app switcher show. A process without an app
/// bundle has no icon of its own, and nsh wants a file, so the embedded PNG
/// is written to the temp folder (replaced only when it differs).
fn icon_file() -> Option<std::path::PathBuf> {
    let path = std::env::temp_dir().join("maccleanup-icon.png");
    if std::fs::read(&path).ok().as_deref() != Some(ICON)
        && let Err(e) = std::fs::write(&path, ICON)
    {
        log::warn!("cannot write the Dock icon to {}: {e}", path.display());
        return None;
    }
    Some(path)
}

/// Standard base64, for the `data:` URL of the sidebar's icon.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn run() -> Result<()> {
    // The app's own icon in the sidebar, as the Dock shows it.
    let _ = super::ui::ICON_URL.set(format!("data:image/png;base64,{}", base64(ICON)));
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
