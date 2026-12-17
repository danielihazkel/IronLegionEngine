//! `il_cli campaign run` (T5-027): a campaign played by the engine alone,
//! with no window. Every faction is the engine's; the world is asked to
//! end its turn until it has reached the turn asked for, and after each
//! turn a `turn,hash` line is printed, as `il_cli run` prints a battle's
//! `tick,hash` lines. It is the campaign's determinism harness: the same
//! content, map and seed give the same lines on every system, and a
//! snapshot taken on the way restores to the same lines.
//!
//! `--table` writes what each faction has at each turn as JSON Lines, a
//! row a faction a turn. Its columns grow with the campaign's systems.
//!
//! `--commands` (T5-028) plays a campaign recording, what `il_cli play`'s
//! `record` wrote of a campaign session: the recording's seed and played
//! factions, and each of its commands given in the turn it was given in.
//! Where the recording says no more of a turn the engine ends it, so the
//! run goes on past the recording's end to the turn asked for.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use il_core::{StateHash, Turn};
use il_data::ContentId;
use il_sim_campaign::{
    CampaignEvent, CampaignStart, CampaignWorld, Relation, ReplayError, SetupError,
};
use serde_json::json;

use crate::output::{CliError, ExitClass, bad_argument};

/// Where `--snapshot-at` writes when `--snapshot-out` names no file.
pub const DEFAULT_SNAPSHOT: &str = "target/campaign/snapshot.bin";

#[derive(Clone, Debug)]
pub struct CampaignRunOptions {
    /// The Content ID of a campaign map of the content.
    pub map: String,
    /// The turn to play to: the run stops when the world's turn is this.
    pub turns: u32,
    /// A hash line every K turns; 0 prints none.
    pub hash_every: u32,
    pub seed: u64,
    /// Write a snapshot when the world has reached this turn, and go on.
    pub snapshot_at: Option<u32>,
    pub snapshot_out: Option<PathBuf>,
    /// Start from a snapshot instead of the map's start.
    pub restore_from: Option<PathBuf>,
    /// Write the hash lines to this file instead of `out`.
    pub hash_log: Option<PathBuf>,
    /// Write a row a faction a turn to this file, as JSON Lines.
    pub table: Option<PathBuf>,
    /// A campaign recording to play: its seed, its played factions and its
    /// commands, each in its turn.
    pub commands: Option<PathBuf>,
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
    /// Measure each turn's time (T5-029). Thresholds measure it too.
    pub time: bool,
    /// Thresholds on the turns' times, each `turn_ms.mean|p95|max <op> <number>`.
    pub asserts: Vec<TurnAssert>,
}

/// What of the turns' times a threshold is about.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TurnStat {
    Mean,
    P95,
    Max,
}

/// How a measured value is held to its limit.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
}

/// A threshold on a turn's time (Agent Interface Spec §7.3): the form
/// of the performance report's, with the metrics `turn_ms.mean`,
/// `turn_ms.p95` and `turn_ms.max`.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnAssert {
    /// The threshold as it is printed: `turn_ms.max <= 5000`.
    pub expr: String,
    pub stat: TurnStat,
    pub op: Cmp,
    pub limit: f64,
}

/// Parses `turn_ms.mean|p95|max <op> <number>`. What does not parse is
/// the line's fault (exit code 2).
pub fn parse_turn_assert(text: &str) -> anyhow::Result<TurnAssert> {
    let refused = |why: &str| {
        bad_argument(format!(
            "--assert {text:?}: {why} (the form is `<metric> <op> <number>`, as in `turn_ms.max <= 5000`)"
        ))
    };
    let rest = text.trim();
    let (stat, name, rest) = [
        (TurnStat::Mean, "turn_ms.mean"),
        (TurnStat::P95, "turn_ms.p95"),
        (TurnStat::Max, "turn_ms.max"),
    ]
    .into_iter()
    .find_map(|(stat, name)| rest.strip_prefix(name).map(|r| (stat, name, r)))
    .ok_or_else(|| refused("it names no metric (turn_ms.mean|p95|max)"))?;
    let rest = rest.trim_start();
    let (op, sign, rest) = [
        (Cmp::Le, "<="),
        (Cmp::Ge, ">="),
        (Cmp::Lt, "<"),
        (Cmp::Gt, ">"),
    ]
    .into_iter()
    .find_map(|(op, sign)| rest.strip_prefix(sign).map(|r| (op, sign, r)))
    .ok_or_else(|| refused("it has no comparison (<, <=, >, >=)"))?;
    let digits = rest.trim();
    let plain = !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && digits.bytes().filter(|b| *b == b'.').count() <= 1
        && !digits.starts_with('.')
        && !digits.ends_with('.');
    if !plain {
        return Err(refused(
            "the comparison has no number, or something follows it",
        ));
    }
    let limit: f64 = digits
        .parse()
        .map_err(|_| refused("the number does not read"))?;
    Ok(TurnAssert {
        expr: format!("{name} {sign} {digits}"),
        stat,
        op,
        limit,
    })
}

/// The turns' times of a run, in milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnTimes {
    /// One entry a turn played, in order.
    pub ms: Vec<f64>,
    pub mean: f64,
    /// The time 95 % of the turns stay at or under (nearest rank).
    pub p95: f64,
    pub max: f64,
}

impl TurnTimes {
    // A report's arithmetic on measured times: floats, and none of it is
    // the simulation's.
    #[allow(clippy::float_arithmetic)]
    fn of(ms: Vec<f64>) -> Self {
        let mut sorted = ms.clone();
        sorted.sort_by(f64::total_cmp);
        let n = sorted.len();
        let (mean, p95, max) = if n == 0 {
            (0.0, 0.0, 0.0)
        } else {
            let rank = (n * 95).div_ceil(100).clamp(1, n);
            (
                sorted.iter().sum::<f64>() / n as f64,
                sorted[rank - 1],
                sorted[n - 1],
            )
        };
        TurnTimes { ms, mean, p95, max }
    }

    fn value(&self, stat: TurnStat) -> f64 {
        match stat {
            TurnStat::Mean => self.mean,
            TurnStat::P95 => self.p95,
            TurnStat::Max => self.max,
        }
    }
}

/// A threshold with what was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct AssertVerdict {
    pub expr: String,
    pub measured: f64,
    pub passed: bool,
}

/// The clock of `--time`: one of the few places the tools may read it,
/// and nothing it yields reaches the simulation.
#[allow(clippy::disallowed_methods)]
fn now() -> std::time::Instant {
    std::time::Instant::now()
}

/// The milliseconds since `began`.
#[allow(clippy::float_arithmetic)]
fn elapsed_ms(began: std::time::Instant) -> f64 {
    began.elapsed().as_secs_f64() * 1000.0
}

impl CampaignRunOptions {
    /// `map` played to turn `turns` with seed 1 and the flagship's content,
    /// a hash line a turn.
    pub fn new(map: impl Into<String>, turns: u32) -> Self {
        CampaignRunOptions {
            map: map.into(),
            turns,
            hash_every: 1,
            seed: 1,
            snapshot_at: None,
            snapshot_out: None,
            restore_from: None,
            hash_log: None,
            commands: None,
            table: None,
            content_root: PathBuf::from("game"),
            mods: Vec::new(),
            time: false,
            asserts: Vec::new(),
        }
    }
}

/// Everything `il_cli campaign run --json` reports.
#[derive(Clone, Debug)]
pub struct CampaignRunReport {
    pub map: ContentId,
    pub seed: u64,
    /// The turn the run began at: the map's start, or the snapshot's turn.
    pub from_turn: u32,
    /// The turn the world stands at now.
    pub turn: u32,
    /// One entry per printed hash line: the turn reached and the world's
    /// hash there.
    pub hashes: Vec<(Turn, StateHash)>,
    /// The faction that won and the turn that ended with it, when one did.
    pub winner: Option<(u32, ContentId)>,
    /// Each faction destroyed in the run, with the turn that ended with it.
    pub destroyed: Vec<(u32, ContentId)>,
    /// How many events of each kind the run raised, by the event's name.
    pub events: std::collections::BTreeMap<&'static str, u32>,
    /// Each command an engine faction gave itself that the rules refused:
    /// the turn, the faction and the refusal's code. A fault of the
    /// campaign AI (T5-026); none in a sound run.
    pub ai_rejected: Vec<(u32, ContentId, &'static str)>,
    pub snapshot: Option<PathBuf>,
    pub table: Option<PathBuf>,
    /// Rows written to the table.
    pub rows: usize,
    /// The turns' times, when `--time` or a threshold asked for them.
    pub turn_ms: Option<TurnTimes>,
    /// Each threshold with what was measured; one that failed fails the
    /// command (`check.perf_threshold`).
    pub asserts: Vec<AssertVerdict>,
}

/// What each faction has now: a row a faction, in id order.
pub fn table_rows(world: &CampaignWorld) -> Vec<serde_json::Value> {
    let (season, year) = world.season_and_year();
    world
        .factions()
        .iter()
        .map(|faction| {
            let mut armies = 0u32;
            let mut regiments = 0u32;
            let mut soldiers = 0u64;
            for army in world.armies().filter(|a| a.faction == faction.id) {
                armies += 1;
                regiments += army.regiments.len() as u32;
                soldiers += army
                    .regiments
                    .iter()
                    .map(|r| u64::from(r.count))
                    .sum::<u64>();
            }
            // The powers it fights; the rebels, who fight everyone, apart.
            let wars = world
                .factions()
                .iter()
                .filter(|other| {
                    other.id != faction.id
                        && !other.destroyed
                        && !other.rebels
                        && world.relations().state(faction.id, other.id) == Relation::War
                })
                .count();
            // What the next TurnEnd pays and costs it, as the view shows.
            let budget = world.budget(faction.id);
            json!({
                "turn": world.turn().0,
                "season": season,
                "year": year,
                "faction": world.faction_content(faction.id).as_str(),
                "rebels": faction.rebels,
                "destroyed": faction.destroyed,
                "provinces": world.provinces_of(faction.id),
                "treasury": faction.treasury,
                "income": budget.income(),
                "expenses": budget.expenses(),
                "armies": armies,
                "regiments": regiments,
                "soldiers": soldiers,
                "wars": wars,
            })
        })
        .collect()
}

fn create(path: &std::path::Path, what: &str) -> anyhow::Result<std::io::BufWriter<std::fs::File>> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("creating the folder {}", dir.display()))?;
    }
    Ok(std::io::BufWriter::new(
        std::fs::File::create(path)
            .with_context(|| format!("creating the {what} {}", path.display()))?,
    ))
}

/// A recording that does not play again, as a fault of the file (exit 1).
fn replay_fault(path: Option<&Path>, error: &ReplayError) -> anyhow::Error {
    let code = match error {
        ReplayError::Refused { reason, .. } => reason.code(),
        _ => il_data::codes::INVALID_VALUE,
    };
    let mut fault = CliError::new(ExitClass::GameFault, code, error.to_string());
    if let Some(path) = path {
        fault = fault.file(path);
    }
    anyhow::Error::from(fault)
}

/// Plays the campaign and writes its `turn,hash` lines to `out` (or the
/// hash log). The hash is 16 lower-case hex digits.
pub fn run(opts: &CampaignRunOptions, out: &mut dyn Write) -> anyhow::Result<CampaignRunReport> {
    let regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let map = ContentId::new(&opts.map).map_err(|e| bad_argument(e.to_string()))?;
    let unknown_map = || {
        let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
        have.sort_unstable();
        bad_argument(if have.is_empty() {
            format!("no campaign map `{map}`: the content has no campaign map")
        } else {
            format!(
                "no campaign map `{map}` in the content: it has {}",
                have.join(", ")
            )
        })
    };
    let recording = match &opts.commands {
        Some(path) => {
            let recording = crate::play_campaign::read_recording(path)?;
            if recording.campaign != map {
                return Err(bad_argument(format!(
                    "the recording {} is of the campaign map `{}`, not `{map}`",
                    path.display(),
                    recording.campaign
                )));
            }
            Some(recording)
        }
        None => None,
    };
    let mut next_command = 0usize;
    let mut world = match &opts.restore_from {
        Some(path) => {
            // A bare snapshot (`--snapshot-at`), or a campaign save of a
            // play session or of the application (T5-040).
            let loaded = crate::play_campaign::read_campaign_file(path, &regs)?;
            for warning in &loaded.warnings {
                eprintln!("warning: {}: {warning}", path.display());
            }
            if loaded.battle.is_some() {
                return Err(bad_argument(format!(
                    "the save {} was written inside a battle, which only `il_cli play` and the application go on with: `restore` it there",
                    path.display()
                )));
            }
            let world = loaded.world;
            let of = world.map_id().clone();
            if of != map {
                return Err(bad_argument(format!(
                    "the snapshot {} is of the campaign map `{of}`, not `{map}`",
                    path.display()
                )));
            }
            world
        }
        None => {
            let start = match &recording {
                Some(recording) => recording.start(),
                None => CampaignStart {
                    map: map.clone(),
                    seed: opts.seed,
                    humans: Vec::new(),
                },
            };
            match CampaignWorld::new(&start, regs.clone()) {
                Ok(world) => world,
                Err(SetupError::UnknownMap(_)) => return Err(unknown_map()),
                Err(e) => return Err(anyhow::Error::new(e).context(format!("starting `{map}`"))),
            }
        }
    };

    let mut log = match &opts.hash_log {
        Some(path) => Some(create(path, "hash log")?),
        None => None,
    };
    let mut table = match &opts.table {
        Some(path) => Some(create(path, "table")?),
        None => None,
    };
    let mut rows = 0usize;
    let mut write_rows = |world: &CampaignWorld, rows: &mut usize| -> anyhow::Result<()> {
        if let Some(file) = table.as_mut() {
            for row in table_rows(world) {
                writeln!(file, "{row}")?;
                *rows += 1;
            }
        }
        Ok(())
    };

    let from_turn = world.turn().0;
    let mut hashes = Vec::new();
    let mut winner = None;
    let mut destroyed = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut ai_rejected = Vec::new();
    let mut snapshot = None;
    let mut take_snapshot = |world: &CampaignWorld| -> anyhow::Result<()> {
        if opts.snapshot_at == Some(world.turn().0) {
            let path = opts
                .snapshot_out
                .clone()
                .unwrap_or_else(|| PathBuf::from(DEFAULT_SNAPSHOT));
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)
                    .with_context(|| format!("creating the folder {}", dir.display()))?;
            }
            std::fs::write(&path, world.snapshot())
                .with_context(|| format!("writing the snapshot {}", path.display()))?;
            snapshot = Some(path);
        }
        Ok(())
    };

    // The state the run starts from is the table's first rows, and may be
    // the snapshot asked for.
    write_rows(&world, &mut rows)?;
    take_snapshot(&world)?;
    let timed = opts.time || !opts.asserts.is_empty();
    let mut times = Vec::new();
    while world.turn().0 < opts.turns {
        let ended = world.turn().0;
        let mut events = Vec::new();
        let began = timed.then(now);
        if let Some(recording) = &recording {
            let outputs = recording
                .feed(&mut world, &mut next_command)
                .map_err(|e| replay_fault(opts.commands.as_deref(), &e))?;
            events.extend(outputs.into_iter().flat_map(|o| o.events));
        }
        if world.turn().0 == ended {
            events.extend(world.end_turn().events);
        }
        // A battle of a played faction that the recording does not answer
        // is the formula's, like every battle the engine leads.
        while world.turn().0 == ended && world.pending().is_some() {
            events.extend(world.resolve_waiting().events);
        }
        if let Some(began) = began {
            let ms = elapsed_ms(began);
            if opts.time {
                eprintln!("# turn_ms turn={ended} ms={ms:.3}");
            }
            times.push(ms);
        }
        if world.turn().0 == ended {
            anyhow::bail!(
                "turn {ended} of `{map}` did not end: the campaign waits for {:?}",
                world.waiting()
            );
        }
        for event in &events {
            *counts
                .entry(crate::play_campaign::event_name(event))
                .or_insert(0u32) += 1;
            match event {
                CampaignEvent::AiCommandRejected { faction, reason } => {
                    let id = world.faction_content(*faction).clone();
                    eprintln!(
                        "# ai_rejected turn={ended} faction={id} reason={}",
                        reason.code()
                    );
                    ai_rejected.push((ended, id, reason.code().as_str()));
                }
                CampaignEvent::FactionDestroyed { faction } => {
                    let id = world.faction_content(*faction).clone();
                    eprintln!("# destroyed turn={ended} faction={id}");
                    destroyed.push((ended, id));
                }
                CampaignEvent::CampaignWon { faction } => {
                    let id = world.faction_content(*faction).clone();
                    eprintln!("# won turn={ended} faction={id}");
                    winner = Some((ended, id));
                }
                _ => {}
            }
        }
        let turn = world.turn();
        if opts.hash_every > 0 && turn.0 % opts.hash_every == 0 {
            let hash = world.hash();
            hashes.push((turn, hash));
            let line = format!("{},{hash}\n", turn.0);
            match log.as_mut() {
                Some(file) => file.write_all(line.as_bytes())?,
                None => out.write_all(line.as_bytes())?,
            }
        }
        write_rows(&world, &mut rows)?;
        take_snapshot(&world)?;
    }
    if let Some(file) = log.as_mut() {
        file.flush()?;
    }
    if let Some(file) = table.as_mut() {
        file.flush()?;
    }
    // The times and the thresholds, after the hash lines.
    let turn_ms = timed.then(|| TurnTimes::of(times));
    let mut asserts = Vec::new();
    if let Some(t) = &turn_ms {
        writeln!(
            out,
            "turn_ms: mean {:.3}, p95 {:.3}, max {:.3} over {} turns",
            t.mean,
            t.p95,
            t.max,
            t.ms.len()
        )?;
        for a in &opts.asserts {
            let measured = t.value(a.stat);
            let passed = match a.op {
                Cmp::Lt => measured < a.limit,
                Cmp::Le => measured <= a.limit,
                Cmp::Gt => measured > a.limit,
                Cmp::Ge => measured >= a.limit,
            };
            writeln!(
                out,
                "assert {}: {measured:.2}, {}",
                a.expr,
                if passed { "holds" } else { "FAILED" }
            )?;
            asserts.push(AssertVerdict {
                expr: a.expr.clone(),
                measured,
                passed,
            });
        }
    }
    Ok(CampaignRunReport {
        map,
        seed: world.seed(),
        from_turn,
        turn: world.turn().0,
        hashes,
        winner,
        destroyed,
        events: counts,
        ai_rejected,
        snapshot,
        table: opts.table.clone(),
        rows,
        turn_ms,
        asserts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_threshold_parses_to_its_canonical_text() {
        let a = parse_turn_assert("  turn_ms.max<=5000 ").unwrap();
        assert_eq!(a.expr, "turn_ms.max <= 5000");
        assert_eq!((a.stat, a.op, a.limit), (TurnStat::Max, Cmp::Le, 5000.0));
        let a = parse_turn_assert("turn_ms.p95 > 12.5").unwrap();
        assert_eq!(a.expr, "turn_ms.p95 > 12.5");
        assert_eq!((a.stat, a.op, a.limit), (TurnStat::P95, Cmp::Gt, 12.5));
        assert_eq!(
            parse_turn_assert("turn_ms.mean >= 0").unwrap().stat,
            TurnStat::Mean
        );
        assert_eq!(parse_turn_assert("turn_ms.mean < 1").unwrap().op, Cmp::Lt);
        for bad in [
            "",
            "tick_ms.max <= 5",
            "turn_ms.min <= 5",
            "turn_ms.max = 5",
            "turn_ms.max <=",
            "turn_ms.max <= 5.",
            "turn_ms.max <= .5",
            "turn_ms.max <= 1.2.3",
            "turn_ms.max <= -1",
            "turn_ms.max <= 5 ms",
        ] {
            assert!(parse_turn_assert(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_turns_times_are_summed_up_by_nearest_rank() {
        let t = TurnTimes::of((1..=100).map(f64::from).collect());
        assert_eq!((t.mean, t.p95, t.max), (50.5, 95.0, 100.0));
        // Fewer than twenty turns: the 95th percentile is the longest.
        let t = TurnTimes::of(vec![4.0, 1.0, 3.0]);
        assert_eq!((t.p95, t.max), (4.0, 4.0));
        assert_eq!(t.ms, [4.0, 1.0, 3.0]);
        let t = TurnTimes::of(Vec::new());
        assert_eq!((t.mean, t.p95, t.max), (0.0, 0.0, 0.0));
    }
}
