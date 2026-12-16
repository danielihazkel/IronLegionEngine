//! T5-032: a battle the engine plays on both sides is decided by arms on
//! every battle map a campaign of the flagship can send it to. The battle
//! of every province of `rome:mediterranean` (a power's starting army on
//! whoever holds the province: its army, its settlement's garrison, or
//! both), on each battle map the province's terrain allows and in each
//! weather that map allows, is stepped by the campaign's simulated
//! resolver (SIM-CAMP-045) and must be decided before
//! `autoresolve.max_ticks`, with soldiers killed.
//!
//! Decided means the fighting ended it, not the clock: a battle that runs
//! out of time ends at its limit exactly (SIM-FLOW-013), and one that is
//! won goes through its pursuit, which may run past the limit
//! (SIM-FLOW-015).
//!
//! The whole table is long (120 battles of twenty minutes each), so it
//! runs in release and when asked:
//! `cargo test --release -p il_cli --test campaign_battles -- --ignored --nocapture`
//! (the nightly runs it). The battle that showed the fault, Rome's march
//! on Samnium in the rain, is held over fifty seeds by the band file
//! `tests/scenarios/bands/autoresolve_samnium.json5`.

use std::path::PathBuf;
use std::sync::Arc;

use il_core::{ArmyId, ProvinceId};
use il_data::{ContentId, Registries};
use il_sim_battle::{BattleSetup, Weather};
use il_sim_campaign::{CampaignStart, CampaignWorld};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn campaign() -> (Arc<Registries>, CampaignWorld) {
    let regs = il_cli::load_registries(&root().join("game")).expect("the flagship loads");
    let start = CampaignStart {
        map: ContentId::new("rome:mediterranean").expect("a content id"),
        seed: 1,
        humans: Vec::new(),
    };
    let world = CampaignWorld::new(&start, regs.clone()).expect("the flagship's campaign starts");
    (regs, world)
}

/// One battle of the table.
struct Case {
    province: String,
    map: String,
    weather: Weather,
    setup: BattleSetup,
}

const WEATHERS: [(Weather, &str); 3] = [
    (Weather::Clear, "clear"),
    (Weather::Rain, "rain"),
    (Weather::Fog, "fog"),
];

/// The battle of every province: attacked by the first army of the first
/// power that does not hold it, on every map and in every weather.
fn cases(regs: &Registries, world: &CampaignWorld) -> Vec<Case> {
    let map = world.map();
    let mut cases = Vec::new();
    for (i, province) in map.provinces.iter().enumerate() {
        let here = ProvinceId(i as u16);
        let owner = world.provinces()[i].owner;
        let attacker: ArmyId = world
            .armies()
            .find(|a| a.faction != owner && !world.factions()[usize::from(a.faction.0)].rebels)
            .map(|a| a.id)
            .expect("a power's army that does not hold the province");
        let Some(setup) = world.battle_at(attacker, here) else {
            panic!("nothing defends {}", province.id);
        };
        for candidate in world.battle_map_candidates(here) {
            let def = regs.maps.get(candidate);
            for (weather, name) in WEATHERS {
                if !def.weather_allowed.iter().any(|w| w == name) {
                    continue;
                }
                let mut setup = setup.clone();
                setup.map_id = regs.maps.id_of(candidate).clone();
                setup.weather = weather;
                cases.push(Case {
                    province: province.id.clone(),
                    map: setup.map_id.to_string(),
                    weather,
                    setup,
                });
            }
        }
    }
    cases
}

/// How a battle ended: `(duration, killed, winner)`.
type Fought = (u32, u32, Option<u8>);

/// The case, simulated.
fn fight(regs: &Arc<Registries>, case: &Case) -> Fought {
    let result =
        il_cli::autoresolve::simulate(&case.setup, regs.clone()).expect("the battle is stepped");
    (
        result.duration_ticks,
        result.summary.total_killed,
        result.winner,
    )
}

/// The fighting ended it, and somebody was killed.
fn decided_by_arms(ticks: u32, killed: u32, limit: u32) -> bool {
    ticks != limit && killed > 0
}

fn limit(regs: &Registries) -> u32 {
    regs.rules
        .campaign
        .as_ref()
        .expect("the flagship has campaign rules")
        .autoresolve
        .max_ticks
}

/// The Done when of T5-032.
#[test]
#[ignore = "long: every province, map and weather; run in release (see the file's head)"]
fn every_provinces_battle_is_decided_by_arms() {
    let (regs, world) = campaign();
    let cases = cases(&regs, &world);
    let limit = limit(&regs);
    let jobs = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let mut rows: Vec<(usize, Fought)> = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..jobs)
            .map(|job| {
                let (regs, cases) = (&regs, &cases);
                scope.spawn(move || {
                    (job..cases.len())
                        .step_by(jobs)
                        .map(|i| (i, fight(regs, &cases[i])))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        for handle in handles {
            rows.extend(handle.join().expect("a battle does not panic"));
        }
    });
    rows.sort_by_key(|(i, _)| *i);
    let mut failed = Vec::new();
    for (i, (ticks, killed, winner)) in &rows {
        let case = &cases[*i];
        let line = format!(
            "{:<14} {:<22} {:<5} {:>6} ticks {:>5} killed winner {:?}",
            case.province, case.map, WEATHERS[case.weather as usize].1, ticks, killed, winner
        );
        println!("{line}");
        if !decided_by_arms(*ticks, *killed, limit) {
            failed.push(line);
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} battles were not decided by arms before {limit} ticks:\n{}",
        failed.len(),
        rows.len(),
        failed.join("\n")
    );
}
