//! Content validation of the flagship game (REQ-TEST-005, T1-027) and the
//! exit-code semantics of `il_cli validate`.

use il_cli::validate::{ValidateOptions, validate};

#[test]
fn flagship_content_validates_clean() {
    let mut out = Vec::new();
    let report = validate(
        &ValidateOptions {
            roots: vec![il_tests::game_root()],
            deny_warnings: true,
            verbose: true,
        },
        &mut out,
    )
    .expect("validate runs");
    let text = String::from_utf8(out).unwrap();
    assert_eq!(report.errors, 0, "{text}");
    assert_eq!(report.warnings, 0, "{text}");
    assert_eq!(report.mods, vec!["rome".to_string()]);
    assert!(report.ok(false));
    assert!(text.contains("0 errors, 0 warnings in 1 mod"), "{text}");
    assert!(
        text.contains("content hash"),
        "verbose prints the hashes: {text}"
    );
}

#[test]
fn a_broken_mod_reports_every_error_with_its_line() {
    let mut out = Vec::new();
    let roots = vec![
        il_tests::game_root(),
        il_tests::workspace_root().join("tests/fixtures"),
    ];
    let report = validate(
        &ValidateOptions {
            roots,
            deny_warnings: false,
            verbose: false,
        },
        &mut out,
    )
    .expect("validate runs");
    let text = String::from_utf8(out).unwrap();
    assert_eq!(report.errors, 3, "{text}");
    assert!(!report.ok(false));
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("badmod/content/units/broken.json5:4:3 category:")),
        "{text}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("badmod/content/units/broken.json5:7:3 armour:")),
        "{text}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("badmod/content/units/broken.json5:10:3 amour:")),
        "{text}"
    );
    assert!(
        text.contains("3 errors, 0 warnings in 2 mods (order: rome, badmod)"),
        "{text}"
    );
}

/// Every `.json5` under `dir`, recursively, sorted.
fn json5_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("readable entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            json5_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "json5") {
            out.push(path);
        }
    }
}

const SCENARIO_SCHEMA: &str = include_str!("../../docs/schemas/scenario.schema.json");

/// T3-002: every scenario file under `tests/scenarios/` (the band files
/// included) validates against `docs/schemas/scenario.schema.json`.
#[test]
fn scenario_files_match_the_scenario_schema() {
    let mut files = Vec::new();
    json5_files(&il_tests::scenario_dir(), &mut files);
    assert!(files.len() >= 15, "found {} scenario files", files.len());
    let mut failures = Vec::new();
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let value = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .to_json();
        for line in il_data::schema::validate_free(SCENARIO_SCHEMA, &value) {
            failures.push(format!("{}: {line}", path.display()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// T3-002 (SIM-FORM-012): a regiment is the `unit_type` + `count` shorthand
/// or a `units` composition, never both; the composition may repeat a unit
/// type (every entry is its own group).
#[test]
fn scenario_schema_accepts_compositions_and_rejects_both_forms() {
    let scenario = |regiment: &str| -> serde_json::Value {
        serde_json::from_str(&format!(
            r#"{{ "map_id": "rome:test_field", "seed": 1, "sides": [ {{
                "faction": "rome:rome", "player": 0,
                "general": {{ "unit_type": "rome:general" }},
                "regiments": [ {regiment} ] }} ] }}"#
        ))
        .unwrap()
    };
    let ok = |regiment: &str| il_data::schema::validate_free(SCENARIO_SCHEMA, &scenario(regiment));
    assert!(ok(r#"{ "id": 1, "unit_type": "rome:hastati", "count": 120 }"#).is_empty());
    let mixed = r#"{ "id": 1, "units": [ { "unit_type": "rome:velites", "count": 40 },
        { "unit_type": "rome:hastati", "count": 100, "experience": 2 },
        { "unit_type": "rome:hastati", "count": 20 } ] }"#;
    assert!(ok(mixed).is_empty(), "{:?}", ok(mixed));
    let both = r#"{ "id": 1, "unit_type": "rome:hastati", "count": 120,
        "units": [ { "unit_type": "rome:velites", "count": 40 } ] }"#;
    assert!(!ok(both).is_empty(), "both forms must be rejected");
    assert!(
        !ok(r#"{ "id": 1, "units": [] }"#).is_empty(),
        "an empty composition"
    );
    assert!(!ok(r#"{ "id": 1 }"#).is_empty(), "neither form");
    assert!(
        !ok(r#"{ "id": 1, "units": [ { "unit_type": "rome:velites", "count": 0 } ] }"#).is_empty(),
        "a zero count"
    );
}

fn schema_text(name: &str) -> String {
    let path = il_tests::workspace_root().join(format!("docs/schemas/{name}.schema.json"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn json5_value(text: &str) -> serde_json::Value {
    il_data::json5::parse_json5(text, il_data::json5::FileId(0))
        .unwrap()
        .to_json()
}

/// T4-001: every worked example under `docs/schemas/examples/` validates
/// against the schema its file name starts with (`cli-output.run.json` is
/// checked against `cli-output.schema.json`), so the examples the Agent
/// Interface Spec points at cannot drift from the schemas.
#[test]
fn schema_examples_match_their_schemas() {
    let dir = il_tests::workspace_root().join("docs/schemas/examples");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let schema = name.split('.').next().unwrap();
        seen.insert(schema.to_string());
        let text = std::fs::read_to_string(path).unwrap();
        // A `.jsonl` example is a session: every line is a value of the
        // schema (T4-002, `play.session.jsonl`).
        let values: Vec<serde_json::Value> = if name.ends_with(".jsonl") {
            text.lines()
                .enumerate()
                .map(|(i, l)| {
                    serde_json::from_str(l).unwrap_or_else(|e| panic!("{name} line {}: {e}", i + 1))
                })
                .collect()
        } else if name.ends_with(".json5") {
            vec![json5_value(&text)]
        } else {
            vec![serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))]
        };
        let schema_text = schema_text(schema);
        for (i, value) in values.iter().enumerate() {
            let found = il_data::schema::validate_free(&schema_text, value);
            // A session shows wrong requests too: the line a response
            // refuses as unreadable must be one the schema refuses.
            let refused = values.get(i + 1).is_some_and(|next| {
                matches!(
                    next["error"]["code"].as_str(),
                    Some("play.bad_request" | "play.unknown_request" | "play.bad_field")
                )
            });
            if refused && value.get("v").is_none() {
                if found.is_empty() {
                    failures.push(format!("{name} [{}]: refused, yet valid", i + 1));
                }
                continue;
            }
            for line in found {
                failures.push(format!("{name} [{}]: {line}", i + 1));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for schema in [
        "accept",
        "accept-report",
        "app-script",
        "audio-log",
        "campaign-bands",
        "campaign-map",
        "campaign-map-plot",
        "campaign-map-script",
        "capture",
        "cli-output",
        "contact-sheet",
        "map-plot",
        "map-script",
        "music-recipe",
        "music-set",
        "observation",
        "perf-report",
        "play",
        "plot",
        "shots",
        "sound-recipe",
        "sprite-recipe",
        "widget-tree",
    ] {
        assert!(seen.contains(schema), "no example for {schema}.schema.json");
    }
}

/// T4-002: the worked play session of the Agent Interface Spec §6.6 holds
/// together beyond each line's shape: requests and responses alternate and
/// answer each other, the inline setup is a scenario file's content, every
/// observation is one, and the `fair` mark only ever goes from true to false.
#[test]
fn the_worked_play_session_is_a_session() {
    let text = std::fs::read_to_string(
        il_tests::workspace_root().join("docs/schemas/examples/play.session.jsonl"),
    )
    .unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len() % 2, 0, "a request and a response per pair");
    let observation = schema_text("observation");
    let mut names = std::collections::BTreeSet::new();
    let mut fair = true;
    for pair in lines.chunks(2) {
        let (request, response) = (&pair[0], &pair[1]);
        assert!(request.get("v").is_none(), "{request}");
        assert_eq!(response["v"], 1, "{response}");
        assert_eq!(request["id"], response["id"]);
        let name = request["request"].as_str().unwrap();
        if response["ok"] == true {
            assert_eq!(response["request"], name, "{response}");
            names.insert(name.to_string());
        }
        if let Some(setup) = request.get("setup") {
            let found = il_data::schema::validate_free(SCENARIO_SCHEMA, setup);
            assert!(found.is_empty(), "{}", found.join("\n"));
        }
        if let Some(o) = response.get("observation") {
            let found = il_data::schema::validate_free(&observation, o);
            assert!(found.is_empty(), "{}", found.join("\n"));
            assert_eq!(o["tick"], response["tick"]);
            assert_eq!(o["hash"], response["hash"]);
            let debug = request["as"] == "debug";
            assert_eq!(o["view"], if debug { "debug" } else { "fair" });
        }
        let now = response["fair"].as_bool().unwrap();
        assert!(fair || !now, "the fair mark came back: {response}");
        let ends = request["as"] == "debug" || (name == "restore" && response["ok"] == true);
        assert!(!(ends && now), "{name} must end the fair mark: {response}");
        fair = now;
    }
    for name in [
        "load", "step", "command", "observe", "snapshot", "restore", "record", "quit",
    ] {
        assert!(names.contains(name), "the session never shows `{name}`");
    }
}

/// T4-002: what the play and observation schemas must refuse. The fair
/// view's "never contains" list (Agent Interface Spec §6.4) is in the
/// schema, so an observation that leaks is not a valid observation.
#[test]
fn play_and_observation_schemas_reject_what_the_spec_forbids() {
    let example = |name: &str| -> serde_json::Value {
        serde_json::from_str(
            &std::fs::read_to_string(
                il_tests::workspace_root()
                    .join("docs/schemas/examples")
                    .join(name),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let observation = schema_text("observation");
    let bad =
        |value: &serde_json::Value| !il_data::schema::validate_free(&observation, value).is_empty();
    let fair = example("observation.fair.json");
    let debug = example("observation.debug.json");
    assert!(!bad(&fair) && !bad(&debug));

    // A fair view with a plan, an exact fatigue, a path, or no player.
    let mut v = fair.clone();
    v["plans"] = debug["plans"].clone();
    assert!(bad(&v), "plans in a fair view");
    for key in [
        "fatigue",
        "integrity",
        "energy",
        "rout_count",
        "los_radius",
        "seen_by",
        "path",
    ] {
        let mut v = fair.clone();
        v["regiments"][0][key] = debug["regiments"][0][key].clone();
        assert!(bad(&v), "`{key}` on a regiment of a fair view");
    }
    let mut v = fair.clone();
    v["as"] = serde_json::Value::Null;
    assert!(bad(&v), "a fair view of nobody");
    // An enemy in view carries nothing but what its sprites show.
    for key in [
        "morale",
        "morale_state",
        "fatigue_state",
        "order",
        "engaged",
        "initial",
        "groups",
        "formation",
        "ranks",
        "files",
        "fire",
        "volleys",
        "abilities",
        "statuses",
    ] {
        let mut v = fair.clone();
        v["enemies"][0][key] = fair["regiments"][0][key].clone();
        assert!(bad(&v), "`{key}` on an enemy in view");
    }
    // A debug view has no fog lists and no player.
    let mut v = debug.clone();
    v["marks"] = serde_json::json!([]);
    assert!(bad(&v), "marks in a debug view");
    let mut v = debug.clone();
    v["as"] = serde_json::json!(0);
    assert!(bad(&v), "a debug view of a player");

    let play = schema_text("play");
    let bad = |value: serde_json::Value| !il_data::schema::validate_free(&play, &value).is_empty();
    use serde_json::json;
    assert!(!bad(json!({ "request": "step", "ticks": 20 })));
    assert!(
        bad(json!({ "request": "step", "ticks": 20, "until": { "tick": 40 } })),
        "both ticks and until"
    );
    assert!(bad(json!({ "request": "step" })), "neither ticks nor until");
    assert!(
        bad(json!({ "request": "step", "until": { "regiment": 3 } })),
        "a filter without its event"
    );
    assert!(bad(json!({ "request": "step", "ticks": 0 })));
    assert!(bad(json!({ "request": "load" })), "a load of nothing");
    assert!(
        bad(json!({ "request": "load", "scenario": "a.json5", "setup": {} })),
        "two sources"
    );
    assert!(
        bad(json!({ "request": "command", "player": 255, "kind": "ConfirmDeployment" })),
        "the engine's player"
    );
    assert!(bad(
        json!({ "request": "observe", "as": 0, "detail": "everything" })
    ));
    assert!(bad(json!({ "request": "record" })), "a record of nothing");
    assert!(
        bad(json!({ "request": "quit", "now": true })),
        "an unknown field"
    );
    assert!(bad(json!({ "request": "jump" })), "an unknown request");
    let response = |ok: bool| json!({ "v": 1, "id": null, "ok": ok, "request": "result", "tick": 3, "hash": "00000000000000aa", "phase": "Battle", "fair": true });
    assert!(!bad(response(true)));
    assert!(bad(response(false)), "a failure without its error");
    let mut with_error = response(true);
    with_error["error"] = json!({ "code": "play.no_result", "message": "x" });
    assert!(bad(with_error), "an error on a success");
}

/// T4-030: the worked example of a capture list is the flagship's own list,
/// so the document cannot show a list the command does not run.
#[test]
fn the_example_shot_list_is_the_flagships() {
    let read = |path: &str| {
        let path = il_tests::workspace_root().join(path);
        json5_value(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        )
    };
    assert_eq!(
        read("docs/schemas/examples/shots.flagship.json5"),
        read("game/shots.json5")
    );
}

/// T4-012: the worked example of an acceptance manifest is the flagship's
/// own, and that one is valid.
#[test]
fn the_example_acceptance_manifest_is_the_flagships() {
    let read = |path: &str| {
        let path = il_tests::workspace_root().join(path);
        json5_value(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        )
    };
    let flagship = read("game/accept.json5");
    assert_eq!(
        read("docs/schemas/examples/accept.flagship.json5"),
        flagship
    );
    let problems = il_data::schema::validate_free(&schema_text("accept"), &flagship);
    assert!(problems.is_empty(), "{problems:?}");
}

/// T5-031: the worked example of a campaign band file is the flagship's
/// own, and the test campaigns' band files are valid by the same schema.
#[test]
fn the_example_campaign_band_file_is_the_flagships() {
    let read = |path: &str| {
        let path = il_tests::workspace_root().join(path);
        json5_value(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        )
    };
    assert_eq!(
        read("docs/schemas/examples/campaign-bands.steady.json5"),
        read("game/campaign_bands/steady.json5")
    );
    for file in ["quiet", "last_stand"] {
        let value = read(&format!("tests/campaign_bands/{file}.json5"));
        let problems = il_data::schema::validate_free(&schema_text("campaign-bands"), &value);
        assert!(problems.is_empty(), "{file}: {problems:?}");
    }
    // What the loader refuses by hand the schema refuses too: a field a
    // clause of its kind does not have, and a `value_at` without a bound.
    let mut wrong = read("game/campaign_bands/steady.json5");
    wrong["bands"]["assertions"][0]["column"] = "treasury".into();
    assert!(!il_data::schema::validate_free(&schema_text("campaign-bands"), &wrong).is_empty());
    let mut open = read("game/campaign_bands/steady.json5");
    let clause = open["bands"]["assertions"][1].as_object_mut().unwrap();
    assert!(clause.remove("min").is_some());
    assert!(!il_data::schema::validate_free(&schema_text("campaign-bands"), &open).is_empty());
}

/// T4-070: a brief's minimums (`docs/briefs/<id>.accept.json5`) are an
/// acceptance manifest that holds only `minimums`, stand beside their
/// brief, and ask for more than a scaffold has; the proof's asks for the
/// effect the engine did not execute.
#[test]
fn a_briefs_minimums_fit_the_schema() {
    let dir = il_tests::workspace_root().join("docs/briefs");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(id) = name.strip_suffix(".accept.json5") else {
            continue;
        };
        seen += 1;
        let value = json5_value(&std::fs::read_to_string(&path).unwrap());
        let problems = il_data::schema::validate_free(&schema_text("accept"), &value);
        assert!(problems.is_empty(), "{name}: {problems:?}");
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["minimums"], "{name} holds only the minimums");
        assert!(
            dir.join(format!("{id}.md")).is_file(),
            "{name} has no brief"
        );
        let scaffold = json5_value(
            &std::fs::read_to_string(
                il_tests::workspace_root().join("templates/game/accept.json5"),
            )
            .unwrap(),
        );
        // A game's first brief asks more of the game than a scaffold has; a
        // further one, for a campaign, more than `new campaign` gives
        // (`il_cli::newcampaign`: six provinces, four technologies, four
        // buildings, one track).
        if value["minimums"]["provinces"].is_null() {
            let more = ["units", "scenarios", "bands", "shots"]
                .iter()
                .all(|k| value["minimums"][*k].as_u64() > scaffold["minimums"][*k].as_u64());
            assert!(more, "{name} asks no more than a scaffold already has");
        } else {
            let given = [
                ("provinces", 6),
                ("technologies", 4),
                ("buildings", 4),
                ("music_tracks", 1),
            ];
            for (k, has) in given {
                assert!(
                    value["minimums"][k].as_u64() > Some(has),
                    "{name}: `{k}` asks no more than a scaffolded campaign has"
                );
            }
        }
    }
    assert!(seen >= 1, "no brief ships minimums");
    let canaan = json5_value(&std::fs::read_to_string(dir.join("canaan.accept.json5")).unwrap());
    assert_eq!(
        canaan["minimums"]["ability_effects"],
        serde_json::json!(["fear"])
    );
    // The campaign's asks for the building effect the engine did not have
    // (T5-075), and the game is held to it once its own manifest names the
    // file: the path a game folder under `games/` writes.
    let campaign =
        json5_value(&std::fs::read_to_string(dir.join("canaan-campaign.accept.json5")).unwrap());
    assert_eq!(
        campaign["minimums"]["building_effects"],
        serde_json::json!(["battle_morale"])
    );
    let own = std::fs::read_to_string(dir.join("canaan-campaign.accept.json5")).unwrap();
    assert!(own.contains("briefs: [\"../../docs/briefs/canaan-campaign.accept.json5\"]"));
}

/// T4-001: the output envelope keeps 64-bit values out of JSON numbers,
/// holds codes to the `area.problem` grammar, and shapes `data` by command.
#[test]
fn cli_output_schema_rejects_what_the_contract_forbids() {
    let schema = schema_text("cli-output");
    let envelope = |command: &str, data: &str, diagnostics: &str| {
        json5_value(&format!(
            r#"{{ "ok": true, "command": "{command}", "engine_version": "0.1.0",
                 "exit_code": 0, "data": {data}, "diagnostics": [{diagnostics}] }}"#
        ))
    };
    let problems = |command: &str, data: &str, diagnostics: &str| {
        il_data::schema::validate_free(&schema, &envelope(command, data, diagnostics))
    };
    let run = |hash: &str| {
        format!(
            r#"{{ "scenario": "s.json5", "threads": 1, "ended": null,
                 "hashes": [ {{ "tick": 10, "hash": {hash} }} ] }}"#
        )
    };
    let ok = problems("run", &run(r#""00ff00ff00ff00ff""#), "");
    assert!(ok.is_empty(), "{ok:?}");
    assert!(
        !problems("run", &run("71777214294589695"), "").is_empty(),
        "a hash as a number"
    );
    assert!(
        !problems("run", &run(r#""00FF00FF00FF00FF""#), "").is_empty(),
        "an upper-case hash"
    );
    assert!(
        !problems(
            "run",
            r#"{ "roots": [], "mods": [], "errors": 0, "warnings": 0 }"#,
            ""
        )
        .is_empty(),
        "validate's data under run"
    );
    let diag =
        |code: &str| format!(r#"{{ "code": "{code}", "severity": "error", "message": "m" }}"#);
    let coded = problems("run", "null", &diag("content.unknown_reference"));
    assert!(coded.is_empty(), "{coded:?}");
    for bad in ["E0042", "unknown_reference", "Content.unknown", "content."] {
        assert!(
            !problems("run", "null", &diag(bad)).is_empty(),
            "code {bad}"
        );
    }
    let windows_path = r#"{ "code": "cli.not_found", "severity": "error", "message": "m",
        "file": "game\\mod.json5" }"#;
    assert!(
        !problems("run", "null", windows_path).is_empty(),
        "a back-slashed path"
    );
    let mut five = envelope("run", "null", "");
    five["exit_code"] = 5.into();
    assert!(
        !il_data::schema::validate_free(&schema, &five).is_empty(),
        "an exit code outside 0..=3"
    );

    // `ok` is true exactly at exit code 0, and a failure always names its
    // reason in an error diagnostic.
    let outcome = |ok: bool, exit_code: i64, diagnostics: &str| {
        let mut value = envelope("run", "null", diagnostics);
        value["ok"] = ok.into();
        value["exit_code"] = exit_code.into();
        il_data::schema::validate_free(&schema, &value)
    };
    let error = diag("cli.not_found");
    let warning = r#"{ "code": "mod.engine_version_outside_range", "severity": "warning",
        "message": "m" }"#;
    assert!(outcome(true, 0, warning).is_empty());
    assert!(outcome(false, 2, &error).is_empty());
    assert!(!outcome(true, 1, &error).is_empty(), "ok with exit code 1");
    assert!(!outcome(false, 0, &error).is_empty(), "not ok at exit 0");
    assert!(
        !outcome(false, 1, "").is_empty(),
        "a failure without a reason"
    );
    assert!(
        !outcome(false, 1, warning).is_empty(),
        "a failure with only a warning"
    );
}

/// T4-001: a capture's camera is an explicit placement or a fit, and a fit
/// on one army or one regiment must say which.
#[test]
fn shots_and_accept_schemas_reject_incomplete_entries() {
    let shots = schema_text("shots");
    let shot = |camera: &str| {
        let value = json5_value(&format!(
            r#"{{ shots: [ {{ name: "a", scenario: "s.json5", tick: 1, camera: {camera} }} ] }}"#
        ));
        il_data::schema::validate_free(&shots, &value)
    };
    for good in [
        r#"{ fit: "map" }"#,
        r#"{ fit: "army", side: 1 }"#,
        r#"{ fit: "regiment", side: 0, regiment: 3, margin_m: 10 }"#,
        r#"{ center: { x: 10, y: 20.5 }, zoom: 12 }"#,
    ] {
        assert!(shot(good).is_empty(), "{good}: {:?}", shot(good));
    }
    for bad in [
        r#"{ fit: "army" }"#,
        r#"{ fit: "regiment", side: 0 }"#,
        r#"{ fit: "map", zoom: 12 }"#,
        r#"{ center: { x: 10, y: 20 } }"#,
        r#"{ center: { x: 10, y: 20 }, zoom: 200 }"#,
    ] {
        assert!(!shot(bad).is_empty(), "{bad} must be rejected");
    }

    let accept = schema_text("accept");
    let manifest = |text: &str| il_data::schema::validate_free(&accept, &json5_value(text));
    assert!(manifest("{}").is_empty(), "every field is optional");
    assert!(
        !manifest(r#"{ scenarios: ["C:\\games\\maps"] }"#).is_empty(),
        "a back-slashed path"
    );
    assert!(
        !manifest(r#"{ scenarios: ["/abs"] }"#).is_empty(),
        "an absolute path"
    );
    assert!(!manifest("{ minimum: {} }").is_empty(), "an unknown field");
}

/// T4-003 (Agent Interface Spec §4, §7.1): the capture sidecar and the
/// application script repeat the camera, overlay and size vocabulary of
/// `shots.schema.json` (the validator follows no reference across files).
/// The copies are held equal here, so there is one vocabulary.
#[test]
fn capture_and_script_schemas_share_the_shots_vocabulary() {
    let defs = |name: &str| -> serde_json::Value {
        let schema: serde_json::Value =
            serde_json::from_str(&schema_text(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        schema["$defs"].clone()
    };
    let shots = defs("shots");
    for name in ["capture", "app-script"] {
        let other = defs(name);
        for def in ["camera", "overlay", "size"] {
            assert!(!shots[def].is_null(), "shots.schema.json has no {def}");
            assert_eq!(
                other[def], shots[def],
                "{name}.schema.json $defs.{def} differs from shots.schema.json"
            );
        }
    }
}

/// T4-003: what the schemas of Agent Interface Spec §7 must refuse. Each
/// case starts from a worked example that validates and breaks one thing.
#[test]
fn seeing_and_measuring_schemas_reject_what_the_spec_forbids() {
    let example = |name: &str| -> serde_json::Value {
        let path = il_tests::workspace_root()
            .join("docs/schemas/examples")
            .join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        json5_value(&text)
    };
    let problems = |schema: &str, value: &serde_json::Value| {
        il_data::schema::validate_free(&schema_text(schema), value)
    };
    // `change` edits a valid example; the result must be refused.
    let refused = |schema: &str, name: &str, why: &str, change: &dyn Fn(&mut serde_json::Value)| {
        let mut value = example(name);
        assert!(
            problems(schema, &value).is_empty(),
            "{name} must validate before it is broken"
        );
        change(&mut value);
        assert!(!problems(schema, &value).is_empty(), "{schema}: {why}");
    };

    // The application script: one condition per wait, a target per click,
    // a widget for every widget condition, no time in milliseconds.
    let script = |steps: &str| {
        problems(
            "app-script",
            &json5_value(&format!("{{ script_version: 1, steps: [{steps}] }}")),
        )
    };
    for good in [
        r#"{ op: "open", screen: "settings" }"#,
        r#"{ op: "click", widget: { id: "menu.custom_battle" } }"#,
        r#"{ op: "click", widget: { key: "il.menu.back", nth: 1 }, double: true }"#,
        r#"{ op: "click", ground: { x: 10.5, y: 20 }, button: "right", modifiers: ["shift"] }"#,
        r#"{ op: "set", widget: { id: "settings.vsync" }, value: false }"#,
        r#"{ op: "key", action: "camera_pan_left", frames: 30 }"#,
        r#"{ op: "wait", ticks: 20 }"#,
        r#"{ op: "wait", event: "Ended", timeout_ticks: 4000 }"#,
        r#"{ op: "wait", widget: { key: "il.result.back" } }"#,
        r#"{ op: "shot", name: "a", camera: { fit: "map" } }"#,
        r#"{ op: "tree", name: "a" }"#,
        r#"{ op: "assert", state: "battle", phase: "Battle" }"#,
        r#"{ op: "assert", widget: { id: "hud.pause" }, exists: false }"#,
        r#"{ op: "quit" }"#,
    ] {
        assert!(script(good).is_empty(), "{good}: {:?}", script(good));
    }
    for (bad, why) in [
        (r#"{ op: "tap", widget: { id: "a" } }"#, "an unknown step"),
        (r#"{ op: "click" }"#, "a click on nothing"),
        (
            r#"{ op: "click", widget: { id: "a" }, ground: { x: 1, y: 2 } }"#,
            "a click on two things",
        ),
        (
            r#"{ op: "click", widget: { text: "Start" } }"#,
            "a widget named by its text",
        ),
        (
            r#"{ op: "click", at: { x: 640, y: 400 } }"#,
            "a click on a pixel",
        ),
        (r#"{ op: "wait" }"#, "a wait for nothing"),
        (
            r#"{ op: "wait", ticks: 5, frames: 5 }"#,
            "a wait for two things",
        ),
        (r#"{ op: "wait", ms: 500 }"#, "a wait in milliseconds"),
        (r#"{ op: "wait", phase: "Melee" }"#, "an unknown phase"),
        (r#"{ op: "assert" }"#, "an assertion of nothing"),
        (
            r#"{ op: "assert", enabled: true }"#,
            "a widget condition without a widget",
        ),
        (
            r#"{ op: "shot", name: "Front Line" }"#,
            "a file stem with a space",
        ),
        (
            r#"{ op: "shot", name: "a", camera: { fit: "army" } }"#,
            "a fit without its side",
        ),
        (
            r#"{ op: "key", action: "F5" }"#,
            "a key in place of an action",
        ),
        (r#"{ op: "open", screen: "campaign" }"#, "an unknown screen"),
    ] {
        assert!(
            !script(bad).is_empty(),
            "app-script: {why} must be rejected: {bad}"
        );
    }
    assert!(
        !problems(
            "app-script",
            &json5_value("{ script_version: 1, steps: [] }")
        )
        .is_empty(),
        "app-script: a script without steps"
    );

    // The capture sidecar.
    refused(
        "capture",
        "capture.battle.json",
        "a hash as a number",
        &|v| {
            v["battle"]["state_hash"] = serde_json::json!(71777214294589695u64);
        },
    );
    refused("capture", "capture.battle.json", "an unknown tier", &|v| {
        v["battle"]["tier"] = serde_json::json!("far");
    });
    refused(
        "capture",
        "capture.battle.json",
        "a fit left as the placed camera",
        &|v| {
            v["battle"]["camera"] = serde_json::json!({ "fit": "armies" });
        },
    );
    refused("capture", "capture.battle.json", "no adapter kind", &|v| {
        v["adapter"].as_object_mut().unwrap().remove("kind");
    });
    refused(
        "capture",
        "capture.battle.json",
        "no simulation counts",
        &|v| {
            v["battle"].as_object_mut().unwrap().remove("world");
        },
    );
    refused(
        "capture",
        "capture.menu.json",
        "a back-slashed image path",
        &|v| {
            v["image"] = serde_json::json!("target\\shots\\a.png");
        },
    );
    refused("capture", "capture.menu.json", "coverage above 1", &|v| {
        v["coverage"] = serde_json::json!(1.5);
    });

    // The widget tree.
    refused(
        "widget-tree",
        "widget-tree.main_menu.json",
        "a widget without `enabled`",
        &|v| {
            v["widgets"][1].as_object_mut().unwrap().remove("enabled");
        },
    );
    refused(
        "widget-tree",
        "widget-tree.main_menu.json",
        "an id with a space",
        &|v| {
            v["widgets"][1]["id"] = serde_json::json!("Custom battle");
        },
    );
    refused(
        "widget-tree",
        "widget-tree.main_menu.json",
        "an unknown kind",
        &|v| {
            v["widgets"][1]["kind"] = serde_json::json!("dropdown");
        },
    );
    refused(
        "widget-tree",
        "widget-tree.main_menu.json",
        "a wall-clock field",
        &|v| {
            v["time_ms"] = serde_json::json!(1234);
        },
    );

    // The performance report.
    refused(
        "perf-report",
        "perf-report.gpu.json",
        "an unknown metric",
        &|v| {
            v["asserts"][0]["expr"] = serde_json::json!("fps.median >= 30");
        },
    );
    refused(
        "perf-report",
        "perf-report.gpu.json",
        "a zoom filter on a tick metric",
        &|v| {
            v["asserts"][0]["expr"] = serde_json::json!("tick_ms.p95@4 <= 50");
        },
    );
    refused(
        "perf-report",
        "perf-report.gpu.json",
        "an equality assertion",
        &|v| {
            v["asserts"][0]["expr"] = serde_json::json!("tick_ms.p95 == 50");
        },
    );
    refused(
        "perf-report",
        "perf-report.gpu.json",
        "no adapter kind",
        &|v| {
            v["adapter"].as_object_mut().unwrap().remove("kind");
        },
    );
    refused(
        "perf-report",
        "perf-report.gpu.json",
        "an empty sweep",
        &|v| {
            v["sweep"] = serde_json::json!([]);
        },
    );
    refused(
        "perf-report",
        "perf-report.software.json",
        "an outcome left out",
        &|v| {
            v["asserts"][1].as_object_mut().unwrap().remove("passed");
        },
    );

    // The sound log: one record a line, no wall-clock value.
    refused(
        "audio-log",
        "audio-log.play.json",
        "a time in milliseconds",
        &|v| {
            v["time_ms"] = serde_json::json!(6866);
        },
    );
    refused(
        "audio-log",
        "audio-log.play.json",
        "a play without its gain",
        &|v| {
            v.as_object_mut().unwrap().remove("gain");
        },
    );
    refused(
        "audio-log",
        "audio-log.play.json",
        "an unknown sound event",
        &|v| {
            v["event"] = serde_json::json!("trumpet");
        },
    );
    refused(
        "audio-log",
        "audio-log.drop.json",
        "an unknown reason",
        &|v| {
            v["reason"] = serde_json::json!("rate limit");
        },
    );
    refused("audio-log", "audio-log.mix.json", "a gain above 1", &|v| {
        v["roar_gain"] = serde_json::json!(1.2);
    });
    refused(
        "audio-log",
        "audio-log.header.json",
        "an unknown record",
        &|v| {
            v["record"] = serde_json::json!("note");
        },
    );
    refused(
        "audio-log",
        "audio-log.header.json",
        "the first version's header",
        &|v| {
            v["log_version"] = serde_json::json!(1);
        },
    );
    refused(
        "audio-log",
        "audio-log.music.json",
        "a state the music does not have",
        &|v| {
            v["state"] = serde_json::json!("siege");
        },
    );
    refused(
        "audio-log",
        "audio-log.music.json",
        "a change of the music without its cause",
        &|v| {
            v.as_object_mut().unwrap().remove("cause");
        },
    );
}

/// T4-011 (REQ-AGT-001): every property of every schema under
/// `docs/schemas/` says what it is, so an agent that reads a schema (or
/// `il_cli schema`) never meets a bare name. A property is an entry of a
/// `properties` object. Two things are not: an entry written as `true` or
/// `false`, which only allows or forbids a key, and an entry under `if`,
/// `then`, `else`, `not` or `contains`, which restates a property to
/// constrain it (it is described where it is declared).
#[test]
fn every_schema_property_has_a_description() {
    fn walk(node: &serde_json::Value, path: &str, total: &mut usize, missing: &mut Vec<String>) {
        match node {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    let here = format!("{path}/{key}");
                    match (key.as_str(), value) {
                        ("properties", serde_json::Value::Object(props)) => {
                            for (name, prop) in props {
                                let at = format!("{here}/{name}");
                                if let serde_json::Value::Object(fields) = prop {
                                    *total += 1;
                                    let described = fields
                                        .get("description")
                                        .and_then(serde_json::Value::as_str)
                                        .is_some_and(|d| !d.trim().is_empty());
                                    if !described {
                                        missing.push(at.clone());
                                    }
                                }
                                walk(prop, &at, total, missing);
                            }
                        }
                        ("if" | "then" | "else" | "not" | "contains", _) => {}
                        _ => walk(value, &here, total, missing),
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    walk(item, &format!("{path}/{i}"), total, missing);
                }
            }
            _ => {}
        }
    }

    let dir = il_tests::workspace_root().join("docs/schemas");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".schema.json"))
        .collect();
    files.sort();
    assert!(files.len() >= 33, "{} schemas", files.len());
    let mut total = 0;
    let mut missing = Vec::new();
    for file in &files {
        let schema: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mut here = Vec::new();
        walk(&schema, "", &mut total, &mut here);
        missing.extend(here.into_iter().map(|p| format!("{name}: {p}")));
    }
    assert!(total > 1000, "{total} properties found");
    assert!(
        missing.is_empty(),
        "schema properties without a description (say what the field is, with its unit):\n  {}",
        missing.join("\n  ")
    );
}

/// T4-011: every tunable of the rules schemas states its unit in `x-unit`,
/// which `il_cli describe rules` prints beside the value.
#[test]
fn every_rules_tunable_states_its_unit() {
    let mut missing = Vec::new();
    for (kind, path) in il_data::schema::rule_fields() {
        let mut node = &il_data::schema::schema(kind).raw;
        for seg in path.split('.') {
            node = &node["properties"][seg];
        }
        let unit = node.get("x-unit").and_then(serde_json::Value::as_str);
        if !unit.is_some_and(|u| il_cli::describe::UNITS.contains(&u)) {
            missing.push(format!("{}: {path} ({unit:?})", kind.schema_file()));
        }
    }
    assert!(
        missing.is_empty(),
        "rules fields without an `x-unit` of the vocabulary {:?}:\n  {}",
        il_cli::describe::UNITS,
        missing.join("\n  ")
    );
}

/// T4-004: what the schemas of Agent Interface Spec §8 must refuse. Each
/// case starts from a worked example that validates and breaks one thing.
#[test]
fn asset_and_map_schemas_reject_what_the_spec_forbids() {
    use serde_json::json;
    let problems = |schema: &str, value: &serde_json::Value| {
        il_data::schema::validate_free(&schema_text(schema), value)
    };
    // `change` edits a valid example; the result must be refused.
    let refused = |name: &str, why: &str, change: &dyn Fn(&mut serde_json::Value)| {
        let schema = name.split('.').next().unwrap();
        let path = il_tests::workspace_root()
            .join("docs/schemas/examples")
            .join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut value = json5_value(&text);
        assert!(
            problems(schema, &value).is_empty(),
            "{name} must validate before it is broken"
        );
        change(&mut value);
        assert!(!problems(schema, &value).is_empty(), "{schema}: {why}");
    };
    let without = |v: &mut serde_json::Value, key: &str| {
        v.as_object_mut().unwrap().remove(key);
    };

    // A recipe holds integers only, so that what it makes is the same bytes
    // on every machine; it names what the generator knows and nothing else.
    let hastati = "sprite-recipe.hastati.json5";
    refused(hastati, "a height with a fraction", &|v| {
        v["figure"]["height_cm"] = json!(170.5);
    });
    refused(hastati, "a frame rate with a fraction", &|v| {
        v["anims"]["walk"]["fps"] = json!(7.5);
    });
    refused(hastati, "a figure recipe without its figure", &|v| {
        without(v, "figure");
    });
    refused(hastati, "a mounted recipe without mount and rider", &|v| {
        v["kind"] = json!("mounted");
    });
    refused(hastati, "an unknown kind", &|v| {
        v["kind"] = json!("soldier");
    });
    refused(hastati, "an unknown shield shape", &|v| {
        v["figure"]["shield"]["shape"] = json!("hoplon");
    });
    refused(hastati, "a palette entry that is not a colour", &|v| {
        v["palette"]["skin"] = json!("tan");
    });
    refused(hastati, "a facing count (always eight)", &|v| {
        v["facings"] = json!(4);
    });
    refused(hastati, "a waiver without its reason", &|v| {
        v["lint_allow"] = json!([{ "code": "asset.low_contrast" }]);
    });
    refused(hastati, "a waiver of a code outside the area", &|v| {
        v["lint_allow"] = json!([{ "code": "map.no_deployment", "reason": "none" }]);
    });

    let clash = "sound-recipe.clash.json5";
    refused(clash, "a level with a fraction", &|v| {
        v["layers"][0]["level"] = json!(0.8);
    });
    refused(clash, "a breakpoint with a fraction", &|v| {
        v["layers"][1]["level"] = json!([[0, 0], [4.5, 600], [250, 0]]);
    });
    refused(clash, "an unknown wave", &|v| {
        v["layers"][1]["wave"] = json!("pink");
    });
    refused(clash, "a sound with no layer", &|v| {
        v["layers"] = json!([]);
    });
    refused(clash, "a peak at full scale", &|v| {
        v["peak"] = json!(1000);
    });
    refused(clash, "a sample rate (the engine has one)", &|v| {
        v["sample_rate"] = json!(44100);
    });
    refused(clash, "nine variations", &|v| {
        v["variations"] = json!(9);
    });
    refused(
        "sound-recipe.roar_loop.json5",
        "a waiver without its reason",
        &|v| {
            v["lint_allow"] = json!([{ "code": "asset.loop_click" }]);
        },
    );

    let march = "music-recipe.march.json5";
    refused(march, "a tempo with a fraction", &|v| {
        v["bpm"] = json!(62.5);
    });
    refused(march, "a piece with no pattern in its order", &|v| {
        v["order"] = json!([]);
    });
    refused(march, "a note without its length", &|v| {
        v["patterns"]["a"]["notes"]["lyre"][0] = json!([0, 0]);
    });
    refused(march, "an instrument with no layer", &|v| {
        v["instruments"]["drum"]["layers"] = json!([]);
    });
    refused(march, "a scale step of an octave or more", &|v| {
        v["scale"] = json!([0, 5, 12]);
    });
    refused(
        march,
        "a length in milliseconds (the patterns give it)",
        &|v| {
            v["length_ms"] = json!(8000);
        },
    );

    // The map script: operations 0 to 5 of the example are height strokes,
    // 8 is the river, 9 a polygon.
    let valley = "map-script.valley_crossing.json5";
    refused(valley, "an unknown operation", &|v| {
        v["ops"][0]["op"] = json!("lake");
    });
    refused(valley, "a map both made and opened", &|v| {
        v["map"]["open"] = json!("rome:valley_crossing");
    });
    refused(valley, "a script that names no map", &|v| {
        without(v, "map");
    });
    refused(valley, "a height stroke without its mode", &|v| {
        without(&mut v["ops"][0], "mode");
    });
    refused(valley, "a river of one point", &|v| {
        v["ops"][8]["points"] = json!([[0, 430]]);
    });
    refused(valley, "a polygon of two points", &|v| {
        v["ops"][9]["points"] = json!([[596, 432], [604, 432]]);
    });
    refused(valley, "a field of another operation", &|v| {
        v["ops"][9]["width"] = json!(8);
    });
    refused(valley, "a header line that holds a line break", &|v| {
        v["header"][0] = json!("one\ntwo");
    });

    // What the example does not use is accepted in its written form.
    let script = |ops: &str| {
        problems(
            "map-script",
            &json5_value(&format!(
                r#"{{ map: {{ open: "rome:valley_crossing" }}, ops: [{ops}] }}"#
            )),
        )
    };
    for good in [
        r#"{ op: "hill", at: [300, 300], radius: 120, height: 12 }"#,
        r#"{ op: "ridge", points: [[100, 100], [400, 160]], radius: 80, height: 9 }"#,
        r#"{ op: "noise", seed: 7, amplitude: 2, scale: 64 }"#,
        r#"{ op: "edge", side: 0, edge: "west", on: true }"#,
        r#"{ op: "siege_point", kind: "ladder", at: [300, 400], facing: 90 }"#,
        r#"{ op: "move_vertex", feature: { kind: "river", index: 0 }, vertex: 1, at: [310, 480] }"#,
        r#"{ op: "delete", feature: { kind: "zone", index: 2 } }"#,
    ] {
        let found = script(good);
        assert!(found.is_empty(), "{good}: {found:?}");
    }
    for bad in [
        r#"{ op: "edge", side: 0, edge: 2, on: true }"#,
        r#"{ op: "hill", at: [300, 300], radius: 120 }"#,
        r#"{ op: "noise", seed: -1, amplitude: 2, scale: 64 }"#,
        r#"{ op: "delete", feature: { kind: "road", index: 0 } }"#,
    ] {
        assert!(!script(bad).is_empty(), "{bad} must be refused");
    }
}
