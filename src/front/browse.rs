//! The Docker file browser, from `gui-web/src/Browse.svelte`: the files of an
//! image or volume, read-only. It marks and deletes nothing, so the page only
//! navigates (`BrowseTo`, `BrowseBack`), sorts and filters.

use nsh_core::prelude::*;

use super::icons::{Icon, icon};
use super::session::send;
use super::ui::*;
use crate::bridge::{BrowseView, Command, EntryView, SortKey};

fn with_b<T>(ctx: Ctx, default: T, f: impl Fn(&BrowseView) -> T) -> T {
    ctx.snap
        .with(|s| s.as_ref().and_then(|s| s.browse.as_ref()).map(&f))
        .unwrap_or(default)
}

/// How many lines the keyboard moves through.
pub fn len(ctx: Ctx) -> usize {
    with_b(ctx, 0, |b| b.entries.len())
}

fn entry_at(ctx: Ctx, at: usize) -> Option<EntryView> {
    with_b(ctx, None, |b| b.entries.get(at).cloned())
}

/// The folder above this one, if there is one.
fn parent(ctx: Ctx) -> Option<String> {
    with_b(ctx, None, |b| {
        b.crumbs
            .len()
            .checked_sub(2)
            .and_then(|i| b.crumbs.get(i))
            .map(|c| c.id.clone())
    })
}

/// Leaves the browser for the Docker page.
pub fn leave() {
    send(Command::BrowseBack);
}

/// `h` / Backspace: up a folder; from the top, out of the browser.
pub fn up(ctx: Ctx) {
    match parent(ctx) {
        Some(id) => send(Command::BrowseTo { id }),
        None => leave(),
    }
}

/// `l` / Enter: into the folder under the cursor.
pub fn enter_cursor(ctx: Ctx) {
    if let Some(e) = entry_at(ctx, ctx.cursor.get_untracked())
        && e.is_dir
    {
        send(Command::BrowseTo { id: e.id });
    }
}

pub fn go_to(ctx: Ctx, to: usize) {
    let n = len(ctx);
    if n == 0 {
        return;
    }
    let to = to.min(n - 1);
    ctx.cursor.set(to);
    ctx.sel.set(entry_at(ctx, to).map(|e| e.id));
    ctx.list
        .scroll_to_index(to as u32, percentage(0.5), px(0.0), false);
}

fn select(ctx: Ctx, at: usize) {
    ctx.menu_focus.set(false);
    ctx.cursor.set(at);
    ctx.sel.set(entry_at(ctx, at).map(|e| e.id));
}

fn top_bar(ctx: Ctx) -> View {
    let graph = ctx.graph;
    view()
        .flex_row()
        .items_center()
        .gap(gx(10.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(btn(ctx, "\u{2190} Back to Docker", true, leave))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(when(
                    move || parent(ctx).is_some(),
                    move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .focusable(false)
                            .on_press(move || up(ctx))
                            .child(icon(ctx, Icon::Up, 14.0, |p| p.muted))
                            .child(txt(ctx, || "Up".to_owned(), 13.5, |p| p.muted))
                    },
                ))
                .child(
                    txt(
                        ctx,
                        move || {
                            with_b(ctx, String::new(), |b| {
                                let path: Vec<&str> =
                                    b.crumbs.iter().map(|c| c.name.as_str()).collect();
                                format!("Docker \u{203a} {}", path.join(" \u{203a} "))
                            })
                        },
                        14.0,
                        |p| p.text,
                    )
                    .truncate(),
                ),
        )
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: false })
        }))
        .child(super::explorer::filter_box(ctx))
        .child(seg(
            ctx,
            false,
            &["Treemap", "Bars", "Off"],
            move |i| graph.get() == i,
            move |i| graph.set(i),
        ))
}

fn stat(ctx: Ctx, label: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .items_baseline()
        .gap(px(5.0))
        .child(txt(ctx, value, 22.0, |p| p.text).font_weight(FontWeight::SEMIBOLD))
        .child(txt(ctx, move || label.to_owned(), 13.5, |p| p.muted))
}

const WIDTHS: [(f32, f32); 2] = [(96.0, 11.0), (110.0, 13.0)];

fn head_width(w: (f32, f32)) -> Points {
    gx(w.0, if is_terminal() { w.1 - 2.0 } else { w.1 })
}

fn head_cell(ctx: Ctx, label: &'static str, by: SortKey, key: &'static str, w: Points) -> View {
    let sorted = move || with_b(ctx, false, |b| b.sort == key);
    view()
        .w(w)
        .items_end()
        .focusable(false)
        .on_press(move || send(Command::SetSort { by }))
        .child(
            txt(
                ctx,
                move || {
                    if sorted() {
                        format!("{label} \u{2193}")
                    } else {
                        label.to_owned()
                    }
                },
                12.5,
                |p| p.muted,
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
}

fn table_head(ctx: Ctx) -> View {
    view()
        .flex_row()
        .items_center()
        .h(gy(34.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 2.0))
        .child(
            view()
                .w(gx(34.0, 4.0))
                .items_center()
                .focusable(false)
                .on_press(move || up(ctx))
                .child(when(
                    move || parent(ctx).is_some(),
                    move || icon(ctx, Icon::Up, 14.0, |p| p.muted),
                )),
        )
        .child(
            view().flex_1().child(
                txt(ctx, || "Name".to_owned(), 12.5, |p| p.muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .focusable(false)
                    .on_press(move || send(Command::SetSort { by: SortKey::Name })),
            ),
        )
        .child(head_cell(
            ctx,
            "Size",
            SortKey::Size,
            "size",
            head_width(WIDTHS[0]),
        ))
        .child(head_cell(
            ctx,
            "Modified",
            SortKey::Modified,
            "modified",
            head_width(WIDTHS[1]),
        ))
}

fn row(ctx: Ctx, at: Position) -> View {
    let e = computed(move || entry_at(ctx, at.index()));
    let get =
        move |f: &dyn Fn(&EntryView) -> String| e.with(|e| e.as_ref().map_or_else(String::new, f));
    let is_dir = move || e.with(|e| e.as_ref().is_some_and(|e| e.is_dir));
    view()
        .flex_row()
        .items_center()
        .h(gy(38.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 1.0))
        .border_t(px(1.0))
        .border_t_color(ctx.c(|p| p.line_soft))
        .bg(move || {
            if !ctx.menu_focus.get() && ctx.cursor.get() == at.index() {
                ctx.c(|p| p.hover)()
            } else {
                tint(0, 0)
            }
        })
        .focusable(false)
        .on_press(move || select(ctx, at.index()))
        .child(view().w(gx(34.0, 4.0)))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .pr(gx(12.0, 1.0))
                .child(when(is_dir, move || {
                    icon(ctx, Icon::Folder, 14.0, |p| p.accent)
                }))
                .child(when(
                    move || !is_dir(),
                    move || icon(ctx, Icon::File, 14.0, |p| p.muted),
                ))
                .child(
                    view()
                        .flex_shrink(1.0)
                        .min_w(px(0.0))
                        .focusable(false)
                        .on_press(move || {
                            select(ctx, at.index());
                            enter_cursor(ctx);
                        })
                        .child(
                            txt(ctx, move || get(&|e| e.name.clone()), 14.0, |p| p.text).truncate(),
                        ),
                )
                .child(when(is_dir, move || {
                    icon(ctx, Icon::Open, 12.0, |p| p.muted)
                })),
        )
        .child(
            view().w(gx(WIDTHS[0].0, WIDTHS[0].1)).items_end().child(
                txt(
                    ctx,
                    move || e.with(|e| e.as_ref().map_or_else(String::new, |e| human(e.size))),
                    13.5,
                    |p| p.text,
                )
                .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(
            view()
                .w(gx(WIDTHS[1].0, WIDTHS[1].1))
                .items_end()
                .child(txt(
                    ctx,
                    move || {
                        e.with(|e| {
                            e.as_ref()
                                .map_or_else(String::new, |e| crate::fmt::date(e.mtime))
                        })
                    },
                    13.5,
                    |p| p.muted,
                )),
        )
}

pub fn page(ctx: Ctx) -> View {
    let table = view()
        .flex_1()
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(table_head(ctx))
        .child(
            list(move || len(ctx), move |at| row(ctx, at))
                .keys(move || {
                    read(ctx.snap, Vec::new(), |s| {
                        s.browse.as_ref().map_or_else(Vec::new, |b| {
                            b.entries.iter().map(|e| e.id.clone()).collect()
                        })
                    })
                })
                .element_ref(&ctx.list)
                .on_scroll(super::ui::list_scrolled(ctx))
                .estimated_item_size(gy(38.0, 1.0))
                .flex_1(),
        )
        .child(when(
            move || with_b(ctx, false, |b| b.empty.is_some() || b.more > 0),
            move || {
                view().p(gx(24.0, 2.0)).child(txt(
                    ctx,
                    move || {
                        with_b(ctx, String::new(), |b| match (&b.empty, b.more) {
                            (Some(e), _) => e.clone(),
                            (None, n) => format!("{n} more not shown. Filter to find them."),
                        })
                    },
                    13.5,
                    |p| p.muted,
                ))
            },
        ));
    view()
        .flex_1()
        .bg(ctx.c(|p| p.bg))
        .child(top_bar(ctx))
        .child(
            view()
                .flex_1()
                .px(gx(20.0, 2.0))
                .pb(gy(14.0, 1.0))
                .child(when(
                    move || with_b(ctx, false, |b| b.error.is_some()),
                    move || {
                        warn_bar(
                            ctx,
                            Box::new(move || {
                                with_b(ctx, String::new(), |b| b.error.clone().unwrap_or_default())
                            }),
                        )
                    },
                ))
                .child(
                    view()
                        .flex_row()
                        .items_baseline()
                        .gap(gx(24.0, 3.0))
                        .pb(gy(12.0, 0.0))
                        .child(stat(ctx, "items", move || {
                            with_b(ctx, 0, |b| b.items).to_string()
                        }))
                        .child(stat(
                            ctx,
                            "folders counted with everything inside",
                            move || human(with_b(ctx, 0, |b| b.total)),
                        ))
                        .child(super::progress::reading(ctx, move || {
                            with_b(ctx, false, |b| b.loading).then(|| crate::bridge::WorkView {
                                phase: "reading the folder".into(),
                                done: 0,
                                total: 0,
                            })
                        })),
                )
                .child(when(
                    move || with_b(ctx, false, |b| !b.entries.is_empty()),
                    move || super::explorer::graph_view(ctx, Some(super::list::bars)),
                ))
                .child(txt(
                    ctx,
                    || "Read-only: nothing here can be changed.".to_owned(),
                    12.5,
                    |p| p.muted,
                ))
                .child(table),
        )
}
