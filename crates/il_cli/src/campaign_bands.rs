//! `il_cli campaign bands` (T5-031; REQ-TEST-004, Simulation Spec §15.3,
//! Agent Interface Spec §5.7): the campaign's outcome harness, as
//! [`crate::bands`] is a battle's.
//!
//! A campaign band file names a campaign map and carries a `bands` object:
//! a seed count and base, the turn every seed is played to and a list of
//! clauses. Every seed is a campaign the engine plays alone, each faction
//! the engine's; a clause is a per-seed boolean over what
//! `il_cli campaign run --table` would have written and over the events
//! the turns raised, and it holds when it is true in at least
//! `min_fraction` and at most `max_fraction` of the seeds.
//!
//! "At turn T" is always the world standing at turn T: the table's rows of
//! that turn, and the events of the turns that ended before it.
//!
//! The harness reads a finished campaign and nothing here feeds one.
#![allow(
    clippy::float_arithmetic,
    reason = "harness statistics over finished campaigns, never sim state"
)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use il_data::json5::{FileId, parse_json5};
use il_data::{ContentId, Registries};
use il_sim_campaign::{CampaignEvent, CampaignStart, CampaignWorld};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bands::AssertionResult;
use crate::output::{CliError, ExitClass, file_fault, in_file};

/// The folder of a game's campaign band files, under its root.
pub const FOLDER: &str = "campaign_bands";

/// The columns of the campaign table a `value_at` clause may read.
pub const COLUMNS: [&str; 8] = [
    "provinces",
    "treasury",
    "income",
    "expenses",
    "armies",
    "regiments",
    "soldiers",
    "wars",
];

/// Every power of the campaign: each faction but the rebels.
pub const EVERY_POWER: &str = "*";

/// Options of `il_cli campaign bands`.
#[derive(Clone, Debug)]
pub struct CampaignBandOptions {
    /// Folder of campaign band files (`*.json5`), or one file.
    pub dir: PathBuf,
    /// Override every file's seed count.
    pub seeds: Option<u32>,
    /// Stop every seed at this turn at the latest (smoke runs). A clause
    /// about a later turn is not measured.
    pub turns: Option<u32>,
    /// Seeds run in parallel on this many OS threads.
    pub jobs: usize,
    /// Write the report as JSON.
    pub report: Option<PathBuf>,
    /// Mod root holding `mod.json5` and `content/`.
    pub content_root: PathBuf,
    /// Extra mod folders loaded after the game.
    pub mods: Vec<PathBuf>,
}

impl CampaignBandOptions {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            seeds: None,
            turns: None,
            jobs: 1,
            report: None,
            content_root: PathBuf::from("game"),
            mods: Vec::new(),
        }
    }
}

/// A campaign band file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignBandFile {
    /// What the file is for, in a line.
    #[serde(default)]
    pub name: String,
    /// The Content ID of a campaign map of the content.
    pub campaign: String,
    pub bands: CampaignBands,
}

/// The `bands` block of a campaign band file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignBands {
    /// Seeds per run: seed `i` plays the campaign with `seed_base + i`.
    pub seeds: u32,
    pub seed_base: u64,
    /// The turn every seed is played to, as `campaign run --turns`.
    pub turns: u32,
    /// Extra mod folders (relative to the band file) loaded after the game
    /// and the `--mod` folders for this file only.
    #[serde(default)]
    pub mods: Vec<PathBuf>,
    pub assertions: Vec<CampaignAssertion>,
}

fn d_one() -> f32 {
    1.0
}
fn d_true() -> bool {
    true
}

/// One clause with the seed fractions in which it must hold.
#[derive(Clone, Debug, Deserialize)]
pub struct CampaignAssertion {
    pub name: String,
    #[serde(flatten)]
    pub kind: Clause,
    #[serde(default = "d_one")]
    pub min_fraction: f32,
    #[serde(default = "d_one")]
    pub max_fraction: f32,
    /// `false`: evaluated and printed as `skip`, never failing.
    #[serde(default = "d_true")]
    pub active: bool,
}

/// Per-seed booleans. A `faction` is a faction's Content ID, or `"*"` for
/// every power (each faction but the rebels): the clause then holds in a
/// seed when it holds for each of them.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Clause {
    /// The faction is not destroyed at `turn`.
    AliveAt { faction: String, turn: u32 },
    /// The faction's `column` of the campaign table at `turn` is at least
    /// `min` and at most `max` (each optional).
    ValueAt {
        faction: String,
        column: String,
        turn: u32,
        #[serde(default)]
        min: Option<f64>,
        #[serde(default)]
        max: Option<f64>,
    },
    /// Such an event was raised in a turn before `turn`; with `faction`,
    /// an event of that faction's.
    HappensBy {
        event: BandEvent,
        turn: u32,
        #[serde(default)]
        faction: Option<String>,
    },
    /// No such event was raised in a turn before `turn`.
    NotBefore {
        event: BandEvent,
        turn: u32,
        #[serde(default)]
        faction: Option<String>,
    },
    /// No engine faction gave itself a command the rules refused.
    NoRejectedCommands,
}

impl Clause {
    /// The turn the clause is about; none for one about the whole run.
    pub fn turn(&self) -> Option<u32> {
        match self {
            Clause::AliveAt { turn, .. }
            | Clause::ValueAt { turn, .. }
            | Clause::HappensBy { turn, .. }
            | Clause::NotBefore { turn, .. } => Some(*turn),
            Clause::NoRejectedCommands => None,
        }
    }

    /// The faction the clause names, if it names one.
    fn faction(&self) -> Option<&str> {
        match self {
            Clause::AliveAt { faction, .. } | Clause::ValueAt { faction, .. } => Some(faction),
            Clause::HappensBy { faction, .. } | Clause::NotBefore { faction, .. } => {
                faction.as_deref()
            }
            Clause::NoRejectedCommands => None,
        }
    }

    /// The fields a clause of this kind may carry, beside the common ones.
    fn fields(kind: &str) -> Option<&'static [&'static str]> {
        Some(match kind {
            "alive_at" => &["faction", "turn"],
            "value_at" => &["faction", "column", "turn", "min", "max"],
            "happens_by" | "not_before" => &["event", "turn", "faction"],
            "no_rejected_commands" => &[],
            _ => return None,
        })
    }
}

/// The events a clause may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BandEvent {
    /// A war was declared; its factions are the two parties.
    WarDeclared,
    /// A war was declared between two powers, neither the rebels.
    WarBetweenPowers,
    /// A province changed hands; its faction is the one that took it.
    ProvinceCaptured,
    /// A faction was destroyed; its faction is that one.
    FactionDestroyed,
    /// A rebel army rose; its faction is the province's owner.
    Rebellion,
    /// The campaign was won; its faction is the winner.
    Victory,
}

impl BandEvent {
    pub const ALL: [BandEvent; 6] = [
        BandEvent::WarDeclared,
        BandEvent::WarBetweenPowers,
        BandEvent::ProvinceCaptured,
        BandEvent::FactionDestroyed,
        BandEvent::Rebellion,
        BandEvent::Victory,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BandEvent::WarDeclared => "war_declared",
            BandEvent::WarBetweenPowers => "war_between_powers",
            BandEvent::ProvinceCaptured => "province_captured",
            BandEvent::FactionDestroyed => "faction_destroyed",
            BandEvent::Rebellion => "rebellion",
            BandEvent::Victory => "victory",
        }
    }
}

/// An event a seed raised: the turn that was ending, and whose it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SeenEvent {
    pub turn: u32,
    pub event: BandEvent,
    /// The Content IDs of the factions the event is of.
    pub factions: Vec<String>,
}

/// One seed's campaign, as far as the clauses read it.
#[derive(Clone, Debug, Serialize)]
pub struct CampaignSeedOutcome {
    pub seed: u64,
    /// The turn the world stood at when the run stopped.
    pub turn: u32,
    /// The world's hash there.
    pub hash: String,
    /// Commands the engine's factions gave themselves that were refused.
    pub rejected: u32,
    /// The events a clause may name, in the order raised. A war between
    /// two powers is listed once, as `war_declared`.
    pub events: Vec<SeenEvent>,
    /// The campaign table's rows at the last turn, a row a faction.
    pub last: Vec<Value>,
    /// The table's rows at every turn, by the turn.
    #[serde(skip)]
    pub rows: BTreeMap<u32, Vec<Value>>,
}

impl CampaignSeedOutcome {
    /// The powers of the campaign, by Content ID.
    pub fn powers(&self) -> Vec<&str> {
        self.last
            .iter()
            .filter(|row| row["rebels"] == Value::Bool(false))
            .filter_map(|row| row["faction"].as_str())
            .collect()
    }

    fn is_faction(&self, id: &str) -> bool {
        self.last.iter().any(|row| row["faction"] == id)
    }

    /// The factions a clause's `faction` stands for.
    fn named<'a>(&'a self, faction: &'a str) -> Vec<&'a str> {
        if faction == EVERY_POWER {
            self.powers()
        } else {
            vec![faction]
        }
    }

    fn row(&self, turn: u32, faction: &str) -> anyhow::Result<&Value> {
        self.rows
            .get(&turn)
            .and_then(|rows| rows.iter().find(|row| row["faction"] == faction))
            .with_context(|| format!("the run has no row of {faction} at turn {turn}"))
    }

    /// Whether an `event` was raised before `turn`: of `faction` when one
    /// is named, of anyone otherwise.
    fn seen(&self, event: BandEvent, turn: u32, faction: Option<&str>) -> bool {
        let powers = self.powers();
        self.events.iter().any(|e| {
            let kind = match event {
                BandEvent::WarBetweenPowers => {
                    e.event == BandEvent::WarDeclared
                        && e.factions.iter().all(|f| powers.contains(&f.as_str()))
                }
                other => e.event == other,
            };
            kind && e.turn < turn && faction.is_none_or(|f| e.factions.iter().any(|of| of == f))
        })
    }

    /// The clause as this seed's boolean.
    pub fn holds(&self, clause: &Clause) -> anyhow::Result<bool> {
        Ok(match clause {
            Clause::AliveAt { faction, turn } => {
                let mut all = true;
                for f in self.named(faction) {
                    all &= self.row(*turn, f)?["destroyed"] == Value::Bool(false);
                }
                all
            }
            Clause::ValueAt {
                faction,
                column,
                turn,
                min,
                max,
            } => {
                let mut all = true;
                for f in self.named(faction) {
                    let value = self.row(*turn, f)?[column.as_str()]
                        .as_f64()
                        .with_context(|| format!("the campaign table has no number `{column}`"))?;
                    all &= min.is_none_or(|m| value >= m) && max.is_none_or(|m| value <= m);
                }
                all
            }
            Clause::HappensBy {
                event,
                turn,
                faction,
            } => match faction.as_deref() {
                Some(f) => self
                    .named(f)
                    .into_iter()
                    .all(|f| self.seen(*event, *turn, Some(f))),
                None => self.seen(*event, *turn, None),
            },
            Clause::NotBefore {
                event,
                turn,
                faction,
            } => match faction.as_deref() {
                Some(f) => !self
                    .named(f)
                    .into_iter()
                    .any(|f| self.seen(*event, *turn, Some(f))),
                None => !self.seen(*event, *turn, None),
            },
            Clause::NoRejectedCommands => self.rejected == 0,
        })
    }
}

/// Reads a campaign band file.
pub fn load_file(path: &Path) -> anyhow::Result<CampaignBandFile> {
    file_from_value(read_json(path)?, path)
}

/// The file as JSON.
pub fn read_json(path: &Path) -> anyhow::Result<Value> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading campaign band file {}", path.display()))?;
    parse_json5(&text, FileId(0))
        .map(|v| v.to_json())
        .map_err(|e| {
            anyhow::Error::from(
                CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                    .at(e.span.line, e.span.col)
                    .file(path),
            )
        })
        .with_context(|| format!("parsing campaign band file {}", path.display()))
}

/// Whether a file read as JSON is a campaign band file: it names a
/// `campaign`, where a battle's file carries a `setup`.
pub fn is_campaign_file(json: &Value) -> bool {
    json.get("campaign").is_some() && json.get("setup").is_none()
}

/// [`load_file`] on a file already read: `json` is what `path` holds, or
/// that with fields changed (`il_cli sweep --set scenario.…`).
pub fn file_from_value(json: Value, path: &Path) -> anyhow::Result<CampaignBandFile> {
    let fault =
        |code, message: String| file_fault(code, path, format!("{}: {message}", path.display()));
    // A clause's own fields are checked by hand: a misspelt `min` must not
    // read as "no minimum".
    if let Some(list) = json.pointer("/bands/assertions").and_then(Value::as_array) {
        for a in list {
            let (Some(object), Some(kind)) = (a.as_object(), a.get("kind").and_then(Value::as_str))
            else {
                continue;
            };
            let Some(own) = Clause::fields(kind) else {
                continue;
            };
            let name = a.get("name").and_then(Value::as_str).unwrap_or(kind);
            for key in object.keys() {
                let common = ["name", "kind", "min_fraction", "max_fraction", "active"];
                if !common.contains(&key.as_str()) && !own.contains(&key.as_str()) {
                    return Err(fault(
                        il_data::codes::UNKNOWN_FIELD,
                        format!("bands: {name}: a `{kind}` clause has no field `{key}`"),
                    ));
                }
            }
        }
    }
    let mut file: CampaignBandFile = serde_json::from_value(json)
        .map_err(|e| fault(il_data::codes::INVALID_VALUE, e.to_string()))?;
    ContentId::new(&file.campaign)
        .map_err(|e| fault(il_data::codes::BAD_FORMAT, format!("campaign: {e}")))?;
    if file.bands.seeds == 0 {
        return Err(fault(
            il_data::codes::OUT_OF_RANGE,
            "bands.seeds must be at least 1".to_string(),
        ));
    }
    for a in &file.bands.assertions {
        if let Some(turn) = a.kind.turn()
            && turn > file.bands.turns
        {
            return Err(fault(
                il_data::codes::OUT_OF_RANGE,
                format!(
                    "bands: {}: it reads turn {turn}, and the file plays to turn {}",
                    a.name, file.bands.turns
                ),
            ));
        }
        if let Clause::ValueAt {
            column, min, max, ..
        } = &a.kind
        {
            if !COLUMNS.contains(&column.as_str()) {
                return Err(fault(
                    il_data::codes::NOT_ALLOWED,
                    format!(
                        "bands: {}: no column `{column}`: the campaign table has {}",
                        a.name,
                        COLUMNS.join(", ")
                    ),
                ));
            }
            if min.is_none() && max.is_none() {
                return Err(fault(
                    il_data::codes::MISSING_FIELD,
                    format!(
                        "bands: {}: a `value_at` clause needs `min`, `max` or both",
                        a.name
                    ),
                ));
            }
        }
    }
    // `mods` are written relative to the band file.
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    file.bands.mods = file.bands.mods.iter().map(|m| dir.join(m)).collect();
    Ok(file)
}

/// Plays one seed of `map` to `turns` with the engine as every faction.
pub fn run_seed(
    map: &ContentId,
    seed: u64,
    turns: u32,
    regs: Arc<Registries>,
) -> anyhow::Result<CampaignSeedOutcome> {
    let start = CampaignStart {
        map: map.clone(),
        seed,
        humans: Vec::new(),
    };
    let mut world = CampaignWorld::new(&start, regs)
        .map_err(|e| anyhow::Error::new(e).context(format!("starting `{map}`")))?;
    let name = |world: &CampaignWorld, id| world.faction_content(id).as_str().to_string();
    let mut rows = BTreeMap::new();
    rows.insert(world.turn().0, crate::campaign::table_rows(&world));
    let mut events = Vec::new();
    let mut rejected = 0u32;
    while world.turn().0 < turns {
        let ended = world.turn().0;
        let mut raised = world.end_turn().events;
        while world.turn().0 == ended && world.pending().is_some() {
            raised.extend(world.resolve_waiting().events);
        }
        if world.turn().0 == ended {
            anyhow::bail!(
                "turn {ended} of `{map}` did not end: the campaign waits for {:?}",
                world.waiting()
            );
        }
        for event in &raised {
            let (kind, factions) = match event {
                CampaignEvent::WarDeclared { a, b } => (
                    BandEvent::WarDeclared,
                    vec![name(&world, *a), name(&world, *b)],
                ),
                CampaignEvent::ProvinceCaptured { by, .. } => {
                    (BandEvent::ProvinceCaptured, vec![name(&world, *by)])
                }
                CampaignEvent::FactionDestroyed { faction } => {
                    (BandEvent::FactionDestroyed, vec![name(&world, *faction)])
                }
                CampaignEvent::RebellionSpawned { province, .. } => {
                    let owner = world
                        .provinces()
                        .iter()
                        .find(|p| p.id == *province)
                        .map(|p| name(&world, p.owner));
                    (BandEvent::Rebellion, owner.into_iter().collect())
                }
                CampaignEvent::CampaignWon { faction } => {
                    (BandEvent::Victory, vec![name(&world, *faction)])
                }
                CampaignEvent::AiCommandRejected { .. } => {
                    rejected += 1;
                    continue;
                }
                _ => continue,
            };
            events.push(SeenEvent {
                turn: ended,
                event: kind,
                factions,
            });
        }
        rows.insert(world.turn().0, crate::campaign::table_rows(&world));
    }
    Ok(CampaignSeedOutcome {
        seed,
        turn: world.turn().0,
        hash: world.hash().to_string(),
        rejected,
        events,
        last: crate::campaign::table_rows(&world),
        rows,
    })
}

/// Plays `seeds` seeds of `map` from `seed_base`, `jobs` at a time, and
/// returns them in seed order.
pub fn run_file(
    map: &ContentId,
    seed_base: u64,
    seeds: u32,
    turns: u32,
    jobs: usize,
    regs: &Arc<Registries>,
) -> anyhow::Result<Vec<CampaignSeedOutcome>> {
    let seeds = seeds.max(1);
    let jobs = jobs.clamp(1, seeds as usize);
    let next = std::sync::atomic::AtomicU32::new(0);
    let results: Mutex<Vec<(u64, anyhow::Result<CampaignSeedOutcome>)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if i >= seeds {
                        break;
                    }
                    let seed = seed_base + u64::from(i);
                    let r = run_seed(map, seed, turns, regs.clone());
                    results.lock().expect("no poisoned seed").push((seed, r));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("no poisoned seed");
    results.sort_by_key(|(seed, _)| *seed);
    results
        .into_iter()
        .map(|(seed, r)| r.with_context(|| format!("seed {seed}")))
        .collect()
}

/// The map a file names, when the content has it.
pub fn map_of(
    file: &CampaignBandFile,
    regs: &Registries,
    path: &Path,
) -> anyhow::Result<ContentId> {
    let map = ContentId::new(&file.campaign).map_err(|e| {
        file_fault(
            il_data::codes::BAD_FORMAT,
            path,
            format!("{}: campaign: {e}", path.display()),
        )
    })?;
    if regs.campaign_maps.ids().any(|id| *id == map) {
        return Ok(map);
    }
    let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
    have.sort_unstable();
    Err(file_fault(
        il_data::codes::UNKNOWN_REFERENCE,
        path,
        if have.is_empty() {
            format!(
                "{}: no campaign map `{map}`: the content has no campaign map",
                path.display()
            )
        } else {
            format!(
                "{}: no campaign map `{map}` in the content: it has {}",
                path.display(),
                have.join(", ")
            )
        },
    ))
}

/// How each clause fared over `outcomes`. A clause about a turn the run
/// did not reach (a run cut by `--turns`) is a `skip`.
pub fn evaluate(
    bands: &CampaignBands,
    outcomes: &[CampaignSeedOutcome],
) -> anyhow::Result<Vec<AssertionResult>> {
    let seeds = outcomes.len() as u32;
    let reached = outcomes.iter().map(|o| o.turn).min().unwrap_or(0);
    bands
        .assertions
        .iter()
        .map(|a| {
            let mut result = AssertionResult {
                name: a.name.clone(),
                active: a.active,
                held: 0,
                seeds,
                min_fraction: a.min_fraction,
                max_fraction: a.max_fraction,
                status: "skip".to_string(),
                note: String::new(),
                detail: String::new(),
                detail_need: String::new(),
            };
            if let Some(faction) = a.kind.faction()
                && faction != EVERY_POWER
                && let Some(first) = outcomes.first()
                && !first.is_faction(faction)
            {
                let have: Vec<&str> = first
                    .last
                    .iter()
                    .filter_map(|row| row["faction"].as_str())
                    .collect();
                return Err(crate::output::game_fault(
                    il_data::codes::UNKNOWN_REFERENCE,
                    format!(
                        "{}: no faction `{faction}` in the campaign: it has {}",
                        a.name,
                        have.join(", ")
                    ),
                ));
            }
            if a.kind.turn().is_some_and(|turn| turn > reached) {
                result.note = "not measured in a run cut by --turns".to_string();
                return Ok(result);
            }
            let mut missed = Vec::new();
            for o in outcomes {
                if o.holds(&a.kind).with_context(|| a.name.clone())? {
                    result.held += 1;
                } else {
                    missed.push(o.seed.to_string());
                }
            }
            let fraction = if seeds == 0 {
                0.0
            } else {
                result.held as f32 / seeds as f32
            };
            const EPS: f32 = 1e-6;
            let enough = fraction + EPS >= a.min_fraction;
            let ok = enough && fraction - EPS <= a.max_fraction;
            if a.active {
                result.status = if ok { "pass" } else { "FAIL" }.to_string();
                if !enough {
                    const SHOWN: usize = 10;
                    let more = missed.len().saturating_sub(SHOWN);
                    missed.truncate(SHOWN);
                    result.note = format!(
                        "not in seed{} {}{}",
                        if missed.len() == 1 { "" } else { "s" },
                        missed.join(", "),
                        if more > 0 {
                            format!(" and {more} more")
                        } else {
                            String::new()
                        }
                    );
                }
            }
            Ok(result)
        })
        .collect()
}

/// One file's run.
#[derive(Clone, Debug, Serialize)]
pub struct CampaignFileReport {
    pub file: String,
    pub campaign: String,
    pub seeds: u32,
    pub seed_base: u64,
    /// The turn the seeds were played to.
    pub turns: u32,
    pub outcomes: Vec<CampaignSeedOutcome>,
    pub assertions: Vec<AssertionResult>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CampaignBandReport {
    pub files: Vec<CampaignFileReport>,
    pub passed: u32,
    pub failed: u32,
    pub skipped: u32,
    /// Rejected commands of the engine's factions, summed over every seed
    /// and file.
    pub rejected: u32,
}

fn mean(values: impl Iterator<Item = f64>, n: usize) -> f64 {
    values.sum::<f64>() / n.max(1) as f64
}

/// How often each event came about a seed, on average; `victory` as the
/// seeds that were won.
pub fn event_means(outcomes: &[CampaignSeedOutcome]) -> BTreeMap<&'static str, f64> {
    let count = |event: BandEvent| {
        mean(
            outcomes.iter().map(|o| {
                let powers = o.powers();
                o.events
                    .iter()
                    .filter(|e| match event {
                        BandEvent::WarBetweenPowers => {
                            e.event == BandEvent::WarDeclared
                                && e.factions.iter().all(|f| powers.contains(&f.as_str()))
                        }
                        other => e.event == other,
                    })
                    .count() as f64
            }),
            outcomes.len(),
        )
    };
    BandEvent::ALL
        .into_iter()
        .map(|e| (e.name(), count(e)))
        .collect()
}

/// The line under a file's rows: what its seeds came to.
fn summary(outcomes: &[CampaignSeedOutcome], rejected: u32) -> String {
    let events = event_means(outcomes);
    let won = outcomes
        .iter()
        .filter(|o| o.events.iter().any(|e| e.event == BandEvent::Victory))
        .count();
    let provinces: Vec<String> = outcomes
        .first()
        .map(|first| {
            first
                .last
                .iter()
                .filter_map(|row| row["faction"].as_str())
                .map(|faction| {
                    let held = mean(
                        outcomes.iter().map(|o| {
                            o.last
                                .iter()
                                .find(|row| row["faction"] == faction)
                                .and_then(|row| row["provinces"].as_f64())
                                .unwrap_or(0.0)
                        }),
                        outcomes.len(),
                    );
                    format!("{faction} {held:.1}")
                })
                .collect()
        })
        .unwrap_or_default();
    format!(
        "{} seeds to turn {}: wars {:.1}, captures {:.1}, rebellions {:.1}, destroyed {:.1}, won {}/{}; provinces {}{}",
        outcomes.len(),
        outcomes.iter().map(|o| o.turn).min().unwrap_or(0),
        events["war_declared"],
        events["province_captured"],
        events["rebellion"],
        events["faction_destroyed"],
        won,
        outcomes.len(),
        provinces.join(", "),
        if rejected > 0 {
            format!(", {rejected} rejected commands")
        } else {
            String::new()
        }
    )
}

/// Runs every campaign band file under `opts.dir`, prints the table and
/// returns the report. The caller decides the exit code from
/// `report.failed`.
pub fn run_bands(
    opts: &CampaignBandOptions,
    out: &mut dyn Write,
) -> anyhow::Result<CampaignBandReport> {
    let base = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let mut report = CampaignBandReport::default();
    writeln!(
        out,
        "{:<34} {:<40} {:>7} {:<12} result",
        "campaign", "assertion", "held", "need"
    )?;
    for path in crate::bands::band_files(&opts.dir)? {
        let name = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file = load_file(&path)?;
        let regs = crate::bands::registries_for(
            &base,
            &opts.content_root,
            &opts.mods,
            &file.bands.mods,
            &path,
            "bands.mods",
        )?;
        let map = map_of(&file, &regs, &path)?;
        let seeds = opts.seeds.unwrap_or(file.bands.seeds).max(1);
        let turns = opts
            .turns
            .map_or(file.bands.turns, |t| t.min(file.bands.turns));
        let outcomes = run_file(&map, file.bands.seed_base, seeds, turns, opts.jobs, &regs)
            .map_err(|e| in_file(e, &path))?;
        let assertions = evaluate(&file.bands, &outcomes).map_err(|e| in_file(e, &path))?;
        let rejected: u32 = outcomes.iter().map(|o| o.rejected).sum();
        report.rejected += rejected;
        for a in &assertions {
            match a.status.as_str() {
                "pass" => report.passed += 1,
                "FAIL" => report.failed += 1,
                _ => report.skipped += 1,
            }
            crate::bands::write_row(out, &name, a)?;
            if !a.note.is_empty() {
                writeln!(out, "{:<34}   {}", "", a.note)?;
            }
        }
        writeln!(out, "{:<34}   {}", "", summary(&outcomes, rejected))?;
        report.files.push(CampaignFileReport {
            file: name,
            campaign: map.as_str().to_string(),
            seeds: outcomes.len() as u32,
            seed_base: file.bands.seed_base,
            turns,
            outcomes,
            assertions,
        });
    }
    writeln!(
        out,
        "campaign bands: {} pass, {} FAIL, {} skip{}",
        report.passed,
        report.failed,
        report.skipped,
        if report.rejected > 0 {
            format!(", {} rejected commands", report.rejected)
        } else {
            String::new()
        }
    )?;
    if let Some(path) = &opts.report {
        std::fs::write(path, serde_json::to_string_pretty(&report)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(turn: u32, faction: &str, rebels: bool, destroyed: bool, treasury: i64) -> Value {
        json!({
            "turn": turn, "faction": faction, "rebels": rebels, "destroyed": destroyed,
            "provinces": 3, "treasury": treasury, "income": 100, "expenses": 40,
            "armies": 1, "regiments": 3, "soldiers": 360, "wars": 0,
        })
    }

    /// A campaign of two powers and the rebels seen at turns 1 to 3: `b`
    /// is destroyed in turn 2, in which `a` took a province and won.
    fn outcome(rejected: u32) -> CampaignSeedOutcome {
        let at = |turn: u32, gone: bool| {
            vec![
                row(turn, "t:a", false, false, 500),
                row(turn, "t:b", false, gone, -20),
                row(turn, "t:rebels", true, false, 0),
            ]
        };
        let seen = |turn, event, factions: &[&str]| SeenEvent {
            turn,
            event,
            factions: factions.iter().map(|f| f.to_string()).collect(),
        };
        CampaignSeedOutcome {
            seed: 1,
            turn: 3,
            hash: String::new(),
            rejected,
            events: vec![
                seen(1, BandEvent::WarDeclared, &["t:a", "t:b"]),
                seen(2, BandEvent::ProvinceCaptured, &["t:a"]),
                seen(2, BandEvent::FactionDestroyed, &["t:b"]),
                seen(2, BandEvent::Victory, &["t:a"]),
            ],
            last: at(3, true),
            rows: BTreeMap::from([(1, at(1, false)), (2, at(2, false)), (3, at(3, true))]),
        }
    }

    fn clause(text: Value) -> Clause {
        serde_json::from_value(text).unwrap()
    }

    #[test]
    fn a_turn_is_the_world_standing_at_it() {
        let o = outcome(0);
        // Destroyed while turn 2 ended: alive at 2, gone at 3.
        let alive = |turn| {
            o.holds(&clause(
                json!({ "kind": "alive_at", "faction": "*", "turn": turn }),
            ))
            .unwrap()
        };
        assert!(alive(2));
        assert!(!alive(3));
        // The war of turn 1 is seen from turn 2 on, and not before it.
        let by = |kind: &str, event: &str, turn| {
            o.holds(&clause(
                json!({ "kind": kind, "event": event, "turn": turn }),
            ))
            .unwrap()
        };
        assert!(!by("happens_by", "war_between_powers", 1));
        assert!(by("happens_by", "war_between_powers", 2));
        assert!(by("not_before", "victory", 2));
        assert!(!by("not_before", "victory", 3));
    }

    #[test]
    fn every_power_leaves_the_rebels_out() {
        let o = outcome(0);
        assert_eq!(o.powers(), ["t:a", "t:b"]);
        let value = |faction: &str, min: i64| {
            o.holds(&clause(json!({
                "kind": "value_at", "faction": faction, "column": "treasury", "turn": 2, "min": min,
            })))
            .unwrap()
        };
        // The rebels' 0 would fail `min: -20`'s neighbour `min: 1`; they are not asked.
        assert!(value("*", -20));
        assert!(!value("*", 1));
        assert!(value("t:a", 1));
        // An event of each power, and of one.
        let captured = |faction: &str| {
            o.holds(&clause(json!({
                "kind": "happens_by", "event": "province_captured", "turn": 3, "faction": faction,
            })))
            .unwrap()
        };
        assert!(captured("t:a"));
        assert!(!captured("*"));
    }

    #[test]
    fn a_refused_command_fails_its_clause() {
        let no_rejected = clause(json!({ "kind": "no_rejected_commands" }));
        assert!(outcome(0).holds(&no_rejected).unwrap());
        assert!(!outcome(1).holds(&no_rejected).unwrap());
    }

    #[test]
    fn a_file_is_refused_for_what_it_cannot_mean() {
        let file = |assertion: Value| {
            file_from_value(
                json!({
                    "campaign": "t:map",
                    "bands": { "seeds": 2, "seed_base": 1, "turns": 10, "assertions": [assertion] },
                }),
                Path::new("x.json5"),
            )
            .map(|_| ())
            .map_err(|e| format!("{e:#}"))
        };
        assert!(
            file(json!({ "name": "n", "kind": "alive_at", "faction": "*", "turn": 10 })).is_ok()
        );
        let late = file(json!({ "name": "n", "kind": "alive_at", "faction": "*", "turn": 11 }));
        assert!(late.unwrap_err().contains("plays to turn 10"));
        let typo = file(json!({
            "name": "n", "kind": "value_at", "faction": "*", "column": "treasury", "turn": 5, "minimum": 1,
        }));
        assert!(typo.unwrap_err().contains("no field `minimum`"));
        let column = file(json!({
            "name": "n", "kind": "value_at", "faction": "*", "column": "gold", "turn": 5, "min": 1,
        }));
        assert!(column.unwrap_err().contains("no column `gold`"));
        let open = file(json!({
            "name": "n", "kind": "value_at", "faction": "*", "column": "treasury", "turn": 5,
        }));
        assert!(open.unwrap_err().contains("needs `min`, `max` or both"));
    }

    #[test]
    fn a_clause_past_a_cut_run_is_skipped() {
        let bands: CampaignBands = serde_json::from_value(json!({
            "seeds": 1, "seed_base": 1, "turns": 10,
            "assertions": [
                { "name": "late", "kind": "alive_at", "faction": "t:a", "turn": 4 },
                { "name": "early", "kind": "alive_at", "faction": "t:b", "turn": 3 },
                { "name": "clean", "kind": "no_rejected_commands" },
            ],
        }))
        .unwrap();
        let results = evaluate(&bands, &[outcome(0)]).unwrap();
        let status: Vec<&str> = results.iter().map(|r| r.status.as_str()).collect();
        assert_eq!(status, ["skip", "FAIL", "pass"]);
        assert_eq!(results[1].note, "not in seed 1");
    }
}
