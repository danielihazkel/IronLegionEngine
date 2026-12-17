//! `il_app shot`, run as an agent runs it: the built binary, on the
//! software adapter (T4-030, Agent Interface Spec §7.1, REQ-AGT-020).
//!
//! The flagship's shot list is drawn once and read by several tests: every
//! image and sidecar is written, every sidecar matches its schema and its
//! structural checks hold, the known close-up shows soldiers of both sides,
//! the bridge of Valley Crossing lies between the two armies in one frame
//! (T3-064), and a state hash is the hash the headless tools print for that
//! tick. A machine with no software adapter fails these tests: WARP ships
//! with Windows, lavapipe is `mesa-vulkan-drivers` on Linux.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use il_cli::autoresolve::{AiPlayers, AutoresolveOptions, autoresolve};
use il_cli::{RunOptions, run};
use il_core::PlayerId;
use serde_json::Value;

const CAPTURE_SCHEMA: &str = include_str!("../../../docs/schemas/capture.schema.json");
const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");

/// The flagship's four battle shots, in the list's order.
const FLAGSHIP: [&str; 4] = [
    "skirmish_field",
    "skirmish_melee",
    "valley_bridge",
    "valley_river",
];

/// Its two shots of the campaign map, which follow them (T5-050;
/// `tests/campaign_map.rs` reads those).
const FLAGSHIP_CAMPAIGN: [&str; 2] = ["campaign_start", "campaign_italy"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh folder under the test's own temporary directory.
fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("shot")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Runs `il_app shot` from the workspace root with nothing hidden.
fn shot(args: &[&str]) -> Output {
    shot_with(args, None)
}

fn shot_with(args: &[&str], hide: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_il_app"));
    command.current_dir(root()).arg("shot").args(args);
    match hide {
        Some(what) => command.env("IL_HIDE_ADAPTERS", what),
        None => command.env_remove("IL_HIDE_ADAPTERS"),
    };
    command.output().expect("il_app runs")
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The one envelope on standard output, checked against its schema.
fn envelope(output: &Output) -> Value {
    let stdout = text(&output.stdout);
    let value: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("standard output is not one JSON document ({e}):\n{stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "the envelope: {problems:?}");
    assert_eq!(
        value["exit_code"].as_i64(),
        Some(i64::from(code(output))),
        "the envelope carries the exit code"
    );
    value
}

fn sidecar(dir: &Path, name: &str) -> Value {
    let path = dir.join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A PNG's width, height and RGBA bytes.
fn decode(path: &Path) -> (u32, u32, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .expect("a PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut rgba).expect("a frame");
    assert_eq!(info.color_type, png::ColorType::Rgba);
    (info.width, info.height, rgba)
}

fn count(value: &Value) -> u64 {
    value
        .as_u64()
        .unwrap_or_else(|| panic!("{value} is not a count"))
}

/// The flagship list drawn on the software adapter with `--json`: the
/// folder and the envelope.
fn flagship() -> &'static (PathBuf, Value) {
    static RUN: OnceLock<(PathBuf, Value)> = OnceLock::new();
    RUN.get_or_init(|| {
        let dir = out_dir("flagship");
        let output = shot(&[
            "--list",
            "game/shots.json5",
            "--out",
            dir.to_str().expect("a UTF-8 path"),
            "--adapter",
            "software",
            "--json",
        ]);
        assert_eq!(code(&output), 0, "{}", text(&output.stderr));
        (dir, envelope(&output))
    })
}

#[test]
fn the_flagship_list_writes_every_image_and_sidecar_and_its_checks_hold() {
    let (dir, envelope) = flagship();
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "shot");
    assert_eq!(envelope["diagnostics"], serde_json::json!([]));
    assert_eq!(envelope["data"]["adapter"]["kind"], "software");
    let shots = envelope["data"]["shots"].as_array().expect("the shots");
    let names: Vec<&str> = shots.iter().map(|s| s["name"].as_str().unwrap()).collect();
    let listed: Vec<&str> = FLAGSHIP.iter().chain(&FLAGSHIP_CAMPAIGN).copied().collect();
    assert_eq!(names, listed);
    for (name, reported) in FLAGSHIP_CAMPAIGN.iter().zip(&shots[FLAGSHIP.len()..]) {
        assert_eq!(&sidecar(dir, name), reported, "{name}");
        assert_eq!(reported["kind"], "campaign", "{name}");
        assert!(dir.join(format!("{name}.png")).is_file(), "{name}");
    }
    for (name, reported) in FLAGSHIP.iter().zip(shots) {
        let side = sidecar(dir, name);
        assert_eq!(
            &side, reported,
            "{name}: the file is what the envelope reports"
        );
        let problems = il_data::schema::validate_free(CAPTURE_SCHEMA, &side);
        assert!(problems.is_empty(), "{name}: {problems:?}");

        // The image is a PNG of the size the sidecar names.
        let png = std::fs::File::open(dir.join(format!("{name}.png"))).expect("the image");
        let reader = png::Decoder::new(std::io::BufReader::new(png))
            .read_info()
            .expect("a PNG");
        let info = reader.info();
        assert_eq!(
            serde_json::json!([info.width, info.height]),
            side["size"],
            "{name}"
        );
        assert!(
            side["image"]
                .as_str()
                .unwrap()
                .ends_with(&format!("{name}.png")),
            "{name}"
        );

        // The structural checks, made again from the sidecar alone.
        assert!(side["coverage"].as_f64().unwrap() > 0.0, "{name} is blank");
        assert_eq!(side["adapter"]["kind"], "software");
        assert_eq!(side["kind"], "battle");
        assert_eq!(side["ui"], false);
        let battle = &side["battle"];
        let (drawn, world) = (&battle["drawn"], &battle["world"]);
        let in_view = count(&world["in_view_soldiers"]);
        let in_formation = count(&world["in_view_in_formation"]);
        let by_side = drawn["by_side"].as_array().expect("by_side");
        assert_eq!(by_side.len(), 2, "{name}: two sides");
        let sum = |field: &str| by_side.iter().map(|s| count(&s[field])).sum::<u64>();
        assert_eq!(sum("soldiers"), count(&drawn["soldiers"]), "{name}");
        assert_eq!(sum("blocks"), count(&drawn["blocks"]), "{name}");
        if battle["tier"] == "aggregation" {
            assert_eq!(count(&drawn["soldiers"]), in_view - in_formation, "{name}");
            assert!(count(&drawn["blocks"]) > 0, "{name}: no block");
            assert_eq!(
                count(&drawn["corpses"]),
                0,
                "{name}: no corpses from far out"
            );
        } else {
            assert_eq!(count(&drawn["soldiers"]), in_view, "{name}");
            assert_eq!(count(&drawn["blocks"]), 0, "{name}");
        }
        assert!(count(&drawn["regiments"]) > 0, "{name}");
        assert!(in_view <= count(&world["soldiers"]), "{name}");
    }
}

/// The task's known shot: the melee close up shows soldiers of both sides,
/// each a sprite, with the fallen and the overlay asked for.
/// T4-012: a game scaffolded by `il_cli new game` is drawn from its own
/// capture list with no edit, its content root found from the list's folder.
#[test]
fn a_scaffolded_game_is_drawn_from_its_own_list() {
    let base = out_dir("scaffold");
    let game = base.join("drawn");
    let opts = il_cli::newgame::NewGameOptions {
        id: "drawn".to_string(),
        namespace: Some("dr".to_string()),
        out: Some(game.clone()),
    };
    il_cli::newgame::new_game(&opts, &mut Vec::new()).expect("the scaffold is written");
    let dir = base.join("shots");
    let output = shot(&[
        "--list",
        game.join("shots.json5").to_str().unwrap(),
        "--out",
        dir.to_str().unwrap(),
        "--adapter",
        "software",
        "--json",
    ]);
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let envelope = envelope(&output);
    assert_eq!(envelope["diagnostics"], serde_json::json!([]));
    let shots = envelope["data"]["shots"].as_array().expect("the shots");
    let names: Vec<&str> = shots.iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["field", "armies"]);
    for name in names {
        let side = sidecar(&dir, name);
        let problems = il_data::schema::validate_free(CAPTURE_SCHEMA, &side);
        assert!(problems.is_empty(), "{name}: {problems:?}");
        // The two factions' own colours: the south's red, the north's blue.
        assert_eq!(
            side["battle"]["side_colours"],
            serde_json::json!(["#e0342c", "#2f6db0"]),
            "{name}"
        );
    }
    // Far out every regiment is a block; close up both armies are soldiers.
    let field = sidecar(&dir, "field");
    assert_eq!(field["battle"]["tier"], "aggregation");
    assert_eq!(count(&field["battle"]["drawn"]["blocks"]), 4);
    let armies = sidecar(&dir, "armies");
    let by_side = armies["battle"]["drawn"]["by_side"]
        .as_array()
        .expect("two sides");
    assert_eq!(by_side.len(), 2);
    for side in by_side {
        assert!(count(&side["soldiers"]) > 20, "{by_side:?}");
    }
    assert!(
        count(&armies["battle"]["drawn"]["corpses"]) > 0,
        "the armies have met"
    );
}

#[test]
fn the_melee_close_up_shows_soldiers_of_both_sides() {
    let (dir, _) = flagship();
    let battle = &sidecar(dir, "skirmish_melee")["battle"];
    assert_eq!(battle["tier"], "detailed");
    assert_eq!(battle["tick"], 2200);
    assert_eq!(battle["overlays"], serde_json::json!(["morale"]));
    assert_eq!(battle["observer"], Value::Null);
    let by_side = battle["drawn"]["by_side"].as_array().unwrap();
    for (side, drawn) in by_side.iter().enumerate() {
        assert!(count(&drawn["soldiers"]) > 20, "side {side}: {drawn}");
    }
    assert!(
        count(&battle["drawn"]["corpses"]) > 0,
        "men have fallen by now"
    );
    assert!(
        count(&battle["drawn"]["lines"]) > 0,
        "the morale rings are lines"
    );
    // The camera is where the list put it.
    assert_eq!(battle["camera"]["zoom"], 26.0);
    assert_eq!(battle["request"]["zoom"], 26);
    // From far out the same battle is six blocks, three a side.
    let field = &sidecar(dir, "skirmish_field")["battle"];
    assert_eq!(field["tier"], "aggregation");
    assert_eq!(count(&field["drawn"]["blocks"]), 6);
    assert_eq!(field["request"], serde_json::json!({ "fit": "map" }));
}

/// T5-030 (SIM-WTH-003): the same battle at the same tick in clear
/// weather, in rain and in fog. The sidecar names the weather, the clear
/// picture is the one a scenario without a weather gives, and rain and fog
/// lay their tints over the field: rain's `#465064` darkens it, fog's
/// `#c8c8c8` pales it.
#[test]
fn rain_and_fog_tint_the_field_and_the_sidecar_names_the_weather() {
    let source = std::fs::read_to_string(root().join("tests/scenarios/ai_skirmish_300.json5"))
        .expect("the scenario")
        .replace("\r\n", "\n");
    let anchor = "  map_id: \"rome:test_field\",\n";
    assert_eq!(source.matches(anchor).count(), 1, "the scenario's map line");
    let dir = out_dir("weather");
    std::fs::create_dir_all(&dir).expect("the folder");
    let out = dir.to_str().expect("a UTF-8 path");
    // The mean colour of the picture and its sidecar's weather.
    let capture = |name: &str, weather: Option<&str>| {
        let text_of = match weather {
            Some(w) => source.replace(anchor, &format!("{anchor}  weather: \"{w}\",\n")),
            None => source.clone(),
        };
        let scenario = dir.join(format!("{name}.json5"));
        std::fs::write(&scenario, text_of).expect("the scenario copy");
        let output = shot(&[
            scenario.to_str().expect("a UTF-8 path"),
            "--name",
            name,
            "--tick",
            "200",
            "--out",
            out,
            "--adapter",
            "software",
        ]);
        assert_eq!(code(&output), 0, "{name}: {}", text(&output.stderr));
        let (_, _, rgba) = decode(&dir.join(format!("{name}.png")));
        let pixels = (rgba.len() / 4) as f64;
        let mean = |channel: usize| {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .map(|p| f64::from(p[channel]))
                .sum::<f64>()
                / pixels
        };
        let side = sidecar(&dir, name);
        (
            [mean(0), mean(1), mean(2)],
            side["battle"]["weather"].as_str().unwrap().to_string(),
            side["battle"]["state_hash"].as_str().unwrap().to_string(),
            rgba,
        )
    };
    let (plain, plain_weather, plain_hash, plain_rgba) = capture("plain", None);
    let (clear, clear_weather, clear_hash, clear_rgba) = capture("clear", Some("clear"));
    let (rain, rain_weather, _, _) = capture("rain", Some("rain"));
    let (fog, fog_weather, _, _) = capture("fog", Some("fog"));
    assert_eq!(
        [&plain_weather, &clear_weather, &rain_weather, &fog_weather],
        ["clear", "clear", "rain", "fog"]
    );
    assert_eq!(plain_hash, clear_hash);
    assert!(plain_rgba == clear_rgba, "clear weather draws no tint");
    assert_eq!(plain, clear);
    let light = |c: [f64; 3]| c[0] + c[1] + c[2];
    assert!(
        light(rain) < light(clear) - 6.0,
        "rain darkens the field: {rain:?} against {clear:?}"
    );
    assert!(
        light(fog) > light(clear) + 6.0,
        "fog pales the field: {fog:?} against {clear:?}"
    );
    // Rain's tint is bluer than it is red; the field in rain leans so too.
    assert!(
        rain[2] - rain[0] > clear[2] - clear[0],
        "rain cools the field: {rain:?} against {clear:?}"
    );
}

/// T5-087: a road 8 m wide, laid at 45 degrees by a map script, is drawn
/// 8 m wide at 24 px/m and its edge is a straight line. The zone raster is
/// 2 m cells; read cell by cell its edge was a staircase of 48 px squares,
/// which a proof run reported as a road "drawn some 15 m wide in squares".
#[test]
fn a_diagonal_road_is_drawn_at_its_width_with_a_straight_edge() {
    let base = out_dir("road");
    let game = base.join("roads");
    let opts = il_cli::newgame::NewGameOptions {
        id: "roads".to_string(),
        namespace: Some("rd".to_string()),
        out: Some(game.clone()),
    };
    il_cli::newgame::new_game(&opts, &mut Vec::new()).expect("the scaffold is written");
    // Flat ground and one straight road from corner to corner.
    let script = game.join("maps_src/diagonal.json5");
    std::fs::write(
        &script,
        r#"{
  map: { new: { id: "rd:diagonal", size: [300, 300], height_cell: 4, base_zone: "rd:open" } },
  header: ["Flat ground and one straight road 8 m wide, at 45 degrees (T5-087)."],
  ops: [
    { op: "road", zone: "rd:road", width: 8, points: [[30, 30], [270, 270]] },
  ],
}
"#,
    )
    .unwrap();
    let applied = il_cli::map::apply(
        &il_cli::map::ApplyOptions {
            source: il_cli::map::Source {
                what: script.to_string_lossy().into_owned(),
                content_root: game.clone(),
                mods: Vec::new(),
            },
            out: game.clone(),
        },
        &mut Vec::new(),
    )
    .expect("the script applies");
    assert!(
        applied.diagnostics.iter().all(|d| d.severity != "error"),
        "the map is saved"
    );
    // The armies stand in two corners, out of the picture.
    let scenario = game.join("scenarios/diagonal.json5");
    std::fs::write(
        &scenario,
        r#"{
  map_id: "rd:diagonal",
  seed: 1,
  sides: [
    {
      faction: "rd:south", player: 0, deployment_zone: 0,
      general: { unit_type: "rd:south_captain", rank: 1, name_key: "rd.generals.south" },
      regiments: [
        { id: 1, unit_type: "rd:south_spearman", count: 40, formation: "rd:line", position: [250, 50], facing_deg: 90 },
      ],
    },
    {
      faction: "rd:north", player: 1, deployment_zone: 1,
      general: { unit_type: "rd:north_captain", rank: 1, name_key: "rd.generals.north" },
      regiments: [
        { id: 2, unit_type: "rd:north_spearman", count: 40, formation: "rd:line", position: [50, 250], facing_deg: 270 },
      ],
    },
  ],
}
"#,
    )
    .unwrap();
    let dir = base.join("shots");
    let output = shot(&[
        scenario.to_str().unwrap(),
        "--content-root",
        game.to_str().unwrap(),
        "--name",
        "road",
        "--tick",
        "0",
        "--camera",
        "{center: {x: 150, y: 150}, zoom: 24}",
        "--out",
        dir.to_str().unwrap(),
        "--adapter",
        "software",
    ]);
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let side = sidecar(&dir, "road");
    assert_eq!(side["battle"]["camera"]["zoom"], 24.0);
    assert_eq!(count(&side["battle"]["drawn"]["soldiers"]), 0, "{side}");

    // The road is tan (more red than green) on green ground. Each row of
    // the image is one world y, so a road of width w at 45 degrees is
    // w * sqrt(2) metres along it.
    let (width, height, pixels) = decode(&dir.join("road.png"));
    let zoom = 24.0_f64;
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for y in (height * 3 / 8)..(height * 5 / 8) {
        let road = |x: u32| {
            let at = ((y * width + x) * 4) as usize;
            pixels[at] > pixels[at + 1]
        };
        let first = (0..width)
            .find(|x| road(*x))
            .expect("the road crosses every row");
        let last = (0..width).rev().find(|x| road(*x)).unwrap();
        assert!(first > 0 && last < width - 1, "row {y}: {first}..{last}");
        assert!(
            (first..=last).all(road),
            "row {y}: one unbroken run of road"
        );
        runs.push((first, last));
    }
    for (first, last) in &runs {
        let metres = f64::from(last - first + 1) / zoom / std::f64::consts::SQRT_2;
        assert!((7.0..=9.0).contains(&metres), "{metres} m wide");
    }
    // A straight edge: at a pitch of one half the edge moves two pixels a
    // row. A staircase of cells stood still for 24 rows and then jumped 48.
    for pair in runs.windows(2) {
        let left = pair[0].0.abs_diff(pair[1].0);
        let right = pair[0].1.abs_diff(pair[1].1);
        assert!(
            left <= 6 && right <= 6,
            "an edge jumps {left} and {right} px"
        );
    }
    let travelled = runs[0].0.abs_diff(runs[runs.len() - 1].0);
    assert!(
        travelled.abs_diff(2 * (runs.len() as u32 - 1)) <= 8,
        "the edge crosses {travelled} px over {} rows",
        runs.len()
    );
}

/// T3-064: a battle on the handcrafted map, seen. Both armies stand in one
/// frame with the bridge of `rome:valley_crossing` between them, and later
/// they face each other at the river under side 0's fog.
#[test]
fn valley_crossing_is_drawn_with_both_armies_and_the_bridge() {
    let (dir, _) = flagship();
    let side = sidecar(dir, "valley_bridge");
    assert!(
        side["source"]["path"]
            .as_str()
            .unwrap()
            .ends_with("tests/scenarios/valley_crossing_skirmish.json5"),
        "{}",
        side["source"]["path"]
    );
    let battle = &side["battle"];
    for (i, drawn) in battle["drawn"]["by_side"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert!(
            count(&drawn["soldiers"]) + count(&drawn["blocks"]) > 0,
            "side {i} is not in the picture"
        );
    }
    // The bridge's polygon in the map file: x 596 to 604, y 432 to 468.
    let map = std::fs::read_to_string(root().join("game/content/maps/valley_crossing.json5"))
        .expect("the map file");
    assert!(map.contains("bridge"), "the map has a bridge");
    let coordinate = |corner: &str, axis: &str| battle["bounds"][corner][axis].as_f64().unwrap();
    assert!(coordinate("min", "x") <= 596.0 && coordinate("max", "x") >= 604.0);
    assert!(coordinate("min", "y") <= 432.0 && coordinate("max", "y") >= 468.0);
    // The armies stand on either bank: the bridge is between them.
    let centre_y = battle["camera"]["center"]["y"].as_f64().unwrap();
    assert!(
        (400.0..500.0).contains(&centre_y),
        "the camera's centre is at y {centre_y}"
    );

    let river = &sidecar(dir, "valley_river")["battle"];
    assert_eq!(river["observer"], 0);
    assert_ne!(river["tier"], "aggregation", "close enough for sprites");
    assert!(count(&river["world"]["soldiers"]) > 250);
}

/// T4-044's Done-when: each side is drawn in its faction's colour, and two
/// armies of one faction are still told apart, the later in the faction's
/// second colour. The sidecar says which colour is which side.
#[test]
fn two_armies_of_one_faction_have_two_side_colours() {
    let dir = out_dir("side_colours");
    let out = dir.to_str().expect("a UTF-8 path");
    let colours = |scenario: &str, name: &str| -> Vec<String> {
        let output = shot(&[
            scenario,
            "--name",
            name,
            "--tick",
            "0",
            "--out",
            out,
            "--adapter",
            "software",
        ]);
        assert_eq!(code(&output), 0, "{}", text(&output.stderr));
        sidecar(&dir, name)["battle"]["side_colours"]
            .as_array()
            .expect("a colour per side")
            .iter()
            .map(|c| c.as_str().unwrap().to_string())
            .collect()
    };
    // Rome against Rome: the primary, then the secondary.
    assert_eq!(
        colours("tests/scenarios/idle_1000.json5", "rome_rome"),
        ["#b03a2e", "#e0c060"]
    );
    // Rome against Greece: each its own primary.
    assert_eq!(
        colours("tests/scenarios/ai_skirmish_300.json5", "rome_greece"),
        ["#b03a2e", "#3a6fb0"]
    );
}

/// A picture is tied to a state: the sidecar's hash is the one `il_cli run`
/// prints for that tick, and with `--ai` the one `autoresolve` records; a
/// capture of that recording at the same tick is the same battle.
#[test]
fn a_captures_state_hash_is_the_headless_tools_hash() {
    let scenario = "tests/scenarios/mixed_cohort.json5";
    let dir = out_dir("hash");
    let out = dir.to_str().expect("a UTF-8 path");
    let hash_of = |name: &str| {
        sidecar(&dir, name)["battle"]["state_hash"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let common = ["--tick", "450", "--out", out, "--adapter", "software"];

    // As written: the scripted commands, no engine player.
    let output = shot(&[&[scenario, "--name", "scripted"], &common[..]].concat());
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let mut sink = Vec::new();
    let hashes = run(
        &RunOptions {
            hash_every: 450,
            content_root: root().join("game"),
            ..RunOptions::new(root().join(scenario), 450)
        },
        &mut sink,
    )
    .expect("il_cli run");
    assert_eq!(
        hash_of("scripted"),
        hashes.last().expect("a hash").1.to_string()
    );

    // With the engine on player 1: the recording `autoresolve` writes.
    let replay = dir.join("mixed.ilrp");
    autoresolve(
        &AutoresolveOptions {
            scenario: root().join(scenario),
            max_ticks: Some(450),
            threads: 1,
            report: Some(dir.join("result.json")),
            content_root: root().join("game"),
            mods: Vec::new(),
            ai: AiPlayers::Players(vec![PlayerId(1)]),
            record_replay: Some(replay.clone()),
        },
        &mut sink,
    )
    .expect("autoresolve");
    let recorded = il_save::Replay::from_bytes(&il_save::read(&replay).expect("the replay").body)
        .expect("a replay body");
    let output = shot(&[&[scenario, "--name", "engine", "--ai", "1"], &common[..]].concat());
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    assert_eq!(hash_of("engine"), recorded.hashes[449].to_string());
    assert_ne!(
        hash_of("engine"),
        hash_of("scripted"),
        "the engine fights differently"
    );

    // The recording itself, drawn at the same tick.
    let replay_arg = replay.to_str().unwrap();
    let output = shot(&[&["--replay", replay_arg, "--name", "replayed"], &common[..]].concat());
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let (engine, replayed) = (sidecar(&dir, "engine"), sidecar(&dir, "replayed"));
    assert_eq!(replayed["source"]["from"], "replay");
    assert_eq!(engine["source"]["from"], "scenario");
    assert_eq!(
        replayed["battle"], engine["battle"],
        "the same battle, the same picture"
    );
    assert_eq!(replayed["coverage"], engine["coverage"]);
    assert_eq!(engine["source"]["seed"], 3040);

    // A tick the recording does not hold is out of reach (the line's fault).
    let output = shot(&[
        "--replay",
        replay_arg,
        "--tick",
        "451",
        "--out",
        out,
        "--adapter",
        "software",
        "--json",
    ]);
    assert_eq!(code(&output), 2);
    assert_eq!(
        envelope(&output)["diagnostics"][0]["code"],
        "capture.tick_out_of_reach"
    );
}

/// PRD R-10: with no adapter the command says so with its own exit code
/// and draws nothing.
#[test]
fn a_machine_without_an_adapter_exits_3_and_writes_nothing() {
    let dir = out_dir("hidden");
    let out = dir.to_str().unwrap();
    let line = [
        "tests/scenarios/ai_skirmish_300.json5",
        "--tick",
        "5",
        "--out",
        out,
        "--json",
    ];
    for (adapter, hide) in [
        ("auto", "all"),
        ("software", "all"),
        ("gpu", "all"),
        ("gpu", "gpu"),
    ] {
        let output = shot_with(&[&line[..], &["--adapter", adapter]].concat(), Some(hide));
        assert_eq!(code(&output), 3, "--adapter {adapter}, {hide} hidden");
        let envelope = envelope(&output);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["diagnostics"][0]["code"], "cli.capability_missing");
        assert!(!dir.exists(), "nothing is written without an adapter");
    }
    // With only the hardware hidden, `auto` falls back to the software one.
    let output = shot_with(&[&line[..], &["--adapter", "auto"]].concat(), Some("gpu"));
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    assert_eq!(envelope(&output)["data"]["adapter"]["kind"], "software");
}

/// `--ui` (T4-031): the battle's panels over the world, drawn by the
/// application itself around the battle paused at the tick. The picture is
/// of the same state as the plain capture of that tick, the sidecar counts
/// the widgets, and a list may ask for it too.
#[test]
fn a_capture_with_the_ui_is_the_applications_own_frame() {
    let dir = out_dir("ui");
    let out = dir.to_str().unwrap();
    let scenario = "tests/scenarios/bands/melee_hoplites_vs_hastati.json5";
    let draw = |name: &str, more: &[&str]| {
        let line = [
            &[scenario, "--tick", "40", "--name", name, "--out", out][..],
            &["--camera", "{fit: 'armies', margin_m: 20}"][..],
            &["--adapter", "software", "--json"][..],
            more,
        ]
        .concat();
        let output = shot(&line);
        assert_eq!(code(&output), 0, "{name}: {}", text(&output.stderr));
        envelope(&output);
        sidecar(&dir, name)
    };
    let plain = draw("plain", &[]);
    let with_ui = draw("with_ui", &["--ui"]);
    for side in [&plain, &with_ui] {
        let problems = il_data::schema::validate_free(CAPTURE_SCHEMA, side);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(side["kind"], "battle");
        assert_eq!(side["source"]["from"], "scenario");
        assert_eq!(side["battle"]["tick"], 40);
    }
    assert_eq!(plain["ui"], false);
    assert_eq!(with_ui["ui"], true);
    assert_eq!(
        plain["battle"]["state_hash"], with_ui["battle"]["state_hash"],
        "the same state of the battle"
    );
    assert_eq!(plain["battle"]["world"], with_ui["battle"]["world"]);
    assert!(plain.get("widgets").is_none());
    // The casualties line, the card of the player's regiment, the HUD and
    // the minimap at the least.
    assert!(count(&with_ui["widgets"]) >= 15, "{}", with_ui["widgets"]);
    // The player commands side 0, so the fog is that side's.
    assert_eq!(with_ui["battle"]["observer"], 0);
    // The pictures differ where the panels are: the top right corner holds
    // the HUD.
    let corner = |name: &str| {
        let (width, _, pixels) = decode(&dir.join(format!("{name}.png")));
        let mut sum = 0u64;
        for y in 8..48 {
            for x in (width - 170)..(width - 10) {
                let at = ((y * width + x) * 4) as usize;
                sum +=
                    u64::from(pixels[at]) + u64::from(pixels[at + 1]) + u64::from(pixels[at + 2]);
            }
        }
        sum
    };
    assert!(
        corner("with_ui") < corner("plain") / 2,
        "the HUD's dark panel is in the corner of the UI capture"
    );
    // Nothing of the application's own is left beside the pictures.
    let left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with(".png") && !n.ends_with(".json"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// What cannot be drawn as asked stops the command before anything runs;
/// a capture that fails a check is still written and exits 1.
#[test]
fn refusals_exit_2_and_a_failed_check_exits_1_with_its_files() {
    let dir = out_dir("refused");
    let out = dir.to_str().unwrap();
    let scenario = "tests/scenarios/ai_skirmish_300.json5";
    let refused = |args: &[&str], expected: &str| {
        let output = shot(&[args, &["--out", out, "--adapter", "software", "--json"]].concat());
        assert_eq!(code(&output), 2, "{args:?}: {}", text(&output.stderr));
        let envelope = envelope(&output);
        assert_eq!(envelope["diagnostics"][0]["code"], expected, "{args:?}");
        assert!(
            envelope["diagnostics"][0]["hint"].is_string(),
            "{args:?}: a hint"
        );
    };
    // The panels are the local player's: another side's view of them is
    // not a thing the application has.
    refused(
        &[scenario, "--tick", "5", "--ui", "--observer", "1"],
        "capture.ui_unsupported",
    );
    refused(
        &[
            scenario,
            "--tick",
            "5",
            "--camera",
            "{fit: 'army', side: 9}",
        ],
        "capture.bad_camera",
    );
    refused(
        &[scenario, "--tick", "5", "--overlay", "fog"],
        "capture.bad_list",
    );
    refused(&["no_such.json5", "--tick", "5"], "cli.not_found");
    refused(
        &[scenario, "--tick", "5", "--content-root", "no/such/game"],
        "cli.not_found",
    );
    refused(&[scenario], "cli.bad_argument");
    refused(&[scenario, "--tick", "x"], "cli.usage");
    assert!(!dir.exists(), "a refused capture writes nothing");

    // A camera that looks at nothing: the image is blank, the check fails,
    // the files are there to be read.
    let output = shot(&[
        scenario,
        "--tick",
        "5",
        "--name",
        "nowhere",
        "--camera",
        "{center: {x: -5000, y: -5000}, zoom: 10}",
        "--size",
        "320x200",
        "--out",
        out,
        "--adapter",
        "software",
        "--json",
    ]);
    assert_eq!(code(&output), 1, "{}", text(&output.stderr));
    let envelope = envelope(&output);
    let diagnostics = envelope["diagnostics"].as_array().unwrap();
    assert_eq!(
        diagnostics.len(),
        1,
        "only the blank check fails: {diagnostics:?}"
    );
    assert_eq!(diagnostics[0]["code"], "check.capture_blank");
    assert!(
        diagnostics[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("nowhere.json")
    );
    let side = sidecar(&dir, "nowhere");
    assert_eq!(side["coverage"], 0.0);
    assert_eq!(side["size"], serde_json::json!([320, 200]));
    assert_eq!(count(&side["battle"]["world"]["in_view_soldiers"]), 0);
    assert!(dir.join("nowhere.png").is_file());

    // Without `--json` the same run speaks in lines on standard output.
    let output = shot(&[
        scenario,
        "--tick",
        "5",
        "--name",
        "plain",
        "--out",
        out,
        "--adapter",
        "software",
    ]);
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.starts_with("shot plain: 1280x800, tick 5, "),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 shot(s), 0 check(s) failed; drawn by "),
        "{stdout}"
    );
}

/// The task's last clause: the same captures on the machine's hardware
/// adapter give the software adapter's sidecars, field for field, except
/// the adapter, the coverage and the image's path. CI runners have no
/// hardware adapter; there the command exits 3 and nothing is compared.
#[test]
fn the_hardware_adapter_agrees_with_the_software_one_where_there_is_one() {
    let dir = out_dir("gpu");
    let output = shot(&[
        "--list",
        "game/shots.json5",
        "--out",
        dir.to_str().unwrap(),
        "--adapter",
        "gpu",
    ]);
    if code(&output) == 3 {
        eprintln!("no hardware adapter on this machine: nothing compared");
        return;
    }
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let (software_dir, _) = flagship();
    for name in FLAGSHIP {
        let strip = |mut side: Value| {
            let fields = side.as_object_mut().expect("a sidecar");
            assert!(fields.remove("adapter").is_some());
            assert!(fields.remove("coverage").is_some());
            assert!(fields.remove("image").is_some());
            side
        };
        let hardware = sidecar(&dir, name);
        assert_eq!(hardware["adapter"]["kind"], "gpu", "{name}");
        assert!(hardware["coverage"].as_f64().unwrap() > 0.0, "{name}");
        assert_eq!(
            strip(hardware),
            strip(sidecar(software_dir, name)),
            "{name}"
        );
    }
}
