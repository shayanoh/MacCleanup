//! The app: a sidebar and the page, drawn by nsh in a terminal or a window
//! from the same `bridge::Snapshot` the old web page read. Nothing here
//! decides what may be marked or deleted; that stays in `crate::session`.

use std::time::{Duration, Instant};

use crate::bridge::{Command, PageName};
use nsh_core::desktop::{QuitRequestOptions, WindowAttributes};
use nsh_core::element::desktop::{
    on_quit_request, quit, set_quit_request_options, window as app_window,
};
use nsh_core::element::{LayoutAnimation, LayoutCurve, LayoutTransition};
use nsh_core::prelude::*;

use super::session::{request_quit, send, should_quit, step};
use super::theme::Theme;
use super::ui::*;

/// The web page's folder motion: 600 ms on `cubic-bezier(0.45, 0, 0.25, 1)`.
/// Boxes with the same key (a sub-folder before, a top-level box after, or the
/// reverse) glide and resize; the others fade in or out.
fn between_folders() -> LayoutAnimation {
    let t = || LayoutTransition::new(LayoutCurve::bezier(0.45, 0.0, 0.25, 1.0), 600.0);
    LayoutAnimation {
        create: Some(t()),
        update: Some(t()),
        delete: Some(t()),
    }
}

/// The tray comes in or goes away: the page above glides to its new height,
/// the tray fades in (it also slides up, see `dialogs::tray`) or out.
fn tray_toggle() -> LayoutAnimation {
    let t = || LayoutTransition::new(LayoutCurve::bezier(0.2, 0.0, 0.0, 1.0), 320.0);
    LayoutAnimation {
        create: Some(t()),
        update: Some(t()),
        delete: Some(t()),
    }
}

/// Sizes still arriving during a scan: boxes glide to them.
fn while_scanning() -> LayoutAnimation {
    let t = || LayoutTransition::new(LayoutCurve::EaseOut, 400.0);
    LayoutAnimation {
        create: Some(t()),
        update: Some(t()),
        delete: Some(t()),
    }
}

fn nav_item(
    ctx: Ctx,
    index: usize,
    title: &'static str,
    page: Option<(PageName, &'static str)>,
) -> View {
    let under_cursor = move || ctx.menu_focus.get() && ctx.menu_cursor.get() == index;
    let active = move || page.is_some_and(|(_, name)| read(ctx.snap, false, |s| s.screen == name));
    view()
        .flex_row()
        .items_center()
        .h(gy(32.0, 1.0))
        .px(gx(10.0, 1.0))
        .rounded(px(if is_terminal() { 0.0 } else { 8.0 }))
        .bg(move || {
            if is_terminal() {
                // one highlight: the cursor while the menu has the keys, else the open page
                if under_cursor() || (!ctx.menu_focus.get() && active()) {
                    ctx.a(|p| p.accent, ctx.pal().accent_soft_alpha)()
                } else {
                    tint(0, 0)
                }
            } else if active() {
                ctx.a(|p| p.accent, ctx.pal().accent_soft_alpha)()
            } else if under_cursor() {
                ctx.c(|p| p.hover)()
            } else {
                tint(0, 0)
            }
        })
        .focusable(false)
        .on_press(move || {
            // a click on the menu gives the keys to the page it opens
            ctx.menu_cursor.set(index);
            ctx.menu_focus.set(false);
            if let Some((page, _)) = page {
                send(Command::Show { page });
            }
        })
        .child(view().mr(gx(10.0, 1.0)).child(super::icons::icon(
            ctx,
            super::icons::Icon::nav(index),
            16.0,
            move |p| {
                if active() || page.is_some() {
                    p.text
                } else {
                    p.faint
                }
            },
        )))
        .child(
            view().flex_1().min_w(px(0.0)).child(
                txt(ctx, move || title.to_owned(), 13.5, |p| p.muted)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || {
                        if active() || page.is_some() {
                            ctx.c(|p| p.text)()
                        } else {
                            ctx.c(|p| p.faint)()
                        }
                    })
                    .truncate(),
            ),
        )
        .child(when(
            move || {
                matches!(page, Some((PageName::Tobedeleted, _)))
                    && read(ctx.snap, false, |s| s.gauge.pending > 0)
            },
            move || {
                txt(
                    ctx,
                    move || {
                        read(ctx.snap, String::new(), |s| {
                            let n = s.held.items.len();
                            format!(
                                "{}{}",
                                if n > 0 {
                                    format!("{n} · ")
                                } else {
                                    String::new()
                                },
                                human(s.gauge.pending)
                            )
                        })
                    },
                    12.0,
                    |p| p.faint,
                )
            },
        ))
}

fn nav_group(ctx: Ctx, label: &'static str) -> View {
    view()
        .pt(gy(14.0, 1.0))
        .pb(gy(5.0, 0.0))
        .px(gx(10.0, 1.0))
        .child(
            txt(ctx, move || label.to_owned(), 12.0, |p| p.faint).font_weight(FontWeight::SEMIBOLD),
        )
}

/// `.gauge`: free space, the bar and what cleaning would add.
fn gauge(ctx: Ctx) -> View {
    let part = move |f: fn(&crate::bridge::Snapshot) -> u64| {
        move || relative(read(ctx.snap, 0.0, |s| fraction(f(s), s.gauge.total)))
    };
    view()
        .mx(gx(4.0, 0.0))
        .mt(gy(10.0, 1.0))
        .p(gx(12.0, 1.0))
        .gap(px(2.0))
        .rounded(px(if is_terminal() { 0.0 } else { 12.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .child(
            view()
                .flex_row()
                .items_baseline()
                .gap(px(3.0))
                .child(
                    display(txt(
                        ctx,
                        move || read(ctx.snap, String::new(), |s| human(s.gauge.free_now)),
                        24.0,
                        |p| p.text,
                    ))
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .child(txt(ctx, || "free".to_owned(), 13.0, |p| p.muted)),
        )
        .child(txt(
            ctx,
            move || {
                read(ctx.snap, String::new(), |s| {
                    format!("{} free at start", human(s.gauge.free_start))
                })
            },
            12.0,
            |p| p.muted,
        ))
        .child(txt(
            ctx,
            move || {
                read(ctx.snap, String::new(), |s| {
                    format!(
                        "of {}, {} waiting in “To Be Deleted”",
                        human(s.gauge.total),
                        human(s.gauge.pending)
                    )
                })
            },
            12.0,
            |p| p.muted,
        ))
        .child(
            view()
                .flex_row()
                .mt(gy(9.0, 0.0))
                .h(gy(8.0, 1.0))
                .rounded(px(if is_terminal() { 0.0 } else { 99.0 }))
                .overflow_hidden()
                .bg(ctx.c(|p| p.raise))
                .child(
                    view()
                        .h_full()
                        .w(part(|s| {
                            s.gauge
                                .total
                                .saturating_sub(s.gauge.free_now)
                                .saturating_sub(s.gauge.pending)
                        }))
                        .bg(move || {
                            let p = ctx.pal();
                            rgb(super::theme::mix(p.accent, p.panel, 70))
                        }),
                )
                .child(
                    view()
                        .h_full()
                        .w(part(|s| s.gauge.pending))
                        .bg(ctx.c(|p| p.caution)),
                )
                .child(
                    view()
                        .h_full()
                        .w(part(|s| {
                            if s.tray.marked > 0 {
                                s.tray.frees.unwrap_or(0)
                            } else {
                                0
                            }
                        }))
                        .bg(ctx.c(|p| p.safe)),
                ),
        )
        .child(
            view()
                .flex_row()
                .justify_between()
                .mt(gy(8.0, 0.0))
                .child(txt(
                    ctx,
                    move || {
                        read(ctx.snap, String::new(), |s| {
                            if s.tray.marked > 0 {
                                "If cleaned".to_owned()
                            } else {
                                "Nothing marked".to_owned()
                            }
                        })
                    },
                    12.0,
                    |p| p.muted,
                ))
                .child(txt(
                    ctx,
                    move || {
                        read(ctx.snap, String::new(), |s| {
                            if s.tray.marked > 0 {
                                format!("+{}", maybe(s.tray.frees))
                            } else {
                                String::new()
                            }
                        })
                    },
                    12.0,
                    |p| p.safe,
                )),
        )
}

fn sidebar(ctx: Ctx) -> View {
    view()
        .w(gx(224.0, 28.0))
        .px(gx(10.0, 1.0))
        .pb(gy(12.0, 0.0))
        .bg(ctx.c(|p| p.side))
        .border_r(px(1.0))
        .border_r_color(ctx.c(|p| p.line_soft))
        // the window's traffic lights sit in the first 52 points
        .child(view().h(gy(52.0, 1.0)))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .px(gx(10.0, 1.0))
                .pb(gy(14.0, 0.0))
                // the app's own icon (the window sets it; a terminal has none)
                .child(when(
                    || ICON_URL.get().is_some(),
                    || {
                        image(ICON_URL.get().cloned().unwrap_or_default())
                            .w(px(20.0))
                            .h(px(20.0))
                            .rounded(px(5.0))
                    },
                ))
                .child(
                    display(txt(ctx, || "MacCleanup".to_owned(), 17.0, |p| p.text))
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(nav_group(ctx, "Browse"))
        .child(nav_item(ctx, 0, "Home", Some((PageName::Home, "home"))))
        .child(nav_item(
            ctx,
            1,
            "Explorer",
            Some((PageName::Explorer, "explorer")),
        ))
        .child(nav_group(ctx, "Clean up"))
        .child(nav_item(
            ctx,
            2,
            "Leftovers",
            Some((PageName::Leftovers, "leftovers")),
        ))
        .child(nav_item(
            ctx,
            3,
            "Uninstall",
            Some((PageName::Uninstall, "uninstall")),
        ))
        .child(nav_item(
            ctx,
            4,
            "Caches & Projects",
            Some((PageName::Caches, "caches")),
        ))
        .child(nav_item(
            ctx,
            5,
            "Docker",
            Some((PageName::Docker, "docker")),
        ))
        .child(nav_item(
            ctx,
            6,
            "Time Machine",
            Some((PageName::TimeMachine, "time_machine")),
        ))
        .child(nav_item(
            ctx,
            7,
            "Runtimes",
            Some((PageName::Runtimes, "runtimes")),
        ))
        .child(nav_item(
            ctx,
            8,
            "Duplicates",
            Some((PageName::Duplicates, "duplicates")),
        ))
        .child(nav_group(ctx, "Kept for now"))
        .child(nav_item(
            ctx,
            9,
            "To Be Deleted",
            Some((PageName::Tobedeleted, "tobedeleted")),
        ))
        .child(view().flex_1())
        .child(gauge(ctx))
        .child(view().mx(gx(4.0, 0.0)).mt(gy(10.0, 1.0)).child(seg(
            ctx,
            true,
            &["Night", "Day"],
            move |i| (ctx.theme.get() == Theme::Night) == (i == 0),
            move |i| {
                let theme = if i == 0 { Theme::Night } else { Theme::Day };
                ctx.theme.set(theme);
                super::theme::save(theme);
            },
        )))
}

/// Closing the window never closes it: the session says when to quit.
fn no_close() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    attributes
}

/// The app's root: the sidebar and the page, fed by the session every 50 ms
/// (its own poll step). Per tick it does the least it can: rows replace the
/// old ones only when they differ, and the treemap is laid out again at most
/// twice a second while a scan keeps changing it.
#[component]
pub fn App() -> impl IntoElement {
    let ctx = Ctx {
        snap: signal(None),
        rows: signal(Vec::new()),
        tiles: signal(Vec::new()),
        map_size: signal((0.0, 0.0)),
        sel: signal(None),
        theme: signal(super::theme::load()),
        cursor: signal(0),
        filter: signal(String::new()),
        graph: signal(0),
        map_h: signal(if is_terminal() { 18.0 * CELL_H } else { 292.0 }),
        list: element_ref(),
        filter_box: element_ref(),
        menu_focus: signal(false),
        menu_cursor: signal(0),
        hover: signal(None),
        toast: signal(None),
        asking: signal(None),
        dialog_focus: signal(0),
        finish_ms: signal(0.0),
        details: signal(true),
        filter_editing: signal(false),
        confetti: signal(Vec::new()),
        clock: signal(0),
        grow: signal(0.0),
        grow_of: signal(""),
        ask_focus: signal(0),
        ask_grow: signal(0.0),
        detail_scroll: element_ref(),
        detail_y: signal(0.0),
        detail_view_h: signal(0.0),
        list_at_end: signal(false),
        detail_content_h: signal(0.0),
        review_scroll: element_ref(),
        review_y: signal(0.0),
        review_view_h: signal(0.0),
        review_content_h: signal(0.0),
    };
    if !is_terminal() {
        super::fonts::register();
    }
    super::keys::bind_all(ctx);
    if is_terminal() {
        // The terminal's own box motion: a frame about 30 times a second.
        set_interval(Duration::from_millis(33), move || {
            super::explorer::tick(ctx)
        });
    }
    if is_terminal() {
        // A dialog grows in over GROW_MS (the old app's seven 50 ms ticks), each
        // kind of dialog on its own; with no dialog the next one starts from 0.
        let growing = stored(None::<(&'static str, Instant)>);
        let last_kind = stored("");
        set_interval(Duration::from_millis(33), move || {
            let kind = super::dialogs::layer(super::dialogs::kind(ctx));
            if last_kind.with(|k| *k != kind) {
                log::debug!("dialog: {:?} -> {kind:?}", last_kind.with(|k| *k));
                last_kind.with(|k| *k = kind);
            }
            let at = if kind.is_empty() {
                growing.with(|g| *g = None);
                0.0
            } else {
                let started = growing.with(|g| match g {
                    Some((k, t)) if *k == kind => *t,
                    _ => {
                        let now = Instant::now();
                        *g = Some((kind, now));
                        now
                    }
                });
                if read(ctx.snap, true, |s| s.animate) {
                    super::dialogs::ease_out(
                        started.elapsed().as_secs_f32() * 1000.0 / super::dialogs::GROW_MS,
                    )
                } else {
                    1.0
                }
            };
            if ctx.grow_of.get_untracked() != kind {
                ctx.grow_of.set(kind);
            }
            if ctx.grow.get_untracked() != at {
                ctx.grow.set(at);
            }
        });
        // the question over a dialog grows in on its own clock
        let asked = stored(None::<Instant>);
        set_interval(Duration::from_millis(33), move || {
            let at = if ctx.asking.with(Option::is_none) {
                asked.with(|a| *a = None);
                0.0
            } else {
                let started = asked.with(|a| *a.get_or_insert_with(Instant::now));
                if read(ctx.snap, true, |s| s.animate) {
                    super::dialogs::ease_out(
                        started.elapsed().as_secs_f32() * 1000.0 / super::dialogs::GROW_MS,
                    )
                } else {
                    1.0
                }
            };
            if ctx.ask_grow.get_untracked() != at {
                ctx.ask_grow.set(at);
            }
        });
    }
    // The spinners and bars: one clock, only while something is busy.
    set_interval(Duration::from_millis(100), move || {
        if read(ctx.snap, false, super::progress::busy) {
            ctx.clock.update(|c| *c = c.wrapping_add(1));
        }
    });
    // The finish dialog's count-up and confetti: a frame about 30 times a second
    // while that dialog is open, nothing otherwise.
    let finish_since = stored(None::<Instant>);
    let confetti_since = stored(None::<Instant>);
    set_interval(Duration::from_millis(33), move || {
        if super::dialogs::kind(ctx) != "finish" {
            confetti_since.with(|s| *s = None);
            if finish_since.with(|s| s.take()).is_some() {
                ctx.finish_ms.set(0.0);
                ctx.confetti.set(Vec::new());
            }
            return;
        }
        let ms = finish_since
            .with(|s| s.get_or_insert_with(Instant::now).elapsed().as_secs_f32() * 1000.0);
        let animate = read(ctx.snap, true, |s| s.animate);
        if !animate {
            // `--no-animation`: the final figure at once, no confetti
            ctx.finish_ms.set(f32::MAX);
            return;
        }
        let freed = super::dialogs::finish_freed(ctx);
        ctx.finish_ms.set(ms.min(super::confetti::COUNT_MS));
        // The space is often released a moment after the delete: the confetti
        // starts when something is first freed, as the web page's does.
        let fall = if freed > 0 {
            confetti_since
                .with(|s| s.get_or_insert_with(Instant::now).elapsed().as_secs_f32() * 1000.0)
        } else {
            0.0
        };
        let pieces = if freed == 0 {
            Vec::new()
        } else if is_terminal() {
            super::confetti::terminal_pieces(fall, 76, 18)
        } else {
            super::confetti::window_pieces(fall, 560.0, 380.0)
        };
        if ctx.confetti.with(|old| *old != pieces) {
            ctx.confetti.set(pieces);
        }
    });
    let last_layout = stored(Instant::now());
    let layout_due = stored(false);
    let revealed = stored(0u64);
    set_interval(Duration::from_millis(50), move || {
        super::quit::beat();
        // The session agreed to quit (nothing running, nothing held, or the
        // second ask): end the app, whichever front end this is.
        if should_quit() {
            quit();
            return;
        }
        let Some(mut next) = step() else { return };
        let rows = std::mem::take(&mut next.explorer.rows);
        let (was_explorer, old_path, tray_was, old_screen) = ctx.snap.with(|o| {
            o.as_ref().map_or((false, String::new(), false, ""), |o| {
                (
                    o.screen == "explorer",
                    o.explorer.path.clone(),
                    o.tray.marked > 0,
                    o.screen,
                )
            })
        });
        // A new page's list has not reported yet: do not trust the last one's.
        if old_screen != next.screen {
            ctx.list_at_end.set(false);
        }
        let tray_toggles = next.animate && tray_was != (next.tray.marked > 0);
        if tray_toggles && ctx.list_at_end.get_untracked() {
            // The tray takes room from the list (or gives it back): a list
            // that showed its last row still does once the move is over.
            set_timeout(Duration::from_millis(340), move || {
                ctx.list.scroll_to_end(false);
            });
        }
        let on_explorer = next.screen == "explorer";
        let focus = next.explorer.focus.clone().filter(|_| on_explorer);
        let line = next.list.as_ref().and_then(|l| l.focus.clone());
        let path_changed = was_explorer && on_explorer && old_path != next.explorer.path;
        // The session drops its filter when the folder changes; the box shows the same.
        if old_path != next.explorer.path && ctx.filter.with(|f| !f.is_empty()) {
            ctx.filter.set(String::new());
        }
        let rows_changed = ctx.rows.with(|old| *old != rows);
        let scanning = next.explorer.scanning;
        if path_changed {
            ctx.sel.set(None);
        }
        if rows_changed {
            ctx.rows.set(rows);
            layout_due.with(|d| *d = true);
        }
        let waited = last_layout.with(|t| t.elapsed()) >= Duration::from_millis(500);
        if on_explorer && (path_changed || (layout_due.with(|d| *d) && (!scanning || waited))) {
            // Decided here and set just before the commit that moves the boxes.
            if path_changed {
                animate_layout(between_folders());
            } else if scanning {
                animate_layout(while_scanning());
            } else if tray_toggles {
                animate_layout(tray_toggle());
            }
            ctx.snap.set(Some(next));
            super::explorer::relayout(
                ctx,
                if path_changed {
                    Some(600.0)
                } else if scanning {
                    Some(400.0)
                } else {
                    None
                },
            );
            last_layout.with(|t| *t = Instant::now());
            layout_due.with(|d| *d = false);
        } else {
            let on_list =
                super::list::is_list(next.screen) || next.docker.is_some() || next.browse.is_some();
            if tray_toggles {
                animate_layout(tray_toggle());
            }
            ctx.snap.set(Some(next));
            if on_list {
                // equal boxes notify nobody, so a quiet snapshot redraws nothing
                super::explorer::relayout(ctx, None);
            }
        }
        if let Some(f) = focus {
            revealed.with(|done| {
                let keys = |ctx: Ctx| ctx.rows.with(|r| r.iter().map(|r| r.key.clone()).collect());
                super::explorer::reveal(ctx, (&f.key, f.seq), done, keys, super::keys::go_to);
            });
        }
        if let Some(f) = line {
            revealed.with(|done| {
                let (keys, go) = (super::list::line_ids, super::list::go_to);
                if *done != f.seq {
                    ctx.filter.set(String::new()); // the bridge dropped it
                }
                super::explorer::reveal(ctx, (&f.key, f.seq), done, keys, go);
            });
        }
    });

    // The page (and its details pane) and the tray under them share a column:
    // the tray takes its own height, the page keeps the rest.
    let body = move |ctx: Ctx| {
        view()
            .flex_1()
            .flex_row()
            .min_h(px(0.0))
            .child(when(
                move || read(ctx.snap, true, |s| s.screen == "home"),
                move || super::home::home(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| s.screen == "explorer"),
                move || super::explorer::explorer(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| super::list::is_list(s.screen)),
                move || super::list::list_page(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| s.browse.is_some()),
                move || super::browse::page(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| s.docker.is_some()),
                move || super::docker::page(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| s.screen == "time_machine"),
                move || super::timemachine::page(ctx),
            ))
            .child(when(
                move || super::inspector::shown(ctx),
                move || super::inspector::inspector(ctx),
            ))
            .child(when(
                move || read(ctx.snap, false, |s| s.screen == "tobedeleted"),
                move || super::held::held(ctx),
            ))
    };
    let panes = move |ctx: Ctx| {
        view()
            .flex_1()
            .flex_row()
            .bg(ctx.c(|p| p.bg))
            .child(sidebar(ctx))
            .child(
                view()
                    .flex_1()
                    .flex_col()
                    .min_h(px(0.0))
                    .child(body(ctx))
                    .child(when(
                        move || read(ctx.snap, false, |s| s.tray.marked > 0),
                        move || super::dialogs::tray(ctx),
                    )),
            )
            .child(when(
                move || super::dialogs::open(ctx),
                move || super::dialogs::overlay(ctx),
            ))
            .child(when(
                move || {
                    !is_terminal()
                        && (ctx.toast.with(Option::is_some)
                            || read(ctx.snap, false, |s| s.notice.is_some()))
                },
                move || {
                    view()
                        .absolute()
                        .bottom(gy(20.0, 1.0))
                        .left(gx(250.0, 30.0))
                        .px(gx(14.0, 1.0))
                        .py(gy(8.0, 0.0))
                        .rounded(px(if is_terminal() { 0.0 } else { 10.0 }))
                        .bg(ctx.c(|p| p.raise))
                        .border_1()
                        .border_color(ctx.c(|p| p.line))
                        .child(txt(
                            ctx,
                            move || {
                                ctx.toast
                                    .get()
                                    .or_else(|| read(ctx.snap, None, |s| s.notice.clone()))
                                    .unwrap_or_default()
                            },
                            13.0,
                            |p| p.text,
                        ))
                },
            ))
    };
    let content = move || {
        view()
            .flex_1()
            .bg(ctx.c(|p| p.bg))
            .child(panes(ctx))
            .child(when(is_terminal, move || super::footer::footer(ctx)))
    };
    // Every way out asks the session (it may defer or warn): the close
    // button, Cmd+Q and the Dock's Quit. It never closes the window itself.
    on_quit_request(request_quit);
    set_quit_request_options(QuitRequestOptions::default().system(true));
    app_window()
        .id("main")
        .attributes(no_close())
        .on_close_press(|_| request_quit())
        .content(content)
}
