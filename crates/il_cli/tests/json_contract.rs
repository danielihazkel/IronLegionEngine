//! T4-010 (REQ-AGT-002, Agent Interface Spec §5.1): the output contract on
//! the built binary. Every subcommand runs with `--json`; its standard output
//! must be exactly one document that validates against
//! `docs/schemas/cli-output.schema.json`, and its exit code must be the
//! envelope's. A subcommand without a row here fails the test, so a new one
//! cannot ship without `--json`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/accept-report.schema.json");
const SDK: &str = include_str!("../../../docs/06-modding-sdk-spec.md");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A fresh folder under `target/` for what the rows write.
fn scratch() -> PathBuf {
    let dir = root().join("target/il_cli_test/json_contract");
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

/// Runs `args` with `--json` and returns the envelope after checking the
/// contract: one JSON document on standard output, valid against the schema,
/// `exit_code` equal to the process's and to `exit`.
fn envelope(args: &[&str], exit: i32) -> serde_json::Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = String::from_utf8(out.stdout).expect("UTF-8 on standard output");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!("{line:?}: standard output is not one JSON document ({e}):\n{stdout}\n{stderr}")
    });
    let problems = il_data::schema::validate_free(SCHEMA, &value);
    assert!(problems.is_empty(), "{line:?}: {problems:?}\n{stdout}");
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{line:?}\n{stdout}\n{stderr}"
    );
    assert_eq!(value["exit_code"], exit, "{line:?}");
    assert_eq!(value["ok"], exit == 0, "{line:?}");
    // A nested subcommand is named with its parent (`describe rules`).
    let command = if args[0] == "campaign" && args[1] == "map" {
        // Nested twice: `campaign map check`.
        args[..3].join(" ")
    } else if ["describe", "map", "assets", "new", "campaign"].contains(&args[0]) {
        args[..2].join(" ")
    } else {
        args[0].to_string()
    };
    assert_eq!(value["command"], command, "{line:?}");
    assert_eq!(value["engine_version"], env!("CARGO_PKG_VERSION"));
    value
}

fn codes(envelope: &serde_json::Value) -> Vec<String> {
    envelope["diagnostics"]
        .as_array()
        .expect("diagnostics is a list")
        .iter()
        .map(|d| d["code"].as_str().expect("a code").to_string())
        .collect()
}

#[test]
fn every_subcommand_speaks_the_envelope() {
    let scratch = scratch();
    let replay = scratch.join("contract.ilrp");
    let replay = replay.to_str().unwrap();
    // `gensound` renders a mod's sound recipes and `genart` its sprite
    // recipes: the scratch mod and the scratch game of `assets gen` each
    // hold the flagship's clash and its block sheet.
    let mod_root = scratch.join("mod");
    let gen_game = scratch.join("gen_game");
    for dir in [&mod_root, &gen_game] {
        let sounds = dir.join("assets_src/sounds");
        std::fs::create_dir_all(&sounds).unwrap();
        std::fs::copy(
            root().join("game/assets_src/sounds/clash.json5"),
            sounds.join("clash.json5"),
        )
        .unwrap();
        let sprites = dir.join("assets_src/sprites");
        std::fs::create_dir_all(&sprites).unwrap();
        std::fs::copy(
            root().join("game/assets_src/sprites/blocks.json5"),
            sprites.join("blocks.json5"),
        )
        .unwrap();
    }
    let mod_root = mod_root.to_str().unwrap();
    // `gencampaign` makes a mod over the flagship in a folder of its own.
    let gen_campaign = scratch.join("gen_campaign");
    let gen_campaign = gen_campaign.to_str().unwrap();
    let gen_game = gen_game.to_str().unwrap();
    let band = "tests/scenarios/bands/melee_cavalry_rear_charge.json5";
    // A play session in batch mode: two requests answered, one refused.
    let requests = scratch.join("requests.jsonl");
    std::fs::write(
        &requests,
        concat!(
            r#"{"request":"load","scenario":"tests/scenarios/idle_1000.json5"}"#,
            "\n",
            r#"{"request":"step","ticks":5}"#,
            "\n",
            r#"{"request":"jump"}"#,
            "\n",
        ),
    )
    .unwrap();
    let requests = requests.to_str().unwrap();
    let responses = scratch.join("responses.jsonl");
    let responses = responses.to_str().unwrap();
    let inspect_dir = scratch.join("inspect");
    let inspect_dir = inspect_dir.to_str().unwrap();
    let picture = scratch.join("plot.png");
    let picture = picture.to_str().unwrap();
    let map_mod = scratch.join("map_mod");
    std::fs::create_dir_all(&map_mod).unwrap();
    std::fs::write(
        map_mod.join("mod.json5"),
        "{ id: \"edt\", name_key: \"edt.mod.name\", version: \"0.1.0\", engine_version: \"*\", dependencies: [{ id: \"rome\", version: \">=0.1.0\" }] }\n",
    )
    .unwrap();
    let map_mod = map_mod.to_str().unwrap();
    let map_picture = scratch.join("map.png");
    let map_picture = map_picture.to_str().unwrap();
    let campaign_picture = scratch.join("campaign.png");
    let campaign_picture = campaign_picture.to_str().unwrap();
    let assets_game = scratch.join("assets_game");
    std::fs::create_dir_all(&assets_game).unwrap();
    let assets_game = assets_game.to_str().unwrap();
    let sheets = scratch.join("sheets");
    let sheets = sheets.to_str().unwrap();
    let skirmish = "tests/scenarios/ai_skirmish_300.json5";
    let new_game = scratch.join("new_game");
    let new_game = new_game.to_str().unwrap();
    let accepted = scratch.join("accept");
    let accepted = accepted.to_str().unwrap();

    // (arguments, exit code); in order: `replay` reads what `autoresolve` wrote.
    let rows: Vec<(Vec<&str>, i32)> = vec![
        (
            vec![
                "run",
                "tests/scenarios/idle_1000.json5",
                "--ticks",
                "20",
                "--hash-every",
                "10",
            ],
            0,
        ),
        (vec!["validate", "game", "--deny-warnings", "--verbose"], 0),
        (
            vec![
                "bench",
                "--soldiers",
                "200",
                "--ticks",
                "5",
                "--threads",
                "1",
            ],
            0,
        ),
        // Sixty ticks are not a battle: the band cannot hold, which is exit 1.
        (
            vec![
                "bands",
                band,
                "--seeds",
                "1",
                "--max-ticks",
                "60",
                "--jobs",
                "1",
            ],
            1,
        ),
        // A tick cap reached is exit 2; the replay is written all the same.
        (
            vec![
                "autoresolve",
                skirmish,
                "--max-ticks",
                "30",
                "--record-replay",
                replay,
            ],
            2,
        ),
        (vec!["replay", replay, "--verify"], 0),
        (vec!["genart", "--mod-root", mod_root], 0),
        (vec!["gensound", "--mod-root", mod_root], 0),
        (vec!["genmap", "--mod-root", mod_root], 0),
        (
            vec![
                "gencampaign",
                "--provinces",
                "6",
                "--factions",
                "3",
                "--out",
                gen_campaign,
            ],
            0,
        ),
        (vec!["explain", "--list"], 0),
        // A session's standard output is its responses, so `--json` goes
        // with a script only (the refusal without one is in `play.rs`); a
        // line the session refuses is the session's business, not exit 1.
        (vec!["play", "--script", requests, "--out", responses], 0),
        (
            vec![
                "inspect",
                skirmish,
                "--at-tick",
                "40",
                "--every",
                "20",
                "--events",
                "--trace",
                "regiment",
                "0",
                "--out",
                inspect_dir,
            ],
            0,
        ),
        (
            vec![
                "plot",
                skirmish,
                "--at-tick",
                "40",
                "--strip",
                "2",
                "--width",
                "200",
                "--out",
                picture,
            ],
            0,
        ),
    ];
    let mut rows = rows;
    rows.push((
        vec![
            "sweep",
            "tests/scenarios/sweep/hastati_advance.json5",
            "--seeds",
            "1",
            "--max-ticks",
            "40",
            "--set",
            "rome:hastati.speed_walk=1.6,2.0",
        ],
        0,
    ));
    rows.extend([
        (vec!["describe", "kinds"], 0),
        (vec!["describe", "registry", "--kind", "maps"], 0),
        (vec!["describe", "rules"], 0),
        (vec!["describe", "commands"], 0),
        (vec!["describe", "ai-inputs"], 0),
        (vec!["describe", "diagnostics"], 0),
        (vec!["describe", "interface"], 0),
        (vec!["schema", "unit-type"], 0),
        (vec!["schema", "--list"], 0),
        // The map commands (T4-043); `apply` saves into a mod folder.
        (
            vec![
                "map",
                "apply",
                "game/maps_src/valley_crossing.json5",
                "--out",
                map_mod,
            ],
            0,
        ),
        (vec!["map", "check", "rome:valley_crossing"], 0),
        (
            vec![
                "map",
                "plot",
                "rome:test_field",
                "--out",
                map_picture,
                "--width",
                "200",
            ],
            0,
        ),
        // The campaign map commands (T5-013); `apply` writes into a folder.
        (
            vec![
                "campaign",
                "map",
                "apply",
                "docs/schemas/examples/campaign-map-script.island.json5",
                "--out",
                map_mod,
            ],
            0,
        ),
        (
            vec![
                "campaign",
                "map",
                "check",
                "docs/schemas/examples/campaign-map-script.island.json5",
            ],
            0,
        ),
        (
            vec![
                "campaign",
                "map",
                "plot",
                "docs/schemas/examples/campaign-map-script.island.json5",
                "--out",
                campaign_picture,
                "--width",
                "200",
            ],
            0,
        ),
        // The campaign played by the engine alone (T5-027).
        (
            vec!["campaign", "run", "rome:mediterranean", "--turns", "2"],
            0,
        ),
        // The campaign's bands (T5-031): a file with a clause that does
        // not hold, and the same file swept over a rules number.
        (
            vec![
                "campaign",
                "bands",
                "tests/campaign_bands/quiet.json5",
                "--seeds",
                "1",
            ],
            1,
        ),
        (
            vec![
                "sweep",
                "tests/campaign_bands/quiet.json5",
                "--seeds",
                "1",
                "--turns",
                "3",
                "--set",
                "rules.campaign.free_upkeep=0,10",
            ],
            0,
        ),
        // The asset commands (T4-040): the block sheet brought in as a
        // grid, then packed; the flagship linted and a unit's sheet drawn.
        (
            vec![
                "assets",
                "import",
                "game/assets/sprites/blocks.png",
                "--game",
                assets_game,
                "--sprites",
                "rome:sprites_blocks",
                "--frame",
                "64x64",
                "--origin",
                "0,0",
                "--anims",
                "idle:1",
                "--facings",
                "1",
            ],
            0,
        ),
        (vec!["assets", "pack", assets_game], 0),
        // A sound recipe rendered: a sample for each of its variations.
        (vec!["assets", "gen", gen_game, "--only", "clash"], 0),
        // A sprite recipe drawn: the sheet and its sprite set.
        (vec!["assets", "gen", gen_game, "--only", "blocks"], 0),
        // The flagship's drawn figures pass every lint (T4-041): exit 0.
        (vec!["assets", "lint", "game"], 0),
        (
            vec![
                "assets",
                "sheet",
                "game",
                "--unit",
                "rome:hastati",
                "--out",
                sheets,
            ],
            0,
        ),
        // A game scaffolded into the scratch folder (T4-012).
        (vec!["new", "game", "contract", "--out", new_game], 0),
        // That game held to its manifest (T4-050); the captures are left
        // to `il_app`'s tests, which have the application to draw them.
        (
            vec![
                "accept",
                new_game,
                "--quick",
                "--skip",
                "captures",
                "--skip",
                "app_scripts",
                "--out",
                accepted,
            ],
            0,
        ),
        // The engine's own check (T4-051), one step of it: the one that
        // reads manifests only and asks git nothing.
        (vec!["guard", "--only", "dep_rules"], 0),
    ]);
    let covered: Vec<&str> = rows.iter().map(|(args, _)| args[0]).collect();
    for name in il_cli::cli::subcommand_names() {
        assert!(
            covered.contains(&name.as_str()),
            "subcommand `{name}` has no row in json_contract.rs: add one, with --json"
        );
    }

    for (args, exit) in &rows {
        let e = envelope(args, *exit);
        match args[0] {
            "run" => {
                assert_eq!(e["data"]["scenario"], "tests/scenarios/idle_1000.json5");
                // The text mode prints the same hashes, one `tick,hash` line each.
                let text = il_cli(args);
                let lines: Vec<String> = String::from_utf8(text.stdout)
                    .unwrap()
                    .lines()
                    .map(str::to_string)
                    .collect();
                let from_json: Vec<String> = e["data"]["hashes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|h| format!("{},{}", h["tick"], h["hash"].as_str().unwrap()))
                    .collect();
                assert_eq!(lines.len(), 2);
                assert_eq!(lines, from_json);
            }
            "validate" => {
                assert_eq!(e["data"]["mods"], serde_json::json!(["rome"]));
                assert_eq!(e["data"]["counts"]["units"], 10);
                assert!(e["data"]["content_hash"].is_string());
            }
            "bench" => assert_eq!(e["data"]["report"]["soldiers"], 200),
            "bands" => {
                assert_eq!(codes(&e), ["check.band_not_held"]);
                assert!(e["data"]["failed"].as_u64().unwrap() >= 1);
            }
            "autoresolve" => {
                assert_eq!(codes(&e), ["cli.tick_cap_reached"]);
                assert_eq!(e["data"]["ended"], false);
                assert!(e["data"]["result"].is_null());
            }
            "replay" => {
                assert_eq!(e["data"]["verify"]["ticks"], 30);
                assert!(e["data"]["verify"]["divergence"].is_null());
                assert!(e["data"]["verify"]["final_hash"].is_string());
            }
            "genart" | "gensound" | "genmap" | "gencampaign" => {
                let written = e["data"]["written"].as_array().unwrap();
                assert!(!written.is_empty(), "{}", args[0]);
                for w in written {
                    let path = w["path"].as_str().unwrap();
                    assert!(root().join(path).is_file(), "{path}");
                    assert!(w["bytes"].as_u64().unwrap() > 0, "{path}");
                }
            }
            "explain" => {
                let listed = e["data"]["codes"].as_array().unwrap().len();
                assert_eq!(listed, il_cli::codes::all().len());
            }
            "play" => {
                assert!(codes(&e).is_empty());
                assert_eq!(e["data"]["requests"], 3);
                assert_eq!(e["data"]["refused"], 1);
                assert_eq!(e["data"]["content_root"], "game");
                for key in ["script", "out"] {
                    let shown = e["data"][key].as_str().expect("a path");
                    assert!(
                        shown.ends_with(".jsonl") && !shown.contains('\\'),
                        "{shown}"
                    );
                }
                let answered = std::fs::read_to_string(responses).unwrap();
                let lines: Vec<serde_json::Value> = answered
                    .lines()
                    .map(|l| serde_json::from_str(l).unwrap())
                    .collect();
                assert_eq!(lines.len(), 3);
                assert_eq!(lines[1]["tick"], 5);
                assert_eq!(lines[2]["error"]["code"], "play.unknown_request");
            }
            "inspect" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["at_tick"], 40);
                assert_eq!(d["last_tick"], 40);
                assert_eq!(d["ended"], false);
                assert_eq!(d["traces"], serde_json::json!([0]));
                let seen = d["observations"].as_array().unwrap();
                assert_eq!(seen.len(), 2);
                assert_eq!(seen[1]["tick"], 40);
                assert_eq!(seen[1]["hash"], d["hash"]);
                let written = d["written"].as_array().unwrap();
                assert_eq!(written.len(), 3);
                for (file, name) in written.iter().zip([
                    "observations.jsonl",
                    "events.jsonl",
                    "trace_regiment_0.jsonl",
                ]) {
                    let file = file.as_str().unwrap();
                    assert!(file.ends_with(name), "{file}");
                    assert!(std::path::Path::new(inspect_dir).join(name).is_file());
                }
            }
            "plot" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["width"], 2 * 200 + 4);
                assert_eq!(d["ended"], false);
                let frames = d["frames"].as_array().unwrap();
                assert_eq!(frames.len(), 2);
                assert_eq!(frames[0]["tick"], 20);
                assert_eq!(frames[1]["tick"], 40);
                assert!(d["image"].as_str().unwrap().ends_with("plot.png"));
                assert!(d["sidecar"].as_str().unwrap().ends_with("plot.json"));
                let bytes = std::fs::read(picture).unwrap();
                assert_eq!(&bytes[1..4], b"PNG");
                assert_eq!(d["checksum"], il_cli::plot::checksum(&bytes));
            }
            "sweep" if args[1].contains("campaign_bands") => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["campaign"], "cm:marches");
                assert_eq!(
                    (d["seeds"].as_u64(), d["turns"].as_u64()),
                    (Some(1), Some(3))
                );
                let rows = d["rows"].as_array().unwrap();
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[1]["combination"], "rules.campaign.free_upkeep=10");
                assert_eq!(rows[0]["factions"][0]["faction"], "rome:rome");
                assert_eq!(rows[0]["outcomes"][0]["turn"], 3);
            }
            "sweep" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["seeds"], 1);
                assert_eq!(d["tick_limit"], 40);
                assert!(d["kept"].is_null());
                let rows = d["rows"].as_array().unwrap();
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[1]["combination"], "rome:hastati.speed_walk=2.0");
                assert_ne!(rows[0]["content_hash"], rows[1]["content_hash"]);
                assert_eq!(rows[0]["outcomes"][0]["end_tick"], 40);
            }
            "describe" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                let rows = |key: &str| d[key].as_array().map_or(0, Vec::len);
                match args[1] {
                    "kinds" => assert_eq!(rows("kinds"), il_data::KindTag::ALL.len()),
                    "registry" => {
                        assert_eq!(d["kind"], "maps");
                        assert!(rows("items") >= 1);
                    }
                    "rules" => assert_eq!(rows("fields"), il_data::schema::rule_fields().len()),
                    "commands" => assert_eq!(rows("commands"), 17),
                    "ai-inputs" => assert_eq!(rows("inputs"), il_cli::describe::INPUTS.len()),
                    "diagnostics" => assert_eq!(rows("codes"), il_cli::codes::all().len()),
                    "interface" => {
                        assert_eq!(rows("strings"), il_cli::checks::engine_keys().len());
                        assert!(rows("bindings") > 20);
                    }
                    other => panic!("describe row without checks: {other}"),
                }
            }
            "schema" => {
                assert!(codes(&e).is_empty());
                if args[1] == "--list" {
                    let listed = e["data"]["schemas"].as_array().unwrap().len();
                    assert_eq!(listed, il_cli::schemas::all().len());
                } else {
                    assert_eq!(e["data"]["name"], "unit-type");
                    assert!(e["data"]["schema"]["title"].is_string());
                }
            }
            "map" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                match args[1] {
                    "apply" => {
                        assert_eq!(d["map"], "rome:valley_crossing");
                        assert_eq!(d["operations"], 15);
                        assert_eq!(d["files"].as_array().unwrap().len(), 2);
                    }
                    "check" => {
                        assert_eq!(d["script"], serde_json::Value::Null);
                        assert_eq!(
                            (d["errors"].as_u64(), d["warnings"].as_u64()),
                            (Some(0), Some(0))
                        );
                    }
                    _ => {
                        assert_eq!(d["width"], 200);
                        let bytes = std::fs::read(map_picture).unwrap();
                        assert_eq!(d["checksum"], il_cli::plot::checksum(&bytes));
                    }
                }
            }
            "campaign" if args[1] == "bands" => {
                assert_eq!(codes(&e), ["check.band_not_held"]);
                let d = &e["data"];
                assert_eq!(
                    (d["passed"].as_u64(), d["failed"].as_u64()),
                    (Some(4), Some(1))
                );
                assert_eq!(d["files"][0]["campaign"], "cm:marches");
                assert_eq!(d["files"][0]["outcomes"][0]["seed"], 1);
            }
            "campaign" if args[1] == "run" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["map"], "rome:mediterranean");
                assert_eq!(
                    (d["from_turn"].as_u64(), d["turn"].as_u64()),
                    (Some(0), Some(2))
                );
                let hashes = d["hashes"].as_array().unwrap();
                assert_eq!(hashes.len(), 2);
                assert_eq!(hashes[1]["turn"], 2);
                assert_eq!(hashes[1]["hash"].as_str().unwrap().len(), 16);
            }
            "campaign" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(args[1], "map");
                assert_eq!(d["map"], "rome:island");
                assert_eq!(
                    (d["provinces"].as_u64(), d["edges"].as_u64()),
                    (Some(6), Some(9))
                );
                match args[2] {
                    "apply" => assert_eq!(d["files"].as_array().unwrap().len(), 1),
                    "check" => assert_eq!(d["errors"], 0),
                    _ => {
                        assert_eq!(d["width"], 200);
                        let bytes = std::fs::read(campaign_picture).unwrap();
                        assert_eq!(d["checksum"], il_cli::plot::checksum(&bytes));
                    }
                }
            }
            "assets" => {
                let d = &e["data"];
                match args[1] {
                    "import" => {
                        assert!(codes(&e).is_empty());
                        assert_eq!(d["kind"], "sprites");
                        assert_eq!(d["files"].as_array().unwrap().len(), 2);
                    }
                    "pack" => {
                        assert!(codes(&e).is_empty());
                        let files = d["files"].as_array().unwrap();
                        assert_eq!(files.len(), 2, "the sheet and its sprite set");
                        assert!(files.iter().all(|f| f["changed"] == true));
                    }
                    "gen" => {
                        assert!(codes(&e).is_empty());
                        let files = d["files"].as_array().unwrap();
                        assert_eq!(
                            files.len(),
                            2,
                            "clash_1 and clash_2, or the block sheet and its set"
                        );
                        assert!(files.iter().all(|f| f["changed"] == true));
                        assert!(d["left_to_pack"].as_array().unwrap().is_empty());
                    }
                    "lint" => {
                        assert!(codes(&e).iter().all(|c| c.starts_with("asset.")));
                        assert_eq!(d["errors"].as_u64(), Some(codes(&e).len() as u64));
                        assert!(codes(&e).is_empty(), "the flagship passes");
                        assert_eq!(d["sprite_sets"].as_array().unwrap().len(), 11);
                        // Eighteen battle sounds and the six tracks of
                        // music (T5-060).
                        let samples = d["samples"].as_array().unwrap();
                        assert_eq!(samples.len(), 24);
                        let music = samples.iter().filter(|s| s["used_as"] == "music");
                        assert_eq!(music.count(), 6);
                    }
                    _ => {
                        assert!(codes(&e).is_empty());
                        assert_eq!(d["sheets"][0]["kind"], "unit");
                        assert_eq!(d["sheets"][0]["cells"], 32);
                    }
                }
            }
            "new" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["id"], "contract");
                assert_eq!(d["namespace"], "contract");
                let written = d["written"].as_array().unwrap();
                assert!(written.len() > 100, "{} files", written.len());
                assert!(written.iter().all(|f| f["bytes"].as_u64() > Some(0)));
            }
            "accept" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["id"], "contract");
                assert_eq!(d["passed"], true);
                assert_eq!(d["quick"], true);
                assert_eq!(d["partial"], true);
                let problems = il_data::schema::validate_free(REPORT_SCHEMA, d);
                assert!(problems.is_empty(), "{problems:?}");
                let rows = d["checks"].as_array().unwrap();
                let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
                assert_eq!(ids, il_cli::accept::CHECKS[..15]);
                for row in rows {
                    // The checks that draw were left out, and the game has
                    // no campaign.
                    let id = row["id"].as_str().unwrap();
                    let want = if id == "captures"
                        || id == "app_scripts"
                        || il_cli::accept::CAMPAIGN_CHECKS.contains(&id)
                    {
                        "skipped"
                    } else {
                        "pass"
                    };
                    assert_eq!(row["status"], want, "{row}");
                }
                // The report on disk is the envelope's data.
                assert!(
                    d["report"]
                        .as_str()
                        .unwrap()
                        .ends_with("/accept/report.json")
                );
                let written =
                    std::fs::read_to_string(Path::new(accepted).join("report.json")).unwrap();
                let written: serde_json::Value = serde_json::from_str(&written).unwrap();
                assert_eq!(&written, d);
            }
            "guard" => {
                assert!(codes(&e).is_empty());
                let d = &e["data"];
                assert_eq!(d["profile"], "full");
                assert_eq!(d["quick"], false);
                assert_eq!(d["passed"], true);
                assert_eq!(d["system"], il_cli::guard::system());
                assert_eq!(d["maths"], il_cli::guard::maths());
                assert!(d["base"].is_null(), "no step asked git: {d}");
                let steps = d["steps"].as_array().unwrap();
                let ids: Vec<&str> = steps.iter().map(|s| s["id"].as_str().unwrap()).collect();
                assert_eq!(ids, il_cli::guard::STEPS);
                for step in steps {
                    let want = if step["id"] == "dep_rules" {
                        "pass"
                    } else {
                        "skipped"
                    };
                    assert_eq!(step["status"], want, "{step}");
                }
            }
            other => panic!("row without checks: {other}"),
        }
    }
}

#[test]
fn failures_fall_into_their_exit_classes() {
    // 1: the game's files are at fault; each diagnostic has its code, a file
    // that opens from the working directory, and a line.
    let e = envelope(&["validate", "game", "tests/fixtures"], 1);
    assert_eq!(
        codes(&e),
        [
            "schema.not_allowed",
            "schema.out_of_range",
            "schema.unknown_field"
        ]
    );
    for d in e["diagnostics"].as_array().unwrap() {
        let file = d["file"].as_str().unwrap();
        assert_eq!(file, "tests/fixtures/bad_mod/content/units/broken.json5");
        assert!(root().join(file).is_file());
        assert!(d["hint"].as_str().is_some_and(|h| !h.is_empty()));
    }
    assert_eq!(e["diagnostics"][0]["line"], 4);
    assert_eq!(e["diagnostics"][2]["hint"], "nearest: armour");
    assert_eq!(e["data"]["errors"], 3);

    // Content that does not load fails every command that needs it, the same way.
    let broken = envelope(
        &[
            "run",
            "tests/scenarios/idle_1000.json5",
            "--ticks",
            "1",
            "--content-root",
            "tests/mods/broken/content.missing_file",
        ],
        1,
    );
    assert!(codes(&broken).contains(&"content.missing_file".to_string()));

    // 2: the invocation is at fault.
    let e = envelope(&["run", "tests/scenarios/no_such.json5", "--ticks", "1"], 2);
    assert_eq!(codes(&e), ["cli.not_found"]);
    assert_eq!(e["diagnostics"][0]["file"], "tests/scenarios/no_such.json5");
    assert!(e["data"].is_null());

    let e = envelope(&["validate", "no/such/root"], 2);
    assert_eq!(codes(&e), ["cli.not_found"]);

    let e = envelope(&["bench", "--soldiers", "150"], 2);
    assert_eq!(codes(&e), ["cli.bad_argument"]);

    let e = envelope(&["explain", "content.unknown_refrence"], 2);
    assert_eq!(codes(&e), ["cli.unknown_code"]);
    assert!(
        e["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("did you mean content.unknown_reference?")
    );

    // A command line that does not parse still prints an envelope, as `il_cli`.
    let out = il_cli(&["run", "--tick", "3", "--json"]);
    assert_eq!(out.status.code(), Some(2));
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).expect("an envelope");
    assert!(il_data::schema::validate_free(SCHEMA, &value).is_empty());
    assert_eq!(value["command"], "il_cli");
    assert_eq!(codes(&value), ["cli.usage"]);

    // Without --json the same failures keep their text and the new exit codes.
    let out = il_cli(&["run", "tests/scenarios/no_such.json5", "--ticks", "1"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("Error: reading scenario "));
    assert_eq!(il_cli(&["run", "--tick", "3"]).status.code(), Some(2));
    assert_eq!(il_cli(&["--help"]).status.code(), Some(0));
    assert_eq!(
        il_cli(&["explain", "--help", "--json"]).status.code(),
        Some(0)
    );
}

/// The shipped codes are the table in Modding SDK §3.6: a code that is
/// renamed or removed fails here until the document changes too, and the
/// document's rule forbids that change (Agent Interface Spec §5.1).
#[test]
fn the_sdk_table_lists_exactly_the_shipped_codes() {
    let begin = SDK
        .find("<!-- codes:begin -->")
        .expect("the table's begin marker");
    let end = SDK
        .find("<!-- codes:end -->")
        .expect("the table's end marker");
    let documented: Vec<(String, String)> = SDK[begin..end]
        .lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| {
            let cells: Vec<&str> = l.trim().trim_matches('|').split(" | ").collect();
            (
                cells[0].trim().trim_matches('`').to_string(),
                cells[1].trim().to_string(),
            )
        })
        .collect();
    let shipped: Vec<(String, String)> = il_cli::codes::all()
        .iter()
        .map(|i| (i.code.as_str().to_string(), i.title.to_string()))
        .collect();
    assert_eq!(
        documented, shipped,
        "docs/06-modding-sdk-spec.md §3.6 and `il_cli explain --list` differ"
    );
}
