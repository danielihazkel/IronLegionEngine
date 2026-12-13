//! `il_cli bands`, what its table used to leave out (T5-081): the first
//! rejected command of each side with its tick and reason, a band that
//! names its scenario in place of repeating it, and the `before` clause,
//! which orders two events without a clock.

use std::path::{Path, PathBuf};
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
    let dir = root().join("target/il_cli_test/bands").join(name);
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

fn write(dir: &Path, name: &str, value: &Value) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, serde_json::to_string_pretty(value).unwrap()).unwrap();
    path
}

/// One side of one regiment on the flagship's content.
fn side(player: u8, unit: &str, count: u32, formation: &str, at: [i32; 2], facing: i32) -> Value {
    json!({
        "faction": "rome:rome", "player": player, "deployment_zone": player,
        "general": { "unit_type": "rome:general", "rank": 1, "name_key": "rome.generals.placeholder" },
        "regiments": [{
            "id": player + 1, "unit_type": format!("rome:{unit}"), "count": count,
            "formation": format!("rome:{formation}"), "position": at, "facing_deg": facing
        }]
    })
}

/// A melee on open ground, 80 m apart: regiment 0 of side 0 and regiment 1
/// of side 1, missiles held, `attacker` walking into the other.
fn fight(side_0: Value, side_1: Value, attacker: u8) -> Value {
    let target = if attacker == 0 { 380 } else { 300 };
    json!({
        "map_id": "rome:test_field",
        "seed": 0,
        "sides": [side_0, side_1],
        "commands": [
            { "tick": 1, "player": 0, "seq": 0, "kind": { "FireMode": { "regiments": [0], "mode": "Hold" } } },
            { "tick": 1, "player": 1, "seq": 0, "kind": { "FireMode": { "regiments": [1], "mode": "Hold" } } },
            { "tick": 1, "player": attacker, "seq": 1,
              "kind": { "AttackMove": { "regiments": [attacker], "target": { "x": target, "y": 150 } } } },
        ],
    })
}

fn with(mut scenario: Value, field: &str, value: Value) -> Value {
    scenario[field] = value;
    scenario
}

fn hashes(data: &Value) -> Vec<String> {
    data["files"][0]["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .map(|o| o["hash"].as_str().expect("a hash").to_string())
        .collect()
}

/// Done when, first clause: a scripted order at a target nobody sees is
/// printed with `NotVisible` and its tick, and is in the report.
#[test]
fn an_order_at_an_unseen_target_is_named_with_its_tick_and_reason() {
    let dir = scratch("unseen");
    // 1,200 m apart on the wide field: far beyond anyone's sight.
    let band = with(
        json!({
            "map_id": "rome:wide_field",
            "seed": 0,
            "sides": [
                side(0, "hastati", 60, "line", [200, 600], 0),
                side(1, "hastati", 60, "line", [1400, 600], 180),
            ],
            "commands": [
                { "tick": 7, "player": 0, "seq": 0,
                  "kind": { "AttackRegiment": { "regiments": [0], "target": 1 } } },
            ],
        }),
        "bands",
        json!({
            "seeds": 2, "seed_base": 10, "tick_limit": 40,
            "assertions": [
                { "name": "no contact at once", "kind": "before",
                  "first": { "tick": 1 }, "then": { "event": "contact", "side": 0 } },
            ],
        }),
    );
    let file = write(&dir, "unseen.json5", &band);
    let text = run(&["bands", file.to_str().unwrap()], 0);
    let line = text
        .lines()
        .find(|l| l.contains("first rejected"))
        .unwrap_or_else(|| panic!("no rejection line:\n{text}"));
    assert_eq!(
        line.trim(),
        "first rejected, side 0: tick 7, AttackRegiment: NotVisible(RegimentId(1)) \
         (a scripted order; seed 10, 2 of 2 seeds)"
    );
    let e = envelope(&["bands", file.to_str().unwrap()], 0);
    for outcome in e["data"]["files"][0]["outcomes"].as_array().unwrap() {
        assert_eq!(
            outcome["first_rejections"],
            json!([{
                "side": 0, "tick": 7, "command": "AttackRegiment",
                "reason": "NotVisible(RegimentId(1))", "ai": false
            }])
        );
    }
    // A file that rejects nothing prints no such line and carries no list.
    let quiet = with(band, "commands", json!([]));
    let file = write(&dir, "quiet.json5", &quiet);
    assert!(!run(&["bands", file.to_str().unwrap()], 0).contains("first rejected"));
    let e = envelope(&["bands", file.to_str().unwrap()], 0);
    assert!(
        e["data"]["files"][0]["outcomes"][0]
            .get("first_rejections")
            .is_none()
    );
}

/// Done when, second clause: a band that names a scenario runs the battle
/// its copy runs, hash for hash; a field it writes replaces the named
/// file's; and `il_cli run` reads it too.
#[test]
fn a_band_that_names_its_scenario_runs_the_battle_of_the_copy() {
    let dir = scratch("named");
    let battle = fight(
        side(0, "hastati", 120, "line", [300, 150], 0),
        side(1, "velites", 120, "loose", [380, 150], 180),
        0,
    );
    let bands = json!({
        "seeds": 3, "seed_base": 1000, "tick_limit": 1200,
        "assertions": [{ "name": "the hastati win", "kind": "winner", "side": 0, "min_fraction": 0 }],
    });
    // The battle's own file carries a `bands` block of its own, which the
    // band that names it must not take.
    write(
        &dir,
        "fight.json5",
        &with(
            battle.clone(),
            "bands",
            json!({ "seeds": 1, "seed_base": 5, "tick_limit": 10, "assertions": [] }),
        ),
    );
    let copy = write(
        &dir,
        "copy.json5",
        &with(battle.clone(), "bands", bands.clone()),
    );
    let named = write(
        &dir,
        "named.json5",
        &json!({ "scenario": "fight.json5", "bands": bands }),
    );
    let of_copy = envelope(&["bands", copy.to_str().unwrap()], 0);
    let of_named = envelope(&["bands", named.to_str().unwrap()], 0);
    assert_eq!(hashes(&of_copy["data"]).len(), 3);
    assert_eq!(hashes(&of_named["data"]), hashes(&of_copy["data"]));
    assert_eq!(of_named["data"]["files"][0]["tick_limit"], 1200);

    // A field the band writes replaces the named file's, whole: with no
    // commands nobody walks, which is another battle, and the same one as
    // the copy without commands.
    let still = with(battle, "commands", json!([]));
    let copy = write(
        &dir,
        "still_copy.json5",
        &with(still, "bands", bands.clone()),
    );
    let named_still = write(
        &dir,
        "still_named.json5",
        &json!({ "scenario": "fight.json5", "commands": [], "bands": bands }),
    );
    let of_copy = envelope(&["bands", copy.to_str().unwrap()], 0);
    let of_still = envelope(&["bands", named_still.to_str().unwrap()], 0);
    assert_eq!(hashes(&of_still["data"]), hashes(&of_copy["data"]));
    assert_ne!(hashes(&of_still["data"]), hashes(&of_named["data"]));

    // Every command that reads a scenario follows the name.
    let line = |file: &Path| {
        run(
            &[
                "run",
                file.to_str().unwrap(),
                "--ticks",
                "200",
                "--hash-every",
                "100",
            ],
            0,
        )
    };
    let by_name = line(&named);
    assert_eq!(by_name, line(&dir.join("copy.json5")));
    assert!(by_name.lines().any(|l| l.starts_with("200,")), "{by_name}");

    // A name that leads nowhere, and a named file that names another, are
    // faults of the game's files.
    let lost = write(
        &dir,
        "lost.json5",
        &json!({ "scenario": "nowhere.json5", "bands": bands }),
    );
    let e = envelope(&["bands", lost.to_str().unwrap()], 1);
    assert_eq!(e["diagnostics"][0]["code"], "schema.unreadable", "{e}");
    let twice = write(
        &dir,
        "twice.json5",
        &json!({ "scenario": "named.json5", "bands": bands }),
    );
    let e = envelope(&["bands", twice.to_str().unwrap()], 1);
    assert_eq!(e["diagnostics"][0]["code"], "schema.invalid_value", "{e}");
    assert!(
        e["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("names a scenario itself"),
        "{e}"
    );
}

/// Done when, third clause: one `before` clause holds on a scripted fight
/// and fails on the fight with the sides exchanged.
#[test]
fn a_before_clause_holds_on_one_fight_and_fails_on_the_other() {
    let dir = scratch("before");
    let bands = json!({
        "seeds": 3, "seed_base": 1000, "tick_limit": 3000,
        "assertions": [
            { "name": "side 1 routs first", "kind": "before",
              "first": { "event": "rout", "side": 1 }, "then": { "event": "rout", "side": 0 } },
            { "name": "contact before any rout of side 1", "kind": "before",
              "first": { "event": "contact", "side": 1 }, "then": { "event": "rout", "side": 1 },
              "active": true },
        ],
    });
    // The velites are side 1 and break; then they are side 0 and break.
    let velites_second = fight(
        side(0, "hastati", 120, "line", [300, 150], 0),
        side(1, "velites", 120, "loose", [380, 150], 180),
        0,
    );
    let velites_first = fight(
        side(0, "velites", 120, "loose", [300, 150], 0),
        side(1, "hastati", 120, "line", [380, 150], 180),
        1,
    );
    let holds = write(
        &dir,
        "holds.json5",
        &with(velites_second, "bands", bands.clone()),
    );
    let fails = write(&dir, "fails.json5", &with(velites_first, "bands", bands));
    let e = envelope(&["bands", holds.to_str().unwrap()], 0);
    let rows = &e["data"]["files"][0]["assertions"];
    assert_eq!(rows[0]["status"], "pass", "{rows}");
    assert_eq!(rows[0]["held"], 3, "{rows}");
    assert_eq!(rows[1]["status"], "pass", "{rows}");
    let e = envelope(&["bands", fails.to_str().unwrap()], 1);
    let rows = &e["data"]["files"][0]["assertions"];
    assert_eq!(rows[0]["status"], "FAIL", "{rows}");
    assert_eq!(rows[0]["held"], 0, "{rows}");
    // The hastati never rout there, and contact came all the same: a
    // `then` that never happened leaves `first` before it.
    assert_eq!(rows[1]["status"], "pass", "{rows}");
    assert!(
        e["data"]["files"][0]["outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|o| o["first_rout"].get("1").is_none() && o["first_rout"].get("0").is_some()),
        "{e}"
    );

    // A clause the reader does not know is a fault of the file.
    let odd = write(
        &dir,
        "odd.json5",
        &with(
            fight(
                side(0, "hastati", 120, "line", [300, 150], 0),
                side(1, "velites", 120, "loose", [380, 150], 180),
                0,
            ),
            "bands",
            json!({
                "seeds": 1, "seed_base": 1, "tick_limit": 10,
                "assertions": [{ "name": "x", "kind": "before",
                    "first": { "event": "charge", "side": 0 }, "then": { "tick": 5 } }],
            }),
        ),
    );
    let e = envelope(&["bands", odd.to_str().unwrap()], 1);
    assert_eq!(e["diagnostics"][0]["code"], "schema.invalid_value", "{e}");
}
