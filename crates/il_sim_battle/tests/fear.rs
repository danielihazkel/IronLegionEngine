//! T4-071: the `fear` effect (SIM-ABIL-002, SIM-ABIL-003, SIM-MOR-018,
//! SIM-AI-021). A horn blown over an area lays a hostile status on the
//! enemy regiments inside it and on nobody of the blower's side; while it
//! lasts their morale drains at `morale.w.fear`; it ends on its tick; the
//! engine's AI blows only with an enemy inside the area; and all of it is
//! the same at 1 and 8 threads and across a restore taken mid-status.
//! The ability, its unit and its AI action are `tests/mods/fear_and_mire`.

mod common;

use common::cid;
use il_core::{PlayerId, RegimentId, S, Scalar, StateHash, Tick};
use il_sim_battle::components::Statuses;
use il_sim_battle::resources::Ids;
use il_sim_battle::{
    AbilityTarget, BattleEvent, BattleSetup, BattleWorld, Command, CommandKind, FireMode,
    RegimentSetup, SideSetup,
};

const HORN: &str = "dread:horn";

fn regs() -> std::sync::Arc<il_data::Registries> {
    common::regs_with_mod("fear_and_mire")
}

fn at(id: u32, unit: &str, x: f32, y: f32, deg: f32) -> RegimentSetup {
    RegimentSetup {
        formation: Some(cid("rome:line")),
        position: Some([x, y]),
        facing_deg: Some(deg),
        ..RegimentSetup::single(id, cid(unit), 120)
    }
}

/// Side 0: the hornblowers (regiment 0) and a friend 30 m behind them
/// (1). Side 1: hastati 40 m in front of the horn (2) and hastati 120 m
/// from it (3). Nobody moves and nobody throws.
fn field() -> BattleSetup {
    BattleSetup {
        sides: vec![
            common::side(
                0,
                vec![
                    at(1, "dread:hornblower", 300.0, 150.0, 0.0),
                    at(2, "rome:hastati", 270.0, 150.0, 0.0),
                ],
            ),
            common::side(
                1,
                vec![
                    at(3, "rome:hastati", 340.0, 150.0, 180.0),
                    at(4, "rome:hastati", 420.0, 150.0, 180.0),
                ],
            ),
        ],
        ..common::two_sides(1)
    }
}

fn command(tick: u32, player: u8, seq: u16, kind: CommandKind) -> Command {
    Command {
        tick: Tick(tick),
        player: PlayerId(player),
        seq,
        kind,
    }
}

fn hold_fire() -> Vec<Command> {
    let hold = |player, seq, regiments: Vec<u32>| {
        command(
            1,
            player,
            seq,
            CommandKind::FireMode {
                regiments: regiments.into_iter().map(RegimentId).collect(),
                mode: FireMode::Hold,
            },
        )
    };
    vec![hold(0, 0, vec![0, 1]), hold(1, 0, vec![2, 3])]
}

fn blow(tick: u32) -> Command {
    command(
        tick,
        0,
        1,
        CommandKind::UseAbility {
            regiment: RegimentId(0),
            ability: cid(HORN),
            target: AbilityTarget::SelfTarget,
        },
    )
}

fn run(
    w: &mut BattleWorld,
    commands: &[Command],
    until: u32,
    events: &mut Vec<(u32, BattleEvent)>,
) -> Vec<StateHash> {
    let mut hashes = Vec::new();
    while w.tick().0 < until {
        let next = w.tick().next();
        let due: Vec<Command> = commands
            .iter()
            .filter(|c| c.tick == next)
            .cloned()
            .collect();
        let out = w.step(&due);
        assert!(out.rejected.is_empty(), "{:?}", out.rejected);
        hashes.push(w.hash());
        events.extend(out.events.into_iter().map(|e| (next.0, e)));
    }
    hashes
}

fn statuses(w: &BattleWorld, regiment: u32) -> Statuses {
    let e = w
        .ecs()
        .resource::<Ids>()
        .regiment_entity(RegimentId(regiment))
        .unwrap();
    w.ecs().get::<Statuses>(e).unwrap().clone()
}

fn morale(w: &BattleWorld, regiment: u32) -> S {
    w.view().regiment(RegimentId(regiment)).unwrap().morale
}

#[test]
fn fear_reaches_the_enemies_in_the_area_and_nobody_else() {
    let mut w = BattleWorld::new(&field(), regs()).unwrap();
    let mut commands = hold_fire();
    commands.push(blow(1));
    let mut events = Vec::new();
    run(&mut w, &commands, 1, &mut events);
    // One target: the enemy at 40 m. Not the one at 120 m, not the friend
    // behind, not the blowers themselves.
    assert!(events.iter().any(|(t, e)| *t == 1
        && matches!(e, BattleEvent::AbilityUsed { regiment, ability, targets: 1 }
            if *regiment == RegimentId(0) && ability == &cid(HORN))));
    let near = statuses(&w, 2);
    assert_eq!(near.list.len(), 1);
    assert!(near.list[0].hostile && near.mults.fear);
    assert_eq!(near.list[0].remaining, 199, "one tick of the 200 has run");
    for spared in [0, 1, 3] {
        let s = statuses(&w, spared);
        assert!(s.list.is_empty() && !s.mults.fear, "regiment {spared}");
    }
    // It ends on its tick.
    run(&mut w, &commands, 199, &mut events);
    assert!(statuses(&w, 2).mults.fear, "still afraid after tick 199");
    run(&mut w, &commands, 200, &mut events);
    let s = statuses(&w, 2);
    assert!(s.list.is_empty() && !s.mults.fear, "gone after tick 200");
    assert!(events.iter().any(|(t, e)| *t == 200
        && matches!(e, BattleEvent::StatusExpired { regiment, ability }
            if *regiment == RegimentId(2) && ability == &cid(HORN))));
}

#[test]
fn fear_drains_morale_at_its_weight_while_it_lasts() {
    let regs = regs();
    let w_fear = regs.rules.morale.w.fear;
    assert!(w_fear < S::ZERO, "the flagship's fear weight drains");
    let morale_at = |blown: bool| {
        let mut w = BattleWorld::new(&field(), regs.clone()).unwrap();
        let mut commands = hold_fire();
        if blown {
            commands.push(blow(1));
        }
        run(&mut w, &commands, 200, &mut Vec::new());
        [0, 1, 2, 3].map(|r| morale(&w, r))
    };
    let control = morale_at(false);
    let blown = morale_at(true);
    // Ten seconds at the weight, less what the clamp at 0 and the other
    // factors' reaction to a lower state take back: at least three quarters.
    let drop = control[2] - blown[2];
    let full = -w_fear * S::from_i32(10);
    assert!(
        drop >= full * S::from_f32_data(0.75) && drop <= full + S::ONE,
        "control {:?}, blown {:?}, the weight's ten seconds {full:?}",
        control[2],
        blown[2]
    );
    // The blowers' own side loses nothing by it.
    assert!(blown[0] >= control[0] && blown[1] >= control[1]);
    // The enemy outside the area is touched only through its neighbour's
    // state (the allies_near factor), never by the fear itself.
    assert!(control[3] - blown[3] < drop * S::from_f32_data(0.25));
}

#[test]
fn fear_is_deterministic_across_threads_and_a_mid_status_restore() {
    let regs = regs();
    let mut commands = hold_fire();
    commands.push(blow(1));
    let mut events = Vec::new();
    let mut w = BattleWorld::new(&field(), regs.clone()).unwrap();
    let mut hashes = run(&mut w, &commands, 100, &mut events);
    let snap = w.snapshot();
    hashes.extend(run(&mut w, &commands, 400, &mut events));

    let mut w8 = BattleWorld::new(&field(), regs.clone()).unwrap();
    w8.set_threads(8);
    let hashes8 = run(&mut w8, &commands, 400, &mut events);
    if let Some(i) = hashes.iter().zip(&hashes8).position(|(a, b)| a != b) {
        panic!("1 vs 8 threads diverge at tick {}", i + 1);
    }
    let mut restored = BattleWorld::restore(&snap, regs).unwrap();
    assert_eq!(restored.hash(), hashes[99], "restore reproduces tick 100");
    assert!(
        statuses(&restored, 2).mults.fear,
        "the fear flag is derived again on restore"
    );
    let tail = run(&mut restored, &commands, 400, &mut events);
    if let Some(i) = hashes[100..].iter().zip(&tail).position(|(a, b)| a != b) {
        panic!("restored run diverges at tick {}", 101 + i);
    }
}

/// SIM-AI-021: the engine's AI blows an area that only harms when a
/// visible enemy stands inside it, and not before.
#[test]
fn the_ai_blows_only_with_an_enemy_inside_the_area() {
    let side = |player: u8, zone: u8, regiments| SideSetup {
        deployment_zone: zone,
        ..common::side(player, regiments)
    };
    let setup = BattleSetup {
        sides: vec![
            side(
                0,
                0,
                vec![common::regiment(1, "rome:hastati", 120, 350.0, 0.0)],
            ),
            side(
                255,
                1,
                vec![common::regiment(2, "dread:hornblower", 120, 500.0, 180.0)],
            ),
        ],
        ..common::two_sides(1)
    };
    let regs = regs();
    let radius = regs
        .abilities
        .get(regs.abilities.lookup(&cid(HORN)).unwrap())
        .radius;
    let mut w = BattleWorld::new(&setup, regs).unwrap();
    let attack = command(
        1,
        0,
        0,
        CommandKind::AttackRegiment {
            regiments: vec![RegimentId(0)],
            target: RegimentId(1),
        },
    );
    let gap = |w: &BattleWorld| {
        let p = |r| w.view().regiment(RegimentId(r)).unwrap().anchor_pos;
        p(0).distance(p(1))
    };
    let mut blown_at = Vec::new();
    for _ in 0..1_500 {
        let next = w.tick().next();
        let due: Vec<Command> = std::iter::once(&attack)
            .filter(|c| c.tick == next)
            .cloned()
            .collect();
        // The AI decided on the state before this step.
        let before = gap(&w);
        let out = w.step(&due);
        assert!(out.rejected.is_empty(), "{:?}", out.rejected);
        for c in &out.ai_commands {
            if matches!(&c.kind, CommandKind::UseAbility { ability, .. } if ability == &cid(HORN)) {
                blown_at.push((c.tick.0, before));
            }
        }
        common::pin_morale(&mut w);
    }
    assert!(!blown_at.is_empty(), "the AI never blew the horn");
    assert!(
        blown_at[0].0 > 100,
        "blown at 150 m, tick {}",
        blown_at[0].0
    );
    for (tick, d) in &blown_at {
        assert!(
            *d <= radius + S::from_i32(2),
            "blown at tick {tick} with the enemy {d:?} m away"
        );
    }
}
