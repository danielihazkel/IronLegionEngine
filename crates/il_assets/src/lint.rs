//! `il_cli assets lint` (T4-040, Agent Interface Spec §8.6): every sheet
//! and sample a game's content names, measured and held to what a person
//! would see or hear at a glance.
//!
//! Structural findings are errors. Perceptual ones are errors too, unless
//! the source that makes the file waives them with a reason
//! (`lint_allow`), which turns the finding into a note that carries the
//! reason. The numbers are the constants below; [`Report`] carries what
//! was measured beside what was found, so that a threshold can be read
//! against the game it judges.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use il_data::codes::Code;
use il_data::{Registries, SpriteSet};

use crate::codes;
use crate::figure;
use crate::measure::{self, Fault as SampleFault, Measurements, Use};
use crate::pack::{self, SAMPLE_RATE};
use crate::png_io;
use crate::raster::Rgb;
use crate::recipe::{self, Allow, FACINGS, PORTRAIT_ROW, SpriteRecipe};
use crate::rgba::{self, Image};
use crate::wav::Wav;

/// The colour water is drawn in (`il_cli plot`'s, and near the renderer's).
pub const WATER: Rgb = [70, 112, 176];
/// The item of the sprite set the renderer stretches over a regiment at
/// the far tier (`il_render::BLOCK_SET_NAME`).
pub const BLOCK_SET_ITEM: &str = "sprites_blocks";
/// A tinted pixel stands apart from the ground from this colour distance.
pub const CONTRAST_DISTANCE: u32 = 100;
/// The share of the idle frame's opaque pixels that must stand apart.
pub const CONTRAST_SHARE_PER_MILLE: u32 = 500;
/// Two colours are the same to the eye under this distance.
pub const COLOUR_APART: u32 = 48;
/// Two facings must differ in this share of the pixels either covers.
pub const FACINGS_PER_MILLE: u32 = 50;
/// Two units of a roster must differ in this share.
pub const UNITS_PER_MILLE: u32 = 120;
/// A sheet is drawn at this many pixels a metre.
pub const SHEET_PIXELS_PER_METRE: u32 = 30;
/// `(zoom in pixels a metre, least height, least width)` of the idle
/// figure's box on screen: the near tier's edge and the reduced tier's.
pub const SILHOUETTE: [(u32, u32, u32); 2] = [(24, 16, 6), (8, 6, 2)];
/// The share of the block sheet's frame that must be opaque.
pub const BLOCK_OPAQUE_PER_MILLE: u32 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
    /// A perceptual finding its source waived, with the reason.
    Note,
}

/// One thing the lints found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub code: Code,
    pub level: Level,
    /// The file, under the game folder.
    pub file: String,
    pub message: String,
}

/// What a sprite set measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetMeasure {
    pub set: String,
    pub sheet: String,
    pub units: Vec<String>,
    /// Width and height of the idle figure's opaque box.
    pub idle_box: Option<[u32; 2]>,
    /// The least share of opaque pixels that stand apart from a ground,
    /// with the side colour and the ground it was measured for.
    pub contrast: Option<(u32, String, String)>,
    /// The least difference of two facings, and which.
    pub facings: Option<(u32, &'static str, &'static str)>,
}

/// How far two units of a roster are apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairMeasure {
    pub faction: String,
    pub a: String,
    pub b: String,
    pub per_mille: u32,
}

/// What a sample measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleMeasure {
    pub file: String,
    pub used_as: Use,
    pub measured: Measurements,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub sets: Vec<SetMeasure>,
    pub pairs: Vec<PairMeasure>,
    pub samples: Vec<SampleMeasure>,
}

impl Report {
    pub fn count(&self, level: Level) -> usize {
        self.findings.iter().filter(|f| f.level == level).count()
    }
}

/// The waivers of one source, and which of them a finding used.
struct Waivers {
    /// The source file, under the game folder.
    file: String,
    allow: Vec<Allow>,
    used: BTreeSet<String>,
}

struct Lint<'a> {
    game: &'a Path,
    regs: &'a Registries,
    report: Report,
    /// By sprite set id.
    sprite_waivers: BTreeMap<String, Waivers>,
    /// The recipe that draws a sprite set, with its file under the game
    /// folder, by sprite set id (T5-090: `frame_overflow` names the frame
    /// that would hold what the recipe draws).
    recipes: BTreeMap<String, (String, SpriteRecipe)>,
    /// By sample file stem.
    sound_waivers: BTreeMap<String, usize>,
    sound_sources: Vec<Waivers>,
}

fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A frame of a sheet: column `col`, row `row`.
fn frame(sheet: &Image, set: &SpriteSet, col: u32, row: u32) -> Image {
    sheet.part(
        col * set.frame_w,
        row * set.frame_h,
        set.frame_w,
        set.frame_h,
    )
}

/// The frame a set is judged by: the first idle frame (the first column
/// when there is no `idle`), looking south-east when the set turns.
fn portrait(sheet: &Image, set: &SpriteSet) -> Image {
    let col = set.anims.get("idle").map_or(0, |a| a.first);
    let row = if set.facings == 8 { PORTRAIT_ROW } else { 0 };
    frame(sheet, set, col.min(set.columns.saturating_sub(1)), row)
}

/// The cell of the sheet [`portrait`] cuts out: its column and row.
fn portrait_cell(set: &SpriteSet) -> (u32, u32) {
    let col = set.anims.get("idle").map_or(0, |a| a.first);
    let row = if set.facings == 8 { PORTRAIT_ROW } else { 0 };
    (col.min(set.columns.saturating_sub(1)), row)
}

fn find_set<'a>(regs: &'a Registries, id: &str) -> Option<&'a SpriteSet> {
    regs.sprite_sets
        .iter()
        .map(|(_, s)| s)
        .find(|s| s.id.as_str() == id)
}

impl Lint<'_> {
    fn push(&mut self, code: Code, level: Level, file: &str, message: String) {
        self.report.findings.push(Finding {
            code,
            level,
            file: file.to_string(),
            message,
        });
    }

    fn error(&mut self, code: Code, file: &str, message: String) {
        self.push(code, Level::Error, file, message);
    }

    /// A perceptual finding about what the sprite sets `sets` make: an
    /// error, or a note when the recipe of one of them waives it.
    fn perceptual_sprite(&mut self, code: Code, sets: &[&str], file: &str, message: String) {
        for set in sets {
            if let Some(w) = self.sprite_waivers.get_mut(*set)
                && let Some(allow) = w.allow.iter().find(|a| a.code == code.as_str())
            {
                w.used.insert(allow.code.clone());
                let note = format!("{message} Waived in {}: {}", w.file, allow.reason);
                self.push(code, Level::Note, file, note);
                return;
            }
        }
        self.error(code, file, message);
    }

    /// A perceptual finding about a sample.
    fn perceptual_sample(&mut self, code: Code, file: &str, message: String) {
        let stem = waiver_key(file);
        if let Some(i) = self.sound_waivers.get(&stem).copied() {
            let w = &mut self.sound_sources[i];
            if let Some(allow) = w.allow.iter().find(|a| a.code == code.as_str()) {
                w.used.insert(allow.code.clone());
                let note = format!("{message} Waived in {}: {}", w.file, allow.reason);
                self.push(code, Level::Note, file, note);
                return;
            }
        }
        self.error(code, file, message);
    }

    /// The tracks every music set names, each as a loop of music.
    fn music(&self, name: &mut dyn FnMut(&str, Use, String)) {
        for (_, set) in self.regs.music_sets.iter() {
            let s = &set.states;
            for (state, tracks) in [
                ("menu", &s.menu),
                ("campaign", &s.campaign),
                ("battle_calm", &s.battle_calm),
                ("battle_fight", &s.battle_fight),
                ("victory", &s.victory),
                ("defeat", &s.defeat),
            ] {
                for track in tracks {
                    name(track, Use::Music, format!("{}'s `{state}`", set.id));
                }
            }
        }
    }

    /// The units that use a sprite set, by id.
    fn users(&self, set: &SpriteSet) -> Vec<String> {
        let mut units: Vec<String> = self
            .regs
            .units
            .iter()
            .filter(|(_, u)| u.sprite_set_id == set.id)
            .map(|(_, u)| u.id.as_str().to_string())
            .collect();
        units.sort();
        units
    }

    /// The colours the sides of the factions that field `units` can take:
    /// `(label, colour)`, each colour once.
    fn side_colours(&self, units: &[String]) -> Vec<(String, Rgb)> {
        let mut factions: Vec<_> = self.regs.factions.iter().map(|(_, f)| f).collect();
        factions.sort_by(|a, b| a.id.cmp(&b.id));
        let mut out: Vec<(String, Rgb)> = Vec::new();
        for f in factions {
            let fields = f.units.iter().any(|h| {
                units
                    .iter()
                    .any(|u| u == self.regs.units.get(*h).id.as_str())
            });
            if !fields {
                continue;
            }
            for (which, colour) in [
                ("primary", f.colour_primary.0),
                ("secondary", f.colour_secondary.0),
            ] {
                if !out.iter().any(|(_, c)| *c == colour) {
                    out.push((format!("{}'s {which} {}", f.id, hex(colour)), colour));
                }
            }
        }
        out
    }

    /// The grounds of the game: every zone's colour, and the water's.
    fn grounds(&self) -> Vec<(String, Rgb)> {
        let mut out: Vec<(String, Rgb)> = self
            .regs
            .zones
            .iter()
            .map(|(_, z)| (z.id.as_str().to_string(), z.colour.0))
            .collect();
        out.sort();
        out.push(("water".to_string(), WATER));
        out
    }

    /// Reads a set's sheet and checks its size: `None` when the set cannot
    /// be judged further.
    fn sheet(&mut self, set: &SpriteSet) -> Option<Image> {
        let file = format!("assets/{}", set.atlas);
        let image = match png_io::read_rgba(&self.game.join(&file)) {
            Ok(image) => image,
            Err(e) => {
                self.error(
                    codes::SHEET_MISSING,
                    &file,
                    format!("the sheet of {} cannot be read: {e}", set.id),
                );
                return None;
            }
        };
        let (w, h) = (set.columns * set.frame_w, set.facings * set.frame_h);
        if (image.width, image.height) != (w, h) {
            self.error(
                codes::SHEET_SIZE,
                &file,
                format!(
                    "the sheet is {} x {} pixels; {} says {} columns of {} and {} facings of {}, which are {w} x {h}",
                    image.width, image.height, set.id, set.columns, set.frame_w, set.facings, set.frame_h
                ),
            );
            return None;
        }
        Some(image)
    }

    /// A PNG a set names beside its sheet (its mask, its icon, the
    /// icon's mask): read, or reported as missing.
    fn beside(&mut self, set: &SpriteSet, what: &str, path: &str) -> Option<Image> {
        let file = format!("assets/{path}");
        match png_io::read_rgba(&self.game.join(&file)) {
            Ok(image) => Some(image),
            Err(e) => {
                self.error(
                    codes::SHEET_MISSING,
                    &file,
                    format!("the {what} of {} cannot be read: {e}", set.id),
                );
                None
            }
        }
    }

    /// The team mask of a set (T4-044), one byte a pixel, when the set
    /// names one that is there and the size of its sheet; and the icon
    /// with its own mask, held to the same rule.
    fn mask(&mut self, set: &SpriteSet, sheet: &Image) -> Option<Image> {
        if let Some(icon) = &set.icon
            && let Some(image) = self.beside(set, "icon", icon)
            && let Some(path) = &set.icon_mask
            && let Some(mask) = self.beside(set, "icon's mask", path)
            && (mask.width, mask.height) != (image.width, image.height)
        {
            self.error(
                codes::SHEET_SIZE,
                &format!("assets/{path}"),
                format!(
                    "the icon's mask is {} x {} pixels and the icon of {} is {} x {}",
                    mask.width, mask.height, set.id, image.width, image.height
                ),
            );
        }
        let path = set.mask.as_ref()?;
        let mask = self.beside(set, "mask", path)?;
        if (mask.width, mask.height) != (sheet.width, sheet.height) {
            self.error(
                codes::SHEET_SIZE,
                &format!("assets/{path}"),
                format!(
                    "the mask is {} x {} pixels and the sheet of {} is {} x {}",
                    mask.width, mask.height, set.id, sheet.width, sheet.height
                ),
            );
            return None;
        }
        Some(mask)
    }

    fn sprite_set(&mut self, set: &SpriteSet) -> Option<Image> {
        let file = format!("assets/{}", set.atlas);
        let id = set.id.as_str().to_string();
        let units = self.users(set);
        let sheet = self.sheet(set);
        let mut measure = SetMeasure {
            set: id.clone(),
            sheet: file.clone(),
            units: units.clone(),
            idle_box: None,
            contrast: None,
            facings: None,
        };
        let Some(sheet) = sheet else {
            self.report.sets.push(measure);
            return None;
        };
        let mask = self.mask(set, &sheet);
        let used = !units.is_empty();
        if used && set.facings != 8 {
            self.error(
                codes::FACING_COUNT,
                &file,
                format!(
                    "{id} has {} facing(s) and {} uses it: a soldier turns through eight",
                    set.facings, units[0]
                ),
            );
        }
        if used {
            for state in ["idle", "walk"] {
                if !set.anims.contains_key(state) {
                    self.error(
                        codes::ANIM_MISSING,
                        &file,
                        format!("{id} has no `{state}` and {} uses it", units[0]),
                    );
                }
            }
        }
        // Every frame of a named state: inside the sheet, not empty, not cut.
        let (mut empty, mut cut) = (Vec::new(), Vec::new());
        for (state, anim) in &set.anims {
            if anim.first + anim.count > set.columns {
                self.error(
                    codes::ANIM_MISSING,
                    &file,
                    format!(
                        "`{state}` of {id} is columns {} to {} and the sheet has {}",
                        anim.first,
                        anim.first + anim.count.max(1) - 1,
                        set.columns
                    ),
                );
            }
            for n in 0..anim.count {
                let col = anim.first + n;
                if col >= set.columns {
                    break;
                }
                for row in 0..set.facings {
                    let f = frame(&sheet, set, col, row);
                    let facing = FACINGS.get(row as usize).copied().unwrap_or("-");
                    let place = format!("`{state}` frame {n} facing `{facing}`");
                    let edges = f.edges_touched();
                    if f.opaque_count() == 0 {
                        empty.push(place);
                    } else if !edges.is_empty() {
                        cut.push(format!("{place}, cut at the {}", edges.join(" and ")));
                    }
                }
            }
        }
        if let Some(first) = empty.first() {
            self.error(
                codes::FRAME_EMPTY,
                &file,
                format!(
                    "{} frame(s) of {id} have no opaque pixel, the first {first}",
                    empty.len()
                ),
            );
        }
        let is_blocks = set.id.as_str().ends_with(&format!(":{BLOCK_SET_ITEM}"));
        let idle = portrait(&sheet, set);
        let opaque = idle.opaque_count();
        measure.idle_box = idle
            .opaque_box()
            .map(|b| [b[2] - b[0] + 1, b[3] - b[1] + 1]);
        if is_blocks {
            let pixels = (set.frame_w * set.frame_h).max(1);
            if opaque * 1000 < pixels * BLOCK_OPAQUE_PER_MILLE {
                self.perceptual_sprite(
                    codes::SILHOUETTE_SMALL,
                    &[&id],
                    &file,
                    format!(
                        "{opaque} of the block frame's {pixels} pixels are opaque: under half, so a regiment's block would be more gap than body"
                    ),
                );
            }
        }
        if used {
            if let Some(first) = cut.first() {
                // Where a recipe draws the set, the frame that would hold
                // the whole figure is known: say it (T5-090).
                let fits = self
                    .recipes
                    .get(&id)
                    .and_then(|(source, recipe)| {
                        figure::fitting_frame(recipe).map(|(frame, origin)| {
                            format!(
                                "; `frame: [{}, {}], origin: [{}, {}]` in {source} holds every frame with a clear pixel around it",
                                frame[0], frame[1], origin[0], origin[1]
                            )
                        })
                    })
                    .unwrap_or_default();
                self.perceptual_sprite(
                    codes::FRAME_OVERFLOW,
                    &[&id],
                    &file,
                    format!(
                        "{} frame(s) of {id} have an opaque pixel on the frame's edge, the first {first}{fits}",
                        cut.len()
                    ),
                );
            }
            if let Some([w, h]) = measure.idle_box {
                for (zoom, least_h, least_w) in SILHOUETTE {
                    if h * zoom < least_h * SHEET_PIXELS_PER_METRE
                        || w * zoom < least_w * SHEET_PIXELS_PER_METRE
                    {
                        self.perceptual_sprite(
                            codes::SILHOUETTE_SMALL,
                            &[&id],
                            &file,
                            format!(
                                "the idle figure of {id} is {w} x {h} pixels in its frame, which is {} x {} on screen at zoom {zoom}: under {least_w} x {least_h}",
                                w * zoom / SHEET_PIXELS_PER_METRE,
                                h * zoom / SHEET_PIXELS_PER_METRE
                            ),
                        );
                        break;
                    }
                }
            }
            if set.facings == 8 {
                let col = set
                    .anims
                    .get("idle")
                    .map_or(0, |a| a.first)
                    .min(set.columns - 1);
                let rows: Vec<Image> = (0..8).map(|r| frame(&sheet, set, col, r)).collect();
                let mut least: Option<(u32, &'static str, &'static str)> = None;
                for a in 0..8 {
                    for b in a + 1..8 {
                        let d = rgba::difference(&rows[a], &rows[b], COLOUR_APART).per_mille();
                        if least.is_none_or(|l| d < l.0) {
                            least = Some((d, FACINGS[a], FACINGS[b]));
                        }
                    }
                }
                measure.facings = least;
                if let Some((d, a, b)) = least.filter(|l| l.0 < FACINGS_PER_MILLE) {
                    self.perceptual_sprite(
                        codes::FACINGS_ALIKE,
                        &[&id],
                        &file,
                        format!(
                            "the facings `{a}` and `{b}` of {id} differ in {d} per mille of the pixels they cover: under {FACINGS_PER_MILLE}"
                        ),
                    );
                }
            }
            // Contrast: the idle figure as the renderer tints it (where
            // its mask says, or all of it) against every ground.
            let (col, row) = portrait_cell(set);
            let idle_mask = mask.as_ref().map(|m| frame(m, set, col, row).as_mask());
            let pixels: Vec<(Rgb, u8)> = idle
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, p)| p[3] >= rgba::OPAQUE)
                .map(|(i, p)| ([p[0], p[1], p[2]], idle_mask.as_ref().map_or(255, |m| m[i])))
                .collect();
            let grounds = self.grounds();
            // Every pairing of a side colour and a ground that fails, in
            // the order they are tried: each is a finding of its own, so
            // that one run says all there is to correct (T5-090).
            let mut failing: Vec<(u32, String, String, Rgb)> = Vec::new();
            for (side_name, side) in self.side_colours(&units) {
                for (ground_name, ground) in &grounds {
                    let apart = pixels
                        .iter()
                        .filter(|(p, m)| {
                            rgba::distance(rgba::tint_masked(*p, side, *m), *ground)
                                >= CONTRAST_DISTANCE
                        })
                        .count() as u32;
                    let share = apart * 1000 / (pixels.len() as u32).max(1);
                    if share < CONTRAST_SHARE_PER_MILLE {
                        failing.push((share, side_name.clone(), ground_name.clone(), *ground));
                    }
                    if measure.contrast.as_ref().is_none_or(|c| share < c.0) {
                        measure.contrast = Some((share, side_name.clone(), ground_name.clone()));
                    }
                }
            }
            let of = failing.len();
            for (n, (share, side, ground, colour)) in failing.into_iter().enumerate() {
                self.perceptual_sprite(
                    codes::LOW_CONTRAST,
                    &[&id],
                    &file,
                    format!(
                        "under {side} on {ground} ({}), {share} per mille of the idle figure of {id} stand apart from the ground: under {CONTRAST_SHARE_PER_MILLE} (pairing {} of the {of} of a side colour and a ground that fail)",
                        hex(colour),
                        n + 1
                    ),
                );
            }
        }
        self.report.sets.push(measure);
        Some(sheet)
    }

    /// Two units of one roster that look the same.
    fn rosters(&mut self, sheets: &BTreeMap<String, Image>) {
        let regs = self.regs;
        let mut factions: Vec<_> = self.regs.factions.iter().map(|(_, f)| f).collect();
        factions.sort_by(|a, b| a.id.cmp(&b.id));
        let mut seen = BTreeSet::new();
        for f in factions {
            let mut units: Vec<_> = f.units.iter().map(|h| self.regs.units.get(*h)).collect();
            units.sort_by(|a, b| a.id.cmp(&b.id));
            for (i, a) in units.iter().enumerate() {
                for b in &units[i + 1..] {
                    let (ua, ub) = (a.id.as_str().to_string(), b.id.as_str().to_string());
                    if !seen.insert((ua.clone(), ub.clone())) {
                        continue;
                    }
                    let (sa, sb) = (a.sprite_set_id.as_str(), b.sprite_set_id.as_str());
                    let (Some(set_a), Some(set_b)) = (find_set(regs, sa), find_set(regs, sb))
                    else {
                        continue;
                    };
                    let per_mille = if sa == sb {
                        0
                    } else {
                        let (Some(sheet_a), Some(sheet_b)) = (sheets.get(sa), sheets.get(sb))
                        else {
                            continue;
                        };
                        rgba::difference(
                            &portrait(sheet_a, set_a),
                            &portrait(sheet_b, set_b),
                            COLOUR_APART,
                        )
                        .per_mille()
                    };
                    self.report.pairs.push(PairMeasure {
                        faction: f.id.as_str().to_string(),
                        a: ua.clone(),
                        b: ub.clone(),
                        per_mille,
                    });
                    if per_mille < UNITS_PER_MILLE {
                        let file = format!("assets/{}", set_a.atlas);
                        let how = if sa == sb {
                            format!("share the sprite set {sa}")
                        } else {
                            format!(
                                "differ in {per_mille} per mille of the pixels their south-east idle frames cover: under {UNITS_PER_MILLE}"
                            )
                        };
                        self.perceptual_sprite(
                            codes::UNITS_ALIKE,
                            &[sa, sb],
                            &file,
                            format!("{ua} and {ub} of {} {how}", f.id),
                        );
                    }
                }
            }
        }
    }

    fn samples(&mut self) {
        // What names each sample, and how it is played.
        let mut named: BTreeMap<(String, Use), Vec<String>> = BTreeMap::new();
        let mut name = |path: &str, used_as: Use, by: String| {
            named
                .entry((path.to_string(), used_as))
                .or_default()
                .push(by);
        };
        for (_, set) in self.regs.sound_sets.iter() {
            for (event, sounds) in &set.events {
                for sample in &sounds.samples {
                    name(
                        sample,
                        Use::OneShot,
                        format!("{}'s `{}`", set.id, event.key()),
                    );
                }
            }
            name(&set.roar.sample, Use::Loop, format!("{}'s roar", set.id));
        }
        for (_, unit) in self.regs.units.iter() {
            let s = &unit.sounds;
            for sample in [&s.select, &s.move_, &s.attack, &s.charge, &s.die]
                .into_iter()
                .flatten()
            {
                name(sample, Use::OneShot, unit.id.as_str().to_string());
            }
        }
        self.music(&mut name);
        let mut heard = BTreeSet::new();
        for ((path, used_as), mut by) in named {
            by.sort();
            let file = format!("assets/{path}");
            heard.insert(file.clone());
            let wav = match std::fs::read(self.game.join(&file)) {
                Err(_) => {
                    self.error(
                        codes::SAMPLE_MISSING,
                        &file,
                        format!("{} names this sample and it is not there", by[0]),
                    );
                    continue;
                }
                Ok(bytes) => Wav::parse(&bytes),
            };
            let wav = match wav {
                Ok(wav) if wav.is_mono_pcm16_at(SAMPLE_RATE) => wav,
                Ok(wav) => {
                    self.error(
                        codes::SAMPLE_FORMAT,
                        &file,
                        format!(
                            "{} channel(s), {} bits, {} Hz, format tag {}: the engine plays one channel of 16-bit PCM at {SAMPLE_RATE} Hz",
                            wav.channels, wav.bits_per_sample, wav.sample_rate, wav.format
                        ),
                    );
                    continue;
                }
                Err(e) => {
                    self.error(codes::SAMPLE_FORMAT, &file, e.to_string());
                    continue;
                }
            };
            let m = measure::measure(&wav.pcm, wav.sample_rate);
            for fault in m.faults(used_as, &measure::BOUNDS) {
                let b = &measure::BOUNDS;
                let (code, message) = match fault {
                    SampleFault::Clipped => (
                        codes::SAMPLE_CLIPPED,
                        format!(
                            "{} run(s) of three or more samples at full scale",
                            m.clipped
                        ),
                    ),
                    SampleFault::Quiet => (
                        codes::SAMPLE_QUIET,
                        format!("the peak is {} of 32,768: under {}", m.peak, b.peak_min),
                    ),
                    SampleFault::Loudness => (
                        codes::SAMPLE_LOUDNESS,
                        format!(
                            "the loudness is {} of 32,768: outside {} to {}",
                            m.loudness, b.loudness_min, b.loudness_max
                        ),
                    ),
                    SampleFault::Length => (
                        codes::SAMPLE_LENGTH,
                        format!(
                            "{} ms: outside {} to {} ms for a {}",
                            m.length_ms,
                            b.length_min_ms,
                            match used_as {
                                Use::OneShot => b.one_shot_max_ms,
                                Use::Loop => b.loop_max_ms,
                                Use::Music => b.music_max_ms,
                            },
                            match used_as {
                                Use::OneShot => "sound played once",
                                Use::Loop => "loop",
                                Use::Music => "track of music",
                            }
                        ),
                    ),
                    SampleFault::Silence => (
                        codes::SAMPLE_SILENCE,
                        format!(
                            "{} ms of silence at the start and {} ms at the end: over {} or over {}",
                            m.leading_silence_ms,
                            m.trailing_silence_ms,
                            b.leading_silence_max_ms,
                            b.trailing_silence_max_ms
                        ),
                    ),
                    SampleFault::DcOffset => (
                        codes::SAMPLE_DC,
                        format!(
                            "the wave rests at {}: over {} from zero",
                            m.dc_offset, b.dc_max
                        ),
                    ),
                    SampleFault::LoopClick => (
                        codes::LOOP_CLICK,
                        format!(
                            "the loop wraps with a jump of {} where neighbouring samples differ by {} on average: over {} times that plus {}",
                            m.seam, m.mean_step, b.seam_steps_max, b.seam_slack
                        ),
                    ),
                };
                self.perceptual_sample(code, &file, format!("{message} ({} plays it)", by[0]));
            }
            self.report.samples.push(SampleMeasure {
                file,
                used_as,
                measured: m,
            });
        }
        // A file nothing plays.
        for (folder, nothing) in [
            ("sounds", "no sound set and no unit names this sample"),
            ("music", "no music set names this track"),
        ] {
            let dir = self.game.join("assets").join(folder);
            let mut files: Vec<String> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|f| f.ends_with(".wav"))
                .map(|f| format!("assets/{folder}/{f}"))
                .collect();
            files.sort();
            for file in files {
                if !heard.contains(&file) {
                    self.push(
                        codes::SAMPLE_UNUSED,
                        Level::Warning,
                        &file,
                        nothing.to_string(),
                    );
                }
            }
        }
    }

    /// Reads the waivers of every source; a recipe that does not read is a
    /// finding of its own.
    fn read_waivers(&mut self) {
        for (_, shown, recipe) in pack::sprite_recipes(self.game) {
            match recipe {
                Ok(recipe) => {
                    self.sprite_waivers.insert(
                        recipe.id.clone(),
                        Waivers {
                            file: shown.clone(),
                            allow: recipe.lint_allow.clone(),
                            used: BTreeSet::new(),
                        },
                    );
                    self.recipes.insert(recipe.id.clone(), (shown, recipe));
                }
                Err(fault) => self.error(fault.code, &fault.file, fault.message),
            }
        }
        let dir = self.game.join("assets_src/sounds");
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|f| f.ends_with(".json5"))
            .collect();
        files.sort();
        for file in files {
            let shown = format!("assets_src/sounds/{file}");
            let read = std::fs::read_to_string(dir.join(&file))
                .map_err(|e| (il_data::codes::UNREADABLE, e.to_string()))
                .and_then(|text| recipe::parse_sound(&text).map_err(|e| (e.code, e.message)));
            match read {
                Ok(w) => {
                    for stem in w.stems() {
                        self.sound_waivers.insert(stem, self.sound_sources.len());
                    }
                    self.sound_sources.push(Waivers {
                        file: shown,
                        allow: w.lint_allow,
                        used: BTreeSet::new(),
                    });
                }
                Err((code, message)) => self.error(code, &shown, message),
            }
        }
        for (name, shown, recipe) in crate::generate::music_recipes(self.game) {
            match recipe {
                Ok(recipe) => {
                    self.sound_waivers
                        .insert(format!("music/{name}"), self.sound_sources.len());
                    self.sound_sources.push(Waivers {
                        file: shown,
                        allow: recipe.lint_allow,
                        used: BTreeSet::new(),
                    });
                }
                Err(fault) => self.error(fault.code, &fault.file, fault.message),
            }
        }
    }

    /// The waivers that could not be, and the ones nothing needed.
    fn judge_waivers(&mut self) {
        let sources: Vec<(String, Vec<Allow>, BTreeSet<String>)> = self
            .sprite_waivers
            .values()
            .chain(self.sound_sources.iter())
            .map(|w| (w.file.clone(), w.allow.clone(), w.used.clone()))
            .collect();
        for (file, allow, used) in sources {
            for a in allow {
                let perceptual = codes::PERCEPTUAL.iter().any(|c| c.as_str() == a.code);
                if !perceptual {
                    let why = if codes::STRUCTURAL.iter().any(|c| c.as_str() == a.code) {
                        "is a structural lint, which nothing waives"
                    } else {
                        "is no lint of `il_cli assets lint`"
                    };
                    self.error(
                        codes::WAIVER_REFUSED,
                        &file,
                        format!("`lint_allow` names {}, which {why}", a.code),
                    );
                } else if !used.contains(&a.code) {
                    self.push(
                        codes::WAIVER_UNUSED,
                        Level::Warning,
                        &file,
                        format!("`lint_allow` names {}, which did not fail", a.code),
                    );
                }
            }
        }
    }
}

/// What a sample's waivers are filed under: its stem, and for a track
/// under `assets/music/` the stem behind `music/`, so that a sound and a
/// piece of music of one name keep their own.
fn waiver_key(file: &str) -> String {
    let stem = file
        .rsplit('/')
        .next()
        .unwrap_or(file)
        .trim_end_matches(".wav");
    if file.starts_with("assets/music/") {
        format!("music/{stem}")
    } else {
        stem.to_string()
    }
}

/// Lints a game: `game` is its folder (its `assets/` and `assets_src/` are
/// read) and `regs` its loaded content.
pub fn lint(game: &Path, regs: &Registries) -> Report {
    let mut lint = Lint {
        game,
        regs,
        report: Report::default(),
        sprite_waivers: BTreeMap::new(),
        recipes: BTreeMap::new(),
        sound_waivers: BTreeMap::new(),
        sound_sources: Vec::new(),
    };
    lint.read_waivers();
    let mut sets: Vec<&SpriteSet> = regs.sprite_sets.iter().map(|(_, s)| s).collect();
    sets.sort_by(|a, b| a.id.cmp(&b.id));
    let mut sheets = BTreeMap::new();
    for set in sets {
        if let Some(sheet) = lint.sprite_set(set) {
            sheets.insert(set.id.as_str().to_string(), sheet);
        }
    }
    lint.rosters(&sheets);
    lint.samples();
    lint.judge_waivers();
    lint.report
        .findings
        .sort_by(|a, b| (a.level, &a.file, a.code).cmp(&(b.level, &b.file, b.code)));
    lint.report
}
