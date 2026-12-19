//! Checks a game is held to, as library calls (T4-050, Agent Interface Spec
//! §10): the determinism of a scenario across threads and through a
//! restore (REQ-TEST-002), the reconciliation of a battle's result with its
//! setup (REQ-SIM-061) and the string check (REQ-LOC-001). `il_cli accept`
//! runs them over a game folder; the workspace's own tests
//! (`tests/tests/determinism.rs`, `result.rs`, `locale_keys.rs`) run the
//! same functions over the flagship, so a game is accepted by exactly what
//! the engine holds itself to.
//!
//! A check that does not hold is an error whose [`CliError`] carries the
//! code and the file, and whose message says what differed and at which
//! tick; a check that cannot run at all (a scenario the content refuses)
//! is whatever error stopped it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_core::StateHash;
use il_data::schema::KindTag;
use il_data::{ModSet, Registries};
use il_sim_battle::{BattlePhase, BattleResult, BattleSetup, BattleWorld, Scenario, Snapshot};
use serde_json::Value;

use il_data::ContentId;
use il_sim_campaign::{CampaignEvent, CampaignStart, CampaignWorld};

use crate::bands::{HarnessEvent, SeedDriver, ai_driven, load_band_file};
use crate::codes;
use crate::output::{CliError, ExitClass};

/// Workers of the threaded runs.
pub const THREADS: usize = 8;

/// One file of the determinism corpus: a scenario, and for a band file the
/// interventions its `bands` block names, which the band harness applies
/// (so the corpus runs exactly what the bands measure).
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub scenario: Scenario,
    pub pin_morale: Vec<u8>,
    pub harness: Vec<HarnessEvent>,
    /// A band file's own `mods`, relative paths resolved; empty for a
    /// plain scenario.
    pub mods: Vec<PathBuf>,
    pub band: bool,
}

impl Entry {
    /// A scenario file as written.
    pub fn plain(path: &Path) -> anyhow::Result<Self> {
        Ok(Self {
            path: path.to_path_buf(),
            scenario: crate::load_scenario(path)?,
            pin_morale: Vec::new(),
            harness: Vec::new(),
            mods: Vec::new(),
            band: false,
        })
    }

    /// A band file: its scenario with its pins and harness events.
    pub fn band(path: &Path) -> anyhow::Result<Self> {
        let (scenario, bands) = load_band_file(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            scenario,
            pin_morale: bands.pin_morale,
            harness: bands.harness,
            mods: bands.mods,
            band: true,
        })
    }

    /// The file's name, as the messages say it.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Scripted scenarios reject nothing; band files and scenarios an
    /// engine AI drives (which may hit the one-tick race of SIM-CMD-005)
    /// must reject the same count every tick instead.
    pub fn strictness(&self) -> Strictness {
        if self.band || ai_driven(&self.scenario) {
            Strictness::SameRejections
        } else {
            Strictness::NoRejections
        }
    }
}

/// How a file's rejected commands are judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strictness {
    NoRejections,
    SameRejections,
}

/// What a file's determinism check ran, for the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Determinism {
    pub ticks: u32,
    pub snapshot_at: u32,
    /// The hash after the last tick, equal in all four runs.
    pub hash: StateHash,
    /// Commands rejected over the run, equal in all four runs.
    pub rejected: u32,
}

fn not_held(code: il_data::codes::Code, file: &Path, message: String) -> anyhow::Error {
    CliError::new(ExitClass::GameFault, code, message)
        .file(file)
        .into()
}

/// The first tick at which two hash vectors differ (`offset` ticks came
/// before them), or the tick after the shorter when one ran longer.
pub fn first_divergence(a: &[StateHash], b: &[StateHash], offset: u32) -> Option<u32> {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .map(|i| offset + i as u32 + 1)
        .or_else(|| (a.len() != b.len()).then_some(offset + a.len().min(b.len()) as u32 + 1))
}

/// One run's record: the hash after every tick and the rejections per tick.
struct Trace {
    hashes: Vec<StateHash>,
    rejected: Vec<u32>,
}

/// Steps `driver` to `until` completed ticks.
fn run_to(
    driver: &mut SeedDriver,
    until: u32,
    entry: &Entry,
    strict: Strictness,
) -> anyhow::Result<Trace> {
    let mut trace = Trace {
        hashes: Vec::with_capacity(until.saturating_sub(driver.tick().0) as usize),
        rejected: Vec::new(),
    };
    while driver.tick().0 < until {
        let (out, hash) = driver.step();
        if strict == Strictness::NoRejections && !out.rejected.is_empty() {
            return Err(not_held(
                codes::COMMAND_REJECTED,
                &entry.path,
                format!(
                    "{}: tick {}: rejected {:?}",
                    entry.name(),
                    driver.tick().0,
                    out.rejected
                ),
            ));
        }
        trace.rejected.push(out.rejected.len() as u32);
        trace.hashes.push(hash);
    }
    Ok(trace)
}

/// The budget a file is run for: its own `determinism` block (default
/// 10,000 ticks, the snapshot at 5,000), cut to `cap` ticks when one is
/// given, the snapshot then no later than half way.
pub fn budget(scenario: &Scenario, cap: Option<u32>) -> (u32, u32) {
    let own = scenario.determinism_budget();
    match cap {
        Some(cap) if cap < own.ticks => (cap, own.snapshot_at.min(cap / 2)),
        _ => (own.ticks, own.snapshot_at),
    }
}

/// REQ-TEST-002 for one file: the budget run on one thread, with a
/// snapshot on the way; the same again on one thread; on [`THREADS`]
/// threads; and from the snapshot restored into a fresh world. All four
/// give the same hash after every tick and reject the same commands.
/// A failure names the first tick that differs.
pub fn determinism(
    entry: &Entry,
    regs: &Arc<Registries>,
    cap: Option<u32>,
) -> anyhow::Result<Determinism> {
    let name = entry.name();
    let strict = entry.strictness();
    let (ticks, snapshot_at) = budget(&entry.scenario, cap);
    if snapshot_at == 0 || snapshot_at >= ticks {
        return Err(not_held(
            il_data::codes::OUT_OF_RANGE,
            &entry.path,
            format!(
                "{name}: determinism budget of {ticks} ticks with the snapshot at {snapshot_at}: the snapshot must fall inside the run"
            ),
        ));
    }
    let new = |threads: usize| {
        SeedDriver::new(
            &entry.scenario,
            None,
            &entry.pin_morale,
            &entry.harness,
            regs.clone(),
            threads,
        )
        .with_context(|| name.clone())
    };
    let diverged = |what: &str, tick: u32| {
        not_held(
            codes::NOT_DETERMINISTIC,
            &entry.path,
            format!("{name}: {what} at tick {tick}"),
        )
    };
    let rejections = |what: &str| {
        not_held(
            codes::NOT_DETERMINISTIC,
            &entry.path,
            format!("{name}: rejections differ {what}"),
        )
    };

    // Reference run: one thread, snapshot on the way.
    let mut reference = new(1)?;
    let mut trace = run_to(&mut reference, snapshot_at, entry, strict)?;
    let snapshot_bytes = reference.snapshot().to_bytes();
    let tail = run_to(&mut reference, ticks, entry, strict)?;
    trace.hashes.extend(tail.hashes);
    trace.rejected.extend(tail.rejected);
    anyhow::ensure!(
        trace.hashes.len() == ticks as usize,
        "{name}: ran {} ticks of {ticks}",
        trace.hashes.len()
    );

    // Same again on one thread: the run must reproduce itself.
    let again = run_to(&mut new(1)?, ticks, entry, strict)?;
    if let Some(t) = first_divergence(&trace.hashes, &again.hashes, 0) {
        return Err(diverged("two 1-thread runs diverge", t));
    }
    if trace.rejected != again.rejected {
        return Err(rejections("between 1-thread runs"));
    }

    // Multi-threaded executor.
    let mut threaded = new(THREADS)?;
    anyhow::ensure!(
        threaded.world.threads() == THREADS,
        "{name}: the world runs {} threads, not {THREADS}",
        threaded.world.threads()
    );
    let threaded = run_to(&mut threaded, ticks, entry, strict)?;
    if let Some(t) = first_divergence(&trace.hashes, &threaded.hashes, 0) {
        return Err(diverged(
            &format!("1-thread and {THREADS}-thread runs diverge"),
            t,
        ));
    }
    if trace.rejected != threaded.rejected {
        return Err(rejections("across threads"));
    }

    // Snapshot, restore into a fresh world, continue to the end.
    let snapshot = Snapshot::from_bytes(&snapshot_bytes)
        .with_context(|| format!("{name}: reading back the snapshot of tick {snapshot_at}"))?;
    let mut restored = SeedDriver::restored(
        &snapshot,
        &entry.scenario,
        &entry.pin_morale,
        &entry.harness,
        regs.clone(),
        THREADS,
    )
    .with_context(|| name.clone())?;
    anyhow::ensure!(
        restored.tick().0 == snapshot_at,
        "{name}: the restored world stands at tick {}, not {snapshot_at}",
        restored.tick().0
    );
    if restored.world.hash() != trace.hashes[snapshot_at as usize - 1] {
        return Err(diverged("hash(restore(snapshot)) differs", snapshot_at));
    }
    let tail = run_to(&mut restored, ticks, entry, strict)?;
    if let Some(t) = first_divergence(
        &trace.hashes[snapshot_at as usize..],
        &tail.hashes,
        snapshot_at,
    ) {
        return Err(diverged(
            "restored run diverges from the uninterrupted run",
            t,
        ));
    }
    if trace.rejected[snapshot_at as usize..] != tail.rejected[..] {
        return Err(rejections("after the restore"));
    }
    Ok(Determinism {
        ticks,
        snapshot_at,
        hash: trace.hashes[ticks as usize - 1],
        rejected: trace.rejected.iter().sum(),
    })
}

/// What a file's result check saw, for the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reconciled {
    /// The tick the run stopped at: the battle's end, or the cap.
    pub ticks: u32,
    pub ended: bool,
    pub winner: Option<u8>,
    pub killed: u32,
    pub fled: u32,
}

/// REQ-SIM-061, SIM-FLOW-018 for one scenario, run to its end or
/// `max_ticks`: per regiment `initial == survivors + fled + killed`, per
/// side the sum of `initial` is the setup's soldiers (the general included)
/// with the pending reinforcements, per regiment one row per setup group
/// that sums to the regiment's totals (SIM-FORM-015), and the summary is
/// the sums.
pub fn result(
    path: &Path,
    scenario: &Scenario,
    regs: &Arc<Registries>,
    max_ticks: u32,
) -> anyhow::Result<Reconciled> {
    let name = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut script = scenario.script();
    let mut world =
        BattleWorld::new(&scenario.setup, regs.clone()).with_context(|| name.clone())?;
    while world.phase() != BattlePhase::Ended && world.tick().0 < max_ticks {
        let commands = script.take_for(world.tick().next());
        world.step(&commands);
    }
    reconcile(
        path,
        &name,
        &scenario.setup,
        &world.result(),
        world.phase() == BattlePhase::Ended,
        world.tick().0,
    )
}

/// The same sums for a battle a campaign built (T5-070): `setup` is what
/// `CampaignWorld::battle_setup` or `battle_at` made of the armies and the
/// garrison that meet, reinforcements and allies included. The battle is
/// stepped as the campaign's simulated resolver steps it (the engine on
/// every side, SIM-CAMP-045) to its end or `max_ticks`, and its result
/// must also be one the campaign takes for that setup
/// (`il_sim_campaign::result_fits`: the regiments it sent, each with the
/// soldiers it went in with). `path` names the battle in the message; it
/// need be no file.
pub fn result_of_setup(
    path: &Path,
    setup: &BattleSetup,
    regs: &Arc<Registries>,
    max_ticks: u32,
) -> anyhow::Result<Reconciled> {
    let name = path.to_string_lossy().into_owned();
    let mut simulation =
        crate::autoresolve::Simulation::new(setup, regs.clone()).with_context(|| name.clone())?;
    simulation.step(max_ticks);
    let result = simulation.result();
    if !il_sim_campaign::result_fits(setup, &result) {
        return Err(not_held(
            codes::RESULT_MISMATCH,
            path,
            format!("{name}: the campaign would not take this result for the battle it built"),
        ));
    }
    reconcile(
        path,
        &name,
        setup,
        &result,
        simulation.ended(),
        simulation.tick(),
    )
}

/// The battles a campaign can open with (T5-070): every army of a power as
/// the campaign of `map` and `seed` starts, marched into each province
/// next to its own that its faction does not hold and that something
/// defends, as `CampaignWorld::battle_at` builds the battle. Each with a
/// name that says who marches where.
pub fn opening_battles(
    regs: &Arc<Registries>,
    map: &il_data::ContentId,
    seed: u64,
) -> anyhow::Result<Vec<(String, BattleSetup)>> {
    let start = il_sim_campaign::CampaignStart {
        map: map.clone(),
        seed,
        humans: Vec::new(),
    };
    let world = il_sim_campaign::CampaignWorld::new(&start, regs.clone())
        .map_err(|e| anyhow::anyhow!("{map}: {e}"))?;
    let provinces = &world.map().provinces;
    let mut battles = Vec::new();
    for army in world.armies() {
        let faction = &world.factions()[usize::from(army.faction.0)];
        if faction.rebels {
            continue;
        }
        for edge in &provinces[usize::from(army.province.0)].neighbours {
            let target = il_core::ProvinceId(edge.to);
            if let Some(setup) = world.battle_at(army.id, target) {
                battles.push((
                    format!(
                        "{map} seed {seed}: army {} of {} into {}",
                        army.id.0,
                        regs.factions.id_of(faction.content),
                        edge.province
                    ),
                    setup,
                ));
            }
        }
    }
    Ok(battles)
}

/// What the engine did as every faction over some turns of a campaign
/// (T5-073).
#[derive(Clone, Debug, Default)]
pub struct CampaignPlayed {
    /// The hash after each turn played, in order.
    pub hashes: Vec<StateHash>,
    /// The orders of the engine's own that the rules refused: the turn,
    /// the faction and the reason's code.
    pub refused: Vec<(u32, ContentId, &'static str)>,
}

/// A campaign of `map` as it starts with `seed`, the engine as every
/// faction.
pub fn campaign_start(
    map: &ContentId,
    seed: u64,
    regs: &Arc<Registries>,
) -> anyhow::Result<CampaignWorld> {
    let start = CampaignStart {
        map: map.clone(),
        seed,
        humans: Vec::new(),
    };
    CampaignWorld::new(&start, regs.clone())
        .map_err(|e| anyhow::Error::new(e).context(format!("starting `{map}`")))
}

/// Plays `world` on to the turn `to`, every battle the formula's, as
/// `il_cli campaign run` does.
pub fn campaign_turns(world: &mut CampaignWorld, to: u32) -> anyhow::Result<CampaignPlayed> {
    let mut played = CampaignPlayed::default();
    while world.turn().0 < to {
        let ended = world.turn().0;
        let mut events = world.end_turn().events;
        while world.turn().0 == ended && world.pending().is_some() {
            events.extend(world.resolve_waiting().events);
        }
        if world.turn().0 == ended {
            anyhow::bail!(
                "turn {ended} of `{}` did not end: the campaign waits for {:?}",
                world.map_id(),
                world.waiting()
            );
        }
        for event in &events {
            if let CampaignEvent::AiCommandRejected { faction, reason } = event {
                let id = world.faction_content(*faction).clone();
                played.refused.push((ended, id, reason.code().as_str()));
            }
        }
        played.hashes.push(world.hash());
    }
    Ok(played)
}

/// What [`campaign_determinism`] ran.
#[derive(Clone, Debug)]
pub struct CampaignDeterminism {
    pub turns: u32,
    pub snapshot_at: u32,
    /// The hash after the last turn.
    pub hash: StateHash,
}

/// REQ-TEST-002 for a campaign (T5-073): `turns` turns of `map` with the
/// engine as every faction, played twice from the start and once from a
/// snapshot of the midpoint restored into a fresh world. All three give
/// the same hash after every turn. A failure names the first turn that
/// differs; `file` is what the error names (the game's manifest).
pub fn campaign_determinism(
    file: &Path,
    map: &ContentId,
    seed: u64,
    turns: u32,
    regs: &Arc<Registries>,
) -> anyhow::Result<CampaignDeterminism> {
    let snapshot_at = turns / 2;
    if snapshot_at == 0 {
        return Err(not_held(
            il_data::codes::OUT_OF_RANGE,
            file,
            format!("{map}: {turns} turns leave no midpoint to restore at: at least 2"),
        ));
    }
    let diverged = |what: &str, turn: u32| {
        not_held(
            codes::CAMPAIGN_NOT_DETERMINISTIC,
            file,
            format!("{map}: {what} after turn {turn}"),
        )
    };
    let mut reference = campaign_start(map, seed, regs)?;
    let mut hashes = campaign_turns(&mut reference, snapshot_at)?.hashes;
    let snapshot = reference.snapshot();
    hashes.extend(campaign_turns(&mut reference, turns)?.hashes);

    let mut again = campaign_start(map, seed, regs)?;
    let second = campaign_turns(&mut again, turns)?.hashes;
    if let Some(t) = first_divergence(&hashes, &second, 0) {
        return Err(diverged("two runs from the start differ", t));
    }

    let mut restored = CampaignWorld::restore(&snapshot, regs.clone())
        .map_err(|e| anyhow::Error::new(e).context(format!("restoring `{map}`")))?;
    let tail = campaign_turns(&mut restored, turns)?.hashes;
    let from = snapshot_at as usize;
    if let Some(t) = first_divergence(&hashes[from.min(hashes.len())..], &tail, snapshot_at) {
        return Err(diverged(
            &format!("the run restored at turn {snapshot_at} differs from the run it was taken in"),
            t,
        ));
    }
    Ok(CampaignDeterminism {
        turns,
        snapshot_at,
        hash: reference.hash(),
    })
}

/// What [`result`] and [`result_of_setup`] hold a result to.
fn reconcile(
    path: &Path,
    name: &str,
    setup: &BattleSetup,
    r: &BattleResult,
    ended: bool,
    ticks: u32,
) -> anyhow::Result<Reconciled> {
    let wrong = |message: String| not_held(codes::RESULT_MISMATCH, path, message);
    if r.sides.len() != setup.sides.len() {
        return Err(wrong(format!(
            "{name}: the result has {} sides, the setup {}",
            r.sides.len(),
            setup.sides.len()
        )));
    }
    let mut killed = 0u32;
    let mut fled = 0u32;
    for (s, side) in r.sides.iter().enumerate() {
        let setup_side = &setup.sides[s];
        let setup_regiments = || {
            setup_side.regiments.iter().chain(
                setup_side
                    .reinforcements
                    .iter()
                    .flat_map(|g| g.regiments.iter()),
            )
        };
        let expected: u32 = setup_regiments().map(|x| u32::from(x.total())).sum::<u32>() + 1;
        let initial: u32 = side.regiments.iter().map(|x| u32::from(x.initial)).sum();
        if initial != expected {
            return Err(wrong(format!(
                "{name}: side {s} initial: the result counts {initial} soldiers, the setup {expected}"
            )));
        }
        for x in &side.regiments {
            if x.initial != x.survivors + x.fled + x.killed {
                return Err(wrong(format!(
                    "{name}: side {s} regiment {} does not reconcile: {x:?}",
                    x.id
                )));
            }
            killed += u32::from(x.killed);
            fled += u32::from(x.fled);
            let groups = setup_regiments()
                .find(|r| r.id == x.id)
                .map(|r| r.groups())
                .unwrap_or_default();
            if x.units.len() != groups.len() {
                return Err(wrong(format!(
                    "{name}: rows of regiment {}: {} in the result, {} groups in the setup",
                    x.id,
                    x.units.len(),
                    groups.len()
                )));
            }
            for (row, g) in x.units.iter().zip(&groups) {
                if row.unit_type != g.unit_type {
                    return Err(wrong(format!(
                        "{name}: regiment {}: a row of {} where the setup has {}",
                        x.id, row.unit_type, g.unit_type
                    )));
                }
                if row.initial != row.survivors + row.killed + row.fled {
                    return Err(wrong(format!(
                        "{name}: regiment {} group {} does not reconcile: {row:?}",
                        x.id, g.unit_type
                    )));
                }
            }
            let sum = |f: fn(&il_sim_battle::UnitGroupResult) -> u16| -> u32 {
                x.units.iter().map(|u| u32::from(f(u))).sum()
            };
            for (what, rows, whole) in [
                ("initial", sum(|u| u.initial), x.initial),
                ("survivors", sum(|u| u.survivors), x.survivors),
                ("killed", sum(|u| u.killed), x.killed),
                ("fled", sum(|u| u.fled), x.fled),
            ] {
                if rows != u32::from(whole) {
                    return Err(wrong(format!(
                        "{name}: regiment {}: its rows sum to {rows} {what}, the regiment has {whole}",
                        x.id
                    )));
                }
            }
        }
    }
    if r.summary.total_killed != killed || r.summary.total_fled != fled {
        return Err(wrong(format!(
            "{name}: the summary says {} killed and {} fled, the regiments sum to {killed} and {fled}",
            r.summary.total_killed, r.summary.total_fled
        )));
    }
    if !ended && r.winner.is_some() {
        return Err(wrong(format!(
            "{name}: a winner (side {}) before the battle ended",
            r.winner.unwrap_or_default()
        )));
    }
    Ok(Reconciled {
        ticks,
        ended,
        winner: r.winner,
        killed,
        fled,
    })
}

/// A locale key something names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyUse {
    /// The key itself (`rome.unit.hastati`, `il.hud.pause`).
    pub key: String,
    /// What names it: `units rome:hastati name_key`, or `engine` for a
    /// string of the engine's own UI.
    pub used_by: String,
}

/// The registry kinds, each with the folder its items live in.
fn registry_kinds() -> impl Iterator<Item = (KindTag, &'static str)> {
    KindTag::ALL
        .into_iter()
        .filter_map(|k| k.content_dir().map(|dir| (k, dir)))
}

fn keys_in(value: &Value, path: &str, found: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            for (name, v) in map {
                let here = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                match v {
                    Value::String(key) if name.ends_with("_key") => {
                        found.push((here, key.clone()));
                    }
                    _ => keys_in(v, &here, found),
                }
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                keys_in(v, &format!("{path}[{i}]"), found);
            }
        }
        _ => {}
    }
}

/// The locale keys a document names: every string field whose name ends
/// in `_key`, at any depth, as `(path of the field, key)`. A scenario file
/// names its generals this way.
pub fn keys_of(value: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    keys_in(value, "", &mut found);
    found.sort();
    found
}

/// Every locale key the loaded content names: each string field whose name
/// ends in `_key` (`name_key`, `description_key`), in every item of every
/// registry kind, after the mods' patches are merged.
pub fn content_keys(set: &ModSet) -> Result<Vec<KeyUse>, il_data::Diagnostics> {
    let mut uses = Vec::new();
    for (kind, dir) in registry_kinds() {
        for (id, value) in crate::describe::merged(kind, set)? {
            let mut found = Vec::new();
            keys_in(&value, "", &mut found);
            uses.extend(found.into_iter().map(|(field, key)| KeyUse {
                key,
                used_by: format!("{dir} {id} {field}"),
            }));
        }
    }
    uses.sort();
    Ok(uses)
}

/// The keys of the engine's own UI: the engine's strings as this build was
/// compiled with them (`il_data::engine`, T5-055), which every game loads
/// under its own. `locale_keys.rs` holds that every `"il.…"` literal of the
/// UI and the application is among them, so no engine string is ever bare.
pub fn engine_keys() -> BTreeSet<String> {
    il_data::engine::strings()
        .into_iter()
        .map(|(key, _)| key)
        .collect()
}

/// REQ-LOC-001 as a check: every key the content names and every key of
/// the engine's UI that the fallback language (`en`) does not have. Empty
/// when no string would be shown as its key.
pub fn missing_strings(regs: &Registries, set: &ModSet) -> anyhow::Result<Vec<KeyUse>> {
    let content = content_keys(set).map_err(|d| anyhow::anyhow!("{d}"))?;
    let mut missing: BTreeMap<String, String> = BTreeMap::new();
    for used in content {
        if !regs.locale.has(&used.key) {
            missing.entry(used.key).or_insert(used.used_by);
        }
    }
    for key in engine_keys() {
        if !regs.locale.has(&key) {
            missing.entry(key).or_insert_with(|| "engine".to_string());
        }
    }
    Ok(missing
        .into_iter()
        .map(|(key, used_by)| KeyUse { key, used_by })
        .collect())
}

/// How many keys [`missing_strings`] looks up: the content's (each key
/// once) and the engine's.
pub fn string_count(set: &ModSet) -> anyhow::Result<(usize, usize)> {
    let content: BTreeSet<String> = content_keys(set)
        .map_err(|d| anyhow::anyhow!("{d}"))?
        .into_iter()
        .map(|u| u.key)
        .collect();
    Ok((content.len(), engine_keys().len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_divergence_names_the_first_tick_that_differs() {
        let h = |n: u64| StateHash(n);
        assert_eq!(first_divergence(&[h(1), h(2)], &[h(1), h(2)], 0), None);
        assert_eq!(first_divergence(&[h(1), h(2)], &[h(1), h(3)], 0), Some(2));
        assert_eq!(first_divergence(&[h(1), h(2)], &[h(1), h(3)], 10), Some(12));
        // One run longer than the other differs at the first missing tick.
        assert_eq!(first_divergence(&[h(1)], &[h(1), h(2)], 0), Some(2));
    }

    #[test]
    fn a_cap_shortens_the_budget_and_keeps_the_snapshot_inside() {
        let s = crate::parse_scenario(
            "{ map_id: 'rome:test_field', seed: 1, sides: [], determinism: { ticks: 400, snapshot_at: 300 } }",
        )
        .unwrap();
        assert_eq!(budget(&s, None), (400, 300));
        assert_eq!(budget(&s, Some(200)), (200, 100));
        assert_eq!(budget(&s, Some(350)), (350, 175));
        assert_eq!(budget(&s, Some(1000)), (400, 300));
    }

    #[test]
    fn the_engine_has_keys_and_they_start_with_il() {
        let keys = engine_keys();
        assert!(keys.len() >= 20, "{}", keys.len());
        assert!(keys.iter().all(|k| k.starts_with("il.")));
        assert!(keys.iter().all(|k| k.split('.').count() >= 2));
    }

    #[test]
    fn key_fields_are_found_at_any_depth() {
        let value = serde_json::json!({
            "id": "x:a",
            "name_key": "x.a",
            "modes": [{ "description_key": "x.a.mode" }],
            "monkey": 3,
        });
        let mut found = Vec::new();
        keys_in(&value, "", &mut found);
        found.sort();
        assert_eq!(
            found,
            vec![
                (
                    "modes[0].description_key".to_string(),
                    "x.a.mode".to_string()
                ),
                ("name_key".to_string(), "x.a".to_string()),
            ]
        );
    }
}
