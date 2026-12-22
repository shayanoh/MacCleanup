//! The four cleanup lists (Caches & Projects, Runtimes, Uninstall, Leftovers),
//! from `gui-web/src/List.svelte` and `ListInspector.svelte`: section bands,
//! foldable groups and rows, tabs, the group graph and a details pane. Every
//! rule (what may be marked, what a bulk mark takes) is the session's; this
//! file only shows the lines it sends and asks it for the rest.

use nsh_core::element::Memo;
use nsh_core::prelude::*;

use super::icons::{Icon, icon};
use super::keys::page_named;
use super::session::send;
use super::theme::Palette;
use super::treemap::{Metrics, Rect, TERMINAL, Tile, WINDOW, label_for, squarify};
use super::ui::*;
use crate::bridge::{
    Command, DetailView, GraphGroupView, LineView, ListView, MarkView, SortKey, SpaceViewOut,
};

/// The screens drawn by this page.
pub fn is_list(screen: &str) -> bool {
    matches!(
        screen,
        "caches" | "runtimes" | "uninstall" | "leftovers" | "duplicates"
    )
}

fn screen(ctx: Ctx) -> String {
    read(ctx.snap, String::new(), |s| s.screen.to_owned())
}

fn with_list<T>(ctx: Ctx, default: T, f: impl Fn(&ListView) -> T) -> T {
    ctx.snap
        .with(|s| s.as_ref().and_then(|s| s.list.as_ref()).map(&f))
        .unwrap_or(default)
}

/// How many lines the keyboard moves through.
pub fn len(ctx: Ctx) -> usize {
    read(ctx.snap, 0, |s| {
        s.list.as_ref().map_or(0, |l| l.lines.len())
    })
}

fn line_at(ctx: Ctx, at: usize) -> Option<LineView> {
    ctx.snap.with(|s| {
        s.as_ref()
            .and_then(|s| s.list.as_ref())
            .and_then(|l| l.lines.get(at).cloned())
    })
}

fn id_of(line: &LineView) -> &str {
    match line {
        LineView::Section { id, .. } | LineView::Group { id, .. } | LineView::Row { id, .. } => id,
    }
}

/// The ids of the lines shown, in order.
pub fn line_ids(ctx: Ctx) -> Vec<String> {
    (0..len(ctx))
        .filter_map(|i| line_at(ctx, i))
        .map(|l| id_of(&l).to_owned())
        .collect()
}

/// Puts the cursor on line `to`, selects it and asks for its details.
pub fn go_to(ctx: Ctx, to: usize) {
    let n = len(ctx);
    if n == 0 {
        return;
    }
    let to = to.min(n - 1);
    ctx.cursor.set(to);
    if let Some(line) = line_at(ctx, to) {
        let id = id_of(&line).to_owned();
        ctx.sel.set(Some(id.clone()));
        send(Command::Inspect { id: Some(id) });
    }
    ctx.list
        .scroll_to_index(to as u32, percentage(0.5), px(0.0), false);
}

/// A click selects (and shows the details): the cursor goes there too.
fn select(ctx: Ctx, at: usize) {
    ctx.menu_focus.set(false);
    ctx.cursor.set(at);
    if let Some(line) = line_at(ctx, at) {
        let id = id_of(&line).to_owned();
        if ctx.sel.with(|s| s.as_deref() == Some(id.as_str())) {
            ctx.sel.set(None);
            send(Command::Inspect { id: None });
        } else {
            ctx.sel.set(Some(id.clone()));
            send(Command::Inspect { id: Some(id) });
        }
    }
}

/// A line the keyboard or a click may mark: a row that is not locked and not
/// inside a marked folder, or any band or group.
fn markable(line: &LineView) -> bool {
    match line {
        LineView::Row { locked, mark, .. } => locked.is_none() && *mark != MarkView::Covered,
        _ => true,
    }
}

fn mark_line(ctx: Ctx, line: &LineView) {
    if markable(line) {
        send(Command::ToggleMark {
            page: screen(ctx),
            id: id_of(line).to_owned(),
        });
    }
}

/// `space`: marks the line the cursor is on.
pub fn mark_cursor(ctx: Ctx) {
    if let Some(line) = line_at(ctx, ctx.cursor.get_untracked()) {
        mark_line(ctx, &line);
    }
}

/// Is the Updates tab of the Uninstall page shown?
pub fn on_updates(ctx: Ctx) -> bool {
    with_list(ctx, false, |l| l.tab == Some("updates"))
}

/// `o` on Updates: open the App Store page or the app.
pub fn open_cursor(ctx: Ctx) {
    if let Some(line) = line_at(ctx, ctx.cursor.get_untracked())
        && matches!(line, LineView::Row { .. })
    {
        send(Command::OpenUpdate {
            id: id_of(&line).to_owned(),
        });
    }
}

/// `o` on Duplicates: this copy is the one that stays.
pub fn keep_cursor(ctx: Ctx) {
    if let Some(line) = line_at(ctx, ctx.cursor.get_untracked())
        && matches!(line, LineView::Row { .. })
    {
        send(Command::KeepCopy {
            id: id_of(&line).to_owned(),
        });
    }
}

/// `m` on Caches & Projects: this folder and every folder that shares its data.
pub fn mark_related(ctx: Ctx) {
    if let Some(line) = line_at(ctx, ctx.cursor.get_untracked())
        && matches!(line, LineView::Row { .. })
    {
        send(Command::MarkRelated {
            id: id_of(&line).to_owned(),
        });
    }
}

/// `,` / `.`: the previous / next part of the page (Caches & Projects has four).
pub fn step_tab(ctx: Ctx, delta: isize) {
    let (keys, now) = read(ctx.snap, (Vec::new(), None), |s| {
        s.list.as_ref().map_or((Vec::new(), None), |l| {
            (l.tabs.iter().map(|t| t.key).collect::<Vec<_>>(), l.tab)
        })
    });
    let Some(at) = keys.iter().position(|k| Some(*k) == now) else {
        return;
    };
    let to = (at as isize + delta).clamp(0, keys.len() as isize - 1) as usize;
    if to != at {
        send(Command::SetTab {
            tab: keys[to].to_owned(),
        });
    }
}

/// The index of the group header above `at`.
fn group_above(ctx: Ctx, at: usize) -> Option<usize> {
    (0..=at)
        .rev()
        .find(|i| line_at(ctx, *i).is_some_and(|l| matches!(l, LineView::Group { .. })))
}

/// `h` / `l`: fold or open the group; a row goes to its group (`h`) or to the
/// Explorer (`l`, `Enter`).
pub fn fold_cursor(ctx: Ctx, open: bool) {
    let at = ctx.cursor.get_untracked();
    match line_at(ctx, at) {
        Some(LineView::Group { id, open: now, .. }) => {
            if now != open {
                send(Command::SetFold { id, open });
            } else if open {
                // already open: the way in is the first row under it
                go_to(ctx, at + 1);
            }
        }
        Some(LineView::Row {
            can_show, id, app, ..
        }) => {
            if open {
                if app {
                    send(Command::ShowInUninstall { id });
                } else if can_show {
                    send(Command::ShowInExplorer { id });
                }
            } else if let Some(group) = group_above(ctx, at) {
                go_to(ctx, group);
            }
        }
        _ => {}
    }
}

/// `Enter`: a group folds or opens, a row is shown in the Explorer.
pub fn enter_cursor(ctx: Ctx) {
    let at = ctx.cursor.get_untracked();
    match line_at(ctx, at) {
        Some(LineView::Group { id, open, .. }) => send(Command::SetFold { id, open: !open }),
        Some(LineView::Row { id, app: true, .. }) => send(Command::ShowInUninstall { id }),
        Some(LineView::Row {
            id, can_show: true, ..
        }) => send(Command::ShowInExplorer { id }),
        _ => {}
    }
}

// ---------- the graph ----------

/// The boxes of the group graph (one level), keyed by the group's id.
pub fn layout_groups(m: &Metrics, groups: &[GraphGroupView], width: f32, height: f32) -> Vec<Tile> {
    let mut sorted: Vec<&GraphGroupView> = groups.iter().collect();
    sorted.sort_by_key(|g| std::cmp::Reverse(g.weight));
    let weights: Vec<u64> = sorted.iter().map(|g| g.weight).collect();
    let rects = squarify(
        &weights,
        m.pad,
        m.pad,
        width - m.pad * 2.0,
        height - m.pad * 2.0,
    );
    let mut tiles = Vec::new();
    for (g, rect) in sorted.into_iter().zip(rects) {
        let Some(t) = rect
            .map(|t| m.snapped(t))
            .filter(|t| t.w >= m.min_w && t.h >= m.min_h)
        else {
            continue;
        };
        let rect = Rect {
            x: t.x + m.gap,
            y: t.y + m.gap,
            w: (t.w - m.gap * 2.0).max(0.0),
            h: (t.h - m.gap * 2.0).max(0.0),
        };
        tiles.push(Tile {
            key: format!("group/{}", g.id),
            row_key: g.id.clone(),
            row_id: g.id.clone(),
            is_dir: false,
            name: g.label.clone(),
            disk: g.disk,
            safety: g.safety,
            marked: g.marked,
            rect,
            depth: 0,
            label: label_for(m, 0, &rect),
        });
    }
    tiles
}

/// The group graph of the page shown: a list page's or Docker's.
pub fn graph_groups(ctx: Ctx) -> Vec<GraphGroupView> {
    ctx.snap.with(|s| {
        let Some(s) = s.as_ref() else {
            return Vec::new();
        };
        match (&s.list, &s.docker, &s.browse) {
            (Some(l), _, _) => l.graph.clone(),
            (_, Some(d), _) => d.graph.clone(),
            // a folder of an image or volume: one level, one colour
            (_, _, Some(b)) => b
                .entries
                .iter()
                .map(|e| GraphGroupView {
                    id: e.id.clone(),
                    label: e.name.clone(),
                    size: e.size,
                    disk: e.size,
                    frees: None,
                    weight: e.size,
                    safety: "caution",
                    marked: false,
                    selected: false,
                })
                .collect(),
            _ => Vec::new(),
        }
    })
}

pub fn tiles_for(ctx: Ctx, width: f32, height: f32) -> Vec<Tile> {
    let metrics = if is_terminal() { &TERMINAL } else { &WINDOW };
    layout_groups(metrics, &graph_groups(ctx), width, height)
}

pub fn bars(ctx: Ctx) -> View {
    let fit = move || {
        let row = if is_terminal() { CELL_H } else { 20.0 };
        ((ctx.map_h.get() - 2.0 * row) / row).max(1.0) as usize
    };
    let groups = move || {
        let mut g = graph_groups(ctx);
        g.sort_by_key(|g| std::cmp::Reverse(g.weight));
        g.truncate(fit());
        g
    };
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
            groups,
            |g: &GraphGroupView| g.id.clone(),
            move |g, _| {
                let id = move || g.get().id;
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(10.0))
                    .focusable(false)
                    .on_press(move || {
                        ctx.menu_focus.set(false);
                        ctx.sel.set(Some(id()));
                        send(Command::Inspect { id: Some(id()) });
                    })
                    .child(view().w(gx(160.0, 20.0)).child(
                        txt(ctx, move || g.get().label.clone(), 12.5, |p| p.text).truncate(),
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
                                            let top = graph_groups(ctx)
                                                .iter()
                                                .map(|g| g.weight)
                                                .max()
                                                .unwrap_or(0);
                                            relative(fraction(g.get().weight, top))
                                        })
                                        .bg(move || rgb(ctx.pal().safety(g.get().safety))),
                                ),
                        ),
                    )
                    .child(txt(ctx, move || human(g.get().disk), 12.5, |p| p.muted))
            },
        ))
}

// ---------- the parts of the page ----------

fn title(ctx: Ctx) -> String {
    page_named(&screen(ctx)).map_or_else(String::new, |p| p.1.to_owned())
}

fn top_bar(ctx: Ctx) -> View {
    let graph = ctx.graph;
    view()
        .flex_row()
        .items_center()
        .gap(gx(10.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(view().flex_1().child(
            txt(ctx, move || title(ctx), 17.0, |p| p.text).font_weight(FontWeight::SEMIBOLD),
        ))
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: true })
        }))
        .child(when(
            move || on_updates(ctx),
            move || {
                btn(ctx, "Check for updates", false, || {
                    send(Command::CheckUpdates)
                })
            },
        ))
        .child(when(
            move || screen(ctx) == "duplicates",
            move || {
                btn(ctx, "Search everything", false, || {
                    send(Command::FindDuplicates)
                })
            },
        ))
        .child(btn(ctx, "Fold all", false, || {
            send(Command::FoldAll { open: false })
        }))
        .child(btn(ctx, "Unfold all", false, || {
            send(Command::FoldAll { open: true })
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

fn progress(ctx: Ctx) -> View {
    use super::progress::{reading, working};
    let any = move || {
        read(ctx.snap, false, |s| {
            s.status.scanning
                || s.status.apps.is_some()
                || s.status.tools.is_some()
                || s.status.building.is_some()
        })
    };
    view().child(when(any, move || {
        view()
            .pb(gy(8.0, 0.0))
            .gap(px(2.0))
            .child(when(
                move || read(ctx.snap, false, |s| s.status.scanning),
                move || {
                    working(
                        ctx,
                        move || {
                            format!("scanning… {} files", read(ctx.snap, 0, |s| s.status.files))
                        },
                        || None,
                    )
                },
            ))
            .child(reading(ctx, move || {
                read(ctx.snap, None, |s| s.status.apps.clone())
            }))
            .child(reading(ctx, move || {
                read(ctx.snap, None, |s| s.status.tools.clone())
            }))
            .child(reading(ctx, move || {
                read(ctx.snap, None, |s| s.status.building.clone())
            }))
    }))
}

fn tabs(ctx: Ctx) -> View {
    tab_strip(
        ctx,
        each(
            move || with_list(ctx, Vec::new(), |l| l.tabs.clone()),
            |t: &crate::bridge::TabView| t.key,
            move |t, _| {
                let key = move || t.get().key;
                tab_cell(
                    ctx,
                    move || {
                        read(ctx.snap, false, |s| {
                            s.list.as_ref().is_some_and(|l| l.tab == Some(key()))
                        })
                    },
                    move || t.get().title.to_owned(),
                    move || {
                        let t = t.get();
                        format!(
                            "{} {} \u{b7} {}",
                            t.items,
                            if t.items == 1 { "item" } else { "items" },
                            human(t.disk)
                        )
                    },
                    move || {
                        let m = t.get().marked;
                        if m > 0 {
                            format!(" \u{b7} {m} marked")
                        } else {
                            String::new()
                        }
                    },
                    move || {
                        ctx.menu_focus.set(false);
                        send(Command::SetTab {
                            tab: key().to_owned(),
                        })
                    },
                )
            },
        ),
    )
}

fn stat(ctx: Ctx, label: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .items_baseline()
        .gap(px(5.0))
        .child(txt(ctx, value, 22.0, |p| p.text).font_weight(FontWeight::SEMIBOLD))
        .child(txt(ctx, move || label.to_owned(), 13.5, |p| p.muted))
}

fn stats(ctx: Ctx) -> View {
    view()
        .flex_row()
        .items_baseline()
        .gap(gx(28.0, 3.0))
        .pt(px(2.0))
        .pb(gy(12.0, 0.0))
        .child(stat(ctx, "items", move || {
            with_list(ctx, 0, |l| l.items).to_string()
        }))
        .child(stat(ctx, "of files", move || {
            human(with_list(ctx, 0, |l| l.size))
        }))
        .child(stat(ctx, "on disk", move || {
            human(with_list(ctx, 0, |l| l.disk))
        }))
        .child(when(
            move || with_list(ctx, false, |l| !l.filter.is_empty()),
            move || {
                txt(
                    ctx,
                    move || {
                        with_list(ctx, String::new(), |l| {
                            format!("{} shown of {}", l.shown, l.items)
                        })
                    },
                    13.5,
                    |p| p.muted,
                )
            },
        ))
}

// ---------- the table ----------

const WIDTHS: [(f32, f32); 4] = [(92.0, 11.0), (92.0, 11.0), (92.0, 11.0), (108.0, 13.0)];

/// A pressable header cell is a control in a terminal and takes a cell more on
/// each side: shrunk by the two, it lines up with the rows' figures.
fn head_width(w: (f32, f32)) -> Points {
    gx(w.0, if is_terminal() { w.1 - 2.0 } else { w.1 })
}

fn head_cell(ctx: Ctx, label: &'static str, by: SortKey, key: &'static str, w: (f32, f32)) -> View {
    let width = head_width(w);
    let sorted = move || with_list(ctx, false, |l| l.sort == key);
    view()
        .w(width)
        .items_end()
        .focusable(false)
        .on_press(move || {
            ctx.menu_focus.set(false);
            // only descending is wanted: the same column is not asked for twice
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
    let opened = move || screen(ctx) == "uninstall";
    let mut row = view()
        .flex_row()
        .items_center()
        .h(gy(34.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 2.0))
        .bg(move || {
            let p = ctx.pal();
            rgb(super::theme::mix(p.raise, p.panel, 55))
        })
        .child(view().w(gx(34.0, 4.0)))
        .child(
            view().flex_1().child(
                txt(ctx, || "Name".to_owned(), 12.5, |p| p.muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .focusable(false)
                    .on_press(move || {
                        if with_list(ctx, String::new(), |l| l.sort.to_owned()) != "name" {
                            send(Command::SetSort { by: SortKey::Name });
                        }
                    }),
            ),
        );
    let cols = [
        ("Size", SortKey::Size, "size"),
        ("On disk", SortKey::Disk, "disk"),
        ("Frees", SortKey::Frees, "frees"),
    ];
    for ((label, by, key), w) in cols.into_iter().zip(WIDTHS) {
        row = row.child(head_cell(ctx, label, by, key, w));
    }
    // "Modified", or "Opened" for the apps: the app's last use
    let last = view()
        .w(head_width(WIDTHS[3]))
        .items_end()
        .focusable(false)
        .on_press(move || {
            ctx.menu_focus.set(false);
            if with_list(ctx, String::new(), |l| l.sort.to_owned()) != "modified" {
                send(Command::SetSort {
                    by: SortKey::Modified,
                });
            }
        });
    row = row.child(
        last.child(
            txt(
                ctx,
                move || {
                    let label = if opened() { "Opened" } else { "Modified" };
                    if with_list(ctx, false, |l| l.sort == "modified") {
                        format!("{label} ↓")
                    } else {
                        label.to_owned()
                    }
                },
                12.5,
                |p| p.muted,
            )
            .font_weight(FontWeight::SEMIBOLD),
        ),
    );
    row.child(view().w(gx(40.0, 5.0)))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Check {
    Off,
    On,
    Part,
    /// Cannot be marked: nothing to tick.
    Blank,
}

fn check_of(ctx: Ctx, line: &LineView) -> Check {
    match line {
        LineView::Row { mark, locked, .. } => match (mark, locked) {
            (MarkView::Marked, _) => Check::On,
            (MarkView::Covered, _) => Check::Part,
            (_, Some(_)) => Check::Blank,
            _ => Check::Off,
        },
        LineView::Group { marked, items, .. } => count_check(*marked, *items),
        LineView::Section { id, marked, .. } => {
            let items = with_list(ctx, 0, |l| section_items(l, id));
            count_check(*marked, items)
        }
    }
}

fn count_check(marked: usize, items: usize) -> Check {
    if marked == 0 {
        Check::Off
    } else if marked >= items {
        Check::On
    } else {
        Check::Part
    }
}

/// Items of the groups under one band.
fn section_items(list: &ListView, id: &str) -> usize {
    let mut inside = false;
    let mut n = 0;
    for line in &list.lines {
        match line {
            LineView::Section { id: s, .. } => inside = s == id,
            LineView::Group { items, .. } if inside => n += items,
            _ => {}
        }
    }
    n
}

pub(super) fn checkbox(
    ctx: Ctx,
    state: impl Fn() -> Check + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    view()
        .w(gx(34.0, 4.0))
        .items_center()
        .justify_center()
        .focusable(false)
        .on_press(on_press)
        .child(if is_terminal() {
            view().child(
                text(move || match state() {
                    Check::On => "[x]",
                    Check::Part => "[-]",
                    Check::Off => "[ ]",
                    Check::Blank => "   ",
                })
                .text_color(move || {
                    if state() == Check::On {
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
                    if matches!(state(), Check::On | Check::Part) {
                        ctx.c(|p| p.marked)()
                    } else {
                        ctx.c(|p| p.faint)()
                    }
                })
                .bg(move || {
                    if state() == Check::On {
                        ctx.c(|p| p.marked)()
                    } else {
                        tint(0, 0)
                    }
                })
                .style_when(move || state() == Check::Blank, |s| s.opacity(0.3))
                .child(
                    text(move || match state() {
                        Check::On => "✓",
                        Check::Part => "–",
                        _ => "",
                    })
                    .text_size(px(11.0))
                    .text_color(move || {
                        if state() == Check::On {
                            rgb(0xffffff)
                        } else {
                            ctx.c(|p| p.marked)()
                        }
                    }),
                )
        })
}

/// A figure cell, right aligned.
fn cell(ctx: Ctx, width: Points, strong: bool, words: impl Fn() -> String + 'static) -> View {
    view().w(width).items_end().child(if strong {
        txt(ctx, words, 13.5, |p| p.text).font_weight(FontWeight::SEMIBOLD)
    } else {
        txt(ctx, words, 13.5, |p| p.muted)
    })
}

fn line_row(ctx: Ctx, at: Position) -> View {
    // read where it is used: a cell is reused for another line after a re-sort
    let line = computed(move || line_at(ctx, at.index()));
    let selected = move || {
        ctx.sel
            .with(|s| line.with(|l| l.as_ref().is_some_and(|l| s.as_deref() == Some(id_of(l)))))
    };
    let kind = move |k: u8| {
        line.with(|l| {
            matches!(
                (l, k),
                (Some(LineView::Section { .. }), 0)
                    | (Some(LineView::Group { .. }), 1)
                    | (Some(LineView::Row { .. }), 2)
            )
        })
    };
    let get = move |f: &dyn Fn(&LineView) -> String| {
        line.with(|l| l.as_ref().map_or_else(String::new, f))
    };
    let uninstall = move || screen(ctx) == "uninstall";
    let state = move || line.with(|l| l.as_ref().map_or(Check::Blank, |l| check_of(ctx, l)));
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
            if selected() || (!ctx.menu_focus.get() && ctx.cursor.get() == at.index()) {
                ctx.c(|p| p.hover)()
            } else if kind(0) {
                ctx.c(|p| p.raise)()
            } else {
                tint(0, 0)
            }
        })
        .focusable(false)
        .on_press(move || select(ctx, at.index()))
        .child(checkbox(ctx, state, move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index());
            if let Some(l) = line.get_untracked() {
                mark_line(ctx, &l);
            }
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .pr(gx(18.0, 1.0))
                .child(name_cell(ctx, line, at, kind)),
        )
        .child(cell(ctx, w(0), false, move || {
            get(&|l| match l {
                LineView::Group { size, .. } | LineView::Row { size, .. } => human(*size),
                _ => String::new(),
            })
        }))
        .child(cell(ctx, w(1), true, move || {
            get(&|l| match l {
                LineView::Section { disk, .. }
                | LineView::Group { disk, .. }
                | LineView::Row { disk, .. } => human(*disk),
            })
        }))
        .child(cell(ctx, w(2), false, move || {
            get(&|l| match l {
                LineView::Section { frees, waiting, .. } => match (frees, waiting) {
                    (Some(f), _) => human(*f),
                    (None, true) => "waiting for the scan".to_owned(),
                    (None, false) => "…".to_owned(),
                },
                LineView::Group { frees, .. } => frees.map_or_else(|| "…".to_owned(), human),
                LineView::Row {
                    frees,
                    queued,
                    scanning,
                    ..
                } => {
                    if *queued {
                        "waiting".to_owned()
                    } else if let Some(files) = scanning {
                        format!("{} {files}", super::progress::frame(ctx.clock.get()))
                    } else {
                        frees.map_or_else(|| "…".to_owned(), human)
                    }
                }
            })
        }))
        .child(cell(ctx, w(3), false, move || {
            let never = uninstall();
            get(&move |l| match l {
                LineView::Group { mtime, .. } | LineView::Row { mtime, .. } => {
                    if never && *mtime <= 0 {
                        "never".to_owned()
                    } else if *mtime <= 0 {
                        String::new()
                    } else {
                        crate::fmt::date(*mtime)
                    }
                }
                LineView::Section { .. } => String::new(),
            })
        }))
        .child(
            // the info button, as in the Explorer
            view()
                .w(gx(40.0, 5.0))
                .items_end()
                .focusable(false)
                .on_press(move || {
                    ctx.menu_focus.set(false);
                    ctx.cursor.set(at.index());
                    if let Some(l) = line.get_untracked() {
                        let id = id_of(&l).to_owned();
                        if selected() && ctx.details.get_untracked() {
                            ctx.details.set(false);
                        } else {
                            ctx.sel.set(Some(id.clone()));
                            send(Command::Inspect { id: Some(id) });
                            ctx.details.set(true);
                        }
                    }
                })
                .child(if is_terminal() {
                    view().child(txt(ctx, || "[i]".to_owned(), 13.5, |p| p.muted))
                } else {
                    icon(ctx, Icon::Info, 18.0, move |p| {
                        if selected() && ctx.details.get() {
                            p.accent
                        } else {
                            p.muted
                        }
                    })
                }),
        )
}

fn name_cell(
    ctx: Ctx,
    line: Memo<Option<LineView>>,
    at: Position,
    kind: impl Fn(u8) -> bool + Copy + 'static,
) -> View {
    let fold = move || {
        if let Some(LineView::Group { id, open, .. }) = line.get_untracked() {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index());
            send(Command::SetFold { id, open: !open });
        }
    };
    let show = move || {
        if let Some(LineView::Row {
            id, can_show: true, ..
        }) = line.get_untracked()
        {
            ctx.menu_focus.set(false);
            ctx.cursor.set(at.index());
            send(Command::ShowInExplorer { id });
        }
    };
    let name =
        move |f: fn(&LineView) -> String| line.with(|l| l.as_ref().map_or_else(String::new, f));
    let hue = move |p: &Palette| {
        line.with(|l| match l {
            Some(LineView::Row { safety, .. }) => p.safety(safety),
            _ => p.muted,
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .min_w(px(0.0))
        // a band: its words in small capitals' place
        .child(when(
            move || kind(0),
            move || {
                txt(
                    ctx,
                    move || {
                        name(|l| match l {
                            LineView::Section { title, .. } => title.to_uppercase(),
                            _ => String::new(),
                        })
                    },
                    12.0,
                    |p| p.muted,
                )
                .font_weight(FontWeight::SEMIBOLD)
            },
        ))
        // a group: fold arrow, title and the part of the title the filter matched
        .child(when(
            move || kind(1),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .focusable(false)
                    .on_press(fold)
                    .child(txt(
                        ctx,
                        move || {
                            line.with(|l| match l {
                                Some(LineView::Group { open: true, .. }) => "▾",
                                _ => "▸",
                            })
                            .to_owned()
                        },
                        12.5,
                        |p| p.muted,
                    ))
                    .child(
                        txt(
                            ctx,
                            move || {
                                name(|l| match l {
                                    LineView::Group { title, .. } => title.clone(),
                                    _ => String::new(),
                                })
                            },
                            13.5,
                            |p| p.text,
                        )
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate(),
                    )
                    .child(
                        txt(
                            ctx,
                            move || {
                                name(|l| match l {
                                    LineView::Group {
                                        subtitle,
                                        items,
                                        running,
                                        apple,
                                        ..
                                    } => {
                                        let mut s = format!(
                                            "{items} {}",
                                            if *items == 1 { "item" } else { "items" }
                                        );
                                        if !subtitle.is_empty() {
                                            s = format!("{subtitle} · {s}");
                                        }
                                        if *running {
                                            s.push_str(" · running");
                                        }
                                        if *apple {
                                            s.push_str(" · Apple's");
                                        }
                                        s
                                    }
                                    _ => String::new(),
                                })
                            },
                            12.0,
                            |p| p.muted,
                        )
                        .truncate(),
                    )
            },
        ))
        // a row: its safety dot, an icon, the name (opens it in the Explorer) and tags
        .child(when(
            move || kind(2),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .pl(gx(18.0, 2.0))
                    .child(
                        view()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded(px(4.0))
                            .bg(move || rgb(hue(&ctx.pal()))),
                    )
                    .child(icon(
                        ctx,
                        if line.with(|l| {
                            matches!(
                                l,
                                Some(LineView::Row {
                                    command: Some(_),
                                    ..
                                })
                            )
                        }) {
                            Icon::Command
                        } else {
                            Icon::Folder
                        },
                        16.0,
                        |p| p.muted,
                    ))
                    .child(
                        view()
                            .flex_shrink(1.0)
                            .min_w(px(0.0))
                            .focusable(false)
                            .on_press(show)
                            .child(
                                txt(
                                    ctx,
                                    move || {
                                        name(|l| match l {
                                            LineView::Row { name, can_show, .. } => {
                                                format!(
                                                    "{name}{}",
                                                    if *can_show { "  ›" } else { "" }
                                                )
                                            }
                                            _ => String::new(),
                                        })
                                    },
                                    13.5,
                                    |p| p.text,
                                )
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                            ),
                    )
                    .child(
                        txt(
                            ctx,
                            move || {
                                name(|l| match l {
                                    LineView::Row {
                                        locked,
                                        kept,
                                        tier,
                                        queued,
                                        ..
                                    } => {
                                        if let Some(why) = locked {
                                            format!("· {why}")
                                        } else if let Some(word) = tier {
                                            format!("· {word}")
                                        } else if *kept {
                                            "· kept".to_owned()
                                        } else if *queued {
                                            "· waiting".to_owned()
                                        } else {
                                            String::new()
                                        }
                                    }
                                    _ => String::new(),
                                })
                            },
                            12.0,
                            |p| p.caution,
                        )
                        .truncate(),
                    )
                    .child(when(
                        move || line.with(|l| matches!(l, Some(LineView::Row { app: true, .. }))),
                        move || {
                            view()
                                .flex_shrink(0.0)
                                .focusable(false)
                                .on_press(move || {
                                    if let Some(LineView::Row { id, .. }) = line.get_untracked() {
                                        ctx.menu_focus.set(false);
                                        ctx.cursor.set(at.index());
                                        send(Command::OpenApp { id });
                                    }
                                })
                                .child(txt(ctx, || "[Open app]".to_owned(), 12.5, |p| p.accent))
                        },
                    ))
            },
        ))
}

// ---------- the details pane ----------

fn detail(ctx: Ctx) -> Option<DetailView> {
    ctx.snap.with(|s| {
        s.as_ref()
            .and_then(|s| s.list.as_ref())
            .and_then(|l| l.detail.clone())
    })
}

/// Whether the pane is on and there is a line to show.
pub fn shown(ctx: Ctx) -> bool {
    ctx.details.get()
        && read(ctx.snap, false, |s| {
            is_list(s.screen) && s.list.as_ref().is_some_and(|l| l.detail.is_some())
        })
}

fn fact(ctx: Ctx, name: &'static str, value: impl Fn() -> String + 'static) -> View {
    view()
        .flex_row()
        .justify_between()
        .child(txt(ctx, move || name.to_owned(), 13.0, |p| p.muted))
        .child(txt(ctx, value, 13.0, |p| p.text))
}

fn space_facts(ctx: Ctx) -> View {
    let d = move |f: fn(&SpaceViewOut) -> Vec<(&'static str, u64)>| {
        detail(ctx).map_or_else(Vec::new, |d| f(&d.space))
    };
    view().gap(gy(6.0, 0.0)).child(each(
        move || {
            d(|s| match s {
                SpaceViewOut::Measured {
                    frees_now,
                    snapshots,
                    shared_outside,
                    shared_inside,
                    saved,
                } => vec![
                    ("Freed by deleting it", *frees_now),
                    ("Also held by snapshots", *snapshots),
                    ("Shared with other folders", *shared_outside),
                    ("Shared inside what you marked", *shared_inside),
                    ("Saved by clones", *saved),
                ],
                SpaceViewOut::Outside { disk } => vec![("On disk", *disk)],
                SpaceViewOut::Scanning { files } => vec![("Files counted so far", *files)],
            })
            .into_iter()
            .filter(|(_, v)| *v > 0)
            .collect::<Vec<_>>()
        },
        |(name, _): &(&'static str, u64)| *name,
        move |item, _| {
            view()
                .flex_row()
                .justify_between()
                .child(txt(ctx, move || item.get().0.to_owned(), 13.0, |p| p.muted))
                .child(txt(ctx, move || human(item.get().1), 13.0, |p| p.text))
        },
    ))
}

pub fn inspector(ctx: Ctx) -> View {
    let get = move |f: fn(&DetailView) -> String| detail(ctx).as_ref().map_or_else(String::new, f);
    let hue = move |p: &Palette| detail(ctx).map_or(p.caution, |d| p.safety(d.safety));
    let body = view()
        .child(
            txt(ctx, move || get(|d| d.name.clone()), 20.0, |p| p.text)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(txt(ctx, move || get(|d| d.path.clone()), 12.0, |p| p.muted).truncate())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    view()
                        .w(px(8.0))
                        .h(px(8.0))
                        .rounded(px(4.0))
                        .bg(move || rgb(hue(&ctx.pal()))),
                )
                .child(txt(
                    ctx,
                    move || {
                        get(|d| match d.safety {
                            "safe" => "Safe to remove".to_owned(),
                            "guard" => "Protected".to_owned(),
                            _ => "Needs your call".to_owned(),
                        })
                    },
                    13.0,
                    |p| p.text,
                )),
        )
        .child(txt(
            ctx,
            move || get(|d| d.regen.clone()),
            13.0,
            |p| p.muted,
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.note.is_some()),
            move || {
                txt(
                    ctx,
                    move || get(|d| d.note.clone().unwrap_or_default()),
                    13.0,
                    |p| p.caution,
                )
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.command.is_some()),
            move || {
                view()
                    .px(gx(12.0, 1.0))
                    .py(gy(8.0, 0.0))
                    .rounded(px(if is_terminal() { 0.0 } else { 8.0 }))
                    .bg(ctx.c(|p| p.bg))
                    .border_1()
                    .border_color(ctx.c(|p| p.line_soft))
                    .child(
                        txt(
                            ctx,
                            move || get(|d| d.command.clone().unwrap_or_default()),
                            12.0,
                            |p| p.text,
                        )
                        .font_family("ui-monospace"),
                    )
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.locked.is_some()),
            move || {
                txt(
                    ctx,
                    move || get(|d| d.locked.clone().unwrap_or_default()),
                    13.0,
                    |p| p.caution,
                )
            },
        ))
        .child(space_facts(ctx))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.set_frees.is_some() && d.any_marked),
            move || {
                fact(ctx, "Everything marked frees", move || {
                    detail(ctx)
                        .and_then(|d| d.set_frees)
                        .map_or_else(String::new, human)
                })
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| !d.holders.is_empty()),
            move || {
                view()
                    .gap(gy(4.0, 0.0))
                    .child(txt(ctx, || "Also held by".to_owned(), 12.5, |p| p.muted))
                    .child(each(
                        move || detail(ctx).map_or_else(Vec::new, |d| d.holders),
                        |h: &crate::bridge::HolderView| h.path.clone(),
                        move |h, _| {
                            txt(
                                ctx,
                                move || format!("{}  {}", h.get().path, human(h.get().disk)),
                                12.0,
                                |p| p.text,
                            )
                            .truncate()
                        },
                    ))
            },
        ))
        .child(
            view()
                .flex_row()
                .gap(gx(8.0, 1.0))
                .child(when(
                    move || detail(ctx).is_some_and(|d| d.locked.is_none() && d.safety != "guard"),
                    move || {
                        btn_dyn(
                            ctx,
                            move || {
                                if detail(ctx).is_some_and(|d| d.mark == MarkView::Marked) {
                                    "Unmark".to_owned()
                                } else {
                                    "Mark".to_owned()
                                }
                            },
                            move || {
                                if let Some(d) = detail(ctx) {
                                    send(Command::ToggleMark {
                                        page: screen(ctx),
                                        id: d.id,
                                    });
                                }
                            },
                        )
                    },
                ))
                .child(when(
                    move || detail(ctx).is_some_and(|d| d.can_relate),
                    move || {
                        btn(ctx, "Mark related", false, move || {
                            if let Some(d) = detail(ctx) {
                                send(Command::MarkRelated { id: d.id });
                            }
                        })
                    },
                )),
        )
        .child(when(
            move || detail(ctx).is_some_and(|d| d.app),
            move || {
                btn(ctx, "Open app", false, move || {
                    if let Some(d) = detail(ctx) {
                        send(Command::OpenApp { id: d.id });
                    }
                })
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.in_uninstall),
            move || {
                btn(ctx, "Show in Uninstall", false, move || {
                    if let Some(d) = detail(ctx) {
                        send(Command::ShowInUninstall { id: d.id });
                    }
                })
            },
        ))
        .child(btn(ctx, "Show in Explorer", false, move || {
            if let Some(d) = detail(ctx) {
                send(Command::ShowInExplorer { id: d.id });
            }
        }));
    scroll_pane(
        ctx,
        move || detail(ctx).map(|d| d.name).unwrap_or_default(),
        body,
    )
}

// ---------- the page ----------

pub fn list_page(ctx: Ctx) -> View {
    let table = view()
        .flex_1()
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(table_head(ctx))
        .child(
            list(move || len(ctx), move |at| line_row(ctx, at))
                // identities: a sort moves a line's cell instead of rewriting it
                .keys(move || {
                    read(ctx.snap, Vec::new(), |s| {
                        s.list.as_ref().map_or_else(Vec::new, |l| {
                            l.lines.iter().map(|l| id_of(l).to_owned()).collect()
                        })
                    })
                })
                .element_ref(&ctx.list)
                .on_scroll(super::ui::list_scrolled(ctx))
                .estimated_item_size(gy(42.0, 1.0))
                .flex_1(),
        )
        .child(when(
            move || with_list(ctx, false, |l| l.lines.is_empty() && l.empty.is_some()),
            move || {
                view().p(gx(24.0, 2.0)).child(txt(
                    ctx,
                    move || with_list(ctx, String::new(), |l| l.empty.clone().unwrap_or_default()),
                    13.5,
                    |p| p.muted,
                ))
            },
        ));
    let main = view()
        .flex_1()
        .bg(ctx.c(|p| p.bg))
        .child(top_bar(ctx))
        .child(
            view()
                .flex_1()
                .px(gx(20.0, 2.0))
                .pb(gy(14.0, 1.0))
                .child(warnings(ctx, || 0))
                .child(progress(ctx))
                .child(when(
                    move || with_list(ctx, false, |l| l.note.is_some()),
                    move || {
                        view().pb(gy(10.0, 1.0)).child(txt(
                            ctx,
                            move || {
                                with_list(ctx, String::new(), |l| {
                                    l.note.clone().unwrap_or_default()
                                })
                            },
                            13.0,
                            |p| p.caution,
                        ))
                    },
                ))
                .child(when(
                    move || with_list(ctx, false, |l| !l.tabs.is_empty()),
                    move || tabs(ctx),
                ))
                .child(stats(ctx))
                .child(when(
                    move || with_list(ctx, false, |l| !l.graph.is_empty()),
                    move || super::explorer::graph_view(ctx, Some(bars)),
                ))
                .child(table),
        );
    view()
        .flex_1()
        .flex_row()
        .child(main)
        .child(when(move || shown(ctx), move || inspector(ctx)))
}
