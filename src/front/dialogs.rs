//! The tray and every dialog, from `gui-web/src/Tray.svelte` and
//! `Dialog.svelte`. A dialog is a view model the session builds (`bridge`);
//! this only draws it and sends back what was pressed. The session decides
//! what may be confirmed: a dialog that needs an explicit yes answers
//! `Outcome::AskNative`, and only a second, deliberate yes (a click on "Yes", or
//! the `y` key) reaches `confirm_native`. Enter never gives it.

use nsh_core::prelude::*;

use super::session::{ask, confirm_native, send};
use super::ui::*;
use crate::bridge::{Command, DialogBody, NativePrompt, Outcome, ReviewView};

// ---------------------------------------------------------------- reading

/// Something out of the dialog showing, or `default` when another kind shows.
fn dlg<T: Clone>(ctx: Ctx, default: T, f: impl Fn(&DialogBody) -> Option<T>) -> T {
    ctx.snap
        .with(|s| {
            s.as_ref()
                .and_then(|s| s.dialog.as_ref())
                .and_then(|d| f(&d.body))
        })
        .unwrap_or(default)
}

fn rev<T: Clone>(ctx: Ctx, default: T, f: impl Fn(&ReviewView) -> T) -> T {
    dlg(ctx, default, |b| match b {
        DialogBody::Review(r) | DialogBody::Irreversible(r) => Some(f(r)),
        _ => None,
    })
}

/// What the session truly freed, while the finish dialog shows.
pub fn finish_freed(ctx: Ctx) -> u64 {
    dlg(ctx, 0, |b| match b {
        DialogBody::Finish { freed, .. } => Some(*freed),
        _ => None,
    })
}

pub fn kind(ctx: Ctx) -> &'static str {
    dlg(ctx, "", |b| {
        Some(match b {
            DialogBody::Review(_) => "review",
            DialogBody::Irreversible(_) => "irreversible",
            DialogBody::ConfirmForever { .. } => "confirm_forever",
            DialogBody::CheckUpdates { .. } => "check_updates",
            DialogBody::ConfirmRestore { .. } => "confirm_restore",
            DialogBody::Deleting { .. } => "deleting",
            DialogBody::Finish { .. } => "finish",
            DialogBody::Notice { .. } => "notice",
            DialogBody::Manual { .. } => "manual",
            DialogBody::QuitWarning { .. } => "quit_warning",
        })
    })
}

/// A dialog, or a question waiting for its yes, is open: the keys belong to it.
pub fn open(ctx: Ctx) -> bool {
    ctx.asking.with(Option::is_some) || !kind(ctx).is_empty()
}

fn id(ctx: Ctx) -> u64 {
    read(ctx.snap, 0, |s| s.dialog.as_ref().map_or(0, |d| d.id))
}

/// The dialogs that share one drawn card (the review turns into the
/// irreversible question inside the same sheet): they grow in once.
pub fn layer(kind: &'static str) -> &'static str {
    if kind == "irreversible" {
        "review"
    } else {
        kind
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

// ---------------------------------------------------------------- actions

/// Confirm the dialog. `explicit` is the user's own deliberate yes (the `y`
/// key); a click goes through the question first, and Enter never confirms
/// what needs a yes.
pub fn confirm(ctx: Ctx, explicit: bool) {
    match ask(Command::Confirm { dialog: id(ctx) }) {
        Some(Outcome::AskNative(prompt)) if explicit => confirm_native(&prompt),
        Some(Outcome::AskNative(prompt)) => ctx.asking.set(Some(prompt)),
        _ => {}
    }
}

/// The answer to an open question.
pub fn answer(ctx: Ctx, yes: bool) {
    if let Some(prompt) = ctx.asking.get_untracked() {
        ctx.asking.set(None);
        if yes {
            confirm_native(&prompt);
        }
    }
}

/// Escape: the question first, then the dialog (a running command is cancelled).
pub fn cancel(ctx: Ctx) {
    if ctx.asking.with(Option::is_some) {
        ctx.asking.set(None);
    } else if !kind(ctx).is_empty() {
        send(Command::Cancel);
    }
}

pub fn to_irreversible(ctx: Ctx) {
    if kind(ctx) == "review" {
        send(Command::ToIrreversible { dialog: id(ctx) });
    }
}

pub fn toggle_force(ctx: Ctx) {
    if kind(ctx) == "review" {
        send(Command::ToggleForce);
    }
}

// ------------------------------------------------------------ button focus

type Enabled = std::rc::Rc<dyn Fn() -> bool>;
type Action = std::rc::Rc<dyn Fn()>;

thread_local! {
    /// The buttons of the dialog being built, in order: what the arrow keys
    /// walk and Enter presses.
    static BUTTONS: std::cell::RefCell<Vec<(Enabled, Action)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The same for the question over a dialog (`question`): its buttons are the
    /// only ones the keys reach while it is open.
    static ASK_BUTTONS: std::cell::RefCell<Vec<(Enabled, Action)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The dialog being built is the question (read by `button`, `grown`, `start_focus`).
    static BUILDING_ASK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The buttons the keys act on: the question's while one is open.
fn active(ctx: Ctx) -> Vec<(Enabled, Action)> {
    if ctx.asking.with(Option::is_some) {
        ASK_BUTTONS.with(|b| b.borrow().clone())
    } else {
        BUTTONS.with(|b| b.borrow().clone())
    }
}

/// The focus signal of the layer on top.
fn focus_of(ctx: Ctx, ask: bool) -> Signal<usize> {
    if ask { ctx.ask_focus } else { ctx.dialog_focus }
}

/// Called first by every dialog: its buttons start over.
fn begin() {
    BUILDING_ASK.with(|a| a.set(false));
    BUTTONS.with(|b| b.borrow_mut().clear());
    FIRST.with(|f| f.set(false));
}

/// Like [`begin`], for the question over a dialog.
fn begin_ask() {
    BUILDING_ASK.with(|a| a.set(true));
    ASK_BUTTONS.with(|b| b.borrow_mut().clear());
    FIRST.with(|f| f.set(true));
}

/// Moves the focus to the next (or previous) button that can be pressed.
pub fn move_focus(ctx: Ctx, delta: isize) {
    let ask = ctx.asking.with(Option::is_some);
    let enabled: Vec<bool> = active(ctx).iter().map(|(e, _)| e()).collect();
    let n = enabled.len() as isize;
    if n == 0 {
        return;
    }
    let focus = focus_of(ctx, ask);
    let mut at = focus.get_untracked() as isize;
    for _ in 0..n {
        at = (at + delta).rem_euclid(n);
        if enabled[at as usize] {
            focus.set(at as usize);
            return;
        }
    }
}

/// Enter: press the button the focus is on, if it can be pressed. Enter never
/// gives the explicit yes of a question about something irreversible by
/// itself: the focus starts on the safe button and only the user moves it.
pub fn press_focused(ctx: Ctx) {
    let at = focus_of(ctx, ctx.asking.with(Option::is_some)).get_untracked();
    let pressed = active(ctx).get(at).map(|(e, a)| (e.clone(), a.clone()));
    if let Some((enabled, action)) = pressed
        && enabled()
    {
        action();
    }
}

thread_local! {
    /// The focus starts on the first button (the safe "No" of a question)
    /// instead of the last (the dialog's own main action).
    static FIRST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Where the focus starts once a dialog's buttons exist.
fn start_focus(ctx: Ctx) {
    let ask = BUILDING_ASK.with(std::cell::Cell::get);
    let list = move || {
        if ask {
            ASK_BUTTONS.with(|b| b.borrow().clone())
        } else {
            BUTTONS.with(|b| b.borrow().clone())
        }
    };
    let n = list().len();
    let first = FIRST.with(std::cell::Cell::get);
    // after the dialog is built: a signal is not written while a view is made
    set_timeout(std::time::Duration::ZERO, move || {
        // the first (or last) button that can be pressed: a locked "Run commands" is skipped
        let ok: Vec<bool> = list().iter().map(|(e, _)| e()).collect();
        let at = if first {
            ok.iter().position(|e| *e)
        } else {
            ok.iter().rposition(|e| *e)
        };
        focus_of(ctx, ask).set(at.unwrap_or(n.saturating_sub(1)));
    });
}

// ---------------------------------------------------------------- pieces

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    Primary,
    Danger,
}

fn button(
    ctx: Ctx,
    label: impl Fn() -> String + 'static,
    look: impl Fn() -> Look + Copy + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + 'static,
) -> View {
    let action: Action = std::rc::Rc::new(on_press);
    let ask = BUILDING_ASK.with(std::cell::Cell::get);
    let register = |b: &std::cell::RefCell<Vec<(Enabled, Action)>>| {
        let mut b = b.borrow_mut();
        b.push((std::rc::Rc::new(enabled), action.clone()));
        b.len() - 1
    };
    let index = if ask {
        ASK_BUTTONS.with(register)
    } else {
        BUTTONS.with(register)
    };
    // a dialog under the question shows no lit button and takes no press
    let covered = move || !ask && ctx.asking.with(Option::is_some);
    let focused = move || focus_of(ctx, ask).get() == index && enabled() && !covered();
    // a terminal has no opacity: a disabled button is drawn flat, in the faint color
    let off = move || is_terminal() && !enabled();
    view()
        .h(gy(32.0, 1.0))
        .px(gx(14.0, 1.0))
        .items_center()
        .justify_center()
        .rounded(px(if is_terminal() { 0.0 } else { 9.0 }))
        .border_1()
        .border_color(move || {
            if focused() {
                return ctx.c(|p| p.accent)();
            }
            if off() {
                return ctx.c(|p| p.line_soft)();
            }
            match look() {
                Look::Plain => ctx.c(|p| p.line)(),
                Look::Primary => tint(0, 0),
                Look::Danger => ctx.a(|p| p.marked, 128)(),
            }
        })
        .bg(move || match look() {
            _ if off() => ctx.c(|p| p.raise)(),
            // the focused button is the one band in the accent in a terminal
            _ if focused() && is_terminal() => ctx.c(|p| p.accent)(),
            Look::Plain => ctx.c(|p| p.raise)(),
            Look::Primary => ctx.c(|p| p.accent)(),
            Look::Danger => tint(0, 0),
        })
        .style_when(move || !enabled(), |s| s.opacity(0.45))
        .on_press(move || {
            if enabled() && !covered() {
                action();
            }
        })
        .child(
            // a terminal marks the focused button with < > as well: a filled button
            // is already coloured, so the fill alone does not show it
            text(move || {
                let words = label();
                if !is_terminal() {
                    words
                } else if focused() {
                    format!("<{words}>")
                } else {
                    format!(" {words} ")
                }
            })
            .text_size(font(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || match look() {
                _ if off() => ctx.c(|p| p.faint)(),
                _ if focused() && is_terminal() => ctx.c(|p| p.accent_ink)(),
                Look::Plain => ctx.c(|p| p.text)(),
                Look::Primary => ctx.c(|p| p.accent_ink)(),
                Look::Danger => ctx.c(|p| p.marked)(),
            }),
        )
}

fn always() -> bool {
    true
}

/// `.cmdbox`: a command line in the page's monospace.
fn code_box(ctx: Ctx, line: impl Fn() -> String + 'static) -> View {
    view()
        .px(gx(12.0, 1.0))
        .py(gy(8.0, 0.0))
        .rounded(px(if is_terminal() { 0.0 } else { 8.0 }))
        .bg(ctx.c(|p| p.bg))
        .border_1()
        .border_color(ctx.c(|p| p.line_soft))
        .child(txt(ctx, line, 12.5, |p| p.text).font_family("ui-monospace"))
}

fn recap_cell(
    ctx: Ctx,
    big: impl Fn() -> String + 'static,
    small: &'static str,
    gain: bool,
) -> View {
    view()
        .gap(px(1.0))
        .child(
            display(text(big).text_size(font(20.0)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    if gain {
                        ctx.c(|p| p.safe)()
                    } else {
                        ctx.c(|p| p.text)()
                    }
                }),
        )
        .child(txt(ctx, move || small.to_owned(), 12.0, |p| p.muted))
}

fn warn_line(ctx: Ctx, line: impl Fn() -> String + 'static) -> Text {
    txt(ctx, line, 13.0, |p| p.caution)
}

/// The pieces falling over the finish dialog, in the card's own corner.
fn confetti_layer(ctx: Ctx) -> View {
    view().absolute().left(px(0.0)).top(px(0.0)).child(each(
        ctx.confetti,
        |p: &super::confetti::Piece| p.i,
        move |p, _| {
            view()
                .absolute()
                .left(move || px(p.get().x))
                .top(move || px(p.get().y))
                .child(
                    text(move || p.get().glyph)
                        .text_size(font(12.0))
                        .text_color(move || rgb(p.get().color)),
                )
        },
    ))
}

/// The scrim and the sheet: a header, a body, a footer.
/// How long a dialog takes to grow in, in a terminal: seven 50 ms ticks, as before.
pub const GROW_MS: f32 = 350.0;

/// Fast at first, then settling (the old app's `ease_out_cubic`).
pub fn ease_out(t: f32) -> f32 {
    let t = if t.is_nan() { 1.0 } else { t.clamp(0.0, 1.0) };
    1.0 - (1.0 - t).powi(3)
}

/// The terminal's grow-in, as the old app drew it: an empty frame grows from
/// three cells to the card's size, and the card (its content) appears only
/// once it has grown. The size of each kind of dialog is remembered from the
/// last time it was open; the first time a guess stands in.
fn grown(ctx: Ctx, card: View) -> View {
    if !is_terminal() {
        return card;
    }
    let ask = BUILDING_ASK.with(std::cell::Cell::get);
    let grow = if ask { ctx.ask_grow } else { ctx.grow };
    let kind_now = if ask { "ask" } else { layer(kind(ctx)) };
    // this layer's own clock: a finished grow-in left by the dialog this one
    // replaced (it is reset a tick later) must not count, or the card would be
    // mounted, unmounted by the reset and never come back (it is used once)
    let own = move || ask || ctx.grow_of.get() == kind_now;
    let (w, h) = SIZES.with(|m| {
        m.borrow()
            .get(kind_now)
            .copied()
            .unwrap_or((76.0 * CELL_W, 12.0 * CELL_H))
    });
    let at = move |full: f32, min: f32| min + (full - min) * if own() { grow.get() } else { 0.0 };
    let slot = std::cell::RefCell::new(Some(card.on_layout(move |b: &Bounds<Points>| {
        let size = (b.size.width.0, b.size.height.0);
        SIZES.with(|m| m.borrow_mut().insert(kind_now, size));
    })));
    view()
        .child(when(
            move || !own() || grow.get() < 1.0,
            move || {
                view()
                    .w(move || px(at(w, 3.0 * CELL_W)))
                    .h(move || px(at(h, 3.0 * CELL_H)))
                    .bg(ctx.c(|p| p.panel))
                    .border_1()
                    .border_color(ctx.c(|p| p.line))
            },
        ))
        .child(when(
            move || own() && grow.get() >= 1.0,
            move || slot.borrow_mut().take().unwrap_or_else(view),
        ))
}

thread_local! {
    /// The size each kind of dialog had when last shown fully grown.
    static SIZES: std::cell::RefCell<std::collections::HashMap<&'static str, (f32, f32)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn sheet(
    ctx: Ctx,
    title: impl Fn() -> String + 'static,
    sub: impl Fn() -> String + 'static,
    body: Option<View>,
    footer: View,
) -> impl IntoElement {
    start_focus(ctx);
    let ask = BUILDING_ASK.with(std::cell::Cell::get);
    let mut card = view()
        .w(gx(560.0, 76.0))
        .rounded(px(if is_terminal() { 0.0 } else { 16.0 }))
        .bg(ctx.c(|p| p.panel))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .overflow_hidden()
        .child(
            view()
                .px(gx(20.0, 2.0))
                .pt(gy(18.0, 1.0))
                .pb(gy(10.0, 0.0))
                .gap(px(4.0))
                .child(display(txt(ctx, title, 22.0, |p| p.text)).font_weight(FontWeight::SEMIBOLD))
                .child(txt(ctx, sub, 13.5, |p| p.muted)),
        );
    if let Some(body) = body {
        card = card.child(body.px(gx(20.0, 2.0)).py(gy(8.0, 0.0)).gap(gy(10.0, 0.0)));
    }
    // nsh's own dialog: a layer over the window (a framed box over a faded
    // screen in a terminal). It never takes the focus (Enter must not press its
    // first button) and Escape or a press outside go to the session, which
    // decides what a cancel means.
    nsh_base::dialog()
        .animation(ModalAnimation::Fade)
        .auto_focus(false)
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .on_cancel(move || {
            if ask {
                // the question's own close (a "no", or the dialog going away after a
                // "yes") must never reach the dialog under it, which may already be
                // the running commands: that would cancel them
                if ctx.asking.with(Option::is_some) {
                    ctx.asking.set(None);
                }
            } else {
                cancel(ctx);
            }
        })
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .bg(tint(0x020510, 170))
        .child(
            grown(ctx, card.child(
                view()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .px(gx(20.0, 2.0))
                    .py(gy(14.0, 1.0))
                    .border_t(px(1.0))
                    .border_t_color(ctx.c(|p| p.line_soft))
                    .child(footer.flex_1()),
            )
            .child(when(
                move || kind(ctx) == "finish" && ctx.confetti.with(|c| !c.is_empty()),
                move || confetti_layer(ctx),
            ))
            .child(
                view().px(gx(20.0, 2.0)).pb(gy(8.0, 0.0)).when(!is_terminal(), |v| v.hidden()).child(txt(
                    ctx,
                    move || {
                        if ctx.asking.with(Option::is_some) {
                            "←/→ choose · Enter presses the lit button · y yes · n no · Esc no".to_owned()
                        } else {
                            match kind(ctx) {
                                "review" => "←/→ choose · Enter presses the lit button · x delete for good · Esc cancels".to_owned(),
                                "irreversible" => "←/→ choose · Enter asks for your yes · Esc cancels".to_owned(),
                                "deleting" => "Esc cancels a running command".to_owned(),
                                _ => "←/→ choose · Enter presses the lit button · Esc cancels".to_owned(),
                            }
                        }
                    },
                    12.0,
                    |p| p.muted,
                )),
            ),
            ),
        )
}

fn footer(children: Vec<View>) -> View {
    let mut row = view().flex_row().items_center().gap(px(8.0));
    for c in children {
        row = row.child(c);
    }
    row
}

/// A dialog body that may be longer than the screen: it scrolls (j/k,
/// PageUp/PageDown, g/G, the wheel) and the title and buttons stay put. Every
/// body that lists things goes through here.
fn scrolling(ctx: Ctx, content: View) -> View {
    // a new dialog starts at the top
    let last = std::cell::Cell::new(None);
    effect(move || {
        let now = id(ctx);
        if last.get() != Some(now) {
            last.set(Some(now));
            ctx.body_y.set(0.0);
            ctx.body_scroll.scroll_to(point(px(0.0), px(0.0)), false);
        }
    });
    view().child(
        scroll()
            .element_ref(&ctx.body_scroll)
            .max_h(gy(380.0, 13.0))
            .on_layout(move |b: &Bounds<Points>| {
                if ctx.body_view_h.get_untracked() != b.size.height.0 {
                    ctx.body_view_h.set(b.size.height.0);
                }
            })
            .on_scroll_end(move |o: &Point<Points>| ctx.body_y.set(o.y.0))
            .on_scroll(move |e: &ScrollEvent| {
                ctx.body_y.set(e.offset.y.0);
                ctx.body_view_h.set(e.size.height.0);
                ctx.body_content_h.set(e.content_size.height.0);
            })
            .child(content.on_layout(move |b: &Bounds<Points>| {
                ctx.body_content_h.set(b.size.height.0);
                ctx.body_of.set(id(ctx));
            })),
    )
}

// ---------------------------------------------------------------- the review

fn review(ctx: Ctx) -> impl IntoElement {
    begin();
    // The body scrolls (j/k, PageUp/PageDown, g/G, the wheel). The session is
    // told once that the last command was drawn: when the end of the body is
    // in view, as the old app did (`review_end_drawn`); until then the review
    // can only be cancelled or scrolled.
    effect(move || {
        let (n, shown) = rev(ctx, (0, true), |r| (r.commands.len(), r.commands_shown));
        // only a terminal grows its dialogs in (`ctx.grow` stays 0 in a window)
        let grown_in = !is_terminal() || ctx.grow.get() >= 1.0;
        if n > 0 && !shown && grown_in && review_at_end(ctx) {
            send(Command::CommandsShown { dialog: id(ctx) });
        }
    });
    let is_review = move || kind(ctx) == "review";
    let blocked = move || rev(ctx, false, |r| !r.problems.is_empty());
    let unseen = move || rev(ctx, false, |r| !r.commands.is_empty() && !r.commands_shown);
    let go = move || !blocked() && !unseen();
    let recap = view()
        .flex_row()
        .gap_x(gx(28.0, 3.0))
        .child(recap_cell(
            ctx,
            move || format!("+{}", maybe(rev(ctx, None, |r| r.frees))),
            "free after cleaning",
            true,
        ))
        .child(recap_cell(
            ctx,
            move || human(rev(ctx, 0, |r| r.disk)),
            "on disk",
            false,
        ))
        .child(recap_cell(
            ctx,
            move || {
                let n = rev(ctx, 0, |r| r.items.len() + r.more);
                format!(
                    "{n} {}",
                    if n == 1 {
                        "folder or file"
                    } else {
                        "folders and files"
                    }
                )
            },
            "",
            false,
        ));
    let problems = view().child(each(
        move || rev(ctx, Vec::new(), |r| r.problems.clone()),
        |p: &String| p.clone(),
        move |p, _| warn_line(ctx, move || p.get().clone()),
    ));
    let items = view()
        .child(
            txt(ctx, || "To move".to_owned(), 12.0, |p| p.faint).font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            list(
                move || rev(ctx, 0, |r| r.items.len()),
                move |at| {
                    let item =
                        computed(move || rev(ctx, None, |r| r.items.get(at.index()).cloned()));
                    view()
                        .flex_row()
                        .items_center()
                        .min_h(gy(28.0, 1.0))
                        .border_t(px(1.0))
                        .border_t_color(ctx.c(|p| p.line_soft))
                        .child(
                            view().flex_1().child(
                                txt(
                                    ctx,
                                    move || {
                                        item.with(|i| {
                                            i.as_ref().map_or_else(String::new, |i| {
                                                format!(
                                                    "{}{}{}",
                                                    i.path,
                                                    if i.needs_admin {
                                                        " (asks for your password)"
                                                    } else {
                                                        ""
                                                    },
                                                    i.warn
                                                        .as_ref()
                                                        .map_or_else(String::new, |w| format!(
                                                            "  ·  {w}"
                                                        ))
                                                )
                                            })
                                        })
                                    },
                                    13.0,
                                    |p| p.text,
                                )
                                .truncate(),
                            ),
                        )
                        .child(txt(
                            ctx,
                            move || {
                                item.with(|i| {
                                    i.as_ref().map_or_else(String::new, |i| human(i.disk))
                                })
                            },
                            13.0,
                            |p| p.muted,
                        ))
                },
            )
            .estimated_item_size(gy(28.0, 1.0))
            .h(gy(180.0, 6.0)),
        )
        .child(txt(
            ctx,
            move || {
                let more = rev(ctx, 0, |r| r.more);
                if more > 0 {
                    format!("and {}", count(more, "more item"))
                } else {
                    String::new()
                }
            },
            12.5,
            |p| p.muted,
        ));
    let commands = view()
        .gap(px(6.0))
        .child(
            txt(
                ctx,
                move || {
                    if rev(ctx, false, |r| !r.commands.is_empty()) {
                        "Commands to run, in this order".to_owned()
                    } else {
                        String::new()
                    }
                },
                12.0,
                |p| p.faint,
            )
            .font_weight(FontWeight::SEMIBOLD),
        )
        .child(each(
            move || rev(ctx, Vec::new(), |r| r.commands.clone()),
            |c: &crate::bridge::CommandView| format!("{}{}", c.program, c.line),
            move |c, _| {
                view()
                    .gap(px(3.0))
                    .child(code_box(ctx, move || c.get().line.clone()))
                    .child(txt(
                        ctx,
                        move || {
                            let c = c.get();
                            let figure = c
                                .figure
                                .clone()
                                .unwrap_or_else(|| format!("frees up to {}", human(c.up_to)));
                            format!("{}: {figure}, via {}", c.tool, c.program)
                        },
                        12.5,
                        |p| p.muted,
                    ))
                    .child(warn_line(ctx, move || {
                        c.get().warn.clone().unwrap_or_default()
                    }))
            },
        ));
    let body = scrolling(
        ctx,
        view()
            .gap(gy(10.0, 0.0))
            .child(recap)
            .child(problems)
            .child(items)
            .child(commands),
    );
    let hint = move || {
        if blocked() {
            "Cancel, then mark what it needs"
        } else if unseen() {
            "Scroll down to unlock"
        } else {
            ""
        }
    };
    sheet(
        ctx,
        move || {
            if is_review() {
                "Review before anything moves".into()
            } else {
                "Delete for good?".into()
            }
        },
        move || {
            if is_review() {
                "Everything marked is listed here. Nothing happens until you confirm.".into()
            } else {
                "This erases everything listed right away. It cannot be undone.".into()
            }
        },
        Some(body),
        footer(vec![
            hint_view(ctx, move || hint().to_owned()),
            // only a review that holds a command with a force form shows it
            view().child(when(
                move || is_review() && rev(ctx, false, |r| r.commands.iter().any(|c| c.can_force)),
                move || {
                    button(
                        ctx,
                        move || {
                            if rev(ctx, false, |r| r.commands.iter().any(|c| c.force)) {
                                "Without --force".to_owned()
                            } else {
                                "Use --force".to_owned()
                            }
                        },
                        || Look::Plain,
                        always,
                        move || toggle_force(ctx),
                    )
                },
            )),
            // only the first dialog offers it: in the second one it is the main button
            view().child(when(is_review, move || {
                button(
                    ctx,
                    || "Delete for good…".into(),
                    || Look::Danger,
                    go,
                    move || to_irreversible(ctx),
                )
            })),
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                move || {
                    if !is_review() {
                        "Delete for good".into()
                    } else if rev(ctx, false, |r| !r.items.is_empty()) {
                        "Move to “To Be Deleted”".into()
                    } else {
                        "Run commands".into()
                    }
                },
                move || {
                    if is_review() {
                        Look::Primary
                    } else {
                        Look::Danger
                    }
                },
                go,
                move || confirm(ctx, false),
            ),
        ]),
    )
}

// ---------------------------------------------------------------- the rest

fn hint_view(ctx: Ctx, words: impl Fn() -> String + 'static) -> View {
    view().flex_1().child(txt(ctx, words, 12.0, |p| p.muted))
}

fn deleting(ctx: Ctx) -> impl IntoElement {
    begin();
    let get = move |f: fn(&DialogBody) -> Option<String>| dlg(ctx, String::new(), f);
    let share = move || {
        dlg(ctx, 0.0, |b| match b {
            DialogBody::Deleting {
                done,
                total,
                disk,
                of,
                ..
            } => Some(if *of > 0 {
                fraction(*disk, *of)
            } else {
                fraction(*done as u64, (*total).max(1) as u64)
            }),
            _ => None,
        })
    };
    let body = view()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(gx(8.0, 1.0))
                .child(super::progress::spinner(ctx, |p| p.accent))
                .child(txt(
                    ctx,
                    move || format!("{}%", (share() * 100.0).floor() as u32),
                    13.0,
                    |p| p.muted,
                )),
        )
        .child(
            view()
                .h(px(8.0))
                .rounded(px(99.0))
                .overflow_hidden()
                .bg(ctx.c(|p| p.raise))
                .child(
                    view()
                        .h_full()
                        .w(move || relative(share()))
                        .bg(ctx.c(|p| p.safe)),
                ),
        )
        .child(txt(
            ctx,
            move || {
                get(|b| {
                    if let DialogBody::Deleting { current, .. } = b {
                        Some(current.clone())
                    } else {
                        None
                    }
                })
            },
            13.0,
            |p| p.muted,
        ))
        .child(code_box(ctx, move || {
            get(|b| {
                if let DialogBody::Deleting { last_line, .. } = b {
                    last_line.clone()
                } else {
                    None
                }
            })
        }))
        .child(warn_line(ctx, move || {
            get(|b| {
                if let DialogBody::Deleting { hint, .. } = b {
                    hint.map(str::to_owned)
                } else {
                    None
                }
            })
        }));
    let phase = move || {
        dlg(ctx, "", |b| {
            if let DialogBody::Deleting { phase, .. } = b {
                Some(*phase)
            } else {
                None
            }
        })
    };
    sheet(
        ctx,
        move || match phase() {
            "moving" => "Moving to “To Be Deleted”".into(),
            "deleting" => "Deleting for good".into(),
            _ => "Running commands".into(),
        },
        move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::Deleting {
                    done,
                    total,
                    running,
                    ..
                } => Some(if running.is_none() {
                    format!("{done} of {total}")
                } else {
                    format!(
                        "command {} of {}, running",
                        (*done + 1).min((*total).max(1)),
                        (*total).max(1)
                    )
                }),
                _ => None,
            })
        },
        Some(body),
        footer(vec![
            hint_view(ctx, move || {
                if dlg(ctx, false, |b| {
                    if let DialogBody::Deleting { cancelling, .. } = b {
                        Some(*cancelling)
                    } else {
                        None
                    }
                }) {
                    "Cancelling…".into()
                } else {
                    "Working".into()
                }
            }),
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                move || {
                    phase() == "command"
                        && !dlg(ctx, false, |b| {
                            if let DialogBody::Deleting { cancelling, .. } = b {
                                Some(*cancelling)
                            } else {
                                None
                            }
                        })
                },
                move || cancel(ctx),
            ),
        ]),
    )
}

fn finish(ctx: Ctx) -> impl IntoElement {
    begin();
    let f = move |g: &dyn Fn(u64, u64, u64, u64, u64) -> String| {
        dlg(ctx, String::new(), |b| match b {
            DialogBody::Finish {
                moved,
                emptied,
                freed,
                free_before,
                free_after,
                ..
            } => Some(g(*moved, *emptied, *freed, *free_before, *free_after)),
            _ => None,
        })
    };
    let only = move || {
        dlg(ctx, false, |b| match b {
            DialogBody::Finish {
                emptied,
                moved,
                commands,
                ..
            } => Some(*emptied == 0 && *moved == 0 && !commands.is_empty()),
            _ => None,
        })
    };
    let body = view()
        .child(txt(
            ctx,
            move || {
                let ms = ctx.finish_ms.get();
                f(&move |_, _, freed, _, _| {
                    if freed > 0 {
                        format!(
                            "Congratulations! You have freed {} this session.",
                            human(super::confetti::counted(freed, ms))
                        )
                    } else {
                        "Nothing freed yet. macOS may release the space a moment later. Time Machine snapshots can also hold on to it.".to_owned()
                    }
                })
            },
            13.5,
            |p| p.text,
        ))
        .child(
            view()
                .flex_row()
                .gap_x(gx(28.0, 3.0))
                .child(recap_cell(ctx, move || f(&|_, _, _, before, _| human(before)), "free before", false))
                .child(recap_cell(ctx, move || f(&|_, _, _, _, after| human(after)), "free now", true)),
        )
        // its room stays when the words go, so nothing moves
        .child(
            view().h(gy(18.0, 1.0)).child(when(
                move || {
                    dlg(ctx, false, |b| match b {
                        DialogBody::Finish { settling, .. } => Some(*settling),
                        _ => None,
                    })
                },
                move || {
                    super::progress::working(
                        ctx,
                        || "space is being released, updating".to_owned(),
                        || None,
                    )
                },
            )),
        )
        .child(warn_line(ctx, move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::Finish { failures, first_failure, .. } if *failures > 0 => {
                    Some(format!("{} could not be moved. {}", count(*failures, "item"), first_failure.clone().unwrap_or_default()))
                }
                _ => None,
            })
        }))
        .child(warn_line(ctx, move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::Finish { hints, .. } if !hints.is_empty() => Some(hints.join("; ")),
                _ => None,
            })
        }))
        .child(each(
            move || dlg(ctx, Vec::new(), |b| if let DialogBody::Finish { commands, .. } = b { Some(commands.clone()) } else { None }),
            |c: &crate::bridge::OutcomeView| c.line.clone(),
            move |c, _| {
                view()
                    .gap(px(3.0))
                    .child(code_box(ctx, move || c.get().line.clone()))
                    .child(txt(
                        ctx,
                        move || {
                            let c = c.get();
                            format!("{}. {}", if c.ok { "Done" } else if c.cancelled { "Cancelled" } else { "Failed" }, c.note)
                        },
                        12.5,
                        |p| p.muted,
                    ))
            },
        ));
    sheet(
        ctx,
        move || {
            if only() {
                "Commands finished".into()
            } else {
                f(&|moved, emptied, _, _, _| {
                    if emptied > 0 {
                        format!("Deleted {}", human(emptied))
                    } else {
                        format!("Moved {}", human(moved))
                    }
                })
            }
        },
        move || {
            if only() {
                String::new()
            } else {
                f(&|_, emptied, _, _, _| {
                    if emptied > 0 {
                        "Gone for good.".to_owned()
                    } else {
                        "It is in “To Be Deleted”. Nothing is erased yet.".to_owned()
                    }
                })
            }
        },
        Some(scrolling(ctx, body.gap(gy(10.0, 0.0)))),
        footer(vec![
            hint_view(ctx, String::new),
            // only a finish with a failed forceable command offers a retry
            view().child(when(
                move || {
                    dlg(ctx, false, |b| {
                        if let DialogBody::Finish { can_retry, .. } = b {
                            Some(*can_retry)
                        } else {
                            None
                        }
                    })
                },
                move || {
                    button(
                        ctx,
                        || "Retry with --force…".into(),
                        || Look::Plain,
                        always,
                        || send(Command::RetryForced),
                    )
                },
            )),
            button(
                ctx,
                || "Done".into(),
                || Look::Primary,
                always,
                move || confirm(ctx, false),
            ),
        ]),
    )
}

fn simple(
    ctx: Ctx,
    title: &'static str,
    sub: impl Fn() -> String + 'static,
    buttons: Vec<View>,
) -> impl IntoElement {
    let mut row = vec![hint_view(ctx, String::new)];
    row.extend(buttons);
    sheet(ctx, move || title.to_owned(), sub, None, footer(row))
}

fn confirm_forever(ctx: Ctx) -> impl IntoElement {
    simple(
        ctx,
        "Delete for good?",
        move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::ConfirmForever {
                    name,
                    count: n,
                    disk,
                } => Some(format!(
                    "{}, {} on disk. It cannot be undone.",
                    name.clone().unwrap_or_else(|| count(*n, "item")),
                    human(*disk)
                )),
                _ => None,
            })
        },
        vec![
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                || "Delete for good".into(),
                || Look::Danger,
                always,
                move || confirm(ctx, false),
            ),
        ],
    )
}

fn check_updates(ctx: Ctx) -> impl IntoElement {
    simple(
        ctx,
        "Check for updates?",
        move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::CheckUpdates { text } => Some(text.clone()),
                _ => None,
            })
        },
        vec![
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                || "Check".into(),
                || Look::Primary,
                always,
                move || confirm(ctx, false),
            ),
        ],
    )
}

fn confirm_restore(ctx: Ctx) -> impl IntoElement {
    simple(
        ctx,
        "Restore with your password?",
        move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::ConfirmRestore { name, original } => Some(format!(
                    "{name} goes back to {original} and is given back to its owner. macOS asks for your password."
                )),
                _ => None,
            })
        },
        vec![
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                || "Restore".into(),
                || Look::Plain,
                always,
                move || confirm(ctx, false),
            ),
        ],
    )
}

fn quit_warning(ctx: Ctx) -> impl IntoElement {
    begin();
    simple(
        ctx,
        "Items are still waiting",
        move || {
            dlg(ctx, String::new(), |b| match b {
                DialogBody::QuitWarning { count: n, disk } => Some(format!(
                    "{}, {}, in “To Be Deleted” still take up space. They stay there if you quit.",
                    count(*n, "item"),
                    human(*disk)
                )),
                _ => None,
            })
        },
        vec![
            button(
                ctx,
                || "Stay".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                || "Quit anyway".into(),
                || Look::Primary,
                always,
                move || confirm(ctx, false),
            ),
        ],
    )
}

fn notice(ctx: Ctx) -> impl IntoElement {
    begin();
    simple(
        ctx,
        "Note",
        move || {
            dlg(ctx, String::new(), |b| {
                if let DialogBody::Notice { text } = b {
                    Some(text.clone())
                } else {
                    None
                }
            })
        },
        vec![button(
            ctx,
            || "OK".into(),
            || Look::Primary,
            always,
            move || confirm(ctx, false),
        )],
    )
}

fn manual(ctx: Ctx) -> impl IntoElement {
    begin();
    let body = view().child(each(
        move || {
            dlg(ctx, Vec::new(), |b| {
                if let DialogBody::Manual { lines, .. } = b {
                    Some(lines.clone())
                } else {
                    None
                }
            })
        },
        |l: &String| l.clone(),
        move |l, _| code_box(ctx, move || l.get().clone()),
    ));
    sheet(
        ctx,
        || "Run these yourself".into(),
        move || {
            dlg(ctx, String::new(), |b| {
                if let DialogBody::Manual { reason, .. } = b {
                    Some(reason.clone())
                } else {
                    None
                }
            })
        },
        Some(scrolling(ctx, body)),
        footer(vec![
            hint_view(ctx, move || {
                if dlg(ctx, false, |b| {
                    if let DialogBody::Manual { copied, .. } = b {
                        Some(*copied)
                    } else {
                        None
                    }
                }) {
                    "Copied".into()
                } else {
                    String::new()
                }
            }),
            button(
                ctx,
                || "Cancel".into(),
                || Look::Plain,
                always,
                move || cancel(ctx),
            ),
            button(
                ctx,
                || "Copy".into(),
                || Look::Plain,
                always,
                || send(Command::ManualCopy),
            ),
            button(
                ctx,
                || "I ran the commands".into(),
                || Look::Primary,
                always,
                || send(Command::ManualRan),
            ),
        ]),
    )
}

/// The explicit question: a second sheet over the dialog, with its own words
/// from the session. Only "Yes" (or the `y` key) gives the yes.
fn question(ctx: Ctx) -> impl IntoElement {
    begin_ask();
    let words = move |f: fn(&NativePrompt) -> String| {
        ctx.asking.with(|a| a.as_ref().map_or_else(String::new, f))
    };
    sheet(
        ctx,
        move || words(|p| p.title.clone()),
        move || words(|p| p.body.lines().next().unwrap_or("").to_owned()),
        None,
        footer(vec![
            hint_view(ctx, || "Press y for yes, n or Esc for no".into()),
            button(
                ctx,
                || "No".into(),
                || Look::Plain,
                always,
                move || answer(ctx, false),
            ),
            button(
                ctx,
                || "Yes".into(),
                || Look::Danger,
                always,
                move || answer(ctx, true),
            ),
        ]),
    )
}

/// Every dialog, each shown while its kind is the one open.
pub fn overlay(ctx: Ctx) -> View {
    let when_kind = move |kinds: &'static [&'static str]| move || kinds.contains(&kind(ctx));
    view()
        .child(when(when_kind(&["review", "irreversible"]), move || {
            review(ctx)
        }))
        .child(when(when_kind(&["deleting"]), move || deleting(ctx)))
        .child(when(when_kind(&["finish"]), move || finish(ctx)))
        .child(when(when_kind(&["check_updates"]), move || {
            check_updates(ctx)
        }))
        .child(when(when_kind(&["confirm_forever"]), move || {
            confirm_forever(ctx)
        }))
        .child(when(when_kind(&["confirm_restore"]), move || {
            confirm_restore(ctx)
        }))
        .child(when(when_kind(&["quit_warning"]), move || {
            quit_warning(ctx)
        }))
        .child(when(when_kind(&["notice"]), move || notice(ctx)))
        .child(when(when_kind(&["manual"]), move || manual(ctx)))
        .child(when(
            move || ctx.asking.with(Option::is_some),
            move || question(ctx),
        ))
}

// ---------------------------------------------------------------- the tray

/// `.tray`: what is marked and what it frees, with the way to the review.
///
/// It is part of the layout, not a layer over it: the page above gives it its
/// own height (so it never hides the last row) and gets it back when nothing
/// is marked. It slides up when it comes in; the page's change of height and
/// its going away are `animate_layout`s set by the caller (`app::tray_toggle`).
pub fn tray(ctx: Ctx) -> View {
    let t = move |f: fn(&crate::bridge::TrayView) -> String| {
        read(ctx.snap, String::new(), |s| f(&s.tray))
    };
    // One text, so nothing in the bar depends on a flexible child (a terminal
    // sizes those by their content): the gain, then what is marked.
    let words = move || {
        t(|tray| {
            let mut line = format!("+{}   {} marked", maybe(tray.frees), tray.marked);
            if tray.docker > 0 {
                line.push_str(&format!(" · {} in Docker", count(tray.docker, "item")));
            }
            if tray.snapshots > 0 {
                line.push_str(&format!(" · {}", count(tray.snapshots, "snapshot")));
            }
            line
        })
    };
    // `--no-animation`: a motion that never plays stays at rest.
    let slide = motion();
    if read(ctx.snap, true, |s| s.animate) {
        slide.entering(MotionPreset::SlideInUp);
    }
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(gx(24.0, 3.0))
        .mx(gx(26.0, 0.0))
        .mt(gy(8.0, 0.0))
        .mb(gy(18.0, 0.0))
        .px(gx(16.0, 2.0))
        .py(gy(10.0, 0.0))
        .rounded(px(if is_terminal() { 0.0 } else { 14.0 }))
        .bg(ctx.c(|p| p.raise))
        .border_1()
        .border_color(ctx.c(|p| p.line))
        .bind_motion(&slide)
        .child(txt(ctx, words, 16.0, |p| p.text).font_weight(FontWeight::SEMIBOLD))
        .child(btn(ctx, "Review", true, || send(Command::OpenReview)))
}
