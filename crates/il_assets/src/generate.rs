//! `il_cli assets gen` (T4-042, Agent Interface Spec §8.3): the recipes
//! that describe what to synthesise, rendered into the files the engine
//! loads. A sound recipe (`assets_src/sounds/<name>.json5`) makes
//! `assets/sounds/<name>.wav`, or one file per variation. A sprite recipe
//! of a drawn kind (`assets_src/sprites/<name>.json5`, T4-041, §8.2) makes
//! its sheet, the team mask when a layer takes the side's colour, the card
//! icon when it asks for one, and the sprite set that names them; the
//! `frames` recipes are `assets pack`'s. A music recipe
//! (`assets_src/music/<name>.json5`, T5-060, §8.9) makes
//! `assets/music/<name>.wav`.
//!
//! Like the packer, this writes nothing: it returns the files as bytes and
//! the faults it found, and a recipe with a fault makes no file.

use std::path::Path;

use crate::figure;
use crate::music;
use crate::pack::{self, Fault, Made, SAMPLE_RATE, SetOut};
use crate::png_io;
use crate::recipe::{self, Kind, SpriteRecipe};
use crate::synth;
use crate::wav;

/// What a generation made and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Generated {
    pub made: Vec<Made>,
    pub faults: Vec<Fault>,
    /// The `frames` recipes, which `assets pack` packs.
    pub left_to_pack: Vec<String>,
    /// The recipes that were rendered to the end, by their path under the
    /// game folder (T5-083): what such a recipe made before and does not
    /// make now is stale.
    pub sources: Vec<String>,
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

/// The music recipes of a game, by file name: `(name, path under the
/// game, the recipe or why it does not read)`.
pub fn music_recipes(game: &Path) -> Vec<(String, String, Result<music::MusicRecipe, Fault>)> {
    let dir = game.join("assets_src/music");
    pack::listed(&dir, ".json5")
        .into_iter()
        .map(|file| {
            let name = file.trim_end_matches(".json5").to_string();
            let shown = format!("assets_src/music/{file}");
            let recipe = std::fs::read_to_string(dir.join(&file))
                .map_err(|e| Fault::new(il_data::codes::UNREADABLE, shown.clone(), e.to_string()))
                .and_then(|text| {
                    music::parse_music(&text).map_err(|e| Fault {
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
                                "`name` is `{}` and the file is `{name}.json5`: a music recipe is named after its file",
                                recipe.name
                            ),
                        ))
                    }
                });
            (name, shown, recipe)
        })
        .collect()
}

/// Where a recipe's card icon goes, under `assets/`.
pub fn icon_path(name: &str) -> String {
    format!("sprites/icons/{name}.png")
}

/// The files of a drawn sprite recipe: the sheet, its mask, the icon, its
/// mask, and the sprite set.
pub fn sprite_files(name: &str, shown: &str, recipe: &SpriteRecipe) -> Result<Vec<Made>, Fault> {
    let drawn = figure::draw(recipe);
    let size = |e: png_io::PngError| Fault::new(crate::codes::SHEET_SIZE, shown, e.to_string());
    let mut files = Vec::new();
    let mut made = |path: String, bytes: Vec<u8>| {
        files.push(Made {
            path,
            bytes,
            source: shown.to_string(),
        });
    };
    let atlas = recipe.atlas(name);
    let (w, h) = (drawn.sheet.width, drawn.sheet.height);
    made(
        format!("assets/{atlas}"),
        png_io::encode_png(&drawn.sheet.pixels, w, h).map_err(size)?,
    );
    let mask = drawn.mask.as_ref().map(|_| recipe::mask_path(&atlas));
    if let (Some(grey), Some(file)) = (&drawn.mask, &mask) {
        made(
            format!("assets/{file}"),
            png_io::encode_grey(grey, w, h).map_err(size)?,
        );
    }
    let (mut icon, mut icon_mask) = (None, None);
    if let Some((image, grey)) = &drawn.icon {
        let file = icon_path(name);
        let (w, h) = (image.width, image.height);
        made(
            format!("assets/{file}"),
            png_io::encode_png(&image.pixels, w, h).map_err(size)?,
        );
        if let Some(grey) = grey {
            let file = recipe::mask_path(&file);
            made(
                format!("assets/{file}"),
                png_io::encode_grey(grey, w, h).map_err(size)?,
            );
            icon_mask = Some(file);
        }
        icon = Some(file);
    }
    let default_comment = [format!(
        "Made by `il_cli assets gen` from {shown}; change the recipe and generate again rather than editing this file."
    )];
    let states: Vec<(String, u32, u32)> = recipe
        .states()
        .into_iter()
        .map(|(s, a)| (s.to_string(), a.frames, a.fps))
        .collect();
    let text = pack::sprite_set_text(&SetOut {
        comment: recipe.comment.as_deref().unwrap_or(&default_comment),
        id: &recipe.id,
        atlas: &atlas,
        mask: mask.as_deref(),
        icon: icon.as_deref(),
        icon_mask: icon_mask.as_deref(),
        frame: recipe.frame_size(),
        facings: recipe.facings(),
        origin: recipe.origin_px(),
        states: &states,
    });
    made(format!("content/sprites/{name}.json5"), text.into_bytes());
    Ok(files)
}

/// Generates a game's files from its recipes. With `only`, the recipes
/// with those file names and no other (a sound, a sprite and a piece of
/// music of one name are all three taken); a name no recipe has is
/// returned as the error.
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
                out.sources.push(shown.clone());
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
    for (name, shown, recipe) in music_recipes(game) {
        seen.push(name.clone());
        if !wanted(&name) {
            continue;
        }
        match recipe {
            Err(fault) => out.faults.push(fault),
            Ok(recipe) => {
                out.made.push(Made {
                    path: format!("assets/music/{name}.wav"),
                    bytes: wav::write_mono_pcm16(&music::render(&recipe), SAMPLE_RATE),
                    source: shown.clone(),
                });
                out.sources.push(shown);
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
            Ok(recipe) => match sprite_files(&name, &shown, &recipe) {
                Ok(made) => {
                    out.sources.push(shown.clone());
                    out.made.extend(made);
                }
                Err(fault) => out.faults.push(fault),
            },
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
