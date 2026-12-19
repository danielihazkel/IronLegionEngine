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

/// T5-060's Done-when: the six tracks the flagship's music set names are
/// what the music recipes make, byte for byte, and each is inside the
/// bounds of the sample lints as a loop of music: its length, its level,
/// and a seam that does not click.
#[test]
fn the_recipes_make_the_committed_music_and_it_passes_the_lints() {
    let regs = il_data::Registries::load_root(&game()).expect("the flagship content loads");
    let mut named: BTreeSet<String> = BTreeSet::new();
    for (_, set) in regs.music_sets.iter() {
        let s = &set.states;
        for tracks in [
            &s.menu,
            &s.campaign,
            &s.battle_calm,
            &s.battle_fight,
            &s.victory,
            &s.defeat,
        ] {
            assert_eq!(tracks.len(), 1, "{}: a track a state", set.id);
            named.extend(tracks.iter().map(|t| format!("assets/{t}")));
        }
    }
    assert_eq!(named.len(), 6, "{named:?}");

    let generated = il_assets::generate::generate(&game(), &[]).expect("the recipes read");
    let music: Vec<_> = generated
        .made
        .iter()
        .filter(|m| m.path.starts_with("assets/music/"))
        .collect();
    let made: BTreeSet<String> = music.iter().map(|m| m.path.clone()).collect();
    assert_eq!(made, named, "the set's tracks and the recipes' files");
    let mut total_ms = 0;
    let mut outside = Vec::new();
    for m in music {
        let committed =
            std::fs::read(game().join(&m.path)).unwrap_or_else(|e| panic!("{}: {e}", m.path));
        assert!(
            committed == m.bytes,
            "{} is not what {} makes: run `il_cli assets gen game`",
            m.path,
            m.source
        );
        let wav = Wav::parse(&committed).unwrap_or_else(|e| panic!("{}: {e}", m.path));
        assert!(wav.is_mono_pcm16_at(22_050), "{}", m.path);
        let measured = measure(&wav.pcm, wav.sample_rate);
        println!(
            "{:34} {:6} ms peak {:5} loud {:5} dc {:4} seam {:5} step {:5} clipped {}",
            m.path,
            measured.length_ms,
            measured.peak,
            measured.loudness,
            measured.dc_offset,
            measured.seam,
            measured.mean_step,
            measured.clipped
        );
        total_ms += measured.length_ms;
        let faults = measured.faults(Use::Music, &BOUNDS);
        if !faults.is_empty() {
            outside.push(format!("{}: {faults:?} ({measured:?})", m.path));
        }
        // Longer than any battle sound may be: the bound is music's own.
        assert!(
            measured.length_ms > BOUNDS.loop_max_ms - 1_000,
            "{}",
            m.path
        );
    }
    assert!(outside.is_empty(), "{}", outside.join("\n"));
    // About three and a half minutes in all (the owner's decision 66).
    assert!((180_000..=240_000).contains(&total_ms), "{total_ms} ms");
}

/// The spec's worked music recipe renders, and is no file of the flagship.
#[test]
fn the_worked_music_example_is_a_recipe_of_its_own() {
    let text =
        std::fs::read_to_string(game().join("../docs/schemas/examples/music-recipe.march.json5"))
            .unwrap();
    let recipe = il_assets::music::parse_music(&text).unwrap_or_else(|e| panic!("{}", e.message));
    assert_eq!(recipe.length_ms(), 8_000);
    assert!(!game().join("assets_src/music/march.json5").exists());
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
