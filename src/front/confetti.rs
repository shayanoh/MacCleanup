//! The congratulations window's confetti and the freed figure's count-up.
//! Both are pure functions of the time since the dialog opened, so they need
//! no state and can be tested: the window's is `gui-web/src/Confetti.svelte`
//! (60 pieces, each with its own delay, fall and sway) and the terminal's is
//! the old app's rain of glyphs (`reference/ratatui/ui/confetti.rs`).

/// One piece of confetti, in points (a window) or in cells x 8, 16 (a terminal)
/// from the top left of the area it falls in.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub i: usize,
    pub x: f32,
    pub y: f32,
    pub glyph: &'static str,
    pub color: u32,
}

/// How long the count-up takes.
pub const COUNT_MS: f32 = 1500.0;
/// The window's confetti is over after this long (the longest delay plus fall).
#[cfg(test)]
pub const WINDOW_MS: f32 = 3000.0 + 5000.0;
/// The terminal's lasts 160 ticks of 50 ms.
#[cfg(test)]
pub const TERMINAL_MS: f32 = 8000.0;

const WEB_COLORS: [u32; 6] = [0xf4604d, 0xf5b83d, 0x3ecf8e, 0x41c7e0, 0xc07cf2, 0x6d9bff];
const GLYPHS: [&str; 6] = ["✦", "✧", "◆", "▴", "▪", "✶"];
/// ANSI-like hues the terminal maps to its own accents.
const TERMINAL_COLORS: [u32; 7] = [
    0xf4604d, 0xf5b83d, 0x3ecf8e, 0x41c7e0, 0xc07cf2, 0x6d9bff, 0xff8a80,
];

/// The freed figure `ms` into its count-up: it eases out to `freed` (`Freed.svelte`).
pub fn counted(freed: u64, ms: f32) -> u64 {
    let part = (ms / COUNT_MS).clamp(0.0, 1.0);
    (freed as f64 * (1.0 - (1.0 - f64::from(part)).powi(3))).round() as u64
}

/// The window's pieces `ms` after it opened, in a `w` x `h` area.
pub fn window_pieces(ms: f32, w: f32, h: f32) -> Vec<Piece> {
    (0..60usize)
        .filter_map(|i| {
            let delay = ((i * 37) % 3000) as f32;
            let fall = (2600 + (i * 53) % 2400) as f32;
            let at = (ms - delay) / fall;
            if !(0.0..1.0).contains(&at) {
                return None;
            }
            let sway = ((i % 5) as f32 - 2.0) * 14.0;
            let left = (i as f32 * 61.8) % 100.0 / 100.0 * w;
            Some(Piece {
                i,
                x: left + sway * (at * std::f32::consts::TAU).sin(),
                y: -12.0 + at * (h + 24.0),
                glyph: "■",
                color: WEB_COLORS[i % WEB_COLORS.len()],
            })
        })
        .collect()
}

/// A small stateless hash (splitmix64): every piece gets stable traits from its number.
fn mix(i: u64, salt: u64) -> u64 {
    let mut z = i
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(salt.wrapping_mul(0xBF58_476D_1CE4_E5B9));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The terminal's pieces `ms` after it opened, in a `w` x `h` cells area
/// (positions are in points: a cell is 8 x 16). They fall at different speeds,
/// sway, ramp in over the first 30 ticks and thin out over the last 50.
pub fn terminal_pieces(ms: f32, w: u16, h: u16) -> Vec<Piece> {
    const DURATION_TICKS: u64 = 160;
    let tick = (ms / 50.0) as u64;
    if w < 10 || h < 4 || tick >= DURATION_TICKS {
        return Vec::new();
    }
    let (w64, h64) = (u64::from(w), u64::from(h));
    let most = (w64 * h64 / 14).clamp(8, 70) as f64;
    let ramp_in = 0.4 + 0.6 * (tick.min(30) as f64 / 30.0);
    let fade_out = if tick + 50 > DURATION_TICKS {
        (DURATION_TICKS - tick) as f64 / 50.0
    } else {
        1.0
    };
    let active = ((most * ramp_in * fade_out).round() as u64).max(1);
    let mut out = Vec::new();
    for i in 0..active {
        let slow = 1 + mix(i, 2) % 3; // a row every 2..=4 ticks
        let start = mix(i, 3) % (h64 + 4);
        let row = (tick / (slow + 1) + start) % (h64 + 4);
        if row >= h64 {
            continue; // still above or already below the window
        }
        let sway = [0i64, 1, 0, -1][((tick / 3 + i) % 4) as usize];
        let x = ((mix(i, 1) % w64) as i64 + sway).clamp(0, w64 as i64 - 1);
        out.push(Piece {
            i: i as usize,
            x: x as f32 * 8.0,
            y: row as f32 * 16.0,
            glyph: GLYPHS[(mix(i, 5) % GLYPHS.len() as u64) as usize],
            color: TERMINAL_COLORS[(mix(i, 6) % TERMINAL_COLORS.len() as u64) as usize],
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_count_goes_up_to_the_figure_and_stops() {
        assert_eq!(counted(1000, 0.0), 0);
        assert!(counted(1000, 400.0) > 0 && counted(1000, 400.0) < 1000);
        assert_eq!(counted(1000, COUNT_MS), 1000);
        assert_eq!(counted(1000, 99_999.0), 1000);
        assert_eq!(counted(0, 500.0), 0);
    }

    #[test]
    fn window_pieces_stay_in_a_falling_band_and_end() {
        assert!(
            window_pieces(0.0, 560.0, 360.0).len() < 60,
            "they start one after another"
        );
        for ms in (0..WINDOW_MS as i32).step_by(250) {
            for p in window_pieces(ms as f32, 560.0, 360.0) {
                assert!((-12.0..=372.0).contains(&p.y), "{ms}: {}", p.y);
                assert!((-30.0..=590.0).contains(&p.x), "{ms}: {}", p.x);
            }
        }
        assert!(window_pieces(WINDOW_MS + 1.0, 560.0, 360.0).is_empty());
    }

    #[test]
    fn terminal_pieces_stay_inside_the_area_and_end() {
        for (w, h) in [(10u16, 4u16), (40, 8), (76, 18)] {
            for ms in (0..8000).step_by(150) {
                for p in terminal_pieces(ms as f32, w, h) {
                    assert!(
                        p.x < f32::from(w) * 8.0 && p.y < f32::from(h) * 16.0,
                        "{ms} {w}x{h}"
                    );
                }
            }
        }
        assert!(
            terminal_pieces(0.0, 5, 3).is_empty(),
            "too small to hold any"
        );
        assert!(terminal_pieces(TERMINAL_MS + 100.0, 76, 18).is_empty());
    }
}
