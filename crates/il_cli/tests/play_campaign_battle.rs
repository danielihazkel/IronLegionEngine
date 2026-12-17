//! The battle a campaign's turn waits for, answered in `il_cli play`
//! (T5-025, Agent Interface Spec §6.9): by the formula, by a battle the
//! tools step for both sides, or fought inside the session. The task's
//! criterion is held here on the built binary: a battle played as a nested
//! session applies its result exactly as `ApplyBattleResult` does in
//! process.
//!
//! The campaign is `cm:marches` of `tests/mods/campaign_marches`: Rome's
//! army 2 crosses from vadum into ripa, where two Greek armies and the
//! settlement's garrison stand.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use il_core::FactionId;
use il_sim_battle::BattleResult;
use il_sim_campaign::CampaignCommandKind;
use serde_json::{Value, json};

const PLAY_SCHEMA: &str = include_str!("../../../docs/schemas/play.schema.json");
const OBSERVATION_SCHEMA: &str =
    include_str!("../../../docs/schemas/campaign-observation.schema.json");
const MOD: &str = "tests/mods/campaign_marches";
const ROME: &str = "rome:rome";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("play_campaign_battle_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().replace('\\', "/")
}

/// Runs `il_cli play` with the test campaign's mod and the requests on
/// standard input; every line it answers is held to the schema.
fn play(requests: &[Value]) -> Vec<Value> {
    play_with(&[MOD], requests)
}

/// [`play`] with these mods after the flagship.
fn play_with(mods: &[&str], requests: &[Value]) -> Vec<Value> {
    let mut input = Vec::new();
    for line in requests {
        input.extend_from_slice(line.to_string().as_bytes());
        input.push(b'\n');
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .arg("play")
        .args(mods.iter().flat_map(|m| ["--mod", m]))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("il_cli runs");
    let mut stdin = child.stdin.take().expect("a pipe");
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output().expect("il_cli ends");
    writer.join().expect("the writer ends");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let responses: Vec<Value> = String::from_utf8(out.stdout)
        .expect("UTF-8 on standard output")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}")))
        .collect();
    assert_eq!(responses.len(), requests.len(), "{stderr}");
    for (i, (request, response)) in requests.iter().zip(&responses).enumerate() {
        // A request this file sends to be refused for its form says so in
        // its id.
        let meant_bad = request["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("bad_"));
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, request);
        assert_eq!(
            problems.is_empty(),
            !meant_bad,
            "request {i}: {problems:?}\n{request}"
        );
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, response);
        assert!(
            problems.is_empty(),
            "response {i}: {problems:?}\n{response}"
        );
        assert_eq!(response["id"], request["id"], "response {i}");
        // A battle's observation has a schema of its own; a campaign's is
        // held here.
        if let Some(observation) = response.get("observation")
            && observation.get("turn").is_some()
        {
            let problems = il_data::schema::validate_free(OBSERVATION_SCHEMA, observation);
            assert!(problems.is_empty(), "observation {i}: {problems:?}");
        }
    }
    responses
}

fn ok(response: &Value) -> &Value {
    assert_eq!(response["ok"], true, "{response}");
    response
}

fn refused<'a>(response: &'a Value, code: &str) -> &'a Value {
    assert_eq!(response["ok"], false, "{response}");
    assert_eq!(response["error"]["code"], code, "{response}");
    assert!(
        !response["error"]["hint"].as_str().unwrap_or("").is_empty(),
        "{response}"
    );
    response
}

/// Rome's march on ripa up to the battle: three requests.
fn to_the_battle() -> Vec<Value> {
    vec![
        json!({ "id": "load", "request": "load", "campaign": "cm:marches", "faction": ROME, "seed": 1 }),
        json!({ "id": "march", "request": "command", "faction": ROME, "kind": { "MoveArmy": { "army": 2, "to": "ripa" } } }),
        json!({ "id": "end", "request": "end_turn" }),
    ]
}

fn events_named<'a>(response: &'a Value, name: &str) -> Vec<&'a Value> {
    response["events"]
        .as_array()
        .expect("events")
        .iter()
        .filter_map(|row| row["event"].get(name))
        .collect()
}

fn regs() -> Arc<il_data::Registries> {
    let roots = [root().join("game"), root().join(MOD)];
    Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test maps"))
}

/// The task's second criterion. The battle is opened in the session, the
/// agent hands its side to the engine and steps to the end; `result` puts
/// the campaign where `ApplyBattleResult` with that result puts a world
/// restored from the snapshot taken before the battle, in this process.
#[test]
fn a_battle_fought_in_the_session_applies_as_apply_battle_result_does_in_process() {
    let dir = scratch("nested");
    let (before, recording) = (format!("{dir}/before.bin"), format!("{dir}/session.json5"));
    let mut requests = to_the_battle();
    requests.extend([
        json!({ "id": "see", "request": "observe", "as": ROME }),
        json!({ "id": "keep", "request": "snapshot", "name": "before", "path": before }),
        json!({ "id": "fight", "request": "resolve", "mode": "Play" }),
        json!({ "id": "early_end", "request": "end_turn" }),
        json!({ "id": "again", "request": "resolve", "mode": "Statistical" }),
        json!({ "id": "early_result", "request": "result" }),
        json!({ "id": "field", "request": "observe", "as": 0 }),
        json!({ "id": "not_mine", "request": "command", "player": 1, "kind": { "Halt": { "regiments": [0] } } }),
        json!({ "id": "hand_over", "request": "command", "player": 0, "kind": { "TransferControl": { "from": 0, "to": 255 } } }),
        json!({ "id": "fought", "request": "step", "until": { "phase": "Ended" }, "max_ticks": 60000, "events": "none" }),
        json!({ "id": "result", "request": "result" }),
        json!({ "id": "after", "request": "observe", "as": ROME }),
        json!({ "id": "late_step", "request": "step", "ticks": 1 }),
        json!({ "id": "write", "request": "record", "campaign": recording }),
    ]);
    let responses = play(&requests);
    let at = |id: &str| {
        let i = requests
            .iter()
            .position(|r| r["id"] == id)
            .expect("a request");
        &responses[i]
    };

    // The turn stops at the battle and the observation shows both forces
    // whole, the ground and the formula's odds.
    let ended = ok(at("end"));
    assert_eq!(ended["waiting"], json!({ "for": "battle", "battle": 0 }));
    assert_eq!(ended["campaign_phase"], "Resolution");
    let pending = &ok(at("see"))["observation"]["pending_battle"];
    assert_eq!(pending["attacker"], ROME);
    assert_eq!(pending["defender"], "greece:greece");
    assert_eq!(pending["attackers"].as_array().unwrap().len(), 1);
    assert_eq!(pending["defenders"].as_array().unwrap().len(), 3);
    let (ours, theirs) = (
        pending["strength_attacker"].as_u64().unwrap(),
        pending["strength_defender"].as_u64().unwrap(),
    );
    let chance = pending["attacker_chance"].as_f64().unwrap();
    assert!(
        ours > 0 && theirs > ours && chance > 0.0 && chance < 0.5,
        "{pending}"
    );

    // The battle opens inside the session: a battle's header beside the
    // campaign's, Rome on side 0, the Greeks the engine's.
    let open = ok(at("fight"));
    assert_eq!(open["battle"], 0);
    assert_eq!(
        (&open["tick"], &open["phase"]),
        (&json!(0), &json!("Deployment"))
    );
    assert_eq!(
        (&open["turn"], &open["campaign_phase"]),
        (&json!(0), &json!("Resolution"))
    );
    assert_eq!(
        open["players"],
        json!([
            { "player": 0, "sides": [0], "controller": "agent" },
            { "player": 1, "sides": [1], "controller": "engine" },
        ])
    );
    refused(at("early_end"), "play.battle_open");
    refused(at("again"), "play.battle_open");
    refused(at("early_result"), "play.no_result");
    refused(at("not_mine"), "play.not_your_player");
    // The field is seen as a battle's fair view shows it.
    let field = &ok(at("field"))["observation"];
    assert_eq!(field["view"], "fair");
    assert_eq!(field["regiments"].as_array().unwrap().len(), 2);
    ok(at("hand_over"));
    let fought = ok(at("fought"));
    assert_eq!(fought["phase"], "Ended");

    // `result` applies it and the session is the campaign's again.
    let applied = ok(at("result"));
    assert_eq!(applied["tick"], Value::Null);
    assert_eq!(applied["applied"], json!({ "turn": 0, "seq": 2 }));
    assert_eq!(
        applied["fair"], true,
        "a battle fought fairly keeps the mark"
    );
    let resolved = events_named(applied, "BattleResolved");
    assert_eq!(resolved.len(), 1);
    assert_eq!(resolved[0]["mode"], Value::Null, "it was fought");
    let result: BattleResult =
        serde_json::from_value(applied["result"].clone()).expect("a battle's result");
    assert!(result.duration_ticks > 0);
    let winner = ["rome:rome", "greece:greece"][usize::from(result.winner.expect("it ended"))];
    assert_eq!(resolved[0]["winner"], winner);
    assert_eq!(applied["turn"], 1, "the turn ran on to its end");
    refused(at("late_step"), "play.not_a_battle");
    assert_eq!(
        ok(at("after"))["observation"]["pending_battle"],
        Value::Null
    );

    // In process: the world as it stood before the battle, given the same
    // result as a command of Rome's.
    let file = il_save::read(Path::new(&before)).expect("the save was written");
    assert_eq!(file.header.kind, il_save::SaveKind::Campaign);
    assert_eq!(file.header.turn, Some(0));
    let loaded = il_save::load_campaign(&file, &regs()).expect("it loads");
    assert!(loaded.warnings.is_empty() && loaded.battle.is_none());
    let mut world = loaded.world;
    assert_eq!(
        world.hash().to_string(),
        at("keep")["hash"].as_str().unwrap()
    );
    let battle = world.pending().expect("the battle waits").id;
    let command = world.command(
        FactionId(0),
        CampaignCommandKind::ApplyBattleResult {
            battle,
            result: Box::new(result),
        },
    );
    world.apply(&command).expect("the result is the battle's");
    assert_eq!(world.hash().to_string(), applied["hash"].as_str().unwrap());
    assert_eq!(u64::from(world.turn().0), applied["turn"].as_u64().unwrap());

    // The recording holds the result, so `campaign run` plays the session
    // again without a battle.
    ok(at("write"));
    let run = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args([
            "campaign",
            "run",
            "cm:marches",
            "--turns",
            "1",
            "--mod",
            MOD,
            "--commands",
        ])
        .arg(&recording)
        .output()
        .expect("il_cli runs");
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let line = format!("1,{}", applied["hash"].as_str().unwrap());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), line);
}

/// T5-040, and the phase's exit criterion without a window: a campaign
/// saved at tick 400 of a battle and restored in a fresh session goes on
/// with the battle's hashes and ends at the campaign's hash, as the
/// session that was not interrupted does.
#[test]
fn a_campaign_saved_inside_a_battle_goes_on_alike_in_a_fresh_session() {
    let dir = scratch("save");
    let file = format!("{dir}/mid_battle.ilsv");
    let on = [
        json!({ "id": "to_800", "request": "step", "ticks": 400, "events": "none" }),
        json!({ "id": "fought", "request": "step", "until": { "phase": "Ended" }, "max_ticks": 60000, "events": "none" }),
        json!({ "id": "result", "request": "result" }),
        json!({ "id": "after", "request": "observe", "as": ROME }),
    ];
    let mut first = to_the_battle();
    first.extend([
        json!({ "id": "fight", "request": "resolve", "mode": "Play" }),
        json!({ "id": "hand_over", "request": "command", "player": 0, "kind": { "TransferControl": { "from": 0, "to": 255 } } }),
        json!({ "id": "to_400", "request": "step", "ticks": 400, "events": "none" }),
        json!({ "id": "bad_name", "request": "snapshot", "name": "Mid Battle", "path": format!("{dir}/never.ilsv") }),
        json!({ "id": "keep", "request": "snapshot", "name": "mid", "path": file }),
    ]);
    first.extend(on.iter().cloned());
    let mut second = vec![json!({ "id": "back", "request": "restore", "path": file })];
    second.extend(on.iter().cloned());
    let (a, b) = (play(&first), play(&second));
    let at = |requests: &[Value], responses: &[Value], id: &str| {
        let i = requests
            .iter()
            .position(|r| r["id"] == id)
            .expect("a request");
        responses[i].clone()
    };
    let (in_a, in_b) = (
        |id: &str| at(&first, &a, id),
        |id: &str| at(&second, &b, id),
    );

    // The file is the campaign's save with the battle in it; a refused
    // name wrote nothing.
    assert_eq!(in_a("bad_name")["ok"], false);
    assert!(!Path::new(&format!("{dir}/never.ilsv")).exists());
    let kept = in_a("keep");
    ok(&kept);
    assert_eq!(
        (&kept["snapshot_tick"], &kept["snapshot_turn"]),
        (&json!(400), &json!(0))
    );
    let header = il_save::read_header(Path::new(&file)).expect("a save");
    assert_eq!(header.kind, il_save::SaveKind::Campaign);
    assert_eq!(header.schema_version, il_save::CAMPAIGN_SAVE_VERSION);
    assert_eq!((header.turn, header.tick), (Some(0), Some(400)));
    assert_eq!(
        header.summary,
        "cm:marches, rome:rome, turn 0, battle 0 at tick 400"
    );

    // The fresh session stands where the save was written: in the battle,
    // at its tick, with the campaign waiting for it.
    let back = in_b("back");
    ok(&back);
    assert_eq!(back["battle"], 0);
    assert_eq!(
        (&back["tick"], &back["snapshot_tick"]),
        (&json!(400), &json!(400))
    );
    assert_eq!(
        (&back["turn"], &back["snapshot_turn"]),
        (&json!(0), &json!(0))
    );
    assert_eq!(back["hash"], kept["hash"], "the battle's hash at the save");
    assert_eq!(back["waiting"], json!({ "for": "battle", "battle": 0 }));
    assert_eq!(back["fair"], false, "a restore ends the mark");
    assert_eq!(back.get("warnings"), None, "the content has not changed");
    // Both sides are the engine's: the hand-over is in the save.
    assert_eq!(
        back["players"],
        json!([
            { "player": 0, "sides": [0], "controller": "engine" },
            { "player": 1, "sides": [1], "controller": "engine" },
        ])
    );

    // The battle's hash at tick 800 and at its end, its result, and the
    // campaign's hash after the result are the unbroken session's.
    for id in ["to_800", "fought", "result", "after"] {
        let (x, y) = (in_a(id), in_b(id));
        ok(&x);
        ok(&y);
        assert_eq!(x["hash"], y["hash"], "{id}");
        assert_eq!((&x["tick"], &x["turn"]), (&y["tick"], &y["turn"]), "{id}");
    }
    assert_eq!(in_a("to_800")["tick"], 800);
    assert_eq!(in_a("result")["result"], in_b("result")["result"]);
    assert_eq!(
        in_a("after")["observation"]["provinces"],
        in_b("after")["observation"]["provinces"]
    );

    // `campaign run` goes on with a campaign save, and not from inside a
    // battle.
    let run = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args([
            "campaign",
            "run",
            "cm:marches",
            "--turns",
            "2",
            "--mod",
            MOD,
        ])
        .args(["--restore-from", &file])
        .output()
        .expect("il_cli runs");
    assert_eq!(run.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("was written inside a battle"), "{stderr}");
}

/// The owner's decision 53 in the protocol: the same save under content
/// that has changed since (a mod more) loads with warnings, and the
/// battle that was being fought is not continued: the campaign waits at
/// its choice.
#[test]
fn a_save_under_changed_content_loads_with_warnings_at_the_battles_choice() {
    let dir = scratch("changed");
    let file = format!("{dir}/mid_battle.ilsv");
    let mut first = to_the_battle();
    first.extend([
        json!({ "id": "fight", "request": "resolve", "mode": "Play" }),
        json!({ "id": "to_400", "request": "step", "ticks": 400, "events": "none" }),
        json!({ "id": "keep", "request": "snapshot", "name": "mid", "path": file }),
    ]);
    let a = play(&first);
    ok(a.last().unwrap());
    let second = [
        json!({ "id": "back", "request": "restore", "path": file }),
        json!({ "id": "see", "request": "observe", "as": ROME }),
        json!({ "id": "no_battle", "request": "step", "ticks": 1 }),
        json!({ "id": "answer", "request": "resolve", "mode": "Statistical" }),
    ];
    let b = play_with(&[MOD, "tests/mods/speed_override"], &second);
    let back = ok(&b[0]);
    let warnings: Vec<&str> = back["warnings"]
        .as_array()
        .expect("warnings")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(
        warnings[0].contains("is enabled and was not when the save was written"),
        "{warnings:?}"
    );
    assert!(
        warnings[1].starts_with("the battle in progress is not continued"),
        "{warnings:?}"
    );
    assert_eq!(back.get("battle"), None);
    assert_eq!(back["tick"], Value::Null, "the session is the campaign's");
    assert_eq!(back["waiting"], json!({ "for": "battle", "battle": 0 }));
    assert_ne!(ok(&b[1])["observation"]["pending_battle"], Value::Null);
    refused(&b[2], "play.not_a_battle");
    let answered = ok(&b[3]);
    assert_eq!(events_named(answered, "BattleResolved").len(), 1);
}

/// The two answers that need no fighting, the refusals of `resolve`, and
/// the mark a result sent by hand ends.
#[test]
fn a_waiting_battle_is_answered_by_the_formula_or_by_a_simulated_battle() {
    let mut requests =
        vec![json!({ "id": "no_session", "request": "resolve", "mode": "Statistical" })];
    requests.extend(to_the_battle());
    requests.extend([
        json!({ "id": "bad_no_mode", "request": "resolve" }),
        json!({ "id": "bad_mode", "request": "resolve", "mode": "statistical" }),
        json!({ "id": "engine", "request": "resolve", "mode": "Statistical", "faction": "greece:greece" }),
        json!({ "id": "simulated_here", "request": "command", "faction": ROME, "kind": { "AutoResolve": { "battle": 0, "mode": "Simulated" } } }),
        json!({ "id": "formula", "request": "resolve", "mode": "Statistical", "faction": ROME }),
        json!({ "id": "none_left", "request": "resolve", "mode": "Statistical" }),
    ]);
    let responses = play(&requests);
    let at = |id: &str| {
        let i = requests
            .iter()
            .position(|r| r["id"] == id)
            .expect("a request");
        &responses[i]
    };
    refused(at("no_session"), "play.no_session");
    refused(at("bad_no_mode"), "play.bad_field");
    refused(at("bad_mode"), "play.bad_field");
    refused(at("engine"), "play.not_your_faction");
    refused(at("simulated_here"), "order.simulated_elsewhere");
    let formula = ok(at("formula"));
    assert_eq!(formula["fair"], true);
    assert_eq!(formula["turn"], 1);
    let resolved = events_named(formula, "BattleResolved");
    assert_eq!(resolved[0]["mode"], "Statistical");
    let by_formula: BattleResult =
        serde_json::from_value(formula["result"].clone()).expect("a battle's result");
    assert_eq!(by_formula.duration_ticks, 0);
    refused(at("none_left"), "order.no_battle_pending");

    // The same campaign again: a simulated battle, and beside it a result
    // sent by hand, which is taken when it is the battle's and ends the
    // fair mark.
    let mut requests = to_the_battle();
    requests.push(json!({ "id": "simulated", "request": "resolve", "mode": "Simulated" }));
    let simulated = play(&requests);
    let simulated = ok(simulated.last().unwrap());
    assert_eq!(simulated["fair"], true);
    assert_eq!(
        events_named(simulated, "BattleResolved")[0]["mode"],
        Value::Null
    );
    let stepped: BattleResult =
        serde_json::from_value(simulated["result"].clone()).expect("a battle's result");
    assert!(stepped.duration_ticks > 0 && stepped.winner.is_some());

    let mut of_another = formula["result"].clone();
    of_another["sides"][0]["regiments"][0]["id"] = json!(99);
    let mut requests = to_the_battle();
    requests.extend([
        json!({ "id": "wrong", "request": "command", "faction": ROME, "kind": { "ApplyBattleResult": { "battle": 0, "result": of_another } } }),
        json!({ "id": "by_hand", "request": "command", "faction": ROME, "kind": { "ApplyBattleResult": { "battle": 0, "result": simulated["result"] } } }),
        json!({ "id": "battle_session", "request": "load", "scenario": "tests/scenarios/idle_1000.json5" }),
        json!({ "id": "not_a_campaign", "request": "resolve", "mode": "Play" }),
    ]);
    let responses = play(&requests);
    let wrong = refused(&responses[3], "order.bad_result");
    assert_eq!(wrong["fair"], true, "a refused result changes nothing");
    let by_hand = ok(&responses[4]);
    assert_eq!(by_hand["fair"], false);
    // The same result, the same campaign.
    assert_eq!(by_hand["hash"], simulated["hash"]);
    refused(&responses[6], "play.not_a_campaign");
}

/// The worked battle of Agent Interface Spec §6.9
/// (`docs/schemas/examples/play.campaign-battle.jsonl`) is what the binary
/// answers to its requests in batch mode, on every system: Rome marches on
/// Samnium, reads the odds, takes the formula's result and owns the
/// province; the same battle, opened to be fought, holds the campaign's
/// requests back.
#[test]
fn the_worked_battle_session_is_what_the_binary_answers() {
    let dir = scratch("worked");
    let text =
        std::fs::read_to_string(root().join("docs/schemas/examples/play.campaign-battle.jsonl"))
            .unwrap();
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
    let run = |args: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_il_cli"))
            .current_dir(root())
            .args(args)
            .output()
            .expect("il_cli runs");
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let (exit, stdout, stderr) = run(&["play", "--script", &script, "--out", &out]);
    assert_eq!(exit, Some(0), "{stderr}");
    assert_eq!(stdout, "", "the responses went to the file");
    let answered: Vec<Value> = std::fs::read_to_string(&out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(answered.len(), expected.len());
    for (i, (got, want)) in answered.iter().zip(&expected).enumerate() {
        assert_eq!(got, want, "response {}", i + 1);
    }

    // What the session is there to show.
    let of = |request: &str| -> Vec<&Value> {
        expected
            .iter()
            .filter(|r| r["request"] == request)
            .collect()
    };
    let waiting = &of("observe")[0]["observation"]["pending_battle"];
    assert_eq!(waiting["province"], "samnium");
    assert_eq!(waiting["attacker"], ROME);
    let chance = waiting["attacker_chance"].as_f64().unwrap();
    assert!(
        waiting["strength_attacker"].as_u64() > waiting["strength_defender"].as_u64()
            && chance > 0.5
    );
    let owner = |observation: &Value| {
        observation["provinces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["province"] == "samnium")
            .unwrap()["owner"]
            .clone()
    };
    assert_ne!(owner(&of("observe")[0]["observation"]), ROME);
    let formula = ok(of("resolve")[0]);
    assert_eq!(events_named(formula, "BattleResolved")[0]["winner"], ROME);
    assert_eq!(events_named(formula, "ProvinceCaptured")[0]["by"], ROME);
    assert_eq!(owner(&of("observe")[1]["observation"]), ROME);
    // The battle opened to be fought: it has a tick, and the campaign waits.
    let opened = ok(of("resolve")[1]);
    assert_eq!(opened["tick"], 0);
    assert_eq!(opened["turn"], 0);
    let codes: Vec<&str> = expected
        .iter()
        .filter_map(|r| r["error"]["code"].as_str())
        .collect();
    assert_eq!(
        codes,
        ["order.battle_pending", "play.battle_open", "play.no_result"]
    );

    // The recording the session wrote plays to the hash the formula left.
    let recorded = of("record")[0];
    let file = recorded["written"][0].as_str().unwrap();
    let turn = recorded["turn"].as_u64().unwrap();
    let (exit, stdout, stderr) = run(&[
        "campaign",
        "run",
        "rome:mediterranean",
        "--turns",
        &turn.to_string(),
        "--commands",
        file,
    ]);
    assert_eq!(exit, Some(0), "{stderr}");
    let last = stdout.lines().last().expect("a line a turn");
    assert_eq!(
        last,
        format!("{turn},{}", recorded["hash"].as_str().unwrap())
    );
}
