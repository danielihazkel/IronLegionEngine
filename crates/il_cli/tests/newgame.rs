//! `il_cli new game` (T4-012): a scaffolded game, with no edit, validates
//! with warnings denied, passes the asset lints, fights the same battle at
//! one thread and at eight, and holds its band; a second scaffold is the same
//! bytes; and every `il_cli` subcommand that reads a game reads this one
//! through `--content-root` (Agent Interface Spec §4).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::json;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A fresh folder under `target/` for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/newgame").join(name);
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
fn envelope(args: &[&str], exit: i32) -> serde_json::Value {
    let mut line = args.to_vec();
    line.push("--json");
    let stdout = run(&line, exit);
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{line:?}: {e}\n{stdout}"))
}

/// Scaffolds game `id` under namespace `ns` into `dir` (which must not exist).
fn scaffold(dir: &Path, id: &str, ns: &str) -> serde_json::Value {
    envelope(
        &[
            "new",
            "game",
            id,
            "--namespace",
            ns,
            "--out",
            dir.to_str().unwrap(),
        ],
        0,
    )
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

#[test]
fn a_scaffold_validates_fights_and_holds_its_band_with_no_edit() {
    let dir = scratch("proof").join("proof");
    let game = dir.to_str().unwrap();
    let made = scaffold(&dir, "proof", "pf");
    assert_eq!(made["data"]["id"], "proof");
    assert_eq!(made["data"]["namespace"], "pf");
    let written = made["data"]["written"].as_array().expect("a list");
    for file in written {
        let path = file["path"].as_str().unwrap();
        assert!(
            root().join(path).is_file() || Path::new(path).is_file(),
            "{path}"
        );
        assert!(file["bytes"].as_u64().unwrap() > 0, "{path} is empty");
    }
    // What Agent Interface Spec §4 lists is there.
    for path in [
        "mod.json5",
        "accept.json5",
        "shots.json5",
        "BRIEF.md",
        "BUILD_REPORT.md",
        "CLAUDE.md",
        "locale/en.json5",
        "content/rules/combat.json5",
        "content/zones/terrain.json5",
        "content/factions/north.json5",
        "content/factions/south.json5",
        "content/units/north_spearman.json5",
        "content/units/south_archer.json5",
        "content/sprites/north_spearman.json5",
        "content/sprites/blocks.json5",
        "content/maps/first_field.json5",
        "assets/maps/first_field.hgt",
        "assets/sprites/north_spearman.png",
        "assets/sprites/north_spearman.mask.png",
        "assets/sprites/icons/south_captain.png",
        "assets/sounds/clash_1.wav",
        "assets_src/sprites/south_spearman.json5",
        "assets_src/sounds/clash.json5",
        "maps_src/first_field.json5",
        "scenarios/first_battle.json5",
        "scenarios/bands/spearmen_break_archers.json5",
        "playtests/first_session.jsonl",
    ] {
        assert!(dir.join(path).is_file(), "the scaffold lacks {path}");
    }

    // Valid with warnings denied, and what it holds.
    let valid = envelope(&["validate", game, "--deny-warnings", "--verbose"], 0);
    assert_eq!(valid["diagnostics"].as_array().map(Vec::len), Some(0));
    let text = run(&["validate", game, "--deny-warnings", "--verbose"], 0);
    assert!(
        text.contains("0 errors, 0 warnings in 1 mod (order: proof)"),
        "{text}"
    );
    assert!(text.contains("units 6 "), "{text}");
    assert!(text.contains("factions 2 "), "{text}");
    assert!(text.contains("maps 1 "), "{text}");

    // Its sheets and samples pass every lint, nothing waived.
    let lint = envelope(&["assets", "lint", game], 0);
    assert_eq!(
        lint["diagnostics"].as_array().map(Vec::len),
        Some(0),
        "{lint}"
    );
    assert_eq!(lint["data"]["errors"], 0);
    assert_eq!(lint["data"]["waived"], 0);

    // The scenario: twice at one thread and once at eight, equal hashes.
    let scenario = dir.join("scenarios/first_battle.json5");
    let scenario = scenario.to_str().unwrap();
    let hashes = |threads: &str| {
        run(
            &[
                "run",
                scenario,
                "--content-root",
                game,
                "--ticks",
                "800",
                "--hash-every",
                "100",
                "--threads",
                threads,
            ],
            0,
        )
    };
    let one = hashes("1");
    assert_eq!(one.lines().count(), 8, "{one}");
    assert_eq!(one, hashes("1"), "two runs at one thread");
    assert_eq!(one, hashes("8"), "one thread against eight");

    // Its band holds; the folder is found from the content root alone.
    let bands = envelope(
        &[
            "bands",
            "--content-root",
            game,
            "--seeds",
            "12",
            "--jobs",
            "4",
        ],
        0,
    );
    assert_eq!(bands["data"]["failed"], 0, "{bands}");
    assert_eq!(bands["data"]["passed"], 1, "{bands}");
}

#[test]
fn a_second_scaffold_is_the_same_bytes() {
    let base = scratch("twice");
    let (a, b) = (base.join("a/same"), base.join("b/same"));
    scaffold(&a, "same", "same");
    scaffold(&b, "same", "same");
    let (left, right) = (tree(&a), tree(&b));
    assert_eq!(
        left.keys().collect::<Vec<_>>(),
        right.keys().collect::<Vec<_>>()
    );
    for (path, bytes) in &left {
        assert!(
            bytes == &right[path],
            "{path} differs between two scaffolds"
        );
        // Text files are written with line feeds on every system.
        if path.ends_with(".json5") || path.ends_with(".md") {
            assert!(!bytes.contains(&b'\r'), "{path} has a carriage return");
        }
    }
    assert!(left.len() > 100, "{} files", left.len());
}

#[test]
fn an_existing_folder_and_a_bad_id_are_refused() {
    let base = scratch("refused");
    let taken = base.join("taken");
    std::fs::create_dir_all(&taken).unwrap();
    let e = envelope(
        &["new", "game", "taken", "--out", taken.to_str().unwrap()],
        2,
    );
    assert_eq!(e["diagnostics"][0]["code"], "cli.target_exists", "{e}");
    assert_eq!(
        std::fs::read_dir(&taken).unwrap().count(),
        0,
        "nothing written"
    );

    for (id, ns) in [
        ("Bad", "ok"),
        ("ok", "il"),
        ("9lives", "ok"),
        ("ok", "with-dash"),
    ] {
        let out = base.join("never");
        let e = envelope(
            &[
                "new",
                "game",
                id,
                "--namespace",
                ns,
                "--out",
                out.to_str().unwrap(),
            ],
            2,
        );
        assert_eq!(
            e["diagnostics"][0]["code"], "cli.bad_argument",
            "{id} {ns}: {e}"
        );
        assert!(!out.exists(), "{id} {ns}: a refused command leaves nothing");
    }
}

#[test]
fn the_template_list_is_the_templates_folder() {
    let on_disk: Vec<String> = tree(&root().join("templates/game")).into_keys().collect();
    let mut listed: Vec<String> = il_cli::newgame::TEMPLATES
        .iter()
        .map(|(path, _)| (*path).to_string())
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk, "`TEMPLATES` and templates/game/ differ");
    // The bare scaffold's own files, each in place of a template.
    let on_disk: Vec<String> = tree(&root().join("templates/bare")).into_keys().collect();
    let mut bare: Vec<String> = il_cli::newgame::BARE
        .iter()
        .map(|(path, _)| (*path).to_string())
        .collect();
    bare.sort();
    assert_eq!(bare, on_disk, "`BARE` and templates/bare/ differ");
    for path in &bare {
        assert!(listed.contains(path), "{path} replaces no template");
    }
    // What is taken from the flagship exists there (the build already
    // proved it) and is nothing the templates also write.
    for (path, _) in il_cli::newgame::FLAGSHIP {
        assert!(root().join("game").join(path).is_file(), "{path}");
        assert!(!listed.iter().any(|t| t == path), "{path} is listed twice");
    }
}

/// The commands that read a game, each run on a scaffold through
/// `--content-root` (or the game folder where the command takes one), and
/// the commands that read none. A new subcommand must join one list.
#[test]
fn every_subcommand_that_reads_a_game_reads_a_scaffold() {
    let base = scratch("walk");
    let dir = base.join("walk");
    scaffold(&dir, "walk", "wk");
    let game = dir.to_str().unwrap();
    let scenario = dir.join("scenarios/first_battle.json5");
    let scenario = scenario.to_str().unwrap();
    let band = dir.join("scenarios/bands/spearmen_break_archers.json5");
    let band = band.to_str().unwrap();
    let script = dir.join("maps_src/first_field.json5");
    let script = script.to_str().unwrap();
    let out = |name: &str| base.join(name).to_string_lossy().into_owned();
    let accepted = out("accept");
    let campaign_png = out("campaign.png");
    let campaign_script = out("two_banks.json5");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(
        &campaign_script,
        r#"{
  map: { id: "wk:two_banks", size: [200, 100] },
  land: [[[10, 10], [190, 10], [190, 90], [10, 90]]],
  provinces: [
    { id: "west_bank", at: [50, 50], terrain: "plains", settlement: { tier: 1 }, population: 2000 },
    { id: "east_bank", at: [150, 50], terrain: "plains", settlement: { tier: 1 }, population: 2000 },
  ],
  edges: [{ between: ["west_bank", "east_bank"], kind: "river_crossing" }],
  start: {
    year: -500,
    rebels: "wk:south",
    factions: [{ faction: "wk:north", provinces: ["west_bank"], treasury: 500 }],
  },
}
"#,
    )
    .unwrap();
    let (replay, plot, map_png, inspect, sheets, responses, requests, map_out) = (
        out("walk.ilrp"),
        out("plot.png"),
        out("map.png"),
        out("inspect"),
        out("sheets"),
        out("responses.jsonl"),
        out("requests.jsonl"),
        out("map_out"),
    );
    std::fs::create_dir_all(&map_out).unwrap();
    std::fs::write(
        Path::new(&map_out).join("mod.json5"),
        "{ id: \"wkmap\", name_key: \"wkmap.mod.name\", version: \"0.1.0\", engine_version: \"*\", dependencies: [{ id: \"walk\", version: \">=0.1.0\" }] }\n",
    )
    .unwrap();
    std::fs::write(
        &requests,
        format!(
            "{}\n{}\n",
            serde_json::json!({ "request": "load", "scenario": scenario }),
            serde_json::json!({ "request": "step", "ticks": 5 }),
        ),
    )
    .unwrap();

    let rows: Vec<Vec<&str>> = vec![
        vec!["validate", game, "--deny-warnings"],
        vec![
            "run",
            scenario,
            "--content-root",
            game,
            "--ticks",
            "20",
            "--hash-every",
            "10",
        ],
        vec![
            "autoresolve",
            scenario,
            "--content-root",
            game,
            "--max-ticks",
            "6000",
            "--record-replay",
            &replay,
        ],
        vec!["replay", &replay, "--content-root", game, "--verify"],
        vec![
            "bands",
            band,
            "--content-root",
            game,
            "--seeds",
            "1",
            "--jobs",
            "1",
        ],
        vec![
            "bench",
            "--scenario",
            scenario,
            "--content-root",
            game,
            "--ticks",
            "5",
            "--threads",
            "1",
        ],
        vec![
            "play",
            "--content-root",
            game,
            "--script",
            &requests,
            "--out",
            &responses,
        ],
        vec![
            "inspect",
            scenario,
            "--content-root",
            game,
            "--at-tick",
            "40",
            "--out",
            &inspect,
        ],
        vec![
            "plot",
            scenario,
            "--content-root",
            game,
            "--at-tick",
            "40",
            "--width",
            "200",
            "--out",
            &plot,
        ],
        vec![
            "sweep",
            scenario,
            "--content-root",
            game,
            "--seeds",
            "1",
            "--max-ticks",
            "40",
            "--set",
            "wk:north_spearman.speed_walk=1.5,1.8",
        ],
        vec![
            "describe",
            "registry",
            "--kind",
            "units",
            "--content-root",
            game,
        ],
        vec!["describe", "rules", "--content-root", game],
        vec!["map", "check", "wk:first_field", "--content-root", game],
        vec![
            "map",
            "plot",
            "wk:first_field",
            "--content-root",
            game,
            "--width",
            "200",
            "--out",
            &map_png,
        ],
        vec![
            "map",
            "apply",
            script,
            "--content-root",
            game,
            "--out",
            &map_out,
        ],
        // A campaign map script of the game's two factions, drawn (T5-013).
        // The scaffold has no campaign yet, so `campaign map check` would
        // ask it for the campaign's rules files; the picture needs none.
        vec![
            "campaign",
            "map",
            "plot",
            &campaign_script,
            "--content-root",
            game,
            "--width",
            "200",
            "--out",
            &campaign_png,
        ],
        vec!["assets", "gen", game],
        vec!["assets", "pack", game],
        vec!["assets", "lint", game],
        vec![
            "assets",
            "sheet",
            game,
            "--faction",
            "wk:north",
            "--out",
            &sheets,
        ],
        vec!["genart", "--content-root", game],
        vec!["gensound", "--content-root", game],
        // Held to its own manifest (T4-050); `il_app`'s tests draw the
        // captures this run leaves out.
        vec![
            "accept",
            game,
            "--quick",
            "--skip",
            "captures",
            "--skip",
            "app_scripts",
            "--out",
            &accepted,
        ],
    ];
    for row in &rows {
        run(row, 0);
    }
    // `describe registry` shows this game's units, not the flagship's.
    let units = envelope(
        &[
            "describe",
            "registry",
            "--kind",
            "units",
            "--content-root",
            game,
        ],
        0,
    );
    let text = units["data"].to_string();
    assert!(text.contains("wk:north_spearman"), "{text}");
    assert!(!text.contains("rome:hastati"), "{text}");
    // Running the generators again changed nothing: the scaffold's sheets
    // and samples are what its recipes make.
    let again = envelope(&["assets", "gen", game], 0);
    let files = again["data"]["files"].as_array().expect("a list of files");
    assert_eq!(
        files.len(),
        50,
        "eighteen samples and thirty-two sprite files"
    );
    for file in files {
        assert_eq!(file["changed"], false, "{}", file["path"]);
    }

    // Every subcommand is either walked above or reads no game.
    // `guard` is the engine's own check, held against the flagship.
    let reads_no_game = ["explain", "schema", "new", "genmap", "guard"];
    // `gencampaign` makes a campaign over a game that has a campaign's
    // rules files, which a scaffold has not (the walk above says the same
    // of `campaign map check`); `tests/gencampaign.rs` runs it over the
    // flagship.
    let needs_a_campaign = ["gencampaign"];
    let walked: Vec<&str> = rows.iter().map(|r| r[0]).collect();
    for name in il_cli::cli::subcommand_names() {
        assert!(
            walked.contains(&name.as_str())
                || reads_no_game.contains(&name.as_str())
                || needs_a_campaign.contains(&name.as_str()),
            "`{name}` is neither run on a scaffolded game nor listed as reading none"
        );
    }
}

/// T5-083's Done when, first half: a sprite recipe and a map script are
/// removed from a scaffolded game, and `--prune` deletes the files they
/// had made and touches no other file.
#[test]
fn prune_deletes_what_a_removed_recipe_and_script_made_and_nothing_else() {
    let game = scratch("prune").join("pruned");
    scaffold(&game, "pruned", "pruned");
    let g = game.to_str().unwrap();
    // Files of the author's own, beside the made ones: no tool made them.
    for mine in [
        "assets/sprites/mine.png",
        "assets/maps/mine.hgt",
        "notes.txt",
    ] {
        std::fs::write(game.join(mine), b"mine").unwrap();
    }
    let before = tree(&game);

    // The map: a second script takes the place of the scaffold's.
    let first = game.join("maps_src/first_field.json5");
    let script = std::fs::read_to_string(&first).unwrap();
    assert!(script.contains("pruned:first_field"));
    let second = game.join("maps_src/second_field.json5");
    std::fs::write(
        &second,
        script.replace("pruned:first_field", "pruned:second_field"),
    )
    .unwrap();
    std::fs::remove_file(&first).unwrap();
    let apply = |prune: bool| {
        let mut line = vec![
            "map",
            "apply",
            second.to_str().unwrap(),
            "--out",
            g,
            "--content-root",
            g,
        ];
        if prune {
            line.push("--prune");
        }
        envelope(&line, 0)
    };
    let made_by_first = [
        "assets/maps/first_field.hgt",
        "content/maps/first_field.json5",
    ];
    // Without `--prune` what is stale is named and left.
    let e = apply(false);
    assert_eq!(e["data"]["pruned"], false);
    assert_eq!(e["data"]["stale"].as_array().unwrap().len(), 2, "{e}");
    for file in made_by_first {
        assert!(game.join(file).is_file(), "{file}");
    }
    let e = apply(true);
    assert_eq!(e["data"]["stale"].as_array().unwrap().len(), 2, "{e}");
    for file in made_by_first {
        assert!(!game.join(file).exists(), "{file}");
    }
    // Pruned once, nothing is stale.
    assert_eq!(apply(true)["data"]["stale"], json!([]));

    // The sprites: the archer's recipe goes.
    std::fs::remove_file(game.join("assets_src/sprites/north_archer.json5")).unwrap();
    let made_by_archer = [
        "assets/sprites/icons/north_archer.mask.png",
        "assets/sprites/icons/north_archer.png",
        "assets/sprites/north_archer.mask.png",
        "assets/sprites/north_archer.png",
        "content/sprites/north_archer.json5",
    ];
    let e = envelope(&["assets", "gen", g], 0);
    let stale: Vec<String> = e["data"]["stale"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["path"].as_str().unwrap().replace('\\', "/"))
        .collect();
    assert_eq!(stale.len(), made_by_archer.len(), "{e}");
    for file in made_by_archer {
        assert!(stale.iter().any(|s| s.ends_with(file)), "{file}: {stale:?}");
        assert!(game.join(file).is_file(), "{file}");
    }
    let e = envelope(&["assets", "gen", g, "--prune"], 0);
    assert_eq!(e["data"]["pruned"], true);
    for file in made_by_archer {
        assert!(!game.join(file).exists(), "{file}");
    }
    assert_eq!(
        envelope(&["assets", "gen", g, "--prune"], 0)["data"]["stale"],
        json!([])
    );

    // Every other file is as it was: what is gone is the two sources and
    // the seven files they had made; what is new is the second script and
    // its map; the two records changed.
    let after = tree(&game);
    let gone: Vec<&String> = before.keys().filter(|k| !after.contains_key(*k)).collect();
    let mut expected: Vec<&str> = made_by_first.into_iter().chain(made_by_archer).collect();
    expected.extend([
        "assets_src/sprites/north_archer.json5",
        "maps_src/first_field.json5",
    ]);
    expected.sort_unstable();
    assert_eq!(gone, expected);
    let new: Vec<&String> = after.keys().filter(|k| !before.contains_key(*k)).collect();
    assert_eq!(
        new,
        [
            "assets/maps/second_field.hgt",
            "content/maps/second_field.json5",
            "maps_src/second_field.json5"
        ]
    );
    let records = ["assets_src/made.json", "maps_src/made.json"];
    for (path, bytes) in &after {
        if let Some(old) = before.get(path) {
            assert_eq!(
                bytes == old,
                !records.contains(&path.as_str()),
                "{path}: changed or not, against what was expected"
            );
        }
    }
    for record in records {
        let text = String::from_utf8(after[record].clone()).unwrap();
        assert!(
            !text.contains("north_archer") && !text.contains("first_field"),
            "{text}"
        );
        assert!(!text.contains('\r'), "{record} has a carriage return");
    }
}

/// T5-083's Done when, second half: a `--bare` scaffold has no placeholder
/// and validates.
#[test]
fn a_bare_scaffold_validates_and_has_no_placeholder() {
    let game = scratch("bare").join("empty");
    let e = envelope(
        &[
            "new",
            "game",
            "empty",
            "--out",
            game.to_str().unwrap(),
            "--bare",
        ],
        0,
    );
    assert_eq!(e["data"]["bare"], true);
    let files = tree(&game);
    for dir in [
        "content/factions/",
        "content/units/",
        "content/maps/",
        "maps_src/",
        "scenarios/",
        "playtests/",
        "app_scripts/",
    ] {
        assert!(!files.keys().any(|k| k.starts_with(dir)), "{dir} is there");
    }
    // What a game is built on is there: the manifest, the eight rules
    // files, the terrain, the formations, the sounds and their record.
    for file in [
        "mod.json5",
        "accept.json5",
        "shots.json5",
        "CLAUDE.md",
        "content/rules/morale.json5",
        "content/zones/terrain.json5",
        "content/formations/basic.json5",
        "assets/sounds/clash_1.wav",
        "assets_src/made.json",
    ] {
        assert!(files.contains_key(file), "{file} is missing");
    }
    assert_eq!(
        files
            .keys()
            .filter(|k| k.starts_with("content/rules/"))
            .count(),
        8
    );
    for (path, bytes) in &files {
        let text = String::from_utf8_lossy(bytes);
        if path.ends_with(".json5") || path.ends_with(".md") {
            assert!(!text.contains("{{"), "{path} has a placeholder left");
            assert!(
                !text.contains("north_") && !text.contains("first_battle"),
                "{path}"
            );
        }
    }
    let g = game.to_str().unwrap();
    let e = envelope(&["validate", g, "--deny-warnings"], 0);
    assert_eq!(e["data"]["errors"], 0, "{e}");
    assert_eq!(e["data"]["warnings"], 0, "{e}");
    envelope(&["assets", "lint", g], 0);
    // The plain scaffold says it is not bare.
    let full = scratch("not_bare").join("full");
    assert_eq!(scaffold(&full, "full", "full")["data"]["bare"], false);
}
