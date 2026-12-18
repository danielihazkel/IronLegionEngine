//! The music generator (T5-060, Agent Interface Spec §8.9, REQ-AGT-031): a
//! music recipe rendered to the loop the engine plays, in integer
//! arithmetic only, so that the same recipe gives the same bytes on every
//! machine.
//!
//! A recipe is a tempo, a scale, instruments, patterns of notes and the
//! order of the patterns. An instrument is built from the layers of the
//! sound generator ([`crate::synth`]): a tone or noise, an optional
//! one-pole filter, a level over the note's time. A note is added into the
//! piece where it starts, and what rings past the end of the piece is added
//! at its start: the file is one turn of something that repeats, and wraps
//! with no seam to hide.
//!
//! A tone that follows its note is tuned to a whole number of cycles in the
//! piece and takes its phase from the place in the piece, not from the
//! note's start. Two notes of one pitch are then in step wherever they
//! meet, at the wrap too, so a drone handed from one note to the next
//! (a release as long as the attack) keeps one level.
//!
//! Pitches come from a committed table of the twelve equal-tempered
//! semitones over A = 440 Hz; no maths library is asked.

use std::collections::BTreeMap;

use il_data::json5::{FileId, parse_json5};
use serde::Deserialize;

use crate::codes;
use crate::recipe::{Allow, Envelope, Filter, FilterKind, HZ_RANGE, RecipeError, Wave};
use crate::synth::{Curve, ONE, RATE, Rng, TWO_PI_Q16, samples, to_peak, tone};

/// `docs/schemas/music-recipe.schema.json`.
pub const MUSIC_SCHEMA: &str = include_str!("../../../docs/schemas/music-recipe.schema.json");

/// The shortest and the longest piece, in milliseconds.
pub const LENGTH_MS: (u32, u32) = (1_000, 120_000);

/// The lowest and the highest degree a note may name.
const DEGREES: i32 = 28;

/// `2^(k / 12)` for the twelve semitones, times 65,536.
const SEMITONE_Q16: [i64; 12] = [
    65_536, 69_433, 73_562, 77_936, 82_570, 87_480, 92_682, 98_193, 104_032, 110_218, 116_772,
    123_715,
];

/// The pitch of a MIDI note in hertz, times 65,536 (69 is A = 440 Hz).
pub fn note_hz_q16(midi: i32) -> i64 {
    let from_a = midi - 69;
    let octave = from_a.div_euclid(12);
    let hz = 440 * SEMITONE_Q16[from_a.rem_euclid(12) as usize];
    if octave >= 0 {
        hz << octave
    } else {
        hz >> -octave
    }
}

/// One layer of an instrument.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Voice {
    pub wave: Wave,
    /// A tone that follows the note: its pitch in per cent of the note's.
    pub ratio_pct: Option<u32>,
    /// A tone that does not follow the note: its pitch over the note's time.
    pub freq_hz: Option<Envelope>,
    pub level: Envelope,
    pub filter: Option<Filter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Instrument {
    #[serde(default = "full")]
    pub gain: u32,
    #[serde(default = "release")]
    pub release_ms: u32,
    pub layers: Vec<Voice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Pattern {
    pub beats: u32,
    /// Instrument → notes, each `[step, degree, steps]` or with a level.
    pub notes: BTreeMap<String, Vec<Vec<i32>>>,
}

/// A music recipe (`assets_src/music/<name>.json5`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MusicRecipe {
    pub name: String,
    #[serde(default)]
    pub seed: u32,
    pub bpm: u32,
    #[serde(default = "four")]
    pub steps_per_beat: u32,
    pub root: i32,
    pub scale: Vec<i32>,
    #[serde(default = "peak")]
    pub peak: u32,
    pub instruments: BTreeMap<String, Instrument>,
    pub patterns: BTreeMap<String, Pattern>,
    pub order: Vec<String>,
    #[serde(default)]
    pub lint_allow: Vec<Allow>,
}

fn full() -> u32 {
    1000
}

fn release() -> u32 {
    60
}

fn four() -> u32 {
    4
}

fn peak() -> u32 {
    700
}

/// One note as the renderer reads it.
struct Note<'a> {
    instrument: &'a Instrument,
    /// The instrument's place among the recipe's, for the noise's seed.
    instrument_index: u32,
    /// Steps from the start of the piece.
    step: i64,
    steps: i64,
    midi: i32,
    /// Per mille.
    level: i64,
}

impl MusicRecipe {
    /// The steps of the whole piece.
    fn steps(&self) -> i64 {
        self.order
            .iter()
            .filter_map(|name| self.patterns.get(name))
            .map(|p| i64::from(p.beats * self.steps_per_beat))
            .sum()
    }

    /// The sample a step of the piece starts at.
    fn sample_of(&self, step: i64) -> i64 {
        step * RATE * 60 / i64::from(self.bpm * self.steps_per_beat)
    }

    /// The length of the piece in samples.
    pub fn length(&self) -> usize {
        self.sample_of(self.steps()) as usize
    }

    /// The length of the piece in milliseconds.
    pub fn length_ms(&self) -> u32 {
        (self.steps() * 60_000 / i64::from(self.bpm * self.steps_per_beat)) as u32
    }

    /// The MIDI note of a scale degree.
    fn midi(&self, degree: i32) -> i32 {
        let n = self.scale.len() as i32;
        self.root + 12 * degree.div_euclid(n) + self.scale[degree.rem_euclid(n) as usize]
    }

    /// Every note of the piece, in the order written.
    fn notes(&self) -> Vec<Note<'_>> {
        let mut out = Vec::new();
        let mut start = 0i64;
        for name in &self.order {
            let Some(pattern) = self.patterns.get(name) else {
                continue;
            };
            for (played_by, notes) in &pattern.notes {
                let Some((index, (_, instrument))) = self
                    .instruments
                    .iter()
                    .enumerate()
                    .find(|(_, (n, _))| *n == played_by)
                else {
                    continue;
                };
                for note in notes {
                    out.push(Note {
                        instrument,
                        instrument_index: index as u32,
                        step: start + i64::from(note[0]),
                        steps: i64::from(note[2]),
                        midi: self.midi(note[1]),
                        level: note.get(3).map_or(1000, |l| i64::from(*l)),
                    });
                }
            }
            start += i64::from(pattern.beats * self.steps_per_beat);
        }
        out
    }

    /// What the schema cannot say.
    fn check(&self) -> Result<(), String> {
        if self.scale[0] != 0 || self.scale.windows(2).any(|w| w[1] <= w[0]) {
            return Err(
                "`scale` is semitones above the root in rising order, the first 0".to_string(),
            );
        }
        for (name, instrument) in &self.instruments {
            for (i, layer) in instrument.layers.iter().enumerate() {
                let n = i + 1;
                let rising = |what: &str, e: &Envelope| -> Result<(), String> {
                    if e.points().windows(2).any(|w| w[1][0] <= w[0][0]) {
                        return Err(format!(
                            "instrument `{name}`, layer {n}: the breakpoints of `{what}` must be in rising time order"
                        ));
                    }
                    Ok(())
                };
                let hertz = |what: &str, e: &Envelope| -> Result<(), String> {
                    let (lo, hi) = e.range();
                    if lo < HZ_RANGE.0 || hi > HZ_RANGE.1 {
                        return Err(format!(
                            "instrument `{name}`, layer {n}: `{what}` runs from {lo} to {hi} Hz; it must stay inside {} to {}",
                            HZ_RANGE.0, HZ_RANGE.1
                        ));
                    }
                    Ok(())
                };
                rising("level", &layer.level)?;
                if layer.level.range().1 > 1000 {
                    return Err(format!(
                        "instrument `{name}`, layer {n}: `level` is per mille, 0 to 1000"
                    ));
                }
                match (&layer.freq_hz, layer.ratio_pct) {
                    (Some(_), Some(_)) => {
                        return Err(format!(
                            "instrument `{name}`, layer {n}: `ratio_pct` follows the note and `freq_hz` does not; give one"
                        ));
                    }
                    (Some(freq), None) => {
                        rising("freq_hz", freq)?;
                        hertz("freq_hz", freq)?;
                    }
                    _ => {}
                }
                if let Some(filter) = &layer.filter {
                    rising("filter.cutoff_hz", &filter.cutoff_hz)?;
                    hertz("filter.cutoff_hz", &filter.cutoff_hz)?;
                }
            }
        }
        if let Some(missing) = self.order.iter().find(|n| !self.patterns.contains_key(*n)) {
            return Err(format!("`order` names `{missing}`, which is no pattern"));
        }
        for (name, pattern) in &self.patterns {
            let steps = (pattern.beats * self.steps_per_beat) as i32;
            for (played_by, notes) in &pattern.notes {
                let Some(instrument) = self.instruments.get(played_by) else {
                    return Err(format!(
                        "pattern `{name}` gives notes to `{played_by}`, which is no instrument"
                    ));
                };
                for (i, note) in notes.iter().enumerate() {
                    let at = format!("pattern `{name}`, `{played_by}`, note {}", i + 1);
                    if note[0] < 0 || note[0] >= steps {
                        return Err(format!(
                            "{at}: it starts on step {} and the pattern has steps 0 to {}",
                            note[0],
                            steps - 1
                        ));
                    }
                    if note[2] < 1 {
                        return Err(format!("{at}: a note lasts one step at least"));
                    }
                    if !(-DEGREES..=DEGREES).contains(&note[1]) {
                        return Err(format!(
                            "{at}: degree {} is outside -{DEGREES} to {DEGREES}",
                            note[1]
                        ));
                    }
                    if note.get(3).is_some_and(|l| *l < 1) {
                        return Err(format!("{at}: `level` is per mille, 1 to 1000"));
                    }
                    let hz = note_hz_q16(self.midi(note[1]));
                    for layer in &instrument.layers {
                        if layer.wave == Wave::Noise || layer.freq_hz.is_some() {
                            continue;
                        }
                        let hz = (hz * i64::from(layer.ratio_pct.unwrap_or(100)) / 100) >> 16;
                        if hz < i64::from(HZ_RANGE.0) || hz > i64::from(HZ_RANGE.1) {
                            return Err(format!(
                                "{at}: degree {} sounds at {hz} Hz in one of the instrument's layers; a tone must stay inside {} to {}",
                                note[1], HZ_RANGE.0, HZ_RANGE.1
                            ));
                        }
                    }
                }
            }
        }
        let ms = self.length_ms();
        if ms < LENGTH_MS.0 || ms > LENGTH_MS.1 {
            return Err(format!(
                "the piece lasts {ms} ms; it must last {} to {}",
                LENGTH_MS.0, LENGTH_MS.1
            ));
        }
        Ok(())
    }
}

fn invalid(message: String) -> RecipeError {
    RecipeError {
        code: codes::RECIPE_INVALID,
        line: 0,
        col: 0,
        message,
    }
}

/// Reads a music recipe: JSON5, held to the schema and to what the schema
/// cannot say.
pub fn parse_music(text: &str) -> Result<MusicRecipe, RecipeError> {
    let value = parse_json5(text, FileId(0))
        .map_err(|e| RecipeError {
            code: il_data::codes::SYNTAX,
            line: e.span.line,
            col: e.span.col,
            message: e.message,
        })?
        .to_json();
    let problems = il_data::schema::validate_free(MUSIC_SCHEMA, &value);
    if !problems.is_empty() {
        return Err(invalid(problems.join("; ")));
    }
    let recipe: MusicRecipe = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
    recipe.check().map_err(invalid)?;
    Ok(recipe)
}

/// The phase of a tone that turns `cycles` times in a piece of `length`
/// samples, walked a sample at a time: a full turn is 2^32.
struct LoopPhase {
    phase: u32,
    /// `cycles × 2^32 = step × length + rest`.
    step: u32,
    rest: i64,
    /// What `rest` has gathered, under `length`.
    carried: i64,
    length: i64,
}

impl LoopPhase {
    /// The phase at sample `at` of the piece.
    fn at(cycles: i64, at: i64, length: i64) -> Self {
        let turned = (cycles * at).rem_euclid(length);
        let whole = cycles << 32;
        Self {
            phase: ((turned << 32) / length) as u32,
            step: (whole / length) as u32,
            rest: whole % length,
            carried: (turned << 32) % length,
            length,
        }
    }

    fn next(&mut self) -> u32 {
        let now = self.phase;
        self.phase = self.phase.wrapping_add(self.step);
        self.carried += self.rest;
        if self.carried >= self.length {
            self.carried -= self.length;
            self.phase = self.phase.wrapping_add(1);
        }
        now
    }
}

/// Where a layer's tone comes from.
enum Source {
    Noise(Rng),
    /// In step with the piece.
    Tuned(LoopPhase),
    /// A pitch of its own, from the note's start.
    Free {
        phase: u32,
        hz: Curve,
    },
}

/// Adds one note to `sum` (Q22, as [`crate::synth`]'s), wrapping.
fn add_note(recipe: &MusicRecipe, ordinal: u32, note: &Note<'_>, sum: &mut [i64]) {
    let length = sum.len() as i64;
    let start = recipe.sample_of(note.step);
    let held = recipe.sample_of(note.step + note.steps) - start;
    let release = samples(note.instrument.release_ms);
    // A note never laps the piece: it would sound over itself.
    let lasts = (held + release).min(length);
    let scale = note.level * i64::from(note.instrument.gain) / 1000;
    let note_hz = note_hz_q16(note.midi);
    let clamp_hz = |q8: i64| q8.clamp(i64::from(HZ_RANGE.0) * 256, i64::from(HZ_RANGE.1) * 256);
    for (index, layer) in note.instrument.layers.iter().enumerate() {
        let mut source = match (layer.wave, &layer.freq_hz) {
            (Wave::Noise, _) => Source::Noise(Rng::seeded(
                &recipe.name,
                &[recipe.seed, note.instrument_index, index as u32, ordinal],
            )),
            (_, Some(freq)) => Source::Free {
                phase: 0,
                hz: Curve::new(freq, 1000),
            },
            (_, None) => {
                let hz = note_hz * i64::from(layer.ratio_pct.unwrap_or(100)) / 100;
                // Cycles in the piece, to the nearest whole one.
                let cycles = (hz * length + RATE * (1 << 15)) / (RATE << 16);
                Source::Tuned(LoopPhase::at(cycles.max(1), start, length))
            }
        };
        let mut cutoff = layer
            .filter
            .as_ref()
            .map(|f| (f.kind, Curve::new(&f.cutoff_hz, 1000)));
        let mut loud = Curve::new(&layer.level, scale);
        let mut low = 0i64;
        for t in 0..lasts {
            let mut x = match &mut source {
                Source::Noise(rng) => rng.noise(),
                Source::Tuned(phase) => tone(layer.wave, phase.next()),
                Source::Free { phase, hz } => {
                    let x = tone(layer.wave, *phase);
                    let f = clamp_hz(hz.value(t));
                    *phase = phase.wrapping_add(((f << 32) / (RATE * 256)) as u32);
                    x
                }
            };
            if let Some((kind, curve)) = cutoff.as_mut() {
                let w = clamp_hz(curve.value(t)) * TWO_PI_Q16 / (RATE * 256);
                let a = (w << 16) / ((1 << 16) + w);
                low += (a * ((x << 8) - low)) >> 16;
                x = match kind {
                    FilterKind::Lowpass => low >> 8,
                    FilterKind::Highpass => x - (low >> 8),
                };
            }
            let mut level = loud.value(t);
            if t >= held {
                level = level * (lasts - t) / (lasts - held).max(1);
            }
            debug_assert!(x.abs() <= 4 * ONE);
            sum[((start + t) % length) as usize] += x * level;
        }
    }
}

/// Renders a recipe: 16-bit samples at the pipeline's rate, one turn of
/// the loop.
pub fn render(recipe: &MusicRecipe) -> Vec<i16> {
    let mut sum = vec![0i64; recipe.length()];
    if sum.is_empty() {
        return Vec::new();
    }
    for (ordinal, note) in recipe.notes().iter().enumerate() {
        add_note(recipe, ordinal as u32, note, &mut sum);
    }
    to_peak(&sum, recipe.peak)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::measure::{self, Use};
    use crate::pack::SAMPLE_RATE;

    fn recipe(body: &str) -> MusicRecipe {
        parse_music(&format!("{{ name: \"t\", {body} }}"))
            .unwrap_or_else(|e| panic!("{}", e.message))
    }

    const TONE: &str =
        "instruments: { tone: { release_ms: 0, layers: [{ wave: \"sine\", level: 1000 }] } }";

    #[test]
    fn the_table_gives_the_pitches_of_equal_temperament() {
        assert_eq!(note_hz_q16(69), 440 << 16);
        assert_eq!(note_hz_q16(57), 220 << 16);
        assert_eq!(note_hz_q16(81), 880 << 16);
        // Middle C, 261.626 Hz: 17,145,921 in Q16, to a hundredth of a hertz.
        let c = note_hz_q16(60);
        assert!((c - 17_145_921).abs() < 656, "{c}");
        // Twelve semitones double, to a part in ten thousand.
        for k in 0..11 {
            let step = SEMITONE_Q16[k + 1] * 100_000 / SEMITONE_Q16[k];
            assert!((105_940..=105_952).contains(&step), "{k}: {step}");
        }
    }

    #[test]
    fn a_piece_has_its_length_its_pitch_and_its_peak() {
        // One bar at 120 beats a minute is two seconds; A = 220 Hz.
        let r = recipe(&format!(
            "bpm: 120, root: 57, scale: [0, 2, 4, 5, 7, 9, 11], peak: 500, {TONE}, \
             patterns: {{ a: {{ beats: 4, notes: {{ tone: [[0, 0, 16]] }} }} }}, order: [\"a\"]"
        ));
        assert_eq!((r.length(), r.length_ms()), (44_100, 2_000));
        let pcm = render(&r);
        assert_eq!(pcm.len(), 44_100);
        let peak = pcm.iter().map(|s| i32::from(*s).abs()).max().unwrap();
        assert_eq!(peak, 16_383);
        // 220 Hz for two seconds: 440 cycles, 880 crossings.
        let crossings = pcm.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
        assert!((878..=882).contains(&crossings), "{crossings}");
    }

    #[test]
    fn a_degree_is_a_step_of_the_scale_in_any_octave() {
        let r = recipe(&format!(
            "bpm: 120, root: 62, scale: [0, 2, 3, 5, 7, 9, 10], {TONE}, \
             patterns: {{ a: {{ beats: 4, notes: {{ tone: [[0, 0, 4]] }} }} }}, order: [\"a\"]"
        ));
        assert_eq!(r.midi(0), 62);
        assert_eq!(r.midi(2), 65);
        assert_eq!(r.midi(7), 74, "the root an octave up");
        assert_eq!(r.midi(-1), 60, "the degree under the root");
        assert_eq!(r.midi(-7), 50);
    }

    #[test]
    fn a_note_that_rings_past_the_end_sounds_on_at_the_start() {
        let body = |release: u32| {
            format!(
                "bpm: 60, root: 57, scale: [0], \
                 instruments: {{ tone: {{ release_ms: {release}, layers: [{{ wave: \"sine\", level: 1000 }}] }} }}, \
                 patterns: {{ a: {{ beats: 2, notes: {{ tone: [[4, 0, 4]] }} }} }}, order: [\"a\"]"
            )
        };
        // Held for the second beat only: the first beat is silent.
        let cut = render(&recipe(&body(0)));
        assert!(cut[..22_050].iter().all(|s| *s == 0));
        assert!(cut[22_050..].iter().any(|s| s.abs() > 10_000));
        // With half a second of release, the first half second is not.
        let rung = render(&recipe(&body(500)));
        assert_eq!(rung.len(), cut.len());
        assert!(rung[..11_025].iter().any(|s| s.abs() > 1_000));
        assert!(rung[11_100..22_050].iter().all(|s| *s == 0));
    }

    #[test]
    fn a_drone_handed_from_note_to_note_keeps_its_level_across_the_wrap() {
        // Two notes fill the piece, each fading in as the other fades out.
        let r = recipe(
            "bpm: 60, root: 45, scale: [0], \
             instruments: { drone: { release_ms: 500, layers: [{ wave: \"sine\", level: [[0, 0], [500, 1000]] }] } }, \
             patterns: { a: { beats: 4, notes: { drone: [[0, 0, 8], [8, 0, 8]] } } }, order: [\"a\"]",
        );
        let pcm = render(&r);
        let m = measure::measure(&pcm, SAMPLE_RATE);
        assert_eq!(m.faults(Use::Music, &measure::BOUNDS), [], "{m:?}");
        // The loudest sample of every tenth of a second is the same: no dip
        // where the notes meet, in the middle or at the wrap.
        let peaks: Vec<i32> = pcm
            .chunks(2_205)
            .map(|c| c.iter().map(|s| i32::from(*s).abs()).max().unwrap())
            .collect();
        let (lo, hi) = (*peaks.iter().min().unwrap(), *peaks.iter().max().unwrap());
        assert!(hi - lo <= hi / 50, "{lo}..{hi}");
    }

    #[test]
    fn a_drum_does_not_follow_the_note_and_noise_is_its_own_every_hit() {
        let r = recipe(
            "bpm: 120, root: 57, scale: [0, 2], seed: 4, \
             instruments: { dum: { release_ms: 20, layers: [ \
               { wave: \"sine\", freq_hz: [[0, 140], [60, 70]], level: [[0, 0], [2, 1000], [200, 0]] }, \
               { wave: \"noise\", level: [[0, 400], [40, 0]], filter: { kind: \"lowpass\", cutoff_hz: 900 } }] } }, \
             patterns: { a: { beats: 2, notes: { dum: [[0, 0, 2], [4, 1, 2]] } } }, order: [\"a\"]",
        );
        let pcm = render(&r);
        assert_eq!(pcm, render(&r), "the same every time");
        let (first, second) = pcm.split_at(pcm.len() / 2);
        assert_ne!(first, second, "each hit draws its own noise");
        // Without the noise the two hits are one sound, whatever the degree.
        let mut plain = r.clone();
        plain.instruments.get_mut("dum").unwrap().layers.truncate(1);
        let pcm = render(&plain);
        let (first, second) = pcm.split_at(pcm.len() / 2);
        assert_eq!(first, second);
        let other_seed = MusicRecipe {
            seed: 5,
            ..r.clone()
        };
        assert_ne!(render(&other_seed), render(&r));
    }

    #[test]
    fn the_worked_example_reads_and_passes_the_lints() {
        let text = include_str!("../../../docs/schemas/examples/music-recipe.march.json5");
        let r = parse_music(text).unwrap_or_else(|e| panic!("{}", e.message));
        assert_eq!(r.name, "march");
        let pcm = render(&r);
        assert_eq!(pcm.len(), r.length());
        let m = measure::measure(&pcm, SAMPLE_RATE);
        assert_eq!(m.faults(Use::Music, &measure::BOUNDS), [], "{m:?}");
    }

    #[test]
    fn what_a_music_recipe_may_not_say() {
        let with = |scale: &str, layer: &str, notes: &str, order: &str| {
            parse_music(&format!(
                "{{ name: \"x\", bpm: 120, root: 57, scale: {scale}, \
                 instruments: {{ tone: {{ layers: [{layer}] }} }}, \
                 patterns: {{ a: {{ beats: 4, notes: {{ {notes} }} }} }}, order: {order} }}"
            ))
        };
        let (scale, layer, notes, order) = (
            "[0, 2, 4]",
            "{ wave: \"sine\", level: 1000 }",
            "tone: [[0, 0, 4]]",
            "[\"a\"]",
        );
        assert!(with(scale, layer, notes, order).is_ok());
        for (scale, layer, notes, order, why) in [
            ("[2, 4]", layer, notes, order, "the first 0"),
            ("[0, 4, 2]", layer, notes, order, "rising order"),
            (
                scale,
                "{ wave: \"sine\", ratio_pct: 200, freq_hz: 300, level: 1000 }",
                notes,
                order,
                "give one",
            ),
            (
                scale,
                "{ wave: \"sine\", level: [[0, 0], [50, 900], [50, 0]] }",
                notes,
                order,
                "rising time order",
            ),
            (
                scale,
                "{ wave: \"sine\", level: 1500 }",
                notes,
                order,
                "per mille",
            ),
            (
                scale,
                "{ wave: \"sine\", freq_hz: 12000, level: 500 }",
                notes,
                order,
                "inside 20 to 10000",
            ),
            (scale, layer, "tone: [[16, 0, 4]]", order, "steps 0 to 15"),
            (
                scale,
                layer,
                "tone: [[0, 0, 0]]",
                order,
                "one step at least",
            ),
            (scale, layer, "tone: [[0, 0, 4, 0]]", order, "1 to 1000"),
            (
                scale,
                layer,
                "tone: [[0, 27, 4]]",
                order,
                "must stay inside",
            ),
            (
                scale,
                layer,
                "tone: [[0, 400, 4]]",
                order,
                "outside -28 to 28",
            ),
            (scale, layer, "horn: [[0, 0, 4]]", order, "no instrument"),
            (scale, layer, notes, "[\"a\", \"b\"]", "no pattern"),
            (
                scale,
                layer,
                notes,
                // Sixty-one bars at 120 beats a minute are 122 seconds.
                &format!("[{}]", vec!["\"a\""; 61].join(", ")),
                "it must last",
            ),
        ] {
            let e = with(scale, layer, notes, order).unwrap_err();
            assert_eq!(e.code, codes::RECIPE_INVALID, "{why}");
            assert!(e.message.contains(why), "{why}: {}", e.message);
        }
        let e = parse_music("{ name: \"x\", bpm: 120 }").unwrap_err();
        assert_eq!(
            e.code,
            codes::RECIPE_INVALID,
            "the schema's required fields"
        );
        let e = parse_music("{ name: ").unwrap_err();
        assert_eq!(e.code, il_data::codes::SYNTAX);
    }
}
