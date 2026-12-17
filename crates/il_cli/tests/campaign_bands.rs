//! `il_cli campaign bands` (T5-031): the campaign's outcome harness. A
//! clause of each kind is asked of two test campaigns and holds in one and
//! fails in the other; a run cut short skips what it did not reach; a file
//! that cannot mean what it says is refused before a seed runs.
//!
//! The band files are `tests/campaign_bands/quiet.json5` (`cm:marches`,
//! where nothing changes hands in eight turns) and `last_stand.json5`
//! (`cm:last_stand`, where a power falls in the first).

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A fresh folder under `target/` for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/campaign_bands").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// Runs the binary from the workspace root.
fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs")
}

/// Runs `args` and requires the exit code; returns standard output.
fn run(args: &[&str], exit: i32) -> String {
    let out = il_cli(args);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{args:?}\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

/// Runs `args` with `--json`, requires the exit code and returns the envelope.
fn envelope(args: &[&str], exit: i32) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let stdout = run(&line, exit);
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{line:?}: {e}\n{stdout}"))
}

/// The status of each clause of the file `name` in a report, in order.
fn statuses(data: &Value, name: &str) -> Vec<(String, String)> {
    let file = data["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["file"] == name)
        .unwrap_or_else(|| panic!("no {name} in {data}"));
    file["assertions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["name"].as_str().unwrap().to_string(),
                a["status"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// The Done-when of T5-031: a band of each clause kind holds on one test
/// campaign and fails on the other. The fifth, `no_rejected_commands`,
/// holds on both: only a fault of the engine fails it, and the module's
/// own test holds it to an outcome with a refused command.
#[test]
fn a_clause_of_each_kind_holds_in_one_campaign_and_fails_in_the_other() {
    let e = envelope(
        &["campaign", "bands", "tests/campaign_bands", "--jobs", "3"],
        1,
    );
    assert_eq!(e["command"], "campaign bands");
    assert_eq!(e["ok"], false);
    assert_eq!(e["diagnostics"][0]["code"], "check.band_not_held");
    assert_eq!(
        e["diagnostics"][0]["message"],
        "4 of 10 assertions did not hold"
    );
    let data = &e["data"];
    assert_eq!(
        (&data["passed"], &data["failed"], &data["skipped"]),
        (&json!(6), &json!(4), &json!(0))
    );
    assert_eq!(data["rejected"], 0);
    let verdicts =
        |name: &str| -> Vec<String> { statuses(data, name).into_iter().map(|(_, s)| s).collect() };
    // alive_at, value_at, happens_by, not_before, no_rejected_commands.
    assert_eq!(
        verdicts("quiet.json5"),
        ["pass", "pass", "FAIL", "pass", "pass"]
    );
    assert_eq!(
        verdicts("last_stand.json5"),
        ["FAIL", "FAIL", "pass", "FAIL", "pass"]
    );
    // What a clause read is in the report: the fall, the turn it came in.
    let fallen = data["files"][0]["outcomes"][0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["event"] == "faction_destroyed")
        .expect("Persia falls");
    assert_eq!(fallen["factions"], json!(["persia:persia"]));
    assert_eq!(fallen["turn"], 0);
    assert_eq!(data["files"][0]["campaign"], "cm:last_stand");
    assert_eq!(data["files"][0]["turns"], 8);
}

/// The table: a row a clause as `bands` prints one, the seeds a failing
/// clause missed, a line of what the seeds came to, and the count.
#[test]
fn the_table_names_the_seeds_a_clause_missed() {
    let text = run(
        &["campaign", "bands", "tests/campaign_bands/quiet.json5"],
        1,
    );
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("campaign "), "{text}");
    assert!(lines[0].ends_with("result"), "{text}");
    let row = lines
        .iter()
        .position(|l| l.contains("a province is taken by turn 8"))
        .expect("the failing clause has a row");
    assert!(lines[row].contains("0/3"), "{text}");
    assert!(lines[row].ends_with("FAIL"), "{text}");
    assert_eq!(lines[row + 1].trim(), "not in seeds 1, 2, 3", "{text}");
    assert!(
        text.contains("3 seeds to turn 8: wars 0.0, captures 0.0, rebellions 0.0, destroyed 0.0"),
        "{text}"
    );
    assert_eq!(
        lines.last().copied(),
        Some("campaign bands: 4 pass, 1 FAIL, 0 skip"),
        "{text}"
    );
}

/// `--turns` cuts every seed short: a clause about a later turn is skipped
/// with the reason, the others are judged on the run as it was, and the
/// command passes when what was judged held. `--seeds` overrides the count.
#[test]
fn a_cut_run_skips_what_it_did_not_reach() {
    let e = envelope(
        &[
            "campaign",
            "bands",
            "tests/campaign_bands/last_stand.json5",
            "--turns",
            "2",
            "--seeds",
            "1",
        ],
        0,
    );
    let data = &e["data"];
    assert_eq!(data["files"][0]["turns"], 2);
    assert_eq!(data["files"][0]["seeds"], 1);
    let found = statuses(data, "last_stand.json5");
    let verdicts: Vec<&str> = found.iter().map(|(_, s)| s.as_str()).collect();
    assert_eq!(verdicts, ["skip", "skip", "skip", "skip", "pass"]);
    assert_eq!(
        data["files"][0]["assertions"][0]["note"],
        "not measured in a run cut by --turns"
    );
    assert_eq!(
        (&data["passed"], &data["failed"], &data["skipped"]),
        (&json!(1), &json!(0), &json!(4))
    );
}

/// A file that cannot mean what it says is a fault of the game's files
/// (exit 1) with the code of what is wrong, before any seed runs.
#[test]
fn a_file_that_cannot_be_run_is_refused_with_its_reason() {
    let dir = scratch("refused");
    let file = |name: &str, campaign: &str, assertion: Value| -> String {
        let path = dir.join(name);
        let text = json!({
            "campaign": campaign,
            "bands": {
                "seeds": 1, "seed_base": 1, "turns": 4,
                "mods": [root().join("tests/mods/campaign_marches")],
                "assertions": [assertion],
            },
        });
        std::fs::write(&path, serde_json::to_string_pretty(&text).unwrap()).unwrap();
        path.to_string_lossy().into_owned()
    };
    let refused = |path: &str| -> (String, String) {
        let e = envelope(&["campaign", "bands", path], 1);
        let d = &e["diagnostics"][0];
        (
            d["code"].as_str().unwrap().to_string(),
            d["message"].as_str().unwrap().to_string(),
        )
    };
    let alive = json!({ "name": "alive", "kind": "alive_at", "faction": "*", "turn": 4 });

    // A map the content does not have.
    let (code, message) = refused(&file("map.json5", "cm:nowhere", alive.clone()));
    assert_eq!(code, "content.unknown_reference");
    assert!(
        message.contains("no campaign map `cm:nowhere`") && message.contains("cm:marches"),
        "{message}"
    );
    // A faction the campaign does not have.
    let (code, message) = refused(&file(
        "faction.json5",
        "cm:marches",
        json!({ "name": "alive", "kind": "alive_at", "faction": "cm:carthage", "turn": 4 }),
    ));
    assert_eq!(code, "content.unknown_reference");
    assert!(
        message.contains("no faction `cm:carthage`") && message.contains("greece:greece"),
        "{message}"
    );
    // A turn the file does not play to.
    let (code, message) = refused(&file(
        "turn.json5",
        "cm:marches",
        json!({ "name": "alive", "kind": "alive_at", "faction": "*", "turn": 9 }),
    ));
    assert_eq!(code, "schema.out_of_range");
    assert!(message.contains("plays to turn 4"), "{message}");
    // A field the clause does not have: a misspelt `min` is not "no minimum".
    let (code, message) = refused(&file(
        "field.json5",
        "cm:marches",
        json!({
            "name": "rich", "kind": "value_at", "faction": "*", "column": "treasury",
            "turn": 4, "minimum": 1,
        }),
    ));
    assert_eq!(code, "schema.unknown_field");
    assert!(message.contains("no field `minimum`"), "{message}");
    // An event that is not one of the six.
    let (code, message) = refused(&file(
        "event.json5",
        "cm:marches",
        json!({ "name": "siege", "kind": "happens_by", "event": "siege", "turn": 4 }),
    ));
    assert_eq!(code, "schema.invalid_value");
    assert!(message.contains("war_between_powers"), "{message}");

    // A folder without a band file, and no folder at all, are the caller's.
    let empty = scratch("empty");
    let e = envelope(&["campaign", "bands", empty.to_str().unwrap()], 2);
    assert_eq!(e["diagnostics"][0]["code"], "cli.not_found");
}

/// With no folder named, the content root's own `campaign_bands` is run:
/// the flagship's, one seed and a few turns of it here.
#[test]
fn the_games_own_bands_are_the_default() {
    let e = envelope(&["campaign", "bands", "--seeds", "1", "--turns", "3"], 0);
    let files = e["data"]["files"].as_array().unwrap();
    assert!(!files.is_empty());
    assert!(files.iter().all(|f| f["campaign"] == "rome:mediterranean"));
    assert_eq!(e["data"]["failed"], 0);
    assert_eq!(e["data"]["rejected"], 0);
}
