//! The web page's two palettes ("chart room, night" and "survey paper, day",
//! `gui-web/src/app.css`) and the choice between them. The choice is kept in
//! a small file and defaults to the system's appearance, as the web page did
//! with `prefers-color-scheme`.

use std::path::PathBuf;

/// Every color of one theme as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg: u32,
    pub side: u32,
    pub panel: u32,
    pub raise: u32,
    pub hover: u32,
    pub line: u32,
    pub line_soft: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub accent: u32,
    pub accent_ink: u32,
    /// The accent's alpha (0 to 255) for `accent-soft`.
    pub accent_soft_alpha: u32,
    pub safe: u32,
    pub caution: u32,
    pub guard: u32,
    pub marked: u32,
    /// How much of a box's own color a treemap tile takes, in percent.
    pub tile_mix: u32,
}

pub const NIGHT: Palette = Palette {
    bg: 0x0b1020,
    side: 0x0e1427,
    panel: 0x121a2e,
    raise: 0x19233b,
    hover: 0x1d2946,
    line: 0x243050,
    line_soft: 0x1a2542,
    text: 0xe8edf8,
    muted: 0x92a0bd,
    faint: 0x66738f,
    accent: 0x8aa6ff,
    accent_ink: 0x0b1020,
    accent_soft_alpha: 41,
    safe: 0x4fd6b0,
    caution: 0xf2b866,
    guard: 0x8d97b4,
    marked: 0xff7b7b,
    tile_mix: 22,
};

pub const DAY: Palette = Palette {
    bg: 0xe9edf5,
    side: 0xe1e6f0,
    panel: 0xf6f8fc,
    raise: 0xffffff,
    hover: 0xeaeffa,
    line: 0xcdd5e5,
    line_soft: 0xdbe1ee,
    text: 0x121a2e,
    muted: 0x55627f,
    faint: 0x7d89a4,
    accent: 0x3b5bdb,
    accent_ink: 0xffffff,
    accent_soft_alpha: 31,
    safe: 0x0b8f70,
    caution: 0xb36d06,
    guard: 0x66728f,
    marked: 0xd63f3f,
    tile_mix: 17,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Night,
    Day,
}

impl Theme {
    pub fn palette(self) -> Palette {
        match self {
            Theme::Night => NIGHT,
            Theme::Day => DAY,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Theme::Night => "night",
            Theme::Day => "day",
        }
    }
}

impl Palette {
    /// What the session calls a box: `"safe"`, `"guard"`, anything else needs a call.
    pub fn safety(&self, label: &str) -> u32 {
        match label {
            "safe" => self.safe,
            "guard" => self.guard,
            _ => self.caution,
        }
    }
}

/// CSS `color-mix(in srgb, a pct%, b)`: `pct` percent of `a` over `b`.
pub fn mix(a: u32, b: u32, pct: u32) -> u32 {
    let pct = pct.min(100);
    let channel = |shift: u32| {
        let (x, y) = ((a >> shift) & 0xff, (b >> shift) & 0xff);
        (x * pct + y * (100 - pct) + 50) / 100
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/MacCleanup/theme"))
}

/// Whether macOS is in dark mode (`defaults` prints "Dark" only then).
fn system_is_dark() -> bool {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleInterfaceStyle"])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "Dark")
}

/// The saved choice, else the system's appearance.
pub fn load() -> Theme {
    let saved = file().and_then(|f| std::fs::read_to_string(f).ok());
    match saved.as_deref().map(str::trim) {
        Some("night") => Theme::Night,
        Some("day") => Theme::Day,
        _ if system_is_dark() => Theme::Night,
        _ => Theme::Day,
    }
}

/// Remembers the choice; failing to is not worth bothering the user about.
pub fn save(theme: Theme) {
    let Some(file) = file() else { return };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&file, theme.name()) {
        log::warn!("cannot save the theme to {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixing_matches_css_color_mix() {
        assert_eq!(mix(0xffffff, 0x000000, 50), 0x808080);
        assert_eq!(mix(0x123456, 0xabcdef, 100), 0x123456);
        assert_eq!(mix(0x123456, 0xabcdef, 0), 0xabcdef);
        // night: a "safe" tile over the panel, 22%
        assert_eq!(mix(NIGHT.safe, NIGHT.panel, 22), 0x1f434b);
    }

    #[test]
    fn the_two_palettes_differ_in_every_surface() {
        assert_ne!(NIGHT.bg, DAY.bg);
        assert_ne!(NIGHT.panel, DAY.panel);
        assert_ne!(NIGHT.text, DAY.text);
    }
}
