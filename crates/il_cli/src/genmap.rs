//! `il_cli genmap`: deterministic generated maps (T1-030, T3-024).
//!
//! Writes one map definition (`content/maps/<item>.json5`) and its 16-bit
//! heightmap sidecar (`assets/maps/<item>.hgt`) into a mod root. Everything
//! is a pure function of the preset, the size and the seed, so the committed
//! files can be regenerated bit for bit.
//!
//! [`Preset::TestField`] (the default) is the Phase 1 test map, fixed at
//! 800 × 600 m: a value-noise ground with a hill in the south-east carrying a
//! rock outcrop, a west–east river with an 8 m bridge (the narrowest corridor
//! the 4 m nav grid can represent) and a 30 m ford, a forest, a marsh, a
//! north–south road over the bridge, and one deployment rectangle per side.
//!
//! [`Preset::Plains`] (T3-024) is a flat field with gentle rises at any size
//! (`--size W H`, default 1600 × 1200 m): no river, no zones, one deployment
//! band per side along the south and north edges. `rome:wide_field` is the
//! committed instance for the 20k and 32k runs.

// A generator, not the sim: plain f32 math is fine here.
#![allow(clippy::float_arithmetic)]

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use il_core::{S, Scalar, V2};

use crate::output::bad_argument;
use il_data::{
    ContentId, DeploymentZone, HeightmapRef, MapDef, MapEdge, MapSize, ReinforcementEdge, River,
    ZonePolygon, heightmap_path_for, write_map,
};

/// Size of the test field, the only size [`Preset::TestField`] accepts.
pub const WIDTH: f32 = 800.0;
pub const HEIGHT: f32 = 600.0;
/// Default size of [`Preset::Plains`].
pub const PLAINS_WIDTH: f32 = 1600.0;
pub const PLAINS_HEIGHT: f32 = 1200.0;
pub const HEIGHT_CELL: f32 = 4.0;
/// Metres per raw 16-bit unit.
pub const SCALE: f32 = 0.01;
/// Margin of the plains deployment bands from the map edge and their depth.
const BAND_MARGIN: f32 = 40.0;
const BAND_DEPTH: f32 = 160.0;

/// What the generator draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    TestField,
    Plains,
}

impl Preset {
    /// `test_field` or `plains`.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        match text.trim() {
            "test_field" => Ok(Preset::TestField),
            "plains" => Ok(Preset::Plains),
            other => Err(bad_argument(format!(
                "unknown preset {other:?}; expected test_field or plains"
            ))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Preset::TestField => "test_field",
            Preset::Plains => "plains",
        }
    }

    /// The size the preset takes when none is given.
    pub fn default_size(self) -> [f32; 2] {
        match self {
            Preset::TestField => [WIDTH, HEIGHT],
            Preset::Plains => [PLAINS_WIDTH, PLAINS_HEIGHT],
        }
    }
}

#[derive(Clone, Debug)]
pub struct GenmapOptions {
    /// Mod root; files go under `content/maps/` and `assets/maps/`.
    pub mod_root: PathBuf,
    /// ContentId of the map, e.g. `rome:test_field`.
    pub id: String,
    pub seed: u64,
    pub preset: Preset,
    /// `[w, h]` in metres; `None` takes the preset's default. The test field
    /// accepts only its own size.
    pub size: Option<[f32; 2]>,
}

/// A polygon zone of the generated map.
struct Zone {
    kind: &'static str,
    polygon: &'static [[f32; 2]],
}

const RIVER_WIDTH: f32 = 12.0;
const RIVER: [[f32; 2]; 5] = [
    [0.0, 300.0],
    [200.0, 290.0],
    [400.0, 310.0],
    [600.0, 295.0],
    [800.0, 305.0],
];
/// Centre and radius of the hill.
const HILL: ([f32; 2], f32, f32) = ([600.0, 460.0], 90.0, 22.0);

const ZONES: [Zone; 6] = [
    Zone {
        kind: "rome:forest",
        polygon: &[
            [60.0, 380.0],
            [220.0, 360.0],
            [260.0, 470.0],
            [180.0, 560.0],
            [70.0, 540.0],
        ],
    },
    Zone {
        kind: "rome:marsh",
        polygon: &[
            [620.0, 330.0],
            [760.0, 320.0],
            [780.0, 400.0],
            [660.0, 410.0],
        ],
    },
    Zone {
        kind: "rome:rock",
        polygon: &[
            [560.0, 470.0],
            [640.0, 460.0],
            [660.0, 520.0],
            [590.0, 540.0],
        ],
    },
    // North–south road, 8 m wide, aligned to the 4 m nav grid.
    Zone {
        kind: "rome:road",
        polygon: &[[396.0, 0.0], [404.0, 0.0], [404.0, 600.0], [396.0, 600.0]],
    },
    // Crossings last so they override the road and the river.
    Zone {
        kind: "rome:bridge",
        polygon: &[
            [396.0, 296.0],
            [404.0, 296.0],
            [404.0, 324.0],
            [396.0, 324.0],
        ],
    },
    Zone {
        kind: "rome:ford",
        polygon: &[
            [635.0, 275.0],
            [665.0, 275.0],
            [665.0, 320.0],
            [635.0, 320.0],
        ],
    },
];

const DEPLOYMENT: [(u8, [[f32; 2]; 4]); 2] = [
    (
        0,
        [[40.0, 40.0], [760.0, 40.0], [760.0, 200.0], [40.0, 200.0]],
    ),
    (
        1,
        [[40.0, 400.0], [760.0, 400.0], [760.0, 560.0], [40.0, 560.0]],
    ),
];

/// Integer hash → `[0, 1)`, the lattice values of the noise.
fn lattice(seed: u64, ix: i32, iy: i32) -> f32 {
    let mut h = seed
        ^ (ix as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (iy as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Value noise in `[0, 1]` with lattice spacing `period` metres.
fn value_noise(seed: u64, x: f32, y: f32, period: f32) -> f32 {
    let gx = x / period;
    let gy = y / period;
    let ix = gx.floor() as i32;
    let iy = gy.floor() as i32;
    let fx = smoothstep(gx - ix as f32);
    let fy = smoothstep(gy - iy as f32);
    let v00 = lattice(seed, ix, iy);
    let v10 = lattice(seed, ix + 1, iy);
    let v01 = lattice(seed, ix, iy + 1);
    let v11 = lattice(seed, ix + 1, iy + 1);
    let a = v00 + (v10 - v00) * fx;
    let b = v01 + (v11 - v01) * fx;
    a + (b - a) * fy
}

fn dist_point_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let apx = p[0] - a[0];
    let apy = p[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq > 0.0 {
        ((apx * abx + apy * aby) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = apx - abx * t;
    let dy = apy - aby * t;
    (dx * dx + dy * dy).sqrt()
}

fn dist_to_river(x: f32, y: f32) -> f32 {
    RIVER
        .windows(2)
        .map(|w| dist_point_segment([x, y], w[0], w[1]))
        .fold(f32::INFINITY, f32::min)
}

/// Ground height in metres at `(x, y)`.
pub fn height_at(preset: Preset, seed: u64, x: f32, y: f32) -> f32 {
    match preset {
        Preset::TestField => {
            let rolling =
                4.0 * value_noise(seed, x, y, 160.0) + 2.0 * value_noise(seed ^ 0x55, x, y, 50.0);
            let ([hx, hy], radius, peak) = HILL;
            let d2 = (x - hx) * (x - hx) + (y - hy) * (y - hy);
            let hill = peak * (-d2 / (2.0 * radius * radius)).exp();
            // A valley: the river bed is at zero and the banks rise over 40 m.
            let valley = smoothstep((dist_to_river(x, y) / 40.0).clamp(0.0, 1.0));
            (rolling + hill) * valley
        }
        // Gentle rises: a few metres over a few hundred metres, so slopes
        // barely touch `slope_mult` and every part of the field is level
        // enough for a battle line.
        Preset::Plains => {
            3.0 * value_noise(seed, x, y, 240.0) + 1.0 * value_noise(seed ^ 0x55, x, y, 60.0)
        }
    }
}

/// `(cols, rows)` of the sidecar: `ceil(w / cell) + 1` by `ceil(h / cell) + 1`.
pub fn dims(size: [f32; 2]) -> (u32, u32) {
    (
        (size[0] / HEIGHT_CELL).ceil() as u32 + 1,
        (size[1] / HEIGHT_CELL).ceil() as u32 + 1,
    )
}

/// The raw samples, row-major from `y = 0`.
pub fn samples(preset: Preset, seed: u64, size: [f32; 2]) -> Vec<u16> {
    let (cols, rows) = dims(size);
    let mut out = Vec::with_capacity((cols * rows) as usize);
    for j in 0..rows {
        for i in 0..cols {
            let h = height_at(preset, seed, i as f32 * HEIGHT_CELL, j as f32 * HEIGHT_CELL);
            out.push((h / SCALE).round().clamp(0.0, 65_535.0) as u16);
        }
    }
    out
}

/// A preset's header lines, campaign tags, zones, rivers and deployment.
type PresetParts<'a> = (
    Vec<String>,
    Vec<&'a str>,
    Vec<ZonePolygon>,
    Vec<River>,
    Vec<DeploymentZone>,
);

/// The header comment lines and the definition the preset writes.
fn map_def(
    preset: Preset,
    id: &str,
    item: &str,
    seed: u64,
    size: [f32; 2],
) -> (Vec<String>, MapDef) {
    let [w, h] = size;
    let s = S::from_f32_data;
    let points = |pts: &[[f32; 2]]| -> Vec<V2> {
        pts.iter().map(|[x, y]| V2::from_f32_data(*x, *y)).collect()
    };
    let (header, tags, zones, rivers, deployment): PresetParts<'_> = match preset {
        Preset::TestField => (
            vec![
                format!(
                    "// Generated by `il_cli genmap --id {id} --seed {seed}`; do not edit by hand."
                ),
                "// 800 x 600 m: value-noise ground, a hill with a rock outcrop in the".to_string(),
                "// south-east, a west-east river with an 8 m bridge and a 30 m ford, a"
                    .to_string(),
                "// forest, a marsh, a north-south road, one deployment rectangle per side."
                    .to_string(),
            ],
            vec!["plains", "river"],
            ZONES
                .iter()
                .map(|z| ZonePolygon {
                    type_id: ContentId::new(z.kind).expect("valid zone id"),
                    zone: None,
                    polygon: points(z.polygon),
                })
                .collect(),
            vec![River {
                width: s(RIVER_WIDTH),
                points: points(&RIVER),
            }],
            DEPLOYMENT
                .iter()
                .map(|(side, poly)| DeploymentZone {
                    side: *side,
                    polygon: points(poly),
                })
                .collect(),
        ),
        Preset::Plains => {
            let (m, d) = (BAND_MARGIN, BAND_DEPTH);
            let south = [[m, m], [w - m, m], [w - m, m + d], [m, m + d]];
            let north = [
                [m, h - m - d],
                [w - m, h - m - d],
                [w - m, h - m],
                [m, h - m],
            ];
            (
                vec![
                    format!(
                        "// Generated by `il_cli genmap --preset plains --size {w} {h} --id {id} --seed {seed}`; do not edit by hand."
                    ),
                    format!(
                        "// {w} x {h} m plains (T3-024): value-noise ground with gentle rises, no"
                    ),
                    "// river and no zones; one deployment band per side along the south and"
                        .to_string(),
                    "// north edges.".to_string(),
                ],
                vec!["plains"],
                Vec::new(),
                Vec::new(),
                [(0u8, south), (1u8, north)]
                    .iter()
                    .map(|(side, poly)| DeploymentZone {
                        side: *side,
                        polygon: points(poly),
                    })
                    .collect(),
            )
        }
    };
    let def = MapDef {
        id: ContentId::new(id).expect("checked by the caller"),
        name_key: format!("rome.maps.{item}.name"),
        size: MapSize { w: s(w), h: s(h) },
        campaign_terrain_tags: tags.into_iter().map(str::to_string).collect(),
        weather_allowed: ["clear", "rain", "fog"]
            .into_iter()
            .map(str::to_string)
            .collect(),
        heightmap: HeightmapRef {
            cell: s(HEIGHT_CELL),
            path: heightmap_path_for(item),
            scale: s(SCALE),
            samples: Vec::new(),
        },
        base_zone: ContentId::new("rome:open").expect("valid zone id"),
        base_zone_handle: None,
        zones,
        rivers,
        deployment,
        reinforcement_edges: vec![
            ReinforcementEdge {
                side: 0,
                edge: MapEdge::South,
            },
            ReinforcementEdge {
                side: 1,
                edge: MapEdge::North,
            },
        ],
        structures: Vec::new(),
        siege_points: Vec::new(),
        deprecated: None,
    };
    (header, def)
}

/// The map definition as JSON5 text, through the shared writer (T3-060:
/// `il_data::write_map`, which the map editor uses too).
pub fn map_json5(preset: Preset, id: &str, item: &str, seed: u64, size: [f32; 2]) -> String {
    let (header, def) = map_def(preset, id, item, seed, size);
    write_map(&def, &header)
}

/// The size a run uses: the option, else the preset's default; the test
/// field refuses any other size.
pub fn resolve_size(preset: Preset, size: Option<[f32; 2]>) -> anyhow::Result<[f32; 2]> {
    let size = size.unwrap_or_else(|| preset.default_size());
    if preset == Preset::TestField && size != preset.default_size() {
        return Err(bad_argument(format!(
            "the test_field preset is fixed at {WIDTH} x {HEIGHT} m"
        )));
    }
    if !(size[0] > 0.0 && size[1] > 0.0) {
        return Err(bad_argument(format!(
            "--size must be positive, got {} x {}",
            size[0], size[1]
        )));
    }
    Ok(size)
}

/// Writes the map and its sidecar; prints the two paths.
pub fn generate(opts: &GenmapOptions, out: &mut dyn Write) -> anyhow::Result<()> {
    let item = opts
        .id
        .split_once(':')
        .map(|(_, item)| item)
        .ok_or_else(|| bad_argument(format!("map id {:?} is not <namespace>:<item>", opts.id)))?;
    let size = resolve_size(opts.preset, opts.size)?;
    let content = opts.mod_root.join("content/maps");
    let assets = opts.mod_root.join("assets/maps");
    std::fs::create_dir_all(&content).with_context(|| format!("creating {}", content.display()))?;
    std::fs::create_dir_all(&assets).with_context(|| format!("creating {}", assets.display()))?;

    let hgt: PathBuf = assets.join(format!("{item}.hgt"));
    let bytes: Vec<u8> = samples(opts.preset, opts.seed, size)
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    std::fs::write(&hgt, bytes).with_context(|| format!("writing {}", hgt.display()))?;
    writeln!(out, "{}", display(&hgt))?;

    let json = content.join(format!("{item}.json5"));
    std::fs::write(
        &json,
        map_json5(opts.preset, &opts.id, item, opts.seed, size),
    )
    .with_context(|| format!("writing {}", json.display()))?;
    writeln!(out, "{}", display(&json))?;
    Ok(())
}

fn display(p: &Path) -> String {
    p.display().to_string().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_FIELD: [f32; 2] = [WIDTH, HEIGHT];

    #[test]
    fn heights_are_deterministic_and_bounded() {
        let a = samples(Preset::TestField, 7, TEST_FIELD);
        let b = samples(Preset::TestField, 7, TEST_FIELD);
        assert_eq!(a, b);
        assert_ne!(a, samples(Preset::TestField, 8, TEST_FIELD));
        let (cols, rows) = dims(TEST_FIELD);
        assert_eq!((cols, rows), (201, 151));
        assert_eq!(a.len(), 201 * 151);
        let max = a.iter().copied().max().unwrap();
        assert!(max as f32 * SCALE < 40.0, "peak {max}");
        // The river bed is flat at zero.
        assert_eq!(height_at(Preset::TestField, 7, 400.0, 310.0), 0.0);
        // The hill is the highest point.
        assert!(height_at(Preset::TestField, 7, 600.0, 460.0) > 15.0);
    }

    #[test]
    fn json5_is_a_valid_map_definition() {
        let text = map_json5(
            Preset::TestField,
            "rome:test_field",
            "test_field",
            7,
            TEST_FIELD,
        );
        let v: serde_json::Value = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
            .unwrap()
            .to_json();
        assert_eq!(v["id"], "rome:test_field");
        assert_eq!(v["zones"].as_array().unwrap().len(), ZONES.len());
        assert_eq!(v["deployment"].as_array().unwrap().len(), 2);
        assert_eq!(v["base_zone"], "rome:open");
    }

    /// The preset split (T3-024) must not move the committed test field.
    /// The heights go through `exp`, which the platform's maths library
    /// computes, so the committed bytes are asserted where they were made
    /// (T4-014; `heights_are_deterministic_and_bounded` runs everywhere).
    #[test]
    #[cfg_attr(
        not(windows),
        ignore = "golden recorded on Windows; platform libm (PRD OQ-12)"
    )]
    fn the_committed_test_field_regenerates_byte_for_byte() {
        let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
        // A checkout may carry CRLF (CI's does); the generator writes LF.
        let json = std::fs::read_to_string(game.join("content/maps/test_field.json5"))
            .unwrap()
            .replace("\r\n", "\n");
        assert_eq!(
            map_json5(
                Preset::TestField,
                "rome:test_field",
                "test_field",
                7,
                TEST_FIELD
            ),
            json
        );
        let hgt = std::fs::read(game.join("assets/maps/test_field.hgt")).unwrap();
        let bytes: Vec<u8> = samples(Preset::TestField, 7, TEST_FIELD)
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect();
        assert_eq!(hgt, bytes);
    }

    #[test]
    fn plains_is_flat_sized_and_valid() {
        let size = [1600.0, 1200.0];
        assert_eq!(dims(size), (401, 301));
        let s = samples(Preset::Plains, 20, size);
        assert_eq!(s.len(), 401 * 301);
        let max = s.iter().copied().max().unwrap();
        assert!(max as f32 * SCALE <= 4.0, "peak {max}");
        let text = map_json5(Preset::Plains, "rome:wide_field", "wide_field", 20, size);
        let v: serde_json::Value = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
            .unwrap()
            .to_json();
        assert_eq!(v["size"]["w"], 1600.0);
        assert_eq!(v["size"]["h"], 1200.0);
        assert_eq!(v["campaign_terrain_tags"].as_array().unwrap().len(), 1);
        assert!(v["zones"].as_array().unwrap().is_empty());
        assert!(v["rivers"].as_array().unwrap().is_empty());
        let deployment = v["deployment"].as_array().unwrap();
        assert_eq!(deployment.len(), 2);
        // The north band ends 40 m short of the top edge.
        assert_eq!(deployment[1]["polygon"][2][1], 1160.0);
        assert_eq!(v["reinforcement_edges"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn sizes_resolve_per_preset() {
        assert_eq!(resolve_size(Preset::TestField, None).unwrap(), TEST_FIELD);
        assert!(resolve_size(Preset::TestField, Some([1000.0, 600.0])).is_err());
        assert_eq!(
            resolve_size(Preset::Plains, None).unwrap(),
            [PLAINS_WIDTH, PLAINS_HEIGHT]
        );
        assert_eq!(
            resolve_size(Preset::Plains, Some([400.0, 300.0])).unwrap(),
            [400.0, 300.0]
        );
        assert!(resolve_size(Preset::Plains, Some([0.0, 300.0])).is_err());
        assert_eq!(Preset::parse("plains").unwrap(), Preset::Plains);
        assert!(Preset::parse("hills").is_err());
    }
}
