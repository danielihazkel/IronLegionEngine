//! Map scripts (T4-043, Agent Interface Spec §8.4, REQ-AGT-032): a battle
//! map as the list of editor operations that make it. [`parse`] reads a
//! script (`docs/schemas/map-script.schema.json`), [`apply`] runs it on a
//! [`MapSession`] with no view, calling for each operation the method the
//! editor's tool calls: a stroke of the brush is `begin_stroke`, a dab per
//! step and `end_stroke`; a river is a click per point and a finish. So a
//! script and a person at the editor make the same map from the same
//! steps, and `il_cli map apply` saves it as the editor's Save does.

use std::path::PathBuf;
use std::sync::Arc;

use glam::Vec2;
use il_data::codes::{self, Code};
use il_data::json5::{FileId, parse_json5};
use il_data::{ContentId, MapEdge, Registries};
use serde::Deserialize;

use crate::brush::{Falloff, HeightOp};
use crate::document::{BlankMap, MapDocument};
use crate::session::{MapSession, MetaDraft, Tool};
use crate::terrain_ops::{self, Ground};
use crate::vector::Feature;

/// The schema a script is held to.
pub const SCHEMA: &str = include_str!("../../../docs/schemas/map-script.schema.json");

/// Why a script was not read or not applied.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ScriptError {
    /// `schema.syntax` (not JSON5), `map.script_invalid` (the schema refuses it) or
    /// `map.script_op` (an operation that cannot be applied).
    pub code: Code,
    /// Where in the script: the line and column of the operation, or of the
    /// syntax error; 0 when the fault has no place.
    pub line: u32,
    pub col: u32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapScript {
    pub map: MapSource,
    #[serde(default)]
    pub header: Option<Vec<String>>,
    pub ops: Vec<Op>,
    /// The line and column of each operation in the script's text.
    #[serde(skip)]
    pub places: Vec<(u32, u32)>,
}

/// The map a script starts from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MapSource {
    New(NewMap),
    Open(ContentId),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewMap {
    pub id: ContentId,
    pub size: [f32; 2],
    #[serde(default = "default_height_cell")]
    pub height_cell: f32,
    #[serde(default)]
    pub base_zone: Option<ContentId>,
}

fn default_height_cell() -> f32 {
    4.0
}

fn one() -> u32 {
    1
}

/// A single click's time, seconds (the editor's).
fn click_dt() -> f32 {
    0.1
}

fn three() -> u32 {
    3
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Raise,
    Lower,
    Smooth,
    Flatten,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fade {
    Linear,
    Smooth,
    Constant,
}

impl Fade {
    fn falloff(this: Option<Fade>) -> Falloff {
        match this {
            Some(Fade::Linear) => Falloff::Linear,
            Some(Fade::Constant) => Falloff::Constant,
            Some(Fade::Smooth) | None => Falloff::Smooth,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeName {
    North,
    South,
    East,
    West,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureKind {
    Wall,
    Gate,
    Tower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiegeKind {
    Ladder,
    Ram,
    Tower,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeatureKind {
    Zone,
    River,
    Deployment,
    Structure,
    SiegePoint,
}

impl FeatureKind {
    fn name(self) -> &'static str {
        match self {
            FeatureKind::Zone => "zone polygon",
            FeatureKind::River => "river",
            FeatureKind::Deployment => "deployment zone",
            FeatureKind::Structure => "structure",
            FeatureKind::SiegePoint => "siege point",
        }
    }
}

/// One vector feature, as the select tool picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureRef {
    pub kind: FeatureKind,
    pub index: usize,
}

impl FeatureRef {
    fn feature(self) -> Feature {
        match self.kind {
            FeatureKind::Zone => Feature::Zone(self.index),
            FeatureKind::River => Feature::River(self.index),
            FeatureKind::Deployment => Feature::Deployment(self.index),
            FeatureKind::Structure => Feature::Structure(self.index),
            FeatureKind::SiegePoint => Feature::SiegePoint(self.index),
        }
    }
}

type Point = [f32; 2];

/// One operation: one use of an editor tool, or one of the three terrain
/// operations only a script has.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Height {
        mode: Mode,
        #[serde(default)]
        falloff: Option<Fade>,
        radius: f32,
        strength: f32,
        from: Point,
        #[serde(default)]
        to: Option<Point>,
        #[serde(default = "one")]
        steps: u32,
        #[serde(default = "click_dt")]
        dt: f32,
    },
    ZonePaint {
        zone: ContentId,
        radius: f32,
        from: Point,
        #[serde(default)]
        to: Option<Point>,
        #[serde(default = "one")]
        steps: u32,
        #[serde(default = "click_dt")]
        dt: f32,
    },
    River {
        width: f32,
        points: Vec<Point>,
    },
    Road {
        zone: ContentId,
        width: f32,
        points: Vec<Point>,
    },
    Polygon {
        zone: ContentId,
        points: Vec<Point>,
    },
    Deployment {
        side: u8,
        points: Vec<Point>,
    },
    Edge {
        side: u8,
        edge: EdgeName,
        on: bool,
    },
    Structure {
        kind: StructureKind,
        side: u8,
        #[serde(default)]
        points: Option<Vec<Point>>,
        #[serde(default)]
        at: Option<Point>,
    },
    SiegePoint {
        kind: SiegeKind,
        at: Point,
        facing: u16,
    },
    Meta {
        #[serde(default)]
        id: Option<ContentId>,
        #[serde(default)]
        name_key: Option<String>,
        #[serde(default)]
        size: Option<[f32; 2]>,
        #[serde(default)]
        tags: Option<Vec<String>>,
        #[serde(default)]
        weather: Option<Vec<String>>,
        #[serde(default)]
        base_zone: Option<ContentId>,
    },
    MoveVertex {
        feature: FeatureRef,
        vertex: usize,
        at: Point,
    },
    InsertVertex {
        feature: FeatureRef,
        vertex: usize,
        at: Point,
    },
    DeleteVertex {
        feature: FeatureRef,
        vertex: usize,
    },
    Delete {
        feature: FeatureRef,
    },
    Hill {
        at: Point,
        radius: f32,
        height: f32,
        #[serde(default)]
        falloff: Option<Fade>,
    },
    Ridge {
        points: Vec<Point>,
        radius: f32,
        height: f32,
        #[serde(default)]
        falloff: Option<Fade>,
    },
    Noise {
        seed: u32,
        amplitude: f32,
        scale: f32,
        #[serde(default = "three")]
        octaves: u32,
        #[serde(default)]
        area: Option<[Point; 2]>,
    },
}

impl Op {
    /// The operation's name in a script.
    pub fn name(&self) -> &'static str {
        match self {
            Op::Height { .. } => "height",
            Op::ZonePaint { .. } => "zone_paint",
            Op::River { .. } => "river",
            Op::Road { .. } => "road",
            Op::Polygon { .. } => "polygon",
            Op::Deployment { .. } => "deployment",
            Op::Edge { .. } => "edge",
            Op::Structure { .. } => "structure",
            Op::SiegePoint { .. } => "siege_point",
            Op::Meta { .. } => "meta",
            Op::MoveVertex { .. } => "move_vertex",
            Op::InsertVertex { .. } => "insert_vertex",
            Op::DeleteVertex { .. } => "delete_vertex",
            Op::Delete { .. } => "delete",
            Op::Hill { .. } => "hill",
            Op::Ridge { .. } => "ridge",
            Op::Noise { .. } => "noise",
        }
    }
}

/// Reads a script's text: JSON5, the schema, then the operations.
pub fn parse(text: &str) -> Result<MapScript, ScriptError> {
    let spanned = parse_json5(text, FileId(0)).map_err(|e| ScriptError {
        code: codes::SYNTAX,
        line: e.span.line,
        col: e.span.col,
        message: e.message,
    })?;
    let value = spanned.to_json();
    let invalid = |message: String| ScriptError {
        code: codes::MAP_SCRIPT_INVALID,
        line: 0,
        col: 0,
        message,
    };
    let problems = il_data::schema::validate_free(SCHEMA, &value);
    if !problems.is_empty() {
        return Err(invalid(problems.join("; ")));
    }
    let mut script: MapScript =
        serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
    script.places = spanned
        .get("ops")
        .and_then(|ops| ops.as_array())
        .map(|ops| ops.iter().map(|o| (o.span.line, o.span.col)).collect())
        .unwrap_or_default();
    Ok(script)
}

/// The zone type a new map's ground takes when the script names none: the
/// game's `open` (the first id ending in `:open`), else its first zone type
/// that is not a crossing.
fn default_base_zone(regs: &Registries) -> Option<ContentId> {
    let mut zones: Vec<&ContentId> = regs.zones.all_ids().collect();
    zones.sort();
    zones
        .iter()
        .find(|z| z.as_str().ends_with(":open"))
        .or_else(|| {
            zones.iter().find(|z| {
                regs.zones
                    .lookup(z)
                    .is_some_and(|h| !regs.zones.get(h).crossing)
            })
        })
        .map(|z| (*z).clone())
}

fn v(p: Point) -> Vec2 {
    Vec2::new(p[0], p[1])
}

/// Applies `script` to the content `regs` (loaded from `mod_roots`, which
/// an opened map's header is read from): the session after the last
/// operation, not yet saved. `source` is how the script is named in a new
/// map's header when the script gives none.
pub fn apply(
    script: &MapScript,
    regs: Arc<Registries>,
    mod_roots: Vec<PathBuf>,
    source: &str,
) -> Result<MapSession, ScriptError> {
    let fault = |message: String| ScriptError {
        code: codes::MAP_SCRIPT_OP,
        line: 0,
        col: 0,
        message,
    };
    let (doc, made) = match &script.map {
        MapSource::New(new) => {
            let base_zone = match &new.base_zone {
                Some(z) => z.clone(),
                None => default_base_zone(&regs)
                    .ok_or_else(|| fault("the loaded content has no zone type".into()))?,
            };
            let blank = BlankMap {
                id: new.id.clone(),
                size: new.size,
                height_cell: new.height_cell,
                base_zone,
            };
            (
                MapDocument::blank(&blank, &regs).map_err(|e| fault(e.to_string()))?,
                true,
            )
        }
        MapSource::Open(id) => (
            MapDocument::from_registry(&regs, id, &mod_roots).map_err(|e| fault(e.to_string()))?,
            false,
        ),
    };
    let mut s =
        MapSession::<()>::open(doc, regs, mod_roots, None).map_err(|e| fault(e.to_string()))?;
    for (k, op) in script.ops.iter().enumerate() {
        s.note = None;
        s.note_is_error = false;
        let outcome = apply_op(&mut s, op).and_then(|()| match (&s.note, s.note_is_error) {
            // What the editor would show in red in its top bar.
            (Some(note), true) => Err(note.clone()),
            _ => Ok(()),
        });
        if let Err(why) = outcome {
            let (line, col) = script.places.get(k).copied().unwrap_or((0, 0));
            return Err(ScriptError {
                code: codes::MAP_SCRIPT_OP,
                line,
                col,
                message: format!("operation {} (`{}`): {why}", k + 1, op.name()),
            });
        }
    }
    match &script.header {
        Some(lines) => s.doc.header = lines.iter().map(|l| format!("// {l}")).collect(),
        None if made => {
            s.doc.header = vec![format!("// Made by `il_cli map apply {source}`.")];
        }
        None => {}
    }
    s.tool = Tool::Select;
    s.selected = None;
    s.refresh_diagnostics();
    Ok(s)
}

/// A stroke of the active brush: without `to`, one dab on `from` (a
/// click); with it, `steps` equal steps and a dab at each end and at every
/// step between, which is what a drag does.
fn stroke(s: &mut MapSession, from: Point, to: Option<Point>, steps: u32, dt: f32) {
    let from = v(from);
    s.begin_stroke(from);
    match to {
        None => s.dab(from, dt),
        Some(to) => {
            let to = v(to);
            for k in 0..=steps {
                s.dab(from + (to - from) * (k as f32 / steps as f32), dt);
            }
        }
    }
    s.end_stroke();
}

fn known_zone(s: &MapSession, zone: &ContentId) -> Result<(), String> {
    match s.regs.zones.lookup(zone) {
        Some(_) => Ok(()),
        None => Err(format!("zone type {zone} is not in the loaded content")),
    }
}

/// The feature a script names, if the map has it.
fn feature(s: &MapSession, f: FeatureRef) -> Result<(Feature, usize), String> {
    let feature = f.feature();
    match s.feature_points(feature) {
        Some(points) => Ok((feature, points.len())),
        None => Err(format!(
            "the map has no {} with index {} at this point of the script",
            f.kind.name(),
            f.index
        )),
    }
}

fn click_all(s: &mut MapSession, points: &[Point]) {
    for p in points {
        s.tool_click(v(*p));
    }
    s.tool_finish();
}

fn apply_op(s: &mut MapSession, op: &Op) -> Result<(), String> {
    // A polyline left unfinished by nothing: every operation starts clean.
    s.draft.clear();
    match op {
        Op::Height {
            mode,
            falloff,
            radius,
            strength,
            from,
            to,
            steps,
            dt,
        } => {
            s.tool = Tool::HeightBrush;
            s.brush.op = match mode {
                Mode::Raise => HeightOp::Raise,
                Mode::Lower => HeightOp::Lower,
                Mode::Smooth => HeightOp::Smooth,
                Mode::Flatten => HeightOp::Flatten,
            };
            s.brush.falloff = Fade::falloff(*falloff);
            s.brush.radius = *radius;
            s.brush.strength = *strength;
            stroke(s, *from, *to, *steps, *dt);
        }
        Op::ZonePaint {
            zone,
            radius,
            from,
            to,
            steps,
            dt,
        } => {
            known_zone(s, zone)?;
            s.tool = Tool::ZoneBrush;
            s.brush.zone = zone.clone();
            s.brush.zone_radius = *radius;
            stroke(s, *from, *to, *steps, *dt);
        }
        Op::River { width, points } => {
            s.tool = Tool::River;
            s.vector.river_width = *width;
            click_all(s, points);
        }
        Op::Road {
            zone,
            width,
            points,
        } => {
            known_zone(s, zone)?;
            let before = s.doc.def.zones.len();
            s.tool = Tool::Road;
            s.vector.road_zone = zone.clone();
            s.vector.road_width = *width;
            click_all(s, points);
            if s.doc.def.zones.len() == before && s.note.is_none() {
                return Err("the line is too short to widen into a road".into());
            }
        }
        Op::Polygon { zone, points } => {
            known_zone(s, zone)?;
            s.tool = Tool::Polygon;
            s.vector.polygon_zone = zone.clone();
            click_all(s, points);
        }
        Op::Deployment { side, points } => {
            s.tool = Tool::Deployment;
            s.vector.side = *side;
            click_all(s, points);
        }
        Op::Edge { side, edge, on } => {
            let edge = match edge {
                EdgeName::North => MapEdge::North,
                EdgeName::South => MapEdge::South,
                EdgeName::East => MapEdge::East,
                EdgeName::West => MapEdge::West,
            };
            let has = s
                .doc
                .def
                .reinforcement_edges
                .iter()
                .any(|e| e.side == *side && e.edge == edge);
            if has != *on {
                s.toggle_edge(*side, edge);
            }
        }
        Op::Structure {
            kind,
            side,
            points,
            at,
        } => {
            s.tool = Tool::Structure;
            s.vector.side = *side;
            match (kind, points, at) {
                (StructureKind::Wall, Some(points), None) if points.len() >= 2 => {
                    s.vector.structure = "wall";
                    click_all(s, points);
                }
                (StructureKind::Wall, _, _) => {
                    return Err("a wall is a line: give `points`, two or more, and no `at`".into());
                }
                (StructureKind::Gate | StructureKind::Tower, None, Some(at)) => {
                    s.vector.structure = if *kind == StructureKind::Gate {
                        "gate"
                    } else {
                        "tower"
                    };
                    s.tool_click(v(*at));
                }
                _ => return Err("a gate or a tower is a place: give `at` and no `points`".into()),
            }
        }
        Op::SiegePoint { kind, at, facing } => {
            s.tool = Tool::SiegePoint;
            s.vector.siege = match kind {
                SiegeKind::Ladder => "ladder",
                SiegeKind::Ram => "ram",
                SiegeKind::Tower => "tower",
            };
            s.place_siege_point(v(*at), f32::from(*facing));
        }
        Op::Meta {
            id,
            name_key,
            size,
            tags,
            weather,
            base_zone,
        } => {
            let mut m = MetaDraft::of(&s.doc);
            if let Some(id) = id {
                m.id = id.as_str().to_string();
            }
            if let Some(name_key) = name_key {
                m.name_key = name_key.clone();
            }
            if let Some(size) = size {
                m.size = *size;
            }
            if let Some(tags) = tags {
                m.tags = tags.join(", ");
            }
            if let Some(weather) = weather {
                m.weather = weather.clone();
            }
            if let Some(zone) = base_zone {
                known_zone(s, zone)?;
                m.base_zone = zone.clone();
            }
            s.meta = m;
            s.apply_meta();
        }
        Op::MoveVertex {
            feature: f,
            vertex,
            at,
        } => {
            let (f, len) = feature(s, *f)?;
            if *vertex >= len {
                return Err(format!(
                    "the feature has {len} corners, not a corner {vertex}"
                ));
            }
            // A drag: one history step around the move.
            s.begin_edit();
            s.move_vertex(f, *vertex, v(*at));
            s.edited();
        }
        Op::InsertVertex {
            feature: f,
            vertex,
            at,
        } => {
            let (f, len) = feature(s, *f)?;
            if *vertex > len {
                return Err(format!(
                    "the feature has {len} corners: a new one goes before corner 0 to {len}"
                ));
            }
            s.insert_vertex(f, *vertex, v(*at));
        }
        Op::DeleteVertex { feature: f, vertex } => {
            let (f, len) = feature(s, *f)?;
            if *vertex >= len {
                return Err(format!(
                    "the feature has {len} corners, not a corner {vertex}"
                ));
            }
            s.delete_vertex(f, *vertex);
        }
        Op::Delete { feature: f } => {
            let (f, _) = feature(s, *f)?;
            s.selected = Some(f);
            s.delete_selected();
        }
        Op::Hill {
            at,
            radius,
            height,
            falloff,
        } => {
            let (at, falloff) = (v(*at), Fade::falloff(*falloff));
            s.edit_heights(|heights, cols, rows, cell| {
                let mut ground = Ground {
                    heights,
                    cols,
                    rows,
                    cell,
                };
                terrain_ops::hill(&mut ground, at, *radius, *height, falloff);
            });
        }
        Op::Ridge {
            points,
            radius,
            height,
            falloff,
        } => {
            let points: Vec<Vec2> = points.iter().map(|p| v(*p)).collect();
            let falloff = Fade::falloff(*falloff);
            s.edit_heights(|heights, cols, rows, cell| {
                let mut ground = Ground {
                    heights,
                    cols,
                    rows,
                    cell,
                };
                terrain_ops::ridge(&mut ground, &points, *radius, *height, falloff);
            });
        }
        Op::Noise {
            seed,
            amplitude,
            scale,
            octaves,
            area,
        } => {
            let area = area.map(|[a, b]| [v(a), v(b)]);
            s.edit_heights(|heights, cols, rows, cell| {
                let mut ground = Ground {
                    heights,
                    cols,
                    rows,
                    cell,
                };
                terrain_ops::noise(&mut ground, *seed, *amplitude, *scale, *octaves, area);
            });
        }
    }
    Ok(())
}
