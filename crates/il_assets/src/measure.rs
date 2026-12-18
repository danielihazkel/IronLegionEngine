//! What a sample measures, and the bounds the sample lints hold it to
//! (Agent Interface Spec §8.6, REQ-AGT-023, T4-033).
//!
//! These are the numbers a person's ear judged before: is it clipped, is it
//! loud enough to be heard beside the others and not louder than them, does
//! it start when the event happens, does a loop click where it wraps. Every
//! one is an integer computed from the 16-bit samples, so a sample measures
//! the same on every system.

/// Full scale of a 16-bit sample.
pub const FULL_SCALE: u32 = 32_768;
/// A sample at or beyond this magnitude is at the rail.
pub const RAIL: u32 = 32_767;
/// Samples at the rail in a row that count as clipping: one touching
/// sample is a peak, a run of them is a flattened wave.
pub const CLIP_RUN: u32 = 3;
/// A sample at or below this magnitude is silence (1 % of full scale,
/// about −40 dB).
pub const SILENCE: u32 = 328;
/// The loudness is measured over windows of this many milliseconds.
pub const WINDOW_MS: u32 = 20;

/// What one sample measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measurements {
    pub sample_rate: u32,
    /// Sample frames.
    pub samples: u32,
    /// Whole milliseconds, rounded down.
    pub length_ms: u32,
    /// The largest magnitude, 0 to [`FULL_SCALE`].
    pub peak: u32,
    /// Samples inside runs of [`CLIP_RUN`] or more at the rail.
    pub clipped: u32,
    /// Loudness: the root mean square over the windows that are not
    /// silent, 0 to [`FULL_SCALE`]; 0 when every window is silent.
    pub loudness: u32,
    /// Milliseconds before the first sample above [`SILENCE`].
    pub leading_silence_ms: u32,
    /// Milliseconds after the last sample above [`SILENCE`].
    pub trailing_silence_ms: u32,
    /// The mean of the samples: a wave that does not rest on zero.
    pub dc_offset: i32,
    /// The jump from the last sample back to the first, which a loop
    /// plays every time it wraps.
    pub seam: u32,
    /// The mean jump between neighbouring samples, to weigh the seam by.
    pub mean_step: u32,
}

/// The integer square root, rounded down.
pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    // Newton's iteration from above; it falls monotonically to the root.
    let mut x = 1u64 << (n.ilog2() / 2 + 1);
    loop {
        let y = (x + n / x) / 2;
        if y >= x {
            return x;
        }
        x = y;
    }
}

fn magnitude(s: i16) -> u32 {
    u32::from(s.unsigned_abs())
}

/// Measures mono 16-bit samples at `sample_rate`.
pub fn measure(pcm: &[i16], sample_rate: u32) -> Measurements {
    let rate = u64::from(sample_rate.max(1));
    let ms = |frames: usize| (frames as u64 * 1000 / rate) as u32;
    let mut m = Measurements {
        sample_rate,
        samples: pcm.len() as u32,
        length_ms: ms(pcm.len()),
        peak: 0,
        clipped: 0,
        loudness: 0,
        leading_silence_ms: ms(pcm.len()),
        trailing_silence_ms: ms(pcm.len()),
        dc_offset: 0,
        seam: 0,
        mean_step: 0,
    };
    if pcm.is_empty() {
        return m;
    }

    let mut sum = 0i64;
    let mut run = 0u32;
    let close_run = |run: u32, clipped: &mut u32| {
        if run >= CLIP_RUN {
            *clipped += run;
        }
    };
    for s in pcm {
        let a = magnitude(*s);
        m.peak = m.peak.max(a);
        sum += i64::from(*s);
        if a >= RAIL {
            run += 1;
        } else {
            close_run(run, &mut m.clipped);
            run = 0;
        }
    }
    close_run(run, &mut m.clipped);
    m.dc_offset = (sum / pcm.len() as i64) as i32;

    if let Some(first) = pcm.iter().position(|s| magnitude(*s) > SILENCE) {
        let last = pcm
            .iter()
            .rposition(|s| magnitude(*s) > SILENCE)
            .unwrap_or(first);
        m.leading_silence_ms = ms(first);
        m.trailing_silence_ms = ms(pcm.len() - 1 - last);
    }

    // Loudness over the windows that hold sound: the pauses of a sample do
    // not make it quieter to the ear.
    let window = ((rate * u64::from(WINDOW_MS) / 1000) as usize).max(1);
    let floor = u64::from(SILENCE) * u64::from(SILENCE);
    let (mut squares, mut counted) = (0u64, 0u64);
    for w in pcm.chunks(window) {
        let sq: u64 = w
            .iter()
            .map(|s| u64::from(magnitude(*s)) * u64::from(magnitude(*s)))
            .sum();
        if sq / w.len() as u64 >= floor {
            squares += sq;
            counted += w.len() as u64;
        }
    }
    if let Some(mean) = squares.checked_div(counted) {
        m.loudness = isqrt(mean) as u32;
    }

    let jump = |a: i16, b: i16| (i32::from(a) - i32::from(b)).unsigned_abs();
    m.seam = jump(pcm[0], pcm[pcm.len() - 1]);
    if pcm.len() > 1 {
        let steps: u64 = pcm.windows(2).map(|w| u64::from(jump(w[1], w[0]))).sum();
        m.mean_step = (steps / (pcm.len() as u64 - 1)) as u32;
    }
    m
}

/// What a sample is used as: a loop wraps, so its seam is heard and its
/// ends are not silence to trim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
    /// Played once per event.
    OneShot,
    /// Played end to start for as long as it is needed (the roar).
    Loop,
    /// A track of a music set: a loop, and a long one.
    Music,
}

impl Use {
    /// True for what wraps onto itself.
    pub fn wraps(self) -> bool {
        self != Use::OneShot
    }

    /// The word a report says it with.
    pub fn name(self) -> &'static str {
        match self {
            Use::OneShot => "one_shot",
            Use::Loop => "loop",
            Use::Music => "music",
        }
    }
}

/// One bound a sample is outside of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// A run of samples at the rail: the wave was flattened.
    Clipped,
    /// The peak is below [`Bounds::peak_min`]: lost beside the others.
    Quiet,
    /// The loudness is outside [`Bounds::loudness_min`] to
    /// [`Bounds::loudness_max`].
    Loudness,
    /// Shorter than [`Bounds::length_min_ms`] or longer than the maximum
    /// of its use.
    Length,
    /// A one-shot that starts or ends with more silence than allowed: the
    /// sound comes late, or holds a voice for nothing.
    Silence,
    /// The wave rests off zero by more than [`Bounds::dc_max`].
    DcOffset,
    /// A loop whose wrap jumps by more than its neighbouring samples do.
    LoopClick,
}

impl Fault {
    /// Every fault, in the order the lint table lists them.
    pub const ALL: [Self; 7] = [
        Self::Clipped,
        Self::Quiet,
        Self::Loudness,
        Self::Length,
        Self::Silence,
        Self::DcOffset,
        Self::LoopClick,
    ];
}

/// The bounds of the sample lints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// The peak a sample must reach (a quarter of full scale, −12 dB).
    pub peak_min: u32,
    /// The loudness a sample must reach (about −30 dB).
    pub loudness_min: u32,
    /// The loudness a sample must stay under (−6 dB: a full-scale sine
    /// measures 23,170, a square wave 32,767).
    pub loudness_max: u32,
    pub length_min_ms: u32,
    /// The longest a one-shot may be: it holds a voice for its length.
    pub one_shot_max_ms: u32,
    /// The longest a loop may be (the memory it takes).
    pub loop_max_ms: u32,
    /// The longest a track of a music set may be.
    pub music_max_ms: u32,
    /// Silence a one-shot may start with.
    pub leading_silence_max_ms: u32,
    /// Silence a one-shot may end with.
    pub trailing_silence_max_ms: u32,
    /// The DC offset's magnitude a sample may have (1 % of full scale).
    pub dc_max: u32,
    /// A loop's seam may be this many mean steps...
    pub seam_steps_max: u32,
    /// ...plus this much, so that a very smooth loop is not held to zero.
    pub seam_slack: u32,
}

/// The bounds `il_cli assets lint` holds every sample to (Agent Interface
/// Spec §8.6).
pub const BOUNDS: Bounds = Bounds {
    peak_min: 8_192,
    loudness_min: 1_000,
    loudness_max: 16_384,
    length_min_ms: 30,
    one_shot_max_ms: 4_000,
    loop_max_ms: 20_000,
    music_max_ms: 120_000,
    leading_silence_max_ms: 20,
    trailing_silence_max_ms: 250,
    dc_max: 328,
    seam_steps_max: 8,
    seam_slack: 64,
};

impl Measurements {
    /// The bounds this sample is outside of, in [`Fault::ALL`]'s order;
    /// empty for a sample the lints pass.
    pub fn faults(&self, used_as: Use, bounds: &Bounds) -> Vec<Fault> {
        let mut out = Vec::new();
        if self.clipped > 0 {
            out.push(Fault::Clipped);
        }
        if self.peak < bounds.peak_min {
            out.push(Fault::Quiet);
        }
        if self.loudness < bounds.loudness_min || self.loudness > bounds.loudness_max {
            out.push(Fault::Loudness);
        }
        let length_max = match used_as {
            Use::OneShot => bounds.one_shot_max_ms,
            Use::Loop => bounds.loop_max_ms,
            Use::Music => bounds.music_max_ms,
        };
        if self.length_ms < bounds.length_min_ms || self.length_ms > length_max {
            out.push(Fault::Length);
        }
        if used_as == Use::OneShot
            && (self.leading_silence_ms > bounds.leading_silence_max_ms
                || self.trailing_silence_ms > bounds.trailing_silence_max_ms)
        {
            out.push(Fault::Silence);
        }
        if self.dc_offset.unsigned_abs() > bounds.dc_max {
            out.push(Fault::DcOffset);
        }
        if used_as.wraps() && self.seam > self.mean_step * bounds.seam_steps_max + bounds.seam_slack
        {
            out.push(Fault::LoopClick);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 22_050;

    /// `periods` whole periods of a triangle wave of `amplitude`, 100
    /// samples a period (220.5 periods a second): it starts at its trough
    /// and ends one step above it, so it loops without a seam.
    fn triangle(amplitude: i32, periods: i32) -> Vec<i16> {
        let period = 100;
        (0..period * periods)
            .map(|i| {
                let p = i % period;
                let half = period / 2;
                let up = if p < half { p } else { period - p };
                (amplitude * (2 * up - half) / half) as i16
            })
            .collect()
    }

    #[test]
    fn the_integer_root_rounds_down() {
        for n in [0u64, 1, 2, 3, 4, 15, 16, 17, 1_000_000, u64::from(u32::MAX)] {
            let r = isqrt(n);
            assert!(r * r <= n && (r + 1) * (r + 1) > n, "isqrt({n}) = {r}");
        }
        assert_eq!(isqrt(u64::MAX), u64::from(u32::MAX));
    }

    #[test]
    fn a_plain_tone_measures_what_it_is() {
        let pcm = triangle(16_000, 110);
        let m = measure(&pcm, RATE);
        assert_eq!(m.samples, 11_000);
        assert_eq!(m.length_ms, 498);
        assert_eq!(m.peak, 16_000);
        assert_eq!(m.clipped, 0);
        // A triangle's root mean square is its amplitude over the root of 3.
        assert!((9_100..=9_400).contains(&m.loudness), "{}", m.loudness);
        assert_eq!((m.leading_silence_ms, m.trailing_silence_ms), (0, 0));
        assert_eq!(m.dc_offset, 0);
        assert_eq!(m.mean_step, 640);
        assert_eq!(m.faults(Use::OneShot, &BOUNDS), []);
        assert_eq!(m.faults(Use::Loop, &BOUNDS), []);
    }

    #[test]
    fn pauses_do_not_lower_the_loudness() {
        let tone = triangle(16_000, 44);
        let mut pcm = tone.clone();
        pcm.extend(std::iter::repeat_n(0i16, (RATE / 2) as usize));
        pcm.extend(&tone);
        let whole = measure(&pcm, RATE);
        let alone = measure(&tone, RATE);
        assert_eq!(whole.length_ms, 899);
        // The two windows that are half pause are counted whole.
        assert!(whole.loudness.abs_diff(alone.loudness) < 400);
    }

    #[test]
    fn each_fault_is_its_own_bound() {
        let only = |pcm: &[i16], used_as: Use| measure(pcm, RATE).faults(used_as, &BOUNDS);

        // A wave pushed into the rail.
        let clipped: Vec<i16> = triangle(16_000, 66)
            .iter()
            .map(|s| (i32::from(*s) * 4).clamp(-32_768, 32_767) as i16)
            .collect();
        let m = measure(&clipped, RATE);
        assert!(m.clipped > 1000, "{}", m.clipped);
        assert_eq!(
            m.faults(Use::OneShot, &BOUNDS),
            [Fault::Clipped, Fault::Loudness]
        );
        // One sample touching the rail is a peak, not clipping.
        let mut touch = triangle(16_000, 66);
        touch[50] = i16::MAX;
        assert_eq!(measure(&touch, RATE).clipped, 0);

        assert_eq!(only(&triangle(4_000, 66), Use::OneShot), [Fault::Quiet]);
        assert_eq!(
            only(&triangle(1_200, 66), Use::OneShot),
            [Fault::Quiet, Fault::Loudness]
        );
        assert_eq!(only(&triangle(16_000, 2), Use::OneShot), [Fault::Length]);
        assert_eq!(
            only(&triangle(16_000, 1_103), Use::OneShot),
            [Fault::Length]
        );
        assert_eq!(only(&triangle(16_000, 1_103), Use::Loop), []);

        let mut late = vec![0i16; (RATE / 10) as usize];
        late.extend(triangle(16_000, 66));
        assert_eq!(measure(&late, RATE).leading_silence_ms, 100);
        assert_eq!(only(&late, Use::OneShot), [Fault::Silence]);
        assert!(
            !only(&late, Use::Loop).contains(&Fault::Silence),
            "a loop's ends are not trimmed"
        );
        let mut tail = triangle(16_000, 66);
        tail.extend(std::iter::repeat_n(0i16, (RATE / 2) as usize));
        assert_eq!(measure(&tail, RATE).trailing_silence_ms, 500);
        assert_eq!(only(&tail, Use::OneShot), [Fault::Silence]);

        let lifted: Vec<i16> = triangle(12_000, 66).iter().map(|s| s + 2_000).collect();
        let m = measure(&lifted, RATE);
        assert_eq!(m.dc_offset, 2_000);
        assert_eq!(m.faults(Use::OneShot, &BOUNDS), [Fault::DcOffset]);

        // A loop cut at its crest wraps from the top of the wave to the
        // bottom; the same wave cut at a whole period does not.
        let whole = triangle(16_000, 220);
        assert_eq!(measure(&whole, RATE).seam, 640);
        assert_eq!(only(&whole, Use::Loop), []);
        let cut = &whole[..whole.len() - 50];
        let m = measure(cut, RATE);
        assert!(m.seam > 30_000, "{}", m.seam);
        assert_eq!(m.faults(Use::Loop, &BOUNDS), [Fault::LoopClick]);
        assert_eq!(m.faults(Use::OneShot, &BOUNDS), []);
    }

    #[test]
    fn silence_and_nothing_measure_without_a_panic() {
        let m = measure(&[], RATE);
        assert_eq!((m.samples, m.peak, m.loudness), (0, 0, 0));
        let m = measure(&[0; 2205], RATE);
        assert_eq!((m.leading_silence_ms, m.trailing_silence_ms), (100, 100));
        assert_eq!(m.loudness, 0);
        assert_eq!(
            m.faults(Use::OneShot, &BOUNDS),
            [Fault::Quiet, Fault::Loudness, Fault::Silence]
        );
    }
}
