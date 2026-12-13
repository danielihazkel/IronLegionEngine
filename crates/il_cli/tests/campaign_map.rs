//! `il_cli campaign map` on the built binary (T5-013, REQ-AGT-032, Agent
//! Interface Spec §8.8): `apply` on the worked example writes the committed
//! map byte for byte, and twice the same; each diagnostic has a script
//! under `tests/games/campaign/` that `check --json` answers with its code;
//! the map `apply` writes loads, and is the map `check` and `plot` then
//! read from the content; `plot`'s sidecar lists the content file's
//! provinces, and its picture is the same bytes on every system.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const SIDECAR_SCHEMA: &str = include_str!("../../../docs/schemas/campaign-map-plot.schema.json");
const ISLAND_SCRIPT: &str = "docs/schemas/examples/campaign-map-script.island.json5";
const ISLAND_MAP: &str = "docs/schemas/examples/campaign-map.island.json5";

/// FNV-1a of the PNG `il_cli campaign map plot` writes for the worked
/// example at 400 pixels: drawn with integers from a map made on an
/// integer grid, so the same bytes on Windows and on Linux.
const ISLAND_CHECKSUM: &str = "8f7cad6c813c3152";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("campaign_map_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A mod folder that builds on the game, for a map to be written into.
fn scratch_mod(test: &str) -> PathBuf {
    let dir = scratch(test);
    std::fs::write(
        dir.join("mod.json5"),
        "{\n  id: \"edt\",\n  name_key: \"edt.mod.name\",\n  version: \"0.1.0\",\n  engine_version: \"*\",\n  namespaces: [\"edt\"],\n  dependencies: [{ id: \"rome\", version: \">=0.1.0\" }],\n}\n",
    )
    .unwrap();
    dir
}

fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs")
}

/// Runs `args` with `--json`: the envelope, checked against the schema and
/// the exit code.
fn envelope(args: &[&str], exit: i32) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let value: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{line:?}: not one JSON document ({e}):\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "{line:?}: {problems:?}\n{stdout}");
    assert_eq!(out.status.code(), Some(exit), "{line:?}\n{stdout}");
    assert_eq!(value["command"], args[..3].join(" "));
    value
}

fn codes(envelope: &Value) -> Vec<(String, String)> {
    envelope["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["severity"].as_str().unwrap().to_string(),
                d["code"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .replace("\r\n", "\n")
}

/// T5-011's Done when: applying the flagship's script again reproduces
/// the committed content file byte for byte, `campaign map check` reports
/// nothing on the map, and the game validates with warnings denied.
#[test]
fn the_flagship_campaign_map_is_what_its_script_makes() {
    let dir = scratch("flagship");
    let out = dir.to_str().unwrap();
    let script = "game/maps_src/campaign/mediterranean.json5";
    let e = envelope(&["campaign", "map", "apply", script, "--out", out], 0);
    assert!(codes(&e).is_empty(), "{e}");
    assert_eq!(e["data"]["map"], "rome:mediterranean");
    assert_eq!(
        (e["data"]["provinces"].as_u64(), e["data"]["edges"].as_u64()),
        (Some(20), Some(30))
    );
    assert_eq!(
        text(&dir.join("content/campaign/mediterranean.json5")),
        text(&root().join("game/content/campaign/mediterranean.json5")),
        "game/content/campaign/mediterranean.json5 is not what {script} makes: apply it again"
    );

    for source in [script, "rome:mediterranean"] {
        let e = envelope(&["campaign", "map", "check", source, "--deny-warnings"], 0);
        assert!(codes(&e).is_empty(), "{source}: {e}");
    }

    let validated = il_cli(&["validate", "game", "--deny-warnings"]);
    assert!(
        validated.status.success(),
        "{}",
        String::from_utf8_lossy(&validated.stdout)
    );
}

#[test]
fn apply_writes_the_worked_example_byte_for_byte_and_twice_the_same() {
    let dir = scratch("apply");
    let out = dir.to_str().unwrap();
    let e = envelope(
        &["campaign", "map", "apply", ISLAND_SCRIPT, "--out", out],
        0,
    );
    assert!(codes(&e).is_empty(), "{e}");
    let d = &e["data"];
    assert_eq!(d["map"], "rome:island");
    assert_eq!(d["script"], ISLAND_SCRIPT);
    assert_eq!(
        (d["provinces"].as_u64(), d["edges"].as_u64()),
        (Some(6), Some(9))
    );
    assert_eq!(d["size"], serde_json::json!([40000, 30000]));
    let written = dir.join("content/campaign/island.json5");
    let first = std::fs::read(&written).unwrap();
    assert_eq!(
        text(&written),
        text(&root().join(ISLAND_MAP)),
        "run `il_cli campaign map apply {ISLAND_SCRIPT} --out <dir>` and copy the map to {ISLAND_MAP}"
    );
    // A script outside the folder is not on the folder's record.
    assert!(!dir.join("maps_src/campaign/made.json").exists());
    let again = il_cli(&["campaign", "map", "apply", ISLAND_SCRIPT, "--out", out]);
    assert!(again.status.success());
    assert_eq!(std::fs::read(&written).unwrap(), first);
    let printed = String::from_utf8(again.stdout).unwrap();
    assert!(
        printed.contains("rome:island: 6 provinces, 9 edges"),
        "{printed}"
    );

    // A Content ID is not a script; a missing file is not a map.
    let e = envelope(
        &["campaign", "map", "apply", "rome:island", "--out", out],
        2,
    );
    assert_eq!(codes(&e), [("error".into(), "cli.bad_argument".into())]);
    envelope(
        &["campaign", "map", "check", "maps_src/campaign/absent.json5"],
        2,
    );
    envelope(&["campaign", "map", "check", "rome:atlantis"], 2);
}

/// T5-013's corpus: each diagnostic, the script that raises it and nothing
/// else, and whether the check then fails.
#[test]
fn each_diagnostic_has_its_script() {
    let corpus = [
        ("no_land", "error", "campaign.no_land", 1),
        ("site_off_land", "error", "campaign.site_off_land", 1),
        ("unreached_land", "warning", "campaign.unreached_land", 0),
        ("unreachable_province", "error", "campaign.bad_graph", 1),
        ("start_province_missing", "error", "campaign.bad_start", 1),
        ("start_province_twice", "error", "campaign.bad_start", 1),
        ("no_battle_map", "error", "campaign.no_battle_map", 1),
        ("edge_without_border", "error", "campaign.script_edge", 1),
        (
            "land_crosses_itself",
            "error",
            "campaign.script_geometry",
            1,
        ),
        ("two_ids", "error", "campaign.script_invalid", 1),
    ];
    let listed = std::fs::read_dir(root().join("tests/games/campaign"))
        .unwrap()
        .count();
    assert_eq!(
        listed,
        corpus.len(),
        "a script without a row, or a row without a script"
    );
    for (name, severity, code, exit) in corpus {
        let script = format!("tests/games/campaign/{name}.json5");
        let e = envelope(&["campaign", "map", "check", &script], exit);
        assert_eq!(
            codes(&e),
            [(severity.to_string(), code.to_string())],
            "{name}"
        );
        let d = &e["diagnostics"][0];
        assert_eq!(d["file"], script, "{name}");
        assert!(d["hint"].is_string(), "{name}");
        // Nothing is written for a script with an error.
        let dir = scratch(&format!("corpus_{name}"));
        let out = dir.to_str().unwrap();
        let applied = envelope(&["campaign", "map", "apply", &script, "--out", out], exit);
        let files = applied["data"]["files"].as_array().map_or(0, Vec::len);
        assert_eq!(files, usize::from(exit == 0), "{name}");
        assert_eq!(dir.join("content").exists(), exit == 0, "{name}");
    }
    // A warning fails the check when warnings are denied.
    let warned = "tests/games/campaign/unreached_land.json5";
    let e = envelope(&["campaign", "map", "check", warned, "--deny-warnings"], 1);
    assert_eq!(
        codes(&e),
        [
            ("warning".into(), "campaign.unreached_land".into()),
            ("error".into(), "check.warnings_denied".into())
        ]
    );
    // The place of a finding in its script: the province's line.
    let e = envelope(
        &[
            "campaign",
            "map",
            "check",
            "tests/games/campaign/site_off_land.json5",
        ],
        1,
    );
    assert_eq!(e["diagnostics"][0]["field"], "provinces[1].at");
    assert_eq!(e["diagnostics"][0]["line"], 13);
    let printed = String::from_utf8(
        il_cli(&[
            "campaign",
            "map",
            "check",
            "tests/games/campaign/site_off_land.json5",
        ])
        .stdout,
    )
    .unwrap();
    assert!(
        printed.contains("error[campaign.site_off_land] tests/games/campaign/site_off_land.json5:13 provinces[1].at: the site of \"bay\" at [200, 60] is in the sea"),
        "{printed}"
    );
    assert!(
        printed.contains("rome:island: 1 errors, 0 warnings"),
        "{printed}"
    );
}

/// What a script cannot make, a map written by hand can: an edge one
/// province lists and the other does not is the loader's to refuse, and
/// outlines that overlap are this command's to warn of.
#[test]
fn a_map_of_the_content_is_checked_too() {
    let e = envelope(
        &[
            "campaign",
            "map",
            "check",
            "brk:two_shores",
            "--mod",
            "tests/mods/broken/campaign.bad_graph",
        ],
        1,
    );
    let found = codes(&e);
    assert!(!found.is_empty());
    assert!(
        found
            .iter()
            .all(|(s, c)| s == "error" && c == "campaign.bad_graph"),
        "{found:?}"
    );

    let overlap = ["--mod", "tests/mods/campaign_overlap"];
    let mut line = vec!["campaign", "map", "check", "ovl:two_shores"];
    line.extend(overlap);
    let e = envelope(&line, 0);
    assert_eq!(codes(&e), [("warning".into(), "campaign.overlap".into())]);
    assert_eq!(e["data"]["script"], Value::Null);
    assert_eq!(e["diagnostics"][0]["file"], "ovl:two_shores");
    let message = e["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("\"ostia\" and \"veii\""), "{message}");
    line.push("--deny-warnings");
    envelope(&line, 1);

    // The map of the kinds' test mod is sound.
    let e = envelope(
        &[
            "campaign",
            "map",
            "check",
            "ck:two_shores",
            "--mod",
            "tests/mods/campaign_kinds",
            "--deny-warnings",
        ],
        0,
    );
    assert!(codes(&e).is_empty(), "{e}");
    assert_eq!(
        (e["data"]["provinces"].as_u64(), e["data"]["edges"].as_u64()),
        (Some(4), Some(3))
    );
}

/// The loop an agent runs: a script in the game's own folder, applied; the
/// game then loads with its campaign map, and the map read back from the
/// content is the map the script made.
#[test]
fn the_map_a_script_makes_loads_and_is_drawn_as_the_sidecar_says() {
    let game = scratch_mod("loop");
    let out = game.to_str().unwrap();
    std::fs::create_dir_all(game.join("maps_src/campaign")).unwrap();
    let script = game.join("maps_src/campaign/island.json5");
    std::fs::write(
        &script,
        text(&root().join(ISLAND_SCRIPT))
            .replace("rome:island", "edt:island")
            .replace("rome.goods.grain", "edt.goods.grain"),
    )
    .unwrap();
    let script = script.to_str().unwrap();
    let e = envelope(&["campaign", "map", "apply", script, "--out", out], 0);
    assert!(codes(&e).is_empty(), "{e}");
    let record = text(&game.join("maps_src/campaign/made.json"));
    assert!(record.contains("\"il_cli campaign map apply\""), "{record}");
    assert!(
        record.contains("\"content/campaign/island.json5\": \"maps_src/campaign/island.json5\""),
        "{record}"
    );
    let written = text(&game.join("content/campaign/island.json5"));
    assert!(
        written.contains("name_key: \"edt.provinces.high_wood.name\""),
        "{written}"
    );

    // The game loads with it: a campaign map beside the flagship's own
    // (T5-011) among its counts.
    let e = {
        let out = il_cli(&["validate", "game", out, "--json"]);
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(out.status.code(), Some(0), "{stdout}");
        serde_json::from_str::<Value>(&stdout).unwrap()
    };
    assert_eq!(e["data"]["counts"]["campaign_maps"], 2, "{e}");

    // From the content: sound, and the picture of the same provinces.
    let e = envelope(
        &[
            "campaign",
            "map",
            "check",
            "edt:island",
            "--mod",
            out,
            "--deny-warnings",
        ],
        0,
    );
    assert_eq!(
        (e["data"]["provinces"].as_u64(), e["data"]["edges"].as_u64()),
        (Some(6), Some(9))
    );
    let picture = game.join("island.png");
    let e = envelope(
        &[
            "campaign",
            "map",
            "plot",
            "edt:island",
            "--mod",
            out,
            "--out",
            picture.to_str().unwrap(),
            "--width",
            "400",
        ],
        0,
    );
    let sidecar: Value = serde_json::from_str(&text(&game.join("island.json"))).unwrap();
    let problems = il_data::schema::validate_free(SIDECAR_SCHEMA, &sidecar);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(sidecar["checksum"], e["data"]["checksum"]);
    assert_eq!(
        (sidecar["width"].as_u64(), sidecar["height"].as_u64()),
        (Some(400), Some(300))
    );
    // The sidecar lists the content file's provinces, in its order, each
    // with what the file says of it.
    let rows = sidecar["provinces"].as_array().unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    let mut at = 0;
    for id in &ids {
        let found = written[at..]
            .find(&format!("\n      id: \"{id}\","))
            .unwrap_or_else(|| panic!("{id} after {at}"));
        at += found + 1;
    }
    assert_eq!(
        ids,
        [
            "west_cape",
            "bay",
            "east_cape",
            "west_hills",
            "high_wood",
            "east_hills"
        ]
    );
    assert_eq!(written.matches("\n      id: \"").count(), ids.len());
    let west = &rows[0];
    assert_eq!(west["owner"], "rome:rome");
    assert_eq!(west["terrain"], "plains");
    assert_eq!(west["tier"], 2);
    assert_eq!(west["at"], serde_json::json!([10000, 10000]));
    assert_eq!(west["at_px"], serde_json::json!([100, 199]));
    assert_eq!(west["coastal"], true);
    assert_eq!(
        west["neighbours"],
        serde_json::json!([
            { "province": "bay", "kind": "land", "road": false, "cost": 100 },
            { "province": "east_cape", "kind": "sea", "road": false, "cost": 120 },
            { "province": "west_hills", "kind": "river_crossing", "road": true, "cost": 100 },
        ])
    );
    assert_eq!(
        rows[1]["owner"], "persia:persia",
        "a province no faction lists is the rebels'"
    );
    assert_eq!(rows[2]["owner"], "greece:greece");
    // The areas are the land's: 300 by 200 less the bay.
    let area: i64 = rows.iter().map(|r| r["area"].as_i64().unwrap()).sum();
    assert!((area - (60_000 - 1200)).abs() <= 3, "{area}");
}

#[test]
fn the_picture_is_the_same_bytes_on_every_system() {
    let dir = scratch("plot");
    let picture = dir.join("island.png");
    let args = [
        "campaign",
        "map",
        "plot",
        ISLAND_SCRIPT,
        "--out",
        picture.to_str().unwrap(),
        "--width",
        "400",
    ];
    let e = envelope(&args, 0);
    assert_eq!(e["data"]["checksum"], ISLAND_CHECKSUM);
    let sidecar: Value = serde_json::from_str(&text(&dir.join("island.json"))).unwrap();
    assert!(il_data::schema::validate_free(SIDECAR_SCHEMA, &sidecar).is_empty());
    assert_eq!(sidecar["script"], ISLAND_SCRIPT);
    assert_eq!(sidecar["unreached"], serde_json::json!([]));
    // A script with an error is drawn as far as it could be followed.
    let wet = dir.join("wet.png");
    let e = envelope(
        &[
            "campaign",
            "map",
            "plot",
            "tests/games/campaign/site_off_land.json5",
            "--out",
            wet.to_str().unwrap(),
        ],
        0,
    );
    assert_eq!(e["data"]["errors"], 1);
    let sidecar: Value = serde_json::from_str(&text(&dir.join("wet.json"))).unwrap();
    let problems = il_data::schema::validate_free(SIDECAR_SCHEMA, &sidecar);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(sidecar["provinces"][1]["owner"], Value::Null);
    envelope(
        &[
            "campaign",
            "map",
            "plot",
            ISLAND_SCRIPT,
            "--out",
            "x.png",
            "--width",
            "8",
        ],
        2,
    );
}
