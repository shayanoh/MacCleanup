//! The Docker page, from `gui-web/src/Docker.svelte` and
//! `DockerInspector.svelte`: the VM-disk strip, the three parts (images,
//! volumes, build cache), a graph, and foldable lines with sizes, what deleting
//! frees, last use and age. Which things may be marked, and what Docker would
//! refuse, is the session's; this file shows its lines and sends ids back.

use nsh_core::prelude::*;

use super::icons::{Icon, icon};
use super::list::{Check, checkbox};
use super::session::send;
use super::ui::*;
use crate::bridge::{
    Command, DockerBandView, DockerDetailView, DockerLineView, DockerPageView, FreesView, SortKey,
    StripView,
};

fn with_d<T>(ctx: Ctx, default: T, f: impl Fn(&DockerPageView) -> T) -> T {
    ctx.snap
        .with(|s| s.as_ref().and_then(|s| s.docker.as_ref()).map(&f))
        .unwrap_or(default)
}

#[derive(Clone, PartialEq)]
enum Entry {
    Strip(StripView),
    Band(DockerBandView),
    Line(DockerLineView),
}

impl Entry {
    fn id(&self) -> &str {
        match self {
            Entry::Strip(s) => &s.id,
            Entry::Band(b) => &b.id,
            Entry::Line(l) => &l.id,
        }
    }
}

/// The strip is pinned above the list but the cursor starts on it.
fn offset(ctx: Ctx) -> usize {
    with_d(ctx, 0, |d| usize::from(d.strip.is_some()))
}

fn list_len(ctx: Ctx) -> usize {
    with_d(ctx, 0, |d| usize::from(d.band.is_some()) + d.lines.len())
}

/// How many lines the keyboard moves through.
pub fn len(ctx: Ctx) -> usize {
    offset(ctx) + list_len(ctx)
}

/// The entry the cursor index `at` stands for.
fn entry_at(ctx: Ctx, at: usize) -> Option<Entry> {
    with_d(ctx, None, |d| {
        let at = match (&d.strip, at) {
            (Some(s), 0) => return Some(Entry::Strip(s.clone())),
            (Some(_), n) => n - 1,
            (None, n) => n,
        };
        match (&d.band, at) {
            (Some(b), 0) => Some(Entry::Band(b.clone())),
            (Some(_), n) => d.lines.get(n - 1).cloned().map(Entry::Line),
            (None, n) => d.lines.get(n).cloned().map(Entry::Line),
        }
    })
}

fn inspect(ctx: Ctx, id: Option<String>) {
    ctx.sel.set(id.clone());
    send(Command::Inspect { id });
}

/// The cursor goes to `to` (clamped), the details follow and the list scrolls.
pub fn go_to(ctx: Ctx, to: usize) {
    let n = len(ctx);
    if n == 0 {
        return;
    }
    let to = to.min(n - 1);
    ctx.cursor.set(to);
    if let Some(e) = entry_at(ctx, to) {
        inspect(ctx, Some(e.id().to_owned()));
    }
    ctx.list.scroll_to_index(
        to.saturating_sub(offset(ctx)) as u32,
        percentage(0.5),
        px(0.0),
        false,
    );
}

/// A click: the cursor goes there and a second click on it hides the details.
fn select(ctx: Ctx, at: usize) {
    ctx.menu_focus.set(false);
    ctx.cursor.set(at);
    if let Some(e) = entry_at(ctx, at) {
        let same = ctx.sel.with(|s| s.as_deref() == Some(e.id()));
        inspect(ctx, (!same).then(|| e.id().to_owned()));
    }
}

fn mark(id: &str) {
    send(Command::ToggleMark {
        page: "docker".into(),
        id: id.to_owned(),
    });
}

/// `space`.
pub fn mark_cursor(ctx: Ctx) {
    if let Some(e) = entry_at(ctx, ctx.cursor.get_untracked()) {
        mark(e.id());
    }
}

fn look(id: &str) {
    send(Command::LookInside { id: id.to_owned() });
}

/// `b`: list the files of the image or volume under the cursor.
pub fn look_cursor(ctx: Ctx) {
    if let Some(Entry::Line(l)) = entry_at(ctx, ctx.cursor.get_untracked())
        && l.can_look
    {
        look(&l.id);
    }
}

/// `h` / `l`: fold or open; `h` on a line that cannot fold goes up to its parent.
pub fn fold_cursor(ctx: Ctx, open: bool) {
    let at = ctx.cursor.get_untracked();
    let Some(Entry::Line(l)) = entry_at(ctx, at) else {
        return;
    };
    match l.open {
        Some(now) if now != open => send(Command::SetFold { id: l.id, open }),
        Some(_) if open => go_to(ctx, at + 1),
        _ if !open => {
            let parent = (0..at).rev().find(|i| {
                matches!(entry_at(ctx, *i), Some(Entry::Line(p)) if p.depth < l.depth)
                    || matches!(entry_at(ctx, *i), Some(Entry::Band(_)))
            });
            if let Some(p) = parent {
                go_to(ctx, p);
            }
        }
        _ => {}
    }
}

/// `Enter`: look inside what can be looked into, else fold or open.
pub fn enter_cursor(ctx: Ctx) {
    match entry_at(ctx, ctx.cursor.get_untracked()) {
        Some(Entry::Line(l)) if l.can_look => look(&l.id),
        Some(Entry::Line(l)) => {
            if let Some(open) = l.open {
                send(Command::SetFold {
                    id: l.id,
                    open: !open,
                });
            }
        }
        Some(Entry::Strip(_)) => select(ctx, 0),
        _ => {}
    }
}

/// `,` / `.`: the previous / next part.
pub fn step_tab(ctx: Ctx, delta: isize) {
    let (keys, now) = with_d(ctx, (Vec::new(), ""), |d| {
        (d.tabs.iter().map(|t| t.key).collect::<Vec<_>>(), d.tab)
    });
    let Some(at) = keys.iter().position(|k| *k == now) else {
        return;
    };
    let to = (at as isize + delta).clamp(0, keys.len() as isize - 1) as usize;
    if to != at {
        send(Command::SetTab {
            tab: keys[to].to_owned(),
        });
    }
}

/// `m`: mark (or unmark) the containers the item under the cursor needs.
pub fn mark_needed(ctx: Ctx) {
    let Some(e) = entry_at(ctx, ctx.cursor.get_untracked()) else {
        return;
    };
    let needed = with_d(ctx, None, |d| d.detail.as_ref().and_then(|x| x.needed));
    if let Some(needed) = needed {
        send(Command::MarkNeeded {
            id: e.id().to_owned(),
            marked: !needed,
        });
    }
}

fn frees_text(f: FreesView) -> String {
    match f {
        FreesView::None => "-".into(),
        FreesView::Shared => "shared".into(),
        FreesView::Exact { bytes } => human(bytes),
        FreesView::AtMost { bytes } => format!("\u{2264} {}", human(bytes)),
    }
}

// ---------- the parts of the page ----------

fn top_bar(ctx: Ctx) -> View {
    let graph = ctx.graph;
    view()
        .flex_row()
        .items_center()
        .gap(gx(10.0, 1.0))
        .h(gy(52.0, 2.0))
        .px(gx(20.0, 2.0))
        .child(view().flex_1().child(
            txt(ctx, || "Docker".to_owned(), 17.0, |p| p.text).font_weight(FontWeight::SEMIBOLD),
        ))
        .child(btn(ctx, "Rescan", false, || {
            send(Command::Rescan { all: true })
        }))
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

fn messages(ctx: Ctx) -> View {
    view()
        .child(when(
            move || with_d(ctx, false, |d| d.status.error.is_some()),
            move || {
                warn_bar(
                    ctx,
                    Box::new(move || {
                        with_d(ctx, String::new(), |d| {
                            d.status.error.clone().unwrap_or_default()
                        })
                    }),
                )
            },
        ))
        .child(when(
            move || with_d(ctx, false, |d| d.status.warning.is_some()),
            move || {
                warn_bar(
                    ctx,
                    Box::new(move || {
                        with_d(ctx, String::new(), |d| {
                            d.status.warning.clone().unwrap_or_default()
                        })
                    }),
                )
            },
        ))
}

fn strip(ctx: Ctx) -> View {
    let get = move |f: fn(&StripView) -> String| {
        with_d(ctx, String::new(), |d| {
            d.strip.as_ref().map_or_else(String::new, f)
        })
    };
    let state = move || {
        with_d(ctx, Check::Blank, |d| match &d.strip {
            Some(s) if s.marked => Check::On,
            Some(_) => Check::Off,
            None => Check::Blank,
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap(gx(8.0, 1.0))
        .mb(gy(10.0, 0.0))
        .pr(gx(12.0, 1.0))
        .py(gy(6.0, 0.0))
        .rounded(px(if is_terminal() { 0.0 } else { 12.0 }))
        .bg(move || {
            if !ctx.menu_focus.get() && ctx.cursor.get() == 0 {
                ctx.c(|p| p.hover)()
            } else {
                ctx.c(|p| p.panel)()
            }
        })
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .focusable(false)
        .on_press(move || select(ctx, 0))
        .child(checkbox(ctx, state, move || {
            if let Some(s) = with_d(ctx, None, |d| d.strip.clone()) {
                mark(&s.id);
            }
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    txt(ctx, || "Shrink VM disk".to_owned(), 14.0, |p| p.text)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(txt(ctx, move || get(|s| s.text.clone()), 12.5, |p| p.muted))
                .child(when(
                    move || {
                        with_d(ctx, false, |d| {
                            d.strip.as_ref().is_some_and(|s| s.marked && s.auto)
                        })
                    },
                    move || {
                        txt(
                            ctx,
                            || "Marked with your removals".to_owned(),
                            12.5,
                            |p| p.accent,
                        )
                    },
                )),
        )
        .child(txt(
            ctx,
            move || {
                with_d(ctx, String::new(), |d| {
                    d.strip
                        .as_ref()
                        .map_or_else(String::new, |s| format!("\u{2264} {}", human(s.up_to)))
                })
            },
            13.5,
            |p| p.text,
        ))
}

fn tabs(ctx: Ctx) -> View {
    tab_strip(
        ctx,
        each(
            move || with_d(ctx, Vec::new(), |d| d.tabs.clone()),
            |t: &crate::bridge::DockerTabView| t.key,
            move |t, _| {
                let key = move || t.get().key;
                tab_cell(
                    ctx,
                    move || with_d(ctx, false, |d| d.tab == key()),
                    move || t.get().title.to_owned(),
                    move || {
                        let t = t.get();
                        format!(
                            "{} {} \u{b7} {}",
                            t.items,
                            if t.items == 1 { "item" } else { "items" },
                            human(t.size)
                        )
                    },
                    move || {
                        let m = t.get().marked;
                        if m > 0 {
                            format!(" {m} marked")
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
    let t = move |f: fn(&crate::bridge::DockerTotalsView) -> String| {
        with_d(ctx, String::new(), |d| {
            d.status.totals.as_ref().map_or_else(String::new, f)
        })
    };
    view()
        .flex_row()
        .items_baseline()
        .gap(gx(24.0, 3.0))
        .pb(gy(12.0, 0.0))
        .child(when(
            move || with_d(ctx, false, |d| d.status.totals.is_some()),
            move || {
                view()
                    .flex_row()
                    .items_baseline()
                    .gap(gx(24.0, 3.0))
                    .child(stat(ctx, "images", move || t(|x| x.images.to_string())))
                    .child(stat(ctx, "volumes", move || t(|x| x.volumes.to_string())))
                    .child(stat(ctx, "cache records", move || {
                        t(|x| x.cache.to_string())
                    }))
                    .child(stat(ctx, "in use inside Docker", move || {
                        t(|x| human(x.in_use))
                    }))
            },
        ))
        .child(super::progress::reading(ctx, move || {
            with_d(ctx, None, |d| d.status.reading.clone())
        }))
}

// ---------- the table ----------

/// Size, Frees, Last used, Created.
const WIDTHS: [(f32, f32); 4] = [(88.0, 10.0), (88.0, 10.0), (104.0, 12.0), (104.0, 12.0)];

fn head_width(w: (f32, f32)) -> Points {
    gx(w.0, if is_terminal() { w.1 - 2.0 } else { w.1 })
}

fn head_cell(ctx: Ctx, label: &'static str, by: SortKey, key: &'static str, w: Points) -> View {
    let sorted = move || with_d(ctx, false, |d| d.sort == key);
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
    view()
        .flex_row()
        .items_center()
        .h(gy(34.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 2.0))
        .child(view().w(gx(34.0, 4.0)))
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
            "Frees",
            SortKey::Frees,
            "frees",
            head_width(WIDTHS[1]),
        ))
        .child(head_cell(
            ctx,
            "Last used",
            SortKey::LastUsed,
            "last_used",
            head_width(WIDTHS[2]),
        ))
        .child(head_cell(
            ctx,
            "Created",
            SortKey::Created,
            "created",
            head_width(WIDTHS[3]),
        ))
        .child(view().w(gx(40.0, 5.0)))
}

fn cell(ctx: Ctx, w: (f32, f32), strong: bool, words: impl Fn() -> String + 'static) -> View {
    view().w(gx(w.0, w.1)).items_end().child(if strong {
        txt(ctx, words, 13.5, |p| p.text).font_weight(FontWeight::SEMIBOLD)
    } else {
        txt(ctx, words, 13.5, |p| p.muted)
    })
}

fn row(ctx: Ctx, at: Position) -> View {
    // read where used: a cell is reused for another line after a re-sort
    let e = computed(move || entry_at(ctx, at.index() + offset(ctx)));
    let cursor = move || at.index() + offset(ctx);
    let line = move |f: &dyn Fn(&DockerLineView) -> String| {
        e.with(|e| match e {
            Some(Entry::Line(l)) => f(l),
            _ => String::new(),
        })
    };
    let is_band = move || e.with(|e| matches!(e, Some(Entry::Band(_))));
    let is_line = move || e.with(|e| matches!(e, Some(Entry::Line(_))));
    let state = move || {
        e.with(|e| match e {
            Some(Entry::Band(b)) if b.marked > 0 && b.marked >= b.count => Check::On,
            Some(Entry::Band(b)) if b.marked > 0 => Check::Part,
            Some(Entry::Band(_)) => Check::Off,
            Some(Entry::Line(l)) if l.kind == "layer" => Check::Blank,
            Some(Entry::Line(l)) if l.marked => Check::On,
            Some(Entry::Line(_)) => Check::Off,
            _ => Check::Blank,
        })
    };
    view()
        .flex_row()
        .items_center()
        .h(gy(42.0, 1.0))
        .pl(gx(8.0, 0.0))
        .pr(gx(14.0, 1.0))
        .border_t(px(1.0))
        .border_t_color(ctx.c(|p| p.line_soft))
        .bg(move || {
            if ctx
                .sel
                .with(|s| e.with(|e| s.as_deref() == e.as_ref().map(Entry::id)))
                || (!ctx.menu_focus.get() && ctx.cursor.get() == cursor())
            {
                ctx.c(|p| p.hover)()
            } else if is_band() {
                ctx.c(|p| p.raise)()
            } else {
                tint(0, 0)
            }
        })
        .style_when(
            move || e.with(|e| matches!(e, Some(Entry::Line(l)) if l.refused)),
            |s| s.opacity(0.55),
        )
        .focusable(false)
        .on_press(move || select(ctx, cursor()))
        .child(checkbox(ctx, state, move || {
            ctx.menu_focus.set(false);
            ctx.cursor.set(cursor());
            if let Some(e) = e.get_untracked() {
                mark(e.id());
            }
        }))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .pr(gx(12.0, 1.0))
                .child(when(is_band, move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap(gx(10.0, 1.0))
                        .child(
                            txt(
                                ctx,
                                move || {
                                    e.with(|e| match e {
                                        Some(Entry::Band(b)) => b.title.to_uppercase(),
                                        _ => String::new(),
                                    })
                                },
                                12.5,
                                |p| p.text,
                            )
                            .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(txt(
                            ctx,
                            move || {
                                e.with(|e| match e {
                                    Some(Entry::Band(b)) => {
                                        let marked = if b.marked > 0 {
                                            format!(
                                                " \u{b7} {} marked, frees {}",
                                                b.marked,
                                                maybe(b.frees)
                                            )
                                        } else {
                                            String::new()
                                        };
                                        format!(
                                            "{} {} \u{b7} {}{marked}",
                                            b.count,
                                            if b.count == 1 { "item" } else { "items" },
                                            human(b.size)
                                        )
                                    }
                                    _ => String::new(),
                                })
                            },
                            12.5,
                            |p| p.muted,
                        ))
                }))
                .child(when(is_line, move || line_name(ctx, e))),
        )
        .child(when(is_line, move || {
            view()
                .flex_row()
                .items_center()
                .child(cell(ctx, WIDTHS[0], true, move || {
                    e.with(|e| match e {
                        Some(Entry::Line(l)) => l.size.map_or_else(|| "-".into(), human),
                        _ => String::new(),
                    })
                }))
                .child(cell(ctx, WIDTHS[1], false, move || {
                    e.with(|e| match e {
                        Some(Entry::Line(l)) => frees_text(l.frees),
                        _ => String::new(),
                    })
                }))
                .child(cell(ctx, WIDTHS[2], false, move || {
                    e.with(|e| match e {
                        Some(Entry::Line(l)) => {
                            format!("{}{}", if l.proxy { "~" } else { "" }, l.last_used)
                        }
                        _ => String::new(),
                    })
                }))
                .child(cell(ctx, WIDTHS[3], false, move || {
                    line(&|l| l.created.clone())
                }))
                .child(
                    view()
                        .w(gx(40.0, 5.0))
                        .items_center()
                        .justify_center()
                        .focusable(false)
                        .on_press(move || select(ctx, cursor()))
                        .child(icon(ctx, Icon::Info, 14.0, |p| p.muted)),
                )
        }))
}

/// The name part of a line: the name row and, in a window, its share of the
/// tab as a bar the length of the name column under it (the web page's `.share`).
fn line_name(ctx: Ctx, e: nsh_core::element::Memo<Option<Entry>>) -> View {
    let share = move || {
        e.with(|e| match e {
            Some(Entry::Line(l)) => l.share,
            _ => None,
        })
    };
    let hue = move |p: &super::theme::Palette| {
        p.safety(e.with(|e| match e {
            Some(Entry::Line(l)) => l.safety,
            _ => "caution",
        }))
    };
    view().child(line_top(ctx, e)).child(when(
        move || !is_terminal() && share().is_some(),
        move || {
            view()
                .h(px(3.0))
                .mt(px(5.0))
                .rounded(px(3.0))
                .bg(ctx.c(|p| p.line_soft))
                .overflow_hidden()
                .child(
                    view()
                        .h_full()
                        .rounded(px(3.0))
                        .w(move || relative(share().unwrap_or(0.0).clamp(0.0, 1.0) as f32))
                        .bg(move || rgb(hue(&ctx.pal()))),
                )
        },
    ))
}

/// The top row of a line: indent, fold button, dot, icon, name, tags.
fn line_top(ctx: Ctx, e: nsh_core::element::Memo<Option<Entry>>) -> View {
    let l = move |f: &dyn Fn(&DockerLineView) -> String| {
        e.with(|e| match e {
            Some(Entry::Line(l)) => f(l),
            _ => String::new(),
        })
    };
    let can_look = move || e.with(|e| matches!(e, Some(Entry::Line(l)) if l.can_look));
    let foldable = move || e.with(|e| matches!(e, Some(Entry::Line(l)) if l.open.is_some()));
    view()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .pl(move || {
            gx(18.0, 2.0)
                * e.with(|e| match e {
                    Some(Entry::Line(l)) => f32::from(l.depth.saturating_sub(1)),
                    _ => 0.0,
                })
        })
        .child(
            view()
                .w(gx(18.0, 2.0))
                .items_center()
                .focusable(false)
                .on_press(move || {
                    if let Some(Entry::Line(l)) = e.get_untracked()
                        && let Some(open) = l.open
                    {
                        send(Command::SetFold {
                            id: l.id,
                            open: !open,
                        });
                    }
                })
                .child(when(foldable, move || {
                    txt(
                        ctx,
                        move || {
                            if e.with(|e| matches!(e, Some(Entry::Line(l)) if l.open == Some(true)))
                            {
                                "\u{25be}".to_owned()
                            } else {
                                "\u{25b8}".to_owned()
                            }
                        },
                        12.0,
                        |p| p.muted,
                    )
                })),
        )
        .child(text(|| "\u{25cf}").text_size(px(9.0)).text_color(move || {
            let s = e.with(|e| match e {
                Some(Entry::Line(l)) => l.safety,
                _ => "caution",
            });
            rgb(ctx.pal().safety(s))
        }))
        .child(
            view()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .focusable(false)
                .on_press(move || {
                    if let Some(Entry::Line(l)) = e.get_untracked() {
                        if l.can_look {
                            look(&l.id);
                        } else {
                            ctx.menu_focus.set(false);
                            inspect(ctx, Some(l.id));
                        }
                    }
                })
                .child(txt(ctx, move || l(&|l| l.name.clone()), 14.0, |p| p.text).truncate()),
        )
        .child(when(can_look, move || {
            icon(ctx, Icon::Open, 12.0, |p| p.muted)
        }))
        // its part of the tab, as the old pages' share bar showed
        .child(when(
            move || {
                is_terminal() && e.with(|e| matches!(e, Some(Entry::Line(l)) if l.share.is_some()))
            },
            move || {
                super::progress::bar(ctx, 6, move || {
                    e.with(|e| match e {
                        Some(Entry::Line(l)) => l.share,
                        _ => None,
                    })
                })
            },
        ))
        .child(txt(
            ctx,
            move || l(&|l| l.tags.join(" \u{b7} ")),
            12.0,
            |p| p.muted,
        ))
}

// ---------- details ----------

fn detail(ctx: Ctx) -> Option<DockerDetailView> {
    with_d(ctx, None, |d| d.detail.clone())
}

pub fn shown(ctx: Ctx) -> bool {
    ctx.details.get() && with_d(ctx, false, |d| d.detail.is_some())
}

fn inspector(ctx: Ctx) -> View {
    let get =
        move |f: fn(&DockerDetailView) -> String| detail(ctx).as_ref().map_or_else(String::new, f);
    let body = view()
        .child(
            txt(ctx, move || get(|d| d.title.clone()), 20.0, |p| p.text)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(view().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(move || {
                    rgb(ctx
                        .pal()
                        .safety(detail(ctx).map_or("caution", |d| d.safety)))
                }))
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
        .child(each(
            move || {
                detail(ctx).map_or_else(Vec::new, |d| {
                    d.lines.into_iter().enumerate().collect::<Vec<_>>()
                })
            },
            |(i, l): &(usize, crate::bridge::TextLineView)| (*i, l.text.clone()),
            move |item, _| {
                let tone = move || item.get().1.tone;
                txt(ctx, move || item.get().1.text.clone(), 12.5, |p| p.muted).text_color(
                    move || {
                        let p = ctx.pal();
                        rgb(match tone() {
                            "warn" | "bad" => p.caution,
                            "heading" | "id" => p.text,
                            _ => p.muted,
                        })
                    },
                )
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.marked || (d.markable && !d.refused)),
            move || {
                btn_dyn(
                    ctx,
                    move || {
                        if detail(ctx).is_some_and(|d| d.marked) {
                            "Unmark".to_owned()
                        } else {
                            "Mark for cleanup".to_owned()
                        }
                    },
                    move || {
                        if let Some(d) = detail(ctx) {
                            mark(&d.id);
                        }
                    },
                )
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.needed.is_some()),
            move || {
                btn_dyn(
                    ctx,
                    move || {
                        if detail(ctx).is_some_and(|d| d.needed == Some(true)) {
                            "Unmark them".to_owned()
                        } else {
                            "Mark the containers it needs".to_owned()
                        }
                    },
                    move || mark_needed(ctx),
                )
            },
        ))
        .child(when(
            move || detail(ctx).is_some_and(|d| d.can_look),
            move || {
                btn(ctx, "Look inside", false, move || {
                    if let Some(d) = detail(ctx) {
                        look(&d.id);
                    }
                })
            },
        ));
    scroll_pane(
        ctx,
        move || detail(ctx).map(|d| d.title).unwrap_or_default(),
        body,
    )
}

// ---------- the page ----------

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
            list(move || list_len(ctx), move |at| row(ctx, at))
                .keys(move || {
                    read(ctx.snap, Vec::new(), |s| {
                        s.docker.as_ref().map_or_else(Vec::new, |d| {
                            d.band
                                .iter()
                                .map(|b| b.id.clone())
                                .chain(d.lines.iter().map(|l| l.id.clone()))
                                .collect()
                        })
                    })
                })
                .element_ref(&ctx.list)
                .on_scroll(super::ui::list_scrolled(ctx))
                .estimated_item_size(gy(42.0, 1.0))
                .flex_1(),
        )
        .child(when(
            move || with_d(ctx, false, |d| d.empty.is_some() || d.more > 0),
            move || {
                view().p(gx(24.0, 2.0)).child(txt(
                    ctx,
                    move || {
                        with_d(ctx, String::new(), |d| match (&d.empty, d.more) {
                            (Some(e), _) => e.clone(),
                            (None, n) => format!("{n} more not shown. Filter to find them."),
                        })
                    },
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
                .child(messages(ctx))
                .child(when(
                    move || with_d(ctx, false, |d| d.strip.is_some()),
                    move || strip(ctx),
                ))
                .child(when(
                    move || with_d(ctx, false, |d| !d.tabs.is_empty()),
                    move || tabs(ctx),
                ))
                .child(stats(ctx))
                .child(when(
                    move || with_d(ctx, false, |d| !d.graph.is_empty()),
                    move || super::explorer::graph_view(ctx, Some(super::list::bars)),
                ))
                .child(table),
        );
    view()
        .flex_1()
        .flex_row()
        .child(main)
        .child(when(move || shown(ctx), move || inspector(ctx)))
}
