//! The campaign in `il_cli play`, on the built binary (T5-028, Agent
//! Interface Spec §6.9, REQ-AGT-011): ten turns of the flagship's campaign
//! played through the protocol give the hashes of `il_cli campaign run`
//! given the same commands; a restore in the middle continues to the same
//! hashes; the fair view of a faction is held to a never-contains list, as
//! T4-021 holds a battle's; and the worked session of the spec is what the
//! binary answers.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const PLAY_SCHEMA: &str = include_str!("../../../docs/schemas/play.schema.json");
const OBSERVATION_SCHEMA: &str =
    include_str!("../../../docs/schemas/campaign-observation.schema.json");
const MAP: &str = "rome:mediterranean";
const ROME: &str = "rome:rome";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A folder of this test's own under the target folder, as a path a request
/// can carry (forward slashes).
fn scratch(test: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("play_campaign_{test}"));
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

/// Runs `il_cli` from the workspace root: exit code, standard output and
/// standard error.
fn il_cli_bin(args: &[&str]) -> (Option<i32>, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs");
    (
        out.status.code(),
        String::from_utf8(out.stdout).expect("UTF-8 on standard output"),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Runs `il_cli play` with the requests on standard input and parses every
/// line it answered; each is held to the schema and to its request.
fn play(requests: &[Value]) -> Vec<Value> {
    let mut input = Vec::new();
    for line in requests {
        input.extend_from_slice(line.to_string().as_bytes());
        input.push(b'\n');
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .arg("play")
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
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, request);
        assert!(problems.is_empty(), "request {i}: {problems:?}\n{request}");
        let problems = il_data::schema::validate_free(PLAY_SCHEMA, response);
        assert!(
            problems.is_empty(),
            "response {i}: {problems:?}\n{response}"
        );
        assert_eq!(response["id"], request["id"], "response {i}");
        if let Some(observation) = response.get("observation") {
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

fn load(faction: Option<&str>) -> Value {
    match faction {
        Some(faction) => {
            json!({ "id": "load", "request": "load", "campaign": MAP, "faction": faction, "seed": 1 })
        }
        None => json!({ "id": "load", "request": "load", "campaign": MAP }),
    }
}

fn set_tax(id: &str, province: &str, level: u8) -> Value {
    json!({
        "id": id, "request": "command", "faction": ROME,
        "kind": { "SetTax": { "province": province, "level": level } },
    })
}

fn end_turn(id: impl Into<Value>) -> Value {
    json!({ "id": id.into(), "request": "end_turn" })
}

/// The `turn,hash` lines of `il_cli campaign run` with these arguments.
fn run_lines(args: &[&str]) -> Vec<(u64, String)> {
    let mut all = vec!["campaign", "run", MAP];
    all.extend_from_slice(args);
    let (exit, stdout, stderr) = il_cli_bin(&all);
    assert_eq!(exit, Some(0), "{stderr}");
    stdout
        .lines()
        .map(|line| {
            let (turn, hash) = line.split_once(',').expect("turn,hash");
            (turn.parse().unwrap(), hash.to_string())
        })
        .collect()
}

/// The session that orders taxes in three of its turns and ends ten.
fn ten_turns(prefix: Vec<Value>) -> Vec<Value> {
    let mut requests = prefix;
    for turn in 0..10u64 {
        match turn {
            0 => requests.push(set_tax("tax0", "latium", 2)),
            3 => requests.push(set_tax("tax3", "latium", 0)),
            7 => {
                requests.push(set_tax("tax7a", "latium", 1));
                requests.push(set_tax("tax7b", "latium", 2));
            }
            _ => {}
        }
        requests.push(end_turn(turn));
    }
    requests
}

/// The header's `(turn, hash)` after each `end_turn` of a session.
fn hashes_after_each_turn(requests: &[Value], responses: &[Value]) -> Vec<(u64, String)> {
    requests
        .iter()
        .zip(responses)
        .filter(|(request, _)| request["request"] == "end_turn")
        .map(|(_, response)| {
            ok(response);
            (
                response["turn"].as_u64().unwrap(),
                response["hash"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// The task's first criterion: ten turns through the protocol are the
/// hashes of `il_cli campaign run` given the same commands, which it has
/// from the session's own recording.
#[test]
fn ten_turns_through_the_protocol_are_campaign_runs_hashes() {
    let dir = scratch("ten_turns");
    let recording = format!("{dir}/rome.json5");
    let mut requests = ten_turns(vec![load(Some(ROME))]);
    requests.push(json!({ "id": "record", "request": "record", "campaign": recording }));
    let responses = play(&requests);

    let loaded = ok(&responses[0]);
    assert_eq!(loaded["turn"], 0);
    assert_eq!(loaded["campaign_phase"], "PlayerPhase");
    assert_eq!(loaded["tick"], Value::Null);
    assert_eq!(loaded["phase"], Value::Null);
    assert_eq!(
        loaded["waiting"],
        json!({ "for": "orders", "factions": [ROME] })
    );
    let seats: BTreeMap<&str, &str> = loaded["factions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["faction"].as_str().unwrap(),
                f["controller"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(seats[ROME], "agent");
    assert_eq!(seats.values().filter(|c| **c == "agent").count(), 1);

    let played = hashes_after_each_turn(&requests, &responses);
    assert_eq!(
        played.iter().map(|(turn, _)| *turn).collect::<Vec<_>>(),
        (1..=10).collect::<Vec<u64>>()
    );
    let last = responses.last().unwrap();
    assert_eq!(ok(last)["fair"], true, "nothing ended the fair mark");
    assert_eq!(last["written"], json!([shown(&recording)]));

    let ran = run_lines(&["--turns", "10", "--commands", &recording]);
    assert_eq!(played, ran, "the protocol's hashes are the runner's");

    // The orders mattered: the same turns without them hash differently,
    // and the recording holds each order with its turn.
    let quiet: Vec<Value> = std::iter::once(load(Some(ROME)))
        .chain((0..10u64).map(end_turn))
        .collect();
    let quiet = hashes_after_each_turn(&quiet, &play(&quiet));
    assert_ne!(played, quiet);
    let text = std::fs::read_to_string(&recording).unwrap();
    assert!(
        text.starts_with(
            "// il_cli play: campaign rome:mediterranean, fair: true, turn 10, final hash "
        ),
        "{text}"
    );
    let value = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
        .unwrap()
        .to_json();
    assert_eq!(value["campaign"], MAP);
    assert_eq!(value["seed"], 1);
    assert_eq!(value["factions"], json!([ROME]));
    let commands = value["commands"].as_array().unwrap();
    assert_eq!(commands.len(), 14, "four orders and ten ends of a turn");
    assert_eq!(
        commands[0],
        json!({ "turn": 0, "faction": ROME, "kind": { "SetTax": { "province": "latium", "level": 2 } } })
    );
    assert_eq!(
        commands[1],
        json!({ "turn": 0, "faction": ROME, "kind": "EndTurn" })
    );
    assert_eq!(commands[13]["turn"], 9);

    // With no faction played, the protocol is `campaign run` itself, and
    // one request may end several turns.
    let alone = [
        load(None),
        json!({ "id": 1, "request": "end_turn", "turns": 10 }),
    ];
    let responses = play(&alone);
    assert_eq!(ok(&responses[0])["waiting"], json!({ "for": "nothing" }));
    let ended = ok(&responses[1]);
    assert_eq!(ended["ended"], 10);
    let ran = run_lines(&["--turns", "10"]);
    assert_eq!(ended["hash"], ran[9].1.as_str());
    let turn_ends: Vec<(u64, &str)> = ended["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| {
            e["event"]
                .get("TurnEnded")
                .map(|t| (e["turn"].as_u64().unwrap(), t))
        })
        .map(|(at, t)| {
            assert_eq!(at, t["turn"].as_u64().unwrap(), "an event carries its turn");
            (at, t["hash"].as_str().unwrap())
        })
        .collect();
    assert_eq!(turn_ends.len(), 10);
}

/// The second criterion: a restore in the middle continues to the same
/// hashes, by name in the session, from the file in a new one, and in
/// `il_cli campaign run`.
#[test]
fn a_restore_in_the_middle_continues_to_the_same_hashes() {
    let dir = scratch("restore");
    let file = format!("{dir}/turn4.bin");
    let mut requests = vec![load(Some(ROME)), set_tax("tax0", "latium", 2)];
    requests.extend((0..4u64).map(end_turn));
    requests.push(json!({ "id": "keep", "request": "snapshot", "name": "turn4", "path": file }));
    requests.push(set_tax("tax4", "latium", 0));
    requests.extend((4..10u64).map(end_turn));
    let first_end = requests.len();
    requests.push(json!({ "id": "back", "request": "restore", "name": "turn4" }));
    requests.push(set_tax("tax4_again", "latium", 0));
    requests.extend((4..10u64).map(|t| end_turn(format!("again{t}"))));
    requests.push(
        json!({ "id": "record", "request": "record", "campaign": format!("{dir}/rec.json5") }),
    );
    let responses = play(&requests);

    let kept = ok(&responses[6]);
    assert_eq!(kept["snapshot_turn"], 4);
    assert_eq!(kept["written"], json!([shown(&file)]));
    assert_eq!(kept["fair"], true);
    let unbroken = hashes_after_each_turn(&requests[..first_end], &responses[..first_end]);
    assert_eq!(unbroken.len(), 10);

    let back = ok(&responses[first_end]);
    assert_eq!(back["turn"], 4);
    assert_eq!(back["hash"], kept["hash"]);
    assert_eq!(back["fair"], false, "a restore ends the fair mark");
    let again = hashes_after_each_turn(&requests[first_end..], &responses[first_end..]);
    assert_eq!(again, unbroken[4..]);

    // The recording went back with the world: it is the commands of the
    // line that was played to the end, and it plays to the same hashes.
    ok(responses.last().unwrap());
    let ran = run_lines(&["--turns", "10", "--commands", &format!("{dir}/rec.json5")]);
    assert_eq!(ran, unbroken);

    // The file, in a session of its own: no `load` before it.
    let mut fresh = vec![
        json!({ "id": "file", "request": "restore", "path": file }),
        set_tax("tax4", "latium", 0),
    ];
    fresh.extend((4..10u64).map(end_turn));
    fresh.push(
        json!({ "id": "record", "request": "record", "campaign": format!("{dir}/none.json5") }),
    );
    let responses = play(&fresh);
    let restored = ok(&responses[0]);
    assert_eq!(restored["turn"], 4);
    assert_eq!(restored["snapshot_turn"], 4);
    assert_eq!(
        restored["waiting"],
        json!({ "for": "orders", "factions": [ROME] })
    );
    assert_eq!(restored["fair"], false);
    assert_eq!(hashes_after_each_turn(&fresh, &responses), unbroken[4..]);
    refused(responses.last().unwrap(), "cli.failed");

    // And the runner reads the same file; without the order of turn 4 it
    // goes another way from there.
    let ran = run_lines(&["--turns", "10", "--restore-from", &file]);
    assert_eq!(ran.len(), 6);
    assert_ne!(ran, unbroken[4..]);
    let unknown = play(&[
        load(Some(ROME)),
        json!({ "id": 1, "request": "restore", "name": "never_taken" }),
    ]);
    refused(&unknown[1], "play.unknown_snapshot");
}

/// The keys only a row's owner may read, each under the `own` of a row.
const OWN_ONLY: [&str; 29] = [
    "treasury",
    "research",
    "technologies",
    "next_seq",
    "ended",
    "ordered",
    "population",
    "tax_level",
    "public_order",
    "buildings",
    "construction",
    "recruiting",
    "unrest_turns",
    "captured_turn",
    "budget",
    "income",
    "growth",
    "order",
    "buildable",
    "recruit_pool",
    "recruit_slots_free",
    "research_points",
    "researchable",
    "general_wins",
    "general_name_key",
    "movement_left",
    "path",
    "reach",
    "came_from",
];

/// Every key of a value, with how often it occurs.
fn count_keys(value: &Value, counts: &mut BTreeMap<String, usize>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                *counts.entry(key.clone()).or_default() += 1;
                count_keys(inner, counts);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| count_keys(v, counts)),
        _ => {}
    }
}

/// The third criterion (SIM-CAMP-004, Agent Interface Spec §6.9): what the
/// fair view of a faction never contains. The debug view of the same
/// moment is the witness that there was something to hide.
#[test]
fn the_fair_campaign_view_never_contains_what_its_faction_may_not_know() {
    let responses = play(&[
        load(Some(ROME)),
        set_tax("tax", "latium", 2),
        end_turn(0),
        json!({ "id": "fair", "request": "observe", "as": ROME }),
        json!({ "id": "other", "request": "observe", "as": "greece:greece" }),
        json!({ "id": "debug", "request": "observe", "as": "debug" }),
        json!({ "id": "after", "request": "observe", "as": ROME }),
    ]);
    let fair = &ok(&responses[3])["observation"];
    assert_eq!(responses[3]["fair"], true, "a fair view keeps the mark");
    refused(&responses[4], "play.not_your_faction");
    let debug = &ok(&responses[5])["observation"];
    assert_eq!(responses[5]["fair"], false, "the debug view ends it");
    assert_eq!(fair["view"], "fair");
    assert_eq!(fair["as"], ROME);
    assert_eq!(debug["view"], "debug");
    assert_eq!(debug["as"], Value::Null);
    // The fair view after a debug one is still the faction's own.
    assert_eq!(&ok(&responses[6])["observation"], fair);

    let rows =
        |view: &'_ Value, list: &str| -> Vec<Value> { view[list].as_array().unwrap().clone() };

    // What everyone knows is the same in both: the map, who owns it, who
    // lives, what stands between two factions.
    for (f, d) in rows(fair, "provinces").iter().zip(rows(debug, "provinces")) {
        assert_eq!(f["province"], d["province"]);
        assert_eq!(f["owner"], d["owner"]);
    }
    for (f, d) in rows(fair, "factions").iter().zip(rows(debug, "factions")) {
        for known in ["faction", "controller", "rebels", "destroyed", "provinces"] {
            assert_eq!(f[known], d[known], "{known}");
        }
    }
    for (f, d) in rows(fair, "relations").iter().zip(rows(debug, "relations")) {
        for known in ["a", "b", "state"] {
            assert_eq!(f[known], d[known], "{known}");
        }
    }

    // Books: only Rome's own.
    let mut others_with_books = 0;
    for (f, d) in rows(fair, "factions").iter().zip(rows(debug, "factions")) {
        let own = f["faction"] == ROME;
        assert_eq!(f.get("own").is_some(), own, "{}", f["faction"]);
        if own {
            assert_eq!(f["own"], d["own"], "its own books are exact");
        } else if d.get("own").is_some() {
            others_with_books += 1;
        }
    }
    assert!(
        others_with_books >= 3,
        "the debug view shows every faction's books"
    );

    // Settlements: only in Rome's provinces.
    let mut own_provinces = BTreeSet::new();
    let mut foreign_settlements = 0;
    for (f, d) in rows(fair, "provinces").iter().zip(rows(debug, "provinces")) {
        let own = f["owner"] == ROME;
        assert_eq!(f.get("own").is_some(), own, "{}", f["province"]);
        if own {
            assert_eq!(f["own"], d["own"]);
            own_provinces.insert(f["province"].as_str().unwrap().to_string());
        } else {
            assert!(d.get("own").is_some());
            foreign_settlements += 1;
        }
    }
    assert_eq!(own_provinces.len(), 3);
    assert!(own_provinces.contains("latium"));
    assert!(foreign_settlements >= 10);

    // Armies: Rome sees those in its own provinces and the ones next to
    // them (it has no ally), and of another faction's only what stands in
    // the field: no orders, no movement, no general's record.
    let regs = il_cli::load_registries(&root().join("game")).unwrap_or_else(|e| panic!("{e:#}"));
    let map_id = il_data::ContentId::new(MAP).unwrap();
    let map = regs
        .campaign_maps
        .get(regs.campaign_maps.lookup(&map_id).unwrap());
    let mut in_sight = own_provinces.clone();
    for province in &map.provinces {
        if own_provinces.contains(&province.id) {
            in_sight.extend(province.neighbours.iter().map(|e| e.province.clone()));
        }
    }
    assert!(
        in_sight.len() < map.provinces.len(),
        "some of the map is out of sight"
    );
    let seen: BTreeSet<u64> = rows(fair, "armies")
        .iter()
        .map(|a| a["army"].as_u64().unwrap())
        .collect();
    let mut hidden = 0;
    for army in rows(debug, "armies") {
        let id = army["army"].as_u64().unwrap();
        let here = in_sight.contains(army["province"].as_str().unwrap());
        let own = army["faction"] == ROME;
        assert_eq!(seen.contains(&id), own || here, "army {id}");
        if !seen.contains(&id) {
            hidden += 1;
        }
    }
    assert!(hidden >= 1, "an army out of sight is the test's witness");
    for army in rows(fair, "armies") {
        assert_eq!(army.get("own").is_some(), army["faction"] == ROME, "{army}");
    }

    // Attitudes: only in the pairs Rome is part of.
    let mut foreign_pairs = 0;
    for (f, d) in rows(fair, "relations").iter().zip(rows(debug, "relations")) {
        let mine = f["a"] == ROME || f["b"] == ROME;
        assert_eq!(f.get("attitude_ab").is_some(), mine, "{f}");
        assert_eq!(f.get("attitude_ba").is_some(), mine, "{f}");
        // What an offer would take: only of the offers Rome could make,
        // never of those another faction could.
        assert_eq!(f.get("offers_ab").is_some(), f["a"] == ROME, "{f}");
        assert_eq!(f.get("offers_ba").is_some(), f["b"] == ROME, "{f}");
        assert!(d.get("offers_ab").is_some() && d.get("offers_ba").is_some());
        if !mine {
            assert!(d.get("attitude_ab").is_some());
            foreign_pairs += 1;
        }
    }
    assert!(foreign_pairs >= 3);
    // Rome and Greece are at peace and Greece is the engine's: a trade
    // may be proposed, and the view says what it would take.
    let greece = rows(fair, "relations")
        .into_iter()
        .find(|r| r["a"] == ROME && r["b"] == "greece:greece")
        .expect("the pair of Rome and Greece");
    assert_eq!(greece["offers_ab"][0]["action"], "ProposeTrade");
    assert_eq!(greece["offers_ab"][0]["accepted_now"], false);
    assert!(greece["offers_ab"][0]["gold_needed"].as_i64().unwrap() > 0);
    // The rebels take no part in diplomacy.
    let rebels = rows(fair, "relations")
        .into_iter()
        .find(|r| r["a"] == ROME && r["b"] == "rome:rebels")
        .expect("the pair of Rome and the rebels");
    assert_eq!(rebels["offers_ab"], json!([]));

    // And by count: each of those keys occurs once per row of Rome's, and
    // nowhere else in the fair view.
    let mut fair_keys = BTreeMap::new();
    count_keys(fair, &mut fair_keys);
    let mut debug_keys = BTreeMap::new();
    count_keys(debug, &mut debug_keys);
    let own_armies = rows(fair, "armies")
        .iter()
        .filter(|a| a["faction"] == ROME)
        .count();
    for key in OWN_ONLY {
        let rows_of_rome = match key {
            "treasury" | "research" | "technologies" | "budget" | "research_points"
            | "researchable" | "next_seq" | "ended" | "ordered" => 1,
            "general_wins" | "general_name_key" | "movement_left" | "path" | "reach"
            | "came_from" => own_armies,
            _ => own_provinces.len(),
        };
        assert_eq!(
            fair_keys.get(key).copied().unwrap_or(0),
            rows_of_rome,
            "{key}"
        );
        assert!(
            debug_keys[key] > rows_of_rome,
            "{key}: the debug view has the others'"
        );
    }
}

/// A line the campaign refuses is answered with its code, and the session
/// goes on; the two kinds of session keep their own requests.
#[test]
fn what_a_campaign_session_refuses() {
    let move_army = json!({ "MoveArmy": { "army": 0, "path": ["attica"] } });
    let requests = [
        json!({ "id": 0, "request": "end_turn" }),
        json!({ "id": 1, "request": "load", "campaign": "rome:atlantis" }),
        json!({ "id": 2, "request": "load", "campaign": MAP, "faction": "rome:carthage" }),
        json!({ "id": 3, "request": "load", "campaign": MAP, "faction": "rome:rebels" }),
        load(Some(ROME)),
        json!({ "id": 5, "request": "command", "faction": "greece:greece", "kind": "EndTurn" }),
        json!({ "id": 6, "request": "command", "faction": "rome:carthage", "kind": "EndTurn" }),
        set_tax("7", "attica", 2),
        set_tax("8", "atlantis", 2),
        set_tax("9", "latium", 3),
        json!({ "id": 10, "request": "command", "faction": ROME, "kind": move_army }),
        json!({ "id": 11, "request": "command", "faction": ROME, "kind": { "Recruit": { "province": "latium", "unit": "rome:nobody" } } }),
        json!({ "id": 12, "request": "command", "faction": ROME, "kind": { "AutoResolve": { "battle": 7, "mode": "Statistical" } } }),
        json!({ "id": 13, "request": "command", "faction": ROME, "kind": { "Diplomacy": { "target": "rome:rebels", "action": "ProposePeace" } } }),
        json!({ "id": 14, "request": "step", "ticks": 5 }),
        json!({ "id": 15, "request": "result" }),
        json!({ "id": 16, "request": "command", "faction": ROME, "kind": "EndTurn" }),
        json!({ "id": 17, "request": "observe", "as": ROME }),
        json!({ "id": 18, "request": "load", "scenario": "tests/scenarios/idle_1000.json5" }),
        json!({ "id": 19, "request": "end_turn" }),
    ];
    let responses = play(&requests);
    refused(&responses[0], "play.no_session");
    let unknown = refused(&responses[1], "play.bad_field");
    assert!(
        unknown["error"]["message"].as_str().unwrap().contains(MAP),
        "the maps the content has are named: {unknown}"
    );
    refused(&responses[2], "play.bad_field");
    refused(&responses[3], "play.bad_field");
    for early in &responses[..4] {
        assert!(
            early.get("turn").is_none(),
            "no campaign is held yet: {early}"
        );
    }
    let start = ok(&responses[4])["hash"].clone();
    refused(&responses[5], "play.not_your_faction");
    refused(&responses[6], "play.unknown_faction");
    refused(&responses[7], "order.not_your_province");
    refused(&responses[8], "order.unknown_province");
    refused(&responses[9], "order.bad_tax_level");
    refused(&responses[10], "order.path_not_connected");
    refused(&responses[11], "play.bad_field");
    refused(&responses[12], "order.no_battle_pending");
    refused(&responses[13], "order.bad_target");
    refused(&responses[14], "play.not_a_battle");
    refused(&responses[15], "play.not_a_battle");
    for response in &responses[5..16] {
        assert_eq!(
            response["hash"], start,
            "a refusal changes nothing: {response}"
        );
        assert_eq!(response["turn"], 0);
    }
    // The faction's own `EndTurn` is `end_turn` with its name.
    let ended = ok(&responses[16]);
    assert_eq!(ended["turn"], 1);
    assert_eq!(ended["applied"], json!({ "turn": 0, "seq": 0 }));
    assert_eq!(
        ok(&responses[17])["observation"]["factions"][0]["own"]["next_seq"],
        1,
        "a refused command takes no sequence number"
    );
    // A battle's load replaces the campaign, and its responses are a
    // battle's: no `turn`, no campaign phase.
    let battle = ok(&responses[18]);
    assert_eq!(battle["tick"], 0);
    assert!(battle.get("turn").is_none() && battle.get("campaign_phase").is_none());
    refused(&responses[19], "play.not_a_campaign");
}

/// The worked session of Agent Interface Spec §6.9
/// (`docs/schemas/examples/play.campaign.jsonl`) is what the binary
/// answers to its requests in batch mode, on every system.
#[test]
fn the_worked_campaign_session_is_what_the_binary_answers() {
    let expected = replayed("play.campaign.jsonl", "worked");
    // The session shows a refusal, a restore and both views.
    let codes: Vec<&str> = expected
        .iter()
        .filter_map(|r| r["error"]["code"].as_str())
        .collect();
    assert!(
        codes.contains(&"order.path_not_connected") && codes.contains(&"order.not_your_province")
    );
    assert!(
        expected
            .iter()
            .any(|r| r["request"] == "restore" && r["ok"] == true)
    );
    let views: BTreeSet<&str> = expected
        .iter()
        .filter_map(|r| r["observation"]["view"].as_str())
        .collect();
    assert_eq!(views, BTreeSet::from(["fair", "debug"]));
}

/// The worked session of T5-024
/// (`docs/schemas/examples/play.campaign-treaty.jsonl`): Rome builds a
/// library and researches roads, reads what a trade with Greece would
/// take, is refused an alliance and gold on a declaration of war, offers
/// the trade a coin short and then in full, and is paid for it.
#[test]
fn the_worked_treaty_session_is_what_the_binary_answers() {
    let expected = replayed("play.campaign-treaty.jsonl", "treaty");
    let codes: Vec<&str> = expected
        .iter()
        .filter_map(|r| r["error"]["code"].as_str())
        .collect();
    assert_eq!(codes, ["order.bad_diplomacy", "order.bad_gold"]);
    let observations: Vec<&Value> = expected
        .iter()
        .filter(|r| r["observation"].is_object())
        .map(|r| &r["observation"])
        .collect();
    let with_greece = |o: &Value| -> Value {
        o["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["a"] == ROME && r["b"] == "greece:greece")
            .unwrap()
            .clone()
    };
    let books = |o: &Value| o["factions"][0]["own"].clone();
    // Before: peace, and the view names the 500 gold a trade takes.
    let before = with_greece(observations[0]);
    assert_eq!(before["state"], "Peace");
    assert_eq!(
        before["offers_ab"],
        json!([{ "action": "ProposeTrade", "accepted_now": false, "gold_needed": 500 }])
    );
    assert_eq!(books(observations[0])["budget"]["trade"], json!([]));
    // The turn's end answers both offers in the order given.
    let answers: Vec<bool> = expected
        .iter()
        .flat_map(|r| r["events"].as_array().cloned().unwrap_or_default())
        .filter_map(|e| e["event"]["ProposalAnswered"]["accepted"].as_bool())
        .collect();
    assert_eq!(answers, [false, true]);
    // After: trade, paid each turn; the library and the gold are paid
    // for, and the research has its first point.
    let after = with_greece(observations[1]);
    assert_eq!(after["state"], "Trade");
    assert_eq!(after["offers_ab"][0]["action"], "ProposeAlliance");
    let own = books(observations[1]);
    assert_eq!(own["budget"]["trade"][0]["partner"], "greece:greece");
    let trade = own["budget"]["trade"][0]["gold"].as_i64().unwrap();
    assert!(trade > 0);
    let net = books(observations[0])["budget"]["net"].as_i64().unwrap();
    assert_eq!(own["treasury"], json!(2000 - 500 - 500 + net + trade));
    assert_eq!(
        own["research"],
        json!({ "tech": "rome:roads", "points": 1 })
    );
    // Two turns on the library stands and adds its point of research.
    let last = books(observations[2]);
    assert_eq!(last["research_points"], 2);
    assert_eq!(last["research"]["points"], 5);
}

/// A worked session of `docs/schemas/examples/`, a request and its
/// response by turns: the binary's answers to the requests in batch mode
/// are the responses of the file, which are returned.
fn replayed(name: &str, scratch_name: &str) -> Vec<Value> {
    let dir = scratch(scratch_name);
    let text = std::fs::read_to_string(root().join("docs/schemas/examples").join(name)).unwrap();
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
        assert_eq!(got, want, "{name}: response {}", i + 1);
    }
    // The recording the session wrote plays to the session's last hash.
    let recorded = expected
        .iter()
        .find(|r| r["request"] == "record")
        .expect("the session records");
    let file = recorded["written"][0].as_str().unwrap();
    let turn = recorded["turn"].as_u64().unwrap();
    let ran = run_lines(&["--turns", &turn.to_string(), "--commands", file]);
    assert_eq!(
        ran.last().unwrap().1,
        recorded["hash"].as_str().unwrap(),
        "{name}"
    );
    expected
}

/// T5-033 (SIM-CAMP-022, SIM-CAMP-041): what was ordered this turn is
/// marked in the observation and called off through the protocol with its
/// gold back; a turn later it stands.
#[test]
fn an_order_of_this_turn_is_called_off_through_the_protocol() {
    let command = |id: &str, kind: Value| json!({ "id": id, "request": "command", "faction": ROME, "kind": kind });
    let observe = |id: &str| json!({ "id": id, "request": "observe", "as": ROME });
    let requests = [
        load(Some(ROME)),
        command(
            "build",
            json!({ "Build": { "province": "latium", "building": "rome:farm_1" } }),
        ),
        command(
            "recruit",
            json!({ "Recruit": { "province": "latium", "unit": "rome:hastati" } }),
        ),
        observe("ordered"),
        command(
            "no such",
            json!({ "CancelRecruit": { "province": "latium", "index": 3 } }),
        ),
        command(
            "not mine",
            json!({ "CancelBuild": { "province": "attica" } }),
        ),
        command(
            "cancel recruit",
            json!({ "CancelRecruit": { "province": "latium", "index": 0 } }),
        ),
        command(
            "cancel build",
            json!({ "CancelBuild": { "province": "latium" } }),
        ),
        observe("called off"),
        command("again", json!({ "CancelBuild": { "province": "latium" } })),
        command(
            "build 2",
            json!({ "Build": { "province": "latium", "building": "rome:farm_1" } }),
        ),
        end_turn("turn"),
        observe("a turn on"),
        command(
            "too late",
            json!({ "CancelBuild": { "province": "latium" } }),
        ),
    ];
    let responses = play(&requests);
    let latium = |response: &Value| -> Value {
        ok(response)["observation"]["provinces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["province"] == "latium")
            .unwrap()["own"]
            .clone()
    };
    let treasury = |response: &Value| {
        ok(response)["observation"]["factions"][0]["own"]["treasury"]
            .as_i64()
            .unwrap()
    };
    let start = 2000;
    ok(&responses[1]);
    ok(&responses[2]);
    let ordered = latium(&responses[3]);
    assert_eq!(ordered["construction"]["can_cancel"], true);
    assert_eq!(ordered["recruiting"][0]["can_cancel"], true);
    assert!(treasury(&responses[3]) < start);
    refused(&responses[4], "order.nothing_to_cancel");
    refused(&responses[5], "order.not_your_province");
    ok(&responses[6]);
    ok(&responses[7]);
    let free = latium(&responses[8]);
    assert!(free["construction"].is_null());
    assert_eq!(free["recruiting"], json!([]));
    assert_eq!(treasury(&responses[8]), start, "every coin is back");
    refused(&responses[9], "order.nothing_to_cancel");
    ok(&responses[10]);
    ok(&responses[11]);
    let later = latium(&responses[12]);
    if !later["construction"].is_null() {
        assert_eq!(later["construction"]["can_cancel"], false);
        refused(&responses[13], "order.not_this_turn");
    } else {
        // A building of one turn stands already: nothing is left to call off.
        refused(&responses[13], "order.nothing_to_cancel");
    }
}

/// T5-034 (SIM-CAMP-030, 031): a diplomatic order waits in the faction's
/// own row until the turn ends and `WithdrawDiplomacy` takes it back; the
/// pairs the faction is part of carry the terms that move each attitude.
#[test]
fn a_waiting_diplomatic_order_is_read_and_withdrawn_through_the_protocol() {
    let command = |id: &str, kind: Value| json!({ "id": id, "request": "command", "faction": ROME, "kind": kind });
    let observe = |id: &str| json!({ "id": id, "request": "observe", "as": ROME });
    let war = |on: &str| json!({ "Diplomacy": { "target": on, "action": "DeclareWar" } });
    let withdraw = |from: &str| json!({ "WithdrawDiplomacy": { "target": from } });
    let responses = play(&[
        load(Some(ROME)),
        command("nothing yet", withdraw("greece:greece")),
        command("war", war("greece:greece")),
        observe("waiting"),
        command("no such faction", withdraw("gaul:gaul")),
        command("another", withdraw("persia:persia")),
        command("withdraw", withdraw("greece:greece")),
        observe("withdrawn"),
        end_turn("turn"),
        observe("a turn on"),
    ]);
    let ordered =
        |response: &Value| ok(response)["observation"]["factions"][0]["own"]["ordered"].clone();
    refused(&responses[1], "order.nothing_to_withdraw");
    ok(&responses[2]);
    assert_eq!(
        ordered(&responses[3]),
        json!([{ "target": "greece:greece", "action": "DeclareWar", "gold": 0 }])
    );
    refused(&responses[4], "order.bad_target");
    refused(&responses[5], "order.nothing_to_withdraw");
    ok(&responses[6]);
    assert_eq!(ordered(&responses[7]), json!([]));
    ok(&responses[8]);
    let later = &ok(&responses[9])["observation"];
    let pair = |a: &str, b: &str| -> Value {
        later["relations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["a"] == a && r["b"] == b)
            .unwrap()
            .clone()
    };
    let with_greece = pair(ROME, "greece:greece");
    assert_eq!(with_greece["state"], "Peace", "the war was never declared");
    // The terms of Rome's own pairs, both ways; none of a pair it is no
    // part of, none with the rebels.
    for terms in [&with_greece["terms_ab"], &with_greece["terms_ba"]] {
        let sum: f64 = [
            "personality",
            "border",
            "common_enemy",
            "relation",
            "grudge",
            "fear",
            "drift",
        ]
        .iter()
        .map(|term| terms[*term].as_f64().unwrap())
        .sum();
        assert!(
            (sum - terms["change"].as_f64().unwrap()).abs() < 1e-6,
            "{terms}"
        );
    }
    assert!(
        pair("greece:greece", "persia:persia")
            .get("terms_ab")
            .is_none()
    );
    let rebels = later["relations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["a"] == ROME && r.get("terms_ab").is_none())
        .expect("Rome's pair with the rebels");
    assert!(rebels.get("attitude_ab").is_some());
}
