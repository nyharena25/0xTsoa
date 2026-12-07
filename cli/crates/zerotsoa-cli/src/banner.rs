use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::time::Duration;

use crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use crossterm::event::{self, Event};
use crossterm::style::{Color, ResetColor, SetForegroundColor};
use crossterm::terminal::{Clear, ClearType};
use crossterm::{execute, queue};
use serde::Deserialize;

const GLYPHS_JSON: &str = include_str!("../../../../src/data/bd-brick-glyphs.json");
const LOGO_CHARS: [&str; 6] = ["0", "x", "T", "s", "o", "a"];

/// Number of terminal rows for the BD-Brick logo (each row packs 2 vertical pixels via half-blocks).
pub const BANNER_ROWS: usize = 6;
const PIXEL_ROWS: usize = BANNER_ROWS * 2; // 12 vertical pixels

#[derive(Debug, Deserialize)]
struct RawGlyph {
    x_min: f64,
    x_max: f64,
    bricks: Vec<String>,
}

type Polygon = Vec<(f64, f64)>;

fn parse_polygon(raw: &str) -> Polygon {
    raw.split_whitespace()
        .filter_map(|pair| {
            let (x, y) = pair.split_once(',')?;
            Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))
        })
        .collect()
}

/// Even-odd ray casting point-in-polygon check.
fn point_in_polygon(px: f64, py: f64, poly: &[(f64, f64)]) -> bool {
    if poly.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / (yj - yi + f64::EPSILON) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// A single rasterized BD-Brick glyph rendered as `BANNER_ROWS` equal-width Unicode half-block lines.
#[derive(Debug, Clone)]
pub struct RasterGlyph {
    #[cfg_attr(not(test), allow(dead_code))]
    pub ch: &'static str,
    pub rows: Vec<String>,
    pub width: usize,
}

/// Rasterize all 6 `0xTsoa` glyphs from `src/data/bd-brick-glyphs.json` into crisp half-block lines.
pub fn rasterize_bd_brick_logo() -> Vec<RasterGlyph> {
    let parsed: HashMap<String, RawGlyph> =
        serde_json::from_str(GLYPHS_JSON).expect("embedded bd-brick-glyphs.json is valid");

    // Global vertical bounds across all 6 glyphs (so `0` and `T` stay taller than `x`, `s`, `o`, `a`)
    let global_y_min = 225.0_f64;
    let global_y_max = 532.0_f64;
    let global_h = global_y_max - global_y_min;
    // Scale horizontally to match BD-Brick aspect ratio in monospace terminals
    let units_per_pixel_y = global_h / (PIXEL_ROWS as f64);
    let units_per_col_x = units_per_pixel_y * 1.12;

    LOGO_CHARS
        .into_iter()
        .map(|ch| {
            let g = &parsed[ch];
            let polys: Vec<Polygon> = g.bricks.iter().map(|b| parse_polygon(b)).collect();
            let cols = (((g.x_max - g.x_min) / units_per_col_x).ceil() as usize).max(4);

            // Sample a 2x2 subpixel grid per half-block pixel for clean brick edges
            let mut grid = vec![vec![false; cols]; PIXEL_ROWS];
            for (py, row_cells) in grid.iter_mut().enumerate() {
                for (px, cell) in row_cells.iter_mut().enumerate() {
                    let mut hits = 0u8;
                    for sy in [0.25_f64, 0.75] {
                        for sx in [0.25_f64, 0.75] {
                            let world_x = g.x_min + (px as f64 + sx) * units_per_col_x;
                            let world_y = global_y_min + (py as f64 + sy) * units_per_pixel_y;
                            if polys.iter().any(|p| point_in_polygon(world_x, world_y, p)) {
                                hits += 1;
                            }
                        }
                    }
                    *cell = hits >= 2;
                }
            }

            let mut rows = Vec::with_capacity(BANNER_ROWS);
            for r in 0..BANNER_ROWS {
                let top = &grid[r * 2];
                let bot = &grid[r * 2 + 1];
                let mut line = String::with_capacity(cols * 3);
                for c in 0..cols {
                    let sym = match (top[c], bot[c]) {
                        (true, true) => '█',
                        (true, false) => '▀',
                        (false, true) => '▄',
                        (false, false) => ' ',
                    };
                    line.push(sym);
                }
                rows.push(line);
            }

            RasterGlyph {
                ch,
                rows,
                width: cols,
            }
        })
        .collect()
}

/// Static plain-text rendering of the BD-Brick `0xTsoa` banner (used in TUI and tests).
pub fn render_static_lines() -> Vec<String> {
    let glyphs = rasterize_bd_brick_logo();
    (0..BANNER_ROWS)
        .map(|r| {
            glyphs
                .iter()
                .map(|g| g.rows[r].as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharVis {
    Hidden,
    Dim,
    FlickerOrange,
    Mid,
    Solid,
    GlitchOrange,
    GlitchCyan,
}

fn draw_frame(
    out: &mut impl Write,
    glyphs: &[RasterGlyph],
    states: &[CharVis; 6],
    row_shift: [isize; BANNER_ROWS],
    no_color: bool,
    first_frame: bool,
) -> io::Result<()> {
    if !first_frame {
        queue!(out, MoveUp(BANNER_ROWS as u16), MoveToColumn(0))?;
    }
    for (r, &shift) in row_shift.iter().enumerate() {
        queue!(out, Clear(ClearType::CurrentLine))?;
        if shift > 0 {
            for _ in 0..shift {
                write!(out, " ")?;
            }
        }
        for (i, g) in glyphs.iter().enumerate() {
            if i > 0 {
                write!(out, " ")?;
            }
            let st = states[i];
            if st == CharVis::Hidden {
                for _ in 0..g.width {
                    write!(out, " ")?;
                }
                continue;
            }
            if !no_color {
                let color = match st {
                    CharVis::Hidden => Color::Reset,
                    CharVis::Dim => Color::DarkGrey,
                    CharVis::FlickerOrange | CharVis::GlitchOrange => {
                        Color::Rgb { r: 255, g: 140, b: 0 }
                    }
                    CharVis::Mid => Color::Rgb { r: 148, g: 163, b: 184 },
                    CharVis::Solid => Color::Reset,
                    CharVis::GlitchCyan => Color::Rgb { r: 14, g: 165, b: 233 },
                };
                queue!(out, SetForegroundColor(color))?;
            }
            let slice = &g.rows[r];
            if shift < 0 && i == 0 {
                let skip = (-shift) as usize;
                let trimmed: String = slice.chars().skip(skip).collect();
                write!(out, "{trimmed}")?;
            } else {
                write!(out, "{slice}")?;
            }
            if !no_color {
                queue!(out, ResetColor)?;
            }
        }
        writeln!(out)?;
    }
    out.flush()
}

fn sleep_skippable(ms: u64) -> bool {
    // Poll for any keypress during animation so users can skip immediately.
    if let Ok(true) = event::poll(Duration::from_millis(ms)) {
        if matches!(event::read(), Ok(Event::Key(_))) {
            return true;
        }
    }
    false
}

/// Play the exact `BdBrickLogo.astro` launch sequence:
/// 1. 100ms blank delay
/// 2. Sequential mechanical lock-in (`0 -> x -> T -> s -> o -> a`) with 40ms strobe flickers + 75ms snap
/// 3. 200ms final horizontal glitch burst, then solid lock-in
pub fn play_launch_animation(no_color: bool, skip_anim: bool) -> io::Result<()> {
    let glyphs = rasterize_bd_brick_logo();
    let mut out = io::stdout();

    if skip_anim || !out.is_terminal() {
        for line in render_static_lines() {
            writeln!(out, "{line}")?;
        }
        writeln!(out)?;
        return Ok(());
    }

    let _ = execute!(out, Hide);
    let mut states = [CharVis::Hidden; 6];
    let mut first = true;
    let mut skipped = false;

    // 1. Initial hidden frame (100ms)
    draw_frame(&mut out, &glyphs, &states, [0; BANNER_ROWS], no_color, first)?;
    first = false;
    if sleep_skippable(100) {
        skipped = true;
    }

    // 2. Sequential mechanical lock-in: 0 -> x -> T -> s -> o -> a
    if !skipped {
        for i in 0..6 {
            for (vis, ms) in [
                (CharVis::Dim, 40),
                (CharVis::FlickerOrange, 40),
                (CharVis::Mid, 40),
                (CharVis::Solid, 75),
            ] {
                states[i] = vis;
                draw_frame(&mut out, &glyphs, &states, [0; BANNER_ROWS], no_color, first)?;
                if sleep_skippable(ms) {
                    skipped = true;
                    break;
                }
            }
            if skipped {
                break;
            }
        }
    }

    // 3. Final mechanical glitch burst (200ms total)
    if !skipped {
        let glitch_frames: [([CharVis; 6], [isize; BANNER_ROWS], u64); 3] = [
            (
                [
                    CharVis::GlitchOrange,
                    CharVis::Solid,
                    CharVis::GlitchCyan,
                    CharVis::Solid,
                    CharVis::GlitchOrange,
                    CharVis::Solid,
                ],
                [1, 0, -1, 1, 0, -1],
                65,
            ),
            (
                [
                    CharVis::Solid,
                    CharVis::GlitchCyan,
                    CharVis::Solid,
                    CharVis::GlitchOrange,
                    CharVis::Solid,
                    CharVis::GlitchCyan,
                ],
                [-1, 1, 0, -1, 1, 0],
                65,
            ),
            (
                [CharVis::GlitchOrange; 6],
                [0, 1, 0, -1, 0, 1],
                70,
            ),
        ];
        for (g_states, shifts, ms) in glitch_frames {
            draw_frame(&mut out, &glyphs, &g_states, shifts, no_color, first)?;
            if sleep_skippable(ms) {
                break;
            }
        }
    }

    // Final crisp locked-in state
    let solid = [CharVis::Solid; 6];
    draw_frame(&mut out, &glyphs, &solid, [0; BANNER_ROWS], no_color, first)?;
    let _ = execute!(out, Show);
    writeln!(out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_all_six_bd_brick_glyphs_non_empty() {
        let glyphs = rasterize_bd_brick_logo();
        assert_eq!(glyphs.len(), 6);
        for (g, expected) in glyphs.iter().zip(LOGO_CHARS) {
            assert_eq!(g.ch, expected);
            assert_eq!(g.rows.len(), BANNER_ROWS);
            assert!(g.width >= 4);
            assert!(
                g.rows.iter().any(|r| r.contains('█') || r.contains('▀') || r.contains('▄')),
                "glyph '{expected}' rendered empty"
            );
        }
        let lines = render_static_lines();
        assert_eq!(lines.len(), BANNER_ROWS);
    }
}
