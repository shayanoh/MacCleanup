//! THROWAWAY SPIKE: MacCleanup's Home and Explorer drawn by nsh from the same
//! `bridge::Snapshot` the Tauri page reads. Nothing here decides what may be
//! marked or deleted; that stays in `maccleanup::session`.
//!
//! One `App`, three ways to run it: `cargo run` (AppKit window),
//! `nsh run --target tui` (terminal) and `nsh run --target gpui`.

mod explorer;
mod home;
mod session;
mod treemap;
mod ui;

use std::time::Duration;

use maccleanup::bridge::{Command, PageName};
use nsh_core::element::desktop::window as app_window;
use nsh_core::element::{LayoutAnimation, LayoutCurve, LayoutTransition};
use nsh_core::prelude::*;

use crate::session::{error, send, step};
use crate::ui::*;

/// The registry TSX entries and the runners use to find `App`.
#[native_module("maccleanup-nsh/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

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

/// Sizes still arriving during a scan: boxes glide to them.
fn while_scanning() -> LayoutAnimation {
    let t = || LayoutTransition::new(LayoutCurve::EaseOut, 350.0);
    LayoutAnimation {
        create: Some(t()),
        update: Some(t()),
        delete: Some(t()),
    }
}

fn nav_item(
    snap: Snap,
    title: &'static str,
    page: Option<(PageName, &'static str)>,
) -> impl IntoElement {
    let active = move || page.is_some_and(|(_, name)| read(snap, false, |s| s.screen == name));
    view()
        .px_3()
        .py_1()
        .rounded(px(7.0))
        .bg(move || {
            if active() {
                tint(ACCENT, 40)
            } else {
                tint(SIDE, 0)
            }
        })
        .on_press(move || {
            if let Some((page, _)) = page {
                send(Command::Show { page });
            }
        })
        .child(
            text(title)
                .text_size(px(13.0))
                .text_color(rgb(if page.is_some() { TEXT } else { DIM }))
                .truncate(),
        )
}

fn nav_group(label: &'static str) -> impl IntoElement {
    text(label)
        .text_size(px(11.0))
        .text_color(rgb(DIM))
        .mt_3()
        .px_3()
}

fn gauge(snap: Snap) -> impl IntoElement {
    let percent = move |part: fn(u64, u64, u64) -> u64| {
        read(snap, 0.0, |s| {
            let g = &s.gauge;
            fraction(part(g.total, g.free_now, g.pending), g.total)
        })
    };
    view()
        .gap_1()
        .child(
            text(move || {
                read(snap, String::new(), |s| {
                    format!("{} free", human(s.gauge.free_now))
                })
            })
            .text_size(px(18.0))
            .text_color(rgb(TEXT)),
        )
        .child(
            text(move || {
                read(snap, String::new(), |s| {
                    format!("{} free at start", human(s.gauge.free_start))
                })
            })
            .text_size(px(11.0))
            .text_color(rgb(DIM)),
        )
        .child(
            view()
                .flex_row()
                .h(px(7.0))
                .rounded(px(4.0))
                .overflow_hidden()
                .bg(rgb(LINE))
                .child(
                    view()
                        .h_full()
                        .w(move || {
                            relative(percent(|t, f, p| t.saturating_sub(f).saturating_sub(p)))
                        })
                        .bg(rgb(ACCENT)),
                )
                .child(
                    view()
                        .h_full()
                        .w(move || relative(percent(|_, _, p| p)))
                        .bg(rgb(CAUTION)),
                ),
        )
}

fn sidebar(snap: Snap) -> impl IntoElement {
    let planned = |t: &'static str| nav_item(snap, t, None);
    view()
        .w(px(220.0))
        .p_3()
        .gap_1()
        .bg(rgb(SIDE))
        .border_r_1()
        .border_r_color(rgb(LINE))
        .child(
            text("MacCleanup")
                .text_size(px(16.0))
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::BOLD)
                .px_3()
                .py_2(),
        )
        .child(nav_group("Browse"))
        .child(nav_item(snap, "Home", Some((PageName::Home, "home"))))
        .child(nav_item(
            snap,
            "Explorer",
            Some((PageName::Explorer, "explorer")),
        ))
        .child(nav_group("Clean up"))
        .child(planned("Leftovers"))
        .child(planned("Uninstall"))
        .child(planned("Caches & Projects"))
        .child(planned("Docker"))
        .child(planned("Time Machine"))
        .child(planned("Runtimes"))
        .child(nav_group("Kept for now"))
        .child(planned("To Be Deleted"))
        .child(view().flex_1())
        .child(gauge(snap))
}

/// The app's root: the sidebar and the page, fed by the session every 50 ms
/// (its own poll step, as the Tauri shell's snapshot thread does).
#[component]
pub fn App() -> impl IntoElement {
    let snap: Snap = signal(None);
    let selected = signal(None::<String>);
    set_interval(Duration::from_millis(50), move || {
        let Some(next) = step() else { return };
        // Which motion the change of boxes gets: decided from old against new,
        // and set just before the commit it must animate.
        let motion = snap.with(|old| {
            let old = old.as_ref()?;
            if old.screen != "explorer" || next.screen != "explorer" {
                return None;
            }
            if old.explorer.path != next.explorer.path {
                return Some(between_folders());
            }
            let sizes = |s: &maccleanup::bridge::Snapshot| -> Vec<u64> {
                s.explorer.rows.iter().map(|r| r.disk).collect()
            };
            (next.explorer.scanning && sizes(old) != sizes(&next)).then(while_scanning)
        });
        if snap.with(|old| {
            old.as_ref()
                .is_some_and(|o| o.explorer.path != next.explorer.path)
        }) {
            selected.set(None);
        }
        if let Some(motion) = motion {
            animate_layout(motion);
        }
        snap.set(Some(next));
    });

    let content = move || {
        view()
            .flex_1()
            .flex_row()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(sidebar(snap))
            .child(when(
                move || error().is_some(),
                move || {
                    text(move || format!("Could not start: {}", error().unwrap_or_default()))
                        .text_color(rgb(CAUTION))
                        .p_5()
                },
            ))
            .child(when(
                move || read(snap, true, |s| s.screen == "home"),
                move || home::home(snap),
            ))
            .child(when(
                move || read(snap, false, |s| s.screen == "explorer"),
                move || explorer::explorer(snap, selected),
            ))
    };
    app_window().id("main").content(content)
}
