//! Hit testing (T1-061) against a real `BattleWorld` built from the
//! flagship content: only the local player's regiments are pickable, a
//! click lands on the nearest soldier, a box takes every regiment with a
//! soldier inside it, and double-click-by-type follows the unit type.
//! `RegimentId`s are assigned in spawn order from 0 (the setup `id` is
//! only the file's label).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use glam::Vec2;
use il_core::{PlayerId, RegimentId, Scalar, V2};
use il_sim_battle::{BattleFrame, BattleSetup, BattleWorld};
use il_ui::{own_regiments, owned, pick_regiment, regiments_in_box, regiments_of_type_on_screen};

const SCREEN: Vec2 = Vec2::new(1280.0, 800.0);
/// A top-down test projection: 10 px per metre, world y up, screen y down.
const PPM: f32 = 10.0;

fn project(w: V2) -> Vec2 {
    Vec2::new(
        w.x.to_f32_render() * PPM,
        SCREEN.y - w.y.to_f32_render() * PPM,
    )
}

fn world() -> BattleWorld {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
    let regs = Arc::new(il_data::load_roots(&[root]).unwrap_or_else(|e| panic!("{e}")));
    let setup: BattleSetup = json5::from_str(
        r#"{
          map_id: "rome:test_field",
          seed: 7,
          sides: [
            { faction: "rome:rome", player: 0, deployment_zone: 0,
              general: { unit_type: "rome:general", name_key: "g0" },
              regiments: [
                { id: 1, unit_type: "rome:hastati", count: 12, position: [20, 20], facing_deg: 90 },
                { id: 2, unit_type: "rome:hastati", count: 12, position: [60, 20], facing_deg: 90 },
                { id: 3, unit_type: "rome:velites", count: 12, position: [100, 20], facing_deg: 90 },
              ] },
            { faction: "rome:rome", player: 1, deployment_zone: 1,
              general: { unit_type: "rome:general", name_key: "g1" },
              regiments: [
                { id: 4, unit_type: "rome:hastati", count: 12, position: [20, 60], facing_deg: 270 },
              ] },
          ],
        }"#,
    )
    .expect("setup parses");
    BattleWorld::new(&setup, regs).expect("world builds")
}

fn ids(set: &BTreeSet<RegimentId>) -> Vec<u32> {
    set.iter().map(|r| r.0).collect()
}

/// Screen position of the first soldier of `regiment`.
fn a_soldier_of(view: &BattleFrame, regiment: u32) -> Vec2 {
    let s = view
        .soldiers_unordered()
        .filter(|s| s.regiment == RegimentId(regiment))
        .min_by_key(|s| s.id)
        .expect("regiment has soldiers");
    project(s.pos)
}

#[test]
fn only_the_local_players_regiments_are_pickable() {
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    assert_eq!(ids(&own_regiments(&view, PlayerId(0))), [0, 1, 2]);
    assert_eq!(ids(&own_regiments(&view, PlayerId(1))), [3]);
    assert!(owned(&view, RegimentId(3), PlayerId(1)));
    assert!(!owned(&view, RegimentId(3), PlayerId(0)));

    let on_enemy = a_soldier_of(&view, 3);
    assert_eq!(
        pick_regiment(&view, &project, PPM, PlayerId(0), on_enemy),
        None
    );
    assert_eq!(
        pick_regiment(&view, &project, PPM, PlayerId(1), on_enemy),
        Some(RegimentId(3))
    );
}

#[test]
fn click_hits_the_nearest_soldier_within_its_circle_and_misses_open_ground() {
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let p = a_soldier_of(&view, 1);
    assert_eq!(
        pick_regiment(&view, &project, PPM, PlayerId(0), p),
        Some(RegimentId(1))
    );
    // Sprites stand on their ground point: a little above still hits.
    assert_eq!(
        pick_regiment(&view, &project, PPM, PlayerId(0), p - Vec2::new(0.0, 5.0)),
        Some(RegimentId(1))
    );
    // Far from everyone.
    assert_eq!(
        pick_regiment(&view, &project, PPM, PlayerId(0), Vec2::new(1200.0, 20.0)),
        None
    );
}

#[test]
fn box_select_takes_every_regiment_with_a_soldier_inside() {
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    // Regiments 0 and 1 stand at x = 20 m and 60 m; a box over 0..80 m and
    // 0..40 m spans both but not the velites at 100 m nor the enemy at y = 60 m.
    let a = project(V2::new(S(0.0), S(40.0)));
    let b = project(V2::new(S(80.0), S(0.0)));
    assert_eq!(
        ids(&regiments_in_box(&view, &project, PlayerId(0), a, b)),
        [0, 1]
    );
    // Corner order does not matter.
    assert_eq!(
        ids(&regiments_in_box(&view, &project, PlayerId(0), b, a)),
        [0, 1]
    );
    // A taller box also covers the enemy at y = 60 m, which only player 1 gets.
    let c = project(V2::new(S(0.0), S(80.0)));
    assert_eq!(
        ids(&regiments_in_box(&view, &project, PlayerId(0), c, b)),
        [0, 1]
    );
    assert_eq!(
        ids(&regiments_in_box(&view, &project, PlayerId(1), c, b)),
        [3]
    );
}

#[test]
fn double_click_selects_the_type_on_screen() {
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let hastati = regiments_of_type_on_screen(&view, &project, PlayerId(0), RegimentId(0), SCREEN);
    assert_eq!(ids(&hastati), [0, 1]);
    let velites = regiments_of_type_on_screen(&view, &project, PlayerId(0), RegimentId(2), SCREEN);
    assert_eq!(ids(&velites), [2]);
    // A screen that ends before regiment 1 (x = 60 m = 600 px) leaves it out.
    let narrow = Vec2::new(400.0, SCREEN.y);
    let near = regiments_of_type_on_screen(&view, &project, PlayerId(0), RegimentId(0), narrow);
    assert_eq!(ids(&near), [0]);
    // Someone else's regiment yields nothing.
    assert!(
        regiments_of_type_on_screen(&view, &project, PlayerId(0), RegimentId(3), SCREEN).is_empty()
    );
}

#[allow(non_snake_case)]
fn S(v: f32) -> il_core::S {
    il_core::S::from_f32_data(v)
}

/// T2-090 (plan I5): a right-click on a visible enemy finds its regiment;
/// own regiments and hidden enemies are never returned.
#[test]
fn enemy_picking_takes_visible_enemies_only() {
    use il_ui::pick_enemy_regiment;
    let world = world();
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    let on_enemy = a_soldier_of(&view, 3);
    // Side 0 sees regiment 3 forty metres away.
    assert!(view.visible(0, RegimentId(3)));
    assert_eq!(
        pick_enemy_regiment(&view, &project, PPM, 0, on_enemy),
        Some(RegimentId(3))
    );
    // Our own soldiers are not enemies.
    let on_own = a_soldier_of(&view, 1);
    assert_eq!(pick_enemy_regiment(&view, &project, PPM, 0, on_own), None);
    // From side 1 the roles swap.
    assert_eq!(
        pick_enemy_regiment(&view, &project, PPM, 1, on_own),
        Some(RegimentId(1))
    );
    assert_eq!(pick_enemy_regiment(&view, &project, PPM, 1, on_enemy), None);
    // Open ground.
    assert_eq!(
        pick_enemy_regiment(&view, &project, PPM, 0, Vec2::new(1200.0, 20.0)),
        None
    );
}

/// A hidden enemy (far beyond the line of sight) cannot be picked even with
/// the cursor on one of its soldiers.
#[test]
fn a_hidden_enemy_is_not_pickable() {
    use il_ui::pick_enemy_regiment;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
    let regs = Arc::new(il_data::load_roots(&[root]).unwrap_or_else(|e| panic!("{e}")));
    let setup: BattleSetup = json5::from_str(
        r#"{
          map_id: "rome:test_field",
          seed: 7,
          sides: [
            { faction: "rome:rome", player: 0, deployment_zone: 0,
              general: { unit_type: "rome:general", name_key: "g0" },
              regiments: [
                { id: 1, unit_type: "rome:hastati", count: 12, position: [40, 40], facing_deg: 90 },
              ] },
            { faction: "rome:rome", player: 1, deployment_zone: 1,
              general: { unit_type: "rome:general", name_key: "g1" },
              regiments: [
                { id: 4, unit_type: "rome:hastati", count: 12, position: [760, 560], facing_deg: 270 },
              ] },
          ],
        }"#,
    )
    .expect("setup parses");
    let world = BattleWorld::new(&setup, regs).expect("world builds");
    let view = il_sim_battle::BattleFrame::capture(&world, il_sim_battle::FrameDetail::ALL);
    assert!(
        !view.visible(0, RegimentId(1)),
        "900 m away is out of sight"
    );
    let on_enemy = a_soldier_of(&view, 1);
    assert_eq!(pick_enemy_regiment(&view, &project, PPM, 0, on_enemy), None);
}

/// T5-050: on the flagship's campaign map every settlement is picked as
/// its own province, the sea as none, and an army's marker before the
/// province under it.
#[test]
fn a_point_of_the_campaign_map_is_its_province_and_a_marker_wins() {
    use il_core::{ArmyId, ProvinceId};
    use il_ui::{CampaignPick, pick_army, pick_campaign, pick_province};

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
    let regs = il_data::load_roots(&[root]).unwrap_or_else(|e| panic!("{e}"));
    let map = regs
        .campaign_maps
        .iter()
        .map(|(_, m)| m)
        .find(|m| m.id.as_str() == "rome:mediterranean")
        .expect("the flagship's campaign map");
    for (i, p) in map.provinces.iter().enumerate() {
        let at = Vec2::new(
            p.settlement.at.x.to_f32_render(),
            p.settlement.at.y.to_f32_render(),
        );
        assert_eq!(
            pick_province(map, at),
            Some(ProvinceId(i as u16)),
            "{}",
            p.id
        );
    }
    // Beyond the map's edge is no province.
    assert_eq!(pick_province(map, Vec2::new(-50.0, -50.0)), None);

    let half = Vec2::new(8.0, 13.0);
    let markers = [
        (ArmyId(3), Vec2::new(100.0, 100.0)),
        (ArmyId(5), Vec2::new(110.0, 100.0)),
    ];
    // Where two markers overlap, the one drawn last is on top.
    assert_eq!(
        pick_army(&markers, half, Vec2::new(105.0, 100.0)),
        Some(ArmyId(5))
    );
    assert_eq!(
        pick_army(&markers, half, Vec2::new(93.0, 110.0)),
        Some(ArmyId(3))
    );
    assert_eq!(pick_army(&markers, half, Vec2::new(140.0, 100.0)), None);
    let town = &map.provinces[0].settlement.at;
    let at = Vec2::new(town.x.to_f32_render(), town.y.to_f32_render());
    assert_eq!(
        pick_campaign(map, at, &markers, half, Vec2::new(105.0, 100.0)),
        Some(CampaignPick::Army(ArmyId(5)))
    );
    assert_eq!(
        pick_campaign(map, at, &markers, half, Vec2::new(400.0, 400.0)),
        Some(CampaignPick::Province(ProvinceId(0)))
    );
    assert_eq!(
        pick_campaign(
            map,
            Vec2::new(-50.0, -50.0),
            &markers,
            half,
            Vec2::new(400.0, 400.0)
        ),
        None
    );
}
