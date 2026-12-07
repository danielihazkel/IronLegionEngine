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
use il_core::RegimentId;
use il_data::Registries;
use il_render::{
    AtlasId, Camera, Corpse, DebugFlags, LineScene, RenderSnapshot, SetAtlas, SnapshotInput,
    SpriteScene, build_debug_lines, build_snapshot, deployment_outlines, ghost_markers,
    scene_from_snapshot,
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
    /// The debug overlays to draw; the default draws none.
    pub debug: DebugFlags,
    /// The side the flow and line-of-sight overlays show.
    pub flow_side: u8,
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
    deployment_outlines(view.map(), &camera, screen, lines);
    ghost_markers(view.map(), &snapshot.ghosts, &camera, screen, lines);
    // Projectiles as short lifted segments (T2-031, plan decision 9).
    for p in &snapshot.projectiles {
        let a = camera.world_to_screen(Vec2::from(p.a), p.height, screen);
        let b = camera.world_to_screen(Vec2::from(p.b), p.height, screen);
        lines.segment(a, b, PROJECTILE_COLOUR);
    }
    // Returns at once when no overlay is on.
    build_debug_lines(view, inputs.debug, inputs.flow_side, &camera, screen, lines);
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
    scene_from_snapshot(snapshot, screen, inputs.time, &sets, block_atlas, sprites);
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
