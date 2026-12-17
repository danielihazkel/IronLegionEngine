//! `il_cli sweep` (T4-023, REQ-AGT-013): a scenario over seeds and over
//! every combination of overrides. The row without overrides is what
//! `il_cli bands` runs for the same file and seeds; the hastati's walk
//! speed over three values gives three contents and three first contacts
//! in order; an override of a field that does not exist is refused by its
//! code before anything runs.

use std::path::{Path, PathBuf};
use std::process::Command;

use il_cli::bands::{BandOptions, load_band_file, registries_for, run_file};
use il_cli::sweep::{SweepOptions, sweep};
use serde_json::{Value, json};

const ADVANCE: &str = "tests/scenarios/sweep/hastati_advance.json5";
const BAND: &str = "tests/scenarios/bands/melee_cavalry_rear_charge.json5";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn options(scenario: &str, sets: &[&str]) -> SweepOptions {
    SweepOptions {
        scenario: root().join(scenario),
        seeds: Some(2),
        seed_base: None,
        sets: sets.iter().map(|s| s.to_string()).collect(),
        jobs: 2,
        max_ticks: None,
        turns: None,
        keep: None,
        content_root: root().join("game"),
        mods: Vec::new(),
    }
}

/// A sweep in process: its `data` and the lines it printed.
fn run(opts: &SweepOptions) -> (Value, Vec<String>) {
    let mut text = Vec::new();
    let report = sweep(opts, &mut text).unwrap_or_else(|e| panic!("{e:#}"));
    let lines = String::from_utf8(text)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    (report.data, lines)
}

/// The row of a sweep without `--set` holds, seed for seed, the outcomes
/// the band harness has for the same file, seeds and tick cap: the same
/// runner ran them.
#[test]
fn the_row_without_overrides_is_what_bands_runs() {
    let mut opts = options(BAND, &[]);
    opts.max_ticks = Some(700);
    let (data, lines) = run(&opts);
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(lines.len(), 1);
    let row = &rows[0];
    assert_eq!(row["combination"], "(as written)");
    assert_eq!(row["overrides"], json!({}));
    assert!(lines[0].starts_with("(as written) | "), "{}", lines[0]);

    let (scenario, bands) = load_band_file(&root().join(BAND)).unwrap();
    let base = il_cli::load_registries(&root().join("game")).unwrap();
    let regs = registries_for(
        &base,
        &root().join("game"),
        &[],
        &bands.mods,
        &root().join(BAND),
        "bands.mods",
    )
    .unwrap();
    let mut band_opts = BandOptions::new(root().join(BAND));
    band_opts.seeds = Some(2);
    band_opts.max_ticks = Some(700);
    band_opts.jobs = 2;
    let outcomes = run_file(&scenario, &bands, &band_opts, &regs).unwrap();
    assert_eq!(row["outcomes"], serde_json::to_value(&outcomes).unwrap());
    assert_eq!(row["seeds"], 2);
    assert_eq!(data["seeds"], 2);
    assert_eq!(data["seed_base"], bands.seed_base);
    assert_eq!(data["tick_limit"], 700);
    assert_eq!(
        row["content_hash"],
        format!("{:016x}", regs.content_registry_hash)
    );
    // The row's figures are the outcomes': every seed has a winner or is a
    // draw, and the wins add up.
    let wins: f64 = row["sides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["win"].as_f64().unwrap())
        .sum();
    assert_eq!(wins + row["draw"].as_f64().unwrap(), 1.0);
    for (s, side) in row["sides"].as_array().unwrap().iter().enumerate() {
        let lost: Vec<u32> = outcomes
            .iter()
            .map(|o| o.initial[s] - o.survivors[s] - o.fled[s])
            .collect();
        let mean = f64::from(lost.iter().sum::<u32>()) / lost.len() as f64;
        assert_eq!(side["lost"]["mean"].as_f64().unwrap(), mean, "side {s}");
    }
}

/// T4-023's second criterion: the hastati's walk speed over three values
/// gives three content hashes and the first contact earlier each time.
#[test]
fn walk_speed_gives_three_contents_and_first_contacts_in_order() {
    let keep = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sweep_walk");
    let _ = std::fs::remove_dir_all(&keep);
    let mut opts = options(ADVANCE, &["rome:hastati.speed_walk=1.6,2.4,3.2"]);
    opts.max_ticks = Some(7_000);
    opts.keep = Some(keep.clone());
    let (data, lines) = run(&opts);
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(lines.len(), 3);
    let mut hashes: Vec<&str> = rows
        .iter()
        .map(|r| r["content_hash"].as_str().unwrap())
        .collect();
    for (row, speed) in rows.iter().zip([1.6, 2.4, 3.2]) {
        assert_eq!(
            row["overrides"],
            json!({ "rome:hastati.speed_walk": speed })
        );
        assert_eq!(
            row["combination"],
            format!("rome:hastati.speed_walk={speed}")
        );
        assert_eq!(row["rejected"], 0, "the scenario's orders are taken");
        assert_eq!(row["seeds"], 2);
    }
    // 1.6 is the game's own value: the override changes nothing.
    let base = il_cli::load_registries(&root().join("game")).unwrap();
    assert_eq!(hashes[0], format!("{:016x}", base.content_registry_hash));
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(hashes.len(), 3, "three contents");
    let contacts: Vec<f64> = rows
        .iter()
        .map(|r| r["first_contact"].as_f64().expect("the lines meet"))
        .collect();
    assert!(
        contacts[0] > contacts[1] && contacts[1] > contacts[2],
        "faster walkers arrive sooner: {contacts:?}"
    );
    // 300 m at 1.6, 2.4 and 3.2 m/s: the ticks stand roughly as 6 : 4 : 3.
    assert!(contacts[0] / contacts[2] > 1.6, "{contacts:?}");

    // `--keep` leaves each combination's overlay mod, a mod like any other.
    for (n, row) in rows.iter().enumerate() {
        let dir = keep.join(format!("sweep_hastati_advance_{n}"));
        assert!(dir.join("mod.json5").is_file(), "{}", dir.display());
        let text = std::fs::read_to_string(dir.join("content/units/rome_hastati.json5")).unwrap();
        let file: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(file["id"], "rome:hastati");
        assert_eq!(file["$override"], "merge");
        assert_eq!(
            file["speed_walk"],
            row["overrides"]["rome:hastati.speed_walk"]
        );
    }
}

/// Rules are overridden as content is, and several `--set` multiply: every
/// combination is a row, the first `--set` varying slowest.
#[test]
fn rules_and_content_overrides_multiply() {
    let mut opts = options(
        ADVANCE,
        &[
            "rules.combat.projectile_cap=0,100",
            "units/rome:hastati.speed_run=4.0,5.0",
        ],
    );
    opts.seeds = Some(1);
    opts.seed_base = Some(99);
    opts.max_ticks = Some(100);
    let (data, _) = run(&opts);
    assert_eq!(data["seed_base"], 99);
    assert_eq!(data["tick_limit"], 100);
    assert_eq!(data["kept"], Value::Null);
    let rows = data["rows"].as_array().unwrap();
    let combinations: Vec<&str> = rows
        .iter()
        .map(|r| r["combination"].as_str().unwrap())
        .collect();
    assert_eq!(
        combinations,
        [
            "rules.combat.projectile_cap=0, units/rome:hastati.speed_run=4.0",
            "rules.combat.projectile_cap=0, units/rome:hastati.speed_run=5.0",
            "rules.combat.projectile_cap=100, units/rome:hastati.speed_run=4.0",
            "rules.combat.projectile_cap=100, units/rome:hastati.speed_run=5.0",
        ]
    );
    let mut hashes: Vec<&str> = rows
        .iter()
        .map(|r| r["content_hash"].as_str().unwrap())
        .collect();
    hashes.sort_unstable();
    hashes.dedup();
    assert_eq!(hashes.len(), 4, "four contents");
    for row in rows {
        assert_eq!(row["outcomes"][0]["seed"], 99);
        assert_eq!(row["outcomes"][0]["end_tick"], 100);
    }
}

/// An override that names nothing is refused by its code, exit code 2,
/// before a seed runs; a line that is no override is a bad argument.
#[test]
fn an_unknown_override_is_refused_before_anything_runs() {
    let run = |sets: &[&str]| -> (Option<i32>, Value) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_il_cli"));
        command
            .current_dir(root())
            .args(["sweep", ADVANCE, "--seeds", "1", "--json"]);
        for set in sets {
            command.args(["--set", set]);
        }
        let output = command.output().expect("il_cli runs");
        let envelope: Value = serde_json::from_slice(&output.stdout).expect("one envelope");
        (output.status.code(), envelope)
    };
    for (set, code, names) in [
        (
            "rome:hastati.walk_speed=2",
            "cli.unknown_override",
            "walk_speed",
        ),
        (
            "rome:hastati.melee.nothing=2",
            "cli.unknown_override",
            "melee.nothing",
        ),
        (
            "rome:nobody.speed_walk=2",
            "cli.unknown_override",
            "rome:nobody",
        ),
        (
            "zones/rome:hastati.speed_walk=2",
            "cli.unknown_override",
            "zones",
        ),
        ("rules.seasons.rain=1", "cli.unknown_override", "seasons"),
        ("rules.combat.nothing=1", "cli.unknown_override", "nothing"),
        // A scenario's field (T5-082): a path that is not in the file, a
        // field no scenario has, a value the schema refuses, the harness's
        // own block.
        (
            "scenario.sides.0.regiments.3.count=5",
            "cli.unknown_override",
            "`sides.0.regiments.3` (the list has 1 of them)",
        ),
        (
            "scenario.sides.0.regiments.0.cuont=5",
            "cli.unknown_override",
            "cuont",
        ),
        (
            "scenario.sides.0.regiments.0.count=many",
            "cli.bad_argument",
            "\"many\"",
        ),
        (
            "scenario.sides.0.regiments.0.count=0",
            "cli.bad_argument",
            "with 0",
        ),
        ("scenario.bands.seeds=3", "cli.bad_argument", "bands"),
        ("scenario.seed", "cli.bad_argument", "scenario.<path>"),
        ("rome:hastati.speed_walk", "cli.bad_argument", "speed_walk"),
        ("speed_walk=2", "cli.bad_argument", "speed_walk"),
        (
            "rome:hastati.speed_walk=1,,2",
            "cli.bad_argument",
            "speed_walk",
        ),
    ] {
        let (exit, envelope) = run(&[set]);
        assert_eq!(exit, Some(2), "{set}: {envelope}");
        let d = &envelope["diagnostics"][0];
        assert_eq!(d["code"], code, "{set}");
        assert!(d["message"].as_str().unwrap().contains(names), "{set}: {d}");
        assert!(envelope["data"].is_null(), "{set}");
    }
    // More combinations than a sweep runs.
    let many = (0..17).map(|v| v.to_string()).collect::<Vec<_>>().join(",");
    let (exit, envelope) = run(&[
        &format!("rome:hastati.speed_walk={many}"),
        &format!("rome:hastati.speed_run={many}"),
    ]);
    assert_eq!(exit, Some(2), "{envelope}");
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.bad_argument");
    // A scenario value that reads but names nothing (a unit that does not
    // exist) is the edited file's fault, found before any seed runs: the
    // first value alone would have run.
    let (exit, envelope) =
        run(&["scenario.sides.0.regiments.0.unit_type=rome:hastati,rome:nobody"]);
    assert_eq!(exit, Some(1), "{envelope}");
    let message = envelope["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("rome:nobody"), "{envelope}");
    assert!(envelope["data"].is_null(), "{envelope}");
    // A value the unit's schema refuses is the generated mod's fault: a
    // content error, with the file that holds it.
    let (exit, envelope) = run(&["rome:hastati.speed_walk=fast"]);
    assert_eq!(exit, Some(1), "{envelope}");
    assert!(
        envelope["diagnostics"][0]["code"]
            .as_str()
            .unwrap()
            .starts_with("schema."),
        "{envelope}"
    );
}

/// T5-082's Done when: a sweep of a regiment's `count` over three values
/// gives three rows, and each row's outcomes are those of a run of the file
/// edited by hand. A position and a content field multiply with it.
#[test]
fn a_scenario_field_is_swept_like_the_edited_file() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sweep_scenario_field");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The walkers of the sweep scenario, started sixty metres from the
    // standers so that they fight inside the run.
    let written = std::fs::read_to_string(root().join(ADVANCE))
        .unwrap()
        .replace("\r\n", "\n");
    let walkers = "count: 80, formation: \"rome:line\", position: [400, 150]";
    assert_eq!(written.matches(walkers).count(), 1);
    let with = |count: u32, y: u32| {
        written.replace(
            walkers,
            &format!("count: {count}, formation: \"rome:line\", position: [400, {y}]"),
        )
    };
    let file = |name: &str, text: String| -> String {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    };
    let sweep_of = |scenario: &str, sets: &[&str]| -> Vec<Value> {
        let mut opts = options(ADVANCE, sets);
        opts.scenario = PathBuf::from(scenario);
        opts.max_ticks = Some(2400);
        run(&opts).0["rows"].as_array().unwrap().clone()
    };
    let base = file("base.json5", with(80, 390));
    let counts = [40, 80, 160];
    let rows = sweep_of(&base, &["scenario.sides.0.regiments.0.count=40,80,160"]);
    assert_eq!(rows.len(), 3);
    for (row, count) in rows.iter().zip(counts) {
        assert_eq!(
            row["combination"],
            format!("scenario.sides.0.regiments.0.count={count}")
        );
        assert_eq!(
            row["overrides"],
            json!({ "scenario.sides.0.regiments.0.count": count })
        );
        // The content is the game's own: a scenario is no content.
        assert_eq!(row["content_hash"], rows[0]["content_hash"]);
        let edited = file(&format!("count_{count}.json5"), with(count, 390));
        let by_hand = sweep_of(&edited, &[]);
        assert_eq!(by_hand.len(), 1);
        assert_eq!(row["outcomes"], by_hand[0]["outcomes"], "count {count}");
        assert_eq!(row["sides"], by_hand[0]["sides"], "count {count}");
        assert_eq!(row["outcomes"].as_array().unwrap().len(), 2);
        // The men counted are the men set: the regiment and its general.
        assert_eq!(row["outcomes"][0]["initial"][0], count + 1);
    }
    // More men, a better fight: the forty lose and the hundred and sixty win.
    assert_eq!(rows[0]["sides"][1]["win"], 1.0, "{}", rows[0]);
    assert_eq!(rows[2]["sides"][0]["win"], 1.0, "{}", rows[2]);

    // A list in brackets is one value, and a scenario field multiplies
    // with a content field: four rows, each the edited file under the
    // content override alone.
    let rows = sweep_of(
        &base,
        &[
            "scenario.sides.0.regiments.0.position=[400,390],[400,330]",
            "rome:hastati.speed_walk=1.6,3.2",
        ],
    );
    assert_eq!(rows.len(), 4);
    for (n, y) in [(0, 390), (2, 330)] {
        let edited = file(&format!("y_{y}.json5"), with(80, y));
        let by_hand = sweep_of(&edited, &["rome:hastati.speed_walk=1.6,3.2"]);
        for k in 0..2 {
            assert_eq!(
                rows[n + k]["outcomes"],
                by_hand[k]["outcomes"],
                "y {y}, {k}"
            );
            assert_eq!(rows[n + k]["content_hash"], by_hand[k]["content_hash"]);
        }
    }
    assert_ne!(rows[0]["content_hash"], rows[1]["content_hash"]);
    assert!(
        rows[2]["first_contact"].as_f64().unwrap() > rows[0]["first_contact"].as_f64().unwrap(),
        "the further walk meets later"
    );
}

const CAMPAIGN: &str = "tests/campaign_bands/quiet.json5";

/// A campaign band file in the scenario's place (T5-031): one campaign
/// tunable over three values gives three rows, and each is what the
/// campaign band harness runs for the file under a mod that edits that
/// number in the rules file. Rows that differ in content differ in what
/// the campaign came to.
#[test]
fn a_campaign_tunable_is_swept_like_the_edited_rules_file() {
    use il_cli::campaign_bands::{evaluate, load_file, map_of, run_file as run_campaign};

    let mut opts = options(CAMPAIGN, &["rules.campaign.free_upkeep=0,10,40"]);
    opts.seeds = None;
    let (data, lines) = run(&opts);
    assert_eq!(data["campaign"], "cm:marches");
    assert_eq!((&data["seeds"], &data["turns"]), (&json!(3), &json!(8)));
    assert!(data.get("tick_limit").is_none(), "{data}");
    let rows = data["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(lines.len(), 3);
    assert!(
        lines[0].starts_with("rules.campaign.free_upkeep=0 | "),
        "{}",
        lines[0]
    );
    assert!(lines[0].ends_with(" | bands 4/5"), "{}", lines[0]);

    // The same three runs by hand: a mod that edits the one number.
    let file = load_file(&root().join(CAMPAIGN)).unwrap();
    let scratch = root().join("target/il_cli_test/sweep/campaign");
    let _ = std::fs::remove_dir_all(&scratch);
    for (row, value) in rows.iter().zip([0, 10, 40]) {
        let dir = scratch.join(format!("upkeep_{value}"));
        std::fs::create_dir_all(dir.join("content/rules")).unwrap();
        std::fs::write(
            dir.join("mod.json5"),
            json!({
                "id": format!("upkeep_{value}"), "name_key": "upkeep.mod.name",
                "version": "0.1.0", "engine_version": "*",
                "dependencies": [{ "id": "rome", "version": ">=0.0.0" }],
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("content/rules/campaign.json5"),
            json!({ "free_upkeep": value }).to_string(),
        )
        .unwrap();
        let mut mods = file.bands.mods.clone();
        mods.push(dir);
        let regs = il_cli::load_registries_with_mods(&root().join("game"), &mods)
            .unwrap_or_else(|e| panic!("{e:#}"));
        let map = map_of(&file, &regs, Path::new(CAMPAIGN)).unwrap();
        let outcomes = run_campaign(&map, file.bands.seed_base, 3, 8, 2, &regs).unwrap();
        assert_eq!(
            row["outcomes"],
            serde_json::to_value(&outcomes).unwrap(),
            "free_upkeep {value}"
        );
        assert_eq!(
            row["content_hash"],
            format!("{:016x}", regs.content_registry_hash)
        );
        assert_eq!(
            row["overrides"],
            json!({ "rules.campaign.free_upkeep": value })
        );
        // The row's figures are the outcomes': Rome's mean treasury, and
        // how many of the file's clauses held.
        let treasury: Vec<f64> = outcomes
            .iter()
            .map(|o| o.last[0]["treasury"].as_f64().unwrap())
            .collect();
        let mean = treasury.iter().sum::<f64>() / treasury.len() as f64;
        let rome = &row["factions"][0];
        assert_eq!(rome["faction"], "rome:rome");
        assert!(
            (rome["treasury"]["mean"].as_f64().unwrap() - mean).abs() < 0.001,
            "{rome}"
        );
        let held = evaluate(&file.bands, &outcomes).unwrap();
        for (band, result) in row["bands"].as_array().unwrap().iter().zip(&held) {
            assert_eq!(band["name"], result.name.as_str());
            assert_eq!(band["held"], result.held);
            assert_eq!(band["status"], result.status.as_str());
        }
    }
    // More upkeep forgiven leaves more gold: the number reached the
    // campaign. (Rome has an eleventh regiment only at the end, so 10 and
    // 40 differ in the content and in what the next turn will cost.)
    let gold = |n: usize| rows[n]["factions"][0]["treasury"]["mean"].as_f64().unwrap();
    assert!(gold(0) < gold(1), "{rows:?}");
    let hashes: std::collections::BTreeSet<&str> = rows
        .iter()
        .map(|r| r["content_hash"].as_str().unwrap())
        .collect();
    assert_eq!(hashes.len(), 3);
}

/// What cuts a battle does not cut a campaign, and the other way round; a
/// campaign band file has no scenario fields to sweep. Each is a mistake
/// of the invocation (`cli.bad_argument`), found before a seed runs.
#[test]
fn a_campaign_sweep_refuses_a_battles_flags() {
    let refused = |change: &dyn Fn(&mut SweepOptions)| -> String {
        let mut opts = options(CAMPAIGN, &[]);
        change(&mut opts);
        let e = sweep(&opts, &mut Vec::new()).err().expect("refused");
        let cli = e
            .downcast_ref::<il_cli::output::CliError>()
            .unwrap_or_else(|| panic!("{e:#}"));
        assert_eq!(cli.code.as_str(), "cli.bad_argument", "{e:#}");
        format!("{e:#}")
    };
    assert!(refused(&|o| o.max_ticks = Some(100)).contains("--turns"));
    assert!(
        refused(&|o| o.sets = vec!["scenario.bands.turns=4,8".to_string()])
            .contains("no scenario to change")
    );
    let battle = |o: &mut SweepOptions| {
        o.scenario = root().join(ADVANCE);
        o.turns = Some(4);
    };
    assert!(refused(&battle).contains("--max-ticks"));

    // `--turns` cuts a campaign's seeds, and a clause past the cut is not
    // counted among those judged.
    let mut opts = options(CAMPAIGN, &[]);
    opts.turns = Some(3);
    opts.seeds = Some(1);
    let (data, lines) = run(&opts);
    assert_eq!(data["turns"], 3);
    assert_eq!(data["rows"][0]["turn"], 3);
    assert!(lines[0].ends_with(" | bands 1/1"), "{}", lines[0]);
}
