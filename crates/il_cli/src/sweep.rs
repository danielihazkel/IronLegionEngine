//! `il_cli sweep` (T4-023, Agent Interface Spec §5.3, TDD §19,
//! REQ-AGT-013): one scenario over many seeds and over every combination
//! of content and rules overrides, with the outcome of each combination as
//! one row. It answers "what happens to this fight if the hastati walk
//! faster", which is most of balance work.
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

use crate::bands::{BandOptions, Bands, SeedOutcome, load_band_file, registries_for, run_file};
use crate::codes;
use crate::output::{CliError, ExitClass, bad_argument, display_path};

/// The most combinations one sweep runs.
pub const COMBINATION_CAP: usize = 256;
/// Seeds per combination of a plain scenario when `--seeds` is not given.
pub const DEFAULT_SEEDS: u32 = 10;

/// The content kinds an override may name, by their folder under
/// `content/`.
const KINDS: [(&str, KindTag); 11] = [
    ("units", KindTag::Unit),
    ("formations", KindTag::Formation),
    ("group_formations", KindTag::GroupFormation),
    ("factions", KindTag::Faction),
    ("zones", KindTag::Zone),
    ("maps", KindTag::Map),
    ("sprites", KindTag::SpriteSet),
    ("sounds", KindTag::SoundSet),
    ("abilities", KindTag::Ability),
    ("ai/actions", KindTag::AiActionSet),
    ("ai/profiles", KindTag::AiProfile),
];

/// The rules files, by their name under `content/rules/`.
const RULES: [(&str, KindTag); 8] = [
    ("movement", KindTag::RulesMovement),
    ("formation", KindTag::RulesFormation),
    ("combat", KindTag::RulesCombat),
    ("morale", KindTag::RulesMorale),
    ("fatigue", KindTag::RulesFatigue),
    ("general", KindTag::RulesGeneral),
    ("visibility", KindTag::RulesVisibility),
    ("battle_flow", KindTag::RulesBattleFlow),
];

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
    /// `<content id>.<field path>=v1,v2,…` or `rules.<file>.<field
    /// path>=v1,v2,…`, as written.
    pub sets: Vec<String>,
    /// Seeds run in parallel on this many OS threads.
    pub jobs: usize,
    /// Stop every seed here at the latest.
    pub max_ticks: Option<u32>,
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
        _ => false,
    }
}

/// A value as written on the command line: a number, `true`, `false`, a
/// quoted string, or anything else as the string it is.
fn value_of(text: &str) -> Value {
    parse_json5(text, FileId(0))
        .map(|v| v.to_json())
        .ok()
        .filter(|v| !v.is_object() && !v.is_array())
        .unwrap_or_else(|| Value::String(text.to_string()))
}

/// Reads one `--set` and checks it against the loaded content and the
/// kind's schema: the item (or the rules file) exists and the field is one
/// the schema has. A field that does not exist is `cli.unknown_override`;
/// a line that is not `<field>=<values>` is `cli.bad_argument`.
pub fn parse_override(spec: &str, regs: &Registries) -> anyhow::Result<Override> {
    let shape = || {
        bad_argument(format!(
            "--set {spec}: write `<content id>.<field>=<v1,v2,…>` or `rules.<file>.<field>=<v1,v2,…>`"
        ))
    };
    let (field, values) = spec.split_once('=').ok_or_else(shape)?;
    let values: Vec<Value> = values.split(',').map(|v| value_of(v.trim())).collect();
    if values.iter().any(|v| v.as_str() == Some("")) {
        return Err(shape());
    }
    let (target, kind, path): (Target, KindTag, Vec<String>) = match field.strip_prefix("rules.") {
        Some(rest) => {
            let mut parts = rest.split('.');
            let name = parts.next().unwrap_or_default();
            let (file, kind) = RULES.iter().find(|(f, _)| *f == name).ok_or_else(|| {
                unknown(format!(
                    "--set {spec}: there is no rules file `{name}`; the files are {}",
                    RULES.map(|(f, _)| f).join(", ")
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
            let found: Vec<&(&str, KindTag)> = KINDS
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

/// A file that is a band file (it has a `bands` block) or a plain scenario.
fn load(path: &Path, regs: &Arc<Registries>) -> anyhow::Result<(Scenario, Bands)> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading the scenario {}", path.display()))?;
    let banded = parse_json5(&text, FileId(0))
        .map(|v| v.to_json().get("bands").is_some())
        .unwrap_or(false);
    if banded {
        return load_band_file(path);
    }
    let scenario = crate::load_scenario(path)?;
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
    let overrides = opts
        .sets
        .iter()
        .map(|spec| parse_override(spec, &base))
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
    let (scenario, mut bands) = load(&opts.scenario, &base)?;
    if let Some(seed_base) = opts.seed_base {
        bands.seed_base = seed_base;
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
    let scratch = std::env::temp_dir().join(format!("il_sweep_{}", std::process::id()));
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
            if !overrides.is_empty() {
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
            let outcomes = run_file(&scenario, &bands, &run, &regs)?;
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
