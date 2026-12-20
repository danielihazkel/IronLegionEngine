//! `il_cli new campaign` (T5-074): a campaign added to a freshly scaffolded
//! game validates with warnings denied, passes the quick acceptance with
//! the five campaign checks run, and plays its own session with no edit;
//! the command overwrites nothing, a second run is refused, and where a
//! file of the game has another shape than a scaffold's the command says
//! what to write by hand (Agent Interface Spec §4). The full acceptance of
//! such a game, captures and application scripts included, is
//! `crates/il_app/tests/accept.rs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A fresh folder under `target/` for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/newcampaign").join(name);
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

/// Runs `args` with `--json`, requires the exit code and returns the
/// envelope, which fits the output schema.
fn envelope(args: &[&str], exit: i32) -> serde_json::Value {
    let mut line = args.to_vec();
    line.push("--json");
    let stdout = run(&line, exit);
    let value: serde_json::Value =
        serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{line:?}: {e}\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "{line:?}: {problems:?}");
    value
}

/// A game as `new game` leaves it, id `demo`, namespace `dm`.
fn scaffold(dir: &Path) -> String {
    let game = dir.join("demo");
    let path = game.to_str().unwrap().to_string();
    run(
        &["new", "game", "demo", "--namespace", "dm", "--out", &path],
        0,
    );
    path
}

/// Every file under `dir`: path relative to it, with forward slashes, and bytes.
fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, into: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).expect("a readable folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(base, &path, into);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .expect("under the base")
                    .to_string_lossy()
                    .replace('\\', "/");
                into.insert(rel, std::fs::read(&path).expect("a readable file"));
            }
        }
    }
    let mut all = BTreeMap::new();
    walk(dir, dir, &mut all);
    all
}

fn codes(e: &serde_json::Value) -> Vec<&str> {
    e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

/// The Done when, less the captures and the application scripts (which
/// need the application): `new campaign` on a fresh `new game`, and the
/// game is valid, quick-accepted with its campaign rows run, and plays.
#[test]
fn a_campaign_added_to_a_scaffold_stands_with_no_edit() {
    let dir = scratch("fresh");
    let game = scaffold(&dir);
    let before = tree(Path::new(&game));
    let made = envelope(&["new", "campaign", &game], 0);
    let d = &made["data"];
    assert_eq!(d["campaign"], "dm:land");
    assert_eq!(d["factions"], serde_json::json!(["dm:north", "dm:south"]));
    assert_eq!(d["rebels"], "dm:free_towns");
    assert_eq!(d["todo"], serde_json::json!([]));
    assert_eq!(d["map_built"], true);
    let paths = |list: &str| -> Vec<String> {
        d[list]
            .as_array()
            .expect("a list")
            .iter()
            .map(|f| {
                assert!(f["bytes"].as_u64() > Some(0), "{f}");
                let path = f["path"].as_str().unwrap().replace('\\', "/");
                path.rsplit_once("/demo/")
                    .expect("under the game")
                    .1
                    .to_string()
            })
            .collect()
    };
    let (written, changed) = (paths("written"), paths("changed"));
    // What Agent Interface Spec §4 lists is there, each file new.
    for path in [
        "content/rules/campaign.json5",
        "content/rules/diplomacy.json5",
        "content/rules/weather.json5",
        "content/ai/actions/campaign_default.json5",
        "content/ai/profiles/north_campaign.json5",
        "content/ai/profiles/south_campaign.json5",
        "content/factions/free_towns.json5",
        "content/units/town_militia.json5",
        "content/units/town_captain.json5",
        "content/sprites/town_militia.json5",
        "assets/sprites/town_captain.png",
        "content/technologies/north.json5",
        "content/technologies/south.json5",
        "content/buildings/farm.json5",
        "content/buildings/market.json5",
        "content/music/score.json5",
        "assets_src/music/theme.json5",
        "assets/music/theme.wav",
        "maps_src/campaign/land.json5",
        "maps_src/campaign/made.json",
        "content/campaign/land.json5",
        "campaign_bands/first_years.json5",
        "playtests/first_campaign.jsonl",
        "app_scripts/first_campaign.json5",
    ] {
        assert!(written.iter().any(|w| w == path), "not written: {path}");
        assert!(!before.contains_key(path), "{path} was there before");
    }
    // Four kinds of file the game had are changed, and no other.
    assert_eq!(
        changed,
        [
            "content/factions/north.json5",
            "content/factions/south.json5",
            "locale/en.json5",
            "accept.json5",
            "shots.json5",
        ]
    );
    let after = tree(Path::new(&game));
    for (path, bytes) in &before {
        // The generators' records list what they made, the new files too.
        if changed.iter().any(|c| c == path) || path.ends_with("made.json") {
            continue;
        }
        assert_eq!(after.get(path), Some(bytes), "{path} was changed");
    }
    for (path, bytes) in &after {
        let text = String::from_utf8_lossy(bytes);
        if !path.starts_with("assets/") {
            assert!(!text.contains("{{"), "{path} keeps a placeholder");
        }
    }
    let faction = String::from_utf8_lossy(&after["content/factions/north.json5"]).into_owned();
    assert!(
        faction.contains("ai_profile: \"dm:north_campaign_ai\""),
        "{faction}"
    );
    let manifest = String::from_utf8_lossy(&after["accept.json5"]).into_owned();
    assert!(manifest.contains("campaigns: [\"dm:land\"]"), "{manifest}");
    assert!(manifest.contains("provinces: 6"), "{manifest}");

    // Valid with warnings denied, and its sheets and its music pass the lints.
    let valid = envelope(&["validate", &game, "--deny-warnings"], 0);
    assert!(codes(&valid).is_empty(), "{valid}");
    let lint = envelope(&["assets", "lint", &game], 0);
    assert!(codes(&lint).is_empty(), "{lint}");
    assert_eq!(lint["data"]["waived"], 0);

    // The quick acceptance: the campaign's five rows run and pass.
    let out = dir.join("report");
    let accepted = envelope(
        &[
            "accept",
            &game,
            "--quick",
            "--skip",
            "captures",
            "--skip",
            "app_scripts",
            "--out",
            out.to_str().unwrap(),
        ],
        0,
    );
    let rows = accepted["data"]["checks"].as_array().unwrap();
    for id in il_cli::accept::CAMPAIGN_CHECKS {
        let row = rows.iter().find(|r| r["id"] == id).expect("a row");
        assert_eq!(row["status"], "pass", "{row}");
    }
    let minimums = rows.iter().find(|r| r["id"] == "minimums").unwrap();
    assert_eq!(minimums["counts"]["asked"], 11);
    assert_eq!(minimums["counts"]["has_provinces"], 6);
    assert_eq!(minimums["counts"]["has_factions"], 3);

    // The play session the command wrote: a turn stopped by a battle,
    // resolved two ways from one snapshot.
    let log = dir.join("play.jsonl");
    run(
        &[
            "play",
            "--content-root",
            &game,
            "--script",
            Path::new(&game)
                .join("playtests")
                .join("first_campaign.jsonl")
                .to_str()
                .unwrap(),
            "--out",
            log.to_str().unwrap(),
        ],
        0,
    );
    let answers: Vec<serde_json::Value> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(answers.len(), 12);
    for answer in &answers {
        assert_eq!(answer["ok"], true, "{answer}");
    }
    assert_eq!(answers[3]["waiting"]["for"], "battle");
    assert!(answers[5]["result"]["winner"].is_u64(), "{}", answers[5]);

    // A second run overwrites nothing and says so.
    let again = envelope(&["new", "campaign", &game], 2);
    assert_eq!(codes(&again), ["cli.target_exists"]);
    assert_eq!(tree(Path::new(&game)), after);
}

/// Who plays: the game's two factions, or the two named; anything else is
/// the line's fault and writes nothing.
#[test]
fn the_powers_are_the_games_two_factions_or_the_two_named() {
    let dir = scratch("powers");
    let game = scaffold(&dir);
    let before = tree(Path::new(&game));
    for (factions, said) in [
        ("north", "takes two factions"),
        ("north,north", "takes two factions"),
        ("north,east", "`east` is no faction of the game"),
    ] {
        let e = envelope(&["new", "campaign", &game, "--factions", factions], 2);
        assert_eq!(codes(&e), ["cli.bad_argument"], "{factions}");
        let message = e["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains(said), "{factions}: {message}");
        assert!(message.contains("dm:north, dm:south"), "{message}");
    }
    assert_eq!(tree(Path::new(&game)), before, "a refusal wrote something");
    // No game there, and a folder that is none.
    let e = envelope(
        &["new", "campaign", dir.join("nowhere").to_str().unwrap()],
        2,
    );
    assert_eq!(codes(&e), ["cli.not_found"]);
    let e = envelope(&["new", "campaign", dir.to_str().unwrap()], 2);
    assert!(
        e["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("is no game folder"),
        "{e}"
    );
    // Named the other way round, the second is the first power: its army
    // is the capture's and the application script's.
    let made = envelope(
        &["new", "campaign", &game, "--factions", "dm:south,north"],
        0,
    );
    assert_eq!(
        made["data"]["factions"],
        serde_json::json!(["dm:south", "dm:north"])
    );
    let shots = std::fs::read_to_string(Path::new(&game).join("shots.json5")).unwrap();
    assert!(shots.contains("faction: \"dm:south\""), "{shots}");
    envelope(&["validate", &game, "--deny-warnings"], 0);
}

/// A game whose files are not a scaffold's: the command writes what it can
/// and names, for each file it could not change, what to write by hand. A
/// game with no battle map a province could be fought on is refused whole.
#[test]
fn a_file_of_another_shape_is_left_with_what_to_write() {
    let dir = scratch("shapes");
    let game = scaffold(&dir);
    let at = |path: &str| Path::new(&game).join(path);
    // The manifest's minimums over several lines, the capture list on one,
    // a faction whose profile line the command cannot find.
    let manifest = std::fs::read_to_string(at("accept.json5")).unwrap();
    let spread = manifest.replace("minimums: { ", "minimums: {\n    ");
    assert_ne!(spread, manifest);
    std::fs::write(at("accept.json5"), spread).unwrap();
    std::fs::write(
        at("shots.json5"),
        "{ size: [1280, 800], shots: [{ name: \"field\", scenario: \"scenarios/first_battle.json5\", tick: 200, camera: { fit: \"map\" } }] }\n",
    )
    .unwrap();
    let north = std::fs::read_to_string(at("content/factions/north.json5")).unwrap();
    std::fs::write(
        at("content/factions/north.json5"),
        north.replace(
            "  ai_profile: \"dm:default_ai\",",
            "  ai_profile:\n    \"dm:default_ai\",",
        ),
    )
    .unwrap();
    // With the faction left as it was the content does not load yet, so
    // the map is not built: exit code 1, and the reason with the rest.
    let made = envelope(&["new", "campaign", &game], 1);
    assert_eq!(made["data"]["map_built"], false);
    assert!(!at("content/campaign/land.json5").exists());
    assert!(codes(&made).contains(&"campaign.no_ai"), "{made}");
    let todo: Vec<&str> = made["data"]["todo"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    assert_eq!(todo.len(), 3, "{todo:?}");
    assert!(
        todo[0].contains("north.json5") && todo[0].contains("dm:north_campaign_ai"),
        "{}",
        todo[0]
    );
    assert!(
        todo[1].contains("accept.json5") && todo[1].contains("provinces: 6"),
        "{}",
        todo[1]
    );
    assert!(
        todo[2].contains("shots.json5") && todo[2].contains("campaign: \"dm:land\""),
        "{}",
        todo[2]
    );
    // What the first line asks for, done by hand, and the command the
    // text names: the game stands.
    std::fs::write(
        at("content/factions/north.json5"),
        north.replace("\"dm:default_ai\"", "\"dm:north_campaign_ai\""),
    )
    .unwrap();
    let script = at("maps_src/campaign/land.json5");
    run(
        &[
            "campaign",
            "map",
            "apply",
            script.to_str().unwrap(),
            "--out",
            &game,
            "--content-root",
            &game,
        ],
        0,
    );
    let valid = envelope(&["validate", &game, "--deny-warnings"], 0);
    assert!(codes(&valid).is_empty(), "{valid}");

    // No reinforcement edge, no province: refused before anything is written.
    let bare = scaffold(&scratch("no_edges"));
    let script = Path::new(&bare).join("maps_src/first_field.json5");
    let text = std::fs::read_to_string(&script).unwrap();
    let closed = text.replace(
        "    { op: \"meta\", tags: [\"hills\", \"forest\"] },",
        "    { op: \"meta\", tags: [\"hills\", \"forest\"] },\n    { op: \"edge\", side: 1, edge: \"north\", on: false },",
    );
    assert_ne!(closed, text);
    std::fs::write(&script, closed).unwrap();
    run(
        &[
            "map",
            "apply",
            script.to_str().unwrap(),
            "--out",
            &bare,
            "--content-root",
            &bare,
        ],
        0,
    );
    let before = tree(Path::new(&bare));
    let refused = envelope(&["new", "campaign", &bare], 2);
    let message = refused["diagnostics"][0]["message"].as_str().unwrap();
    assert!(
        message.contains("dm:first_field has no reinforcement edge for side 1"),
        "{message}"
    );
    assert_eq!(tree(Path::new(&bare)), before);
}

/// T5-075, found by the campaign rehearsal: a tag taken off a battle map
/// leaves the built campaign map naming a terrain no map carries, and the
/// content then does not load. The two tools that make the maps anew must
/// still run: they load the content without the built campaign maps that
/// fail, say which one is stale, and the campaign map's own script makes
/// it anew.
#[test]
fn a_built_campaign_map_gone_stale_does_not_stop_the_map_tools() {
    let dir = scratch("stale_terrain");
    let game = scaffold(&dir);
    run(&["new", "campaign", &game], 0);
    let at = |rel: &str| Path::new(&game).join(rel);
    let edit = |rel: &str, from: &str, to: &str| {
        let text = std::fs::read_to_string(at(rel)).unwrap();
        assert!(text.contains(from), "{rel} has no `{from}`");
        std::fs::write(at(rel), text.replace(from, to)).unwrap();
    };
    let battle = at("maps_src/first_field.json5");
    let campaign = at("maps_src/campaign/land.json5");
    let (battle, campaign) = (battle.to_str().unwrap(), campaign.to_str().unwrap());

    // The battle map loses its `forest` tag.
    edit(
        "maps_src/first_field.json5",
        "tags: [\"hills\", \"forest\"]",
        "tags: [\"hills\"]",
    );
    let said = run(
        &[
            "map",
            "apply",
            battle,
            "--out",
            &game,
            "--content-root",
            &game,
        ],
        0,
    );
    // Nothing broke yet: the built campaign map loaded beside the old map.
    assert!(!said.contains("no longer loads"), "{said}");
    // Now it does not, and `validate` says why.
    let e = envelope(&["validate", &game], 1);
    assert!(codes(&e).contains(&"campaign.no_battle_map"), "{e}");

    // The battle map tool still runs, and names the stale map and the line
    // that makes it anew.
    let said = run(
        &[
            "map",
            "apply",
            battle,
            "--out",
            &game,
            "--content-root",
            &game,
        ],
        0,
    );
    assert!(
        said.contains("content/campaign/land.json5 no longer loads")
            && said.contains("il_cli campaign map apply")
            && said.contains("maps_src/campaign/land.json5"),
        "{said}"
    );
    // The built map was put back where it was, as it was.
    assert!(at("content/campaign/land.json5").is_file());
    assert!(!at("content/campaign/land.json5.stale").exists());

    // The campaign map's script still names the forest: its own diagnostic,
    // not the content's, and nothing written.
    let e = envelope(
        &[
            "campaign",
            "map",
            "apply",
            campaign,
            "--out",
            &game,
            "--content-root",
            &game,
        ],
        1,
    );
    assert_eq!(codes(&e), vec!["campaign.no_battle_map"; 3], "{e}");
    // With the script's terrains on the map that is left, it builds, says
    // nothing of a stale map (it wrote that one), and the game loads.
    edit(
        "maps_src/campaign/land.json5",
        "terrain: \"forest\"",
        "terrain: \"hills\"",
    );
    let said = run(
        &[
            "campaign",
            "map",
            "apply",
            campaign,
            "--out",
            &game,
            "--content-root",
            &game,
        ],
        0,
    );
    assert!(!said.contains("no longer loads"), "{said}");
    run(&["validate", &game, "--deny-warnings"], 0);
}

/// The lists the command writes from are the folder `templates/campaign/`.
#[test]
fn the_template_lists_are_the_templates_folder() {
    use il_cli::newcampaign::{EDITS, FACTION, FLAGSHIP, TEMPLATES};
    let on_disk: Vec<String> = tree(&root().join("templates/campaign"))
        .into_keys()
        .collect();
    let mut listed: Vec<String> = TEMPLATES
        .iter()
        .map(|(path, _)| (*path).to_string())
        .chain(FACTION.iter().map(|(path, _, _)| (*path).to_string()))
        .chain(EDITS.iter().map(|(path, _, _)| (*path).to_string()))
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk, "the lists and templates/campaign/ differ");
    // What is taken from the flagship is there, and is nothing `new game`
    // already gave the game.
    for (path, _) in FLAGSHIP {
        assert!(root().join("game").join(path).is_file(), "{path}");
        assert!(
            !il_cli::newgame::FLAGSHIP.iter().any(|(p, _)| p == path),
            "{path} is a scaffold's already"
        );
    }
}
