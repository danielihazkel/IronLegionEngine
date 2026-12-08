//! `il_cli plot` (T4-013, Agent Interface Spec §5, TDD §19, REQ-AGT-012):
//! a schematic picture of a battle from above, drawn on the CPU.
//!
//! The map's zones in their flat colours with the rivers, the height as
//! shading, every regiment as the rectangle of its formation in its side's
//! colour with a facing tick and its id, the soldiers that are routing as
//! dots, and on request a regiment's path and one player's fog. `--strip K`
//! lays K moments side by side. Beside the PNG a sidecar
//! (`docs/schemas/plot.schema.json`) says where each regiment stands and
//! which pixels it was given: that is what a test, or an agent, reads.
//!
//! The picture is made with integers ([`crate::raster`]): a position is
//! taken to the millimetre and an angle to 1/1024 of a turn, and from there
//! no float is used, so one state gives the same bytes on every platform.
//! No GPU crate is linked.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use il_core::{Angle, PlayerId, RegimentId, S, Scalar, StateHash, V2};
use il_data::Registries;
use il_sim_battle::components::{MoraleState, SoldierState};
use il_sim_battle::formation::layout;
use il_sim_battle::{BattleFrame, FrameStatics, LoadedMap, NoopObserver, RegimentRow};
use serde_json::{Value, json};

use crate::autoresolve::AiPlayers;
use crate::observe::{Detail, View, frame_detail, observe, phase_name};
use crate::output::{bad_argument, display_path};
use crate::raster::{self, Canvas, Px, Rgb};

/// The version of the sidecar's shape.
pub const SIDECAR_VERSION: u32 = 1;
/// The narrowest and widest frame, in pixels.
pub const WIDTH_RANGE: std::ops::RangeInclusive<u32> = 64..=4096;
/// The most frames of a strip.
pub const STRIP_CAP: u32 = 16;
/// Pixels between two frames of a strip.
const GAP: u32 = 4;

const GRASS: Rgb = [112, 140, 84];
const WATER: Rgb = il_assets::lint::WATER;
const INK: Rgb = [24, 24, 24];
const PAPER: Rgb = [244, 244, 236];
const GHOST: Rgb = [150, 150, 150];
const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
/// A side's colour by its index; the palette repeats after eight sides.
pub const SIDE_COLOURS: [Rgb; 8] = [
    [40, 90, 210],
    [208, 52, 44],
    [226, 170, 30],
    [136, 60, 170],
    [30, 150, 140],
    [220, 110, 30],
    [90, 90, 90],
    [200, 90, 160],
];

/// Options of `il_cli plot`.
pub struct PlotOptions {
    pub scenario: PathBuf,
    /// The tick of the picture, or of a strip's last frame.
    pub at_tick: u32,
    /// The PNG; the sidecar is the same path with the extension `json`.
    pub out: PathBuf,
    /// A frame's width in pixels; its height follows the map's shape.
    pub width: u32,
    /// Frames side by side, at equal steps of ticks up to `at_tick`.
    pub strip: u32,
    /// Regiments whose paths are drawn.
    pub paths: Vec<u32>,
    /// Draw what this player's sides see, and shade what they do not.
    pub fog: Option<u8>,
    /// The players the engine AI takes at tick 1.
    pub ai: AiPlayers,
    pub threads: usize,
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
}

/// What a plot came to.
pub struct Plotted {
    pub image: PathBuf,
    pub sidecar: PathBuf,
    pub width: u32,
    pub height: u32,
    /// Each frame's tick and state hash.
    pub frames: Vec<(u32, StateHash)>,
    /// [`checksum`] of the PNG's bytes.
    pub checksum: String,
    /// The battle ended before the last frame's tick.
    pub ended: bool,
}

/// How a frame is drawn.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub paths: Vec<RegimentId>,
    pub fog: Option<PlayerId>,
}

/// One drawn frame: its pixels and, per regiment, the sidecar's row with
/// pixel positions inside the frame.
pub struct Picture {
    pub canvas: Canvas,
    pub regiments: Vec<Value>,
}

/// A value of the sim to the millimetre.
pub(crate) fn mm(v: S) -> i64 {
    i64::from((v * S::from_i32(1000) + S::HALF).floor_i32())
}

/// Millimetres as a value of the sim (a map is far smaller than `i32`).
fn metres(mm: i64) -> S {
    S::from_i32(mm as i32) / S::from_i32(1000)
}

/// An angle in 1/1024 of a turn.
fn turn(angle: Angle<S>) -> i32 {
    (angle.radians() * S::from_i32(raster::TURN) / S::TAU + S::HALF).floor_i32()
}

/// The map's rectangle on a frame: millimetres of the world to pixels and
/// back. North (`+y`) is up, as on the screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scale {
    pub(crate) map_w: i64,
    pub(crate) map_h: i64,
    pub(crate) width: i64,
    pub(crate) height: i64,
}

impl Scale {
    fn of(frame: &BattleFrame, width: u32) -> Self {
        Self::of_map(frame.map(), width)
    }

    /// The scale of a map drawn `width` pixels wide.
    pub(crate) fn of_map(map: &LoadedMap, width: u32) -> Self {
        let (map_w, map_h) = (mm(map.width).max(1), mm(map.height).max(1));
        let width = i64::from(width.max(1));
        Self {
            map_w,
            map_h,
            width,
            height: (width * map_h / map_w).max(1),
        }
    }

    /// The pixel a world point (in millimetres) falls in.
    pub(crate) fn pixel(&self, (x, y): (i64, i64)) -> Px {
        (
            (x * self.width).div_euclid(self.map_w) as i32,
            ((self.map_h - y) * self.height).div_euclid(self.map_h) as i32,
        )
    }

    /// The world point (in millimetres) at the centre of a pixel.
    fn world(&self, px: i32, py: i32) -> (i64, i64) {
        (
            (2 * i64::from(px) + 1) * self.map_w / (2 * self.width),
            self.map_h - (2 * i64::from(py) + 1) * self.map_h / (2 * self.height),
        )
    }

    /// A length in pixels as millimetres of the world.
    fn length(&self, pixels: i64) -> i64 {
        pixels * self.map_w / self.width
    }
}

/// The ground of a battle's map at `width` pixels: each zone in its
/// colour, the rivers, and the height as shading (lighter above the map's
/// mean height, darker below). The same for every frame of a battle.
pub fn terrain(frame: &BattleFrame, width: u32) -> Canvas {
    terrain_of(frame.map(), frame.regs(), width)
}

/// The ground of `map` at `width` pixels, as [`terrain`] draws a battle's:
/// what `il_cli map plot` draws a map with before any battle is on it
/// (T4-043).
pub fn terrain_of(map: &LoadedMap, regs: &Registries, width: u32) -> Canvas {
    let scale = Scale::of_map(map, width);
    let mut canvas = Canvas::new(scale.width as u32, scale.height as u32, GRASS);
    for py in 0..scale.height as i32 {
        for px in 0..scale.width as i32 {
            let (x, y) = scale.world(px, py);
            let p = V2::new(metres(x), metres(y));
            let colour = if map.river_at(p) {
                WATER
            } else {
                map.zone_at(p)
                    .map_or(GRASS, |zone| regs.zones.get(zone).colour.0)
            };
            canvas.set(px, py, colour);
            // 60 mm of height a step of shade, full at about 6.5 m.
            let above = mm(map.height_at(p) - map.mean_height);
            let alpha = (above.abs() / 60).min(110) as u8;
            if alpha > 0 {
                canvas.blend(px, py, if above > 0 { WHITE } else { BLACK }, alpha);
            }
        }
    }
    canvas
}

/// The corners of a regiment's formation, in pixels: front left, front
/// right, back right, back left. The anchor is the middle of the front
/// rank; a slot takes one spacing, so the rectangle reaches half a rank
/// before the anchor.
fn rectangle(frame: &BattleFrame, row: &RegimentRow, scale: Scale) -> [Px; 4] {
    let template = frame.regs().formations.get(row.formation);
    let (file, rank) = layout::spacing(template, row.radius);
    let half_width = mm(file) * i64::from(row.files.max(1)) / 2;
    let front = mm(rank) / 2;
    let back = mm(rank) * i64::from(row.ranks.max(1)) - front;
    [
        offset(row, scale, front, -half_width),
        offset(row, scale, front, half_width),
        offset(row, scale, -back, half_width),
        offset(row, scale, -back, -half_width),
    ]
}

/// The pixel `along` millimetres ahead of a regiment's anchor and `across`
/// to its right.
fn offset(row: &RegimentRow, scale: Scale, along: i64, across: i64) -> Px {
    let (sin, cos) = raster::sin_cos(turn(row.anchor_facing));
    let (sin, cos, unit) = (i64::from(sin), i64::from(cos), i64::from(raster::UNIT));
    // Forward is (cos, sin); right of it, with north up, is (sin, -cos).
    let x = mm(row.anchor_pos.x) + (along * cos + across * sin).div_euclid(unit);
    let y = mm(row.anchor_pos.y) + (along * sin - across * cos).div_euclid(unit);
    scale.pixel((x, y))
}

pub(crate) fn point(scale: Scale, p: V2) -> Px {
    scale.pixel((mm(p.x), mm(p.y)))
}

/// The sides a player has in the setup. The setup's owner, not the side's
/// owner at the frame's tick: a side handed to the engine AI (`--ai`) is
/// still that player's to look through.
fn sides_of(frame: &BattleFrame, player: PlayerId) -> Vec<u8> {
    let owners: Vec<PlayerId> = match frame.setup() {
        Some(setup) => setup.sides.iter().map(|s| s.player).collect(),
        None => frame.sides().iter().map(|s| s.player).collect(),
    };
    owners
        .iter()
        .enumerate()
        .filter(|(_, owner)| **owner == player)
        .map(|(side, _)| side as u8)
        .collect()
}

pub(crate) fn side_colour(side: u8) -> Rgb {
    SIDE_COLOURS[usize::from(side) % SIDE_COLOURS.len()]
}

fn darker(c: Rgb) -> Rgb {
    [c[0] / 2, c[1] / 2, c[2] / 2]
}

/// The pixel bounds of a set of pixels: `[x0, y0, x1, y1]`, both ends in.
pub(crate) fn bounds(points: &[Px]) -> Option<[i32; 4]> {
    let first = points.first()?;
    let mut b = [first.0, first.1, first.0, first.1];
    for p in points {
        b = [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)];
    }
    Some(b)
}

/// Draws one frame over `ground` (see [`terrain`]). `frame` should have
/// been captured with the debug view's detail, or no path is drawn; `hash`
/// is the state hash of its tick.
pub fn draw(frame: &BattleFrame, hash: StateHash, look: &Look, ground: &Canvas) -> Picture {
    let scale = Scale::of(frame, ground.width());
    let mut canvas = ground.clone();
    let own: Option<Vec<u8>> = look.fog.map(|player| sides_of(frame, player));
    let rows: Vec<RegimentRow> = frame.regiments().collect();

    // What the player's sides do not see is shaded: everything farther
    // than its sight radius from each of their regiments in the field.
    if let Some(own) = &own {
        let eyes: Vec<(i64, i64, i64)> = rows
            .iter()
            .filter(|r| own.contains(&r.side) && r.soldier_count > 0)
            .map(|r| {
                let radius = mm(frame.los_radius(r.id));
                (mm(r.anchor_pos.x), mm(r.anchor_pos.y), radius * radius)
            })
            .collect();
        for py in 0..scale.height as i32 {
            for px in 0..scale.width as i32 {
                let (x, y) = scale.world(px, py);
                let seen = eyes
                    .iter()
                    .any(|(ex, ey, r2)| (x - ex) * (x - ex) + (y - ey) * (y - ey) <= *r2);
                if !seen {
                    canvas.blend(px, py, BLACK, 96);
                }
            }
        }
    }

    // The values a reader compares with `inspect`'s: the debug view's own.
    let observed = observe(frame, hash, View::Debug, Detail::Regiments, 0);
    let observed = observed["regiments"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    for id in &look.paths {
        let (Some(row), Some(path)) = (frame.regiment(*id), frame.path(*id)) else {
            continue;
        };
        // Under a fog, the path of a regiment the viewer does not see now
        // is not the viewer's to know.
        let hidden = own.as_ref().is_some_and(|own| {
            !own.contains(&row.side) && !own.iter().any(|side| frame.visible(*side, row.id))
        });
        if hidden || row.soldier_count == 0 {
            continue;
        }
        let colour = darker(side_colour(row.side));
        let mut from = point(scale, row.anchor_pos);
        for waypoint in path.waypoints.iter().skip(usize::from(path.next)) {
            let to = point(scale, waypoint.p);
            canvas.line(from, to, colour);
            canvas.disc(to, 1, colour);
            from = to;
        }
    }

    let mut regiments = Vec::with_capacity(rows.len());
    let mut labels = Vec::new();
    for row in &rows {
        let colour = side_colour(row.side);
        let routing = matches!(
            row.morale_state,
            MoraleState::Routing | MoraleState::Shattered
        );
        // Under a fog, an enemy is drawn as its viewer knows it.
        let (visible, memory) = match &own {
            Some(own) if !own.contains(&row.side) => (
                own.iter().any(|side| frame.visible(*side, row.id)),
                own.iter()
                    .filter_map(|side| frame.seen(*side, row.id))
                    .max_by_key(|seen| seen.tick),
            ),
            _ => (true, None),
        };
        let mut corners = None;
        let (drawn, pixels): (&str, Vec<Px>) = if row.soldier_count == 0 {
            ("none", Vec::new())
        } else if !visible {
            match memory {
                Some(seen) => {
                    let (x, y) = point(scale, seen.pos);
                    let diamond = [(x, y - 4), (x + 4, y), (x, y + 4), (x - 4, y)];
                    canvas.outline(&diamond, GHOST);
                    ("mark", diamond.to_vec())
                }
                None => ("none", Vec::new()),
            }
        } else if routing {
            let dots: Vec<Px> = frame
                .soldiers_unordered()
                .filter(|s| s.regiment == row.id && s.state != SoldierState::Dead)
                .map(|s| point(scale, s.pos))
                .collect();
            for dot in &dots {
                canvas.set(dot.0, dot.1, colour);
            }
            ("dots", dots)
        } else {
            let quad = rectangle(frame, row, scale);
            canvas.fill_convex(&quad, colour);
            canvas.outline(&quad, darker(colour));
            // The facing tick: six pixels ahead of the middle of the front.
            let front = offset(row, scale, 0, 0);
            let ahead = offset(row, scale, scale.length(6), 0);
            canvas.line(front, ahead, INK);
            corners = Some(quad);
            ("rect", quad.to_vec())
        };
        let frame_bounds = bounds(&pixels);
        if let (Some(b), true) = (frame_bounds, drawn == "rect" || drawn == "dots") {
            // The id goes behind the regiment, clear of its facing tick: a
            // regiment that faces up the picture is labelled below.
            let faces_up = raster::sin_cos(turn(row.anchor_facing)).0 > 0;
            labels.push((row.id.0, b, faces_up));
        }
        let seen_row = observed.iter().find(|o| o["id"] == row.id.0);
        let field = |name: &str| seen_row.map_or(Value::Null, |o| o[name].clone());
        regiments.push(json!({
            "id": row.id.0,
            "side": row.side,
            "pos": field("pos"),
            "facing": field("facing"),
            "strength": row.soldier_count,
            "drawn": drawn,
            "colour": colour,
            "corners": corners.map(|quad| quad.map(|p| [p.0, p.1])),
            "bounds": frame_bounds,
        }));
    }

    // Soldiers that run, of regiments still drawn as formed.
    for soldier in frame.soldiers_unordered() {
        if soldier.state != SoldierState::Routing {
            continue;
        }
        let Some(row) = frame.regiment(soldier.regiment) else {
            continue;
        };
        let hidden = own.as_ref().is_some_and(|own| {
            !own.contains(&row.side) && !own.iter().any(|side| frame.visible(*side, row.id))
        });
        if !hidden {
            let p = point(scale, soldier.pos);
            canvas.set(p.0, p.1, darker(side_colour(row.side)));
        }
    }

    // Each side's general: a ringed disc.
    for (side, _) in frame.sides().iter().enumerate() {
        let side = side as u8;
        let hidden = own.as_ref().is_some_and(|own| !own.contains(&side));
        if let (Some(general), false) = (frame.general(side), hidden) {
            let p = point(scale, general.pos);
            canvas.disc(p, 3, WHITE);
            canvas.disc(p, 2, side_colour(side));
        }
    }

    // The ids last, each on a plate, so nothing covers them.
    for (id, b, below) in labels {
        let text = id.to_string();
        let (w, h) = (raster::text_width(&text, 1), raster::text_height(1));
        let x = (b[0] + b[2]) / 2 - w / 2;
        let y = if below { b[3] + 4 } else { b[1] - h - 3 };
        canvas.fill_rect(x - 1, y - 1, x + w + 1, y + h + 1, PAPER);
        canvas.text(x, y, &text, INK, 1);
    }
    // The tick, top left.
    let text = frame.tick().0.to_string();
    let (w, h) = (raster::text_width(&text, 2), raster::text_height(2));
    canvas.fill_rect(2, 2, 6 + w, 6 + h, PAPER);
    canvas.text(4, 4, &text, INK, 2);

    Picture { canvas, regiments }
}

/// FNV-1a, 64 bits, as sixteen hex digits: the checksum of a picture's
/// bytes that a test compares across platforms.
pub fn checksum(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The ticks of a strip's frames: `strip` equal steps ending at `at`.
pub fn frame_ticks(at: u32, strip: u32) -> anyhow::Result<Vec<u32>> {
    if !(1..=STRIP_CAP).contains(&strip) {
        return Err(bad_argument(format!(
            "--strip takes a number of frames from 1 to {STRIP_CAP}"
        )));
    }
    if strip > 1 && at < strip {
        return Err(bad_argument(format!(
            "--strip {strip} needs --at-tick of at least {strip}: each frame is a later tick"
        )));
    }
    Ok((1..=u64::from(strip))
        .map(|i| (u64::from(at) * i / u64::from(strip)) as u32)
        .collect())
}

/// Steps the scenario to each frame's tick, draws it, and writes the PNG
/// and its sidecar. A battle that ends on the way is drawn where it ended.
pub fn plot(opts: &PlotOptions, out: &mut dyn Write) -> anyhow::Result<Plotted> {
    if !WIDTH_RANGE.contains(&opts.width) {
        return Err(bad_argument(format!(
            "--width takes {} to {} pixels",
            WIDTH_RANGE.start(),
            WIDTH_RANGE.end()
        )));
    }
    let ticks = frame_ticks(opts.at_tick, opts.strip)?;
    let regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let (mut core, _) = crate::inspect::open(&opts.scenario, regs.clone(), opts.threads, &opts.ai)?;
    let known = core.world.view().regiment_count();
    for id in &opts.paths {
        if core.world.view().regiment(RegimentId(*id)).is_none() {
            return Err(bad_argument(format!(
                "--path {id}: the battle has no such regiment (it has {known}, numbered from 0)"
            )));
        }
    }
    let look = Look {
        paths: opts.paths.iter().map(|id| RegimentId(*id)).collect(),
        fog: opts.fog.map(PlayerId),
    };

    let statics = Arc::new(FrameStatics::of(&core.world));
    let mut frame = BattleFrame::new(regs, statics.clone());
    let detail = frame_detail(View::Debug);
    frame.capture_into(&core.world.view(), &statics, detail);
    if let Some(player) = look.fog.filter(|p| sides_of(&frame, *p).is_empty()) {
        return Err(bad_argument(format!(
            "--fog {}: no side of the setup belongs to that player",
            player.0
        )));
    }
    let ground = terrain(&frame, opts.width);
    let (frame_w, frame_h) = (ground.width(), ground.height());
    let count = ticks.len() as u32;
    let width = frame_w * count + GAP * (count - 1);
    let mut image = Canvas::new(width, frame_h, INK);
    let mut frames = Vec::new();
    let mut drawn = Vec::new();
    for (i, tick) in ticks.iter().enumerate() {
        while core.world.tick().0 < *tick && !core.ended() {
            core.step(&mut NoopObserver);
        }
        let hash = core.world.hash();
        frame.capture_into(&core.world.view(), &statics, detail);
        let picture = draw(&frame, hash, &look, &ground);
        let origin = (i as u32 * (frame_w + GAP)) as i32;
        image.blit(&picture.canvas, origin, 0);
        // The sidecar's pixels are the image's, not the frame's.
        let mut regiments = picture.regiments;
        for regiment in &mut regiments {
            if let Some(corners) = regiment["corners"].as_array_mut() {
                for corner in corners {
                    corner[0] = json!(corner[0].as_i64().unwrap_or(0) + i64::from(origin));
                }
            }
            if let Some(b) = regiment["bounds"].as_array_mut() {
                for k in [0, 2] {
                    b[k] = json!(b[k].as_i64().unwrap_or(0) + i64::from(origin));
                }
            }
        }
        drawn.push(json!({
            "tick": frame.tick().0,
            "hash": hash.to_string(),
            "phase": phase_name(frame.phase()),
            "origin": [origin, 0],
            "regiments": regiments,
        }));
        frames.push((frame.tick().0, hash));
    }
    let ended = core.ended() && core.world.tick().0 < opts.at_tick;

    let png = crate::genart::encode_png(image.rgba(), image.width(), image.height())?;
    let sum = checksum(&png);
    if let Some(dir) = opts.out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("creating the folder {}", dir.display()))?;
    }
    std::fs::write(&opts.out, &png).with_context(|| format!("writing {}", opts.out.display()))?;
    let map = frame.map();
    let sidecar = json!({
        "v": SIDECAR_VERSION,
        "scenario": display_path(&opts.scenario),
        "image": display_path(&opts.out),
        "checksum": sum,
        "width": image.width(),
        "height": image.height(),
        "frame_size": [frame_w, frame_h],
        "map": {
            "id": map.id.as_str(),
            "size": [map.width, map.height],
        },
        "fog": opts.fog,
        "paths": opts.paths,
        "frames": drawn,
    });
    let sidecar_path = opts.out.with_extension("json");
    std::fs::write(
        &sidecar_path,
        format!("{}\n", serde_json::to_string_pretty(&sidecar)?),
    )
    .with_context(|| format!("writing {}", sidecar_path.display()))?;

    for (tick, hash) in &frames {
        writeln!(out, "{tick},{hash}")?;
    }
    if ended {
        writeln!(
            out,
            "the battle ended at tick {}, before tick {}",
            core.world.tick().0,
            opts.at_tick
        )?;
    }
    writeln!(
        out,
        "wrote {} ({} bytes)",
        display_path(&opts.out),
        png.len()
    )?;
    let bytes = std::fs::metadata(&sidecar_path)
        .map(|m| m.len())
        .unwrap_or(0);
    writeln!(out, "wrote {} ({bytes} bytes)", display_path(&sidecar_path))?;
    Ok(Plotted {
        image: opts.out.clone(),
        sidecar: sidecar_path,
        width: image.width(),
        height: image.height(),
        frames,
        checksum: sum,
        ended,
    })
}

/// The report as the envelope's `data`.
pub fn data(opts: &PlotOptions, report: &Plotted) -> Value {
    json!({
        "scenario": display_path(&opts.scenario),
        "image": display_path(&report.image),
        "sidecar": display_path(&report.sidecar),
        "width": report.width,
        "height": report.height,
        "checksum": report.checksum,
        "ended": report.ended,
        "frames": report
            .frames
            .iter()
            .map(|(tick, hash)| json!({ "tick": tick, "hash": hash.to_string() }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_is_equal_steps_that_end_at_the_tick() {
        assert_eq!(frame_ticks(2000, 1).unwrap(), [2000]);
        assert_eq!(frame_ticks(0, 1).unwrap(), [0]);
        assert_eq!(frame_ticks(2000, 4).unwrap(), [500, 1000, 1500, 2000]);
        assert_eq!(frame_ticks(10, 3).unwrap(), [3, 6, 10]);
        assert!(frame_ticks(2, 3).is_err());
        assert!(frame_ticks(100, 0).is_err());
        assert!(frame_ticks(100, STRIP_CAP + 1).is_err());
    }

    #[test]
    fn the_checksum_is_fnv_1a() {
        assert_eq!(checksum(b""), "cbf29ce484222325");
        assert_eq!(checksum(b"a"), "af63dc4c8601ec8c");
        assert_eq!(checksum(b"foobar"), "85944171f73967e8");
    }
}
