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
        let value = if name.ends_with(".json5") {
            json5_value(&text)
        } else {
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        for line in il_data::schema::validate_free(&schema_text(schema), &value) {
            failures.push(format!("{name}: {line}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for schema in [
        "accept",
        "app-script",
        "audio-log",
        "capture",
        "cli-output",
        "perf-report",
        "shots",
        "widget-tree",
    ] {
        assert!(seen.contains(schema), "no example for {schema}.schema.json");
    }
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
}
