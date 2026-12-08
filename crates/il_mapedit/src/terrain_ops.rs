//! The three height edits a map script has and the editor's tool panel
//! does not (T4-043, Agent Interface Spec §8.4): a hill, a ridge, and
//! rolling ground from seeded noise. They work on the document's height
//! samples (`cols × rows`, `cell` metres apart, in metres) like the brush
//! does; `MapSession::edit_heights` makes each one history step and keeps
//! the result inside what a heightmap holds.
//!
//! `hill` and `ridge` use the brush's own falloff and nothing but sums,
//! products, quotients and a square root. `noise` computes its lattice and
//! its interpolation in integers and converts once at the end, so all
//! three give the same samples on every machine.

use glam::Vec2;

use crate::brush::Falloff;

/// The height samples an operation works on: `cols × rows` of them, row by
/// row from the south-west corner, `cell` metres apart, in metres.
pub struct Ground<'a> {
    pub heights: &'a mut [f32],
    pub cols: u32,
    pub rows: u32,
    pub cell: f32,
}

impl Ground<'_> {
    /// Where sample `(i, j)` lies, in metres.
    fn point(&self, i: u32, j: u32) -> Vec2 {
        Vec2::new(i as f32 * self.cell, j as f32 * self.cell)
    }

    fn add(&mut self, i: u32, j: u32, metres: f32) {
        self.heights[(j * self.cols + i) as usize] += metres;
    }
}

/// Adds `height × falloff(d / radius)` to every sample within `radius` of
/// `at`: a hill, or with a negative height a hollow.
pub fn hill(ground: &mut Ground, at: Vec2, radius: f32, height: f32, falloff: Falloff) {
    if radius <= 0.0 {
        return;
    }
    for j in 0..ground.rows {
        for i in 0..ground.cols {
            let d = ground.point(i, j).distance(at);
            if d <= radius {
                ground.add(i, j, height * falloff.weight(d / radius));
            }
        }
    }
}

/// The distance from `p` to the segment `a`-`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.dot(ab);
    if len2 <= 0.0 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Adds `height × falloff(d / radius)` to every sample within `radius` of
/// the polyline `points`, `d` being the distance to its nearest point: a
/// ridge, or with a negative height a valley.
pub fn ridge(ground: &mut Ground, points: &[Vec2], radius: f32, height: f32, falloff: Falloff) {
    if radius <= 0.0 || points.is_empty() {
        return;
    }
    for j in 0..ground.rows {
        for i in 0..ground.cols {
            let p = ground.point(i, j);
            let d = if points.len() == 1 {
                p.distance(points[0])
            } else {
                points
                    .windows(2)
                    .map(|s| segment_distance(p, s[0], s[1]))
                    .fold(f32::INFINITY, f32::min)
            };
            if d <= radius {
                ground.add(i, j, height * falloff.weight(d / radius));
            }
        }
    }
}

/// Fixed point of the noise: positions and lengths in 1/1024 m.
const Q: i64 = 1024;
/// One in the interpolation's fixed point (Q16).
const ONE: i64 = 1 << 16;

/// The lattice value at `(x, y)` of `octave`: an integer hash in
/// `[-32768, 32767]`.
fn lattice(seed: u32, octave: u32, x: i64, y: i64) -> i64 {
    let mut h = seed ^ octave.wrapping_mul(0x9E37_79B9);
    for v in [x as u32, y as u32] {
        h ^= v.wrapping_mul(0x85EB_CA6B);
        h = h.rotate_left(13).wrapping_mul(0xC2B2_AE35);
    }
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    i64::from((h >> 16) as u16) - 32_768
}

/// Value noise at `(x, y)` (Q10 metres) on a lattice `spacing` apart
/// (Q10 metres): the four corners' values blended with a smoothstep, in
/// `[-32768, 32767]`.
fn value_noise(seed: u32, octave: u32, x: i64, y: i64, spacing: i64) -> i64 {
    let (gx, gy) = (x.div_euclid(spacing), y.div_euclid(spacing));
    let smooth = |r: i64| -> i64 {
        let t = r * ONE / spacing;
        (t * t / ONE) * (3 * ONE - 2 * t) / ONE
    };
    let (sx, sy) = (smooth(x.rem_euclid(spacing)), smooth(y.rem_euclid(spacing)));
    let v = |dx: i64, dy: i64| lattice(seed, octave, gx + dx, gy + dy);
    let top = v(0, 0) * (ONE - sx) + v(1, 0) * sx;
    let bottom = v(0, 1) * (ONE - sx) + v(1, 1) * sx;
    (top / ONE * (ONE - sy) + bottom / ONE * sy) / ONE
}

/// Rolling ground: adds seeded value noise of up to `amplitude` metres up
/// or down, its largest swells `scale` metres from crest to crest, each
/// further octave half as wide and half as high. With `area`, only inside
/// that rectangle (two opposite corners).
pub fn noise(
    ground: &mut Ground,
    seed: u32,
    amplitude: f32,
    scale: f32,
    octaves: u32,
    area: Option<[Vec2; 2]>,
) {
    let octaves = octaves.clamp(1, 5);
    let cell_q = ((ground.cell * Q as f32).round() as i64).max(1);
    // Two lattice cells from crest to crest.
    let spacing = ((scale * 0.5 * Q as f32).round() as i64).max(1);
    let amplitude_q = (amplitude * Q as f32).round() as i64;
    // The octaves' weights 1, 1/2, 1/4… sum to (2^n − 1) / 2^(n−1).
    let weights = (1i64 << octaves) - 1;
    let inside = |p: Vec2| {
        area.is_none_or(|[a, b]| {
            p.x >= a.x.min(b.x) && p.x <= a.x.max(b.x) && p.y >= a.y.min(b.y) && p.y <= a.y.max(b.y)
        })
    };
    for j in 0..ground.rows {
        for i in 0..ground.cols {
            if !inside(ground.point(i, j)) {
                continue;
            }
            let (x, y) = (i64::from(i) * cell_q, i64::from(j) * cell_q);
            let mut sum = 0i64;
            for o in 0..octaves {
                let n = value_noise(seed, o, x, y, (spacing >> o).max(1));
                sum += n * (1i64 << (octaves - 1 - o));
            }
            // `sum / weights` is in [-32768, 32767]; times the amplitude
            // (Q10 metres) it is metres in Q25.
            let metres_q25 = sum * amplitude_q / weights;
            ground.add(i, j, metres_q25 as f32 / (1i64 << 25) as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(cols: u32, rows: u32, h: f32) -> Vec<f32> {
        vec![h; (cols * rows) as usize]
    }

    /// `heights` as samples 4 m apart.
    fn ground(heights: &mut [f32], cols: u32, rows: u32) -> Ground<'_> {
        Ground {
            heights,
            cols,
            rows,
            cell: 4.0,
        }
    }

    #[test]
    fn a_hill_is_its_height_at_the_summit_and_nothing_past_its_radius() {
        let mut h = flat(51, 51, 10.0);
        let summit = Vec2::new(100.0, 100.0);
        hill(
            &mut ground(&mut h, 51, 51),
            summit,
            40.0,
            12.0,
            Falloff::Smooth,
        );
        let at = |i: u32, j: u32| h[(j * 51 + i) as usize];
        assert_eq!(at(25, 25), 22.0);
        assert_eq!(at(25, 36), 10.0, "44 m from the summit");
        assert!(at(25, 30) > 10.0 && at(25, 30) < 22.0);
        let mut hollow = flat(51, 51, 10.0);
        hill(
            &mut ground(&mut hollow, 51, 51),
            summit,
            40.0,
            -6.0,
            Falloff::Linear,
        );
        assert_eq!(hollow[(25 * 51 + 25) as usize], 4.0);
    }

    #[test]
    fn a_ridge_keeps_its_height_along_the_crest() {
        let mut h = flat(51, 51, 0.0);
        let crest = [Vec2::new(40.0, 100.0), Vec2::new(160.0, 100.0)];
        ridge(
            &mut ground(&mut h, 51, 51),
            &crest,
            20.0,
            8.0,
            Falloff::Smooth,
        );
        let at = |i: u32, j: u32| h[(j * 51 + i) as usize];
        for i in 10..=40 {
            assert_eq!(at(i, 25), 8.0, "sample {i} on the crest");
        }
        assert_eq!(at(25, 31), 0.0, "24 m off the crest");
        assert!(at(25, 27) > 0.0 && at(25, 27) < 8.0);
        assert_eq!(at(5, 25), 0.0, "20 m past the crest's end: the rim");
        assert!(at(7, 25) > 0.0, "the end is rounded");
    }

    #[test]
    fn noise_stays_within_its_amplitude_and_follows_its_seed() {
        let make = |seed: u32| {
            let mut h = flat(101, 76, 50.0);
            noise(&mut ground(&mut h, 101, 76), seed, 3.0, 120.0, 3, None);
            h
        };
        let a = make(7);
        assert_eq!(a, make(7), "the same seed, the same ground");
        assert_ne!(a, make(8));
        let (lo, hi) = a
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
        assert!(lo >= 47.0 && hi <= 53.0, "{lo}..{hi}");
        assert!(hi - lo > 2.0, "the ground rolls: {lo}..{hi}");
        // Neighbouring samples differ by little: the noise is smooth.
        let step = a
            .windows(2)
            .enumerate()
            .filter(|(k, _)| (k + 1) % 101 != 0)
            .map(|(_, w)| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(step < 1.0, "largest step {step}");
    }

    #[test]
    fn noise_in_an_area_leaves_the_rest_alone() {
        let mut h = flat(101, 76, 50.0);
        let area = [Vec2::new(100.0, 100.0), Vec2::new(200.0, 200.0)];
        noise(&mut ground(&mut h, 101, 76), 3, 4.0, 64.0, 2, Some(area));
        assert_eq!(h[0], 50.0);
        assert_eq!(h[(60 * 101 + 80) as usize], 50.0);
        assert!(
            (25..=50).any(|j| (25..=50).any(|i| h[(j * 101 + i) as usize] != 50.0)),
            "the rectangle is touched"
        );
    }

    /// The checksum the Linux and the Windows run must both give (the Done
    /// when of T4-043): the three operations on one small map.
    #[test]
    fn the_three_operations_have_one_checksum_on_every_system() {
        let mut h = flat(101, 76, 20.0);
        let crest = [
            Vec2::new(30.0, 250.0),
            Vec2::new(210.0, 180.0),
            Vec2::new(380.0, 260.0),
        ];
        let mut g = ground(&mut h, 101, 76);
        hill(&mut g, Vec2::new(120.5, 90.25), 70.0, 9.5, Falloff::Smooth);
        ridge(&mut g, &crest, 45.0, -6.25, Falloff::Linear);
        noise(&mut g, 20_261_208, 2.5, 96.0, 4, None);
        // FNV-1a over the samples' bits.
        let mut sum = 0xcbf2_9ce4_8422_2325u64;
        for v in &h {
            for b in v.to_bits().to_le_bytes() {
                sum = (sum ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
        assert_eq!(sum, CHECKSUM, "{sum:#018x}");
    }

    const CHECKSUM: u64 = 0x2a76_362f_e799_d8de;
}
