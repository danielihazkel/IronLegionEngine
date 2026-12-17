//! `il_cli sweep` (T4-023, Agent Interface Spec §5.3, TDD §19,
//! REQ-AGT-013): one scenario over many seeds and over every combination
//! of content and rules overrides, with the outcome of each combination as
//! one row. It answers "what happens to this fight if the hastati walk
//! faster", which is most of balance work.
//!
//! A field of the scenario file itself is swept too (`--set
//! scenario.<path>=…`, T5-082): the file is read as JSON, the field is set
//! in a copy of it, and the copy is what the combination runs.
//!
//! A campaign band file in the scenario's place is swept as a campaign
//! (T5-031): the same `--set` over content and rules, the seeds run by the
//! campaign band harness ([`crate::campaign_bands::run_file`]), and a row
//! of what each faction has at the last turn.
//!
//! A combination is a generated overlay mod, loaded after the game and the
//! `--mod` folders exactly as a hand-written one is (`tests/mods/` holds
//! such mods): an override file per content item, a rules file per rules
//! file. The seeds are run by the band harness's own runner
//! ([`crate::bands::run_file`]), so a row without overrides is what
//! `il_cli bands` runs for the same file and seeds.

// Means and spreads of finished runs: nothing here feeds a simulation.
#![allow(clippy::float_arithmetic)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use il_data::json5::{FileId, parse_json5};
use il_data::schema::KindTag;
use il_data::{ContentId, Registries};
use il_sim_battle::{BattleWorld, Scenario};
use serde_json::{Map, Value, json};

use crate::bands::{
    BandOptions, Bands, SeedOutcome, band_file_from_value, registries_for, run_file,
};
use crate::codes;
use crate::output::{CliError, ExitClass, bad_argument, display_path};

/// A scratch folder of this sweep alone: two sweeps of one process (the
/// tests run several at once) must not share one, since each removes its
/// own when it is done.
fn scratch_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("il_sweep_{}_{n}", std::process::id()))
}

/// The most combinations one sweep runs.
pub const COMBINATION_CAP: usize = 256;
/// Seeds per combination of a plain scenario when `--seeds` is not given.
pub const DEFAULT_SEEDS: u32 = 10;

/// The content kinds an override may name, by their folder under
/// `content/`.
fn kinds() -> Vec<(&'static str, KindTag)> {
    KindTag::ALL
        .into_iter()
        .filter_map(|k| k.content_dir().map(|dir| (dir, k)))
        .collect()
}

/// The rules files, by their name under `content/rules/`.
fn rules_files() -> Vec<(&'static str, KindTag)> {
    KindTag::ALL
        .into_iter()
        .filter_map(|k| k.rules_file().map(|file| (file, k)))
        .collect()
}

/// Options of `il_cli sweep`.
pub struct SweepOptions {
    /// A scenario file, or a band file (its seeds, tick limit, mods and
    /// harness are used; its assertions are not evaluated).
    pub scenario: PathBuf,
    /// Seeds per combination; the band file's count, or
    /// [`DEFAULT_SEEDS`], without it.
    pub seeds: Option<u32>,
    /// The first seed; the band file's, or the scenario's own, without it.
    pub seed_base: Option<u64>,
    /// `<content id>.<field path>=v1,v2,…`, `rules.<file>.<field
    /// path>=v1,v2,…` or `scenario.<path>=v1,v2,…`, as written.
    pub sets: Vec<String>,
    /// Seeds run in parallel on this many OS threads.
    pub jobs: usize,
    /// Stop every seed here at the latest.
    pub max_ticks: Option<u32>,
    /// Stop every seed of a campaign band file at this turn at the latest.
    pub turns: Option<u32>,
    /// Keep the generated overlay mods in this folder.
    pub keep: Option<PathBuf>,
    pub content_root: PathBuf,
    pub mods: Vec<PathBuf>,
}

/// What an override changes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    /// A field of `content/rules/<file>.json5`.
    Rules { file: &'static str },
    /// A field of a content item, in the folder of its kind.
    Item { dir: &'static str, id: ContentId },
    /// A field of the scenario file itself; a list's element is named by
    /// its position (`sides.0.regiments.1.count`).
    Scenario,
}

/// One `--set`: a field and the values to try for it.
#[derive(Clone, Debug)]
pub struct Override {
    /// The field as written: `rome:hastati.speed_walk`.
    pub label: String,
    target: Target,
    path: Vec<String>,
    pub values: Vec<Value>,
}

fn unknown(message: String) -> anyhow::Error {
    CliError::new(ExitClass::Stopped, codes::UNKNOWN_OVERRIDE, message).into()
}

/// Whether the loaded content has an item `id` of the kind in `dir`.
fn has(regs: &Registries, dir: &str, id: &ContentId) -> bool {
    match dir {
        "units" => regs.units.contains(id),
        "formations" => regs.formations.contains(id),
        "group_formations" => regs.group_formations.contains(id),
        "factions" => regs.factions.contains(id),
        "zones" => regs.zones.contains(id),
        "maps" => regs.maps.contains(id),
        "sprites" => regs.sprite_sets.contains(id),
        "sounds" => regs.sound_sets.contains(id),
        "abilities" => regs.abilities.contains(id),
        "ai/actions" => regs.ai_action_sets.contains(id),
        "ai/profiles" => regs.ai_profiles.contains(id),
        "technologies" => regs.technologies.contains(id),
        "buildings" => regs.buildings.contains(id),
        "campaign" => regs.campaign_maps.contains(id),
        "music" => regs.music_sets.contains(id),
        _ => false,
    }
}

/// A value as written on the command line: a number, `true`, `false`, a
/// quoted string, a list in square brackets, or anything else as the
/// string it is.
fn value_of(text: &str) -> Value {
    parse_json5(text, FileId(0))
        .map(|v| v.to_json())
        .ok()
        .filter(|v| !v.is_object())
        .unwrap_or_else(|| Value::String(text.to_string()))
}

/// The values of one `--set`, as written after its `=`: separated by
/// commas, a list in square brackets being one value (`[300,150],[300,200]`
/// is two positions).
fn values_of(text: &str) -> Vec<Value> {
    let mut parts = Vec::new();
    let (mut depth, mut from) = (0usize, 0);
    for (i, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[from..]);
    parts.into_iter().map(|v| value_of(v.trim())).collect()
}

/// Sets `value` at `path` in a scenario file's JSON. An object on the way
/// is entered by its key and a list by a position; everything but the
/// field itself must be there. `Ok(true)` when the field was already
/// written in the file; `Err` says which part of the path is not there.
fn set_in_scenario(root: &mut Value, path: &[String], value: Value) -> Result<bool, String> {
    let Some((field, parents)) = path.split_last() else {
        return Err(String::new());
    };
    let mut at = root;
    for (i, seg) in parents.iter().enumerate() {
        let here = || format!("`{}`", path[..=i].join("."));
        at = match at {
            Value::Array(list) => {
                let len = list.len();
                seg.parse::<usize>()
                    .ok()
                    .and_then(|n| list.get_mut(n))
                    .ok_or_else(|| format!("{} (the list has {len} of them)", here()))?
            }
            Value::Object(map) => map.get_mut(seg).ok_or_else(here)?,
            _ => return Err(here()),
        };
    }
    match at {
        Value::Array(list) => {
            let len = list.len();
            let slot = field
                .parse::<usize>()
                .ok()
                .and_then(|n| list.get_mut(n))
                .ok_or_else(|| format!("`{}` (the list has {len} of them)", path.join(".")))?;
            *slot = value;
            Ok(true)
        }
        Value::Object(map) => Ok(map.insert(field.clone(), value).is_some()),
        _ => Err(format!("`{}`", path.join("."))),
    }
}

/// Reads one `--set scenario.<path>=<values>` and checks it against the
/// scenario file (`scenario`, as JSON) and the scenario schema: the path is
/// in the file, and with each value in turn the file is still a scenario. A
/// path that is not there, or a field the schema does not have, is
/// `cli.unknown_override`; a value the schema refuses is `cli.bad_argument`.
pub fn parse_scenario_override(spec: &str, scenario: &Value) -> anyhow::Result<Override> {
    let shape = || {
        bad_argument(format!(
            "--set {spec}: write `scenario.<path>=<v1,v2,…>`, a list's element by its position, as in `scenario.sides.0.regiments.1.count=40,80`"
        ))
    };
    let (field, values) = spec.split_once('=').ok_or_else(shape)?;
    let path: Vec<String> = field
        .strip_prefix("scenario.")
        .ok_or_else(shape)?
        .split('.')
        .map(str::to_string)
        .collect();
    let values = values_of(values);
    if path.iter().any(String::is_empty) || values.iter().any(|v| v.as_str() == Some("")) {
        return Err(shape());
    }
    if path[0] == "bands" {
        return Err(bad_argument(format!(
            "--set {spec}: the `bands` block is the harness's, not the battle's; `--seeds`, `--seed-base` and `--max-ticks` change how a sweep runs"
        )));
    }
    let schema = crate::schemas::text("scenario.schema.json").unwrap_or("{}");
    let before = il_data::schema::validate_free(schema, scenario);
    for value in &values {
        let mut edited = scenario.clone();
        let written = set_in_scenario(&mut edited, &path, value.clone()).map_err(|missing| {
            unknown(format!(
                "--set {spec}: the scenario has no {missing}; a path is the file's own fields, a list's element by its position from 0"
            ))
        })?;
        // What the schema says of the edited file and did not say before.
        let new: Vec<String> = il_data::schema::validate_free(schema, &edited)
            .into_iter()
            .filter(|problem| !before.contains(problem))
            .collect();
        if let Some(first) = new.first() {
            let message = format!("--set {spec}: with {value} the file is no scenario: {first}");
            // A field the file did not have and the schema refuses is a
            // field that does not exist; anything else is a bad value.
            return Err(if written {
                bad_argument(message)
            } else {
                unknown(message)
            });
        }
    }
    Ok(Override {
        label: field.to_string(),
        target: Target::Scenario,
        path,
        values,
    })
}

/// Reads one `--set` and checks it against the loaded content and the
/// kind's schema: the item (or the rules file) exists and the field is one
/// the schema has. A field that does not exist is `cli.unknown_override`;
/// a line that is not `<field>=<values>` is `cli.bad_argument`.
pub fn parse_override(spec: &str, regs: &Registries) -> anyhow::Result<Override> {
    let shape = || {
        bad_argument(format!(
            "--set {spec}: write `<content id>.<field>=<v1,v2,…>`, `rules.<file>.<field>=<v1,v2,…>` or `scenario.<path>=<v1,v2,…>`"
        ))
    };
    let (field, values) = spec.split_once('=').ok_or_else(shape)?;
    let values = values_of(values);
    if values.iter().any(|v| v.as_str() == Some("")) {
        return Err(shape());
    }
    let (target, kind, path): (Target, KindTag, Vec<String>) = match field.strip_prefix("rules.") {
        Some(rest) => {
            let mut parts = rest.split('.');
            let name = parts.next().unwrap_or_default();
            let files = rules_files();
            let (file, kind) = files.iter().find(|(f, _)| *f == name).ok_or_else(|| {
                unknown(format!(
                    "--set {spec}: there is no rules file `{name}`; the files are {}",
                    files.iter().map(|(f, _)| *f).collect::<Vec<_>>().join(", ")
                ))
            })?;
            (
                Target::Rules { file },
                *kind,
                parts.map(str::to_string).collect(),
            )
        }
        None => {
            // `[<kind folder>/]<namespace>:<item>.<field path>`.
            let colon = field.find(':').ok_or_else(shape)?;
            let start = field[..colon].rfind('/').map_or(0, |i| i + 1);
            let dot = field[colon..].find('.').ok_or_else(shape)? + colon;
            let id = ContentId::new(&field[start..dot]).map_err(|_| shape())?;
            let folder = (start > 0).then(|| &field[..start - 1]);
            let all = kinds();
            let found: Vec<&(&str, KindTag)> = all
                .iter()
                .filter(|(dir, _)| folder.is_none_or(|f| f == *dir) && has(regs, dir, &id))
                .collect();
            let (dir, kind) = match found.as_slice() {
                [one] => **one,
                [] => {
                    return Err(unknown(format!(
                        "--set {spec}: the loaded content has no item `{id}`{}",
                        folder.map_or(String::new(), |f| format!(" under `{f}`"))
                    )));
                }
                several => {
                    return Err(bad_argument(format!(
                        "--set {spec}: `{id}` is an item of several kinds ({}); name one, as in `{}/{id}.<field>`",
                        several
                            .iter()
                            .map(|(d, _)| *d)
                            .collect::<Vec<_>>()
                            .join(", "),
                        several[0].0
                    )));
                }
            };
            (
                Target::Item { dir, id },
                kind,
                field[dot + 1..].split('.').map(str::to_string).collect(),
            )
        }
    };
    if path.is_empty() || path.iter().any(String::is_empty) {
        return Err(shape());
    }
    if path.iter().any(|seg| seg.parse::<usize>().is_ok()) {
        return Err(bad_argument(format!(
            "--set {spec}: an element of a list cannot be overridden by its position; override the whole field in a mod instead"
        )));
    }
    let segments: Vec<&str> = path.iter().map(String::as_str).collect();
    if il_data::schema::node_at(kind, &segments).is_none() {
        return Err(unknown(format!(
            "--set {spec}: {} has no field `{}` (`il_cli describe` lists the fields)",
            kind.label(),
            path.join(".")
        )));
    }
    Ok(Override {
        label: field.to_string(),
        target,
        path,
        values,
    })
}

/// Every combination of the overrides' values, the first `--set` varying
/// slowest: each is one value index per override.
fn combinations(overrides: &[Override]) -> Vec<Vec<usize>> {
    let mut all = vec![Vec::new()];
    for o in overrides {
        all = all
            .into_iter()
            .flat_map(|chosen| {
                (0..o.values.len()).map(move |i| {
                    let mut next = chosen.clone();
                    next.push(i);
                    next
                })
            })
            .collect();
    }
    all
}

/// Sets `value` at `path` inside `object`, making the objects on the way.
fn set_at(object: &mut Map<String, Value>, path: &[String], value: Value) {
    match path {
        [] => {}
        [last] => {
            object.insert(last.clone(), value);
        }
        [first, rest @ ..] => {
            let inner = object
                .entry(first.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            if !inner.is_object() {
                *inner = Value::Object(Map::new());
            }
            if let Some(inner) = inner.as_object_mut() {
                set_at(inner, rest, value);
            }
        }
    }
}

/// Writes the overlay mod of one combination into `dir`: a manifest that
/// depends on the game, and one file per item or rules file overridden.
fn write_overlay(
    dir: &Path,
    name: &str,
    game: &str,
    overrides: &[Override],
    chosen: &[usize],
) -> anyhow::Result<()> {
    let mut files: BTreeMap<PathBuf, Map<String, Value>> = BTreeMap::new();
    for (o, i) in overrides.iter().zip(chosen) {
        let (file, head) = match &o.target {
            // The scenario is no content: `sweep` edits it itself.
            Target::Scenario => continue,
            Target::Rules { file } => (
                Path::new("content/rules").join(format!("{file}.json5")),
                Map::new(),
            ),
            Target::Item { dir, id } => {
                let mut head = Map::new();
                head.insert("$override".to_string(), json!("merge"));
                head.insert("id".to_string(), json!(id.as_str()));
                (
                    Path::new("content")
                        .join(dir)
                        .join(format!("{}.json5", id.as_str().replace(':', "_"))),
                    head,
                )
            }
        };
        set_at(
            files.entry(file).or_insert(head),
            &o.path,
            o.values[*i].clone(),
        );
    }
    let write = |path: PathBuf, value: Value| -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating the folder {}", parent.display()))?;
        }
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&value)?),
        )
        .with_context(|| format!("writing {}", path.display()))
    };
    write(
        dir.join("mod.json5"),
        json!({
            "id": name,
            "name_key": format!("{name}.mod.name"),
            "version": "0.1.0",
            "engine_version": "*",
            "dependencies": [{ "id": game, "version": ">=0.0.0" }],
        }),
    )?;
    for (file, object) in files {
        write(dir.join(file), Value::Object(object))?;
    }
    Ok(())
}

/// The scenario file as JSON.
fn read(path: &Path) -> anyhow::Result<Value> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading the scenario {}", path.display()))?;
    let json = parse_json5(&text, FileId(0))
        .map(|v| v.to_json())
        .map_err(|e| {
            anyhow::Error::from(
                CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                    .at(e.span.line, e.span.col)
                    .file(path),
            )
        })
        .with_context(|| format!("parsing scenario {}", path.display()))?;
    // A band file that names its scenario is swept as the whole battle.
    crate::resolve_scenario_reference(json, path)
}

/// What `path` holds (`json`, or that with fields changed): a band file (it
/// has a `bands` block) or a plain scenario.
fn load(json: Value, path: &Path, regs: &Arc<Registries>) -> anyhow::Result<(Scenario, Bands)> {
    if json.get("bands").is_some() {
        return band_file_from_value(json, path);
    }
    let scenario: Scenario = serde_json::from_value(json)
        .map_err(|e| {
            crate::output::in_file(
                crate::output::game_fault(il_data::codes::INVALID_VALUE, e.to_string()),
                path,
            )
        })
        .with_context(|| format!("parsing scenario {}", path.display()))?;
    // A plain scenario runs as `autoresolve` would let it: to its own time
    // limit with the deployment and the pursuit.
    let world = BattleWorld::new(&scenario.setup, regs.clone())
        .map_err(|e| crate::output::in_file(anyhow::Error::new(e), path))?;
    let bands = Bands {
        seeds: DEFAULT_SEEDS,
        seed_base: scenario.setup.seed,
        tick_limit: crate::autoresolve::default_max_ticks(&world),
        mods: Vec::new(),
        pin_morale: Vec::new(),
        harness: Vec::new(),
        assertions: Vec::new(),
    };
    Ok((scenario, bands))
}

fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

/// The spread of `values` about their mean (the population's standard
/// deviation; 0 for one value).
fn spread(values: &[f64]) -> f64 {
    let m = mean(values);
    mean(&values.iter().map(|v| (v - m) * (v - m)).collect::<Vec<_>>()).sqrt()
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// One combination's row: who won how often, each side's losses, when the
/// armies met and when the battle stopped.
fn row(label: &str, hash: u64, outcomes: &[SeedOutcome], chosen: Value) -> Value {
    let seeds = outcomes.len().max(1) as f64;
    let sides = outcomes.first().map_or(0, |o| o.initial.len());
    let winners: Vec<Option<u8>> = outcomes.iter().map(SeedOutcome::winner).collect();
    let per_side: Vec<Value> = (0..sides)
        .map(|s| {
            let of =
                |f: &dyn Fn(&SeedOutcome) -> f64| -> Vec<f64> { outcomes.iter().map(f).collect() };
            // The dead: who started, less who stands and who fled.
            let lost = of(&|o| f64::from(o.initial[s].saturating_sub(o.survivors[s] + o.fled[s])));
            let fled = of(&|o| f64::from(o.fled[s]));
            let routed = of(&|o| o.routed_regiments(s as u8) as f64);
            let wins = winners.iter().filter(|w| **w == Some(s as u8)).count();
            json!({
                "side": s,
                "win": round(wins as f64 / seeds),
                "lost": { "mean": round(mean(&lost)), "spread": round(spread(&lost)) },
                "fled": { "mean": round(mean(&fled)), "spread": round(spread(&fled)) },
                "routed": round(mean(&routed)),
            })
        })
        .collect();
    let contacts: Vec<f64> = outcomes
        .iter()
        .filter_map(|o| o.first_contact.values().min().copied())
        .map(f64::from)
        .collect();
    let ends: Vec<f64> = outcomes.iter().map(|o| f64::from(o.end_tick)).collect();
    let draws = winners.iter().filter(|w| w.is_none()).count();
    json!({
        "combination": label,
        "overrides": chosen,
        "content_hash": format!("{hash:016x}"),
        "seeds": outcomes.len(),
        "draw": round(draws as f64 / seeds),
        "sides": per_side,
        "first_contact": if contacts.is_empty() { Value::Null } else { json!(round(mean(&contacts))) },
        "end_tick": round(mean(&ends)),
        "rejected": outcomes.iter().map(|o| u64::from(o.rejected)).sum::<u64>(),
        "outcomes": outcomes,
    })
}

/// A row as one line of text.
fn line(row: &Value) -> String {
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let sides: Vec<String> = row["sides"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|s| {
            format!(
                "side {} win {:.2} lost {:.1}±{:.1} fled {:.1}±{:.1} routed {:.1}",
                s["side"],
                number(&s["win"]),
                number(&s["lost"]["mean"]),
                number(&s["lost"]["spread"]),
                number(&s["fled"]["mean"]),
                number(&s["fled"]["spread"]),
                number(&s["routed"]),
            )
        })
        .collect();
    let contact = row["first_contact"]
        .as_f64()
        .map_or("never".to_string(), |c| format!("{c:.0}"));
    format!(
        "{} | {} | seeds {} | {} | draw {:.2} | contact {} | end {:.0} | rejected {}",
        row["combination"].as_str().unwrap_or_default(),
        row["content_hash"].as_str().unwrap_or_default(),
        row["seeds"],
        sides.join(" | "),
        number(&row["draw"]),
        contact,
        number(&row["end_tick"]),
        row["rejected"],
    )
}

/// What a sweep came to: the envelope's `data`.
pub struct SweepReport {
    pub data: Value,
}

/// Runs the scenario for every seed and every combination of overrides and
/// prints one row per combination.
pub fn sweep(opts: &SweepOptions, out: &mut dyn Write) -> anyhow::Result<SweepReport> {
    let base = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    // A campaign band file is told from a battle's by what it holds.
    if let Ok(json) = crate::campaign_bands::read_json(&opts.scenario)
        && crate::campaign_bands::is_campaign_file(&json)
    {
        return sweep_campaign(opts, &base, json, out);
    }
    if opts.turns.is_some() {
        return Err(bad_argument(
            "--turns cuts a campaign band file; a battle is cut with --max-ticks",
        ));
    }
    // The file is read once: a `--set scenario.…` is checked against it.
    let file = opts
        .sets
        .iter()
        .any(|spec| spec.starts_with("scenario."))
        .then(|| read(&opts.scenario))
        .transpose()?;
    let overrides = opts
        .sets
        .iter()
        .map(|spec| match &file {
            Some(file) if spec.starts_with("scenario.") => parse_scenario_override(spec, file),
            _ => parse_override(spec, &base),
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let combos = combinations(&overrides);
    if combos.len() > COMBINATION_CAP {
        return Err(bad_argument(format!(
            "{} combinations: a sweep runs at most {COMBINATION_CAP}; give fewer values, or sweep the fields one at a time",
            combos.len()
        )));
    }
    if opts.seeds == Some(0) {
        return Err(bad_argument("--seeds takes at least 1"));
    }
    let file = match file {
        Some(file) => file,
        None => read(&opts.scenario)?,
    };
    // The file as written: its seeds and limits head the report, and it is
    // what a combination that changes no field of it runs.
    let (scenario, mut bands) = load(file.clone(), &opts.scenario, &base)?;
    if let Some(seed_base) = opts.seed_base {
        bands.seed_base = seed_base;
    }
    let content = overrides.iter().any(|o| o.target != Target::Scenario);
    let edits = overrides.iter().any(|o| o.target == Target::Scenario);
    // Each value of a scenario field must give a battle that can be set
    // up (a unit that exists, a position on the map), and it is found out
    // here, before the first seed of the first combination runs.
    for o in overrides.iter().filter(|o| o.target == Target::Scenario) {
        for value in &o.values {
            let mut edited = file.clone();
            let _ = set_in_scenario(&mut edited, &o.path, value.clone());
            let what = || format!("--set {}={value}", o.label);
            let (edited, _) = load(edited, &opts.scenario, &base).with_context(what)?;
            BattleWorld::new(&edited.setup, base.clone())
                .map_err(|e| crate::output::in_file(anyhow::Error::new(e), &opts.scenario))
                .with_context(what)?;
        }
    }
    let run = BandOptions {
        dir: opts.scenario.clone(),
        seeds: opts.seeds,
        max_ticks: opts.max_ticks,
        jobs: opts.jobs.max(1),
        report: None,
        content_root: opts.content_root.clone(),
        mods: opts.mods.clone(),
    };
    let seeds = opts.seeds.unwrap_or(bands.seeds).max(1);
    let tick_limit = opts
        .max_ticks
        .map_or(bands.tick_limit, |m| m.min(bands.tick_limit));
    let game = base.mods.first().map_or("game", |m| m.id.as_str());
    let stem = opts
        .scenario
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scenario".to_string());
    // The overlays live in the folder asked for, or in a scratch folder
    // that goes when the sweep is done.
    let scratch = scratch_dir();
    let overlays = opts.keep.clone().unwrap_or_else(|| scratch.clone());

    let mut rows = Vec::new();
    let result = (|| -> anyhow::Result<()> {
        for (n, chosen) in combos.iter().enumerate() {
            let label = if overrides.is_empty() {
                "(as written)".to_string()
            } else {
                overrides
                    .iter()
                    .zip(chosen)
                    .map(|(o, i)| format!("{}={}", o.label, o.values[*i]))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let picked: Map<String, Value> = overrides
                .iter()
                .zip(chosen)
                .map(|(o, i)| (o.label.clone(), o.values[*i].clone()))
                .collect();
            let mut extra = bands.mods.clone();
            if content {
                let name = format!("sweep_{stem}_{n}");
                let dir = overlays.join(&name);
                let _ = std::fs::remove_dir_all(&dir);
                write_overlay(&dir, &name, game, &overrides, chosen)?;
                extra.push(dir);
            }
            let regs = registries_for(
                &base,
                &opts.content_root,
                &opts.mods,
                &extra,
                &opts.scenario,
                "the mods of this combination",
            )?;
            let outcomes = if edits {
                // The file with this combination's fields set. Its limits
                // are read again (a longer `time_limit_ticks` runs longer);
                // `--seed-base` holds as for the file as written.
                let mut edited = file.clone();
                for (o, i) in overrides.iter().zip(chosen) {
                    if o.target == Target::Scenario {
                        set_in_scenario(&mut edited, &o.path, o.values[*i].clone()).map_err(
                            |missing| {
                                unknown(format!("--set {}: the scenario has no {missing}", o.label))
                            },
                        )?;
                    }
                }
                let (scenario, mut bands) = load(edited, &opts.scenario, &regs)
                    .with_context(|| format!("the combination {label}"))?;
                if let Some(seed_base) = opts.seed_base {
                    bands.seed_base = seed_base;
                }
                run_file(&scenario, &bands, &run, &regs)?
            } else {
                run_file(&scenario, &bands, &run, &regs)?
            };
            let row = row(
                &label,
                regs.content_registry_hash,
                &outcomes,
                Value::Object(picked),
            );
            writeln!(out, "{}", line(&row))?;
            rows.push(row);
        }
        Ok(())
    })();
    if opts.keep.is_none() {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    result?;

    Ok(SweepReport {
        data: json!({
            "scenario": display_path(&opts.scenario),
            "seeds": seeds,
            "seed_base": bands.seed_base,
            "tick_limit": tick_limit,
            "kept": opts.keep.as_deref().map(display_path),
            "rows": rows,
        }),
    })
}

/// A faction's number over the seeds: its mean and spread.
fn mean_spread(values: &[f64]) -> Value {
    json!({ "mean": round(mean(values)), "spread": round(spread(values)) })
}

/// One combination's row of a campaign: what each faction has at the last
/// turn, how often each event came about, and how the file's clauses fared.
fn campaign_row(
    label: &str,
    hash: u64,
    outcomes: &[crate::campaign_bands::CampaignSeedOutcome],
    assertions: &[crate::bands::AssertionResult],
    chosen: Value,
) -> Value {
    let column = |faction: &str, column: &str| -> Vec<f64> {
        outcomes
            .iter()
            .filter_map(|o| o.last.iter().find(|row| row["faction"] == faction))
            .map(|row| row[column].as_f64().unwrap_or(0.0))
            .collect()
    };
    let factions: Vec<Value> = outcomes
        .first()
        .map(|first| {
            first
                .last
                .iter()
                .map(|row| {
                    let faction = row["faction"].as_str().unwrap_or_default();
                    let alive = outcomes
                        .iter()
                        .filter_map(|o| o.last.iter().find(|row| row["faction"] == faction))
                        .filter(|row| row["destroyed"] == Value::Bool(false))
                        .count();
                    json!({
                        "faction": faction,
                        "rebels": row["rebels"],
                        "alive": round(alive as f64 / outcomes.len().max(1) as f64),
                        "provinces": mean_spread(&column(faction, "provinces")),
                        "treasury": mean_spread(&column(faction, "treasury")),
                        "income": mean_spread(&column(faction, "income")),
                        "soldiers": mean_spread(&column(faction, "soldiers")),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let events: Map<String, Value> = crate::campaign_bands::event_means(outcomes)
        .into_iter()
        .map(|(name, mean)| (name.to_string(), json!(round(mean))))
        .collect();
    let bands: Vec<Value> = assertions
        .iter()
        .map(|a| json!({ "name": a.name, "held": a.held, "status": a.status }))
        .collect();
    json!({
        "combination": label,
        "overrides": chosen,
        "content_hash": format!("{hash:016x}"),
        "seeds": outcomes.len(),
        "turn": outcomes.iter().map(|o| o.turn).min().unwrap_or(0),
        "factions": factions,
        "events": events,
        "rejected": outcomes.iter().map(|o| u64::from(o.rejected)).sum::<u64>(),
        "bands": bands,
        "outcomes": outcomes,
    })
}

/// A campaign's row as one line of text.
fn campaign_line(row: &Value) -> String {
    let number = |v: &Value| v.as_f64().unwrap_or(0.0);
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let factions: Vec<String> = list(&row["factions"])
        .iter()
        .map(|f| {
            format!(
                "{} alive {:.2} provinces {:.1}±{:.1} treasury {:.0}±{:.0} soldiers {:.0}±{:.0}",
                f["faction"].as_str().unwrap_or_default(),
                number(&f["alive"]),
                number(&f["provinces"]["mean"]),
                number(&f["provinces"]["spread"]),
                number(&f["treasury"]["mean"]),
                number(&f["treasury"]["spread"]),
                number(&f["soldiers"]["mean"]),
                number(&f["soldiers"]["spread"]),
            )
        })
        .collect();
    let bands = list(&row["bands"]);
    let held = bands.iter().filter(|b| b["status"] == "pass").count();
    let judged = bands.iter().filter(|b| b["status"] != "skip").count();
    format!(
        "{} | {} | seeds {} | turn {} | {} | wars {:.1} | captures {:.1} | rebellions {:.1} | destroyed {:.1} | won {:.1} | rejected {} | bands {}/{}",
        row["combination"].as_str().unwrap_or_default(),
        row["content_hash"].as_str().unwrap_or_default(),
        row["seeds"],
        row["turn"],
        factions.join(" | "),
        number(&row["events"]["war_declared"]),
        number(&row["events"]["province_captured"]),
        number(&row["events"]["rebellion"]),
        number(&row["events"]["faction_destroyed"]),
        number(&row["events"]["victory"]),
        row["rejected"],
        held,
        judged,
    )
}

/// [`sweep`] for a campaign band file (T5-031): every combination of
/// overrides plays the file's campaign over its seeds.
fn sweep_campaign(
    opts: &SweepOptions,
    base: &Arc<Registries>,
    json: Value,
    out: &mut dyn Write,
) -> anyhow::Result<SweepReport> {
    use crate::campaign_bands as campaign;
    if opts.max_ticks.is_some() {
        return Err(bad_argument(
            "--max-ticks cuts a battle; a campaign band file is cut with --turns",
        ));
    }
    if let Some(spec) = opts.sets.iter().find(|s| s.starts_with("scenario.")) {
        return Err(bad_argument(format!(
            "--set {spec}: a campaign band file has no scenario to change; `--seeds`, `--seed-base` and `--turns` change how a sweep runs"
        )));
    }
    let overrides = opts
        .sets
        .iter()
        .map(|spec| parse_override(spec, base))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let combos = combinations(&overrides);
    if combos.len() > COMBINATION_CAP {
        return Err(bad_argument(format!(
            "{} combinations: a sweep runs at most {COMBINATION_CAP}; give fewer values, or sweep the fields one at a time",
            combos.len()
        )));
    }
    if opts.seeds == Some(0) {
        return Err(bad_argument("--seeds takes at least 1"));
    }
    let file = campaign::file_from_value(json, &opts.scenario)?;
    let seeds = opts.seeds.unwrap_or(file.bands.seeds).max(1);
    let seed_base = opts.seed_base.unwrap_or(file.bands.seed_base);
    let turns = opts
        .turns
        .map_or(file.bands.turns, |t| t.min(file.bands.turns));
    let game = base.mods.first().map_or("game", |m| m.id.as_str());
    let stem = opts
        .scenario
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "campaign".to_string());
    let scratch = scratch_dir();
    let overlays = opts.keep.clone().unwrap_or_else(|| scratch.clone());

    let mut rows = Vec::new();
    let result = (|| -> anyhow::Result<()> {
        for (n, chosen) in combos.iter().enumerate() {
            let label = if overrides.is_empty() {
                "(as written)".to_string()
            } else {
                overrides
                    .iter()
                    .zip(chosen)
                    .map(|(o, i)| format!("{}={}", o.label, o.values[*i]))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let picked: Map<String, Value> = overrides
                .iter()
                .zip(chosen)
                .map(|(o, i)| (o.label.clone(), o.values[*i].clone()))
                .collect();
            let mut extra = file.bands.mods.clone();
            if !overrides.is_empty() {
                let name = format!("sweep_{stem}_{n}");
                let dir = overlays.join(&name);
                let _ = std::fs::remove_dir_all(&dir);
                write_overlay(&dir, &name, game, &overrides, chosen)?;
                extra.push(dir);
            }
            let regs = registries_for(
                base,
                &opts.content_root,
                &opts.mods,
                &extra,
                &opts.scenario,
                "the mods of this combination",
            )?;
            let map = campaign::map_of(&file, &regs, &opts.scenario)?;
            let outcomes =
                campaign::run_file(&map, seed_base, seeds, turns, opts.jobs.max(1), &regs)
                    .with_context(|| format!("the combination {label}"))?;
            let assertions = campaign::evaluate(&file.bands, &outcomes)
                .map_err(|e| crate::output::in_file(e, &opts.scenario))?;
            let row = campaign_row(
                &label,
                regs.content_registry_hash,
                &outcomes,
                &assertions,
                Value::Object(picked),
            );
            writeln!(out, "{}", campaign_line(&row))?;
            rows.push(row);
        }
        Ok(())
    })();
    if opts.keep.is_none() {
        let _ = std::fs::remove_dir_all(&scratch);
    }
    result?;

    Ok(SweepReport {
        data: json!({
            "scenario": display_path(&opts.scenario),
            "campaign": file.campaign,
            "seeds": seeds,
            "seed_base": seed_base,
            "turns": turns,
            "kept": opts.keep.as_deref().map(display_path),
            "rows": rows,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn over(label: &str, values: &[i64]) -> Override {
        Override {
            label: label.to_string(),
            target: Target::Rules { file: "combat" },
            path: label.split('.').map(str::to_string).collect(),
            values: values.iter().map(|v| json!(v)).collect(),
        }
    }

    #[test]
    fn combinations_are_the_product_with_the_first_set_slowest() {
        assert_eq!(combinations(&[]), vec![Vec::<usize>::new()]);
        let all = combinations(&[over("a", &[1, 2]), over("b", &[7, 8, 9])]);
        assert_eq!(
            all,
            [[0, 0], [0, 1], [0, 2], [1, 0], [1, 1], [1, 2]].map(|c| c.to_vec())
        );
    }

    #[test]
    fn values_are_read_as_written() {
        assert_eq!(value_of("1.4"), json!(1.4));
        assert_eq!(value_of("3"), json!(3));
        assert_eq!(value_of("true"), json!(true));
        assert_eq!(value_of("\"Run\""), json!("Run"));
        assert_eq!(value_of("Run"), json!("Run"));
        assert_eq!(value_of("rome:line"), json!("rome:line"));
    }

    #[test]
    fn a_list_in_brackets_is_one_value() {
        assert_eq!(values_of("40, 80,120"), [json!(40), json!(80), json!(120)]);
        assert_eq!(
            values_of("[300,150],[300, 200]"),
            [json!([300, 150]), json!([300, 200])]
        );
        assert_eq!(
            values_of("rome:line,Run"),
            [json!("rome:line"), json!("Run")]
        );
        assert_eq!(values_of("1,,2")[1], json!(""));
    }

    #[test]
    fn a_scenario_field_is_set_by_keys_and_positions() {
        let file = json!({
            "seed": 3,
            "sides": [
                { "regiments": [{ "count": 80 }, { "count": 60, "position": [1, 2] }] },
                { "regiments": [] },
            ],
        });
        let path = |text: &str| -> Vec<String> { text.split('.').map(str::to_string).collect() };
        let mut edited = file.clone();
        assert_eq!(
            set_in_scenario(&mut edited, &path("sides.0.regiments.1.count"), json!(40)),
            Ok(true)
        );
        assert_eq!(edited["sides"][0]["regiments"][1]["count"], 40);
        assert_eq!(edited["sides"][0]["regiments"][0]["count"], 80);
        // A field the file does not write yet is added; a whole list or an
        // element of one is replaced.
        assert_eq!(
            set_in_scenario(
                &mut edited,
                &path("sides.1.ai_profile"),
                json!("rome:cautious")
            ),
            Ok(false)
        );
        assert_eq!(
            set_in_scenario(
                &mut edited,
                &path("sides.0.regiments.1.position"),
                json!([5, 6])
            ),
            Ok(true)
        );
        assert_eq!(
            set_in_scenario(
                &mut edited,
                &path("sides.0.regiments.1.position.0"),
                json!(9)
            ),
            Ok(true)
        );
        assert_eq!(
            edited["sides"][0]["regiments"][1]["position"],
            json!([9, 6])
        );
        // What is not there is named as far as the path was followed.
        let mut same = file.clone();
        for (text, missing) in [
            (
                "sides.2.regiments.0.count",
                "`sides.2` (the list has 2 of them)",
            ),
            (
                "sides.first.regiments",
                "`sides.first` (the list has 2 of them)",
            ),
            (
                "sides.1.regiments.0",
                "`sides.1.regiments.0` (the list has 0 of them)",
            ),
            ("sides.0.general.rank", "`sides.0.general`"),
            ("seed.low", "`seed.low`"),
        ] {
            assert_eq!(
                set_in_scenario(&mut same, &path(text), json!(1)),
                Err(missing.to_string()),
                "{text}"
            );
        }
        assert_eq!(same, file);
    }

    #[test]
    fn a_nested_field_is_set_inside_its_objects() {
        let mut object = Map::new();
        object.insert("id".to_string(), json!("rome:hastati"));
        set_at(
            &mut object,
            &["melee".to_string(), "attack".to_string()],
            json!(9),
        );
        set_at(
            &mut object,
            &["melee".to_string(), "defence".to_string()],
            json!(4),
        );
        set_at(&mut object, &["speed_walk".to_string()], json!(1.5));
        assert_eq!(
            Value::Object(object),
            json!({ "id": "rome:hastati", "melee": { "attack": 9, "defence": 4 }, "speed_walk": 1.5 })
        );
    }

    #[test]
    fn the_spread_is_the_standard_deviation() {
        assert_eq!(mean(&[]), 0.0);
        assert_eq!(spread(&[5.0]), 0.0);
        assert_eq!(mean(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]), 5.0);
        assert_eq!(spread(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]), 2.0);
    }
}
