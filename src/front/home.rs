//! Home, from `gui-web/src/Home.svelte` and its CSS: how the disk is used,
//! the scan, the biggest folders and the reminders.

use nsh_core::prelude::*;

use super::session::send;
use super::theme::Palette;
use super::ui::*;
use crate::bridge::{Command, HomeFolderView, HomeView};

fn home_text(ctx: Ctx, f: impl Fn(&HomeView) -> String) -> String {
    read(ctx.snap, String::new(), |s| {
        s.home.as_ref().map_or_else(String::new, &f)
    })
}

/// One slice of the disk bar: `part` of the volume wide.
fn slice(ctx: Ctx, color: fn(&Palette) -> u32, part: fn(&HomeView) -> u64) -> View {
    view()
        .h_full()
        .w(move || {
            relative(read(ctx.snap, 0.0, |s| {
                s.home.as_ref().map_or(0.0, |h| fraction(part(h), h.total))
            }))
        })
        .bg(ctx.c(color))
}

/// A color square and its words: `.keys span`.
fn key(
    ctx: Ctx,
    color: fn(&Palette) -> u32,
    words: impl Fn(&HomeView) -> String + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            view()
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(ctx.c(|p| p.line))
                .bg(ctx.c(color)),
        )
        .child(txt(ctx, move || home_text(ctx, &words), 12.5, |p| p.muted))
}

fn folder_row(ctx: Ctx, at: Position) -> View {
    let folder = computed(move || {
        ctx.snap.with(|s| {
            s.as_ref()
                .and_then(|s| s.home.as_ref()?.folders.get(at.index()).cloned())
        })
    });
    let get = move |f: fn(&HomeFolderView) -> String| {
        folder.with(|f0| f0.as_ref().map_or_else(String::new, f))
    };
    view()
        .flex_row()
        .items_center()
        .min_h(gy(40.0, 1.0))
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
        .on_press(move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index());
            let id = get(|f| f.id.clone());
            if !id.is_empty() {
                send(Command::OpenFolder { id });
            }
        })
        .child(
            view()
                .w(gx(34.0, 3.0))
                .child(text("▸").text_color(ctx.c(|p| p.muted))),
        )
        .child(
            view()
                .flex_1()
                .gap(px(4.0))
                .pr(gx(18.0, 1.0))
                .child(
                    txt(ctx, move || get(|f| f.name.clone()), 13.5, |p| p.text)
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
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
                                .rounded(px(3.0))
                                .w(move || {
                                    relative(folder.with(|f| {
                                        f.as_ref().map_or(0.0, |f| f.share.clamp(0.0, 1.0) as f32)
                                    }))
                                })
                                .bg(ctx.c(|p| p.accent)),
                        ),
                ),
        )
        .child(view().w(gx(100.0, 12.0)).items_end().child(txt(
            ctx,
            move || get(|f| human(f.size)),
            13.5,
            |p| p.muted,
        )))
        .child(
            view().w(gx(100.0, 12.0)).items_end().child(
                txt(ctx, move || get(|f| human(f.disk)), 13.5, |p| p.text)
                    .font_weight(FontWeight::SEMIBOLD),
            ),
        )
        .child(view().w(gx(24.0, 2.0)))
}

pub fn home(ctx: Ctx) -> View {
    let top = view()
        .flex_row()
        .items_center()
        .gap(gx(12.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(view().flex_1().child(
            txt(ctx, || "Home".to_owned(), 17.0, |p| p.text).font_weight(FontWeight::SEMIBOLD),
        ))
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: true })
        }));
    let free = view()
        .flex_row()
        .items_baseline()
        .gap(gx(8.0, 1.0))
        .child(
            txt(
                ctx,
                move || home_text(ctx, |h| human(h.free)),
                34.0,
                |p| p.text,
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(txt(
            ctx,
            move || {
                home_text(ctx, |h| {
                    if h.total == 0 {
                        "free".to_owned()
                    } else {
                        format!(
                            "free of {} · {} used",
                            human(h.total),
                            human(h.total.saturating_sub(h.free))
                        )
                    }
                })
            },
            13.5,
            |p| p.muted,
        ));
    let disk = view()
        .flex_row()
        .h(gy(22.0, 1.0))
        .rounded(px(if is_terminal() { 0.0 } else { 8.0 }))
        .overflow_hidden()
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .bg(ctx.c(|p| p.raise))
        .child(slice(ctx, |p| p.accent, |h| h.yours.saturating_sub(h.also)))
        .child(slice(ctx, |p| p.accent, |h| h.also))
        .child(slice(ctx, |p| p.guard, |h| h.other));
    let keys = view()
        .flex_row()
        .gap_x(gx(20.0, 2.0))
        .child(key(
            ctx,
            |p| p.accent,
            |h| format!("{} {}", h.yours_label, human(h.yours)),
        ))
        .child(key(
            ctx,
            |p| p.accent,
            |h| {
                if h.also > 0 {
                    format!("of it also in snapshots {}", human(h.also))
                } else {
                    String::new()
                }
            },
        ))
        .child(key(
            ctx,
            |p| p.guard,
            |h| {
                format!(
                    "everything else{} {}",
                    if h.scanning {
                        " (not all counted yet)"
                    } else {
                        ""
                    },
                    human(h.other)
                )
            },
        ))
        .child(key(ctx, |p| p.raise, |h| format!("free {}", human(h.free))));
    let scan = txt(
        ctx,
        move || {
            home_text(ctx, |h| {
                format!(
                    "{} · {} files · {} ({} on disk){}",
                    if h.scanning {
                        "Scanning"
                    } else {
                        "✓ Scan complete"
                    },
                    h.files,
                    human(h.bytes),
                    human(h.disk),
                    if h.denied > 0 {
                        format!(" · {} folders could not be read", h.denied)
                    } else {
                        String::new()
                    }
                )
            })
        },
        13.5,
        |p| p.muted,
    );
    let folders = view()
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(
            view()
                .flex_row()
                .h(gy(34.0, 1.0))
                .items_center()
                .pl(gx(8.0, 0.0))
                // the rows below have a scrollbar of one cell in a terminal; the header does not
                .pr(gx(14.0, 2.0))
                .bg(move || {
                    let p = ctx.pal();
                    rgb(super::theme::mix(p.raise, p.panel, 55))
                })
                .child(view().w(gx(34.0, 3.0)))
                .child(
                    view().flex_1().child(
                        txt(ctx, || "Name".to_owned(), 12.5, |p| p.muted)
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
                )
                .child(view().w(gx(100.0, 12.0)).items_end().child(txt(
                    ctx,
                    || "Size".to_owned(),
                    12.5,
                    |p| p.muted,
                )))
                .child(view().w(gx(100.0, 12.0)).items_end().child(txt(
                    ctx,
                    || "On disk".to_owned(),
                    12.5,
                    |p| p.muted,
                )))
                .child(view().w(gx(24.0, 2.0))),
        )
        .child(
            list(
                move || {
                    read(ctx.snap, 0, |s| {
                        s.home.as_ref().map_or(0, |h| h.folders.len())
                    })
                },
                move |at| folder_row(ctx, at),
            )
            .estimated_item_size(gy(40.0, 1.0))
            .h(gy(40.0 * 5.0, 5.0)),
        );
    let reminders = view().gap(px(8.0)).pt(gy(14.0, 1.0)).child(each(
        move || {
            read(ctx.snap, Vec::new(), |s| {
                s.home
                    .as_ref()
                    .map_or_else(Vec::new, |h| h.reminders.clone())
            })
        },
        |r: &crate::bridge::ReminderView| r.page,
        move |r, _| {
            view()
                .on_press(move || match r.get_untracked().page {
                    "tobedeleted" => send(Command::Show {
                        page: crate::bridge::PageName::Tobedeleted,
                    }),
                    "docker" => {
                        super::keys::notice(ctx, "Docker is coming in a later release".to_owned())
                    }
                    _ => super::keys::notice(
                        ctx,
                        "Time Machine is coming in a later release".to_owned(),
                    ),
                })
                .flex_row()
                .items_center()
                .min_h(gy(44.0, 1.0))
                .px(gx(14.0, 1.0))
                .rounded(px(if is_terminal() { 0.0 } else { 12.0 }))
                .bg(ctx.c(|p| p.panel))
                .border_1()
                .border_color(ctx.c(|p| p.line_soft))
                .style_with(move |s| {
                    s.shadow([BoxShadow {
                        offset_x: px(4.0),
                        color: rgb(ctx.pal().accent).into(),
                        inset: true,
                        ..BoxShadow::default()
                    }])
                })
                .child(txt(ctx, move || r.get().text.clone(), 13.5, |p| p.text).truncate())
        },
    ));
    view().flex_1().bg(ctx.c(|p| p.bg)).child(top).child(
        view()
            .flex_1()
            .px(gx(20.0, 2.0))
            .gap(gy(10.0, 1.0))
            .child(warnings(ctx, move || {
                read(ctx.snap, 0, |s| s.home.as_ref().map_or(0, |h| h.denied))
            }))
            .child(free)
            .child(disk)
            .child(keys)
            .child(scan)
            .child(
                txt(ctx, || "Biggest folders".to_owned(), 14.0, |p| p.text)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(folders)
            .child(reminders),
    )
}
