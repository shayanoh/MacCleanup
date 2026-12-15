//! Home: how the disk is used, the scan, the biggest folders and reminders.
//! The same content as `gui-web/src/Home.svelte`.

use maccleanup::bridge::{Command, HomeFolderView, HomeView};
use nsh_core::prelude::*;

use crate::session::send;
use crate::ui::*;

fn home_of(snap: Snap, default: String, f: impl Fn(&HomeView) -> String) -> String {
    read(snap, default, |s| {
        s.home.as_ref().map_or_else(String::new, &f)
    })
}

fn num_of(snap: Snap, f: impl Fn(&HomeView) -> u64) -> u64 {
    read(snap, 0, |s| s.home.as_ref().map_or(0, &f))
}

/// One slice of the disk bar, `part` of the whole volume wide.
fn slice(snap: Snap, color: u32, part: fn(&HomeView) -> u64) -> impl IntoElement {
    view()
        .h_full()
        .w(move || {
            relative(read(snap, 0.0, |s| {
                s.home.as_ref().map_or(0.0, |h| fraction(part(h), h.total))
            }))
        })
        .bg(rgb(color))
}

fn key(snap: Snap, color: u32, label: impl Fn(&HomeView) -> String + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            view()
                .w(px(10.0))
                .h(px(10.0))
                .rounded(px(3.0))
                .bg(rgb(color)),
        )
        .child(
            text(move || home_of(snap, String::new(), &label))
                .text_size(px(13.0))
                .text_color(rgb(TEXT)),
        )
}

fn folder_row(snap: Snap, at: Position) -> impl IntoElement {
    let i = at.index();
    let field = move |f: fn(&HomeFolderView) -> String| {
        read(snap, String::new(), |s| {
            s.home
                .as_ref()
                .and_then(|h| h.folders.get(i))
                .map_or_else(String::new, f)
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .border_b_1()
        .border_b_color(rgb(LINE))
        .on_press(move || {
            let id = field(|f| f.id.clone());
            if !id.is_empty() {
                send(Command::OpenFolder { id });
            }
        })
        .child(text("▸").text_color(rgb(ACCENT)))
        .child(
            view()
                .flex_1()
                .gap_1()
                .child(
                    text(move || field(|f| f.name.clone()))
                        .text_color(rgb(TEXT))
                        .truncate(),
                )
                .child(share_bar(ACCENT, move || {
                    read(snap, 0.0, |s| {
                        s.home
                            .as_ref()
                            .and_then(|h| h.folders.get(i))
                            .map_or(0.0, |f| f.share.clamp(0.0, 1.0) as f32)
                    })
                })),
        )
        .child(
            text(move || field(|f| human(f.size)))
                .w(px(90.0))
                .text_color(rgb(DIM)),
        )
        .child(
            text(move || field(|f| human(f.disk)))
                .w(px(90.0))
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::BOLD),
        )
}

pub fn home(snap: Snap) -> impl IntoElement {
    view()
        .flex_1()
        .p_5()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .child(view().flex_1().child(page_title("Home")))
                .child(button("Rescan", || send(Command::Rescan { all: true }))),
        )
        .child(
            text(move || {
                home_of(snap, String::new(), |h| {
                    if h.total == 0 {
                        format!("{} free", human(h.free))
                    } else {
                        format!(
                            "{} free of {} · {} used",
                            human(h.free),
                            human(h.total),
                            human(h.total.saturating_sub(h.free))
                        )
                    }
                })
            })
            .text_size(px(24.0))
            .text_color(rgb(TEXT)),
        )
        .child(
            view()
                .flex_row()
                .h(px(14.0))
                .rounded(px(7.0))
                .overflow_hidden()
                .bg(rgb(LINE))
                .child(slice(snap, ACCENT, |h| h.yours.saturating_sub(h.also)))
                .child(slice(snap, CAUTION, |h| h.also))
                .child(slice(snap, OTHER, |h| h.other)),
        )
        .child(
            view()
                .flex_row()
                .gap_4()
                .child(key(snap, ACCENT, |h| {
                    format!("{} {}", h.yours_label, human(h.yours))
                }))
                .child(key(snap, CAUTION, |h| {
                    if h.also > 0 {
                        format!("of it also in snapshots {}", human(h.also))
                    } else {
                        String::new()
                    }
                }))
                .child(key(snap, OTHER, |h| {
                    let partial = if h.scanning {
                        " (not all counted yet)"
                    } else {
                        ""
                    };
                    format!("everything else{partial} {}", human(h.other))
                }))
                .child(key(snap, LINE, |h| format!("free {}", human(h.free)))),
        )
        .child(
            text(move || {
                home_of(snap, String::new(), |h| {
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
            })
            .text_size(px(13.0))
            .text_color(rgb(DIM)),
        )
        .child(page_title("Biggest folders"))
        .child(
            list(
                move || num_of(snap, |h| h.folders.len() as u64) as usize,
                move |at| folder_row(snap, at),
            )
            .estimated_item_size(px(52.0))
            .flex_1(),
        )
        .child(view().gap_1().child(each(
            move || {
                read(snap, Vec::new(), |s| {
                    s.home
                        .as_ref()
                        .map_or_else(Vec::new, |h| h.reminders.clone())
                })
            },
            |r: &maccleanup::bridge::ReminderView| r.page,
            |r, _| {
                text(move || r.get().text.clone())
                    .text_size(px(13.0))
                    .text_color(rgb(CAUTION))
            },
        )))
}
