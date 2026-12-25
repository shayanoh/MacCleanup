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
    /// Which dialog layer `grow` belongs to (`dialogs::layer`): a new dialog must not
    /// take the previous one's finished grow-in for its own.
    pub grow_of: Signal<&'static str>,
    /// The question over a dialog has its own focus and its own grow-in.
    pub ask_focus: Signal<usize>,
    pub ask_grow: Signal<f32>,
    /// The details pane's scroll view, where it is (points) and how big its viewport and content are.
    pub detail_scroll: ElementRef,
    pub detail_y: Signal<f32>,
    pub detail_view_h: Signal<f32>,
    /// Whether the list on screen shows its last row (fed by its scroll events):
    /// when the tray takes room from the list, one that was at its end stays there.
    pub list_at_end: Signal<bool>,
    pub detail_content_h: Signal<f32>,
    /// The open dialog's scrolling body: the same four things.
    pub body_scroll: ElementRef,
    pub body_y: Signal<f32>,
    pub body_view_h: Signal<f32>,
    pub body_content_h: Signal<f32>,
    /// The id of the dialog `body_content_h` was measured for: all dialogs
    /// share these, and one must not count as seen by another's height.
    pub body_of: Signal<u64>,
}

impl Ctx {
    /// A context with nothing read yet: every signal at its start.
    pub fn new() -> Ctx {
        Ctx {
            snap: signal(None),
            rows: signal(Vec::new()),
            tiles: signal(Vec::new()),
            map_size: signal((0.0, 0.0)),
            sel: signal(None),
            theme: signal(super::theme::load()),
            cursor: signal(0),
            filter: signal(String::new()),
            graph: signal(0),
            map_h: signal(if is_terminal() { 18.0 * CELL_H } else { 292.0 }),
            list: element_ref(),
            filter_box: element_ref(),
            menu_focus: signal(false),
            menu_cursor: signal(0),
            hover: signal(None),
            toast: signal(None),
            asking: signal(None),
            dialog_focus: signal(0),
            finish_ms: signal(0.0),
            details: signal(true),
            filter_editing: signal(false),
            confetti: signal(Vec::new()),
            clock: signal(0),
            grow: signal(0.0),
            grow_of: signal(""),
            ask_focus: signal(0),
            ask_grow: signal(0.0),
            detail_scroll: element_ref(),
            detail_y: signal(0.0),
            detail_view_h: signal(0.0),
            list_at_end: signal(false),
            detail_content_h: signal(0.0),
            body_scroll: element_ref(),
            body_y: signal(0.0),
            body_view_h: signal(0.0),
            body_content_h: signal(0.0),
            body_of: signal(0),
        }
    }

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
        .justify_center()
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .bg(ctx.c(|p| p.raise))
        .focusable(false)
        .on_press(on_press)
        .child(txt(ctx, label, 13.5, |p| p.text).font_weight(FontWeight::SEMIBOLD))
}

/// The scroll listener every list gets: it keeps `Ctx::list_at_end`.
pub fn list_scrolled(ctx: Ctx) -> impl Fn(&ScrollEvent) + 'static {
    move |e: &ScrollEvent| {
        let at_end = e.offset.y.0 + e.size.height.0 + 1.0 >= e.content_size.height.0;
        if ctx.list_at_end.get_untracked() != at_end {
            ctx.list_at_end.set(at_end);
        }
    }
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
        .focusable(false)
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
                .focusable(false)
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

/// `.tabs`: the tab strip. A window draws the web page's bar (a line under the
/// whole strip, the active tab underlined in the accent colour); a terminal a
/// row of boxes.
pub fn tab_strip(ctx: Ctx, children: impl IntoElement) -> View {
    let strip = view().flex_row().pb(gy(10.0, 0.0));
    if is_terminal() {
        strip.gap(gx(8.0, 1.0)).child(children)
    } else {
        strip.gap(px(6.0)).child(
            view()
                .flex_row()
                .flex_1()
                .gap(px(6.0))
                .border_b(px(1.0))
                .border_b_color(ctx.c(|p| p.line))
                .child(children),
        )
    }
}

/// One tab: its title, a muted line of figures and, in the marked colour, what
/// is marked in it.
pub fn tab_cell(
    ctx: Ctx,
    on: impl Fn() -> bool + Copy + 'static,
    title: impl Fn() -> String + 'static,
    figures: impl Fn() -> String + 'static,
    marked: impl Fn() -> String + 'static,
    press: impl Fn() + 'static,
) -> View {
    if is_terminal() {
        return view()
            .flex_1()
            .px(gx(12.0, 1.0))
            .py(gy(8.0, 0.0))
            .border_1()
            .border_color(move || {
                if on() {
                    ctx.c(|p| p.accent)()
                } else {
                    ctx.c(|p| p.line_soft)()
                }
            })
            .bg(move || {
                if on() {
                    ctx.a(|p| p.accent, ctx.pal().accent_soft_alpha)()
                } else {
                    ctx.c(|p| p.panel)()
                }
            })
            .focusable(false)
            .on_press(press)
            .child(txt(ctx, title, 13.5, |p| p.text).font_weight(FontWeight::SEMIBOLD))
            .child(txt(
                ctx,
                move || {
                    let m = marked();
                    format!("{}{m}", figures())
                },
                12.0,
                |p| p.muted,
            ));
    }
    view()
        .flex_row()
        .items_baseline()
        .gap(px(8.0))
        .px(px(12.0))
        .pt(px(7.0))
        .pb(px(9.0))
        .border_b(px(3.0))
        .border_b_color(move || {
            if on() {
                ctx.c(|p| p.accent)()
            } else {
                tint(0, 0)
            }
        })
        .focusable(false)
        .on_press(press)
        .child(
            display(txt(ctx, title, 15.0, |p| p.muted))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if on() {
                        ctx.c(|p| p.text)()
                    } else {
                        ctx.c(|p| p.muted)()
                    }
                }),
        )
        .child(txt(ctx, figures, 12.0, |p| p.muted))
        .child(txt(ctx, marked, 12.0, |p| p.marked).font_weight(FontWeight::SEMIBOLD))
}

/// How far the details pane can scroll (points), 0 when everything fits.
pub fn detail_room(ctx: Ctx) -> f32 {
    (ctx.detail_content_h.get_untracked() - ctx.detail_view_h.get_untracked()).max(0.0)
}

/// `J`/`K` on a page with a details pane: scrolls it by `lines` text lines.
pub fn scroll_details(ctx: Ctx, lines: f32) {
    let y = (ctx.detail_y.get_untracked() + lines * 16.0).clamp(0.0, detail_room(ctx));
    ctx.detail_y.set(y);
    ctx.detail_scroll.scroll_to(point(px(0.0), px(y)), true);
}

/// A details pane that scrolls: `body` is its column (it gets the pane's
/// padding), `subject` changes when another thing is shown (back to the top).
/// A terminal shows `…` at the foot while there is more below (`J`/`K` scroll).
pub fn scroll_pane(ctx: Ctx, subject: impl Fn() -> String + 'static, body: View) -> View {
    // back to the top when another thing is shown (not on every snapshot)
    let last = std::cell::RefCell::new(String::new());
    effect(move || {
        let now = subject();
        if *last.borrow() != now {
            *last.borrow_mut() = now;
            ctx.detail_y.set(0.0);
            ctx.detail_scroll.scroll_to(point(px(0.0), px(0.0)), false);
        }
    });
    let more = move || {
        ctx.detail_content_h.get() - ctx.detail_view_h.get() > 1.0
            && ctx.detail_y.get() + 1.0 < ctx.detail_content_h.get() - ctx.detail_view_h.get()
    };
    view()
        .w(gx(300.0, 38.0))
        .bg(ctx.c(|p| p.side))
        .border_l(px(1.0))
        .border_l_color(ctx.c(|p| p.line_soft))
        .child(
            scroll()
                .element_ref(&ctx.detail_scroll)
                .flex_1()
                .on_scroll(move |e: &ScrollEvent| {
                    ctx.detail_y.set(e.offset.y.0);
                    ctx.detail_view_h.set(e.size.height.0);
                    ctx.detail_content_h.set(e.content_size.height.0);
                })
                .on_layout(move |b: &Bounds<Points>| {
                    if ctx.detail_view_h.get_untracked() != b.size.height.0 {
                        ctx.detail_view_h.set(b.size.height.0);
                    }
                })
                .child(
                    body.p(gx(20.0, 2.0))
                        .pt(gy(64.0, 2.0))
                        .gap(gy(10.0, 0.0))
                        .on_layout(move |b: &Bounds<Points>| {
                            if ctx.detail_content_h.get_untracked() != b.size.height.0 {
                                ctx.detail_content_h.set(b.size.height.0);
                            }
                        }),
                ),
        )
        .child(when(
            move || is_terminal() && more(),
            move || {
                view()
                    .absolute()
                    .bottom(px(0.0))
                    .left(px(0.0))
                    .px(gx(20.0, 2.0))
                    .bg(ctx.c(|p| p.side))
                    .child(txt(
                        ctx,
                        || "\u{2026}  J/K scroll".to_owned(),
                        12.0,
                        |p| p.muted,
                    ))
            },
        ))
}

/// How far the dialog's body can scroll (points).
pub fn body_room(ctx: Ctx) -> f32 {
    (ctx.body_content_h.get_untracked() - ctx.body_view_h.get_untracked()).max(0.0)
}

/// Has the dialog's body been scrolled to its end (or does it all fit)?
pub fn review_at_end(ctx: Ctx) -> bool {
    // not measured yet: nothing was drawn, so nothing was seen
    ctx.body_of.get() == read(ctx.snap, 0, |s| s.dialog.as_ref().map_or(0, |d| d.id))
        && ctx.body_view_h.get() > 0.0
        && ctx.body_content_h.get() > 0.0
        && (ctx.body_content_h.get() - ctx.body_view_h.get() < 1.0
            // within a line of the end: the window's offset can stop a few points short
            || ctx.body_y.get() + 12.0 >= ctx.body_content_h.get() - ctx.body_view_h.get())
}

/// Scrolls the dialog's body by `lines` text lines (negative: up); `lines` of
/// 1000 or -1000 go to the end or the start.
pub fn scroll_body(ctx: Ctx, lines: f32) {
    let y = (ctx.body_y.get_untracked() + lines * 16.0).clamp(0.0, body_room(ctx));
    ctx.body_y.set(y);
    ctx.body_scroll.scroll_to(point(px(0.0), px(y)), true);
}
