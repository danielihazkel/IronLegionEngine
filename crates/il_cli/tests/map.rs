//! `il_cli map` on the built binary (T4-043, REQ-AGT-032, Agent Interface
//! Spec §8.4): `map apply` on the flagship's script writes the committed
//! map and heightmap byte for byte; `map check` prints the editor's
//! diagnostic for a script that leaves a side without a deployment zone,
//! and fails on it when warnings are denied, or when no zone is left at
//! all; a fault in a script is exit code 1 with the operation's line;
//! `map plot` draws the zones, the deployment polygons and the nav preview
//! where its sidecar says, the same bytes on every system.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const SIDECAR_SCHEMA: &str = include_str!("../../../docs/schemas/map-plot.schema.json");
const VALLEY_SCRIPT: &str = "game/maps_src/valley_crossing.json5";

/// FNV-1a of the PNG `il_cli map plot rome:valley_crossing` writes at the
/// default width: drawn with integers from the map alone, so the same
/// bytes on Windows and on Linux.
const VALLEY_CHECKSUM: &str = "2aa5fc0dde9dca70";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("map_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A mod folder that builds on the game, for a map to be saved into.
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
    assert_eq!(value["command"], args[..2].join(" "));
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

/// A script file in `dir`: a new 400 x 300 map with `ops`.
fn script(dir: &Path, name: &str, ops: &str) -> String {
    let path = dir.join(name);
    std::fs::write(
        &path,
        format!(
            "{{\n  map: {{ new: {{ id: \"edt:t\", size: [400, 300] }} }},\n  ops: [\n{ops}\n  ],\n}}\n"
        ),
    )
    .unwrap();
    path.to_str().unwrap().to_string()
}

/// T4-043 done-when: the flagship's script, applied by the command, makes
/// the committed map and heightmap byte for byte.
#[test]
fn apply_writes_the_committed_valley_crossing() {
    let out = scratch_mod("apply");
    let out_arg = out.to_str().unwrap();
    let e = envelope(&["map", "apply", VALLEY_SCRIPT, "--out", out_arg], 0);
    assert!(e["diagnostics"].as_array().unwrap().is_empty(), "{e}");
    let d = &e["data"];
    assert_eq!(d["map"], "rome:valley_crossing");
    assert_eq!(d["script"], VALLEY_SCRIPT);
    assert_eq!(d["operations"], 15);
    assert_eq!(d["size_mm"], serde_json::json!([1_200_000, 900_000]));
    assert_eq!(d["deployment"], serde_json::json!([0, 1]));
    assert_eq!(d["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        text(&out.join("content/maps/valley_crossing.json5")),
        text(&root().join("game/content/maps/valley_crossing.json5")),
        "run `il_cli map apply {VALLEY_SCRIPT} --out game`"
    );
    assert_eq!(
        std::fs::read(out.join("assets/maps/valley_crossing.hgt")).unwrap(),
        std::fs::read(root().join("game/assets/maps/valley_crossing.hgt")).unwrap(),
    );

    // The text mode says what it wrote, as `genmap` does.
    let again = il_cli(&["map", "apply", VALLEY_SCRIPT, "--out", out_arg]);
    let printed = String::from_utf8(again.stdout).unwrap();
    assert!(again.status.success(), "{printed}");
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 3, "{printed}");
    assert!(lines[0].starts_with("wrote ") && lines[0].contains("valley_crossing.json5 ("));
    assert!(lines[1].starts_with("wrote ") && lines[1].contains("valley_crossing.hgt ("));
    assert_eq!(lines[2], "rome:valley_crossing: 15 operations applied");

    // A map of the content is not a script to apply.
    let e = envelope(
        &["map", "apply", "rome:valley_crossing", "--out", out_arg],
        2,
    );
    assert_eq!(codes(&e), [("error".into(), "cli.bad_argument".into())]);
}

/// T4-043 done-when: a script with a deployment side missing draws the
/// editor's diagnostic from `map check`; denied warnings make it fail, and
/// a map with no deployment zone at all fails outright and is not saved.
#[test]
fn check_reports_a_missing_deployment_side() {
    let dir = scratch_mod("check");
    let one_side = script(
        &dir,
        "one_side.json5",
        "    { op: \"delete\", feature: { kind: \"deployment\", index: 1 } },",
    );
    let e = envelope(&["map", "check", &one_side], 0);
    assert_eq!(
        codes(&e),
        [("warning".into(), "map.no_deployment_zone".into())]
    );
    let d = &e["diagnostics"][0];
    assert_eq!(d["field"], "reinforcement_edges[1]");
    assert!(
        d["file"].as_str().unwrap().ends_with("one_side.json5"),
        "{d}"
    );
    assert_eq!(e["data"]["deployment"], serde_json::json!([0]));
    assert_eq!(e["data"]["warnings"], 1);

    let e = envelope(&["map", "check", &one_side, "--deny-warnings"], 1);
    assert_eq!(
        codes(&e),
        [
            ("warning".into(), "map.no_deployment_zone".into()),
            ("error".into(), "check.warnings_denied".into())
        ]
    );

    let no_side = script(
        &dir,
        "no_side.json5",
        "    { op: \"delete\", feature: { kind: \"deployment\", index: 0 } },\n    { op: \"delete\", feature: { kind: \"deployment\", index: 0 } },",
    );
    let e = envelope(&["map", "check", &no_side], 1);
    let errors: Vec<&Value> = e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["severity"] == "error")
        .collect();
    assert_eq!(errors.len(), 1, "{e}");
    assert_eq!(errors[0]["field"], "deployment");
    let e = envelope(
        &["map", "apply", &no_side, "--out", dir.to_str().unwrap()],
        1,
    );
    assert_eq!(e["data"]["files"], serde_json::json!([]));
    assert!(!dir.join("content/maps/t.json5").exists(), "nothing saved");

    // The text names the code, the script and the field.
    let printed = String::from_utf8(il_cli(&["map", "check", &one_side]).stdout).unwrap();
    assert!(
        printed.contains("warning[map.no_deployment_zone]")
            && printed.contains("reinforcement_edges[1]")
            && printed.contains("edt:t: 0 errors, 1 warnings"),
        "{printed}"
    );

    // A map of the content is checked by its id; the flagship's are clean.
    for id in ["rome:valley_crossing", "rome:test_field"] {
        let e = envelope(&["map", "check", id, "--deny-warnings"], 0);
        assert!(e["diagnostics"].as_array().unwrap().is_empty(), "{id}: {e}");
        assert_eq!(e["data"]["script"], Value::Null);
    }
}

/// T5-085's Done when: a ridge that rises to the north edge is where an
/// army the engine plays would defend, its back to the edge, and `map
/// check` says so; the same ridge with its crest 60 m inside is fine.
#[test]
fn check_warns_of_high_ground_at_the_edge() {
    let dir = scratch_mod("high_ground");
    let ridge = |name: &str, y: u32| {
        script(
            &dir,
            name,
            &format!(
                "    {{ op: \"ridge\", points: [[100, {y}], [300, {y}]], radius: 120, height: 20 }},"
            ),
        )
    };
    let at_the_edge = ridge("edge.json5", 300);
    let e = envelope(&["map", "check", &at_the_edge], 0);
    let warned = ("warning".to_string(), "map.high_ground_on_edge".to_string());
    assert_eq!(codes(&e), [warned.clone(), warned.clone()]);
    for (n, d) in e["diagnostics"].as_array().unwrap().iter().enumerate() {
        assert_eq!(d["field"], format!("deployment[{n}]"));
        let message = d["message"].as_str().unwrap();
        // The radius, the edge and the limit are in the message.
        for part in ["within 200 m", "North edge", "the limit is 40 m"] {
            assert!(message.contains(part), "{message}");
        }
        assert!(!d["hint"].as_str().unwrap_or("").is_empty(), "{d}");
    }
    assert_eq!(e["data"]["warnings"], 2);
    envelope(&["map", "check", &at_the_edge, "--deny-warnings"], 1);

    // Sixty metres inside, the line has room behind it.
    let inside = ridge("inside.json5", 240);
    let e = envelope(&["map", "check", &inside, "--deny-warnings"], 0);
    assert!(e["diagnostics"].as_array().unwrap().is_empty(), "{e}");
    // Thirty is too near.
    let near = ridge("near.json5", 270);
    let e = envelope(&["map", "check", &near], 0);
    assert_eq!(codes(&e), [warned.clone(), warned]);
    // Flat ground has no high ground: the map as `new` makes it is clean.
    let flat = script(&dir, "flat.json5", "");
    let e = envelope(&["map", "check", &flat, "--deny-warnings"], 0);
    assert!(e["diagnostics"].as_array().unwrap().is_empty(), "{e}");
}

/// A script's fault is a fault of the game's files: exit code 1, the code,
/// the file and the line of the operation; an unknown map or a missing file
/// is the invocation's, exit code 2.
#[test]
fn a_fault_in_a_script_is_exit_1_with_its_line() {
    let dir = scratch_mod("faults");
    let unknown_zone = script(
        &dir,
        "unknown_zone.json5",
        "    { op: \"hill\", at: [100, 100], radius: 60, height: 5 },\n    { op: \"polygon\", zone: \"rome:jungle\", points: [[10, 10], [60, 10], [60, 60]] },",
    );
    let e = envelope(&["map", "check", &unknown_zone], 1);
    assert_eq!(codes(&e), [("error".into(), "map.script_op".into())]);
    let d = &e["diagnostics"][0];
    assert_eq!(d["line"], 5, "{d}");
    assert!(d["file"].as_str().unwrap().ends_with("unknown_zone.json5"));
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .contains("operation 2 (`polygon`)")
    );
    assert!(d["hint"].is_string(), "the code's hint travels with it");

    let not_a_script = script(&dir, "not_a_script.json5", "    { op: \"lake\" },");
    let e = envelope(&["map", "check", &not_a_script], 1);
    assert_eq!(codes(&e), [("error".into(), "map.script_invalid".into())]);

    let e = envelope(&["map", "check", "rome:atlantis"], 2);
    assert_eq!(codes(&e), [("error".into(), "cli.bad_argument".into())]);
    let e = envelope(&["map", "check", "maps_src/absent.json5"], 2);
    assert_eq!(codes(&e), [("error".into(), "cli.not_found".into())]);
}

fn pixel(rgba: &[u8], width: u32, x: i64, y: i64) -> [u8; 3] {
    let i = (y as usize * width as usize + x as usize) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// `map plot`: the picture has what its sidecar says where it says, and
/// its bytes are the committed checksum's on every system.
#[test]
fn plot_draws_the_deployment_zones_and_the_nav_preview() {
    let dir = scratch("plot");
    let png_path = dir.join("valley.png");
    let e = envelope(
        &[
            "map",
            "plot",
            "rome:valley_crossing",
            "--out",
            png_path.to_str().unwrap(),
        ],
        0,
    );
    let d = &e["data"];
    assert_eq!(
        (d["width"].as_u64(), d["height"].as_u64()),
        (Some(1024), Some(768))
    );
    assert_eq!(d["checksum"], VALLEY_CHECKSUM);
    let bytes = std::fs::read(&png_path).unwrap();
    assert_eq!(il_cli::plot::checksum(&bytes), VALLEY_CHECKSUM);

    let sidecar: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("valley.json")).unwrap()).unwrap();
    let problems = il_data::schema::validate_free(SIDECAR_SCHEMA, &sidecar);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(sidecar["map"], "rome:valley_crossing");
    assert_eq!(sidecar["image"], "valley.png");
    assert_eq!(sidecar["checksum"], VALLEY_CHECKSUM);
    assert_eq!(sidecar["size_mm"], serde_json::json!([1_200_000, 900_000]));

    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!((info.width, info.height), (1024, 768));

    // A deployment zone per side, outlined in the side's colour: side 0 in
    // the south (the picture's bottom), side 1 in the north.
    let zones = sidecar["deployment"].as_array().unwrap();
    assert_eq!(zones.len(), 2);
    for zone in zones {
        let side = zone["side"].as_u64().unwrap() as usize;
        let b: Vec<i64> = zone["bounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(zone["polygon"].as_array().unwrap().len(), 4);
        assert!(if side == 0 { b[1] > 384 } else { b[3] < 384 }, "{b:?}");
        let colour = il_cli::plot::SIDE_COLOURS[side];
        for (x, y) in [(b[0], b[1]), (b[2], b[3]), ((b[0] + b[2]) / 2, b[1])] {
            assert_eq!(pixel(&rgba, 1024, x, y), colour, "side {side} at {x},{y}");
        }
    }
    // The reinforcement edges: a band along the bottom and one along the top.
    let edges = sidecar["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 2);
    assert_eq!(edges[0]["edge"], "south");
    assert_eq!(pixel(&rgba, 1024, 300, 767), il_cli::plot::SIDE_COLOURS[0]);
    assert_eq!(pixel(&rgba, 1024, 300, 0), il_cli::plot::SIDE_COLOURS[1]);

    // The nav preview: the river is closed, the forest and the marsh cost
    // more, and the 8 m bridge is a corridor a line cannot pass in.
    let nav = &sidecar["nav"];
    assert_eq!(
        (nav["cols"].as_u64(), nav["rows"].as_u64()),
        (Some(300), Some(225))
    );
    for (what, least) in [("impassable", 500), ("costly", 1000), ("narrow", 2)] {
        assert!(nav[what].as_u64().unwrap() >= least, "{what}: {nav}");
    }
    assert_eq!(sidecar["rivers"].as_array().unwrap().len(), 1);
    assert_eq!(sidecar["rivers"][0]["width_mm"], 12_000);
    let kinds: Vec<&str> = sidecar["zones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|z| z["zone"].as_str().unwrap())
        .collect();
    for zone in [
        "rome:forest",
        "rome:marsh",
        "rome:road",
        "rome:bridge",
        "rome:ford",
    ] {
        assert!(kinds.contains(&zone), "{zone} in {kinds:?}");
    }

    // A script's map is drawn before anything is saved, at another width.
    let from_script = dir.join("from_script.png");
    let e = envelope(
        &[
            "map",
            "plot",
            VALLEY_SCRIPT,
            "--out",
            from_script.to_str().unwrap(),
            "--width",
            "512",
        ],
        0,
    );
    assert_eq!(e["data"]["script"], VALLEY_SCRIPT);
    assert_eq!(e["data"]["width"], 512);
    assert_eq!(e["data"]["operations"], 15);
    let e = envelope(
        &[
            "map",
            "plot",
            "rome:valley_crossing",
            "--out",
            "x.png",
            "--width",
            "8",
        ],
        2,
    );
    assert_eq!(codes(&e), [("error".into(), "cli.bad_argument".into())]);
}
