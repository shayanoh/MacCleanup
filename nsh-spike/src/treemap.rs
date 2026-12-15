//! The Explorer's treemap as plain data: a port of `gui-web/src/squarify.ts`
//! and of the tile/kid rules in `Treemap.svelte`, so both front ends draw the
//! same boxes. No nsh types here: the layout can be tested without a window.

use maccleanup::bridge::RowView;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

const PAD: f32 = 6.0;
const GAP: f32 = 2.0;
const KID_TOP: f32 = 46.0;
/// A sliver draws as a stray edge; the list still has the row.
const MIN_SIDE: f32 = 12.0;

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
    pub rect: Rect,
    pub depth: u8,
}

fn join(path: &str, name: &str) -> String {
    format!("{}/{name}", path.trim_end_matches('/'))
}

/// The boxes for a folder's rows inside a `width` x `height` map.
pub fn layout(path: &str, rows: &[RowView], width: f32, height: f32) -> Vec<Tile> {
    let mut sorted: Vec<&RowView> = rows.iter().collect();
    sorted.sort_by(|a, b| b.disk.cmp(&a.disk));
    let disks: Vec<u64> = sorted.iter().map(|r| r.disk).collect();
    let rects = squarify(&disks, PAD, PAD, width - PAD * 2.0, height - PAD * 2.0);
    let mut tiles = Vec::new();
    for (row, rect) in sorted.into_iter().zip(rects) {
        let Some(t) = rect.filter(|t| t.w >= MIN_SIDE && t.h >= MIN_SIDE) else {
            continue;
        };
        let rect = Rect {
            x: t.x + GAP,
            y: t.y + GAP,
            w: (t.w - GAP * 2.0).max(0.0),
            h: (t.h - GAP * 2.0).max(0.0),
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
            rect,
            depth: 0,
        });
        if row.kids.is_empty() || rect.w <= 200.0 || rect.h <= 130.0 {
            continue;
        }
        let kid_disks: Vec<u64> = row.kids.iter().map(|k| k.disk).collect();
        let kid_rects = squarify(
            &kid_disks,
            8.0,
            KID_TOP,
            rect.w - 16.0,
            rect.h - KID_TOP - 8.0,
        );
        for (kid, k) in row.kids.iter().zip(kid_rects) {
            let Some(k) = k else { continue };
            tiles.push(Tile {
                key: join(&key, &kid.name),
                row_key: row.key.clone(),
                row_id: row.id.clone(),
                is_dir: true,
                name: kid.name.clone(),
                disk: kid.disk,
                safety: kid.safety,
                rect: Rect {
                    x: rect.x + k.x + GAP,
                    y: rect.y + k.y + GAP,
                    w: (k.w - GAP * 2.0).max(0.0),
                    h: (k.h - GAP * 2.0).max(0.0),
                },
                depth: 1,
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
