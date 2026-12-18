//! The Dock icon. `cargo run` and `cargo install` give a bare program, which
//! macOS shows with a generic icon, and window icons are not shown at all, so
//! the app sets its own. (A bundled `.app` would take `icons/icon.icns`.)

use objc2::AllocAnyThread;
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{MainThreadMarker, NSData};

const ICON: &[u8] = include_bytes!("../../../icons/icon.png");

/// Call on the main thread (Tauri's `setup` runs there). Anywhere else, or if
/// the image cannot be read, the generic icon stays: not worth failing for.
pub fn set_icon() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(ICON)) else {
        return;
    };
    // SAFETY: a valid image, set on the main thread.
    unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_icon_is_a_1024_square_png() {
        assert_eq!(&ICON[..8], b"\x89PNG\r\n\x1a\n");
        // IHDR: width and height, big endian, right after its name.
        assert_eq!(&ICON[12..16], b"IHDR");
        assert_eq!(&ICON[16..20], &1024u32.to_be_bytes());
        assert_eq!(&ICON[20..24], &1024u32.to_be_bytes());
    }
}
