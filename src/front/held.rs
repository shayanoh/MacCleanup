//! To Be Deleted, from `gui-web/src/Held.svelte`: what was moved out of a
//! folder and is kept until it is deleted for good. Restoring, deleting and
//! emptying all go through the session, which asks its own questions.

use nsh_core::prelude::*;

use super::session::send;
use super::ui::*;
use crate::bridge::{Command, HeldItemView};

pub fn held(ctx: Ctx) -> View {
    let count = move || read(ctx.snap, 0, |s| s.held.items.len());
    let top = view()
        .flex_row()
        .items_center()
        .gap(gx(12.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(
            view().flex_1().child(
                txt(ctx, || "To Be Deleted".to_owned(), 17.0, |p| p.text)
                    .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(
            view()
                .style_when(move || count() == 0, |s| s.opacity(0.45))
                .child(btn(ctx, "Empty “To Be Deleted”…", false, move || {
                    if count() > 0 {
                        send(Command::AskEmptyAll);
                    }
                })),
        );
    let stats = view()
        .flex_row()
        .items_baseline()
        .gap(px(5.0))
        .child(
            txt(
                ctx,
                move || read(ctx.snap, String::new(), |s| human(s.held.disk)),
                22.0,
                |p| p.text,
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(txt(
            ctx,
            || "kept until you delete it for good".to_owned(),
            13.5,
            |p| p.muted,
        ));
    let rows = list(count, move |at| {
        let item = computed(move || {
            ctx.snap.with(|s| {
                s.as_ref()
                    .and_then(|s| s.held.items.get(at.index()).cloned())
            })
        });
        let get = move |f: fn(&HeldItemView) -> String| {
            item.with(|i| i.as_ref().map_or_else(String::new, f))
        };
        let act = move |make: fn(String) -> Command| {
            move || {
                ctx.menu_focus.set(false);
                ctx.cursor.set(at.index());
                if let Some(i) = item.get_untracked() {
                    send(make(i.id));
                }
            }
        };
        view()
            .flex_row()
            .items_center()
            .gap(gx(12.0, 1.0))
            .min_h(gy(54.0, 2.0))
            .px(gx(14.0, 1.0))
            .border_t(px(1.0))
            .border_t_color(ctx.c(|p| p.line_soft))
            .bg(move || {
                if !ctx.menu_focus.get()
                    && super::keys::held_line(ctx.cursor.get(), count()) == Some(at.index())
                {
                    ctx.c(|p| p.hover)()
                } else {
                    tint(0, 0)
                }
            })
            .child(
                view()
                    .flex_1()
                    .child(
                        txt(ctx, move || get(|i| i.name.clone()), 13.5, |p| p.text)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    )
                    .child(
                        txt(
                            ctx,
                            move || {
                                get(|i| {
                                    format!(
                                        "from {}, moved {}",
                                        i.original,
                                        crate::fmt::date(i.deleted_at as i64)
                                    )
                                })
                            },
                            12.0,
                            |p| p.muted,
                        )
                        .truncate(),
                    ),
            )
            .child(txt(ctx, move || get(|i| human(i.disk)), 13.5, |p| p.muted))
            .child(btn(
                ctx,
                "Restore",
                false,
                act(|id| Command::Restore { id }),
            ))
            .child(btn(
                ctx,
                "Delete for good…",
                false,
                act(|id| Command::AskDeleteForever { id }),
            ))
    })
    .keys(move || {
        read(ctx.snap, Vec::new(), |s| {
            s.held
                .items
                .iter()
                .map(|i| i.id.clone())
                .collect::<Vec<_>>()
        })
    })
    .estimated_item_size(gy(54.0, 2.0))
    .element_ref(&ctx.list)
    .on_scroll(super::ui::list_scrolled(ctx))
    .flex_1();
    view().flex_1().bg(ctx.c(|p| p.bg)).child(top).child(
        view()
            .flex_1()
            .px(gx(20.0, 2.0))
            .gap(gy(12.0, 1.0))
            .child(stats)
            .child(
                view()
                    .flex_1()
                    .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
                    .bg(ctx.c(|p| p.panel))
                    .border_1()
                    .border_color(ctx.c(|p| p.line_soft))
                    .overflow_hidden()
                    .child(view().p(px(14.0)).child(txt(
                        ctx,
                        move || {
                            if count() == 0 {
                                "Nothing is waiting. What you move out of a folder lands here."
                                    .to_owned()
                            } else {
                                String::new()
                            }
                        },
                        13.5,
                        |p| p.muted,
                    )))
                    .child(rows),
            ),
    )
}
