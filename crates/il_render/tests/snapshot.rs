//! `build_snapshot` (T1-052): interpolation, culling and side lookup against
//! a real `BattleWorld` built from the flagship content; the LOD tiers and
//! the aggregation blocks (T3-031).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use glam::Vec2;
use il_core::{S, Scalar, SoldierId, Tick, V2};
use il_data::Registries;
use il_render::{
    Camera, Corpse, DETAIL_Z1, DETAIL_Z2, DetailTier, RenderSnapshot, SnapshotInput, build_snapshot,
};
use il_sim_battle::components::{Fsm, SoldierState};
use il_sim_battle::{BattleSetup, BattleWorld};

const SCREEN: Vec2 = Vec2::new(1280.0, 800.0);

fn world() -> BattleWorld {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
    let regs = Arc::new(Registries::load_root(&root).expect("game content loads"));
    let setup: BattleSetup = json5::from_str(
        r#"{
          map_id: "rome:test_field",
          seed: 7,
          sides: [
            { faction: "rome:rome", player: 0, deployment_zone: 0,
              general: { unit_type: "rome:general", name_key: "g0" },
              regiments: [ { id: 1, unit_type: "rome:hastati", count: 6, position: [300, 150], facing_deg: 0 } ] },
            { faction: "rome:rome", player: 1, deployment_zone: 1,
              general: { unit_type: "rome:general", name_key: "g1" },
              regiments: [ { id: 2, unit_type: "rome:hastati", count: 6, position: [340, 150], facing_deg: 180 } ] },
          ],
        }"#,
    )
    .expect("setup parses");
    BattleWorld::new(&setup, regs).expect("world builds")
}

fn input(
    camera: Camera,
    alpha: f32,
    selected: &BTreeSet<il_core::RegimentId>,
) -> SnapshotInput<'_> {
    SnapshotInput {
        alpha,
        camera,
        screen: SCREEN,
        selected,
        corpses: &[],
        observer_side: None,
        detail_z1: DETAIL_Z1,
        detail_z2: DETAIL_Z2,
        block_set: None,
    }
}

/// The block sheet's registry index (`rome:sprites_blocks`, T3-031).
fn block_set(world: &BattleWorld) -> Option<u16> {
    il_render::block_set_index(world.registries())
}

fn corpses(n: u32) -> Vec<Corpse> {
    (0..n)
        .map(|i| Corpse {
            id: SoldierId(i),
            pos: [320.0, 150.0],
            side: 0,
            sprite_set: 0,
            facing8: 0,
            died: Tick(0),
        })
        .collect()
}

/// T3-031: at the aggregation tier every regiment in formation is one block
/// with its living count, no soldier draws, and a routing soldier still
/// draws as a sprite while its block counts one fewer.
#[test]
fn far_zoom_aggregates_regiments_into_blocks_and_keeps_stragglers() {
    let mut world = world();
    let blocks = block_set(&world).expect("the flagship content has a block sheet");
    let rows: Vec<_> = world.view().regiments().collect();
    let selected = BTreeSet::from([rows[0].id]);
    let mut camera = Camera::new(Vec2::new(320.0, 150.0));
    camera.zoom = 4.0;
    let mut far = RenderSnapshot::default();
    let mut inp = input(camera, 0.0, &selected);
    inp.block_set = Some(blocks);
    build_snapshot(
        &il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL),
        &inp,
        &mut far,
    );
    assert_eq!(far.tier, DetailTier::Aggregation);
    assert!(far.soldiers.is_empty(), "nobody draws as a sprite");
    assert_eq!(far.blocks.len(), 2);
    assert_eq!(far.counts.blocks, 2);
    assert_eq!(far.counts.visible_soldiers, 0);
    assert_eq!(far.counts.soldiers, 14);
    for (b, r) in far.blocks.iter().zip(&rows) {
        assert_eq!(b.count, 7, "six soldiers and the general");
        assert_eq!(b.ranks, r.ranks);
        assert_eq!(b.files, r.files);
        assert_eq!(b.capacity, u16::from(r.ranks) * r.files);
        assert!(b.spacing[0] > 0.0 && b.spacing[1] > 0.0);
        assert_eq!(b.side, r.side);
    }
    assert!(far.blocks[0].selected && !far.blocks[1].selected);
    // T4-030: what was drawn is recorded per regiment.
    assert!(
        far.regiments
            .iter()
            .all(|r| r.drawn_block && r.drawn_soldiers == 0)
    );

    // Without a block sheet the far tier falls back to reduced sprites.
    inp.block_set = None;
    build_snapshot(
        &il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL),
        &inp,
        &mut far,
    );
    assert_eq!(far.tier, DetailTier::Aggregation);
    assert_eq!(far.soldiers.len(), 14);
    assert!(far.blocks.is_empty());
    assert!(
        far.regiments
            .iter()
            .all(|r| !r.drawn_block && r.drawn_soldiers == 7)
    );

    // One soldier routs: it draws, its block counts six.
    let routed = {
        let ecs = world.ecs_mut();
        let mut q = ecs.query::<(&il_sim_battle::components::Soldier, &mut Fsm)>();
        let (s, mut fsm) = q.iter_mut(ecs).next().expect("a soldier");
        fsm.state = SoldierState::Routing;
        s.regiment
    };
    world.recompute_hash();
    inp.block_set = Some(blocks);
    build_snapshot(
        &il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL),
        &inp,
        &mut far,
    );
    assert_eq!(far.soldiers.len(), 1, "the router draws as a sprite");
    let regiments = &far.regiments;
    let i = regiments.iter().position(|r| r.id == routed).unwrap();
    let block = far
        .blocks
        .iter()
        .find(|b| b.anchor == regiments[i].anchor)
        .expect("the router's regiment still has a block");
    assert_eq!(block.count, 6);
    assert_eq!(regiments[i].drawn_soldiers, 1);
    assert!(regiments.iter().all(|r| r.drawn_block));
    assert_eq!(
        far.blocks.iter().map(|b| u32::from(b.count)).sum::<u32>(),
        13
    );
}

/// T3-031 (REQ-RNDR-009): corpses thin to every fourth at the reduced tier
/// and vanish at the aggregation tier; the detailed tier draws them all.
#[test]
fn corpses_thin_with_the_tier() {
    let world = world();
    let blocks = block_set(&world);
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let selected = BTreeSet::new();
    let corpses = corpses(8);
    let mut snap = RenderSnapshot::default();
    let mut camera = Camera::new(Vec2::new(320.0, 150.0));

    camera.zoom = Camera::MAX_ZOOM;
    let mut inp = input(camera, 0.0, &selected);
    inp.corpses = &corpses;
    build_snapshot(&view, &inp, &mut snap);
    assert_eq!(snap.tier, DetailTier::Detailed);
    assert_eq!(snap.soldiers.iter().filter(|s| s.corpse).count(), 8);
    assert_eq!(snap.counts.corpses, 8);
    assert_eq!(
        snap.counts.visible_soldiers, 8,
        "this close only the corpses at the centre are in view"
    );

    camera.zoom = Camera::DEFAULT_ZOOM;
    let mut inp = input(camera, 0.0, &selected);
    inp.corpses = &corpses;
    build_snapshot(&view, &inp, &mut snap);
    assert_eq!(snap.tier, DetailTier::Reduced);
    assert_eq!(
        snap.soldiers.iter().filter(|s| s.corpse).count(),
        2,
        "ids 0 and 4"
    );
    assert_eq!(snap.soldiers.iter().filter(|s| !s.corpse).count(), 14);
    assert_eq!(snap.counts.corpses, 2);
    assert_eq!(snap.counts.visible_soldiers, 16);
    assert_eq!(
        snap.regiments.iter().map(|r| r.drawn_soldiers).sum::<u32>(),
        14,
        "a corpse belongs to no regiment's drawn count"
    );

    camera.zoom = 4.0;
    let mut inp = input(camera, 0.0, &selected);
    inp.corpses = &corpses;
    inp.block_set = blocks;
    build_snapshot(&view, &inp, &mut snap);
    assert_eq!(snap.tier, DetailTier::Aggregation);
    assert!(snap.soldiers.is_empty());
    assert_eq!(snap.counts.corpses, 0);
}

/// T4-030: `alpha = 1` draws the tick exactly. The blend `prev + (cur −
/// prev) × 1` rounds, and a capture's counts are checked against positions
/// taken straight from the simulation.
#[test]
fn alpha_one_is_the_ticks_own_position() {
    let mut world = world();
    // An offset with no short binary form, so the blend would round.
    let third = S::from_i32(1) / S::from_i32(3);
    world.debug_translate_all(V2::new(third, third), None);
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let selected = BTreeSet::new();
    let mut snap = RenderSnapshot::default();
    build_snapshot(
        &view,
        &input(Camera::new(Vec2::new(320.0, 150.0)), 1.0, &selected),
        &mut snap,
    );
    let rows: Vec<_> = view.soldiers_unordered().collect();
    assert_eq!(snap.soldiers.len(), rows.len());
    for (drawn, row) in snap.soldiers.iter().zip(&rows) {
        assert_eq!(
            drawn.pos,
            [row.pos.x.to_f32_render(), row.pos.y.to_f32_render()]
        );
        assert!(drawn.moving);
    }
}

/// T4-030: a block is culled by its centre. The anchor is the middle of the
/// front rank and the ranks stand behind it, so with the anchor just out of
/// reach the block still lies partly inside the view and must be drawn.
#[test]
fn a_block_whose_anchor_is_out_of_view_still_draws_when_its_ranks_reach_in() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
    let regs = Arc::new(Registries::load_root(&root).expect("game content loads"));
    // Sixty men facing +x: the ranks stand behind the anchor, toward −x.
    let setup: BattleSetup = json5::from_str(
        r#"{
          map_id: "rome:test_field",
          seed: 7,
          sides: [
            { faction: "rome:rome", player: 0, deployment_zone: 0,
              general: { unit_type: "rome:general", name_key: "g0" },
              regiments: [ { id: 1, unit_type: "rome:hastati", count: 60, position: [300, 150], facing_deg: 0 } ] },
            { faction: "rome:rome", player: 1, deployment_zone: 1,
              general: { unit_type: "rome:general", name_key: "g1" },
              regiments: [ { id: 2, unit_type: "rome:hastati", count: 6, position: [300, 400], facing_deg: 180 } ] },
          ],
        }"#,
    )
    .expect("setup parses");
    let world = BattleWorld::new(&setup, regs).expect("world builds");
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let selected = BTreeSet::new();
    let block_sheet = block_set(&world);

    // The block's geometry, from a frame that holds it whole.
    let mut camera = Camera::new(Vec2::new(300.0, 150.0));
    camera.zoom = 4.0;
    let mut inp = input(camera, 1.0, &selected);
    inp.block_set = block_sheet;
    let mut snap = RenderSnapshot::default();
    build_snapshot(&view, &inp, &mut snap);
    let b = snap.blocks[0];
    assert!(b.ranks > 1, "the block is more than one rank deep");
    let (w, d) = (
        f32::from(b.files) * b.spacing[0],
        f32::from(b.ranks) * b.spacing[1],
    );
    let half_diagonal = 0.5 * (w * w + d * d).sqrt();
    let behind = (f32::from(b.ranks) - 1.0) * b.spacing[1] * 0.5;
    assert!(b.facing.abs() < 1e-3, "facing +x");

    // A view whose right edge, padded, stops between the centre's reach and
    // the anchor's: 160 m is half of 1280 px at zoom 4.
    let reach = 160.0 + il_render::CULL_PAD_METRES + half_diagonal;
    let centre_x = b.anchor[0] - behind;
    camera.center = Vec2::new(centre_x + behind * 0.5 - reach, 150.0);
    let (_, max) = camera.visible_bounds(SCREEN, il_render::CULL_PAD_METRES);
    assert!(
        b.anchor[0] > max.x + half_diagonal,
        "the anchor is out of reach"
    );
    assert!(centre_x < max.x + half_diagonal, "the centre is not");
    let mut inp = input(camera, 1.0, &selected);
    inp.block_set = block_sheet;
    build_snapshot(&view, &inp, &mut snap);
    assert_eq!(snap.blocks.len(), 1);
    assert_eq!(snap.blocks[0].anchor, b.anchor);
    assert!(snap.regiments[0].drawn_block && !snap.regiments[1].drawn_block);

    // A step further and the block is gone.
    camera.center.x -= behind;
    let mut inp = input(camera, 1.0, &selected);
    inp.block_set = block_sheet;
    build_snapshot(&view, &inp, &mut snap);
    assert!(snap.blocks.is_empty());
    assert!(snap.regiments.iter().all(|r| !r.drawn_block));
}

#[test]
fn snapshot_interpolates_between_prev_and_current_positions() {
    let mut world = world();
    let delta = V2::new(S::from_i32(2), S::from_i32(0));
    world.debug_translate_all(delta, None);
    let selected = BTreeSet::new();
    let camera = Camera::new(Vec2::new(320.0, 150.0));
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let ids: Vec<_> = view.soldiers_unordered().map(|s| s.id).collect();

    let mut at0 = RenderSnapshot::default();
    build_snapshot(&view, &input(camera, 0.0, &selected), &mut at0);
    let mut at1 = RenderSnapshot::default();
    build_snapshot(&view, &input(camera, 1.0, &selected), &mut at1);
    let mut half = RenderSnapshot::default();
    build_snapshot(&view, &input(camera, 0.5, &selected), &mut half);

    assert_eq!(at0.soldiers.len(), ids.len());
    assert_eq!(
        at0.counts.visible_soldiers, 14,
        "12 soldiers and two generals"
    );
    assert_eq!(at0.counts.soldiers, 14);
    assert_eq!(at0.counts.regiments, 2);
    for i in 0..ids.len() {
        assert!((at1.soldiers[i].pos[0] - at0.soldiers[i].pos[0] - 2.0).abs() < 1e-4);
        assert!((half.soldiers[i].pos[0] - at0.soldiers[i].pos[0] - 1.0).abs() < 1e-4);
        assert!(at0.soldiers[i].moving);
    }
    let sides: BTreeSet<u8> = at0.soldiers.iter().map(|s| s.side).collect();
    assert_eq!(sides, BTreeSet::from([0, 1]));
    assert_eq!(at0.regiments.len(), 2);
    assert!(!at0.regiments[0].selected);
    assert!(at0.regiments.iter().all(|r| r.drawn_soldiers == 7));
    assert_eq!(at0.counts.corpses, 0);
}

#[test]
fn snapshot_culls_to_the_camera_and_marks_selection() {
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let mut selected = BTreeSet::new();
    selected.insert(view.regiments().next().unwrap().id);

    let mut far = RenderSnapshot::default();
    let mut camera = Camera::new(Vec2::new(5_000.0, 5_000.0));
    camera.zoom = Camera::MAX_ZOOM;
    build_snapshot(&view, &input(camera, 0.0, &selected), &mut far);
    assert_eq!(far.counts.visible_soldiers, 0);
    assert_eq!(
        far.counts.soldiers, 14,
        "counts still cover the whole battle"
    );
    assert_eq!(far.regiments.len(), 2, "regiment blocks are never culled");

    let mut near = RenderSnapshot::default();
    build_snapshot(
        &view,
        &input(Camera::new(Vec2::new(300.0, 150.0)), 0.0, &selected),
        &mut near,
    );
    assert!(near.counts.visible_soldiers >= 6);
    assert!(near.regiments[0].selected && !near.regiments[1].selected);
    assert!(near.soldiers.iter().any(|s| s.selected));
    assert!(near.soldiers.iter().all(|s| !s.moving));
}

#[test]
fn fog_hides_a_regiments_soldiers_and_leaves_a_ghost() {
    // T2-060: with an observer side, a regiment that side does not see
    // draws no soldiers and, while remembered, one ghost at its last anchor.
    let mut world = world();
    let hidden_id = world.view().regiments().nth(1).unwrap().id;
    {
        let ecs = world.ecs_mut();
        ecs.resource_mut::<il_sim_battle::Visibility>().masks[0][1] = false;
    }
    world.recompute_hash();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let selected = BTreeSet::new();
    let camera = Camera::new(Vec2::new(320.0, 150.0));
    let mut all = RenderSnapshot::default();
    build_snapshot(&view, &input(camera, 0.0, &selected), &mut all);
    let mut fogged = RenderSnapshot::default();
    let mut fog_input = input(camera, 0.0, &selected);
    fog_input.observer_side = Some(0);
    build_snapshot(&view, &fog_input, &mut fogged);
    assert_eq!(all.soldiers.len(), 14, "no observer: everything drawn");
    assert!(all.ghosts.is_empty());
    assert_eq!(
        fogged.soldiers.len(),
        7,
        "the hidden regiment's seven are gone"
    );
    assert!(fogged.soldiers.iter().all(|s| s.side == 0));
    assert!(fogged.regiments[0].visible && !fogged.regiments[1].visible);
    assert_eq!(
        fogged.ghosts.len(),
        1,
        "remembered from the spawn-time sighting"
    );
    assert_eq!(fogged.ghosts[0].id, hidden_id);
    assert_eq!(fogged.ghosts[0].count, 7);
    assert_eq!(fogged.counts.visible_soldiers, 7);
    assert_eq!(fogged.regiments[0].drawn_soldiers, 7);
    assert_eq!(fogged.regiments[1].drawn_soldiers, 0);
}
