//! The sound generator (T4-042, Agent Interface Spec §8.3): a sound recipe
//! rendered to the samples the engine plays, in integer arithmetic only,
//! so that the same recipe and seed give the same bytes on every machine.
//!
//! A layer is a source (a tone from a phase accumulator, or noise from an
//! xorshift generator), an optional one-pole filter and a level, each
//! following its envelope. The layers are summed, a loop's tail is
//! crossfaded into its head, and the sum is scaled to the recipe's peak.
//!
//! Fixed point: a wave is Q14 (16,384 is full scale), an envelope's value
//! is Q8 (its unit times 256), a phase is a full turn in 2^32, a filter's
//! coefficient is Q16. The sine comes from the committed quarter-wave
//! table of [`crate::raster::sin_cos`], read with linear interpolation.

use crate::pack::SAMPLE_RATE;
use crate::raster;
use crate::recipe::{Envelope, FilterKind, HZ_RANGE, Layer, SoundRecipe, Wave};

pub(crate) const RATE: i64 = SAMPLE_RATE as i64;
/// Full scale of a wave.
pub(crate) const ONE: i64 = 1 << 14;
/// 2π in Q16.
pub(crate) const TWO_PI_Q16: i64 = 411_775;

/// Milliseconds as a count of samples.
pub(crate) fn samples(ms: u32) -> i64 {
    i64::from(ms) * RATE / 1000
}

/// xorshift64, the generator's only randomness.
pub(crate) struct Rng(u64);

impl Rng {
    /// Seeded from the recipe's name and seed, the variation, the layer
    /// and what the numbers are for, so that no two streams are the same.
    fn new(recipe: &SoundRecipe, variation: u32, layer: u32, purpose: u32) -> Self {
        Self::seeded(&recipe.name, &[recipe.seed, variation, layer, purpose])
    }

    /// Seeded from a name and the words that tell one stream from another.
    pub(crate) fn seeded(name: &str, words: &[u32]) -> Self {
        let mut state = 0xcbf2_9ce4_8422_2325u64;
        let mut mix =
            |byte: u8| state = (state ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
        name.bytes().for_each(&mut mix);
        for word in words {
            word.to_le_bytes().into_iter().for_each(&mut mix);
        }
        Self(state.max(1))
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// White noise in Q14.
    pub(crate) fn noise(&mut self) -> i64 {
        ((self.next() >> 49) as i64) - ONE
    }

    /// A whole number from `-spread` to `spread`.
    fn around(&mut self, spread: u32) -> i64 {
        let span = u64::from(spread) * 2 + 1;
        (self.next() >> 16).rem_euclid(span) as i64 - i64::from(spread)
    }
}

/// An envelope as samples: breakpoints `(sample, value in Q8)`, walked
/// forward.
pub(crate) struct Curve {
    points: Vec<(i64, i64)>,
    at: usize,
}

impl Curve {
    /// `scale` multiplies every value, in per mille.
    pub(crate) fn new(envelope: &Envelope, scale: i64) -> Self {
        Self {
            points: envelope
                .points()
                .iter()
                .map(|p| (samples(p[0]), i64::from(p[1]) * 256 * scale / 1000))
                .collect(),
            at: 0,
        }
    }

    /// The value at sample `i`; `i` must not go backwards between calls.
    pub(crate) fn value(&mut self, i: i64) -> i64 {
        while self.at + 1 < self.points.len() && self.points[self.at + 1].0 <= i {
            self.at += 1;
        }
        let (s0, v0) = self.points[self.at];
        match self.points.get(self.at + 1) {
            Some(&(s1, v1)) if i > s0 => v0 + (v1 - v0) * (i - s0) / (s1 - s0),
            _ => v0,
        }
    }
}

/// A tone of `wave` at `phase`, in Q14. Every wave but the square starts
/// at zero and rises, so that a tone that starts loud does not click.
pub(crate) fn tone(wave: Wave, phase: u32) -> i64 {
    let p = i64::from(phase >> 16);
    match wave {
        Wave::Sine => {
            let index = (phase >> 22) as i32;
            let part = i64::from((phase >> 6) & 0xFFFF);
            let a = i64::from(raster::sin_cos(index).0);
            let b = i64::from(raster::sin_cos((index + 1) % raster::TURN).0);
            a + (((b - a) * part) >> 16)
        }
        Wave::Triangle => ONE - (((p + ONE) & 0xFFFF) - 2 * ONE).abs(),
        Wave::Saw => (((p + 2 * ONE) & 0xFFFF) - 2 * ONE) / 2,
        Wave::Square => {
            if p < 2 * ONE {
                ONE
            } else {
                -ONE
            }
        }
        Wave::Noise => 0,
    }
}

/// Adds one layer to `sum` (Q22: a Q14 wave times a Q8 level).
fn layer(recipe: &SoundRecipe, variation: u32, index: u32, layer: &Layer, sum: &mut [i64]) {
    // What this variation strays by: nothing for the first.
    let (mut pitch, mut level, mut late) = (1000i64, 1000i64, 0u32);
    if variation > 1 {
        let mut draw = Rng::new(recipe, variation, index, 1);
        pitch += draw.around(layer.vary.pitch_pct * 10);
        level += draw.around(layer.vary.level_pct * 10);
        late = (draw.around(layer.vary.offset_ms) + i64::from(layer.vary.offset_ms)) as u32 / 2;
    }
    let hz = |q8: i64| q8.clamp(i64::from(HZ_RANGE.0) * 256, i64::from(HZ_RANGE.1) * 256);
    let is_noise = layer.wave == Wave::Noise;
    let mut freq = layer
        .freq_hz
        .as_ref()
        .map(|e| Curve::new(e, if is_noise { 1000 } else { pitch }));
    let mut cutoff = layer.filter.as_ref().map(|f| {
        (
            f.kind,
            Curve::new(&f.cutoff_hz, if is_noise { pitch } else { 1000 }),
        )
    });
    let mut loud = Curve::new(&layer.level, level);
    let mut noise = Rng::new(recipe, variation, index, 0);
    let start = samples(layer.offset_ms + late);
    let mut phase = 0u32;
    // The low-pass's state, the wave in Q22.
    let mut low = 0i64;
    for i in start..sum.len() as i64 {
        let t = i - start;
        let mut x = if is_noise {
            noise.noise()
        } else {
            let x = tone(layer.wave, phase);
            let f = freq.as_mut().map_or(0, |c| hz(c.value(t)));
            // A full turn is 2^32; `f` is hertz in Q8.
            phase = phase.wrapping_add(((f << 32) / (RATE * 256)) as u32);
            x
        };
        if let Some((kind, curve)) = cutoff.as_mut() {
            // One pole: y += a (x - y), a = w / (1 + w), w = 2π fc / fs.
            let w = hz(curve.value(t)) * TWO_PI_Q16 / (RATE * 256);
            let a = (w << 16) / ((1 << 16) + w);
            low += (a * ((x << 8) - low)) >> 16;
            x = match kind {
                FilterKind::Lowpass => low >> 8,
                FilterKind::Highpass => x - (low >> 8),
            };
        }
        sum[i as usize] += x * loud.value(t);
    }
}

/// Renders one variation of a recipe (`variation` counts from 1): 16-bit
/// samples at [`SAMPLE_RATE`], `length_ms` long.
pub fn render(recipe: &SoundRecipe, variation: u32) -> Vec<i16> {
    let length = samples(recipe.length_ms) as usize;
    let fade = if recipe.looped {
        samples(recipe.loop_fade_ms).min(length as i64 / 2) as usize
    } else {
        0
    };
    // A loop is rendered past its end, and what runs over is faded into
    // its head: the last sample is then followed by the first as it was
    // followed by the next.
    let mut sum = vec![0i64; length + fade];
    for (i, l) in recipe.layers.iter().enumerate() {
        layer(recipe, variation, i as u32, l, &mut sum);
    }
    for k in 0..fade {
        let (head, tail) = (sum[k], sum[length + k]);
        sum[k] = (head * k as i64 + tail * (fade - k) as i64) / fade as i64;
    }
    sum.truncate(length);
    to_peak(&sum, recipe.peak)
}

/// A sum of layers scaled so that its largest sample is `peak` per mille
/// of full scale, rounded to the nearest sample; silence stays silence.
pub(crate) fn to_peak(sum: &[i64], peak: u32) -> Vec<i16> {
    let largest = sum.iter().map(|s| s.abs()).max().unwrap_or(0);
    if largest == 0 {
        return vec![0; sum.len()];
    }
    let target = i64::from(peak) * 32_767 / 1000;
    sum.iter()
        .map(|s| ((s * target * 2 + s.signum() * largest) / (largest * 2)) as i16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::{self, Use};
    use crate::recipe::parse_sound;

    fn recipe(body: &str) -> SoundRecipe {
        parse_sound(&format!("{{ name: \"t\", {body} }}"))
            .unwrap_or_else(|e| panic!("{}", e.message))
    }

    #[test]
    fn a_tone_has_its_pitch_its_length_and_its_peak() {
        let r = recipe(
            "length_ms: 1000, peak: 500, layers: [{ wave: \"sine\", freq_hz: 441, level: 1000 }]",
        );
        let pcm = render(&r, 1);
        assert_eq!(pcm.len(), 22_050);
        assert_eq!(pcm[0], 0, "a sine starts at zero");
        let peak = pcm.iter().map(|s| i32::from(*s).abs()).max().unwrap();
        assert_eq!(peak, 16_383, "500 per mille of 32,767");
        // 441 Hz at 22,050 Hz is a period of 50 samples: 882 crossings.
        let crossings = pcm.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!((880..=884).contains(&crossings), "{crossings}");
    }

    #[test]
    fn every_wave_stays_inside_full_scale() {
        for wave in [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square] {
            let (mut lo, mut hi) = (0, 0);
            for step in 0..4096u32 {
                let x = tone(wave, step << 20);
                (lo, hi) = (lo.min(x), hi.max(x));
            }
            assert!(lo >= -ONE && hi <= ONE, "{wave:?}: {lo}..{hi}");
            assert!(
                lo <= -ONE + 64 && hi >= ONE - 64,
                "{wave:?} uses the range: {lo}..{hi}"
            );
            if wave != Wave::Square {
                assert_eq!(tone(wave, 0), 0, "{wave:?} starts at zero");
            }
        }
    }

    #[test]
    fn an_envelope_is_straight_lines_between_its_points() {
        let mut c = Curve::new(&Envelope::Points(vec![[0, 0], [100, 1000], [300, 0]]), 1000);
        assert_eq!(c.value(0), 0);
        assert_eq!(
            c.value(samples(50)),
            256_000 * 1102 / 2205,
            "half way up, to a sample"
        );
        assert_eq!(c.value(samples(100)), 256_000);
        assert_eq!(c.value(samples(200)), 128_000);
        assert_eq!(c.value(samples(300)), 0);
        assert_eq!(c.value(samples(900)), 0, "the last value holds");
        let mut constant = Curve::new(&Envelope::Constant(700), 500);
        assert_eq!(constant.value(12_345), 700 * 256 / 2);
    }

    #[test]
    fn a_filter_keeps_its_side_of_the_cutoff() {
        let energy = |filter: &str| -> i64 {
            let r = recipe(&format!(
                "length_ms: 500, seed: 5, peak: 800, layers: [{{ wave: \"noise\", level: 1000 }}, {{ wave: \"sine\", freq_hz: 100, level: 1000{filter} }}]"
            ));
            // The share of the sum that moves slowly: what a low tone adds.
            let pcm = render(&r, 1);
            pcm.chunks(110)
                .map(|c| c.iter().map(|s| i64::from(*s)).sum::<i64>().abs())
                .sum()
        };
        let plain = energy("");
        let high = energy(", filter: { kind: \"highpass\", cutoff_hz: 4000 }");
        let low = energy(", filter: { kind: \"lowpass\", cutoff_hz: 4000 }");
        assert!(
            high * 3 < plain,
            "a high-pass at 4 kHz takes a 100 Hz tone away: {high} of {plain}"
        );
        assert!(
            low * 10 > plain * 9,
            "a low-pass at 4 kHz leaves it: {low} of {plain}"
        );
    }

    #[test]
    fn variations_are_other_takes_and_each_is_the_same_every_time() {
        let text = include_str!("../../../docs/schemas/examples/sound-recipe.clash.json5");
        let r = parse_sound(text).unwrap();
        let (one, two) = (render(&r, 1), render(&r, 2));
        assert_eq!(one, render(&r, 1));
        assert_eq!(two, render(&r, 2));
        assert_eq!(one.len(), two.len());
        assert_ne!(one, two);
        let other_seed = SoundRecipe {
            seed: 12,
            ..r.clone()
        };
        assert_ne!(render(&other_seed, 1), one);
        for pcm in [&one, &two] {
            let m = measure::measure(pcm, SAMPLE_RATE);
            assert_eq!(m.peak, 26_213, "800 per mille");
            assert_eq!(m.faults(Use::OneShot, &measure::BOUNDS), [], "{m:?}");
        }
    }

    #[test]
    fn a_loop_wraps_without_a_click() {
        let text = include_str!("../../../docs/schemas/examples/sound-recipe.roar_loop.json5");
        let r = parse_sound(text).unwrap();
        let pcm = render(&r, 1);
        assert_eq!(pcm.len(), samples(1900) as usize);
        let m = measure::measure(&pcm, SAMPLE_RATE);
        assert_eq!(m.faults(Use::Loop, &measure::BOUNDS), [], "{m:?}");
        // A hum cut where it is far from its start clicks; crossfaded, the
        // same hum does not.
        let hum = |looped: bool| {
            let r = recipe(&format!(
                "length_ms: 503, loop: {looped}, loop_fade_ms: 100, layers: [{{ wave: \"sine\", freq_hz: 100, level: 1000 }}]"
            ));
            measure::measure(&render(&r, 1), SAMPLE_RATE)
        };
        let (cut, faded) = (hum(false), hum(true));
        assert!(cut.seam > cut.mean_step * 20, "{cut:?}");
        assert!(faded.seam <= faded.mean_step * 2, "{faded:?}");
    }
}
