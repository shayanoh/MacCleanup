//! The Docker page, drawn like Caches & Projects: totals and status lines,
//! the filter box, coloured section bands, the Explorer's column look, a
//! graph over a Details pane. One list, no tabs: what holds what is shown
//! by indentation.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line as TextLine, Span};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};

use super::explorer::{Cols, value_style};
use super::graph::{self, GraphData};
use super::targets::{highlight, work_text};
use super::{
    ACCENT, DIM, SELECTED_BG, fit, fit_pad, fit_start, panel, right, safety_color, safety_dot,
    text_width,
};
use crate::anim;
use crate::app::{App, GraphMode};
use crate::docker::describe::{self, Detail, RowFrees};
use crate::docker::view::{DKind, DLine, DSection, DSort};
use crate::filter::{self, Query};
use crate::fmt::{ago, eighths_bar, human_size, now_secs};
use crate::glyphs::Glyphs;
use crate::scan::Row;

/// Below this width the side pane would be unreadable, so only the list shows.
const SIDE_MIN_TOTAL: u16 = 76;
/// "Last used ▼" must fit.
const LAST_USED_W: usize = 11;
const NUM_W: usize = 9;

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    if area.width >= SIDE_MIN_TOTAL {
        let [list, side] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Percentage(app.graph_pct.max(30)),
        ])
        .areas(area);
        render_list(frame, list, app);
        render_side(frame, side, app).store(app);
    } else {
        render_list(frame, area, app);
    }
}

/// Names never get less than this many columns; the Created column, then
/// Last used, and the share bar before them, give way instead.
const MIN_NAME_W: usize = 16;

/// The Explorer's columns plus which of Docker's optional ones fit.
struct DCols {
    base: Cols,
    last_used: bool,
    created: bool,
}

impl std::ops::Deref for DCols {
    type Target = Cols;
    fn deref(&self) -> &Cols {
        &self.base
    }
}

/// Size, Frees, then Last used and Created if they fit (no On disk column:
/// Docker has one size). The share bar goes first when the pane is narrow.
fn docker_cols(width: u16, g: &Glyphs) -> DCols {
    let (icon_w, mark_w, prefix_w) = super::explorer::prefix_widths(g);
    let cw = width.saturating_sub(1) as usize; // last column: scrollbar
    let size_frees = 2 * (1 + NUM_W);
    let (last, created) = (1 + LAST_USED_W, 1 + NUM_W);
    let room = cw.saturating_sub(prefix_w + size_frees);
    let (last_used, created_on) = if room >= last + created + MIN_NAME_W {
        (true, true)
    } else if room >= last + MIN_NAME_W {
        (true, false)
    } else {
        (false, false)
    };
    let numbers =
        size_frees + if last_used { last } else { 0 } + if created_on { created } else { 0 };
    let show_share = cw >= prefix_w + numbers + 9 + MIN_NAME_W;
    let fixed = prefix_w + numbers + if show_share { 9 } else { 0 };
    DCols {
        base: Cols {
            icon_w,
            mark_w,
            prefix_w,
            name_w: cw.saturating_sub(fixed).max(4),
            show_share,
            show_modified: false,
            last_used: false,
        },
        last_used,
        created: created_on,
    }
}

fn render_list(frame: &mut Frame, area: Rect, app: &mut App) {
    let g = app.glyphs;
    let block = panel(&g, format!(" {} Docker ", g.folder()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let filter_h = u16::from(app.filter.visible());
    if inner.height < 7 + filter_h || inner.width < 24 {
        return;
    }
    app.layout.list_top = inner.y + 3 + filter_h;
    app.layout.list_rows = inner.height - 4 - filter_h;
    app.ensure_visible();
    let width = inner.width as usize;

    frame.render_widget(
        Paragraph::new(totals_line(app, width)),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    frame.render_widget(
        Paragraph::new(status_line(app, width)),
        Rect::new(inner.x, inner.y + 1, inner.width, 1),
    );
    if filter_h > 0 {
        frame.render_widget(
            Paragraph::new(filter_line(app, width)),
            Rect::new(inner.x, inner.y + 2, inner.width, 1),
        );
    }
    let c = docker_cols(inner.width, &g);
    frame.render_widget(
        Paragraph::new(header_line(app.docker.view.sort, &c, &g)),
        Rect::new(inner.x, inner.y + 2 + filter_h, inner.width, 1),
    );

    let list_rows = app.layout.list_rows as usize;
    let list_area = Rect::new(
        inner.x,
        inner.y + 3 + filter_h,
        inner.width,
        app.layout.list_rows,
    );
    let query = filter::parse(&app.filter.query);
    let lines = &app.docker.lines;
    let start = app.docker.offset.min(lines.len());
    let end = (start + list_rows).min(lines.len());
    let totals = describe::share_totals(lines, &app.dock.analysis);
    let now = now_secs();
    let mut out: Vec<TextLine> = (start..end)
        .map(|i| {
            let text = match lines[i].kind {
                DKind::Section(sec) => section_line(app, sec, width),
                _ => row_line(app, &query, i, &c, totals[i], now),
            };
            if i == app.docker.cursor {
                text.style(Style::default().bg(SELECTED_BG))
            } else {
                text
            }
        })
        .collect();
    if lines.is_empty() {
        out.push(TextLine::from(Span::styled(
            empty_message(app),
            Style::default().fg(if app.dock.error.is_some() {
                Color::Yellow
            } else {
                DIM
            }),
        )));
    }
    frame.render_widget(Paragraph::new(out), list_area);
    if lines.len() > list_rows {
        let mut state = ScrollbarState::new(lines.len() - list_rows).position(app.docker.offset);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some(g.scroll_track()))
            .thumb_symbol(g.scroll_thumb())
            .style(Style::default().fg(ACCENT));
        frame.render_stateful_widget(bar, list_area, &mut state);
    }

    let pos = if lines.is_empty() {
        "0/0".to_string()
    } else {
        format!(
            "{}/{}",
            app.docker.cursor.min(lines.len() - 1) + 1,
            lines.len()
        )
    };
    let pos_w = text_width(&pos) as u16;
    let summary_w = inner.width.saturating_sub(pos_w + 1) as usize;
    let y = inner.y + inner.height - 1;
    frame.render_widget(
        Paragraph::new(summary_line(app, summary_w)),
        Rect::new(inner.x, y, summary_w as u16, 1),
    );
    frame.render_widget(
        Paragraph::new(Span::styled(pos, Style::default().fg(Color::White))),
        Rect::new(inner.x + inner.width - pos_w, y, pos_w, 1),
    );
}

fn empty_message(app: &App) -> String {
    describe::empty_reason(&app.dock, app.filter.active(), app.glyphs.ellipsis())
}

/// Counts and sizes of everything read.
fn totals_line(app: &App, width: usize) -> TextLine<'static> {
    let g = &app.glyphs;
    let text = match app.dock.data() {
        Some(d) => format!("{} {}", g.folder(), describe::totals_text(d, g.dot())),
        None => format!("{} Docker", g.folder()),
    };
    TextLine::from(Span::styled(
        fit(&text, width, g),
        Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
    ))
}

/// The connection (or the read in progress, or why there is none) and the
/// VM disk: what `Docker.raw` takes on the Mac against what Docker uses.
fn status_line(app: &App, width: usize) -> TextLine<'static> {
    let g = &app.glyphs;
    let mut spans: Vec<Span> = Vec::new();
    if app.dock.job.pending {
        let idx = anim::spinner_frame(app.tick, g.spinner().len());
        spans.push(Span::styled(
            g.spinner()[idx].to_string(),
            Style::default().fg(ACCENT),
        ));
        spans.push(Span::raw(format!(
            " {}",
            work_text(&app.dock.work.snapshot(), "reading Docker", app.tick, 8, g)
        )));
    } else if let Some(e) = &app.dock.error {
        spans.push(Span::styled(
            format!("{} {}", g.warn(), e.message()),
            Style::default().fg(Color::Yellow),
        ));
    } else if let Some(w) = &app.dock.warning {
        spans.push(Span::styled(
            format!("{} {w}", g.warn()),
            Style::default().fg(Color::Yellow),
        ));
    } else {
        spans.push(Span::styled(
            g.check().to_string(),
            Style::default().fg(Color::Green),
        ));
        spans.push(Span::raw(" docker ok"));
    }
    if let Some(text) = app
        .dock
        .data()
        .and_then(|d| describe::vm_text(d, crate::fmt::human_size))
    {
        spans.push(Span::raw(format!(" {} {text}", g.dot())));
    }
    let used: usize = spans.iter().map(|s| text_width(&s.content)).sum();
    if used > width {
        let text: String = spans.iter().map(|s| s.content.as_ref()).collect();
        return TextLine::from(fit(&text, width, g));
    }
    TextLine::from(spans)
}

fn filter_line(app: &App, width: usize) -> TextLine<'static> {
    let g = &app.glyphs;
    let f = &app.filter;
    let shown = app
        .docker
        .lines
        .iter()
        .filter(|l| !matches!(l.kind, DKind::Section(_)))
        .count();
    let mut right_text = format!("{shown} shown");
    if !f.editing {
        right_text.push_str("  esc clears");
    }
    let avail = width.saturating_sub(text_width(&right_text) + 3).max(1);
    let chars: Vec<char> = f.query.chars().collect();
    let cursor = f.cursor.min(chars.len());
    let start = (cursor + 1).saturating_sub(avail).min(chars.len());
    let visible: Vec<char> = chars[start..].to_vec();
    let at = cursor - start;
    let mut spans = vec![Span::styled(
        "/ ",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )];
    let text_style = Style::default().fg(Color::White);
    if f.editing {
        let before: String = visible[..at.min(visible.len())].iter().collect();
        let under = visible.get(at).copied().unwrap_or(' ');
        let after: String = visible.iter().skip(at + 1).collect();
        spans.push(Span::styled(before, text_style));
        spans.push(Span::styled(
            under.to_string(),
            text_style.add_modifier(Modifier::REVERSED),
        ));
        spans.push(Span::styled(after, text_style));
    } else {
        spans.push(Span::styled(visible.iter().collect::<String>(), text_style));
    }
    let used: usize = spans.iter().map(|s| text_width(&s.content)).sum();
    let gap = width.saturating_sub(used + text_width(&right_text));
    spans.push(Span::raw(" ".repeat(gap)));
    let color = if f.active() && shown == 0 {
        Color::Red
    } else {
        DIM
    };
    spans.push(Span::styled(
        fit(&right_text, width.saturating_sub(used), g),
        Style::default().fg(color),
    ));
    TextLine::from(spans)
}

/// Column titles: the sorted one is white with an arrow, the others gray.
fn header_line(sort: DSort, c: &DCols, g: &Glyphs) -> TextLine<'static> {
    let label = |by: DSort, text: &str, w: usize| -> Span<'static> {
        let arrow = if sort == by {
            format!(
                " {}",
                if by == DSort::Name {
                    g.sort_asc()
                } else {
                    g.sort_desc()
                }
            )
        } else {
            String::new()
        };
        let style = if sort == by {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(DIM)
        };
        Span::styled(right(&format!("{text}{arrow}"), w), style)
    };
    let name = {
        let style = if sort == DSort::Name {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(DIM)
        };
        let arrow = if sort == DSort::Name {
            format!(" {}", g.sort_asc())
        } else {
            String::new()
        };
        Span::styled(super::pad(format!("Name{arrow}"), c.name_w), style)
    };
    let mut header = vec![
        Span::raw(" ".repeat(c.prefix_w)),
        name,
        Span::raw(" "),
        label(DSort::Size, "Size", NUM_W),
        Span::raw(" "),
        label(DSort::Frees, "Frees", NUM_W),
    ];
    if c.last_used {
        header.push(Span::raw(" "));
        header.push(label(DSort::LastUsed, "Last used", LAST_USED_W));
    }
    if c.created {
        header.push(Span::raw(" "));
        header.push(label(DSort::Created, "Created", NUM_W));
    }
    if c.show_share {
        header.push(Span::styled(" Share", Style::default().fg(DIM)));
    }
    TextLine::from(header)
}

fn section_title(sec: DSection) -> (&'static str, Color) {
    match sec {
        DSection::VmDisk => (" VM DISK", Color::Yellow),
        DSection::Images => (" IMAGES", Color::Blue),
        DSection::Volumes => (" VOLUMES", Color::Magenta),
        DSection::BuildCache => (" BUILD CACHE", Color::Green),
    }
}

fn section_line(app: &App, sec: DSection, width: usize) -> TextLine<'static> {
    let g = &app.glyphs;
    let (title, bg) = section_title(sec);
    let figures = describe::section_figures(&app.dock, &app.docker_marked(), sec);
    let frees = if figures.marked == 0 {
        String::new()
    } else {
        let f = figures
            .frees
            .map_or_else(|| g.ellipsis().to_string(), human_size);
        format!("   {} marked {} frees {f}", figures.marked, g.dot())
    };
    let text = format!(
        "{title}   {} {} {}{frees}",
        figures.count,
        g.dot(),
        human_size(figures.size)
    );
    TextLine::from(Span::styled(
        fit_pad(&text, width, g),
        Style::default()
            .fg(Color::Black)
            .bg(bg)
            .add_modifier(Modifier::BOLD),
    ))
}

fn row_line(
    app: &App,
    query: &Query,
    idx: usize,
    c: &DCols,
    section_total: u64,
    now: i64,
) -> TextLine<'static> {
    let g = &app.glyphs;
    let line: &DLine = &app.docker.lines[idx];
    let selected = idx == app.docker.cursor;
    let marked = app.tool_marks.contains(&line.key);
    let cursor = if selected { g.cursor() } else { " " };
    let indent = "  ".repeat(line.depth.saturating_sub(1) as usize);
    let fold = match line.open {
        Some(true) => "v ",
        Some(false) => "> ",
        None => "  ",
    };
    let dim = Style::default().fg(DIM);

    // What the row shows, by kind.
    let Some(row) = describe::row_facts(&app.dock, line) else {
        return TextLine::default();
    };
    let tag: String = row.tags.iter().map(|t| format!("  {t}")).collect();
    let frees = match row.frees {
        RowFrees::None => "-".to_string(),
        RowFrees::Shared => "shared".to_string(),
        RowFrees::Exact(n) => human_size(n),
        RowFrees::AtMost(n) => format!(
            "{}{}",
            if g.mode == crate::glyphs::GlyphMode::Ascii {
                "<="
            } else {
                "\u{2264}"
            },
            human_size(n)
        ),
    };
    let describe::RowFacts {
        label,
        size,
        last_used,
        created,
        safety,
        refused,
        markable,
        is_layer,
        ..
    } = row;
    let (mark_glyph, mark_style) = if !markable {
        (" ", dim)
    } else if marked {
        (g.marked(), Style::default().fg(Color::Magenta))
    } else {
        (g.unmarked(), Style::default().fg(Color::Magenta))
    };
    let icon = if is_layer { g.file() } else { g.folder() };
    let name_style = if marked {
        Style::default()
            .fg(Color::Magenta)
            .add_modifier(Modifier::BOLD)
    } else if is_layer || refused {
        dim
    } else {
        Style::default().fg(Color::Blue)
    };

    let mut spans = vec![
        Span::styled(format!("{cursor} "), Style::default().fg(ACCENT)),
        Span::styled(
            format!("{} ", super::pad(mark_glyph.to_string(), c.mark_w)),
            mark_style,
        ),
        Span::styled(
            format!("{} ", super::pad(icon.to_string(), c.icon_w)),
            Style::default().fg(ACCENT),
        ),
    ];
    if is_layer {
        spans.push(Span::styled(
            format!("{} ", " ".repeat(text_width(g.safe()))),
            dim,
        ));
    } else {
        spans.push(Span::styled(
            format!("{} ", safety_dot(g, safety)),
            Style::default().fg(safety_color(safety)),
        ));
    }
    // Name cell: indent, fold mark, the name (matches highlighted) and a tag.
    let lead = format!("{indent}{fold}");
    let room = c
        .name_w
        .saturating_sub(text_width(&lead) + text_width(&tag));
    let shown = fit(&label, room, g);
    let hits: Vec<usize> = if query.is_empty() || is_layer {
        Vec::new()
    } else {
        query
            .matches(&shown)
            .unwrap_or_default()
            .into_iter()
            .map(|p| p + text_width(&lead))
            .collect()
    };
    let cell = super::pad(format!("{lead}{shown}"), text_width(&lead) + room);
    spans.extend(highlight(
        &cell,
        &hits,
        name_style,
        name_style.fg(Color::Yellow).add_modifier(Modifier::BOLD),
    ));
    let tag_text = fit_pad(&tag, c.name_w.saturating_sub(text_width(&cell)), g);
    spans.push(Span::styled(tag_text, Style::default().fg(Color::Yellow)));

    let num = |text: String, w: usize, sorted: bool| {
        Span::styled(format!(" {}", right(&text, w)), value_style(sorted))
    };
    let sort = app.docker.view.sort;
    spans.push(num(
        size.map_or_else(|| "-".to_string(), human_size),
        NUM_W,
        sort == DSort::Size,
    ));
    spans.push(num(frees, NUM_W, sort == DSort::Frees));
    if c.last_used {
        spans.push(num(
            match last_used {
                Some((t, proxy)) => {
                    let text = ago(now, t);
                    if proxy && text != "-" {
                        format!("~{text}")
                    } else {
                        text
                    }
                }
                None => "-".to_string(),
            },
            LAST_USED_W,
            sort == DSort::LastUsed,
        ));
    }
    if c.created {
        spans.push(num(
            created.map_or_else(|| "-".to_string(), |t| ago(now, t)),
            NUM_W,
            sort == DSort::Created,
        ));
    }
    if c.show_share {
        let bar = match size {
            Some(s) if !is_layer && section_total > 0 => {
                eighths_bar(s as f64 / section_total as f64, 8, g)
            }
            _ => " ".repeat(8),
        };
        spans.push(Span::styled(
            format!(" {bar}"),
            Style::default().fg(Color::Yellow),
        ));
    }
    TextLine::from(spans)
}

/// One line under the list: how much is marked and what it frees in Docker.
fn summary_line(app: &App, width: usize) -> TextLine<'static> {
    let g = &app.glyphs;
    let trim = app.tool_marks.contains(crate::docker::analysis::TRIM_ITEM);
    let marked = app.docker_marked().len() - usize::from(trim);
    if marked == 0 && !trim {
        return TextLine::from(Span::styled(
            fit("nothing marked (space marks, d reviews)", width, g),
            Style::default().fg(DIM),
        ));
    }
    let frees = app
        .docker_frees()
        .map_or_else(|| g.ellipsis().to_string(), human_size);
    let mut text = format!("marked {marked} {} frees {frees} in Docker", g.dot());
    if trim {
        text.push_str(&format!(" {} + VM disk trim", g.dot()));
    }
    let elsewhere = app.marks.len() + app.tool_marks.len() - marked - usize::from(trim);
    if elsewhere > 0 {
        text.push_str(&format!(" {} +{elsewhere} marked elsewhere", g.dot()));
    }
    text.push_str(&format!(" {} d review", g.dot()));
    TextLine::from(Span::styled(
        fit(&text, width, g),
        Style::default()
            .fg(Color::Magenta)
            .add_modifier(Modifier::BOLD),
    ))
}

/// The graph (unless hidden) over the details pane.
fn render_side(frame: &mut Frame, area: Rect, app: &mut App) -> graph::GraphOut {
    let g = app.glyphs;
    if app.graph == GraphMode::Hidden || area.height < 16 {
        render_detail(frame, area, app, &g);
        return graph::GraphOut::default();
    }
    let [top, bottom] =
        Layout::vertical([Constraint::Percentage(45), Constraint::Fill(1)]).areas(area);
    let hits = graph::render_data(frame, top, &g, app.graph, &graph_data(app), app.hover);
    render_detail(frame, bottom, app, &g);
    hits
}

/// The graph shows the top-level items of the section holding the cursor:
/// one box or bar each, sized by their size.
fn graph_data(app: &App) -> GraphData {
    let lines = &app.docker.lines;
    let cursor = app.docker.cursor.min(lines.len().saturating_sub(1));
    let section_at = (0..=cursor.min(lines.len().saturating_sub(1)))
        .rev()
        .find(|&i| lines.get(i).is_some_and(|l| l.depth == 0))
        .unwrap_or(0);
    let items = describe::graph_lines(lines, &app.dock.analysis, section_at);
    // The top-level item the cursor is in (or on).
    let cursor_item = (0..=cursor)
        .rev()
        .find(|&i| lines.get(i).is_some_and(|l| l.depth == 1))
        .and_then(|i| items.iter().position(|x| *x == i));
    let rows: Vec<Row> = items
        .iter()
        .map(|&i| {
            let f = &app.dock.analysis.items[&lines[i].key];
            Row {
                name: f.name.clone().into(),
                path: std::path::PathBuf::new(),
                is_dir: true,
                size: f.size,
                disk: f.size,
                files: 0,
                scanning: false,
                node: None,
                space: None,
                frees: Some(f.frees_alone),
                mtime: f.last_used,
            }
        })
        .collect();
    let weights: Vec<u64> = rows.iter().map(|r| r.size).collect();
    let scope = match lines.get(section_at).map(|l| l.kind) {
        Some(DKind::Section(s)) => section_title(s).0.trim().to_string(),
        _ => "Docker".to_string(),
    };
    GraphData {
        total: weights.iter().sum(),
        safeties: items
            .iter()
            .map(|&i| describe::safety_of(&app.dock.analysis.items[&lines[i].key]))
            .collect(),
        marked: items
            .iter()
            .map(|&i| app.tool_marks.contains(&lines[i].key))
            .collect(),
        // A click on a box selects that list line.
        keys: items.iter().map(|&i| (i, 0)).collect(),
        by_size: false,
        cursor: cursor_item,
        scope,
        weights,
        rows,
    }
}

fn render_detail(frame: &mut Frame, area: Rect, app: &mut App, g: &Glyphs) {
    let block = panel(g, " Details ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width < 10 || inner.height < 2 {
        return;
    }
    let lines = detail_lines(app, inner.width as usize);
    // Another line selected: start at the top again. The scroll can never
    // pass the point where the last line is at the bottom.
    let key = app
        .docker
        .selected()
        .map(|l| l.key.clone())
        .unwrap_or_default();
    if app.docker.detail_key != key {
        app.docker.detail_key = key;
        app.docker.detail_scroll = 0;
    }
    let max = lines.len().saturating_sub(inner.height as usize);
    app.docker.detail_max = max;
    app.docker.detail_scroll = app.docker.detail_scroll.min(max);
    let from = app.docker.detail_scroll;
    let shown: Vec<TextLine> = lines
        .into_iter()
        .skip(from)
        .take(inner.height as usize)
        .collect();
    frame.render_widget(Paragraph::new(shown), inner);
    if max > 0 {
        let mut state = ScrollbarState::new(max).position(from);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some(g.scroll_track()))
            .thumb_symbol(g.scroll_thumb())
            .style(Style::default().fg(ACCENT));
        frame.render_stateful_widget(bar, inner, &mut state);
    }
}

/// Break `text` into lines of at most `width` columns: at spaces where it
/// can, in the middle of a word only when one word is wider than a line.
pub(super) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthChar;
    let width = width.max(1);
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for word in text.split(' ') {
        let w = text_width(word);
        if w > width {
            // Flush, then cut the long word into pieces.
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                cur_w = 0;
            }
            for ch in word.chars() {
                let cw = ch.width().unwrap_or(0);
                if cur_w + cw > width {
                    out.push(std::mem::take(&mut cur));
                    cur_w = 0;
                }
                cur.push(ch);
                cur_w += cw;
            }
            continue;
        }
        let needed = if cur.is_empty() { w } else { cur_w + 1 + w };
        if needed > width {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        if !cur.is_empty() {
            cur.push(' ');
            cur_w += 1;
        }
        cur.push_str(word);
        cur_w += w;
    }
    if !cur.is_empty() || out.is_empty() {
        out.push(cur);
    }
    out
}

/// A details line as one or more lines of at most `width` columns. A line
/// made of several spans is wrapped as a whole in its last span's style.
fn wrap_line(line: TextLine<'static>, width: usize) -> Vec<TextLine<'static>> {
    let total: usize = line.spans.iter().map(|s| text_width(&s.content)).sum();
    if total <= width {
        return vec![line];
    }
    let style = line.spans.last().map(|s| s.style).unwrap_or_default();
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    wrap_text(&text, width)
        .into_iter()
        .map(|l| TextLine::from(Span::styled(l, style)))
        .collect()
}

/// The details pane's lines, each wrapped to `width`.
fn detail_lines(app: &App, width: usize) -> Vec<TextLine<'static>> {
    detail_lines_raw(app, width)
        .into_iter()
        .flat_map(|l| wrap_line(l, width))
        .collect()
}

fn detail_lines_raw(app: &App, width: usize) -> Vec<TextLine<'static>> {
    let g = &app.glyphs;
    let dim = Style::default().fg(DIM);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let Some(line) = app.docker.selected() else {
        return vec![TextLine::from(Span::styled("nothing selected", dim))];
    };
    let plain = |t: &str| TextLine::from(clean_text(t, g));
    let styled = |t: &str, style: Style| TextLine::from(Span::styled(clean_text(t, g), style));
    describe::details(
        &app.dock,
        &app.docker_marked(),
        line,
        now_secs(),
        g.dot(),
        g.ellipsis(),
        crate::fmt::human_size,
    )
    .into_iter()
    .map(|d| match d {
        Detail::Title { name, safety } => TextLine::from(vec![
            Span::styled(
                format!("{} ", safety_dot(g, safety)),
                Style::default().fg(safety_color(safety)),
            ),
            Span::styled(fit(&name, width.saturating_sub(3), g), bold),
        ]),
        Detail::Heading(t) => styled(&t, bold),
        Detail::Id(t) => TextLine::from(Span::styled(fit_start(&t, width, g), dim)),
        Detail::Text(t) => plain(&t),
        Detail::Dim(t) => styled(&t, dim),
        Detail::Warn(t) => styled(&t, Style::default().fg(Color::Yellow)),
        Detail::Good(t) => styled(&t, Style::default().fg(Color::Green)),
        Detail::Bad(t) => styled(&t, Style::default().fg(Color::Red)),
        Detail::Marked(t) => styled(
            &t,
            Style::default()
                .fg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        ),
        Detail::Needs(names) => styled(
            &format!(
                "remove these containers first: {} (m marks them)",
                names.join(", ")
            ),
            Style::default().fg(Color::Yellow),
        ),
        Detail::SectionHint => styled(
            "space marks everything here that is safe to remove in bulk",
            dim,
        ),
        Detail::Blank => TextLine::raw(""),
    })
    .collect()
}

/// Text from Docker made safe to draw (control characters, ASCII mode).
fn clean_text(text: &str, g: &Glyphs) -> String {
    super::clean(text, g)
}

#[cfg(test)]
mod tests {
    use crate::docker::model::tidy_command;

    #[test]
    fn tidy_command_drops_docker_noise() {
        assert_eq!(
            tidy_command("mount / from exec /bin/sh -c apt-get update"),
            "apt-get update"
        );
        assert_eq!(
            tidy_command("RUN /bin/sh -c pnpm   install # buildkit"),
            "RUN pnpm install"
        );
        assert_eq!(
            tidy_command("/bin/sh -c #(nop)  CMD [\"node\"]"),
            "CMD [\"node\"]"
        );
        assert_eq!(tidy_command("[4/8] WORKDIR /app"), "[4/8] WORKDIR /app");
        assert_eq!(tidy_command(""), "");
    }
}
