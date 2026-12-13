//! `il_cli inspect` (T4-013, Agent Interface Spec §5, TDD §19,
//! REQ-AGT-012): what is inside a battle, written as files an agent reads.
//!
//! The scenario is stepped as `il_cli run` steps it (its own commands fed,
//! nobody handed to the engine AI unless `--ai` says so) and, at the ticks
//! asked for, the debug observation of the play protocol
//! (`docs/schemas/observation.schema.json`) is written as one line of
//! `observations.jsonl`. `--events` writes every event of every tick, and
//! `--trace regiment R` one line per tick with that regiment's debug row.
//! Nothing here needs a GPU or a window.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_core::{RegimentId, StateHash};
use il_data::Registries;
use il_sim_battle::{BattleFrame, FrameStatics, NoopObserver};
use serde_json::{Value, json};

use crate::autoresolve::AiPlayers;
use crate::observe::{Detail, View, frame_detail, morale_trace, observe, summary_rows};
use crate::output::{bad_argument, display_path};
use crate::session::SessionCore;

/// Options of `il_cli inspect`.
pub struct InspectOptions {
    pub scenario: PathBuf,
    /// The last tick looked at.
    pub at_tick: u32,
    /// Also observe every multiple of this many ticks on the way.
    pub every: Option<u32>,
    /// The players the engine AI takes at tick 1.
    pub ai: AiPlayers,
    pub detail: Detail,
    /// The cap of the soldier list at detail `soldiers`.
    pub max_soldiers: u32,
    /// Write `events.jsonl`.
    pub events: bool,
    /// Regiments to follow tick by tick.
    pub trace: Vec<u32>,
    /// The folder written into; `target/inspect/<scenario stem>` without it.
    pub out: Option<PathBuf>,
    pub threads: usize,
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
}

/// What an inspection came to.
pub struct Inspected {
    /// Each observation's tick and state hash, in order.
    pub observations: Vec<(u32, StateHash)>,
    /// Where the battle stood when the inspection stopped.
    pub last_tick: u32,
    pub hash: StateHash,
    /// The battle ended at or before the tick asked for.
    pub ended: bool,
    /// Events written, with `--events`.
    pub events: Option<u64>,
    /// The battle's result as it stands at the last tick: what
    /// `il_cli autoresolve` prints for a battle that ended there.
    pub result: il_sim_battle::BattleResult,
    pub written: Vec<PathBuf>,
    /// Rows written to `summary.jsonl`, with `--summary` (T5-080).
    pub summary: Option<u64>,
}

/// A scenario file opened as a recorded session, with the name its files
/// are written under: what `inspect` and `plot` both step.
pub fn open(
    scenario: &Path,
    regs: Arc<Registries>,
    threads: usize,
    ai: &AiPlayers,
) -> anyhow::Result<(SessionCore, String)> {
    let parsed = crate::load_scenario(scenario)?;
    let stem = scenario
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "battle".to_string());
    let core =
        SessionCore::from_scenario(&parsed, regs, threads, ai, None, true)?.with_stem(stem.clone());
    Ok((core, stem))
}

/// The ticks observed on the way to `at`: `at` alone, or with `every` each
/// of its multiples up to `at` and then `at`.
pub fn schedule(at: u32, every: Option<u32>) -> anyhow::Result<Vec<u32>> {
    let Some(step) = every else {
        return Ok(vec![at]);
    };
    if step == 0 {
        return Err(bad_argument("--every takes a number of ticks, at least 1"));
    }
    let mut ticks: Vec<u32> = (1..=at / step).map(|i| i * step).collect();
    if ticks.last() != Some(&at) {
        ticks.push(at);
    }
    Ok(ticks)
}

/// A file of JSON Lines being written.
struct Lines {
    path: PathBuf,
    file: std::io::BufWriter<std::fs::File>,
    count: u64,
}

impl Lines {
    fn create(dir: &Path, name: &str) -> anyhow::Result<Self> {
        let path = dir.join(name);
        let file =
            std::fs::File::create(&path).with_context(|| format!("writing {}", path.display()))?;
        Ok(Self {
            path,
            file: std::io::BufWriter::new(file),
            count: 0,
        })
    }

    fn push(&mut self, value: &Value) -> anyhow::Result<()> {
        serde_json::to_writer(&mut self.file, value)?;
        self.file.write_all(b"\n")?;
        self.count += 1;
        Ok(())
    }

    fn finish(mut self) -> anyhow::Result<PathBuf> {
        self.file
            .flush()
            .with_context(|| format!("writing {}", self.path.display()))?;
        Ok(self.path)
    }
}

/// Steps the scenario to `at_tick` (or to its end, if that comes first)
/// and writes what was asked for. The text on `out` names each observation
/// and each file.
pub fn inspect(opts: &InspectOptions, out: &mut dyn Write) -> anyhow::Result<Inspected> {
    inspect_with(opts, false, out)
}

/// One regiment's line of the summary table.
fn summary_line(row: &Value) -> String {
    let number = |v: &Value, places: usize| format!("{:.places$}", v.as_f64().unwrap_or(0.0));
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    format!(
        "{:>4} {:>4}  {:<28} {:>8} {:>8} {:>11} {:>6}  {:<9} {:>7}  {:<9} {:<14} {}",
        row["id"].to_string(),
        row["side"].to_string(),
        text(&row["unit"]),
        number(&row["pos"][0], 1),
        number(&row["pos"][1], 1),
        format!("{}/{}", row["strength"], row["initial"]),
        number(&row["morale"], 1),
        text(&row["morale_state"]),
        number(&row["fatigue"], 2),
        text(&row["fatigue_state"]),
        text(&row["order"]),
        if row["engaged"] == true {
            "engaged"
        } else {
            "-"
        },
    )
}

/// [`inspect`]; with `summary` it also writes `summary.jsonl`, a row per
/// regiment per observation, and prints the rows as a table (T5-080), so
/// that reading an observation needs no script.
pub fn inspect_with(
    opts: &InspectOptions,
    summary: bool,
    out: &mut dyn Write,
) -> anyhow::Result<Inspected> {
    let ticks = schedule(opts.at_tick, opts.every)?;
    let regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let (mut core, stem) = open(&opts.scenario, regs.clone(), opts.threads, &opts.ai)?;
    let known = core.world.view().regiment_count();
    for id in &opts.trace {
        if core.world.view().regiment(RegimentId(*id)).is_none() {
            return Err(bad_argument(format!(
                "--trace regiment {id}: the battle has no such regiment (it has {known}, numbered from 0)"
            )));
        }
    }
    let dir = opts
        .out
        .clone()
        .unwrap_or_else(|| Path::new("target/inspect").join(&stem));
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("creating the folder {}", dir.display()))?;

    let mut observations = Lines::create(&dir, "observations.jsonl")?;
    let mut events = match opts.events {
        true => Some(Lines::create(&dir, "events.jsonl")?),
        false => None,
    };
    let mut traces = Vec::new();
    for id in &opts.trace {
        traces.push((
            *id,
            Lines::create(&dir, &format!("trace_regiment_{id}.jsonl"))?,
        ));
    }
    let mut summaries = match summary {
        true => Some(Lines::create(&dir, "summary.jsonl")?),
        false => None,
    };
    // The table's lines, printed after the list of observations.
    let mut table: Vec<String> = Vec::new();

    let statics = Arc::new(FrameStatics::of(&core.world));
    let mut frame = BattleFrame::new(regs, statics.clone());
    let detail = frame_detail(View::Debug);
    let mut seen = Vec::new();
    let mut due = ticks.iter().copied().peekable();
    // One look at the battle where it stands: an observation when the tick
    // is one asked for (or the last), and a line of every trace.
    let mut look = |core: &SessionCore,
                    observe_it: bool,
                    observations: &mut Lines,
                    traces: &mut Vec<(u32, Lines)>|
     -> anyhow::Result<()> {
        if !observe_it && traces.is_empty() {
            return Ok(());
        }
        let (tick, hash) = (core.world.tick().0, core.world.hash());
        frame.capture_into(&core.world.view(), &statics, detail);
        if observe_it {
            let o = observe(&frame, hash, View::Debug, opts.detail, opts.max_soldiers);
            observations.push(&o)?;
            seen.push((tick, hash));
        }
        let wants_rows = !traces.is_empty() || (observe_it && summaries.is_some());
        if wants_rows {
            let rows = observe(&frame, hash, View::Debug, Detail::Regiments, 0);
            for (id, lines) in traces.iter_mut() {
                let row = rows["regiments"]
                    .as_array()
                    .and_then(|all| all.iter().find(|r| r["id"] == *id))
                    .cloned()
                    .unwrap_or(Value::Null);
                lines.push(&json!({
                    "tick": tick,
                    "hash": hash.to_string(),
                    "regiment": row,
                    "morale": morale_trace(&frame, RegimentId(*id)),
                }))?;
            }
            if observe_it && let Some(lines) = summaries.as_mut() {
                table.push(format!(
                    "tick {tick} ({})",
                    rows["phase"].as_str().unwrap_or("")
                ));
                table.push(format!(
                    "{:>4} {:>4}  {:<28} {:>8} {:>8} {:>11} {:>6}  {:<9} {:>7}  {:<9} {:<14} {}",
                    "id",
                    "side",
                    "unit",
                    "x",
                    "y",
                    "men",
                    "morale",
                    "state",
                    "fatigue",
                    "state",
                    "order",
                    "engaged"
                ));
                for row in summary_rows(&rows) {
                    table.push(summary_line(&row));
                    lines.push(&row)?;
                }
            }
        }
        Ok(())
    };

    if due.peek() == Some(&0) {
        due.next();
        look(&core, true, &mut observations, &mut traces)?;
    }
    while core.world.tick().0 < opts.at_tick && !core.ended() {
        let stepped = core.step(&mut NoopObserver);
        let tick = core.world.tick().0;
        if let Some(lines) = events.as_mut() {
            for event in &stepped.events {
                lines.push(&json!({ "tick": tick, "event": crate::play::sim_json(event) }))?;
            }
        }
        let asked = due.peek() == Some(&tick);
        if asked {
            due.next();
        }
        // The state a battle ended in is always observed.
        let last = core.ended() || tick == opts.at_tick;
        look(&core, asked || last, &mut observations, &mut traces)?;
    }

    let (last_tick, hash) = (core.world.tick().0, core.world.hash());
    let ended = core.ended();
    for (tick, hash) in &seen {
        writeln!(out, "{tick},{hash}")?;
    }
    for line in &table {
        writeln!(out, "{}", line.trim_end())?;
    }
    if ended && last_tick < opts.at_tick {
        writeln!(
            out,
            "the battle ended at tick {last_tick}, before tick {}",
            opts.at_tick
        )?;
    }
    let event_count = events.as_ref().map(|lines| lines.count);
    let mut written = vec![observations.finish()?];
    if let Some(lines) = events {
        written.push(lines.finish()?);
    }
    for (_, lines) in traces {
        written.push(lines.finish()?);
    }
    let summary_rows = summaries.as_ref().map(|lines| lines.count);
    if let Some(lines) = summaries {
        written.push(lines.finish()?);
    }
    for path in &written {
        let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        writeln!(out, "wrote {} ({bytes} bytes)", display_path(path))?;
    }
    Ok(Inspected {
        observations: seen,
        last_tick,
        hash,
        ended,
        events: event_count,
        result: core.world.result(),
        written,
        summary: summary_rows,
    })
}

/// The report as the envelope's `data`.
pub fn data(opts: &InspectOptions, report: &Inspected) -> Value {
    json!({
        "scenario": display_path(&opts.scenario),
        "at_tick": opts.at_tick,
        "last_tick": report.last_tick,
        "hash": report.hash.to_string(),
        "ended": report.ended,
        "observations": report
            .observations
            .iter()
            .map(|(tick, hash)| json!({ "tick": tick, "hash": hash.to_string() }))
            .collect::<Vec<_>>(),
        "events": report.events,
        "traces": opts.trace,
        "summary": report.summary,
        "written": report.written.iter().map(|p| display_path(p)).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule_is_the_multiples_and_the_last_tick() {
        assert_eq!(schedule(2000, None).unwrap(), [2000]);
        assert_eq!(schedule(0, None).unwrap(), [0]);
        assert_eq!(schedule(0, Some(100)).unwrap(), [0]);
        assert_eq!(schedule(300, Some(100)).unwrap(), [100, 200, 300]);
        assert_eq!(schedule(250, Some(100)).unwrap(), [100, 200, 250]);
        assert_eq!(schedule(50, Some(100)).unwrap(), [50]);
        assert!(schedule(50, Some(0)).is_err());
    }
}
