//! `il_app --script`, run as an agent runs it: the built binary, without a
//! window, on the software adapter (T4-031, Agent Interface Spec §7.2,
//! REQ-AGT-021).
//!
//! The five scripts under `tests/app_scripts/` are the walkthroughs of
//! docs/08 that needed a person's hands: each passes, and a second run
//! writes the same widget trees, reaches the same tick and ends on the same
//! state hash. A step that fails ends the run with exit 1 and its index. The
//! worked examples under `docs/schemas/examples/` are what the binary reads
//! and writes. A machine with no software adapter fails these tests: WARP
//! ships with Windows, lavapipe is `mesa-vulkan-drivers` on Linux.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use il_cli::observe::{Detail, View, frame_detail, observe};
use il_core::Scalar;
use il_sim_battle::{BattleFrame, BattleWorld, CommandKind, Snapshot};
use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const TREE_SCHEMA: &str = include_str!("../../../docs/schemas/widget-tree.schema.json");
const CAPTURE_SCHEMA: &str = include_str!("../../../docs/schemas/capture.schema.json");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A folder under the test's own temporary directory, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("script")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn utf8(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Runs `il_app <before…> --script <script> --out <out> --offscreen
/// --adapter software --json` from the workspace root.
fn run(before: &[&str], script: &Path, out: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_app"))
        .current_dir(root())
        .env_remove("IL_HIDE_ADAPTERS")
        .args(before)
        .args(["--script", utf8(script), "--out", utf8(out)])
        .args(["--offscreen", "--adapter", "software", "--json"])
        .output()
        .expect("il_app runs")
}

/// The lines of a sound log, each held to its schema.
fn sound_log(path: &Path) -> Vec<Value> {
    const SCHEMA: &str = include_str!("../../../docs/schemas/audio-log.schema.json");
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text(&bytes)
        .lines()
        .map(|line| {
            let value: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            let problems = il_data::schema::validate_free(SCHEMA, &value);
            assert!(problems.is_empty(), "{line}: {problems:?}");
            value
        })
        .collect()
}

/// The states of a sound log's `music` lines, in order.
fn music_states(log: &[Value]) -> Vec<&str> {
    log.iter()
        .filter(|l| l["record"] == "music")
        .map(|l| l["state"].as_str().expect("a state"))
        .collect()
}

/// The tracks of a sound log's `music` lines, in order.
fn music_tracks(log: &[Value]) -> Vec<&str> {
    log.iter()
        .filter(|l| l["record"] == "music")
        .map(|l| l["track"].as_str().expect("a track"))
        .collect()
}

/// T5-060 (REQ-AUD-004): the music follows the player. A custom battle
/// from the main menu, fought until the lines have met and then given up,
/// writes one `music` line for each change, in order: the menu, the calm of
/// Deployment and the march, the fight, the defeat, the menu. No device is
/// opened and the frames are counted, so two runs write the same bytes.
/// (`campaign_battle_is_fought_and_continued` reads the campaign's half.)
#[test]
fn the_music_follows_a_battle_and_two_runs_log_the_same() {
    let script = root().join("tests/app_scripts/battle_music.json5");
    let mut sounds = Vec::new();
    for name in ["battle_music_1", "battle_music_2"] {
        let dir = scratch(name);
        let sound = dir.join("sound.jsonl");
        passed(&run(&["--audio-log", utf8(&sound)], &script, &dir));
        sounds.push(sound);
    }
    assert!(
        std::fs::read(&sounds[0]).unwrap() == std::fs::read(&sounds[1]).unwrap(),
        "two runs of one script differ"
    );

    let log = sound_log(&sounds[0]);
    // The application's own header first, on counted frames, with no
    // device; then the battle's, with its sound set.
    assert_eq!(log[0]["record"], "header");
    assert!(log[0]["sound_set"].is_null());
    assert_eq!(log[0]["device"], "none");
    assert!(log[0]["frame_ms"].as_f64().is_some_and(|ms| ms > 16.0));
    let headers: Vec<&Value> = log.iter().filter(|l| l["record"] == "header").collect();
    assert_eq!(headers.len(), 2);
    assert_eq!(headers[1]["sound_set"], "rome:battle");
    assert_eq!(headers[1]["observer"], 0);

    assert_eq!(
        music_states(&log),
        ["menu", "battle_calm", "battle_fight", "defeat", "menu"]
    );
    assert_eq!(
        music_tracks(&log),
        [
            "music/menu.wav",
            "music/battle_calm.wav",
            "music/battle_fight.wav",
            "music/lament.wav",
            "music/menu.wav"
        ]
    );
    let music: Vec<&Value> = log.iter().filter(|l| l["record"] == "music").collect();
    assert!(
        music.iter().all(|l| l["set"] == "rome:score"
            && l["cause"] == "state"
            && l["crossfade_ms"] == 2500),
        "{music:?}"
    );
    // Frames only go forward, and the first line is the first frame's.
    assert_eq!(music[0]["frame"], 0);
    let frames: Vec<u64> = log.iter().filter_map(|l| l["frame"].as_u64()).collect();
    assert!(frames.windows(2).all(|w| w[0] <= w[1]), "{frames:?}");
    // The fight starts when two hundred are engaged, as the mix says.
    let fight = music[2]["frame"].as_u64().unwrap();
    let engaged = |l: &&Value| l["record"] == "mix" && l["engaged"].as_u64() >= Some(200);
    let first = log.iter().find(engaged).expect("a mix with 200 engaged");
    assert_eq!(first["frame"].as_u64(), Some(fight));
    // And the battle's own sounds are in the same log: the defeat is
    // heard in the frame the music turns.
    let defeat = log
        .iter()
        .find(|l| l["record"] == "play" && l["event"] == "defeat")
        .expect("the defeat's sound");
    assert_eq!(defeat["frame"], music[3]["frame"]);
}

/// T5-060 (REQ-AUD-004): a faction that names a music set of its own is
/// heard through it. Under `tests/mods/score_own` Greece names
/// `score_own:greece`; a campaign started as Greece plays that set's first
/// campaign track with the set's own fade and gain, and the same campaign
/// started as Rome plays the first set by Content ID, the flagship's.
#[test]
fn a_factions_own_music_set_is_heard_in_place_of_the_first() {
    let heard = |name: &str, faction: &str| -> Value {
        let dir = scratch(name);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("wait.json5");
        std::fs::write(
            &script,
            format!(
                "{{ script_version: 1, name: \"{name}\", steps: [{{ op: \"wait\", frames: 5 }}] }}"
            ),
        )
        .unwrap();
        let sound = dir.join("sound.jsonl");
        passed(&run(
            &[
                "--mod",
                "tests/mods/score_own",
                "--campaign",
                "rome:mediterranean",
                "--faction",
                faction,
                "--audio-log",
                utf8(&sound),
            ],
            &script,
            &dir,
        ));
        let log = sound_log(&sound);
        let music: Vec<&Value> = log.iter().filter(|l| l["record"] == "music").collect();
        assert_eq!(music.len(), 1, "{faction}: {music:?}");
        assert_eq!(music[0]["state"], "campaign", "{faction}");
        music[0].clone()
    };
    let greece = heard("music_own_set_greece", "greece:greece");
    assert_eq!(greece["set"], "score_own:greece");
    assert_eq!(greece["track"], "music/lament.wav");
    assert_eq!(greece["crossfade_ms"], 1000);
    assert_eq!(greece["gain"], 0.5);
    let rome = heard("music_own_set_rome", "rome:rome");
    assert_eq!(rome["set"], "rome:score");
    assert_eq!(rome["track"], "music/campaign.wav");
    assert_eq!(rome["crossfade_ms"], 2500);
}

/// The one envelope on standard output, checked against its schema.
fn envelope(output: &Output) -> Value {
    let stdout = text(&output.stdout);
    let value: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "standard output is not one JSON document ({e}):\n{stdout}\n{}",
            text(&output.stderr)
        )
    });
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "the envelope: {problems:?}\n{stdout}");
    assert_eq!(value["command"], "script");
    assert_eq!(
        value["exit_code"].as_i64(),
        Some(i64::from(code(output))),
        "the envelope carries the exit code"
    );
    value
}

fn json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// What a passed run left: the envelope's data and every tree it wrote,
/// each checked against the tree's schema, and every capture's sidecar
/// against the capture's.
struct Passed {
    data: Value,
    trees: BTreeMap<String, String>,
}

fn passed(output: &Output) -> Passed {
    let value = envelope(output);
    assert_eq!(
        code(output),
        0,
        "the script passes:\n{}\n{}",
        text(&output.stderr),
        serde_json::to_string_pretty(&value["diagnostics"]).unwrap()
    );
    assert_eq!(value["ok"], true);
    let data = value["data"].clone();
    assert_eq!(data["failed"], Value::Null);
    assert_eq!(data["steps"], data["steps_run"], "every step ran");
    let mut trees = BTreeMap::new();
    for path in data["trees"].as_array().expect("the trees") {
        // As the binary names it: from the workspace root it ran in.
        let path = &root().join(path.as_str().expect("a path"));
        let tree = json(path);
        let problems = il_data::schema::validate_free(TREE_SCHEMA, &tree);
        assert!(problems.is_empty(), "{}: {problems:?}", path.display());
        trees.insert(
            path.file_name().unwrap().to_string_lossy().into_owned(),
            std::fs::read_to_string(path).unwrap(),
        );
    }
    for path in data["captures"].as_array().expect("the captures") {
        let image = &root().join(path.as_str().expect("a path"));
        assert!(
            image.metadata().is_ok_and(|m| m.len() > 1000),
            "{} is a picture",
            image.display()
        );
        let sidecar = json(&image.with_extension("json"));
        let problems = il_data::schema::validate_free(CAPTURE_SCHEMA, &sidecar);
        assert!(problems.is_empty(), "{}: {problems:?}", image.display());
        assert_eq!(sidecar["kind"], "ui");
        assert_eq!(sidecar["source"]["from"], "script");
    }
    Passed { data, trees }
}

/// Runs a script twice into the same folder, emptied between the runs (and
/// `between` called, to undo what the script left elsewhere): both pass,
/// and the second writes the same trees and reports the same frames, tick
/// and state hash. Returns the second run.
fn twice(name: &str, before: &[&str], script: &str, between: &dyn Fn()) -> (PathBuf, Passed) {
    let script = root().join(script);
    let out = scratch(name);
    let first = passed(&run(before, &script, &out));
    assert!(!first.trees.is_empty(), "the script writes a tree");
    let _ = std::fs::remove_dir_all(&out);
    between();
    let second = passed(&run(before, &script, &out));
    assert_eq!(
        first.data, second.data,
        "the same frames, tick, state hash and files"
    );
    assert_eq!(
        first.trees.keys().collect::<Vec<_>>(),
        second.trees.keys().collect::<Vec<_>>()
    );
    for (file, tree) in &first.trees {
        assert_eq!(
            tree, &second.trees[file],
            "{file} is the same on a second run"
        );
    }
    (out, second)
}

fn widgets(tree: &str) -> Vec<Value> {
    let tree: Value = serde_json::from_str(tree).expect("a tree");
    tree["widgets"].as_array().expect("the widgets").clone()
}

fn widget<'a>(widgets: &'a [Value], id: &str) -> &'a Value {
    widgets
        .iter()
        .find(|w| w["id"] == id)
        .unwrap_or_else(|| panic!("no widget `{id}`"))
}

/// docs/08 §4, the M4 check: ten regiments dragged into a line. The drag
/// is the one `GroupFormation` command the session was given for all ten,
/// and the debug observation of the saved battle has them side by side
/// along the line that was drawn.
#[test]
fn drag_formation_passes_and_repeats() {
    let (out, run) = twice(
        "drag_formation",
        &["tests/scenarios/move_reform_2000.json5"],
        "tests/app_scripts/drag_formation.json5",
        &|| {},
    );
    assert_eq!(run.data["state"], "battle");
    // Tick 1900 is waited for; the quick save takes two frames more.
    let ended = run.data["tick"].as_u64().expect("the tick");
    assert!((1900..=1902).contains(&ended), "ended at tick {ended}");
    assert!(run.data["state_hash"].is_string());
    // In the end every one of the ten stands where the drag put it.
    let end = widgets(&run.trees["in_line.tree.json"]);
    for regiment in 0..10 {
        let order = widget(&end, &format!("command.selection.{regiment}.order"));
        assert_eq!(order["text"], "idle", "regiment {regiment}");
    }

    // docs/08 §4 item 5: the paths and the slots are drawn when asked for.
    let lines = |shot: &str| {
        json(&out.join(format!("{shot}.json")))["battle"]["drawn"]["lines"]
            .as_u64()
            .expect("the lines drawn")
    };
    assert!(
        lines("moving") > lines("moving_plain"),
        "the paths overlay draws the paths: {} lines against {}",
        lines("moving"),
        lines("moving_plain")
    );
    assert!(
        lines("in_line") > lines("moving_plain") + 1000,
        "the slots overlay draws a mark a slot: {} lines",
        lines("in_line")
    );

    // The quick save the script's last step made.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let save = il_cli::session::read_save(&out.join("saves/quick.ilsv"), &regs)
        .unwrap_or_else(|e| panic!("{e:#}"));
    let drags: Vec<_> = save
        .replay
        .commands
        .iter()
        .filter_map(|c| match &c.kind {
            CommandKind::GroupFormation {
                regiments,
                anchor,
                width,
                ..
            } => Some((c.tick.0, regiments.clone(), *anchor, *width)),
            _ => None,
        })
        .collect();
    assert_eq!(drags.len(), 1, "one drag, one command: {drags:?}");
    let (tick, regiments, anchor, width) = &drags[0];
    assert!((30..45).contains(tick), "given at tick {tick}");
    assert_eq!(
        regiments.iter().map(|r| r.0).collect::<Vec<_>>(),
        (0..10).collect::<Vec<_>>()
    );
    // From (250, 150) to (550, 150): 300 m wide about (400, 150).
    assert!((width.to_f32_render() - 300.0).abs() < 2.0, "{width:?}");
    assert!((anchor.x.to_f32_render() - 400.0).abs() < 2.0, "{anchor:?}");
    assert!((anchor.y.to_f32_render() - 150.0).abs() < 2.0, "{anchor:?}");

    // The saved world, seen whole: ten regiments idle on the line.
    let snapshot = Snapshot::from_bytes(&save.snapshot).expect("the snapshot");
    let world = BattleWorld::restore(&snapshot, regs).unwrap_or_else(|e| panic!("{e}"));
    let saved = u64::from(world.tick().0);
    assert!((1900..=ended).contains(&saved), "saved at tick {saved}");
    let frame = BattleFrame::capture(&world, frame_detail(View::Debug));
    let seen = observe(&frame, world.hash(), View::Debug, Detail::Regiments, 0);
    let rows = seen["regiments"].as_array().expect("the regiments");
    assert_eq!(rows.len(), 10);
    for row in rows {
        let (x, y) = (
            row["pos"][0].as_f64().expect("x"),
            row["pos"][1].as_f64().expect("y"),
        );
        assert_eq!(row["order"]["kind"], "Idle", "regiment {}", row["id"]);
        assert!(
            (230.0..=570.0).contains(&x) && (120.0..=200.0).contains(&y),
            "regiment {} stands at ({x}, {y}), off the line drawn",
            row["id"]
        );
    }
    // Side by side: no two of the eight in the main line share a place.
    let mut xs: Vec<f64> = rows
        .iter()
        .filter(|r| r["pos"][1].as_f64().is_some_and(|y| y < 160.0))
        .map(|r| r["pos"][0].as_f64().unwrap())
        .collect();
    xs.sort_by(f64::total_cmp);
    assert!(xs.len() >= 8, "{xs:?}");
    assert!(xs.windows(2).all(|w| w[1] - w[0] > 15.0), "{xs:?}");
}

/// docs/08 §4f: a custom battle built by clicks, ordered by the command
/// card's button, surrendered and left, with the mouse alone.
#[test]
fn mouse_only_battle_passes_and_repeats() {
    let script = "tests/app_scripts/mouse_only_battle.json5";
    let source = std::fs::read_to_string(root().join(script)).unwrap();
    assert!(
        !source.contains("op: \"key\"") && !source.contains("op: \"open\""),
        "the mouse alone: no key and no shortcut to a screen"
    );
    let (out, run) = twice("mouse_only_battle", &[], script, &|| {});
    assert_eq!(run.data["state"], "main_menu");
    assert_eq!(run.data["captures"].as_array().map(Vec::len), Some(3));
    // The form held the two regiments a side that the clicks added.
    let form = widgets(&run.trees["form.tree.json"]);
    for side in 0..2 {
        widget(&form, &format!("custom.side.{side}.row.1.group.0.unit"));
    }
    // The result screen was drawn with its panels, and says who won.
    let result = json(&out.join("result.json"));
    assert_eq!(result["ui"], true);
    assert!(result["widgets"].as_u64().is_some_and(|n| n > 20));
    let tree = widgets(&run.trees["result.tree.json"]);
    assert!(tree.iter().any(|w| w["key"] == "il.result.rematch"));
    // The battle's replay was written under the output folder, and holds
    // the attack-move the click on the ground gave.
    let replays: Vec<_> = std::fs::read_dir(out.join("replays"))
        .expect("the replays folder")
        .flatten()
        .collect();
    assert_eq!(replays.len(), 1);
    let (_, replay) =
        il_cli::replay::read_replay(&replays[0].path()).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(
        replay.commands.iter().any(|c| matches!(
            &c.kind,
            CommandKind::AttackMove { regiments, .. } if regiments.len() == 2
        )),
        "{:?}",
        replay.commands.iter().map(|c| &c.kind).collect::<Vec<_>>()
    );
    assert!(
        replay
            .commands
            .iter()
            .any(|c| matches!(c.kind, CommandKind::Surrender))
    );
}

/// docs/08 §2a: a binding changed on the settings screen is in the file.
#[test]
fn rebind_passes_and_repeats() {
    let (out, run) = twice("rebind", &[], "tests/app_scripts/rebind.json5", &|| {});
    assert_eq!(run.data["state"], "main_menu");
    assert_eq!(run.data["screen"], "settings");
    let file = std::fs::read_to_string(out.join("settings.json5")).expect("the settings file");
    let settings: Value = serde_json::from_str(&file).expect("the settings file is JSON");
    let keys = |action: &str| {
        settings["bindings"]
            .as_array()
            .expect("the bindings")
            .iter()
            .find(|b| b["action"] == action)
            .unwrap_or_else(|| panic!("no override for {action}"))["keys"]
            .clone()
    };
    assert_eq!(keys("pause"), serde_json::json!(["R"]));
    assert_eq!(keys("toggle_run"), serde_json::json!([]));
}

/// docs/08 §2b and §4i: a map made and saved in the editor.
#[test]
fn editor_map_passes_and_repeats() {
    // A mod folder of the test's own, with a namespace for its new map.
    let target = scratch("editor_mod");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::write(
        target.join("mod.json5"),
        r#"{ id: "script_maps", name_key: "script_maps.mod.name", version: "0.1.0",
  engine_version: "*", namespaces: ["script_maps"],
  dependencies: [{ id: "rome", version: ">=0.1.0" }] }
"#,
    )
    .unwrap();
    let map = target.join("content/maps/hill_and_wood.json5");
    let heights = target.join("assets/maps/hill_and_wood.hgt");
    let unsave = || {
        assert!(map.is_file() && heights.is_file(), "the first run saved");
        std::fs::remove_dir_all(target.join("content")).unwrap();
        std::fs::remove_dir_all(target.join("assets")).unwrap();
    };
    let (_, run) = twice(
        "editor_map",
        &["--mod", utf8(&target)],
        "tests/app_scripts/editor_map.json5",
        &unsave,
    );
    assert_eq!(run.data["state"], "editor");
    let saved = std::fs::read_to_string(&map).expect("the saved map");
    assert!(saved.contains("id: \"script_maps:hill_and_wood\""));
    assert!(saved.contains("size: { w: 400, h: 300 }"));
    assert!(saved.contains("type: \"rome:forest\""), "the painted wood");
    // 400 × 300 m at 4 m a sample: 101 × 76 samples of two bytes, and the
    // hill is in them.
    let bytes = std::fs::read(&heights).expect("the heights");
    assert!(bytes.len() >= 101 * 76 * 2);
    assert!(bytes.iter().any(|b| *b != 0), "the raised hill");
    // The game and the mod with the new map in it still load together.
    let roots = [root().join("game"), target.clone()];
    let regs = il_data::load_roots(&roots).unwrap_or_else(|d| panic!("{d}"));
    assert!(
        regs.maps
            .iter()
            .any(|(_, m)| m.id.as_str() == "script_maps:hill_and_wood")
    );
}

/// What is left of a text once its locale keys and content ids are taken
/// out: runs of key characters holding a `.` or a `:` and no capital.
fn without_keys(text: &str) -> String {
    let is_key_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':');
    let mut rest = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, rest: &mut String| {
        let keyed = word.contains(['.', ':']) && !word.chars().any(|c| c.is_ascii_uppercase());
        if !keyed {
            rest.push_str(word);
        }
        word.clear();
    };
    for c in text.chars() {
        if is_key_char(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut rest);
            rest.push(c);
        }
    }
    flush(&mut word, &mut rest);
    rest
}

/// docs/08 §4f, its last line (REQ-UI-020): under `--show-keys` no screen
/// shows a word that did not come through the locale.
#[test]
fn show_keys_shows_only_keys() {
    let (_, run) = twice(
        "show_keys",
        &["--show-keys"],
        "tests/app_scripts/show_keys.json5",
        &|| {},
    );
    assert!(run.trees.len() >= 23, "every screen has its tree");
    let mut keyed = 0;
    let mut english = Vec::new();
    for (file, tree) in &run.trees {
        for w in widgets(tree) {
            let (Some(_), Some(text)) = (w["key"].as_str(), w["text"].as_str()) else {
                continue;
            };
            keyed += 1;
            let rest = without_keys(text);
            if rest.chars().any(|c| c.is_ascii_alphabetic()) {
                english.push(format!("{file}: {} shows {text:?}", w["id"]));
            }
        }
    }
    assert!(keyed > 300, "{keyed} widgets with a key were read");
    assert!(english.is_empty(), "{english:#?}");
    assert_eq!(without_keys("il.battle.speed 12 · rome:hastati"), " 12 · ");
    assert_eq!(without_keys("Hold fire"), "Hold fire");
}

/// The line that starts the flagship's campaign as Rome.
const ROME: [&str; 4] = ["--campaign", "rome:mediterranean", "--faction", "rome:rome"];

/// T5-051: a turn of the flagship campaign played by clicks alone. Every
/// order is in the turn log, the run repeats, and the campaign it leaves
/// is the one the same commands make with no window.
#[test]
fn campaign_turn_passes_and_repeats() {
    use il_sim_campaign::{CampaignCommandKind as Kind, CampaignStart, CampaignWorld};
    let (_, run) = twice(
        "campaign_turn",
        &ROME,
        "tests/app_scripts/campaign_turn.json5",
        &|| {},
    );
    assert_eq!(run.data["state"], "campaign");
    assert_eq!(run.data["screen"], "map");
    assert_eq!(run.data["turn"], 1);
    let tree = &run.trees["next_turn.tree.json"];
    assert_eq!(serde_json::from_str::<Value>(tree).unwrap()["turn"], 1);
    let log: Vec<String> = widgets(tree)
        .iter()
        .filter(|w| {
            w["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("campaign_log.line."))
        })
        .map(|w| w["key"].as_str().expect("a line's key").to_string())
        .collect();
    for order in [
        "set_tax",
        "build",
        "cancel_build",
        "recruit",
        "move_army",
        "end_turn",
    ] {
        let key = format!("il.campaign.log.{order}");
        assert!(log.contains(&key), "the turn log holds {key}: {log:?}");
    }
    assert!(
        !log.iter().any(|k| k.starts_with("il.campaign.refused.")),
        "no order was refused: {log:?}"
    );

    // The same orders given to the campaign with no window.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let id = |text: &str| il_data::ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    let mut world = CampaignWorld::new(&start, regs.clone()).expect("the campaign starts");
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let latium = world.province_of("latium").unwrap();
    let etruria = world.province_of("etruria").unwrap();
    let building = |name: &str| regs.buildings.lookup(&id(name)).unwrap();
    let army = world
        .armies()
        .find(|a| a.faction == rome)
        .map(|a| a.id)
        .expect("Rome's army");
    for kind in [
        Kind::SetTax {
            province: latium,
            level: 2,
        },
        Kind::Build {
            province: latium,
            building: building("rome:market_1"),
        },
        Kind::CancelBuild { province: latium },
        Kind::Build {
            province: latium,
            building: building("rome:farm_1"),
        },
        Kind::Recruit {
            province: latium,
            unit: regs.units.lookup(&id("rome:velites")).unwrap(),
        },
        Kind::MoveArmy {
            army,
            path: vec![etruria],
        },
        Kind::EndTurn,
    ] {
        let command = world.command(rome, kind);
        world
            .apply(&command)
            .unwrap_or_else(|r| panic!("refused: {r}"));
    }
    assert_eq!(world.turn().0, 1);
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0),
        "the window gave the campaign the commands the clicks stand for, and no other"
    );
}

/// T5-053 in the application: the three screens over the campaign map by
/// clicks and keys. Rome picks a technology from the note beside End
/// turn, declares war and withdraws it, offers a trade with the gold that
/// tips it, reads its budget, and a turn on is asked before a switch of
/// research that would lose a point. The campaign is then the one the
/// same commands make with no window.
#[test]
fn campaign_affairs_are_ordered_from_the_screens() {
    use il_sim_campaign::{
        CampaignCommandKind as Kind, CampaignStart, CampaignWorld, DiplomacyAction,
    };
    let (_, run) = twice(
        "campaign_affairs",
        &ROME,
        "tests/app_scripts/campaign_affairs.json5",
        &|| {},
    );
    assert_eq!(run.data["state"], "campaign");
    assert_eq!(run.data["screen"], "diplomacy");
    assert_eq!(run.data["turn"], 1);
    let tree = |name: &str| -> Value { serde_json::from_str(&run.trees[name]).unwrap() };
    for (file, screen) in [
        ("research.tree.json", "research"),
        ("ordered.tree.json", "diplomacy"),
        ("overview.tree.json", "overview"),
        ("switch.tree.json", "research"),
        ("after.tree.json", "diplomacy"),
    ] {
        assert_eq!(tree(file)["screen"], screen, "{file}");
    }

    // What each screen showed.
    let ordered = widgets(&run.trees["ordered.tree.json"]);
    assert_eq!(
        widget(&ordered, "campaign_diplomacy.persia:persia.ordered.0")["text"],
        "Ordered for the turn's end: a declaration of war"
    );
    assert_eq!(
        widget(&ordered, "campaign_diplomacy.persia:persia.withdraw")["enabled"],
        true
    );
    let overview = widgets(&run.trees["overview.tree.json"]);
    assert_eq!(
        widget(&overview, "campaign_overview.budget.net")["text"],
        "In all +720"
    );
    let switch = widgets(&run.trees["switch.tree.json"]);
    assert_eq!(
        widget(&switch, "campaign_research.switch.question")["text"],
        "Abandon Manipular drill for Roads? Its 1 of 6 points will be lost."
    );
    let after = widgets(&run.trees["after.tree.json"]);
    assert_eq!(
        widget(&after, "campaign_diplomacy.greece:greece.relation")["text"],
        "trading"
    );
    let log: Vec<String> = after
        .iter()
        .filter(|w| {
            w["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("campaign_log.line."))
        })
        .map(|w| w["key"].as_str().expect("a line's key").to_string())
        .collect();
    for order in [
        "research",
        "diplomacy",
        "withdraw",
        "diplomacy_gold",
        "end_turn",
        "treaty_signed",
    ] {
        let key = format!("il.campaign.log.{order}");
        assert!(log.contains(&key), "the turn log holds {key}: {log:?}");
    }
    assert!(
        !log.iter().any(|k| k.starts_with("il.campaign.refused.")),
        "no order was refused: {log:?}"
    );

    // The same orders given to the campaign with no window.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let id = |text: &str| il_data::ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    let mut world = CampaignWorld::new(&start, regs.clone()).expect("the campaign starts");
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let greece = world.faction_of(&id("greece:greece")).unwrap();
    let persia = world.faction_of(&id("persia:persia")).unwrap();
    let tech = |name: &str| regs.technologies.lookup(&id(name)).unwrap();
    for kind in [
        Kind::Research {
            tech: tech("rome:roads"),
        },
        Kind::Research {
            tech: tech("rome:manipular_drill"),
        },
        Kind::Diplomacy {
            target: persia,
            action: DiplomacyAction::DeclareWar,
            gold: 0,
        },
        Kind::WithdrawDiplomacy { target: persia },
        Kind::Diplomacy {
            target: greece,
            action: DiplomacyAction::ProposeTrade,
            gold: 500,
        },
        Kind::EndTurn,
        Kind::Research {
            tech: tech("rome:roads"),
        },
    ] {
        let command = world.command(rome, kind);
        world
            .apply(&command)
            .unwrap_or_else(|r| panic!("refused: {r}"));
    }
    assert_eq!(world.turn().0, 1);
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0),
        "the screens gave the campaign the commands the clicks stand for, and no other"
    );
}

/// T5-054 in the application: the turn report. Rome offers Greece a
/// trade and ends the turn; the next opens with one window that has the
/// treaty under the powers and Persia's proposal to answer. Accepted
/// there (withdrawn once, and given again), the treaty is in the report
/// of the turn after. The campaign is the one the same commands make
/// with no window: the report itself is no command.
#[test]
fn campaign_report_opens_the_turn_and_answers_a_proposal() {
    use il_sim_campaign::{
        CampaignCommandKind as Kind, CampaignStart, CampaignWorld, DiplomacyAction,
    };
    let (_, run) = twice(
        "campaign_report",
        &ROME,
        "tests/app_scripts/campaign_report.json5",
        &|| {},
    );
    assert_eq!(run.data["state"], "campaign");
    assert_eq!(run.data["screen"], "diplomacy");
    assert_eq!(run.data["turn"], 2);
    let tree = |name: &str| -> Value { serde_json::from_str(&run.trees[name]).unwrap() };
    for file in ["report.tree.json", "answered.tree.json", "signed.tree.json"] {
        assert_eq!(tree(file)["screen"], "report", "{file}");
    }
    let report = widgets(&run.trees["report.tree.json"]);
    assert_eq!(
        widget(&report, "campaign_report.proposals.persia:persia.accept")["enabled"],
        true
    );
    assert_eq!(
        widget(&report, "campaign_turn.phase")["text"],
        "The turn's report waits"
    );
    // What is routine is in the log and not in the report.
    assert!(
        report
            .iter()
            .any(|w| w["key"] == "il.campaign.log.battle_won")
    );
    let in_report: Vec<&str> = report
        .iter()
        .filter(|w| {
            w["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("campaign_report."))
        })
        .filter_map(|w| w["key"].as_str())
        .collect();
    assert!(
        !in_report.contains(&"il.campaign.log.battle_won"),
        "{in_report:?}"
    );
    assert!(
        !in_report.contains(&"il.campaign.log.proposal"),
        "{in_report:?}"
    );
    let answered = widgets(&run.trees["answered.tree.json"]);
    assert_eq!(
        widget(&answered, "campaign_report.proposals.persia:persia.answer")["text"],
        "Ordered for the turn's end: acceptance"
    );
    let signed = widgets(&run.trees["signed.tree.json"]);
    assert!(
        signed.iter().any(|w| w["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("campaign_report.powers."))
            && w["text"] == "Persia and Rome signed a trade agreement"),
        "the treaty with Persia is reported"
    );

    // The same orders given to the campaign with no window.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let id = |text: &str| il_data::ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    let mut world = CampaignWorld::new(&start, regs).expect("the campaign starts");
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let greece = world.faction_of(&id("greece:greece")).unwrap();
    let persia = world.faction_of(&id("persia:persia")).unwrap();
    let accept = Kind::Diplomacy {
        target: persia,
        action: DiplomacyAction::Accept,
        gold: 0,
    };
    for kind in [
        Kind::Diplomacy {
            target: greece,
            action: DiplomacyAction::ProposeTrade,
            gold: 500,
        },
        Kind::EndTurn,
        accept.clone(),
        Kind::WithdrawDiplomacy { target: persia },
        accept,
        Kind::EndTurn,
    ] {
        let command = world.command(rome, kind);
        world
            .apply(&command)
            .unwrap_or_else(|r| panic!("refused: {r}"));
    }
    assert_eq!(world.turn().0, 2);
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0),
        "the report gave the campaign the answers clicked in it, and nothing else"
    );
}

/// T5-054 (REQ-PERF-006): a scripted run with `--perf-report` writes how
/// long each battle it opened took to stand in Deployment, and holds it
/// to `--assert "load_ms ..."`. The run is the test campaign of two hosts
/// that meet: more than 10,000 soldiers. The threshold of the requirement
/// itself, ten seconds on the target machine in a release build, is the
/// run in `docs/evidence/phase5/load_time.md`; here the limit is one any
/// machine holds, and a limit that cannot hold fails the run.
#[test]
fn campaign_load_is_timed_and_held_to_its_threshold() {
    const LOAD_SCHEMA: &str = include_str!("../../../docs/schemas/load-report.schema.json");
    let dir = scratch("campaign_load");
    let script = root().join("tests/app_scripts/campaign_load.json5");
    let report = dir.join("load.json");
    let line = |limit: &'static str| -> Vec<&'static str> {
        vec![
            "--mod",
            "tests/mods/campaign_load",
            "--campaign",
            "cl:two_hosts",
            "--faction",
            "rome:rome",
            "--assert",
            limit,
        ]
    };
    let with_report = |limit: &'static str| {
        let mut args = line(limit);
        args.extend(["--perf-report", utf8(&report)]);
        run(&args, &script, &dir)
    };

    let held = passed(&with_report("load_ms <= 600000"));
    assert_eq!(held.data["state"], "battle");
    let loaded = json(&report);
    let problems = il_data::schema::validate_free(LOAD_SCHEMA, &loaded);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(loaded["script"], "campaign_load");
    assert_eq!(loaded["loads"].as_array().map(Vec::len), Some(1));
    let soldiers = loaded["loads"][0]["soldiers"].as_u64().unwrap();
    assert!(
        soldiers >= 10_000,
        "{soldiers} soldiers stand in Deployment"
    );
    let ms = loaded["load_ms"].as_f64().expect("a load was timed");
    assert!(ms > 0.0 && ms <= 600_000.0, "{ms}");
    assert_eq!(loaded["asserts"][0]["passed"], true);
    assert_eq!(loaded["adapter"]["kind"], "software");
    // The battle's own first frame is in the tree: both hosts stand.
    let deployment = widgets(&held.trees["deployment.tree.json"]);
    assert_eq!(
        widget(&deployment, "casualties.side.0.line")["text"],
        "6251 alive · 0 killed · 0 fled"
    );

    // A limit no load holds: the script passes, the run does not.
    let failed = with_report("load_ms < 0.001");
    assert_eq!(code(&failed), 1, "{}", text(&failed.stderr));
    let envelope = envelope(&failed);
    assert_eq!(envelope["diagnostics"][0]["code"], "check.perf_threshold");
    assert_eq!(envelope["data"]["failed"], Value::Null, "no step failed");
    assert_eq!(json(&report)["asserts"][0]["passed"], false);

    // Another metric has no meaning in a scripted run.
    let mut args = line("tick_ms.p95 <= 50");
    args.extend(["--perf-report", utf8(&report)]);
    let refused = run(&args, &script, &dir);
    assert_eq!(code(&refused), 2, "{}", text(&refused.stderr));
}

/// T5-051 (REQ-LOC-001): under `--show-keys` no panel of the campaign
/// shows a word that did not come through the locale.
#[test]
fn campaign_panels_show_only_keys() {
    let mut line = vec!["--show-keys"];
    line.extend(ROME);
    let (_, run) = twice(
        "campaign_keys",
        &line,
        "tests/app_scripts/campaign_keys.json5",
        &|| {},
    );
    assert_eq!(run.trees.len(), 9, "every tree was written");
    let mut read = 0;
    let mut english = Vec::new();
    let mut panels = std::collections::BTreeSet::new();
    for (file, tree) in &run.trees {
        for w in widgets(tree) {
            let id = w["id"].as_str().expect("an id");
            panels.insert(id.split('.').next().unwrap().to_string());
            let Some(text) = w["text"].as_str() else {
                continue;
            };
            read += 1;
            if without_keys(text).chars().any(|c| c.is_ascii_alphabetic()) {
                english.push(format!("{file}: {id} shows {text:?}"));
            }
        }
    }
    assert!(read > 250, "{read} widgets with a text were read");
    assert!(english.is_empty(), "{english:#?}");
    for panel in [
        "campaign_top",
        "campaign_province",
        "campaign_army",
        "campaign_turn",
        "campaign_log",
        "campaign_map",
        "campaign_diplomacy",
        "campaign_research",
        "campaign_overview",
        "campaign_report",
    ] {
        assert!(panels.contains(panel), "{panel} is in a tree: {panels:?}");
    }
    // What the trees went through: the cancel marks, a march, a merge.
    let ordered = widgets(&run.trees["ordered.tree.json"]);
    assert_eq!(
        widget(&ordered, "campaign_province.cancel_build")["enabled"],
        true
    );
    assert_eq!(
        widget(&ordered, "campaign_army.marching")["key"],
        "il.campaign.marching"
    );
    let merged = widgets(&run.trees["split_and_merged.tree.json"]);
    assert!(merged.iter().any(|w| w["key"] == "il.campaign.log.merge"));
}

/// Rome's campaign with no window, its army sent at Samnium and the turn
/// ended: it waits at the battle.
fn rome_at_samnium() -> (
    il_sim_campaign::CampaignWorld,
    il_core::FactionId,
    il_sim_campaign::PendingBattle,
) {
    use il_sim_campaign::{CampaignCommandKind as Kind, CampaignStart, CampaignWorld};
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let id = |text: &str| il_data::ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    let mut world = CampaignWorld::new(&start, regs).expect("the campaign starts");
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let samnium = world.province_of("samnium").unwrap();
    let army = world
        .armies()
        .find(|a| a.faction == rome)
        .map(|a| a.id)
        .expect("Rome's army");
    for kind in [
        Kind::MoveArmy {
            army,
            path: vec![samnium],
        },
        Kind::EndTurn,
    ] {
        let command = world.command(rome, kind);
        world
            .apply(&command)
            .unwrap_or_else(|r| panic!("refused: {r}"));
    }
    let pending = world
        .pending()
        .cloned()
        .expect("the turn waits at the battle");
    assert_eq!(pending.province, samnium);
    (world, rome, pending)
}

/// T5-052's Done when: a campaign started from the menu, an army moved
/// into a hostile province, Fight chosen with the engine commanding the
/// player's side, Continue on the result screen, and the campaign's map
/// showing the province taken. The campaign ends on the hash of the same
/// orders and the same battle given with no window.
#[test]
fn campaign_battle_is_fought_and_continued() {
    use il_sim_campaign::CampaignCommandKind as Kind;
    let dir = scratch("campaign_battle");
    let script = root().join("tests/app_scripts/campaign_battle.json5");
    let sound = dir.join("sound.jsonl");
    let run = passed(&run(
        &["--ai", "0", "--audio-log", utf8(&sound)],
        &script,
        &dir,
    ));
    // T5-060: the music of the campaign's half, each change once and in
    // order. The engine commands the player's side here (`--ai 0`), and
    // the victory is the player's all the same.
    let log = sound_log(&sound);
    assert_eq!(
        music_states(&log),
        ["menu", "campaign", "battle_calm", "victory", "campaign"]
    );
    assert_eq!(
        music_tracks(&log),
        [
            "music/menu.wav",
            "music/campaign.wav",
            "music/battle_calm.wav",
            "music/triumph.wav",
            "music/campaign.wav"
        ]
    );
    assert_eq!(run.data["state"], "campaign");
    assert_eq!(run.data["screen"], "map");
    assert_eq!(run.data["turn"], 1);
    assert_eq!(run.trees.len(), 5);

    // The form, the choice, the loading frame, the result and the map after.
    let form: Value = serde_json::from_str(&run.trees["form.tree.json"]).unwrap();
    assert_eq!(
        (form["state"].as_str(), form["screen"].as_str()),
        (Some("main_menu"), Some("new_campaign"))
    );
    let choice: Value = serde_json::from_str(&run.trees["choice.tree.json"]).unwrap();
    assert_eq!(
        (choice["state"].as_str(), choice["screen"].as_str()),
        (Some("campaign"), Some("battle_choice"))
    );
    assert_eq!(choice["turn"], 0, "the turn has stopped, not ended");
    // T5-054: the frame before the battle is built says what is coming,
    // and the choice is no longer there to click.
    let loading: Value = serde_json::from_str(&run.trees["loading.tree.json"]).unwrap();
    assert_eq!(
        (loading["state"].as_str(), loading["screen"].as_str()),
        (Some("campaign"), Some("loading"))
    );
    let coming = widgets(&run.trees["loading.tree.json"]);
    assert_eq!(
        widget(&coming, "loading.title")["text"],
        "Marching to the field in Samnium"
    );
    assert_eq!(
        widget(&coming, "loading.sides")["text"],
        "Rome against Rebels"
    );
    assert!(
        !coming.iter().any(|w| w["id"] == "campaign_battle.fight"),
        "the choice is gone"
    );
    let shown = widgets(&run.trees["choice.tree.json"]);
    let regiments = |side: &str| {
        shown
            .iter()
            .filter(|w| {
                w["id"].as_str().is_some_and(|id| {
                    id.starts_with(&format!("campaign_battle.{side}.")) && id.contains(".regiment.")
                })
            })
            .count()
    };
    let (world, rome, pending) = rome_at_samnium();
    let view = world.view(il_sim_campaign::Viewer::Faction(rome));
    let battle = view
        .pending_battle
        .as_ref()
        .expect("the battle is Rome's to see");
    let count = |forces: &[il_sim_campaign::BattleForceView]| {
        forces.iter().map(|f| f.regiments.len()).sum::<usize>()
    };
    assert_eq!(regiments("attackers"), count(&battle.attackers));
    assert_eq!(regiments("defenders"), count(&battle.defenders));
    let result: Value = serde_json::from_str(&run.trees["result.tree.json"]).unwrap();
    assert_eq!(
        (result["state"].as_str(), result["screen"].as_str()),
        (Some("battle"), Some("result"))
    );
    let after = widgets(&run.trees["after.tree.json"]);
    assert_eq!(widget(&after, "campaign_province.name")["text"], "Samnium");
    assert_eq!(
        widget(&after, "campaign_province.owner")["text"],
        "Held by Rome"
    );

    // The same battle with no window: the engine on both sides.
    let mut world = world;
    let fought = il_cli::play_campaign::fought_battle(&world, &pending).expect("the battle");
    assert_eq!(
        fought.played,
        [true, false],
        "Rome attacks and is the player's"
    );
    let mut session = il_cli::session::SessionCore::new(
        fought.world,
        il_sim_battle::ScriptedCommands::default(),
        fought.players.to_vec(),
    );
    let limit = il_cli::autoresolve::default_max_ticks(&session.world);
    while !session.ended() && session.world.tick().0 < limit {
        session.step(&mut il_sim_battle::NoopObserver);
    }
    let result = session.world.result();
    assert_eq!(result.winner, Some(0), "Rome takes Samnium");
    let command = world.command(
        rome,
        Kind::ApplyBattleResult {
            battle: pending.id,
            result: Box::new(result),
        },
    );
    world
        .apply(&command)
        .unwrap_or_else(|r| panic!("refused: {r}"));
    assert_eq!(world.turn().0, 1);
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0),
        "the battle fought in the application is the battle, and its result what the campaign took"
    );
}

/// T5-041 in the application: a named save from the campaign's pause
/// menu, the autosave a battle leaves, the quick save inside the battle
/// and the quick load back to its tick, the load list with all three, and
/// the named save opened again as the campaign was.
#[test]
fn campaign_saves_are_written_listed_and_loaded() {
    use il_sim_campaign::{CampaignStart, CampaignWorld};
    let dir = scratch("campaign_saves");
    let script = root().join("tests/app_scripts/campaign_saves.json5");
    let mut args = ROME.to_vec();
    args.extend(["--ai", "0"]);
    let run = passed(&run(&args, &script, &dir));
    assert_eq!(run.data["state"], "campaign");
    assert_eq!(run.data["screen"], "map");
    assert_eq!(run.data["turn"], 0);

    // The three files, and nothing else: the load took no autosave.
    let saves = dir.join("saves");
    let mut names: Vec<String> = std::fs::read_dir(&saves)
        .expect("the saves folder")
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "autosave_1.ilsv",
            "before_the_war.ilsv",
            "campaign_quick.ilsv"
        ]
    );
    let header = |name: &str| il_save::read_header(&saves.join(name)).expect("a save's header");
    for name in &names {
        let h = header(name);
        assert_eq!(h.kind, il_save::SaveKind::Campaign, "{name}");
        assert_eq!(h.turn, Some(0), "{name}");
    }
    assert_eq!(header("before_the_war.ilsv").tick, None);
    assert_eq!(header("autosave_1.ilsv").tick, None);
    let quick = header("campaign_quick.ilsv");
    let saved_at = quick.tick.expect("the battle is in the quick save");
    assert!((300..600).contains(&saved_at), "{saved_at}");
    assert!(quick.summary.contains("battle"), "{}", quick.summary);

    // The dialog, the battle after the quick load, the list, the map.
    let tree = |name: &str| -> Value { serde_json::from_str(&run.trees[name]).unwrap() };
    let where_is = |t: &Value| {
        (
            t["state"].as_str().unwrap().to_string(),
            t["screen"].as_str().unwrap().to_string(),
        )
    };
    assert_eq!(
        where_is(&tree("save_as.tree.json")),
        ("campaign".into(), "save_as".into())
    );
    let loaded = tree("loaded.tree.json");
    assert_eq!(loaded["state"], "battle");
    let tick = loaded["tick"].as_u64().expect("a battle has a tick");
    assert!(
        (u64::from(saved_at)..600).contains(&tick),
        "the battle is back at the tick it was saved at ({saved_at}), not on at 600: {tick}"
    );
    assert_eq!(
        where_is(&tree("list.tree.json")),
        ("battle".into(), "load".into())
    );
    let listed = widgets(&run.trees["list.tree.json"]);
    assert_eq!(
        listed
            .iter()
            .filter(|w| w["id"]
                .as_str()
                .is_some_and(|id| id.ends_with(".load") && id.starts_with("load.save.")))
            .count(),
        3,
        "each of the three can be loaded"
    );
    assert!(
        !listed
            .iter()
            .any(|w| w["id"].as_str().is_some_and(|id| id.ends_with(".warning"))),
        "the content has not changed"
    );
    assert_eq!(
        where_is(&tree("map.tree.json")),
        ("campaign".into(), "map".into())
    );

    // The named save was taken before any order: the campaign it opens
    // is the campaign as it began.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let id = |text: &str| il_data::ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    let world = CampaignWorld::new(&start, regs).expect("the campaign starts");
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0)
    );
}

/// The campaign's screens outside its panels show keys only under
/// `--show-keys`; leaving the wait for a battle the engine fights takes
/// the formula's result, as the formula chosen at once does.
#[test]
fn campaign_screens_show_only_keys() {
    use il_sim_campaign::{AutoResolveMode, CampaignCommandKind as Kind};
    let (_, run) = twice(
        "campaign_screens_keys",
        &["--show-keys"],
        "tests/app_scripts/campaign_screens_keys.json5",
        &|| {},
    );
    assert_eq!(run.trees.len(), 8, "every tree was written");
    let mut english = Vec::new();
    let mut panels = std::collections::BTreeSet::new();
    let mut screens = Vec::new();
    for (file, tree) in &run.trees {
        let whole: Value = serde_json::from_str(tree).unwrap();
        screens.push(whole["screen"].as_str().unwrap().to_string());
        for w in widgets(tree) {
            let id = w["id"].as_str().expect("an id");
            panels.insert(id.split('.').next().unwrap().to_string());
            let Some(text) = w["text"].as_str() else {
                continue;
            };
            if without_keys(text).chars().any(|c| c.is_ascii_alphabetic()) {
                english.push(format!("{file}: {id} shows {text:?}"));
            }
        }
    }
    assert!(english.is_empty(), "{english:#?}");
    for panel in [
        "new_campaign",
        "campaign_battle",
        "campaign_simulating",
        "result",
        "pause",
        "save_as",
    ] {
        assert!(panels.contains(panel), "no tree shows {panel}: {panels:?}");
    }
    screens.sort();
    assert_eq!(
        screens,
        [
            "battle_choice",
            "map",
            "new_campaign",
            "pause_menu",
            "report",
            "result",
            "save_as",
            "simulating"
        ]
    );
    // How far the battle had come when the wait was left.
    let fighting = widgets(&run.trees["simulating.tree.json"]);
    let progress = widget(&fighting, "campaign_simulating.progress");
    let done = progress["value"].as_f64().expect("the bar's fraction");
    assert!(done > 0.0 && done < 1.0, "the battle was under way: {done}");

    let (mut world, rome, pending) = rome_at_samnium();
    let command = world.command(
        rome,
        Kind::AutoResolve {
            battle: pending.id,
            mode: AutoResolveMode::Statistical,
        },
    );
    world
        .apply(&command)
        .unwrap_or_else(|r| panic!("refused: {r}"));
    assert_eq!(
        run.data["state_hash"],
        il_cli::output::hash_text(world.hash().0),
        "the wait left, the campaign took the formula's result"
    );
}

/// The AI's choices are shown only in a session started with
/// `--debug-view` (the owner's decision of 2026-12-17): there the
/// `debug_ai` key opens the overlay, elsewhere it does nothing.
#[test]
fn the_ai_overlay_needs_the_debug_view() {
    let dir = scratch("campaign_overlay");
    let steps = r#"{ op: "click", widget: { id: "campaign_turn.end_turn" } },
        { op: "wait", turn: 1 },
        { op: "click", widget: { id: "campaign_report.continue" } },
        { op: "key", action: "debug_ai" },
        { op: "wait", frames: 4 },
        { op: "tree", name: "after_key" },"#;
    let script = script_file(&dir, "overlay", steps);
    let ai = |tree: &str| {
        widgets(tree)
            .iter()
            .filter(|w| {
                w["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("campaign_ai"))
            })
            .count()
    };
    let fair = passed(&run(&ROME, &script, &dir.join("fair")));
    assert_eq!(ai(&fair.trees["after_key.tree.json"]), 0);
    let mut line = ROME.to_vec();
    line.push("--debug-view");
    let debug = passed(&run(&line, &script, &dir.join("debug")));
    assert!(
        ai(&debug.trees["after_key.tree.json"]) > 4,
        "the overlay lists the engine factions' choices"
    );
    assert_eq!(
        fair.data["state_hash"], debug.data["state_hash"],
        "looking changes nothing"
    );
}

/// A click on a province or an army needs a campaign's map, and a
/// province the map has: the step fails and says what there is.
#[test]
fn a_campaign_click_names_what_the_map_has() {
    let dir = scratch("campaign_click");
    let nowhere = script_file(
        &dir,
        "no_campaign",
        r#"{ op: "click", province: "latium" },"#,
    );
    let output = run(&[], &nowhere, &dir.join("out_a"));
    assert_eq!(code(&output), 1);
    let value = envelope(&output);
    assert_eq!(value["data"]["failed"]["code"], "app.step_failed");
    let message = value["data"]["failed"]["message"].as_str().unwrap();
    assert!(message.contains("main_menu"), "{message}");

    let unknown = script_file(
        &dir,
        "no_province",
        r#"{ op: "click", province: "atlantis" },"#,
    );
    let output = run(&ROME, &unknown, &dir.join("out_b"));
    assert_eq!(code(&output), 1);
    let value = envelope(&output);
    let message = value["data"]["failed"]["message"].as_str().unwrap();
    assert!(
        message.contains("atlantis") && message.contains("latium, "),
        "{message}"
    );

    let army = script_file(&dir, "no_army", r#"{ op: "click", army: 77 },"#);
    let output = run(&ROME, &army, &dir.join("out_c"));
    assert_eq!(code(&output), 1);
    let message = envelope(&output)["data"]["failed"]["message"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(message.contains("no army 77"), "{message}");
}

/// The worked examples of §7.2 are what the binary reads and writes: the
/// example script passes, and the tree it takes of the main menu is the
/// example tree, byte for byte.
#[test]
fn the_worked_examples_are_what_the_binary_writes() {
    let script = root().join("docs/schemas/examples/app-script.custom_battle.json5");
    let out = scratch("worked_example");
    let run = passed(&run(&[], &script, &out));
    assert_eq!(run.data["state"], "main_menu");
    let written = run.trees["main_menu.tree.json"].replace("\r\n", "\n");
    let example =
        std::fs::read_to_string(root().join("docs/schemas/examples/widget-tree.main_menu.json"))
            .expect("the example tree")
            .replace("\r\n", "\n");
    assert_eq!(
        written, example,
        "docs/schemas/examples/widget-tree.main_menu.json is main_menu.tree.json of the example script"
    );
}

/// A script written into the test's folder.
fn script_file(dir: &Path, name: &str, steps: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(format!("{name}.json5"));
    std::fs::write(
        &path,
        format!("{{ script_version: 1, name: \"{name}\", steps: [\n{steps}\n] }}\n"),
    )
    .unwrap();
    path
}

/// A step that cannot be done ends the run there: exit 1, the step's index
/// and its code in the data and in the diagnostic, the steps before it done
/// and what they wrote kept.
#[test]
fn a_failing_step_exits_1_and_names_its_index() {
    let dir = scratch("failing");
    let cases: [(&str, &str, u64, &str); 6] = [
        (
            "missing",
            r#"{ op: "tree", name: "before" },
               { op: "click", widget: { id: "menu.no_such_button" } },
               { op: "tree", name: "after" },"#,
            1,
            "app.widget_missing",
        ),
        (
            "disabled",
            r#"{ op: "open", screen: "editor" },
               { op: "click", widget: { key: "il.editor.create" } },
               { op: "wait", state: "editor" },
               { op: "click", widget: { key: "il.editor.undo" } },"#,
            3,
            "app.widget_disabled",
        ),
        (
            "assertion",
            r#"{ op: "assert", state: "main_menu" },
               { op: "assert", widget: { key: "il.menu.exit" }, text: "Leave" },"#,
            1,
            "app.assert_failed",
        ),
        (
            "timeout",
            r#"{ op: "wait", widget: { id: "menu.no_such_button" }, timeout_frames: 5 },"#,
            0,
            "app.timeout",
        ),
        (
            "off_the_map",
            r#"{ op: "open", screen: "editor" },
               { op: "click", widget: { key: "il.editor.create" } },
               { op: "wait", state: "editor" },
               { op: "click", ground: { x: 90000, y: 10 } },"#,
            3,
            "app.point_out_of_view",
        ),
        (
            "no_battle",
            r#"{ op: "wait", phase: "Battle" },"#,
            0,
            "app.step_failed",
        ),
    ];
    for (name, steps, index, expected) in cases {
        let script = script_file(&dir, name, steps);
        let out = dir.join(format!("out_{name}"));
        let output = run(&[], &script, &out);
        let value = envelope(&output);
        assert_eq!(code(&output), 1, "{name}: {}", text(&output.stderr));
        assert_eq!(value["ok"], false, "{name}");
        let failed = &value["data"]["failed"];
        assert_eq!(failed["index"], index, "{name}: {failed}");
        assert_eq!(failed["code"], expected, "{name}: {failed}");
        assert_eq!(value["data"]["steps_run"], index, "{name}");
        let diagnostic = &value["diagnostics"][0];
        assert_eq!(diagnostic["code"], expected, "{name}");
        assert!(
            diagnostic["message"]
                .as_str()
                .is_some_and(|m| m.starts_with(&format!("step {index} ("))),
            "{name}: {diagnostic}"
        );
        assert!(
            text(&output.stderr).contains(&format!("step {index} ")),
            "{name}: the log names the step"
        );
        if name == "missing" {
            assert!(out.join("before.tree.json").is_file(), "kept");
            assert!(!out.join("after.tree.json").exists(), "never reached");
        }
    }
}

/// A file that is not a script is refused before a frame is made.
#[test]
fn a_file_that_is_not_a_script_is_refused() {
    let dir = scratch("invalid");
    let cases = [
        (
            "unknown_op",
            r#"{ op: "tap", widget: { id: "menu.exit" } },"#,
        ),
        (
            "two_names",
            r#"{ op: "tree", name: "a" }, { op: "tree", name: "a" },"#,
        ),
        ("no_condition", r#"{ op: "click" },"#),
    ];
    for (name, steps) in cases {
        let script = script_file(&dir, name, steps);
        let out = dir.join(format!("out_{name}"));
        let output = run(&[], &script, &out);
        let value = envelope(&output);
        assert_eq!(code(&output), 1, "{name}: {}", text(&output.stderr));
        assert_eq!(
            value["diagnostics"][0]["code"], "app.script_invalid",
            "{name}: {value}"
        );
        assert!(!out.exists(), "{name}: nothing was written");
    }
    // And a path that leads nowhere is the invocation's fault.
    let output = run(&[], &dir.join("absent.json5"), &dir.join("out_absent"));
    assert_eq!(code(&output), 2, "{}", text(&output.stderr));
}
