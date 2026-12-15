//! Colors and small widgets shared by the pages. The palette is the web
//! page's night theme (`gui-web/src/app.css`), so the two look alike.

use maccleanup::bridge::Snapshot;
use nsh_core::prelude::*;

pub const BG: u32 = 0x0b1020;
pub const SIDE: u32 = 0x0e1427;
pub const PANEL: u32 = 0x121a2e;
pub const LINE: u32 = 0x243050;
pub const TEXT: u32 = 0xe8edf8;
pub const DIM: u32 = 0x8d97b4;
pub const ACCENT: u32 = 0x8aa6ff;
pub const SAFE: u32 = 0x4fd6b0;
pub const CAUTION: u32 = 0xf2b866;
pub const GUARD: u32 = 0x8d97b4;
pub const OTHER: u32 = 0x5b6785;

/// `hex` with `alpha` (0 to 255) over whatever is behind.
pub fn tint(hex: u32, alpha: u32) -> Rgba {
    rgba((hex << 8) | alpha.min(255))
}

/// What the session said is safe, needs a call, or is protected.
pub fn safety(label: &str) -> u32 {
    match label {
        "safe" => SAFE,
        "guard" => GUARD,
        _ => CAUTION,
    }
}

pub type Snap = Signal<Option<Snapshot>>;

/// A value out of the latest snapshot, or `default` before the first.
pub fn read<T>(snap: Snap, default: T, f: impl Fn(&Snapshot) -> T) -> T {
    snap.with(|s| s.as_ref().map_or(default, |s| f(s)))
}

pub fn human(bytes: u64) -> String {
    maccleanup::fmt::human_size(bytes)
}

pub fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
    }
}

/// A flat button: `on_press` runs when it is pressed.
pub fn button(label: &'static str, on_press: impl Fn() + 'static) -> impl IntoElement {
    view()
        .px_3()
        .py_1()
        .rounded(px(7.0))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(PANEL))
        .on_press(on_press)
        .child(text(label).text_size(px(13.0)).text_color(rgb(TEXT)))
}

/// A thin share bar: `share` is 0 to 1, read again whenever it changes.
pub fn share_bar(color: u32, share: impl Fn() -> f32 + 'static) -> impl IntoElement {
    view()
        .h(px(5.0))
        .rounded(px(3.0))
        .bg(rgb(LINE))
        .overflow_hidden()
        .child(
            view()
                .h(px(5.0))
                .w(move || relative(share()))
                .bg(rgb(color)),
        )
}

pub fn page_title(title: &'static str) -> impl IntoElement {
    text(title)
        .text_size(px(15.0))
        .text_color(rgb(TEXT))
        .font_weight(FontWeight::BOLD)
}
