//! `il_cli assets gen` (T4-042, Agent Interface Spec §8.3): the recipes
//! that describe what to synthesise, rendered into the files the engine
//! loads. A sound recipe (`assets_src/sounds/<name>.json5`) makes
//! `assets/sounds/<name>.wav`, or one file per variation. The sprite
//! recipes that are drawn arrive with T4-041; the `frames` recipes are
//! `assets pack`'s.
//!
//! Like the packer, this writes nothing: it returns the files as bytes and
//! the faults it found, and a recipe with a fault makes no file.

use std::path::Path;

use crate::pack::{self, Fault, Made, SAMPLE_RATE};
use crate::recipe::{self, Kind};
use crate::synth;
use crate::wav;

/// What a generation made and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Generated {
    pub made: Vec<Made>,
    pub faults: Vec<Fault>,
    /// The `frames` recipes, which `assets pack` packs.
    pub left_to_pack: Vec<String>,
}

/// The sound recipes of a game, by file name: `(name, path under the
/// game, the recipe or why it does not read)`.
pub fn sound_recipes(game: &Path) -> Vec<(String, String, Result<recipe::SoundRecipe, Fault>)> {
    let dir = game.join("assets_src/sounds");
    pack::listed(&dir, ".json5")
        .into_iter()
        .map(|file| {
            let name = file.trim_end_matches(".json5").to_string();
            let shown = format!("assets_src/sounds/{file}");
            let recipe = std::fs::read_to_string(dir.join(&file))
                .map_err(|e| Fault::new(il_data::codes::UNREADABLE, shown.clone(), e.to_string()))
                .and_then(|text| {
                    recipe::parse_sound(&text).map_err(|e| Fault {
                        code: e.code,
                        file: shown.clone(),
                        line: e.line,
                        col: e.col,
                        message: e.message,
                    })
                })
                .and_then(|recipe| {
                    if recipe.name == name {
                        Ok(recipe)
                    } else {
                        Err(Fault::new(
                            crate::codes::RECIPE_INVALID,
                            shown.clone(),
                            format!(
                                "`name` is `{}` and the file is `{name}.json5`: a sound recipe is named after its file",
                                recipe.name
                            ),
                        ))
                    }
                });
            (name, shown, recipe)
        })
        .collect()
}

/// Generates a game's files from its recipes. With `only`, the recipes
/// with those file names and no other; a name no recipe has is returned
/// as the error.
pub fn generate(game: &Path, only: &[String]) -> Result<Generated, String> {
    let mut out = Generated::default();
    let wanted = |name: &str| only.is_empty() || only.iter().any(|o| o == name);
    let mut seen = Vec::new();
    for (name, shown, recipe) in sound_recipes(game) {
        seen.push(name.clone());
        if !wanted(&name) {
            continue;
        }
        match recipe {
            Err(fault) => out.faults.push(fault),
            Ok(recipe) => {
                for (n, stem) in recipe.stems().into_iter().enumerate() {
                    let pcm = synth::render(&recipe, n as u32 + 1);
                    out.made.push(Made {
                        path: format!("assets/sounds/{stem}.wav"),
                        bytes: wav::write_mono_pcm16(&pcm, SAMPLE_RATE),
                        source: shown.clone(),
                    });
                }
            }
        }
    }
    for (name, shown, recipe) in pack::sprite_recipes(game) {
        seen.push(name.clone());
        if !wanted(&name) {
            continue;
        }
        match recipe {
            Err(fault) => out.faults.push(fault),
            Ok(recipe) if recipe.kind == Kind::Frames => out.left_to_pack.push(shown),
            // The drawn kinds: T4-041.
            Ok(_) => {}
        }
    }
    if let Some(missing) = only.iter().find(|o| !seen.contains(o)) {
        return Err(format!(
            "no recipe `{missing}`: `--only` takes the file name of a recipe under assets_src/ without `.json5` ({})",
            seen.join(", ")
        ));
    }
    out.made.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}
