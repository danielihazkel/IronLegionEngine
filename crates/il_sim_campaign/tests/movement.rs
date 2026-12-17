//! T5-021: armies march, meet and ask for a battle.
//!
//! The maps are those of `tests/mods/campaign_marches`: a strip of seven
//! provinces whose edges cost what their script says, so a march's turns
//! are counted by hand.
//!
//! ```text
//! roma -100 road- via -100 road- campus -100- vadum -150 river- ripa
//!      -100 pass, road- polis -100 road- satrap;  roma ~300 sea~ polis
//! ```
//!
//! With the flagship's rules an army has 300 points a turn; land without
//! a road costs 1.5 times, a river crossing 1.5 times, a pass twice.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use il_core::{ArmyId, BattleId, FactionId, ProvinceId, S, Scalar, Tick, Turn, hash_draw_bits};
use il_data::{ContentId, MapEdge, Registries};
use il_sim_battle::{BattleWorld, SOLDIER_CAP, Weather};
use il_sim_campaign::battle::{GARRISON_ID_BASE, slot};
use il_sim_campaign::{
    CampaignCommandKind, CampaignEvent, CampaignStart, CampaignWorld, PendingBattle, RejectReason,
    TurnPhase, Viewer, Waiting,
};

const ROME: FactionId = FactionId(0);
const GREECE: FactionId = FactionId(1);
const PERSIA: FactionId = FactionId(2);

const ROMA: ProvinceId = ProvinceId(0);
const VIA: ProvinceId = ProvinceId(1);
const CAMPUS: ProvinceId = ProvinceId(2);
const VADUM: ProvinceId = ProvinceId(3);
const RIPA: ProvinceId = ProvinceId(4);
const POLIS: ProvinceId = ProvinceId(5);
const SATRAP: ProvinceId = ProvinceId(6);

fn regs() -> Arc<Registries> {
    static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
    Arc::clone(REGS.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let roots = [root.join("game"), root.join("tests/mods/campaign_marches")];
        Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test maps"))
    }))
}

fn id(text: &str) -> ContentId {
    ContentId::new(text).expect("a content id")
}

fn world_of(map: &str, seed: u64, humans: &[&str]) -> CampaignWorld {
    let start = CampaignStart {
        map: id(map),
        seed,
        humans: humans.iter().map(|h| id(h)).collect(),
    };
    let mut world = CampaignWorld::new(&start, regs()).expect("the campaign starts");
    // The engine's factions give no orders here: one rule at a time.
    world.set_engine_idle(true);
    world
}

fn marches(humans: &[&str]) -> CampaignWorld {
    world_of("cm:marches", 1, humans)
}

fn s(v: f32) -> S {
    S::from_f32_data(v)
}

fn order(
    w: &mut CampaignWorld,
    faction: FactionId,
    kind: CampaignCommandKind,
) -> Vec<CampaignEvent> {
    let command = w.command(faction, kind);
    w.apply(&command).expect("the order is taken").events
}

fn refused(w: &mut CampaignWorld, faction: FactionId, kind: CampaignCommandKind) -> RejectReason {
    let before = w.hash();
    let command = w.command(faction, kind);
    let reason = w.apply(&command).expect_err("the order is refused").reason;
    assert_eq!(w.hash(), before, "a refused command changes nothing");
    reason
}

fn march(army: u16, path: &[ProvinceId]) -> CampaignCommandKind {
    CampaignCommandKind::MoveArmy {
        army: ArmyId(army),
        path: path.to_vec(),
    }
}

fn army(w: &CampaignWorld, n: u16) -> &il_sim_campaign::Army {
    w.army(ArmyId(n)).expect("the army lives")
}

#[test]
fn the_test_map_is_the_strip_its_script_draws() {
    let w = marches(&[]);
    let names: Vec<&str> = w.map().provinces.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        names,
        ["roma", "via", "campus", "vadum", "ripa", "polis", "satrap"]
    );
    let stands: Vec<(u8, u16)> = w.armies().map(|a| (a.faction.0, a.province.0)).collect();
    assert_eq!(stands, [(0, 0), (0, 0), (0, 3), (1, 4), (1, 4), (2, 6)]);
    assert!(w.relations().hostile(ROME, GREECE) && w.relations().hostile(ROME, PERSIA));
    assert!(w.relations().friendly(GREECE, PERSIA));
    // Every army has its points from the first turn on.
    for a in w.armies() {
        assert_eq!(a.movement_left, s(300.0));
        assert_eq!(w.movement_points(a), s(300.0));
    }
}

#[test]
fn an_edge_costs_its_distance_times_its_kind_and_its_road() {
    let w = marches(&[]);
    let cost = |a, b| w.edge_cost(w.edge(a, b).expect("the two are neighbours"));
    assert_eq!(cost(ROMA, VIA), s(100.0), "land with a road");
    assert_eq!(cost(CAMPUS, VADUM), s(150.0), "land without one: 1.5");
    assert_eq!(cost(VADUM, RIPA), s(337.5), "a crossing without a road");
    assert_eq!(cost(RIPA, POLIS), s(200.0), "a pass with a road: 2");
    assert_eq!(
        cost(ROMA, POLIS),
        s(300.0),
        "the sea costs what the map says"
    );
    assert_eq!(cost(POLIS, ROMA), cost(ROMA, POLIS));
    assert!(w.edge(ROMA, CAMPUS).is_none());
}

#[test]
fn an_army_reaches_a_province_in_the_turns_the_costs_predict() {
    let mut w = marches(&["rome:rome"]);
    // The cheapest way from roma to vadum is the road: 100 + 100 + 150.
    let path = w.route(ArmyId(0), VADUM).expect("a way leads there");
    assert_eq!(path, [VIA, CAMPUS, VADUM]);
    // 300 points cover the first two edges; the third waits a turn.
    let plan = w.march(army(&w, 0), &path);
    assert_eq!((plan.reach, plan.turns), (2, 2));
    // To the Greek town over the hills the sea is cheaper than the land.
    assert_eq!(w.route(ArmyId(0), POLIS), Some(vec![POLIS]));
    assert_eq!(w.route(ArmyId(0), ROMA), Some(Vec::new()));

    assert!(order(&mut w, ROME, march(0, &path)).is_empty());
    let view = w.view(Viewer::Faction(ROME));
    let own = view.armies[0].own.as_ref().expect("Rome's own army");
    assert_eq!(
        (own.path.as_slice(), own.reach, own.turns),
        (&path[..], 2, 2)
    );

    // The order is given now and walked when the turn ends.
    assert_eq!(army(&w, 0).province, ROMA);
    let events = order(&mut w, ROME, CampaignCommandKind::EndTurn);
    let moved: Vec<(ProvinceId, ProvinceId)> = events
        .iter()
        .filter_map(|e| match e {
            CampaignEvent::ArmyMoved {
                army: ArmyId(0),
                came_from,
                province,
            } => Some((*came_from, *province)),
            _ => None,
        })
        .collect();
    assert_eq!(moved, [(ROMA, VIA), (VIA, CAMPUS)]);
    assert_eq!(w.turn(), Turn(1));
    let a = army(&w, 0);
    assert_eq!((a.province, a.path.as_slice()), (CAMPUS, &[VADUM][..]));
    assert_eq!(a.came_from, Some(VIA));
    assert_eq!(a.movement_left, s(300.0), "the points are given anew");
    let plan = w.march(a, &a.path);
    assert_eq!((plan.reach, plan.turns), (1, 1));

    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    let a = army(&w, 0);
    assert_eq!((a.province, a.path.len(), w.turn()), (VADUM, 0, Turn(2)));

    // An edge dearer than a whole turn is crossed alone, with a fresh
    // turn's points: from campus the crossing waits for the second turn.
    let mut w = marches(&["rome:rome"]);
    assert_eq!(w.march(army(&w, 2), &[RIPA]).turns, 1);
    order(&mut w, ROME, march(0, &[VIA, CAMPUS]));
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    let plan = w.march(army(&w, 0), &[VADUM, RIPA]);
    assert_eq!((plan.reach, plan.turns), (1, 2));

    // An empty path halts.
    order(&mut w, ROME, march(0, &[VADUM]));
    order(&mut w, ROME, march(0, &[]));
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    assert_eq!(army(&w, 0).province, CAMPUS);
}

#[test]
fn a_path_that_cannot_be_walked_is_refused_with_its_reason() {
    let mut w = marches(&["rome:rome"]);
    assert_eq!(
        refused(&mut w, ROME, march(0, &[CAMPUS])),
        RejectReason::PathNotConnected
    );
    assert_eq!(
        refused(&mut w, ROME, march(0, &[VIA, ROMA, POLIS, VADUM])),
        RejectReason::PathNotConnected
    );
    assert_eq!(
        refused(&mut w, ROME, march(0, &[VIA, ProvinceId(40)])),
        RejectReason::UnknownProvince
    );
    assert_eq!(
        refused(&mut w, ROME, march(3, &[POLIS])),
        RejectReason::NotYourArmy
    );
    for reason in [RejectReason::PathNotConnected, RejectReason::PathClosed] {
        assert_eq!(reason.code().as_str(), format!("order.{}", reason.name()));
    }
}

/// Rome's army 2 crosses from vadum into ripa, where the Greek armies 3
/// and 4 stand.
fn assault() -> (CampaignWorld, Vec<CampaignEvent>) {
    let mut w = marches(&["rome:rome"]);
    order(&mut w, ROME, march(2, &[RIPA]));
    let events = order(&mut w, ROME, CampaignCommandKind::EndTurn);
    (w, events)
}

#[test]
fn a_move_into_a_hostile_army_asks_for_one_battle_with_the_second_army_as_reinforcements() {
    let (mut w, events) = assault();
    let battle = BattleId::new(0, 0);
    assert_eq!(w.waiting(), Waiting::Battle(battle));
    assert_eq!((w.turn(), w.phase()), (Turn(0), TurnPhase::Resolution));
    let pending = w.pending().expect("the turn waits for the battle").clone();
    assert_eq!(
        pending,
        PendingBattle {
            id: battle,
            attacker: ArmyId(2),
            province: RIPA,
            defender: GREECE,
            defender_army: Some(ArmyId(3)),
            garrison: true,
            attackers: Vec::new(),
            defenders: vec![ArmyId(4)],
        }
    );
    let a = army(&w, 2);
    assert_eq!((a.province, a.came_from), (RIPA, Some(VADUM)));
    assert!(a.path.is_empty() && a.movement_left == S::ZERO);

    // Exactly one battle was asked for, with the setup the world gives.
    let asked: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            CampaignEvent::BattleRequested {
                id,
                province,
                attacker,
                defender,
                setup,
            } => Some((*id, *province, *attacker, *defender, setup.as_ref().clone())),
            _ => None,
        })
        .collect();
    let setup = w.pending_setup().expect("a battle waits");
    assert_eq!(asked, [(battle, RIPA, ROME, GREECE, setup.clone())]);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, CampaignEvent::TurnEnded { .. })),
        "the turn has not ended"
    );

    // Side 0 attacks; side 1 defends with its army and the garrison, and
    // the second Greek army arrives as reinforcements.
    let [attacker, defender] = &setup.sides[..] else {
        panic!("two sides");
    };
    assert_eq!(attacker.faction, id("rome:rome"));
    assert_eq!(defender.faction, id("greece:greece"));
    let ids = |regiments: &[il_sim_battle::RegimentSetup]| -> Vec<u32> {
        regiments.iter().map(|r| r.id).collect()
    };
    let of = |n: u16| -> Vec<u32> { army(&w, n).regiments.iter().map(|r| r.id).collect() };
    assert_eq!(ids(&attacker.regiments), of(2));
    assert!(attacker.reinforcements.is_empty());
    assert_eq!(attacker.general.rank, 2);
    let mut first = of(3);
    first.push(GARRISON_ID_BASE);
    assert_eq!(
        ids(&defender.regiments),
        first,
        "ripa is of tier 1: one regiment"
    );
    let militia = defender.regiments.last().expect("the garrison");
    assert_eq!(militia.first_unit(), Some(&id("greece:hoplite")));
    assert_eq!(militia.total(), 160);
    assert_eq!(defender.general.rank, 1, "the Greek army's general leads");
    let [group] = &defender.reinforcements[..] else {
        panic!("one group: {:?}", defender.reinforcements);
    };
    assert_eq!(ids(&group.regiments), of(4));
    assert_eq!(group.arrival_tick, 600, "campaign.reinforce_delay_ticks");
    assert_eq!(setup.time_limit_ticks, 48_000);
    assert_eq!(
        setup.victory.timeout_winner,
        Some(1),
        "the attacker must win in time"
    );
    assert_ne!(attacker.deployment_zone, defender.deployment_zone);

    let fought = BattleWorld::new(&setup, regs()).expect("the setup is a battle");
    assert_eq!(fought.setup(), Some(&setup));

    // Those who fight it see both forces whole; Persia does not fight.
    let view = w.view(Viewer::Faction(ROME));
    let shown = view.pending_battle.expect("Rome fights it");
    assert_eq!(
        (shown.map.clone(), shown.weather),
        (setup.map_id.clone(), setup.weather)
    );
    let side = |forces: &[il_sim_campaign::BattleForceView]| -> Vec<(Option<u16>, bool, usize)> {
        forces
            .iter()
            .map(|f| (f.army.map(|a| a.0), f.reinforcement, f.regiments.len()))
            .collect()
    };
    assert_eq!(side(&shown.attackers), [(Some(2), false, 2)]);
    assert_eq!(
        side(&shown.defenders),
        [(Some(3), false, 2), (None, false, 1), (Some(4), true, 1)]
    );
    assert_eq!(w.view(Viewer::Faction(PERSIA)).pending_battle, None);
    assert!(w.view(Viewer::Debug).pending_battle.is_some());

    // While it waits the campaign takes nothing else and does not go on.
    assert_eq!(
        refused(&mut w, ROME, march(0, &[VIA])),
        RejectReason::BattlePending
    );
    let before = w.hash();
    assert!(w.end_turn().events.is_empty());
    assert_eq!((w.hash(), w.turn()), (before, Turn(0)));
}

#[test]
fn an_allied_army_joins_its_side_as_reinforcements() {
    let mut w = marches(&["rome:rome", "persia:persia"]);
    // Persia marches to its ally's town: a road and a pass, 100 + 200.
    let path = w.route(ArmyId(5), RIPA).expect("an ally's land is open");
    assert_eq!(path, [POLIS, RIPA]);
    order(&mut w, PERSIA, march(5, &path));
    order(&mut w, PERSIA, CampaignCommandKind::EndTurn);
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    assert_eq!(
        (w.turn(), w.waiting()),
        (Turn(1), Waiting::Orders(vec![ROME, PERSIA]))
    );
    assert_eq!(army(&w, 5).province, RIPA);

    order(&mut w, ROME, march(2, &[RIPA]));
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    order(&mut w, PERSIA, CampaignCommandKind::EndTurn);
    let pending = w.pending().expect("Rome's army met the Greeks").clone();
    assert_eq!(pending.id, BattleId::new(1, 0));
    assert_eq!(pending.defenders, [ArmyId(4), ArmyId(5)]);

    let setup = w.pending_setup().expect("a battle waits");
    let defender = &setup.sides[1];
    assert_eq!(
        defender.faction,
        id("greece:greece"),
        "Greece leads the side"
    );
    let groups: Vec<Vec<&ContentId>> = defender
        .reinforcements
        .iter()
        .map(|g| g.regiments.iter().filter_map(|r| r.first_unit()).collect())
        .collect();
    let (hoplite, archer) = (id("greece:hoplite"), id("persia:archer"));
    assert_eq!(groups, [vec![&hoplite], vec![&archer, &archer]]);
    // Each enters by an edge the map lists for the defender's zone.
    let map = regs()
        .maps
        .lookup(&setup.map_id)
        .map(|h| regs().maps.get(h).clone())
        .expect("the battle map");
    for group in &defender.reinforcements {
        assert!(
            map.reinforcement_edges
                .iter()
                .any(|e| e.side == defender.deployment_zone && e.edge == group.edge),
            "{:?} is no edge of zone {}",
            group.edge,
            defender.deployment_zone
        );
    }
    BattleWorld::new(&setup, regs()).expect("two factions on a side are a battle");
    // Persia fights it and sees it; its own army is among the defenders.
    let shown = w
        .view(Viewer::Faction(PERSIA))
        .pending_battle
        .expect("Persia's army is in it");
    assert_eq!(shown.defenders.last().map(|f| f.faction), Some(PERSIA));
}

#[test]
fn the_same_seed_turn_and_battle_choose_the_same_map() {
    let setup_of = |seed| {
        let mut w = world_of("cm:marches", seed, &["rome:rome"]);
        order(&mut w, ROME, march(2, &[RIPA]));
        order(&mut w, ROME, CampaignCommandKind::EndTurn);
        let candidates: Vec<ContentId> = w
            .battle_map_candidates(RIPA)
            .into_iter()
            .map(|h| regs().maps.id_of(h).clone())
            .collect();
        (w.pending_setup().expect("a battle waits"), candidates)
    };
    let (first, candidates) = setup_of(1);
    assert_eq!(setup_of(1).0, first);
    // Ripa is plains, for which the flagship has two fields, by Content ID.
    assert_eq!(candidates, [id("rome:test_field"), id("rome:wide_field")]);
    let mut maps = std::collections::BTreeSet::new();
    for seed in 1..=16u64 {
        let (setup, _) = setup_of(seed);
        let draw = |slot| hash_draw_bits(seed, Tick(0), 0, slot);
        assert_eq!(
            setup.map_id,
            candidates[draw(slot::MAP) as usize % candidates.len()],
            "seed {seed}"
        );
        assert_eq!(setup.seed, u64::from(draw(slot::SEED)), "seed {seed}");
        let weather = match setup.weather {
            Weather::Clear => "clear",
            Weather::Rain => "rain",
            Weather::Fog => "fog",
        };
        assert!(
            regs().maps.lookup(&setup.map_id).is_some_and(|h| regs()
                .maps
                .get(h)
                .weather_allowed
                .iter()
                .any(|w| w == weather)),
            "the map allows the weather drawn"
        );
        maps.insert(setup.map_id);
    }
    assert_eq!(maps.len(), 2, "sixteen seeds draw both fields");
}

#[test]
fn every_province_of_the_flagship_can_be_fought_for() {
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: Vec::new(),
    };
    let w = CampaignWorld::new(&start, regs()).expect("the flagship's campaign starts");
    let mut weathers = std::collections::BTreeSet::new();
    for (i, province) in w.provinces().iter().enumerate() {
        // Rome's army against the garrison alone, as an assault finds it.
        let battle = PendingBattle {
            id: BattleId::new(0, i as u16),
            attacker: ArmyId(0),
            province: province.id,
            defender: province.owner,
            defender_army: None,
            garrison: true,
            attackers: Vec::new(),
            defenders: Vec::new(),
        };
        let setup = w.battle_setup(&battle);
        let name = &w.map().provinces[i].id;
        let tier = w.map().provinces[i].settlement.tier;
        assert!(
            setup.sides[1].regiments.len() >= usize::from(tier),
            "{name}: a garrison of its tier"
        );
        assert_eq!(setup.sides[1].general.rank, 0, "{name}: under a captain");
        if let Err(e) = il_sim_battle::spawn::validate(&setup, &regs()) {
            panic!("{name}: the setup is no battle: {e}");
        }
        weathers.insert(format!("{:?}", setup.weather));
    }
    assert!(
        weathers.len() > 1,
        "twenty battles of a spring are not all clear"
    );
    // One of them whole: the world of a battle is built from it.
    let battle = PendingBattle {
        id: BattleId::new(0, 0),
        attacker: ArmyId(0),
        province: w.province_of("samnium").expect("Samnium"),
        defender: FactionId(3),
        defender_army: None,
        garrison: true,
        attackers: Vec::new(),
        defenders: Vec::new(),
    };
    BattleWorld::new(&w.battle_setup(&battle), regs()).expect("the rebels' hill town");
}

#[test]
fn a_snapshot_on_the_march_and_at_a_battle_goes_on_the_same() {
    let mut w = marches(&["rome:rome"]);
    order(&mut w, ROME, march(0, &[VIA, CAMPUS, VADUM]));
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    assert_eq!(army(&w, 0).path, [VADUM]);
    let mut twin = CampaignWorld::restore(&w.snapshot(), regs()).expect("it restores");
    assert_eq!(twin.hash(), w.hash());
    for world in [&mut w, &mut twin] {
        order(world, ROME, CampaignCommandKind::EndTurn);
        assert_eq!(army(world, 0).province, VADUM);
    }
    assert_eq!(twin.hash(), w.hash());

    // And with the turn stopped at a battle.
    for world in [&mut w, &mut twin] {
        order(world, ROME, march(2, &[RIPA]));
        order(world, ROME, CampaignCommandKind::EndTurn);
    }
    let restored = CampaignWorld::restore(&w.snapshot(), regs()).expect("it restores");
    for other in [&twin, &restored] {
        assert_eq!(other.hash(), w.hash());
        assert_eq!(other.pending(), w.pending());
        assert_eq!(other.pending_setup(), w.pending_setup());
        assert_eq!(other.waiting(), Waiting::Battle(BattleId::new(2, 0)));
    }
}

#[test]
fn the_cap_leaves_out_the_army_that_no_longer_fits() {
    let mut w = world_of("cm:horde", 1, &["rome:rome"]);
    order(&mut w, ROME, march(0, &[RIPA]));
    order(&mut w, ROME, CampaignCommandKind::EndTurn);
    let pending = w.pending().expect("Rome's army met the horde");
    assert_eq!(pending.defender_army, Some(ArmyId(1)));
    // Ten armies of 3,200 fill the battle; the eleventh would pass 32,768
    // and takes no part; the small one after it still fits.
    let mut joined: Vec<ArmyId> = (2..=11).map(ArmyId).collect();
    joined.push(ArmyId(13));
    assert_eq!(pending.defenders, joined);
    let setup = w.pending_setup().expect("a battle waits");
    assert_eq!(setup.soldier_total(), 32_722);
    assert!(setup.soldier_total() <= SOLDIER_CAP);
    il_sim_battle::spawn::validate(&setup, &regs()).expect("a battle within the cap");
    // Its entry edge is the defender's, whichever way it came.
    let zone = setup.sides[1].deployment_zone;
    let listed: Vec<MapEdge> = regs()
        .maps
        .lookup(&setup.map_id)
        .map(|h| regs().maps.get(h).reinforcement_edges.clone())
        .expect("the battle map")
        .into_iter()
        .filter(|e| e.side == zone)
        .map(|e| e.edge)
        .collect();
    assert!(
        setup.sides[1]
            .reinforcements
            .iter()
            .all(|g| listed.contains(&g.edge))
    );
}

#[test]
fn armies_merge_split_and_disband() {
    let mut w = marches(&["rome:rome", "greece:greece"]);
    let merge = |into, from| CampaignCommandKind::MergeArmies {
        into: ArmyId(into),
        from: ArmyId(from),
    };
    // Two armies that stand apart, and an army with itself.
    assert_eq!(
        refused(&mut w, ROME, merge(0, 2)),
        RejectReason::NotSameProvince
    );
    assert_eq!(
        refused(&mut w, ROME, merge(0, 0)),
        RejectReason::NotSameProvince
    );
    assert_eq!(
        refused(&mut w, ROME, merge(0, 3)),
        RejectReason::NotYourArmy
    );

    // Army 1's general has the higher rank and leads the merged army 0.
    let (first, second) = (army(&w, 0).regiments.clone(), army(&w, 1).regiments.clone());
    assert_eq!((army(&w, 0).general.rank, army(&w, 1).general.rank), (1, 3));
    order(&mut w, ROME, march(0, &[VIA]));
    let events = order(&mut w, ROME, merge(0, 1));
    assert_eq!(
        events,
        [CampaignEvent::ArmiesMerged {
            into: ArmyId(0),
            merged: ArmyId(1),
            leader: ArmyId(1),
        }]
    );
    assert!(w.army(ArmyId(1)).is_none());
    let merged = army(&w, 0);
    assert_eq!(merged.general.rank, 3);
    assert_eq!(merged.regiments, [first.clone(), second.clone()].concat());
    assert!(merged.path.is_empty(), "the merged army has no path");
    // The other way round the army merged into still takes the higher rank.
    let events = order(&mut w, GREECE, merge(4, 3));
    assert!(matches!(
        events[..],
        [CampaignEvent::ArmiesMerged {
            leader: ArmyId(3),
            ..
        }]
    ));
    assert_eq!(army(&w, 4).general.rank, 1);

    // A split leaves at least one regiment and takes at least one.
    let split = |army, regiments: &[u32]| CampaignCommandKind::SplitArmy {
        army: ArmyId(army),
        regiments: regiments.to_vec(),
    };
    let all: Vec<u32> = merged_ids(&w, 0);
    assert_eq!(
        refused(&mut w, ROME, split(0, &all)),
        RejectReason::LastRegiment
    );
    assert_eq!(
        refused(&mut w, ROME, split(0, &[])),
        RejectReason::LastRegiment
    );
    assert_eq!(
        refused(&mut w, ROME, split(0, &[all[0], 9_999])),
        RejectReason::UnknownRegiment
    );
    let events = order(&mut w, ROME, split(0, &[all[3], all[0], all[3]]));
    assert_eq!(
        events,
        [CampaignEvent::ArmySplit {
            army: ArmyId(0),
            new_army: ArmyId(6),
        }]
    );
    let new = army(&w, 6);
    assert_eq!(
        (new.faction, new.province, new.general.rank),
        (ROME, ROMA, 0)
    );
    assert_eq!(regs().units.id_of(new.general.unit), &id("rome:general"));
    assert_eq!(merged_ids(&w, 6), [all[0], all[3]]);
    assert_eq!(merged_ids(&w, 0), [all[1], all[2]]);
    assert_eq!(new.movement_left, army(&w, 0).movement_left);
    assert!(new.path.is_empty());

    // Two captains: the army merged into keeps its own.
    let events = order(&mut w, ROME, split(0, &[all[1]]));
    assert!(matches!(
        events[..],
        [CampaignEvent::ArmySplit {
            new_army: ArmyId(7),
            ..
        }]
    ));
    let events = order(&mut w, ROME, merge(6, 7));
    assert!(matches!(
        events[..],
        [CampaignEvent::ArmiesMerged {
            leader: ArmyId(6),
            ..
        }]
    ));

    // A regiment is dismissed; with its last one the army is gone.
    let disband = |army, regiment| CampaignCommandKind::DisbandRegiment {
        army: ArmyId(army),
        regiment,
    };
    assert_eq!(
        refused(&mut w, ROME, disband(2, all[0])),
        RejectReason::UnknownRegiment
    );
    let two = merged_ids(&w, 2);
    let events = order(&mut w, ROME, disband(2, two[0]));
    assert_eq!(
        events,
        [CampaignEvent::RegimentDisbanded {
            faction: ROME,
            army: ArmyId(2),
            regiment: two[0],
        }]
    );
    let events = order(&mut w, ROME, disband(2, two[1]));
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], CampaignEvent::ArmyDestroyed { army: ArmyId(2) });
    assert!(w.army(ArmyId(2)).is_none());
}

fn merged_ids(w: &CampaignWorld, n: u16) -> Vec<u32> {
    army(w, n).regiments.iter().map(|r| r.id).collect()
}

#[test]
fn an_army_holds_no_more_regiments_than_the_rules_allow() {
    let mut w = world_of("cm:horde", 1, &["greece:greece"]);
    let merge = |into, from| CampaignCommandKind::MergeArmies {
        into: ArmyId(into),
        from: ArmyId(from),
    };
    // Twenty and one are more than `campaign.max_regiments_per_army`.
    assert_eq!(
        refused(&mut w, GREECE, merge(2, 1)),
        RejectReason::TooManyRegiments
    );
    order(&mut w, GREECE, merge(1, 13));
    assert_eq!(army(&w, 1).regiments.len(), 2);
    let _ = SATRAP;
}

/// T5-032: the battle an army would fight on entering a province is read
/// off the campaign without changing it, and is the battle the march then
/// asks for.
#[test]
fn the_battle_an_army_would_fight_is_the_one_its_march_asks_for() {
    let w = marches(&["rome:rome"]);
    let before = w.hash();
    let foreseen = w
        .battle_at(ArmyId(2), RIPA)
        .expect("ripa is held against Rome");
    assert_eq!(w.hash(), before, "asking changes nothing");
    assert_eq!(army(&w, 2).province, VADUM);

    let (marched, _) = assault();
    let asked = marched.pending_setup().expect("the turn waits");
    assert_eq!(foreseen, asked);

    // Its own province, an ally's, and an army or a province that is not.
    assert!(w.battle_at(ArmyId(2), VADUM).is_none());
    assert!(
        w.battle_at(ArmyId(5), RIPA).is_none(),
        "Persia is Greece's ally"
    );
    assert!(w.battle_at(ArmyId(99), RIPA).is_none());
    assert!(w.battle_at(ArmyId(2), ProvinceId(99)).is_none());

    // A province held by a faction it is at peace with: the battle a war
    // would bring, which is what the one who weighs that war asks.
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: Vec::new(),
    };
    let flagship = CampaignWorld::new(&start, regs()).expect("the flagship's campaign starts");
    let rome = flagship
        .armies()
        .find(|a| a.faction == ROME)
        .expect("Rome's army")
        .id;
    let attica = flagship
        .map()
        .provinces
        .iter()
        .position(|p| p.id == "attica")
        .expect("attica");
    let owner = flagship.provinces()[attica].owner;
    assert!(!flagship.relations().hostile(ROME, owner));
    let war = flagship
        .battle_at(rome, ProvinceId(attica as u16))
        .expect("Athens would be defended");
    assert_eq!(war.sides.len(), 2);
    assert_eq!(war.victory.timeout_winner, Some(1));
    assert!(
        !flagship.relations().hostile(ROME, owner),
        "and no war was declared"
    );
}
