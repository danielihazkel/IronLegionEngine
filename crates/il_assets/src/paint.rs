//! The sprite generator's painter (T4-041, Agent Interface Spec §8.2): a
//! frame is drawn as filled polygons at four sub-samples a pixel a side,
//! then averaged down to pixels, and the dark outline is laid around what
//! is opaque. Integers only, so a frame is the same bytes on every machine.
//!
//! A sample holds a colour and whether it takes the side's colour (the
//! team mask). Polygons are filled by scan line with the even-odd rule, so
//! a ring is two contours; whatever is drawn later covers what is under it.

use crate::raster::{Rgb, TURN, UNIT, sin_cos};
use crate::rgba::Image;

/// Sub-samples a pixel a side.
pub const SS: i32 = 4;
/// A point in sub-samples.
pub type P = (i32, i32);

/// What a layer is drawn in: a colour, and whether the side's colour
/// replaces it (then the colour is the pale neutral the tint shows true on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint {
    pub rgb: Rgb,
    pub team: bool,
}

/// The pale neutral a `team` layer is drawn in.
pub const TEAM_NEUTRAL: Rgb = [232, 232, 232];

impl Paint {
    pub const fn of(rgb: Rgb) -> Self {
        Self { rgb, team: false }
    }

    pub const TEAM: Paint = Paint {
        rgb: TEAM_NEUTRAL,
        team: true,
    };

    /// The colour at `per_cent` of its brightness (a rim, a shadow).
    pub fn shade(self, per_cent: u32) -> Self {
        let c = |v: u8| ((u32::from(v) * per_cent + 50) / 100).min(255) as u8;
        Self {
            rgb: [c(self.rgb[0]), c(self.rgb[1]), c(self.rgb[2])],
            team: self.team,
        }
    }
}

/// How a fill varies over its samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    Flat,
    /// A fine speckle: mail.
    Speckle,
    /// Darker rows: scales.
    Rows,
    /// Darker columns: the flaps of a linen skirt.
    Columns,
}

const COVERED: u32 = 1 << 24;
const TEAM: u32 = 1 << 25;

/// One frame at sub-sample resolution.
pub struct Hi {
    w: i32,
    h: i32,
    px: Vec<u32>,
    xs: Vec<i64>,
}

/// The whole square root of `v`.
pub fn isqrt(v: i64) -> i64 {
    if v <= 0 {
        return 0;
    }
    let mut x = v;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + v / x) / 2;
    }
    x
}

/// A circle of radii `rx` by `ry` around `c` as a polygon.
pub fn ellipse(c: P, rx: i32, ry: i32) -> Vec<P> {
    const N: i32 = 20;
    (0..N)
        .map(|i| {
            let (s, co) = sin_cos(i * TURN / N);
            (
                c.0 + (i64::from(rx) * i64::from(co) / i64::from(UNIT)) as i32,
                c.1 + (i64::from(ry) * i64::from(s) / i64::from(UNIT)) as i32,
            )
        })
        .collect()
}

/// The polygon moved outward from its middle by `by` sub-samples.
pub fn grown(points: &[P], by: i32) -> Vec<P> {
    let n = points.len().max(1) as i64;
    let cx = points.iter().map(|p| i64::from(p.0)).sum::<i64>() / n;
    let cy = points.iter().map(|p| i64::from(p.1)).sum::<i64>() / n;
    points
        .iter()
        .map(|p| {
            let (dx, dy) = (i64::from(p.0) - cx, i64::from(p.1) - cy);
            let d = isqrt(dx * dx + dy * dy).max(1);
            (
                (i64::from(p.0) + dx * i64::from(by) / d) as i32,
                (i64::from(p.1) + dy * i64::from(by) / d) as i32,
            )
        })
        .collect()
}

impl Hi {
    /// An empty frame of `width` by `height` pixels.
    pub fn new(width: u32, height: u32) -> Self {
        let (w, h) = (width as i32 * SS, height as i32 * SS);
        Self {
            w,
            h,
            px: vec![0; (w * h) as usize],
            xs: Vec::new(),
        }
    }

    /// Fills what the contours enclose (even-odd): a sample is inside when
    /// its centre is.
    pub fn fill(&mut self, contours: &[&[P]], paint: Paint, pattern: Pattern) {
        let (mut y0, mut y1) = (i32::MAX, i32::MIN);
        for p in contours.iter().flat_map(|c| c.iter()) {
            y0 = y0.min(p.1);
            y1 = y1.max(p.1);
        }
        let dark = paint.shade(72);
        let word = |p: Paint| {
            COVERED
                | if p.team { TEAM } else { 0 }
                | u32::from(p.rgb[0]) << 16
                | u32::from(p.rgb[1]) << 8
                | u32::from(p.rgb[2])
        };
        let (plain, darker) = (word(paint), word(dark));
        for y in y0.max(0)..y1.min(self.h) {
            // The row's centre line, in halves, against every edge.
            let line = i64::from(2 * y + 1);
            self.xs.clear();
            for contour in contours {
                let n = contour.len();
                for i in 0..n {
                    let (a, b) = (contour[i], contour[(i + 1) % n]);
                    let (ay, by) = (i64::from(2 * a.1), i64::from(2 * b.1));
                    if (ay <= line) == (by <= line) {
                        continue;
                    }
                    // The crossing's x in 1/256 of a sample.
                    let x = i64::from(a.0) * 256
                        + (i64::from(b.0) - i64::from(a.0)) * 256 * (line - ay) / (by - ay);
                    self.xs.push(x);
                }
            }
            self.xs.sort_unstable();
            for pair in self.xs.as_chunks::<2>().0 {
                // Samples whose centre x + 1/2 lies in [pair[0], pair[1]).
                let from = (pair[0] - 128 + 255).div_euclid(256).max(0);
                let to = (pair[1] - 128 + 255).div_euclid(256).min(i64::from(self.w));
                for x in from..to {
                    let x = x as i32;
                    let shaded = match pattern {
                        Pattern::Flat => false,
                        Pattern::Speckle => (x / SS + y / SS) % 2 == 0 && (x / 2 + y / 2) % 2 == 0,
                        Pattern::Rows => (y / SS) % 3 == 0,
                        Pattern::Columns => (x / SS) % 3 == 0,
                    };
                    self.px[(y * self.w + x) as usize] = if shaded { darker } else { plain };
                }
            }
        }
    }

    /// A thick line with round ends.
    pub fn stroke(&mut self, a: P, b: P, r: i32, paint: Paint, pattern: Pattern) {
        let r = r.max(1);
        let (dx, dy) = (i64::from(b.0 - a.0), i64::from(b.1 - a.1));
        let len = isqrt(dx * dx + dy * dy);
        if len > 0 {
            let nx = (-dy * i64::from(r) / len) as i32;
            let ny = (dx * i64::from(r) / len) as i32;
            let quad = [
                (a.0 + nx, a.1 + ny),
                (b.0 + nx, b.1 + ny),
                (b.0 - nx, b.1 - ny),
                (a.0 - nx, a.1 - ny),
            ];
            self.fill(&[&quad], paint, pattern);
            self.fill(&[&ellipse(b, r, r)], paint, pattern);
        }
        self.fill(&[&ellipse(a, r, r)], paint, pattern);
    }

    /// The frame as pixels and its team mask (one byte a pixel), and
    /// whether any pixel takes the side's colour. A pixel is the mean of
    /// its covered samples. With `outline`, every pixel that is at least
    /// half covered, and every pixel beside one, is laid over that colour
    /// and made opaque, and the rest is cleared: a hard edge with a dark
    /// line around it.
    pub fn finish(&self, outline: Option<Rgb>) -> (Image, Vec<u8>, bool) {
        let (w, h) = ((self.w / SS) as u32, (self.h / SS) as u32);
        let mut image = Image::new(w, h);
        let mut mask = vec![0u8; (w * h) as usize];
        for y in 0..h {
            for x in 0..w {
                let (mut n, mut team) = (0u32, 0u32);
                let mut sum = [0u32; 3];
                for sy in 0..SS {
                    for sx in 0..SS {
                        let s =
                            self.px[((y as i32 * SS + sy) * self.w + x as i32 * SS + sx) as usize];
                        if s & COVERED == 0 {
                            continue;
                        }
                        n += 1;
                        team += u32::from(s & TEAM != 0);
                        sum[0] += (s >> 16) & 255;
                        sum[1] += (s >> 8) & 255;
                        sum[2] += s & 255;
                    }
                }
                if n == 0 {
                    continue;
                }
                let c = |v: u32| ((v + n / 2) / n) as u8;
                let alpha = (n * 255 / (SS * SS) as u32) as u8;
                image.put(x, y, [c(sum[0]), c(sum[1]), c(sum[2]), alpha]);
                mask[(y * w + x) as usize] = ((team * 255 + n / 2) / n) as u8;
            }
        }
        if let Some(line) = outline {
            let solid = |x: i64, y: i64| {
                x >= 0
                    && y >= 0
                    && x < i64::from(w)
                    && y < i64::from(h)
                    && image.get(x as u32, y as u32)[3] >= crate::rgba::OPAQUE
            };
            let mut out = Image::new(w, h);
            for y in 0..h {
                for x in 0..w {
                    let (xi, yi) = (i64::from(x), i64::from(y));
                    let near = solid(xi, yi)
                        || solid(xi - 1, yi)
                        || solid(xi + 1, yi)
                        || solid(xi, yi - 1)
                        || solid(xi, yi + 1);
                    let i = (y * w + x) as usize;
                    if !near {
                        mask[i] = 0;
                        continue;
                    }
                    let p = image.get(x, y);
                    let a = u32::from(p[3]);
                    let over = |c: u8, under: u8| {
                        ((u32::from(c) * a + u32::from(under) * (255 - a) + 127) / 255) as u8
                    };
                    out.put(
                        x,
                        y,
                        [
                            over(p[0], line[0]),
                            over(p[1], line[1]),
                            over(p[2], line[2]),
                            255,
                        ],
                    );
                    mask[i] = ((u32::from(mask[i]) * a + 127) / 255) as u8;
                }
            }
            image = out;
        }
        let any = mask.iter().any(|m| *m > 0);
        (image, mask, any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_filled_by_its_sample_centres() {
        let mut hi = Hi::new(4, 4);
        // Two whole pixels and half of a third, the second row only.
        let square = [(0, 4), (10, 4), (10, 8), (0, 8)];
        hi.fill(&[&square], Paint::of([200, 100, 50]), Pattern::Flat);
        let (image, mask, any) = hi.finish(None);
        assert_eq!(image.get(0, 1), [200, 100, 50, 255]);
        assert_eq!(image.get(1, 1), [200, 100, 50, 255]);
        assert_eq!(image.get(2, 1), [200, 100, 50, 127], "half covered");
        assert_eq!(image.get(3, 1)[3], 0);
        assert_eq!(image.get(0, 0)[3], 0);
        assert!(!any && mask.iter().all(|m| *m == 0));
    }

    #[test]
    fn a_ring_is_two_contours_and_a_team_layer_is_masked() {
        let mut hi = Hi::new(8, 8);
        let (outer, inner) = (ellipse((16, 16), 14, 14), ellipse((16, 16), 8, 8));
        hi.fill(&[&outer, &inner], Paint::TEAM, Pattern::Flat);
        let (image, mask, any) = hi.finish(None);
        assert_eq!(image.get(4, 4)[3], 0, "the hole");
        assert_eq!(image.get(1, 4), [232, 232, 232, 255]);
        assert_eq!(mask[4 * 8 + 1], 255);
        assert!(any);
        // Something drawn over it is not the side's.
        hi.fill(&[&outer], Paint::of([10, 20, 30]), Pattern::Flat);
        let (image, mask, any) = hi.finish(None);
        assert_eq!(image.get(4, 4), [10, 20, 30, 255]);
        assert!(!any && mask[4 * 8 + 4] == 0);
    }

    #[test]
    fn the_outline_closes_the_figure_and_clears_the_rest() {
        let mut hi = Hi::new(8, 8);
        hi.fill(&[&ellipse((16, 16), 7, 7)], Paint::TEAM, Pattern::Flat);
        let line = [26, 20, 16];
        let (image, mask, _) = hi.finish(Some(line));
        // The four pixels of the middle are the layer, whole; the pixels
        // beside them, half covered, are laid over the line and closed;
        // nothing beyond is left.
        assert_eq!(image.get(3, 3), [232, 232, 232, 255]);
        assert_eq!(mask[3 * 8 + 3], 255);
        let edge = image.get(3, 2);
        assert_eq!(edge[3], 255);
        assert!(edge[0] > 26 && edge[0] < 232, "{edge:?}");
        assert_eq!(mask[2 * 8 + 3], 127, "half of it is the side's");
        assert_eq!(image.get(3, 1)[3], 0);
        assert_eq!(image.get(2, 2)[3], 0, "a corner that was barely touched");
        assert_eq!(mask[2 * 8 + 2], 0);
        assert!(
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] == 0 || p[3] == 255)
        );
    }

    #[test]
    fn roots_strokes_and_growth() {
        assert_eq!(
            [0, 1, 15, 16, 17, 1_000_000].map(isqrt),
            [0, 1, 3, 4, 4, 1000]
        );
        let mut hi = Hi::new(8, 4);
        hi.stroke((6, 8), (26, 8), 4, Paint::of([9, 9, 9]), Pattern::Flat);
        let (image, _, _) = hi.finish(None);
        assert_eq!(image.get(4, 1)[3], 255);
        assert_eq!(image.get(4, 3)[3], 0);
        let grown = grown(&[(0, 0), (10, 0), (10, 10), (0, 10)], 2);
        assert_eq!(grown[0], (-1, -1));
        assert_eq!(grown[2], (11, 11));
    }
}
