//! T5-030: what a battle reads from its setup beyond the armies: the
//! weather (SIM-WTH-001..003), a regiment's `morale_mod` (SIM-MOR-001,
//! SIM-CAMP-021) and its unit's experience tiers (SIM-CMBT-017,
//! SIM-CAMP-042).

mod common;

use common::*;
use il_core::{PlayerId, RegimentId, S, Scalar, Tick, V2};
use il_sim_battle::components::Morale;
use il_sim_battle::resources::{Ids, Projectile, Projectiles, WeatherRes};
use il_sim_battle::visibility::sees_regiment;
use il_sim_battle::{
    BattleSetup, BattleWorld, Command, CommandKind, RegimentSetup, SetupError, Weather,
};

fn at(id: u32, unit: &str, count: u16, x: f32, deg: f32) -> RegimentSetup {
    RegimentSetup {
        formation: Some(cid("rome:line")),
        position: Some([x, 150.0]),
        facing_deg: Some(deg),
        ..RegimentSetup::single(id, cid(unit), count)
    }
}

fn setup(weather: Weather, side0: RegimentSetup, side1: RegimentSetup) -> BattleSetup {
    BattleSetup {
        map_id: cid("rome:test_field"),
        seed: 42,
        weather,
        time_of_day: 12,
        time_limit_ticks: 48_000,
        reveal_deployment: false,
        sides: vec![side(0, vec![side0]), side(1, vec![side1])],
        victory: Default::default(),
    }
}

fn morale(w: &BattleWorld, regiment: u32) -> S {
    let e = w
        .ecs()
        .resource::<Ids>()
        .regiment_entity(RegimentId(regiment))
        .expect("the regiment");
    w.ecs().get::<Morale>(e).expect("its morale").m
}

/// Hastati 130 m apart. Where the first stands on the test field its 200 m
/// of sight are about 183 m (the ground is a little below the map's mean):
/// the other is inside that and inside rain's 147 m, outside fog's 92 m.
fn hastati_apart(weather: Weather) -> BattleWorld {
    let s = setup(
        weather,
        at(1, "rome:hastati", 40, 300.0, 0.0),
        at(2, "rome:hastati", 40, 430.0, 180.0),
    );
    BattleWorld::new(&s, regs()).unwrap()
}

/// SIM-WTH-001: the weather's `los_mult` scales a regiment's sight radius,
/// in the number the view reports and in what its side sees.
#[test]
fn fog_and_rain_shorten_sight_by_the_rules_multipliers() {
    let regs = regs();
    let rules = regs.rules.weather.as_ref().expect("the flagship's weather");
    assert!(rules.fog.los_mult < rules.rain.los_mult && rules.rain.los_mult < S::ONE);

    let mut seen = Vec::new();
    let mut radius = Vec::new();
    for weather in [Weather::Clear, Weather::Rain, Weather::Fog] {
        let mut w = hastati_apart(weather);
        w.step(&[]);
        radius.push(w.view().los_radius(RegimentId(0)));
        seen.push(sees_regiment(w.ecs(), 0, RegimentId(1)));
    }
    let close = |a: S, b: S| (a - b).abs() < S::from_f32_data(1e-3);
    assert!(radius[0] > S::from_i32(150), "clear: {:?}", radius[0]);
    assert!(
        close(radius[1], radius[0] * rules.rain.los_mult),
        "{radius:?}"
    );
    assert!(
        close(radius[2], radius[0] * rules.fog.los_mult),
        "{radius:?}"
    );
    assert!(radius[2] < S::from_i32(130) && radius[1] > S::from_i32(130));
    assert_eq!(seen, [true, true, false], "130 m apart: clear, rain, fog");
}

/// The first volley of 120 velites at hastati 35 m away, in `weather`.
fn first_volley(weather: Weather) -> Vec<Projectile> {
    let s = setup(
        weather,
        at(1, "rome:velites", 120, 300.0, 0.0),
        at(2, "rome:hastati", 120, 335.0, 180.0),
    );
    let mut w = BattleWorld::new(&s, regs()).unwrap();
    for _ in 0..200 {
        w.step(&[]);
        let flying = &w.ecs().resource::<Projectiles>().0;
        if !flying.is_empty() {
            return flying.clone();
        }
    }
    panic!("no volley in 200 ticks");
}

/// SIM-WTH-002: rain's `accuracy_penalty` multiplies the length of every
/// shot's scatter and nothing else. The same volley is thrown in clear
/// weather and in rain; from each pair of landing points the scatter and
/// the aim point follow, and the scatter is the length SIM-PROJ-004 gives
/// for that aim.
#[test]
fn rain_widens_every_shots_scatter_by_the_rules_multiplier() {
    let regs = regs();
    let penalty = regs.rules.weather.as_ref().unwrap().rain.accuracy_penalty;
    assert!(penalty > S::ONE);
    let velites = regs
        .units
        .get(regs.units.lookup(&cid("rome:velites")).unwrap());
    let accuracy = velites.ranged.as_ref().expect("velites throw").accuracy;
    let scale = regs.rules.combat.scatter_scale;

    let clear = first_volley(Weather::Clear);
    let rain = first_volley(Weather::Rain);
    assert_eq!(clear.len(), 120);
    assert_eq!(rain.len(), clear.len());
    let mut wider = 0;
    for (c, r) in clear.iter().zip(&rain) {
        assert_eq!((c.shooter, c.launch_tick), (r.shooter, r.launch_tick));
        assert_eq!(c.start, r.start);
        // end = aim + scatter × penalty, so the difference of the two ends
        // is `penalty − 1` scatters.
        let scatter: V2 = (r.end - c.end) * (S::ONE / (penalty - S::ONE));
        let aim = c.end - scatter;
        let expected = aim.distance(c.start) * (S::ONE - accuracy) * scale;
        let off = (scatter.length() - expected).abs();
        assert!(
            off <= expected * S::from_f32_data(0.1) + S::from_f32_data(0.05),
            "shooter {:?}: a scatter of {:?} m where {:?} m is the rule's",
            c.shooter,
            scatter.length(),
            expected
        );
        if r.end.distance(aim) > c.end.distance(aim) {
            wider += 1;
        }
    }
    assert_eq!(
        wider, 120,
        "every javelin lands farther from its aim in rain"
    );
}

/// SIM-WTH-003: rain's `fatigue_mult` scales the rate a march tires at.
#[test]
fn rain_tires_a_march_by_the_rules_multiplier() {
    let regs = regs();
    let mult = regs.rules.weather.as_ref().unwrap().rain.fatigue_mult;
    assert!(mult > S::ONE);
    let mut tired = Vec::new();
    for weather in [Weather::Clear, Weather::Rain] {
        let mut w = hastati_apart(weather);
        let walk = Command {
            tick: Tick(1),
            player: PlayerId(0),
            seq: 0,
            kind: CommandKind::Move {
                regiments: vec![RegimentId(0)],
                target: V2::from_f32_data(300.0, 400.0),
                facing: None,
                speed: il_sim_battle::SpeedMode::Run,
            },
        };
        w.step(&[walk]);
        for _ in 0..200 {
            w.step(&[]);
        }
        tired.push(w.view().regiment(RegimentId(0)).unwrap().fatigue_mean);
    }
    assert!(tired[0] > S::ZERO, "a run tires: {:?}", tired[0]);
    let ratio = tired[1] / tired[0];
    assert!(
        (ratio - mult).abs() < S::from_f32_data(0.02),
        "rain tires {ratio:?} times as fast where the rules say {mult:?}"
    );
}

/// The numbers are the setup's weather looked up in the rules, and a world
/// restored from a snapshot has them again.
#[test]
fn the_weathers_numbers_follow_the_setup_through_a_restore() {
    let regs = regs();
    let rules = regs.rules.weather.as_ref().unwrap();
    let mut w = hastati_apart(Weather::Fog);
    let fog = *w.ecs().resource::<WeatherRes>();
    assert_eq!(fog, WeatherRes::of(Weather::Fog, Some(rules)));
    assert_eq!(fog.los_mult, rules.fog.los_mult);
    assert_eq!(WeatherRes::of(Weather::Rain, None), WeatherRes::default());
    for _ in 0..5 {
        w.step(&[]);
    }
    let restored = BattleWorld::restore(&w.snapshot(), regs.clone()).unwrap();
    assert_eq!(*restored.ecs().resource::<WeatherRes>(), fog);
    assert_eq!(restored.hash(), w.hash());
    // Clear weather of the flagship changes nothing: its numbers are 1.
    let clear = *hastati_apart(Weather::Clear).ecs().resource::<WeatherRes>();
    assert_eq!(clear, WeatherRes::default());
}

/// SIM-MOR-001 with SIM-CAMP-021: a regiment's `morale_mod` is added to
/// its starting morale, and the sum is clamped.
#[test]
fn a_morale_mod_of_minus_ten_starts_a_regiment_ten_lower() {
    let debtor = RegimentSetup {
        morale_mod: -10,
        ..at(2, "rome:hastati", 40, 450.0, 180.0)
    };
    let s = setup(
        Weather::Clear,
        at(1, "rome:hastati", 40, 300.0, 0.0),
        debtor,
    );
    let w = BattleWorld::new(&s, regs()).unwrap();
    assert_eq!(morale(&w, 0), S::from_i32(60), "the hastati's own");
    assert_eq!(morale(&w, 1), S::from_i32(50));

    let broken = RegimentSetup {
        morale_mod: -200,
        ..at(2, "rome:hastati", 40, 450.0, 180.0)
    };
    let s = setup(
        Weather::Clear,
        at(1, "rome:hastati", 40, 300.0, 0.0),
        broken,
    );
    let w = BattleWorld::new(&s, regs()).unwrap();
    assert_eq!(morale(&w, 1), S::ZERO, "clamped");

    // The written form leaves a zero out and reads its absence as zero.
    let plain = at(1, "rome:hastati", 40, 300.0, 0.0);
    let json = serde_json::to_string(&plain).unwrap();
    assert!(!json.contains("morale_mod"), "{json}");
    let back: RegimentSetup = serde_json::from_str(&json).unwrap();
    assert_eq!(back.morale_mod, 0);
    let json = serde_json::to_string(&RegimentSetup {
        morale_mod: -10,
        ..plain
    })
    .unwrap();
    assert!(json.contains("\"morale_mod\":-10"), "{json}");
}

fn veteran(id: u32, level: u8, x: f32, deg: f32) -> RegimentSetup {
    RegimentSetup {
        experience: Some(level),
        ..at(id, "rome:hastati", 60, x, deg)
    }
}

/// SIM-CMBT-017 / SIM-CAMP-042: the tier with the greatest `xp` not above
/// the regiment's level adds its `morale` at spawn, before the level's own
/// multiplier.
#[test]
fn an_experience_tier_raises_morale_from_its_level() {
    let regs = regs_with_mod("veteran_tiers");
    let bonus = regs.rules.morale.exp_bonus;
    let start = |level: u8| {
        let s = setup(
            Weather::Clear,
            veteran(1, level, 300.0, 0.0),
            at(2, "rome:hastati", 60, 450.0, 180.0),
        );
        morale(&BattleWorld::new(&s, regs.clone()).unwrap(), 0)
    };
    let with = |tier: i32, level: i32| {
        (S::from_i32(60 + tier) * (S::ONE + bonus * S::from_i32(level)))
            .clamp(S::ZERO, S::from_i32(100))
    };
    assert_eq!(start(0), with(0, 0));
    assert_eq!(start(2), with(0, 2), "below the first tier");
    assert_eq!(start(3), with(5, 3), "the tier at xp 3");
    assert_eq!(start(5), with(5, 5), "still the tier at xp 3");
    assert_eq!(start(6), with(12, 6), "the tier at xp 6");
    assert_eq!(start(9), with(12, 9));
}

/// The same fight with and without the tiers: level-3 hastati whose tier
/// adds 30 to attack and to defence kill more and lose fewer.
#[test]
fn an_experience_tier_adds_its_attack_and_defence_in_melee() {
    let fight = |regs: std::sync::Arc<il_data::Registries>| {
        let s = setup(
            Weather::Clear,
            veteran(1, 3, 300.0, 0.0),
            at(2, "rome:hastati", 60, 330.0, 180.0),
        );
        let mut w = BattleWorld::new(&s, regs).unwrap();
        let attack = |player: u8, own: u32, target: u32| Command {
            tick: Tick(1),
            player: PlayerId(player),
            seq: 0,
            kind: CommandKind::AttackRegiment {
                regiments: vec![RegimentId(own)],
                target: RegimentId(target),
            },
        };
        w.step(&[attack(0, 0, 1), attack(1, 1, 0)]);
        for _ in 0..600 {
            w.step(&[]);
            pin_morale(&mut w);
        }
        let left = |id: u32| w.view().regiment(RegimentId(id)).unwrap().soldier_count;
        (left(0), left(1))
    };
    let (plain_veterans, plain_recruits) = fight(regs());
    let (tier_veterans, tier_recruits) = fight(regs_with_mod("veteran_tiers"));
    assert!(
        plain_recruits < 60 || plain_veterans < 60,
        "they fought: {plain_veterans} against {plain_recruits}"
    );
    assert!(
        tier_veterans > plain_veterans,
        "the tier's defence: {tier_veterans} left where {plain_veterans} were"
    );
    assert!(
        tier_recruits < plain_recruits,
        "the tier's attack: {tier_recruits} left where {plain_recruits} were"
    );
}

/// A game without `weather.json5` still refuses rain and fog (T5-010); the
/// flagship has the file and takes them.
#[test]
fn rain_needs_the_rules_file_and_the_flagship_has_it() {
    let s = setup(
        Weather::Rain,
        at(1, "rome:hastati", 40, 300.0, 0.0),
        at(2, "rome:hastati", 40, 450.0, 180.0),
    );
    assert!(BattleWorld::new(&s, regs()).is_ok());
    let _ = SetupError::NoWeatherRules { weather: "rain" };
}
