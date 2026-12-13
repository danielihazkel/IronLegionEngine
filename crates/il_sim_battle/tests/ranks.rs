//! T5-086 (SIM-FORM-001, Modding SDK §4.13): a scenario's regiment may name
//! the depth it spawns in. Twenty-four men in a line of two ranks stand
//! twelve files wide; a regiment that names no depth spawns as it always
//! did; the depth survives a snapshot and is left out of a scenario that
//! does not name it.

mod common;

use il_core::RegimentId;
use il_sim_battle::components::FormationState;
use il_sim_battle::resources::Ids;
use il_sim_battle::{BattleWorld, RegimentSetup, Scenario, Snapshot};

/// A scenario as a file holds it. Side 0's first regiment carries the
/// general; the regiments under test are the ones after it.
const SCENARIO: &str = r#"{
  map_id: "rome:test_field",
  seed: 5,
  sides: [
    {
      faction: "rome:rome", player: 0, deployment_zone: 0,
      general: { unit_type: "rome:general", rank: 1, name_key: "rome.generals.placeholder" },
      regiments: [
        { id: 1, unit_type: "rome:hastati", count: 80, formation: "rome:line", position: [200, 150], facing_deg: 90 },
        // Two ranks: twelve files.
        { id: 2, unit_type: "rome:hastati", count: 24, formation: "rome:line", position: [300, 150], facing_deg: 90, ranks: 2 },
        // No depth named: the template's default of four, six files.
        { id: 3, unit_type: "rome:hastati", count: 24, formation: "rome:line", position: [400, 150], facing_deg: 90 },
        // More ranks than the line allows (16): clamped, as an order is.
        { id: 4, unit_type: "rome:hastati", count: 64, formation: "rome:line", position: [500, 150], facing_deg: 90, ranks: 40 },
        // More ranks than men: a single file.
        { id: 5, unit_type: "rome:hastati", count: 3, formation: "rome:line", position: [600, 150], facing_deg: 90, ranks: 8 },
      ],
    },
    {
      faction: "rome:rome", player: 1, deployment_zone: 1,
      general: { unit_type: "rome:general", rank: 1, name_key: "rome.generals.placeholder" },
      regiments: [
        { id: 6, unit_type: "rome:hastati", count: 80, formation: "rome:line", position: [400, 450], facing_deg: 270 },
      ],
    },
  ],
}"#;

fn scenario() -> Scenario {
    json5::from_str(SCENARIO).expect("the scenario reads")
}

/// `(ranks, files)` of regiment `rid`.
fn shape(w: &BattleWorld, rid: u32) -> (u8, u16) {
    let entity = w
        .ecs()
        .resource::<Ids>()
        .regiment_entity(RegimentId(rid))
        .unwrap();
    let state = w.ecs().get::<FormationState>(entity).unwrap();
    (state.ranks, state.files)
}

#[test]
fn a_regiment_spawns_in_the_depth_its_scenario_names() {
    let scenario = scenario();
    let regiments = &scenario.setup.sides[0].regiments;
    assert_eq!(regiments[1].ranks, Some(2));
    assert_eq!(regiments[2].ranks, None);
    let w = BattleWorld::new(&scenario.setup, common::regs()).unwrap();
    // Twenty-four in two ranks: twelve files.
    assert_eq!(shape(&w, 1), (2, 12));
    // As before the field: the line's default depth.
    assert_eq!(shape(&w, 2), (4, 6));
    // The request is clamped to the template and to the men there are.
    assert_eq!(shape(&w, 3), (16, 4));
    assert_eq!(shape(&w, 4), (3, 1));
}

/// The depth is kept while the regiment stands and through a snapshot,
/// whose setup carries the field (snapshot version 12).
#[test]
fn the_depth_holds_and_is_carried_by_a_snapshot() {
    let scenario = scenario();
    let mut w = BattleWorld::new(&scenario.setup, common::regs()).unwrap();
    for _ in 0..40 {
        w.step(&[]);
    }
    assert_eq!(shape(&w, 1), (2, 12));
    let snapshot = w.snapshot();
    let read = Snapshot::from_bytes(&snapshot.to_bytes()).expect("the snapshot reads");
    assert_eq!(read.setup, scenario.setup);
    assert_eq!(read.setup.sides[0].regiments[1].ranks, Some(2));
    let mut restored = BattleWorld::restore(&read, common::regs()).expect("it restores");
    assert_eq!(shape(&restored, 1), (2, 12));
    for _ in 0..20 {
        w.step(&[]);
        restored.step(&[]);
    }
    assert_eq!(w.hash(), restored.hash());
}

/// A scenario that names no depth is written without the field, so the
/// files and the play protocol's setups read as they did.
#[test]
fn a_setup_without_a_depth_is_written_without_the_field() {
    let plain = RegimentSetup::single(1, common::cid("rome:hastati"), 80);
    let written = serde_json::to_value(&plain).unwrap();
    assert!(written.get("ranks").is_none(), "{written}");
    let deep = RegimentSetup {
        ranks: Some(6),
        ..plain.clone()
    };
    let written = serde_json::to_value(&deep).unwrap();
    assert_eq!(written["ranks"], 6);
    let read: RegimentSetup = serde_json::from_value(written).unwrap();
    assert_eq!(read, deep);
}
