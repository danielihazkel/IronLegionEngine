//! T4-071: ground that hinders a charge (SIM-CMBT-019). A zone type's
//! `charge_mult` scales the charge bonus of an attack made from the zone
//! or into it, the worse ground deciding; the flagship's ground is firm
//! everywhere, so nothing of its battles moves. Proved on the marsh of
//! `rome:test_field`, which `tests/mods/fear_and_mire` makes a mire
//! (`charge_mult` 0): the map-reading step the melee calls, and one
//! cavalry charge fought twice, on firm marsh and on mire, with nothing
//! else different, measured by the hit points it takes in its window.

mod common;

use il_core::{PlayerId, RegimentId, S, Scalar, StateHash, Tick, V2};
use il_sim_battle::combat::{charge_mults, terrain_charge_at, terrain_charge_mult};
use il_sim_battle::components::{Health, Soldier};
use il_sim_battle::{BattleEvent, BattleSetup, BattleWorld, Command, CommandKind, RegimentSetup};

fn v(x: f32, y: f32) -> V2 {
    V2::from_f32_data(x, y)
}

fn sf(x: f32) -> S {
    S::from_f32_data(x)
}

fn mire() -> std::sync::Arc<il_data::Registries> {
    common::regs_with_mod("fear_and_mire")
}

fn zone_name(w: &BattleWorld, p: V2) -> String {
    let h = w.map().zone_at(p).expect("a zone");
    w.registries().zones.id_of(h).to_string()
}

#[test]
fn the_worse_ground_scales_the_charge_bonus() {
    assert_eq!(terrain_charge_mult(S::ONE, S::ONE), S::ONE);
    assert_eq!(terrain_charge_mult(sf(0.25), S::ONE), sf(0.25));
    assert_eq!(terrain_charge_mult(S::ONE, sf(0.25)), sf(0.25));
    assert_eq!(terrain_charge_mult(sf(0.5), sf(0.25)), sf(0.25));
    assert_eq!(terrain_charge_mult(sf(-1.0), S::ONE), S::ZERO);
    // What the melee makes of it: persia:cavalry's 0.8 on a mire of 0.25.
    let regs = common::regs();
    let c = &regs.rules.combat;
    assert_eq!(
        charge_mults(sf(0.8) * sf(0.25), true, false, c),
        (sf(1.2), sf(1.1))
    );
}

#[test]
fn the_charge_multiplier_is_read_off_both_soldiers_zones() {
    let marsh = v(700.0, 365.0);
    let open = v(300.0, 150.0);
    let forest = v(150.0, 450.0);
    // The flagship: every zone type is firm ground.
    let w = common::world(20);
    assert_eq!(zone_name(&w, marsh), "rome:marsh");
    assert_eq!(zone_name(&w, open), "rome:open");
    assert_eq!(zone_name(&w, forest), "rome:forest");
    let regs = common::regs();
    for (a, b) in [(open, marsh), (marsh, open), (marsh, marsh), (forest, open)] {
        assert_eq!(terrain_charge_at(w.map(), &regs, a, b), S::ONE);
    }
    // The mire: from it, into it, inside it; not beside it.
    let regs = mire();
    let map = w.map();
    assert_eq!(terrain_charge_at(map, &regs, open, marsh), S::ZERO);
    assert_eq!(terrain_charge_at(map, &regs, marsh, open), S::ZERO);
    assert_eq!(terrain_charge_at(map, &regs, marsh, marsh), S::ZERO);
    assert_eq!(terrain_charge_at(map, &regs, open, open), S::ONE);
    assert_eq!(terrain_charge_at(map, &regs, forest, open), S::ONE);
}

/// 60 Persian cavalry charge 120 hastati who stand in the marsh, both
/// regiments inside it. Regiment ids: cavalry 0, hastati 1.
fn charge_in_the_marsh() -> BattleSetup {
    let at = |id: u32, unit: &str, count: u16, x: f32, deg: f32| RegimentSetup {
        // In line, so the whole front strikes inside the window.
        formation: Some(common::cid("rome:line")),
        position: Some([x, 365.0]),
        facing_deg: Some(deg),
        ..common::regiment(id, unit, count, x, deg)
    };
    let mut s = common::two_sides(1);
    s.sides[0].regiments = vec![at(1, "persia:cavalry", 60, 660.0, 0.0)];
    s.sides[1].regiments = vec![at(2, "rome:hastati", 120, 730.0, 180.0)];
    s
}

struct Fought {
    charge_tick: u32,
    /// Hit points the hastati had lost when the charge window closed (a
    /// fallen soldier counts his whole 100).
    hp_lost_in_window: S,
    hashes: Vec<StateHash>,
}

fn fight(regs: std::sync::Arc<il_data::Registries>, threads: usize) -> Fought {
    let mut w = BattleWorld::new(&charge_in_the_marsh(), regs.clone()).unwrap();
    w.set_threads(threads);
    // The hastati's hit points, their general's among them.
    let hp = |w: &mut BattleWorld| {
        let mut sum = S::ZERO;
        let mut q = w.ecs_mut().query::<(&Soldier, &Health)>();
        for (s, h) in q.iter(w.ecs()) {
            if s.regiment == RegimentId(1) {
                sum = sum + h.hp.max(S::ZERO);
            }
        }
        sum
    };
    let whole = hp(&mut w);
    let window = u32::from(regs.rules.combat.charge_window_ticks);
    let attack = Command {
        tick: Tick(1),
        player: PlayerId(0),
        seq: 0,
        kind: CommandKind::AttackRegiment {
            regiments: vec![RegimentId(0)],
            target: RegimentId(1),
        },
    };
    let mut charge_tick = None;
    let mut hashes = Vec::new();
    let mut after = None;
    for _ in 0..1_200 {
        let next = w.tick().next();
        let due: Vec<Command> = std::iter::once(&attack)
            .filter(|c| c.tick == next)
            .cloned()
            .collect();
        let out = w.step(&due);
        assert!(out.rejected.is_empty(), "{:?}", out.rejected);
        common::pin_morale(&mut w);
        hashes.push(w.hash());
        if charge_tick.is_none()
            && out.events.iter().any(|e| {
                matches!(e, BattleEvent::Charge { regiment, target }
                    if *regiment == RegimentId(0) && *target == RegimentId(1))
            })
        {
            charge_tick = Some(next.0);
        }
        if let Some(t) = charge_tick
            && next.0 == t + window
        {
            after = Some(whole - hp(&mut w));
            break;
        }
    }
    Fought {
        charge_tick: charge_tick.expect("the cavalry never charged home"),
        hp_lost_in_window: after.expect("the window never closed"),
        hashes,
    }
}

#[test]
fn a_charge_into_a_mire_kills_fewer_than_the_same_charge_on_firm_ground() {
    let firm = fight(common::regs(), 1);
    let mired = fight(mire(), 1);
    // The ground changes nothing before the first blow: the same approach,
    // the same tick of contact.
    assert_eq!(firm.charge_tick, mired.charge_tick);
    let t = firm.charge_tick as usize;
    assert_eq!(firm.hashes[..t - 1], mired.hashes[..t - 1]);
    let (lost_firm, lost_mired) = (firm.hp_lost_in_window, mired.hp_lost_in_window);
    // On firm ground a hit is 35 × 1.4 − 8 = 41 points at about 0.69; in
    // the mire 35 − 8 = 27 at about 0.56: a little over half the harm. The
    // window holds some fifteen blows, so the bound is loose.
    assert!(
        lost_firm >= S::from_i32(500),
        "the firm charge took only {lost_firm:?} hit points"
    );
    assert!(
        lost_mired <= lost_firm * sf(0.8),
        "mire: the hastati lost {lost_mired:?} hit points in the window against {lost_firm:?} on firm ground"
    );
    // The same at 8 threads.
    let mired8 = fight(mire(), 8);
    assert_eq!(mired.hashes, mired8.hashes);
}
