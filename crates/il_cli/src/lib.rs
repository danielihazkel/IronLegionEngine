//! Iron Legion headless CLI library (REQ-TOOL-001, TDD §17).
//!
//! The `run` subcommand lives here so integration tests can drive it
//! in-process; `main.rs` is a thin clap wrapper.

pub mod accept;
pub mod assets;
pub mod autoresolve;
pub mod bands;
pub mod bench;
pub mod campaign;
pub mod campaign_bands;
pub mod campaign_map;
pub mod checks;
pub mod cli;
pub mod codes;
pub mod deprules;
pub mod describe;
pub mod describe_campaign;
pub mod explain;
pub mod genart;
pub mod gencampaign;
pub mod genmap;
pub mod gensound;
pub mod guard;
pub mod guide;
pub mod inspect;
pub mod made;
pub mod map;
pub mod newcampaign;
pub mod newgame;
pub mod observe;
pub mod output;
pub mod play;
pub mod play_campaign;
pub mod plot;
pub mod replay;
pub mod scenario_lint;
pub mod schemas;
pub mod session;
pub mod sweep;
pub mod validate;

/// The integer rasteriser `plot` and `map plot` draw with. It moved to
/// `il_assets` with the asset pipeline (T4-040), which draws the contact
/// sheets with it; the path `il_cli::raster` stays.
pub use il_assets::raster;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_core::{StateHash, Tick};
use il_data::Registries;
use il_data::json5::{FileId, parse_json5};
use il_sim_battle::{BattleEvent, BattleSetup, BattleWorld, Scenario, SetupWarning, Snapshot};

use crate::output::{CliError, ContentError, ExitClass, game_fault, in_file};

/// Options of `il_cli run`.
#[derive(Clone, Debug)]
pub struct RunOptions {
    /// A `BattleSetup` in JSON5.
    pub scenario: PathBuf,
    /// Run until this many ticks have completed.
    pub ticks: u32,
    /// Print `tick,hash` every K ticks; `0` prints nothing.
    pub hash_every: u32,
    /// `1` = single-threaded executor.
    pub threads: usize,
    /// Write `snapshot.bin` beside the scenario after this tick and continue.
    pub snapshot_at: Option<u32>,
    /// Start from this snapshot instead of the scenario's initial state.
    pub restore_from: Option<PathBuf>,
    /// Write the hash lines here instead of stdout.
    pub hash_log: Option<PathBuf>,
    /// Mod root holding `mod.json5` and `content/`.
    pub content_root: PathBuf,
    /// Extra mod folders loaded after the game (T1-082).
    pub mods: Vec<PathBuf>,
}

impl RunOptions {
    pub fn new(scenario: impl Into<PathBuf>, ticks: u32) -> Self {
        Self {
            scenario: scenario.into(),
            ticks,
            hash_every: 1,
            threads: 1,
            snapshot_at: None,
            restore_from: None,
            hash_log: None,
            content_root: PathBuf::from("game"),
            mods: Vec::new(),
        }
    }
}

/// Parses a scenario file (a `BattleSetup` plus optional `commands`) with
/// the engine's own JSON5 parser (T1-081).
pub fn load_scenario(path: &Path) -> anyhow::Result<Scenario> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading scenario {}", path.display()))?;
    // A band file may name its scenario in place of repeating it (T5-081).
    if text.contains("scenario")
        && let Some(json) = parse_json5(&text, FileId(0))
            .ok()
            .map(|v| v.to_json())
            .filter(|json| json.get("scenario").is_some())
    {
        let json = resolve_scenario_reference(json, path)?;
        return serde_json::from_value(json)
            .map_err(|e| {
                in_file(
                    game_fault(il_data::codes::INVALID_VALUE, e.to_string()),
                    path,
                )
            })
            .with_context(|| format!("parsing scenario {}", path.display()));
    }
    parse_scenario(&text)
        .map_err(|e| in_file(e, path))
        .with_context(|| format!("parsing scenario {}", path.display()))
}

/// A scenario file's JSON with its `scenario` reference followed (T5-081).
///
/// A band file may say `scenario: "<file>"`, a path relative to itself, in
/// place of repeating a battle: the named file is read, and every other
/// field the band file writes (`bands`, and any field of the scenario it
/// overrides, whole) is laid over it. The named file's own `bands` block
/// is not taken. A file without the field comes back as it is. The named
/// file may not name another.
pub fn resolve_scenario_reference(
    mut json: serde_json::Value,
    path: &Path,
) -> anyhow::Result<serde_json::Value> {
    let Some(named) = json.get("scenario").cloned() else {
        return Ok(json);
    };
    let fault = |code, message: String| in_file(game_fault(code, message), path);
    let Some(named) = named.as_str() else {
        return Err(fault(
            il_data::codes::INVALID_VALUE,
            "`scenario` is the path of a scenario file, relative to this one".to_string(),
        ));
    };
    let file = path.parent().unwrap_or(Path::new("")).join(named);
    let text = std::fs::read_to_string(&file).map_err(|e| {
        fault(
            il_data::codes::UNREADABLE,
            format!(
                "`scenario` names {}, which cannot be read: {e}",
                file.display()
            ),
        )
    })?;
    let mut base = parse_json5(&text, FileId(0))
        .map_err(|e| {
            anyhow::Error::from(
                CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                    .at(e.span.line, e.span.col)
                    .file(&file),
            )
        })?
        .to_json();
    let (Some(base_fields), Some(own)) = (base.as_object_mut(), json.as_object_mut()) else {
        return Err(fault(
            il_data::codes::INVALID_VALUE,
            format!("`scenario` names {}, which is no scenario", file.display()),
        ));
    };
    if base_fields.contains_key("scenario") {
        return Err(fault(
            il_data::codes::INVALID_VALUE,
            format!(
                "`scenario` names {}, which names a scenario itself: name the battle's own file",
                file.display()
            ),
        ));
    }
    base_fields.remove("bands");
    own.remove("scenario");
    for (field, value) in std::mem::take(own) {
        base_fields.insert(field, value);
    }
    Ok(base)
}

/// [`load_scenario`] on text already in memory.
pub fn parse_scenario(text: &str) -> anyhow::Result<Scenario> {
    // A scenario that does not read is a fault of the game's files (exit 1).
    let value = parse_json5(text, FileId(0)).map_err(|e| {
        CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
            .at(e.span.line, e.span.col)
    })?;
    serde_json::from_value(value.to_json())
        .map_err(|e| game_fault(il_data::codes::INVALID_VALUE, e.to_string()))
}

/// The setup half of a scenario file.
pub fn load_setup(path: &Path) -> anyhow::Result<BattleSetup> {
    load_scenario(path).map(|s| s.setup)
}

/// Loads the registries from a mod root, turning diagnostics into an error
/// that lists every one of them.
pub fn load_registries(content_root: &Path) -> anyhow::Result<Arc<Registries>> {
    load_registries_with_mods(content_root, &[])
}

/// Loads the game root plus extra mod folders (each holding a `mod.json5`).
pub fn load_registries_with_mods(
    content_root: &Path,
    mods: &[PathBuf],
) -> anyhow::Result<Arc<Registries>> {
    let mut roots = vec![content_root.to_path_buf()];
    roots.extend(mods.iter().cloned());
    Registries::load_roots(&roots).map(Arc::new).map_err(|d| {
        ContentError {
            content_root: content_root.to_path_buf(),
            roots,
            diagnostics: d,
        }
        .into()
    })
}

/// Path of the snapshot `--snapshot-at` writes: `snapshot.bin` beside the
/// scenario file.
pub fn snapshot_path(scenario: &Path) -> PathBuf {
    scenario
        .parent()
        .map_or_else(|| PathBuf::from("snapshot.bin"), |d| d.join("snapshot.bin"))
}

/// Runs a scenario and returns every `(tick, hash)` pair at the chosen
/// cadence, also writing them as `tick,hash` lines to `out` (or the hash
/// log). The hash is 16 lower-case hex digits.
pub fn run(opts: &RunOptions, out: &mut dyn Write) -> anyhow::Result<Vec<(Tick, StateHash)>> {
    run_report(opts, out).map(|report| report.hashes)
}

/// Everything `il_cli run --json` reports (T4-010).
#[derive(Clone, Debug)]
pub struct RunReport {
    /// One entry per printed hash line.
    pub hashes: Vec<(Tick, StateHash)>,
    /// The tick the battle ended on and its winner, when it ended in the run.
    pub ended: Option<(u32, Option<u8>)>,
    /// Commands the simulation rejected.
    pub rejected: u32,
    /// The snapshot `--snapshot-at` wrote.
    pub snapshot: Option<PathBuf>,
    /// The setup's warnings (also printed on standard error).
    pub warnings: Vec<SetupWarning>,
}

/// [`run`] with the whole report: the same lines are written to `out`.
pub fn run_report(opts: &RunOptions, out: &mut dyn Write) -> anyhow::Result<RunReport> {
    let regs = load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let scenario = load_scenario(&opts.scenario)?;
    let mut script = scenario.script();

    let mut world = match &opts.restore_from {
        Some(path) => {
            let bytes = std::fs::read(path)
                .with_context(|| format!("reading snapshot {}", path.display()))?;
            let snap = Snapshot::from_bytes(&bytes)?;
            let world = BattleWorld::restore(&snap, regs)?;
            // Commands up to the restored tick were consumed by the run
            // that wrote the snapshot.
            script.take_for(world.tick());
            world
        }
        None => BattleWorld::new(&scenario.setup, regs)?,
    };
    let warnings = world.setup_warnings().to_vec();
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    world.set_threads(opts.threads);

    let mut log_file = match &opts.hash_log {
        Some(path) => Some(std::io::BufWriter::new(
            std::fs::File::create(path)
                .with_context(|| format!("creating hash log {}", path.display()))?,
        )),
        None => None,
    };

    let mut hashes = Vec::new();
    let mut ended = false;
    let mut ended_at = None;
    let mut rejected = 0u32;
    let mut snapshot = None;
    while world.tick().0 < opts.ticks {
        let commands = script.take_for(world.tick().next());
        let step = world.step(&commands);
        let tick = world.tick();
        rejected += step
            .events
            .iter()
            .filter(|e| matches!(e, BattleEvent::CommandRejected { .. }))
            .count() as u32;
        // T2-070: the battle's end, once; stepping continues so hash logs
        // stay comparable (the frozen ticks still hash).
        if !ended && world.phase() == il_sim_battle::BattlePhase::Ended {
            ended = true;
            if let Some(BattleEvent::Ended { result }) = step
                .events
                .iter()
                .find(|e| matches!(e, BattleEvent::Ended { .. }))
            {
                eprintln!(
                    "# ended tick={} winner={}",
                    tick.0,
                    result.winner.map_or("none".to_string(), |w| w.to_string())
                );
                ended_at = Some((tick.0, result.winner));
            }
        }
        if opts.hash_every > 0 && tick.0 % opts.hash_every == 0 {
            hashes.push((tick, step.hash));
            let line = format!("{},{}\n", tick.0, step.hash);
            match log_file.as_mut() {
                Some(f) => f.write_all(line.as_bytes())?,
                None => out.write_all(line.as_bytes())?,
            }
        }
        if opts.snapshot_at == Some(tick.0) {
            let path = snapshot_path(&opts.scenario);
            std::fs::write(&path, world.snapshot().to_bytes())
                .with_context(|| format!("writing snapshot {}", path.display()))?;
            snapshot = Some(path);
        }
    }
    if let Some(f) = log_file.as_mut() {
        f.flush()?;
    }
    Ok(RunReport {
        hashes,
        ended: ended_at,
        rejected,
        snapshot,
        warnings,
    })
}
