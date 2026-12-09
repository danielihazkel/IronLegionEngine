//! The `Scalar` abstraction over simulation arithmetic (TDD §2.2 `scalar.rs`,
//! REQ-TECH-009, ADR-003).
//!
//! This is the only module in the workspace where float arithmetic is
//! permitted; everything else goes through the trait so that a fixed-point
//! implementation (`Fixed32`, Phase 8) can be substituted by changing `S`.
//!
//! `S` is the newtype [`F32`] rather than a bare `f32` alias: clippy's
//! `float_arithmetic` lint looks through type aliases, so an alias would
//! either fire on every sim expression or force the lint off. The newtype
//! keeps the lint on and makes mixing a raw `f32` into sim maths a type
//! error. (Deviation from the TDD text, recorded in TDD §2 by T0-052.)
//!
//! Determinism note (REQ-PLAT-003, T4-053): nothing here calls the
//! platform's maths library. `sin`, `cos` and `atan2` are the engine's own
//! (the section "The engine's own trigonometry" below), built from `+`,
//! `-`, `*`, `/` and float-to-integer casts on `f64`, which IEEE 754 fixes
//! to the last bit, and never a fused multiply-add. `sqrt` is the
//! processor's, which the same standard fixes too. So one build gives one
//! result on every machine: until T4-053 the three functions were the C
//! library's, and Windows, Linux and two versions of glibc ran one battle
//! to three outcomes (PRD OQ-12). [`maths_fingerprint`] is the constant a
//! test holds them to.
#![allow(clippy::float_arithmetic)]

use core::fmt::Debug;
use core::ops::{Add, Div, Mul, Neg, Sub};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::hash::{Hashable, StateHasher};

/// A fingerprint of the simulation's trigonometry: one hash over the bits
/// of `sin` and `cos` at 4,096 angles around the circle and at 4,096 far
/// ones, and of `atan2` over a 64 by 64 grid. Since T4-053 the three are
/// the engine's own, so the value is [`MATHS_FINGERPRINT`] on every
/// machine: a test here holds it, and `il_cli guard` prints it and refuses
/// to compare hash goldens on a machine where it is anything else (TDD
/// §17). It reads no state and feeds nothing back into a battle.
pub fn maths_fingerprint() -> u64 {
    // FNV-1a over the little-endian bytes of every result.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |v: f32| {
        for byte in v.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for k in 0..4096 {
        let near = k as f32 * (core::f32::consts::TAU / 4096.0);
        eat(Scalar::sin(near));
        eat(Scalar::cos(near));
        let far = (k as f32 - 2048.0) * 7.31;
        eat(Scalar::sin(far));
        eat(Scalar::cos(far));
    }
    for y in -32..32 {
        for x in -32..32 {
            eat(<f32 as Scalar>::atan2(
                y as f32 * 0.37 + 0.11,
                x as f32 * 0.53 + 0.07,
            ));
        }
    }
    hash
}

/// What [`maths_fingerprint`] is on every machine.
pub const MATHS_FINGERPRINT: u64 = 0x1076_cd80_4de2_fc58;

// ---- The engine's own trigonometry (T4-053) ----
//
// Every step is a rounded `f64` operation the standard defines exactly, in
// an order the source fixes, and the answer is rounded once to `f32`. The
// working error stays near 1e-15, eight decimal places under an `f32`'s
// last bit, so the result is the correctly rounded one except where the
// true value lies within that of a rounding boundary, and then it is the
// neighbour: never more than one unit in the last place (the tests sweep
// it). The constants were computed from 70-digit decimals and are written
// to the shortest form that reads back to the same `f64`.

/// `2/π`.
const TWO_OVER_PI: f64 = core::f64::consts::FRAC_2_PI;
/// `π/2` in three parts, the first two of at most 24 significant bits, so
/// that a multiple below `2^29` of either is exact in an `f64` and the
/// reduction of an angle loses nothing until the third.
const PIO2_HI: f64 = 1.570_796_251_296_997;
const PIO2_MID: f64 = 7.549_789_415_861_596e-8;
const PIO2_LO: f64 = 5.390_302_858_158_119e-15;
/// The largest angle `sin` and `cos` reduce, `2^29` radians: 85 million
/// turns, where neighbouring `f32` values are already 32 radians apart.
const TRIG_LIMIT: f32 = 536_870_912.0;

/// `1/3!`, `1/5!` … `1/13!`: the series of `sin` on `[-π/4, π/4]`, cut
/// where the next term is under `2e-14`.
const SIN_SERIES: [f64; 6] = [
    0.166_666_666_666_666_66,
    0.008_333_333_333_333_333,
    0.000_198_412_698_412_698_4,
    2.755_731_922_398_589_3e-6,
    2.505_210_838_544_172e-8,
    1.605_904_383_682_161_3e-10,
];
/// `1/2!`, `1/4!` … `1/12!`: the series of `cos` on `[-π/4, π/4]`, cut
/// where the next term is under `4e-13`.
const COS_SERIES: [f64; 6] = [
    0.5,
    0.041_666_666_666_666_664,
    0.001_388_888_888_888_889,
    2.480_158_730_158_73e-5,
    2.755_731_922_398_589e-7,
    2.087_675_698_786_81e-9,
];
/// `atan(i/16)` for `i` in `0..=16`.
const ATAN_SIXTEENTHS: [f64; 17] = [
    0.0,
    0.062_418_809_995_957_35,
    0.124_354_994_546_761_44,
    0.185_347_949_995_694_76,
    0.244_978_663_126_864_14,
    0.302_884_868_374_971_4,
    0.358_770_670_270_572_25,
    0.412_410_441_597_387_3,
    0.463_647_609_000_806_1,
    0.512_389_460_310_737_7,
    0.558_599_315_343_562_4,
    0.602_287_346_134_964_2,
    0.643_501_108_793_284_4,
    0.682_316_554_874_748_1,
    0.718_829_999_621_624_5,
    0.753_151_280_962_194_4,
    core::f64::consts::FRAC_PI_4,
];
/// `1/3`, `1/5`, `1/7`, `1/9`: the series of `atan` on `[-1/32, 1/32]`,
/// cut where the next term is under `3e-18`.
const ATAN_SERIES: [f64; 4] = [
    0.333_333_333_333_333_3,
    0.2,
    0.142_857_142_857_142_85,
    0.111_111_111_111_111_1,
];

/// `x = k × π/2 + r` with `r` in `[-π/4, π/4]`, for `|x| <= TRIG_LIMIT`.
/// `k` is the nearest whole number of quarter turns, halves away from
/// zero, so an angle and its negative reduce to opposite pairs.
#[inline]
fn quarter_turns(x: f32) -> (i64, f64) {
    let x = f64::from(x);
    let turns = x * TWO_OVER_PI;
    let k = (if turns < 0.0 {
        turns - 0.5
    } else {
        turns + 0.5
    }) as i64;
    let kf = k as f64;
    // The first two products and differences are exact (see `PIO2_HI`).
    let r = ((x - kf * PIO2_HI) - kf * PIO2_MID) - kf * PIO2_LO;
    (k, r)
}

/// `sin r` for `r` in `[-π/4, π/4]`. Odd to the bit, and `-0` for `-0`.
#[inline]
fn sin_kernel(r: f64) -> f64 {
    let [s3, s5, s7, s9, s11, s13] = SIN_SERIES;
    let r2 = r * r;
    r * (1.0 - r2 * (s3 - r2 * (s5 - r2 * (s7 - r2 * (s9 - r2 * (s11 - r2 * s13))))))
}

/// `cos r` for `r` in `[-π/4, π/4]`. Even to the bit, and `1` for `0`.
#[inline]
fn cos_kernel(r: f64) -> f64 {
    let [c2, c4, c6, c8, c10, c12] = COS_SERIES;
    let r2 = r * r;
    1.0 - r2 * (c2 - r2 * (c4 - r2 * (c6 - r2 * (c8 - r2 * (c10 - r2 * c12)))))
}

/// `sin x` (`quarter == 0`) or `cos x` (`quarter == 1`): the cosine is the
/// sine a quarter turn on. Not a number for one that is not finite; past
/// [`TRIG_LIMIT`] the angle counts as zero, a defined answer where an
/// `f32` no longer holds an angle at all.
#[inline]
fn own_sin(x: f32, quarter: i64) -> f32 {
    if x.is_nan() || x.is_infinite() {
        return f32::NAN;
    }
    let (k, r) = if x.abs() <= TRIG_LIMIT {
        quarter_turns(x)
    } else {
        (0, 0.0)
    };
    let v = match (k + quarter) & 3 {
        0 => sin_kernel(r),
        1 => cos_kernel(r),
        2 => -sin_kernel(r),
        _ => -cos_kernel(r),
    };
    v as f32
}

/// `atan z` for `z` in `[0, 1]`: the tabled angle of the nearest sixteenth
/// `c`, and the series at `(z - c) / (1 + z × c)`, which is within `1/32`.
#[inline]
fn atan_unit(z: f64) -> f64 {
    let [a3, a5, a7, a9] = ATAN_SERIES;
    let i = ((z * 16.0 + 0.5) as usize).min(16);
    let c = i as f64 * 0.0625;
    let t = (z - c) / (1.0 + z * c);
    let t2 = t * t;
    ATAN_SIXTEENTHS[i] + t * (1.0 - t2 * (a3 - t2 * (a5 - t2 * (a7 - t2 * a9))))
}

/// The angle of `(x, y)` in `[-π, π]`, with the conventions of IEEE 754 at
/// the edges: the sign of `y` is the answer's sign (so `(-0, -1)` is `-π`),
/// `(±0, +0)` is `±0`, two infinities meet at a diagonal, and a NaN gives
/// NaN.
#[inline]
fn own_atan2(y: f32, x: f32) -> f32 {
    if y.is_nan() || x.is_nan() {
        return f32::NAN;
    }
    let (ax, ay) = (f64::from(x).abs(), f64::from(y).abs());
    // The angle of (|x|, |y|), in [0, π/2].
    let first = if ay > ax {
        core::f64::consts::FRAC_PI_2 - atan_unit(ax / ay)
    } else if ay < ax {
        atan_unit(ay / ax)
    } else if ax == 0.0 {
        0.0
    } else {
        core::f64::consts::FRAC_PI_4
    };
    let half = if x.is_sign_negative() {
        core::f64::consts::PI - first
    } else {
        first
    };
    (if y.is_sign_negative() { -half } else { half }) as f32
}

/// Simulation number type. See the module docs.
pub trait Scalar:
    Copy
    + PartialOrd
    + PartialEq
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
    + Default
    + Debug
    + Serialize
    + DeserializeOwned
    + Hashable
    + Send
    + Sync
    + 'static
{
    const ZERO: Self;
    const ONE: Self;
    const HALF: Self;
    const PI: Self;
    const TAU: Self;

    /// Exact conversion from a small integer. The sanctioned way to write a
    /// numeric constant in sim code.
    fn from_i32(v: i32) -> Self;

    /// Conversion from content data. Data loading only; never in tick code.
    fn from_f32_data(v: f32) -> Self;

    /// Conversion for the renderer and UI. Never feeds back into the sim.
    fn to_f32_render(self) -> f32;

    fn sqrt(self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn atan2(y: Self, x: Self) -> Self;
    fn abs(self) -> Self;
    fn min(self, o: Self) -> Self;
    fn max(self, o: Self) -> Self;
    fn clamp(self, lo: Self, hi: Self) -> Self;
    /// Largest integer not greater than `self`.
    fn floor_i32(self) -> i32;

    /// `a * b + self`, computed as two rounded operations. Never a fused
    /// multiply-add: the fused form rounds once and would differ between
    /// CPUs that do and do not have FMA (REQ-TECH-010).
    ///
    /// Named `mul_add_rounded` rather than the TDD's `mul_add` because the
    /// inherent `f32::mul_add` is the fused form and would shadow a trait
    /// method of the same name. `f32::mul_add` is banned in sim crates by
    /// clippy (`disallowed-methods`).
    fn mul_add_rounded(self, a: Self, b: Self) -> Self;

    /// `true` for finite values; used by debug assertions only.
    fn is_finite(self) -> bool;
}

impl Scalar for f32 {
    const ZERO: Self = 0.0;
    const ONE: Self = 1.0;
    const HALF: Self = 0.5;
    const PI: Self = core::f32::consts::PI;
    const TAU: Self = core::f32::consts::TAU;

    #[inline]
    fn from_i32(v: i32) -> Self {
        v as f32
    }
    #[inline]
    fn from_f32_data(v: f32) -> Self {
        v
    }
    #[inline]
    fn to_f32_render(self) -> f32 {
        self
    }
    #[inline]
    fn sqrt(self) -> Self {
        f32::sqrt(self)
    }
    #[inline]
    fn sin(self) -> Self {
        own_sin(self, 0)
    }
    #[inline]
    fn cos(self) -> Self {
        own_sin(self, 1)
    }
    #[inline]
    fn atan2(y: Self, x: Self) -> Self {
        own_atan2(y, x)
    }
    #[inline]
    fn abs(self) -> Self {
        f32::abs(self)
    }
    #[inline]
    fn min(self, o: Self) -> Self {
        // Explicit comparison rather than `f32::min` so NaN handling is ours.
        if o < self { o } else { self }
    }
    #[inline]
    fn max(self, o: Self) -> Self {
        if o > self { o } else { self }
    }
    #[inline]
    fn clamp(self, lo: Self, hi: Self) -> Self {
        Scalar::min(Scalar::max(self, lo), hi)
    }
    #[inline]
    fn floor_i32(self) -> i32 {
        // Truncate, then step down for negative fractions. Same result as
        // `f32::floor(self) as i32` for every finite input (saturating like
        // the cast beyond the i32 range) without the libm `floorf` call the
        // baseline x86-64 target makes, which dominated grid rebuilds.
        let t = self as i32;
        // Branch-free so bucketing loops vectorise; saturating at i32::MIN.
        t.saturating_sub(i32::from((t as f32) > self))
    }
    #[inline]
    fn mul_add_rounded(self, a: Self, b: Self) -> Self {
        // Two separate operations on purpose; see the trait docs.
        let product = a * b;
        product + self
    }
    #[inline]
    fn is_finite(self) -> bool {
        f32::is_finite(self)
    }
}

/// The MVP simulation scalar: a transparent newtype over `f32` (see the
/// module docs for why it is not a bare alias). Serialises as a plain number.
#[derive(Copy, Clone, Default, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct F32(f32);

impl F32 {
    /// Bit pattern, for hashing and golden tests.
    #[inline]
    pub const fn to_bits(self) -> u32 {
        self.0.to_bits()
    }

    #[inline]
    pub const fn from_bits(bits: u32) -> Self {
        Self(f32::from_bits(bits))
    }
}

impl Debug for F32 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        Debug::fmt(&self.0, f)
    }
}

impl core::fmt::Display for F32 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Display::fmt(&self.0, f)
    }
}

impl Add for F32 {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }
}
impl Sub for F32 {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }
}
impl Mul for F32 {
    type Output = Self;
    #[inline]
    fn mul(self, o: Self) -> Self {
        Self(self.0 * o.0)
    }
}
impl Div for F32 {
    type Output = Self;
    #[inline]
    fn div(self, o: Self) -> Self {
        Self(self.0 / o.0)
    }
}
impl Neg for F32 {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Hashable for F32 {
    /// By bit pattern (SIM-DET-004).
    #[inline]
    fn hash_state(&self, h: &mut StateHasher) {
        h.write_u32(self.0.to_bits());
    }
}

impl Scalar for F32 {
    const ZERO: Self = Self(0.0);
    const ONE: Self = Self(1.0);
    const HALF: Self = Self(0.5);
    const PI: Self = Self(core::f32::consts::PI);
    const TAU: Self = Self(core::f32::consts::TAU);

    #[inline]
    fn from_i32(v: i32) -> Self {
        Self(v as f32)
    }
    #[inline]
    fn from_f32_data(v: f32) -> Self {
        Self(v)
    }
    #[inline]
    fn to_f32_render(self) -> f32 {
        self.0
    }
    #[inline]
    fn sqrt(self) -> Self {
        Self(Scalar::sqrt(self.0))
    }
    #[inline]
    fn sin(self) -> Self {
        Self(Scalar::sin(self.0))
    }
    #[inline]
    fn cos(self) -> Self {
        Self(Scalar::cos(self.0))
    }
    #[inline]
    fn atan2(y: Self, x: Self) -> Self {
        Self(<f32 as Scalar>::atan2(y.0, x.0))
    }
    #[inline]
    fn abs(self) -> Self {
        Self(Scalar::abs(self.0))
    }
    #[inline]
    fn min(self, o: Self) -> Self {
        Self(Scalar::min(self.0, o.0))
    }
    #[inline]
    fn max(self, o: Self) -> Self {
        Self(Scalar::max(self.0, o.0))
    }
    #[inline]
    fn clamp(self, lo: Self, hi: Self) -> Self {
        Self(Scalar::clamp(self.0, lo.0, hi.0))
    }
    #[inline]
    fn floor_i32(self) -> i32 {
        Scalar::floor_i32(self.0)
    }
    #[inline]
    fn mul_add_rounded(self, a: Self, b: Self) -> Self {
        Self(Scalar::mul_add_rounded(self.0, a.0, b.0))
    }
    #[inline]
    fn is_finite(self) -> bool {
        Scalar::is_finite(self.0)
    }
}

/// The simulation scalar. `F32` for MVP; `Fixed32` behind the `fixed`
/// feature in Phase 8 (TDD §1.1).
pub type S = F32;

#[cfg(test)]
// The platform's double precision is the yardstick of the accuracy tests,
// never the thing held: only tests may call it (clippy.toml, T4-053).
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn mul_add_is_two_rounded_operations() {
        // Values chosen so that a fused multiply-add would round differently.
        let cases: [(f32, f32, f32); 4] = [
            (1.000_000_1, 3.0, 1.0e-8),
            (0.1, 0.2, 0.3),
            (1.0e7, 1.0e-7, 1.0),
            (-2.5, 4.0, 10.000_001),
        ];
        for (a, b, c) in cases {
            let expected = {
                let p = a * b;
                p + c
            };
            assert_eq!(c.mul_add_rounded(a, b).to_bits(), expected.to_bits());
            let s = F32(c).mul_add_rounded(F32(a), F32(b));
            assert_eq!(s.to_bits(), expected.to_bits());
        }
    }

    #[test]
    fn constants_and_conversions() {
        assert_eq!(f32::from_i32(-7), -7.0);
        assert_eq!(f32::from_f32_data(1.5), 1.5);
        assert_eq!(1.5f32.to_f32_render(), 1.5);
        assert_eq!(f32::TAU, 2.0 * f32::PI);
        assert_eq!(f32::HALF + f32::HALF, f32::ONE);
        assert_eq!(2.7f32.floor_i32(), 2);
        assert_eq!((-2.3f32).floor_i32(), -3);
        assert_eq!((-2.0f32).floor_i32(), -2);
        assert_eq!((-0.5f32).floor_i32(), -1);
        assert_eq!(0.0f32.floor_i32(), 0);
        assert_eq!((-0.0f32).floor_i32(), 0);
        assert_eq!(3e9f32.floor_i32(), i32::MAX);
        assert_eq!((-3e9f32).floor_i32(), i32::MIN);
        for k in -2000..2000 {
            let v = k as f32 * 0.37;
            assert_eq!(v.floor_i32(), f32::floor(v) as i32, "{v}");
        }
        assert_eq!(Scalar::clamp(5.0f32, 0.0, 1.0), 1.0);
        assert_eq!(Scalar::clamp(-5.0f32, 0.0, 1.0), 0.0);
        assert_eq!(Scalar::min(1.0f32, 2.0), 1.0);
        assert_eq!(Scalar::max(1.0f32, 2.0), 2.0);
        assert_eq!(Scalar::sqrt(16.0f32), 4.0);
    }

    /// The one test that would fail on a machine whose arithmetic is not
    /// the standard's: CI runs it on Windows and on Linux.
    #[test]
    fn the_maths_fingerprint_is_one_constant_on_every_machine() {
        assert_eq!(
            maths_fingerprint(),
            MATHS_FINGERPRINT,
            "{:016x}",
            maths_fingerprint()
        );
    }

    /// How many `f32` values lie between `a` and `b`.
    fn ulps(a: f32, b: f32) -> u32 {
        let key = |v: f32| {
            let bits = v.to_bits() as i32;
            if bits < 0 { i32::MIN - bits } else { bits }
        };
        key(a).abs_diff(key(b))
    }

    /// The angles the sweeps visit: the circle finely, every quarter turn's
    /// neighbourhood, small and middling values, and far ones up to the
    /// limit.
    fn angles() -> Vec<f32> {
        let mut out = Vec::new();
        for k in -200_000..=200_000 {
            out.push(k as f32 * 3.141_592_7e-5);
        }
        for q in -64..=64 {
            let at = q as f32 * core::f32::consts::FRAC_PI_4;
            let mut v = at;
            for _ in 0..40 {
                out.push(v);
                v = f32::from_bits(v.to_bits().wrapping_add(1));
            }
            let mut v = at;
            for _ in 0..40 {
                out.push(v);
                v = f32::from_bits(v.to_bits().wrapping_sub(1));
            }
        }
        for e in -140..=29 {
            for m in [1.0f32, 1.1, 1.37, 1.570_796_4, 1.9] {
                let v = m * 2.0f32.powi(e);
                if v <= TRIG_LIMIT {
                    out.push(v);
                    out.push(-v);
                }
            }
        }
        for k in 0..60_000 {
            out.push(k as f32 * 8_947.3 + 0.37);
        }
        out.retain(|v| v.is_finite());
        out
    }

    #[test]
    fn sin_and_cos_are_within_one_unit_in_the_last_place() {
        // The platform's double precision is the yardstick, not the golden:
        // it is right to 1e-16, so its rounding to f32 is the true one but
        // for a tie it may break either way.
        let (mut worst, mut off) = (0, 0u32);
        let all = angles();
        for &x in &all {
            let (s, c) = (Scalar::sin(x), Scalar::cos(x));
            let (ts, tc) = (f64::from(x).sin() as f32, f64::from(x).cos() as f32);
            let d = ulps(s, ts).max(ulps(c, tc));
            assert!(d <= 1, "{x}: sin {s} against {ts}, cos {c} against {tc}");
            worst = worst.max(d);
            off += u32::from(ulps(s, ts) != 0) + u32::from(ulps(c, tc) != 0);
        }
        // Nearly every one is the correctly rounded value itself.
        assert!(
            (off as usize) * 1000 < all.len(),
            "{off} of {} differ",
            all.len() * 2
        );
        assert!(worst <= 1);
    }

    #[test]
    fn atan2_is_within_one_unit_in_the_last_place() {
        let mut values = vec![0.0f32, 1.0e-30, 1.0e-6, 3.4e38];
        for k in 1..=160 {
            values.push(k as f32 * 0.062_5);
            values.push(k as f32 * 0.731 + 0.013);
            values.push(1.0 / (k as f32 * 0.37));
            values.push(k as f32 * 977.0);
        }
        let mut off = 0usize;
        let mut count = 0usize;
        for &ay in &values {
            for &ax in &values {
                for (y, x) in [(ay, ax), (-ay, ax), (ay, -ax), (-ay, -ax)] {
                    let got = <f32 as Scalar>::atan2(y, x);
                    let truth = f64::from(y).atan2(f64::from(x)) as f32;
                    assert!(
                        ulps(got, truth) <= 1,
                        "atan2({y}, {x}): {got} against {truth}"
                    );
                    off += usize::from(got.to_bits() != truth.to_bits());
                    count += 1;
                }
            }
        }
        assert!(off * 1000 < count, "{off} of {count} differ");
    }

    #[test]
    fn the_exact_values_and_the_symmetries_hold_to_the_bit() {
        use core::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        let bits = |v: f32| v.to_bits();
        assert_eq!(bits(Scalar::sin(0.0f32)), bits(0.0));
        assert_eq!(bits(Scalar::sin(-0.0f32)), bits(-0.0));
        assert_eq!(bits(Scalar::cos(0.0f32)), bits(1.0));
        assert_eq!(bits(Scalar::cos(-0.0f32)), bits(1.0));
        let at = |y: f32, x: f32| bits(<f32 as Scalar>::atan2(y, x));
        assert_eq!(at(0.0, 1.0), bits(0.0));
        assert_eq!(at(-0.0, 1.0), bits(-0.0));
        assert_eq!(at(0.0, 0.0), bits(0.0));
        assert_eq!(at(1.0, 1.0), bits(FRAC_PI_4));
        assert_eq!(at(1.0, 0.0), bits(FRAC_PI_2));
        assert_eq!(at(-1.0, 0.0), bits(-FRAC_PI_2));
        assert_eq!(at(0.0, -1.0), bits(PI));
        assert_eq!(at(-0.0, -1.0), bits(-PI));
        assert_eq!(at(3.0, -3.0), bits(3.0 * FRAC_PI_4));
        assert_eq!(at(f32::INFINITY, f32::INFINITY), bits(FRAC_PI_4));
        assert_eq!(at(1.0, f32::INFINITY), bits(0.0));
        assert_eq!(at(1.0, f32::NEG_INFINITY), bits(PI));
        assert!(<f32 as Scalar>::atan2(f32::NAN, 1.0).is_nan());
        assert!(<f32 as Scalar>::atan2(1.0, f32::NAN).is_nan());
        for &x in &angles() {
            assert_eq!(bits(Scalar::sin(-x)), bits(-Scalar::sin(x)), "{x}");
            assert_eq!(bits(Scalar::cos(-x)), bits(Scalar::cos(x)), "{x}");
            let (s, c) = (Scalar::sin(x), Scalar::cos(x));
            assert!((s * s + c * c - 1.0).abs() < 3.0e-7, "{x}");
            assert_eq!(at(-s, c), bits(-<f32 as Scalar>::atan2(s, c)), "{x}");
        }
        // The newtype is the same function.
        assert_eq!(
            S::from_f32_data(0.7).sin().to_bits(),
            bits(Scalar::sin(0.7f32))
        );
        assert_eq!(
            S::from_f32_data(0.7).cos().to_bits(),
            bits(Scalar::cos(0.7f32))
        );
        assert_eq!(
            S::atan2(S::from_f32_data(0.7), S::from_f32_data(-0.2)).to_bits(),
            at(0.7, -0.2)
        );
    }

    #[test]
    fn an_angle_that_is_none_has_a_defined_answer() {
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(Scalar::sin(x).is_nan());
            assert!(Scalar::cos(x).is_nan());
        }
        for x in [TRIG_LIMIT * 2.0, -1.0e20, f32::MAX, f32::MIN] {
            assert_eq!(Scalar::sin(x), 0.0);
            assert_eq!(Scalar::cos(x), 1.0);
        }
        // The limit itself is still reduced.
        let (s, c) = (Scalar::sin(TRIG_LIMIT), Scalar::cos(TRIG_LIMIT));
        assert!((s * s + c * c - 1.0).abs() < 3.0e-7);
        assert!(s != 0.0);
    }

    #[test]
    fn newtype_matches_f32_bit_for_bit() {
        let a = S::from_f32_data(1.7);
        let b = S::from_i32(3);
        assert_eq!((a * b + S::HALF).to_bits(), (1.7f32 * 3.0 + 0.5).to_bits());
        assert_eq!((a / b - S::ONE).to_bits(), (1.7f32 / 3.0 - 1.0).to_bits());
        assert_eq!((-a).to_bits(), (-1.7f32).to_bits());
        assert_eq!(S::from_i32(16).sqrt(), S::from_i32(4));
        assert_eq!(S::from_f32_data(2.7).floor_i32(), 2);
        assert_eq!(Scalar::clamp(S::from_i32(5), S::ZERO, S::ONE), S::ONE);
        assert_eq!(S::PI.to_f32_render(), core::f32::consts::PI);
        assert!(S::from_i32(1) < S::from_i32(2));
        assert_eq!(
            serde_json::to_string(&S::from_f32_data(1.5)).unwrap(),
            "1.5"
        );
        assert_eq!(serde_json::from_str::<S>("2").unwrap(), S::from_i32(2));
        assert_eq!(format!("{:?}", S::from_f32_data(0.25)), "0.25");
    }
}
