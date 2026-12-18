//! What every page shares: the context (session snapshot, selection, theme),
//! colors read from the current palette, units that mean points in a window
//! and whole cells in a terminal, and the few widgets the web page styles
//! (`.btn`, `.seg`, `.search`).

use nsh_core::platform::Idiom;
use nsh_core::prelude::*;

use super::theme::{Palette, Theme};
use super::treemap::Tile;
use crate::bridge::{NativePrompt, RowView, Snapshot};

pub type Snap = Signal<Option<Snapshot>>;

/// The app icon as a `data:` URL, set by the window's start-up (never in a terminal).
pub static ICON_URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// A terminal cell is 8 x 16 points (nsh's default grid).
pub const CELL_W: f32 = 8.0;
pub const CELL_H: f32 = 16.0;

/// Everything a page needs, `Copy` so closures can take it freely.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// The latest snapshot: coarse state (page, gauge, status, totals).
    pub snap: Snap,
    /// The Explorer's rows, replaced only when they really changed, so a row
    /// whose figures did not change redraws nothing.
    pub rows: Signal<Vec<RowView>>,
    /// The treemap's boxes, laid out when rows or size change (and not more
    /// than twice a second while a scan keeps changing them).
    pub tiles: Signal<Vec<Tile>>,
    /// The map's size in points, as laid out.
    pub map_size: Signal<(f32, f32)>,
    /// The selected row's key.
    pub sel: Signal<Option<String>>,
    pub theme: Signal<Theme>,
    /// The keyboard's row: an index into the Explorer's rows, or Home's folders.
    pub cursor: Signal<usize>,
    /// The filter box's text (the session has its own copy, set on every edit).
    pub filter: Signal<String>,
    /// Which graph: 0 treemap, 1 bars, 2 none.
    pub graph: Signal<usize>,
    /// The graph panel's height in points (`[` and `]` change it).
    pub map_h: Signal<f32>,
    pub list: ElementRef,
    pub filter_box: ElementRef,
    /// The menu has the keyboard (it does at start, as in the old terminal app).
    pub menu_focus: Signal<bool>,
    pub menu_cursor: Signal<usize>,
    /// The row key under the pointer, in the list or on the map: both show it.
    pub hover: Signal<Option<String>>,
    /// A short notice (an unbuilt page), cleared by a timer.
    pub toast: Signal<Option<String>>,
    /// A question that needs the user's explicit yes before the session acts.
    pub asking: Signal<Option<NativePrompt>>,
    /// Which button of the open dialog the arrow keys are on (Enter presses it).
    pub dialog_focus: Signal<usize>,
    /// Milliseconds since the finish dialog opened (drives the count-up).
    pub finish_ms: Signal<f32>,
    /// The details pane is on (`i` toggles it).
    pub details: Signal<bool>,
    /// The filter box has the keyboard (its own keys: Enter accepts, Esc clears).
    pub filter_editing: Signal<bool>,
    /// The confetti falling in the finish dialog.
    pub confetti: Signal<Vec<super::confetti::Piece>>,
    /// 100 ms ticks that move spinners and bars; it runs only while something is busy.
    pub clock: Signal<u64>,
    /// How far the open dialog has grown in, 0..=1 (the terminal's grow-in; 1 with no dialog or no animation).
    pub grow: Signal<f32>,
}

impl Ctx {
    pub fn pal(self) -> Palette {
        self.theme.get().palette()
    }

    /// A palette color, followed when the theme changes.
    pub fn c(self, pick: fn(&Palette) -> u32) -> impl Fn() -> Rgba + Copy + 'static {
        move || rgb(pick(&self.pal()))
    }

    /// A palette color with alpha (0 to 255).
    pub fn a(self, pick: fn(&Palette) -> u32, alpha: u32) -> impl Fn() -> Rgba + Copy + 'static {
        move || tint(pick(&self.pal()), alpha)
    }
}

/// `hex` with `alpha` (0 to 255) over whatever is behind.
pub fn tint(hex: u32, alpha: u32) -> Rgba {
    rgba((hex << 8) | alpha.min(255))
}

/// A value out of the latest snapshot, or `default` before the first.
pub fn read<T>(snap: Snap, default: T, f: impl Fn(&Snapshot) -> T) -> T {
    snap.with(|s| s.as_ref().map_or(default, f))
}

pub fn human(bytes: u64) -> String {
    crate::fmt::human_size(bytes)
}

/// `bytes` or `unknown` for a figure the scan has not reached.
pub fn maybe(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "…".to_owned(), human)
}

pub fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
    }
}

pub fn is_terminal() -> bool {
    idiom() == Idiom::Terminal
}

/// Horizontal size: `window` points, or `cells` columns in a terminal.
pub fn gx(window: f32, cells: f32) -> Points {
    px(if is_terminal() {
        cells * CELL_W
    } else {
        window
    })
}

/// Vertical size: `window` points, or `rows` rows in a terminal.
pub fn gy(window: f32, rows: f32) -> Points {
    px(if is_terminal() { rows * CELL_H } else { window })
}

/// Text size: the web page's, or the terminal's one size.
pub fn font(window: f32) -> Points {
    px(if is_terminal() { CELL_H } else { window })
}

/// A piece of text with the page's color and size; `content` is followed.
pub fn txt(
    ctx: Ctx,
    content: impl Fn() -> String + 'static,
    size: f32,
    color: fn(&Palette) -> u32,
) -> Text {
    let t = text(content).text_size(font(size)).text_color(ctx.c(color));
    // the window's interface font; a terminal draws with its own
    if is_terminal() {
        t
    } else {
        t.font_family(super::fonts::UI)
    }
}

/// `t` in the display font (brand, big numbers, titles); a terminal keeps its own.
pub fn display(t: Text) -> Text {
    if is_terminal() {
        t
    } else {
        t.font_family(super::fonts::DISPLAY)
    }
}

/// A `btn` whose words change.
pub fn btn_dyn(
    ctx: Ctx,
    label: impl Fn() -> String + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .h(gy(32.0, 1.0))
        .px(gx(14.0, 1.0))
        .items_center()
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .bg(ctx.c(|p| p.raise))
        .on_press(on_press)
        .child(txt(ctx, label, 13.5, |p| p.text).font_weight(FontWeight::SEMIBOLD))
}

/// `.btn`: a bordered, raised button; `primary` is the accent one.
pub fn btn(ctx: Ctx, label: &'static str, primary: bool, on_press: impl Fn() + 'static) -> View {
    view()
        .h(gy(32.0, 1.0))
        .px(gx(14.0, 1.0))
        .items_center()
        .justify_center()
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(move || {
            if primary {
                tint(0, 0)
            } else {
                ctx.c(|p| p.line)()
            }
        })
        .bg(move || {
            if primary {
                ctx.c(|p| p.accent)()
            } else {
                ctx.c(|p| p.raise)()
            }
        })
        .on_press(on_press)
        .child(
            text(label)
                .text_size(font(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if primary {
                        ctx.c(|p| p.accent_ink)()
                    } else {
                        ctx.c(|p| p.text)()
                    }
                }),
        )
}

/// `.seg`: a row of toggle buttons; `on(i)` says which one is pressed.
pub fn seg(
    ctx: Ctx,
    fill: bool,
    labels: &'static [&'static str],
    on: impl Fn(usize) -> bool + Copy + 'static,
    pick: impl Fn(usize) + Copy + 'static,
) -> View {
    let mut row = view()
        .flex_row()
        .p(px(if is_terminal() { 0.0 } else { 2.0 }))
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .bg(ctx.c(|p| p.panel));
    for (i, label) in labels.iter().enumerate() {
        row = row.child(
            view()
                .flex_row()
                .h(gy(24.0, 1.0))
                .px(gx(10.0, 1.0))
                .items_center()
                .justify_center()
                .when(fill, |v| v.flex_1())
                .rounded(px(if is_terminal() { 0.0 } else { 7.0 }))
                .bg(move || {
                    if on(i) {
                        ctx.c(|p| p.raise)()
                    } else {
                        tint(0, 0)
                    }
                })
                .on_press(move || pick(i))
                .child(
                    text(*label)
                        .text_size(font(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || {
                            if on(i) {
                                ctx.c(|p| p.text)()
                            } else {
                                ctx.c(|p| p.muted)()
                            }
                        }),
                ),
        );
    }
    row
}

pub fn warn_bar(ctx: Ctx, words: Box<dyn Fn() -> String>) -> View {
    view()
        .px(gx(12.0, 1.0))
        .py(gy(8.0, 0.0))
        .mb(gy(8.0, 0.0))
        .rounded(px(if is_terminal() { 0.0 } else { 8.0 }))
        .bg(ctx.a(|p| p.caution, 36))
        .flex_row()
        .items_center()
        .child(view().mr(gx(8.0, 1.0)).child(super::icons::icon(
            ctx,
            super::icons::Icon::Warn,
            16.0,
            |p| p.caution,
        )))
        .child(txt(ctx, words, 12.5, |p| p.caution))
}

/// `.warnbar`: Full Disk Access missing, folders that could not be read, and
/// a note when the folder explored is not the home folder.
pub fn warnings(ctx: Ctx, denied: impl Fn() -> usize + Copy + 'static) -> View {
    let bar = move |words: Box<dyn Fn() -> String>| warn_bar(ctx, words);
    let unread = move || {
        let n = denied();
        if n > 0 {
            format!(
                "{n} folder{} could not be read",
                if n == 1 { "" } else { "s" }
            )
        } else {
            "some folders cannot be read".to_owned()
        }
    };
    view()
        .child(when(
            move || read(ctx.snap, false, |s| s.status.fda_missing),
            move || {
                bar(Box::new(move || {
                    format!(
                        "Full Disk Access is missing: {}. Grant it to MacCleanup in System Settings, Privacy & Security, then open the app again.",
                        unread()
                    )
                }))
            },
        ))
        .child(when(
            move || !read(ctx.snap, false, |s| s.status.fda_missing) && denied() > 0,
            move || bar(Box::new(move || format!("{}.", unread()))),
        ))
        .child(when(
            move || read(ctx.snap, false, |s| s.status.root_note.is_some()),
            move || bar(Box::new(move || read(ctx.snap, String::new(), |s| s.status.root_note.clone().unwrap_or_default()))),
        ))
}
