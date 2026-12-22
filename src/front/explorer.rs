//! The Explorer, from `gui-web/src/Explorer.svelte` and `Treemap.svelte` and
//! their CSS: top bar, folder totals, treemap, legend and the sortable table.
//! Marks, the tray, the review and the details pane come next; until then
//! this page only looks and navigates, it never deletes.

use std::time::Duration;

use nsh_core::prelude::*;

use super::icons::{Icon, icon};
use super::session::send;
use super::theme::Palette;
use super::treemap::{Rect, TERMINAL, Tile, WINDOW, label_for, layout};
use super::ui::*;
use crate::bridge::{Command, MarkView, RowView, SortKey};

/// The terminal's own motion between two sets of boxes. nsh animates frames
/// but sizes a text box by its content, so the boxes are tweened here: the
/// same ones (by key) move and resize, leaving ones shrink away, arriving ones
/// grow in, as `gui-web/src/navigate.ts` does in the window.
struct Tween {
    from: Vec<Tile>,
    to: Vec<Tile>,
    start: std::time::Instant,
    ms: f32,
}

thread_local! {
    static TWEEN: std::cell::RefCell<Option<Tween>> = const { std::cell::RefCell::new(None) };
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect {
        x: lerp(a.x, b.x, t),
        y: lerp(a.y, b.y, t),
        w: lerp(a.w, b.w, t),
        h: lerp(a.h, b.h, t),
    }
}

/// The same box, smaller, about its middle (`small` in navigate.ts).
fn smaller(r: Rect) -> Rect {
    Rect {
        x: r.x + r.w * 0.2,
        y: r.y + r.h * 0.2,
        w: r.w * 0.6,
        h: r.h * 0.6,
    }
}

/// 0 to 1 along `cubic-bezier(0.45, 0, 0.25, 1)`, near enough: smoothstep.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The boxes `linear` (0 to 1) of the way from `from` to `to`.
fn between(from: &[Tile], to: &[Tile], linear: f32) -> Vec<Tile> {
    let e = ease(linear);
    let mut out = Vec::with_capacity(to.len() + from.len() / 4);
    let place = |mut t: Tile, rect: Rect| {
        t.rect = TERMINAL.snapped(rect);
        t.label = label_for(&TERMINAL, t.depth, &t.rect);
        t
    };
    for old in from.iter().filter(|o| !to.iter().any(|n| n.key == o.key)) {
        if e < 0.7 {
            out.push(place(
                old.clone(),
                lerp_rect(old.rect, smaller(old.rect), e / 0.7),
            ));
        }
    }
    for new in to {
        match from.iter().find(|o| o.key == new.key) {
            Some(old) => out.push(place(new.clone(), lerp_rect(old.rect, new.rect, e))),
            None if e >= 0.25 => {
                out.push(place(
                    new.clone(),
                    lerp_rect(smaller(new.rect), new.rect, (e - 0.25) / 0.75),
                ));
            }
            None => {}
        }
    }
    out.retain(|t| t.rect.w >= TERMINAL.min_w && t.rect.h >= TERMINAL.min_h);
    out
}

/// One frame of the running tween (about 30 times a second; free when idle).
pub fn tick(ctx: Ctx) {
    let frame = TWEEN.with(|tween| {
        let mut tween = tween.borrow_mut();
        let t = tween.as_ref()?;
        let linear = t.start.elapsed().as_secs_f32() * 1000.0 / t.ms;
        if linear >= 1.0 {
            return tween.take().map(|t| t.to);
        }
        Some(between(&t.from, &t.to, linear))
    });
    if let Some(tiles) = frame {
        ctx.tiles.set(tiles);
    }
}

/// Lays the treemap out again from the current path, rows and map size.
/// `motion` is how many milliseconds to glide there (a terminal's own tween;
/// a window animates through `animate_layout`, set by the caller).
pub fn relayout(ctx: Ctx, motion: Option<f32>) {
    let (w, h) = ctx.map_size.get_untracked();
    let path = ctx.snap.with(|s| {
        s.as_ref()
            .filter(|s| s.screen == "explorer")
            .map(|s| s.explorer.path.clone())
    });
    let on_list = ctx.snap.with(|s| {
        s.as_ref().is_some_and(|s| {
            super::list::is_list(s.screen) || s.docker.is_some() || s.browse.is_some()
        })
    });
    let tiles = match path {
        Some(path) if w > 0.0 && h > 0.0 => {
            let metrics = if is_terminal() { &TERMINAL } else { &WINDOW };
            ctx.rows.with(|rows| layout(metrics, &path, rows, w, h))
        }
        _ if on_list && w > 0.0 && h > 0.0 => super::list::tiles_for(ctx, w, h),
        _ => Vec::new(),
    };
    let animate = ctx.snap.with(|s| s.as_ref().is_none_or(|s| s.animate));
    if is_terminal() {
        let shown = ctx.tiles.get_untracked();
        match motion {
            Some(ms) if animate && !shown.is_empty() && !tiles.is_empty() => {
                TWEEN.with(|t| {
                    *t.borrow_mut() = Some(Tween {
                        from: shown,
                        to: tiles,
                        start: std::time::Instant::now(),
                        ms,
                    });
                });
            }
            _ => {
                TWEEN.with(|t| *t.borrow_mut() = None);
                if ctx.tiles.with(|old| *old != tiles) {
                    ctx.tiles.set(tiles);
                }
            }
        }
        return;
    }
    // Equal boxes notify nobody: a rescan that changed nothing redraws nothing.
    if ctx.tiles.with(|old| *old != tiles) {
        ctx.tiles.set(tiles);
    }
}

/// A click puts the keyboard where the pointer is: the list has the keys, and
/// `j`/`k` go on from the clicked row.
fn point_at(ctx: Ctx, row_key: &str) {
    ctx.menu_focus.set(false);
    if let Some(i) = ctx.rows.with(|r| r.iter().position(|r| r.key == row_key)) {
        ctx.cursor.set(i);
    }
}

/// A click on a row selects it (and shows its details), as on the web page:
/// the folder opens from its name, or from the details pane.
fn select_row(ctx: Ctx, row_key: String, row_id: String) {
    point_at(ctx, &row_key);
    ctx.sel.set(Some(row_key));
    send(Command::Inspect { id: Some(row_id) });
}

/// A box of the map: click selects, clicking the selected folder opens it (the
/// web page uses a double click, which nsh has no event for). (the web page uses a
/// double click, which a terminal has no good way to say).
fn activate(ctx: Ctx, row_key: String, row_id: String, is_dir: bool) {
    point_at(ctx, &row_key);
    if ctx.sel.with(|s| s.as_deref() == Some(row_key.as_str())) && is_dir {
        send(Command::OpenFolder { id: row_id });
    } else {
        ctx.sel.set(Some(row_key));
        send(Command::Inspect { id: Some(row_id) });
    }
}

/// `.tile.marked`: stripes of the marked colour (38%) over the box, as the web
/// page's `repeating-linear-gradient(135deg, .. 0 7px, transparent 7px 14px)`.
fn hatch(marked: bool, color: u32) -> nsh_core::element::Style {
    use nsh_core::{StyleKey, StyleValue};
    if !marked {
        return nsh_core::element::Style::default();
    }
    let css =
        format!("repeating-linear-gradient(135deg, #{color:06x}61 0 7px, transparent 7px 14px)");
    match StyleKey::BackgroundImage.parse_value(StyleValue::Str(&css)) {
        Ok(value) => nsh_core::element::Style::default().with(StyleKey::BackgroundImage, value),
        Err(_) => nsh_core::element::Style::default(),
    }
}

fn ring(color: Rgba, spread: f32) -> BoxShadow {
    BoxShadow {
        spread: px(spread),
        color: color.into(),
        inset: true,
        ..BoxShadow::default()
    }
}

/// Whether the pointer is on the row `key` (in the list or on the map).
fn hovered(ctx: Ctx, key: &str) -> bool {
    // a terminal's pointer stays where it was while the keys move the cursor:
    // the old app had one highlight, the cursor's
    !is_terminal() && ctx.hover.with(|h| h.as_deref() == Some(key))
}

/// One box of the map: `.tile` (depth 0) or `.kid` (depth 1).
fn window_tile(ctx: Ctx, t: ReadSignal<Tile>) -> View {
    let hue = move |p: &Palette| p.safety(t.get().safety);
    let is_selected = move || {
        ctx.sel
            .with(|s| s.as_deref() == Some(t.get().row_key.as_str()))
    };
    let depth = move || t.get().depth;
    view()
        .absolute()
        .left(move || px(t.get().rect.x))
        .top(move || px(t.get().rect.y))
        .w(move || px(t.get().rect.w))
        .h(move || px(t.get().rect.h))
        .overflow_hidden()
        // Padding is a floor on a box's size (here as on the web page): a tiny
        // box shows no text and gets none, or it grows over its neighbours.
        .px(move || {
            if t.get().label == 0 {
                px(0.0)
            } else if depth() == 0 {
                gx(10.0, 1.0)
            } else {
                gx(7.0, 1.0)
            }
        })
        .py(move || {
            if t.get().label == 0 {
                px(0.0)
            } else if depth() == 0 {
                gy(8.0, 0.0)
            } else {
                gy(5.0, 0.0)
            }
        })
        .rounded(move || {
            // `.tile.tiny, .kid.tiny` show no text and have a 3 px corner
            px(if t.get().label == 0 {
                3.0
            } else if depth() == 0 {
                8.0
            } else {
                5.0
            })
        })
        .bg(move || {
            let p = ctx.pal();
            let own = hue(&p);
            let pct = if depth() == 0 {
                p.tile_mix
            } else {
                p.tile_mix + 14
            };
            rgb(super::theme::mix(own, p.panel, pct))
        })
        .inline_style(move || hatch(t.get().marked, ctx.pal().marked))
        .style_with(move |s| {
            let p = ctx.pal();
            let own = hue(&p);
            let shadows = if t.get().marked && !is_selected() {
                Vec::new()
            } else if !is_selected() && hovered(ctx, &t.get().row_key) {
                // `.tile:hover, .tile.hov`
                vec![ring(rgb(p.accent), 2.0)]
            } else if is_selected() {
                // `inset 0 0 0 3px text, inset 0 0 0 5px panel`
                vec![ring(rgb(p.text), 3.0), ring(rgb(p.panel), 5.0)]
            } else if depth() == 0 {
                vec![ring(tint(own, 51), 1.0)]
            } else {
                vec![ring(tint(own, 71), 1.0)]
            };
            s.shadow(shadows)
        })
        .on_mouse_enter(move |_: &MouseEvent| ctx.hover.set(Some(t.get_untracked().row_key)))
        .on_mouse_leave(move |_: &MouseEvent| ctx.hover.set(None))
        .focusable(false)
        .on_press(move || {
            let tile = t.get_untracked();
            activate(ctx, tile.row_key, tile.row_id, tile.is_dir);
        })
        .child(
            txt(
                ctx,
                move || {
                    if t.get().label >= 1 {
                        t.get().name.clone()
                    } else {
                        String::new()
                    }
                },
                13.0,
                |p| p.text,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .truncate(),
        )
        .child(
            text(move || {
                let t = t.get();
                if t.label >= 2 {
                    human(t.disk)
                } else {
                    String::new()
                }
            })
            .text_size(font(12.0))
            .text_color(ctx.a(|p| p.text, 166)),
        )
        // the old page's tooltip: the name, the size and where it is, once the
        // pointer has rested on the box
        .child(
            overlay()
                .hint(std::time::Duration::from_millis(450))
                .pointer_events(PointerEvents::None)
                .child(
                    view()
                        .px(gx(10.0, 1.0))
                        .py(gy(6.0, 0.0))
                        .rounded(px(8.0))
                        .bg(ctx.c(|p| p.raise))
                        .border_1()
                        .border_color(ctx.c(|p| p.line))
                        .child(
                            txt(ctx, move || t.get().name.clone(), 13.0, |p| p.text)
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(txt(ctx, move || human(t.get().disk), 12.0, |p| p.muted))
                        .child(txt(ctx, move || t.get().key.clone(), 11.5, |p| p.faint)),
                ),
        )
}

fn legend_item(ctx: Ctx, color: fn(&Palette) -> u32, label: &'static str) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            view()
                .w(px(9.0))
                .h(px(9.0))
                .rounded(px(3.0))
                .bg(ctx.c(color)),
        )
        .child(txt(ctx, move || label.to_owned(), 12.5, |p| p.muted))
}

fn stat(ctx: Ctx, label: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .items_baseline()
        .gap(px(5.0))
        .child(display(txt(ctx, value, 22.0, |p| p.text)).font_weight(FontWeight::SEMIBOLD))
        .child(txt(ctx, move || label.to_owned(), 13.5, |p| p.muted))
}

fn rows_sum(ctx: Ctx, f: fn(&RowView) -> u64) -> u64 {
    ctx.rows.with(|rows| rows.iter().map(f).sum())
}

const COLUMNS: [(&str, SortKey, &str); 4] = [
    ("Size", SortKey::Size, "size"),
    ("On disk", SortKey::Disk, "disk"),
    ("Frees", SortKey::Frees, "frees"),
    ("Modified", SortKey::Modified, "modified"),
];

fn head_cell(
    ctx: Ctx,
    label: &'static str,
    by: SortKey,
    key: &'static str,
    window: f32,
    cells: f32,
) -> View {
    // A pressable view is a control in a terminal, which adds a cell on each
    // side: shrink it by the two so the column lines up with the rows'.
    let width = if is_terminal() {
        gx(window, cells - 2.0)
    } else {
        gx(window, cells)
    };
    let sorted = move || read(ctx.snap, false, |s| s.explorer.sort == key);
    // One text, as the rows' cells are: a row of two texts is wider in a terminal.
    view()
        .w(width)
        .items_end()
        .focusable(false)
        .on_press(move || {
            // Only descending is wanted: the session turns a second click on the
            // same column around, so the same column is not asked for again.
            ctx.menu_focus.set(false);
            if !sorted() {
                send(Command::SetSort { by });
            }
        })
        .child(
            txt(
                ctx,
                move || {
                    if sorted() {
                        format!("{label} ↓")
                    } else {
                        label.to_owned()
                    }
                },
                12.5,
                |p| p.muted,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || {
                if sorted() {
                    ctx.c(|p| p.text)()
                } else {
                    ctx.c(|p| p.muted)()
                }
            }),
        )
}

fn table_head(ctx: Ctx) -> View {
    let widths = [(92.0, 11.0), (92.0, 11.0), (92.0, 11.0), (108.0, 13.0)];
    let mut row = view()
        .flex_row()
        .items_center()
        .h(gy(34.0, 1.0))
        .pl(gx(8.0, 0.0))
        // the rows below have a scrollbar of one cell in a terminal; the header does not
        .pr(gx(14.0, 2.0))
        .bg(move || {
            let p = ctx.pal();
            rgb(super::theme::mix(p.raise, p.panel, 55))
        })
        .child(
            view()
                .w(gx(34.0, 4.0))
                .items_center()
                .justify_center()
                .child(when(
                    move || read(ctx.snap, false, |s| s.explorer.can_go_up),
                    move || {
                        view()
                            .focusable(false)
                            .on_press(|| send(Command::Up))
                            .child(icon(ctx, Icon::Up, 16.0, |p| p.accent))
                    },
                )),
        )
        .child(
            view().flex_1().child(
                txt(ctx, || "Name".to_owned(), 12.5, |p| p.muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .focusable(false)
                    .on_press(move || {
                        if read(ctx.snap, "", |s| s.explorer.sort) != "name" {
                            send(Command::SetSort { by: SortKey::Name });
                        }
                    }),
            ),
        );
    // the terminal draws a share bar after the name (the old app's column)
    row = row.child(view().w(gx(0.0, 9.0)));
    for ((label, by, key), width) in COLUMNS.into_iter().zip(widths) {
        row = row.child(head_cell(ctx, label, by, key, width.0, width.1));
    }
    row.child(view().w(gx(40.0, 5.0)))
}

fn table_row(ctx: Ctx, at: Position) -> View {
    // A computed row: equal rows stop here, so a scan that changes one
    // folder redraws one row.
    // The position is read here, where it is used: a cell is reused for other
    // rows (a sort moves them), and a copy would stay the first row's.
    let row = computed(move || ctx.rows.with(|rows| rows.get(at.index()).cloned()));
    let get = move |f: fn(&RowView) -> String| row.with(|r| r.as_ref().map_or_else(String::new, f));
    let selected = move || {
        ctx.sel.with(|s| {
            row.with(|r| {
                r.as_ref()
                    .is_some_and(|r| s.as_deref() == Some(r.key.as_str()))
            })
        })
    };
    let hue = move |p: &Palette| row.with(|r| r.as_ref().map_or(p.caution, |r| p.safety(r.safety)));
    let share = move || {
        row.with(|r| {
            r.as_ref().map_or(0.0, |r| {
                let max = ctx.rows.with(|rows| rows.first().map_or(0, |f| f.disk));
                fraction(r.disk, max)
            })
        })
    };
    let num = move |f: fn(&RowView) -> String, width: Points, strong: bool| {
        view().w(width).items_end().child(
            txt(
                ctx,
                move || get(f),
                13.5,
                if strong { |p| p.text } else { |p| p.muted },
            )
            .font_weight(if strong {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            }),
        )
    };
    view()
        .flex_row()
        .items_center()
        .min_h(gy(42.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 1.0))
        .border_t(px(1.0))
        .border_t_color(ctx.c(|p| p.line_soft))
        .bg(move || {
            if selected() {
                ctx.a(|p| p.accent, ctx.pal().accent_soft_alpha)()
            } else if row.with(|r| r.as_ref().is_some_and(|r| hovered(ctx, &r.key))) {
                ctx.c(|p| p.hover)()
            } else {
                tint(0, 0)
            }
        })
        .on_mouse_enter(move |_: &MouseEvent| {
            ctx.hover
                .set(row.with(|r| r.as_ref().map(|r| r.key.clone())))
        })
        .on_mouse_leave(move |_: &MouseEvent| ctx.hover.set(None))
        .focusable(false)
        .on_press(move || {
            let Some(r) = row.get_untracked() else { return };
            select_row(ctx, r.key, r.id);
        })
        .child({
            // The checkbox: marks the row (the session decides whether it may be
            // marked: a protected row cannot, one inside a marked folder goes with it).
            let state = move || row.with(|r| r.as_ref().map(|r| (r.mark, r.safety == "guard")));
            let can = move || state().is_some_and(|(m, guard)| !guard && m != MarkView::Covered);
            view()
                .w(gx(34.0, 4.0))
                .items_center()
                .justify_center()
                .focusable(false)
                .on_press(move || {
                    if let Some(r) = row.get_untracked() {
                        point_at(ctx, &r.key);
                    }
                    if let Some(r) = row.get_untracked().filter(|_| can()) {
                        send(Command::ToggleMark {
                            page: "explorer".into(),
                            id: r.id,
                        });
                    }
                })
                .child(if is_terminal() {
                    view().child(
                        text(move || match state() {
                            Some((MarkView::Marked, _)) => "[x]",
                            Some((MarkView::Covered, _)) => "[-]",
                            Some((_, true)) => "   ",
                            _ => "[ ]",
                        })
                        .text_color(move || {
                            if matches!(state(), Some((MarkView::Marked, _))) {
                                ctx.c(|p| p.marked)()
                            } else {
                                ctx.c(|p| p.muted)()
                            }
                        }),
                    )
                } else {
                    view()
                        .w(px(18.0))
                        .h(px(18.0))
                        .items_center()
                        .justify_center()
                        .rounded(px(6.0))
                        .border(px(1.5))
                        .border_color(move || {
                            if matches!(state(), Some((MarkView::Marked, _))) {
                                ctx.c(|p| p.marked)()
                            } else {
                                ctx.c(|p| p.faint)()
                            }
                        })
                        .bg(move || {
                            if matches!(state(), Some((MarkView::Marked, _))) {
                                ctx.c(|p| p.marked)()
                            } else {
                                tint(0, 0)
                            }
                        })
                        .style_when(move || !can(), |s| s.opacity(0.3))
                        .child(
                            text(move || {
                                if matches!(state(), Some((MarkView::Marked, _))) {
                                    "✓"
                                } else {
                                    ""
                                }
                            })
                            .text_size(px(11.0))
                            .text_color(rgb(0xffffff)),
                        )
                })
        })
        .child(
            view()
                .flex_1()
                // shrinkable: a long name is cut with an ellipsis, not pushed over the numbers
                .min_w(px(0.0))
                .overflow_hidden()
                .gap(px(4.0))
                .pr(gx(18.0, 1.0))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .min_w(px(0.0))
                        .child(
                            view()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded(px(4.0))
                                .bg(move || rgb(hue(&ctx.pal()))),
                        )
                        .child(
                            // The name is its own target: it opens a folder, the rest
                            // of the row only selects (`.name .go` on the web page).
                            view()
                                // as wide as the name, and no wider: only the name opens
                                .flex_shrink(1.0)
                                .min_w(px(0.0))
                                .flex_row()
                                .items_center()
                                .focusable(false)
                                .on_press(move || {
                                    let Some(r) = row.get_untracked() else { return };
                                    point_at(ctx, &r.key);
                                    ctx.sel.set(Some(r.key.clone()));
                                    if r.is_dir {
                                        send(Command::OpenFolder { id: r.id });
                                    } else {
                                        send(Command::Inspect { id: Some(r.id) });
                                    }
                                })
                                .child(view().mr(gx(6.0, 1.0)).child(when(
                                    move || row.with(|r| r.as_ref().is_some_and(|r| r.is_dir)),
                                    move || icon(ctx, Icon::Folder, 16.0, |p| p.muted),
                                )))
                                .child(when(
                                    move || row.with(|r| r.as_ref().is_some_and(|r| !r.is_dir)),
                                    move || {
                                        view().mr(gx(6.0, 1.0)).child(icon(
                                            ctx,
                                            Icon::File,
                                            16.0,
                                            |p| p.faint,
                                        ))
                                    },
                                ))
                                .child(
                                    txt(
                                        ctx,
                                        move || {
                                            let dir =
                                                row.with(|r| r.as_ref().is_some_and(|r| r.is_dir));
                                            format!(
                                                "{}{}",
                                                get(|r| r.name.clone()),
                                                if dir { "  ›" } else { "" }
                                            )
                                        },
                                        13.5,
                                        |p| p.text,
                                    )
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                                ),
                        ),
                )
                .child(
                    view()
                        .h(px(3.0))
                        .rounded(px(3.0))
                        .bg(ctx.c(|p| p.line_soft))
                        .overflow_hidden()
                        .when(is_terminal(), |v| v.hidden())
                        .child(
                            view()
                                .h_full()
                                .w(move || relative(share()))
                                .rounded(px(3.0))
                                .bg(move || rgb(hue(&ctx.pal()))),
                        ),
                ),
        )
        .child(view().w(gx(0.0, 9.0)).child(when(is_terminal, move || {
            // a folder being counted shows its spinner in its size cell; the rest a bar
            txt(
                ctx,
                move || {
                    row.with(|r| {
                        r.as_ref().map_or_else(String::new, |r| {
                            if r.queued || r.scanning.is_some() {
                                String::new()
                            } else {
                                super::progress::bar_text(share() as f64, 8)
                            }
                        })
                    })
                },
                13.5,
                |p| p.accent,
            )
            .text_color(move || rgb(hue(&ctx.pal())))
        })))
        .child(num(|r| human(r.size), gx(92.0, 11.0), false))
        .child(
            view().w(gx(92.0, 11.0)).items_end().child(
                txt(
                    ctx,
                    move || {
                        row.with(|r| {
                            r.as_ref().map_or_else(String::new, |r| {
                                if r.queued {
                                    "queued".to_owned()
                                } else if let Some(files) = r.scanning {
                                    // counting now: a spinner and the files so far
                                    format!("{} {files}", super::progress::frame(ctx.clock.get()))
                                } else {
                                    human(r.disk)
                                }
                            })
                        })
                    },
                    13.5,
                    |p| p.text,
                )
                .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(num(
            |r| {
                if r.safety == "guard" {
                    "0 B".to_owned()
                } else {
                    maybe(r.frees)
                }
            },
            gx(92.0, 11.0),
            false,
        ))
        .child(num(|r| crate::fmt::date(r.mtime), gx(108.0, 13.0), false))
        .child(
            // `i`: shows or hides the details of this row
            view()
                .w(gx(40.0, 5.0))
                .items_center()
                .justify_center()
                // a click must not leave the terminal's focus highlight on it
                .focusable(false)
                .focusable(false)
                .on_press(move || {
                    let Some(r) = row.get_untracked() else { return };
                    let shown = ctx.details.get_untracked()
                        && ctx.sel.with(|s| s.as_deref() == Some(r.key.as_str()));
                    if shown {
                        ctx.details.set(false);
                    } else {
                        select_row(ctx, r.key, r.id);
                        ctx.details.set(true);
                    }
                })
                .child(if is_terminal() {
                    view().child(txt(ctx, || "[i]".to_owned(), 13.5, |p| p.muted).text_color(
                        move || {
                            let on = ctx.details.get()
                                && row.with(|r| {
                                    r.as_ref().is_some_and(|r| {
                                        ctx.sel.with(|s| s.as_deref() == Some(r.key.as_str()))
                                    })
                                });
                            let p = ctx.pal();
                            rgb(if on { p.accent } else { p.muted })
                        },
                    ))
                } else {
                    icon(ctx, Icon::Info, 18.0, move |p| {
                        let on = ctx.details.get()
                            && row.with(|r| {
                                r.as_ref().is_some_and(|r| {
                                    ctx.sel.with(|s| s.as_deref() == Some(r.key.as_str()))
                                })
                            });
                        if on { p.accent } else { p.muted }
                    })
                }),
        )
}

/// The filter text box: the session filters, this only says what was typed.
pub fn filter_box(ctx: Ctx) -> View {
    view()
        .w(gx(200.0, 20.0))
        .h(gy(30.0, 1.0))
        .px(gx(10.0, 1.0))
        .justify_center()
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .bg(ctx.c(|p| p.panel))
        .child(
            nsh_base::input()
                .value(ctx.filter)
                .element_ref(&ctx.filter_box)
                .placeholder("Filter")
                .text_color(ctx.c(|p| p.text))
                .on_focus(move || ctx.filter_editing.set(true))
                .on_blur(move || ctx.filter_editing.set(false))
                // Enter accepts the filter and gives the keys back to the list
                .on_submit(move |_: &str| ctx.filter_box.blur())
                .on_change(move |text: &str| {
                    ctx.filter.set(text.to_owned());
                    send(Command::SetFilter {
                        text: text.to_owned(),
                    })
                }),
        )
}

/// `.top`: the way up, the path, the scan's progress and the tools.
fn top_bar(ctx: Ctx) -> View {
    let graph = ctx.graph;
    view()
        .flex_row()
        .items_center()
        .gap(gx(12.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(btn(ctx, "↑ Up", false, || send(Command::Up)))
        .child(
            view().flex_1().child(
                txt(
                    ctx,
                    move || read(ctx.snap, String::new(), |s| s.explorer.path.clone()),
                    17.0,
                    |p| p.text,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
            ),
        )
        .child(when(
            move || read(ctx.snap, false, |s| s.explorer.scanning),
            move || {
                super::progress::working(
                    ctx,
                    move || format!("scanning… {} files", read(ctx.snap, 0, |s| s.status.files)),
                    || None,
                )
            },
        ))
        .child(when(
            move || read(ctx.snap, false, |s| s.explorer.back.is_some()),
            move || {
                btn_dyn(
                    ctx,
                    move || {
                        let words = read(ctx.snap, "", |s| s.explorer.back.unwrap_or_default());
                        format!(
                            "← Back to {}",
                            super::keys::page_named(words).map_or("", |p| p.1)
                        )
                    },
                    move || {
                        let back = read(ctx.snap, "", |s| s.explorer.back.unwrap_or_default());
                        if let Some((page, _)) = super::keys::page_named(back) {
                            send(Command::Show { page });
                        }
                    },
                )
            },
        ))
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: false })
        }))
        .child(btn(ctx, "Rescan all", false, || {
            send(Command::Rescan { all: true })
        }))
        .child(btn(ctx, "Find duplicates", false, || {
            send(Command::FindDuplicates)
        }))
        .child(filter_box(ctx))
        .child(seg(
            ctx,
            false,
            &["Treemap", "Bars", "Off"],
            move |i| graph.get() == i,
            move |i| graph.set(i),
        ))
}

/// The map's boxes, or the bars, or nothing.
pub fn graph_view(ctx: Ctx, list_bars: Option<fn(Ctx) -> View>) -> View {
    let graph = ctx.graph;
    let map = move || {
        view()
            .h(move || px(ctx.map_h.get()))
            .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
            .bg(ctx.c(|p| p.panel))
            .border_1()
            .border_color(ctx.c(|p| p.line_soft))
            .overflow_hidden()
            .on_layout(move |frame: &Bounds<Points>| {
                let size = (frame.size.width.0, frame.size.height.0);
                if ctx.map_size.get_untracked() != size {
                    ctx.map_size.set(size);
                    relayout(ctx, None);
                }
            })
            .child(each(
                ctx.tiles,
                |t: &Tile| t.key.clone(),
                move |t, _| tile_view(ctx, t),
            ))
    };

    // The bars have the map's height and show the rows that fit, as the map
    // does: more of them would push everything below off the screen.
    let bar_rows = move || {
        let row = if is_terminal() { CELL_H } else { 20.0 };
        ((ctx.map_h.get() - 2.0 * row) / row).max(1.0) as usize
    };
    let bars = move || {
        view()
            .h(move || px(ctx.map_h.get()))
            .overflow_hidden()
            .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
            .bg(ctx.c(|p| p.panel))
            .border_1()
            .border_color(ctx.c(|p| p.line_soft))
            .gap(px(6.0))
            .p(px(10.0))
            .child(each(
                move || {
                    let fit = bar_rows();
                    ctx.rows
                        .with(|r| r.iter().take(fit).cloned().collect::<Vec<_>>())
                },
                |r: &RowView| r.key.clone(),
                move |r, _| {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .child(view().w(gx(160.0, 20.0)).child(
                            txt(ctx, move || r.get().name.clone(), 12.5, |p| p.text).truncate(),
                        ))
                        .child(
                            view().flex_1().child(
                                view()
                                    .h(px(10.0))
                                    .rounded(px(5.0))
                                    .bg(ctx.c(|p| p.line_soft))
                                    .child(
                                        view()
                                            .h_full()
                                            .rounded(px(5.0))
                                            .w(move || {
                                                relative(fraction(
                                                    r.get().disk,
                                                    ctx.rows
                                                        .with(|v| v.first().map_or(0, |f| f.disk)),
                                                ))
                                            })
                                            .bg(move || rgb(ctx.pal().safety(r.get().safety))),
                                    ),
                            ),
                        )
                        .child(txt(ctx, move || human(r.get().disk), 12.5, |p| p.muted))
                },
            ))
    };

    view()
        .child(when(move || graph.get() == 0, map))
        .child(when(
            move || graph.get() == 1,
            move || match list_bars {
                Some(f) => f(ctx),
                None => bars(),
            },
        ))
}

pub fn explorer(ctx: Ctx) -> View {
    let stats = view()
        .flex_row()
        .items_baseline()
        .gap(gx(28.0, 3.0))
        .pt(px(2.0))
        .pb(gy(12.0, 0.0))
        .child(stat(ctx, "items", move || {
            read(ctx.snap, 0, |s| s.explorer.total_rows).to_string()
        }))
        .child(stat(ctx, "of files", move || {
            human(rows_sum(ctx, |r| r.size))
        }))
        .child(stat(ctx, "on disk", move || {
            human(rows_sum(ctx, |r| r.disk))
        }))
        .child(stat(ctx, "would be freed", move || {
            human(rows_sum(ctx, |r| r.frees.unwrap_or(0)))
        }));
    let legend = view()
        .flex_row()
        .gap(gx(16.0, 2.0))
        .pt(gy(10.0, 0.0))
        .pb(gy(14.0, 0.0))
        .child(legend_item(ctx, |p| p.safe, "Safe to remove"))
        .child(legend_item(ctx, |p| p.caution, "Needs your call"))
        .child(legend_item(ctx, |p| p.guard, "Protected"));
    let table = view()
        .flex_1()
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(table_head(ctx))
        .child(
            list(
                move || ctx.rows.with(Vec::len),
                move |at| table_row(ctx, at),
            )
            // identities: a sort moves a row's cell instead of rewriting it
            .keys(move || {
                ctx.rows
                    .with(|r| r.iter().map(|r| r.key.clone()).collect::<Vec<_>>())
            })
            .element_ref(&ctx.list)
            .on_scroll(super::ui::list_scrolled(ctx))
            .estimated_item_size(gy(42.0, 1.0))
            .flex_1(),
        );
    view()
        .flex_1()
        .bg(ctx.c(|p| p.bg))
        .child(top_bar(ctx))
        .child(
            view()
                .flex_1()
                .px(gx(20.0, 2.0))
                .pb(gy(14.0, 1.0))
                .child(warnings(ctx, || 0))
                .child(stats)
                .child(graph_view(ctx, None))
                .child(legend)
                .child(table),
        )
}

/// A box as a block of text: its outline, its name and its size, padded to
/// exactly its cells. nsh's terminal layout does not paint an absolute box to
/// the size it was given, but it always sizes text by its content.
pub fn box_text(t: &Tile) -> String {
    use unicode_width::UnicodeWidthStr;
    let cols = (t.rect.w / CELL_W).round().max(0.0) as usize;
    let rows = (t.rect.h / CELL_H).round().max(0.0) as usize;
    if cols == 0 || rows == 0 {
        return String::new();
    }
    let fit = |s: &str, width: usize| -> String {
        let mut out = String::new();
        let mut used = 0;
        for c in s.chars() {
            let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            if used + w + 1 > width && UnicodeWidthStr::width(s) > width {
                out.push('…');
                used += 1;
                break;
            }
            out.push(c);
            used += w;
        }
        format!("{out}{}", " ".repeat(width.saturating_sub(used)))
    };
    let inner = cols.saturating_sub(2);
    let mut lines = Vec::with_capacity(rows);
    for row in 0..rows {
        let line = if cols < 3 || rows < 2 {
            " ".repeat(cols)
        } else if row == 0 {
            format!("┌{}┐", "─".repeat(inner))
        } else if row == rows - 1 {
            format!("└{}┘", "─".repeat(inner))
        } else {
            let content = match (row, t.label) {
                (1, 1..) => fit(&t.name, inner),
                (2, 2..) => fit(&human(t.disk), inner),
                _ => " ".repeat(inner),
            };
            format!("│{content}│")
        };
        lines.push(line);
    }
    lines.join("\n")
}

/// The terminal's box: one block of text at the box's corner.
fn terminal_tile(ctx: Ctx, t: ReadSignal<Tile>) -> View {
    let hue = move |p: &Palette| p.safety(t.get().safety);
    let is_selected = move || {
        ctx.sel
            .with(|s| s.as_deref() == Some(t.get().row_key.as_str()))
    };
    view()
        .absolute()
        .left(move || px(t.get().rect.x))
        .top(move || px(t.get().rect.y))
        .bg(move || tint(hue(&ctx.pal()), if t.get().depth == 0 { 50 } else { 90 }))
        .on_mouse_enter(move |_: &MouseEvent| ctx.hover.set(Some(t.get_untracked().row_key)))
        .on_mouse_leave(move |_: &MouseEvent| ctx.hover.set(None))
        .focusable(false)
        .on_press(move || {
            let tile = t.get_untracked();
            activate(ctx, tile.row_key, tile.row_id, tile.is_dir);
        })
        .child(text(move || box_text(&t.get())).text_color(move || {
            if is_selected() {
                rgb(ctx.pal().text)
            } else if hovered(ctx, &t.get().row_key) {
                rgb(ctx.pal().accent)
            } else {
                rgb(hue(&ctx.pal()))
            }
        }))
}

fn tile_view(ctx: Ctx, t: ReadSignal<Tile>) -> View {
    if is_terminal() {
        terminal_tile(ctx, t)
    } else {
        window_tile(ctx, t)
    }
}

/// The row to put the cursor on for a reveal another page asked for: its
/// index, the first time the row is listed.
fn reveal_at<'a>(
    keys: impl Iterator<Item = &'a String>,
    (key, seq): (&str, u64),
    done: u64,
) -> Option<usize> {
    let mut keys = keys;
    (seq != done).then(|| keys.position(|k| k == key)).flatten()
}

/// Selects the line another page asked for and scrolls it into view, once.
/// `keys` are the shown lines' keys, `go` moves the cursor to one.
pub fn reveal(
    ctx: Ctx,
    focus: (&str, u64),
    done: &mut u64,
    keys: fn(Ctx) -> Vec<String>,
    go: fn(Ctx, usize),
) {
    if reveal_at(keys(ctx).iter(), focus, *done).is_none() {
        return;
    }
    *done = focus.1;
    let key = focus.0.to_owned();
    ctx.menu_focus.set(false);
    // the list was only just mounted: a scroll asked now would be ignored
    set_timeout(Duration::from_millis(60), move || {
        if let Some(at) = keys(ctx).iter().position(|k| *k == key) {
            go(ctx, at);
        }
    });
}

#[cfg(test)]
mod hatch_tests {
    use super::*;

    #[test]
    fn a_reveal_is_applied_once_and_only_when_the_row_is_there() {
        let keys = ["a", "b", "c"].map(String::from);
        let find = |key: &str, seq, done| reveal_at(keys.iter(), (key, seq), done);
        assert_eq!(find("c", 1, 0), Some(2));
        assert_eq!(find("c", 1, 1), None, "already applied");
        assert_eq!(find("c", 2, 1), Some(2), "asked again");
        assert_eq!(find("z", 3, 1), None, "not listed yet: try again later");
    }

    #[test]
    fn a_marked_box_gets_stripes_and_an_unmarked_one_none() {
        let none = nsh_core::element::Style::default();
        assert_eq!(hatch(false, 0xff7b7b), none);
        // the CSS must parse: an invalid value would leave the style empty
        assert_ne!(hatch(true, 0xff7b7b), none);
    }
}
