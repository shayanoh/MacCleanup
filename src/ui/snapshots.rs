//! The Time Machine page. It looks like the Docker page: a colored heading
//! bar that is also the select-all row, then one row per local snapshot with
//! a mark box, an icon, a safety dot, its date, what deleting it would free
//! (a range, once measured) and its kind. The total held by all snapshots is
//! the headline says
//! what deleting them frees as far as it is measured; the scan's own figure
//! is worded as what it is, files also in snapshots.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{
    ACCENT, CAUTION, DANGER, DIM, SAFE, SELECTED_BG, fit, fit_pad, pad, panel, right, safety_color,
    safety_dot, wrap_text,
};
use crate::anim;
use crate::app::App;
use crate::fmt::human_size;
use crate::glyphs::GlyphMode;
use crate::safety::Safety;
use crate::snapshots::Snapshot;
use crate::snapshots::describe::{
    Cell, also_line, cell, count, empty, headline, held_range, kind, measuring, when,
};

/// What a snapshot's size cell says in this front end.
fn cell_words(cell: Cell) -> (String, Style) {
    let plain = Style::default();
    let busy = plain.fg(CAUTION);
    let dim = plain.fg(DIM);
    match cell {
        Cell::Blank => ("-".to_string(), dim),
        Cell::NotMeasured => ("press m".to_string(), dim),
        Cell::Queued => ("queued".to_string(), busy),
        Cell::Waiting => ("waiting...".to_string(), busy),
        Cell::Mounting => ("mounting...".to_string(), busy),
        Cell::Measuring { files, bytes } => (
            format!("{} files, {}", count(files), human_size(bytes)),
            busy,
        ),
        Cell::Measured(h) => (held_range(&h, human_size), plain),
    }
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let g = app.glyphs;
    let block = panel(&g, format!(" {} Time Machine snapshots ", g.nav(6)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 8 || inner.width < 30 {
        return;
    }
    let width = inner.width as usize;
    let accent = Style::default().fg(ACCENT);
    let dim = Style::default().fg(DIM);
    // The headline and the explanation keep their rows by the width alone, so
    // that neither a measurement nor the scan's figure moves the list. Both
    // are under 120 characters at their longest.
    let kept = if width < 120 { 2 } else { 1 };
    let wrapped = |text: String| -> Vec<String> {
        let text = if g.mode == GlyphMode::Ascii {
            text.replace('\u{b7}', g.dot())
        } else {
            text
        };
        let mut rows = wrap_text(&text, width);
        rows.resize(kept, String::new());
        rows
    };
    let head = wrapped(headline(&app.snaps, human_size));
    let also = wrapped(also_line(app.session.also_in_snapshots(), human_size).unwrap_or_default());
    let mut y = inner.y;
    let mut row = |frame: &mut Frame, line: Line<'static>| {
        frame.render_widget(Paragraph::new(line), Rect::new(inner.x, y, inner.width, 1));
        y += 1;
    };
    for text in head {
        row(frame, Line::from(Span::styled(text, accent)));
    }
    let settling = if app.snaps.settle.active(app.tick) {
        " (space is being released, updating)"
    } else {
        ""
    };
    row(
        frame,
        Line::from(vec![
            Span::styled("free now ", dim),
            Span::styled(
                human_size(app.free_now),
                Style::default().fg(SAFE).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    " {} at start {}{settling}",
                    g.dot(),
                    human_size(app.accounting.free_at_start())
                ),
                dim,
            ),
        ]),
    );
    for text in also {
        row(frame, Line::from(Span::styled(text, dim)));
    }
    row(frame, status_line(app));
    // The column header, then the list down to the hints.
    let head_y = y + 1;
    app.layout.list_top = head_y;
    app.layout.list_rows = (inner.y + inner.height).saturating_sub(head_y + 1);
    app.ensure_visible();

    // Columns: cursor, mark box, icon, safety dot, name, size, kind.
    let size_w = 20;
    let kind_w = 14;
    let prefix_w = 2 + 2 + 2 + 2;
    let name_w = width.saturating_sub(prefix_w + size_w + kind_w + 2).max(8);
    let header = format!(
        "{}{} {} {}",
        " ".repeat(prefix_w),
        pad("Snapshot".to_string(), name_w),
        right("Frees (about)", size_w),
        pad("Kind".to_string(), kind_w)
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            fit(&header, width, &g),
            Style::default().fg(DIM).add_modifier(Modifier::BOLD),
        )),
        Rect::new(inner.x, head_y - 1, inner.width, 1),
    );

    let list = Rect::new(inner.x, head_y, inner.width, app.layout.list_rows);
    if let Some((text, failed)) = empty(&app.snaps) {
        let color = if failed { DANGER } else { DIM };
        frame.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(color)),
            list,
        );
    } else {
        // Row 0 is the heading, row n the n-th snapshot.
        let start = app.snap_offset.min(app.snaps.rows());
        let end = (start + list.height as usize).min(app.snaps.rows());
        let lines: Vec<Line> = (start..end)
            .map(|row| {
                let selected = row == app.snap_cursor;
                let line = if row == 0 {
                    heading_line(app, width, selected)
                } else {
                    snapshot_line(app, row - 1, selected, [name_w, size_w, kind_w])
                };
                if selected && row > 0 {
                    line.style(
                        Style::default()
                            .bg(SELECTED_BG)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    line
                }
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), list);
    }

    let hints = format!(
        "space mark {d} a mark all {d} m/M measure {d} d review & delete {d} r reread",
        d = g.dot()
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            fit(&hints, width, &g),
            Style::default().fg(DIM),
        )),
        Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1),
    );
}

/// What the page is doing, like the Explorer's scan line: a spinner and a
/// moving bar while it reads or measures, a check mark when it is idle.
fn status_line(app: &App) -> Line<'static> {
    let g = &app.glyphs;
    let busy = |text: String| {
        let idx = anim::spinner_frame(app.tick, g.spinner().len());
        Line::from(vec![
            Span::styled(g.spinner()[idx].to_string(), Style::default().fg(ACCENT)),
            Span::raw(format!(" {text} ")),
            Span::styled(
                crate::fmt::marquee(app.tick, 10, g),
                Style::default().fg(ACCENT),
            ),
        ])
    };
    if let Some(m) = measuring(&app.snaps, app.tick) {
        let found = if m.files == 0 {
            "mounting".to_string()
        } else {
            format!(
                "{} files {} {} found",
                count(m.files),
                g.dot(),
                human_size(m.bytes)
            )
        };
        let queued = match m.queued {
            0 => String::new(),
            n => format!(" {} {n} queued", g.dot()),
        };
        return busy(format!(
            "measuring snapshot {} of {}{} {found} {} {}{queued}",
            m.index + 1,
            m.of,
            g.ellipsis(),
            g.dot(),
            crate::fmt::duration(std::time::Duration::from_secs(m.secs)),
        ));
    }
    if app.snaps.job.pending {
        return busy(format!("reading the snapshots{}", g.ellipsis()));
    }
    Line::from(vec![
        Span::styled(g.check().to_string(), Style::default().fg(SAFE)),
        Span::raw(format!(
            " {} Time Machine snapshot(s) {} {} measured",
            app.snaps.items.iter().filter(|s| s.date.is_some()).count(),
            g.dot(),
            app.snaps.sizes.len()
        )),
    ])
}

/// The colored bar over the snapshots. Its box is "all marked": space on it
/// marks or unmarks every Time Machine snapshot. Underlined while selected,
/// since its background is already a color.
fn heading_line(app: &App, width: usize, selected: bool) -> Line<'static> {
    let g = &app.glyphs;
    let ids: Vec<String> = app.snaps.items.iter().filter_map(Snapshot::id).collect();
    let marked = ids.iter().filter(|id| app.tool_marks.contains(*id)).count();
    let all = !ids.is_empty() && marked == ids.len();
    let cursor = if selected { g.cursor() } else { " " };
    let boxed = if all { g.marked() } else { g.unmarked() };
    let mut text = format!(
        "{cursor} {boxed} TIME MACHINE   {} {}",
        ids.len(),
        if ids.len() == 1 {
            "snapshot"
        } else {
            "snapshots"
        }
    );
    if marked > 0 {
        text.push_str(&format!("   {marked} marked"));
    }
    let mut style = Style::default()
        .fg(Color::Black)
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD);
    if selected {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    Line::from(Span::styled(fit_pad(&text, width, g), style))
}

fn snapshot_line(
    app: &App,
    i: usize,
    selected: bool,
    [name_w, size_w, kind_w]: [usize; 3],
) -> Line<'static> {
    let g = &app.glyphs;
    let snap = &app.snaps.items[i];
    let ours = snap.date.is_some();
    let marked = snap.id().is_some_and(|id| app.tool_marks.contains(&id));
    let (size, size_style) = cell_words(cell(&app.snaps, snap));
    let label = snap.date.as_deref().map_or_else(|| snap.name.clone(), when);
    let safety = if ours {
        Safety::Safe
    } else {
        Safety::Protected
    };
    let dim = Style::default().fg(DIM);
    let (mark_glyph, mark_style) = if !ours {
        (" ", dim)
    } else if marked {
        (g.marked(), Style::default().fg(Color::Magenta))
    } else {
        (g.unmarked(), Style::default().fg(Color::Magenta))
    };
    let name_style = if marked {
        Style::default()
            .fg(Color::Magenta)
            .add_modifier(Modifier::BOLD)
    } else if ours {
        Style::default().fg(Color::Blue)
    } else {
        dim
    };
    let cursor = if selected { g.cursor() } else { " " };
    let icon = if ours { g.snapshot() } else { g.locked() };
    let kind = kind(snap);
    Line::from(vec![
        Span::styled(format!("{cursor} "), Style::default().fg(ACCENT)),
        Span::styled(format!("{mark_glyph} "), mark_style),
        Span::styled(format!("{icon} "), Style::default().fg(ACCENT)),
        Span::styled(
            format!("{} ", safety_dot(g, safety)),
            Style::default().fg(safety_color(safety)),
        ),
        Span::styled(pad(fit(&label, name_w, g), name_w), name_style),
        Span::styled(format!(" {}", right(&size, size_w)), size_style),
        Span::styled(format!(" {}", pad(kind.to_string(), kind_w)), dim),
    ])
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use crate::app::{Action, Screen};
    use crate::snapshots::{Held, Snapshot};
    use crate::testutil::env;

    #[test]
    fn the_first_measurement_does_not_move_the_list() {
        let mut e = env(&[("a", 10)]);
        e.app.update(Action::GoTo(Screen::Snapshots));
        let date = "2026-01-01-000000".to_string();
        for width in [80, 100, 120, 160] {
            e.app.snaps.sizes.clear();
            e.app.snaps.items = vec![
                Snapshot {
                    name: format!("com.apple.TimeMachine.{date}.local"),
                    date: Some(date.clone()),
                },
                Snapshot {
                    name: "com.apple.TimeMachine.2026-01-02-000000.local".into(),
                    date: Some("2026-01-02-000000".into()),
                },
            ];
            let mut t = Terminal::new(TestBackend::new(width, 30)).unwrap();
            t.draw(|f| crate::ui::draw(f, &mut e.app)).unwrap();
            let before = e.app.layout.list_top;
            let held = Held {
                low: 100_000_000_000,
                high: 120_000_000_000,
            };
            e.app.snaps.sizes.insert(date.clone(), held);
            t.draw(|f| crate::ui::draw(f, &mut e.app)).unwrap();
            assert_eq!(e.app.layout.list_top, before, "{width} wide");
        }
    }
}
