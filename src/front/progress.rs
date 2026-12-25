//! The progress the old front ends showed (`reference/ratatui/ui/*.rs`,
//! `gui-web/src/Reading.svelte`): a spinner, a bar that fills when the number
//! of steps is known and sweeps when it is not, and the line that joins them
//! to what is being read. One clock (`Ctx::clock`, 100 ms) moves all of them,
//! and only while something is busy, so an idle app wakes nothing.

use nsh_core::prelude::*;

use super::icons::ascii;
use super::theme::Palette;
use super::ui::*;
use crate::bridge::{DialogBody, Snapshot, WorkView};

const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const SPINNER_ASCII: [&str; 4] = ["|", "/", "-", "\\"];
const EIGHTHS: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

/// The spinner's frame at `clock`.
pub fn frame(clock: u64) -> &'static str {
    if ascii() {
        SPINNER_ASCII[(clock % SPINNER_ASCII.len() as u64) as usize]
    } else {
        SPINNER[(clock % SPINNER.len() as u64) as usize]
    }
}

/// A bar exactly `width` characters wide, filled to `frac` (clamped, NaN = 0).
pub fn bar_text(frac: f64, width: usize) -> String {
    let frac = if frac.is_nan() {
        0.0
    } else {
        frac.clamp(0.0, 1.0)
    };
    if ascii() {
        let on = (frac * width as f64).round() as usize;
        return (0..width)
            .map(|i| if i < on.min(width) { '#' } else { ' ' })
            .collect();
    }
    let total = (frac * (width * 8) as f64).round() as usize;
    let full = (total / 8).min(width);
    let rem = if full == width { 0 } else { total % 8 };
    (0..width)
        .map(|i| match i {
            i if i < full => EIGHTHS[8],
            i if i == full => EIGHTHS[rem],
            _ => EIGHTHS[0],
        })
        .collect()
}

/// A bar of unknown length: a lit block moving back and forth.
pub fn marquee_text(clock: u64, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let (off, on) = if ascii() {
        (' ', '#')
    } else {
        (EIGHTHS[0], EIGHTHS[8])
    };
    let block = (width / 4).clamp(1, width);
    let span = width - block;
    let pos = if span == 0 {
        0
    } else {
        let t = (clock as usize) % (2 * span);
        if t <= span { t } else { 2 * span - t }
    };
    (0..width)
        .map(|i| if i >= pos && i < pos + block { on } else { off })
        .collect()
}

/// Something is being read or counted: the clock runs.
pub fn busy(s: &Snapshot) -> bool {
    s.status.scanning
        || s.status.apps.is_some()
        || s.status.tools.is_some()
        || s.status.building.is_some()
        || s.explorer.scanning
        || s.home.as_ref().is_some_and(|h| h.scanning)
        || s.docker
            .as_ref()
            .is_some_and(|d| d.status.reading.is_some())
        || s.time_machine
            .as_ref()
            .is_some_and(|t| t.work.is_some() || t.rows.iter().any(|r| r.state == "measuring"))
        || s.browse.as_ref().is_some_and(|b| b.loading)
        || s.dialog.as_ref().is_some_and(|d| {
            matches!(
                d.body,
                DialogBody::Deleting { .. } | DialogBody::Finish { settling: true, .. }
            )
        })
}

/// The spinner's current frame.
pub fn spinner(ctx: Ctx, color: fn(&Palette) -> u32) -> Text {
    text(move || frame(ctx.clock.get()).to_owned())
        .text_size(font(13.0))
        .text_color(ctx.c(color))
}

/// A bar: filled to `frac`, or sweeping when it is `None`. A terminal draws
/// eighths of a cell; a window a rounded track.
pub fn bar(ctx: Ctx, cells: usize, frac: impl Fn() -> Option<f64> + Copy + 'static) -> View {
    if is_terminal() {
        return view().child(
            text(move || match frac() {
                Some(f) => bar_text(f, cells),
                None => marquee_text(ctx.clock.get(), cells),
            })
            .text_color(ctx.c(|p| p.accent)),
        );
    }
    view()
        .w(px(cells as f32 * 9.0))
        .h(px(5.0))
        .rounded(px(3.0))
        .bg(ctx.c(|p| p.line_soft))
        .overflow_hidden()
        .child(
            view()
                .h_full()
                .rounded(px(3.0))
                .bg(ctx.c(|p| p.accent))
                .w(move || relative(frac().map_or(0.3, |f| f.clamp(0.0, 1.0) as f32)))
                .ml(move || {
                    relative(if frac().is_some() {
                        0.0
                    } else {
                        // a triangle wave over 0.0..0.7
                        let t = (ctx.clock.get() % 14) as f32;
                        (if t <= 7.0 { t } else { 14.0 - t }) / 10.0
                    })
                }),
        )
}

/// The spinner, `words`, and a bar: what the old status lines said while
/// something is read. `frac` is `None` when the number of steps is unknown.
pub fn working(
    ctx: Ctx,
    words: impl Fn() -> String + 'static,
    frac: impl Fn() -> Option<f64> + Copy + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(gx(8.0, 1.0))
        .child(spinner(ctx, |p| p.accent))
        .child(txt(ctx, words, 13.0, |p| p.muted))
        .child(bar(ctx, 10, frac))
}

/// What is being read, from the session's `Work`: `phase done/total` and a
/// bar; nothing while there is no work.
pub fn reading(ctx: Ctx, work: impl Fn() -> Option<WorkView> + Copy + 'static) -> View {
    view().child(when(
        move || work().is_some(),
        move || {
            working(
                ctx,
                move || {
                    work().map_or_else(String::new, |w| {
                        if w.total > 0 {
                            format!("{} {}/{}", w.phase, w.done, w.total)
                        } else {
                            format!("{}…", w.phase)
                        }
                    })
                },
                move || {
                    work().and_then(|w| (w.total > 0).then_some(w.done as f64 / w.total as f64))
                },
            )
        },
    ))
}
