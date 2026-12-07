//! `il_app <scenario> --perf-report`, run as an agent runs it: the built
//! binary, with no window, on the software adapter (T4-032, Agent Interface
//! Spec §7.3, REQ-AGT-022).
//!
//! What CI can hold: the report's shape, the tick-time assertions, the
//! exit codes, and that a frame-rate assertion is not evaluated on a
//! software adapter. Frame rates are closed by a report made in a window on
//! the target machine and committed under `docs/evidence/`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/perf-report.schema.json");
const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const SKIRMISH: &str = "tests/scenarios/ai_skirmish_300.json5";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn out_file(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("perf")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir.join("report.json")
}

fn app(args: &[&str], hide: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_il_app"));
    command.current_dir(root()).args(args);
    match hide {
        Some(what) => command.env("IL_HIDE_ADAPTERS", what),
        None => command.env_remove("IL_HIDE_ADAPTERS"),
    };
    command.output().expect("il_app runs")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn envelope(output: &Output) -> Value {
    let stdout = text(&output.stdout);
    let value: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("standard output is not one JSON document ({e}):\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "the envelope: {problems:?}");
    assert_eq!(value["exit_code"].as_i64(), Some(i64::from(code(output))));
    value
}

fn report(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let value: Value = serde_json::from_str(&text).expect("the report is JSON");
    let problems = il_data::schema::validate_free(REPORT_SCHEMA, &value);
    assert!(problems.is_empty(), "the report: {problems:?}");
    value
}

/// The task's test: a tiny scenario, the report's schema, the grammar, and
/// the rule for a software adapter (a tick assertion is evaluated, a frame
/// assertion is not, exit code 3).
#[test]
fn an_offscreen_run_on_the_software_adapter_reports_and_exits_3() {
    let path = out_file("software");
    let output = app(
        &[
            SKIRMISH,
            "--offscreen",
            "--adapter",
            "software",
            "--size",
            "640x400",
            "--perf-report",
            path.to_str().unwrap(),
            "--from-tick",
            "2000",
            "--ticks",
            "20",
            "--zoom-sweep",
            "24,2",
            "--stages",
            "--assert",
            "tick_ms.max <= 10000",
            "--assert",
            "fps.min >= 1",
            "--assert",
            "frame_ms.p95@<=2<60000",
            "--json",
        ],
        None,
    );
    assert_eq!(code(&output), 3, "{}", text(&output.stderr));
    let envelope = envelope(&output);
    assert_eq!(envelope["command"], "perf");
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.capability_missing");
    let report = report(&path);
    assert_eq!(
        report, envelope["data"],
        "the file is what the envelope carries"
    );

    assert_eq!(report["scenario"], SKIRMISH);
    assert_eq!(report["offscreen"], true);
    assert_eq!(report["vsync"], false);
    assert_eq!(report["render_thread"], false);
    assert_eq!(report["sim_thread"], true);
    assert_eq!(report["adapter"]["kind"], "software");
    assert_eq!(report["size"], serde_json::json!([640, 400]));
    assert_eq!(
        (&report["from_tick"], &report["ticks"]),
        (&serde_json::json!(2000), &serde_json::json!(20))
    );
    assert!(report["soldiers"].as_u64().unwrap() >= 300);
    assert!(report["machine"]["logical_cores"].as_u64().unwrap() >= 1);
    assert!(report["tick_ms"]["max"].as_f64().unwrap() > 0.0);
    assert!(
        report["tick_ms"]["mean"].as_f64().unwrap() <= report["tick_ms"]["max"].as_f64().unwrap()
    );
    assert_eq!(report["stages"].as_array().unwrap().len(), 18);

    let sweep = report["sweep"].as_array().unwrap();
    assert_eq!(sweep.len(), 2);
    assert_eq!(
        (&sweep[0]["zoom"], &sweep[0]["tier"]),
        (&serde_json::json!(24.0), &serde_json::json!("detailed"))
    );
    assert_eq!(
        (&sweep[1]["zoom"], &sweep[1]["tier"]),
        (&serde_json::json!(2.0), &serde_json::json!("aggregation"))
    );
    for step in sweep {
        assert_eq!(step["ticks"], 10);
        assert!(step["frames"].as_u64().unwrap() >= 2, "{step}");
        assert!(step["fps"]["mean"].as_f64().unwrap() > 0.0, "{step}");
        assert!(step["build_ms"]["mean"].as_f64().unwrap() >= 0.0, "{step}");
        assert!(step["render_ms"]["max"].as_f64().unwrap() > 0.0, "{step}");
    }
    // The melee is in the middle of the picture by now. The far step says
    // what it drew, so a fast frame of an empty field cannot pass for a game.
    let far = &sweep[1]["drawn"];
    assert!(
        far["soldiers"].as_u64().unwrap() + far["blocks"].as_u64().unwrap() > 0,
        "the far step drew nothing: {far}"
    );

    let asserts = report["asserts"].as_array().unwrap();
    assert_eq!(asserts.len(), 3);
    assert_eq!(
        asserts[0]["passed"], true,
        "a tick assertion is evaluated anywhere"
    );
    assert!(asserts[0]["value"].as_f64().unwrap() > 0.0);
    assert_eq!(
        asserts[1]["passed"],
        Value::Null,
        "a frame assertion is not"
    );
    assert_eq!(asserts[1]["value"], Value::Null);
    assert_eq!(
        asserts[2]["expr"], "frame_ms.p95@<=2 < 60000",
        "one spelling"
    );
    assert_eq!(
        asserts[2]["zoom"],
        serde_json::json!({ "op": "<=", "value": 2.0 })
    );
}

/// A tick-time threshold that does not hold is exit 1 on any adapter, and
/// outranks the frame assertion that was not evaluated. The sim steps
/// inline here, and the text goes to standard output without `--json`.
#[test]
fn a_failed_tick_assertion_exits_1() {
    let path = out_file("failed");
    let output = app(
        &[
            SKIRMISH,
            "--offscreen",
            "--adapter",
            "software",
            "--size",
            "320x200",
            "--single-thread-sim",
            "--perf-report",
            path.to_str().unwrap(),
            "--ticks",
            "10",
            "--assert",
            "tick_ms.mean <= 0",
            "--assert",
            "fps.min >= 1",
        ],
        None,
    );
    assert_eq!(code(&output), 1, "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(stdout.contains("assert tick_ms.mean <= 0: "), "{stdout}");
    assert!(stdout.contains("FAILED"), "{stdout}");
    assert!(
        stdout.contains("assert fps.min >= 1: not evaluated"),
        "{stdout}"
    );
    let report = report(&path);
    assert_eq!(report["sim_thread"], false);
    assert_eq!(report["from_tick"], 0);
    assert_eq!(
        report["sweep"].as_array().unwrap().len(),
        1,
        "one step at the camera's zoom"
    );
    assert_eq!(report["asserts"][0]["passed"], false);
    assert!(report.get("stages").is_none(), "stages only when asked for");
}

/// What cannot be measured as asked stops the command before anything
/// runs (exit 2); a machine without an adapter exits 3. No report is
/// written in either case.
#[test]
fn a_run_that_cannot_be_measured_is_refused() {
    let path = out_file("refused");
    let report_arg = path.to_str().unwrap();
    let refused = |args: &[&str], expected: i32| {
        let output = app(args, None);
        assert_eq!(
            code(&output),
            expected,
            "{args:?}: {}",
            text(&output.stderr)
        );
        assert!(!path.exists(), "{args:?} wrote a report");
    };
    // The window-less application exists for measured runs only, so far.
    refused(&[SKIRMISH, "--offscreen"], 2);
    // The flags of a measured run need `--perf-report`.
    refused(&[SKIRMISH, "--ticks", "10"], 2);
    refused(&[SKIRMISH, "--assert", "fps.min >= 30"], 2);
    // A measured run needs a scenario.
    refused(&["--offscreen", "--perf-report", report_arg], 2);
    refused(
        &["no_such.json5", "--offscreen", "--perf-report", report_arg],
        2,
    );
    // Ticks the zoom steps cannot share; an assertion that does not parse;
    // a filter that names no step; a size out of range.
    let base = [
        SKIRMISH,
        "--offscreen",
        "--adapter",
        "software",
        "--perf-report",
        report_arg,
    ];
    refused(
        &[&base[..], &["--ticks", "100", "--zoom-sweep", "4,8,12"]].concat(),
        2,
    );
    refused(&[&base[..], &["--assert", "fps.median >= 30"]].concat(), 2);
    refused(
        &[
            &base[..],
            &["--zoom-sweep", "8,12", "--assert", "fps.min@<=4 >= 30"],
        ]
        .concat(),
        2,
    );
    refused(&[&base[..], &["--size", "10x10"]].concat(), 2);
    // `--adapter` chooses the offscreen adapter; a window takes its own.
    refused(
        &[
            SKIRMISH,
            "--adapter",
            "software",
            "--perf-report",
            report_arg,
        ],
        2,
    );

    // No adapter: the capability is missing, with an envelope that says so.
    let output = app(
        &[&base[..], &["--ticks", "10", "--json"]].concat(),
        Some("all"),
    );
    assert_eq!(code(&output), 3, "{}", text(&output.stderr));
    let envelope = envelope(&output);
    assert_eq!(envelope["command"], "perf");
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.capability_missing");
    assert_eq!(envelope["data"], Value::Null);
    assert!(!path.exists());
}
