//! `il_cli describe` and `il_cli schema` (T4-011, REQ-AGT-001): each table
//! is compared with the thing it describes. The registry of maps lists the
//! flagship's map; the rules are exactly the fields the rules-read test
//! knows; the Commands are the variants written in `enum CommandKind`, and
//! the phases the table gives are the ones the simulation takes them in;
//! the AI inputs are the schema's; every schema of `docs/schemas/` is
//! printed as its file is written.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use il_cli::autoresolve::AiPlayers;
use il_cli::describe::{command_doc, command_examples};
use il_cli::session::SessionCore;
use il_core::PlayerId;
use il_sim_battle::{BattlePhase, CommandKind, NoopObserver, RejectReason};
use serde_json::{Value, json};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// `il_cli <args> --json` from the workspace root: the exit code and the
/// envelope.
fn run(args: &[&str]) -> (Option<i32>, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .arg("--json")
        .output()
        .expect("il_cli runs");
    let envelope: Value = serde_json::from_slice(&output.stdout).expect("one envelope");
    (output.status.code(), envelope)
}

/// The `data` of a run that must succeed.
fn data(args: &[&str]) -> Value {
    let (exit, envelope) = run(args);
    assert_eq!(exit, Some(0), "{args:?}: {envelope}");
    // A nested subcommand is named with its parent (`describe rules`).
    let command = if args[0] == "describe" {
        args[..2].join(" ")
    } else {
        args[0].to_string()
    };
    assert_eq!(envelope["command"], command);
    envelope["data"].clone()
}

fn strings(rows: &Value, key: &str) -> Vec<String> {
    rows.as_array()
        .expect("a list")
        .iter()
        .map(|r| r[key].as_str().expect("a string").to_string())
        .collect()
}

/// T4-011's second criterion, and what a registry is for: the items as an
/// author would have written them in one file, after every mod.
#[test]
fn the_registry_of_maps_lists_valley_crossing() {
    let maps = data(&["describe", "registry", "--kind", "maps"]);
    assert_eq!(maps["kind"], "maps");
    let ids = strings(&maps["items"], "id");
    assert!(ids.contains(&"rome:valley_crossing".to_string()), "{ids:?}");
    let valley = maps["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == "rome:valley_crossing")
        .unwrap();
    assert_eq!(valley["value"]["id"], "rome:valley_crossing");
    assert!(valley["value"]["size"]["w"].as_f64().unwrap() > 0.0);
    let base = il_cli::load_registries(&root().join("game")).unwrap();
    assert_eq!(
        maps["content_hash"],
        format!("{:016x}", base.content_registry_hash)
    );
    assert_eq!(ids.len(), base.maps.len());

    // One item, as the game has it and as a mod leaves it.
    let hastati = [
        "describe",
        "registry",
        "--kind",
        "units",
        "--id",
        "rome:hastati",
    ];
    let own = data(&hastati);
    assert_eq!(own["items"].as_array().unwrap().len(), 1);
    assert_eq!(own["items"][0]["value"]["speed_walk"], 1.6);
    let mut with_mod = hastati.to_vec();
    with_mod.extend(["--mod", "tests/mods/speed_override"]);
    let changed = data(&with_mod);
    assert_eq!(changed["items"][0]["value"]["speed_walk"], 3.2);
    assert_ne!(changed["content_hash"], own["content_hash"]);
    // The directive that made the change is not part of the item.
    assert!(changed["items"][0]["value"].get("$override").is_none());

    for (args, names) in [
        (vec!["describe", "registry", "--kind", "unit"], "units"),
        (
            vec![
                "describe",
                "registry",
                "--kind",
                "units",
                "--id",
                "rome:hastatii",
            ],
            "rome:hastati",
        ),
    ] {
        let (exit, envelope) = run(&args);
        assert_eq!(exit, Some(2), "{envelope}");
        let d = &envelope["diagnostics"][0];
        assert_eq!(d["code"], "cli.bad_argument");
        assert!(d["message"].as_str().unwrap().contains(names), "{d}");
    }
    let (exit, envelope) = run(&[
        "describe",
        "registry",
        "--kind",
        "maps",
        "--content-root",
        "nowhere",
    ]);
    assert_eq!(exit, Some(2), "{envelope}");
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.not_found");
}

/// T4-011's third criterion: `describe rules` names exactly the fields the
/// rules-read test walks (both go through `il_data::schema::rule_fields`),
/// each with its value, its unit and its description.
#[test]
fn the_rules_are_the_fields_the_read_test_knows() {
    let rules = data(&["describe", "rules"]);
    let fields = rules["fields"].as_array().unwrap();
    let named: Vec<String> = strings(&rules["fields"], "field");
    let known: Vec<String> = il_data::schema::rule_fields()
        .iter()
        .map(|(kind, path)| format!("rules.{}.{path}", kind.rules_file().unwrap()))
        .collect();
    assert_eq!(named, known);
    assert!(named.len() > 100, "{} fields", named.len());
    for field in fields {
        let name = field["field"].as_str().unwrap();
        assert!(
            !field["value"].is_null(),
            "{name}: the flagship sets every tunable"
        );
        assert_eq!(
            field["value"], field["default"],
            "{name}: no mod was loaded"
        );
        let unit = field["unit"]
            .as_str()
            .unwrap_or_else(|| panic!("{name} has no unit"));
        assert!(
            il_cli::describe::UNITS.contains(&unit),
            "{name}: unit {unit}"
        );
        assert!(!field["description"].as_str().unwrap().is_empty(), "{name}");
    }
    let shaken = fields
        .iter()
        .find(|f| f["field"] == "rules.morale.t_shaken")
        .unwrap();
    assert_eq!(shaken["rules"], json!(["SIM-MOR-003"]));
    assert_eq!(shaken["unit"], "morale");
    assert_eq!(shaken["file"], "morale");
    assert_eq!(shaken["path"], "t_shaken");

    // A mod's rules file changes the value and leaves the game's own
    // beside it; the field's name is what `sweep --set` takes.
    let overlay = Path::new(env!("CARGO_TARGET_TMPDIR")).join("describe_rules_mod");
    let _ = std::fs::remove_dir_all(&overlay);
    std::fs::create_dir_all(overlay.join("content/rules")).unwrap();
    std::fs::write(
        overlay.join("mod.json5"),
        r#"{ id: "describe_rules_mod", name_key: "describe_rules_mod.name", version: "0.1.0", engine_version: "*", dependencies: [{ id: "rome", version: ">=0.1.0" }] }"#,
    )
    .unwrap();
    std::fs::write(
        overlay.join("content/rules/combat.json5"),
        "{ projectile_cap: 7 }",
    )
    .unwrap();
    let with_mod = data(&["describe", "rules", "--mod", overlay.to_str().unwrap()]);
    let cap = |d: &Value| {
        d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["field"] == "rules.combat.projectile_cap")
            .unwrap()
            .clone()
    };
    assert_eq!(cap(&with_mod)["value"], 7);
    assert_eq!(cap(&with_mod)["default"], cap(&rules)["value"]);
    assert_ne!(cap(&rules)["value"], 7);
}

/// The variants of `enum CommandKind` as the source writes them.
fn variants_in_source() -> Vec<String> {
    let source =
        std::fs::read_to_string(root().join("crates/il_sim_battle/src/command.rs")).unwrap();
    let source = source.replace("\r\n", "\n");
    let start = source.find("pub enum CommandKind {\n").expect("the enum");
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    body.lines()
        .skip(1)
        .filter_map(|line| {
            // A variant stands at one level of indentation; its fields and
            // the comments stand deeper or begin with a slash.
            let name = line.strip_prefix("    ")?;
            let first = name.chars().next()?;
            first.is_ascii_uppercase().then(|| {
                name.chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect::<String>()
            })
        })
        .collect()
}

/// T4-011's fourth criterion: `describe commands` names every variant of
/// `CommandKind`, in the enum's order, and each example is a Command of
/// its kind in the shape a scenario file and the play protocol take.
#[test]
fn the_commands_are_the_variants_of_command_kind() {
    let commands = data(&["describe", "commands"]);
    let kinds = strings(&commands["commands"], "kind");
    let variants = variants_in_source();
    assert_eq!(variants.len(), 17, "{variants:?}");
    assert_eq!(kinds, variants);
    for row in commands["commands"].as_array().unwrap() {
        let kind = row["kind"].as_str().unwrap();
        let example: CommandKind = serde_json::from_value(row["example"].clone())
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(command_doc(&example).kind, kind);
        assert!(!row["summary"].as_str().unwrap().is_empty());
        assert!(!row["phases"].as_array().unwrap().is_empty(), "{kind}");
        for rejection in row["rejections"].as_array().unwrap() {
            assert!(
                !rejection["title"].as_str().unwrap().is_empty(),
                "{kind}: {rejection}"
            );
        }
    }
    assert_eq!(
        strings(&commands["common_rejections"], "code"),
        ["command.stale_tick", "command.wrong_phase"]
    );
}

/// T5-028: `describe commands` lists the campaign's commands too, in the
/// written form a campaign session and a recording take, and says which
/// of them the campaign carries out today.
#[test]
fn the_campaign_commands_are_listed_with_what_is_built() {
    use il_sim_campaign::WireCommand;
    let commands = data(&["describe", "commands"]);
    let rows = commands["campaign_commands"].as_array().unwrap();
    assert_eq!(
        strings(&commands["campaign_commands"], "kind"),
        [
            "MoveArmy",
            "Recruit",
            "Build",
            "Research",
            "SetTax",
            "MergeArmies",
            "SplitArmy",
            "DisbandRegiment",
            "Diplomacy",
            "EndTurn",
            "AutoResolve",
            "ApplyBattleResult",
            "CancelBuild",
            "CancelRecruit",
            "WithdrawDiplomacy"
        ]
    );
    let mut built = Vec::new();
    for row in rows {
        let kind = row["kind"].as_str().unwrap();
        let example: WireCommand = serde_json::from_value(row["example"].clone())
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(example.name(), kind);
        assert!(!row["summary"].as_str().unwrap().is_empty());
        let phases = row["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 1, "{kind}");
        assert!(
            phases[0] == "PlayerPhase" || phases[0] == "Resolution",
            "{kind}"
        );
        for rejection in row["rejections"].as_array().unwrap() {
            assert!(
                rejection["code"].as_str().unwrap().starts_with("order."),
                "{kind}: {rejection}"
            );
            assert!(!rejection["title"].as_str().unwrap().is_empty());
        }
        if row["built"] == true {
            built.push(kind);
        }
    }
    // Every command's rule is built: the skeleton's two, the armies' own
    // (T5-021), the answers to a battle (T5-025), `Build` (T5-022),
    // `Recruit` and `Research` (T5-023), `Diplomacy` (T5-024).
    assert_eq!(
        built,
        [
            "MoveArmy",
            "Recruit",
            "Build",
            "Research",
            "SetTax",
            "MergeArmies",
            "SplitArmy",
            "DisbandRegiment",
            "Diplomacy",
            "EndTurn",
            "AutoResolve",
            "ApplyBattleResult",
            "CancelBuild",
            "CancelRecruit",
            "WithdrawDiplomacy"
        ]
    );
    assert_eq!(
        strings(&commands["campaign_common_rejections"], "code"),
        [
            "order.unknown_faction",
            "order.faction_destroyed",
            "order.battle_pending",
            "order.not_your_phase",
            "order.out_of_sequence"
        ]
    );
    let output = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(["describe", "commands"])
        .output()
        .expect("il_cli runs");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("Diplomacy  [PlayerPhase]") && !text.contains("not built yet"),
        "{text}"
    );
    assert!(text.contains("Recruit  [PlayerPhase]"), "{text}");
    assert!(text.contains("MoveArmy  [PlayerPhase]"), "{text}");
    assert!(text.contains("SetTax  [PlayerPhase]"), "{text}");
}

/// The Commands the simulation rejects for the phase when every example is
/// given by player 0 in one tick.
fn refused_for_the_phase(core: &mut SessionCore) -> BTreeSet<&'static str> {
    for example in command_examples() {
        core.queue(PlayerId(0), example);
    }
    let out = core.step(&mut NoopObserver);
    out.rejected
        .iter()
        .filter(|(_, reason)| matches!(reason, RejectReason::WrongPhase))
        .map(|(command, _)| command_doc(&command.kind).kind)
        .collect()
}

/// The Commands whose table entry does not list `phase`.
fn not_listed_for(phase: &str) -> BTreeSet<&'static str> {
    command_examples()
        .iter()
        .map(command_doc)
        .filter(|doc| !doc.phases.contains(&phase))
        .map(|doc| doc.kind)
        .collect()
}

/// The `phases` of the table are what the simulation does: in each phase,
/// the Commands it rejects with `command.wrong_phase` are exactly those the
/// table does not list for it.
#[test]
fn the_phases_are_the_ones_the_simulation_takes_a_command_in() {
    let regs = il_cli::load_registries(&root().join("game")).unwrap();
    let scenario =
        il_cli::load_scenario(&root().join("tests/scenarios/phases_all_four.json5")).unwrap();
    let open = || {
        SessionCore::from_scenario(
            &scenario,
            Arc::clone(&regs),
            1,
            &AiPlayers::None,
            None,
            false,
        )
        .unwrap()
    };

    let mut core = open();
    assert_eq!(core.world.phase(), BattlePhase::Deployment);
    assert_eq!(
        refused_for_the_phase(&mut core),
        not_listed_for("Deployment")
    );

    let mut core = open();
    core.queue(PlayerId(0), CommandKind::ConfirmDeployment);
    core.queue(PlayerId(1), CommandKind::ConfirmDeployment);
    for _ in 0..200 {
        if core.world.phase() == BattlePhase::Battle {
            break;
        }
        core.step(&mut NoopObserver);
    }
    assert_eq!(core.world.phase(), BattlePhase::Battle);
    let mut ended = core.mark();
    assert_eq!(refused_for_the_phase(&mut core), not_listed_for("Battle"));

    // The battle ended by a surrender: only what is recorded is taken.
    core.rewind(&ended).unwrap();
    ended = core.mark();
    let _ = ended;
    core.queue(PlayerId(0), CommandKind::Surrender);
    for _ in 0..200 {
        if core.world.phase() == BattlePhase::Ended {
            break;
        }
        core.step(&mut NoopObserver);
    }
    assert_eq!(core.world.phase(), BattlePhase::Ended);
    assert_eq!(refused_for_the_phase(&mut core), not_listed_for("Ended"));
    assert_eq!(
        not_listed_for("Pursuit"),
        not_listed_for("Battle"),
        "the simulation treats the two alike"
    );
}

/// The inputs are the ones the action-set schema lets a consideration name.
#[test]
fn the_ai_inputs_are_the_schemas() {
    let inputs = data(&["describe", "ai-inputs"]);
    let mut named = strings(&inputs["inputs"], "input");
    let schema: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("docs/schemas/ai-action-set.schema.json")).unwrap(),
    )
    .unwrap();
    let mut allowed: Vec<String> = schema["$defs"]["input"]["enum"]
        .as_array()
        .expect("the input vocabulary")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    named.sort();
    allowed.sort();
    assert_eq!(named, allowed);
    for row in inputs["inputs"].as_array().unwrap() {
        let scope = row["scope"].as_str().unwrap();
        assert!(
            ["any", "regiment", "army", "campaign"].contains(&scope),
            "{row}"
        );
        assert!(!row["description"].as_str().unwrap().is_empty());
    }
    let only: Vec<String> = inputs["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["scope"] == "any")
        .map(|r| r["input"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(only, ["constant"]);
}

/// Every kind names a schema file that exists and a section of the Modding
/// SDK Spec that exists; the diagnostics are the explain table.
#[test]
fn the_kinds_point_at_what_exists() {
    let kinds = data(&["describe", "kinds"]);
    let rows = kinds["kinds"].as_array().unwrap();
    assert_eq!(rows.len(), il_data::KindTag::ALL.len());
    let sdk = std::fs::read_to_string(root().join("docs/06-modding-sdk-spec.md")).unwrap();
    for row in rows {
        let kind = row["kind"].as_str().unwrap();
        assert!(
            root().join(row["schema_file"].as_str().unwrap()).is_file(),
            "{kind}"
        );
        let section = row["sdk"].as_str().unwrap();
        assert!(
            sdk.lines().any(|l| l.starts_with('#')
                && l.trim_start_matches('#')
                    .trim_start()
                    .starts_with(&format!("{section} "))),
            "{kind}: no section {section} in the Modding SDK Spec"
        );
        // The schema is the one `il_cli schema` prints for the kind.
        let by_kind = data(&["schema", kind]);
        assert_eq!(by_kind["name"], row["schema"], "{kind}");
    }
    let registries: Vec<String> = rows
        .iter()
        .filter(|r| r["registry"] == true)
        .map(|r| r["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(registries.len(), 15);
    assert!(registries.contains(&"ai/profiles".to_string()));
    assert!(registries.contains(&"campaign".to_string()));

    let codes = data(&["describe", "diagnostics"]);
    assert_eq!(
        codes["codes"].as_array().unwrap().len(),
        il_cli::codes::all().len()
    );
}

/// `il_cli schema` has every file of `docs/schemas/` and prints each as it
/// is written.
#[test]
fn every_schema_is_printed_as_its_file() {
    let dir = root().join("docs/schemas");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".schema.json"))
        .collect();
    on_disk.sort();
    let embedded: Vec<&str> = il_cli::schemas::all()
        .iter()
        .map(|(file, _)| *file)
        .collect();
    assert_eq!(embedded, on_disk);
    for (file, text) in il_cli::schemas::all() {
        assert_eq!(
            text,
            std::fs::read_to_string(dir.join(file)).unwrap(),
            "{file}: rebuild il_cli"
        );
    }
    let listed = data(&["schema", "--list"]);
    assert_eq!(listed["schemas"].as_array().unwrap().len(), on_disk.len());

    // The text mode prints the file itself.
    let output = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(["schema", "scenario"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        std::fs::read_to_string(dir.join("scenario.schema.json")).unwrap()
    );
    let scenario = data(&["schema", "scenario"]);
    assert_eq!(scenario["file"], "docs/schemas/scenario.schema.json");
    assert!(scenario["schema"]["properties"]["map_id"]["description"].is_string());

    let (exit, envelope) = run(&["schema", "unit-typ"]);
    assert_eq!(exit, Some(2), "{envelope}");
    assert_eq!(envelope["diagnostics"][0]["code"], "cli.bad_argument");
    assert!(
        envelope["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("unit-type")
    );
}
