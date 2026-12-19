//! `il_cli accept` (T4-050, Agent Interface Spec §10): the flagship passes
//! the quick checks; a scaffolded game passes them and writes the same
//! report twice; each of the five broken games under `tests/games/` fails on
//! exactly its check; a brief's minimums are held against the game's own;
//! and what is wrong with the invocation, the manifest or the content is
//! said as such.
//!
//! No test here draws a capture or plays an application script: `il_cli`
//! has no renderer, and the application these tests could start is not
//! built by `cargo test -p il_cli`. Every run leaves `captures` and
//! `app_scripts` out, which its report says (`partial`);
//! `crates/il_app/tests/accept.rs` runs the same games with the captures
//! drawn and the scripts played.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use serde_json::Value;

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/accept-report.schema.json");
const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A folder under `target/` for one test, relative to the workspace root
/// (the directory `il_cli` runs in), emptied.
fn scratch(name: &str) -> String {
    let rel = format!("target/il_cli_test/accept/{name}");
    let dir = root().join(&rel);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    rel
}

fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs")
}

/// Runs `args` with `--json`, requires the exit code and returns the
/// envelope, checked against its schema.
fn envelope(args: &[&str], exit: i32) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{line:?}\n{stdout}\n{stderr}"
    );
    let value: Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{line:?}: {e}\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "{line:?}: {problems:?}");
    value
}

/// `accept <game>` with the captures and the application scripts left
/// out, the report under `out`.
fn accept(game: &str, out: &str, more: &[&str], exit: i32) -> Value {
    let mut line = vec![
        "accept",
        game,
        "--skip",
        "captures",
        "--skip",
        "app_scripts",
        "--out",
        out,
    ];
    line.extend_from_slice(more);
    let e = envelope(&line, exit);
    if !e["data"].is_null() {
        let problems = il_data::schema::validate_free(REPORT_SCHEMA, &e["data"]);
        assert!(problems.is_empty(), "{line:?}: {problems:?}");
    }
    e
}

/// The ids of the rows with `status`.
/// The rows a game with no campaign has skipped, when the captures and the
/// scripts were left out: those two and the five of a campaign (T5-073).
fn skipped_without_a_campaign() -> Vec<&'static str> {
    let mut rows = vec!["captures", "app_scripts"];
    rows.extend(il_cli::accept::CAMPAIGN_CHECKS);
    rows
}

fn rows_with<'a>(e: &'a Value, status: &str) -> Vec<&'a str> {
    e["data"]["checks"]
        .as_array()
        .expect("a report has checks")
        .iter()
        .filter(|r| r["status"] == status)
        .map(|r| r["id"].as_str().unwrap())
        .collect()
}

fn row<'a>(e: &'a Value, id: &str) -> &'a Value {
    e["data"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

fn codes(e: &Value) -> Vec<&str> {
    e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// A scaffold of the game `broken` (namespace `bk`, which the corpus under
/// `tests/games/` is written for), made once and copied for each test.
fn scaffold_into(rel: &str) {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let rel = format!("{}/broken", scratch("base"));
        let out = il_cli(&["new", "game", "broken", "--namespace", "bk", "--out", &rel]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        root().join(rel)
    });
    copy_tree(base, &root().join(rel));
}

/// The flagship is the first game held to its manifest: `accept game
/// --quick` is what every push runs (the full run is the nightly's).
#[test]
fn the_flagship_passes_the_quick_checks() {
    let out = scratch("flagship");
    let e = accept("game", &out, &["--quick"], 0);
    let d = &e["data"];
    assert_eq!(d["id"], "rome");
    assert_eq!(d["game"], "game");
    assert_eq!(d["manifest"], "game/accept.json5");
    assert_eq!(d["passed"], true);
    assert_eq!(d["quick"], true);
    assert_eq!(d["partial"], true, "the captures were left out");
    assert_eq!(rows_with(&e, "fail"), Vec::<&str>::new());
    assert_eq!(rows_with(&e, "skipped"), vec!["captures", "app_scripts"]);
    assert!(codes(&e).is_empty());
    // The corpus is the flagship's scenarios and its band files, each run
    // for the quick 200 ticks, and each reconciled.
    let files = row(&e, "scenarios")["counts"].clone();
    assert!(files["scenarios"].as_u64() >= Some(7), "{files}");
    assert!(files["bands"].as_u64() >= Some(11), "{files}");
    let corpus = files["scenarios"].as_u64().unwrap() + files["bands"].as_u64().unwrap();
    assert_eq!(row(&e, "determinism")["counts"]["files"], corpus);
    assert_eq!(row(&e, "determinism")["counts"]["ticks"], corpus * 200);
    assert_eq!(row(&e, "result")["counts"]["files"], corpus);
    assert_eq!(row(&e, "strings")["counts"]["missing"], 0);
    assert_eq!(row(&e, "minimums")["counts"]["unmet"], 0);
    // Every row that ran names a file that exists, and the summary is there.
    for r in d["checks"].as_array().unwrap() {
        if r["status"] != "skipped" {
            let evidence = r["evidence"].as_str().unwrap_or_else(|| panic!("{r}"));
            assert!(root().join(evidence).is_file(), "{evidence}");
        }
    }
    let summary = std::fs::read_to_string(root().join(d["summary"].as_str().unwrap())).unwrap();
    assert!(summary.contains("# Acceptance of `rome`"), "{summary}");
    assert!(summary.contains("**Accepted.**"), "{summary}");
    assert!(summary.contains("quick run"), "{summary}");
}

/// T5-073: the flagship's campaign is held by the five campaign checks in
/// full. Its map is what its script makes; fifty turns of the engine alone
/// reproduce themselves through a restore and are refused no order; Rome's
/// march on Samnium is resolved by the formula, by a simulated battle and
/// by a battle fought in the play session, each with the turn after it;
/// and the campaign's bands hold.
#[test]
fn the_flagships_campaign_is_held_by_the_five_campaign_checks() {
    let out = scratch("flagship_campaign");
    let mut only = Vec::new();
    for id in il_cli::accept::CAMPAIGN_CHECKS {
        only.extend(["--only", id]);
    }
    let e = accept("game", &out, &only, 0);
    assert_eq!(rows_with(&e, "pass"), il_cli::accept::CAMPAIGN_CHECKS);
    assert_eq!(e["data"]["partial"], true);
    let detail = |id: &str| -> Value {
        let evidence = row(&e, id)["evidence"].as_str().expect("a detail file");
        serde_json::from_str(&std::fs::read_to_string(root().join(evidence)).unwrap()).unwrap()
    };

    let map = row(&e, "campaign_map");
    assert_eq!(map["counts"]["maps"], 1);
    assert_eq!(map["counts"]["scripts"], 1);
    assert_eq!(map["counts"]["stale"], 0);
    let made = &detail("campaign_map")["maps"][0];
    assert_eq!(made["map"], "rome:mediterranean");
    assert_eq!(made["script"], "game/maps_src/campaign/mediterranean.json5");
    assert_eq!(made["provinces"], 20);

    let twice = row(&e, "campaign_determinism");
    assert_eq!(twice["counts"]["turns"], 50);
    assert!(twice["note"].is_null(), "a full run: {twice}");
    let run = &detail("campaign_determinism")["campaigns"][0];
    assert_eq!(run["snapshot_at"], 25);
    assert_eq!(run["equal"], true);
    // The engine alone plays the same campaign in `campaign_ai`: the same
    // hash after the same fifty turns.
    let alone = &detail("campaign_ai")["campaigns"][0];
    assert_eq!(alone["hash"], run["hash"]);
    assert_eq!(alone["refused"], serde_json::json!([]));
    assert_eq!(row(&e, "campaign_ai")["counts"]["refused"], 0);

    let battle = row(&e, "campaign_battle");
    assert_eq!(battle["counts"]["ways"], 3);
    let fought = &detail("campaign_battle")["campaigns"][0];
    assert_eq!(fought["march"]["faction"], "rome:rome");
    assert_eq!(fought["march"]["to"], "samnium");
    let ways = fought["ways"].as_array().unwrap();
    let modes: Vec<&str> = ways.iter().map(|w| w["mode"].as_str().unwrap()).collect();
    assert_eq!(modes, ["Statistical", "Simulated", "Play"]);
    for way in ways {
        assert!(way.get("failed").is_none(), "{way}");
        assert!(way["winner"].is_u64(), "a battle has a winner here: {way}");
        // The battle was of turn 0; resolving it ends that turn, and one
        // more was played after it.
        assert_eq!(way["then"]["turn"], 2, "{way}");
    }
    assert!(ways[2]["ticks"].as_u64() > Some(100), "{}", ways[2]);

    let bands = row(&e, "campaign_bands");
    assert_eq!(bands["counts"]["files"], 1);
    assert_eq!(bands["counts"]["not_held"], 0);
    assert!(bands["counts"]["held"].as_u64() >= Some(6), "{bands}");
    let table = std::fs::read_to_string(root().join(&out).join("campaign_bands.txt")).unwrap();
    assert!(table.contains("campaign bands:"), "{table}");
}

/// A manifest that names a campaign the content does not have fails
/// `campaign_map`, which says what the content has; the four that play a
/// campaign have none to play and say where to look.
#[test]
fn a_campaign_the_content_does_not_have_fails_campaign_map_alone() {
    let dir = scratch("no_such_campaign");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let manifest = root().join(&game).join("accept.json5");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let at = text.rfind('}').expect("the manifest's closing brace");
    std::fs::write(
        &manifest,
        format!("{}  campaigns: [\"bk:nowhere\"],\n}}\n", &text[..at]),
    )
    .unwrap();
    let e = accept(&game, &format!("{dir}/report"), &["--quick"], 1);
    assert_eq!(rows_with(&e, "fail"), vec!["campaign_map"]);
    assert_eq!(codes(&e), vec!["content.unknown_reference"]);
    let said = row(&e, "campaign_map")["diagnostics"][0]["message"]
        .as_str()
        .unwrap();
    assert!(
        said.contains("bk:nowhere") && said.contains("has no campaign map"),
        "{said}"
    );
    for id in &il_cli::accept::CAMPAIGN_CHECKS[1..] {
        let r = row(&e, id);
        assert_eq!(r["status"], "skipped", "{id}");
        assert!(
            r["note"].as_str().unwrap().contains("see `campaign_map`"),
            "{r}"
        );
    }
}

/// A game as `new game` leaves it passes, and the report holds nothing
/// that changes from one run to the next.
#[test]
fn a_scaffold_passes_and_a_second_run_writes_the_same_report() {
    let dir = scratch("fresh");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let out = format!("{dir}/report");
    let e = accept(&game, &out, &["--quick"], 0);
    assert_eq!(e["data"]["id"], "broken");
    assert_eq!(rows_with(&e, "fail"), Vec::<&str>::new());
    assert_eq!(rows_with(&e, "skipped"), skipped_without_a_campaign());
    // A game that names no campaign is not asked for one: each of the
    // five rows says so.
    for id in il_cli::accept::CAMPAIGN_CHECKS {
        let note = row(&e, id)["note"].as_str().unwrap_or_default();
        assert!(note.contains("names no campaign"), "{id}: {note}");
    }
    let has = &row(&e, "minimums")["counts"];
    assert_eq!(has["has_factions"], 2);
    assert_eq!(has["has_units"], 6);
    assert_eq!(has["has_maps"], 1);
    assert_eq!(has["has_scenarios"], 1);
    assert_eq!(has["has_bands"], 1);
    assert_eq!(has["has_shots"], 2);
    let read = |name: &str| std::fs::read(root().join(&out).join(name)).unwrap();
    let first: Vec<Vec<u8>> = ["report.json", "report.md", "determinism.json"]
        .iter()
        .map(|n| read(n))
        .collect();
    accept(&game, &out, &["--quick"], 0);
    let second: Vec<Vec<u8>> = ["report.json", "report.md", "determinism.json"]
        .iter()
        .map(|n| read(n))
        .collect();
    assert_eq!(first, second);
}

/// A scaffold of the game `broken` with the campaign `new campaign` adds
/// (T5-074), which the corpus under `tests/games/campaigns/` is written
/// for; made once and copied for each test.
fn scaffold_with_a_campaign_into(rel: &str) {
    static BASE: OnceLock<PathBuf> = OnceLock::new();
    let base = BASE.get_or_init(|| {
        let rel = format!("{}/broken", scratch("campaign_base"));
        for line in [
            vec!["new", "game", "broken", "--namespace", "bk", "--out", &rel],
            vec!["new", "campaign", &rel],
        ] {
            let out = il_cli(&line);
            assert!(
                out.status.success(),
                "{line:?}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        root().join(rel)
    });
    copy_tree(base, &root().join(rel));
}

/// T4-050's corpus: each folder of `tests/games/` laid over a scaffold
/// fails the one check it was broken for, with that check's code, and every
/// other check that ran passes. T5-073's: each folder of
/// `tests/games/campaigns/` laid over a scaffold with a campaign, the same.
#[test]
fn each_broken_game_fails_on_exactly_its_check() {
    // (folder, the check, the code, run in full)
    let corpus = [
        (
            "missing_locale_key",
            "strings",
            "check.missing_string",
            false,
        ),
        ("failing_band", "bands", "check.band_not_held", true),
        ("unknown_map", "scenarios", "setup.unknown_content", false),
        ("failing_lint", "assets", "asset.low_contrast", false),
        ("too_few_units", "minimums", "check.minimum_unmet", false),
        (
            "campaigns/stale_map",
            "campaign_map",
            "check.campaign_map_stale",
            false,
        ),
        (
            "campaigns/no_battle",
            "campaign_battle",
            "check.campaign_no_battle",
            false,
        ),
        (
            "campaigns/failing_band",
            "campaign_bands",
            "check.band_not_held",
            true,
        ),
        (
            "campaigns/too_few_provinces",
            "minimums",
            "check.minimum_unmet",
            false,
        ),
    ];
    let listed: Vec<String> = std::fs::read_dir(root().join("tests/games"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        // `warnings/` holds the games `il_cli validate` warns of (T5-084,
        // `tests/scenario_lint.rs`); acceptance refuses none of them for it.
        // `campaign/` holds campaign map scripts, one for each diagnostic
        // of `il_cli campaign map check` (T5-013, `tests/campaign_map.rs`).
        .filter(|name| name != "warnings" && name != "campaign")
        // `campaigns/` holds the broken campaigns, a folder each.
        .flat_map(|name| {
            if name != "campaigns" {
                return vec![name];
            }
            std::fs::read_dir(root().join("tests/games/campaigns"))
                .unwrap()
                .map(|e| e.unwrap().path())
                .filter(|p| p.is_dir())
                .map(|p| format!("campaigns/{}", p.file_name().unwrap().to_string_lossy()))
                .collect()
        })
        .collect();
    assert_eq!(listed.len(), corpus.len(), "{listed:?}");
    for (name, check, code, full) in corpus {
        assert!(listed.iter().any(|l| l == name), "{name}");
        let with_a_campaign = name.starts_with("campaigns/");
        let dir = scratch(&name.replace('/', "_"));
        let game = format!("{dir}/broken");
        if with_a_campaign {
            scaffold_with_a_campaign_into(&game);
        } else {
            scaffold_into(&game);
        }
        copy_tree(&root().join("tests/games").join(name), &root().join(&game));
        let more: &[&str] = if full { &[] } else { &["--quick"] };
        let e = accept(&game, &format!("{dir}/report"), more, 1);
        assert_eq!(e["data"]["passed"], false, "{name}");
        assert_eq!(rows_with(&e, "fail"), vec![check], "{name}");
        // A game with a campaign has its five rows run.
        let skipped = if with_a_campaign {
            vec!["captures", "app_scripts"]
        } else {
            skipped_without_a_campaign()
        };
        assert_eq!(rows_with(&e, "skipped"), skipped, "{name}");
        assert!(codes(&e).contains(&code), "{name}: {:?}", codes(&e));
        let failed = row(&e, check);
        assert!(
            failed["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["code"] == code && d["file"].is_string()),
            "{name}: {failed}"
        );
        let summary = std::fs::read_to_string(root().join(&dir).join("report/report.md")).unwrap();
        assert!(summary.contains("**Not accepted.**"), "{name}: {summary}");
        assert!(summary.contains(code), "{name}: {summary}");
    }
}

/// A brief ships minimums; the game's own manifest must ask for at least
/// as much, so that meeting its own means meeting the brief's.
#[test]
fn a_brief_holds_the_games_manifest_to_its_minimums() {
    let dir = scratch("brief");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let out = format!("{dir}/report");
    let brief = |name: &str, text: &str| {
        let rel = format!("{dir}/{name}");
        std::fs::write(root().join(&rel), text).unwrap();
        rel
    };
    // What the scaffold already holds itself to.
    let met = brief("met.json5", "{ minimums: { factions: 2, units: 6 } }\n");
    let e = accept(&game, &out, &["--quick", "--brief-manifest", &met], 0);
    assert_eq!(row(&e, "brief")["status"], "pass");
    assert_eq!(e["data"]["brief"], met.as_str());
    // More units than the game's manifest asks for, a minimum it does not
    // name at all, and an effect of an ability and of a building that it
    // does not ask for.
    let unmet = brief(
        "unmet.json5",
        "{ minimums: { factions: 2, units: 8, abilities: 1, ability_effects: [\"morale\"], building_effects: [\"growth\"] } }\n",
    );
    let e = accept(&game, &out, &["--quick", "--brief-manifest", &unmet], 1);
    assert_eq!(rows_with(&e, "fail"), vec!["brief"]);
    assert_eq!(codes(&e), vec!["check.brief_unmet"; 4]);
    assert_eq!(row(&e, "brief")["counts"]["unmet"], 4);
    // Without a brief there is no such row.
    let e = accept(&game, &out, &["--quick"], 0);
    assert_eq!(e["data"]["checks"].as_array().unwrap().len(), 15);
    assert!(e["data"]["brief"].is_null());
    assert_eq!(e["data"]["briefs"], serde_json::json!([]));
    // A game with two briefs is held to both, and a row says which one it
    // does not reach.
    let e = accept(
        &game,
        &out,
        &[
            "--quick",
            "--brief-manifest",
            &met,
            "--brief-manifest",
            &unmet,
        ],
        1,
    );
    assert_eq!(e["data"]["brief"], met.as_str());
    assert_eq!(
        e["data"]["briefs"],
        serde_json::json!([met.as_str(), unmet.as_str()])
    );
    assert_eq!(rows_with(&e, "fail"), vec!["brief"]);
    assert_eq!(row(&e, "brief")["counts"]["asked"], 7);
    assert_eq!(row(&e, "brief")["counts"]["unmet"], 4);
    let said = row(&e, "brief")["diagnostics"][0]["message"]
        .as_str()
        .unwrap();
    assert!(said.contains("unmet.json5"), "{said}");
    // T5-075: a brief the game's own manifest names (`briefs`, a path from
    // the game folder) is held with no flag, and once when the flag names
    // it as well.
    let manifest = root().join(&game).join("accept.json5");
    let before = std::fs::read_to_string(&manifest).unwrap();
    let at = before.rfind('}').expect("the manifest is an object");
    std::fs::write(
        &manifest,
        format!("{}  briefs: [\"../unmet.json5\"],\n}}\n", &before[..at]),
    )
    .unwrap();
    for flags in [
        vec!["--quick"],
        vec!["--quick", "--brief-manifest", unmet.as_str()],
    ] {
        let e = accept(&game, &out, &flags, 1);
        assert_eq!(rows_with(&e, "fail"), vec!["brief"], "{flags:?}");
        assert_eq!(row(&e, "brief")["counts"]["asked"], 5, "{flags:?}");
        assert_eq!(e["data"]["briefs"].as_array().map(Vec::len), Some(1));
        let held = e["data"]["briefs"][0].as_str().unwrap();
        assert!(held.ends_with("brief/unmet.json5"), "{held}");
    }
}

/// T5-075: a building effect a manifest asks for is one a building of the
/// game has. This is how a brief holds a game to an effect the engine has
/// yet to gain: no content can name the kind until the engine knows it.
#[test]
fn a_building_effect_asked_for_is_one_a_building_has() {
    let dir = scratch("building_effects");
    let game = format!("{dir}/broken");
    scaffold_with_a_campaign_into(&game);
    let out = format!("{dir}/report");
    let manifest = root().join(&game).join("accept.json5");
    // The scaffold's farms give growth; nothing of it adds to a garrison.
    std::fs::write(
        &manifest,
        "{ campaigns: [\"bk:land\"], minimums: { building_effects: [\"growth\", \"garrison\"] } }\n",
    )
    .unwrap();
    let e = accept(&game, &out, &["--only", "minimums"], 1);
    assert_eq!(rows_with(&e, "fail"), vec!["minimums"]);
    assert_eq!(codes(&e), vec!["check.minimum_unmet"]);
    let minimums = row(&e, "minimums");
    let said = minimums["diagnostics"][0]["message"].as_str().unwrap();
    assert!(said.contains("`garrison`"), "{said}");
    assert_eq!(minimums["counts"]["asked"], 2);
    let evidence = minimums["evidence"].as_str().expect("a detail file");
    let detail: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join(evidence)).unwrap()).unwrap();
    assert_eq!(
        detail["building_effects"],
        serde_json::json!([
            { "effect": "growth", "buildings": ["bk:farm_1", "bk:farm_2"] },
            { "effect": "garrison", "buildings": [] },
        ])
    );
    std::fs::write(
        &manifest,
        "{ campaigns: [\"bk:land\"], minimums: { building_effects: [\"growth\"] } }\n",
    )
    .unwrap();
    let e = accept(&game, &out, &["--only", "minimums"], 0);
    assert_eq!(row(&e, "minimums")["status"], "pass");
}

/// Content that does not load fails `validate`, and the checks that need
/// the content say that they did not run instead of failing beside it.
#[test]
fn content_that_does_not_load_fails_validate_alone() {
    let dir = scratch("unloadable");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let unit = root().join(&game).join("content/units/north_archer.json5");
    let text = std::fs::read_to_string(&unit).unwrap();
    std::fs::write(
        &unit,
        text.replace("category: \"ranged\"", "category: \"archery\""),
    )
    .unwrap();
    let e = accept(&game, &format!("{dir}/report"), &["--quick"], 1);
    assert_eq!(rows_with(&e, "fail"), vec!["validate"]);
    assert_eq!(
        rows_with(&e, "skipped"),
        vec![
            "assets",
            "scenarios",
            "determinism",
            "bands",
            "result",
            "strings",
            "captures",
            "app_scripts",
            "campaign_map",
            "campaign_determinism",
            "campaign_ai",
            "campaign_battle",
            "campaign_bands",
            "minimums"
        ]
    );
    assert!(e["data"]["content_hash"].is_null());
    let d = &row(&e, "validate")["diagnostics"][0];
    assert_eq!(d["severity"], "error");
    assert!(
        d["file"]
            .as_str()
            .unwrap()
            .ends_with("content/units/north_archer.json5"),
        "{d}"
    );
    assert!(
        row(&e, "strings")["note"]
            .as_str()
            .unwrap()
            .contains("validate")
    );
}

/// `--only` and `--skip` choose among the checks for work between edits;
/// what was left out is said, and such a report accepts nothing.
#[test]
fn only_runs_the_checks_named_and_marks_the_report_partial() {
    let dir = scratch("only");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let out = format!("{dir}/report");
    let e = envelope(
        &[
            "accept", &game, "--only", "strings", "--only", "minimums", "--out", &out,
        ],
        0,
    );
    assert_eq!(rows_with(&e, "pass"), vec!["strings", "minimums"]);
    assert_eq!(e["data"]["partial"], true);
    assert_eq!(e["data"]["quick"], false);
    let text =
        String::from_utf8(il_cli(&["accept", &game, "--only", "strings", "--out", &out]).stdout)
            .unwrap();
    assert!(text.contains("a partial run accepts nothing"), "{text}");
    // `determinism` alone still finds its files.
    let e = envelope(
        &[
            "accept",
            &game,
            "--quick",
            "--only",
            "determinism",
            "--out",
            &out,
        ],
        0,
    );
    assert_eq!(row(&e, "determinism")["counts"]["files"], 2);
}

/// Exit code 2 is the invocation's: a folder with no manifest, a check that
/// does not exist. A manifest the schema refuses is the game's fault (1).
#[test]
fn a_missing_manifest_and_a_bad_check_are_the_lines_fault() {
    let dir = scratch("line");
    let game = format!("{dir}/broken");
    scaffold_into(&game);
    let out = format!("{dir}/report");
    let e = envelope(&["accept", &game, "--only", "string", "--out", &out], 2);
    assert_eq!(codes(&e), vec!["cli.bad_argument"]);
    assert!(
        e["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("did you mean strings?")
    );
    let e = envelope(&["accept", &format!("{dir}/nowhere"), "--out", &out], 2);
    assert_eq!(codes(&e), vec!["cli.not_found"]);
    let e = envelope(&["accept", &game, "--adapter", "fast", "--out", &out], 2);
    assert_eq!(codes(&e), vec!["cli.bad_argument"]);

    let manifest = root().join(&game).join("accept.json5");
    std::fs::write(&manifest, "{ minimums: { soldiers: 100 } }\n").unwrap();
    let e = envelope(&["accept", &game, "--out", &out], 1);
    assert_eq!(codes(&e), vec!["schema.invalid_value"]);
    assert!(
        e["diagnostics"][0]["file"]
            .as_str()
            .unwrap()
            .ends_with("broken/accept.json5")
    );
    std::fs::remove_file(&manifest).unwrap();
    let e = envelope(&["accept", &game, "--out", &out], 2);
    assert_eq!(codes(&e), vec!["cli.not_found"]);
    assert!(
        e["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("accept.json5")
    );
    // Nothing was written for a command that did not run.
    assert!(!root().join(&out).join("report.json").exists());
}
