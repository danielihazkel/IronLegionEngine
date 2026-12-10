//! T4-071: the `fear` effect (SIM-MOR-018, SIM-ABIL-002/003) and ground
//! that hinders a charge (SIM-CMBT-019), on the flagship with the test mod
//! `tests/mods/mire_and_dread`: a marsh whose `charge_mult` is 0 and a
//! regiment of criers whose `dread` frightens every enemy within 60 m for
//! ten seconds.
//!
//! The dread reaches the enemy near the criers and neither their friends
//! nor an enemy out of reach; it drains the frightened regiment's morale at
//! `morale.w.fear` and ends on its tick; a steady regiment comes through
//! it and a shaken one breaks; all of it is the same at 1 and 8 threads
//! and across a restore taken while the fear lasts. A charge made into the
//! mire wounds less than the same charge made into the flagship's marsh.

mod common;

use common::cid;
use il_core::{PlayerId, RegimentId, S, Scalar, StateHash, Tick, V2};
use il_sim_battle::combat::{charge_ground_at, charge_mults};
use il_sim_battle::components::{Health, Morale, MoraleState, Regiment, Statuses};
use il_sim_battle::resources::Ids;
use il_sim_battle::{
    AbilityTarget, BattleEvent, BattleSetup, BattleWorld, Command, CommandKind, FireMode,
    RegimentSetup,
};

const MOD: &str = "mire_and_dread";
const DREAD: &str = "mire_and_dread:dread";

fn at(id: u32, unit: &str, count: u16, x: f32, y: f32, deg: f32) -> RegimentSetup {
    RegimentSetup {
        formation: Some(cid("rome:line")),
        position: Some([x, y]),
        facing_deg: Some(deg),
        ..RegimentSetup::single(id, cid(unit), count)
    }
}

fn two_sides(side0: Vec<RegimentSetup>, side1: Vec<RegimentSetup>) -> BattleSetup {
    BattleSetup {
        map_id: cid("rome:test_field"),
        seed: 42,
        weather: Default::default(),
        time_of_day: 12,
        time_limit_ticks: 48_000,
        reveal_deployment: false,
        sides: vec![common::side(0, side0), common::side(1, side1)],
        victory: Default::default(),
    }
}

/// Side 0: the criers (regiment 0) and friends of theirs 30 m north
/// (regiment 1). Side 1: hastati 40 m east of the criers (regiment 2,
/// inside the dread's 60 m) and hastati 200 m east (regiment 3, outside).
/// Nobody moves.
fn dread_setup() -> BattleSetup {
    two_sides(
        vec![
            at(1, "mire_and_dread:criers", 120, 300.0, 150.0, 0.0),
            at(2, "rome:hastati", 120, 300.0, 180.0, 0.0),
        ],
        vec![
            at(3, "rome:hastati", 120, 340.0, 150.0, 180.0),
            at(4, "rome:hastati", 120, 500.0, 150.0, 180.0),
        ],
    )
}

fn command(tick: u32, player: u8, seq: u16, kind: CommandKind) -> Command {
    Command {
        tick: Tick(tick),
        player: PlayerId(player),
        seq,
        kind,
    }
}

/// Both sides hold their pila: the test is about fear, not volleys.
fn hold_fire() -> Vec<Command> {
    vec![
        command(
            1,
            0,
            0,
            CommandKind::FireMode {
                regiments: vec![RegimentId(0), RegimentId(1)],
                mode: FireMode::Hold,
            },
        ),
        command(
            1,
            1,
            0,
            CommandKind::FireMode {
                regiments: vec![RegimentId(2), RegimentId(3)],
                mode: FireMode::Hold,
            },
        ),
    ]
}

fn dread(tick: u32) -> Command {
    command(
        tick,
        0,
        1,
        CommandKind::UseAbility {
            regiment: RegimentId(0),
            ability: cid(DREAD),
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
        assert!(
            out.rejected.is_empty(),
            "tick {}: {:?}",
            next.0,
            out.rejected
        );
        hashes.push(w.hash());
        events.extend(out.events.into_iter().map(|e| (next.0, e)));
    }
    hashes
}

fn entity(w: &BattleWorld, regiment: u32) -> bevy_ecs::entity::Entity {
    w.ecs()
        .resource::<Ids>()
        .regiment_entity(RegimentId(regiment))
        .unwrap()
}

fn statuses(w: &BattleWorld, regiment: u32) -> Statuses {
    w.ecs()
        .get::<Statuses>(entity(w, regiment))
        .unwrap()
        .clone()
}

fn morale(w: &BattleWorld, regiment: u32) -> S {
    w.ecs().get::<Morale>(entity(w, regiment)).unwrap().m
}

fn set_morale(w: &mut BattleWorld, regiment: u32, m: i32) {
    let e = entity(w, regiment);
    w.ecs_mut().get_mut::<Morale>(e).unwrap().m = S::from_i32(m);
    w.recompute_hash();
}

#[test]
fn the_dread_frightens_the_enemy_near_and_nobody_else() {
    let regs = common::regs_with_mod(MOD);
    let setup = dread_setup();
    let mut commands = hold_fire();
    let mut control = BattleWorld::new(&setup, regs.clone()).unwrap();
    let mut events = Vec::new();
    run(&mut control, &commands, 150, &mut Vec::new());

    commands.push(dread(2));
    let mut w = BattleWorld::new(&setup, regs.clone()).unwrap();
    run(&mut w, &commands, 2, &mut events);

    // One target: the enemy inside the radius. Its status is hostile and
    // carries the fear; the criers, their friends and the far enemy have
    // no status at all.
    assert!(
        events.iter().any(|(t, e)| *t == 2
            && matches!(e, BattleEvent::AbilityUsed { regiment, ability, targets }
                if *regiment == RegimentId(0) && *ability == cid(DREAD) && *targets == 1)),
        "{events:?}"
    );
    let near = statuses(&w, 2);
    assert_eq!(near.list.len(), 1);
    assert!(near.list[0].hostile);
    // Stage 12 of the tick it was applied on has already counted one down.
    assert_eq!(near.list[0].remaining, 199);
    assert!(near.mults.fear);
    for other in [0, 1, 3] {
        let s = statuses(&w, other);
        assert!(s.list.is_empty(), "regiment {other}: {:?}", s.list);
        assert!(!s.mults.fear);
    }

    // After 149 ticks of fear (7.45 s) the frightened regiment has lost
    // `morale.w.fear` a second against the same battle without the dread,
    // and nobody else has lost anything.
    run(&mut w, &commands, 150, &mut events);
    let weight = regs.rules.morale.w.fear;
    assert!(weight < S::ZERO, "the flagship's fear weight drains");
    let lost = morale(&control, 2) - morale(&w, 2);
    let expected = -weight * S::from_i32(149) / S::from_i32(20);
    assert!(
        (lost - expected).abs() < S::ONE,
        "lost {lost:?}, expected about {expected:?}"
    );
    for other in [0, 1, 3] {
        assert_eq!(
            morale(&w, other),
            morale(&control, other),
            "regiment {other}"
        );
    }

    // The status ends on its tick and the flag with it.
    run(&mut w, &commands, 200, &mut events);
    assert!(statuses(&w, 2).mults.fear, "tick 200: one tick left");
    run(&mut w, &commands, 201, &mut events);
    let s = statuses(&w, 2);
    assert!(s.list.is_empty() && !s.mults.fear);
    assert!(
        events.iter().any(|(t, e)| *t == 201
            && matches!(e, BattleEvent::StatusExpired { regiment, .. } if *regiment == RegimentId(2))),
        "no StatusExpired at tick 201"
    );
}

#[test]
fn a_steady_regiment_comes_through_the_dread_and_a_shaken_one_breaks() {
    let regs = common::regs_with_mod(MOD);
    let setup = dread_setup();
    let mut commands = hold_fire();
    commands.push(dread(2));
    let worst = |start: i32| {
        let mut w = BattleWorld::new(&setup, regs.clone()).unwrap();
        run(&mut w, &commands, 1, &mut Vec::new());
        set_morale(&mut w, 2, start);
        let mut routed = false;
        while w.tick().0 < 260 {
            let until = w.tick().0 + 1;
            run(&mut w, &commands, until, &mut Vec::new());
            routed |= matches!(
                w.view().regiment(RegimentId(2)).unwrap().morale_state,
                MoraleState::Routing | MoraleState::Shattered
            );
        }
        (
            routed,
            w.view().regiment(RegimentId(2)).unwrap().morale_state,
        )
    };
    // Steady at 100: ten seconds of fear cost at most 40.
    let (routed, state) = worst(100);
    assert!(!routed, "a steady regiment broke from the dread alone");
    assert!(
        !matches!(state, MoraleState::Routing | MoraleState::Shattered),
        "{state:?}"
    );
    // Shaken at 40: the same ten seconds take it under the rout threshold.
    let (routed, _) = worst(40);
    assert!(routed, "a shaken regiment stood through the dread");
}

#[test]
fn the_dread_is_deterministic_across_threads_and_a_restore_while_it_lasts() {
    let regs = common::regs_with_mod(MOD);
    let setup = dread_setup();
    let mut commands = hold_fire();
    commands.push(dread(2));
    let mut events = Vec::new();
    let mut w = BattleWorld::new(&setup, regs.clone()).unwrap();
    let mut hashes = run(&mut w, &commands, 100, &mut events);
    let snap = w.snapshot();
    assert_eq!(
        snap.regiments[2].statuses.len(),
        1,
        "the snapshot carries the fear"
    );
    hashes.extend(run(&mut w, &commands, 400, &mut events));

    let mut w8 = BattleWorld::new(&setup, regs.clone()).unwrap();
    w8.set_threads(8);
    let hashes8 = run(&mut w8, &commands, 400, &mut events);
    if let Some(i) = hashes.iter().zip(&hashes8).position(|(a, b)| a != b) {
        panic!("1 vs 8 threads diverge at tick {}", i + 1);
    }
    let mut restored = BattleWorld::restore(&snap, regs).unwrap();
    assert_eq!(restored.hash(), hashes[99], "restore reproduces tick 100");
    assert!(
        statuses(&restored, 2).mults.fear,
        "the flag is rebuilt on restore"
    );
    let tail = run(&mut restored, &commands, 400, &mut events);
    if let Some(i) = hashes[100..].iter().zip(&tail).position(|(a, b)| a != b) {
        panic!("restored run diverges at tick {}", 101 + i);
    }
}

/// Sum of hp over a regiment's soldiers.
fn hp_sum(w: &BattleWorld, regiment: u32) -> S {
    let ids = w.ecs().resource::<Ids>();
    let r = w.ecs().get::<Regiment>(entity(w, regiment)).unwrap();
    r.soldiers
        .iter()
        .filter_map(|s| ids.soldier_entity(*s))
        .map(|e| w.ecs().get::<Health>(e).unwrap().hp)
        .fold(S::ZERO, |a, b| a + b)
}

#[test]
fn the_mire_takes_the_charge_and_open_ground_does_not() {
    let base = common::regs();
    let mired = common::regs_with_mod(MOD);
    let in_marsh = V2::new(S::from_i32(700), S::from_i32(365));
    let in_open = V2::new(S::from_i32(300), S::from_i32(150));
    let ground = |regs: &std::sync::Arc<il_data::Registries>, p: V2| {
        let w = BattleWorld::new(&charge_setup(), regs.clone()).unwrap();
        charge_ground_at(
            &w.ecs().resource::<il_sim_battle::resources::MapRes>().0,
            regs,
            p,
        )
    };
    assert_eq!(ground(&base, in_marsh), S::ONE, "the flagship's marsh");
    assert_eq!(ground(&mired, in_marsh), S::ZERO, "the mod's marsh");
    assert_eq!(ground(&mired, in_open), S::ONE, "open ground");
    // What the melee makes of it: no bonus on the hit or on the damage.
    let c = &mired.rules.combat;
    let bonus = S::from_f32_data(0.8);
    assert_eq!(
        charge_mults(bonus, true, false, ground(&mired, in_marsh), c),
        (S::ONE, S::ONE)
    );
    assert!(charge_mults(bonus, true, false, ground(&mired, in_open), c).0 > S::ONE);
}

/// 120 hastati stand in the test field's marsh facing north; 60 Persian
/// cavalry 80 m north of them charge. Regiment ids: hastati 0, cavalry 1.
fn charge_setup() -> BattleSetup {
    two_sides(
        vec![at(1, "rome:hastati", 120, 700.0, 365.0, 90.0)],
        vec![at(2, "persia:cavalry", 60, 700.0, 445.0, 270.0)],
    )
}

#[test]
fn a_charge_into_the_mire_wounds_less_than_the_same_charge_into_a_marsh() {
    // The two runs are one battle until the first blow of the charge: the
    // field moves nothing, and every attack draws the same number in both,
    // so the mired charge can only hit less often and less hard.
    let window = |regs: std::sync::Arc<il_data::Registries>| {
        let mut w = BattleWorld::new(&charge_setup(), regs).unwrap();
        let commands = [
            command(
                1,
                0,
                0,
                CommandKind::FireMode {
                    regiments: vec![RegimentId(0)],
                    mode: FireMode::Hold,
                },
            ),
            command(
                1,
                1,
                0,
                CommandKind::AttackRegiment {
                    regiments: vec![RegimentId(1)],
                    target: RegimentId(0),
                },
            ),
        ];
        let full = hp_sum(&w, 0);
        let mut charge_tick = None;
        while w.tick().0 < 2_000 && charge_tick.is_none() {
            let mut events = Vec::new();
            let until = w.tick().0 + 1;
            run(&mut w, &commands, until, &mut events);
            common::pin_morale(&mut w);
            if events.iter().any(|(_, e)| {
                matches!(e, BattleEvent::Charge { regiment, target }
                    if *regiment == RegimentId(1) && *target == RegimentId(0))
            }) {
                charge_tick = Some(w.tick().0);
            }
        }
        let t = charge_tick.expect("the cavalry never charged");
        let end = t + u32::from(w.registries().rules.combat.charge_window_ticks);
        while w.tick().0 < end {
            let until = w.tick().0 + 1;
            run(&mut w, &commands, until, &mut Vec::new());
            common::pin_morale(&mut w);
        }
        (t, full - hp_sum(&w, 0))
    };
    let (t_marsh, hurt_marsh) = window(common::regs());
    let (t_mire, hurt_mire) = window(common::regs_with_mod(MOD));
    assert_eq!(t_marsh, t_mire, "the charge lands on the same tick");
    assert!(hurt_marsh > S::ZERO, "the charge hurt nobody");
    assert!(
        hurt_mire < hurt_marsh,
        "mire {hurt_mire:?}, marsh {hurt_marsh:?}"
    );
}
