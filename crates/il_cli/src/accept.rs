//! `il_cli accept <game dir>` (T4-050, Agent Interface Spec §10,
//! REQ-AGT-041): what says that a game is complete. It reads the game's
//! `accept.json5` and runs every check of [`CHECKS`] in order, each to its
//! end whatever the others found, and writes `report.json` and `report.md`
//! with one row a check under `target/accept/<game id>/`.
//!
//! The checks are the engine's own: `validate` and `assets lint` as the
//! commands run them, the determinism, result and string checks of
//! [`crate::checks`] (which the workspace's tests run over the flagship),
//! the band harness, and the capture list drawn by `il_app shot --list`,
//! started as a process so that no GPU crate enters `il_cli`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use il_data::json5::{FileId, parse_json5};
use il_data::schema::KindTag;
use il_data::{ModSet, Registries};
use il_sim_battle::BattleWorld;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::bands::{BandOptions, registries_for, run_bands};
use crate::checks::{self, Entry};
use crate::codes;
use crate::output::{
    CliError, DiagnosticOut, ExitClass, Outcome, classify, display_path, file_fault, hash_text,
    mod_roots,
};

mod campaign;

/// The five checks of a campaign, as they stand in [`CHECKS`]: skipped,
/// each with the same note, for a game whose manifest names no campaign.
pub const CAMPAIGN_CHECKS: [&str; 5] = [
    "campaign_map",
    "campaign_determinism",
    "campaign_ai",
    "campaign_battle",
    "campaign_bands",
];

/// The checks in the order they run. `brief` runs only with
/// `--brief-manifest`; the five of a campaign (T5-073) are skipped for a
/// game whose manifest names none.
pub const CHECKS: [&str; 16] = [
    "validate",
    "assets",
    "scenarios",
    "determinism",
    "bands",
    "result",
    "strings",
    "captures",
    "app_scripts",
    "campaign_map",
    "campaign_determinism",
    "campaign_ai",
    "campaign_battle",
    "campaign_bands",
    "minimums",
    "brief",
];

/// `--quick`: the ticks a scenario is run for in the determinism and result
/// checks, and a band file's one seed.
pub const QUICK_TICKS: u32 = 200;
/// The result check runs a scenario to its end or this many ticks.
pub const RESULT_TICKS: u32 = 3_000;

pub(crate) const MANIFEST: &str = "accept.json5";
/// What the `build` line says: the application was built before the first
/// check that draws with it, and its time is not that check's (T5-088).
const BUILD_DONE: &str = "`cargo build -p il_app`: the application is as new as the sources";
const BUILD_FAILED: &str = "`cargo build -p il_app` failed: the check below says what follows";
const REPORT_VERSION: u32 = 1;

/// Options of `il_cli accept`.
#[derive(Clone, Debug)]
pub struct AcceptOptions {
    /// The game folder: `mod.json5`, `accept.json5`, the content.
    pub game: PathBuf,
    /// The between-edits run: scenarios for [`QUICK_TICKS`] ticks, one seed
    /// a band file with no clause evaluated, the first capture only.
    pub quick: bool,
    /// A brief's manifest of minimums the game's own must reach.
    pub brief_manifest: Option<PathBuf>,
    /// The manifests of the game's further briefs (T5-073: a game that
    /// was given a second brief is held to both), each as `brief_manifest`.
    pub more_briefs: Vec<PathBuf>,
    /// Where there is no graphics adapter the rows that draw (`captures`,
    /// `app_scripts`) are `skipped` with a note instead of failing the
    /// command with exit code 3.
    pub allow_no_adapter: bool,
    /// Run only these checks; the report is marked partial.
    pub only: Vec<String>,
    /// Leave these checks out; the report is marked partial.
    pub skip: Vec<String>,
    /// The report folder instead of `target/accept/<game id>`.
    pub out: Option<PathBuf>,
    /// The `il_app` to draw the captures and play the scripts with, instead
    /// of the one beside this program (built when it is not there).
    pub app: Option<PathBuf>,
    /// The `cargo` that builds the application when `app` names none,
    /// instead of the `CARGO` variable's or the one on the path (a test
    /// gives a stand-in of a known duration).
    pub cargo: Option<PathBuf>,
    /// `il_app shot`'s `--adapter`: `auto`, `gpu` or `software`.
    pub adapter: Option<String>,
    /// Files and seeds run side by side.
    pub jobs: usize,
    /// Extra environment of the `il_app` process (the tests hide the
    /// adapters with it).
    pub app_env: Vec<(String, String)>,
}

impl AcceptOptions {
    pub fn new(game: impl Into<PathBuf>) -> Self {
        Self {
            game: game.into(),
            quick: false,
            brief_manifest: None,
            more_briefs: Vec::new(),
            allow_no_adapter: false,
            only: Vec::new(),
            skip: Vec::new(),
            out: None,
            app: None,
            cargo: None,
            adapter: None,
            jobs: std::thread::available_parallelism().map_or(1, usize::from),
            app_env: Vec::new(),
        }
    }
}

/// `accept.json5` (`docs/schemas/accept.schema.json`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    #[serde(default)]
    pub mods: Vec<String>,
    /// The minimums files of the briefs the game has taken up beside its
    /// first (T5-075), relative to the game folder: it is held to each
    /// as if `--brief-manifest` named it.
    #[serde(default)]
    pub briefs: Vec<String>,
    /// `None` is the default `["scenarios"]`, which may be absent; a path
    /// the file writes itself must exist.
    pub scenarios: Option<Vec<String>>,
    /// `None` is the default `["scenarios/bands"]`.
    pub bands: Option<Vec<String>>,
    #[serde(default = "default_band_seeds")]
    pub band_seeds: u32,
    /// `None` is the default `shots.json5`.
    pub shots: Option<String>,
    /// `None` is the default `app_scripts`, which may be absent.
    pub app_scripts: Option<String>,
    /// The campaign maps the campaign checks play (T5-073), by Content
    /// ID; `None` or empty is a game with no campaign.
    pub campaigns: Option<Vec<String>>,
    /// `None` is the default `["campaign_bands"]`, which may be absent.
    pub campaign_bands: Option<Vec<String>>,
    /// The turns the engine plays alone in `campaign_determinism` and
    /// `campaign_ai`.
    #[serde(default = "default_campaign_turns")]
    pub campaign_turns: u32,
    #[serde(default)]
    pub minimums: Minimums,
}

fn default_band_seeds() -> u32 {
    50
}

fn default_campaign_turns() -> u32 {
    50
}

/// The `minimums` of a manifest: what a game must contain at least.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Minimums {
    pub factions: Option<u32>,
    pub units: Option<u32>,
    pub formations: Option<u32>,
    pub abilities: Option<u32>,
    pub maps: Option<u32>,
    pub scenarios: Option<u32>,
    pub bands: Option<u32>,
    pub shots: Option<u32>,
    pub provinces: Option<u32>,
    pub technologies: Option<u32>,
    pub buildings: Option<u32>,
    pub music_tracks: Option<u32>,
    pub campaign_bands: Option<u32>,
    #[serde(default)]
    pub ability_effects: Vec<String>,
    /// Building effect kinds one of the game's buildings must have
    /// (T5-075: a brief may ask for an effect the engine has yet to gain).
    #[serde(default)]
    pub building_effects: Vec<String>,
}

impl Minimums {
    /// The counted minimums by name, in the schema's order.
    pub fn counts(&self) -> [(&'static str, Option<u32>); 8] {
        [
            ("factions", self.factions),
            ("units", self.units),
            ("formations", self.formations),
            ("abilities", self.abilities),
            ("maps", self.maps),
            ("scenarios", self.scenarios),
            ("bands", self.bands),
            ("shots", self.shots),
        ]
    }

    /// The counted minimums of a campaign (T5-073), in the schema's order.
    pub fn campaign_counts(&self) -> [(&'static str, Option<u32>); 5] {
        [
            ("provinces", self.provinces),
            ("technologies", self.technologies),
            ("buildings", self.buildings),
            ("music_tracks", self.music_tracks),
            ("campaign_bands", self.campaign_bands),
        ]
    }

    /// Every counted minimum by name.
    fn every_count(&self) -> Vec<(&'static str, Option<u32>)> {
        self.counts()
            .into_iter()
            .chain(self.campaign_counts())
            .collect()
    }
}

fn parse_file(path: &Path) -> anyhow::Result<Value> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let value = parse_json5(&text, FileId(0)).map_err(|e| {
        anyhow::Error::from(
            CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                .at(e.span.line, e.span.col)
                .file(path),
        )
    })?;
    Ok(value.to_json())
}

/// The briefs a game's manifest says it has taken up (`briefs`), as paths:
/// each joined to the game folder, its `..` steps folded so that a report
/// names `docs/briefs/x.accept.json5` and not a way through the game.
pub fn taken_up(game: &Path, manifest: &Manifest) -> Vec<PathBuf> {
    manifest
        .briefs
        .iter()
        .map(|rel| {
            let mut path = game.to_path_buf();
            for part in rel.split('/') {
                match part {
                    "" | "." => {}
                    ".." => {
                        if !path.pop() {
                            path.push("..");
                        }
                    }
                    part => path.push(part),
                }
            }
            path
        })
        .collect()
}

/// Reads a manifest and checks it against its schema: a fault in it is the
/// game's (exit code 1), naming the file.
pub fn load_manifest(path: &Path) -> anyhow::Result<Manifest> {
    let value = parse_file(path)?;
    let schema = crate::schemas::text("accept.schema.json").unwrap_or("{}");
    let problems = il_data::schema::validate_free(schema, &value);
    if !problems.is_empty() {
        return Err(file_fault(
            il_data::codes::INVALID_VALUE,
            path,
            format!("{}: {}", path.display(), problems.join("; ")),
        ));
    }
    serde_json::from_value(value).map_err(|e| {
        file_fault(
            il_data::codes::INVALID_VALUE,
            path,
            format!("{}: {e}", path.display()),
        )
    })
}

/// One row of the report.
#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub id: &'static str,
    /// `pass`, `fail` or `skipped`.
    pub status: &'static str,
    /// What the check found, in a line.
    pub summary: String,
    pub counts: BTreeMap<String, u64>,
    /// The file or folder that holds the check's detail.
    pub evidence: Option<String>,
    /// Why a row is `skipped`, or what a quick run left out.
    pub note: Option<String>,
    pub diagnostics: Vec<DiagnosticOut>,
}

/// What a check hands back before its detail is written.
struct Done {
    status: &'static str,
    summary: String,
    counts: BTreeMap<String, u64>,
    /// Written as `<check>.json` unless `Null`.
    detail: Value,
    /// An evidence path of the check's own, instead of the detail file.
    evidence: Option<PathBuf>,
    note: Option<String>,
    diagnostics: Vec<DiagnosticOut>,
    /// The capture check found no adapter.
    no_adapter: bool,
}

impl Done {
    fn new(failed: bool, summary: impl Into<String>) -> Self {
        Self {
            status: if failed { "fail" } else { "pass" },
            summary: summary.into(),
            counts: BTreeMap::new(),
            detail: Value::Null,
            evidence: None,
            note: None,
            diagnostics: Vec::new(),
            no_adapter: false,
        }
    }

    fn skipped(note: impl Into<String>) -> Self {
        let note = note.into();
        Self {
            status: "skipped",
            note: Some(note.clone()),
            ..Self::new(false, note)
        }
    }

    /// A check that could not run: the error's own diagnostics, each naming
    /// `file` when it names none.
    fn stopped(err: &anyhow::Error, file: &Path) -> Self {
        let diagnostics = diagnostics_of(err, file);
        let first = diagnostics
            .first()
            .map_or_else(|| format!("{err:#}"), |d| d.message.clone());
        Self {
            diagnostics,
            ..Self::new(true, format!("did not run: {}", one_line(&first)))
        }
    }

    fn count(mut self, name: &str, n: usize) -> Self {
        self.counts.insert(name.to_string(), n as u64);
        self
    }
}

fn one_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    if line.chars().count() > 160 {
        let cut: String = line.chars().take(157).collect();
        format!("{cut}...")
    } else {
        line.to_string()
    }
}

fn diagnostics_of(err: &anyhow::Error, file: &Path) -> Vec<DiagnosticOut> {
    let mut found = classify(err, &[file.to_path_buf()]).diagnostics;
    for d in &mut found {
        if d.file.is_none() {
            d.file = Some(display_path(file));
        }
    }
    found
}

/// `1 scenario`, `2 scenarios`.
fn count_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn errors(found: &[DiagnosticOut]) -> usize {
    found.iter().filter(|d| d.severity == "error").count()
}

/// Runs `f` over `items` on `jobs` threads; the results in the items' order.
fn pool<T: Sync, R: Send>(items: &[T], jobs: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, items.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    results.lock().expect("no poisoned check").push((i, r));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("no poisoned check");
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// The `*.json5` files of a folder (one level, sorted), or the file itself.
fn json5_files(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json5"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// The scenario and band files of a game folder, as its `accept.json5`
/// names them, or the default folders without one (T5-084): what
/// `il_cli validate` reads its scenario warnings from. A manifest that
/// does not read counts as absent here; `accept` is where it is judged.
pub fn scenario_files(game: &Path) -> Vec<PathBuf> {
    let manifest_path = game.join(MANIFEST);
    let manifest = load_manifest(&manifest_path)
        .ok()
        .or_else(|| serde_json::from_str::<Manifest>("{}").ok());
    let Some(manifest) = manifest else {
        return Vec::new();
    };
    let found = files(game, &manifest, &manifest_path);
    let mut all = found.scenarios;
    all.extend(found.bands);
    all.sort();
    all.dedup();
    all
}

/// The files a manifest's lists name.
struct Files {
    scenarios: Vec<PathBuf>,
    /// The band folders (or single files) that exist, as `bands` runs them.
    band_roots: Vec<PathBuf>,
    bands: Vec<PathBuf>,
    /// The capture list, when there is one.
    shots: Option<PathBuf>,
    /// Paths the manifest writes that do not exist.
    missing: Vec<DiagnosticOut>,
    /// The same for the capture list.
    shots_missing: Option<DiagnosticOut>,
    /// The application scripts, in name order.
    app_scripts: Vec<PathBuf>,
    /// The scripts' folder when the manifest names one that does not exist.
    app_scripts_missing: Option<DiagnosticOut>,
    /// The campaign band folders (or single files) that exist.
    campaign_band_roots: Vec<PathBuf>,
    campaign_bands: Vec<PathBuf>,
    /// Paths `campaign_bands` writes that do not exist.
    campaign_bands_missing: Vec<DiagnosticOut>,
}

fn files(game: &Path, manifest: &Manifest, manifest_path: &Path) -> Files {
    let not_there = |what: &str, rel: &str| {
        DiagnosticOut::error(
            codes::NOT_FOUND,
            format!(
                "{MANIFEST} names {rel} under `{what}`, and {} does not exist",
                display_path(&game.join(rel))
            ),
        )
        .file(manifest_path)
    };
    let mut found = Files {
        scenarios: Vec::new(),
        band_roots: Vec::new(),
        bands: Vec::new(),
        shots: None,
        missing: Vec::new(),
        shots_missing: None,
        app_scripts: Vec::new(),
        app_scripts_missing: None,
        campaign_band_roots: Vec::new(),
        campaign_bands: Vec::new(),
        campaign_bands_missing: Vec::new(),
    };
    let default_scenarios = vec!["scenarios".to_string()];
    for rel in manifest.scenarios.as_ref().unwrap_or(&default_scenarios) {
        let path = game.join(rel);
        if path.exists() {
            found.scenarios.extend(json5_files(&path));
        } else if manifest.scenarios.is_some() {
            found.missing.push(not_there("scenarios", rel));
        }
    }
    let default_bands = vec!["scenarios/bands".to_string()];
    for rel in manifest.bands.as_ref().unwrap_or(&default_bands) {
        let path = game.join(rel);
        if path.exists() {
            let inside = json5_files(&path);
            if !inside.is_empty() {
                found.band_roots.push(path);
                found.bands.extend(inside);
            }
        } else if manifest.bands.is_some() {
            found.missing.push(not_there("bands", rel));
        }
    }
    let rel = manifest.shots.as_deref().unwrap_or("shots.json5");
    let path = game.join(rel);
    if path.is_file() {
        found.shots = Some(path);
    } else if manifest.shots.is_some() {
        found.shots_missing = Some(not_there("shots", rel));
    }
    let rel = manifest.app_scripts.as_deref().unwrap_or("app_scripts");
    let path = game.join(rel);
    if path.is_dir() {
        // The folder's own files: a script is not looked for deeper.
        found.app_scripts = std::fs::read_dir(&path)
            .map(|all| {
                all.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "json5"))
                    .collect()
            })
            .unwrap_or_default();
        found.app_scripts.sort();
    } else if manifest.app_scripts.is_some() {
        found.app_scripts_missing = Some(not_there("app_scripts", rel));
    }
    let default_campaign_bands = vec!["campaign_bands".to_string()];
    for rel in manifest
        .campaign_bands
        .as_ref()
        .unwrap_or(&default_campaign_bands)
    {
        let path = game.join(rel);
        if path.exists() {
            let inside = json5_files(&path);
            if !inside.is_empty() {
                found.campaign_band_roots.push(path);
                found.campaign_bands.extend(inside);
            }
        } else if manifest.campaign_bands.is_some() {
            found
                .campaign_bands_missing
                .push(not_there("campaign_bands", rel));
        }
    }
    found
}

/// The names of a capture list's entries.
fn shot_names(list: &Path) -> anyhow::Result<Vec<String>> {
    let value = parse_file(list)?;
    Ok(value
        .get("shots")
        .and_then(Value::as_array)
        .map(|shots| {
            shots
                .iter()
                .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

/// Everything the checks share.
struct Run<'a> {
    opts: &'a AcceptOptions,
    manifest: &'a Manifest,
    manifest_path: PathBuf,
    /// The game and the manifest's mods, in load order.
    roots: Vec<PathBuf>,
    out_dir: PathBuf,
    files: Files,
    /// The loaded content; `None` when it does not load, which `validate`
    /// reports and the checks that need it are skipped for.
    regs: Option<Arc<Registries>>,
    /// The files `scenarios` found usable, each with the content it runs
    /// with (a band file may add mods).
    corpus: Vec<(Entry, Arc<Registries>)>,
    /// The application, found once for the run by the first check that
    /// draws with it ([`Run::app`]).
    app: RefCell<Option<PathBuf>>,
    /// How long the application's build took and whether it succeeded,
    /// until the run's loop has printed it on a line of its own and taken
    /// it off the check's time (T5-088).
    build: Cell<Option<(Duration, bool)>>,
}

impl Run<'_> {
    fn game(&self) -> &Path {
        &self.opts.game
    }

    fn mods(&self) -> &[PathBuf] {
        &self.roots[1..]
    }

    /// The application that draws the captures and plays the scripts. The
    /// first check that asks has it built ([`find_app`]); the time of that
    /// build is kept apart, since it says nothing about the check.
    fn app(&self) -> anyhow::Result<PathBuf> {
        if let Some(app) = self.app.borrow().as_ref() {
            return Ok(app.clone());
        }
        let app = find_app(self.opts, &self.build)?;
        *self.app.borrow_mut() = Some(app.clone());
        Ok(app)
    }
}

const NEEDS_CONTENT: &str = "the content does not load: see `validate`";

fn check_validate(run: &Run<'_>) -> Done {
    let opts = crate::validate::ValidateOptions {
        roots: run.roots.clone(),
        deny_warnings: true,
        verbose: false,
    };
    let mut text = Vec::new();
    let report = match crate::validate::validate(&opts, &mut text) {
        Ok(report) => report,
        Err(e) => return Done::stopped(&e, run.game()),
    };
    let mods = mod_roots(&opts.roots);
    let mut diagnostics: Vec<DiagnosticOut> = report
        .mod_warnings
        .iter()
        .map(|w| DiagnosticOut::warning(w.code, w.text.clone()))
        .collect();
    let mut sorted: Vec<&il_data::Diagnostic> = report.diagnostics.0.iter().collect();
    sorted.sort_by_key(|d| d.is_error());
    diagnostics.extend(
        sorted
            .into_iter()
            .map(|d| DiagnosticOut::from_data(d, &mods)),
    );
    let ok = report.ok(true);
    if !ok && report.errors == 0 {
        diagnostics.push(DiagnosticOut::error(
            codes::WARNINGS_DENIED,
            format!("{} warnings, with warnings denied", report.warnings),
        ));
    }
    let mut done = Done::new(
        !ok,
        format!("{} errors, {} warnings", report.errors, report.warnings),
    )
    .count("errors", report.errors)
    .count("warnings", report.warnings);
    done.detail = json!({
        "roots": run.roots.iter().map(|r| display_path(r)).collect::<Vec<_>>(),
        "mods": report.mods,
        "errors": report.errors,
        "warnings": report.warnings,
        "content_hash": report.content_hash.map(hash_text),
        "counts": report.counts,
    });
    done.diagnostics = diagnostics;
    done
}

fn check_assets(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    let opts = crate::assets::LintOptions {
        game: run.game().to_path_buf(),
        mods: run.mods().to_vec(),
        deny_warnings: true,
    };
    let mut text = Vec::new();
    let outcome = match crate::assets::lint(&opts, &mut text) {
        Ok(outcome) => outcome,
        Err(e) => return Done::stopped(&e, run.game()),
    };
    let number = |name: &str| {
        outcome
            .data
            .get(name)
            .and_then(Value::as_u64)
            .unwrap_or_default() as usize
    };
    let length = |name: &str| {
        outcome
            .data
            .get(name)
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let mut done = Done::new(
        outcome.class != ExitClass::Ok,
        format!(
            "{} sprite sets, {} samples: {} errors, {} warnings, {} waived",
            length("sprite_sets"),
            length("samples"),
            number("errors"),
            number("warnings"),
            number("waived")
        ),
    )
    .count("sprite_sets", length("sprite_sets"))
    .count("samples", length("samples"))
    .count("errors", number("errors"))
    .count("warnings", number("warnings"))
    .count("waived", number("waived"));
    done.diagnostics = outcome
        .diagnostics
        .into_iter()
        .filter(|d| d.severity != "note")
        .collect();
    done.detail = outcome.data;
    done
}

/// A scenario file as the corpus takes it: the schema, the parse, and a
/// battle set up from it with the content it names.
fn usable(
    path: &Path,
    band: bool,
    run: &Run<'_>,
    regs: &Arc<Registries>,
) -> anyhow::Result<(Entry, Arc<Registries>)> {
    // A band file that names its scenario is checked as the whole battle.
    let value = crate::resolve_scenario_reference(parse_file(path)?, path)?;
    let schema = crate::schemas::text("scenario.schema.json").unwrap_or("{}");
    let problems = il_data::schema::validate_free(schema, &value);
    if !problems.is_empty() {
        return Err(file_fault(
            il_data::codes::INVALID_VALUE,
            path,
            format!("{}: {}", display_path(path), problems.join("; ")),
        ));
    }
    let entry = if band {
        Entry::band(path)?
    } else {
        Entry::plain(path)?
    };
    let regs = registries_for(
        regs,
        run.game(),
        run.mods(),
        &entry.mods,
        path,
        "bands.mods",
    )?;
    BattleWorld::new(&entry.scenario.setup, regs.clone()).with_context(|| display_path(path))?;
    Ok((entry, regs))
}

fn check_scenarios(run: &mut Run<'_>) -> Done {
    let Some(regs) = run.regs.clone() else {
        return Done::skipped(NEEDS_CONTENT);
    };
    let mut diagnostics = run.files.missing.clone();
    let mut rows = Vec::new();
    let mut corpus = Vec::new();
    let all = run
        .files
        .scenarios
        .iter()
        .map(|p| (p, false))
        .chain(run.files.bands.iter().map(|p| (p, true)));
    for (path, band) in all {
        match usable(path, band, run, &regs) {
            Ok(entry) => {
                rows.push(json!({ "file": display_path(path), "band": band, "usable": true }));
                corpus.push(entry);
            }
            Err(e) => {
                rows.push(json!({ "file": display_path(path), "band": band, "usable": false }));
                diagnostics.extend(diagnostics_of(&e, path));
            }
        }
    }
    let unusable = rows.len() - corpus.len();
    run.corpus = corpus;
    let mut done = Done::new(
        !diagnostics.is_empty(),
        format!(
            "{}, {}: {} unusable{}",
            count_of(run.files.scenarios.len(), "scenario"),
            count_of(run.files.bands.len(), "band file"),
            unusable,
            if run.files.missing.is_empty() {
                String::new()
            } else {
                format!(", {} missing", count_of(run.files.missing.len(), "path"))
            }
        ),
    )
    .count("scenarios", run.files.scenarios.len())
    .count("bands", run.files.bands.len())
    .count("unusable", unusable);
    done.detail = json!({ "files": rows });
    done.diagnostics = diagnostics;
    done
}

fn check_determinism(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    let cap = run.opts.quick.then_some(QUICK_TICKS);
    let results = pool(&run.corpus, run.opts.jobs, |(entry, regs)| {
        checks::determinism(entry, regs, cap)
    });
    let mut diagnostics = Vec::new();
    let mut rows = Vec::new();
    let mut ticks = 0u64;
    for ((entry, _), result) in run.corpus.iter().zip(results) {
        match result {
            Ok(d) => {
                ticks += u64::from(d.ticks);
                rows.push(json!({
                    "file": display_path(&entry.path),
                    "ticks": d.ticks,
                    "snapshot_at": d.snapshot_at,
                    "hash": d.hash.to_string(),
                    "rejected": d.rejected,
                    "equal": true,
                }));
            }
            Err(e) => {
                rows.push(json!({ "file": display_path(&entry.path), "equal": false }));
                diagnostics.extend(diagnostics_of(&e, &entry.path));
            }
        }
    }
    let failed = rows.iter().filter(|r| r["equal"] == false).count();
    let mut done = Done::new(
        failed > 0,
        if failed == 0 {
            format!(
                "{}, each twice at 1 thread, at {} threads and through a restore: equal",
                count_of(rows.len(), "file"),
                checks::THREADS
            )
        } else {
            format!("{failed} of {} files do not reproduce", rows.len())
        },
    )
    .count("files", rows.len())
    .count("failed", failed);
    done.counts.insert("ticks".to_string(), ticks);
    if run.opts.quick {
        done.note = Some(format!("quick: at most {QUICK_TICKS} ticks a file"));
    }
    done.detail = json!({ "threads": checks::THREADS, "files": rows });
    done.diagnostics = diagnostics;
    done
}

fn check_bands(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    let quick = run.opts.quick;
    let seeds = if quick { 1 } else { run.manifest.band_seeds };
    let mut text = Vec::new();
    let mut diagnostics = Vec::new();
    let mut folders = Vec::new();
    let (mut files, mut passed, mut failed, mut skipped) = (0usize, 0u32, 0u32, 0u32);
    for root in &run.files.band_roots {
        let opts = BandOptions {
            dir: root.clone(),
            seeds: Some(seeds),
            max_ticks: quick.then_some(QUICK_TICKS),
            jobs: run.opts.jobs,
            report: None,
            content_root: run.game().to_path_buf(),
            mods: run.mods().to_vec(),
        };
        match run_bands(&opts, &mut text) {
            Ok(report) => {
                files += report.files.len();
                if !quick {
                    passed += report.passed;
                    failed += report.failed;
                    skipped += report.skipped;
                    for file in &report.files {
                        let path = if root.is_file() {
                            root.clone()
                        } else {
                            root.join(&file.file)
                        };
                        for a in file.assertions.iter().filter(|a| a.status == "FAIL") {
                            let held = if a.detail.is_empty() {
                                format!("held in {} of {} seeds", a.held, a.seeds)
                            } else {
                                format!("measured {}", a.detail)
                            };
                            diagnostics.push(
                                DiagnosticOut::error(
                                    codes::BAND_NOT_HELD,
                                    format!(
                                        "{}: {}: {held}, needs {}",
                                        file.file,
                                        a.name,
                                        crate::bands::need(a)
                                    ),
                                )
                                .file(&path),
                            );
                        }
                    }
                }
                folders.push(json!({
                    "folder": display_path(root),
                    "report": serde_json::to_value(&report).unwrap_or(Value::Null),
                }));
            }
            Err(e) => diagnostics.extend(diagnostics_of(&e, root)),
        }
    }
    let table = run.out_dir.join("bands.txt");
    let _ = std::fs::write(&table, &text);
    let mut done = Done::new(
        !diagnostics.is_empty(),
        if quick {
            format!(
                "{} ran one seed for {QUICK_TICKS} ticks",
                count_of(files, "band file")
            )
        } else {
            format!(
                "{} over {}: {} held, {failed} did not, {skipped} inactive",
                count_of(files, "band file"),
                count_of(seeds as usize, "seed"),
                count_of(passed as usize, "assertion")
            )
        },
    )
    .count("files", files)
    .count("seeds", seeds as usize);
    if quick {
        done.note = Some("quick: no assertion is evaluated".to_string());
    } else {
        done = done
            .count("held", passed as usize)
            .count("not_held", failed as usize)
            .count("inactive", skipped as usize);
    }
    done.detail = json!({
        "quick": quick,
        "seeds": seeds,
        "table": display_path(&table),
        "folders": folders,
    });
    done.diagnostics = diagnostics;
    done
}

fn check_result(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    let cap = if run.opts.quick {
        QUICK_TICKS
    } else {
        RESULT_TICKS
    };
    let results = pool(&run.corpus, run.opts.jobs, |(entry, regs)| {
        checks::result(&entry.path, &entry.scenario, regs, cap)
    });
    let mut diagnostics = Vec::new();
    let mut rows = Vec::new();
    for ((entry, _), result) in run.corpus.iter().zip(results) {
        match result {
            Ok(r) => rows.push(json!({
                "file": display_path(&entry.path),
                "ticks": r.ticks,
                "ended": r.ended,
                "winner": r.winner,
                "killed": r.killed,
                "fled": r.fled,
                "reconciles": true,
            })),
            Err(e) => {
                rows.push(json!({ "file": display_path(&entry.path), "reconciles": false }));
                diagnostics.extend(diagnostics_of(&e, &entry.path));
            }
        }
    }
    let failed = rows.iter().filter(|r| r["reconciles"] == false).count();
    let mut done = Done::new(
        failed > 0,
        if failed == 0 {
            format!(
                "{} reconciled with the setup (to the end or {cap} ticks)",
                count_of(rows.len(), "result")
            )
        } else {
            format!("{failed} of {} results do not reconcile", rows.len())
        },
    )
    .count("files", rows.len())
    .count("failed", failed);
    if run.opts.quick {
        done.note = Some(format!("quick: at most {QUICK_TICKS} ticks a file"));
    }
    done.detail = json!({ "max_ticks": cap, "files": rows });
    done.diagnostics = diagnostics;
    done
}

fn mod_set(run: &Run<'_>, roots: &[PathBuf]) -> anyhow::Result<ModSet> {
    il_data::discover_set(roots).map_err(|d| {
        crate::output::ContentError {
            content_root: run.game().to_path_buf(),
            roots: roots.to_vec(),
            diagnostics: d,
        }
        .into()
    })
}

fn check_strings(run: &Run<'_>) -> Done {
    let Some(regs) = &run.regs else {
        return Done::skipped(NEEDS_CONTENT);
    };
    let found = mod_set(run, &run.roots).and_then(|set| {
        Ok((
            checks::missing_strings(regs, &set)?,
            checks::string_count(&set)?,
        ))
    });
    let (mut missing, (content, engine)) = match found {
        Ok(found) => found,
        Err(e) => return Done::stopped(&e, run.game()),
    };
    // The scenario and band files name keys too (a general's name). A file
    // that does not parse is the `scenarios` check's to report.
    let mut in_scenarios = BTreeSet::new();
    for path in run.files.scenarios.iter().chain(&run.files.bands) {
        let Ok(value) = parse_file(path) else {
            continue;
        };
        for (field, key) in checks::keys_of(&value) {
            if in_scenarios.insert(key.clone())
                && !regs.locale.has(&key)
                && !missing.iter().any(|m| m.key == key)
            {
                missing.push(checks::KeyUse {
                    key,
                    used_by: format!("{} {field}", display_path(path)),
                });
            }
        }
    }
    let locale = run.game().join("locale/en.json5");
    let mut done = Done::new(
        !missing.is_empty(),
        format!(
            "{content} keys named by the content, {} by the scenarios, {engine} of the engine's UI: {} missing",
            in_scenarios.len(),
            missing.len()
        ),
    )
    .count("content_keys", content)
    .count("scenario_keys", in_scenarios.len())
    .count("engine_keys", engine)
    .count("missing", missing.len());
    done.diagnostics = missing
        .iter()
        .map(|m| {
            DiagnosticOut::error(
                codes::MISSING_STRING,
                if m.used_by == "engine" {
                    format!("no string for `{}`, a key of the engine's own UI", m.key)
                } else {
                    format!("no string for `{}` (named by {})", m.key, m.used_by)
                },
            )
            .file(&locale)
        })
        .collect();
    done.detail = json!({
        "locale": display_path(&locale),
        "content_keys": content,
        "scenario_keys": in_scenarios.len(),
        "engine_keys": engine,
        "missing": missing.iter().map(|m| json!({ "key": m.key, "used_by": m.used_by })).collect::<Vec<_>>(),
    });
    done
}

/// `il_app` beside this program, or one level up (a test binary lives in
/// `deps/`).
fn app_beside() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = format!("il_app{}", std::env::consts::EXE_SUFFIX);
    let dir = exe.parent()?;
    [Some(dir), dir.parent()]
        .into_iter()
        .flatten()
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

/// The application that draws the captures: `--app`, else the one beside
/// this program after `cargo build -p il_app` in this program's profile.
///
/// The build comes first even when an `il_app` is already there (T4-072):
/// the one beside the tool may be older than the sources, and an old
/// application gives a verdict about another engine. With nothing changed
/// the build is a second's work. Only where `cargo` cannot be started at
/// all (a tool unpacked without its sources) is the one beside it trusted.
///
/// When `cargo build` ran, `build` receives how long it took and whether it
/// succeeded.
fn find_app(
    opts: &AcceptOptions,
    build_time: &Cell<Option<(Duration, bool)>>,
) -> anyhow::Result<PathBuf> {
    if let Some(app) = &opts.app {
        if app.is_file() {
            return Ok(app.clone());
        }
        return Err(CliError::new(
            ExitClass::Stopped,
            codes::NOT_FOUND,
            format!("--app {}: no such file", app.display()),
        )
        .file(app)
        .into());
    }
    let release = std::env::current_exe().ok().is_some_and(|exe| {
        exe.parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d == "release")
    });
    let cargo = opts.cargo.clone().unwrap_or_else(|| {
        std::env::var_os("CARGO")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cargo"))
    });
    // The wall clock, for the `build` line only.
    #[allow(clippy::disallowed_methods)]
    let started = Instant::now();
    let mut build = Command::new(cargo);
    build.args(["build", "-q", "-p", "il_app"]);
    if release {
        build.arg("--release");
    }
    // The build's words go to standard error: standard output may be the
    // one envelope of `--json`.
    let status = match build.stdin(Stdio::null()).stdout(Stdio::null()).status() {
        Ok(status) => status,
        Err(e) => {
            return app_beside().ok_or_else(|| {
                anyhow::anyhow!(
                    "starting `cargo build -p il_app` for the captures: {e} (give --app <il_app> to name a built one)"
                )
            });
        }
    };
    build_time.set(Some((started.elapsed(), status.success())));
    anyhow::ensure!(
        status.success(),
        "`cargo build -p il_app` failed, so the captures cannot be drawn (give --app <il_app> to name a built one)"
    );
    app_beside().ok_or_else(|| {
        anyhow::anyhow!(
            "il_app was built but is not beside il_cli (give --app <il_app> to name it)"
        )
    })
}

/// A diagnostic of another tool's envelope.
fn diagnostic_from(value: &Value) -> DiagnosticOut {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_string);
    let number = |name: &str| value.get(name).and_then(Value::as_u64).map(|n| n as u32);
    DiagnosticOut {
        code: text("code").unwrap_or_else(|| codes::FAILED.as_str().to_string()),
        severity: match value.get("severity").and_then(Value::as_str) {
            Some("warning") => "warning",
            Some("note") => "note",
            _ => "error",
        },
        file: text("file"),
        line: number("line"),
        column: number("column"),
        field: text("field"),
        message: text("message").unwrap_or_default(),
        expected: text("expected"),
        hint: text("hint"),
    }
}

fn check_captures(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    if let Some(missing) = &run.files.shots_missing {
        let mut done = Done::new(true, "the capture list does not exist");
        done.diagnostics = vec![missing.clone()];
        return done;
    }
    let Some(list) = &run.files.shots else {
        return Done::new(false, "no capture list (shots.json5): nothing to draw")
            .count("shots", 0);
    };
    let names = match shot_names(list) {
        Ok(names) => names,
        Err(e) => return Done::stopped(&e, list),
    };
    let app = match run.app() {
        Ok(app) => app,
        Err(e) => return Done::stopped(&e, list),
    };
    let shots_dir = run.out_dir.join("shots");
    // Pictures of an earlier run must not stand in for this one's.
    let _ = std::fs::remove_dir_all(&shots_dir);
    let mut command = Command::new(&app);
    command
        .arg("shot")
        .arg("--list")
        .arg(list)
        .arg("--out")
        .arg(&shots_dir)
        .arg("--content-root")
        .arg(run.game())
        .arg("--json");
    for m in run.mods() {
        command.arg("--mod").arg(m);
    }
    if let Some(adapter) = &run.opts.adapter {
        command.arg("--adapter").arg(adapter);
    }
    let asked = if run.opts.quick {
        if let Some(first) = names.first() {
            command.arg("--only").arg(first);
        }
        names.len().min(1)
    } else {
        names.len()
    };
    for (name, value) in &run.opts.app_env {
        command.env(name, value);
    }
    let output = match command.stdin(Stdio::null()).stderr(Stdio::null()).output() {
        Ok(output) => output,
        Err(e) => {
            let e = anyhow::Error::from(e).context(format!("starting {}", app.display()));
            return Done::stopped(&e, &app);
        }
    };
    let code = output.status.code().unwrap_or(2);
    let envelope: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    let diagnostics: Vec<DiagnosticOut> = envelope
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|all| all.iter().map(diagnostic_from).collect())
        .unwrap_or_default();
    let drawn = envelope
        .pointer("/data/shots")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let adapter = envelope
        .pointer("/data/adapter/kind")
        .and_then(Value::as_str)
        .unwrap_or("none")
        .to_string();
    let mut done = if code == i32::from(ExitClass::CapabilityMissing.code()) {
        if run.opts.allow_no_adapter {
            Done::skipped("no graphics adapter on this machine (--allow-no-adapter)")
        } else {
            let mut done = Done::new(true, "no graphics adapter on this machine");
            done.no_adapter = true;
            done.diagnostics = diagnostics;
            done
        }
    } else if envelope.is_null() {
        let mut done = Done::new(
            true,
            format!("il_app exited {code} without the envelope of --json"),
        );
        done.diagnostics = vec![
            DiagnosticOut::error(
                codes::FAILED,
                format!(
                    "{} shot --list {} exited {code} and printed no envelope",
                    display_path(&app),
                    display_path(list)
                ),
            )
            .file(list),
        ];
        done
    } else {
        let failed = code != 0 || errors(&diagnostics) > 0;
        let mut done = Done::new(
            failed,
            format!(
                "{drawn} of {} drawn on the {adapter} adapter, {} failed",
                count_of(asked, "capture"),
                count_of(errors(&diagnostics), "check")
            ),
        );
        done.diagnostics = diagnostics;
        done
    };
    done = done
        .count("shots", names.len())
        .count("asked", asked)
        .count("drawn", drawn);
    if run.opts.quick && done.status != "skipped" && names.len() > 1 {
        done.note = Some(format!("quick: the first capture of {} only", names.len()));
    }
    done.detail = json!({
        "list": display_path(list),
        "app": display_path(&app),
        "exit_code": code,
        "envelope": envelope,
    });
    // The pictures when there are any; else the detail, which holds what
    // the application answered.
    if shots_dir.is_dir() {
        done.evidence = Some(shots_dir);
    }
    done
}

/// The game played through its own UI: every script of `app_scripts/` run
/// by the application with no window, from the main menu, on the fixed
/// clock (Agent Interface Spec §7.2). A script passes when every step does.
fn check_app_scripts(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    if let Some(missing) = &run.files.app_scripts_missing {
        let mut done = Done::new(true, "the scripts' folder does not exist");
        done.diagnostics = vec![missing.clone()];
        return done;
    }
    let scripts = &run.files.app_scripts;
    if scripts.is_empty() {
        return Done::new(
            false,
            "no application script (app_scripts/): nothing to play",
        )
        .count("scripts", 0);
    }
    let app = match run.app() {
        Ok(app) => app,
        Err(e) => return Done::stopped(&e, &scripts[0]),
    };
    let out_dir = run.out_dir.join("app_scripts");
    // What an earlier run left must not stand in for this one's.
    let _ = std::fs::remove_dir_all(&out_dir);
    let asked = if run.opts.quick {
        &scripts[..1]
    } else {
        &scripts[..]
    };
    let mut passed = 0;
    let mut steps = 0;
    let mut no_adapter = false;
    let mut diagnostics = Vec::new();
    let mut detail = Vec::new();
    for script in asked {
        let stem = script
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut command = Command::new(&app);
        command
            .arg("--content-root")
            .arg(run.game())
            .arg("--script")
            .arg(script)
            .arg("--out")
            .arg(out_dir.join(&stem))
            .arg("--offscreen")
            .arg("--json");
        for m in run.mods() {
            command.arg("--mod").arg(m);
        }
        if let Some(adapter) = &run.opts.adapter {
            command.arg("--adapter").arg(adapter);
        }
        for (name, value) in &run.opts.app_env {
            command.env(name, value);
        }
        let output = match command.stdin(Stdio::null()).stderr(Stdio::null()).output() {
            Ok(output) => output,
            Err(e) => {
                let e = anyhow::Error::from(e).context(format!("starting {}", app.display()));
                return Done::stopped(&e, &app);
            }
        };
        let code = output.status.code().unwrap_or(2);
        let envelope: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        if code == i32::from(ExitClass::CapabilityMissing.code()) {
            no_adapter = true;
            diagnostics.extend(
                envelope
                    .get("diagnostics")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(diagnostic_from),
            );
            break;
        }
        steps += envelope
            .pointer("/data/steps_run")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if envelope.is_null() {
            diagnostics.push(
                DiagnosticOut::error(
                    codes::FAILED,
                    format!(
                        "{} --script {} exited {code} and printed no envelope",
                        display_path(&app),
                        display_path(script)
                    ),
                )
                .file(script),
            );
        } else {
            let found: Vec<DiagnosticOut> = envelope["diagnostics"]
                .as_array()
                .map(|all| all.iter().map(diagnostic_from).collect())
                .unwrap_or_default();
            if code == 0 && errors(&found) == 0 {
                passed += 1;
            }
            diagnostics.extend(found);
        }
        detail.push(json!({
            "script": display_path(script),
            "exit_code": code,
            "envelope": envelope,
        }));
    }
    let mut done = if no_adapter {
        if run.opts.allow_no_adapter {
            Done::skipped("no graphics adapter on this machine (--allow-no-adapter)")
        } else {
            let mut done = Done::new(true, "no graphics adapter on this machine");
            done.no_adapter = true;
            done.diagnostics = diagnostics;
            done
        }
    } else {
        let mut done = Done::new(
            passed < asked.len(),
            format!(
                "{passed} of {} passed, {} run",
                count_of(asked.len(), "script"),
                count_of(steps as usize, "step")
            ),
        );
        done.diagnostics = diagnostics;
        done
    };
    done = done
        .count("scripts", scripts.len())
        .count("asked", asked.len())
        .count("passed", passed)
        .count("steps", steps as usize);
    if run.opts.quick && done.status != "skipped" && scripts.len() > 1 {
        done.note = Some(format!("quick: the first script of {} only", scripts.len()));
    }
    done.detail = json!({ "app": display_path(&app), "scripts": detail });
    if out_dir.is_dir() {
        done.evidence = Some(out_dir);
    }
    done
}

/// The effect kinds of an ability, nested ones included.
fn effect_kinds(value: &Value, out: &mut BTreeSet<String>) {
    let Some(effects) = value.get("effects").and_then(Value::as_array) else {
        return;
    };
    for effect in effects {
        if let Some(kind) = effect.get("type").and_then(Value::as_str) {
            out.insert(kind.to_string());
        }
        effect_kinds(effect, out);
    }
}

/// What the game folder itself holds, by the names of `minimums`.
struct Holdings {
    counts: BTreeMap<&'static str, u32>,
    /// Effect kind to the game's unit types that have an ability using it.
    effects: BTreeMap<String, Vec<String>>,
    /// Effect kinds some ability of the game uses.
    effects_defined: BTreeSet<String>,
    /// Building effect kind to the game's buildings that have it.
    building_effects: BTreeMap<String, Vec<String>>,
}

fn holdings(run: &Run<'_>) -> anyhow::Result<Holdings> {
    // The game alone: what it inherits from the manifest's mods is not its
    // own.
    let own = [run.game().to_path_buf()];
    let regs = if run.mods().is_empty() && run.regs.is_some() {
        run.regs.clone().expect("checked")
    } else {
        crate::load_registries(run.game())?
    };
    let set = mod_set(run, &own)?;
    let merged =
        |kind: KindTag| crate::describe::merged(kind, &set).map_err(|d| anyhow::anyhow!("{d}"));
    let abilities = merged(KindTag::Ability)?;
    let units = merged(KindTag::Unit)?;
    let mut effects_defined = BTreeSet::new();
    let mut effects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_ability: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, value) in &abilities {
        let mut kinds = BTreeSet::new();
        effect_kinds(value, &mut kinds);
        effects_defined.extend(kinds.iter().cloned());
        by_ability.insert(id.as_str().to_string(), kinds);
    }
    for (id, value) in &units {
        let Some(list) = value.get("abilities").and_then(Value::as_array) else {
            continue;
        };
        for ability in list.iter().filter_map(Value::as_str) {
            for kind in by_ability.get(ability).into_iter().flatten() {
                let users = effects.entry(kind.clone()).or_default();
                if !users.iter().any(|u| u == id.as_str()) {
                    users.push(id.as_str().to_string());
                }
            }
        }
    }
    let mut building_effects: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, value) in &merged(KindTag::Building)? {
        let kinds = value.get("effects").and_then(Value::as_array);
        for kind in kinds
            .into_iter()
            .flatten()
            .filter_map(|e| e.get("kind").and_then(Value::as_str))
        {
            let having = building_effects.entry(kind.to_string()).or_default();
            if !having.iter().any(|b| b == id.as_str()) {
                having.push(id.as_str().to_string());
            }
        }
    }
    let shots = match &run.files.shots {
        Some(list) => shot_names(list)?.len(),
        None => 0,
    };
    let counts = BTreeMap::from([
        ("factions", regs.factions.len() as u32),
        ("units", regs.units.len() as u32),
        ("formations", regs.formations.len() as u32),
        ("abilities", regs.abilities.len() as u32),
        ("maps", regs.maps.len() as u32),
        ("scenarios", run.files.scenarios.len() as u32),
        ("bands", run.files.bands.len() as u32),
        ("shots", shots as u32),
        (
            "provinces",
            regs.campaign_maps
                .iter()
                .map(|(_, map)| map.provinces.len() as u32)
                .sum(),
        ),
        ("technologies", regs.technologies.len() as u32),
        ("buildings", regs.buildings.len() as u32),
        ("music_tracks", campaign::music_tracks(&regs) as u32),
        ("campaign_bands", run.files.campaign_bands.len() as u32),
    ]);
    Ok(Holdings {
        counts,
        effects,
        effects_defined,
        building_effects,
    })
}

fn check_minimums(run: &Run<'_>) -> Done {
    if run.regs.is_none() {
        return Done::skipped(NEEDS_CONTENT);
    }
    let held = match holdings(run) {
        Ok(held) => held,
        Err(e) => return Done::stopped(&e, run.game()),
    };
    let wanted = &run.manifest.minimums;
    let mut diagnostics = Vec::new();
    let mut asked = 0usize;
    for (name, minimum) in wanted.every_count() {
        let Some(minimum) = minimum else { continue };
        asked += 1;
        let has = held.counts.get(name).copied().unwrap_or_default();
        if has < minimum {
            diagnostics.push(
                DiagnosticOut::error(
                    codes::MINIMUM_UNMET,
                    format!("{name}: the game has {has}, {MANIFEST} asks for at least {minimum}"),
                )
                .file(&run.manifest_path),
            );
        }
    }
    for kind in &wanted.ability_effects {
        asked += 1;
        let message = if !held.effects_defined.contains(kind) {
            format!("ability_effects: no ability of the game uses the effect `{kind}`")
        } else if held.effects.get(kind).is_none_or(Vec::is_empty) {
            format!(
                "ability_effects: an ability uses the effect `{kind}`, but no unit type of the game has that ability"
            )
        } else {
            continue;
        };
        diagnostics
            .push(DiagnosticOut::error(codes::MINIMUM_UNMET, message).file(&run.manifest_path));
    }
    for kind in &wanted.building_effects {
        asked += 1;
        if !held.building_effects.contains_key(kind) {
            diagnostics.push(
                DiagnosticOut::error(
                    codes::MINIMUM_UNMET,
                    format!("building_effects: no building of the game has the effect `{kind}`"),
                )
                .file(&run.manifest_path),
            );
        }
    }
    let mut done = Done::new(
        !diagnostics.is_empty(),
        format!("{asked} minimums asked for, {} unmet", diagnostics.len()),
    )
    .count("asked", asked)
    .count("unmet", diagnostics.len());
    for (name, has) in &held.counts {
        done.counts.insert(format!("has_{name}"), u64::from(*has));
    }
    done.detail = json!({
        "has": held.counts,
        "minimums": wanted.every_count().iter().filter_map(|(n, m)| m.map(|m| (*n, m))).collect::<BTreeMap<_, _>>(),
        "ability_effects": wanted.ability_effects.iter().map(|kind| json!({
            "effect": kind,
            "units": held.effects.get(kind).cloned().unwrap_or_default(),
        })).collect::<Vec<_>>(),
        "building_effects": wanted.building_effects.iter().map(|kind| json!({
            "effect": kind,
            "buildings": held.building_effects.get(kind).cloned().unwrap_or_default(),
        })).collect::<Vec<_>>(),
    });
    done.diagnostics = diagnostics;
    done
}

/// Every brief the game is held to: its own minimums reach each one's.
fn check_brief(run: &Run<'_>, briefs: &[PathBuf]) -> Done {
    let own = &run.manifest.minimums;
    let mut diagnostics = Vec::new();
    let mut asked = 0usize;
    for brief_path in briefs {
        let brief = match load_manifest(brief_path) {
            Ok(brief) => brief.minimums,
            Err(e) => return Done::stopped(&e, brief_path),
        };
        // With one brief the message is as it always was; with several
        // it says which.
        let whose = if briefs.len() == 1 {
            "the brief".to_string()
        } else {
            format!("the brief {}", display_path(brief_path))
        };
        for ((name, wanted), (_, has)) in brief.every_count().into_iter().zip(own.every_count()) {
            let Some(wanted) = wanted else { continue };
            asked += 1;
            if has.unwrap_or_default() < wanted {
                let has = has.map_or_else(|| "no minimum".to_string(), |n| n.to_string());
                diagnostics.push(
                    DiagnosticOut::error(
                        codes::BRIEF_UNMET,
                        format!(
                            "{name}: {whose} asks for at least {wanted}, the game's {MANIFEST} holds it to {has}"
                        ),
                    )
                    .file(&run.manifest_path),
                );
            }
        }
        for kind in &brief.ability_effects {
            asked += 1;
            if !own.ability_effects.contains(kind) {
                diagnostics.push(
                    DiagnosticOut::error(
                        codes::BRIEF_UNMET,
                        format!(
                            "ability_effects: {whose} asks for the effect `{kind}`, the game's {MANIFEST} does not"
                        ),
                    )
                    .file(&run.manifest_path),
                );
            }
        }
        for kind in &brief.building_effects {
            asked += 1;
            if !own.building_effects.contains(kind) {
                diagnostics.push(
                    DiagnosticOut::error(
                        codes::BRIEF_UNMET,
                        format!(
                            "building_effects: {whose} asks for the building effect `{kind}`, the game's {MANIFEST} does not"
                        ),
                    )
                    .file(&run.manifest_path),
                );
            }
        }
    }
    let mut done = Done::new(
        !diagnostics.is_empty(),
        format!(
            "{asked} minimums in {}, {} not reached by the game's own",
            if briefs.len() == 1 {
                "the brief".to_string()
            } else {
                count_of(briefs.len(), "brief")
            },
            diagnostics.len()
        ),
    )
    .count("asked", asked)
    .count("unmet", diagnostics.len());
    done.detail = json!({
        "brief": briefs.first().map(|b| display_path(b)),
        "briefs": briefs.iter().map(|b| display_path(b)).collect::<Vec<_>>(),
    });
    done.diagnostics = diagnostics;
    done
}

fn tenths(took: Duration) -> String {
    let ms = took.as_millis();
    format!("{}.{} s", ms / 1000, (ms % 1000) / 100)
}

fn markdown(report: &Value, rows: &[Row]) -> String {
    let text = |name: &str| report.get(name).and_then(Value::as_str).unwrap_or_default();
    let flag = |name: &str| {
        report
            .get(name)
            .and_then(Value::as_bool)
            .unwrap_or_default()
    };
    let failed = rows.iter().filter(|r| r.status == "fail").count();
    let ran = rows.iter().filter(|r| r.status != "skipped").count();
    let mut md = format!("# Acceptance of `{}`\n\n", text("id"));
    md.push_str(&format!(
        "Game folder `{}`, manifest `{}`, engine {}.\n\n",
        text("game"),
        text("manifest"),
        text("engine_version")
    ));
    md.push_str(&if flag("passed") {
        "**Accepted.** Every check that ran passed.".to_string()
    } else {
        format!(
            "**Not accepted.** {failed} of {} failed.",
            count_of(ran, "check")
        )
    });
    if flag("quick") {
        md.push_str(
            " This was a quick run: it says the game still stands, not that it is complete.",
        );
    }
    if flag("partial") {
        md.push_str(" Checks were left out with `--only` or `--skip`: this report does not accept the game.");
    }
    md.push_str("\n\n| Check | Status | What it found | Evidence |\n|---|---|---|---|\n");
    for row in rows {
        let found = match &row.note {
            Some(note) if row.status != "skipped" => format!("{} ({note})", row.summary),
            _ => row.summary.clone(),
        };
        md.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            row.id,
            row.status,
            found.replace('|', "\\|"),
            row.evidence
                .as_ref()
                .map_or_else(String::new, |e| format!("`{e}`"))
        ));
    }
    for row in rows.iter().filter(|r| !r.diagnostics.is_empty()) {
        md.push_str(&format!("\n## `{}`\n\n", row.id));
        for d in &row.diagnostics {
            let place = match (&d.file, d.line) {
                (Some(file), Some(line)) => format!(" `{file}:{line}`"),
                (Some(file), None) => format!(" `{file}`"),
                _ => String::new(),
            };
            md.push_str(&format!(
                "- {} `{}`{place}: {}\n",
                d.severity,
                d.code,
                d.message.replace('\n', " ")
            ));
            if let Some(hint) = &d.hint {
                md.push_str(&format!("  - {hint}\n"));
            }
        }
    }
    md
}

fn asked(opts: &AcceptOptions) -> anyhow::Result<Vec<&'static str>> {
    for name in opts.only.iter().chain(&opts.skip) {
        if !CHECKS.contains(&name.as_str()) {
            let nearest = il_data::text::nearest(name, CHECKS.iter().copied())
                .map_or(String::new(), |n| format!("; did you mean {n}?"));
            return Err(crate::output::bad_argument(format!(
                "no check {name:?}{nearest} (the checks: {})",
                CHECKS.join(", ")
            )));
        }
    }
    Ok(CHECKS
        .into_iter()
        .filter(|c| opts.only.is_empty() || opts.only.iter().any(|o| o == c))
        .filter(|c| !opts.skip.iter().any(|s| s == c))
        .collect())
}

/// Runs the acceptance of a game folder, writes the report and returns the
/// envelope: exit code 0 when every check that ran passed, 1 when one
/// failed, 3 when only the captures failed and for want of an adapter.
pub fn accept(opts: &AcceptOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let wanted = asked(opts)?;
    let manifest_path = opts.game.join(MANIFEST);
    if !manifest_path.is_file() {
        return Err(CliError::new(
            ExitClass::Stopped,
            codes::NOT_FOUND,
            format!(
                "{} has no {MANIFEST}: `il_cli new game` writes one, and docs/schemas/accept.schema.json says what it holds",
                opts.game.display()
            ),
        )
        .file(&manifest_path)
        .into());
    }
    let manifest = load_manifest(&manifest_path)?;
    let mut roots = vec![opts.game.clone()];
    roots.extend(manifest.mods.iter().map(|m| opts.game.join(m)));
    let id = mod_roots(&roots[..1])
        .into_iter()
        .next()
        .map(|(id, _)| id)
        .or_else(|| {
            opts.game
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "game".to_string());
    let out_dir = opts
        .out
        .clone()
        .unwrap_or_else(|| Path::new("target/accept").join(&id));
    std::fs::create_dir_all(&out_dir).with_context(|| format!("creating {}", out_dir.display()))?;
    let regs = crate::load_registries_with_mods(&opts.game, &roots[1..]).ok();
    let content_hash = regs.as_ref().map(|r| hash_text(r.content_registry_hash));
    let mut run = Run {
        opts,
        manifest: &manifest,
        files: files(&opts.game, &manifest, &manifest_path),
        manifest_path,
        roots,
        out_dir,
        regs,
        corpus: Vec::new(),
        app: RefCell::new(None),
        build: Cell::new(None),
    };
    let partial = !opts.only.is_empty() || !opts.skip.is_empty();
    writeln!(
        out,
        "accept {}{}{}",
        display_path(&opts.game),
        if opts.quick { " (quick)" } else { "" },
        if partial { " (partial)" } else { "" }
    )?;

    // The command line's briefs, then those the game's manifest names
    // itself; a file named both ways is held once.
    let mut briefs: Vec<PathBuf> = opts
        .brief_manifest
        .iter()
        .chain(&opts.more_briefs)
        .cloned()
        .collect();
    for taken in taken_up(run.game(), run.manifest) {
        let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a == b,
            _ => a == b,
        };
        if !briefs.iter().any(|b| same(b, &taken)) {
            briefs.push(taken);
        }
    }
    let mut rows: Vec<Row> = Vec::new();
    // The rows that failed for want of an adapter (`captures`, `app_scripts`).
    let mut no_adapter = 0;
    for id in CHECKS {
        if id == "brief" && briefs.is_empty() {
            continue;
        }
        // The wall clock, for the line a check prints: how long it took.
        // It reaches the text only, never the report and never a battle.
        #[allow(clippy::disallowed_methods)]
        let started = Instant::now();
        // `scenarios` fills the corpus the later checks run, so it runs
        // whenever one of them does.
        let needs_corpus = ["determinism", "result"].iter().any(|c| wanted.contains(c));
        let mut done = if !wanted.contains(&id) {
            if id == "scenarios" && needs_corpus {
                check_scenarios(&mut run);
            }
            Done::skipped("left out (--only, --skip)")
        } else {
            match id {
                "validate" => check_validate(&run),
                "assets" => check_assets(&run),
                "scenarios" => check_scenarios(&mut run),
                "determinism" => check_determinism(&run),
                "bands" => check_bands(&run),
                "result" => check_result(&run),
                "strings" => check_strings(&run),
                "captures" => check_captures(&run),
                "app_scripts" => check_app_scripts(&run),
                "campaign_map" => campaign::check_map(&run),
                "campaign_determinism" => campaign::check_determinism(&run),
                "campaign_ai" => campaign::check_ai(&run),
                "campaign_battle" => campaign::check_battle(&run),
                "campaign_bands" => campaign::check_bands(&run),
                "minimums" => check_minimums(&run),
                _ => check_brief(&run, &briefs),
            }
        };
        // The application's build is no part of the check that asked for
        // it: it has a line of its own, and the check's time is what is left
        // (T5-088).
        let build = run.build.take();
        let took = started
            .elapsed()
            .saturating_sub(build.map_or(Duration::ZERO, |(took, _)| took));
        if let Some((build, built)) = build {
            writeln!(
                out,
                "  {:<12} {:<8} {} ({})",
                "build",
                if built { "done" } else { "failed" },
                if built { BUILD_DONE } else { BUILD_FAILED },
                tenths(build)
            )?;
        }
        no_adapter += usize::from(done.no_adapter);
        // A failed row always says why: the envelope of a failed command
        // carries an error.
        if done.status == "fail" && errors(&done.diagnostics) == 0 {
            done.diagnostics.push(DiagnosticOut::error(
                codes::FAILED,
                format!("{id}: {}", done.summary),
            ));
        }
        // The detail is written beside the report; a check with a folder
        // of its own (the captures) names that as its evidence instead.
        let mut evidence = done.evidence.as_deref().map(display_path);
        if !done.detail.is_null() {
            let path = run.out_dir.join(format!("{id}.json"));
            let mut text = serde_json::to_string_pretty(&done.detail)?;
            text.push('\n');
            std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
            evidence.get_or_insert_with(|| display_path(&path));
        }
        let row = Row {
            id,
            status: done.status,
            summary: done.summary,
            counts: done.counts,
            evidence,
            note: done.note,
            diagnostics: done.diagnostics,
        };
        writeln!(
            out,
            "  {:<12} {:<8} {} ({})",
            row.id,
            row.status,
            row.summary,
            tenths(took)
        )?;
        for d in row.diagnostics.iter().filter(|d| d.severity == "error") {
            writeln!(out, "      {}: {}", d.code, one_line(&d.message))?;
        }
        out.flush()?;
        rows.push(row);
    }

    let failed: Vec<&Row> = rows.iter().filter(|r| r.status == "fail").collect();
    let ran = rows.iter().filter(|r| r.status != "skipped").count();
    // The rows of a campaign are no part of a game that has none: such a
    // game is accepted whole without them.
    let no_campaign = rows
        .iter()
        .filter(|r| r.note.as_deref() == Some(campaign::NO_CAMPAIGN))
        .count();
    let passed = failed.is_empty();
    let class = if passed {
        ExitClass::Ok
    } else if no_adapter > 0 && failed.len() == no_adapter {
        ExitClass::CapabilityMissing
    } else {
        ExitClass::GameFault
    };
    let report_path = run.out_dir.join("report.json");
    let summary_path = run.out_dir.join("report.md");
    let report = json!({
        "schema_version": REPORT_VERSION,
        "id": id,
        "game": display_path(&opts.game),
        "manifest": display_path(&run.manifest_path),
        "brief": briefs.first().map(|b| display_path(b)),
        "briefs": briefs.iter().map(|b| display_path(b)).collect::<Vec<_>>(),
        "engine_version": env!("CARGO_PKG_VERSION"),
        "content_hash": content_hash,
        "quick": opts.quick,
        "partial": partial,
        "passed": passed,
        "report": display_path(&report_path),
        "summary": display_path(&summary_path),
        "checks": rows,
    });
    let mut text = serde_json::to_string_pretty(&report)?;
    text.push('\n');
    std::fs::write(&report_path, text)
        .with_context(|| format!("writing {}", report_path.display()))?;
    std::fs::write(&summary_path, markdown(&report, &rows))
        .with_context(|| format!("writing {}", summary_path.display()))?;
    writeln!(out, "report: {}", display_path(&report_path))?;
    if passed {
        writeln!(
            out,
            "{}: {}",
            display_path(&opts.game),
            match (opts.quick, partial, ran + no_campaign == rows.len()) {
                (_, true, _) => "every check that ran passed (a partial run accepts nothing)",
                (true, false, _) => "the quick checks pass",
                (false, false, true) => "accepted",
                (false, false, false) => "accepted, the captures skipped for want of an adapter",
            }
        )?;
    } else {
        writeln!(
            out,
            "{}: not accepted: {} of {} failed ({})",
            display_path(&opts.game),
            failed.len(),
            count_of(ran, "check"),
            failed.iter().map(|r| r.id).collect::<Vec<_>>().join(", ")
        )?;
    }
    let diagnostics: Vec<DiagnosticOut> = rows
        .iter()
        .filter(|r| r.status == "fail")
        .flat_map(|r| r.diagnostics.iter().cloned())
        .collect();
    Ok(Outcome {
        class,
        data: report,
        diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_and_skip_choose_among_the_checks() {
        let mut opts = AcceptOptions::new("game");
        assert_eq!(asked(&opts).unwrap(), CHECKS.to_vec());
        opts.only = vec!["strings".to_string(), "validate".to_string()];
        assert_eq!(asked(&opts).unwrap(), vec!["validate", "strings"]);
        opts.skip = vec!["validate".to_string()];
        assert_eq!(asked(&opts).unwrap(), vec!["strings"]);
        opts.only = vec!["string".to_string()];
        let err = asked(&opts).unwrap_err().to_string();
        assert!(err.contains("did you mean strings?"), "{err}");
    }

    #[test]
    fn the_pool_keeps_the_order_of_its_items() {
        let items: Vec<u32> = (0..50).collect();
        assert_eq!(
            pool(&items, 8, |n| n * 2),
            (0..50).map(|n| n * 2).collect::<Vec<u32>>()
        );
        assert!(pool(&[] as &[u32], 8, |n| *n).is_empty());
    }

    #[test]
    fn effects_are_found_inside_an_area() {
        let ability = json!({ "effects": [
            { "type": "area", "radius": 30, "effects": [{ "type": "morale" }, { "type": "damage" }] },
            { "type": "stat" },
        ]});
        let mut kinds = BTreeSet::new();
        effect_kinds(&ability, &mut kinds);
        assert_eq!(
            kinds.into_iter().collect::<Vec<_>>(),
            vec!["area", "damage", "morale", "stat"]
        );
    }

    #[test]
    fn a_manifest_with_nothing_in_it_has_the_defaults() {
        let m: Manifest = serde_json::from_value(json!({})).unwrap();
        assert_eq!(m.band_seeds, 50);
        assert!(m.scenarios.is_none() && m.bands.is_none() && m.shots.is_none());
        assert!(m.minimums.counts().iter().all(|(_, n)| n.is_none()));
    }
}
