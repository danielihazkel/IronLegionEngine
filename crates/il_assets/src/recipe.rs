//! Recipes as the packer and the lints read them (T4-040, Agent Interface
//! Spec §8.2, §8.5): what every sprite recipe has (its id, its sheet, its
//! frame, its states, its waivers) and what a `frames` recipe adds. What
//! the generators draw from the other kinds arrives with T4-041, and the
//! sound recipe's layers with T4-042; here a sound recipe is read for its
//! name and its waivers only.

use std::collections::BTreeMap;

use il_data::codes::Code;
use il_data::json5::{FileId, parse_json5};
use serde::Deserialize;

use crate::codes;

/// `docs/schemas/sprite-recipe.schema.json`.
pub const SPRITE_SCHEMA: &str = include_str!("../../../docs/schemas/sprite-recipe.schema.json");

/// The rows of a sheet, counter-clockwise from east (row 0 looks toward +x).
pub const FACINGS: [&str; 8] = ["e", "ne", "n", "nw", "w", "sw", "s", "se"];
/// The row a lint and a contact sheet take as a unit's portrait: south-east,
/// the facing a soldier shows the camera most of himself in.
pub const PORTRAIT_ROW: u32 = 7;
/// The states that come first in a sheet's columns, in this order; any
/// other follows by name.
pub const STATE_ORDER: [&str; 4] = ["idle", "walk", "attack", "die"];

/// Why a recipe could not be read: a code, where (line 0 when the problem
/// is not at a place), and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeError {
    pub code: Code,
    pub line: u32,
    pub col: u32,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Figure,
    Mounted,
    Vehicle,
    Blocks,
    Emblem,
    Frames,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// One PNG per frame, `<state>_<facing>_<n>.png`.
    Files,
    /// One `grid.png` laid out as the sheet is.
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Frames {
    pub layout: Layout,
    #[serde(default = "eight")]
    pub facings: u32,
}

fn eight() -> u32 {
    8
}

/// One state: how many frames and how fast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct AnimSpec {
    pub frames: u32,
    pub fps: u32,
}

/// One waived lint with its reason.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Allow {
    pub code: String,
    pub reason: String,
}

/// A sprite recipe's fields every kind has, and `frames`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SpriteRecipe {
    /// Content id of the sprite set the recipe makes.
    pub id: String,
    pub kind: Kind,
    /// The sheet's path under `assets/`; `sprites/<name>.png` when absent.
    pub atlas: Option<String>,
    /// The comment lines at the top of the sprite set file.
    pub comment: Option<Vec<String>>,
    pub frame: Option<[u32; 2]>,
    pub origin: Option<[u32; 2]>,
    pub frames: Option<Frames>,
    pub anims: BTreeMap<String, AnimSpec>,
    #[serde(default)]
    pub lint_allow: Vec<Allow>,
}

impl SpriteRecipe {
    /// The states in the order of the sheet's columns.
    pub fn states(&self) -> Vec<(&str, AnimSpec)> {
        let mut out: Vec<(&str, AnimSpec)> = STATE_ORDER
            .iter()
            .filter_map(|s| self.anims.get(*s).map(|a| (*s, *a)))
            .collect();
        out.extend(
            self.anims
                .iter()
                .filter(|(name, _)| !STATE_ORDER.contains(&name.as_str()))
                .map(|(name, a)| (name.as_str(), *a)),
        );
        out
    }

    /// The sheet's columns: every state's frames, one after another.
    pub fn columns(&self) -> u32 {
        self.anims.values().map(|a| a.frames).sum()
    }

    /// The sheet's rows.
    pub fn facings(&self) -> u32 {
        match (self.kind, self.frames) {
            (Kind::Frames, Some(f)) => f.facings,
            (Kind::Blocks | Kind::Emblem, _) => 1,
            _ => 8,
        }
    }

    /// The sheet's path under `assets/` for the recipe file `name`.
    pub fn atlas(&self, name: &str) -> String {
        self.atlas
            .clone()
            .unwrap_or_else(|| format!("sprites/{name}.png"))
    }
}

/// The mask that belongs to a PNG path: `x.png` gives `x.mask.png`.
pub fn mask_path(png: &str) -> String {
    format!("{}.mask.png", png.strip_suffix(".png").unwrap_or(png))
}

fn syntax(e: il_data::json5::ParseError) -> RecipeError {
    RecipeError {
        code: il_data::codes::SYNTAX,
        line: e.span.line,
        col: e.span.col,
        message: e.message,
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

/// Reads a sprite recipe: JSON5, held to the schema.
pub fn parse_sprite(text: &str) -> Result<SpriteRecipe, RecipeError> {
    let value = parse_json5(text, FileId(0)).map_err(syntax)?.to_json();
    let problems = il_data::schema::validate_free(SPRITE_SCHEMA, &value);
    if !problems.is_empty() {
        return Err(invalid(problems.join("; ")));
    }
    serde_json::from_value(value).map_err(|e| invalid(e.to_string()))
}

/// What the lints need of a sound recipe: the stem of the files it makes,
/// how many, and its waivers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SoundWaivers {
    pub name: String,
    #[serde(default = "one")]
    pub variations: u32,
    #[serde(default)]
    pub lint_allow: Vec<Allow>,
}

fn one() -> u32 {
    1
}

impl SoundWaivers {
    /// The stems of the files the recipe makes: `clash`, or with three
    /// variations `clash_1`, `clash_2`, `clash_3`.
    pub fn stems(&self) -> Vec<String> {
        if self.variations <= 1 {
            vec![self.name.clone()]
        } else {
            (1..=self.variations)
                .map(|n| format!("{}_{n}", self.name))
                .collect()
        }
    }
}

/// Reads a sound recipe's name and waivers (the rest is T4-042's).
pub fn parse_sound_waivers(text: &str) -> Result<SoundWaivers, RecipeError> {
    let value = parse_json5(text, FileId(0)).map_err(syntax)?.to_json();
    serde_json::from_value(value).map_err(|e| invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VELITES: &str = r#"{
        id: "rome:sprites_velites",
        kind: "frames",
        frame: [64, 64],
        origin: [32, 52],
        frames: { layout: "files" },
        anims: {
            walk: { frames: 4, fps: 8 },
            throw: { frames: 2, fps: 6 },
            idle: { frames: 1, fps: 1 },
            die: { frames: 3, fps: 8 },
        },
        lint_allow: [{ code: "asset.units_alike", reason: "the same men as the hastati, without the shield" }],
    }"#;

    #[test]
    fn a_frames_recipe_reads_with_its_states_in_sheet_order() {
        let r = parse_sprite(VELITES).unwrap();
        assert_eq!(r.kind, Kind::Frames);
        let names: Vec<&str> = r.states().iter().map(|s| s.0).collect();
        assert_eq!(names, ["idle", "walk", "die", "throw"]);
        assert_eq!((r.columns(), r.facings()), (10, 8));
        assert_eq!(r.atlas("velites"), "sprites/velites.png");
        assert_eq!(mask_path(&r.atlas("velites")), "sprites/velites.mask.png");
        assert_eq!(r.lint_allow[0].code, "asset.units_alike");
    }

    #[test]
    fn what_the_schema_refuses_is_a_recipe_fault() {
        let e = parse_sprite(
            r#"{ id: "rome:x", kind: "frames", anims: { idle: { frames: 1, fps: 1 } } }"#,
        )
        .unwrap_err();
        assert_eq!(
            e.code,
            codes::RECIPE_INVALID,
            "frames needs its frame and origin"
        );
        let e = parse_sprite("{ id: ").unwrap_err();
        assert_eq!(e.code, il_data::codes::SYNTAX);
        assert_eq!(e.line, 1);
    }

    #[test]
    fn the_worked_example_reads() {
        let text = include_str!("../../../docs/schemas/examples/sprite-recipe.hastati.json5");
        let r = parse_sprite(text).unwrap();
        assert_eq!((r.kind, r.facings(), r.columns()), (Kind::Figure, 8, 11));
    }

    #[test]
    fn a_sound_recipes_files() {
        let w = parse_sound_waivers(
            r#"{ name: "clash", variations: 2, length_ms: 300, layers: [], lint_allow: [] }"#,
        )
        .unwrap();
        assert_eq!(w.stems(), ["clash_1", "clash_2"]);
    }
}
