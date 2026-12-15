//! The Explorer: breadcrumb bar, folder totals, treemap, legend and the
//! sortable list, as in `gui-web/src/Explorer.svelte`. Marks and the review
//! are left out of the spike: it never deletes anything.

use maccleanup::bridge::{Command, RowView, SortKey};
use nsh_base::input;
use nsh_core::prelude::*;

use crate::session::send;
use crate::treemap::{Tile, layout};
use crate::ui::*;

/// Click selects; clicking the selected folder opens it (the web page uses a
/// double click, which a terminal has no good way to say).
fn activate(selected: Signal<Option<String>>, row_key: String, row_id: String, is_dir: bool) {
    if selected.with(|s| s.as_deref() == Some(row_key.as_str())) && is_dir {
        send(Command::OpenFolder { id: row_id });
    } else {
        selected.set(Some(row_key));
        send(Command::Inspect { id: Some(row_id) });
    }
}

fn tile_view(t: ReadSignal<Tile>, selected: Signal<Option<String>>) -> impl IntoElement {
    let color = move || safety(t.get().safety);
    let small = move || {
        let r = t.get().rect;
        r.w < 74.0 || r.h < 40.0
    };
    view()
        .absolute()
        .left(move || px(t.get().rect.x))
        .top(move || px(t.get().rect.y))
        .w(move || px(t.get().rect.w))
        .h(move || px(t.get().rect.h))
        .rounded(px(8.0))
        .border_1()
        .overflow_hidden()
        .px_2()
        .py_1()
        .border_color(move || {
            if selected.with(|s| s.as_deref() == Some(t.get().row_key.as_str())) {
                rgb(ACCENT)
            } else {
                tint(color(), 110)
            }
        })
        .bg(move || tint(color(), if t.get().depth == 0 { 38 } else { 70 }))
        .on_press(move || {
            let tile = t.get_untracked();
            activate(selected, tile.row_key, tile.row_id, tile.is_dir);
        })
        .child(
            text(move || t.get().name.clone())
                .text_size(move || px(if t.get().depth == 0 { 13.0 } else { 11.0 }))
                .text_color(rgb(TEXT))
                .truncate(),
        )
        .child(
            text(move || {
                if small() || t.get().depth > 0 {
                    String::new()
                } else {
                    human(t.get().disk)
                }
            })
            .text_size(px(11.0))
            .text_color(rgb(DIM)),
        )
}

fn legend(color: u32, label: &'static str) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .child(view().w(px(9.0)).h(px(9.0)).rounded(px(2.0)).bg(rgb(color)))
        .child(text(label).text_size(px(12.0)).text_color(rgb(DIM)))
}

fn rows_sum(snap: Snap, f: impl Fn(&RowView) -> u64) -> u64 {
    read(snap, 0, |s| s.explorer.rows.iter().map(&f).sum())
}

fn stat(
    snap: Snap,
    label: &'static str,
    value: impl Fn(Snap) -> String + 'static,
) -> impl IntoElement {
    view()
        .flex_row()
        .gap_1()
        .items_baseline()
        .child(
            text(move || value(snap))
                .text_size(px(15.0))
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::BOLD),
        )
        .child(text(label).text_size(px(12.0)).text_color(rgb(DIM)))
}

fn header_cell(
    snap: Snap,
    label: &'static str,
    by: SortKey,
    key: &'static str,
) -> impl IntoElement {
    text(move || {
        let (on, reversed) = read(snap, (false, false), |s| {
            (s.explorer.sort == key, s.explorer.reversed)
        });
        match (on, reversed) {
            (true, false) => format!("{label} ↓"),
            (true, true) => format!("{label} ↑"),
            _ => label.to_owned(),
        }
    })
    .text_size(px(12.0))
    .text_color(rgb(DIM))
    .on_press(move || send(Command::SetSort { by }))
}

fn list_row(snap: Snap, selected: Signal<Option<String>>, i: usize) -> impl IntoElement {
    let field = move |f: fn(&RowView) -> String| {
        read(snap, String::new(), |s| {
            s.explorer.rows.get(i).map_or_else(String::new, f)
        })
    };
    let is_selected = move || {
        selected.with(|sel| {
            read(snap, false, |s| {
                s.explorer
                    .rows
                    .get(i)
                    .is_some_and(|r| sel.as_deref() == Some(r.key.as_str()))
            })
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_1()
        .border_b_1()
        .border_b_color(rgb(LINE))
        .bg(move || {
            if is_selected() {
                tint(ACCENT, 38)
            } else {
                tint(PANEL, 0)
            }
        })
        .on_press(move || {
            let (key, id, dir) = read(snap, (String::new(), String::new(), false), |s| {
                s.explorer.rows.get(i).map_or_else(
                    || (String::new(), String::new(), false),
                    |r| (r.key.clone(), r.id.clone(), r.is_dir),
                )
            });
            if !key.is_empty() {
                activate(selected, key, id, dir);
            }
        })
        .child(
            view()
                .flex_1()
                .gap_1()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(text("●").text_size(px(9.0)).text_color(move || {
                            rgb(read(snap, DIM, |s| {
                                s.explorer.rows.get(i).map_or(DIM, |r| safety(r.safety))
                            }))
                        }))
                        .child(
                            text(move || {
                                let dir = read(snap, false, |s| {
                                    s.explorer.rows.get(i).is_some_and(|r| r.is_dir)
                                });
                                format!(
                                    "{}{}",
                                    if dir { "▸ " } else { "" },
                                    field(|r| r.name.clone())
                                )
                            })
                            .text_color(rgb(TEXT))
                            .truncate(),
                        ),
                )
                .child(share_bar(ACCENT, move || {
                    read(snap, 0.0, |s| {
                        let max = s.explorer.rows.iter().map(|r| r.disk).max().unwrap_or(0);
                        s.explorer
                            .rows
                            .get(i)
                            .map_or(0.0, |r| fraction(r.disk, max))
                    })
                })),
        )
        .child(
            text(move || field(|r| human(r.size)))
                .w(px(86.0))
                .text_color(rgb(DIM)),
        )
        .child(
            text(move || {
                field(|r| {
                    if r.queued {
                        "queued".to_owned()
                    } else {
                        human(r.disk)
                    }
                })
            })
            .w(px(86.0))
            .text_color(rgb(TEXT))
            .font_weight(FontWeight::BOLD),
        )
        .child(
            text(move || {
                field(|r| {
                    if r.safety == "guard" {
                        "0 B".to_owned()
                    } else {
                        r.frees.map_or("…".to_owned(), human)
                    }
                })
            })
            .w(px(86.0))
            .text_color(rgb(DIM)),
        )
        .child(
            text(move || field(|r| maccleanup::fmt::date(r.mtime)))
                .w(px(96.0))
                .text_color(rgb(DIM)),
        )
}

pub fn explorer(snap: Snap, selected: Signal<Option<String>>) -> impl IntoElement {
    // The map's size, as laid out: the boxes are a function of it and of the rows.
    let map_size = signal((0.0_f32, 0.0_f32));
    let tiles = move || {
        let (w, h) = map_size.get();
        snap.with(|s| match s {
            Some(s) if s.screen == "explorer" && w > 0.0 && h > 0.0 => {
                layout(&s.explorer.path, &s.explorer.rows, w, h)
            }
            _ => Vec::new(),
        })
    };

    let top = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(button("↑ Up", || send(Command::Up)))
        .child(
            text(move || read(snap, String::new(), |s| s.explorer.path.clone()))
                .flex_1()
                .text_color(rgb(TEXT))
                .truncate(),
        )
        .child(
            text(move || {
                read(snap, String::new(), |s| {
                    if s.explorer.scanning {
                        format!("Scanning… {} files", s.status.files)
                    } else {
                        String::new()
                    }
                })
            })
            .text_size(px(12.0))
            .text_color(rgb(CAUTION)),
        )
        .child(button("Rescan", || send(Command::Rescan { all: false })))
        .child(button("Rescan all", || send(Command::Rescan { all: true })))
        .child(
            input()
                .placeholder("Filter")
                .w(px(160.0))
                .px_2()
                .py_1()
                .rounded(px(7.0))
                .border_1()
                .border_color(rgb(LINE))
                .text_color(rgb(TEXT))
                .on_change(|text: &str| {
                    send(Command::SetFilter {
                        text: text.to_owned(),
                    })
                }),
        );

    let stats = view()
        .flex_row()
        .gap_5()
        .child(stat(snap, "items", |s| {
            read(s, 0, |x| x.explorer.total_rows).to_string()
        }))
        .child(stat(snap, "of files", move |s| {
            human(rows_sum(s, |r| r.size))
        }))
        .child(stat(snap, "on disk", move |s| {
            human(rows_sum(s, |r| r.disk))
        }))
        .child(stat(snap, "would be freed", move |s| {
            human(rows_sum(s, |r| r.frees.unwrap_or(0)))
        }));

    let map = view()
        .h(px(300.0))
        .rounded(px(10.0))
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(LINE))
        .overflow_hidden()
        .on_layout(move |frame: &Bounds<Points>| {
            map_size.set((frame.size.width.0, frame.size.height.0))
        })
        .child(each(
            tiles,
            |t: &Tile| t.key.clone(),
            move |t, _| tile_view(t, selected),
        ));

    let legend_row = view()
        .flex_row()
        .gap_4()
        .child(legend(SAFE, "Safe to remove"))
        .child(legend(CAUTION, "Needs your call"))
        .child(legend(GUARD, "Protected"));

    let head = view()
        .flex_row()
        .gap_3()
        .px_3()
        .py_1()
        .child(
            view()
                .flex_1()
                .child(header_cell(snap, "Name", SortKey::Name, "name")),
        )
        .child(
            view()
                .w(px(86.0))
                .child(header_cell(snap, "Size", SortKey::Size, "size")),
        )
        .child(
            view()
                .w(px(86.0))
                .child(header_cell(snap, "On disk", SortKey::Disk, "disk")),
        )
        .child(
            view()
                .w(px(86.0))
                .child(header_cell(snap, "Frees", SortKey::Frees, "frees")),
        )
        .child(view().w(px(96.0)).child(header_cell(
            snap,
            "Modified",
            SortKey::Modified,
            "modified",
        )));

    let rows = list(
        move || read(snap, 0, |s| s.explorer.rows.len()),
        move |at| list_row(snap, selected, at.index()),
    )
    .estimated_item_size(px(46.0))
    .flex_1();

    let detail = text(move || {
        let key = selected.get();
        read(snap, String::new(), |s| {
            let Some(row) = s
                .explorer
                .rows
                .iter()
                .find(|r| Some(&r.key) == key.as_ref())
            else {
                return "Click a box or a row to select it; click the selected folder to open it."
                    .to_owned();
            };
            let mut line = format!(
                "{} · {} of files, {} on disk",
                row.name,
                human(row.size),
                human(row.disk)
            );
            if let Some(d) = s.explorer.detail.as_ref().filter(|d| d.key == row.key) {
                line.push_str(&format!(" · deleting frees {}", human(d.frees_now)));
                if d.snapshots > 0 {
                    line.push_str(&format!(" · {} held by snapshots", human(d.snapshots)));
                }
            }
            line
        })
    })
    .text_size(px(12.0))
    .text_color(rgb(DIM));

    view()
        .flex_1()
        .p_5()
        .gap_3()
        .child(top)
        .child(stats)
        .child(map)
        .child(legend_row)
        .child(head)
        .child(rows)
        .child(detail)
}
