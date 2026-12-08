//! Recipes as the packer, the generators and the lints read them (Agent
//! Interface Spec §8.2, §8.5): what every sprite recipe has (its id, its
//! sheet, its frame, its states, its waivers; T4-040), what a `frames`
//! recipe adds, and what the drawn kinds describe ([`crate::look`],
//! T4-041); and the sound recipe (§8.3, T4-042), which `synth` renders.

use std::collections::BTreeMap;

use il_data::codes::Code;
use il_data::json5::{FileId, parse_json5};
use serde::Deserialize;

use crate::codes;
use crate::look::{Blocks, Emblem, Figure, Icon, Mount, Outline, Palette, Vehicle};
use crate::raster::Rgb;

/// `docs/schemas/sprite-recipe.schema.json`.
pub const SPRITE_SCHEMA: &str = include_str!("../../../docs/schemas/sprite-recipe.schema.json");
/// `docs/schemas/sound-recipe.schema.json`.
pub const SOUND_SCHEMA: &str = include_str!("../../../docs/schemas/sound-recipe.schema.json");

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

/// A sprite recipe: the fields every kind has, `frames`, and what the
/// drawn kinds describe.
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
    /// Named colours, `#rrggbb`; `team` is the side's and cannot be named.
    #[serde(default)]
    pub palette: BTreeMap<String, String>,
    /// The dark line around a drawn figure; `#1a1410` when absent.
    pub outline: Option<Outline>,
    pub figure: Option<Figure>,
    pub mount: Option<Mount>,
    pub rider: Option<Figure>,
    pub vehicle: Option<Vehicle>,
    pub blocks: Option<Blocks>,
    pub emblem: Option<Emblem>,
    /// Also write a card icon.
    pub icon: Option<Icon>,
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

    /// One frame's width and height: the recipe's, or its kind's.
    pub fn frame_size(&self) -> [u32; 2] {
        self.frame.unwrap_or(match self.kind {
            Kind::Figure => [96, 96],
            Kind::Mounted => [128, 128],
            Kind::Vehicle => [160, 144],
            _ => [64, 64],
        })
    }

    /// The pixel of a frame on the ground position: the recipe's, or its
    /// kind's.
    pub fn origin_px(&self) -> [u32; 2] {
        self.origin.unwrap_or(match self.kind {
            Kind::Figure => [48, 78],
            Kind::Mounted => [64, 104],
            Kind::Vehicle => [80, 104],
            _ => [0, 0],
        })
    }

    /// The colours the recipe names.
    pub fn colours(&self) -> Palette {
        Palette::of(&self.palette).unwrap_or_default()
    }

    /// The line around a drawn figure, or none.
    pub fn outline_rgb(&self) -> Option<Rgb> {
        match &self.outline {
            None => Some(crate::look::OUTLINE),
            Some(Outline::Off(_)) => None,
            Some(Outline::Colour(c)) => Some(self.colours().paint(c).rgb),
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
    let recipe: SpriteRecipe =
        serde_json::from_value(value.clone()).map_err(|e| invalid(e.to_string()))?;
    // What the schema cannot hold.
    if recipe.palette.contains_key("team") {
        return Err(invalid(
            "/palette/team: `team` is the side's colour and cannot be defined".to_string(),
        ));
    }
    let unknown = crate::look::unknown_colours(&value, &recipe.colours());
    if !unknown.is_empty() {
        return Err(invalid(unknown.join("; ")));
    }
    if matches!(&recipe.outline, Some(Outline::Off(true))) {
        return Err(invalid(
            "/outline: a colour, or `false` for no outline".to_string(),
        ));
    }
    match recipe.kind {
        Kind::Frames => {}
        Kind::Blocks | Kind::Emblem => {
            let one =
                recipe.anims.len() == 1 && recipe.anims.get("idle").is_some_and(|a| a.frames == 1);
            if !one {
                return Err(invalid(
                    "/anims: a `blocks` or an `emblem` sheet is one frame, `idle: { frames: 1, fps: 1 }`"
                        .to_string(),
                ));
            }
        }
        Kind::Figure | Kind::Mounted | Kind::Vehicle => {
            if let Some(other) = recipe
                .anims
                .keys()
                .find(|name| !STATE_ORDER.contains(&name.as_str()))
            {
                return Err(invalid(format!(
                    "/anims/{other}: the generator draws `idle`, `walk`, `attack` and `die` and no other state"
                )));
            }
            if !recipe.anims.contains_key("idle") {
                return Err(invalid("/anims: a drawn sprite needs `idle`".to_string()));
            }
        }
    }
    Ok(recipe)
}

/// A value over a layer's time: one number, or breakpoints `[ms, value]`
/// joined by straight lines; before the first and after the last the
/// value holds.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Envelope {
    Constant(u32),
    Points(Vec<[u32; 2]>),
}

impl Envelope {
    /// The breakpoints, a constant being one at time 0.
    pub fn points(&self) -> Vec<[u32; 2]> {
        match self {
            Envelope::Constant(v) => vec![[0, *v]],
            Envelope::Points(points) => points.clone(),
        }
    }

    /// The least and the largest value.
    pub fn range(&self) -> (u32, u32) {
        let points = self.points();
        (
            points.iter().map(|p| p[1]).min().unwrap_or(0),
            points.iter().map(|p| p[1]).max().unwrap_or(0),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
    Noise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterKind {
    Lowpass,
    Highpass,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Filter {
    pub kind: FilterKind,
    pub cutoff_hz: Envelope,
}

/// How far a variation may stray from the recipe.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Vary {
    #[serde(default)]
    pub pitch_pct: u32,
    #[serde(default)]
    pub level_pct: u32,
    #[serde(default)]
    pub offset_ms: u32,
}

/// One layer of a sound: a source, its loudness over time, an optional
/// filter, and when it starts.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Layer {
    pub wave: Wave,
    pub freq_hz: Option<Envelope>,
    pub level: Envelope,
    pub filter: Option<Filter>,
    #[serde(default)]
    pub offset_ms: u32,
    #[serde(default)]
    pub vary: Vary,
}

/// A sound recipe (`assets_src/sounds/<name>.json5`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SoundRecipe {
    pub name: String,
    #[serde(default = "one")]
    pub variations: u32,
    #[serde(default)]
    pub seed: u32,
    pub length_ms: u32,
    #[serde(default, rename = "loop")]
    pub looped: bool,
    #[serde(default = "fade")]
    pub loop_fade_ms: u32,
    #[serde(default = "peak")]
    pub peak: u32,
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub lint_allow: Vec<Allow>,
}

fn one() -> u32 {
    1
}

fn fade() -> u32 {
    200
}

fn peak() -> u32 {
    800
}

/// The pitches and cutoffs a recipe may ask for, in hertz.
pub const HZ_RANGE: (u32, u32) = (20, 10_000);

impl SoundRecipe {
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

    /// What the schema cannot say: breakpoints in rising time order, a
    /// pitch for every tone, pitches and cutoffs inside what can be heard
    /// and rendered, a crossfade no longer than half the loop.
    fn check(&self) -> Result<(), String> {
        let rising = |what: &str, n: usize, e: &Envelope| -> Result<(), String> {
            let points = e.points();
            if points.windows(2).any(|w| w[1][0] <= w[0][0]) {
                return Err(format!(
                    "layer {n}: the breakpoints of `{what}` must be in rising time order"
                ));
            }
            Ok(())
        };
        let hertz = |what: &str, n: usize, e: &Envelope| -> Result<(), String> {
            let (lo, hi) = e.range();
            if lo < HZ_RANGE.0 || hi > HZ_RANGE.1 {
                return Err(format!(
                    "layer {n}: `{what}` runs from {lo} to {hi} Hz; it must stay inside {} to {}",
                    HZ_RANGE.0, HZ_RANGE.1
                ));
            }
            Ok(())
        };
        for (i, layer) in self.layers.iter().enumerate() {
            let n = i + 1;
            rising("level", n, &layer.level)?;
            if layer.level.range().1 > 1000 {
                return Err(format!("layer {n}: `level` is per mille, 0 to 1000"));
            }
            match (&layer.freq_hz, layer.wave) {
                (None, Wave::Noise) => {}
                (None, _) => {
                    return Err(format!("layer {n}: a tone needs its `freq_hz`"));
                }
                (Some(freq), _) => {
                    rising("freq_hz", n, freq)?;
                    hertz("freq_hz", n, freq)?;
                }
            }
            if let Some(filter) = &layer.filter {
                rising("filter.cutoff_hz", n, &filter.cutoff_hz)?;
                hertz("filter.cutoff_hz", n, &filter.cutoff_hz)?;
            }
        }
        if self.looped && self.loop_fade_ms * 2 > self.length_ms {
            return Err(format!(
                "`loop_fade_ms` ({}) is more than half of `length_ms` ({})",
                self.loop_fade_ms, self.length_ms
            ));
        }
        Ok(())
    }
}

/// Reads a sound recipe: JSON5, held to the schema and to what the schema
/// cannot say.
pub fn parse_sound(text: &str) -> Result<SoundRecipe, RecipeError> {
    let value = parse_json5(text, FileId(0)).map_err(syntax)?.to_json();
    let problems = il_data::schema::validate_free(SOUND_SCHEMA, &value);
    if !problems.is_empty() {
        return Err(invalid(problems.join("; ")));
    }
    let recipe: SoundRecipe = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
    recipe.check().map_err(invalid)?;
    Ok(recipe)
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
    fn the_worked_sound_recipes_read() {
        let clash = parse_sound(include_str!(
            "../../../docs/schemas/examples/sound-recipe.clash.json5"
        ))
        .unwrap();
        assert_eq!(clash.stems(), ["clash_1", "clash_2"]);
        assert_eq!(
            (clash.length_ms, clash.peak, clash.looped),
            (250, 800, false)
        );
        assert_eq!(clash.layers.len(), 3);
        assert_eq!(clash.layers[0].wave, Wave::Noise);
        assert_eq!(
            clash.layers[1].freq_hz.as_ref().unwrap().range(),
            (1700, 1900)
        );
        assert_eq!(clash.layers[2].vary.offset_ms, 6);
        let roar = parse_sound(include_str!(
            "../../../docs/schemas/examples/sound-recipe.roar_loop.json5"
        ))
        .unwrap();
        assert_eq!(roar.stems(), ["roar_loop"]);
        assert!(roar.looped);
        assert_eq!(roar.layers[1].level, Envelope::Constant(250));
    }

    #[test]
    fn what_a_sound_recipe_may_not_say() {
        let with = |layer: &str, more: &str| {
            parse_sound(&format!(
                "{{ name: \"x\", length_ms: 300, layers: [{layer}], {more} }}"
            ))
        };
        assert!(with("{ wave: \"noise\", level: 500 }", "").is_ok());
        for (layer, more, why) in [
            ("{ wave: \"sine\", level: 500 }", "", "needs its `freq_hz`"),
            (
                "{ wave: \"sine\", freq_hz: 12000, level: 500 }",
                "",
                "inside 20 to 10000",
            ),
            (
                "{ wave: \"noise\", level: [[0, 0], [50, 900], [50, 0]] }",
                "",
                "rising time order",
            ),
            ("{ wave: \"noise\", level: 1500 }", "", "per mille"),
            (
                "{ wave: \"noise\", level: 500 }",
                "loop: true, loop_fade_ms: 200",
                "more than half",
            ),
            (
                "{ wave: \"noise\", level: 500, filter: { kind: \"lowpass\", cutoff_hz: 5 } }",
                "",
                "filter.cutoff_hz",
            ),
        ] {
            let e = with(layer, more).unwrap_err();
            assert_eq!(e.code, codes::RECIPE_INVALID, "{layer}");
            assert!(e.message.contains(why), "{layer}: {}", e.message);
        }
        let e = parse_sound("{ name: \"x\", length_ms: 300, layers: [] }").unwrap_err();
        assert_eq!(e.code, codes::RECIPE_INVALID, "the schema's minimum");
    }
}
