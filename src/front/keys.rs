//! The old terminal app's key map (`docs/keys.md`), for both front ends where
//! a key means something there. Every key asks the session the way a click
//! does; none of them decides what may be marked or deleted. nsh does not
//! fire these while a text field has the keyboard, so typing in the filter
//! never moves the cursor.

use nsh_core::element::on_key;
use nsh_core::prelude::*;

use super::session::{request_quit, send};
use super::ui::*;
use crate::bridge::{Command, PageName, SortKey};

/// The menu, in the order of `app::SIDEBAR`: what `1` to `9` open.
pub const PAGES: [(&str, Option<PageName>); 9] = [
    ("Home", Some(PageName::Home)),
    ("Explorer", Some(PageName::Explorer)),
    ("Leftovers", None),
    ("Uninstall", None),
    ("Caches & Projects", None),
    ("Docker", None),
    ("Time Machine", None),
    ("Runtimes", None),
    ("To Be Deleted", None),
];

fn screen(ctx: Ctx) -> String {
    read(ctx.snap, String::new(), |s| s.screen.to_owned())
}

/// How many lines the keyboard moves through on the page shown.
fn len(ctx: Ctx) -> usize {
    match screen(ctx).as_str() {
        "explorer" => ctx.rows.with(Vec::len),
        "home" => read(ctx.snap, 0, |s| {
            s.home.as_ref().map_or(0, |h| h.folders.len())
        }),
        _ => 0,
    }
}

/// Puts the cursor on line `to` (clamped) and shows it in the list and on the map.
fn go_to(ctx: Ctx, to: usize) {
    let n = len(ctx);
    if n == 0 {
        return;
    }
    let to = to.min(n - 1);
    ctx.cursor.set(to);
    if screen(ctx) == "explorer" {
        let row = ctx
            .rows
            .with(|r| r.get(to).map(|r| (r.key.clone(), r.id.clone())));
        if let Some((key, id)) = row {
            ctx.sel.set(Some(key));
            send(Command::Inspect { id: Some(id) });
        }
    }
    ctx.list
        .scroll_to_index(to as u32, percentage(0.5), px(0.0), false);
}

fn step(ctx: Ctx, delta: isize) {
    if ctx.menu_focus.get_untracked() {
        let at = ctx.menu_cursor.get_untracked() as isize + delta;
        ctx.menu_cursor
            .set(at.clamp(0, PAGES.len() as isize - 1) as usize);
        return;
    }
    let n = len(ctx);
    if n == 0 {
        return;
    }
    // The first move of a page lands on the first line, as the old app did.
    let at = match screen(ctx).as_str() {
        "explorer" if ctx.sel.with(|s| s.is_none()) => {
            if delta > 0 {
                0
            } else {
                n - 1
            }
        }
        _ => (ctx.cursor.get_untracked() as isize + delta).clamp(0, n as isize - 1) as usize,
    };
    go_to(ctx, at);
}

fn open_menu_page(ctx: Ctx, index: usize) {
    match PAGES.get(index) {
        Some((_, Some(page))) => {
            send(Command::Show { page: *page });
            ctx.menu_focus.set(false);
        }
        Some((label, None)) => notice(ctx, format!("{label} is coming in a later release")),
        None => {}
    }
}

/// A short notice that goes by itself.
pub fn notice(ctx: Ctx, text: String) {
    ctx.toast.set(Some(text.clone()));
    set_timeout(std::time::Duration::from_secs(3), move || {
        if ctx.toast.with(|t| t.as_deref() == Some(text.as_str())) {
            ctx.toast.set(None);
        }
    });
}

/// Open what the cursor is on.
fn open(ctx: Ctx) {
    if ctx.menu_focus.get_untracked() {
        open_menu_page(ctx, ctx.menu_cursor.get_untracked());
        return;
    }
    let at = ctx.cursor.get_untracked();
    match screen(ctx).as_str() {
        "explorer" => {
            let row = ctx
                .rows
                .with(|r| r.get(at).filter(|r| r.is_dir).map(|r| r.id.clone()));
            if let Some(id) = row {
                send(Command::OpenFolder { id });
            }
        }
        "home" => {
            let id = read(ctx.snap, None, |s| {
                s.home
                    .as_ref()
                    .and_then(|h| h.folders.get(at))
                    .map(|f| f.id.clone())
            });
            if let Some(id) = id {
                send(Command::OpenFolder { id });
            }
        }
        _ => {}
    }
}

fn up(ctx: Ctx) {
    if screen(ctx) == "explorer" {
        send(Command::Up);
    }
}

fn clear_filter(ctx: Ctx) -> bool {
    if ctx.filter.with(|f| f.is_empty()) {
        return false;
    }
    ctx.filter.set(String::new());
    send(Command::SetFilter {
        text: String::new(),
    });
    true
}

/// `s`: the next column in header order.
fn cycle_sort(ctx: Ctx) {
    const ORDER: [(&str, SortKey); 5] = [
        ("name", SortKey::Name),
        ("size", SortKey::Size),
        ("disk", SortKey::Disk),
        ("frees", SortKey::Frees),
        ("modified", SortKey::Modified),
    ];
    let now = read(ctx.snap, "disk", |s| s.explorer.sort);
    let at = ORDER.iter().position(|(n, _)| *n == now).unwrap_or(2);
    send(Command::SetSort {
        by: ORDER[(at + 1) % ORDER.len()].1,
    });
}

fn page_rows(ctx: Ctx) -> usize {
    // about a screenful of rows; the exact count is the list's business
    (ctx.map_h.get_untracked() / CELL_H).max(8.0) as usize
}

/// Binds `keystroke`; one that nsh refuses is logged, never a panic.
fn bind(keystroke: &'static str, f: impl Fn() + 'static) {
    on_key(keystroke, move |_| f());
}

pub fn bind_all(ctx: Ctx) {
    bind("q", request_quit);
    bind("escape", move || {
        if clear_filter(ctx) {
        } else if screen(ctx) == "explorer" && read(ctx.snap, false, |s| s.explorer.can_go_up) {
            send(Command::Up);
        } else {
            request_quit();
        }
    });
    for key in ["j", "down"] {
        bind(key, move || step(ctx, 1));
    }
    for key in ["k", "up"] {
        bind(key, move || step(ctx, -1));
    }
    for key in ["g", "home"] {
        bind(key, move || go_to(ctx, 0));
    }
    for key in ["shift+g", "end"] {
        bind(key, move || go_to(ctx, usize::MAX));
    }
    for key in ["pagedown", "ctrl+f", "ctrl+d"] {
        bind(key, move || step(ctx, page_rows(ctx) as isize));
    }
    for key in ["pageup", "ctrl+b", "ctrl+u"] {
        bind(key, move || step(ctx, -(page_rows(ctx) as isize)));
    }
    for key in ["enter", "l", "right"] {
        bind(key, move || open(ctx));
    }
    for key in ["h", "left", "backspace"] {
        bind(key, move || up(ctx));
    }
    bind("tab", move || ctx.menu_focus.update(|f| *f = !*f));
    bind("s", move || cycle_sort(ctx));
    bind("t", move || {
        // treemap, hidden, bars
        ctx.graph.update(|g| *g = [2, 0, 1][*g % 3]);
    });
    bind("[", move || {
        ctx.map_h
            .update(|h| *h = (*h + 2.0 * CELL_H).min(40.0 * CELL_H))
    });
    bind("]", move || {
        ctx.map_h
            .update(|h| *h = (*h - 2.0 * CELL_H).max(4.0 * CELL_H))
    });
    bind("r", move || {
        if screen(ctx) == "explorer" {
            send(Command::Rescan { all: false });
        }
    });
    bind("shift+r", move || send(Command::Rescan { all: true }));
    bind("/", move || {
        if screen(ctx) == "explorer" {
            ctx.menu_focus.set(false);
            ctx.filter_box.focus();
        }
    });
    bind("1", move || open_menu_page(ctx, 0));
    bind("2", move || open_menu_page(ctx, 1));
    bind("3", move || open_menu_page(ctx, 2));
    bind("4", move || open_menu_page(ctx, 3));
    bind("5", move || open_menu_page(ctx, 4));
    bind("6", move || open_menu_page(ctx, 5));
    bind("7", move || open_menu_page(ctx, 6));
    bind("8", move || open_menu_page(ctx, 7));
    bind("9", move || open_menu_page(ctx, 8));
}
