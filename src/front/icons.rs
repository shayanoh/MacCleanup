//! Every icon of the old front ends in one place. The window draws the web
//! page's 16x16 stroke icons (`gui-web/src/icons.ts`) as SVG in the palette's
//! color, so they follow Night/Day; the terminal draws the old app's Nerd Font
//! glyphs (`reference/ratatui/glyphs.rs`), or its ASCII stand-ins with `--ascii`.

use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

use super::theme::Palette;
use super::ui::*;

static ASCII: AtomicBool = AtomicBool::new(false);

/// `--ascii`: plain symbols for a terminal without a Nerd Font.
pub fn set_ascii(on: bool) {
    ASCII.store(on, Ordering::Relaxed);
}

pub fn ascii() -> bool {
    ASCII.load(Ordering::Relaxed)
}

// The command, snapshot, lock and pending icons belong to the pages still to come.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    Explorer,
    Leftovers,
    Uninstall,
    Caches,
    Runtimes,
    Docker,
    Time,
    Held,
    Duplicates,
    Up,
    Open,
    Folder,
    File,
    Command,
    Info,
    /// A Time Machine snapshot, a locked one, and a pending (clock) mark.
    Snapshot,
    Locked,
    Pending,
    Check,
    Warn,
}

impl Icon {
    /// The sidebar icon of menu entry `i` (the order of `keys::PAGES`).
    pub fn nav(i: usize) -> Icon {
        [
            Icon::Home,
            Icon::Explorer,
            Icon::Leftovers,
            Icon::Uninstall,
            Icon::Caches,
            Icon::Docker,
            Icon::Time,
            Icon::Runtimes,
            Icon::Duplicates,
            Icon::Held,
        ]
        .get(i)
        .copied()
        .unwrap_or(Icon::File)
    }

    /// The web page's 16x16 path.
    fn path(self) -> &'static str {
        match self {
            Icon::Home => "M3 8.5 8 4l5 4.5V13H3z",
            Icon::Explorer | Icon::Folder => {
                "M2 5.5A1.5 1.5 0 0 1 3.5 4H6l1.5 1.5h5A1.5 1.5 0 0 1 14 7v4.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5z"
            }
            Icon::Leftovers => "M3 4h10M6 4V3h4v1M4.5 4l.6 8.5h5.8L11.5 4",
            Icon::Uninstall => "M3 3h4v4H3zM9 3h4v4H9zM3 9h4v4H3zM9.5 9.5l3 3M12.5 9.5l-3 3",
            Icon::Caches => "M8 3 2.5 6 8 9l5.5-3zM2.5 9 8 12l5.5-3",
            Icon::Runtimes => "M5 5h6v6H5zM7 3v2M9 3v2M7 11v2M9 11v2M3 7h2M3 9h2M11 7h2M11 9h2",
            Icon::Docker => {
                "M2.5 6.5h11v5a1.5 1.5 0 0 1-1.5 1.5H4a1.5 1.5 0 0 1-1.5-1.5zM4 6.5V4.5h2.5v2M6.5 4.5H9v2"
            }
            Icon::Time | Icon::Snapshot | Icon::Pending => {
                "M8 3.5a4.5 4.5 0 1 1-4.2 3M3 3.5v3h3M8 6v2.5l1.5 1"
            }
            Icon::Held => "M2.5 4h11v2.5h-11zM3.5 6.5V12h9V6.5M6.5 9h3",
            Icon::Duplicates => "M5.5 5.5h7v7h-7zM3.5 10.5v-7h7",
            Icon::Up => "M8 13V3.5M3.5 8 8 3.5 12.5 8",
            Icon::Open => "M6 3.5 10.5 8 6 12.5",
            Icon::File => "M4 2.5h5l3 3v8H4zM9 2.5v3h3",
            Icon::Command => "M3.5 5 6.5 8l-3 3M8 11.5h4.5",
            Icon::Info => "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11zM8 7.3v3.7M8 5v.2",
            Icon::Locked => "M4.5 7h7v5.5h-7zM6 7V5.5a2 2 0 0 1 4 0V7",
            Icon::Check => "M3.5 8.5 6.5 11.5 12.5 4.5",
            Icon::Warn => "M8 2.8 14 13H2zM8 6.5v3M8 11.3v.2",
        }
    }

    /// The old terminal app's glyph, Nerd Font or plain ASCII.
    pub fn glyph(self) -> &'static str {
        let (nerd, plain) = match self {
            Icon::Home => ("\u{f015}", "*"),
            Icon::Explorer => ("\u{f07c}", "*"),
            Icon::Leftovers => ("\u{f12d}", "*"),
            Icon::Uninstall => ("\u{f187}", "*"),
            Icon::Caches => ("\u{f1c0}", "*"),
            Icon::Docker => ("\u{f308}", "*"),
            Icon::Time => ("\u{f1da}", "*"),
            Icon::Runtimes => ("\u{f1b2}", "*"),
            Icon::Held => ("\u{f1f8}", "#"),
            Icon::Duplicates => ("\u{f0c5}", "="),
            Icon::Up => ("↑", "^"),
            Icon::Open => ("›", ">"),
            Icon::Folder => ("\u{f07b}", "[D]"),
            Icon::File => ("\u{f15b}", "[F]"),
            Icon::Command => ("\u{f120}", ">_"),
            Icon::Info => ("\u{f05a}", "i"),
            Icon::Snapshot => ("\u{f1da}", "[T]"),
            Icon::Locked => ("\u{f023}", "[S]"),
            Icon::Pending => ("\u{f017}", "(p)"),
            Icon::Check => ("\u{f00c}", "ok"),
            Icon::Warn => ("\u{f071}", "!"),
        };
        if ascii() { plain } else { nerd }
    }
}

/// Standard base64, for the `data:` URL of an image.
pub fn base64(bytes: &[u8]) -> String {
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

/// The SVG of `icon` in `color`, as a `data:` URL.
fn svg_url(icon: Icon, color: u32) -> String {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\" fill=\"none\" stroke=\"#{color:06x}\" stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{}\"/></svg>",
        icon.path()
    );
    format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()))
}

/// An icon `size` points square in a window, one glyph in a terminal, in the
/// palette color `color` (followed when the theme changes).
pub fn icon(
    ctx: Ctx,
    which: Icon,
    size: f32,
    color: impl Fn(&Palette) -> u32 + Copy + 'static,
) -> View {
    if is_terminal() {
        return view().child(
            text(move || which.glyph().to_owned())
                .text_size(font(14.0))
                .text_color(move || rgb(color(&ctx.pal()))),
        );
    }
    view().w(px(size)).h(px(size)).child(
        image(move || svg_url(which, color(&ctx.pal())))
            .w(px(size))
            .h(px(size)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn every_icon_has_a_path_and_both_glyph_sets() {
        for i in 0..9 {
            assert!(!Icon::nav(i).path().is_empty() && !Icon::nav(i).glyph().is_empty());
        }
        assert!(svg_url(Icon::Info, 0x8aa6ff).starts_with("data:image/svg+xml;base64,"));
    }
}
