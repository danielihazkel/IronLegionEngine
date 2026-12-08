//! One battle frame, from the simulation's frame to the scenes the renderer
//! draws (T4-030, TDD §15): the render snapshot, the line scene (deployment
//! outlines, ghosts, projectiles, debug overlays) and the sprite scene.
//!
//! The window's frame loop and the capture command both call
//! [`build_battle_scene`], so a capture draws what the application draws.
//! Everything the frame depends on is an input: the clock (`alpha`, `time`),
//! the camera, the detail thresholds and the overlay flags. Nothing here
//! reads the `dev` feature, so overlays draw in any build that asks.

use std::collections::BTreeSet;

use glam::Vec2;
use il_core::{RegimentId, Scalar};
use il_data::Registries;
use il_render::{
    AtlasId, Camera, Corpse, DebugFlags, LineScene, RenderSnapshot, SetAtlas, SideColours,
    SnapshotInput, SpriteScene, build_debug_lines, build_snapshot, deployment_outlines,
    ghost_markers, scene_from_snapshot,
};
use il_sim_battle::{BattleFrame, FrameDetail};

/// Colour of a projectile segment (pale wood on any ground).
const PROJECTILE_COLOUR: [u8; 4] = [236, 224, 186, 255];

/// What one battle frame is built from.
pub struct SceneInputs<'a> {
    pub view: &'a BattleFrame,
    pub regs: &'a Registries,
    pub camera: Camera,
    /// The target's size in pixels.
    pub screen: Vec2,
    /// Interpolation toward this tick, `[0, 1)`; 1 draws the tick exactly.
    pub alpha: f32,
    /// Seconds on the animation clock (the walk cycle at the detailed tier).
    pub time: f32,
    pub selected: &'a BTreeSet<RegimentId>,
    pub corpses: &'a [Corpse],
    /// The side whose fog of war applies (SIM-VIS-004); `None` draws all.
    pub observer_side: Option<u8>,
    /// The detail thresholds (REQ-RNDR-004).
    pub detail_z1: f32,
    pub detail_z2: f32,
    /// Registry index of the aggregation block sheet (T3-031).
    pub block_set: Option<u16>,
    /// One atlas per sprite set, in registry order.
    pub atlases: &'a [AtlasId],
    /// The colour each side is drawn in (T4-044).
    pub side_colours: &'a SideColours,
    /// The debug overlays to draw; the default draws none.
    pub debug: DebugFlags,
    /// The side the flow and line-of-sight overlays show.
    pub flow_side: u8,
}

/// Metres added around the regiments when the starting camera frames them.
pub const CAMERA_FIT_MARGIN_M: f32 = 60.0;

/// The camera a battle opens with: centred on the bounding box of every
/// regiment's anchor, zoomed out (never past the default) until the box
/// fits the screen with a margin. The window's first frame and a measured
/// run without a window (T4-032) both start here.
pub fn first_camera(view: &BattleFrame, screen: Vec2) -> Camera {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for r in view.regiments() {
        let a = Vec2::new(
            r.anchor_pos.x.to_f32_render(),
            r.anchor_pos.y.to_f32_render(),
        );
        min = min.min(a);
        max = max.max(a);
    }
    let mut camera = if min.x.is_finite() {
        Camera::fit(
            min,
            max,
            screen,
            CAMERA_FIT_MARGIN_M,
            Camera::DEFAULT_ZOOM,
            0,
        )
    } else {
        Camera::new(Vec2::ZERO)
    };
    camera.zoom = camera.zoom.clamp(Camera::MIN_ZOOM, Camera::MAX_ZOOM);
    camera
}

/// Where a measured run looks (T4-032): the anchor of the living regiment
/// nearest the centre of mass of every living soldier, which in a fight is
/// a regiment in the melee. A close zoom step aimed at the middle of the
/// armies' bounding box would as often measure the empty ground between
/// them. `None` when nobody is left.
pub fn battle_focus(view: &BattleFrame) -> Option<Vec2> {
    let anchor = |r: &il_sim_battle::RegimentRow| {
        Vec2::new(
            r.anchor_pos.x.to_f32_render(),
            r.anchor_pos.y.to_f32_render(),
        )
    };
    let mut sum = Vec2::ZERO;
    let mut soldiers = 0.0;
    for r in view.regiments().filter(|r| r.soldier_count > 0) {
        let n = r.soldier_count as f32;
        sum += anchor(&r) * n;
        soldiers += n;
    }
    if soldiers <= 0.0 {
        return None;
    }
    let centre = sum / soldiers;
    // Ties go to the first regiment in id order, so the choice is stable.
    let mut best: Option<(f32, Vec2)> = None;
    for r in view.regiments().filter(|r| r.soldier_count > 0) {
        let at = anchor(&r);
        let d = at.distance_squared(centre);
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, at));
        }
    }
    best.map(|(_, at)| at)
}

/// The frame detail the simulation must copy out for `flags` to be drawn.
pub fn frame_detail(flags: DebugFlags) -> FrameDetail {
    FrameDetail {
        formation: flags.slots || flags.paths,
        paths: flags.paths,
        spatial: flags.spatial_cells,
        ai: flags.ai,
    }
}

/// Clears and refills the three buffers for one frame.
pub fn build_battle_scene(
    inputs: &SceneInputs<'_>,
    snapshot: &mut RenderSnapshot,
    sprites: &mut SpriteScene,
    lines: &mut LineScene,
) {
    let (view, camera, screen) = (inputs.view, inputs.camera, inputs.screen);
    let input = SnapshotInput {
        alpha: inputs.alpha,
        camera,
        screen,
        selected: inputs.selected,
        corpses: inputs.corpses,
        observer_side: inputs.observer_side,
        detail_z1: inputs.detail_z1,
        detail_z2: inputs.detail_z2,
        block_set: inputs.block_set,
    };
    build_snapshot(view, &input, snapshot);
    lines.clear();
    deployment_outlines(view.map(), &camera, screen, inputs.side_colours, lines);
    ghost_markers(view.map(), &snapshot.ghosts, &camera, screen, lines);
    // Projectiles as short lifted segments (T2-031, plan decision 9).
    for p in &snapshot.projectiles {
        let a = camera.world_to_screen(Vec2::from(p.a), p.height, screen);
        let b = camera.world_to_screen(Vec2::from(p.b), p.height, screen);
        lines.segment(a, b, PROJECTILE_COLOUR);
    }
    // Returns at once when no overlay is on.
    build_debug_lines(
        view,
        inputs.debug,
        inputs.flow_side,
        &camera,
        screen,
        inputs.side_colours,
        lines,
    );
    // One atlas per sprite set, in registry order (`load_atlases`).
    let sets: Vec<SetAtlas<'_>> = inputs
        .atlases
        .iter()
        .zip(inputs.regs.sprite_sets.iter())
        .map(|(id, (_, set))| SetAtlas { atlas: *id, set })
        .collect();
    let block_atlas = inputs
        .block_set
        .and_then(|i| inputs.atlases.get(usize::from(i)).copied());
    scene_from_snapshot(
        snapshot,
        screen,
        inputs.time,
        &sets,
        block_atlas,
        inputs.side_colours,
        sprites,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_detail_follows_the_overlays_that_need_it() {
        assert_eq!(frame_detail(DebugFlags::default()), FrameDetail::default());
        let paths = frame_detail(DebugFlags {
            paths: true,
            ..DebugFlags::default()
        });
        assert!(paths.formation && paths.paths && !paths.spatial && !paths.ai);
        let slots = frame_detail(DebugFlags {
            slots: true,
            ..DebugFlags::default()
        });
        assert!(slots.formation && !slots.paths);
        let rest = frame_detail(DebugFlags {
            spatial_cells: true,
            ai: true,
            morale: true,
            ..DebugFlags::default()
        });
        assert!(!rest.formation && rest.spatial && rest.ai);
    }
}
