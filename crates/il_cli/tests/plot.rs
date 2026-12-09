//! `il_cli plot` (T4-013, REQ-AGT-012): a picture of a battle without a
//! GPU. A plot of `valley_crossing_skirmish` at tick 2,000 has a rectangle
//! for every living regiment where `il_cli inspect` says the regiment is
//! (the sidecar is read, and the PNG's pixels looked at); the bytes of the
//! tick-0 plot are the same on every platform (one committed checksum); a
//! strip lays its frames side by side; a fog hides what its player's sides
//! do not see.

// A reader of the sidecar turns metres into pixels with floats, as its
// schema says to; nothing here feeds a simulation.
#![allow(clippy::float_arithmetic)]

use std::path::{Path, PathBuf};
use std::process::Command;

use il_cli::autoresolve::AiPlayers;
use il_cli::inspect::{InspectOptions, inspect};
use il_cli::observe::Detail;
use il_cli::plot::{PlotOptions, Plotted, SIDE_COLOURS, plot};
use serde_json::Value;

const PLOT_SCHEMA: &str = include_str!("../../../docs/schemas/plot.schema.json");
const VALLEY: &str = "tests/scenarios/valley_crossing_skirmish.json5";

/// FNV-1a of the PNG `il_cli plot tests/scenarios/valley_crossing_skirmish.json5
/// --at-tick 0 --width 1024` writes: the same bytes on Windows and on
/// Linux, since the picture is drawn with integers from the setup alone.
const VALLEY_TICK_0_CHECKSUM: &str = "023d1b640d3b810f";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("plot_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn options(scenario: &str, at_tick: u32, out: PathBuf) -> PlotOptions {
    PlotOptions {
        scenario: root().join(scenario),
        at_tick,
        out,
        width: 1024,
        strip: 1,
        paths: Vec::new(),
        fog: None,
        ai: AiPlayers::parse("none").unwrap(),
        threads: 1,
        content_root: root().join("game"),
        mods: Vec::new(),
    }
}

/// A plot made in process, with its sidecar (checked against the schema)
/// and its pixels.
struct Made {
    plotted: Plotted,
    sidecar: Value,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

impl Made {
    fn pixel(&self, x: i64, y: i64) -> Option<[u8; 3]> {
        if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) {
            return None;
        }
        let i = (y as usize * self.width as usize + x as usize) * 4;
        Some([self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]])
    }
}

fn make(opts: &PlotOptions) -> Made {
    let mut text = Vec::new();
    let plotted = plot(opts, &mut text).unwrap_or_else(|e| panic!("{e:#}"));
    let sidecar: Value =
        serde_json::from_str(&std::fs::read_to_string(&plotted.sidecar).unwrap()).unwrap();
    let problems = il_data::schema::validate_free(PLOT_SCHEMA, &sidecar);
    assert!(problems.is_empty(), "{problems:?}");
    let bytes = std::fs::read(&plotted.image).unwrap();
    assert_eq!(il_cli::plot::checksum(&bytes), plotted.checksum);
    assert_eq!(sidecar["checksum"], plotted.checksum);
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!((info.width, info.height), (plotted.width, plotted.height));
    assert_eq!(sidecar["width"], info.width);
    assert_eq!(sidecar["height"], info.height);
    rgba.truncate(info.buffer_size());
    Made {
        plotted,
        sidecar,
        rgba,
        width: info.width,
        height: info.height,
    }
}

/// The pixel of a world point, by the rule the sidecar's schema states.
fn pixel_of(sidecar: &Value, frame: &Value, pos: &Value) -> (i64, i64) {
    let number = |v: &Value| v.as_f64().unwrap();
    let (map_w, map_h) = (
        number(&sidecar["map"]["size"][0]),
        number(&sidecar["map"]["size"][1]),
    );
    let (frame_w, frame_h) = (
        number(&sidecar["frame_size"][0]),
        number(&sidecar["frame_size"][1]),
    );
    let x = (number(&pos[0]) / map_w * frame_w).floor() as i64;
    let y = ((map_h - number(&pos[1])) / map_h * frame_h).floor() as i64;
    (frame["origin"][0].as_i64().unwrap() + x, y)
}

/// T4-013's Done-when: at tick 2,000 of the Valley Crossing skirmish every
/// living regiment of `inspect`'s observation has a rectangle in the plot,
/// at the observation's position and in its side's colour.
#[test]
fn every_living_regiment_has_a_rectangle_where_inspect_says_it_is() {
    let dir = scratch("valley_2000");
    let made = make(&options(VALLEY, 2_000, dir.join("valley.png")));
    let mut text = Vec::new();
    let inspected = inspect(
        &InspectOptions {
            scenario: root().join(VALLEY),
            at_tick: 2_000,
            every: None,
            ai: AiPlayers::parse("none").unwrap(),
            detail: Detail::Regiments,
            max_soldiers: 2_000,
            events: false,
            trace: Vec::new(),
            out: Some(dir.join("inspect")),
            threads: 1,
            content_root: root().join("game"),
            mods: Vec::new(),
        },
        &mut text,
    )
    .unwrap_or_else(|e| panic!("{e:#}"));
    let observation: Value = serde_json::from_str(
        std::fs::read_to_string(dir.join("inspect/observations.jsonl"))
            .unwrap()
            .lines()
            .next()
            .unwrap(),
    )
    .unwrap();

    let frames = made.sidecar["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 1);
    let frame = &frames[0];
    assert_eq!(frame["tick"], 2_000);
    assert_eq!(frame["hash"], inspected.hash.to_string());
    assert_eq!(made.plotted.frames, [(2_000, inspected.hash)]);
    assert_eq!(made.sidecar["map"], observation["map"]);
    let drawn = frame["regiments"].as_array().unwrap();
    let seen = observation["regiments"].as_array().unwrap();
    assert_eq!(drawn.len(), seen.len());
    let mut living = 0;
    for regiment in seen {
        let row = drawn
            .iter()
            .find(|d| d["id"] == regiment["id"])
            .unwrap_or_else(|| panic!("regiment {} is not in the sidecar", regiment["id"]));
        for key in ["side", "pos", "facing", "strength"] {
            assert_eq!(
                row[key], regiment[key],
                "regiment {}: {key}",
                regiment["id"]
            );
        }
        if regiment["strength"] == 0 {
            assert_eq!(row["drawn"], "none");
            assert!(row["bounds"].is_null());
            continue;
        }
        living += 1;
        // Nobody routs in the first 2,000 ticks of this battle.
        assert_eq!(row["drawn"], "rect", "regiment {}", regiment["id"]);
        let side = regiment["side"].as_u64().unwrap() as usize;
        let colour = SIDE_COLOURS[side];
        assert_eq!(row["colour"], serde_json::json!(colour));
        // The anchor is the middle of the front rank: its pixel lies within
        // the rectangle's bounds (a pixel of slack for the rounding of a
        // turned corner).
        let b: Vec<i64> = row["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        let (x, y) = pixel_of(&made.sidecar, frame, &regiment["pos"]);
        assert!(
            (b[0] - 1..=b[2] + 1).contains(&x) && (b[1] - 1..=b[3] + 1).contains(&y),
            "regiment {}: its anchor's pixel ({x}, {y}) is outside {b:?}",
            regiment["id"]
        );
        // The rectangle is a regiment's size: 81 men in four ranks are a
        // few pixels at 1,024 pixels for 1,200 m, not a blot.
        assert!(b[2] - b[0] < 60 && b[3] - b[1] < 60, "{b:?}");
        assert_eq!(row["corners"].as_array().unwrap().len(), 4);
        // And it is painted: its side's colour is inside the bounds.
        let painted = (b[1]..=b[3])
            .flat_map(|py| (b[0]..=b[2]).map(move |px| (px, py)))
            .filter(|(px, py)| made.pixel(*px, *py) == Some(colour))
            .count();
        assert!(
            painted >= 2,
            "regiment {}: {painted} pixels",
            regiment["id"]
        );
    }
    assert!(living >= 4, "{living} living regiments");
    // Two sides, two colours, both in the picture.
    for colour in &SIDE_COLOURS[..2] {
        assert!(made.rgba.chunks(4).any(|p| p[..3] == *colour));
    }
}

/// The bytes of a tick-0 plot are the same on Windows and on Linux: both
/// CI jobs compare them with one committed checksum. (Until T4-053 a
/// later tick could not be compared, the sim's results then differing
/// between the two from the first tick, PRD OQ-12; tick 0 stays the one
/// held here.) A second plot gives the same bytes again.
#[test]
fn the_tick_0_plot_has_the_committed_checksum_on_every_platform() {
    let dir = scratch("valley_0");
    let first = make(&options(VALLEY, 0, dir.join("a.png")));
    let second = make(&options(VALLEY, 0, dir.join("b.png")));
    assert_eq!(first.plotted.checksum, second.plotted.checksum);
    assert_eq!(first.rgba, second.rgba);
    assert_eq!((first.width, first.height), (1024, 768));
    assert_eq!(
        first.plotted.checksum, VALLEY_TICK_0_CHECKSUM,
        "the tick-0 plot changed, or differs on this platform"
    );
    // The picture is of the map: more than a few colours, the river among
    // them, and the tick's plate in the corner.
    let mut colours: Vec<[u8; 3]> = first.rgba.chunks(4).map(|p| [p[0], p[1], p[2]]).collect();
    colours.sort_unstable();
    colours.dedup();
    assert!(colours.len() > 20, "{} colours", colours.len());
    // The river: blue, whatever shade the height under it gives.
    assert!(
        colours.iter().any(|c| c[2] > c[0] + 40 && c[2] > c[1] + 20),
        "no river"
    );
}

/// `--strip K`: K frames at equal steps, left to right, each with its own
/// tick, hash and origin; `--fog` draws an enemy only as its viewer knows
/// it; `--path` is accepted for a regiment of the battle.
#[test]
fn a_strip_under_a_fog_shows_each_moment_as_the_player_knew_it() {
    let dir = scratch("strip");
    let mut opts = options(
        "tests/scenarios/phases_all_four.json5",
        3_600,
        dir.join("s.png"),
    );
    opts.width = 400;
    opts.strip = 3;
    opts.fog = Some(1);
    opts.paths = vec![0, 2];
    let made = make(&opts);
    let frames = made.sidecar["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 3);
    assert_eq!(made.sidecar["frame_size"], serde_json::json!([400, 300]));
    assert_eq!(made.sidecar["fog"], 1);
    assert_eq!(made.sidecar["paths"], serde_json::json!([0, 2]));
    assert_eq!((made.width, made.height), (3 * 400 + 2 * 4, 300));
    let ticks: Vec<u64> = frames.iter().map(|f| f["tick"].as_u64().unwrap()).collect();
    assert_eq!(ticks, [1_200, 2_400, 3_600]);
    for (i, frame) in frames.iter().enumerate() {
        assert_eq!(frame["origin"], serde_json::json!([i * 404, 0]));
        let regiments = frame["regiments"].as_array().unwrap();
        assert_eq!(regiments.len(), 3);
        // The player's own regiment (the velites, side 1) is always drawn.
        let own = &regiments[2];
        assert_eq!(own["side"], 1);
        assert!(own["drawn"] == "rect" || own["drawn"] == "dots", "{own}");
        // Every drawn thing lies in its own frame.
        for r in regiments {
            if let Some(b) = r["bounds"].as_array() {
                let x0 = b[0].as_i64().unwrap();
                assert!(x0 >= i as i64 * 404 - 8 && x0 < (i as i64 + 1) * 404, "{r}");
            }
        }
    }
    // At tick 1,200 the hastati are still far to the south: the velites
    // see at most one of them, and what they do not see is no rectangle.
    let early: Vec<&str> = frames[0]["regiments"].as_array().unwrap()[..2]
        .iter()
        .map(|r| r["drawn"].as_str().unwrap())
        .collect();
    assert!(
        early.iter().any(|d| *d == "mark" || *d == "none"),
        "{early:?}"
    );
    // Without the fog the same moment draws both.
    let mut open = options(
        "tests/scenarios/phases_all_four.json5",
        1_200,
        dir.join("open.png"),
    );
    open.width = 400;
    let open = make(&open);
    let all = open.sidecar["frames"][0]["regiments"].as_array().unwrap();
    assert!(all.iter().all(|r| r["drawn"] == "rect"), "{all:?}");
    assert_eq!(open.sidecar["frames"][0]["hash"], frames[0]["hash"]);
    // The fog shades: the fogged frame is darker than the open one.
    let light = |rgba: &[u8], width: u32, cols: std::ops::Range<u32>| -> u64 {
        rgba.chunks(4)
            .enumerate()
            .filter(|(i, _)| cols.contains(&(*i as u32 % width)))
            .map(|(_, p)| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
            .sum()
    };
    assert!(light(&made.rgba, made.width, 0..400) < light(&open.rgba, open.width, 0..400));
}

/// What `plot` and `inspect` refuse is refused as a bad argument, exit
/// code 2, before a battle is stepped.
#[test]
fn bad_arguments_are_refused_with_exit_code_2() {
    let dir = scratch("refused");
    let out = dir.join("x.png");
    let out = out.to_str().unwrap();
    let run = |args: &[&str]| -> (Option<i32>, Value) {
        let output = Command::new(env!("CARGO_BIN_EXE_il_cli"))
            .current_dir(root())
            .args(args)
            .arg("--json")
            .output()
            .expect("il_cli runs");
        let envelope = serde_json::from_slice(&output.stdout).expect("one envelope");
        (output.status.code(), envelope)
    };
    let plots: [&[&str]; 6] = [
        &["--strip", "0"],
        &["--strip", "17"],
        &["--at-tick", "2", "--strip", "3"],
        &["--width", "10"],
        &["--fog", "9"],
        &["--path", "99"],
    ];
    for extra in plots {
        let mut args = vec!["plot", VALLEY, "--out", out];
        if !extra.contains(&"--at-tick") {
            args.extend(["--at-tick", "100"]);
        }
        args.extend(extra);
        let (exit, envelope) = run(&args);
        assert_eq!(exit, Some(2), "{extra:?}: {envelope}");
        assert_eq!(
            envelope["diagnostics"][0]["code"], "cli.bad_argument",
            "{extra:?}"
        );
        assert!(!Path::new(out).exists(), "{extra:?} wrote a picture");
    }
    let inspects: [&[&str]; 4] = [
        &["--every", "0"],
        &["--detail", "everything"],
        &["--trace", "soldier", "3"],
        &["--trace", "regiment", "99"],
    ];
    for extra in inspects {
        let mut args = vec![
            "inspect",
            VALLEY,
            "--at-tick",
            "100",
            "--out",
            dir.to_str().unwrap(),
        ];
        args.extend(extra);
        let (exit, envelope) = run(&args);
        assert_eq!(exit, Some(2), "{extra:?}: {envelope}");
        assert_eq!(
            envelope["diagnostics"][0]["code"], "cli.bad_argument",
            "{extra:?}"
        );
    }
    let (exit, envelope) = run(&[
        "plot",
        "tests/scenarios/nothing.json5",
        "--at-tick",
        "0",
        "--out",
        out,
    ]);
    assert_eq!(exit, Some(2));
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.not_found");
}
