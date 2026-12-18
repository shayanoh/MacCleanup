//! The Explorer's treemap as plain data: a port of `gui-web/src/squarify.ts`
//! and of the tile/kid rules in `Treemap.svelte`, so both front ends draw the
//! same boxes. No nsh types here: the layout can be tested without a window.

use crate::bridge::RowView;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The numbers the layout depends on: points in a window, cells in a terminal.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub pad: f32,
    pub gap: f32,
    /// A sliver draws as a stray edge; the list still has the row.
    pub min_w: f32,
    pub min_h: f32,
    kid_top: f32,
    kid_pad: f32,
    /// A box smaller than this keeps its sub-folders to itself.
    nest_w: f32,
    nest_h: f32,
    /// Edges snap to this grid (a terminal's cell), when there is one.
    grid: Option<(f32, f32)>,
}

/// `gui-web/src/Treemap.svelte`'s numbers.
pub const WINDOW: Metrics = Metrics {
    pad: 6.0,
    gap: 2.0,
    min_w: 12.0,
    min_h: 12.0,
    kid_top: 46.0,
    kid_pad: 8.0,
    nest_w: 200.0,
    nest_h: 130.0,
    grid: None,
};

/// Whole cells of 8 x 16 points: no gaps (a gap smaller than a cell is a
/// whole one), a one-cell outline in every box, so a tile is at least
/// 3 x 2 cells; edges on the grid.
pub const TERMINAL: Metrics = Metrics {
    pad: 0.0,
    gap: 0.0,
    min_w: 8.0,
    min_h: 16.0,
    kid_top: 48.0,
    // the parent's outline is the first cell; the second is air
    kid_pad: 16.0,
    nest_w: 160.0,
    nest_h: 128.0,
    grid: Some((8.0, 16.0)),
};

impl Metrics {
    /// `r` with every edge moved to the nearest grid line (adjacent boxes stay adjacent).
    pub fn snapped(&self, r: Rect) -> Rect {
        let Some((cw, ch)) = self.grid else { return r };
        let (x0, y0) = ((r.x / cw).round() * cw, (r.y / ch).round() * ch);
        let (x1, y1) = (
            ((r.x + r.w) / cw).round() * cw,
            ((r.y + r.h) / ch).round() * ch,
        );
        Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }
}

/// Areas in proportion to `values`, filling the box. The result lines up with
/// the input: an entry that is not positive gets `None`.
pub fn squarify(values: &[u64], x: f32, mut y: f32, mut w: f32, mut h: f32) -> Vec<Option<Rect>> {
    let mut out = vec![None; values.len()];
    let total: f64 = values.iter().map(|&v| v as f64).sum();
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        return out;
    }
    let mut x = x;
    let area = f64::from(w) * f64::from(h);
    // (index in `values`, area it should cover)
    let mut rest: Vec<(usize, f64)> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0)
        .map(|(i, v)| (i, *v as f64 / total * area))
        .collect();
    let worst = |areas: &[(usize, f64)], side: f64| {
        let sum: f64 = areas.iter().map(|a| a.1).sum();
        let max = areas.iter().map(|a| a.1).fold(f64::MIN, f64::max);
        let min = areas.iter().map(|a| a.1).fold(f64::MAX, f64::min);
        (side * side * max / (sum * sum)).max(sum * sum / (side * side * min))
    };
    while !rest.is_empty() {
        let side = f64::from(w.min(h));
        let mut n = 1;
        let mut current = worst(&rest[..1], side);
        while n < rest.len() {
            let next = worst(&rest[..=n], side);
            if next > current {
                break;
            }
            current = next;
            n += 1;
        }
        let line: Vec<(usize, f64)> = rest.drain(..n).collect();
        let sum: f64 = line.iter().map(|l| l.1).sum();
        if w >= h {
            let width = sum / f64::from(h);
            let mut cy = y;
            for (i, a) in &line {
                let height = (*a / width) as f32;
                out[*i] = Some(Rect {
                    x,
                    y: cy,
                    w: width as f32,
                    h: height,
                });
                cy += height;
            }
            x += width as f32;
            w -= width as f32;
        } else {
            let height = sum / f64::from(w);
            let mut cx = x;
            for (i, a) in &line {
                let width = (*a / height) as f32;
                out[*i] = Some(Rect {
                    x: cx,
                    y,
                    w: width,
                    h: height as f32,
                });
                cx += width;
            }
            y += height as f32;
            h -= height as f32;
        }
    }
    out
}

/// One box of the map, in map coordinates. A folder's biggest sub-folders are
/// separate boxes drawn after it (`depth` 1), so they can glide to the top
/// level when that folder is entered: the key is the same path either way.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// `<folder path>/<name>[/<sub-folder>]`: what a box is, across folders.
    pub key: String,
    /// The row's own key, for the selection.
    pub row_key: String,
    pub row_id: String,
    pub is_dir: bool,
    pub name: String,
    pub disk: u64,
    pub safety: &'static str,
    /// Marked for deletion, or inside a folder that is.
    pub marked: bool,
    pub rect: Rect,
    pub depth: u8,
    /// What the box has room to say: 0 nothing, 1 its name, 2 name and size.
    pub label: u8,
}

fn join(path: &str, name: &str) -> String {
    format!("{}/{name}", path.trim_end_matches('/'))
}

/// How much text a box has room for.
pub fn label_for(m: &Metrics, depth: u8, r: &Rect) -> u8 {
    if m.grid.is_some() {
        // cells, inside a one-cell outline: a name needs 3 columns and a row
        // between the borders, a size a second row
        return match (
            r.w >= 40.0 && r.h >= 48.0,
            depth == 0 && r.w >= 72.0 && r.h >= 64.0,
        ) {
            (true, true) => 2,
            (true, false) => 1,
            _ => 0,
        };
    }
    if depth == 0 {
        // `.tile.tiny .n` and `.tile.small .s` are hidden in the web page
        if r.w + 4.0 < 74.0 || r.h + 4.0 < 40.0 {
            0
        } else if r.w + 4.0 < 130.0 || r.h + 4.0 < 62.0 {
            1
        } else {
            2
        }
    } else if r.w + 4.0 < 90.0 || r.h + 4.0 < 34.0 {
        0
    } else {
        1
    }
}

/// The boxes for a folder's rows inside a `width` x `height` map.
pub fn layout(m: &Metrics, path: &str, rows: &[RowView], width: f32, height: f32) -> Vec<Tile> {
    let mut sorted: Vec<&RowView> = rows.iter().collect();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.disk));
    let disks: Vec<u64> = sorted.iter().map(|r| r.disk).collect();
    let rects = squarify(
        &disks,
        m.pad,
        m.pad,
        width - m.pad * 2.0,
        height - m.pad * 2.0,
    );
    let mut tiles = Vec::new();
    for (row, rect) in sorted.into_iter().zip(rects) {
        let Some(t) = rect
            .map(|t| m.snapped(t))
            .filter(|t| t.w >= m.min_w && t.h >= m.min_h)
        else {
            continue;
        };
        let rect = Rect {
            x: t.x + m.gap,
            y: t.y + m.gap,
            w: (t.w - m.gap * 2.0).max(0.0),
            h: (t.h - m.gap * 2.0).max(0.0),
        };
        let key = join(path, &row.name);
        tiles.push(Tile {
            key: key.clone(),
            row_key: row.key.clone(),
            row_id: row.id.clone(),
            is_dir: row.is_dir,
            name: row.name.clone(),
            disk: row.disk,
            safety: row.safety,
            marked: row.mark != crate::bridge::MarkView::Unmarked,
            rect,
            depth: 0,
            label: label_for(m, 0, &rect),
        });
        if row.kids.is_empty() || rect.w <= m.nest_w || rect.h <= m.nest_h {
            continue;
        }
        let kid_disks: Vec<u64> = row.kids.iter().map(|k| k.disk).collect();
        let kid_rects = squarify(
            &kid_disks,
            m.kid_pad,
            m.kid_top,
            rect.w - m.kid_pad * 2.0,
            rect.h - m.kid_top - m.kid_pad,
        );
        for (kid, k) in row.kids.iter().zip(kid_rects) {
            let Some(k) = k else { continue };
            // absolute, so snapping to the terminal's grid is exact
            let abs = m.snapped(Rect {
                x: rect.x + k.x,
                y: rect.y + k.y,
                w: k.w,
                h: k.h,
            });
            if abs.w < m.min_w || abs.h < m.min_h {
                continue;
            }
            let kid_rect = Rect {
                x: abs.x + m.gap,
                y: abs.y + m.gap,
                w: (abs.w - m.gap * 2.0).max(0.0),
                h: (abs.h - m.gap * 2.0).max(0.0),
            };
            tiles.push(Tile {
                key: join(&key, &kid.name),
                row_key: row.key.clone(),
                row_id: row.id.clone(),
                is_dir: true,
                name: kid.name.clone(),
                disk: kid.disk,
                safety: kid.safety,
                marked: row.mark != crate::bridge::MarkView::Unmarked,
                rect: kid_rect,
                depth: 1,
                label: label_for(m, 1, &kid_rect),
            });
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_fill_the_box_in_proportion() {
        let rects = squarify(&[600, 300, 100, 0], 0.0, 0.0, 200.0, 100.0);
        assert!(rects[3].is_none(), "a zero entry gets no box");
        let areas: Vec<f32> = rects[..3]
            .iter()
            .map(|r| r.unwrap().w * r.unwrap().h)
            .collect();
        assert!((areas.iter().sum::<f32>() - 20_000.0).abs() < 1.0);
        assert!((areas[0] / 20_000.0 - 0.6).abs() < 0.001);
        for r in rects.iter().flatten() {
            assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= 200.01 && r.y + r.h <= 100.01);
        }
    }

    #[test]
    fn empty_or_degenerate_input_gives_no_boxes() {
        assert!(squarify(&[], 0.0, 0.0, 10.0, 10.0).is_empty());
        assert!(squarify(&[5], 0.0, 0.0, 0.0, 10.0)[0].is_none());
        assert!(
            squarify(&[0, 0], 0.0, 0.0, 10.0, 10.0)
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn a_kid_keeps_the_same_key_as_the_tile_it_becomes() {
        assert_eq!(join("/a/b", "c"), "/a/b/c");
        assert_eq!(join("/", "c"), "/c");
    }
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    fn row(name: &str, disk: u64) -> RowView {
        RowView {
            id: format!("0:{name}"),
            key: name.to_owned(),
            name: name.to_owned(),
            is_dir: true,
            size: disk,
            disk,
            frees: None,
            mtime: 0,
            mark: crate::bridge::MarkView::Unmarked,
            queued: false,
            scanning: None,
            safety: "safe",
            kids: Vec::new(),
        }
    }

    #[test]
    fn terminal_boxes_sit_on_whole_cells_and_fill_the_map() {
        let rows = [row("a", 600), row("b", 300), row("c", 100)];
        let tiles = layout(&TERMINAL, "/x", &rows, 800.0, 320.0);
        assert_eq!(tiles.len(), 3);
        for t in &tiles {
            for v in [t.rect.x, t.rect.w] {
                assert_eq!(v % 8.0, 0.0, "{t:?}");
            }
            for v in [t.rect.y, t.rect.h] {
                assert_eq!(v % 16.0, 0.0, "{t:?}");
            }
            assert!(t.rect.h >= 16.0 && t.rect.w >= 16.0);
        }
        let area: f32 = tiles.iter().map(|t| t.rect.w * t.rect.h).sum();
        assert!(
            (area - 800.0 * 320.0).abs() / (800.0 * 320.0) < 0.05,
            "{area}"
        );
    }

    #[test]
    fn window_labels_follow_the_web_classes() {
        let big = Rect {
            x: 0.0,
            y: 0.0,
            w: 300.0,
            h: 200.0,
        };
        assert_eq!(label_for(&WINDOW, 0, &big), 2);
        let small = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0,
        };
        assert_eq!(label_for(&WINDOW, 0, &small), 1);
        let tiny = Rect {
            x: 0.0,
            y: 0.0,
            w: 40.0,
            h: 30.0,
        };
        assert_eq!(label_for(&WINDOW, 0, &tiny), 0);
    }
}
