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

/// T4-042's Done-when: the samples are what the recipes make, byte for
/// byte, on every system (the synthesiser is integer arithmetic only), so
/// the committed files are the checksum, and every sample the content
/// names has a recipe.
#[test]
fn the_recipes_make_the_committed_samples() {
    let generated = il_assets::generate::generate(&game(), &[]).expect("the recipes read");
    assert!(generated.faults.is_empty(), "{:?}", generated.faults);
    let made: BTreeSet<&str> = generated.made.iter().map(|m| m.path.as_str()).collect();
    for (path, _) in flagship_samples() {
        assert!(
            made.contains(format!("assets/{path}").as_str()),
            "{path} has no recipe under game/assets_src/sounds/"
        );
    }
    let samples = generated
        .made
        .iter()
        .filter(|m| m.path.starts_with("assets/sounds/"));
    assert_eq!(samples.clone().count(), 18);
    for m in samples {
        let committed =
            std::fs::read(game().join(&m.path)).unwrap_or_else(|e| panic!("{}: {e}", m.path));
        assert!(
            committed == m.bytes,
            "{} is not what {} makes: run `il_cli assets gen game`",
            m.path,
            m.source
        );
    }
}

/// The spec's two worked sound recipes are the flagship's own.
#[test]
fn the_worked_examples_are_the_flagships_recipes() {
    let text = |p: PathBuf| {
        std::fs::read_to_string(&p)
            .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
            .replace("\r\n", "\n")
    };
    for name in ["clash", "roar_loop"] {
        assert!(
            text(game().join(format!("assets_src/sounds/{name}.json5")))
                == text(game().join(format!(
                    "../docs/schemas/examples/sound-recipe.{name}.json5"
                ))),
            "{name}: the example and the recipe differ"
        );
    }
}
