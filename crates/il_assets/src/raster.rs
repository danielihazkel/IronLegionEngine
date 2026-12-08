//! A small rasteriser for `il_cli plot` (T4-013, TDD §19) and for the asset
//! pipeline's contact sheets (T4-040): a picture drawn on the CPU with
//! integer arithmetic only. No float and no C-library
//! maths, so the same numbers in give the same bytes out on every
//! platform; an angle goes through a committed quarter-wave sine table.
//!
//! A pixel is `(x, y)` with `x` to the right and `y` down from the top-left
//! corner. Everything is clipped to the canvas.

/// An opaque colour.
pub type Rgb = [u8; 3];

/// A pixel position.
pub type Px = (i32, i32);

/// An RGBA8 image, every pixel opaque.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Canvas {
    pub fn new(width: u32, height: u32, fill: Rgb) -> Self {
        let pixels = width as usize * height as usize;
        let mut rgba = Vec::with_capacity(pixels * 4);
        for _ in 0..pixels {
            rgba.extend_from_slice(&[fill[0], fill[1], fill[2], 255]);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// The rows from the top, four bytes a pixel: what a PNG encoder takes.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return None;
        }
        Some((y as usize * self.width as usize + x as usize) * 4)
    }

    /// The colour at a pixel; `None` outside the canvas.
    pub fn get(&self, x: i32, y: i32) -> Option<Rgb> {
        self.index(x, y)
            .map(|i| [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]])
    }

    pub fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if let Some(i) = self.index(x, y) {
            self.rgba[i..i + 3].copy_from_slice(&c);
        }
    }

    /// Lays `c` over a pixel at `alpha` of 255.
    pub fn blend(&mut self, x: i32, y: i32, c: Rgb, alpha: u8) {
        if let Some(i) = self.index(x, y) {
            let a = u32::from(alpha);
            for (under, over) in self.rgba[i..i + 3].iter_mut().zip(c) {
                let mixed = u32::from(over) * a + u32::from(*under) * (255 - a) + 127;
                *under = (mixed / 255) as u8;
            }
        }
    }

    /// The part of the half-open rectangle `[x0, x1) × [y0, y1)` on the
    /// canvas.
    fn clip(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> (i32, i32, i32, i32) {
        (
            x0.max(0),
            y0.max(0),
            x1.min(self.width as i32),
            y1.min(self.height as i32),
        )
    }

    /// Fills the half-open rectangle `[x0, x1) × [y0, y1)`.
    pub fn fill_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        let (x0, y0, x1, y1) = self.clip(x0, y0, x1, y1);
        for y in y0..y1 {
            for x in x0..x1 {
                self.set(x, y, c);
            }
        }
    }

    /// Lays `c` over the half-open rectangle at `alpha` of 255.
    pub fn blend_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb, alpha: u8) {
        let (x0, y0, x1, y1) = self.clip(x0, y0, x1, y1);
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, c, alpha);
            }
        }
    }

    /// A one-pixel line from `a` to `b`, both ends drawn (Bresenham).
    pub fn line(&mut self, a: Px, b: Px, c: Rgb) {
        let (mut x, mut y) = a;
        let dx = (b.0 - x).abs();
        let dy = -(b.1 - y).abs();
        let sx = if x < b.0 { 1 } else { -1 };
        let sy = if y < b.1 { 1 } else { -1 };
        let mut err = dx + dy;
        // A line longer than the canvas is cut by the pixel count, not by
        // geometry: the loop is bounded whatever the ends are.
        let mut left = i64::from(dx) - i64::from(dy) + 1;
        while left > 0 {
            self.set(x, y, c);
            if x == b.0 && y == b.1 {
                break;
            }
            let twice = 2 * err;
            if twice >= dy {
                err += dy;
                x += sx;
            }
            if twice <= dx {
                err += dx;
                y += sy;
            }
            left -= 1;
        }
    }

    /// A filled disc: every pixel whose centre is within `radius` of
    /// `centre`. A radius of 0 is one pixel.
    pub fn disc(&mut self, centre: Px, radius: i32, c: Rgb) {
        let r = radius.max(0);
        let (x0, y0, x1, y1) = self.clip(
            centre.0 - r,
            centre.1 - r,
            centre.0.saturating_add(r).saturating_add(1),
            centre.1.saturating_add(r).saturating_add(1),
        );
        let r2 = i64::from(r) * i64::from(r);
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (i64::from(x - centre.0), i64::from(y - centre.1));
                if dx * dx + dy * dy <= r2 {
                    self.set(x, y, c);
                }
            }
        }
    }

    /// Fills a convex polygon: every pixel whose centre lies inside it or
    /// on its edge, whichever way the corners wind. A polygon with no area
    /// fills nothing; draw its [`outline`](Self::outline) too when it must
    /// show at any size.
    pub fn fill_convex(&mut self, corners: &[Px], c: Rgb) {
        if corners.len() < 3 {
            return;
        }
        let min_x = corners.iter().map(|p| p.0).min().unwrap_or(0);
        let max_x = corners.iter().map(|p| p.0).max().unwrap_or(0);
        let min_y = corners.iter().map(|p| p.1).min().unwrap_or(0);
        let max_y = corners.iter().map(|p| p.1).max().unwrap_or(0);
        let (x0, y0, x1, y1) = self.clip(
            min_x,
            min_y,
            max_x.saturating_add(1),
            max_y.saturating_add(1),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                // Pixel centres in half-pixel units, so the test is exact.
                let (px, py) = (2 * i64::from(x) + 1, 2 * i64::from(y) + 1);
                let (mut negative, mut positive) = (false, false);
                for (i, a) in corners.iter().enumerate() {
                    let b = corners[(i + 1) % corners.len()];
                    let (ax, ay) = (2 * i64::from(a.0), 2 * i64::from(a.1));
                    let (bx, by) = (2 * i64::from(b.0), 2 * i64::from(b.1));
                    let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
                    negative |= cross < 0;
                    positive |= cross > 0;
                }
                if !(negative && positive) {
                    self.set(x, y, c);
                }
            }
        }
    }

    /// The closed outline through `corners`.
    pub fn outline(&mut self, corners: &[Px], c: Rgb) {
        for (i, a) in corners.iter().enumerate() {
            self.line(*a, corners[(i + 1) % corners.len()], c);
        }
    }

    /// Writes `text` with its top-left corner at `(x, y)`, each glyph three
    /// by five cells of `scale` pixels. The font has the digits, the
    /// letters (one shape for both cases) and `-`, `_`, `:`, `.`; any other
    /// character leaves a blank.
    pub fn text(&mut self, x: i32, y: i32, text: &str, c: Rgb, scale: i32) {
        let scale = scale.max(1);
        for (n, ch) in text.chars().enumerate() {
            let glyph = match ch {
                '0'..='9' => DIGITS[ch as usize - '0' as usize],
                'a'..='z' => LETTERS[ch as usize - 'a' as usize],
                'A'..='Z' => LETTERS[ch as usize - 'A' as usize],
                '-' => 0b000_000_111_000_000,
                '_' => 0b000_000_000_000_111,
                ':' => 0b000_010_000_010_000,
                '.' => 0b000_000_000_000_010,
                _ => 0,
            };
            let left = x + n as i32 * 4 * scale;
            for row in 0..5 {
                for col in 0..3 {
                    if glyph >> (14 - (row * 3 + col)) & 1 == 1 {
                        let (px, py) = (left + col * scale, y + row * scale);
                        self.fill_rect(px, py, px + scale, py + scale, c);
                    }
                }
            }
        }
    }

    /// Copies `other` with its top-left corner at `(x, y)`.
    pub fn blit(&mut self, other: &Canvas, x: i32, y: i32) {
        for row in 0..other.height as i32 {
            for col in 0..other.width as i32 {
                if let Some(c) = other.get(col, row) {
                    self.set(x + col, y + row, c);
                }
            }
        }
    }
}

/// The width in pixels of `text` as [`Canvas::text`] writes it.
pub fn text_width(text: &str, scale: i32) -> i32 {
    let n = text.chars().count() as i32;
    if n == 0 {
        0
    } else {
        (n * 4 - 1) * scale.max(1)
    }
}

/// The height in pixels of a line of [`Canvas::text`].
pub fn text_height(scale: i32) -> i32 {
    5 * scale.max(1)
}

/// The digits, three by five, the top-left cell in bit 14.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_001_001_001,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

/// The letters, three by five (T4-040: the contact sheets' labels).
const LETTERS: [u16; 26] = [
    0b010_101_111_101_101, // a
    0b110_101_110_101_110, // b
    0b011_100_100_100_011, // c
    0b110_101_101_101_110, // d
    0b111_100_110_100_111, // e
    0b111_100_110_100_100, // f
    0b011_100_101_101_011, // g
    0b101_101_111_101_101, // h
    0b111_010_010_010_111, // i
    0b001_001_001_101_010, // j
    0b101_101_110_101_101, // k
    0b100_100_100_100_111, // l
    0b101_111_111_101_101, // m
    0b110_101_101_101_101, // n
    0b010_101_101_101_010, // o
    0b110_101_110_100_100, // p
    0b010_101_101_111_011, // q
    0b110_101_110_101_101, // r
    0b011_100_010_001_110, // s
    0b111_010_010_010_010, // t
    0b101_101_101_101_111, // u
    0b101_101_101_101_010, // v
    0b101_101_111_111_101, // w
    0b101_101_010_101_101, // x
    0b101_101_010_010_010, // y
    0b111_001_010_100_111, // z
];

/// Angle units in a full turn.
pub const TURN: i32 = 1024;

/// The value of 1 in what [`sin_cos`] returns.
pub const UNIT: i32 = 1 << 14;

/// The sine and cosine of `angle` (in 1/1024 of a turn, any integer), each
/// times [`UNIT`]. Read from a table: no maths library is asked.
pub fn sin_cos(angle: i32) -> (i32, i32) {
    (sin(angle), sin(angle + TURN / 4))
}

fn sin(angle: i32) -> i32 {
    let a = angle.rem_euclid(TURN) as usize;
    let (quarter, r) = (a / 256, a % 256);
    match quarter {
        0 => QUARTER_SINE[r],
        1 => QUARTER_SINE[256 - r],
        2 => -QUARTER_SINE[r],
        _ => -QUARTER_SINE[256 - r],
    }
}

/// `round(sin(i × π / 512) × 16384)` for `i` in `0..=256`: a quarter wave.
/// Committed, not computed, so that it is the same on every platform.
#[rustfmt::skip]
const QUARTER_SINE: [i32; 257] = [
    0, 101, 201, 302, 402, 503, 603, 704, 804, 904, 1005, 1105,
    1205, 1306, 1406, 1506, 1606, 1706, 1806, 1906, 2006, 2105, 2205, 2305,
    2404, 2503, 2603, 2702, 2801, 2900, 2999, 3098, 3196, 3295, 3393, 3492,
    3590, 3688, 3786, 3883, 3981, 4078, 4176, 4273, 4370, 4467, 4563, 4660,
    4756, 4852, 4948, 5044, 5139, 5235, 5330, 5425, 5520, 5614, 5708, 5803,
    5897, 5990, 6084, 6177, 6270, 6363, 6455, 6547, 6639, 6731, 6823, 6914,
    7005, 7096, 7186, 7276, 7366, 7456, 7545, 7635, 7723, 7812, 7900, 7988,
    8076, 8163, 8250, 8337, 8423, 8509, 8595, 8680, 8765, 8850, 8935, 9019,
    9102, 9186, 9269, 9352, 9434, 9516, 9598, 9679, 9760, 9841, 9921, 10001,
    10080, 10159, 10238, 10316, 10394, 10471, 10549, 10625, 10702, 10778, 10853, 10928,
    11003, 11077, 11151, 11224, 11297, 11370, 11442, 11514, 11585, 11656, 11727, 11797,
    11866, 11935, 12004, 12072, 12140, 12207, 12274, 12340, 12406, 12472, 12537, 12601,
    12665, 12729, 12792, 12854, 12916, 12978, 13039, 13100, 13160, 13219, 13279, 13337,
    13395, 13453, 13510, 13567, 13623, 13678, 13733, 13788, 13842, 13896, 13949, 14001,
    14053, 14104, 14155, 14206, 14256, 14305, 14354, 14402, 14449, 14497, 14543, 14589,
    14635, 14680, 14724, 14768, 14811, 14854, 14896, 14937, 14978, 15019, 15059, 15098,
    15137, 15175, 15213, 15250, 15286, 15322, 15357, 15392, 15426, 15460, 15493, 15525,
    15557, 15588, 15619, 15649, 15679, 15707, 15736, 15763, 15791, 15817, 15843, 15868,
    15893, 15917, 15941, 15964, 15986, 16008, 16029, 16049, 16069, 16088, 16107, 16125,
    16143, 16160, 16176, 16192, 16207, 16221, 16235, 16248, 16261, 16273, 16284, 16295,
    16305, 16315, 16324, 16332, 16340, 16347, 16353, 16359, 16364, 16369, 16373, 16376,
    16379, 16381, 16383, 16384, 16384,
];

#[cfg(test)]
mod tests {
    use super::*;

    const INK: Rgb = [200, 10, 10];
    const PAPER: Rgb = [255, 255, 255];

    fn inked(c: &Canvas) -> Vec<Px> {
        let mut out = Vec::new();
        for y in 0..c.height() as i32 {
            for x in 0..c.width() as i32 {
                if c.get(x, y) == Some(INK) {
                    out.push((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn a_canvas_is_opaque_and_clips_what_falls_outside() {
        let mut c = Canvas::new(4, 3, PAPER);
        assert_eq!(c.rgba().len(), 4 * 3 * 4);
        assert!(c.rgba().chunks(4).all(|p| p == [255, 255, 255, 255]));
        c.set(-1, 0, INK);
        c.set(4, 0, INK);
        c.set(0, 3, INK);
        c.fill_rect(-10, -10, 2, 1, INK);
        assert_eq!(inked(&c), [(0, 0), (1, 0)]);
        assert_eq!(c.get(4, 0), None);
        c.line((-1000, 1), (1000, 1), INK);
        assert_eq!(inked(&c).len(), 2 + 4, "a long line is cut, and ends");
    }

    #[test]
    fn a_blend_mixes_by_alpha() {
        let mut c = Canvas::new(1, 1, [0, 100, 255]);
        c.blend(0, 0, [255, 100, 0], 0);
        assert_eq!(c.get(0, 0), Some([0, 100, 255]));
        c.blend(0, 0, [255, 100, 0], 128);
        assert_eq!(c.get(0, 0), Some([128, 100, 127]));
        c.blend(0, 0, [9, 8, 7], 255);
        assert_eq!(c.get(0, 0), Some([9, 8, 7]));
    }

    #[test]
    fn lines_reach_both_ends_in_every_direction() {
        for end in [(6, 0), (0, 6), (6, 6), (6, 2), (2, 6), (0, 0)] {
            for (a, b) in [((0, 0), end), (end, (0, 0)), ((6, 0), (0, end.1))] {
                let mut c = Canvas::new(7, 7, PAPER);
                c.line(a, b, INK);
                assert_eq!(c.get(a.0, a.1), Some(INK), "{a:?} to {b:?}");
                assert_eq!(c.get(b.0, b.1), Some(INK), "{a:?} to {b:?}");
                let longest = (b.0 - a.0).abs().max((b.1 - a.1).abs()) as usize;
                assert_eq!(inked(&c).len(), longest + 1, "{a:?} to {b:?}");
            }
        }
    }

    #[test]
    fn a_convex_fill_is_the_same_whichever_way_it_winds() {
        let square = [(2, 2), (6, 2), (6, 6), (2, 6)];
        let mut a = Canvas::new(9, 9, PAPER);
        a.fill_convex(&square, INK);
        // Pixel centres inside [2, 6] × [2, 6]: columns and rows 2 to 5.
        assert_eq!(inked(&a).len(), 16);
        assert_eq!(a.get(2, 2), Some(INK));
        assert_eq!(a.get(5, 5), Some(INK));
        assert_eq!(a.get(6, 6), Some(PAPER));
        let mut b = Canvas::new(9, 9, PAPER);
        let mut back = square;
        back.reverse();
        b.fill_convex(&back, INK);
        assert_eq!(a, b);
        // A diamond: its centre and the pixels around it, not its box.
        let mut d = Canvas::new(9, 9, PAPER);
        d.fill_convex(&[(4, 0), (8, 4), (4, 8), (0, 4)], INK);
        assert_eq!(d.get(4, 4), Some(INK));
        assert_eq!(d.get(0, 0), Some(PAPER));
        assert_eq!(d.get(7, 7), Some(PAPER));
        // No area, nothing filled; the outline still shows it.
        let mut flat = Canvas::new(9, 9, PAPER);
        flat.fill_convex(&[(1, 1), (5, 1), (5, 1), (1, 1)], INK);
        assert!(inked(&flat).is_empty());
        flat.outline(&[(1, 1), (5, 1), (5, 1), (1, 1)], INK);
        assert_eq!(inked(&flat).len(), 5);
    }

    #[test]
    fn a_disc_is_round_and_text_is_three_by_five() {
        let mut c = Canvas::new(9, 9, PAPER);
        c.disc((4, 4), 0, INK);
        assert_eq!(inked(&c), [(4, 4)]);
        c.disc((4, 4), 2, INK);
        assert_eq!(inked(&c).len(), 13);
        assert_eq!(c.get(2, 2), Some(PAPER));
        assert_eq!(c.get(2, 4), Some(INK));

        let mut t = Canvas::new(12, 5, PAPER);
        t.text(0, 0, "17-", INK, 1);
        assert_eq!(text_width("17-", 1), 11);
        assert_eq!(text_height(1), 5);
        let row = |y: i32| -> String {
            (0..11)
                .map(|x| if t.get(x, y) == Some(INK) { '#' } else { '.' })
                .collect()
        };
        assert_eq!(row(0), ".#..###....");
        assert_eq!(row(1), "##....#....");
        assert_eq!(row(2), ".#....#.###");
        assert_eq!(row(3), ".#....#....");
        assert_eq!(row(4), "###...#....");
        let mut big = Canvas::new(8, 10, PAPER);
        big.text(0, 0, "8", INK, 2);
        assert_eq!(inked(&big).len(), 13 * 4);
    }

    #[test]
    fn the_sine_table_is_a_wave() {
        assert_eq!(sin_cos(0), (0, UNIT));
        assert_eq!(sin_cos(TURN / 4), (UNIT, 0));
        assert_eq!(sin_cos(TURN / 2), (0, -UNIT));
        assert_eq!(sin_cos(3 * TURN / 4), (-UNIT, 0));
        assert_eq!(sin_cos(TURN), sin_cos(0));
        assert_eq!(sin_cos(-TURN / 4), (-UNIT, 0));
        // Eighth turns: sin = cos = 16384 / √2.
        assert_eq!(sin_cos(TURN / 8), (11585, 11585));
        for a in 0..TURN {
            let (s, c) = sin_cos(a);
            let length = i64::from(s) * i64::from(s) + i64::from(c) * i64::from(c);
            let one = i64::from(UNIT) * i64::from(UNIT);
            assert!((length - one).abs() < one / 4096, "angle {a}: {s}, {c}");
            assert_eq!(sin_cos(a + TURN), (s, c));
            assert_eq!(sin_cos(-a), (-s, c));
        }
    }

    #[test]
    fn a_blit_copies_a_canvas() {
        let mut small = Canvas::new(2, 2, INK);
        small.set(1, 1, PAPER);
        let mut c = Canvas::new(4, 4, PAPER);
        c.blit(&small, 1, 1);
        assert_eq!(inked(&c), [(1, 1), (2, 1), (1, 2)]);
        c.blit(&small, 3, 3);
        assert_eq!(c.get(3, 3), Some(INK));
    }
}
