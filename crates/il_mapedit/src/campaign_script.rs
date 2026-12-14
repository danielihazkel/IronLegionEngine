//! Campaign map scripts (T5-013, Agent Interface Spec §8.8, REQ-AGT-032):
//! a campaign map as the land and a site for each province, and the
//! provinces computed from them.
//!
//! [`parse`] reads a script (`docs/schemas/campaign-map-script.schema.json`)
//! and [`build`] makes the map of Modding SDK §4.15 from it: each province
//! is the land nearer to its points than to any other province's, a
//! neighbour is a province it shares a border with, an edge costs the
//! distance between the two settlements. `il_cli campaign map` writes the
//! result, checks it and draws it.
//!
//! **Exactness.** Every point is put on a grid of 1/100 of a map unit
//! ([`GRID`]) and held as a pair of integers from then on: joining the
//! pieces, the areas, the borders and the overlap test are integer
//! arithmetic and exact. Floats (`f64`) appear in one place, the clipping
//! of a land triangle by the bisectors between sites, and use addition,
//! subtraction, multiplication, division, the square root and exact
//! rounding only, which IEEE 754 fixes. So one script makes one map, the
//! same bytes, on every machine.

use std::collections::{BTreeMap, BTreeSet};

use il_data::codes::{self, Code};
use il_data::json5::{FileId, parse_json5};
use il_data::{CampaignMap, ContentId, Severity};
use serde::Deserialize;
use serde_json::Value;

use crate::script::ScriptError;

/// The schema a campaign map script is held to.
pub const SCHEMA: &str = include_str!("../../../docs/schemas/campaign-map-script.schema.json");

/// Grid steps in a map unit: every point of a made map is a multiple of
/// 1/100 of a map unit.
pub const GRID: i64 = 100;

/// A point on the grid: map units times [`GRID`].
pub type G = (i64, i64);

type P = [f64; 2];

/// What an `edges` entry makes of a pair of provinces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Land,
    RiverCrossing,
    MountainPass,
    Sea,
    /// No edge, though the two share a border: a range without a pass.
    None,
}

impl EdgeKind {
    pub fn name(self) -> &'static str {
        match self {
            EdgeKind::Land => "land",
            EdgeKind::RiverCrossing => "river_crossing",
            EdgeKind::MountainPass => "mountain_pass",
            EdgeKind::Sea => "sea",
            EdgeKind::None => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptMap {
    pub id: ContentId,
    pub size: [f64; 2],
    #[serde(default)]
    pub name_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteSettlement {
    pub tier: u8,
    #[serde(default)]
    pub name_key: Option<String>,
    #[serde(default)]
    pub buildings: Vec<String>,
}

/// A province of a script: its settlement's place and what the geometry
/// cannot know.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub id: String,
    pub at: [f64; 2],
    /// More points of the province: its land is what is nearest to `at`
    /// or to one of these.
    #[serde(default)]
    pub also: Vec<[f64; 2]>,
    pub terrain: String,
    pub settlement: SiteSettlement,
    pub population: u32,
    #[serde(default)]
    pub resources: Vec<Value>,
    #[serde(default)]
    pub name_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeRule {
    pub between: [String; 2],
    #[serde(default)]
    pub kind: Option<EdgeKind>,
    #[serde(default)]
    pub road: Option<bool>,
    #[serde(default)]
    pub cost: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignScript {
    pub map: ScriptMap,
    #[serde(default)]
    pub header: Option<Vec<String>>,
    /// The land: one or more outlines. What lies outside is sea.
    pub land: Vec<Vec<[f64; 2]>>,
    #[serde(default)]
    pub goods: Vec<Value>,
    pub provinces: Vec<Site>,
    #[serde(default)]
    pub edges: Vec<EdgeRule>,
    /// The shortest border, in map units, that makes two provinces
    /// neighbours; 1 % of the map's longer side when absent.
    #[serde(default)]
    pub min_border: Option<f64>,
    /// The start block, as Modding SDK §4.15 has it.
    pub start: Value,
    /// The line and column of each province and of each `edges` entry.
    #[serde(skip)]
    pub province_places: Vec<(u32, u32)>,
    #[serde(skip)]
    pub edge_places: Vec<(u32, u32)>,
}

/// Reads a script's text: JSON5, the schema, then what the schema cannot
/// say (one id a province, edges between provinces that exist).
pub fn parse(text: &str) -> Result<CampaignScript, ScriptError> {
    let spanned = parse_json5(text, FileId(0)).map_err(|e| ScriptError {
        code: codes::SYNTAX,
        line: e.span.line,
        col: e.span.col,
        message: e.message,
    })?;
    let value = spanned.to_json();
    let invalid = |message: String, at: (u32, u32)| ScriptError {
        code: codes::CAMPAIGN_SCRIPT_INVALID,
        line: at.0,
        col: at.1,
        message,
    };
    let problems = il_data::schema::validate_free(SCHEMA, &value);
    if !problems.is_empty() {
        return Err(invalid(problems.join("; "), (0, 0)));
    }
    let mut script: CampaignScript =
        serde_json::from_value(value).map_err(|e| invalid(e.to_string(), (0, 0)))?;
    let places = |key: &str| -> Vec<(u32, u32)> {
        spanned
            .get(key)
            .and_then(|v| v.as_array())
            .map(|items| items.iter().map(|o| (o.span.line, o.span.col)).collect())
            .unwrap_or_default()
    };
    script.province_places = places("provinces");
    script.edge_places = places("edges");
    let place = |places: &[(u32, u32)], i: usize| places.get(i).copied().unwrap_or((0, 0));

    let mut ids = BTreeSet::new();
    for (i, p) in script.provinces.iter().enumerate() {
        if !ids.insert(p.id.as_str()) {
            return Err(invalid(
                format!("provinces[{i}]: two provinces have the id {:?}", p.id),
                place(&script.province_places, i),
            ));
        }
    }
    let mut pairs = BTreeSet::new();
    for (i, e) in script.edges.iter().enumerate() {
        let at = place(&script.edge_places, i);
        for end in &e.between {
            if !ids.contains(end.as_str()) {
                return Err(invalid(
                    format!("edges[{i}]: {end:?} is no province of the script"),
                    at,
                ));
            }
        }
        let [a, b] = &e.between;
        if a == b {
            return Err(invalid(
                format!("edges[{i}]: an edge from {a:?} to itself"),
                at,
            ));
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        if !pairs.insert(pair) {
            return Err(invalid(
                format!("edges[{i}]: the pair {a:?} and {b:?} is named twice"),
                at,
            ));
        }
    }
    Ok(script)
}

/// Something `build` found in a script.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: Code,
    pub severity: Severity,
    /// The field of the script it is about (`provinces[3].at`).
    pub field: String,
    /// Its line and column in the script; 0 when it has no place.
    pub line: u32,
    pub col: u32,
    pub message: String,
}

/// An edge of the province graph, from one province's side.
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    /// Index of the province at the other end.
    pub to: usize,
    pub kind: EdgeKind,
    pub road: bool,
    /// Movement points: map units, whole.
    pub cost: i64,
}

/// A province's outline and what was measured of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub id: String,
    /// The outline, counter-clockwise, on the grid.
    pub ring: Vec<G>,
    /// The settlement.
    pub at: G,
    /// The area's centre.
    pub centre: G,
    /// Square map units, rounded.
    pub area: i64,
    /// Whether an edge of the outline has no province beyond it.
    pub coastal: bool,
    pub neighbours: Vec<Border>,
}

/// The geometry of a campaign map, made from a script or read from a map
/// of the content: what `campaign map plot` draws and its sidecar lists.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Layout {
    /// The map's extent on the grid.
    pub size: G,
    /// The land outlines of a script; empty for a map of the content.
    pub land: Vec<Vec<G>>,
    pub provinces: Vec<Shape>,
    /// Land no province reaches: outlines, each with its area.
    pub loose: Vec<Vec<G>>,
}

/// What a script makes.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub layout: Layout,
    /// The content file's text, when no error stands in the way.
    pub text: Option<String>,
    /// The same document as JSON, for the loader's checks.
    pub document: Option<Value>,
    pub findings: Vec<Finding>,
}

impl Built {
    pub fn errors(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count()
    }
}

// ---------------------------------------------------------------- integers

fn snap(p: P) -> G {
    (
        (p[0] * GRID as f64).round() as i64,
        (p[1] * GRID as f64).round() as i64,
    )
}

fn cross(o: G, a: G, b: G) -> i128 {
    let (ax, ay) = (i128::from(a.0 - o.0), i128::from(a.1 - o.1));
    let (bx, by) = (i128::from(b.0 - o.0), i128::from(b.1 - o.1));
    ax * by - ay * bx
}

/// Twice the signed area of a ring, in grid steps squared: positive when
/// counter-clockwise.
fn area2(ring: &[G]) -> i128 {
    let mut sum = 0i128;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        sum += i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1);
    }
    sum
}

fn between(a: i64, b: i64, x: i64) -> bool {
    a.min(b) <= x && x <= a.max(b)
}

/// Whether `p` lies on the closed segment `a b`.
fn on_segment(a: G, b: G, p: G) -> bool {
    cross(a, b, p) == 0 && between(a.0, b.0, p.0) && between(a.1, b.1, p.1)
}

/// Where a point lies of a ring.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Inside,
    Edge,
    Outside,
}

fn locate(ring: &[G], p: G) -> Side {
    let n = ring.len();
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if on_segment(a, b, p) {
            return Side::Edge;
        }
        if (a.1 <= p.1) != (b.1 <= p.1) {
            // The edge crosses the ray's line: is the crossing east of p?
            let c = cross(a, b, p);
            if (b.1 > a.1) == (c > 0) {
                inside = !inside;
            }
        }
    }
    if inside { Side::Inside } else { Side::Outside }
}

fn sign(x: i128) -> i8 {
    match x {
        0 => 0,
        x if x > 0 => 1,
        _ => -1,
    }
}

/// Whether two segments cross at a point inside both.
fn cross_properly(a: G, b: G, c: G, d: G) -> bool {
    let (o1, o2) = (sign(cross(a, b, c)), sign(cross(a, b, d)));
    let (o3, o4) = (sign(cross(c, d, a)), sign(cross(c, d, b)));
    o1 * o2 < 0 && o3 * o4 < 0
}

/// Whether two segments have a point in common.
fn touch(a: G, b: G, c: G, d: G) -> bool {
    cross_properly(a, b, c, d)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
}

fn bounds(ring: &[G]) -> (G, G) {
    let mut lo = (i64::MAX, i64::MAX);
    let mut hi = (i64::MIN, i64::MIN);
    for p in ring {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    (lo, hi)
}

/// A point two rings both cover, when their insides overlap: a crossing of
/// two edges, or a corner of one, or the middle of one of its edges, inside
/// the other. Rings that share a
/// border, or touch at a corner, do not overlap.
fn overlap_of(a: &[G], b: &[G]) -> Option<G> {
    let ((alo, ahi), (blo, bhi)) = (bounds(a), bounds(b));
    if ahi.0 <= blo.0 || bhi.0 <= alo.0 || ahi.1 <= blo.1 || bhi.1 <= alo.1 {
        return None;
    }
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        for j in 0..b.len() {
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            if cross_properly(p, q, r, s) {
                return Some(p);
            }
        }
    }
    if let Some(p) = a
        .iter()
        .find(|p| locate(b, **p) == Side::Inside)
        .or_else(|| b.iter().find(|p| locate(a, **p) == Side::Inside))
    {
        return Some(*p);
    }
    // Two outlines can overlap with every corner of each on the other's
    // edge (two boxes of one width): then the middle of an edge is inside.
    // Middles are halves of a grid step, so both rings are doubled.
    let twice = |ring: &[G]| -> Vec<G> { ring.iter().map(|p| (2 * p.0, 2 * p.1)).collect() };
    let (a2, b2) = (twice(a), twice(b));
    let middle_inside = |of: &[G], other: &[G]| {
        (0..of.len()).find_map(|i| {
            let (p, q) = (of[i], of[(i + 1) % of.len()]);
            (locate(other, (p.0 + q.0, p.1 + q.1)) == Side::Inside)
                .then_some(((p.0 + q.0) / 2, (p.1 + q.1) / 2))
        })
    };
    middle_inside(a, &b2).or_else(|| middle_inside(b, &a2))
}

fn centre_of(ring: &[G]) -> G {
    let a2 = area2(ring);
    if a2 == 0 {
        return ring.first().copied().unwrap_or((0, 0));
    }
    let (mut cx, mut cy) = (0i128, 0i128);
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let w = i128::from(a.0) * i128::from(b.1) - i128::from(b.0) * i128::from(a.1);
        cx += i128::from(a.0 + b.0) * w;
        cy += i128::from(a.1 + b.1) * w;
    }
    // The centroid is the sums over three times the doubled area.
    let d = 3 * a2;
    (round_div(cx, d) as i64, round_div(cy, d) as i64)
}

/// `n / d` rounded to the nearest whole, halves away from zero.
fn round_div(n: i128, d: i128) -> i128 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    if n >= 0 {
        (2 * n + d) / (2 * d)
    } else {
        -((2 * -n + d) / (2 * d))
    }
}

/// A ring's area in square map units, rounded.
fn units2(a2: i128) -> i64 {
    round_div(a2.abs(), 2 * i128::from(GRID * GRID)) as i64
}

/// A grid coordinate as map units: `12.5` for 1250.
pub fn units(v: i64) -> String {
    let (whole, part) = (v.abs() / GRID, v.abs() % GRID);
    let sign = if v < 0 { "-" } else { "" };
    match part {
        0 => format!("{sign}{whole}"),
        p if p % 10 == 0 => format!("{sign}{whole}.{}", p / 10),
        p => format!("{sign}{whole}.{p:02}"),
    }
}

fn point_text(p: G) -> String {
    format!("[{}, {}]", units(p.0), units(p.1))
}

// ------------------------------------------------------------ triangulation

/// A simple counter-clockwise ring cut into triangles by its ears; `None`
/// when no ear can be found, which a simple ring never comes to.
fn triangulate(ring: &[G]) -> Option<Vec<[G; 3]>> {
    let mut left: Vec<G> = ring.to_vec();
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let mut cut = None;
        for i in 0..n {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            let turn = cross(a, b, c);
            if turn == 0 {
                // A corner on a straight line: no triangle, the corner goes.
                cut = Some((i, None));
                break;
            }
            if turn < 0 {
                continue;
            }
            let ear = left.iter().all(|p| {
                *p == a
                    || *p == b
                    || *p == c
                    || cross(a, b, *p) < 0
                    || cross(b, c, *p) < 0
                    || cross(c, a, *p) < 0
            });
            if ear {
                cut = Some((i, Some([a, b, c])));
                break;
            }
        }
        let (i, triangle) = cut?;
        out.extend(triangle);
        left.remove(i);
    }
    if left.len() == 3 && cross(left[0], left[1], left[2]) > 0 {
        out.push([left[0], left[1], left[2]]);
    }
    Some(out)
}

// ----------------------------------------------------------------- clipping

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The part of a convex polygon nearer to `site` than to `other`, or as
/// near. A crossing is computed from its edge's ends in one fixed order,
/// so the two pieces that meet along a triangle's side get the same point.
fn clip(poly: &[P], site: P, other: P) -> Vec<P> {
    let d = [other[0] - site[0], other[1] - site[1]];
    let k = dot(other, other) - dot(site, site);
    let f = |p: P| 2.0 * dot(p, d) - k;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for (i, u) in poly.iter().enumerate() {
        let v = poly[(i + 1) % poly.len()];
        let (fu, fv) = (f(*u), f(v));
        if fu <= 0.0 {
            out.push(*u);
        }
        if (fu < 0.0 && fv > 0.0) || (fu > 0.0 && fv < 0.0) {
            let swap = (u[0], u[1]) > (v[0], v[1]);
            let (a, b, fa, fb) = if swap {
                (v, *u, fv, fu)
            } else {
                (*u, v, fu, fv)
            };
            let t = fa / (fa - fb);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

// ------------------------------------------------------------------ joining

/// The directed edges left when every edge that runs both ways is taken
/// out: the boundary of the union of the pieces.
fn boundary(pieces: &[Vec<G>]) -> BTreeMap<(G, G), u32> {
    let mut edges: BTreeMap<(G, G), u32> = BTreeMap::new();
    for piece in pieces {
        for (i, a) in piece.iter().enumerate() {
            let b = piece[(i + 1) % piece.len()];
            if *a == b {
                continue;
            }
            match edges.get_mut(&(b, *a)) {
                Some(n) if *n > 1 => *n -= 1,
                Some(_) => {
                    edges.remove(&(b, *a));
                }
                None => *edges.entry((*a, b)).or_insert(0) += 1,
            }
        }
    }
    edges
}

/// How far clockwise `x` lies from `r`, as a number that grows with the
/// angle: 0 for the same direction, up to 4 for a full turn.
fn clockwise(r: G, x: G) -> f64 {
    let (rx, ry, xx, xy) = (r.0 as f64, r.1 as f64, x.0 as f64, x.1 as f64);
    let len = ((rx * rx + ry * ry) * (xx * xx + xy * xy)).sqrt();
    if len == 0.0 {
        return 4.0;
    }
    let cos = (rx * xx + ry * xy) / len;
    let turn = rx * xy - ry * xx;
    // Counter-clockwise from r: 1 - cos over the upper half turn.
    let ccw = if turn >= 0.0 { 1.0 - cos } else { 3.0 + cos };
    if ccw == 0.0 { 0.0 } else { 4.0 - ccw }
}

/// The closed rings a set of boundary edges makes. Where rings touch at a
/// corner, each keeps to its own inside.
fn rings_of(mut edges: BTreeMap<(G, G), u32>) -> Vec<Vec<G>> {
    let mut rings = Vec::new();
    while let Some((&(start, first), _)) = edges.iter().next() {
        let mut ring = vec![start];
        let (mut from, mut at) = (start, first);
        take(&mut edges, (start, first));
        while at != start {
            ring.push(at);
            let back = (from.0 - at.0, from.1 - at.1);
            let next = edges
                .range((at, (i64::MIN, i64::MIN))..=(at, (i64::MAX, i64::MAX)))
                .map(|(&(_, to), _)| to)
                .min_by(|a, b| {
                    let ka = clockwise(back, (a.0 - at.0, a.1 - at.1));
                    let kb = clockwise(back, (b.0 - at.0, b.1 - at.1));
                    ka.total_cmp(&kb).then(a.cmp(b))
                });
            let Some(next) = next else {
                break; // an open chain: cannot be, the edges balance
            };
            take(&mut edges, (at, next));
            from = at;
            at = next;
        }
        rings.push(ring);
    }
    rings
}

fn take(edges: &mut BTreeMap<(G, G), u32>, key: (G, G)) {
    if let Some(n) = edges.get_mut(&key) {
        if *n > 1 {
            *n -= 1;
        } else {
            edges.remove(&key);
        }
    }
}

// ------------------------------------------------------------------- layout

/// Who lies beyond each edge of each ring, and which provinces have an
/// edge with no one beyond it.
fn owners(rings: &[Vec<G>]) -> BTreeMap<(G, G), usize> {
    let mut owner = BTreeMap::new();
    for (i, ring) in rings.iter().enumerate() {
        for (k, a) in ring.iter().enumerate() {
            owner.insert((*a, ring[(k + 1) % ring.len()]), i);
        }
    }
    owner
}

fn length(a: G, b: G) -> f64 {
    let (dx, dy) = ((a.0 - b.0) as f64, (a.1 - b.1) as f64);
    (dx * dx + dy * dy).sqrt()
}

/// The layout of a map of the content: its outlines put on the grid, with
/// the areas, the centres and the coasts measured from them.
pub fn layout_of(map: &CampaignMap) -> Layout {
    let grid =
        |s: il_core::S| (f64::from(f32::from_bits(s.to_bits())) * GRID as f64).round() as i64;
    let point = |v: il_core::V2| (grid(v.x), grid(v.y));
    let mut rings: Vec<Vec<G>> = map
        .provinces
        .iter()
        .map(|p| p.polygon.iter().map(|v| point(*v)).collect())
        .collect();
    for ring in &mut rings {
        if area2(ring) < 0 {
            ring.reverse();
        }
    }
    let owner = owners(&rings);
    let provinces = map
        .provinces
        .iter()
        .zip(&rings)
        .map(|(p, ring)| Shape {
            id: p.id.clone(),
            ring: ring.clone(),
            at: point(p.settlement.at),
            centre: centre_of(ring),
            area: units2(area2(ring)),
            coastal: ring
                .iter()
                .enumerate()
                .any(|(k, a)| !owner.contains_key(&(ring[(k + 1) % ring.len()], *a))),
            neighbours: p
                .neighbours
                .iter()
                .map(|e| Border {
                    to: e.to as usize,
                    kind: match e.kind {
                        il_data::CampaignEdgeKind::Land => EdgeKind::Land,
                        il_data::CampaignEdgeKind::RiverCrossing => EdgeKind::RiverCrossing,
                        il_data::CampaignEdgeKind::MountainPass => EdgeKind::MountainPass,
                        il_data::CampaignEdgeKind::Sea => EdgeKind::Sea,
                    },
                    road: e.road,
                    cost: grid(e.cost) / GRID,
                })
                .collect(),
        })
        .collect();
    Layout {
        size: (grid(map.size.w), grid(map.size.h)),
        land: Vec::new(),
        provinces,
        loose: Vec::new(),
    }
}

/// The pairs of provinces whose outlines overlap, each with a point both
/// cover (`campaign.overlap`).
pub fn overlaps(layout: &Layout) -> Vec<(usize, usize, G)> {
    let mut found = Vec::new();
    for (i, a) in layout.provinces.iter().enumerate() {
        for (j, b) in layout.provinces.iter().enumerate().skip(i + 1) {
            let at = overlap_of(&a.ring, &b.ring).or_else(|| {
                // Two outlines that are one and the same have no corner
                // inside the other: their settlements tell.
                (locate(&b.ring, a.at) == Side::Inside && locate(&a.ring, b.at) == Side::Inside)
                    .then_some(a.at)
            });
            if let Some(at) = at {
                found.push((i, j, at));
            }
        }
    }
    found
}

// -------------------------------------------------------------------- build

struct Finder<'a> {
    script: &'a CampaignScript,
    findings: Vec<Finding>,
}

impl Finder<'_> {
    fn push(
        &mut self,
        code: Code,
        severity: Severity,
        field: String,
        at: (u32, u32),
        message: String,
    ) {
        self.findings.push(Finding {
            code,
            severity,
            field,
            line: at.0,
            col: at.1,
            message,
        });
    }

    fn province(&mut self, code: Code, i: usize, field: &str, message: String) {
        let at = self
            .script
            .province_places
            .get(i)
            .copied()
            .unwrap_or((0, 0));
        self.push(
            code,
            Severity::Error,
            format!("provinces[{i}]{field}"),
            at,
            message,
        );
    }

    fn edge(&mut self, i: usize, message: String) {
        let at = self.script.edge_places.get(i).copied().unwrap_or((0, 0));
        self.push(
            codes::CAMPAIGN_SCRIPT_EDGE,
            Severity::Error,
            format!("edges[{i}]"),
            at,
            message,
        );
    }

    fn land(&mut self, field: String, message: String) {
        self.push(
            codes::CAMPAIGN_SCRIPT_GEOMETRY,
            Severity::Error,
            field,
            (0, 0),
            message,
        );
    }
}

/// The land outlines on the grid, each a simple counter-clockwise ring
/// inside the map; `None` when one is not.
fn land_rings(script: &CampaignScript, size: G, f: &mut Finder<'_>) -> Option<Vec<Vec<G>>> {
    let mut rings = Vec::new();
    for (i, outline) in script.land.iter().enumerate() {
        let mut ring: Vec<G> = Vec::new();
        for p in outline {
            let g = snap(*p);
            if ring.last() != Some(&g) {
                ring.push(g);
            }
        }
        if ring.len() > 1 && ring.first() == ring.last() {
            ring.pop();
        }
        let field = format!("land[{i}]");
        if let Some(p) = ring
            .iter()
            .find(|p| p.0 < 0 || p.1 < 0 || p.0 > size.0 || p.1 > size.1)
        {
            f.land(
                field,
                format!(
                    "the outline leaves the map at {} (the map is {} by {})",
                    point_text(*p),
                    units(size.0),
                    units(size.1)
                ),
            );
            continue;
        }
        if ring.len() < 3 || area2(&ring) == 0 {
            f.land(field, "the outline encloses no area".to_string());
            continue;
        }
        let n = ring.len();
        let mut crossing = None;
        'pairs: for a in 0..n {
            for b in a + 1..n {
                // Neighbouring edges share a corner and nothing else.
                let near = b == a + 1 || (a == 0 && b == n - 1);
                let (p, q, r, s) = (ring[a], ring[(a + 1) % n], ring[b], ring[(b + 1) % n]);
                let bad = if near {
                    let (shared, x, y) = if b == a + 1 { (q, p, s) } else { (p, q, r) };
                    cross(shared, x, y) == 0
                        && (on_segment(shared, x, y) || on_segment(shared, y, x))
                } else {
                    touch(p, q, r, s)
                };
                if bad {
                    crossing = Some((a, b));
                    break 'pairs;
                }
            }
        }
        if let Some((a, b)) = crossing {
            f.land(
                field,
                format!(
                    "the outline crosses or touches itself: the edge from point {a} at {} and the edge from point {b} at {}",
                    point_text(ring[a]),
                    point_text(ring[b])
                ),
            );
            continue;
        }
        if area2(&ring) < 0 {
            ring.reverse();
        }
        rings.push(ring);
    }
    if !f.findings.is_empty() {
        return None;
    }
    for i in 0..rings.len() {
        for j in i + 1..rings.len() {
            if let Some(at) = overlap_of(&rings[i], &rings[j]) {
                f.land(
                    format!("land[{j}]"),
                    format!(
                        "the outline overlaps land[{i}] around {}: draw the two as one outline, or apart",
                        point_text(at)
                    ),
                );
            }
        }
    }
    f.findings.is_empty().then_some(rings)
}

/// Makes the map a script describes. The layout is as far as the script
/// could be followed; the document and its text are there when nothing
/// found is an error.
pub fn build(script: &CampaignScript, source: &str) -> Built {
    let size = snap(script.map.size);
    let mut f = Finder {
        script,
        findings: Vec::new(),
    };
    let mut layout = Layout {
        size,
        ..Layout::default()
    };
    let Some(land) = land_rings(script, size, &mut f) else {
        return Built {
            layout,
            text: None,
            document: None,
            findings: f.findings,
        };
    };
    layout.land = land.clone();
    let land_area2: i128 = land.iter().map(|r| area2(r)).sum();
    let land_corners: BTreeSet<G> = land.iter().flatten().copied().collect();

    // The sites: every point of every province, each point once.
    let mut sites: Vec<(usize, G)> = Vec::new();
    let mut taken: BTreeMap<G, usize> = BTreeMap::new();
    let mut ats: Vec<G> = Vec::new();
    for (i, p) in script.provinces.iter().enumerate() {
        let at = snap(p.at);
        ats.push(at);
        let on_land = land.iter().any(|r| locate(r, at) != Side::Outside);
        if !on_land {
            f.province(
                codes::CAMPAIGN_SITE_OFF_LAND,
                i,
                ".at",
                format!("the site of {:?} at {} is in the sea", p.id, point_text(at)),
            );
        }
        for (k, point) in std::iter::once(&p.at).chain(&p.also).enumerate() {
            let g = snap(*point);
            match taken.get(&g) {
                Some(&other) if other != i && k == 0 => f.province(
                    codes::CAMPAIGN_NO_LAND,
                    i,
                    ".at",
                    format!(
                        "{:?} stands at {}, a point of {:?}: it gets no land",
                        p.id,
                        point_text(g),
                        script.provinces[other].id
                    ),
                ),
                Some(_) => {}
                None => {
                    taken.insert(g, i);
                    sites.push((i, g));
                }
            }
        }
    }

    // Each land triangle, cut among the sites.
    let mut pieces: Vec<Vec<Vec<G>>> = vec![Vec::new(); script.provinces.len()];
    let mut meet: BTreeMap<G, BTreeSet<usize>> = BTreeMap::new();
    for (r, ring) in land.iter().enumerate() {
        let Some(triangles) = triangulate(ring) else {
            f.land(
                format!("land[{r}]"),
                "the outline could not be cut into triangles".to_string(),
            );
            continue;
        };
        for t in &triangles {
            let corners: Vec<P> = t.iter().map(|g| [g.0 as f64, g.1 as f64]).collect();
            for (s, (province, site)) in sites.iter().enumerate() {
                let here = [site.0 as f64, site.1 as f64];
                let mut poly = corners.clone();
                for (o, (_, other)) in sites.iter().enumerate() {
                    if o != s && poly.len() >= 3 {
                        poly = clip(&poly, here, [other.0 as f64, other.1 as f64]);
                    }
                }
                if poly.len() < 3 {
                    continue;
                }
                let mut piece: Vec<G> = Vec::with_capacity(poly.len());
                for p in &poly {
                    let g = (p[0].round() as i64, p[1].round() as i64);
                    if piece.last() != Some(&g) {
                        piece.push(g);
                    }
                }
                if piece.len() > 1 && piece.first() == piece.last() {
                    piece.pop();
                }
                for g in &piece {
                    meet.entry(*g).or_default().insert(s);
                }
                pieces[*province].push(piece);
            }
        }
    }

    // Each province: the ring that holds its settlement.
    let ignore2 = (land_area2 / 1_000_000).max(1);
    let mut rings: Vec<Vec<G>> = Vec::with_capacity(script.provinces.len());
    for (i, p) in script.provinces.iter().enumerate() {
        let all = rings_of(boundary(&pieces[i]));
        let mut outer: Vec<Vec<G>> = Vec::new();
        for ring in all {
            let a2 = area2(&ring);
            if a2 < 0 && -a2 >= ignore2 {
                f.land(
                    format!("provinces[{i}]"),
                    format!(
                        "the land of {:?} would surround other land around {}: an outline is one ring",
                        p.id,
                        point_text(centre_of(&ring))
                    ),
                );
            } else if a2 >= ignore2 {
                outer.push(ring);
            }
        }
        let home = outer
            .iter()
            .position(|r| locate(r, ats[i]) != Side::Outside)
            .or_else(|| {
                // A site in the sea: the largest piece stands for the
                // province, so that the rest can still be drawn.
                (0..outer.len()).max_by_key(|k| (area2(&outer[*k]), usize::MAX - *k))
            });
        let Some(home) = home else {
            if !f.findings.iter().any(|x| {
                x.code == codes::CAMPAIGN_NO_LAND && x.field == format!("provinces[{i}].at")
            }) {
                f.province(
                    codes::CAMPAIGN_NO_LAND,
                    i,
                    "",
                    format!(
                        "{:?} gets no land: every piece of land is nearer to another province's points",
                        p.id
                    ),
                );
            }
            rings.push(Vec::new());
            continue;
        };
        let ring = outer.remove(home);
        for piece in outer {
            let at = script.province_places.get(i).copied().unwrap_or((0, 0));
            f.push(
                codes::CAMPAIGN_UNREACHED_LAND,
                Severity::Warning,
                format!("provinces[{i}]"),
                at,
                format!(
                    "{} square units of land around {} are nearest to {:?} and cut off from its settlement: they belong to no province",
                    units2(area2(&piece)),
                    point_text(centre_of(&piece)),
                    p.id
                ),
            );
            layout.loose.push(piece);
        }
        rings.push(ring);
    }

    // Borders: the edges two rings run along in opposite directions. The
    // land no province reaches is numbered after the provinces, so that an
    // outline's corner between the sea and such a piece is seen as one.
    let count = rings.len();
    let every: Vec<Vec<G>> = rings.iter().chain(&layout.loose).cloned().collect();
    let owner = owners(&every);
    let mut shared: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut coastal = vec![false; rings.len()];
    for (i, ring) in rings.iter().enumerate() {
        for (k, a) in ring.iter().enumerate() {
            let b = ring[(k + 1) % ring.len()];
            match owner.get(&(b, *a)) {
                Some(&j) if i < j && j < count => {
                    *shared.entry((i, j)).or_insert(0.0) += length(*a, b);
                }
                Some(_) => {}
                None => coastal[i] = true,
            }
        }
    }
    let longer = script.map.size[0].max(script.map.size[1]);
    let min_border = script.min_border.unwrap_or(longer / 100.0) * GRID as f64;

    // The graph: a land edge for every border long enough, then the script's
    // own word on each pair it names.
    let index: BTreeMap<&str, usize> = script
        .provinces
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    let distance =
        |i: usize, j: usize| ((length(ats[i], ats[j]) / GRID as f64).round() as i64).max(1);
    let mut graph: BTreeMap<(usize, usize), (EdgeKind, bool, i64)> = shared
        .iter()
        .filter(|(_, len)| **len >= min_border)
        .map(|(&(i, j), _)| ((i, j), (EdgeKind::Land, false, distance(i, j))))
        .collect();
    for (n, rule) in script.edges.iter().enumerate() {
        let (a, b) = (
            index[rule.between[0].as_str()],
            index[rule.between[1].as_str()],
        );
        if rings[a].is_empty() || rings[b].is_empty() {
            continue; // a province without land: said above
        }
        let pair = (a.min(b), a.max(b));
        let names = format!("{:?} and {:?}", rule.between[0], rule.between[1]);
        let kind = rule.kind.unwrap_or(EdgeKind::Land);
        let cost = match rule.cost {
            Some(c) => (c.round() as i64).max(1),
            None => distance(a, b),
        };
        if kind == EdgeKind::Sea {
            let inland = if coastal[a] {
                &rule.between[1]
            } else {
                &rule.between[0]
            };
            let fault = if graph.contains_key(&pair) {
                Some(format!(
                    "{names} share a border: a sea edge joins provinces that do not"
                ))
            } else if !coastal[a] || !coastal[b] {
                Some(format!(
                    "a sea edge between {names}: {inland:?} has no coast"
                ))
            } else if rule.cost.is_none() {
                Some(format!(
                    "the sea edge between {names} needs a cost: the geometry gives a crossing none"
                ))
            } else if rule.road == Some(true) {
                Some(format!("the sea edge between {names} has a road"))
            } else {
                None
            };
            match fault {
                Some(message) => f.edge(n, message),
                None => {
                    graph.insert(pair, (EdgeKind::Sea, false, cost));
                }
            }
            continue;
        }
        if !graph.contains_key(&pair) {
            let have = shared.get(&pair).copied().unwrap_or(0.0);
            let why = if have > 0.0 {
                format!(
                    "they share {} of border, less than min_border {}",
                    units(have.round() as i64),
                    units(min_border.round() as i64)
                )
            } else {
                "they share no border".to_string()
            };
            f.edge(n, format!("{} edge between {names}: {why}", kind.name()));
            continue;
        }
        if kind == EdgeKind::None {
            graph.remove(&pair);
        } else {
            graph.insert(pair, (kind, rule.road.unwrap_or(false), cost));
        }
    }

    // Corners that are only where a border crossed a triangle's side go:
    // a corner stays when it is one of the land's, when three sites meet
    // there, or when what lies beyond the outline changes there.
    let beyond = |a: G, b: G| owner.get(&(b, a)).copied();
    for (i, ring) in rings.iter().enumerate() {
        let n = ring.len();
        let kept: Vec<G> = (0..n)
            .filter(|&k| {
                let (prev, here, next) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
                land_corners.contains(&here)
                    || meet.get(&here).is_some_and(|s| s.len() >= 3)
                    || beyond(prev, here) != beyond(here, next)
            })
            .map(|k| ring[k])
            .collect();
        let ring = if kept.len() >= 3 { kept } else { ring.clone() };
        let mut neighbours: Vec<Border> = graph
            .iter()
            .filter(|((a, b), _)| *a == i || *b == i)
            .map(|(&(a, b), &(kind, road, cost))| Border {
                to: if a == i { b } else { a },
                kind,
                road,
                cost,
            })
            .collect();
        neighbours.sort_by_key(|e| e.to);
        layout.provinces.push(Shape {
            id: script.provinces[i].id.clone(),
            at: ats[i],
            centre: centre_of(&ring),
            area: units2(area2(&ring)),
            coastal: coastal[i],
            neighbours,
            ring,
        });
    }

    let mut built = Built {
        layout,
        text: None,
        document: None,
        findings: f.findings,
    };
    if built.errors() == 0 {
        let doc = document(script, &built.layout);
        built.document = Some(doc.to_value());
        built.text = Some(render(script, &doc, source));
    }
    built
}

// ----------------------------------------------------------------- document

/// The longest line a list or an object that holds objects is kept on.
const LINE: usize = 96;

/// A JSON value whose objects keep the order their fields were given in.
#[derive(Clone, Debug, PartialEq)]
enum J {
    Obj(Vec<(String, J)>),
    Arr(Vec<J>),
    Text(String),
    /// A number as its text: an integer, or a grid coordinate in map units.
    Number(String),
    Flag(bool),
    Null,
}

/// The order the fields of the start block, of a good and of a resource
/// are written in; a field not named here follows, by name.
const ORDER: [&str; 22] = [
    "kind",
    "name_key",
    "value",
    "turn",
    "year",
    "rebels",
    "factions",
    "relations",
    "faction",
    "provinces",
    "treasury",
    "armies",
    "province",
    "general",
    "general_rank",
    "general_name_key",
    "regiments",
    "unit_type",
    "count",
    "experience",
    "a",
    "b",
];

impl J {
    fn text(s: &str) -> J {
        J::Text(s.to_string())
    }

    fn int(n: i64) -> J {
        J::Number(n.to_string())
    }

    fn point(p: G) -> J {
        J::Arr(vec![J::Number(units(p.0)), J::Number(units(p.1))])
    }

    /// A value of the script, its objects' fields in [`ORDER`].
    fn of(value: &Value) -> J {
        match value {
            Value::Null => J::Null,
            Value::Bool(b) => J::Flag(*b),
            Value::Number(n) => J::Number(n.to_string()),
            Value::String(s) => J::Text(s.clone()),
            Value::Array(items) => J::Arr(items.iter().map(J::of).collect()),
            Value::Object(map) => {
                let rank = |k: &str| ORDER.iter().position(|o| *o == k).unwrap_or(ORDER.len());
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
                J::Obj(
                    keys.into_iter()
                        .map(|k| (k.clone(), J::of(&map[k])))
                        .collect(),
                )
            }
        }
    }

    fn to_value(&self) -> Value {
        match self {
            J::Obj(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_value()))
                    .collect(),
            ),
            J::Arr(items) => Value::Array(items.iter().map(J::to_value).collect()),
            J::Text(s) => Value::String(s.clone()),
            J::Number(n) => serde_json::from_str(n).unwrap_or(Value::Null),
            J::Flag(b) => Value::Bool(*b),
            J::Null => Value::Null,
        }
    }

    /// An object or a list that holds an object is written over several
    /// lines when one of its values is itself an object or holds one.
    fn deep(&self) -> bool {
        match self {
            J::Obj(_) => true,
            J::Arr(items) => items.iter().any(J::deep),
            _ => false,
        }
    }

    fn inline(&self) -> String {
        match self {
            J::Obj(fields) if fields.is_empty() => "{}".to_string(),
            J::Obj(fields) => {
                let inner: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", key(k), v.inline()))
                    .collect();
                format!("{{ {} }}", inner.join(", "))
            }
            J::Arr(items) => {
                let inner: Vec<String> = items.iter().map(J::inline).collect();
                format!("[{}]", inner.join(", "))
            }
            J::Text(s) => Value::String(s.clone()).to_string(),
            J::Number(n) => n.clone(),
            J::Flag(b) => b.to_string(),
            J::Null => "null".to_string(),
        }
    }

    /// Written on one line when it holds no object, or is short; over
    /// several lines, a field or an item a line, otherwise.
    fn write(&self, indent: usize, out: &mut String) {
        let pad = "  ".repeat(indent + 1);
        let close = "  ".repeat(indent);
        if indent > 0 && self.deep() && 2 * indent + self.inline().len() <= LINE {
            out.push_str(&self.inline());
            return;
        }
        match self {
            J::Obj(fields) if fields.iter().any(|(_, v)| v.deep()) || indent == 0 => {
                out.push_str("{\n");
                for (k, v) in fields {
                    out.push_str(&format!("{pad}{}: ", key(k)));
                    v.write(indent + 1, out);
                    out.push_str(",\n");
                }
                out.push_str(&format!("{close}}}"));
            }
            J::Arr(items) if items.iter().any(J::deep) => {
                out.push_str("[\n");
                for item in items {
                    out.push_str(&pad);
                    item.write(indent + 1, out);
                    out.push_str(",\n");
                }
                out.push_str(&format!("{close}]"));
            }
            other => out.push_str(&other.inline()),
        }
    }
}

/// A field's name as JSON5 writes it: bare when it is an identifier.
fn key(k: &str) -> String {
    let bare = k
        .chars()
        .enumerate()
        .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()));
    if bare && !k.is_empty() {
        k.to_string()
    } else {
        Value::String(k.to_string()).to_string()
    }
}

fn document(script: &CampaignScript, layout: &Layout) -> J {
    let id = &script.map.id;
    let (ns, item) = id.as_str().split_once(':').unwrap_or(("", id.as_str()));
    let named = |given: &Option<String>, group: &str, name: &str| {
        J::text(
            &given
                .clone()
                .unwrap_or_else(|| format!("{ns}.{group}.{name}.name")),
        )
    };
    let provinces: Vec<J> = script
        .provinces
        .iter()
        .zip(&layout.provinces)
        .map(|(site, shape)| {
            let mut settlement = vec![
                ("tier".to_string(), J::int(i64::from(site.settlement.tier))),
                (
                    "name_key".to_string(),
                    named(&site.settlement.name_key, "settlements", &site.id),
                ),
                ("at".to_string(), J::point(shape.at)),
            ];
            if !site.settlement.buildings.is_empty() {
                settlement.push((
                    "buildings".to_string(),
                    J::Arr(
                        site.settlement
                            .buildings
                            .iter()
                            .map(|b| J::text(b))
                            .collect(),
                    ),
                ));
            }
            let mut fields = vec![
                ("id".to_string(), J::text(&site.id)),
                (
                    "name_key".to_string(),
                    named(&site.name_key, "provinces", &site.id),
                ),
                (
                    "polygon".to_string(),
                    J::Arr(shape.ring.iter().map(|p| J::point(*p)).collect()),
                ),
                ("terrain".to_string(), J::text(&site.terrain)),
            ];
            if !site.resources.is_empty() {
                fields.push((
                    "resources".to_string(),
                    J::Arr(site.resources.iter().map(J::of).collect()),
                ));
            }
            fields.push(("settlement".to_string(), J::Obj(settlement)));
            fields.push(("population".to_string(), J::int(i64::from(site.population))));
            let neighbours = shape
                .neighbours
                .iter()
                .map(|e| {
                    let mut edge = vec![
                        ("province".to_string(), J::text(&layout.provinces[e.to].id)),
                        ("cost".to_string(), J::int(e.cost)),
                        ("kind".to_string(), J::text(e.kind.name())),
                    ];
                    if e.road {
                        edge.push(("road".to_string(), J::Flag(true)));
                    }
                    J::Obj(edge)
                })
                .collect();
            fields.push(("neighbours".to_string(), J::Arr(neighbours)));
            J::Obj(fields)
        })
        .collect();
    let mut fields = vec![
        ("id".to_string(), J::text(id.as_str())),
        (
            "name_key".to_string(),
            named(&script.map.name_key, "campaign", item),
        ),
        (
            "size".to_string(),
            J::Obj(vec![
                ("w".to_string(), J::Number(units(layout.size.0))),
                ("h".to_string(), J::Number(units(layout.size.1))),
            ]),
        ),
    ];
    if !script.goods.is_empty() {
        fields.push((
            "goods".to_string(),
            J::Arr(script.goods.iter().map(J::of).collect()),
        ));
    }
    fields.push(("provinces".to_string(), J::Arr(provinces)));
    fields.push(("start".to_string(), J::of(&script.start)));
    J::Obj(fields)
}

fn render(script: &CampaignScript, doc: &J, source: &str) -> String {
    let mut out = String::new();
    match &script.header {
        Some(lines) => {
            for line in lines {
                out.push_str(&format!("// {line}\n"));
            }
        }
        None => out.push_str(&format!(
            "// Made by `il_cli campaign map apply {source}`;\n// change the script and apply it again rather than editing this file.\n"
        )),
    }
    doc.write(0, &mut out);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An island of 300 by 200 with a bay cut into its south coast, six
    /// sites in two rows of three, a hundred apart: four provinces meet at
    /// a point twice, which is no border.
    const ISLAND: &str = r#"{
      map: { id: "t:island", size: [400, 300] },
      land: [[[50, 50], [170, 50], [200, 90], [230, 50], [350, 50], [350, 250], [50, 250]]],
      provinces: [
        { id: "sw", at: [100, 100], terrain: "plains", settlement: { tier: 1 }, population: 1000 },
        { id: "s",  at: [200, 100], terrain: "plains", settlement: { tier: 1 }, population: 1000 },
        { id: "se", at: [300, 100], terrain: "plains", settlement: { tier: 1 }, population: 1000 },
        { id: "nw", at: [100, 200], terrain: "hills",  settlement: { tier: 2 }, population: 1000 },
        { id: "n",  at: [200, 200], terrain: "hills",  settlement: { tier: 1 }, population: 1000 },
        { id: "ne", at: [300, 200], terrain: "hills",  settlement: { tier: 1 }, population: 1000 },
      ],
      edges: [
        { between: ["sw", "nw"], kind: "river_crossing", road: true },
        { between: ["s", "n"], kind: "none" },
      ],
      start: { year: -300, rebels: "t:rebels", factions: [] },
    }"#;

    fn island() -> Built {
        build(&parse(ISLAND).expect("the script parses"), "island.json5")
    }

    #[test]
    fn six_sites_tile_an_island() {
        let built = island();
        assert_eq!(built.findings, []);
        let shapes = &built.layout.provinces;
        assert_eq!(shapes.len(), 6);
        // The areas sum to the land's, exactly: every corner is on the grid.
        let land: i128 = built.layout.land.iter().map(|r| area2(r)).sum();
        let sum: i128 = shapes.iter().map(|s| area2(&s.ring)).sum();
        assert_eq!(sum, land);
        assert_eq!(land, 2 * (300 * 200 - 30 * 40) * i128::from(GRID * GRID));
        // No two overlap, and every ring runs counter-clockwise.
        assert_eq!(overlaps(&built.layout), []);
        assert!(shapes.iter().all(|s| area2(&s.ring) > 0));
        // Each holds its own settlement and no other.
        for (i, s) in shapes.iter().enumerate() {
            for (j, other) in shapes.iter().enumerate() {
                let side = locate(&s.ring, other.at);
                assert_eq!(side == Side::Inside, i == j, "{} in {}", other.id, s.id);
            }
        }
    }

    #[test]
    fn the_neighbours_are_the_ones_a_hand_count_gives() {
        let built = island();
        let ids: Vec<&str> = built
            .layout
            .provinces
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        let of = |id: &str| -> Vec<(&str, EdgeKind, bool, i64)> {
            let i = ids.iter().position(|x| *x == id).unwrap();
            built.layout.provinces[i]
                .neighbours
                .iter()
                .map(|e| (ids[e.to], e.kind, e.road, e.cost))
                .collect()
        };
        // Two rows of three: each province borders the next in its row and
        // the one above or below. The corners of the grid meet at a point,
        // which is no border; `s` to `n` is closed by the script.
        assert_eq!(
            of("sw"),
            [
                ("s", EdgeKind::Land, false, 100),
                ("nw", EdgeKind::RiverCrossing, true, 100)
            ]
        );
        assert_eq!(
            of("s"),
            [
                ("sw", EdgeKind::Land, false, 100),
                ("se", EdgeKind::Land, false, 100)
            ]
        );
        assert_eq!(
            of("n"),
            [
                ("nw", EdgeKind::Land, false, 100),
                ("ne", EdgeKind::Land, false, 100)
            ]
        );
        assert_eq!(
            of("ne"),
            [
                ("se", EdgeKind::Land, false, 100),
                ("n", EdgeKind::Land, false, 100)
            ]
        );
        assert!(built.layout.provinces.iter().all(|s| s.coastal));
    }

    #[test]
    fn applying_twice_gives_the_same_text_with_corners_on_the_grid() {
        let (a, b) = (island(), island());
        assert_eq!(a.text, b.text);
        let text = a.text.expect("a document");
        assert!(text.starts_with("// Made by `il_cli campaign map apply island.json5`;\n"));
        // The south-west province: the land's corner, the bay's shoulder,
        // the meeting of four provinces is three corners at most.
        assert!(text.contains("id: \"sw\","), "{text}");
        assert!(
            text.contains("{ province: \"nw\", cost: 100, kind: \"river_crossing\", road: true },")
        );
        assert!(text.contains(
            "settlement: { tier: 2, name_key: \"t.settlements.nw.name\", at: [100, 200] },"
        ));
        // A corner a border made on a triangle's side is not kept: the
        // border between sw and nw is one straight edge from the coast.
        let sw = &a.layout.provinces[0];
        assert!(sw.ring.contains(&(5000, 15000)), "{:?}", sw.ring);
        assert!(sw.ring.len() <= 7, "{:?}", sw.ring);
        // The document is the text's.
        let parsed = parse_json5(&text, FileId(0)).expect("JSON5").to_json();
        assert_eq!(Some(parsed), a.document);
    }

    #[test]
    fn a_point_of_another_province_bends_a_border() {
        let moved = ISLAND.replace(
            r#"{ id: "s",  at: [200, 100],"#,
            r#"{ id: "s",  also: [[200, 160]], at: [200, 100],"#,
        );
        let plain = island();
        let bent = build(&parse(&moved).unwrap(), "island.json5");
        assert_eq!(bent.findings, []);
        let area =
            |b: &Built, id: &str| b.layout.provinces.iter().find(|s| s.id == id).unwrap().area;
        assert!(area(&bent, "s") > area(&plain, "s"));
        assert!(area(&bent, "n") < area(&plain, "n"));
        let sum: i128 = bent.layout.provinces.iter().map(|s| area2(&s.ring)).sum();
        let land: i128 = bent.layout.land.iter().map(|r| area2(r)).sum();
        assert_eq!(sum, land);
        assert_eq!(overlaps(&bent.layout), []);
    }

    #[test]
    fn a_corner_beside_unreached_land_is_kept() {
        // An islet with a province of its own: the mainland's east shore
        // is nearer to it than to `se`, and cut off from it by the sea.
        let text = ISLAND
            .replace(
                "[350, 250], [50, 250]]]",
                "[350, 250], [50, 250]], [[370, 60], [390, 60], [390, 90], [370, 90]]]",
            )
            .replace(
                r#"{ id: "nw","#,
                r#"{ id: "islet", at: [380, 75], terrain: "plains", settlement: { tier: 1 }, population: 1 },
        { id: "nw","#,
            );
        let built = build(&parse(&text).unwrap(), "x");
        let codes: Vec<&str> = built.findings.iter().map(|f| f.code.as_str()).collect();
        assert_eq!(codes, ["campaign.unreached_land"]);
        let shapes = &built.layout.provinces;
        for s in shapes {
            assert_eq!(locate(&s.ring, s.at), Side::Inside, "{}", s.id);
        }
        // Nothing is lost: the provinces and the piece are the land.
        let land: i128 = built.layout.land.iter().map(|r| area2(r)).sum();
        let held: i128 = shapes.iter().map(|s| area2(&s.ring)).sum();
        let loose: i128 = built.layout.loose.iter().map(|r| area2(r)).sum();
        assert!(loose > 0);
        // The corners a straight border loses are within a grid step of it.
        assert!(
            (land - held - loose).abs() < 2 * i128::from(GRID * GRID),
            "{land} {held} {loose}"
        );
        assert_eq!(overlaps(&built.layout), []);
        // The islet has no edge: the loader will say it cannot be reached.
        let islet = shapes.iter().find(|s| s.id == "islet").unwrap();
        assert!(islet.neighbours.is_empty() && islet.coastal);
    }

    fn codes_of(text: &str) -> Vec<&'static str> {
        build(&parse(text).expect("parses"), "x")
            .findings
            .iter()
            .map(|f| f.code.as_str())
            .collect()
    }

    #[test]
    fn what_the_geometry_refuses() {
        // A site in the bay.
        let wet = ISLAND.replace("at: [200, 100]", "at: [200, 60]");
        assert_eq!(codes_of(&wet), ["campaign.site_off_land"]);
        // Two provinces at one point.
        let twice = ISLAND.replace("at: [200, 200]", "at: [100, 200]");
        assert_eq!(codes_of(&twice), ["campaign.no_land"]);
        // An outline that crosses itself.
        let bow = ISLAND.replace("[350, 250], [50, 250]", "[50, 250], [350, 250]");
        assert_eq!(codes_of(&bow), ["campaign.script_geometry"]);
        // A second island with no site of its own.
        let islet = ISLAND.replace(
            "[350, 250], [50, 250]]]",
            "[350, 250], [50, 250]], [[370, 60], [390, 60], [390, 90], [370, 90]]]",
        );
        assert_eq!(codes_of(&islet), ["campaign.unreached_land"]);
        let built = build(&parse(&islet).unwrap(), "x");
        assert!(built.text.is_some(), "a warning writes the map");
        assert_eq!(built.layout.loose.len(), 1);
        // An edge between provinces that share no border; a sea edge with
        // no cost.
        let far = ISLAND.replace(
            r#"{ between: ["s", "n"], kind: "none" }"#,
            r#"{ between: ["sw", "ne"], kind: "mountain_pass" }, { between: ["sw", "se"], kind: "sea" }"#,
        );
        assert_eq!(
            codes_of(&far),
            ["campaign.script_edge", "campaign.script_edge"]
        );
    }

    #[test]
    fn what_the_script_itself_refuses() {
        let code = |text: &str| parse(text).expect_err("refused").code.as_str();
        assert_eq!(
            code(&ISLAND.replace(r#"id: "ne""#, r#"id: "nw""#)),
            "campaign.script_invalid"
        );
        assert_eq!(
            code(&ISLAND.replace(r#"["s", "n"]"#, r#"["s", "nowhere"]"#)),
            "campaign.script_invalid"
        );
        assert_eq!(
            code(&ISLAND.replace("terrain: \"plains\", settlement: { tier: 1 }, population: 1000 },\n        { id: \"s\"", "settlement: { tier: 1 }, population: 1000 },\n        { id: \"s\"")),
            "campaign.script_invalid"
        );
        assert_eq!(code("{ map: "), "schema.syntax");
    }

    #[test]
    fn outlines_that_overlap_are_found_and_shared_borders_are_not() {
        let boxed =
            |x0: i64, y0: i64, x1: i64, y1: i64| vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        // A shared border, a shared corner, apart.
        assert_eq!(
            overlap_of(&boxed(0, 0, 10, 10), &boxed(10, 0, 20, 10)),
            None
        );
        assert_eq!(
            overlap_of(&boxed(0, 0, 10, 10), &boxed(10, 10, 20, 20)),
            None
        );
        assert_eq!(
            overlap_of(&boxed(0, 0, 10, 10), &boxed(30, 0, 40, 10)),
            None
        );
        // A corner inside, edges that cross, and two boxes of one width.
        assert!(overlap_of(&boxed(0, 0, 10, 10), &boxed(5, 5, 20, 20)).is_some());
        assert!(overlap_of(&boxed(0, 4, 30, 6), &boxed(10, 0, 20, 10)).is_some());
        assert!(overlap_of(&boxed(0, 0, 10, 10), &boxed(0, 9, 10, 20)).is_some());
    }

    #[test]
    fn a_coordinate_is_written_in_map_units() {
        assert_eq!(units(12_000), "120");
        assert_eq!(units(1250), "12.5");
        assert_eq!(units(1205), "12.05");
        assert_eq!(units(-5), "-0.05");
        assert_eq!(round_div(7, 2), 4);
        assert_eq!(round_div(-7, 2), -4);
    }
}
