//! The menu-bar icon, drawn from a handful of round-ended lines: a voice
//! leaving a point and fanning out to the right. Muted adds the slash macOS uses
//! for "off". Drawn in code, so there are no image files to ship.
//!
//! Only the alpha channel matters: macOS treats the icon as a template image
//! and paints it white or black to suit the menu bar.

/// The drawing area is 18 x 18 points, y down.
const POINTS: f32 = 18.0;
/// Pixels per point in the menu bar (Retina).
pub const SCALE: u32 = 2;
/// Width and height of the menu-bar bitmap in pixels.
pub const SIZE: u32 = POINTS as u32 * SCALE;
/// Line width in points.
const STROKE: f32 = 1.6;
/// Width of the dot the voice comes from.
const DOT: f32 = 2.6;

/// One line: x0, y0, x1, y1 and width, in points. A dot has no length.
pub type Line = [f32; 5];

pub const SPEAKING: &[Line] = &[
    [2.5, 9.0, 2.5, 9.0, DOT],
    [5.44, 4.95, 7.55, 2.04, STROKE],
    [6.96, 6.73, 15.15, 2.55, STROKE],
    [7.5, 9.0, 12.5, 9.0, STROKE],
    [6.96, 11.27, 15.15, 15.45, STROKE],
    [5.44, 13.05, 7.55, 15.96, STROKE],
];

/// The lines stop short of the slash, so it stays readable at 18 points.
pub const MUTED: &[Line] = &[
    [2.5, 9.0, 2.5, 9.0, DOT],
    [6.54, 3.43, 7.55, 2.04, STROKE],
    [8.88, 5.75, 15.15, 2.55, STROKE],
    [6.96, 11.27, 9.39, 12.51, STROKE],
    [5.44, 13.05, 7.55, 15.96, STROKE],
    [2.4, 2.4, 15.6, 15.6, STROKE],
];

pub fn lines(muted: bool) -> &'static [Line] {
    if muted {
        MUTED
    } else {
        SPEAKING
    }
}

/// Distance from a point to the edge of a line, negative inside it.
fn distance(x: f32, y: f32, [x0, y0, x1, y1, width]: Line) -> f32 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let t = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    (x - x0 - t * dx).hypot(y - y0 - t * dy) - width / 2.0
}

/// How much of each pixel the icon covers (0 to 255), row by row, for a
/// square bitmap `size` pixels wide.
pub fn coverage(muted: bool, size: u32) -> Vec<u8> {
    let step = POINTS / size as f32; // points per pixel
    let mut out = Vec::with_capacity((size * size) as usize);
    for row in 0..size {
        for col in 0..size {
            let (x, y) = ((col as f32 + 0.5) * step, (row as f32 + 0.5) * step);
            let d = lines(muted)
                .iter()
                .map(|l| distance(x, y, *l))
                .fold(f32::MAX, f32::min);
            let c = (0.5 - d / step).clamp(0.0, 1.0);
            out.push((c * 255.0).round() as u8);
        }
    }
    out
}

/// The menu-bar bitmap as RGBA: black, with the shape in the alpha channel.
pub fn template_rgba(muted: bool) -> Vec<u8> {
    coverage(muted, SIZE)
        .into_iter()
        .flat_map(|a| [0, 0, 0, a])
        .collect()
}

/// Width and height of the picture in the About window, in pixels.
pub const ABOUT_SIZE: u32 = 256;

/// The app's own picture, `size_px` pixels wide: the icon in white on a dark
/// rounded tile, so it reads in light and dark mode. The margin and corners are
/// those of Apple's icon grid.
pub fn tile_rgba(size_px: u32) -> Vec<u8> {
    let size = size_px as f32;
    let (margin, radius) = (size * 0.1, size * 0.18);
    let glyph_size = size_px * 5 / 8;
    let glyph = coverage(false, glyph_size);
    let offset = (size_px - glyph_size) / 2;
    let mut out = Vec::with_capacity((size_px * size_px * 4) as usize);
    for row in 0..size_px {
        for col in 0..size_px {
            // Distance outside a rounded square, 0 or less inside.
            let half = size / 2.0 - margin - radius;
            let q = |v: u32| ((v as f32 + 0.5 - size / 2.0).abs() - half).max(0.0);
            let tile = (radius - q(col).hypot(q(row)) + 0.5).clamp(0.0, 1.0);
            let inside = |v: u32| (offset..offset + glyph_size).contains(&v);
            let g = if inside(row) && inside(col) {
                glyph[((row - offset) * glyph_size + col - offset) as usize]
            } else {
                0
            };
            let mix = |base: u8| base + ((255 - base) as u32 * g as u32 / 255) as u8;
            out.extend([mix(38), mix(38), mix(42), (tile * 255.0).round() as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmaps_have_the_expected_size() {
        for muted in [false, true] {
            assert_eq!(template_rgba(muted).len(), (SIZE * SIZE * 4) as usize);
        }
        assert_eq!(
            tile_rgba(ABOUT_SIZE).len(),
            (ABOUT_SIZE * ABOUT_SIZE * 4) as usize
        );
    }

    #[test]
    fn the_dot_is_drawn() {
        for muted in [false, true] {
            let at = |x: u32, y: u32| coverage(muted, SIZE)[(y * SIZE + x) as usize];
            assert_eq!(at(5, 18), 255); // 2.5, 9 points
            assert_eq!(at(9, 18), 0); // the gap before the lines
        }
    }

    #[test]
    fn template_is_black_with_the_shape_in_alpha() {
        let px = template_rgba(false);
        assert!(px.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        assert!(px.chunks(4).any(|p| p[3] == 255));
        assert!(px.chunks(4).any(|p| p[3] == 0));
    }

    #[test]
    fn muted_and_speaking_look_different() {
        let (a, b) = (coverage(false, SIZE), coverage(true, SIZE));
        let changed = a.iter().zip(&b).filter(|(x, y)| x.abs_diff(**y) > 128);
        assert!(changed.count() > 40);
    }

    #[test]
    fn nothing_touches_the_edge() {
        for muted in [false, true] {
            let a = coverage(muted, SIZE);
            let n = SIZE as usize;
            for i in 0..n {
                for v in [a[i], a[(n - 1) * n + i], a[i * n], a[i * n + n - 1]] {
                    assert!(v < 128, "clipped at the edge");
                }
            }
        }
    }
}
