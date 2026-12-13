//! `il_cli play` on the built binary (T4-020, Agent Interface Spec §6,
//! REQ-AGT-010): a scenario's scripted commands sent over the protocol at
//! their ticks give the hashes of `il_cli run` on the file; a battle played
//! to its end returns the result `autoresolve --ai none` prints; and no
//! line, however malformed, ends the session or goes unanswered.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use il_cli::autoresolve::{AiPlayers, AutoresolveOptions, autoresolve};
use il_sim_battle::Scenario;
use serde_json::{Value, json};

const PLAY_SCHEMA: &str = include_str!("../../../docs/schemas/play.schema.json");
const EVENTS_SOURCE: &str = include_str!("../../il_sim_battle/src/events.rs");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// What one `il_cli play` process answered.
struct Played {
    responses: Vec<Value>,
    exit: Option<i32>,
    stderr: String,
}

/// Runs `il_cli play` from the workspace root with `input` on standard
/// input, and parses every line it answered.
fn play(input: &[u8]) -> Played {
    play_with(&[], input)
}

/// [`play`] with more arguments (`--mod <dir>`).
fn play_with(args: &[&str], input: &[u8]) -> Played {
    let mut child = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .arg("play")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("il_cli runs");
    let mut stdin = child.stdin.take().expect("a pipe");
    let input = input.to_vec();
    // Written from a thread: the process answers as it reads, and a full
    // pipe on either side must not stop the other.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output().expect("il_cli ends");
    writer.join().expect("the writer ends");
    let stdout = String::from_utf8(out.stdout).expect("UTF-8 on standard output");
    let responses = stdout
        .lines()
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("a response that is not JSON ({e}): {line}"))
        })
        .collect();
    Played {
        responses,
        exit: out.status.code(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn text(lines: &[Value]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        out.extend_from_slice(line.to_string().as_bytes());
        out.push(b'\n');
    }
    out
}

/// Every response is one the schema allows, and answers its request.
fn check_responses(played: &Played, requests: usize) {
    assert_eq!(played.exit, Some(0), "{}", played.stderr);
    assert_eq!(played.responses.len(), requests, "{}", played.stderr);
    for (i, r) in played.responses.iter().enumerate() {
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, r);
        assert!(problems.is_empty(), "response {i}: {problems:?}\n{r}");
    }
}

/// The session that plays a scenario file's own commands: a `load` without
/// the script, each command sent as a `command` request once the battle
/// stands one tick before the command's, and a last step to `end`.
fn session_of(scenario: &str, parsed: &Scenario, end: Value) -> Vec<Value> {
    let mut commands = parsed.commands.clone();
    commands.sort_by_key(|c| (c.tick, c.player, c.seq));
    let mut lines = vec![json!({ "id": "load", "request": "load", "scenario": scenario })];
    let mut at = 0u32;
    for c in &commands {
        let before = c.tick.0 - 1;
        if before > at {
            lines.push(json!({ "request": "step", "until": { "tick": before }, "max_ticks": 200_000, "events": "none" }));
            at = before;
        }
        lines.push(json!({
            "id": format!("{}:{}", c.tick.0, c.seq),
            "request": "command",
            "player": c.player.0,
            "kind": serde_json::to_value(&c.kind).expect("a command kind is JSON"),
        }));
    }
    lines.push(json!({ "id": "end", "request": "step", "until": end, "max_ticks": 200_000, "events": "none" }));
    lines
}

/// T4-020's first criterion: `move_reform_2000`'s sixteen scripted commands
/// given over the protocol at their ticks. Every response's hash is the one
/// `il_cli run` has for that tick, and the sim refuses none of them.
#[test]
fn the_scripted_commands_through_the_protocol_give_runs_hashes() {
    const TICKS: u32 = 9_100;
    let file = "tests/scenarios/move_reform_2000.json5";
    let scenario = il_cli::load_scenario(&root().join(file)).unwrap();
    assert_eq!(scenario.commands.len(), 16);
    let last = scenario.commands.iter().map(|c| c.tick.0).max().unwrap();
    assert!(last < TICKS, "the run covers every scripted command");

    // The reference runs beside the session: each is about a minute.
    let reference = std::thread::spawn(move || {
        let mut opts = il_cli::RunOptions::new(root().join(file), TICKS);
        opts.content_root = root().join("game");
        let mut sink = Vec::new();
        il_cli::run(&opts, &mut sink).expect("the scenario runs")
    });
    let lines = session_of(file, &scenario, json!({ "tick": TICKS }));
    let played = play(&text(&lines));
    let hashes: BTreeMap<u32, String> = reference
        .join()
        .expect("the reference run ends")
        .into_iter()
        .map(|(tick, hash)| (tick.0, hash.to_string()))
        .collect();

    check_responses(&played, lines.len());
    let mut compared = 0;
    let mut queued = 0;
    for (request, r) in lines.iter().zip(&played.responses) {
        assert_eq!(r["ok"], true, "{request}\n{r}");
        assert_eq!(r["fair"], true, "{r}");
        let tick = r["tick"].as_u64().expect("a tick") as u32;
        if tick > 0 {
            assert_eq!(
                r["hash"].as_str(),
                hashes.get(&tick).map(String::as_str),
                "tick {tick}: the played battle left the scripted one"
            );
            compared += 1;
        }
        match request["request"].as_str() {
            Some("command") => {
                assert_eq!(r["queued"]["tick"], tick + 1, "{r}");
                queued += 1;
            }
            Some("step") => {
                assert_eq!(r["rejected"], json!([]), "{r}");
                assert_eq!(r["events"], json!([]), "events: none lists nothing");
            }
            _ => {}
        }
    }
    assert_eq!(queued, 16);
    assert!(compared > 16, "hashes were compared at every command tick");
    let end = played.responses.last().unwrap();
    assert_eq!(end["tick"], TICKS);
    assert_eq!(end["stopped"], "tick");
    let fed: u64 = played
        .responses
        .iter()
        .filter_map(|r| r["fed"].as_u64())
        .sum();
    assert_eq!(fed, 16, "what was queued is what was fed");
}

/// T4-020's third criterion: the four-phase scenario played to its end,
/// through its deployment, with its own commands sent over the protocol,
/// returns the `BattleResult` of `autoresolve --ai none` on the file; and
/// so does a session that lets the file's script run (`script: true`).
#[test]
fn a_battle_played_to_its_end_returns_autoresolves_result() {
    let file = "tests/scenarios/phases_all_four.json5";
    let scenario = il_cli::load_scenario(&root().join(file)).unwrap();
    let opts = AutoresolveOptions {
        scenario: root().join(file),
        max_ticks: None,
        threads: 1,
        report: None,
        content_root: root().join("game"),
        mods: Vec::new(),
        ai: AiPlayers::None,
        record_replay: None,
    };
    let (result, ended) = autoresolve(&opts, &mut Vec::new()).unwrap();
    assert!(ended);
    let expected = serde_json::to_value(&result).unwrap();

    let mut lines = session_of(file, &scenario, json!({ "phase": "Ended" }));
    lines.insert(1, json!({ "id": "early", "request": "result" }));
    lines.push(json!({ "id": "result", "request": "result" }));
    lines.push(json!({ "id": "late", "request": "command", "player": 0, "kind": "Surrender" }));
    lines.push(json!({ "id": "after", "request": "step", "ticks": 5 }));
    lines.push(json!({ "id": "bye", "request": "quit" }));
    lines.push(json!({ "id": "unread", "request": "result" }));
    let played = play(&text(&lines));
    // `quit` ends the session: the line after it is never answered.
    check_responses(&played, lines.len() - 1);
    let by_id = |id: &str| {
        played
            .responses
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("a response to {id}"))
    };
    assert_eq!(by_id("load")["phase"], "Deployment");
    assert_eq!(by_id("load")["tick"], 0);
    assert_eq!(
        by_id("load")["players"],
        json!([
            { "player": 0, "sides": [0], "controller": "agent" },
            { "player": 1, "sides": [1], "controller": "agent" },
        ])
    );
    assert_eq!(by_id("early")["error"]["code"], "play.no_result");
    let end = by_id("end");
    assert_eq!(end["stopped"], "phase", "{end}");
    assert_eq!(end["phase"], "Ended");
    assert_eq!(by_id("result")["result"], expected);
    assert_eq!(by_id("late")["error"]["code"], "play.battle_ended");
    assert_eq!(by_id("after")["stepped"], 0);
    assert_eq!(by_id("after")["stopped"], "ended");
    assert_eq!(by_id("bye")["ok"], true);
    for r in &played.responses {
        if r["request"] == "command" && r["ok"] == true {
            assert!(r["queued"]["tick"].is_u64(), "{r}");
        }
        assert_eq!(r.get("rejected").unwrap_or(&json!([])), &json!([]), "{r}");
    }

    // The same battle with the file's script fed by the session.
    let scripted = [
        json!({ "request": "load", "scenario": file, "script": true }),
        json!({ "request": "step", "until": { "event": "Ended" }, "max_ticks": 200_000 }),
        json!({ "request": "result" }),
    ];
    let played = play(&text(&scripted));
    check_responses(&played, 3);
    assert_eq!(played.responses[1]["stopped"], "event");
    let events = played.responses[1]["events"].as_array().unwrap();
    assert!(
        events
            .iter()
            .any(|e| e["event"]["PhaseChanged"]["to"] == "Pursuit"),
        "the phases are battle-level events, always listed"
    );
    assert!(
        events
            .iter()
            .all(|e| e["event"].get("SoldierDied").is_none()),
        "per-soldier events are counted, not listed, by default"
    );
    let died: u64 = played.responses[1]["counts"]["regiments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["died"].as_u64().unwrap())
        .sum();
    assert!(died > 0, "the fair view counts the losses it may know");
    assert!(died <= u64::from(result.summary.total_killed));
    assert_eq!(played.responses[2]["result"], expected);
}

/// A seeded generator for the fuzz: the test must fail the same way twice.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

/// Requests that are well formed, as raw material to break.
const VALID: [&str; 6] = [
    r#"{"id": 1, "request": "load", "scenario": "tests/scenarios/idle_1000.json5", "threads": 1, "ai": "none", "script": false}"#,
    r#"{"id": 2, "request": "step", "until": {"event": "Engaged", "regiment": 0}, "max_ticks": 5, "events": "all", "as": 0}"#,
    r#"{"id": 3, "request": "command", "player": 0, "kind": {"Move": {"regiments": [0], "target": [300, 200], "facing": null, "speed": "Run"}}}"#,
    r#"{"id": 4, "request": "step", "ticks": 1}"#,
    r#"{"id": 5, "request": "result"}"#,
    r#"{"id": 6, "request": "quit"}"#,
];

/// Lines that are JSON objects with a known request and something wrong.
const WRONG: [&str; 44] = [
    r#"{"request": "step"}"#,
    r#"{"request": "step", "ticks": 0}"#,
    r#"{"request": "step", "ticks": -3}"#,
    r#"{"request": "step", "ticks": 1.5}"#,
    r#"{"request": "step", "ticks": "ten"}"#,
    r#"{"request": "step", "ticks": 200001}"#,
    r#"{"request": "step", "ticks": 18446744073709551616}"#,
    r#"{"request": "step", "ticks": 1, "until": {"tick": 9}}"#,
    r#"{"request": "step", "until": 9}"#,
    r#"{"request": "step", "until": {}}"#,
    r#"{"request": "step", "until": {"tick": 9, "phase": "Battle"}}"#,
    r#"{"request": "step", "until": {"phase": "Lunch"}}"#,
    r#"{"request": "step", "until": {"event": "Tea"}}"#,
    r#"{"request": "step", "until": {"regiment": 1}}"#,
    r#"{"request": "step", "until": {"tick": 9}, "max_ticks": 0}"#,
    r#"{"request": "step", "ticks": 1, "events": "some"}"#,
    r#"{"request": "step", "ticks": 1, "as": "me"}"#,
    r#"{"request": "step", "ticks": 1, "as": 77}"#,
    r#"{"request": "step", "ticks": 1, "as": 255}"#,
    r#"{"request": "step", "ticks": 1, "as": 256}"#,
    r#"{"request": "step", "ticks": 1, "speed": 2}"#,
    r#"{"request": "command"}"#,
    r#"{"request": "command", "player": 0}"#,
    r#"{"request": "command", "kind": "Halt"}"#,
    r#"{"request": "command", "player": 0, "kind": 5}"#,
    r#"{"request": "command", "player": 0, "kind": "Dance"}"#,
    r#"{"request": "command", "player": 0, "kind": {"Move": {"regiments": "all"}}}"#,
    r#"{"request": "command", "player": 0, "kind": {"Move": {"regiments": [0], "target": [1], "facing": null, "speed": "Run"}}}"#,
    r#"{"request": "command", "player": 0, "kind": {"Move": {"regiments": [-1], "target": [1, 2], "facing": null, "speed": "Run"}}}"#,
    r#"{"request": "command", "player": 0, "kind": {"Move": {"regiments": [0], "target": [1, 2], "facing": null, "speed": "Sprint"}}}"#,
    r#"{"request": "command", "player": 0, "kind": {"Halt": {"regiments": [0]}, "Pause": null}}"#,
    r#"{"request": "command", "player": 9, "kind": "Pause"}"#,
    r#"{"request": "command", "player": 255, "kind": "Pause"}"#,
    r#"{"request": "command", "player": 300, "kind": "Pause"}"#,
    r#"{"request": "command", "player": 0, "kind": "Pause", "tick": 4}"#,
    r#"{"request": "result"}"#,
    r#"{"request": "result", "pretty": true}"#,
    r#"{"request": "load"}"#,
    r#"{"request": "load", "scenario": 5}"#,
    r#"{"request": "load", "scenario": "no/such.json5"}"#,
    r#"{"request": "load", "scenario": "docs/schemas/play.schema.json"}"#,
    r#"{"request": "load", "scenario": "tests/scenarios/idle_1000.json5", "ai": [9]}"#,
    r#"{"request": "load", "scenario": "tests/scenarios/idle_1000.json5", "threads": 0}"#,
    r#"{"request": "load", "setup": {"map_id": "rome:nowhere", "seed": 1, "sides": []}}"#,
];

/// One malformed line: never a request the protocol would carry out.
fn malformed(rng: &mut Rng) -> Vec<u8> {
    match rng.below(9) {
        // Bytes; no line break, and not the start of anything by accident.
        0 => {
            let len = 1 + rng.below(200);
            (0..len)
                .map(|_| match (rng.next() & 0xff) as u8 {
                    b'\n' | b'\r' => b' ',
                    b => b,
                })
                .collect()
        }
        // A request cut short.
        1 => {
            let whole = rng.pick(&VALID).as_bytes();
            whole[..1 + rng.below(whole.len() - 2)].to_vec()
        }
        // JSON that is not an object.
        2 => rng
            .pick(&[
                "null",
                "true",
                "17",
                "-0.5",
                "\"load\"",
                "[]",
                "[{\"request\": \"quit\"}]",
            ])
            .as_bytes()
            .to_vec(),
        // An object that names no request.
        3 => rng
            .pick(&[
                "{}",
                "{\"id\": 7}",
                "{\"request\": null}",
                "{\"request\": 3}",
                "{\"request\": [\"step\"]}",
                "{\"request\": \"jump\", \"ticks\": 5}",
                "{\"request\": \"Step\", \"ticks\": 5}",
                "{\"request\": \"reload\"}",
                "{\"Request\": \"quit\"}",
            ])
            .as_bytes()
            .to_vec(),
        // A request with an `id` of a type it cannot have.
        4 => {
            let id = *rng.pick(&["1.5", "[1]", "{\"a\": 1}", "true"]);
            format!("{{\"id\": {id}, \"request\": \"step\", \"ticks\": 1}}").into_bytes()
        }
        // Nesting far past any parser's patience.
        5 => {
            let depth = 200 + rng.below(20_000);
            let mut line = "[".repeat(depth);
            line.push_str(&"]".repeat(depth));
            line.into_bytes()
        }
        // A number no type holds, where a field is expected.
        6 => format!(
            "{{\"request\": \"step\", \"ticks\": 1e{}}}",
            400 + rng.below(600)
        )
        .into_bytes(),
        // A request with an unknown field.
        7 => {
            let whole = *rng.pick(&VALID);
            let field = *rng.pick(&[
                "\"x\": 1",
                "\"Ticks\": 3",
                "\"request \": \"quit\"",
                "\"v\": 1",
            ]);
            format!("{{{field}, {}", &whole[1..]).into_bytes()
        }
        // A known request with a field of the wrong shape or range.
        _ => rng.pick(&WRONG).as_bytes().to_vec(),
    }
}

/// T4-020's second criterion: two thousand seeded malformed lines, and two
/// longer than the line cap, into one session with a battle loaded. Each is
/// answered `ok: false` under a code, the battle stands where it stood, a
/// request among them is still carried out, and the process exits 0.
#[test]
fn two_thousand_malformed_lines_are_each_refused_and_the_session_goes_on() {
    let mut rng = Rng(0x1206_2026_0420_0001);
    let mut input: Vec<u8> = Vec::new();
    // Whether each line is one that must be refused.
    let mut refused: Vec<bool> = Vec::new();
    let mut push = |line: &[u8], bad: bool, input: &mut Vec<u8>| {
        input.extend_from_slice(line);
        input.push(b'\n');
        refused.push(bad);
    };
    push(VALID[0].as_bytes(), false, &mut input);
    for i in 0..2_000 {
        push(&malformed(&mut rng), true, &mut input);
        if i % 250 == 249 {
            push(VALID[3].as_bytes(), false, &mut input);
        }
        if i == 700 || i == 1_400 {
            let mut long = b"{\"request\": \"step\", \"ticks\": 1, \"pad\": \"".to_vec();
            long.resize(long.len() + (1 << 20), b'a');
            long.extend_from_slice(b"\"}");
            push(&long, true, &mut input);
        }
    }
    push(VALID[5].as_bytes(), false, &mut input);

    let played = play(&input);
    assert!(
        !played.stderr.contains("panicked"),
        "a line panicked the process:\n{}",
        played.stderr
    );
    check_responses(&played, refused.len());
    let mut codes: BTreeMap<String, u32> = BTreeMap::new();
    let mut tick = 0;
    for (i, (r, bad)) in played.responses.iter().zip(&refused).enumerate() {
        if *bad {
            assert_eq!(r["ok"], false, "line {i} was carried out: {r}");
            let code = r["error"]["code"].as_str().expect("a code").to_string();
            assert!(
                r["error"]["message"]
                    .as_str()
                    .is_some_and(|m| !m.is_empty()),
                "{r}"
            );
            assert!(r["error"]["hint"].is_string(), "{r}");
            assert_eq!(r["tick"], tick, "line {i} moved the battle: {r}");
            *codes.entry(code).or_default() += 1;
        } else {
            assert_eq!(r["ok"], true, "line {i}: {r}");
            tick = r["tick"].as_u64().unwrap();
        }
    }
    assert_eq!(
        tick, 8,
        "the eight steps among the noise were all carried out"
    );
    assert_eq!(codes.values().sum::<u32>(), 2_002);
    for code in [
        "play.bad_request",
        "play.unknown_request",
        "play.bad_field",
        "play.unknown_player",
        "play.not_your_player",
        "play.no_result",
        "cli.not_found",
        "schema.invalid_value",
    ] {
        assert!(
            codes.contains_key(code),
            "no line was refused as {code}: {codes:?}"
        );
    }
    for code in codes.keys() {
        assert!(
            il_cli::codes::lookup(code).is_some(),
            "{code} has no explain entry"
        );
    }
}

/// Commands that are well formed and absurd reach the sim and are judged
/// there, a tick later: none of them stops the session.
#[test]
fn absurd_commands_are_judged_by_the_sim_not_by_a_crash() {
    let kinds = [
        json!({ "Move": { "regiments": [0], "target": [1.0e30, -1.0e30], "facing": 1.0e30, "speed": "Run" } }),
        json!({ "Move": { "regiments": [4_294_967_295u32, 0, 0, 0], "target": [-5, -5], "facing": null, "speed": "Walk" } }),
        json!({ "Move": { "regiments": [], "target": [0, 0], "facing": null, "speed": "Walk" } }),
        json!({ "AttackRegiment": { "regiments": [0], "target": 0 } }),
        json!({ "AttackMove": { "regiments": [0], "target": [1.0e30, 1.0e30] } }),
        json!({ "SetFormation": { "regiments": [0], "template": "rome:nothing", "ranks": 255 } }),
        json!({ "SetFacing": { "regiments": [0], "facing": -1.0e30 } }),
        json!({ "UseAbility": { "regiment": 0, "ability": "rome:nothing", "target": null } }),
        json!({ "Deploy": { "regiment": 0, "position": [1.0e30, 0], "facing": 0, "template": null } }),
        json!({ "SetSpeed": { "mult_x100": 65535 } }),
        json!({ "TransferControl": { "from": 0, "to": 200 } }),
        json!("ConfirmDeployment"),
        json!("Pause"),
    ];
    let mut lines =
        vec![json!({ "request": "load", "scenario": "tests/scenarios/idle_1000.json5" })];
    for kind in &kinds {
        lines.push(json!({ "request": "command", "player": 0, "kind": kind }));
    }
    lines.push(json!({ "id": "judged", "request": "step", "ticks": 1 }));
    lines.push(json!({ "id": "on", "request": "step", "ticks": 40 }));
    let played = play(&text(&lines));
    assert!(!played.stderr.contains("panicked"), "{}", played.stderr);
    check_responses(&played, lines.len());
    let shaped = played
        .responses
        .iter()
        .filter(|r| r["request"] == "command")
        .inspect(|r| {
            // A kind whose shape the sim's own type refuses is a bad field;
            // anything else was queued for tick 1.
            if r["ok"] == true {
                assert_eq!(r["queued"]["tick"], 1, "{r}");
            } else {
                assert_eq!(r["error"]["code"], "play.bad_field", "{r}");
            }
        })
        .filter(|r| r["ok"] == true)
        .count();
    assert!(shaped >= 8, "most of the absurd commands are well formed");
    let judged = played
        .responses
        .iter()
        .find(|r| r["id"] == "judged")
        .unwrap();
    assert_eq!(judged["fed"], shaped);
    let rejected = judged["rejected"].as_array().unwrap();
    assert!(!rejected.is_empty(), "{judged}");
    for row in rejected {
        let code = row["code"].as_str().unwrap();
        assert!(il_cli::codes::lookup(code).is_some(), "{code}");
        assert_eq!(row["tick"], 1);
    }
    let on = played.responses.iter().find(|r| r["id"] == "on").unwrap();
    assert_eq!(on["tick"], 41, "{on}");
}

/// `--json` has no place on a session's standard output: exit 2, and the
/// envelope says why.
#[test]
fn play_with_json_is_refused_before_it_reads_a_line() {
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(["play", "--json"])
        .stdin(Stdio::null())
        .output()
        .expect("il_cli runs");
    assert_eq!(out.status.code(), Some(2));
    let envelope: Value = serde_json::from_slice(&out.stdout).expect("one envelope");
    assert_eq!(envelope["command"], "play");
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.bad_argument");
}

/// `step { until: { event } }` accepts exactly the sim's events: the list
/// in `play.rs` is the variants of `enum BattleEvent`, in order.
#[test]
fn the_event_names_are_the_sims_events() {
    let start = EVENTS_SOURCE
        .find("pub enum BattleEvent {")
        .expect("the enum is in events.rs");
    let body = &EVENTS_SOURCE[start..];
    let end = body.find("\n}").expect("the enum closes");
    let variants: Vec<&str> = body[..end]
        .lines()
        .skip(1)
        // A variant stands at one indent; its fields stand deeper.
        .filter(|line| line.starts_with("    ") && !line.starts_with("     "))
        .map(str::trim)
        .filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
        .map(|line| {
            line.split(|c: char| !c.is_ascii_alphanumeric())
                .next()
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(variants, il_cli::play::EVENT_NAMES);
}

/// T5-089: a step that stopped before what it waited for names the
/// condition and so says it was not met. Nobody fights in `idle_1000`.
#[test]
fn a_step_that_runs_out_names_the_condition_that_never_came() {
    let lines = [
        json!({ "request": "load", "scenario": "tests/scenarios/idle_1000.json5" }),
        json!({ "request": "step", "until": { "event": "Engaged", "regiment": 0 }, "max_ticks": 40 }),
        json!({ "request": "step", "until": { "tick": 60 } }),
        json!({ "request": "step", "ticks": 5 }),
        json!({ "request": "step", "until": { "phase": "Pursuit" }, "max_ticks": 10 }),
    ];
    let played = play(&text(&lines));
    check_responses(&played, lines.len());
    let r = &played.responses;
    assert_eq!(r[1]["stopped"], "max_ticks");
    assert_eq!(r[1]["stepped"], 40);
    assert_eq!(r[1]["unmet"], json!({ "event": "Engaged", "regiment": 0 }));
    // A condition that came, and a count of ticks, leave nothing unmet.
    assert_eq!(r[2]["stopped"], "tick");
    assert!(r[2].get("unmet").is_none(), "{}", r[2]);
    assert_eq!(r[3]["stopped"], "ticks");
    assert!(r[3].get("unmet").is_none(), "{}", r[3]);
    assert_eq!(r[4]["stopped"], "max_ticks");
    assert_eq!(r[4]["unmet"], json!({ "phase": "Pursuit" }));
}

/// T5-089, the definition of `fled` (Agent Interface Spec §6): the soldiers
/// who left the field routing, and not those who routed and rallied; the
/// same for the side that goes on to win.
///
/// The session (`tests/mods/rout_and_rally` over `fear_and_mire`): a horn
/// frightens sixty unhurt hastati into a rout sixty metres from their
/// escape edge; the horn's regiment runs off; the first of the routers
/// leave the field; an ally's call steadies the rest, who rally. The
/// horn's side then withdraws, so the side that routed wins.
#[test]
fn fled_counts_who_left_the_field_and_not_who_rallied() {
    let general =
        json!({ "unit_type": "rome:general", "rank": 1, "name_key": "rome.generals.placeholder" });
    let regiment = |id: u32, unit: &str, x: f32, y: f32, facing: f32| json!({ "id": id, "unit_type": unit, "count": 60, "formation": "rome:line", "position": [x, y], "facing_deg": facing });
    let setup = json!({
        "map_id": "rome:test_field",
        "seed": 7,
        "sides": [
            { "faction": "rome:rome", "player": 0, "deployment_zone": 0, "general": general,
              "regiments": [regiment(1, "dread:hornblower", 360.0, 540.0, 0.0)] },
            { "faction": "rome:rome", "player": 1, "deployment_zone": 1, "general": general,
              "regiments": [
                  regiment(2, "levy:fainthearted", 400.0, 540.0, 180.0),
                  regiment(3, "levy:crier", 400.0, 420.0, 180.0),
              ] },
        ],
    });
    let command =
        |player: u8, kind: Value| json!({ "request": "command", "player": player, "kind": kind });
    let lines = [
        json!({ "request": "load", "setup": setup }),
        command(
            0,
            json!({ "FireMode": { "regiments": [0], "mode": "Hold" } }),
        ),
        command(
            1,
            json!({ "FireMode": { "regiments": [1, 2], "mode": "Hold" } }),
        ),
        command(
            0,
            json!({ "UseAbility": { "regiment": 0, "ability": "dread:horn", "target": "SelfTarget" } }),
        ),
        // 4: the rout.
        json!({ "request": "step", "until": { "event": "MoraleChanged", "regiment": 1 }, "max_ticks": 400, "as": "debug" }),
        command(
            0,
            json!({ "Move": { "regiments": [0], "target": [60, 540], "speed": "Run" } }),
        ),
        // 6: the first men reach the edge.
        json!({ "request": "step", "until": { "tick": 270 }, "as": "debug" }),
        command(
            1,
            json!({ "UseAbility": { "regiment": 2, "ability": "levy:rally_call", "target": { "Regiment": 1 } } }),
        ),
        // 8: the rally.
        json!({ "request": "step", "until": { "event": "Rallied", "regiment": 1 }, "max_ticks": 600, "as": "debug" }),
        // 9: nobody leaves after it.
        json!({ "request": "step", "ticks": 400, "as": "debug" }),
        json!({ "request": "observe", "as": "debug", "detail": "regiments" }),
        command(0, json!({ "Withdraw": { "regiments": [0] } })),
        // 12: to the end.
        json!({ "request": "step", "until": { "phase": "Ended" }, "max_ticks": 12_000, "as": "debug" }),
        json!({ "request": "result" }),
    ];
    let played = play_with(
        &[
            "--mod",
            "tests/mods/fear_and_mire",
            "--mod",
            "tests/mods/rout_and_rally",
        ],
        &text(&lines),
    );
    check_responses(&played, lines.len());
    let r = &played.responses;
    for (i, response) in r.iter().enumerate() {
        assert_eq!(response["ok"], true, "request {i}: {response}");
    }
    // The regiment routed, unhurt, and later rallied.
    assert_eq!(r[4]["stopped"], "event", "{}", r[4]);
    assert_eq!(
        r[4]["events"].as_array().unwrap().last().unwrap()["event"]["MoraleChanged"]["to"],
        "Routing"
    );
    assert_eq!(r[8]["stopped"], "event", "{}", r[8]);
    assert!(r[8].get("unmet").is_none());
    // What the steps counted for it: nobody died, some fled, and nobody
    // fled once the regiment had rallied.
    let counted = |step: &Value, what: &str| -> u64 {
        step["counts"]["regiments"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["regiment"] == 1)
            .map(|row| row[what].as_u64().unwrap())
            .sum()
    };
    let steps = [&r[4], &r[6], &r[8], &r[9], &r[12]];
    let fled: u64 = steps.iter().map(|s| counted(s, "fled")).sum();
    let initial = 61; // sixty and the side's general
    assert!(
        0 < fled && fled < initial,
        "{fled} of {initial} left the field"
    );
    assert_eq!(steps.iter().map(|s| counted(s, "died")).sum::<u64>(), 0);
    assert_eq!(counted(&r[9], "fled") + counted(&r[12], "fled"), 0);
    // The observation: the men who came back are alive, and the side's
    // total of the fled is those who left.
    let observation = &r[10]["observation"];
    let levy = &observation["regiments"][1];
    assert_eq!(levy["id"], 1);
    assert_ne!(levy["morale_state"], "Routing");
    assert_eq!(levy["groups"][0]["alive"], initial - fled);
    assert_eq!(observation["sides"][1]["fled"], fled);
    assert_eq!(observation["sides"][1]["killed"], 0);
    // The result, for the side that went on to win: `fled` is who left,
    // the rallied are survivors, and the three add up.
    let result = &r[13]["result"];
    assert_eq!(result["winner"], 1, "{result}");
    let row = &result["sides"][1]["regiments"][0];
    assert_eq!(row["id"], 2);
    assert_eq!(row["fled"], fled);
    assert_eq!(row["survivors"], initial - fled);
    assert_eq!(row["killed"], 0);
    assert_eq!(result["summary"]["total_fled"], fled);
}
