//! The campaign map drawn without a window (T5-050, Agent Interface Spec
//! §7.1 and §7.3), run as an agent runs it: the built binary on the
//! software adapter.
//!
//! The flagship's two campaign shots are drawn from its list and read
//! back: every province shows, in the image itself, the colour its
//! sidecar states; the provinces Rome does not see into are dimmed and
//! hold no army; the hovered and the selected province are told apart
//! from the same shot without them. The 90 provinces of the generated
//! test campaign are drawn too. A capture's state hash is the hash
//! `il_cli campaign run` prints for that turn. The measured run counts
//! frames and writes a report its schema accepts. A machine with no
//! software adapter fails these tests: WARP ships with Windows, lavapipe
//! is `mesa-vulkan-drivers` on Linux.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

const CAPTURE_SCHEMA: &str = include_str!("../../../docs/schemas/capture.schema.json");
const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");
const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/campaign-perf-report.schema.json");

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A fresh folder under the test's own temporary directory.
fn out_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("campaign_map")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn app(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_app"))
        .current_dir(root())
        .args(args)
        .env_remove("IL_HIDE_ADAPTERS")
        .output()
        .expect("il_app runs")
}

/// `il_app shot ... --out <dir> --adapter software --json`.
fn shot(dir: &Path, args: &[&str]) -> Output {
    let mut line = vec!["shot"];
    line.extend_from_slice(args);
    line.extend_from_slice(&[
        "--out",
        dir.to_str().expect("a UTF-8 path"),
        "--adapter",
        "software",
        "--json",
    ]);
    app(&line)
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
    assert_eq!(value["exit_code"].as_i64(), Some(i64::from(code(output))));
    value
}

fn sidecar(dir: &Path, name: &str) -> Value {
    let path = dir.join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let value: Value =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let problems = il_data::schema::validate_free(CAPTURE_SCHEMA, &value);
    assert!(problems.is_empty(), "{name}: {problems:?}");
    value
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

fn rgb(hex: &str) -> [u8; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).expect("a colour");
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

/// How far two colours are apart, over the three channels.
fn apart(a: [u8; 3], b: [u8; 3]) -> u32 {
    (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum()
}

fn province<'a>(side: &'a Value, id: &str) -> &'a Value {
    side["campaign"]["provinces"]
        .as_array()
        .expect("the provinces")
        .iter()
        .find(|p| p["id"] == id)
        .unwrap_or_else(|| panic!("no province {id}"))
}

/// Every province the sidecar gives a sample for shows its tint there,
/// read from the image itself and not from the sidecar's `pixel`.
fn every_province_shows_its_tint(dir: &Path, name: &str, side: &Value) {
    let (width, _, rgba) = decode(&dir.join(format!("{name}.png")));
    for p in side["campaign"]["provinces"].as_array().expect("provinces") {
        let Some(sample) = p["sample"].as_array() else {
            continue;
        };
        let (x, y) = (
            sample[0].as_f64().unwrap() as u32,
            sample[1].as_f64().unwrap() as u32,
        );
        let i = ((y * width + x) * 4) as usize;
        let seen = [rgba[i], rgba[i + 1], rgba[i + 2]];
        let tint = rgb(p["tint"].as_str().unwrap());
        assert!(
            (0..3).all(|c| seen[c].abs_diff(tint[c]) <= 3),
            "{name}: {} is filled {tint:?} and the image shows {seen:?} at ({x}, {y})",
            p["id"]
        );
        assert_eq!(
            rgb(p["pixel"].as_str().unwrap()),
            seen,
            "{name}: {}",
            p["id"]
        );
    }
}

/// The task's capture: the flagship's campaign map from its own list, as
/// Rome sees it at the start and with every army twenty turns on.
#[test]
fn the_flagship_campaign_is_drawn_with_every_province_in_its_owners_tint() {
    let dir = out_dir("flagship");
    let output = shot(
        &dir,
        &[
            "--list",
            "game/shots.json5",
            "--only",
            "campaign_start",
            "--only",
            "campaign_italy",
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let said = envelope(&output);
    assert_eq!(said["ok"], true);
    assert_eq!(said["diagnostics"], json!([]));
    let shots = said["data"]["shots"].as_array().expect("the shots");
    assert_eq!(shots.len(), 2);

    // The start, as Rome sees it.
    let start = sidecar(&dir, "campaign_start");
    assert_eq!(&start, &shots[0], "the file is what the envelope reports");
    assert_eq!(start["kind"], "campaign");
    assert_eq!(start["battle"], Value::Null);
    assert_eq!(start["source"]["from"], "campaign");
    assert_eq!(start["source"]["path"], "rome:mediterranean");
    assert!(start["coverage"].as_f64().unwrap() > 0.2);
    let campaign = &start["campaign"];
    assert_eq!(campaign["turn"], 0);
    assert_eq!(campaign["viewer"], "rome:rome");
    assert_eq!(campaign["fair"], true);
    let provinces = campaign["provinces"].as_array().unwrap();
    assert_eq!(provinces.len(), 20);
    assert_eq!(campaign["drawn"]["provinces"], 20);
    // The whole map is on the screen: every province is read and named.
    assert!(provinces.iter().all(|p| p["sample"].is_array()));
    assert_eq!(campaign["drawn"]["names"], 20);
    assert_eq!(campaign["world"]["names_on_screen"], 20);
    every_province_shows_its_tint(&dir, "campaign_start", &start);

    // Owners' colours: Rome's red on its plains, the rebels' bone white,
    // and Rome sees into its own three provinces and the three beside.
    assert_eq!(province(&start, "campania")["owner"], "rome:rome");
    assert_eq!(province(&start, "campania")["tint"], "#b03a2e");
    assert_eq!(province(&start, "apulia")["owner"], "rome:rebels");
    assert_eq!(province(&start, "apulia")["tint"], "#e2d9c4");
    let mut lit: Vec<&str> = provinces
        .iter()
        .filter(|p| p["in_sight"] == true)
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    lit.sort_unstable();
    assert_eq!(
        lit,
        [
            "apulia",
            "campania",
            "cisalpina",
            "etruria",
            "latium",
            "samnium"
        ]
    );
    // Rome's one army is drawn; the others stand where it does not see.
    assert_eq!(campaign["drawn"]["armies"], 1);
    assert_eq!(campaign["world"]["armies_in_view"], 1);
    assert_eq!(campaign["armies"][0]["faction"], "rome:rome");
    assert_eq!(campaign["armies"][0]["province"], "latium");

    // The same shot with nothing under the pointer and nothing selected:
    // only the two provinces differ, and each from the other.
    let plain_dir = out_dir("flagship_plain");
    let output = shot(
        &plain_dir,
        &[
            "--campaign",
            "rome:mediterranean",
            "--faction",
            "rome:rome",
            "--name",
            "plain",
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let plain = sidecar(&plain_dir, "plain");
    every_province_shows_its_tint(&plain_dir, "plain", &plain);
    for p in provinces {
        let id = p["id"].as_str().unwrap();
        let other = province(&plain, id);
        match id {
            "etruria" => assert_eq!(
                (&p["hovered"], &p["selected"]),
                (&json!(true), &json!(false))
            ),
            "latium" => assert_eq!(
                (&p["hovered"], &p["selected"]),
                (&json!(false), &json!(true))
            ),
            _ => {
                assert_eq!(p["tint"], other["tint"], "{id}");
                assert_eq!(
                    (&p["hovered"], &p["selected"]),
                    (&json!(false), &json!(false))
                );
            }
        }
        assert_eq!(
            (&other["hovered"], &other["selected"]),
            (&json!(false), &json!(false))
        );
    }
    let pixel = |side: &Value, id: &str| rgb(province(side, id)["pixel"].as_str().unwrap());
    let hovered = pixel(&start, "etruria");
    let selected = pixel(&start, "latium");
    assert!(
        apart(hovered, pixel(&plain, "etruria")) >= 40,
        "{hovered:?}"
    );
    assert!(
        apart(selected, pixel(&plain, "latium")) >= 80,
        "{selected:?}"
    );
    assert!(apart(hovered, selected) >= 40);
    // More is drawn over the map with the two outlines.
    assert!(
        campaign["drawn"]["marker_triangles"].as_u64().unwrap()
            > plain["campaign"]["drawn"]["marker_triangles"]
                .as_u64()
                .unwrap()
    );

    // Twenty turns on, every army shown.
    let italy = sidecar(&dir, "campaign_italy");
    every_province_shows_its_tint(&dir, "campaign_italy", &italy);
    let campaign = &italy["campaign"];
    assert_eq!(campaign["turn"], 20);
    assert_eq!(campaign["viewer"], Value::Null);
    assert_eq!(campaign["fair"], false);
    assert!(
        campaign["provinces"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["in_sight"] == true)
    );
    let armies = campaign["armies"].as_array().unwrap();
    assert!(armies.len() > 3, "the powers have recruited");
    assert_eq!(campaign["drawn"]["armies"], armies.len());
    assert_eq!(campaign["world"]["armies_in_view"], armies.len());
    // Close up, some provinces are off the screen: those have no sample.
    assert!(
        campaign["provinces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["sample"].is_null())
    );

    // The state is the one `il_cli campaign run` reaches.
    let mut options = il_cli::campaign::CampaignRunOptions::new("rome:mediterranean", 20);
    options.content_root = root().join("game");
    let report = il_cli::campaign::run(&options, &mut Vec::new()).expect("the campaign runs");
    let (turn, hash) = report.hashes.last().expect("a hash line");
    assert_eq!(turn.0, 20);
    assert_eq!(
        campaign["state_hash"].as_str().unwrap(),
        format!("{:016x}", hash.0)
    );
}

/// The generated test campaign: 90 provinces of 30 powers, twelve turns in.
#[test]
fn the_ninety_provinces_of_the_test_campaign_are_drawn() {
    let dir = out_dir("c30");
    let output = shot(
        &dir,
        &[
            "--campaign",
            "c30:generated",
            "--turn",
            "12",
            "--mod",
            "tests/mods/campaign_30",
        ],
    );
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let said = envelope(&output);
    assert_eq!(said["ok"], true);
    let side = sidecar(&dir, "generated_turn12");
    let campaign = &side["campaign"];
    assert_eq!(campaign["map"], "c30:generated");
    assert_eq!(campaign["provinces"].as_array().unwrap().len(), 90);
    assert_eq!(campaign["drawn"]["provinces"], 90);
    assert_eq!(
        campaign["drawn"]["names"],
        campaign["world"]["names_on_screen"]
    );
    assert!(campaign["drawn"]["names"].as_u64().unwrap() >= 85);
    assert_eq!(
        campaign["drawn"]["armies"],
        campaign["world"]["armies_in_view"]
    );
    assert!(campaign["drawn"]["armies"].as_u64().unwrap() >= 30);
    // 326 triangles fill the provinces; the borders and marks add theirs.
    assert!(campaign["drawn"]["triangles"].as_u64().unwrap() > 326);
    every_province_shows_its_tint(&dir, "generated_turn12", &side);
    // Thirty powers are thirty colours and more (terrain shades them).
    let mut tints: Vec<&str> = campaign["provinces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["tint"].as_str().unwrap())
        .collect();
    tints.sort_unstable();
    tints.dedup();
    assert!(tints.len() >= 30, "{} tints", tints.len());
}

#[test]
fn what_a_campaign_shot_cannot_draw_is_refused_before_anything_is_written() {
    let dir = out_dir("refused");
    let refused = |args: &[&str], exit: i32, code_wanted: &str, says: &str| {
        let output = shot(&dir, args);
        assert_eq!(code(&output), exit, "{args:?}: {}", text(&output.stderr));
        let said = envelope(&output);
        let first = &said["diagnostics"][0];
        assert_eq!(first["code"], code_wanted, "{args:?}");
        assert!(
            first["message"].as_str().unwrap().contains(says),
            "{args:?}: {}",
            first["message"]
        );
    };
    refused(
        &["--campaign", "rome:atlantis"],
        2,
        "capture.unknown_campaign",
        "it has rome:mediterranean",
    );
    refused(
        &[
            "--campaign",
            "rome:mediterranean",
            "--faction",
            "rome:carthage",
        ],
        2,
        "capture.unknown_campaign",
        "no faction `rome:carthage`",
    );
    refused(
        &["--campaign", "rome:mediterranean", "--select", "gaul"],
        2,
        "capture.unknown_campaign",
        "select names the province \"gaul\"",
    );
    refused(
        &["--campaign", "rome:mediterranean", "--tick", "5"],
        2,
        "cli.bad_argument",
        "--campaign draws a campaign map and no battle",
    );
    refused(
        &[
            "tests/scenarios/ai_skirmish_300.json5",
            "--tick",
            "5",
            "--faction",
            "rome:rome",
        ],
        2,
        "cli.bad_argument",
        "give --campaign <map>",
    );
    // The schema holds the camera to the campaign's zoom range.
    refused(
        &[
            "--campaign",
            "rome:mediterranean",
            "--camera",
            "{center: {x: 0, y: 0}, zoom: 40}",
        ],
        2,
        "capture.bad_list",
        "zoom",
    );
    assert!(!dir.exists(), "a refused shot writes nothing");

    // In a list the fault is the game's: exit code 1, with the file.
    let game = out_dir("refused_game");
    std::fs::create_dir_all(&game).unwrap();
    let list = game.join("shots.json5");
    std::fs::write(
        &list,
        r#"{ shots: [ { name: "x", campaign: "rome:mediterranean", camera: { fit: "map" }, hover: "gaul" } ] }"#,
    )
    .unwrap();
    let output = shot(
        &dir,
        &["--list", list.to_str().unwrap(), "--content-root", "game"],
    );
    assert_eq!(code(&output), 1, "{}", text(&output.stderr));
    let said = envelope(&output);
    assert_eq!(said["diagnostics"][0]["code"], "capture.unknown_campaign");
    assert!(
        said["diagnostics"][0]["file"]
            .as_str()
            .unwrap()
            .ends_with("shots.json5")
    );
}

/// The measured run of a campaign map counts frames (Agent Interface Spec
/// §7.3). The software adapter's numbers say nothing about the game, so a
/// frame threshold there is not evaluated (exit code 3); the 60 FPS of the
/// task is asserted on the target machine's GPU (docs/08 §1).
#[test]
fn a_campaigns_measured_run_counts_frames_and_writes_its_report() {
    let dir = out_dir("perf");
    let report = dir.join("campaign.json");
    let line = |extra: &[&str]| {
        let mut args = vec![
            "--perf-report",
            report.to_str().unwrap(),
            "--campaign",
            "rome:mediterranean",
            "--turn",
            "4",
            "--faction",
            "rome:rome",
            "--frames",
            "6",
            "--zoom-sweep",
            "0.7,2",
            "--adapter",
            "software",
            "--json",
        ];
        args.extend_from_slice(extra);
        app(&args)
    };
    let output = line(&["--offscreen"]);
    assert_eq!(code(&output), 0, "{}", text(&output.stderr));
    let said = envelope(&output);
    assert_eq!(said["command"], "perf");
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(&report).expect("the report")).unwrap();
    assert_eq!(written, said["data"]);
    let problems = il_data::schema::validate_free(REPORT_SCHEMA, &written);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(written["campaign"], "rome:mediterranean");
    assert_eq!(written["turn"], 4);
    assert_eq!(written["faction"], "rome:rome");
    assert_eq!(written["provinces"], 20);
    assert_eq!(written["frames"], 6);
    assert_eq!(written["offscreen"], true);
    let sweep = written["sweep"].as_array().unwrap();
    assert_eq!(sweep.len(), 2);
    for (step, zoom) in sweep.iter().zip([0.7, 2.0]) {
        assert_eq!(step["zoom"], zoom);
        assert_eq!(step["frames"], 3);
        assert!(step["frame_ms"]["mean"].as_f64().unwrap() > 0.0);
        assert!(step["drawn"]["triangles"].as_u64().unwrap() >= 99);
    }
    // The whole map shows its twenty names; closer, fewer are in sight.
    assert_eq!(sweep[0]["drawn"]["names"], 20);
    assert!(sweep[1]["drawn"]["names"].as_u64().unwrap() < 20);

    // A frame threshold on the software adapter: written, not evaluated.
    let output = line(&["--offscreen", "--assert", "fps.mean >= 60"]);
    assert_eq!(code(&output), 3, "{}", text(&output.stderr));
    let said = envelope(&output);
    assert_eq!(said["diagnostics"][0]["code"], "cli.capability_missing");
    assert_eq!(said["data"]["asserts"][0]["passed"], Value::Null);

    // What the line cannot mean is refused before anything loads.
    for (extra, says) in [
        (
            &["--offscreen", "--assert", "tick_ms.p95 <= 50"][..],
            "a campaign has no tick",
        ),
        (&[][..], "add --offscreen"),
        (
            &["--offscreen", "--ticks", "600"][..],
            "measures a campaign map and no battle",
        ),
    ] {
        let output = line(extra);
        assert_eq!(code(&output), 2, "{extra:?}: {}", text(&output.stderr));
        let said = envelope(&output);
        assert!(
            said["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains(says),
            "{extra:?}: {}",
            said["diagnostics"][0]["message"]
        );
    }
    let output = app(&[
        "--perf-report",
        report.to_str().unwrap(),
        "--campaign",
        "rome:mediterranean",
        "--frames",
        "7",
        "--zoom-sweep",
        "0.7,2",
        "--offscreen",
        "--json",
    ]);
    assert_eq!(code(&output), 2);
    let output = app(&[
        "--perf-report",
        report.to_str().unwrap(),
        "--campaign",
        "rome:mediterranean",
        "--zoom-sweep",
        "40",
        "--offscreen",
        "--json",
    ]);
    assert_eq!(code(&output), 2);
    assert!(text(&output.stdout).contains("pixels a map unit"));
}
