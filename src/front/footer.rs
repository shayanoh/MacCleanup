//! The terminal's footer: the keys that work now, free space on the right, and
//! the session's notices in place of the keys while there is one. From the old
//! app's `render_footer` (`reference/ratatui/ui/mod.rs`); a window has the
//! mouse and menus instead and shows notices as a toast.

use nsh_core::prelude::*;

use super::ui::*;

/// The key hints for what is on screen, in the old app's words and order
/// (`render_footer` in `reference/ratatui/ui/mod.rs`). `i details` is the one
/// key this front end has that it did not.
fn hints(ctx: Ctx) -> String {
    let screen = read(ctx.snap, String::new(), |s| {
        if s.browse.is_some() {
            "browse".to_owned()
        } else {
            s.screen.to_owned()
        }
    });
    let filtered = ctx.filter.with(|f| !f.is_empty());
    let list: &[&str] = if ctx.asking.with(Option::is_some) {
        &["←/→ choose", "enter press", "y yes", "n no", "esc no"]
    } else if !super::dialogs::kind(ctx).is_empty() {
        &[
            "←/→ choose",
            "enter press",
            "x delete for good",
            "esc cancel",
        ]
    } else if screen == "explorer" && ctx.filter_editing.get() {
        &[
            "type to filter",
            "up/down move",
            "enter accept",
            "esc clear",
            "ctrl-u wipe",
        ]
    } else if screen == "explorer" && filtered && !ctx.menu_focus.get() {
        &[
            "j/k move",
            "/ edit filter",
            "esc clear filter",
            "space mark",
            "d review & delete",
            "q quit",
        ]
    } else if ctx.menu_focus.get() {
        &[
            "j/k choose",
            "enter open",
            "1-9 open page",
            "tab focus list",
            "q quit",
        ]
    } else {
        match screen.as_str() {
            "home" => &[
                "enter open",
                "2 explorer",
                "0 ToBeDeleted",
                "r/R rescan",
                "tab menu",
                "q quit",
            ],
            "explorer" => &[
                "j/k move",
                "h/l out/in",
                "/ filter",
                "space mark",
                "d review & delete",
                "u duplicates",
                "r/R rescan",
                "t graph type",
                "[ ] resize",
                "s sort",
                "g/G top/bottom",
                "i details",
                "tab menu",
                "q quit",
            ],
            "caches" => &[
                "j/k move",
                "h/l fold/open",
                "H/L fold/open all",
                ", . part",
                "/ filter",
                "r rescan",
                "t graph type",
                "s sort",
                "tab menu",
                "q quit",
            ],
            "uninstall" => &[
                "j/k move",
                "h/l fold/open",
                ", . part",
                "u check updates",
                "o open",
                "space mark",
                "/ filter",
                "R rescan all",
                "s sort",
                "tab menu",
                "q quit",
            ],
            "runtimes" | "leftovers" => &[
                "j/k move",
                "h/l fold/open",
                "H/L fold/open all",
                "/ filter",
                "r rescan",
                "t graph type",
                "s sort",
                "tab menu",
                "q quit",
            ],
            "duplicates" => &[
                "j/k move",
                "h/l fold/open",
                "space mark",
                "o keep this one",
                "d review & delete",
                "/ filter",
                "s sort",
                "r search again",
                "u search everything",
                "esc stop",
                "tab menu",
                "q quit",
            ],
            "browse" => &[
                "j/k move",
                "l/enter open folder",
                "h up",
                "/ filter",
                "s sort",
                "t graph type",
                "[ ] resize",
                "r reread",
                "esc back",
                "q quit",
            ],
            "docker" => &[
                "j/k move",
                "h/l fold/open",
                "H/L fold/open all",
                ", . part",
                "/ filter",
                "space mark",
                "d review",
                "b look inside",
                "m mark needed",
                "r reread",
                "tab menu",
                "q quit",
            ],
            "time_machine" => &[
                "j/k move",
                "space mark",
                "a mark all",
                "m/M measure",
                "d review & delete",
                "r reread",
                "tab menu",
                "q quit",
            ],
            "tobedeleted" => &[
                "j/k move",
                "r restore",
                "D delete forever",
                "E empty all",
                "q quit",
            ],
            _ => &["tab menu", "q quit"],
        }
    };
    list.join(" · ")
}

/// One row at the bottom of a terminal.
pub fn footer(ctx: Ctx) -> View {
    let left = move || {
        read(ctx.snap, None, |s| s.notice.clone())
            .or_else(|| ctx.toast.get())
            .unwrap_or_else(|| hints(ctx))
    };
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(gx(0.0, 2.0))
        .px(gx(0.0, 1.0))
        .bg(ctx.c(|p| p.bg))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(txt(ctx, left, 12.0, |p| p.muted).truncate()),
        )
        .child(txt(
            ctx,
            move || {
                read(ctx.snap, String::new(), |s| {
                    format!(
                        "free {} (start {})",
                        human(s.gauge.free_now),
                        human(s.gauge.free_start)
                    )
                })
            },
            12.0,
            |p| p.muted,
        ))
}
