//! `il_cli bands`: the scenario outcome harness (T2-110; REQ-TEST-004,
//! Simulation Spec §15.3, TDD §17).
//!
//! A band file is an ordinary scenario (a `BattleSetup` plus `commands`)
//! with a top-level `bands` object: a seed count and base, a tick limit and
//! a list of assertions. Every seed runs headless on one thread; each
//! assertion is a per-seed boolean and holds when it is true in at least
//! `min_fraction` and at most `max_fraction` of the seeds. Assertions with
//! `active: false` are evaluated and printed as `skip` but never fail: the
//! rout clauses of §15.3 wait for morale (T2-041).
//!
//! The harness reads the sim only through `BattleView`, so it is a plain
//! statistics tool: float arithmetic here never touches the simulation.
#![allow(
    clippy::float_arithmetic,
    reason = "harness statistics over finished battles, never sim state"
)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, bail};
use il_core::{Scalar, StateHash, Tick};
use il_data::Registries;
use il_data::json5::{FileId, parse_json5};
use il_sim_battle::components::{MoraleState, SoldierState};
use il_sim_battle::{BattleWorld, Scenario, ScriptedCommands, Snapshot, StepOutput};
use serde::{Deserialize, Serialize};

use crate::output::{CliError, ExitClass, file_fault, game_fault, in_file};

/// Options of `il_cli bands`.
#[derive(Clone, Debug)]
pub struct BandOptions {
    /// Folder of band files (`*.json5`), or one file.
    pub dir: PathBuf,
    /// Override every file's seed count.
    pub seeds: Option<u32>,
    /// Cap every file's tick limit (smoke runs).
    pub max_ticks: Option<u32>,
    /// Seeds run in parallel on this many OS threads (each world single-threaded).
    pub jobs: usize,
    /// Write the report as JSON.
    pub report: Option<PathBuf>,
    /// Mod root holding `mod.json5` and `content/`.
    pub content_root: PathBuf,
    /// Extra mod folders loaded after the game.
    pub mods: Vec<PathBuf>,
}

impl BandOptions {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            seeds: None,
            max_ticks: None,
            jobs: 1,
            report: None,
            content_root: PathBuf::from("game"),
            mods: Vec::new(),
        }
    }
}

/// The `bands` block of a band file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bands {
    /// Seeds per run; the scenario's `seed` is replaced by `seed_base + i`.
    pub seeds: u32,
    pub seed_base: u64,
    /// Every seed stops here at the latest; it also stops as soon as any
    /// side has no living soldiers.
    pub tick_limit: u32,
    /// Extra mod folders (relative to the band file) loaded after the game
    /// and the `--mod` folders for this file only (T2-032: a rules
    /// override such as `projectile_cap: 0`).
    #[serde(default)]
    pub mods: Vec<PathBuf>,
    /// Sides whose regiments keep morale 100 after every tick (T2-042), for
    /// rows that measure something else while the target stands and takes
    /// it (the volley rows: their hastati would break and run).
    #[serde(default)]
    pub pin_morale: Vec<u8>,
    /// Harness-side interventions applied through `ecs_mut` before the
    /// named tick is stepped, never sim commands (T2-043, plan decision 12).
    #[serde(default)]
    pub harness: Vec<HarnessEvent>,
    pub assertions: Vec<Assertion>,
}

/// One harness intervention: at `tick`, kill side `kill_general`'s general
/// (hp to zero plus a `Kill` entry, resolved at that tick's Stage 15).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessEvent {
    pub tick: u32,
    pub kill_general: u8,
}

fn d_one() -> f32 {
    1.0
}
fn d_true() -> bool {
    true
}

/// One band clause. `min_fraction`/`max_fraction` are the seed fractions
/// in which the per-seed boolean must hold.
#[derive(Clone, Debug, Deserialize)]
pub struct Assertion {
    pub name: String,
    #[serde(flatten)]
    pub kind: AssertionKind,
    #[serde(default = "d_one")]
    pub min_fraction: f32,
    #[serde(default = "d_one")]
    pub max_fraction: f32,
    /// `false` until the system the clause needs exists (printed as `skip`).
    #[serde(default = "d_true")]
    pub active: bool,
}

/// Per-seed booleans. Fractions are of the side's initial soldier count.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AssertionKind {
    /// `side` wins: every other side is annihilated or ends with a strictly
    /// lower surviving fraction (Phase 2 plan decision 2; morale-free).
    Winner { side: u8 },
    /// `side` has lost between `min_lost` and `max_lost` of its soldiers at
    /// the end, or `within_ticks_of_contact` ticks after `contact_regiment`
    /// (default: the side's earliest contact) first fought.
    Casualties {
        side: u8,
        #[serde(default)]
        min_lost: f32,
        #[serde(default = "d_one")]
        max_lost: f32,
        #[serde(default)]
        within_ticks_of_contact: Option<u32>,
        #[serde(default)]
        contact_regiment: Option<u32>,
    },
    /// A regiment of `side` routs while the side has lost less than
    /// `loss_fraction` (T2-041).
    RoutedBeforeLoss { side: u8, loss_fraction: f32 },
    /// A regiment of `side` routs within `within_ticks` after `after`:
    /// `"contact"` (first fight of `contact_regiment`, default the side's
    /// earliest) or `"tick:N"` (T2-041).
    RoutWithin {
        side: u8,
        after: String,
        #[serde(default)]
        contact_regiment: Option<u32>,
        within_ticks: u32,
    },
    /// `side` routs before every other side (its first Routing regiment
    /// precedes theirs; a side that never routs is last) (T2-043, row 7).
    RoutsFirst { side: u8 },
    /// Cross-file (T2-032): the mean soldiers `side` lost over this file's
    /// seeds is within `tolerance` (a fraction) of the mean in the band
    /// file `reference` (its stem) of the same run. Evaluated once every
    /// file has run; `min_fraction`/`max_fraction` are ignored.
    MeanLossMatches {
        side: u8,
        reference: String,
        tolerance: f32,
    },
    /// Cross-file (T2-050): the mean soldiers `side` lost over this file's
    /// seeds is at most `ratio` times the mean in the band file `reference`
    /// of the same run (a reference mean of zero requires zero). Evaluated
    /// once every file has run; `min_fraction`/`max_fraction` are ignored.
    MeanLossBelow {
        side: u8,
        reference: String,
        ratio: f32,
    },
    /// An order of events (T5-081): `first` comes strictly before `then`.
    /// Each is the first time something happens to a side (`{ event, side
    /// }`) or a tick (`{ tick }`). It holds when `first` happened and
    /// `then` came later or never; a `first` that never happened does not
    /// hold. "Side 1 takes the first loss" is `first: { event: "loss",
    /// side: 1 }, then: { event: "loss", side: 0 }`, with no clock in it;
    /// "no rout on side 0 before tick 600" is `first: { tick: 600 }, then:
    /// { event: "rout", side: 0 }`.
    Before { first: Moment, then: Moment },
    /// The campaign's two auto-resolve producers held to each other
    /// (T5-025, SIM-CAMP-045). For every seed of the file its setup is
    /// resolved twice, side 0 as the attacker and side 1 as the defender:
    /// by the formula (`il_sim_campaign::statistical`, the seed as the
    /// campaign's) and by the simulated resolver (the battle stepped to
    /// its end with the engine on both sides, the file's own commands
    /// left out, as `resolve { mode: "Simulated" }` runs it). It holds
    /// when the share of the seeds the formula gives the attacker is
    /// within `win_tolerance` of the share the battles give it, and, for
    /// each side, the mean fraction of its soldiers the formula costs it
    /// is within `loss_tolerance` of what the battles cost it; both are
    /// differences of fractions, 0.2 being twenty points (decision of
    /// 2026-12-15: a formula rolls its own dice, so it cannot name the
    /// battle's winner seed by seed more often than the battle itself is
    /// one-sided). A side's loss is counted as the campaign applies a
    /// result: its dead, and of those who fled the part that does not
    /// come back when the side lost. Evaluated over the file's seeds at
    /// once; `min_fraction`/`max_fraction` are ignored.
    AutoresolveMatches {
        win_tolerance: f32,
        loss_tolerance: f32,
    },
}

/// One end of a `before` clause.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Moment {
    /// The first time `event` happens to `side`.
    Event { event: BandEvent, side: u8 },
    /// A tick of the battle.
    Tick { tick: u32 },
}

/// What a `before` clause can order.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BandEvent {
    /// A soldier of the side is first `Fighting`.
    Contact,
    /// The side's first death (a soldier who fled is no loss).
    Loss,
    /// A regiment of the side is first Routing.
    Rout,
}

/// The first command of a side that the sim rejected in one seed (T5-081).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Rejection {
    /// The side the command was given for.
    pub side: u8,
    pub tick: u32,
    /// The command's kind (`AttackRegiment`).
    pub command: String,
    /// Why, as the sim says it (`NotVisible(RegimentId(1))`).
    pub reason: String,
    /// The engine's AI gave the command (its one-tick race, SIM-CMD-005);
    /// otherwise it is one of the file's scripted commands.
    pub ai: bool,
}

/// What one seed produced.
#[derive(Clone, Debug, Serialize)]
pub struct SeedOutcome {
    pub seed: u64,
    pub end_tick: u32,
    /// Commands the sim rejected over the run. A file whose commands are all
    /// scripted must have none; an AI-driven file (an engine-owned side)
    /// may reject a few through the one-tick race of SIM-CMD-005 (the AI
    /// decides at Stage 1 of `t` for `t + 1`, and the target can rout or
    /// die in between), and those must repeat exactly (T3-011).
    pub rejected: u32,
    /// The rejected count per tick, ticks with none left out (T3-011): the
    /// nightly compares two runs of an AI-driven file entry by entry.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rejected_by_tick: BTreeMap<u32, u32>,
    /// The first rejected command of each side that had one, by side
    /// (T5-081): what the count alone does not say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub first_rejections: Vec<Rejection>,
    /// Soldiers per side at the start.
    pub initial: Vec<u32>,
    /// Soldiers per side on the field at the end.
    pub survivors: Vec<u32>,
    /// Soldiers per side that fled the field (T2-042; not dead).
    pub fled: Vec<u32>,
    /// First tick a soldier of each regiment was `Fighting`.
    pub first_contact: BTreeMap<u32, u32>,
    /// First tick each regiment was Routing.
    pub first_rout: BTreeMap<u32, u32>,
    pub hash: String,
    /// Soldiers per side on the field after every completed tick
    /// (`counts[t - 1]`), and the fled so far.
    #[serde(skip)]
    counts: Vec<Vec<u32>>,
    #[serde(skip)]
    fled_counts: Vec<Vec<u32>>,
    #[serde(skip)]
    regiment_side: BTreeMap<u32, u8>,
}

impl SeedOutcome {
    fn fraction(&self, side: u8, at_tick: Option<u32>) -> f32 {
        let s = usize::from(side);
        let initial = self.initial.get(s).copied().unwrap_or(0);
        if initial == 0 {
            return 0.0;
        }
        let count = match at_tick {
            Some(0) => initial,
            Some(t) => self
                .counts
                .get(t as usize - 1)
                .or_else(|| self.counts.last())
                .and_then(|c| c.get(s))
                .copied()
                .unwrap_or(0),
            None => self.survivors.get(s).copied().unwrap_or(0),
        };
        count as f32 / initial as f32
    }

    /// The fraction of `side` dead at `at_tick` (`None` = the end): the
    /// fled are out of the fight but not casualties (T2-042).
    fn dead_fraction(&self, side: u8, at_tick: Option<u32>) -> f32 {
        let s = usize::from(side);
        let initial = self.initial.get(s).copied().unwrap_or(0);
        if initial == 0 {
            return 0.0;
        }
        let (count, fled) = match at_tick {
            Some(0) => (initial, 0),
            Some(t) => {
                let i = (t as usize - 1).min(self.counts.len().saturating_sub(1));
                (
                    self.counts
                        .get(i)
                        .and_then(|c| c.get(s))
                        .copied()
                        .unwrap_or(0),
                    self.fled_counts
                        .get(i)
                        .and_then(|c| c.get(s))
                        .copied()
                        .unwrap_or(0),
                )
            }
            None => (
                self.survivors.get(s).copied().unwrap_or(0),
                self.fled.get(s).copied().unwrap_or(0),
            ),
        };
        1.0 - (count + fled) as f32 / initial as f32
    }

    fn regiments_of(&self, side: u8) -> impl Iterator<Item = u32> + '_ {
        self.regiment_side
            .iter()
            .filter(move |(_, s)| **s == side)
            .map(|(r, _)| *r)
    }

    /// First contact of `regiment`, or the side's earliest contact.
    fn contact_tick(&self, side: u8, regiment: Option<u32>) -> Option<u32> {
        match regiment {
            Some(r) => self.first_contact.get(&r).copied(),
            None => self
                .regiments_of(side)
                .filter_map(|r| self.first_contact.get(&r))
                .min()
                .copied(),
        }
    }

    /// The first tick a soldier of `side` was dead: the first tick its
    /// count on the field and its fled together fell short of its start.
    fn first_loss(&self, side: u8) -> Option<u32> {
        let s = usize::from(side);
        let initial = self.initial.get(s).copied()?;
        self.counts
            .iter()
            .zip(&self.fled_counts)
            .position(|(count, fled)| {
                count.get(s).copied().unwrap_or(0) + fled.get(s).copied().unwrap_or(0) < initial
            })
            .map(|i| i as u32 + 1)
    }

    /// When one end of a `before` clause came, if it did.
    fn moment(&self, moment: &Moment) -> Option<u32> {
        match moment {
            Moment::Tick { tick } => Some(*tick),
            Moment::Event { event, side } => match event {
                BandEvent::Contact => self.contact_tick(*side, None),
                BandEvent::Loss => self.first_loss(*side),
                BandEvent::Rout => self.first_rout_of_side(*side),
            },
        }
    }

    /// The side that won this seed, by the rule of the `winner` assertion:
    /// it has soldiers left, and every other side has none or a strictly
    /// smaller surviving fraction. `None` is a draw (T4-023).
    pub fn winner(&self) -> Option<u8> {
        (0..self.initial.len() as u8)
            .find(|side| matches!(self.holds(&AssertionKind::Winner { side: *side }), Ok(true)))
    }

    /// How many regiments of `side` routed at least once (T4-023).
    pub fn routed_regiments(&self, side: u8) -> usize {
        self.regiments_of(side)
            .filter(|r| self.first_rout.contains_key(r))
            .count()
    }

    fn first_rout_of_side(&self, side: u8) -> Option<u32> {
        self.regiments_of(side)
            .filter_map(|r| self.first_rout.get(&r))
            .min()
            .copied()
    }

    /// The per-seed boolean of `kind`.
    pub fn holds(&self, kind: &AssertionKind) -> anyhow::Result<bool> {
        Ok(match kind {
            // Cross-file, or over the seeds at once: settled by `run_bands`,
            // never per seed.
            AssertionKind::MeanLossMatches { .. }
            | AssertionKind::MeanLossBelow { .. }
            | AssertionKind::AutoresolveMatches { .. } => true,
            AssertionKind::Winner { side } => {
                let mine = self.fraction(*side, None);
                mine > 0.0
                    && (0..self.initial.len() as u8)
                        .filter(|s| s != side)
                        .all(|s| {
                            self.survivors[usize::from(s)] == 0 || self.fraction(s, None) < mine
                        })
            }
            AssertionKind::Casualties {
                side,
                min_lost,
                max_lost,
                within_ticks_of_contact,
                contact_regiment,
            } => {
                let at = match within_ticks_of_contact {
                    Some(within) => match self.contact_tick(*side, *contact_regiment) {
                        Some(c) => Some((c + within).min(self.end_tick)),
                        None => return Ok(false),
                    },
                    None => None,
                };
                let lost = self.dead_fraction(*side, at);
                lost >= *min_lost && lost <= *max_lost
            }
            AssertionKind::RoutedBeforeLoss {
                side,
                loss_fraction,
            } => match self.first_rout_of_side(*side) {
                Some(t) => self.dead_fraction(*side, Some(t)) < *loss_fraction,
                None => false,
            },
            AssertionKind::RoutsFirst { side } => match self.first_rout_of_side(*side) {
                Some(t) => (0..self.initial.len() as u8)
                    .filter(|s| s != side)
                    .all(|s| self.first_rout_of_side(s).is_none_or(|o| t < o)),
                None => false,
            },
            AssertionKind::RoutWithin {
                side,
                after,
                contact_regiment,
                within_ticks,
            } => {
                let anchor = match parse_after(after)? {
                    After::Contact => match self.contact_tick(*side, *contact_regiment) {
                        Some(c) => c,
                        None => return Ok(false),
                    },
                    After::Tick(t) => t,
                };
                self.regiments_of(*side)
                    .filter_map(|r| self.first_rout.get(&r))
                    .any(|&t| t >= anchor && t <= anchor + within_ticks)
            }
            AssertionKind::Before { first, then } => {
                match (self.moment(first), self.moment(then)) {
                    (Some(a), Some(b)) => a < b,
                    (Some(_), None) => true,
                    (None, _) => false,
                }
            }
        })
    }
}

enum After {
    Contact,
    Tick(u32),
}

fn parse_after(s: &str) -> anyhow::Result<After> {
    if s == "contact" {
        return Ok(After::Contact);
    }
    if let Some(n) = s.strip_prefix("tick:") {
        return n.parse().map(After::Tick).map_err(|_| bad_after(s));
    }
    Err(bad_after(s))
}

/// A band file's `after` that is neither form: a fault of the file (exit 1).
fn bad_after(s: &str) -> anyhow::Error {
    game_fault(
        il_data::codes::INVALID_VALUE,
        format!("bad `after` value {s:?}: expected \"contact\" or \"tick:N\""),
    )
}

/// How one assertion fared over the seeds.
#[derive(Clone, Debug, Serialize)]
pub struct AssertionResult {
    pub name: String,
    pub active: bool,
    pub held: u32,
    pub seeds: u32,
    pub min_fraction: f32,
    pub max_fraction: f32,
    /// `pass`, `FAIL`, `skip` or (cross-file, before settling) `pending`.
    pub status: String,
    /// A line printed under the row: what `autoresolve_matches` measured.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Cross-file clauses print this instead of `held/seeds` (the measured
    /// difference) and `detail_need` instead of the seed fraction.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail_need: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct FileReport {
    pub file: String,
    /// An engine-owned side drives this file (T3-011): its rejections are
    /// compared between runs, not banned.
    pub ai_driven: bool,
    pub seeds: u32,
    pub seed_base: u64,
    pub tick_limit: u32,
    pub outcomes: Vec<SeedOutcome>,
    pub assertions: Vec<AssertionResult>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct BandReport {
    pub files: Vec<FileReport>,
    pub passed: u32,
    pub failed: u32,
    pub skipped: u32,
    /// Rejected commands summed over every seed and file.
    pub rejected: u32,
    /// The part of `rejected` from files without an engine-owned side
    /// (T3-011): a scripted file must reject nothing, so this must be zero.
    pub rejected_scripted: u32,
}

/// Whether an engine-owned side drives the scenario (T2-112 plan I13,
/// T3-011): its AI may hit the one-tick race of SIM-CMD-005, so its
/// rejections are compared across runs rather than banned.
pub fn ai_driven(scenario: &Scenario) -> bool {
    scenario
        .setup
        .sides
        .iter()
        .any(|s| s.player == il_core::PlayerId::ENGINE_AI)
}

/// Parses a band file into its scenario and `bands` block.
pub fn load_band_file(path: &Path) -> anyhow::Result<(Scenario, Bands)> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading band file {}", path.display()))?;
    let value = parse_json5(&text, FileId(0))
        .map_err(|e| {
            anyhow::Error::from(
                CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                    .at(e.span.line, e.span.col)
                    .file(path),
            )
        })
        .with_context(|| format!("parsing band file {}", path.display()))?;
    band_file_from_value(value.to_json(), path)
}

/// [`load_band_file`] on a file already read: `json` is what `path` holds,
/// or that with fields changed (`il_cli sweep --set scenario.…`, T5-082).
pub fn band_file_from_value(
    json: serde_json::Value,
    path: &Path,
) -> anyhow::Result<(Scenario, Bands)> {
    let json = crate::resolve_scenario_reference(json, path)?;
    let (scenario, mut bands) = parse_band_file(json, path)?;
    // `mods` are written relative to the band file.
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    bands.mods = bands.mods.iter().map(|m| dir.join(m)).collect();
    Ok((scenario, bands))
}

fn parse_band_file(json: serde_json::Value, path: &Path) -> anyhow::Result<(Scenario, Bands)> {
    let bands_value = json.get("bands").cloned().ok_or_else(|| {
        file_fault(
            il_data::codes::MISSING_FIELD,
            path,
            format!("{}: no `bands` block", path.display()),
        )
    })?;
    let scenario: Scenario = serde_json::from_value(json).map_err(|e| {
        file_fault(
            il_data::codes::INVALID_VALUE,
            path,
            format!("{}: {e}", path.display()),
        )
    })?;
    let bands: Bands = serde_json::from_value(bands_value).map_err(|e| {
        file_fault(
            il_data::codes::INVALID_VALUE,
            path,
            format!("{}: bands: {e}", path.display()),
        )
    })?;
    if bands.seeds == 0 {
        return Err(file_fault(
            il_data::codes::OUT_OF_RANGE,
            path,
            format!("{}: bands.seeds must be at least 1", path.display()),
        ));
    }
    for a in &bands.assertions {
        if let AssertionKind::RoutWithin { after, .. } = &a.kind {
            parse_after(after)
                .map_err(|e| in_file(e, path))
                .with_context(|| format!("{}: {}", path.display(), a.name))?;
        }
    }
    Ok((scenario, bands))
}

/// The band files of a folder (sorted), or the single file given.
pub fn band_files(dir: &Path) -> anyhow::Result<Vec<PathBuf>> {
    if dir.is_file() {
        return Ok(vec![dir.to_path_buf()]);
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json5"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(CliError::new(
            ExitClass::Stopped,
            crate::codes::NOT_FOUND,
            format!("no band files under {}", dir.display()),
        )
        .file(dir)
        .into());
    }
    Ok(files)
}

/// Soldiers on the field and fled per side.
fn side_counts(view: &il_sim_battle::BattleView<'_>, sides: usize) -> (Vec<u32>, Vec<u32>) {
    let mut counts = vec![0u32; sides];
    let mut fled = vec![0u32; sides];
    for r in view.regiments() {
        if let Some(c) = counts.get_mut(usize::from(r.side)) {
            *c += r.soldier_count;
        }
        if let Some(f) = fled.get_mut(usize::from(r.side)) {
            *f += u32::from(r.fled);
        }
    }
    (counts, fled)
}

/// One seed of a band scenario stepping under its interventions (T2-112,
/// plan I14): the harness before the tick, the morale pins after it. The
/// band runner and the determinism test both drive their worlds through
/// it, so the corpus runs exactly what the nightly measures.
pub struct SeedDriver {
    pub world: BattleWorld,
    script: ScriptedCommands,
    pin_morale: Vec<u8>,
    harness: Vec<HarnessEvent>,
}

impl SeedDriver {
    /// A fresh world for the scenario with `seed` (the file's own when
    /// `None`), `threads` workers.
    pub fn new(
        scenario: &Scenario,
        seed: Option<u64>,
        pin_morale: &[u8],
        harness: &[HarnessEvent],
        regs: Arc<Registries>,
        threads: usize,
    ) -> anyhow::Result<Self> {
        let mut setup = scenario.setup.clone();
        if let Some(seed) = seed {
            setup.seed = seed;
        }
        let mut world = BattleWorld::new(&setup, regs)?;
        world.set_threads(threads);
        Ok(Self {
            world,
            script: scenario.script(),
            pin_morale: pin_morale.to_vec(),
            harness: harness.to_vec(),
        })
    }

    /// The same driver over a restored world (the determinism test's
    /// mid-way restore): the script skips what the snapshot already saw.
    pub fn restored(
        snapshot: &Snapshot,
        scenario: &Scenario,
        pin_morale: &[u8],
        harness: &[HarnessEvent],
        regs: Arc<Registries>,
        threads: usize,
    ) -> anyhow::Result<Self> {
        let mut world = BattleWorld::restore(snapshot, regs)?;
        world.set_threads(threads);
        let mut script = scenario.script();
        script.take_for(world.tick());
        Ok(Self {
            world,
            script,
            pin_morale: pin_morale.to_vec(),
            harness: harness.to_vec(),
        })
    }

    pub fn tick(&self) -> Tick {
        self.world.tick()
    }

    /// Steps one tick: the harness events due for it first, the step, then
    /// the pins; returns the output and the hash after the pins.
    pub fn step(&mut self) -> (StepOutput, StateHash) {
        let next = self.world.tick().next();
        for event in self.harness.iter().filter(|e| e.tick == next.0) {
            kill_general(&mut self.world, event.kill_general);
        }
        let commands = self.script.take_for(next);
        let out = self.world.step(&commands);
        let hash = if self.pin_morale.is_empty() {
            out.hash
        } else {
            hold_morale(&mut self.world, &self.pin_morale)
        };
        (out, hash)
    }

    /// The world as it stands (after any pins), for a mid-way restore.
    pub fn snapshot(&self) -> Snapshot {
        self.world.snapshot()
    }
}

/// Runs one seed of a band scenario to its tick limit or the first
/// annihilated side.
pub fn run_seed(
    scenario: &Scenario,
    seed: u64,
    tick_limit: u32,
    pin_morale: &[u8],
    harness: &[HarnessEvent],
    regs: Arc<Registries>,
) -> anyhow::Result<SeedOutcome> {
    let mut driver = SeedDriver::new(scenario, Some(seed), pin_morale, harness, regs, 1)?;
    let sides = driver.world.view().sides().len();
    let regiment_side: BTreeMap<u32, u8> = driver
        .world
        .view()
        .regiments()
        .map(|r| (r.id.0, r.side))
        .collect();
    let (initial, _) = side_counts(&driver.world.view(), sides);
    let mut counts = Vec::with_capacity(tick_limit as usize);
    let mut fled_counts = Vec::with_capacity(tick_limit as usize);
    let mut first_contact = BTreeMap::new();
    let mut first_rout = BTreeMap::new();
    let mut rejected = 0u32;
    let mut rejected_by_tick = BTreeMap::new();
    let mut first_rejections: Vec<Rejection> = Vec::new();
    let players: Vec<il_core::PlayerId> = scenario.setup.sides.iter().map(|s| s.player).collect();
    let mut hash = driver.world.hash();
    while driver.tick().0 < tick_limit {
        let (out, h) = driver.step();
        if !out.rejected.is_empty() {
            rejected += out.rejected.len() as u32;
            rejected_by_tick.insert(driver.tick().0, out.rejected.len() as u32);
            for (command, reason) in &out.rejected {
                // The side of the regiments the command names; a command
                // that names none (or none that exists) is its player's.
                let side = command
                    .kind
                    .regiments()
                    .iter()
                    .find_map(|r| regiment_side.get(&r.0).copied())
                    .or_else(|| {
                        players
                            .iter()
                            .position(|p| *p == command.player)
                            .map(|s| s as u8)
                    });
                let Some(side) = side else { continue };
                if first_rejections.iter().any(|r| r.side == side) {
                    continue;
                }
                first_rejections.push(Rejection {
                    side,
                    tick: driver.tick().0,
                    command: command_name(&command.kind),
                    reason: format!("{reason:?}"),
                    ai: command.player == il_core::PlayerId::ENGINE_AI,
                });
            }
        }
        hash = h;
        let world = &driver.world;
        let view = world.view();
        let tick = view.tick().0;
        let (now, fled_now) = side_counts(&view, sides);
        for r in view.regiments() {
            if r.morale_state == MoraleState::Routing {
                first_rout.entry(r.id.0).or_insert(tick);
            }
        }
        if first_contact.len() < regiment_side.len() {
            for s in view.soldiers_unordered() {
                if s.state == SoldierState::Fighting {
                    first_contact.entry(s.regiment.0).or_insert(tick);
                }
            }
        }
        // A side annihilated on the field, or the battle over (T2-071).
        let done = now.contains(&0) || world.phase() == il_sim_battle::BattlePhase::Ended;
        counts.push(now);
        fled_counts.push(fled_now);
        if done {
            break;
        }
    }
    let survivors = counts.last().cloned().unwrap_or_else(|| initial.clone());
    let fled = fled_counts
        .last()
        .cloned()
        .unwrap_or_else(|| vec![0; sides]);
    Ok(SeedOutcome {
        seed,
        end_tick: driver.tick().0,
        rejected,
        rejected_by_tick,
        first_rejections: {
            first_rejections.sort_by_key(|r| r.side);
            first_rejections
        },
        initial,
        survivors,
        fled,
        first_contact,
        first_rout,
        hash: format!("{hash}"),
        counts,
        fled_counts,
        regiment_side,
    })
}

/// A command's kind as a scenario file writes it: `AttackRegiment`.
fn command_name(kind: &il_sim_battle::CommandKind) -> String {
    match serde_json::to_value(kind) {
        Ok(serde_json::Value::String(name)) => name,
        Ok(serde_json::Value::Object(map)) => map.keys().next().cloned().unwrap_or_default(),
        _ => String::new(),
    }
}

/// The lines `il_cli bands` prints under a file with rejected commands
/// (T5-081): per side, the first rejection of the lowest seed that had
/// one, with its tick and reason, and whether the engine's AI gave it.
fn rejection_lines(outcomes: &[SeedOutcome]) -> Vec<String> {
    let mut sides: Vec<u8> = outcomes
        .iter()
        .flat_map(|o| o.first_rejections.iter().map(|r| r.side))
        .collect();
    sides.sort_unstable();
    sides.dedup();
    sides
        .into_iter()
        .filter_map(|side| {
            outcomes.iter().find_map(|o| {
                let r = o.first_rejections.iter().find(|r| r.side == side)?;
                let seeds = outcomes
                    .iter()
                    .filter(|o| o.first_rejections.iter().any(|r| r.side == side))
                    .count();
                Some(format!(
                    "{:<34}   first rejected, side {side}: tick {}, {}: {} ({}; seed {}, {seeds} of {} seeds)",
                    "",
                    r.tick,
                    r.command,
                    r.reason,
                    if r.ai {
                        "the AI's own order"
                    } else {
                        "a scripted order"
                    },
                    o.seed,
                    outcomes.len()
                ))
            })
        })
        .collect()
}

/// `bands.harness` `kill_general`: the side's general takes lethal damage
/// before the tick, so Stage 15 of that tick resolves the death.
fn kill_general(world: &mut BattleWorld, side: u8) {
    let Some(general) = world
        .view()
        .sides()
        .get(usize::from(side))
        .and_then(|s| s.general)
    else {
        return;
    };
    let Some(e) = world
        .ecs()
        .resource::<il_sim_battle::resources::Ids>()
        .soldier_entity(general)
    else {
        return;
    };
    if let Some(mut h) = world
        .ecs_mut()
        .get_mut::<il_sim_battle::components::Health>(e)
    {
        h.hp = <il_core::S as il_core::Scalar>::ZERO;
    }
    world
        .ecs_mut()
        .resource_mut::<il_sim_battle::combat::Kills>()
        .0
        .push(il_sim_battle::combat::Kill {
            victim: general,
            killer: None,
            killer_regiment: None,
        });
    world.recompute_hash();
}

/// `bands.pin_morale`: every regiment of the listed sides back to morale
/// 100 after the step; returns the recomputed hash.
fn hold_morale(world: &mut BattleWorld, sides: &[u8]) -> il_core::StateHash {
    let targets: Vec<il_core::RegimentId> = world
        .view()
        .regiments()
        .filter(|r| sides.contains(&r.side))
        .map(|r| r.id)
        .collect();
    for id in targets {
        let Some(e) = world
            .ecs()
            .resource::<il_sim_battle::resources::Ids>()
            .regiment_entity(id)
        else {
            continue;
        };
        if let Some(mut m) = world
            .ecs_mut()
            .get_mut::<il_sim_battle::components::Morale>(e)
        {
            m.m = <il_core::S as il_core::Scalar>::from_i32(100);
        }
    }
    world.recompute_hash()
}

/// The content one file runs with: `base` (the game and `mods`, already
/// loaded) when the file adds nothing, or the game with `mods` and then
/// `extra`, each of which must be a mod folder. `file` and `what` name the
/// file and its list in a failure (`bands.mods` of a band file; the
/// generated overlay of a sweep, T4-023).
pub fn registries_for(
    base: &Arc<Registries>,
    content_root: &Path,
    mods: &[PathBuf],
    extra: &[PathBuf],
    file: &Path,
    what: &str,
) -> anyhow::Result<Arc<Registries>> {
    if extra.is_empty() {
        return Ok(base.clone());
    }
    for m in extra {
        if !m.join("mod.json5").is_file() {
            bail!(
                "{}: {what} entry {} has no mod.json5",
                file.display(),
                m.display()
            );
        }
    }
    let mut all = mods.to_vec();
    all.extend(extra.iter().cloned());
    crate::load_registries_with_mods(content_root, &all)
        .with_context(|| format!("{}: {what}", file.display()))
}

/// Runs every seed of one band file on `jobs` threads.
pub fn run_file(
    scenario: &Scenario,
    bands: &Bands,
    opts: &BandOptions,
    regs: &Arc<Registries>,
) -> anyhow::Result<Vec<SeedOutcome>> {
    let seeds = opts.seeds.unwrap_or(bands.seeds).max(1);
    let tick_limit = opts
        .max_ticks
        .map_or(bands.tick_limit, |m| m.min(bands.tick_limit));
    let jobs = opts.jobs.clamp(1, seeds as usize);
    let next = std::sync::atomic::AtomicU32::new(0);
    let results: Mutex<Vec<(u64, anyhow::Result<SeedOutcome>)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if i >= seeds {
                        break;
                    }
                    let seed = bands.seed_base + u64::from(i);
                    let r = run_seed(
                        scenario,
                        seed,
                        tick_limit,
                        &bands.pin_morale,
                        &bands.harness,
                        regs.clone(),
                    );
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

/// Mean soldiers of `side` killed per seed (the fled are not casualties).
pub fn mean_lost(outcomes: &[SeedOutcome], side: u8) -> f64 {
    if outcomes.is_empty() {
        return 0.0;
    }
    let s = usize::from(side);
    outcomes
        .iter()
        .map(|o| {
            f64::from(o.initial.get(s).copied().unwrap_or(0))
                - f64::from(o.survivors.get(s).copied().unwrap_or(0))
                - f64::from(o.fled.get(s).copied().unwrap_or(0))
        })
        .sum::<f64>()
        / outcomes.len() as f64
}

/// The `mean_loss_matches` verdict: `|a − b| ≤ tolerance × b` (a reference
/// mean of zero only matches a zero).
pub fn mean_loss_within(file_mean: f64, reference_mean: f64, tolerance: f32) -> bool {
    let tol = f64::from(tolerance);
    if reference_mean == 0.0 {
        file_mean == 0.0
    } else {
        (file_mean - reference_mean).abs() <= tol * reference_mean.abs()
    }
}

/// The `mean_loss_below` verdict: `a ≤ ratio × b` (a reference mean of
/// zero only admits a zero).
pub fn mean_loss_below(file_mean: f64, reference_mean: f64, ratio: f32) -> bool {
    if reference_mean == 0.0 {
        file_mean == 0.0
    } else {
        file_mean <= f64::from(ratio) * reference_mean
    }
}

/// What `autoresolve_matches` measured over a file's seeds (T5-025).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AutoresolveMatch {
    pub seeds: u32,
    /// Seeds each producer gave to the attacker.
    pub attacker_wins_formula: u32,
    pub attacker_wins_simulated: u32,
    /// The mean fraction of each side the formula costs it, attacker first.
    pub formula_loss: [f64; 2],
    /// The mean fraction of each side the simulated battles cost it.
    pub simulated_loss: [f64; 2],
}

impl AutoresolveMatch {
    /// Whether the two producers agree as the clause asks.
    pub fn holds(&self, win_tolerance: f32, loss_tolerance: f32) -> bool {
        const EPS: f64 = 1e-6;
        let seeds = f64::from(self.seeds.max(1));
        let share = |wins: u32| f64::from(wins) / seeds;
        let wins = share(self.attacker_wins_formula) - share(self.attacker_wins_simulated);
        wins.abs() <= f64::from(win_tolerance) + EPS
            && (0..2).all(|s| {
                (self.formula_loss[s] - self.simulated_loss[s]).abs()
                    <= f64::from(loss_tolerance) + EPS
            })
    }

    /// The line under the row.
    pub fn note(&self, loss_tolerance: f32) -> String {
        let side = |s: usize| {
            format!(
                "side {s}: formula {:.3}, simulated {:.3}",
                self.formula_loss[s], self.simulated_loss[s]
            )
        };
        format!(
            "attacker wins: formula / simulated; mean loss, {}; {} (within {:.2})",
            side(0),
            side(1),
            loss_tolerance
        )
    }
}

/// The fraction of each side's soldiers a result costs it as the campaign
/// applies it (SIM-CAMP-044): the dead, and of the fled those who do not
/// come back, which is none of the winner's.
fn campaign_loss(result: &il_sim_battle::BattleResult, returning: f64) -> [f64; 2] {
    // A battle with no winner is the defender's.
    let winner = usize::from(result.winner.unwrap_or(1));
    let mut loss = [0.0; 2];
    for (s, side) in result.sides.iter().enumerate().take(2) {
        let (mut gone, mut initial) = (0.0, 0.0);
        for r in &side.regiments {
            let back = if s == winner {
                f64::from(r.fled)
            } else {
                (returning * f64::from(r.fled)).floor()
            };
            gone += f64::from(r.initial) - f64::from(r.survivors) - back;
            initial += f64::from(r.initial);
        }
        loss[s] = if initial > 0.0 { gone / initial } else { 0.0 };
    }
    loss
}

/// Resolves `setup` by the formula and by the simulated resolver for each
/// of `seeds`, on `jobs` threads, and holds the one against the other.
pub fn autoresolve_match(
    setup: &il_sim_battle::BattleSetup,
    regs: &Arc<Registries>,
    seeds: &[u64],
    jobs: usize,
) -> anyhow::Result<AutoresolveMatch> {
    let returning = f64::from(regs.rules.battle_flow.fled_return_fraction.to_f32_render());
    let next = std::sync::atomic::AtomicUsize::new(0);
    type Pair = (il_sim_battle::BattleResult, il_sim_battle::BattleResult);
    let results: Mutex<Vec<(u64, anyhow::Result<Pair>)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, seeds.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(seed) = seeds.get(i).copied() else {
                        break;
                    };
                    let mut seeded = setup.clone();
                    seeded.seed = seed;
                    let pair = il_sim_campaign::statistical(&seeded, regs, seed, 0, 0)
                        .ok_or_else(|| {
                            game_fault(
                                il_data::codes::INVALID_VALUE,
                                "`autoresolve_matches` needs a battle of two sides in a game with the campaign's rules (rules/campaign.json5)",
                            )
                        })
                        .and_then(|formula| {
                            let simulated = crate::autoresolve::simulate(&seeded, regs.clone())?;
                            Ok((formula, simulated))
                        });
                    results.lock().expect("no poisoned seed").push((seed, pair));
                }
            });
        }
    });
    let mut found = AutoresolveMatch {
        seeds: seeds.len() as u32,
        attacker_wins_formula: 0,
        attacker_wins_simulated: 0,
        formula_loss: [0.0; 2],
        simulated_loss: [0.0; 2],
    };
    for (seed, pair) in results.into_inner().expect("no poisoned seed") {
        let (formula, simulated) = pair.with_context(|| format!("seed {seed}"))?;
        let (by_formula, by_battle) = (formula.winner.unwrap_or(1), simulated.winner.unwrap_or(1));
        found.attacker_wins_formula += u32::from(by_formula == 0);
        found.attacker_wins_simulated += u32::from(by_battle == 0);
        let (f, b) = (
            campaign_loss(&formula, returning),
            campaign_loss(&simulated, returning),
        );
        for s in 0..2 {
            found.formula_loss[s] += f[s];
            found.simulated_loss[s] += b[s];
        }
    }
    let n = f64::from(found.seeds.max(1));
    for s in 0..2 {
        found.formula_loss[s] /= n;
        found.simulated_loss[s] /= n;
    }
    Ok(found)
}

/// The cross-file verdicts (T2-032, T2-050), settled by [`run_bands`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum CrossFile {
    Matches { tolerance: f32 },
    Below { ratio: f32 },
}

/// Evaluates the per-seed assertions of one file over its outcomes; the
/// cross-file `mean_loss_matches` and `mean_loss_below` clauses come back as
/// `pending` and are settled by [`run_bands`] once every file has run.
pub fn evaluate(bands: &Bands, outcomes: &[SeedOutcome]) -> anyhow::Result<Vec<AssertionResult>> {
    let seeds = outcomes.len() as u32;
    bands
        .assertions
        .iter()
        .map(|a| {
            if matches!(
                a.kind,
                AssertionKind::MeanLossMatches { .. }
                    | AssertionKind::MeanLossBelow { .. }
                    | AssertionKind::AutoresolveMatches { .. }
            ) {
                return Ok(AssertionResult {
                    name: a.name.clone(),
                    active: a.active,
                    held: 0,
                    seeds,
                    min_fraction: a.min_fraction,
                    max_fraction: a.max_fraction,
                    status: if a.active { "pending" } else { "skip" }.to_string(),
                    note: String::new(),
                    detail: String::new(),
                    detail_need: String::new(),
                });
            }
            let mut held = 0u32;
            for o in outcomes {
                if o.holds(&a.kind).with_context(|| a.name.clone())? {
                    held += 1;
                }
            }
            let fraction = if seeds == 0 {
                0.0
            } else {
                held as f32 / seeds as f32
            };
            const EPS: f32 = 1e-6;
            let ok = fraction + EPS >= a.min_fraction && fraction - EPS <= a.max_fraction;
            let status = if !a.active {
                "skip"
            } else if ok {
                "pass"
            } else {
                "FAIL"
            };
            Ok(AssertionResult {
                name: a.name.clone(),
                active: a.active,
                held,
                seeds,
                min_fraction: a.min_fraction,
                max_fraction: a.max_fraction,
                status: status.to_string(),
                note: String::new(),
                detail: String::new(),
                detail_need: String::new(),
            })
        })
        .collect()
}

pub(crate) fn write_row(
    out: &mut dyn Write,
    file: &str,
    a: &AssertionResult,
) -> anyhow::Result<()> {
    let held = if a.detail.is_empty() {
        format!("{:>3}/{:<3}", a.held, a.seeds)
    } else {
        format!("{:>7}", a.detail)
    };
    writeln!(
        out,
        "{:<34} {:<40} {} {:<12} {}",
        file,
        a.name,
        held,
        need(a),
        a.status
    )?;
    Ok(())
}

pub(crate) fn need(a: &AssertionResult) -> String {
    if !a.detail.is_empty() {
        return a.detail_need.clone();
    }
    if a.max_fraction >= 1.0 {
        format!(">= {:.2}", a.min_fraction)
    } else {
        format!("{:.2}..{:.2}", a.min_fraction, a.max_fraction)
    }
}

/// Runs every band file under `opts.dir`, prints the table and returns the
/// report. The caller decides the exit code from `report.failed`.
pub fn run_bands(opts: &BandOptions, out: &mut dyn Write) -> anyhow::Result<BandReport> {
    let base_regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let mut report = BandReport::default();
    let header = format!(
        "{:<34} {:<40} {:>7} {:<12} {}",
        "scenario", "assertion", "held", "need", "result"
    );
    writeln!(out, "{header}")?;
    // Cross-file clauses wait until every file has run: (file index,
    // assertion index, side, reference stem, verdict kind).
    let mut deferred: Vec<(usize, usize, u8, String, CrossFile)> = Vec::new();
    let mut deferred_bands: Vec<Bands> = Vec::new();
    for path in band_files(&opts.dir)? {
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (scenario, bands) = load_band_file(&path)?;
        let regs = registries_for(
            &base_regs,
            &opts.content_root,
            &opts.mods,
            &bands.mods,
            &path,
            "bands.mods",
        )?;
        let outcomes = run_file(&scenario, &bands, opts, &regs)?;
        let mut assertions = evaluate(&bands, &outcomes)?;
        // The formula against this file's battles (T5-025): settled here,
        // where the setup and the content are at hand.
        for (k, a) in assertions.iter_mut().enumerate() {
            if let AssertionKind::AutoresolveMatches {
                win_tolerance,
                loss_tolerance,
            } = bands.assertions[k].kind
                && a.status == "pending"
            {
                // A run cut short by `--max-ticks` (a smoke run) measures
                // nothing here: the simulated resolver has its own end.
                if opts.max_ticks.is_some() {
                    a.status = "skip".to_string();
                    a.note = "not measured in a run cut by --max-ticks".to_string();
                    continue;
                }
                let seeds: Vec<u64> = outcomes.iter().map(|o| o.seed).collect();
                let found = autoresolve_match(&scenario.setup, &regs, &seeds, opts.jobs)
                    .map_err(|e| in_file(e, &path))?;
                a.held = found.attacker_wins_formula;
                a.detail = format!(
                    "{}/{}",
                    found.attacker_wins_formula, found.attacker_wins_simulated
                );
                a.detail_need = format!(
                    "+-{:.0} of {}",
                    f64::from(win_tolerance) * f64::from(found.seeds),
                    found.seeds
                );
                a.note = found.note(loss_tolerance);
                let ok = found.holds(win_tolerance, loss_tolerance);
                a.status = if ok { "pass" } else { "FAIL" }.to_string();
            }
        }
        let rejected: u32 = outcomes.iter().map(|o| o.rejected).sum();
        report.rejected += rejected;
        let ai = ai_driven(&scenario);
        if !ai {
            report.rejected_scripted += rejected;
        }
        for (k, a) in assertions.iter().enumerate() {
            let cross = match &bands.assertions[k].kind {
                AssertionKind::MeanLossMatches {
                    side,
                    reference,
                    tolerance,
                } => Some((
                    *side,
                    reference.clone(),
                    CrossFile::Matches {
                        tolerance: *tolerance,
                    },
                )),
                AssertionKind::MeanLossBelow {
                    side,
                    reference,
                    ratio,
                } => Some((*side, reference.clone(), CrossFile::Below { ratio: *ratio })),
                _ => None,
            };
            if let Some((side, reference, kind)) = cross
                && a.status == "pending"
            {
                deferred.push((report.files.len(), k, side, reference, kind));
                continue;
            }
            match a.status.as_str() {
                "pass" => report.passed += 1,
                "FAIL" => report.failed += 1,
                _ => report.skipped += 1,
            }
            write_row(out, &file, a)?;
            if !a.note.is_empty() {
                writeln!(out, "{:<34}   {}", "", a.note)?;
            }
        }
        deferred_bands.push(bands.clone());
        let mean_end =
            outcomes.iter().map(|o| o.end_tick as f64).sum::<f64>() / outcomes.len().max(1) as f64;
        let survivors: Vec<String> = (0..outcomes.first().map_or(0, |o| o.initial.len()))
            .map(|s| {
                let mean = outcomes.iter().map(|o| o.survivors[s] as f64).sum::<f64>()
                    / outcomes.len().max(1) as f64;
                format!("side {s}: {mean:.1}/{}", outcomes[0].initial[s])
            })
            .collect();
        writeln!(
            out,
            "{:<34}   {} seeds, mean end tick {:.0}, mean survivors {}{}",
            "",
            outcomes.len(),
            mean_end,
            survivors.join(", "),
            if rejected > 0 {
                format!(", {rejected} rejected commands")
            } else {
                String::new()
            }
        )?;
        for line in rejection_lines(&outcomes) {
            writeln!(out, "{line}")?;
        }
        report.files.push(FileReport {
            file,
            ai_driven: ai,
            seeds: outcomes.len() as u32,
            seed_base: bands.seed_base,
            tick_limit: opts
                .max_ticks
                .map_or(bands.tick_limit, |m| m.min(bands.tick_limit)),
            outcomes,
            assertions,
        });
    }
    let _ = deferred_bands;
    // Settle the cross-file clauses (T2-032).
    for (fi, k, side, reference, kind) in deferred {
        let stem = |name: &str| {
            Path::new(name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let reference_index = report
            .files
            .iter()
            .position(|f| stem(&f.file) == reference)
            .ok_or_else(|| {
                game_fault(
                    il_data::codes::INVALID_VALUE,
                    format!(
                        "{}: a cross-file clause names {reference}, which is not among the band files run",
                        report.files[fi].file
                    ),
                )
            })?;
        let file_mean = mean_lost(&report.files[fi].outcomes, side);
        let reference_mean = mean_lost(&report.files[reference_index].outcomes, side);
        let (ok, detail, need) = match kind {
            CrossFile::Matches { tolerance } => {
                let diff = if reference_mean == 0.0 {
                    0.0
                } else {
                    (file_mean - reference_mean).abs() / reference_mean.abs() * 100.0
                };
                (
                    mean_loss_within(file_mean, reference_mean, tolerance),
                    format!("{diff:.1}%"),
                    format!(
                        "<= {:.0}% of {:.1}",
                        f64::from(tolerance) * 100.0,
                        reference_mean
                    ),
                )
            }
            CrossFile::Below { ratio } => {
                let share = if reference_mean == 0.0 {
                    0.0
                } else {
                    file_mean / reference_mean * 100.0
                };
                (
                    mean_loss_below(file_mean, reference_mean, ratio),
                    format!("{file_mean:.1} ({share:.0}%)"),
                    format!(
                        "<= {:.0}% of {:.1}",
                        f64::from(ratio) * 100.0,
                        reference_mean
                    ),
                )
            }
        };
        let file_name = report.files[fi].file.clone();
        let a = &mut report.files[fi].assertions[k];
        a.status = if ok { "pass" } else { "FAIL" }.to_string();
        a.detail = detail;
        a.detail_need = need;
        if ok {
            report.passed += 1;
        } else {
            report.failed += 1;
        }
        let a = a.clone();
        write_row(out, &file_name, &a)?;
        writeln!(
            out,
            "{:<34}   mean lost side {side}: {file_mean:.1} here, {reference_mean:.1} in {reference}",
            ""
        )?;
    }
    writeln!(
        out,
        "bands: {} pass, {} FAIL, {} skip{}",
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

    fn outcome(initial: &[u32], survivors: &[u32]) -> SeedOutcome {
        SeedOutcome {
            seed: 1,
            end_tick: 100,
            rejected: 0,
            rejected_by_tick: BTreeMap::new(),
            first_rejections: Vec::new(),
            initial: initial.to_vec(),
            survivors: survivors.to_vec(),
            fled: vec![0; initial.len()],
            first_contact: BTreeMap::from([(0, 10), (1, 12)]),
            first_rout: BTreeMap::from([(1, 40)]),
            hash: String::new(),
            counts: (1..=100)
                .map(|t| {
                    initial
                        .iter()
                        .zip(survivors)
                        .map(|(&i, &s)| i - ((i - s) * t / 100))
                        .collect()
                })
                .collect(),
            fled_counts: vec![vec![0; initial.len()]; 100],
            regiment_side: BTreeMap::from([(0, 0), (1, 1)]),
        }
    }

    /// T5-025: the two auto-resolve producers are held to each other by
    /// shares, each within its tolerance and at its edge too.
    #[test]
    fn autoresolve_matches_holds_within_both_tolerances() {
        let measured = AutoresolveMatch {
            seeds: 50,
            attacker_wins_formula: 44,
            attacker_wins_simulated: 34,
            formula_loss: [0.15, 0.58],
            simulated_loss: [0.15, 0.38],
        };
        // Ten of fifty is twenty points; 0.58 against 0.38 is twenty too.
        assert!(measured.holds(0.2, 0.2));
        assert!(!measured.holds(0.19, 0.2), "the win share is 20 points off");
        assert!(
            !measured.holds(0.2, 0.19),
            "the defender's loss is 20 points off"
        );
        let other_way = AutoresolveMatch {
            attacker_wins_formula: 34,
            attacker_wins_simulated: 44,
            formula_loss: [0.36, 0.58],
            ..measured.clone()
        };
        assert!(
            !other_way.holds(0.2, 0.2),
            "the attacker's loss is 21 points off"
        );
        assert!(other_way.holds(0.2, 0.21));
        assert!(
            measured
                .note(0.2)
                .contains("side 1: formula 0.580, simulated 0.380")
        );
    }

    /// T5-025: a side's loss is counted as the campaign applies a result:
    /// the dead, and of the loser's fled those who do not come back, a
    /// regiment at a time; a battle with no winner is the defender's.
    #[test]
    fn a_loss_is_counted_as_the_campaign_applies_it() {
        let regiment = |initial: u16, survivors: u16, fled: u16| il_sim_battle::RegimentResult {
            id: 0,
            initial,
            survivors,
            fled,
            killed: initial - survivors - fled,
            experience_gain: 0,
            ammo_left: 0,
            arrived: true,
            units: Vec::new(),
        };
        let side = |regiments: Vec<il_sim_battle::RegimentResult>| il_sim_battle::SideResult {
            regiments,
            general_fate: il_sim_battle::GeneralFate::Alive,
            loot: 0,
        };
        let mut result = il_sim_battle::BattleResult {
            winner: Some(0),
            duration_ticks: 0,
            sides: vec![
                // The winner: 10 dead of 200, its 20 fled all come back.
                side(vec![regiment(100, 80, 20), regiment(100, 90, 0)]),
                // The loser: 30 dead, and of 25 and 5 fled 12 and 2 return.
                side(vec![regiment(100, 55, 25), regiment(100, 85, 5)]),
            ],
            summary: Default::default(),
        };
        let loss = campaign_loss(&result, 0.5);
        assert!((loss[0] - 0.05).abs() < 1e-9, "{loss:?}");
        assert!((loss[1] - 0.23).abs() < 1e-9, "{loss:?}");
        // With no winner the attacker is the one whose fled are halved, and
        // the defender's 30 fled all come back: its 30 dead remain.
        result.winner = None;
        let loss = campaign_loss(&result, 0.5);
        assert!((loss[0] - 0.10).abs() < 1e-9, "{loss:?}");
        assert!((loss[1] - 0.15).abs() < 1e-9, "{loss:?}");
    }

    #[test]
    fn winner_needs_a_strictly_higher_surviving_fraction() {
        let o = outcome(&[100, 100], &[60, 40]);
        assert!(o.holds(&AssertionKind::Winner { side: 0 }).unwrap());
        assert!(!o.holds(&AssertionKind::Winner { side: 1 }).unwrap());
        let tie = outcome(&[100, 100], &[50, 50]);
        assert!(!tie.holds(&AssertionKind::Winner { side: 0 }).unwrap());
        let wiped = outcome(&[100, 100], &[1, 0]);
        assert!(wiped.holds(&AssertionKind::Winner { side: 0 }).unwrap());
    }

    #[test]
    fn casualties_can_be_measured_after_contact() {
        let o = outcome(&[100, 100], &[60, 40]);
        let at_end = AssertionKind::Casualties {
            side: 1,
            min_lost: 0.5,
            max_lost: 1.0,
            within_ticks_of_contact: None,
            contact_regiment: None,
        };
        assert!(o.holds(&at_end).unwrap());
        // Contact of regiment 1 at tick 12, plus 38 = tick 50: half the losses.
        let early = AssertionKind::Casualties {
            side: 1,
            min_lost: 0.5,
            max_lost: 1.0,
            within_ticks_of_contact: Some(38),
            contact_regiment: Some(1),
        };
        assert!(!o.holds(&early).unwrap());
    }

    #[test]
    fn rout_clauses_read_the_first_rout_tick() {
        let o = outcome(&[100, 100], &[60, 40]);
        // Side 1 routs at tick 40 having lost 24 %.
        assert!(
            o.holds(&AssertionKind::RoutedBeforeLoss {
                side: 1,
                loss_fraction: 0.5
            })
            .unwrap()
        );
        assert!(
            !o.holds(&AssertionKind::RoutedBeforeLoss {
                side: 1,
                loss_fraction: 0.1
            })
            .unwrap()
        );
        assert!(
            o.holds(&AssertionKind::RoutWithin {
                side: 1,
                after: "contact".into(),
                contact_regiment: Some(0),
                within_ticks: 30
            })
            .unwrap()
        );
        assert!(
            !o.holds(&AssertionKind::RoutWithin {
                side: 1,
                after: "tick:50".into(),
                contact_regiment: None,
                within_ticks: 30
            })
            .unwrap()
        );
        assert!(parse_after("tick:x").is_err());
    }

    /// T5-081: a `before` clause orders two first events, or an event and
    /// a tick, with no clock in the statement.
    #[test]
    fn before_orders_first_events_and_ticks() {
        fn clause(json: &str) -> AssertionKind {
            let a: Assertion = serde_json::from_str(json).expect("a clause");
            a.kind
        }
        let event = |first: &str, a: u8, then: &str, b: u8| {
            clause(&format!(
                r#"{{ "name": "x", "kind": "before", "first": {{ "event": "{first}", "side": {a} }}, "then": {{ "event": "{then}", "side": {b} }} }}"#
            ))
        };
        // Side 0 loses 10 of 100 over 100 ticks (its first at tick 10),
        // side 1 loses 60 (its first at tick 2); regiment 1 of side 1 routs
        // at tick 40 and side 0 never; contact at ticks 10 and 12.
        let o = outcome(&[100, 100], &[90, 40]);
        assert_eq!(o.first_loss(0), Some(10));
        assert_eq!(o.first_loss(1), Some(2));
        assert!(o.holds(&event("loss", 1, "loss", 0)).unwrap());
        assert!(!o.holds(&event("loss", 0, "loss", 1)).unwrap());
        assert!(o.holds(&event("contact", 0, "contact", 1)).unwrap());
        // The same tick is not before.
        assert!(!o.holds(&event("contact", 0, "loss", 0)).unwrap());
        // A `then` that never came leaves `first` before it; a `first`
        // that never came holds nothing.
        assert!(o.holds(&event("rout", 1, "rout", 0)).unwrap());
        assert!(!o.holds(&event("rout", 0, "rout", 1)).unwrap());
        // Against a tick, either way round.
        let tick_first = |tick: u32| {
            clause(&format!(
                r#"{{ "name": "x", "kind": "before", "first": {{ "tick": {tick} }}, "then": {{ "event": "rout", "side": 1 }} }}"#
            ))
        };
        assert!(o.holds(&tick_first(30)).unwrap());
        assert!(!o.holds(&tick_first(40)).unwrap());
        let tick_then = clause(
            r#"{ "name": "x", "kind": "before", "first": { "event": "rout", "side": 1 }, "then": { "tick": 41 } }"#,
        );
        assert!(o.holds(&tick_then).unwrap());
        // A side that lost nobody has no first loss.
        assert_eq!(outcome(&[100, 100], &[100, 40]).first_loss(0), None);
        // An event the clause does not know is refused when read.
        assert!(
            serde_json::from_str::<Assertion>(
                r#"{ "name": "x", "kind": "before", "first": { "event": "charge", "side": 0 }, "then": { "tick": 1 } }"#
            )
            .is_err()
        );
    }

    /// T5-081: the table names, per side, the first rejection of the
    /// lowest seed that had one.
    #[test]
    fn rejection_lines_name_the_first_of_each_side() {
        let mut a = outcome(&[10, 10], &[5, 5]);
        a.seed = 3;
        let mut b = outcome(&[10, 10], &[5, 5]);
        b.seed = 4;
        b.first_rejections = vec![Rejection {
            side: 0,
            tick: 1,
            command: "AttackRegiment".into(),
            reason: "NotVisible(RegimentId(1))".into(),
            ai: false,
        }];
        let mut c = b.clone();
        c.seed = 5;
        c.first_rejections.push(Rejection {
            side: 1,
            tick: 77,
            command: "UseAbility".into(),
            reason: "Routing(RegimentId(1))".into(),
            ai: true,
        });
        assert!(rejection_lines(&[a.clone()]).is_empty());
        let lines = rejection_lines(&[a, b, c]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(
            lines[0].ends_with(
                "first rejected, side 0: tick 1, AttackRegiment: NotVisible(RegimentId(1)) (a scripted order; seed 4, 2 of 3 seeds)"
            ),
            "{}",
            lines[0]
        );
        assert!(
            lines[1].ends_with(
                "first rejected, side 1: tick 77, UseAbility: Routing(RegimentId(1)) (the AI's own order; seed 5, 1 of 3 seeds)"
            ),
            "{}",
            lines[1]
        );
    }

    #[test]
    fn evaluate_reports_fractions_and_skips_inactive_clauses() {
        let bands = Bands {
            seeds: 2,
            seed_base: 0,
            tick_limit: 100,
            mods: Vec::new(),
            pin_morale: Vec::new(),
            harness: Vec::new(),
            assertions: vec![
                Assertion {
                    name: "win".into(),
                    kind: AssertionKind::Winner { side: 0 },
                    min_fraction: 0.5,
                    max_fraction: 1.0,
                    active: true,
                },
                Assertion {
                    name: "rout".into(),
                    kind: AssertionKind::RoutedBeforeLoss {
                        side: 0,
                        loss_fraction: 0.5,
                    },
                    min_fraction: 1.0,
                    max_fraction: 1.0,
                    active: false,
                },
            ],
        };
        let outcomes = [
            outcome(&[100, 100], &[60, 40]),
            outcome(&[100, 100], &[40, 60]),
        ];
        let r = evaluate(&bands, &outcomes).unwrap();
        assert_eq!((r[0].held, r[0].status.as_str()), (1, "pass"));
        assert_eq!((r[1].held, r[1].status.as_str()), (0, "skip"));
    }

    #[test]
    fn mean_loss_matches_compares_means_within_a_tolerance() {
        let a = [
            outcome(&[100, 100], &[60, 40]),
            outcome(&[100, 100], &[60, 50]),
        ];
        let b = [outcome(&[100, 100], &[60, 45])];
        assert_eq!(mean_lost(&a, 1), 55.0);
        assert_eq!(mean_lost(&b, 1), 55.0);
        assert!(mean_loss_within(55.0, 55.0, 0.0));
        assert!(mean_loss_within(60.0, 55.0, 0.10));
        assert!(!mean_loss_within(61.0, 55.0, 0.10));
        assert!(mean_loss_within(0.0, 0.0, 0.10));
        assert!(!mean_loss_within(1.0, 0.0, 0.10));
        let bands = Bands {
            seeds: 1,
            seed_base: 0,
            tick_limit: 100,
            mods: Vec::new(),
            pin_morale: Vec::new(),
            harness: Vec::new(),
            assertions: vec![Assertion {
                name: "same".into(),
                kind: AssertionKind::MeanLossMatches {
                    side: 1,
                    reference: "other".into(),
                    tolerance: 0.1,
                },
                min_fraction: 1.0,
                max_fraction: 1.0,
                active: true,
            }],
        };
        let r = evaluate(&bands, &a).unwrap();
        assert_eq!(r[0].status, "pending");
    }

    #[test]
    fn band_block_parses_from_json5() {
        let text = r#"{ map_id: "rome:test_field", seed: 0, sides: [], commands: [],
          bands: { seeds: 3, seed_base: 10, tick_limit: 50, mods: ["../../mods/projectile_cap_zero"], assertions: [
            { name: "a", kind: "winner", side: 0, min_fraction: 0.9 },
            { name: "b", kind: "rout_within", side: 1, after: "contact", within_ticks: 600, active: false },
            { name: "c", kind: "mean_loss_matches", side: 1, reference: "volley_velites_vs_hastati", tolerance: 0.10 },
          ] } }"#;
        let json = parse_json5(text, FileId(0)).unwrap().to_json();
        let bands: Bands = serde_json::from_value(json["bands"].clone()).unwrap();
        assert_eq!(bands.assertions.len(), 3);
        assert!(!bands.assertions[1].active);
        assert_eq!(
            bands.mods,
            vec![PathBuf::from("../../mods/projectile_cap_zero")]
        );
        assert!(matches!(
            &bands.assertions[2].kind,
            AssertionKind::MeanLossMatches { side: 1, reference, .. } if reference == "volley_velites_vs_hastati"
        ));
        assert!(matches!(
            bands.assertions[0].kind,
            AssertionKind::Winner { side: 0 }
        ));
        // The scenario half ignores the `bands` key.
        let scenario: Scenario = serde_json::from_value(json).unwrap();
        assert_eq!(scenario.setup.seed, 0);
    }
}
