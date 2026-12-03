use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{ACCENT, CAUTION, DANGER, DIM, SAFE, SELECTED_BG, fit, fit_pad, panel, right};
use crate::anim;
use crate::app::{App, Focus, HomeRow};
use crate::fmt::{both_usage, eighths_bar, human_size};
use crate::session::{HomeSummary, ReminderKind, reminder_text};

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let g = app.glyphs;
    let block = panel(&g, format!(" {} Home ", g.nav(0)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 10 || inner.height < 6 {
        return;
    }

    let home = app.session.home_summary();
    let banner = app.fda_missing || home.denied > 0;
    let banner_h = if banner { 4.min(inner.height / 2) } else { 0 };
    let [content, banner_area] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(banner_h)]).areas(inner);
    let width = content.width as usize;

    let total = home.total.max(1);
    let free = app.free_shown.value().max(0.0) as u64;
    let frac = (free as f64 / total as f64).clamp(0.0, 1.0);
    let free_color = if frac > 0.2 {
        SAFE
    } else if frac > 0.1 {
        CAUTION
    } else {
        DANGER
    };

    // What is always drawn: free space, the bar, the scan line, the
    // reminders. The rest takes what height is left, in this order.
    let mut room = (content.height as usize)
        .saturating_sub(2 + usize::from(home.total > 0) + home.reminders.len());
    let mut take = |lines: usize| {
        let fits = lines <= room;
        if fits {
            room -= lines;
        }
        fits
    };
    let heading = take(2); // "Biggest folders" and at least one of them
    let legend = home.total > 0 && take(2);
    let more_folders = if heading {
        home.folders.len().saturating_sub(1).min(room)
    } else {
        0
    };
    room -= more_folders;
    let mut take = |lines: usize| {
        let fits = lines <= room;
        if fits {
            room -= lines;
        }
        fits
    };
    let used_line = take(1);
    let gap_above = take(1);
    let title = take(1);
    let gap_below = take(1);

    let bold = Style::default().fg(ACCENT).add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line> = Vec::new();
    if title {
        lines.push(Line::from(Span::styled("Disk", bold)));
    }
    lines.push(Line::from(vec![
        Span::raw("Free "),
        Span::styled(
            human_size(free),
            Style::default().fg(free_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" / {}", human_size(home.total)),
            Style::default().fg(DIM),
        ),
    ]));
    let colors = [ACCENT, CAUTION, DIM, free_color];
    if home.total > 0 {
        lines.push(split_bar(app, &home, width.saturating_sub(2), colors));
    }
    if legend {
        lines.extend(legend_lines(app, &home, width, colors));
    }
    if used_line {
        lines.push(Line::from(format!(
            "Used {}   {} pending {}",
            human_size(home.total.saturating_sub(free)),
            g.pending(),
            both_usage(app.accounting.pending())
        )));
    }
    if gap_above {
        lines.push(Line::raw(""));
    }
    lines.push(scan_line(app, &home));
    if gap_below {
        lines.push(Line::raw(""));
    }

    // Rows that open something: (line number, what).
    let mut rows: Vec<(usize, HomeRow)> = Vec::new();
    if heading {
        lines.push(Line::from(Span::styled("Biggest folders", bold)));
        if home.folders.is_empty() {
            lines.push(Line::from(Span::styled(
                "(nothing scanned yet)",
                Style::default().fg(DIM),
            )));
        }
    }
    let shown = if heading { 1 + more_folders } else { 0 };
    let biggest = home.folders.first().map_or(1, |f| f.disk).max(1);
    for folder in home.folders.iter().take(shown) {
        let name_w = width.saturating_sub(38).clamp(6, 22);
        let name = folder.name.to_string_lossy();
        rows.push((lines.len(), HomeRow::Folder(folder.path.clone())));
        lines.push(Line::from(vec![
            Span::styled(format!("{} ", g.folder()), Style::default().fg(ACCENT)),
            Span::raw(fit_pad(&name, name_w, &g)),
            Span::styled(
                format!(
                    " {} ",
                    eighths_bar(folder.disk as f64 / biggest as f64, 10, &g)
                ),
                Style::default().fg(CAUTION),
            ),
            Span::raw(right(&human_size(folder.size), 9)),
            Span::styled(
                format!(" {}", right(&human_size(folder.disk), 9)),
                Style::default().fg(DIM),
            ),
        ]));
    }
    for reminder in &home.reminders {
        let color = match reminder.kind {
            ReminderKind::Held => CAUTION,
            _ => ACCENT,
        };
        let text = reminder_text(reminder, human_size, "ToBeDeleted");
        let arrow = format!(" {}", g.arrow());
        rows.push((lines.len(), HomeRow::Reminder(reminder.kind)));
        lines.push(Line::from(vec![
            Span::styled(
                fit(&text, width.saturating_sub(arrow.chars().count() + 2), &g),
                Style::default().fg(color),
            ),
            Span::styled(arrow, Style::default().fg(DIM)),
        ]));
    }

    // The cursor column.
    app.home_hits = rows
        .iter()
        .filter(|(i, _)| *i < content.height as usize)
        .map(|(i, row)| {
            let y = content.y + *i as u16;
            (Rect::new(content.x, y, content.width, 1), row.clone())
        })
        .collect();
    let selected = (app.focus == Focus::Main)
        .then(|| app.home_cursor().cloned())
        .flatten();
    for (i, row) in &rows {
        let on = selected.as_ref() == Some(row);
        let mark = if on { g.cursor() } else { " " };
        let line = &mut lines[*i];
        line.spans.insert(
            0,
            Span::styled(format!("{mark} "), Style::default().fg(ACCENT)),
        );
        if on {
            line.style = Style::default()
                .bg(SELECTED_BG)
                .add_modifier(Modifier::BOLD);
        }
    }
    frame.render_widget(Paragraph::new(lines), content);

    if banner && banner_h > 0 {
        let unread = match home.denied {
            0 => String::new(),
            1 => "1 folder could not be read. ".to_string(),
            n => format!("{n} folders could not be read. "),
        };
        // Unread folders alone do not show that access is off.
        let text = if app.fda_missing {
            format!(
                "{} Full Disk Access is off. {unread}Grant it to your terminal app in System Settings > Privacy & Security > Full Disk Access, then restart MacCleanup.",
                g.warn()
            )
        } else {
            format!("{} {unread}", g.warn())
        };
        frame.render_widget(
            Paragraph::new(text)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(CAUTION)),
            banner_area,
        );
    }
}

/// The used space in slices, then the free space, `width` cells in all.
fn split_bar(app: &App, home: &HomeSummary, width: usize, colors: [Color; 4]) -> Line<'static> {
    let s = home.split;
    let total = home.total.max(1);
    let cells =
        |bytes: u64| ((bytes.min(total) as f64 / total as f64) * width as f64).round() as usize;
    // Cumulative, so rounding never makes the bar longer or shorter.
    let ends = [
        cells(s.yours - s.also),
        cells(s.yours),
        cells(s.yours + s.other),
        width,
    ];
    let glyphs = app.glyphs.slices();
    let mut from = 0;
    Line::from(
        ends.iter()
            .enumerate()
            .map(|(i, &end)| {
                let n = end.saturating_sub(from);
                from = end.max(from);
                Span::styled(glyphs[i].repeat(n), Style::default().fg(colors[i]))
            })
            .collect::<Vec<_>>(),
    )
}

fn legend_lines(
    app: &App,
    home: &HomeSummary,
    width: usize,
    colors: [Color; 4],
) -> [Line<'static>; 2] {
    let g = &app.glyphs;
    let glyphs = g.slices();
    let s = home.split;
    let yours = home.root_label.as_deref().unwrap_or("your folder");
    let rest = if home.scanning {
        "everything else (not all counted yet)"
    } else {
        "everything else"
    };
    let entry = |i: usize, text: String| {
        [
            Span::styled(format!("{} ", glyphs[i]), Style::default().fg(colors[i])),
            Span::raw(format!("{text}  ")),
        ]
    };
    let mut first = entry(
        0,
        fit(&format!("{yours} {}", human_size(s.yours)), width, g),
    )
    .to_vec();
    if s.also > 0 {
        first.extend(entry(
            1,
            format!("of it also in snapshots {}", human_size(s.also)),
        ));
    }
    let mut second = entry(2, format!("{rest} {}", human_size(s.other))).to_vec();
    second.extend(entry(3, "free".to_string()));
    [Line::from(first), Line::from(second)]
}

fn scan_line(app: &App, home: &HomeSummary) -> Line<'static> {
    let g = &app.glyphs;
    let (mark, color, words) = if home.scanning {
        let frame = anim::spinner_frame(app.tick, g.spinner().len());
        (g.spinner()[frame], ACCENT, "Scanning")
    } else {
        (g.check(), SAFE, "Scan complete")
    };
    Line::from(vec![
        Span::styled(mark.to_string(), Style::default().fg(color)),
        Span::raw(format!(
            " {words} {} {} files {} {} ({} on disk)",
            g.dot(),
            home.files,
            g.dot(),
            human_size(home.bytes),
            human_size(home.scanned_disk)
        )),
    ])
}
