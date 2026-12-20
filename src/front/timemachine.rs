//! The Time Machine page, from `gui-web/src/TimeMachine.svelte`: the headline,
//! free space, a band that marks every snapshot, and one line per snapshot with
//! its estimated figure and a Measure button. What may be marked or deleted is
//! the session's; the page sends `ToggleMark`, `MarkSnapshots` and `Measure`.

use nsh_core::prelude::*;

use super::list::{Check, checkbox};
use super::session::send;
use super::ui::*;
use crate::bridge::{Command, SnapRowView, TimeMachineView};

fn with_tm<T>(ctx: Ctx, default: T, f: impl Fn(&TimeMachineView) -> T) -> T {
    ctx.snap
        .with(|s| s.as_ref().and_then(|s| s.time_machine.as_ref()).map(&f))
        .unwrap_or(default)
}

/// The lines in the order drawn: the markable times first, the system's after.
fn ordered(v: &TimeMachineView) -> Vec<&SnapRowView> {
    let (times, system): (Vec<_>, Vec<_>) = v.rows.iter().partition(|r| r.markable);
    times.into_iter().chain(system).collect()
}

fn row_at(ctx: Ctx, at: usize) -> Option<SnapRowView> {
    with_tm(ctx, None, |v| ordered(v).get(at).map(|r| (*r).clone()))
}

/// The band is the keyboard's first stop (it marks every snapshot), pinned above the list.
pub fn offset(ctx: Ctx) -> usize {
    usize::from(with_tm(ctx, false, |v| v.count > 0))
}

/// How many lines the list holds.
fn rows_len(ctx: Ctx) -> usize {
    with_tm(ctx, 0, |v| v.rows.len())
}

/// How many stops the keyboard moves through: the band, then the lines.
pub fn len(ctx: Ctx) -> usize {
    rows_len(ctx) + offset(ctx)
}

/// The line the keyboard is on (`None` on the band).
fn cursor_row(ctx: Ctx) -> Option<SnapRowView> {
    let at = ctx.cursor.get_untracked();
    at.checked_sub(offset(ctx)).and_then(|i| row_at(ctx, i))
}

fn id_at(ctx: Ctx, at: usize) -> Option<String> {
    row_at(ctx, at).map(|r| r.id)
}

fn toggle(id: String) {
    send(Command::ToggleMark {
        page: "time_machine".into(),
        id,
    });
}

/// `space` on the line under the cursor.
pub fn mark_cursor(ctx: Ctx) {
    if offset(ctx) == 1 && ctx.cursor.get_untracked() == 0 {
        mark_all(ctx);
    } else if let Some(r) = cursor_row(ctx)
        && r.markable
    {
        toggle(r.id);
    }
}

/// `a`: mark every snapshot, or unmark them all when all are marked.
pub fn mark_all(ctx: Ctx) {
    let all = with_tm(ctx, false, |v| v.count > 0 && v.marked >= v.count);
    send(Command::MarkSnapshots { marked: !all });
}

/// `m` the line under the cursor, `M` every one.
pub fn measure(ctx: Ctx, all: bool) {
    let id = if all {
        None
    } else {
        match cursor_row(ctx) {
            Some(r) if r.markable => Some(r.id),
            // on the band `m` measures them all
            None if offset(ctx) == 1 && ctx.cursor.get_untracked() == 0 => None,
            _ => return,
        }
    };
    send(Command::Measure { id });
}

fn top_bar(ctx: Ctx) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(gx(10.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(
            view().flex_1().child(
                txt(ctx, || "Time Machine".to_owned(), 17.0, |p| p.text)
                    .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(btn(ctx, "Measure all", false, move || measure(ctx, true)))
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: true })
        }))
}

fn stat(ctx: Ctx, label: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .items_baseline()
        .gap(px(5.0))
        .child(txt(ctx, value, 22.0, |p| p.text).font_weight(FontWeight::SEMIBOLD))
        .child(txt(ctx, move || label.to_owned(), 13.5, |p| p.muted))
}

fn pinned(ctx: Ctx) -> View {
    view()
        .child(warnings(ctx, || 0))
        .child(txt(
            ctx,
            move || with_tm(ctx, String::new(), |v| v.headline.clone()),
            15.0,
            |p| p.text,
        ))
        .child(txt(
            ctx,
            move || with_tm(ctx, String::new(), |v| v.also.clone().unwrap_or_default()),
            13.0,
            |p| p.muted,
        ))
        .child(
            view()
                .flex_row()
                .items_baseline()
                .gap(gx(28.0, 3.0))
                .pt(px(6.0))
                .pb(gy(12.0, 0.0))
                .child(stat(ctx, "free now", move || {
                    human(with_tm(ctx, 0, |v| v.free_now))
                }))
                .child(stat(ctx, "at start", move || {
                    human(with_tm(ctx, 0, |v| v.free_start))
                }))
                .child(super::progress::reading(ctx, move || {
                    with_tm(ctx, None, |v| v.work.clone())
                })),
        )
}

const WIDTHS: [(f32, f32); 2] = [(190.0, 22.0), (120.0, 14.0)];

fn head(ctx: Ctx) -> View {
    let w = |i: usize| gx(WIDTHS[i].0, WIDTHS[i].1);
    let label = move |words: &'static str| txt(ctx, move || words.to_owned(), 12.5, |p| p.muted);
    view()
        .flex_row()
        .items_center()
        .h(gy(34.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 1.0))
        .child(view().w(gx(34.0, 4.0)))
        .child(view().flex_1().child(label("Snapshot")))
        .child(view().w(w(0)).items_end().child(label("Frees (about)")))
        .child(view().w(w(1)).items_end().child(label("Kind")))
}

/// The band above the lines: one checkbox for every Time Machine snapshot.
fn band(ctx: Ctx) -> View {
    let state = move || {
        with_tm(ctx, Check::Blank, |v| {
            if v.count == 0 {
                Check::Blank
            } else if v.marked >= v.count {
                Check::On
            } else if v.marked > 0 {
                Check::Part
            } else {
                Check::Off
            }
        })
    };
    view()
        .flex_row()
        .items_center()
        .h(gy(38.0, 1.0))
        .pl(gx(8.0, 0.0))
        .bg(move || {
            if !ctx.menu_focus.get() && ctx.cursor.get() == 0 {
                ctx.c(|p| p.hover)()
            } else {
                ctx.c(|p| p.raise)()
            }
        })
        .border_t(px(1.0))
        .border_t_color(ctx.c(|p| p.line_soft))
        .child(checkbox(ctx, state, move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(0);
            mark_all(ctx)
        }))
        .child(
            txt(ctx, || "TIME MACHINE".to_owned(), 12.5, |p| p.text)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(view().pl(gx(10.0, 1.0)).child(txt(
            ctx,
            move || {
                with_tm(ctx, String::new(), |v| {
                    let many = if v.count == 1 { "" } else { "s" };
                    let marked = if v.marked > 0 {
                        format!(" · {} marked", v.marked)
                    } else {
                        String::new()
                    };
                    format!("{} snapshot{many}{marked}", v.count)
                })
            },
            12.5,
            |p| p.muted,
        )))
}

fn line(ctx: Ctx, at: Position) -> View {
    // read where used: a cell is reused for another line
    let r = computed(move || row_at(ctx, at.index()));
    let get = move |f: &dyn Fn(&SnapRowView) -> String| {
        r.with(|r| r.as_ref().map_or_else(String::new, f))
    };
    let state = move || {
        r.with(|r| match r {
            Some(r) if r.markable && r.marked => Check::On,
            Some(r) if r.markable => Check::Off,
            _ => Check::Blank,
        })
    };
    let w = |i: usize| gx(WIDTHS[i].0, WIDTHS[i].1);
    view()
        .flex_row()
        .items_center()
        .h(gy(42.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 1.0))
        .border_t(px(1.0))
        .border_t_color(ctx.c(|p| p.line_soft))
        .bg(move || {
            if !ctx.menu_focus.get() && ctx.cursor.get() == at.index() + offset(ctx) {
                ctx.c(|p| p.hover)()
            } else {
                tint(0, 0)
            }
        })
        .focusable(false)
        .on_press(move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index() + offset(ctx));
        })
        .child(checkbox(ctx, state, move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index() + offset(ctx));
            if let Some(id) = id_at(ctx, at.index()) {
                toggle(id);
            }
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(|| "●")
                        .text_size(px(9.0))
                        .text_color(ctx.c(|p| p.caution)),
                )
                .child(txt(ctx, move || get(&|r| r.when.clone()), 14.0, |p| p.text).truncate()),
        )
        .child(
            view()
                .w(w(0))
                .items_end()
                .child(when(
                    move || r.with(|r| r.as_ref().is_some_and(|r| r.state == "not_measured")),
                    move || {
                        btn(ctx, "Measure", false, move || {
                            if let Some(id) = id_at(ctx, at.index()) {
                                send(Command::Measure { id: Some(id) });
                            }
                        })
                    },
                ))
                .child(when(
                    move || r.with(|r| r.as_ref().is_some_and(|r| r.state != "not_measured")),
                    move || {
                        txt(
                            ctx,
                            move || {
                                // measuring now: a spinner before the figures so far
                                let words = get(&|r| r.text.clone());
                                if get(&|r| r.state.to_owned()) == "measuring" {
                                    format!("{} {words}", super::progress::frame(ctx.clock.get()))
                                } else {
                                    words
                                }
                            },
                            13.5,
                            |p| p.muted,
                        )
                    },
                )),
        )
        .child(view().w(w(1)).items_end().child(txt(
            ctx,
            move || get(&|r| r.kind.to_owned()),
            13.5,
            |p| p.muted,
        )))
}

pub fn page(ctx: Ctx) -> View {
    let table = view()
        .flex_1()
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(head(ctx))
        .child(when(
            move || with_tm(ctx, false, |v| v.count > 0),
            move || band(ctx),
        ))
        .child(
            list(move || rows_len(ctx), move |at| line(ctx, at))
                .keys(move || {
                    read(ctx.snap, Vec::new(), |s| {
                        s.time_machine.as_ref().map_or_else(Vec::new, |v| {
                            ordered(v).iter().map(|r| r.id.clone()).collect()
                        })
                    })
                })
                .element_ref(&ctx.list)
                .on_scroll(super::ui::list_scrolled(ctx))
                .estimated_item_size(gy(42.0, 1.0))
                .flex_1(),
        )
        .child(when(
            move || with_tm(ctx, false, |v| v.empty.is_some()),
            move || {
                view().p(gx(24.0, 2.0)).child(txt(
                    ctx,
                    move || with_tm(ctx, String::new(), |v| v.empty.clone().unwrap_or_default()),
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
                .child(pinned(ctx))
                .child(table),
        )
}
