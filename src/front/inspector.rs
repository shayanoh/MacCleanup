//! The details pane, from the Explorer's `<aside class="inspector">`: the
//! selected row's name, path and safety, its sizes, where its space goes, and
//! the two things you can do with it. It only shows what the session said and
//! asks the session for the rest; marking a protected row is refused there.

use nsh_core::prelude::*;

use super::session::send;
use super::ui::*;
use crate::bridge::{Command, MarkView, RowView};

fn current(ctx: Ctx) -> Option<RowView> {
    let key = ctx.sel.get()?;
    ctx.rows.with(|r| r.iter().find(|r| r.key == key).cloned())
}

/// Whether there is something to show: a row is selected and the pane is on.
pub fn shown(ctx: Ctx) -> bool {
    ctx.details.get() && read(ctx.snap, false, |s| s.screen == "explorer") && current(ctx).is_some()
}

fn fact(ctx: Ctx, big: impl Fn() -> String + 'static, small: &'static str) -> View {
    view()
        .flex_1()
        .px(gx(10.0, 1.0))
        .py(gy(9.0, 0.0))
        .rounded(px(if is_terminal() { 0.0 } else { 10.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .child(txt(ctx, big, 16.0, |p| p.text).font_weight(FontWeight::SEMIBOLD))
        .child(txt(ctx, move || small.to_owned(), 12.0, |p| p.muted))
}

fn figure(ctx: Ctx, name: &'static str, f: fn(&crate::bridge::ExplorerDetail) -> u64) -> View {
    view()
        .flex_row()
        .justify_between()
        .child(txt(ctx, move || name.to_owned(), 13.0, |p| p.muted))
        .child(txt(
            ctx,
            move || {
                let key = ctx.sel.get();
                read(ctx.snap, String::new(), |s| {
                    s.explorer
                        .detail
                        .as_ref()
                        .filter(|d| Some(&d.key) == key.as_ref())
                        .map_or_else(String::new, |d| human(f(d)))
                })
            },
            13.0,
            |p| p.text,
        ))
}

pub fn inspector(ctx: Ctx) -> View {
    let get = move |f: fn(&RowView) -> String| current(ctx).as_ref().map_or_else(String::new, f);
    let guard = move || current(ctx).is_some_and(|r| r.safety == "guard");
    let hue =
        move |p: &super::theme::Palette| current(ctx).map_or(p.caution, |r| p.safety(r.safety));
    view()
        .w(gx(300.0, 38.0))
        .p(gx(20.0, 2.0))
        .pt(gy(64.0, 2.0))
        .gap(gy(10.0, 0.0))
        .bg(ctx.c(|p| p.side))
        .border_l(px(1.0))
        .border_l_color(ctx.c(|p| p.line_soft))
        .child(
            txt(ctx, move || get(|r| r.name.clone()), 22.0, |p| p.text)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            txt(
                ctx,
                move || {
                    read(ctx.snap, String::new(), |s| {
                        format!("{}/{}", s.explorer.path, get(|r| r.name.clone()))
                    })
                },
                12.0,
                |p| p.faint,
            )
            .truncate(),
        )
        .child(
            txt(
                ctx,
                move || {
                    match current(ctx).map(|r| r.safety) {
                        Some("safe") => "● Safe to remove",
                        Some("guard") => "● Protected",
                        _ => "● Needs your call",
                    }
                    .to_owned()
                },
                12.0,
                |p| p.caution,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || rgb(hue(&ctx.pal()))),
        )
        .child(
            view()
                .flex_row()
                .gap(px(8.0))
                .child(fact(ctx, move || get(|r| human(r.size)), "Size"))
                .child(fact(ctx, move || get(|r| human(r.disk)), "On disk"))
                .child(fact(
                    ctx,
                    move || {
                        if guard() {
                            "0 B".to_owned()
                        } else {
                            get(|r| maybe(r.frees))
                        }
                    },
                    "Frees",
                )),
        )
        .child(when(
            move || !guard(),
            move || {
                view()
                    .gap(px(4.0))
                    .child(
                        txt(ctx, || "Space".to_owned(), 14.0, |p| p.text)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(figure(ctx, "Frees now", |d| d.frees_now))
                    .child(figure(ctx, "Held by snapshots", |d| d.snapshots))
                    .child(figure(ctx, "Shared elsewhere, stays", |d| d.shared_outside))
                    .child(figure(ctx, "Shared inside", |d| d.shared_inside))
                    .child(figure(ctx, "Saved by cloning", |d| d.saved))
            },
        ))
        .child(txt(
            ctx,
            move || {
                if current(ctx).is_some_and(|r| r.mark == MarkView::Covered) {
                    "A folder above it is marked, so it goes with that one.".to_owned()
                } else {
                    String::new()
                }
            },
            13.0,
            |p| p.muted,
        ))
        .child(when(
            move || current(ctx).is_some_and(|r| r.is_dir),
            move || {
                btn(ctx, "Open folder", false, move || {
                    if let Some(r) = current(ctx) {
                        send(Command::OpenFolder { id: r.id });
                    }
                })
            },
        ))
        .child(view().child(btn(ctx, "Mark for cleanup", true, move || {
            if let Some(r) =
                current(ctx).filter(|r| r.safety != "guard" && r.mark != MarkView::Covered)
            {
                send(Command::ToggleMark {
                    page: "explorer".into(),
                    id: r.id,
                });
            }
        })))
}
