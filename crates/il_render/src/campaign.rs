//! The campaign map drawn (T5-050, TDD §10.1, REQ-UI-002).
//!
//! A flat political map seen from straight above, north up (the owner's
//! decisions of 2026-12-17): each province filled in its owner's colour,
//! a shade darker by its terrain; borders; roads and sea routes between
//! settlements; a mark on a border a pass or a river crossing goes
//! through; a settlement marker by tier; an army as a banner in its
//! faction's colour. A province the viewer cannot see into is dimmed, and
//! no army is drawn there because the view holds none.
//!
//! Three steps, as in a battle: [`CampaignMesh`] is the map's geometry,
//! built once (the polygons triangulated, the edges found);
//! [`build_campaign_snapshot`] turns a `CampaignView` into what one frame
//! shows; [`campaign_scene`] projects that with a camera into the frame's
//! fills and overlay. Render-only: nothing here is read by the
//! simulation or counted in a hash.

use glam::Vec2;
use il_core::{ArmyId, FactionId, ProvinceId, Scalar};
use il_data::{CampaignEdgeKind, CampaignMap, Registries};
use il_sim_campaign::CampaignView;

use crate::camera::Camera;
use crate::polygons::{PolygonScene, polygon_contains, triangulate};
use crate::renderer::ClearColour;

/// The colour of the rebels' provinces, whatever their faction's own.
pub const REBEL_TINT: [u8; 3] = [226, 217, 196];

impl ClearColour {
    /// The sea, and everything beyond the map's land.
    pub const SEA: ClearColour = ClearColour {
        r: 0.045,
        g: 0.09,
        b: 0.16,
    };
}

const INK: [u8; 4] = [34, 29, 24, 255];
const BORDER: [u8; 4] = [34, 29, 24, 255];
const ROAD: [u8; 4] = [222, 198, 150, 255];
const SEA_ROUTE: [u8; 4] = [176, 204, 226, 255];
const STONE: [u8; 4] = [240, 232, 212, 255];
const GOLD: [u8; 4] = [232, 190, 72, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const HOVER_LINE: [u8; 4] = [255, 246, 214, 255];

const ROAD_WIDTH: f32 = 3.0;
const BORDER_WIDTH: f32 = 1.5;
/// A sea route's dash and its gap, in pixels.
const DASH: f32 = 7.0;

/// How far an army's banner stands from the settlement and from the next
/// banner, in pixels.
const ARMY_FIRST: f32 = 24.0;
const ARMY_STEP: f32 = 21.0;
/// Half the extent of an army's banner, for drawing and for picking.
pub const ARMY_HALF: Vec2 = Vec2::new(10.0, 14.0);

/// How much of its colour a terrain keeps: open ground all of it, rough
/// ground less (Modding SDK §4, the campaign map's terrain tags). A tag
/// that is not known keeps all.
pub fn terrain_shade(tag: &str) -> f32 {
    match tag {
        "river" | "coast" => 0.95,
        "hills" => 0.88,
        "forest" => 0.80,
        "mountains" => 0.72,
        _ => 1.0,
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    })
}

/// The colour a province is filled in: its owner's, shaded by the
/// terrain, dimmed out of sight, lightened under the pointer and more
/// when selected.
pub fn province_tint(
    owner: [u8; 3],
    terrain: &str,
    in_sight: bool,
    hovered: bool,
    selected: bool,
) -> [u8; 3] {
    let mut c = mix([0, 0, 0], owner, terrain_shade(terrain));
    if !in_sight {
        c = mix(c, [38, 40, 46], 0.5);
    }
    if selected {
        c = mix(c, [255, 255, 255], 0.38);
    } else if hovered {
        c = mix(c, [255, 255, 255], 0.2);
    }
    c
}

/// One province's geometry.
#[derive(Clone, Debug, PartialEq)]
pub struct ProvinceShape {
    /// The outline, in map units.
    pub points: Vec<Vec2>,
    pub triangles: Vec<[u32; 3]>,
    pub settlement: Vec2,
    /// 1 to 3.
    pub tier: u8,
    pub terrain: String,
    /// A point well inside the outline (the centroid of its largest
    /// triangle), where a capture samples the fill.
    pub inside: Vec2,
}

/// One edge of the province graph, once (from the lower index).
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeShape {
    pub a: u16,
    pub b: u16,
    pub kind: CampaignEdgeKind,
    pub road: bool,
    /// Where the edge crosses the border: the middle of the outline points
    /// the two provinces share, or of their settlements when they share
    /// none.
    pub mark: Vec2,
}

/// A campaign map's geometry, built once when the campaign starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CampaignMesh {
    pub size: Vec2,
    pub provinces: Vec<ProvinceShape>,
    pub edges: Vec<EdgeShape>,
}

fn v(p: il_core::V2) -> Vec2 {
    Vec2::new(p.x.to_f32_render(), p.y.to_f32_render())
}

impl CampaignMesh {
    pub fn build(map: &CampaignMap) -> Self {
        let provinces: Vec<ProvinceShape> = map
            .provinces
            .iter()
            .map(|p| {
                let points: Vec<Vec2> = p.polygon.iter().map(|q| v(*q)).collect();
                let triangles = triangulate(&points);
                let settlement = v(p.settlement.at);
                let inside = triangles
                    .iter()
                    .map(|t| t.map(|i| points[i as usize]))
                    .max_by(|x, y| {
                        let area = |t: &[Vec2; 3]| (t[1] - t[0]).perp_dot(t[2] - t[0]).abs();
                        area(x).total_cmp(&area(y))
                    })
                    .map_or(settlement, |[a, b, c]| (a + b + c) / 3.0);
                ProvinceShape {
                    points,
                    triangles,
                    settlement,
                    tier: p.settlement.tier,
                    terrain: p.terrain.clone(),
                    inside,
                }
            })
            .collect();
        let mut edges = Vec::new();
        for (a, p) in map.provinces.iter().enumerate() {
            for edge in &p.neighbours {
                let b = usize::from(edge.to);
                if b <= a || b >= provinces.len() {
                    continue;
                }
                let shared: Vec<Vec2> = provinces[a]
                    .points
                    .iter()
                    .copied()
                    .filter(|q| provinces[b].points.contains(q))
                    .collect();
                let mark = if shared.is_empty() {
                    (provinces[a].settlement + provinces[b].settlement) * 0.5
                } else {
                    shared.iter().sum::<Vec2>() / shared.len() as f32
                };
                edges.push(EdgeShape {
                    a: a as u16,
                    b: b as u16,
                    kind: edge.kind,
                    road: edge.road,
                    mark,
                });
            }
        }
        CampaignMesh {
            size: Vec2::new(map.size.w.to_f32_render(), map.size.h.to_f32_render()),
            provinces,
            edges,
        }
    }

    /// Every triangle of every province.
    pub fn triangle_count(&self) -> usize {
        self.provinces.iter().map(|p| p.triangles.len()).sum()
    }

    /// The province a point of the map lies in: the first whose outline
    /// holds it. The sea and what lies beyond the map are in none.
    pub fn province_at(&self, p: Vec2) -> Option<ProvinceId> {
        self.provinces
            .iter()
            .position(|shape| polygon_contains(&shape.points, p))
            .map(|i| ProvinceId(i as u16))
    }
}

impl Camera {
    /// The campaign map's zoom range, in pixels a map unit: from a map of
    /// 3,000 units whole in a 1280-pixel window to a province close.
    pub const CAMPAIGN_MIN_ZOOM: f32 = 0.4;
    pub const CAMPAIGN_MAX_ZOOM: f32 = 16.0;

    /// A camera over a campaign map: straight above, north up, no tilt and
    /// no height (the owner's decision of 2026-12-17).
    pub fn campaign(center: Vec2, zoom: f32) -> Self {
        Camera {
            center,
            zoom: zoom.clamp(Self::CAMPAIGN_MIN_ZOOM, Self::CAMPAIGN_MAX_ZOOM),
            rotation: 0,
            pitch: 1.0,
            elevation: 0.0,
        }
    }

    /// The campaign camera that shows a map of `size` whole in a `screen`,
    /// with `margin` map units to spare in all.
    pub fn campaign_fit(size: Vec2, screen: Vec2, margin: f32) -> Self {
        let extent = size + Vec2::splat(margin);
        let zoom = (screen.x / extent.x).min(screen.y / extent.y);
        Self::campaign(size * 0.5, zoom)
    }

    /// `zoom_at` within the campaign map's range.
    pub fn campaign_zoom_at(&mut self, factor: f32, anchor: Vec2, screen: Vec2) {
        let before = self.screen_to_world(anchor, screen);
        self.zoom = (self.zoom * factor).clamp(Self::CAMPAIGN_MIN_ZOOM, Self::CAMPAIGN_MAX_ZOOM);
        let after = self.screen_to_world(anchor, screen);
        self.center += before - after;
    }
}

/// How one province is drawn in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProvinceDraw {
    pub owner: FactionId,
    /// The fill, as [`province_tint`] gives it.
    pub tint: [u8; 3],
    pub in_sight: bool,
    pub hovered: bool,
    pub selected: bool,
}

/// How one army is drawn in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmyDraw {
    pub id: ArmyId,
    pub faction: FactionId,
    pub province: ProvinceId,
    /// Its place among the armies of its province, in id order: they
    /// stand side by side.
    pub slot: u8,
    pub colour: [u8; 3],
    /// A general of rank above captain carries a mark.
    pub general_rank: u8,
    pub selected: bool,
    /// On its way into `province` (T5-052, the replay of a turn's
    /// marches): the province it left and how far it has come, 0 there
    /// to 255 here. `None` for an army that stands.
    pub marching: Option<(ProvinceId, u8)>,
}

/// What one frame of the campaign map shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CampaignSnapshot {
    pub provinces: Vec<ProvinceDraw>,
    pub armies: Vec<ArmyDraw>,
}

/// What a campaign frame is made of.
pub struct CampaignSnapshotInput<'a> {
    /// A faction's fair view, or the debug view: the snapshot draws what
    /// it holds and nothing else.
    pub view: &'a CampaignView,
    pub map: &'a CampaignMap,
    pub regs: &'a Registries,
    /// The province under the pointer.
    pub hover: Option<ProvinceId>,
    pub select: Option<ProvinceId>,
    pub selected_army: Option<ArmyId>,
}

/// The colour a faction's provinces and banners are drawn in.
pub fn faction_tint(view: &CampaignView, regs: &Registries, faction: FactionId) -> [u8; 3] {
    let Some(f) = view.factions.get(usize::from(faction.0)) else {
        return REBEL_TINT;
    };
    if f.rebels {
        return REBEL_TINT;
    }
    regs.factions
        .lookup(&f.content)
        .map_or(REBEL_TINT, |h| regs.factions.get(h).colour_primary.0)
}

/// Fills `out` with what `input.view` shows.
pub fn build_campaign_snapshot(input: &CampaignSnapshotInput<'_>, out: &mut CampaignSnapshot) {
    out.provinces.clear();
    out.armies.clear();
    for p in &input.view.provinces {
        let terrain = input
            .map
            .provinces
            .get(usize::from(p.id.0))
            .map_or("", |d| d.terrain.as_str());
        let (hovered, selected) = (input.hover == Some(p.id), input.select == Some(p.id));
        out.provinces.push(ProvinceDraw {
            owner: p.owner,
            tint: province_tint(
                faction_tint(input.view, input.regs, p.owner),
                terrain,
                p.in_sight,
                hovered,
                selected,
            ),
            in_sight: p.in_sight,
            hovered,
            selected,
        });
    }
    let mut armies: Vec<&il_sim_campaign::ArmyView> = input.view.armies.iter().collect();
    armies.sort_by_key(|a| a.id);
    for a in armies {
        let slot = out
            .armies
            .iter()
            .filter(|other| other.province == a.province)
            .count() as u8;
        out.armies.push(ArmyDraw {
            id: a.id,
            faction: a.faction,
            province: a.province,
            slot,
            colour: faction_tint(input.view, input.regs, a.faction),
            general_rank: a.general_rank,
            selected: input.selected_army == Some(a.id),
            marching: None,
        });
    }
}

/// Half the side of a settlement's marker, in pixels.
pub fn settlement_half(tier: u8) -> f32 {
    4.0 + 2.0 * f32::from(tier.clamp(1, 3))
}

/// Where an army's banner is drawn: beside its province's settlement, the
/// armies of a province side by side; one that is marching, on the
/// straight line from the settlement it left.
pub fn army_marker(mesh: &CampaignMesh, camera: &Camera, screen: Vec2, army: &ArmyDraw) -> Vec2 {
    let site = |p: ProvinceId| {
        mesh.provinces
            .get(usize::from(p.0))
            .map_or(Vec2::ZERO, |p| p.settlement)
    };
    let mut at = site(army.province);
    if let Some((from, done)) = army.marching {
        at = site(from).lerp(at, f32::from(done) / 255.0);
    }
    camera.world_to_screen(at, 0.0, screen)
        + Vec2::new(ARMY_FIRST + ARMY_STEP * f32::from(army.slot), -6.0)
}

fn rgba(c: [u8; 3]) -> [u8; 4] {
    [c[0], c[1], c[2], 255]
}

/// A line of `width` pixels as two triangles.
fn thick(out: &mut PolygonScene, a: Vec2, b: Vec2, width: f32, colour: [u8; 4]) {
    let d = b - a;
    if d.length_squared() < 1e-6 {
        return;
    }
    let n = d.perp().normalize() * (width * 0.5);
    out.triangle(a + n, a - n, b - n, colour);
    out.triangle(a + n, b - n, b + n, colour);
}

fn outline(out: &mut PolygonScene, points: &[Vec2], width: f32, colour: [u8; 4]) {
    for i in 0..points.len() {
        thick(
            out,
            points[i],
            points[(i + 1) % points.len()],
            width,
            colour,
        );
    }
}

/// A rectangle with an ink edge.
fn plate(out: &mut PolygonScene, min: Vec2, max: Vec2, colour: [u8; 4]) {
    out.rect(min - Vec2::splat(1.5), max + Vec2::splat(1.5), INK);
    out.rect(min, max, colour);
}

/// Projects a frame of the campaign map. Into `fills`, under the frame's
/// sprites and lines: the provinces, the roads, the borders, the sea
/// routes and the marks of passes and crossings. Into `overlay`, over
/// them: the outline of the hovered and of the selected province, the
/// settlements and the armies. Both are cleared first.
pub fn campaign_scene(
    snapshot: &CampaignSnapshot,
    mesh: &CampaignMesh,
    camera: &Camera,
    screen: Vec2,
    fills: &mut PolygonScene,
    overlay: &mut PolygonScene,
) {
    fills.clear();
    overlay.clear();
    let project = |p: Vec2| camera.world_to_screen(p, 0.0, screen);
    let outlines: Vec<Vec<Vec2>> = mesh
        .provinces
        .iter()
        .map(|p| p.points.iter().map(|q| project(*q)).collect())
        .collect();
    for (i, shape) in mesh.provinces.iter().enumerate() {
        let tint = snapshot.provinces.get(i).map_or(REBEL_TINT, |p| p.tint);
        fills.polygon(&outlines[i], &shape.triangles, rgba(tint));
    }
    for edge in &mesh.edges {
        if edge.road && edge.kind != CampaignEdgeKind::Sea {
            // By way of the border's mark, so that a road keeps to the
            // two provinces it joins.
            let mark = project(edge.mark);
            thick(
                fills,
                project(mesh.provinces[usize::from(edge.a)].settlement),
                mark,
                ROAD_WIDTH,
                ROAD,
            );
            thick(
                fills,
                mark,
                project(mesh.provinces[usize::from(edge.b)].settlement),
                ROAD_WIDTH,
                ROAD,
            );
        }
    }
    for points in &outlines {
        outline(fills, points, BORDER_WIDTH, BORDER);
    }
    for edge in &mesh.edges {
        let mark = project(edge.mark);
        match edge.kind {
            CampaignEdgeKind::Sea => {
                // A dashed line from port to port.
                let (a, b) = (
                    project(mesh.provinces[usize::from(edge.a)].settlement),
                    project(mesh.provinces[usize::from(edge.b)].settlement),
                );
                let length = (b - a).length();
                let step = (b - a).normalize_or_zero();
                let mut at = 0.0;
                while at < length {
                    let end = (at + DASH).min(length);
                    thick(fills, a + step * at, a + step * end, 1.5, SEA_ROUTE);
                    at += DASH * 2.0;
                }
            }
            CampaignEdgeKind::MountainPass => {
                // A chevron: the pass.
                for dx in [-1.0, 1.0] {
                    thick(
                        fills,
                        mark + Vec2::new(dx * 6.0, 4.0),
                        mark + Vec2::new(0.0, -5.0),
                        2.0,
                        INK,
                    );
                }
            }
            CampaignEdgeKind::RiverCrossing => {
                // Two bars: the crossing.
                for dy in [-2.5, 2.5] {
                    thick(
                        fills,
                        mark + Vec2::new(-6.0, dy),
                        mark + Vec2::new(6.0, dy),
                        2.0,
                        INK,
                    );
                }
            }
            CampaignEdgeKind::Land => {}
        }
    }
    for (i, p) in snapshot.provinces.iter().enumerate() {
        let Some(points) = outlines.get(i) else {
            continue;
        };
        if p.selected {
            outline(overlay, points, 3.0, WHITE);
        } else if p.hovered {
            outline(overlay, points, 2.0, HOVER_LINE);
        }
    }
    for shape in &mesh.provinces {
        let at = project(shape.settlement);
        let half = settlement_half(shape.tier);
        plate(
            overlay,
            at - Vec2::splat(half),
            at + Vec2::splat(half),
            STONE,
        );
        if shape.tier >= 2 {
            // A keep inside the wall.
            let keep = half * 0.45;
            overlay.rect(at - Vec2::splat(keep), at + Vec2::splat(keep), INK);
        }
        if shape.tier >= 3 {
            // Battlements on the wall.
            for k in [-1.0, 0.0, 1.0] {
                let centre = at + Vec2::new(k * half * 0.72, -half - 3.0);
                plate(
                    overlay,
                    centre - Vec2::new(half * 0.2, 1.5),
                    centre + Vec2::new(half * 0.2, 1.5),
                    STONE,
                );
            }
        }
    }
    for army in &snapshot.armies {
        let at = army_marker(mesh, camera, screen, army);
        if army.selected {
            overlay.rect(
                at - ARMY_HALF - Vec2::splat(3.0),
                at + ARMY_HALF + Vec2::splat(3.0),
                WHITE,
            );
        }
        // The pole, then the flag on it.
        let pole = at + Vec2::new(-ARMY_HALF.x + 1.0, 0.0);
        overlay.rect(
            pole - Vec2::new(1.5, ARMY_HALF.y),
            pole + Vec2::new(1.5, ARMY_HALF.y),
            INK,
        );
        // The flag: an ink edge, a pale border that tells it from ground
        // of its own colour, the faction's colour inside.
        let (min, max) = (
            Vec2::new(pole.x + 2.5, at.y - ARMY_HALF.y + 1.5),
            Vec2::new(at.x + ARMY_HALF.x - 1.5, at.y - 1.0),
        );
        plate(overlay, min, max, STONE);
        overlay.rect(
            min + Vec2::splat(1.5),
            max - Vec2::splat(1.5),
            rgba(army.colour),
        );
        if army.general_rank > 0 {
            // A general's mark: a diamond on the flag.
            let c = Vec2::new(at.x + 2.0, at.y - ARMY_HALF.y * 0.5);
            let r = 3.0;
            overlay.triangle(
                c + Vec2::new(-r, 0.0),
                c + Vec2::new(0.0, -r),
                c + Vec2::new(r, 0.0),
                GOLD,
            );
            overlay.triangle(
                c + Vec2::new(-r, 0.0),
                c + Vec2::new(r, 0.0),
                c + Vec2::new(0.0, r),
                GOLD,
            );
        }
    }
}

/// The part of a march this turn covers, and the rest of it.
const MARCH_NOW: [u8; 4] = [255, 236, 140, 255];
const MARCH_LATER: [u8; 4] = [170, 158, 124, 255];
const MARCH_WIDTH: f32 = 3.0;

/// Draws an army's way over a frame's `overlay` (T5-051): from the
/// province `from` through each of `path`, by way of the borders' marks
/// as the roads run, the first `reach` steps (those this turn covers)
/// brighter than the rest. Nothing is cleared: it comes after
/// [`campaign_scene`].
pub fn march_scene(
    mesh: &CampaignMesh,
    camera: &Camera,
    screen: Vec2,
    from: ProvinceId,
    path: &[ProvinceId],
    reach: u16,
    overlay: &mut PolygonScene,
) {
    let project = |p: Vec2| camera.world_to_screen(p, 0.0, screen);
    let settlement = |p: ProvinceId| mesh.provinces.get(usize::from(p.0)).map(|s| s.settlement);
    let mut at = from;
    for (i, step) in path.iter().enumerate() {
        let (Some(a), Some(b)) = (settlement(at), settlement(*step)) else {
            return;
        };
        let colour = if i < usize::from(reach) {
            MARCH_NOW
        } else {
            MARCH_LATER
        };
        let mark = mesh
            .edges
            .iter()
            .find(|e| (e.a, e.b) == (at.0, step.0) || (e.a, e.b) == (step.0, at.0))
            .map_or((a + b) * 0.5, |e| e.mark);
        thick(overlay, project(a), project(mark), MARCH_WIDTH, colour);
        thick(overlay, project(mark), project(b), MARCH_WIDTH, colour);
        at = *step;
    }
    // The end of the way: a square where the army is going.
    if let Some(end) = settlement(at).filter(|_| !path.is_empty()) {
        let c = project(end);
        plate(
            overlay,
            c - Vec2::splat(3.0),
            c + Vec2::splat(3.0),
            if path.len() <= usize::from(reach) {
                MARCH_NOW
            } else {
                MARCH_LATER
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = Vec2::new(1280.0, 720.0);

    fn square(x: f32, y: f32, tier: u8) -> ProvinceShape {
        let points = vec![
            Vec2::new(x, y),
            Vec2::new(x + 100.0, y),
            Vec2::new(x + 100.0, y + 100.0),
            Vec2::new(x, y + 100.0),
        ];
        ProvinceShape {
            triangles: triangulate(&points),
            settlement: Vec2::new(x + 50.0, y + 50.0),
            tier,
            terrain: "plains".into(),
            inside: Vec2::new(x + 60.0, y + 40.0),
            points,
        }
    }

    fn mesh() -> CampaignMesh {
        CampaignMesh {
            size: Vec2::new(200.0, 100.0),
            provinces: vec![square(0.0, 0.0, 1), square(100.0, 0.0, 3)],
            edges: vec![EdgeShape {
                a: 0,
                b: 1,
                kind: CampaignEdgeKind::MountainPass,
                road: true,
                mark: Vec2::new(100.0, 50.0),
            }],
        }
    }

    fn draw(owner: u8, tint: [u8; 3]) -> ProvinceDraw {
        ProvinceDraw {
            owner: FactionId(owner),
            tint,
            in_sight: true,
            hovered: false,
            selected: false,
        }
    }

    #[test]
    fn the_campaign_camera_is_flat_and_shows_a_map_whole() {
        let size = Vec2::new(1600.0, 1000.0);
        let camera = Camera::campaign_fit(size, SCREEN, 40.0);
        assert_eq!(
            (camera.pitch, camera.elevation, camera.rotation),
            (1.0, 0.0, 0)
        );
        // Every corner is on the screen, north up: a map unit is as many
        // pixels up as across.
        for corner in [
            Vec2::ZERO,
            size,
            Vec2::new(0.0, size.y),
            Vec2::new(size.x, 0.0),
        ] {
            let s = camera.world_to_screen(corner, 0.0, SCREEN);
            assert!(
                s.x >= 0.0 && s.x <= SCREEN.x && s.y >= 0.0 && s.y <= SCREEN.y,
                "{s}"
            );
        }
        let (a, b) = (
            camera.world_to_screen(Vec2::ZERO, 0.0, SCREEN),
            camera.world_to_screen(Vec2::new(10.0, 10.0), 0.0, SCREEN),
        );
        assert!((b.x - a.x + (b.y - a.y)).abs() < 1e-3, "{a} {b}");
        assert!(b.y < a.y, "north is up");
        // The zoom keeps to the campaign's range, about the pointer.
        let mut camera = camera;
        camera.campaign_zoom_at(1000.0, SCREEN * 0.5, SCREEN);
        assert_eq!(camera.zoom, Camera::CAMPAIGN_MAX_ZOOM);
        camera.campaign_zoom_at(1e-6, SCREEN * 0.5, SCREEN);
        assert_eq!(camera.zoom, Camera::CAMPAIGN_MIN_ZOOM);
        assert!((camera.center - size * 0.5).length() < 1e-2);
    }

    #[test]
    fn a_tint_tells_owner_terrain_sight_hover_and_selection_apart() {
        let red = [200, 40, 40];
        let plain = province_tint(red, "plains", true, false, false);
        assert_eq!(plain, red);
        let all = [
            plain,
            province_tint(red, "hills", true, false, false),
            province_tint(red, "forest", true, false, false),
            province_tint(red, "plains", false, false, false),
            province_tint(red, "plains", true, true, false),
            province_tint(red, "plains", true, false, true),
            province_tint([40, 40, 200], "plains", true, false, false),
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                let apart: u32 = (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum();
                assert!(apart >= 20, "{a:?} and {b:?}");
            }
        }
        // Selected wins over hovered.
        assert_eq!(
            province_tint(red, "plains", true, true, true),
            province_tint(red, "plains", true, false, true)
        );
    }

    #[test]
    fn a_frame_fills_every_province_and_marks_what_is_selected() {
        let mesh = mesh();
        assert_eq!(mesh.triangle_count(), 4);
        assert_eq!(
            mesh.province_at(Vec2::new(150.0, 20.0)),
            Some(ProvinceId(1))
        );
        assert_eq!(mesh.province_at(Vec2::new(250.0, 20.0)), None);
        let camera = Camera::campaign_fit(mesh.size, SCREEN, 20.0);
        let mut snapshot = CampaignSnapshot {
            provinces: vec![draw(0, [200, 40, 40]), draw(1, [40, 40, 200])],
            armies: vec![],
        };
        let (mut fills, mut overlay) = (PolygonScene::default(), PolygonScene::default());
        campaign_scene(&snapshot, &mesh, &camera, SCREEN, &mut fills, &mut overlay);
        // Four province triangles in their owners' colours, the road by
        // way of the pass, two outlines of four edges, the pass's chevron.
        assert_eq!(fills.triangle_count(), 4 + 4 + 16 + 4);
        assert_eq!(fills.vertices[0].colour, [200, 40, 40, 255]);
        assert_eq!(fills.vertices[6].colour, [40, 40, 200, 255]);
        assert_eq!(fills.vertices[12].colour, ROAD);
        assert_eq!(fills.vertices[24].colour, BORDER);
        let quiet = overlay.triangle_count();
        // The same frame with one province selected, one hovered and two
        // armies in the second: more is drawn over it.
        snapshot.provinces[0].selected = true;
        snapshot.provinces[1].hovered = true;
        for (slot, rank) in [(0u8, 0u8), (1, 2)] {
            snapshot.armies.push(ArmyDraw {
                id: ArmyId(u16::from(slot)),
                faction: FactionId(1),
                province: ProvinceId(1),
                slot,
                colour: [40, 40, 200],
                general_rank: rank,
                selected: slot == 1,
                marching: None,
            });
        }
        campaign_scene(&snapshot, &mesh, &camera, SCREEN, &mut fills, &mut overlay);
        // Two outlines (8 quads), two banners (pole, flag edge, border,
        // colour), a general's diamond and a selection plate.
        assert_eq!(overlay.triangle_count(), quiet + 16 + 2 * 8 + 2 + 2);
        // The armies of one province stand side by side, beside its
        // settlement.
        let (first, second) = (
            army_marker(&mesh, &camera, SCREEN, &snapshot.armies[0]),
            army_marker(&mesh, &camera, SCREEN, &snapshot.armies[1]),
        );
        assert_eq!(second - first, Vec2::new(ARMY_STEP, 0.0));
        let town = camera.world_to_screen(mesh.provinces[1].settlement, 0.0, SCREEN);
        assert!(first.x > town.x + settlement_half(3));
    }

    /// The provinces of the maps the engine ships are cut exactly: the
    /// triangles of each cover its outline's area, lie inside it, and
    /// number two fewer than its points. The flagship's 20 provinces and
    /// the 90 of the generated test campaign.
    /// T5-052: an army on its way is drawn on the line from the
    /// settlement it left to the one it goes to.
    #[test]
    fn a_marching_army_is_drawn_on_its_way() {
        let mesh = mesh();
        let camera = Camera::campaign_fit(mesh.size, SCREEN, 40.0);
        let stands = ArmyDraw {
            id: ArmyId(0),
            faction: FactionId(0),
            province: ProvinceId(1),
            slot: 0,
            colour: [200, 40, 40],
            general_rank: 0,
            selected: false,
            marching: None,
        };
        let on_the_way = |done: u8| ArmyDraw {
            marching: Some((ProvinceId(0), done)),
            ..stands
        };
        let there = army_marker(&mesh, &camera, SCREEN, &stands);
        let left = army_marker(
            &mesh,
            &camera,
            SCREEN,
            &ArmyDraw {
                province: ProvinceId(0),
                ..stands
            },
        );
        assert!(left.distance(there) > 20.0, "two settlements apart");
        assert!(army_marker(&mesh, &camera, SCREEN, &on_the_way(0)).distance(left) < 0.01);
        assert!(army_marker(&mesh, &camera, SCREEN, &on_the_way(255)).distance(there) < 0.01);
        let half = army_marker(&mesh, &camera, SCREEN, &on_the_way(128));
        // 128 of 255 is a hair past the middle.
        assert!(half.distance((left + there) / 2.0) < 3.0);
    }

    #[test]
    fn every_province_of_both_maps_is_cut_into_triangles_that_cover_it() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let regs = il_data::load_roots(&[root.join("game"), root.join("tests/mods/campaign_30")])
            .unwrap_or_else(|e| panic!("{e}"));
        let mut seen = Vec::new();
        for (_, map) in regs.campaign_maps.iter() {
            let mesh = CampaignMesh::build(map);
            let mut triangles = 0;
            for (shape, def) in mesh.provinces.iter().zip(&map.provinces) {
                assert_eq!(shape.triangles.len(), shape.points.len() - 2, "{}", def.id);
                let outline = crate::polygons::signed_area2(&shape.points).abs() * 0.5;
                let mut covered = 0.0;
                for t in &shape.triangles {
                    let [a, b, c] = t.map(|i| shape.points[i as usize]);
                    let area = (b - a).perp_dot(c - a) * 0.5;
                    assert!(area >= 0.0, "{}: {t:?} is clockwise", def.id);
                    covered += area;
                    if area > 1.0 {
                        assert!(
                            polygon_contains(&shape.points, (a + b + c) / 3.0),
                            "{}: {t:?} lies outside",
                            def.id
                        );
                    }
                }
                assert!(
                    (covered - outline).abs() <= outline * 1e-4,
                    "{}: triangles cover {covered}, the outline {outline}",
                    def.id
                );
                assert!(polygon_contains(&shape.points, shape.inside), "{}", def.id);
                assert_eq!(
                    mesh.province_at(shape.settlement).map(|p| p.0),
                    map.province_index(&def.id)
                );
                triangles += shape.triangles.len();
            }
            assert_eq!(triangles, mesh.triangle_count());
            seen.push((map.id.as_str().to_string(), mesh.provinces.len(), triangles));
        }
        seen.sort();
        assert_eq!(
            seen,
            vec![
                ("c30:generated".to_string(), 90, 326),
                ("rome:mediterranean".to_string(), 20, 99),
            ]
        );
    }
}
