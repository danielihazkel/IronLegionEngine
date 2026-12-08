//! `il_cli assets sheet` (T4-040, Agent Interface Spec §8.7): contact
//! sheets, pictures for the agent to look at. A lint says that something
//! is wrong and a picture says what.
//!
//! A unit's sheet has one cell per state and facing; a faction's has its
//! roster on every ground of the game. Each comes with the list of its
//! cells, which the command writes beside the picture.

use std::path::Path;

use il_data::{Registries, SpriteSet, UnitType};

use crate::lint::WATER;
use crate::png_io;
use crate::raster::{self, Canvas, Rgb};
use crate::recipe::{FACINGS, PORTRAIT_ROW, STATE_ORDER};
use crate::rgba::Image;

/// Frames are drawn at this many times their size.
pub const SCALE: u32 = 2;
/// Pixels between cells and around the sheet.
const GAP: i32 = 4;
const PAPER: Rgb = [30, 30, 34];
const INK: Rgb = [230, 230, 230];
/// The frames are tinted before they are drawn (`read_tinted`).
const WHITE: Rgb = [255, 255, 255];

/// One cell of a contact sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub unit: String,
    pub set: String,
    pub state: String,
    pub facing: &'static str,
    /// Frames shown side by side in the cell.
    pub frames: u32,
    /// The ground the cell is drawn over: a zone's id, or `water`.
    pub ground: String,
    /// `[x0, y0, x1, y1]` in the picture, both ends in.
    pub rect: [i32; 4],
}

/// A contact sheet: the picture and what is where in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub canvas: Canvas,
    pub cells: Vec<Cell>,
    /// The side's colour the frames are tinted with.
    pub tint: Rgb,
}

/// Why a sheet could not be drawn; `bad_request` when the command line is
/// at fault (an id nothing has) rather than the game's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetError {
    pub bad_request: bool,
    pub message: String,
}

fn refused(message: String) -> SheetError {
    SheetError {
        bad_request: true,
        message,
    }
}

fn item(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, item)| item)
}

/// The grounds of a game, by zone id, and the water last.
pub fn grounds(regs: &Registries) -> Vec<(String, Rgb)> {
    let mut out: Vec<(String, Rgb)> = regs
        .zones
        .iter()
        .map(|(_, z)| (z.id.as_str().to_string(), z.colour.0))
        .collect();
    out.sort();
    out.push(("water".to_string(), WATER));
    out
}

/// The ground a unit's sheet is drawn over when none is asked for: the
/// game's open ground (the first zone id ending in `:open`), else its
/// first zone.
fn default_ground(grounds: &[(String, Rgb)]) -> (String, Rgb) {
    grounds
        .iter()
        .find(|g| g.0.ends_with(":open"))
        .or(grounds.first())
        .cloned()
        .unwrap_or(("water".to_string(), WATER))
}

fn unit_and_set<'a>(
    regs: &'a Registries,
    id: &str,
) -> Result<(&'a UnitType, &'a SpriteSet), SheetError> {
    let unit = regs
        .units
        .iter()
        .map(|(_, u)| u)
        .find(|u| u.id.as_str() == id)
        .ok_or_else(|| {
            refused(format!(
                "no unit `{id}` (`il_cli describe registry --kind units` lists them)"
            ))
        })?;
    let set = regs
        .sprite_sets
        .iter()
        .map(|(_, s)| s)
        .find(|s| s.id == unit.sprite_set_id)
        .ok_or_else(|| {
            refused(format!(
                "{id} names the sprite set {}, which is not loaded",
                unit.sprite_set_id
            ))
        })?;
    Ok((unit, set))
}

fn read_sheet(game: &Path, set: &SpriteSet) -> Result<Image, SheetError> {
    let file = format!("assets/{}", set.atlas);
    let image = png_io::read_rgba(&game.join(&file)).map_err(|e| SheetError {
        bad_request: false,
        message: format!("{file}: the sheet of {} cannot be read: {e}", set.id),
    })?;
    if (image.width, image.height) != (set.columns * set.frame_w, set.facings * set.frame_h) {
        return Err(SheetError {
            bad_request: false,
            message: format!(
                "{file}: the sheet is {} x {} pixels and {} describes {} x {} (`il_cli assets lint` says more)",
                image.width,
                image.height,
                set.id,
                set.columns * set.frame_w,
                set.facings * set.frame_h
            ),
        });
    }
    Ok(image)
}

/// The sheet as the renderer draws it for a side: tinted where the set's
/// team mask says (T4-044), all of it for a set without a mask or with
/// one that does not read (`il_cli assets lint` says so).
fn read_tinted(game: &Path, set: &SpriteSet, side: Rgb) -> Result<Image, SheetError> {
    let sheet = read_sheet(game, set)?;
    let mask = set
        .mask
        .as_ref()
        .and_then(|m| png_io::read_rgba(&game.join("assets").join(m)).ok())
        .map(|m| m.as_mask());
    Ok(sheet.tinted(mask.as_deref(), side))
}

/// The colour of the first faction (by id) that fields the unit: its
/// primary. White for a unit no faction fields.
fn side_of(regs: &Registries, unit: &UnitType) -> Rgb {
    let mut factions: Vec<_> = regs.factions.iter().map(|(_, f)| f).collect();
    factions.sort_by(|a, b| a.id.cmp(&b.id));
    factions
        .iter()
        .find(|f| f.units.iter().any(|h| regs.units.get(*h).id == unit.id))
        .map_or([255, 255, 255], |f| f.colour_primary.0)
}

/// The states of a set in the order of the sheet's columns.
fn states(set: &SpriteSet) -> Vec<(&str, u32, u32)> {
    let mut out: Vec<(&str, u32, u32)> = set
        .anims
        .iter()
        .map(|(name, a)| (name.as_str(), a.first, a.count))
        .collect();
    out.sort_by_key(|(name, first, _)| {
        (
            *first,
            STATE_ORDER
                .iter()
                .position(|s| s == name)
                .unwrap_or(STATE_ORDER.len()),
        )
    });
    out
}

fn int(v: u32) -> i32 {
    v as i32
}

/// A unit's sprite set, one cell per state and facing: a row per facing, a
/// column per state, each cell that state's frames side by side at twice
/// their size, tinted with the unit's faction's colour, over `ground` (a
/// zone id or `water`; the game's open ground when `None`).
pub fn unit(
    game: &Path,
    regs: &Registries,
    id: &str,
    ground: Option<&str>,
) -> Result<Contact, SheetError> {
    let (unit, set) = unit_and_set(regs, id)?;
    let tint = side_of(regs, unit);
    let sheet = read_tinted(game, set, tint)?;
    let all = grounds(regs);
    let ground = match ground {
        None => default_ground(&all),
        Some(name) => all.iter().find(|g| g.0 == name).cloned().ok_or_else(|| {
            refused(format!(
                "no ground `{name}`: a zone id of the game, or `water` ({})",
                all.iter()
                    .map(|g| g.0.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })?,
    };
    let states = states(set);
    let (fw, fh) = (int(set.frame_w * SCALE), int(set.frame_h * SCALE));
    let label_w = raster::text_width("se", 2) + GAP;
    let head_h = raster::text_height(2) + GAP;
    let frames: u32 = states
        .iter()
        .map(|s| s.2.min(set.columns.saturating_sub(s.1)))
        .sum();
    let width = GAP + label_w + int(frames) * fw + int(states.len() as u32) * GAP;
    let height = GAP + head_h + int(set.facings) * (fh + GAP);
    let mut canvas = Canvas::new(width.max(1) as u32, height.max(1) as u32, PAPER);
    let mut cells = Vec::new();
    let mut x = GAP + label_w;
    for (state, first, count) in &states {
        let count = (*count).min(set.columns.saturating_sub(*first));
        canvas.text(x, GAP, state, INK, 2);
        for row in 0..set.facings {
            let facing = if set.facings == 1 {
                "-"
            } else {
                FACINGS.get(row as usize).copied().unwrap_or("-")
            };
            let y = GAP + head_h + int(row) * (fh + GAP);
            if x == GAP + label_w {
                canvas.text(GAP, y + fh / 2 - raster::text_height(2) / 2, facing, INK, 2);
            }
            let w = int(count) * fw;
            canvas.fill_rect(x, y, x + w, y + fh, ground.1);
            for n in 0..count {
                let frame = sheet.part(
                    (first + n) * set.frame_w,
                    row * set.frame_h,
                    set.frame_w,
                    set.frame_h,
                );
                frame.draw(&mut canvas, x + int(n) * fw, y, SCALE, WHITE);
            }
            cells.push(Cell {
                unit: unit.id.as_str().to_string(),
                set: set.id.as_str().to_string(),
                state: (*state).to_string(),
                facing,
                frames: count,
                ground: ground.0.clone(),
                rect: [x, y, x + w - 1, y + fh - 1],
            });
        }
        x += int(count) * fw + GAP;
    }
    Ok(Contact {
        canvas,
        cells,
        tint,
    })
}

/// A faction's roster: every unit side by side, the south-east idle frame
/// at twice its size in the faction's colour, one row per ground of the
/// game, so that what the contrast lint measures is there to be seen.
pub fn faction(game: &Path, regs: &Registries, id: &str) -> Result<Contact, SheetError> {
    let faction = regs
        .factions
        .iter()
        .map(|(_, f)| f)
        .find(|f| f.id.as_str() == id)
        .ok_or_else(|| {
            refused(format!(
                "no faction `{id}` (`il_cli describe registry --kind factions` lists them)"
            ))
        })?;
    let mut units: Vec<&UnitType> = faction.units.iter().map(|h| regs.units.get(*h)).collect();
    units.sort_by(|a, b| a.id.cmp(&b.id));
    let tint = faction.colour_primary.0;
    let grounds = grounds(regs);
    let mut portraits = Vec::new();
    for u in &units {
        let (_, set) = unit_and_set(regs, u.id.as_str())?;
        let sheet = read_tinted(game, set, tint)?;
        let col = set
            .anims
            .get("idle")
            .map_or(0, |a| a.first)
            .min(set.columns.saturating_sub(1));
        let row = if set.facings == 8 { PORTRAIT_ROW } else { 0 };
        let frame = sheet.part(
            col * set.frame_w,
            row * set.frame_h,
            set.frame_w,
            set.frame_h,
        );
        portraits.push((*u, set, frame));
    }
    let label_w = grounds
        .iter()
        .map(|g| raster::text_width(item(&g.0), 1))
        .max()
        .unwrap_or(0)
        + GAP;
    let head_h = raster::text_height(1) + GAP;
    let cell_h = portraits
        .iter()
        .map(|p| int(p.2.height * SCALE))
        .max()
        .unwrap_or(1);
    let width = GAP
        + label_w
        + portraits
            .iter()
            .map(|p| int(p.2.width * SCALE) + GAP)
            .sum::<i32>();
    let height = GAP + head_h + int(grounds.len() as u32) * (cell_h + GAP);
    let mut canvas = Canvas::new(width.max(1) as u32, height.max(1) as u32, PAPER);
    let mut cells = Vec::new();
    for (g, (ground, colour)) in grounds.iter().enumerate() {
        let y = GAP + head_h + int(g as u32) * (cell_h + GAP);
        canvas.text(
            GAP,
            y + cell_h / 2 - raster::text_height(1) / 2,
            item(ground),
            INK,
            1,
        );
        let mut x = GAP + label_w;
        for (u, set, frame) in &portraits {
            let (w, h) = (int(frame.width * SCALE), int(frame.height * SCALE));
            if g == 0 {
                canvas.text(x, GAP, item(u.id.as_str()), INK, 1);
            }
            canvas.fill_rect(x, y, x + w, y + h, *colour);
            frame.draw(&mut canvas, x, y, SCALE, WHITE);
            cells.push(Cell {
                unit: u.id.as_str().to_string(),
                set: set.id.as_str().to_string(),
                state: "idle".to_string(),
                facing: if set.facings == 8 {
                    FACINGS[PORTRAIT_ROW as usize]
                } else {
                    "-"
                },
                frames: 1,
                ground: ground.clone(),
                rect: [x, y, x + w - 1, y + h - 1],
            });
            x += w + GAP;
        }
    }
    Ok(Contact {
        canvas,
        cells,
        tint,
    })
}
