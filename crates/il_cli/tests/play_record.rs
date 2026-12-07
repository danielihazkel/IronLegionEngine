//! `il_cli play`: snapshot and restore, recording, batch mode (T4-022, Agent
//! Interface Spec §6.6, REQ-AGT-012).
//!
//! Two different orders given from one snapshot, with a restore between
//! them, are two recordings that both pass `il_cli replay --verify`, and the
//! scenario file each branch writes reaches that branch's final hash under
//! `il_cli run`. A snapshot written to a file is a battle save: a session
//! that has loaded nothing restores it and continues to the hashes of the
//! session that wrote it. The worked session of the spec is what the binary
//! answers to its requests.

use std::path::{Path, PathBuf};
use std::process::Command;

use il_cli::play::{Line, Protocol, SNAPSHOT_CAP};
use il_cli::replay::{ReplayOptions, replay};
use serde_json::{Value, json};

const PLAY_SCHEMA: &str = include_str!("../../../docs/schemas/play.schema.json");
const SCENARIO_SCHEMA: &str = include_str!("../../../docs/schemas/scenario.schema.json");
const PHASES: &str = "tests/scenarios/phases_all_four.json5";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A folder of this test's own under the target folder, as a path a request
/// can carry (forward slashes).
fn scratch(test: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("play_record_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().replace('\\', "/")
}

/// A path as the binary shows it when run from the workspace root: relative
/// to that folder.
fn shown(path: &str) -> String {
    let base = format!("{}/", root().to_string_lossy().replace('\\', "/"));
    let base = base.trim_start_matches("//?/");
    path.strip_prefix(base).unwrap_or(path).to_string()
}

fn protocol() -> Protocol {
    let regs = il_cli::load_registries(&root().join("game")).unwrap_or_else(|e| panic!("{e:#}"));
    Protocol::new(regs)
}

/// One request answered in process, checked against the schema.
fn ask(p: &mut Protocol, request: Value) -> Value {
    let response = serde_json::to_value(p.handle(&Line::Text(request.to_string()))).unwrap();
    let problems = il_data::schema::validate_free(PLAY_SCHEMA, &response);
    assert!(problems.is_empty(), "{problems:?}\n{response}");
    response
}

fn ok(p: &mut Protocol, request: Value) -> Value {
    let response = ask(p, request.clone());
    assert_eq!(response["ok"], true, "{request}\n{response}");
    response
}

fn refused(p: &mut Protocol, request: Value, code: &str) -> Value {
    let response = ask(p, request.clone());
    assert_eq!(response["ok"], false, "{request}\n{response}");
    assert_eq!(response["error"]["code"], code, "{request}\n{response}");
    response
}

fn phases() -> String {
    root().join(PHASES).to_string_lossy().replace('\\', "/")
}

fn il_cli_bin(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Verifies a replay file in process; returns its header's summary.
fn verified(file: &str, ticks: u32) -> String {
    let mut out = Vec::new();
    let outcome = replay(
        &ReplayOptions {
            file: PathBuf::from(file),
            verify: true,
            threads: 1,
            content_root: root().join("game"),
            mods: Vec::new(),
            force: false,
        },
        &mut out,
    )
    .unwrap_or_else(|e| panic!("{file}: {e:#}"));
    let report = outcome.report.expect("a verification ran");
    assert!(report.ok(), "{file}: {report:?}");
    assert_eq!(report.ticks, ticks, "{file}");
    assert_eq!(outcome.header.tick, Some(ticks), "{file}");
    outcome.header.summary
}

/// The hash `il_cli run` prints for `tick` of a scenario file.
fn run_hash(file: &str, tick: u32) -> String {
    let n = tick.to_string();
    let (exit, stdout, stderr) = il_cli_bin(&["run", file, "--ticks", &n, "--hash-every", &n]);
    assert_eq!(exit, Some(0), "{stderr}");
    let line = stdout
        .lines()
        .find(|l| l.starts_with(&format!("{n},")))
        .unwrap_or_else(|| panic!("no hash for tick {n} in:\n{stdout}"));
    line[n.len() + 1..].trim().to_string()
}

/// T4-022's Done-when, through the built binary in batch mode: a snapshot,
/// an order and 300 ticks, a recording; a restore, a different order and
/// 300 ticks, a second recording. Both replays verify, each written
/// scenario reaches its branch's hash under `il_cli run`, and each file
/// says whether its session was still fair when it was written.
#[test]
fn two_orders_from_one_snapshot_are_two_recordings_that_verify() {
    let dir = scratch("branches");
    let file = |name: &str| format!("{dir}/{name}");
    let requests = [
        // The file's own script deploys, confirms and attacks for player 0;
        // player 1 is handed to the engine at tick 1.
        json!({ "id": "load", "request": "load", "scenario": phases(), "script": true, "ai": [1] }),
        json!({ "id": "to_fork", "request": "step", "until": { "tick": 200 }, "events": "none" }),
        json!({ "id": "fork", "request": "snapshot", "name": "fork" }),
        json!({ "id": "order_a", "request": "command", "player": 0,
            "kind": { "Move": { "regiments": [0], "target": [200, 300], "facing": null, "speed": "Run" } } }),
        json!({ "id": "run_a", "request": "step", "ticks": 300, "events": "none" }),
        json!({ "id": "record_a", "request": "record", "replay": file("a.ilrp"), "scenario": file("a.json5") }),
        json!({ "id": "back", "request": "restore", "name": "fork" }),
        json!({ "id": "order_b", "request": "command", "player": 0,
            "kind": { "Move": { "regiments": [1], "target": [600, 300], "facing": null, "speed": "Run" } } }),
        json!({ "id": "run_b", "request": "step", "ticks": 300, "events": "none" }),
        json!({ "id": "record_b", "request": "record", "replay": file("b.ilrp"), "scenario": file("b.json5") }),
        json!({ "id": "quit", "request": "quit" }),
    ];
    let script: String = requests.iter().map(|r| format!("{r}\n")).collect();
    std::fs::write(file("requests.jsonl"), script).unwrap();

    let (exit, stdout, stderr) = il_cli_bin(&[
        "play",
        "--script",
        &file("requests.jsonl"),
        "--out",
        &file("responses.jsonl"),
        "--json",
    ]);
    assert_eq!(exit, Some(0), "{stderr}");
    // In batch mode the responses are in the file and standard output is
    // the one envelope every subcommand prints.
    let envelope: Value = serde_json::from_str(&stdout).expect("one JSON envelope");
    assert_eq!(envelope["command"], "play");
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["data"]["requests"], requests.len());
    assert_eq!(envelope["data"]["refused"], 0);
    assert_eq!(envelope["data"]["out"], shown(&file("responses.jsonl")));

    let responses: Vec<Value> = std::fs::read_to_string(file("responses.jsonl"))
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(responses.len(), requests.len());
    let by = |id: &str| -> &Value {
        let r = responses.iter().find(|r| r["id"] == id).unwrap();
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, r);
        assert!(problems.is_empty(), "{id}: {problems:?}");
        assert_eq!(r["ok"], true, "{r}");
        r
    };

    assert_eq!(by("to_fork")["tick"], 200);
    assert_eq!(by("fork")["snapshot_tick"], 200);
    // The restore puts back the world and the numbering of commands.
    assert_eq!(by("back")["tick"], 200);
    assert_eq!(by("back")["hash"], by("to_fork")["hash"]);
    assert_eq!(
        by("order_a")["queued"],
        json!({ "tick": 201, "seq": by("order_a")["queued"]["seq"] })
    );
    assert_eq!(by("order_b")["queued"], by("order_a")["queued"]);
    assert_eq!(by("run_a")["tick"], 500);
    assert_eq!(by("run_b")["tick"], 500);
    assert!(by("run_a")["rejected"].as_array().unwrap().is_empty());
    assert!(by("run_b")["rejected"].as_array().unwrap().is_empty());
    let (hash_a, hash_b) = (
        by("run_a")["hash"].as_str().unwrap(),
        by("run_b")["hash"].as_str().unwrap(),
    );
    assert_ne!(hash_a, hash_b, "two orders, two battles");
    // Fair until the restore, and never again.
    for id in ["load", "to_fork", "fork", "order_a", "run_a", "record_a"] {
        assert_eq!(by(id)["fair"], true, "{id}");
    }
    for id in ["back", "order_b", "run_b", "record_b", "quit"] {
        assert_eq!(by(id)["fair"], false, "{id}");
    }
    assert_eq!(
        by("record_a")["written"],
        json!([shown(&file("a.ilrp")), shown(&file("a.json5"))])
    );

    // Both recordings re-simulate to their own hashes: the second holds
    // only the branch that was kept.
    let summary_a = verified(&file("a.ilrp"), 500);
    let summary_b = verified(&file("b.ilrp"), 500);
    assert!(
        summary_a.ends_with("il_cli play, fair: true"),
        "{summary_a}"
    );
    assert!(
        summary_b.ends_with("il_cli play, fair: false"),
        "{summary_b}"
    );

    // The scenario each branch wrote is that branch under `il_cli run`.
    assert_eq!(run_hash(&file("a.json5"), 500), hash_a);
    assert_eq!(run_hash(&file("b.json5"), 500), hash_b);
    let first_line = |name: &str| {
        let text = std::fs::read_to_string(file(name)).unwrap();
        text.lines().next().unwrap().to_string()
    };
    assert_eq!(
        first_line("a.json5"),
        format!("// il_cli play: phases_all_four, fair: true, 500 ticks, final hash {hash_a}")
    );
    assert_eq!(
        first_line("b.json5"),
        format!("// il_cli play: phases_all_four, fair: false, 500 ticks, final hash {hash_b}")
    );
    // A written scenario is a scenario file: the schema takes it.
    let text = std::fs::read_to_string(file("b.json5")).unwrap();
    let value = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
        .unwrap()
        .to_json();
    let problems = il_data::schema::validate_free(SCENARIO_SCHEMA, &value);
    assert!(problems.is_empty(), "{problems:?}");
}

/// A snapshot with a `path` is a battle save that stands on its own. One
/// taken at tick 0 carries the hand-over to the engine AI and the command
/// still queued; one taken mid-battle the command queued then. A session
/// that has loaded nothing restores each and steps to the hashes of the
/// session that wrote them.
#[test]
fn a_snapshot_file_restores_in_a_fresh_session_to_the_same_hashes() {
    let dir = scratch("save");
    let start = format!("{dir}/start.ilsv");
    let mid = format!("{dir}/mid.ilsv");
    let load = json!({ "request": "load", "scenario": phases(), "script": true, "ai": [1] });
    let deploy = json!({ "request": "command", "player": 0,
        "kind": { "Deploy": { "regiment": 0, "position": [300, 120], "facing": 1.5707964, "template": null } } });
    let march = json!({ "request": "command", "player": 0,
        "kind": { "Move": { "regiments": [0], "target": [200, 300], "facing": null, "speed": "Run" } } });
    let to = |tick: u32| json!({ "request": "step", "until": { "tick": tick }, "events": "none" });

    let mut first = protocol();
    ok(&mut first, load.clone());
    ok(&mut first, deploy);
    let taken = ok(
        &mut first,
        json!({ "request": "snapshot", "name": "start", "path": start }),
    );
    assert_eq!(taken["written"], json!([start]));
    assert_eq!(taken["snapshot_tick"], 0);
    let at_400 = ok(&mut first, to(400));
    assert!(
        at_400["rejected"].as_array().unwrap().is_empty(),
        "{at_400}"
    );
    ok(&mut first, march);
    ok(
        &mut first,
        json!({ "request": "snapshot", "name": "mid", "path": mid }),
    );
    let at_800 = ok(&mut first, to(800));
    assert!(
        at_800["rejected"].as_array().unwrap().is_empty(),
        "{at_800}"
    );

    // The two queued commands matter: without them the battle differs.
    let mut plain = protocol();
    ok(&mut plain, load);
    let plain_400 = ok(&mut plain, to(400));
    assert_ne!(plain_400["hash"], at_400["hash"]);

    // A session with no battle restores the tick-0 save.
    let mut second = protocol();
    refused(
        &mut second,
        json!({ "request": "restore", "name": "start" }),
        "play.no_session",
    );
    let restored = ok(
        &mut second,
        json!({ "request": "restore", "path": start, "threads": 2 }),
    );
    assert_eq!(restored["tick"], 0);
    assert_eq!(restored["snapshot_tick"], 0);
    assert_eq!(restored["fair"], false, "a restore ends the fair mark");
    assert_eq!(
        restored["players"],
        json!([
            { "player": 0, "sides": [0], "controller": "agent" },
            { "player": 1, "sides": [1], "controller": "engine" },
        ]),
        "the hand-over still waiting in the save is the engine's seat"
    );
    assert_eq!(ok(&mut second, to(400))["hash"], at_400["hash"]);
    let without_march = ok(&mut second, to(800));
    assert_ne!(without_march["hash"], at_800["hash"]);
    // A recording of the loaded battle covers it from tick 0.
    let replay_file = format!("{dir}/loaded.ilrp");
    ok(
        &mut second,
        json!({ "request": "record", "replay": replay_file }),
    );
    verified(&replay_file, 800);

    // The mid-battle save replaces the session's battle, snapshots and all.
    ok(
        &mut second,
        json!({ "request": "snapshot", "name": "late" }),
    );
    let restored = ok(&mut second, json!({ "request": "restore", "path": mid }));
    assert_eq!(restored["tick"], 400);
    assert_eq!(restored["hash"], at_400["hash"]);
    refused(
        &mut second,
        json!({ "request": "restore", "name": "late" }),
        "play.unknown_snapshot",
    );
    assert_eq!(ok(&mut second, to(800))["hash"], at_800["hash"]);
    let replay_file = format!("{dir}/continued.ilrp");
    ok(
        &mut second,
        json!({ "request": "record", "replay": replay_file }),
    );
    verified(&replay_file, 800);
}

/// What `snapshot`, `restore` and `record` refuse, each with its code, and
/// the session goes on after every one.
#[test]
fn snapshot_restore_and_record_refuse_by_code() {
    let dir = scratch("refusals");
    let mut p = protocol();
    for request in ["snapshot", "record"] {
        refused(
            &mut p,
            json!({ "request": request, "name": "a", "replay": "x.ilrp" }),
            "play.no_session",
        );
    }
    ok(
        &mut p,
        json!({ "request": "load", "scenario": phases(), "script": true }),
    );

    refused(
        &mut p,
        json!({ "request": "restore", "name": "never_taken" }),
        "play.unknown_snapshot",
    );
    for name in [
        json!("Fork"),
        json!("a b"),
        json!(""),
        json!(7),
        json!("x".repeat(65)),
    ] {
        refused(
            &mut p,
            json!({ "request": "snapshot", "name": name }),
            "play.bad_field",
        );
    }
    refused(&mut p, json!({ "request": "snapshot" }), "play.bad_field");
    refused(&mut p, json!({ "request": "restore" }), "play.bad_field");
    refused(
        &mut p,
        json!({ "request": "restore", "name": "a", "path": "a.ilsv" }),
        "play.bad_field",
    );
    refused(&mut p, json!({ "request": "record" }), "play.bad_field");

    // A session keeps sixteen snapshots; a name already used is replaced.
    for i in 0..SNAPSHOT_CAP {
        ok(
            &mut p,
            json!({ "request": "step", "ticks": 1, "events": "none" }),
        );
        ok(
            &mut p,
            json!({ "request": "snapshot", "name": format!("s{i}") }),
        );
    }
    refused(
        &mut p,
        json!({ "request": "snapshot", "name": "one_too_many" }),
        "play.bad_field",
    );
    let again = ok(&mut p, json!({ "request": "snapshot", "name": "s0" }));
    assert_eq!(again["snapshot_tick"], SNAPSHOT_CAP);
    let back = ok(&mut p, json!({ "request": "restore", "name": "s3" }));
    assert_eq!(back["tick"], 4);
    refused(
        &mut p,
        json!({ "request": "restore", "name": "s3", "threads": 4 }),
        "play.bad_field",
    );

    // A replay is not a save; neither is a file that is not there, nor one
    // that is no save file at all.
    let replay_file = format!("{dir}/four.ilrp");
    ok(
        &mut p,
        json!({ "request": "record", "replay": replay_file }),
    );
    let r = refused(
        &mut p,
        json!({ "request": "restore", "path": replay_file }),
        "cli.not_a_save",
    );
    assert!(
        r["error"]["hint"].as_str().is_some_and(|h| !h.is_empty()),
        "{r}"
    );
    refused(
        &mut p,
        json!({ "request": "restore", "path": format!("{dir}/nothing.ilsv") }),
        "cli.not_found",
    );
    let text = format!("{dir}/text.ilsv");
    std::fs::write(&text, "not a save").unwrap();
    refused(
        &mut p,
        json!({ "request": "restore", "path": text }),
        "cli.not_a_save",
    );

    // None of it moved the battle or ended the session.
    let after = ok(
        &mut p,
        json!({ "request": "step", "ticks": 1, "events": "none" }),
    );
    assert_eq!(after["tick"], 5);
    assert_eq!(after["fair"], false);
}

/// The worked session of Agent Interface Spec §6.6
/// (`docs/schemas/examples/play.session.jsonl`) is what the binary answers
/// to its requests in batch mode. Where the simulation's results are the
/// committed ones (Windows; PRD OQ-12) every response is equal to the
/// file's; elsewhere each answers the same request the same way (ok or the
/// same error code, the same members).
#[test]
fn the_worked_session_is_what_the_binary_answers() {
    let dir = scratch("worked");
    let text =
        std::fs::read_to_string(root().join("docs/schemas/examples/play.session.jsonl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let requests: String = lines.iter().step_by(2).map(|l| format!("{l}\n")).collect();
    let expected: Vec<Value> = lines
        .iter()
        .skip(1)
        .step_by(2)
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let script = format!("{dir}/requests.jsonl");
    let out = format!("{dir}/responses.jsonl");
    std::fs::write(&script, requests).unwrap();
    let (exit, stdout, stderr) = il_cli_bin(&["play", "--script", &script, "--out", &out]);
    assert_eq!(exit, Some(0), "{stderr}");
    assert_eq!(stdout, "", "the responses went to the file");
    let answered: Vec<Value> = std::fs::read_to_string(&out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(answered.len(), expected.len());
    for (i, (got, want)) in answered.iter().zip(&expected).enumerate() {
        if cfg!(windows) {
            assert_eq!(got, want, "response {}", i + 1);
            continue;
        }
        for key in ["v", "id", "ok", "request"] {
            assert_eq!(got[key], want[key], "response {}: {key}", i + 1);
        }
        assert_eq!(
            got["error"]["code"],
            want["error"]["code"],
            "response {}",
            i + 1
        );
        let members =
            |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        assert_eq!(members(got), members(want), "response {}", i + 1);
    }
    // The files the session's `record` names were written, and are good.
    let ticks = expected
        .iter()
        .find(|r| r["request"] == "record")
        .and_then(|r| r["tick"].as_u64())
        .unwrap() as u32;
    if cfg!(windows) {
        let written = root().join("target/play/contact.ilrp");
        verified(&written.to_string_lossy(), ticks);
    }
}
