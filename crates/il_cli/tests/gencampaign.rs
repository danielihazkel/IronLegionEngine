//! `il_cli gencampaign` on the built binary (T5-012): the committed mod
//! `tests/mods/campaign_30` is what the command writes, byte for byte and
//! twice the same; it loads over the flagship with thirty powers on the
//! generated map, validates clean, and `campaign map check` has nothing to
//! say about its map or its script; a campaign starts on it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use il_core::Scalar;
use il_data::ContentId;
use il_sim_campaign::{CampaignStart, CampaignWorld};
use serde_json::Value;

const COMMITTED: &str = "tests/mods/campaign_30";
const MAP: &str = "c30:generated";
/// The line that made the committed mod; `--out` is the test's own folder.
const LINE: [&str; 9] = [
    "gencampaign",
    "--id",
    "c30",
    "--provinces",
    "90",
    "--factions",
    "30",
    "--seed",
    "30",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("gencampaign_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .output()
        .expect("il_cli runs")
}

/// Runs `args` with `--json` and gives the envelope.
fn envelope(args: &[&str], exit: i32) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(exit), "{line:?}\n{stdout}");
    serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{line:?}: not one JSON document ({e}):\n{stdout}"))
}

/// Every file under `dir`, by its path from there, its line ends as the
/// generator writes them (a checkout on Windows may have turned them).
fn files(dir: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, from: &Path, into: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, from, into);
            } else {
                let name = path
                    .strip_prefix(from)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let text = std::fs::read_to_string(&path)
                    .unwrap()
                    .replace("\r\n", "\n");
                into.insert(name, text);
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(dir, dir, &mut found);
    found
}

fn generate(out: &Path, line: &[&str]) -> Value {
    let mut args = line.to_vec();
    let out = out.to_str().unwrap();
    args.extend(["--out", out]);
    envelope(&args, 0)
}

#[test]
fn the_committed_mod_is_what_the_command_writes_and_twice_the_same() {
    let dir = scratch("committed");
    let said = generate(&dir, &LINE);
    assert_eq!(said["command"], "gencampaign");
    assert_eq!(said["data"]["map"], MAP);
    assert_eq!(said["data"]["provinces"], 90);
    assert_eq!(said["data"]["factions"], 30);
    // The manifest, the strings, thirty powers, the script, the map and
    // the record of what the script made.
    assert_eq!(said["data"]["written"].as_array().unwrap().len(), 35);
    for file in said["data"]["written"].as_array().unwrap() {
        assert!(file["bytes"].as_u64().unwrap() > 0, "{file}");
    }

    let (made, committed) = (files(&dir), files(&root().join(COMMITTED)));
    assert_eq!(
        made.keys().collect::<Vec<_>>(),
        committed.keys().collect::<Vec<_>>()
    );
    for (name, text) in &made {
        assert!(
            committed[name] == *text,
            "{COMMITTED}/{name} is not what `il_cli {}` writes: run it again with --out {COMMITTED}",
            LINE.join(" ")
        );
    }

    // Again, over what is there: the same files with the same bytes.
    generate(&dir, &LINE);
    assert!(files(&dir) == made, "a second run wrote something else");
}

#[test]
fn another_seed_is_another_campaign_and_fewer_powers_leave_no_file_behind() {
    let dir = scratch("seeds");
    generate(&dir, &LINE);
    let first = files(&dir);
    let mut line = LINE.to_vec();
    line[8] = "31";
    line[6] = "12";
    let said = generate(&dir, &line);
    assert_eq!(said["data"]["factions"], 12);
    let second = files(&dir);
    assert!(
        second["maps_src/campaign/generated.json5"] != first["maps_src/campaign/generated.json5"]
    );
    let powers = second
        .keys()
        .filter(|name| name.starts_with("content/factions/"))
        .count();
    assert_eq!(powers, 12, "the eighteen powers of the first run are gone");
    // And it is a game's mod still.
    let out = dir.to_str().unwrap();
    let checked = envelope(&["validate", "game", out], 0);
    assert_eq!(checked["data"]["errors"], 0, "{checked}");
}

#[test]
fn what_the_game_cannot_serve_is_refused_by_name() {
    let dir = scratch("refused");
    let out = dir.to_str().unwrap();
    for (args, names) in [
        (
            vec!["--factions", "91", "--provinces", "90"],
            "--factions 91",
        ),
        (vec!["--provinces", "1"], "--provinces 1"),
        (vec!["--base", "rome:nobody"], "--base rome:nobody"),
        (vec!["--rebels", "rome:nobody"], "--rebels rome:nobody"),
        (vec!["--id", "Thirty"], "--id"),
    ] {
        let mut line = vec!["gencampaign", "--out", out];
        line.extend(args);
        let said = envelope(&line, 2);
        let message = said["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains(names), "{line:?}: {message}");
    }
    assert!(files(&dir).is_empty(), "a refused run writes nothing");
}

#[test]
fn the_mod_loads_validates_and_its_map_checks_clean() {
    let checked = envelope(&["validate", "game", COMMITTED], 0);
    assert_eq!(checked["data"]["mods"], serde_json::json!(["rome", "c30"]));
    assert_eq!(checked["data"]["errors"], 0, "{checked}");
    assert_eq!(checked["data"]["warnings"], 0, "{checked}");
    // What it says is about the flagship's own scenarios, in notes.
    for d in checked["diagnostics"].as_array().unwrap() {
        assert_eq!(d["severity"], "note", "{d}");
        assert!(
            !d["file"].as_str().unwrap_or("").contains("campaign_30"),
            "{d}"
        );
    }

    let script = format!("{COMMITTED}/maps_src/campaign/generated.json5");
    for what in [MAP, script.as_str()] {
        let said = envelope(&["campaign", "map", "check", what, "--mod", COMMITTED], 0);
        assert_eq!(said["data"]["provinces"], 90, "{what}");
        assert_eq!(said["data"]["errors"], 0, "{what}");
        assert_eq!(said["data"]["warnings"], 0, "{what}");
        assert!(
            said["diagnostics"].as_array().unwrap().is_empty(),
            "{what}: {said}"
        );
    }
}

#[test]
fn thirty_powers_start_on_the_generated_map() {
    let roots = [root().join("game"), root().join(COMMITTED)];
    let regs = Arc::new(il_data::load_roots(&roots).expect("the mod loads over the flagship"));
    let map = ContentId::new(MAP).unwrap();
    let handle = regs.campaign_maps.lookup(&map).expect("the map is there");
    assert_eq!(regs.campaign_maps.get(handle).provinces.len(), 90);

    let start = CampaignStart {
        map,
        seed: 1,
        humans: Vec::new(),
    };
    let world = CampaignWorld::new(&start, regs.clone()).expect("the campaign starts");
    let mut powers = 0;
    let mut warlike = 0;
    for faction in world.factions() {
        let def = regs.factions.get(faction.content);
        let held = world.provinces_of(faction.id);
        if faction.rebels {
            assert_eq!(held, 60);
            continue;
        }
        powers += 1;
        assert!(def.id.as_str().starts_with("c30:f"), "{}", def.id);
        assert_eq!(held, 1, "{}: a capital and no more", def.id);
        let armies: Vec<_> = world.armies().filter(|a| a.faction == faction.id).collect();
        assert_eq!(armies.len(), 1, "{}", def.id);
        assert_eq!(armies[0].regiments.len(), 3, "{}", def.id);
        assert_eq!(faction.treasury, 2000, "{}", def.id);
        let aggression = def.diplomacy_personality.aggression;
        if aggression > il_core::S::from_f32_data(0.65) {
            warlike += 1;
        }
    }
    assert_eq!(powers, 30);
    assert!(
        warlike >= 3,
        "the seed spreads the personalities: {warlike} warlike"
    );
    // Nobody is at war with a power; the rebels are with everyone.
    for a in world.factions() {
        for b in world.factions() {
            if a.id != b.id && !a.rebels && !b.rebels {
                assert!(!world.relations().hostile(a.id, b.id));
            }
        }
    }
}
