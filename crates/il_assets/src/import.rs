//! `il_cli assets import` (T4-040, Agent Interface Spec §8.5): frames or a
//! sample made in any outside tool, brought into `assets_src/` in the
//! layout the packer reads, converted where that is possible and refused
//! with the reason where it is not. Import writes only under
//! `assets_src/`; from then on the recipe it wrote is the source.

use std::path::Path;

use crate::codes;
use crate::pack::{self, Fault, Made, SAMPLE_RATE};
use crate::png_io;
use crate::recipe::{self, AnimSpec, Frames, Kind, Layout, SpriteRecipe};
use crate::wav;

/// Why nothing was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The input is at fault: diagnostics, exit code 1.
    Faults(Vec<Fault>),
    /// The request is at fault (a name that cannot be used, a recipe that
    /// is already there): exit code 2.
    Refused(String),
    /// The system refused a read or a write.
    Io(String),
}

/// What to import as the frames of a sprite set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteImport<'a> {
    /// One PNG laid out as the sheet is, or a folder of frame files (or a
    /// folder that holds a `grid.png`).
    pub source: &'a Path,
    /// The Content ID of the sprite set to make.
    pub id: &'a str,
    /// The recipe's file name; the id's item without a leading `sprites_`
    /// when absent.
    pub name: Option<&'a str>,
    pub frame: [u32; 2],
    pub origin: [u32; 2],
    /// `(state, frames, frames per second)`.
    pub anims: &'a [(String, u32, u32)],
    pub facings: u32,
    /// The sheet's path under `assets/`, when not `sprites/<name>.png`.
    pub atlas: Option<&'a str>,
    /// Overwrite a recipe that is already there.
    pub replace: bool,
}

fn usable_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Parses `idle:1,walk:4@8`: a state, its frames, and after `@` its frames
/// per second (1 when left out).
pub fn parse_anims(text: &str) -> Result<Vec<(String, u32, u32)>, String> {
    let mut out: Vec<(String, u32, u32)> = Vec::new();
    for part in text.split(',').filter(|p| !p.is_empty()) {
        let bad = || {
            format!(
                "`{part}` is not `<state>:<frames>` or `<state>:<frames>@<fps>` (as in `idle:1,walk:4@8`)"
            )
        };
        let (state, rest) = part.split_once(':').ok_or_else(bad)?;
        let (frames, fps) = match rest.split_once('@') {
            Some((frames, fps)) => (frames, fps),
            None => (rest, "1"),
        };
        let frames: u32 = frames.parse().map_err(|_| bad())?;
        let fps: u32 = fps.parse().map_err(|_| bad())?;
        if !usable_name(state) || !(1..=16).contains(&frames) || !(1..=60).contains(&fps) {
            return Err(format!(
                "`{part}`: a state is lower-case letters, digits and `_`, with 1 to 16 frames at 1 to 60 frames a second"
            ));
        }
        if out.iter().any(|(s, _, _)| s == state) {
            return Err(format!("the state `{state}` is named twice"));
        }
        out.push((state.to_string(), frames, fps));
    }
    if out.is_empty() {
        return Err("no state: give at least `idle:1`".into());
    }
    Ok(out)
}

/// The recipe `import` writes.
fn recipe_text(import: &SpriteImport, name: &str, layout: Layout) -> String {
    let mut out = String::new();
    out.push_str("// A `frames` sprite recipe (Agent Interface Spec §8.5), written by `il_cli assets import`.\n");
    out.push_str(&format!(
        "// The frames lie in assets_src/sprites/{name}/; `il_cli assets pack` makes the sheet and the sprite set.\n"
    ));
    out.push_str("{\n");
    out.push_str(&format!("  id: {:?},\n", import.id));
    out.push_str("  kind: \"frames\",\n");
    if let Some(atlas) = import.atlas {
        out.push_str(&format!("  atlas: {atlas:?},\n"));
    }
    out.push_str(&format!(
        "  frame: [{}, {}],\n",
        import.frame[0], import.frame[1]
    ));
    out.push_str(&format!(
        "  origin: [{}, {}],\n",
        import.origin[0], import.origin[1]
    ));
    let layout = match layout {
        Layout::Files => "files",
        Layout::Grid => "grid",
    };
    out.push_str(&format!(
        "  frames: {{ layout: {layout:?}, facings: {} }},\n",
        import.facings
    ));
    out.push_str("  anims: {\n");
    for (state, frames, fps) in import.anims {
        out.push_str(&format!(
            "    {state}: {{ frames: {frames}, fps: {fps} }},\n"
        ));
    }
    out.push_str("  },\n}\n");
    out
}

/// Imports frames: returns the files to write under the game folder (the
/// recipe and the frames, every PNG as 8-bit RGBA), having checked them as
/// the packer will.
pub fn sprites(game: &Path, import: &SpriteImport) -> Result<Vec<Made>, ImportError> {
    let item = import
        .id
        .split_once(':')
        .map_or(import.id, |(_, item)| item);
    let name = import
        .name
        .unwrap_or_else(|| item.strip_prefix("sprites_").unwrap_or(item));
    if !usable_name(name) {
        return Err(ImportError::Refused(format!(
            "`{name}` cannot name a recipe file: lower-case letters, digits and `_` (give `--name`)"
        )));
    }
    let recipe_path = format!("assets_src/sprites/{name}.json5");
    if game.join(&recipe_path).exists() && !import.replace {
        return Err(ImportError::Refused(format!(
            "{recipe_path} is already there: it is the source now, so edit it, or pass `--replace` to import over it"
        )));
    }
    let (dir, layout, files): (&Path, Layout, Vec<String>) = if import.source.is_dir() {
        let mut files: Vec<String> = std::fs::read_dir(import.source)
            .map_err(|e| ImportError::Io(format!("{}: {e}", import.source.display())))?
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|f| f.ends_with(".png"))
            .collect();
        files.sort();
        if files.iter().any(|f| f == "grid.png") {
            files.retain(|f| f == "grid.png" || f == "grid.mask.png");
            (import.source, Layout::Grid, files)
        } else {
            (import.source, Layout::Files, files)
        }
    } else {
        let dir = import.source.parent().unwrap_or(Path::new("."));
        (dir, Layout::Grid, Vec::new())
    };
    let source_shown = import.source.display().to_string().replace('\\', "/");
    let recipe = SpriteRecipe {
        id: import.id.to_string(),
        kind: Kind::Frames,
        atlas: import.atlas.map(str::to_string),
        comment: None,
        frame: Some(import.frame),
        origin: Some(import.origin),
        frames: Some(Frames {
            layout,
            facings: import.facings,
        }),
        anims: import
            .anims
            .iter()
            .map(|(s, frames, fps)| {
                (
                    s.clone(),
                    AnimSpec {
                        frames: *frames,
                        fps: *fps,
                    },
                )
            })
            .collect(),
        lint_allow: Vec::new(),
        palette: Default::default(),
        outline: None,
        figure: None,
        mount: None,
        rider: None,
        vehicle: None,
        blocks: None,
        emblem: None,
        icon: None,
    };
    let text = recipe_text(import, name, layout);
    // What was written must read back as the recipe that was checked.
    if let Err(e) = recipe::parse_sprite(&text) {
        return Err(ImportError::Refused(e.message));
    }
    let folder = format!("assets_src/sprites/{name}");
    let made = |path: String, bytes: Vec<u8>| Made {
        path,
        bytes,
        source: source_shown.clone(),
    };
    let reencode = |path: &Path| -> Result<Vec<u8>, ImportError> {
        let image = png_io::read_rgba(path)
            .map_err(|e| ImportError::Io(format!("{}: {e}", path.display())))?;
        png_io::encode_png(&image.pixels, image.width, image.height)
            .map_err(|e| ImportError::Io(e.to_string()))
    };
    let mut out = vec![made(recipe_path, text.into_bytes())];
    if import.source.is_dir() {
        // The folder is already laid out as the packer reads it: check it
        // where it lies, then copy it.
        pack::read_frames(&recipe, dir, &source_shown).map_err(ImportError::Faults)?;
        for file in files {
            out.push(made(
                format!("{folder}/{file}"),
                reencode(&dir.join(&file))?,
            ));
        }
    } else {
        // One picture: the grid. Checked against the recipe's size here,
        // since it does not lie under the name the packer looks for.
        let image = png_io::read_rgba(import.source).map_err(|e| {
            ImportError::Faults(vec![Fault::new(
                codes::SHEET_SIZE,
                source_shown.clone(),
                format!("not a PNG this reader takes: {e}"),
            )])
        })?;
        let (width, height) = (
            recipe.columns() * import.frame[0],
            recipe.facings() * import.frame[1],
        );
        if (image.width, image.height) != (width, height) {
            return Err(ImportError::Faults(vec![Fault::new(
                codes::SHEET_SIZE,
                source_shown.clone(),
                format!(
                    "the picture is {} x {} pixels; {} columns of {} and {} rows of {} are {width} x {height}",
                    image.width,
                    image.height,
                    recipe.columns(),
                    import.frame[0],
                    recipe.facings(),
                    import.frame[1]
                ),
            )]));
        }
        let png = png_io::encode_png(&image.pixels, image.width, image.height)
            .map_err(|e| ImportError::Io(e.to_string()))?;
        out.push(made(format!("{folder}/grid.png"), png));
        // `x.png` may come with `x.mask.png`.
        let mask = import
            .source
            .to_str()
            .map(|s| std::path::PathBuf::from(recipe::mask_path(s)));
        if let Some(mask) = mask.filter(|m| m.is_file()) {
            out.push(made(format!("{folder}/grid.mask.png"), reencode(&mask)?));
        }
    }
    Ok(out)
}

/// Imports a sample: converted to the engine's format and written as
/// `assets_src/sounds/<name>.wav`.
pub fn sound(source: &Path, name: &str) -> Result<Vec<Made>, ImportError> {
    wav_into("sounds", "a sample", source, name)
}

/// Imports a piece of music (T5-060): converted to the engine's format and
/// written as `assets_src/music/<name>.wav`.
pub fn music(source: &Path, name: &str) -> Result<Vec<Made>, ImportError> {
    wav_into("music", "a track", source, name)
}

/// A WAV file from outside into `assets_src/<folder>/<name>.wav`.
fn wav_into(folder: &str, what: &str, source: &Path, name: &str) -> Result<Vec<Made>, ImportError> {
    if !usable_name(name) {
        return Err(ImportError::Refused(format!(
            "`{name}` cannot name {what}: lower-case letters, digits and `_`"
        )));
    }
    let shown = source.display().to_string().replace('\\', "/");
    let bytes =
        std::fs::read(source).map_err(|e| ImportError::Io(format!("{}: {e}", source.display())))?;
    let pcm = wav::to_mono_pcm16(&bytes, SAMPLE_RATE).map_err(|why| {
        ImportError::Faults(vec![Fault::new(codes::SAMPLE_FORMAT, shown.clone(), why)])
    })?;
    Ok(vec![Made {
        path: format!("assets_src/{folder}/{name}.wav"),
        bytes: wav::write_mono_pcm16(&pcm, SAMPLE_RATE),
        source: shown,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_states_of_a_command_line() {
        assert_eq!(
            parse_anims("idle:1,walk:4@8").unwrap(),
            [("idle".to_string(), 1, 1), ("walk".to_string(), 4, 8)]
        );
        for bad in [
            "",
            "idle",
            "idle:0",
            "idle:1@0",
            "Idle:1",
            "idle:1,idle:2",
            "walk:4@fast",
        ] {
            assert!(parse_anims(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_name_that_cannot_be_a_file_is_refused() {
        let e = sound(Path::new("no_such.wav"), "Clash 1").unwrap_err();
        assert!(matches!(e, ImportError::Refused(_)), "{e:?}");
        let e = sound(Path::new("no_such.wav"), "clash_1").unwrap_err();
        assert!(matches!(e, ImportError::Io(_)), "{e:?}");
        let e = music(Path::new("no_such.wav"), "The March").unwrap_err();
        assert!(
            matches!(&e, ImportError::Refused(why) if why.contains("a track")),
            "{e:?}"
        );
    }
}
