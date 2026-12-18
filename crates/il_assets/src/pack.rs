//! `il_cli assets pack` (T4-040, Agent Interface Spec §8.5): the frames of
//! every `frames` recipe laid into a sheet, with the sprite set that
//! describes it, and the samples of `assets_src/sounds/` copied into
//! `assets/sounds/`.
//!
//! Nothing here writes: [`pack`] returns the files as bytes and the faults
//! it found, and [`write_changed`] writes what differs from what is there.
//! A recipe with a fault makes no file.

use std::collections::BTreeSet;
use std::path::Path;

use il_data::codes::Code;

use crate::codes;
use crate::png_io;
use crate::recipe::{self, FACINGS, Kind, Layout, SpriteRecipe};
use crate::rgba::Image;
use crate::wav::Wav;

/// The sample rate the engine plays.
pub const SAMPLE_RATE: u32 = 22_050;

/// A file the pipeline makes: its path under the game folder (forward
/// slashes), its bytes, and the source it was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub path: String,
    pub bytes: Vec<u8>,
    pub source: String,
}

/// Something wrong with a source: a code, the file (under the game folder),
/// the place when there is one, and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub code: Code,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub message: String,
}

impl Fault {
    pub fn new(code: Code, file: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            file: file.into(),
            line: 0,
            col: 0,
            message: message.into(),
        }
    }
}

/// What a pack made and found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packed {
    pub made: Vec<Made>,
    pub faults: Vec<Fault>,
    /// Recipes of the kinds `assets gen` draws, which `pack` leaves alone.
    pub left_to_gen: Vec<String>,
}

/// A sprite set as the packer and the generators write it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetOut<'a> {
    pub comment: &'a [String],
    pub id: &'a str,
    pub atlas: &'a str,
    /// The team mask beside the sheet, when there is one (T4-044).
    pub mask: Option<&'a str>,
    /// The card icon and its team mask, when the recipe asks for one.
    pub icon: Option<&'a str>,
    pub icon_mask: Option<&'a str>,
    pub frame: [u32; 2],
    pub facings: u32,
    pub origin: [u32; 2],
    /// `(state, frames, frames per second)` in the order of the columns.
    pub states: &'a [(String, u32, u32)],
}

/// A key as JSON5 writes it bare, or quoted when it is no identifier.
fn key(name: &str) -> String {
    let bare = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if bare {
        name.to_string()
    } else {
        format!("{name:?}")
    }
}

/// The sprite set file (Modding SDK §4.12) of a sheet: the comment lines,
/// then the geometry that follows from the sheet.
pub fn sprite_set_text(set: &SetOut) -> String {
    let mut out = String::new();
    for line in set.comment {
        out.push_str("// ");
        out.push_str(line);
        out.push('\n');
    }
    let columns: u32 = set.states.iter().map(|s| s.1).sum();
    out.push_str("{\n");
    out.push_str(&format!("  id: {:?},\n", set.id));
    out.push_str(&format!("  atlas: {:?},\n", set.atlas));
    if let Some(mask) = set.mask {
        out.push_str(&format!("  mask: {mask:?},\n"));
    }
    if let Some(icon) = set.icon {
        out.push_str(&format!("  icon: {icon:?},\n"));
    }
    if let Some(mask) = set.icon_mask {
        out.push_str(&format!("  icon_mask: {mask:?},\n"));
    }
    out.push_str(&format!("  frame_w: {},\n", set.frame[0]));
    out.push_str(&format!("  frame_h: {},\n", set.frame[1]));
    out.push_str(&format!("  facings: {},\n", set.facings));
    out.push_str(&format!("  columns: {columns},\n"));
    out.push_str(&format!(
        "  origin: [{}, {}],\n",
        set.origin[0], set.origin[1]
    ));
    out.push_str("  anims: {\n");
    let mut first = 0;
    for (state, frames, fps) in set.states {
        out.push_str(&format!(
            "    {}: {{ first: {first}, count: {frames}, fps: {fps} }},\n",
            key(state)
        ));
        first += frames;
    }
    out.push_str("  },\n}\n");
    out
}

/// The frames of a `frames` recipe as one sheet, and its mask when any
/// frame has one (one byte a pixel, white where the side's colour applies).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub image: Image,
    pub mask: Option<Vec<u8>>,
}

fn read_png(dir: &Path, shown: &str, file: &str, faults: &mut Vec<Fault>) -> Option<Image> {
    match png_io::read_rgba(&dir.join(file)) {
        Ok(image) => Some(image),
        Err(e) => {
            faults.push(Fault::new(
                codes::ANIM_MISSING,
                format!("{shown}/{file}"),
                format!("the frame file cannot be read as a PNG: {e}"),
            ));
            None
        }
    }
}

/// Reads the frames of `recipe` from `dir` (shown in messages as `shown`)
/// and lays them out as the sheet. `recipe` must be a `frames` recipe with
/// its `frame` (the schema requires it).
pub fn read_frames(recipe: &SpriteRecipe, dir: &Path, shown: &str) -> Result<Sheet, Vec<Fault>> {
    let frame = recipe.frame.unwrap_or([64, 64]);
    let layout = recipe.frames.map_or(Layout::Files, |f| f.layout);
    let (columns, facings) = (recipe.columns(), recipe.facings());
    let (width, height) = (columns * frame[0], facings * frame[1]);
    let mut faults = Vec::new();
    if layout == Layout::Grid {
        let Some(image) = read_png(dir, shown, "grid.png", &mut faults) else {
            return Err(faults);
        };
        if (image.width, image.height) != (width, height) {
            faults.push(Fault::new(
                codes::SHEET_SIZE,
                format!("{shown}/grid.png"),
                format!(
                    "the grid is {} x {} pixels; {columns} columns of {} and {facings} rows of {} are {width} x {height}",
                    image.width, image.height, frame[0], frame[1]
                ),
            ));
        }
        let mut mask = None;
        if dir.join("grid.mask.png").is_file()
            && let Some(m) = read_png(dir, shown, "grid.mask.png", &mut faults)
        {
            if (m.width, m.height) == (width, height) {
                mask = Some(m.as_mask());
            } else {
                faults.push(Fault::new(
                    codes::SHEET_SIZE,
                    format!("{shown}/grid.mask.png"),
                    format!(
                        "the mask is {} x {} pixels and its sheet {width} x {height}",
                        m.width, m.height
                    ),
                ));
            }
        }
        return if faults.is_empty() {
            Ok(Sheet { image, mask })
        } else {
            Err(faults)
        };
    }

    let mut image = Image::new(width, height);
    let mut mask = vec![0u8; width as usize * height as usize];
    let mut masked = false;
    let mut expected = BTreeSet::new();
    let mut column = 0;
    for (state, anim) in recipe.states() {
        for n in 0..anim.frames {
            for (row, facing) in FACINGS.iter().take(facings as usize).enumerate() {
                let stem = format!("{state}_{facing}_{n}");
                let file = format!("{stem}.png");
                let mask_file = format!("{stem}.mask.png");
                expected.insert(file.clone());
                expected.insert(mask_file.clone());
                let (x, y) = ((column + n) * frame[0], row as u32 * frame[1]);
                if !dir.join(&file).is_file() {
                    faults.push(Fault::new(
                        codes::ANIM_MISSING,
                        format!("{shown}/{file}"),
                        format!(
                            "the recipe's `anims` gives `{state}` {} frame(s), and this one is not there",
                            anim.frames
                        ),
                    ));
                    continue;
                }
                let sized = |file: &str, faults: &mut Vec<Fault>| -> Option<Image> {
                    let image = read_png(dir, shown, file, faults)?;
                    if (image.width, image.height) == (frame[0], frame[1]) {
                        return Some(image);
                    }
                    faults.push(Fault::new(
                        codes::SHEET_SIZE,
                        format!("{shown}/{file}"),
                        format!(
                            "the frame is {} x {} pixels and the recipe's `frame` {} x {}",
                            image.width, image.height, frame[0], frame[1]
                        ),
                    ));
                    None
                };
                if let Some(f) = sized(&file, &mut faults) {
                    image.place(&f, x, y);
                }
                if dir.join(&mask_file).is_file()
                    && let Some(m) = sized(&mask_file, &mut faults)
                {
                    masked = true;
                    for (i, v) in m.as_mask().iter().enumerate() {
                        let (mx, my) = (x + i as u32 % frame[0], y + i as u32 / frame[0]);
                        mask[(my * width + mx) as usize] = *v;
                    }
                }
            }
        }
        column += anim.frames;
    }
    // A PNG the recipe does not name: a frame too many, or a misspelt one.
    let mut extra: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".png") && !expected.contains(name))
        .collect();
    extra.sort();
    for file in extra {
        faults.push(Fault::new(
            codes::ANIM_MISSING,
            format!("{shown}/{file}"),
            "no state of the recipe's `anims` has this frame: a frame file is `<state>_<facing>_<n>.png`, the facing one of e, ne, n, nw, w, sw, s, se and n counted from 0",
        ));
    }
    if faults.is_empty() {
        Ok(Sheet {
            image,
            mask: masked.then_some(mask),
        })
    } else {
        Err(faults)
    }
}

/// The files with `ext` directly in `dir`, by name; empty when the folder
/// is not there.
pub(crate) fn listed(dir: &Path, ext: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(ext))
        .collect();
    names.sort();
    names
}

/// The sprite recipes of a game, by file name: `(name, path under the
/// game, the recipe or why it does not read)`.
pub fn sprite_recipes(game: &Path) -> Vec<(String, String, Result<SpriteRecipe, Fault>)> {
    let dir = game.join("assets_src/sprites");
    listed(&dir, ".json5")
        .into_iter()
        .map(|file| {
            let name = file.trim_end_matches(".json5").to_string();
            let shown = format!("assets_src/sprites/{file}");
            let recipe = std::fs::read_to_string(dir.join(&file))
                .map_err(|e| Fault::new(il_data::codes::UNREADABLE, shown.clone(), e.to_string()))
                .and_then(|text| {
                    recipe::parse_sprite(&text).map_err(|e| Fault {
                        code: e.code,
                        file: shown.clone(),
                        line: e.line,
                        col: e.col,
                        message: e.message,
                    })
                });
            (name, shown, recipe)
        })
        .collect()
}

fn pack_sprite(game: &Path, name: &str, shown: &str, recipe: &SpriteRecipe, out: &mut Packed) {
    let folder = format!("assets_src/sprites/{name}");
    let sheet = match read_frames(recipe, &game.join(&folder), &folder) {
        Ok(sheet) => sheet,
        Err(faults) => {
            out.faults.extend(faults);
            return;
        }
    };
    let atlas = recipe.atlas(name);
    let (w, h) = (sheet.image.width, sheet.image.height);
    let encoded = png_io::encode_png(&sheet.image.pixels, w, h).and_then(|png| {
        let mask = match &sheet.mask {
            Some(mask) => Some(png_io::encode_grey(mask, w, h)?),
            None => None,
        };
        Ok((png, mask))
    });
    let (png, mask) = match encoded {
        Ok(pair) => pair,
        Err(e) => {
            out.faults
                .push(Fault::new(codes::SHEET_SIZE, shown, e.to_string()));
            return;
        }
    };
    let made = |path: String, bytes: Vec<u8>| Made {
        path,
        bytes,
        source: shown.to_string(),
    };
    out.made.push(made(format!("assets/{atlas}"), png));
    let mask_file = mask.is_some().then(|| recipe::mask_path(&atlas));
    if let (Some(mask), Some(file)) = (mask, &mask_file) {
        out.made.push(made(format!("assets/{file}"), mask));
    }
    let default_comment = [format!(
        "Made by `il_cli assets pack` from {shown}; change the recipe and pack again rather than editing this file."
    )];
    let states: Vec<(String, u32, u32)> = recipe
        .states()
        .into_iter()
        .map(|(s, a)| (s.to_string(), a.frames, a.fps))
        .collect();
    let text = sprite_set_text(&SetOut {
        comment: recipe.comment.as_deref().unwrap_or(&default_comment),
        id: &recipe.id,
        atlas: &atlas,
        mask: mask_file.as_deref(),
        icon: None,
        icon_mask: None,
        frame: recipe.frame.unwrap_or([64, 64]),
        facings: recipe.facings(),
        origin: recipe.origin.unwrap_or([0, 0]),
        states: &states,
    });
    out.made.push(made(
        format!("content/sprites/{name}.json5"),
        text.into_bytes(),
    ));
}

/// Packs a game: every `frames` recipe of `assets_src/sprites/`, every
/// sample of `assets_src/sounds/` and every track of `assets_src/music/`.
pub fn pack(game: &Path) -> Packed {
    let mut out = Packed::default();
    for (name, shown, recipe) in sprite_recipes(game) {
        match recipe {
            Err(fault) => out.faults.push(fault),
            Ok(recipe) if recipe.kind == Kind::Frames => {
                pack_sprite(game, &name, &shown, &recipe, &mut out);
            }
            Ok(_) => out.left_to_gen.push(shown),
        }
    }
    for folder in ["sounds", "music"] {
        pack_wavs(game, folder, &mut out);
    }
    out.made.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// The WAV files of `assets_src/<folder>/` copied into `assets/<folder>/`,
/// each held to the engine's format.
fn pack_wavs(game: &Path, folder: &str, out: &mut Packed) {
    let sounds = game.join("assets_src").join(folder);
    for file in listed(&sounds, ".wav") {
        let shown = format!("assets_src/{folder}/{file}");
        let bytes = match std::fs::read(sounds.join(&file)) {
            Ok(bytes) => bytes,
            Err(e) => {
                out.faults
                    .push(Fault::new(il_data::codes::UNREADABLE, shown, e.to_string()));
                continue;
            }
        };
        match Wav::parse(&bytes) {
            Ok(wav) if wav.is_mono_pcm16_at(SAMPLE_RATE) => out.made.push(Made {
                path: format!("assets/{folder}/{file}"),
                bytes,
                source: shown,
            }),
            Ok(wav) => out.faults.push(Fault::new(
                codes::SAMPLE_FORMAT,
                shown,
                format!(
                    "{} channel(s), {} bits, {} Hz, format tag {}: the engine plays one channel of 16-bit PCM at {SAMPLE_RATE} Hz (`il_cli assets import` converts what it can)",
                    wav.channels, wav.bits_per_sample, wav.sample_rate, wav.format
                ),
            )),
            Err(e) => out
                .faults
                .push(Fault::new(codes::SAMPLE_FORMAT, shown, e.to_string())),
        }
    }
}

/// One file of a write: its path under the game folder, its size, and
/// whether it was written or already held these bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub path: String,
    pub bytes: usize,
    pub changed: bool,
}

/// Writes the files under `game`; a file that already holds its bytes is
/// left alone, so that a pack that changes nothing touches nothing.
pub fn write_changed(game: &Path, made: &[Made]) -> std::io::Result<Vec<Written>> {
    let mut out = Vec::with_capacity(made.len());
    for file in made {
        let path = game.join(&file.path);
        let changed = std::fs::read(&path).map_or(true, |old| old != file.bytes);
        if changed {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, &file.bytes)?;
        }
        out.push(Written {
            path: file.path.clone(),
            bytes: file.bytes.len(),
            changed,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sprite_set_is_written_as_the_schema_reads_it() {
        let comment = ["Made for a test.".to_string()];
        let states = [
            ("idle".to_string(), 1, 1),
            ("walk".to_string(), 4, 8),
            ("2nd".to_string(), 2, 6),
        ];
        let text = sprite_set_text(&SetOut {
            comment: &comment,
            id: "rome:sprites_velites",
            atlas: "sprites/velites.png",
            mask: None,
            icon: None,
            icon_mask: None,
            frame: [64, 48],
            facings: 8,
            origin: [32, 40],
            states: &states,
        });
        // With a team mask the set names it after its sheet (T4-044).
        let masked = sprite_set_text(&SetOut {
            comment: &[],
            id: "rome:sprites_velites",
            atlas: "sprites/velites.png",
            mask: Some("sprites/velites.mask.png"),
            icon: None,
            icon_mask: None,
            frame: [64, 48],
            facings: 8,
            origin: [32, 40],
            states: &states[..1],
        });
        assert!(
            masked.contains(
                "  atlas: \"sprites/velites.png\",\n  mask: \"sprites/velites.mask.png\",\n  frame_w: 64,\n"
            ),
            "{masked}"
        );
        assert_eq!(
            text,
            "// Made for a test.\n{\n  id: \"rome:sprites_velites\",\n  atlas: \"sprites/velites.png\",\n  frame_w: 64,\n  frame_h: 48,\n  facings: 8,\n  columns: 7,\n  origin: [32, 40],\n  anims: {\n    idle: { first: 0, count: 1, fps: 1 },\n    walk: { first: 1, count: 4, fps: 8 },\n    \"2nd\": { first: 5, count: 2, fps: 6 },\n  },\n}\n"
        );
    }
}
