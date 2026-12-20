//! The campaign's checks of `il_cli accept` (T5-073, Agent Interface Spec
//! §10): the map is what its script makes, the campaign reproduces itself,
//! the engine plays it with no order refused, a battle of it is resolved
//! each of the three ways, and its bands hold. They run over the campaign
//! maps the manifest names under `campaigns`; a game that names none has
//! five skipped rows and is otherwise checked as before.
//!
//! Each is the engine's own: `campaign map check` as the command builds a
//! script, the determinism of [`crate::checks`], the play protocol as an
//! agent speaks it, and the campaign band harness.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use il_data::{ContentId, Registries};
use il_sim_campaign::CampaignWorld;
use serde_json::{Value, json};

use super::{
    Done, MANIFEST, NEEDS_CONTENT, Run, count_of, diagnostics_of, errors, json5_files, pool,
};
use crate::campaign_bands::{CampaignBandOptions, run_bands};
use crate::checks;
use crate::codes;
use crate::output::{DiagnosticOut, display_path};
use crate::play::{Line, Protocol, TICK_CAP};

/// Why the five rows are skipped for a game with no campaign.
pub(super) const NO_CAMPAIGN: &str = "the game's accept.json5 names no campaign (`campaigns`)";
/// Why the later four are skipped when the manifest's campaigns are none
/// of the content's.
const NONE_KNOWN: &str = "no campaign the manifest names is in the content: see `campaign_map`";
/// `--quick`: the turns the engine plays alone, and a band file's.
pub(super) const QUICK_TURNS: u32 = 6;
/// The seed the engine's own runs start from.
const SEED: u64 = 1;
/// The turns a march may take before its battle waits.
const MARCH_TURNS: u32 = 8;
/// Where a game keeps its campaign map scripts.
const SCRIPTS: &str = "maps_src/campaign";

/// The distinct tracks the content's music sets name.
pub(super) fn music_tracks(regs: &Registries) -> usize {
    let mut tracks = BTreeSet::new();
    for (_, set) in regs.music_sets.iter() {
        let s = &set.states;
        for list in [
            &s.menu,
            &s.campaign,
            &s.battle_calm,
            &s.battle_fight,
            &s.victory,
            &s.defeat,
        ] {
            tracks.extend(list.iter().cloned());
        }
    }
    tracks.len()
}

/// The campaigns the manifest names.
///
/// The functions that find them answer `Err` with the note of a skipped
/// row: why the check has nothing to run on.
struct Named {
    regs: Arc<Registries>,
    /// Those the content has.
    maps: Vec<ContentId>,
    /// One diagnostic for each it has not.
    unknown: Vec<DiagnosticOut>,
}

fn named(run: &Run<'_>) -> Result<Named, &'static str> {
    let Some(regs) = run.regs.clone() else {
        return Err(NEEDS_CONTENT);
    };
    let names = run.manifest.campaigns.as_deref().unwrap_or_default();
    if names.is_empty() {
        return Err(NO_CAMPAIGN);
    }
    let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
    have.sort_unstable();
    let mut maps = Vec::new();
    let mut unknown = Vec::new();
    for name in names {
        match ContentId::new(name) {
            Ok(id) if regs.campaign_maps.lookup(&id).is_some() => {
                if !maps.contains(&id) {
                    maps.push(id);
                }
            }
            _ => unknown.push(
                DiagnosticOut::error(
                    il_data::codes::UNKNOWN_REFERENCE,
                    if have.is_empty() {
                        format!(
                            "{MANIFEST} names the campaign `{name}`, and the content has no campaign map"
                        )
                    } else {
                        format!(
                            "{MANIFEST} names the campaign `{name}`, and the content's campaign maps are {}",
                            have.join(", ")
                        )
                    },
                )
                .file(&run.manifest_path),
            ),
        }
    }
    Ok(Named {
        regs,
        maps,
        unknown,
    })
}

/// The maps of the later four checks: none when the manifest's are all
/// unknown, which `campaign_map` reports.
fn playable(run: &Run<'_>) -> Result<(Arc<Registries>, Vec<ContentId>), &'static str> {
    let named = named(run)?;
    if named.maps.is_empty() {
        return Err(NONE_KNOWN);
    }
    Ok((named.regs, named.maps))
}

fn turns(run: &Run<'_>) -> u32 {
    if run.opts.quick {
        QUICK_TURNS.min(run.manifest.campaign_turns)
    } else {
        run.manifest.campaign_turns
    }
}

fn quick_note(run: &Run<'_>, what: &str) -> Option<String> {
    run.opts.quick.then(|| format!("quick: {what}"))
}

/// A built map without its heading: the comment lines that name the
/// script as the command line gave it (`game/maps_src/…` from the
/// repository, another spelling from elsewhere), and so are no part of
/// what the script makes.
fn body(text: &str) -> impl Iterator<Item = &str> {
    text.lines().skip_while(|line| line.starts_with("//"))
}

/// The same map whatever a checkout did to its line ends (`lines` drops
/// them) and wherever its script was applied from.
fn same_map(a: &str, b: &str) -> bool {
    body(a).eq(body(b))
}

/// `campaign_map`: every campaign map script of the game builds without a
/// diagnostic, and the map in the content is what it makes.
pub(super) fn check_map(run: &Run<'_>) -> Done {
    let named = match named(run) {
        Ok(named) => named,
        Err(note) => return Done::skipped(note),
    };
    let mut diagnostics = named.unknown;
    let mut rows = Vec::new();
    let mut made = BTreeSet::new();
    let mut stale = 0usize;
    let open = |what: String| {
        crate::campaign_map::open(&crate::map::Source {
            what,
            content_root: run.game().to_path_buf(),
            mods: run.mods().to_vec(),
        })
    };
    // What the build found, with a warning held as an error: a map is
    // accepted with none.
    let take = |found: &[DiagnosticOut], from: &Path, diagnostics: &mut Vec<DiagnosticOut>| {
        let warnings = found.iter().filter(|d| d.severity == "warning").count();
        let had_errors = errors(found) > 0;
        diagnostics.extend(found.iter().filter(|d| d.severity != "note").cloned());
        if !had_errors && warnings > 0 {
            diagnostics.push(
                DiagnosticOut::error(
                    codes::WARNINGS_DENIED,
                    format!(
                        "{}: {}: a campaign map is accepted with none",
                        display_path(from),
                        count_of(warnings, "warning")
                    ),
                )
                .file(from),
            );
        }
        (errors(found), warnings)
    };
    for script in json5_files(&run.game().join(SCRIPTS)) {
        let opened = match open(script.to_string_lossy().into_owned()) {
            Ok(opened) => opened,
            Err(e) => {
                diagnostics.extend(diagnostics_of(&e, &script));
                rows.push(json!({ "script": display_path(&script), "built": false }));
                continue;
            }
        };
        let (errors, warnings) = take(&opened.found, &script, &mut diagnostics);
        let item = opened.id.split_once(':').map_or("", |(_, item)| item);
        let file = run
            .game()
            .join("content/campaign")
            .join(format!("{item}.json5"));
        // A script with errors made no map to compare with.
        let is_stale = opened.text.as_deref().is_some_and(|text| {
            !std::fs::read_to_string(&file).is_ok_and(|have| same_map(text, &have))
        });
        if is_stale {
            stale += 1;
            diagnostics.push(
                DiagnosticOut::error(
                    codes::CAMPAIGN_MAP_STALE,
                    format!(
                        "{} is not what {} makes: run `il_cli campaign map apply {} --out {}`",
                        display_path(&file),
                        display_path(&script),
                        display_path(&script),
                        display_path(run.game())
                    ),
                )
                .file(&file),
            );
        }
        rows.push(json!({
            "map": opened.id,
            "script": display_path(&script),
            "built": opened.text.is_some(),
            "provinces": opened.layout.provinces.len(),
            "errors": errors,
            "warnings": warnings,
            "stale": is_stale,
        }));
        made.insert(opened.id);
    }
    let scripts = rows.len();
    // A campaign the manifest names that no script of the game makes is
    // held to what its geometry shows.
    for map in named.maps.iter().filter(|m| !made.contains(m.as_str())) {
        match open(map.as_str().to_string()) {
            Ok(opened) => {
                let (errors, warnings) = take(&opened.found, &run.manifest_path, &mut diagnostics);
                rows.push(json!({
                    "map": opened.id,
                    "script": Value::Null,
                    "provinces": opened.layout.provinces.len(),
                    "errors": errors,
                    "warnings": warnings,
                }));
            }
            Err(e) => diagnostics.extend(diagnostics_of(&e, &run.manifest_path)),
        }
    }
    let failed = errors(&diagnostics);
    let mut done = Done::new(
        failed > 0,
        if failed == 0 {
            format!(
                "{}, {} built again from {}: the content's own, no diagnostic",
                count_of(rows.len(), "campaign map"),
                scripts,
                if scripts == 1 {
                    "its script"
                } else {
                    "their scripts"
                }
            )
        } else {
            format!(
                "{}: {failed} errors, {stale} not what the script makes",
                count_of(rows.len(), "campaign map")
            )
        },
    )
    .count("maps", rows.len())
    .count("scripts", scripts)
    .count("stale", stale)
    .count("errors", failed);
    done.detail = json!({ "maps": rows });
    done.diagnostics = diagnostics;
    done
}

/// `campaign_determinism`: each campaign played twice from its start and
/// once through a restore at the midpoint, the hash equal after every
/// turn.
pub(super) fn check_determinism(run: &Run<'_>) -> Done {
    let (regs, maps) = match playable(run) {
        Ok(found) => found,
        Err(note) => return Done::skipped(note),
    };
    let turns = turns(run);
    let manifest = run.manifest_path.as_path();
    let results = pool(&maps, run.opts.jobs, |map| {
        checks::campaign_determinism(manifest, map, SEED, turns, &regs)
    });
    let mut diagnostics = Vec::new();
    let mut rows = Vec::new();
    for (map, result) in maps.iter().zip(results) {
        match result {
            Ok(d) => rows.push(json!({
                "campaign": map.as_str(),
                "turns": d.turns,
                "snapshot_at": d.snapshot_at,
                "hash": d.hash.to_string(),
                "equal": true,
            })),
            Err(e) => {
                rows.push(json!({ "campaign": map.as_str(), "equal": false }));
                diagnostics.extend(diagnostics_of(&e, &run.manifest_path));
            }
        }
    }
    let failed = rows.iter().filter(|r| r["equal"] == false).count();
    let mut done = Done::new(
        failed > 0,
        if failed == 0 {
            format!(
                "{}, {turns} turns each twice from the start and through a restore at the midpoint: equal",
                count_of(rows.len(), "campaign")
            )
        } else {
            format!("{failed} of {} campaigns do not reproduce", rows.len())
        },
    )
    .count("campaigns", rows.len())
    .count("turns", turns as usize)
    .count("failed", failed);
    done.note = quick_note(run, &format!("{turns} turns a campaign"));
    done.detail = json!({ "seed": SEED, "campaigns": rows });
    done.diagnostics = diagnostics;
    done
}

/// `campaign_ai`: the engine as every faction for the manifest's turns,
/// and the rules refuse none of its orders.
pub(super) fn check_ai(run: &Run<'_>) -> Done {
    let (regs, maps) = match playable(run) {
        Ok(found) => found,
        Err(note) => return Done::skipped(note),
    };
    let turns = turns(run);
    let results = pool(&maps, run.opts.jobs, |map| {
        let mut world = checks::campaign_start(map, SEED, &regs)?;
        let played = checks::campaign_turns(&mut world, turns)?;
        Ok::<_, anyhow::Error>((played, world.hash()))
    });
    let mut diagnostics = Vec::new();
    let mut rows = Vec::new();
    let mut refused = 0usize;
    for (map, result) in maps.iter().zip(results) {
        match result {
            Ok((played, hash)) => {
                refused += played.refused.len();
                // The first few say what is wrong; the detail has them all.
                for (turn, faction, reason) in played.refused.iter().take(5) {
                    diagnostics.push(
                        DiagnosticOut::error(
                            codes::CAMPAIGN_ORDER_REFUSED,
                            format!(
                                "{map}: turn {turn}: an order of {faction} was refused: {reason}"
                            ),
                        )
                        .file(&run.manifest_path),
                    );
                }
                rows.push(json!({
                    "campaign": map.as_str(),
                    "turns": turns,
                    "hash": hash.to_string(),
                    "refused": played.refused.iter().map(|(turn, faction, reason)| json!({
                        "turn": turn,
                        "faction": faction.as_str(),
                        "reason": reason,
                    })).collect::<Vec<_>>(),
                }));
            }
            Err(e) => {
                rows.push(json!({ "campaign": map.as_str(), "played": false }));
                diagnostics.extend(diagnostics_of(&e, &run.manifest_path));
            }
        }
    }
    let failed = !diagnostics.is_empty();
    let mut done = Done::new(
        failed,
        if failed {
            format!(
                "{}, {turns} turns with the engine as every faction: {refused} orders refused",
                count_of(rows.len(), "campaign")
            )
        } else {
            format!(
                "{}, {turns} turns with the engine as every faction: no order refused",
                count_of(rows.len(), "campaign")
            )
        },
    )
    .count("campaigns", rows.len())
    .count("turns", turns as usize)
    .count("refused", refused);
    done.note = quick_note(run, &format!("{turns} turns a campaign"));
    done.detail = json!({ "seed": SEED, "campaigns": rows });
    done.diagnostics = diagnostics;
    done
}

/// A march that may open a battle: an army of a power next to a province
/// something defends and its faction does not hold.
struct March {
    faction: ContentId,
    army: u32,
    from: String,
    to: String,
}

/// Every such march at the campaign's start, in the order of the armies
/// and of each province's neighbours. Whether the rules allow one (a power
/// at peace may not enter another's land) is the order's own answer.
fn marches(world: &CampaignWorld) -> Vec<March> {
    let provinces = &world.map().provinces;
    let mut all = Vec::new();
    for army in world.armies() {
        let faction = &world.factions()[usize::from(army.faction.0)];
        if faction.rebels {
            continue;
        }
        let here = &provinces[usize::from(army.province.0)];
        for edge in &here.neighbours {
            if world
                .battle_at(army.id, il_core::ProvinceId(edge.to))
                .is_some()
            {
                all.push(March {
                    faction: world.faction_content(army.faction).clone(),
                    army: u32::from(army.id.0),
                    from: here.id.clone(),
                    to: edge.province.clone(),
                });
            }
        }
    }
    all
}

/// One request of the play protocol; a refusal is its code and message.
fn ask(protocol: &mut Protocol, request: Value) -> Result<Value, String> {
    let response = serde_json::to_value(protocol.handle(&Line::Text(request.to_string())))
        .unwrap_or(Value::Null);
    if response["ok"] == true {
        Ok(response)
    } else {
        Err(format!(
            "`{}` was refused: {}: {}",
            request["request"].as_str().unwrap_or("request"),
            response["error"]["code"].as_str().unwrap_or("no code"),
            response["error"]["message"]
                .as_str()
                .unwrap_or("no message")
        ))
    }
}

/// The waiting battle resolved by `mode` (from the mark `battle` for every
/// way after the first), and the turn after it played: what the result's
/// winner was.
fn resolve(protocol: &mut Protocol, mode: &str, first: bool) -> Result<Value, String> {
    if !first {
        ask(protocol, json!({ "request": "restore", "name": "battle" }))?;
    }
    let answered = ask(protocol, json!({ "request": "resolve", "mode": mode }))?;
    let mut result = answered.get("result").cloned().unwrap_or(Value::Null);
    let mut ticks = Value::Null;
    if mode == "Play" {
        // The engine fights both sides: the agent's are handed to it.
        let agents: Vec<u64> = answered["players"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["controller"] == "agent")
            .filter_map(|p| p["player"].as_u64())
            .collect();
        for player in agents {
            ask(
                protocol,
                json!({ "request": "command", "player": player,
                        "kind": { "TransferControl": { "from": player, "to": 255 } } }),
            )?;
        }
        let fought = ask(
            protocol,
            json!({ "request": "step", "until": { "phase": "Ended" },
                    "max_ticks": TICK_CAP, "events": "none" }),
        )?;
        if fought["phase"] != "Ended" {
            return Err(format!(
                "the battle did not end within {TICK_CAP} ticks (it stands in the phase {})",
                fought["phase"]
            ));
        }
        ticks = fought["tick"].clone();
        let applied = ask(protocol, json!({ "request": "result" }))?;
        result = applied.get("result").cloned().unwrap_or(Value::Null);
    }
    let after = ask(protocol, json!({ "request": "end_turn" }))?;
    Ok(json!({
        "mode": mode,
        "winner": result.get("winner").cloned().unwrap_or(Value::Null),
        "ticks": ticks,
        "then": { "turn": after["turn"], "waiting": after["waiting"] },
    }))
}

/// A session of `march`'s faction with the march ordered; a refusal is
/// the order's code and message.
fn ordered(regs: &Arc<Registries>, map: &ContentId, march: &March) -> Result<Protocol, String> {
    let mut protocol = Protocol::new(regs.clone());
    let faction = march.faction.as_str();
    ask(
        &mut protocol,
        json!({ "request": "load", "campaign": map.as_str(), "faction": faction, "seed": SEED }),
    )?;
    ask(
        &mut protocol,
        json!({ "request": "command", "faction": faction,
                "kind": { "MoveArmy": { "army": march.army, "to": march.to } } }),
    )?;
    Ok(protocol)
}

/// One campaign's battle: the first march the rules allow, the wait, the
/// ways. With no such march the detail's `march` is null.
fn battle_of(regs: &Arc<Registries>, map: &ContentId, modes: &[&str]) -> (Value, Vec<String>) {
    let world = match checks::campaign_start(map, SEED, regs) {
        Ok(world) => world,
        Err(e) => return (json!({ "campaign": map.as_str() }), vec![format!("{e:#}")]),
    };
    let mut refused = Vec::new();
    let mut found = None;
    for march in marches(&world) {
        match ordered(regs, map, &march) {
            Ok(protocol) => {
                found = Some((march, protocol));
                break;
            }
            Err(why) => refused.push(json!({
                "faction": march.faction.as_str(),
                "army": march.army,
                "to": march.to,
                "why": why,
            })),
        }
    }
    let Some((march, mut protocol)) = found else {
        return (
            json!({ "campaign": map.as_str(), "march": Value::Null, "refused": refused }),
            Vec::new(),
        );
    };
    let mut detail = json!({
        "campaign": map.as_str(),
        "march": {
            "faction": march.faction.as_str(),
            "army": march.army,
            "from": march.from,
            "to": march.to,
        },
        "refused": refused,
    });
    let faction = march.faction.as_str();
    let opening = (|| {
        for _ in 0..MARCH_TURNS {
            let ended = ask(&mut protocol, json!({ "request": "end_turn" }))?;
            if ended["waiting"]["for"] == "battle" {
                ask(
                    &mut protocol,
                    json!({ "request": "snapshot", "name": "battle" }),
                )?;
                return Ok(ended["waiting"]["battle"].clone());
            }
        }
        Err(format!(
            "the army's march came to no battle of {faction} within {MARCH_TURNS} turns"
        ))
    })();
    match opening {
        Ok(battle) => detail["battle"] = battle,
        Err(e) => return (detail, vec![format!("the march: {e}")]),
    }
    let mut faults = Vec::new();
    let mut ways = Vec::new();
    for (i, mode) in modes.iter().enumerate() {
        match resolve(&mut protocol, mode, i == 0) {
            Ok(way) => ways.push(way),
            Err(e) => {
                ways.push(json!({ "mode": mode, "failed": true }));
                faults.push(format!("{mode}: {e}"));
            }
        }
    }
    detail["ways"] = Value::Array(ways);
    (detail, faults)
}

/// `campaign_battle`: a power's army marched into a defended province,
/// and the battle that waits resolved by the formula, by a simulated
/// battle and by a battle fought in the play session, each applied and
/// the turn after it played.
pub(super) fn check_battle(run: &Run<'_>) -> Done {
    let (regs, maps) = match playable(run) {
        Ok(found) => found,
        Err(note) => return Done::skipped(note),
    };
    let modes: &[&str] = if run.opts.quick {
        &["Statistical"]
    } else {
        &["Statistical", "Simulated", "Play"]
    };
    let results = pool(&maps, run.opts.jobs, |map| battle_of(&regs, map, modes));
    let mut diagnostics = Vec::new();
    let mut rows = Vec::new();
    let mut ways = 0usize;
    for (map, (detail, faults)) in maps.iter().zip(results) {
        if detail.get("march").is_some_and(Value::is_null) {
            diagnostics.push(
                DiagnosticOut::error(
                    codes::CAMPAIGN_NO_BATTLE,
                    format!(
                        "{map}: at the start no army of a power can march into a province that something defends and its faction does not hold{}",
                        match detail["refused"].as_array().map_or(0, Vec::len) {
                            0 => String::new(),
                            n => format!(
                                " ({n} refused: a power at peace may not enter another's land)"
                            ),
                        }
                    ),
                )
                .file(&run.manifest_path),
            );
        }
        for fault in faults {
            diagnostics.push(
                DiagnosticOut::error(codes::CAMPAIGN_BATTLE_UNRESOLVED, format!("{map}: {fault}"))
                    .file(&run.manifest_path),
            );
        }
        ways += detail["ways"].as_array().map_or(0, |all| {
            all.iter().filter(|w| w.get("failed").is_none()).count()
        });
        rows.push(detail);
    }
    let none = rows
        .iter()
        .filter(|r| r.get("march").is_some_and(Value::is_null))
        .count();
    let mut done = Done::new(
        !diagnostics.is_empty(),
        if diagnostics.is_empty() {
            format!(
                "{}, a battle of each resolved {} and the turn after it played",
                count_of(rows.len(), "campaign"),
                match modes.len() {
                    1 => "by the formula".to_string(),
                    n => format!("{n} ways (the formula, simulated, fought in a play session)"),
                }
            )
        } else {
            format!(
                "{}: {none} with no battle a power can reach, {} resolutions that did not carry through",
                count_of(rows.len(), "campaign"),
                diagnostics.len() - none
            )
        },
    )
    .count("campaigns", rows.len())
    .count("ways", ways);
    done.note = quick_note(run, "the formula alone");
    done.detail = json!({ "seed": SEED, "campaigns": rows });
    done.diagnostics = diagnostics;
    done
}

/// `campaign_bands`: the campaign band files of the game hold.
pub(super) fn check_bands(run: &Run<'_>) -> Done {
    if let Err(note) = playable(run) {
        return Done::skipped(note);
    }
    let quick = run.opts.quick;
    let mut text = Vec::new();
    let mut diagnostics = run.files.campaign_bands_missing.clone();
    let mut folders = Vec::new();
    let (mut files, mut passed, mut failed, mut skipped) = (0usize, 0u32, 0u32, 0u32);
    for root in &run.files.campaign_band_roots {
        let mut opts = CampaignBandOptions::new(root.clone());
        opts.seeds = quick.then_some(1);
        opts.turns = quick.then_some(QUICK_TURNS);
        opts.jobs = run.opts.jobs;
        opts.content_root = run.game().to_path_buf();
        opts.mods = run.mods().to_vec();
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
                            diagnostics.push(
                                DiagnosticOut::error(
                                    codes::BAND_NOT_HELD,
                                    format!(
                                        "{}: {}: held in {} of {} seeds, needs {}",
                                        file.file,
                                        a.name,
                                        a.held,
                                        a.seeds,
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
    let table = run.out_dir.join("campaign_bands.txt");
    let _ = std::fs::write(&table, &text);
    let mut done = Done::new(
        !diagnostics.is_empty(),
        if quick {
            format!(
                "{} ran one seed for {QUICK_TURNS} turns",
                count_of(files, "campaign band file")
            )
        } else {
            format!(
                "{}: {} held, {failed} did not, {skipped} inactive",
                count_of(files, "campaign band file"),
                count_of(passed as usize, "assertion")
            )
        },
    )
    .count("files", files);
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
        "table": display_path(&table),
        "folders": folders,
    });
    done.diagnostics = diagnostics;
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map is its script's whatever path the script was applied by and
    /// whatever line ends the checkout wrote; a changed province is not.
    #[test]
    fn a_map_is_compared_without_its_heading_and_line_ends() {
        let made = "// Made by `il_cli campaign map apply C:/x/game/maps_src/campaign/m.json5`;\n// change the script.\n{\n  id: \"a:m\",\n}\n";
        let kept = "// Made by `il_cli campaign map apply game/maps_src/campaign/m.json5`;\r\n// change the script.\r\n{\r\n  id: \"a:m\",\r\n}\r\n";
        assert!(same_map(made, kept));
        assert!(!same_map(made, &kept.replace("a:m", "a:n")));
        // A comment inside the map is the map's.
        assert!(!same_map(made, &made.replace("{\n", "{\n  // edited\n")));
    }
}
