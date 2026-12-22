//! The old terminal app's key map (`docs/keys.md`), for both front ends where
//! a key means something there. Every key asks the session the way a click
//! does; none of them decides what may be marked or deleted. nsh does not
//! fire these while a text field has the keyboard, so typing in the filter
//! never moves the cursor.

use nsh_core::element::{KeyOptions, on_key, on_key_with};
use nsh_core::prelude::*;

use super::dialogs;
use super::session::{request_quit, send};
use super::ui::*;
use crate::bridge::{Command, PageName, SortKey};

/// The menu, in the order of `app::SIDEBAR`: what `1` to `9` open.
pub const PAGES: [(&str, Option<PageName>); 10] = [
    ("Home", Some(PageName::Home)),
    ("Explorer", Some(PageName::Explorer)),
    ("Leftovers", Some(PageName::Leftovers)),
    ("Uninstall", Some(PageName::Uninstall)),
    ("Caches & Projects", Some(PageName::Caches)),
    ("Docker", Some(PageName::Docker)),
    ("Time Machine", Some(PageName::TimeMachine)),
    ("Runtimes", Some(PageName::Runtimes)),
    ("Duplicates", Some(PageName::Duplicates)),
    ("To Be Deleted", Some(PageName::Tobedeleted)),
];

/// The page a snapshot's `screen` / `back` names, and the words for it.
pub fn page_named(name: &str) -> Option<(PageName, &'static str)> {
    Some(match name {
        "home" => (PageName::Home, "Home"),
        "explorer" => (PageName::Explorer, "Explorer"),
        "tobedeleted" => (PageName::Tobedeleted, "To Be Deleted"),
        "caches" => (PageName::Caches, "Caches & Projects"),
        "runtimes" => (PageName::Runtimes, "Runtimes"),
        "uninstall" => (PageName::Uninstall, "Uninstall"),
        "leftovers" => (PageName::Leftovers, "Leftovers"),
        "duplicates" => (PageName::Duplicates, "Duplicates"),
        "docker" => (PageName::Docker, "Docker"),
        "time_machine" => (PageName::TimeMachine, "Time Machine"),
        _ => return None,
    })
}

/// Does this screen draw the filter box (`explorer::filter_box`)?
fn has_filter(screen: &str) -> bool {
    matches!(
        screen,
        "explorer"
            | "browse"
            | "docker"
            | "caches"
            | "runtimes"
            | "uninstall"
            | "leftovers"
            | "duplicates"
    )
}

fn screen(ctx: Ctx) -> String {
    read(ctx.snap, String::new(), |s| {
        if s.browse.is_some() {
            "browse".to_owned()
        } else {
            s.screen.to_owned()
        }
    })
}

/// How many lines the keyboard moves through on the page shown.
fn len(ctx: Ctx) -> usize {
    match screen(ctx).as_str() {
        "explorer" => ctx.rows.with(Vec::len),
        s if super::list::is_list(s) => super::list::len(ctx),
        "time_machine" => super::timemachine::len(ctx),
        "docker" => super::docker::len(ctx),
        "browse" => super::browse::len(ctx),
        "tobedeleted" => read(ctx.snap, 0, |s| s.held.items.len()),
        // the folders, then the reminders under them
        "home" => read(ctx.snap, 0, |s| {
            s.home
                .as_ref()
                .map_or(0, |h| h.folders.len() + h.reminders.len())
        }),
        _ => 0,
    }
}

/// Puts the cursor on line `to` (clamped) and shows it in the list and on the map.
pub fn go_to(ctx: Ctx, to: usize) {
    let n = len(ctx);
    if n == 0 {
        return;
    }
    let to = to.min(n - 1);
    if super::list::is_list(&screen(ctx)) {
        super::list::go_to(ctx, to);
        return;
    }
    if screen(ctx) == "docker" {
        super::docker::go_to(ctx, to);
        return;
    }
    if screen(ctx) == "browse" {
        super::browse::go_to(ctx, to);
        return;
    }
    ctx.cursor.set(to);
    if screen(ctx) == "time_machine" {
        // the band is stop 0 and sits above the list
        let row = to.saturating_sub(super::timemachine::offset(ctx));
        ctx.list
            .scroll_to_index(row as u32, percentage(0.5), px(0.0), false);
        return;
    }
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

/// Opens `page` if this front end has it, else says it is coming.
pub fn open_page(ctx: Ctx, page: PageName) {
    match PAGES.iter().find(|(_, p)| *p == Some(page)) {
        Some(_) => {
            send(Command::Show { page });
            ctx.menu_focus.set(false);
        }
        None => notice(ctx, "That page is coming in a later release".to_owned()),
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
        s if super::list::is_list(s) => super::list::enter_cursor(ctx),
        "docker" => super::docker::enter_cursor(ctx),
        "browse" => super::browse::enter_cursor(ctx),
        "explorer" => {
            let row = ctx
                .rows
                .with(|r| r.get(at).filter(|r| r.is_dir).map(|r| r.id.clone()));
            if let Some(id) = row {
                send(Command::OpenFolder { id });
            }
        }
        "home" => {
            let (folder, page) = read(ctx.snap, (None, None), |s| {
                let Some(h) = s.home.as_ref() else {
                    return (None, None);
                };
                (
                    h.folders.get(at).map(|f| f.id.clone()),
                    at.checked_sub(h.folders.len())
                        .and_then(|i| h.reminders.get(i))
                        .map(|r| r.page),
                )
            });
            if let Some(id) = folder {
                send(Command::OpenHomeFolder { id });
            } else if let Some(page) = page {
                super::home::open_reminder(ctx, page);
            }
        }
        _ => {}
    }
}

fn up(ctx: Ctx) {
    if screen(ctx) == "explorer" {
        send(Command::Up);
    } else if super::list::is_list(&screen(ctx)) {
        super::list::fold_cursor(ctx, false);
    } else if screen(ctx) == "docker" {
        super::docker::fold_cursor(ctx, false);
    } else if screen(ctx) == "browse" {
        super::browse::up(ctx);
    }
}

/// `l` / right: into a folder; on a list page open the group or show the row.
fn into(ctx: Ctx) {
    if super::list::is_list(&screen(ctx)) && !ctx.menu_focus.get_untracked() {
        super::list::fold_cursor(ctx, true);
    } else if screen(ctx) == "docker" && !ctx.menu_focus.get_untracked() {
        super::docker::fold_cursor(ctx, true);
    } else if screen(ctx) == "browse" && !ctx.menu_focus.get_untracked() {
        super::browse::enter_cursor(ctx);
    } else {
        open(ctx);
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
    // Docker and its file browser have their own columns, in the order drawn
    let (order, now): (&[(&str, SortKey)], &str) = read(ctx.snap, (&[], ""), |s| {
        if s.browse.is_some() {
            (
                &[
                    ("name", SortKey::Name),
                    ("size", SortKey::Size),
                    ("modified", SortKey::Modified),
                ],
                s.browse.as_ref().map_or("", |b| b.sort),
            )
        } else if let Some(d) = &s.docker {
            (
                &[
                    ("name", SortKey::Name),
                    ("size", SortKey::Size),
                    ("frees", SortKey::Frees),
                    ("last_used", SortKey::LastUsed),
                    ("created", SortKey::Created),
                ],
                d.sort,
            )
        } else {
            (
                &[
                    ("name", SortKey::Name),
                    ("size", SortKey::Size),
                    ("disk", SortKey::Disk),
                    ("frees", SortKey::Frees),
                    ("modified", SortKey::Modified),
                ],
                if super::list::is_list(s.screen) {
                    s.list.as_ref().map_or("disk", |l| l.sort)
                } else {
                    s.explorer.sort
                },
            )
        }
    });
    if order.is_empty() {
        return;
    }
    let at = order.iter().position(|(n, _)| *n == now).unwrap_or(0);
    send(Command::SetSort {
        by: order[(at + 1) % order.len()].1,
    });
}

fn page_rows(ctx: Ctx) -> usize {
    // about a screenful of rows; the exact count is the list's business
    (ctx.map_h.get_untracked() / CELL_H).max(8.0) as usize
}

/// Binds `keystroke`. While a dialog is open the page's keys do nothing
/// (`bind_modal` is for the keys a dialog uses).
fn bind(ctx: Ctx, keystroke: &'static str, f: impl Fn() + 'static) {
    on_key(keystroke, move |_| {
        if !dialogs::open(ctx) {
            f();
        }
    });
}

/// Like [`bind`], and it fires again while the key is held (moving through a
/// list): nsh fires a held key once unless asked.
fn bind_repeat(ctx: Ctx, keystroke: &'static str, f: impl Fn() + 'static) {
    let options = KeyOptions {
        repeat: true,
        ..KeyOptions::default()
    };
    on_key_with(keystroke, options, move |_| {
        if !dialogs::open(ctx) {
            f();
        }
    });
}

/// [`bind_both`] that also fires again while the key is held.
fn bind_repeat_both(
    ctx: Ctx,
    keystroke: &'static str,
    page: impl Fn() + 'static,
    dialog: impl Fn() + 'static,
) {
    let options = KeyOptions {
        repeat: true,
        ..KeyOptions::default()
    };
    on_key_with(keystroke, options, move |_| {
        if dialogs::open(ctx) { dialog() } else { page() }
    });
}

/// A key with one meaning on the page and another in a dialog: nsh keeps one
/// binding per keystroke, so the choice is made here.
fn bind_both(
    ctx: Ctx,
    keystroke: &'static str,
    page: impl Fn() + 'static,
    dialog: impl Fn() + 'static,
) {
    on_key(keystroke, move |_| {
        if dialogs::open(ctx) { dialog() } else { page() }
    });
}

/// A key only a dialog uses.
fn bind_modal(ctx: Ctx, keystroke: &'static str, f: impl Fn() + 'static) {
    on_key(keystroke, move |_| {
        if dialogs::open(ctx) {
            f();
        }
    });
}

/// The held item the keyboard is on.
fn held_id(ctx: Ctx) -> Option<String> {
    let at = ctx.cursor.get_untracked();
    read(ctx.snap, None, |s| {
        let at = held_line(at, s.held.items.len())?;
        s.held.items.get(at).map(|i| i.id.clone())
    })
}

/// The line the keyboard is on among `n` held items: a cursor left over from
/// another page, or past the end after a restore, lands on the last one.
pub(super) fn held_line(cursor: usize, n: usize) -> Option<usize> {
    n.checked_sub(1).map(|last| cursor.min(last))
}

/// The row the keyboard is on, as the session names it.
fn cursor_row_id(ctx: Ctx) -> Option<String> {
    let at = ctx.cursor.get_untracked();
    ctx.rows.with(|r| r.get(at).map(|r| r.id.clone()))
}

pub fn bind_all(ctx: Ctx) {
    // J/K scroll the details pane of the page shown
    bind_repeat(ctx, "shift+j", move || scroll_details(ctx, 2.0));
    bind_repeat(ctx, "shift+k", move || scroll_details(ctx, -2.0));
    // `q` quits whatever is open: the session warns or waits when it must.
    bind_both(ctx, "q", request_quit, request_quit);
    bind_both(
        ctx,
        "escape",
        move || {
            if ctx.filter_editing.get() {
                clear_filter(ctx);
                ctx.filter_box.blur();
            } else if clear_filter(ctx) {
            } else if screen(ctx) == "duplicates"
                && read(ctx.snap, false, |s| s.status.building.is_some())
            {
                send(Command::CancelDuplicates);
            } else if screen(ctx) == "explorer" && read(ctx.snap, false, |s| s.explorer.can_go_up) {
                send(Command::Up);
            } else if screen(ctx) == "browse" {
                super::browse::leave();
            } else {
                request_quit();
            }
        },
        move || dialogs::cancel(ctx),
    );
    // In a dialog: Enter confirms what needs no yes, `y` is the user's own
    // yes, `n` says no, `x` asks to delete for good, `f` toggles --force.
    bind_modal(ctx, "y", move || {
        if ctx.asking.with(Option::is_some) {
            dialogs::answer(ctx, true);
        } else {
            dialogs::confirm(ctx, true);
        }
    });
    bind_modal(ctx, "n", move || {
        if ctx.asking.with(Option::is_some) {
            dialogs::answer(ctx, false)
        }
    });
    bind_modal(ctx, "x", move || dialogs::to_irreversible(ctx));
    bind_modal(ctx, "f", move || dialogs::toggle_force(ctx));
    bind(ctx, "space", move || {
        if super::list::is_list(&screen(ctx)) {
            super::list::mark_cursor(ctx);
        } else if screen(ctx) == "time_machine" {
            super::timemachine::mark_cursor(ctx);
        } else if screen(ctx) == "docker" {
            super::docker::mark_cursor(ctx);
        } else if screen(ctx) == "explorer"
            && let Some(id) = cursor_row_id(ctx)
        {
            send(Command::ToggleMark {
                page: "explorer".into(),
                id,
            });
        }
    });
    // The window's Cmd shortcuts (`docs/keys.md`, desktop app): Cmd+F the filter,
    // Cmd+R / Shift+Cmd+R rescan, Cmd+1..9 the pages.
    bind(ctx, "mod+f", move || {
        if has_filter(&screen(ctx)) {
            ctx.menu_focus.set(false);
            ctx.filter_box.focus();
        }
    });
    bind(ctx, "mod+r", move || {
        send(Command::Rescan {
            all: screen(ctx) != "explorer",
        })
    });
    bind(ctx, "shift+mod+r", move || {
        send(Command::Rescan { all: true })
    });
    for (key, at) in [
        ("mod+1", 0),
        ("mod+2", 1),
        ("mod+3", 2),
        ("mod+4", 3),
        ("mod+5", 4),
        ("mod+6", 5),
        ("mod+7", 6),
        ("mod+8", 7),
        ("mod+9", 8),
        ("mod+0", 9),
    ] {
        bind(ctx, key, move || open_menu_page(ctx, at));
    }
    for key in ["d", "mod+d"] {
        bind(ctx, key, || send(Command::OpenReview));
    }
    // In a review the same keys scroll its body, so the last command can be
    // reached (the review cannot be confirmed before it was drawn).
    for key in ["j", "down"] {
        bind_repeat_both(
            ctx,
            key,
            move || step(ctx, 1),
            move || scroll_review(ctx, 1.0),
        );
    }
    for key in ["k", "up"] {
        bind_repeat_both(
            ctx,
            key,
            move || step(ctx, -1),
            move || scroll_review(ctx, -1.0),
        );
    }
    for key in ["g", "home"] {
        bind_both(
            ctx,
            key,
            move || go_to(ctx, 0),
            move || scroll_review(ctx, -100_000.0),
        );
    }
    for key in ["shift+g", "end"] {
        bind_both(
            ctx,
            key,
            move || go_to(ctx, usize::MAX),
            move || scroll_review(ctx, 100_000.0),
        );
    }
    for key in ["pagedown", "ctrl+f", "ctrl+d"] {
        bind_repeat_both(
            ctx,
            key,
            move || step(ctx, page_rows(ctx) as isize),
            move || scroll_review(ctx, 8.0),
        );
    }
    for key in ["pageup", "ctrl+b"] {
        bind_repeat_both(
            ctx,
            key,
            move || step(ctx, -(page_rows(ctx) as isize)),
            move || scroll_review(ctx, -8.0),
        );
    }
    // In a dialog Enter presses the lit button and the arrows move the light;
    // the lit button starts on the safe one, and Enter never gives the explicit
    // yes of a question about something irreversible (that is `y`, or the
    // user's own move to Yes).
    bind_both(
        ctx,
        "enter",
        move || open(ctx),
        move || dialogs::press_focused(ctx),
    );
    for key in ["l", "right"] {
        bind_both(
            ctx,
            key,
            move || into(ctx),
            move || dialogs::move_focus(ctx, 1),
        );
    }
    for key in ["h", "left"] {
        bind_both(
            ctx,
            key,
            move || up(ctx),
            move || dialogs::move_focus(ctx, -1),
        );
    }
    bind(ctx, "backspace", move || up(ctx));
    // lists: H / L fold every group / open every group, m marks what shares data
    bind(ctx, "shift+h", move || {
        if super::list::is_list(&screen(ctx)) || screen(ctx) == "docker" {
            send(Command::FoldAll { open: false });
        }
    });
    bind(ctx, "shift+l", move || {
        if super::list::is_list(&screen(ctx)) || screen(ctx) == "docker" {
            send(Command::FoldAll { open: true });
        }
    });
    bind(ctx, ",", move || {
        if super::list::is_list(&screen(ctx)) {
            super::list::step_tab(ctx, -1);
        } else if screen(ctx) == "docker" {
            super::docker::step_tab(ctx, -1);
        }
    });
    bind(ctx, ".", move || {
        if super::list::is_list(&screen(ctx)) {
            super::list::step_tab(ctx, 1);
        } else if screen(ctx) == "docker" {
            super::docker::step_tab(ctx, 1);
        }
    });
    bind(ctx, "b", move || {
        if screen(ctx) == "docker" {
            super::docker::look_cursor(ctx);
        }
    });
    bind(ctx, "m", move || match screen(ctx).as_str() {
        "caches" => super::list::mark_related(ctx),
        "time_machine" => super::timemachine::measure(ctx, false),
        "docker" => super::docker::mark_needed(ctx),
        _ => {}
    });
    bind(ctx, "shift+m", move || {
        if screen(ctx) == "time_machine" {
            super::timemachine::measure(ctx, true);
        }
    });
    bind(ctx, "a", move || {
        if screen(ctx) == "time_machine" {
            super::timemachine::mark_all(ctx);
        }
    });
    bind(ctx, "i", move || ctx.details.update(|d| *d = !*d));
    // the terminal host sends Tab as F24 (see `tui_input.rs`)
    for key in ["tab", "f24"] {
        bind(ctx, key, move || ctx.menu_focus.update(|f| *f = !*f));
    }
    bind(ctx, "s", move || cycle_sort(ctx));
    bind(ctx, "t", move || {
        // treemap, hidden, bars
        ctx.graph.update(|g| *g = [2, 0, 1][*g % 3]);
    });
    bind(ctx, "[", move || {
        ctx.map_h
            .update(|h| *h = (*h + 2.0 * CELL_H).min(40.0 * CELL_H))
    });
    bind(ctx, "]", move || {
        ctx.map_h
            .update(|h| *h = (*h - 2.0 * CELL_H).max(4.0 * CELL_H))
    });
    // `u` searches the folder shown for duplicates; `o` picks the copy kept.
    bind(ctx, "u", move || {
        if matches!(screen(ctx).as_str(), "explorer" | "duplicates") {
            send(Command::FindDuplicates);
        } else if super::list::on_updates(ctx) {
            send(Command::CheckUpdates);
        }
    });
    bind(ctx, "o", move || {
        if screen(ctx) == "duplicates" {
            super::list::keep_cursor(ctx);
        } else if super::list::on_updates(ctx) {
            super::list::open_cursor(ctx);
        }
    });
    // `r` rescans the folder shown; on To Be Deleted it restores the line.
    bind(ctx, "r", move || match screen(ctx).as_str() {
        "home" => send(Command::Rescan { all: true }),
        "explorer" => send(Command::Rescan { all: false }),
        "time_machine" | "docker" => send(Command::Rescan { all: true }),
        "browse" => send(Command::Rescan { all: false }),
        "duplicates" => send(Command::Rescan { all: true }),
        "tobedeleted" => {
            if let Some(id) = held_id(ctx) {
                send(Command::Restore { id });
            }
        }
        _ => {}
    });
    bind(ctx, "shift+d", move || {
        if screen(ctx) == "tobedeleted"
            && let Some(id) = held_id(ctx)
        {
            send(Command::AskDeleteForever { id });
        }
    });
    bind(ctx, "shift+e", move || {
        if screen(ctx) == "tobedeleted" {
            send(Command::AskEmptyAll);
        }
    });
    bind(ctx, "shift+r", move || send(Command::Rescan { all: true }));
    bind(ctx, "/", move || {
        if has_filter(&screen(ctx)) {
            ctx.menu_focus.set(false);
            ctx.filter_box.focus();
        }
    });
    bind(ctx, "1", move || open_menu_page(ctx, 0));
    bind(ctx, "2", move || open_menu_page(ctx, 1));
    bind(ctx, "3", move || open_menu_page(ctx, 2));
    bind(ctx, "4", move || open_menu_page(ctx, 3));
    bind(ctx, "5", move || open_menu_page(ctx, 4));
    bind(ctx, "6", move || open_menu_page(ctx, 5));
    bind(ctx, "7", move || open_menu_page(ctx, 6));
    bind(ctx, "8", move || open_menu_page(ctx, 7));
    bind(ctx, "9", move || open_menu_page(ctx, 8));
    bind(ctx, "0", move || open_menu_page(ctx, 9));
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_held_cursor_stays_on_a_real_item() {
        assert_eq!(super::held_line(0, 0), None);
        assert_eq!(super::held_line(3, 5), Some(3));
        assert_eq!(
            super::held_line(9, 5),
            Some(4),
            "past the end: the last one"
        );
    }

    #[test]
    fn the_filter_key_works_on_every_page_that_draws_a_filter_box() {
        for s in [
            "explorer",
            "browse",
            "docker",
            "caches",
            "runtimes",
            "uninstall",
            "leftovers",
        ] {
            assert!(super::has_filter(s), "{s}");
        }
        for s in ["home", "tobedeleted", "time_machine"] {
            assert!(!super::has_filter(s), "{s}");
        }
    }
}
