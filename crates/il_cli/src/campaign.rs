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

use std::io::Write;
use std::path::PathBuf;

use anyhow::Context;
use il_core::{StateHash, Turn};
use il_data::ContentId;
use il_sim_campaign::{CampaignEvent, CampaignStart, CampaignWorld, Relation, SetupError};
use serde_json::json;

use crate::output::bad_argument;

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
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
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
            table: None,
            content_root: PathBuf::from("game"),
            mods: Vec::new(),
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
    pub snapshot: Option<PathBuf>,
    pub table: Option<PathBuf>,
    /// Rows written to the table.
    pub rows: usize,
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
            json!({
                "turn": world.turn().0,
                "season": season,
                "year": year,
                "faction": world.faction_content(faction.id).as_str(),
                "rebels": faction.rebels,
                "destroyed": faction.destroyed,
                "provinces": world.provinces_of(faction.id),
                "treasury": faction.treasury,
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
    let mut world = match &opts.restore_from {
        Some(path) => {
            let bytes = std::fs::read(path)
                .with_context(|| format!("reading the snapshot {}", path.display()))?;
            let world = CampaignWorld::restore(&bytes, regs.clone())
                .with_context(|| format!("restoring the snapshot {}", path.display()))?;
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
            let start = CampaignStart {
                map: map.clone(),
                seed: opts.seed,
                humans: Vec::new(),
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
    while world.turn().0 < opts.turns {
        let ended = world.turn().0;
        let output = world.end_turn();
        for event in &output.events {
            match event {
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
    Ok(CampaignRunReport {
        map,
        seed: world.seed(),
        from_turn,
        turn: world.turn().0,
        hashes,
        winner,
        destroyed,
        snapshot,
        table: opts.table.clone(),
        rows,
    })
}
