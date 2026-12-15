//! THROWAWAY SPIKE: MacCleanup's Home and Explorer drawn by nsh from the
//! same `bridge::Snapshot` the Tauri page reads. Nothing here decides what
//! may be marked or deleted; that stays in `maccleanup::session`.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use maccleanup::bridge::{Bridge, Command, PageName, Snapshot, SortKey};
use nsh_base::theme;
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

static BRIDGE: OnceLock<Arc<Mutex<Bridge>>> = OnceLock::new();

/// Called once by `main` before the window opens.
pub fn install(bridge: Bridge) {
    if BRIDGE.set(Arc::new(Mutex::new(bridge))).is_err() {
        log::warn!("the bridge was installed twice; the first one stays");
    }
}

fn with_bridge<T>(f: impl FnOnce(&mut Bridge) -> T) -> Option<T> {
    let bridge = BRIDGE.get()?;
    // A poisoned lock means a panic elsewhere; the page then just stops updating.
    let mut guard = bridge.lock().ok()?;
    Some(f(&mut guard))
}

fn send(command: Command) {
    if let Some(Err(e)) = with_bridge(|b| b.handle(command)) {
        log::warn!("command refused: {e:?}");
    }
}

fn size(bytes: u64) -> String {
    maccleanup::fmt::human_size(bytes)
}

fn fraction(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 / whole as f64).clamp(0.0, 1.0) as f32
    }
}

type Snap = Signal<Option<Snapshot>>;

fn read<T>(snap: Snap, default: T, f: impl Fn(&Snapshot) -> T) -> T {
    snap.with(|s| s.as_ref().map_or(default, |s| f(s)))
}

fn tab(label: &'static str, page: PageName, snap: Snap) -> impl IntoElement {
    let name = match page {
        PageName::Home => "home",
        _ => "explorer",
    };
    view()
        .px_3()
        .py_1()
        .rounded(px(6.0))
        .bg(move || {
            if read(snap, false, |s| s.screen == name) {
                theme().primary
            } else {
                theme().background
            }
        })
        .on_press(move || send(Command::Show { page }))
        .child(text(label).text_color(move || {
            if read(snap, false, |s| s.screen == name) {
                theme().primary_foreground
            } else {
                theme().foreground
            }
        }))
}

fn bar(share: impl Fn() -> f32 + 'static) -> impl IntoElement {
    view()
        .h(px(8.0))
        .rounded(px(4.0))
        .bg(move || theme().muted)
        .child(
            view()
                .h(px(8.0))
                .rounded(px(4.0))
                .w(move || relative(share()))
                .bg(move || theme().primary),
        )
}

fn home(snap: Snap) -> impl IntoElement {
    view()
        .flex_1()
        .p_4()
        .gap_3()
        .child(
            text(move || {
                read(snap, String::new(), |s| {
                    s.home.as_ref().map_or(String::new(), |h| {
                        format!(
                            "{} of {} free{}",
                            size(h.free),
                            size(h.total),
                            if h.scanning {
                                format!(" · scanning, {} files", h.files)
                            } else {
                                String::new()
                            }
                        )
                    })
                })
            })
            .text_size(px(20.0)),
        )
        .child(bar(move || {
            read(snap, 0.0, |s| {
                s.home
                    .as_ref()
                    .map_or(0.0, |h| fraction(h.total.saturating_sub(h.free), h.total))
            })
        }))
        .child(text("Biggest folders").text_size(px(15.0)))
        .child(
            list(
                move || read(snap, 0, |s| s.home.as_ref().map_or(0, |h| h.folders.len())),
                move |at| {
                    let i = at.index();
                    let folder = move |f: fn(&maccleanup::bridge::HomeFolderView) -> String| {
                        read(snap, String::new(), |s| {
                            s.home
                                .as_ref()
                                .and_then(|h| h.folders.get(i))
                                .map_or(String::new(), f)
                        })
                    };
                    view()
                        .py_1()
                        .gap_1()
                        .on_press(move || {
                            let id = folder(|f| f.id.clone());
                            if !id.is_empty() {
                                send(Command::OpenFolder { id });
                            }
                        })
                        .child(
                            view()
                                .flex_row()
                                .child(text(move || folder(|f| f.name.clone())).flex_1())
                                .child(text(move || folder(|f| size(f.disk)))),
                        )
                        .child(bar(move || {
                            read(snap, 0.0, |s| {
                                s.home
                                    .as_ref()
                                    .and_then(|h| h.folders.get(i))
                                    .map_or(0.0, |f| f.share as f32)
                            })
                        }))
                },
            )
            .estimated_item_size(px(40.0))
            .flex_1(),
        )
}

fn header_cell(label: &'static str, by: SortKey) -> impl IntoElement {
    text(label)
        .w(px(90.0))
        .on_press(move || send(Command::SetSort { by }))
}

fn explorer(snap: Snap) -> impl IntoElement {
    view()
        .flex_1()
        .p_4()
        .gap_2()
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(
                    view()
                        .px_2()
                        .rounded(px(6.0))
                        .bg(move || theme().muted)
                        .on_press(|| send(Command::Up))
                        .child(text("↑ Up")),
                )
                .child(
                    text(move || read(snap, String::new(), |s| s.explorer.path.clone())).flex_1(),
                ),
        )
        .child(
            view()
                .flex_row()
                .child(
                    text("Name")
                        .flex_1()
                        .on_press(|| send(Command::SetSort { by: SortKey::Name })),
                )
                .child(header_cell("Size", SortKey::Size))
                .child(header_cell("On disk", SortKey::Disk))
                .child(header_cell("Frees", SortKey::Frees)),
        )
        .child(
            list(
                move || read(snap, 0, |s| s.explorer.rows.len()),
                move |at| {
                    let i = at.index();
                    let cell = move |f: fn(&maccleanup::bridge::RowView) -> String| {
                        read(snap, String::new(), |s| {
                            s.explorer.rows.get(i).map_or(String::new(), f)
                        })
                    };
                    view()
                        .flex_row()
                        .py_1()
                        .on_press(move || {
                            if read(snap, false, |s| {
                                s.explorer.rows.get(i).is_some_and(|r| r.is_dir)
                            }) {
                                send(Command::OpenFolder {
                                    id: cell(|r| r.id.clone()),
                                });
                            }
                        })
                        .child(
                            text(move || {
                                let icon = if read(snap, false, |s| {
                                    s.explorer.rows.get(i).is_some_and(|r| r.is_dir)
                                }) {
                                    "▸ "
                                } else {
                                    "  "
                                };
                                format!("{icon}{}", cell(|r| r.name.clone()))
                            })
                            .flex_1(),
                        )
                        .child(text(move || cell(|r| size(r.size))).w(px(90.0)))
                        .child(text(move || cell(|r| size(r.disk))).w(px(90.0)))
                        .child(
                            text(move || cell(|r| r.frees.map_or("…".to_owned(), size)))
                                .w(px(90.0)),
                        )
                },
            )
            .estimated_item_size(px(28.0))
            .flex_1(),
        )
}

/// The app's root: two pages and a tab row, fed by the bridge every 50 ms
/// (the session's own poll step, as the Tauri shell's snapshot thread does).
#[component]
pub fn App() -> impl IntoElement {
    let snap: Snap = signal(None);
    set_interval(Duration::from_millis(50), move || {
        let next = with_bridge(|b| {
            b.tick();
            b.snapshot_if_changed()
        });
        if let Some(Some(next)) = next {
            snap.set(Some(next));
        }
    });
    let content = move || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .p_2()
                    .child(tab("Home", PageName::Home, snap))
                    .child(tab("Explorer", PageName::Explorer, snap)),
            )
            .child(when(
                move || read(snap, true, |s| s.screen == "home"),
                move || home(snap),
            ))
            .child(when(
                move || read(snap, false, |s| s.screen == "explorer"),
                move || explorer(snap),
            ))
    };
    app_window().id("main").content(content)
}
