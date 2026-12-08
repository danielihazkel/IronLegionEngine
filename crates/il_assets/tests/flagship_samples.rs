//! Every sample the flagship's sound set names is inside the bounds of the
//! sample lints (T4-033's Done-when; `il_cli assets lint` reports the same
//! bounds as diagnostics from T4-040).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use il_assets::measure::{BOUNDS, Use, measure};
use il_assets::wav::Wav;

fn game() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game")
}

/// The flagship's samples as (path under `assets/`, how it is used): the
/// sets' events and roars, and the units' own sounds.
fn flagship_samples() -> Vec<(String, Use)> {
    let regs = il_data::Registries::load_root(&game()).expect("the flagship content loads");
    let mut out: BTreeSet<(String, bool)> = BTreeSet::new();
    for (_, set) in regs.sound_sets.iter() {
        for sounds in set.events.values() {
            out.extend(sounds.samples.iter().map(|p| (p.clone(), false)));
        }
        out.insert((set.roar.sample.clone(), true));
    }
    for (_, unit) in regs.units.iter() {
        let s = &unit.sounds;
        out.extend(
            [&s.charge, &s.die]
                .into_iter()
                .flatten()
                .map(|p| (p.clone(), false)),
        );
    }
    out.into_iter()
        .map(|(p, looped)| (p, if looped { Use::Loop } else { Use::OneShot }))
        .collect()
}

#[test]
fn every_flagship_sample_is_inside_the_lint_bounds() {
    let samples = flagship_samples();
    assert!(samples.len() >= 18, "{} samples", samples.len());
    let mut outside = Vec::new();
    for (path, used_as) in &samples {
        let wav =
            Wav::read(&game().join("assets").join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        assert!(
            wav.is_mono_pcm16_at(22_050),
            "{path}: not mono 16-bit PCM at 22,050 Hz"
        );
        let m = measure(&wav.pcm, wav.sample_rate);
        // `cargo test -p il_assets --test flagship_samples -- --nocapture`
        // prints the table the bounds were set from.
        println!(
            "{path:32} {used_as:?} {:5} ms peak {:5} loud {:5} lead {:3} trail {:4} dc {:4} seam {:5} step {:5} clipped {}",
            m.length_ms,
            m.peak,
            m.loudness,
            m.leading_silence_ms,
            m.trailing_silence_ms,
            m.dc_offset,
            m.seam,
            m.mean_step,
            m.clipped
        );
        let faults = m.faults(*used_as, &BOUNDS);
        if !faults.is_empty() {
            outside.push(format!("{path}: {faults:?} ({m:?})"));
        }
    }
    assert!(outside.is_empty(), "{}", outside.join("\n"));
}
