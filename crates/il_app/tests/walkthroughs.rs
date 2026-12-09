//! The walkthroughs of docs/08 that a person used to watch, run as commands
//! (T4-052, REQ-TEST-007): the melee, volley, rout, hill and AI checks and
//! the save, load and replay check, each an application script under
//! `tests/app_scripts/` played without a window on the software adapter.
//!
//! A script waits, clicks and captures; this file reads what it left (the
//! widget trees, the captures' sidecars, the quick save, the replays) and
//! holds each "expect" of the walkthrough as a relation, not as a number: a
//! blessed change to a battle's results moves the numbers and leaves these
//! standing. `crates/il_app/tests/script.rs` has the walkthroughs that
//! needed hands (§2a, §2b, §4, §4f) and proves a script repeats itself.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;

use il_cli::observe::{Detail, View, frame_detail, observe};
use il_cli::replay::{ReplayOptions, read_replay, replay};
use il_sim_battle::{BattleFrame, BattleWorld, CommandKind, Snapshot};
use serde_json::Value;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn utf8(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

fn json(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// What a script that passed left behind.
struct Run {
    out: PathBuf,
    data: Value,
}

impl Run {
    /// The widgets of the tree a `tree` step named.
    fn tree(&self, name: &str) -> Tree {
        let tree = json(&self.out.join(format!("{name}.tree.json")));
        Tree {
            name: name.to_string(),
            tick: tree["tick"].as_u64().expect("a battle's tree has a tick"),
            widgets: tree["widgets"].as_array().expect("the widgets").clone(),
        }
    }

    /// The `battle` object of the sidecar a `shot` step wrote.
    fn shot(&self, name: &str) -> Value {
        let image = self.out.join(format!("{name}.png"));
        assert!(
            image.metadata().is_ok_and(|m| m.len() > 1000),
            "{} is a picture",
            image.display()
        );
        json(&image.with_extension("json"))["battle"].clone()
    }

    /// The replays the run wrote, the shortest first.
    fn replays(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(self.out.join("replays"))
            .expect("the replays folder")
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort_by_key(|f| f.metadata().map_or(0, |m| m.len()));
        files
    }
}

struct Tree {
    name: String,
    tick: u64,
    widgets: Vec<Value>,
}

/// A side's line of the casualties panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Side {
    alive: u64,
    killed: u64,
    fled: u64,
}

impl Tree {
    fn text(&self, id: &str) -> String {
        self.widgets
            .iter()
            .find(|w| w["id"] == id)
            .unwrap_or_else(|| panic!("no widget `{id}` in the tree `{}`", self.name))["text"]
            .as_str()
            .unwrap_or_else(|| panic!("`{id}` shows no text in the tree `{}`", self.name))
            .to_string()
    }

    /// "121 alive · 0 killed · 0 fled", read back into its three numbers.
    fn side(&self, side: usize) -> Side {
        let line = self.text(&format!("casualties.side.{side}.line"));
        let numbers: Vec<u64> = line
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().expect("a count"))
            .collect();
        assert_eq!(numbers.len(), 3, "the casualties line `{line}`");
        Side {
            alive: numbers[0],
            killed: numbers[1],
            fled: numbers[2],
        }
    }

    /// The first number a widget shows ("8 volleys", "155/161").
    fn number(&self, id: &str) -> u64 {
        let text = self.text(id);
        text.split(|c: char| !c.is_ascii_digit())
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| panic!("`{id}` shows no number: `{text}`"))
            .parse()
            .expect("a count")
    }
}

/// Runs `il_app <before…> --script tests/app_scripts/<name>.json5 --out
/// <scratch> --offscreen --adapter software --json` from the workspace
/// root; the script passes, every step of it.
fn play(name: &str, before: &[&str]) -> Run {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("walkthroughs")
        .join(name);
    let _ = std::fs::remove_dir_all(&out);
    let script = root().join(format!("tests/app_scripts/{name}.json5"));
    let output: Output = Command::new(env!("CARGO_BIN_EXE_il_app"))
        .current_dir(root())
        .env_remove("IL_HIDE_ADAPTERS")
        .args(before)
        .args(["--script", utf8(&script), "--out", utf8(&out)])
        .args(["--offscreen", "--adapter", "software", "--json"])
        .output()
        .expect("il_app runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let envelope: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{name}: not one JSON document ({e}):\n{stdout}\n{stderr}"));
    assert_eq!(
        output.status.code(),
        Some(0),
        "{name} passes:\n{stderr}\n{}",
        serde_json::to_string_pretty(&envelope["diagnostics"]).unwrap()
    );
    let data = envelope["data"].clone();
    assert_eq!(data["failed"], Value::Null);
    assert_eq!(data["steps"], data["steps_run"], "{name}: every step ran");
    Run { out, data }
}

fn drawn(battle: &Value, side: usize) -> u64 {
    let of = &battle["drawn"]["by_side"][side];
    of["soldiers"].as_u64().expect("soldiers") + of["blocks"].as_u64().expect("blocks")
}

/// §4a, the melee check: the line closes, the two regiments lock together,
/// the dead stay on the ground, the weaker side thins out first and breaks
/// before it is wiped out.
#[test]
fn the_melee_check() {
    let run = play(
        "melee_check",
        &["tests/scenarios/bands/melee_hastati_vs_velites.json5"],
    );
    let start = run.tree("start");
    let (hastati, velites) = (start.side(0), start.side(1));
    assert_eq!((hastati.killed, velites.killed), (0, 0));

    // Locked together: both drawn soldier by soldier, the dead among them.
    let locked = run.tree("locked");
    assert_eq!(locked.text("hud.phase"), "Battle");
    assert!(locked.side(1).killed > 0, "soldiers fall");
    assert!(
        locked.side(1).killed > locked.side(0).killed,
        "the weaker side thins out first: {:?} against {:?}",
        locked.side(0),
        locked.side(1)
    );
    let shot = run.shot("locked");
    assert_eq!(shot["drawn"]["regiments"], 2);
    assert!(
        shot["drawn"]["corpses"].as_u64().is_some_and(|n| n > 0),
        "the fallen stay on the ground: {}",
        shot["drawn"]
    );

    // The losing regiment breaks before it is wiped out, and runs.
    let broken = run.tree("broken");
    assert!(broken.side(1).fled > 0);
    assert!(
        broken.side(1).alive > 0,
        "it broke with soldiers left: {:?}",
        broken.side(1)
    );
    run.shot("broken");
    let result = run.tree("result");
    assert_eq!(result.text("hud.phase"), "Ended");
    let lost = result.side(1);
    assert_eq!(lost.alive, 0, "the routers left the field: {lost:?}");
    assert_eq!(lost.killed + lost.fled, velites.alive);
    assert!(lost.fled > 0);
    assert!(result.side(0).alive > hastati.alive / 2);
}

/// §4b, the volley check: javelins in the air, a few fall each time, hold
/// fire stops it and fire at will resumes it, and after eight volleys the
/// velites have nothing left and stop.
#[test]
fn the_volley_check() {
    let run = play(
        "volley_check",
        &["tests/scenarios/bands/volley_velites_vs_hastati.json5"],
    );
    let start = run.tree("start");
    let volleys = start.number("cards.0.volleys");
    assert_eq!(volleys, 8, "the velites carry eight volleys");
    assert_eq!(start.side(1).killed, 0);

    let air = run.shot("in_the_air");
    assert!(
        air["drawn"]["projectiles"].as_u64().is_some_and(|n| n > 50),
        "a volley in the air: {}",
        air["drawn"]
    );

    // Held: the card counts no volley more, and nobody falls.
    let (held, still) = (run.tree("held"), run.tree("still_held"));
    assert!(still.tick >= held.tick + 200, "ten seconds apart");
    assert!(held.number("cards.0.volleys") < volleys);
    assert!(held.number("cards.0.volleys") > 0);
    assert_eq!(
        held.number("cards.0.volleys"),
        still.number("cards.0.volleys")
    );
    assert!(held.side(1).killed > 0, "a few fell to the first volleys");
    assert_eq!(held.side(1), still.side(1), "nobody falls while they hold");
    assert_eq!(still.text("command.fire"), "Fire at will");

    let (spent, after) = (run.tree("spent"), run.tree("after"));
    // At will again they throw volley after volley, until the javelins are
    // gone or the hastati break under them and nobody is left to throw at.
    // (The card rounds the mean up: a man at the end of the line who never
    // had anybody in reach still carries his.)
    assert!(
        spent.number("cards.0.volleys") + 3 <= still.number("cards.0.volleys"),
        "{} volleys left of {}",
        spent.number("cards.0.volleys"),
        still.number("cards.0.volleys")
    );
    if spent.text("hud.phase") == "Battle" {
        assert!(spent.number("cards.0.volleys") <= 1, "eight volleys thrown");
    }
    assert_eq!(
        spent.number("cards.0.volleys"),
        after.number("cards.0.volleys")
    );
    assert!(spent.side(1).killed > still.side(1).killed);
    assert_eq!(
        spent.side(1).killed,
        after.side(1).killed,
        "then they throw no more"
    );
    assert_eq!(after.side(0).killed, 0, "nobody moved, nobody fought back");
}

/// §4c, the rout check: charged from behind, the hastati break, run for
/// their edge and are cut down as they go.
#[test]
fn the_rout_check() {
    let run = play(
        "rout_check",
        &["tests/scenarios/bands/melee_cavalry_rear_charge.json5"],
    );
    let start = run.tree("start");
    let hastati = start.side(0);
    let charged = run.tree("charged");
    assert!(charged.tick > 200, "the charge comes after the lines met");
    assert_eq!(charged.side(0).fled, 0, "the line held until the charge");

    let rout = run.tree("rout");
    assert!(
        rout.tick < charged.tick + 1200,
        "the line dissolves within a minute of the charge: tick {} after {}",
        rout.tick,
        charged.tick
    );
    assert!(rout.side(0).fled > 0);
    assert!(rout.side(0).alive > 0);
    assert!(
        rout.number("cards.0.strength") < hastati.alive,
        "the card counts the ones still on the field"
    );
    run.shot("rout");

    let result = run.tree("result");
    let lost = result.side(0);
    assert_eq!(lost.alive, 0, "{lost:?}");
    assert_eq!(lost.killed + lost.fled, hastati.alive);
    assert!(lost.fled > lost.killed, "most ran: {lost:?}");
    assert!(
        lost.killed > rout.side(0).killed,
        "some were cut down as they ran"
    );
}

/// §4d, the hill check: an enemy out of sight is not drawn, one that was
/// seen leaves its mark where it was last seen for as long as it is
/// remembered, and coming back into sight draws it again.
#[test]
fn the_hill_check() {
    let run = play("hill_check", &["tests/scenarios/idle_1000.json5"]);
    let marks = |battle: &Value| battle["drawn"]["ghosts"].as_u64().expect("ghosts");
    let far = run.shot("far");
    assert!(drawn(&far, 0) > 0, "the player's own regiment is drawn");
    assert_eq!(
        (drawn(&far, 1), marks(&far)),
        (0, 0),
        "200 m is further than a regiment sees"
    );
    let seen = run.shot("seen");
    assert!(drawn(&seen, 1) > 0, "seen from 80 m: {}", seen["drawn"]);
    assert_eq!(marks(&seen), 0);

    let hidden = run.shot("hidden");
    assert_eq!(
        drawn(&hidden, 1),
        0,
        "behind the trees: {}",
        hidden["drawn"]
    );
    assert_eq!(marks(&hidden), 1, "the mark of where it was last seen");
    assert!(drawn(&hidden, 0) > 0);

    let forgotten = run.shot("forgotten");
    assert_eq!((drawn(&forgotten, 1), marks(&forgotten)), (0, 0));

    let again = run.shot("seen_again");
    assert!(drawn(&again, 1) > 0, "seen again: {}", again["drawn"]);
    assert_eq!(marks(&again), 0);
}

/// §4e, the AI check: the engine's hoplites, set in a phalanx by the file,
/// meet the cavalry's charge in a square, by an order of the engine's own.
#[test]
fn the_ai_check() {
    let scenario = "tests/scenarios/bands/melee_hoplites_vs_cavalry.json5";
    let source = std::fs::read_to_string(root().join(scenario)).unwrap();
    assert!(
        source.contains("rome:phalanx") && !source.contains("rome:square"),
        "the file sets a phalanx and scripts no square"
    );
    let run = play("ai_check", &[scenario, "--ai", "0"]);
    let met = run.tree("met");
    assert_eq!(met.side(0).fled, 0);
    run.shot("charge_met");

    // The battle as it was saved when the charge arrived, seen whole.
    let regs =
        Arc::new(il_data::load_roots(&[root().join("game")]).unwrap_or_else(|d| panic!("{d}")));
    let save = il_cli::session::read_save(&run.out.join("saves/quick.ilsv"), &regs)
        .unwrap_or_else(|e| panic!("{e:#}"));
    let snapshot = Snapshot::from_bytes(&save.snapshot).expect("the snapshot");
    let world = BattleWorld::restore(&snapshot, regs).unwrap_or_else(|e| panic!("{e}"));
    let frame = BattleFrame::capture(&world, frame_detail(View::Debug));
    let seen = observe(&frame, world.hash(), View::Debug, Detail::Regiments, 0);
    let hoplites = seen["regiments"]
        .as_array()
        .expect("the regiments")
        .iter()
        .find(|r| r["side"] == 0)
        .expect("the hoplites");
    assert_eq!(hoplites["formation"], "rome:square", "{hoplites}");

    // The order was the engine's: no command of a player's gave it.
    let square = |kind: &CommandKind| matches!(kind, CommandKind::SetFormation { template, .. } if template.to_string() == "rome:square");
    assert!(
        save.replay.ai_commands.iter().any(|c| square(&c.kind)),
        "the engine ordered the square: {:?}",
        save.replay
            .ai_commands
            .iter()
            .map(|c| &c.kind)
            .collect::<Vec<_>>()
    );
    assert!(
        !save.replay.commands.iter().any(|c| square(&c.kind))
            || save.replay.commands.len() == save.replay.ai_commands.len()
    );
}

/// §4g, save, load and replay: a quick load brings back the saved moment
/// with the same clock, cards and casualties, and the battle goes on as it
/// went the first time; the battle left behind and the battle fought out
/// each leave a replay that verifies; and the application plays the longer
/// one back to the same end, taking no order on the way.
#[test]
fn the_save_load_and_replay_check() {
    let run = play(
        "save_load",
        &[
            "tests/scenarios/bands/melee_hoplites_vs_hastati.json5",
            "--ai",
            "1",
        ],
    );
    let same = |a: &Tree, b: &Tree| {
        for id in [
            "hud.clock",
            "casualties.side.0.line",
            "casualties.side.1.line",
            "cards.0.strength",
        ] {
            assert_eq!(
                a.text(id),
                b.text(id),
                "`{id}` at `{}` and at `{}`",
                a.name,
                b.name
            );
        }
    };
    let (saved, later) = (run.tree("saved"), run.tree("later"));
    let (loaded, again) = (run.tree("loaded"), run.tree("later_again"));
    assert!(saved.side(0).killed + saved.side(1).killed > 0);
    assert!(
        later.side(0).killed + later.side(1).killed > saved.side(0).killed + saved.side(1).killed,
        "the fight went on after the save"
    );
    // Back at the saved moment (the frames of the load itself may hold one
    // tick more), and on from it exactly as the first time.
    assert!(loaded.tick >= saved.tick && loaded.tick <= saved.tick + 2);
    same(&saved, &loaded);
    assert_eq!(again.tick - loaded.tick, later.tick - saved.tick);
    same(&later, &again);

    // Two replays: the battle the load left, and the battle to its end.
    let replays = run.replays();
    assert_eq!(replays.len(), 2, "{replays:?}");
    let verify = |file: &Path| {
        let mut printed = Vec::new();
        let outcome = replay(
            &ReplayOptions {
                file: file.to_path_buf(),
                verify: true,
                threads: 2,
                content_root: root().join("game"),
                mods: Vec::new(),
                force: false,
            },
            &mut printed,
        )
        .unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!(
            outcome.exit_code(),
            0,
            "{}",
            String::from_utf8_lossy(&printed)
        );
        outcome.final_hash.expect("a verified replay has its hash")
    };
    verify(&replays[0]);
    let final_hash = verify(&replays[1]);
    let (_, whole) = read_replay(&replays[1]).unwrap_or_else(|e| panic!("{e:#}"));
    let ended = u64::from(whole.ended_tick.expect("the battle ended"));
    assert_eq!(run.data["tick"].as_u64(), Some(ended));
    assert_eq!(run.data["state_hash"], final_hash.to_string());

    // The application plays it back to the same end.
    let playback = play("replay_playback", &["--replay", utf8(&replays[1])]);
    assert_eq!(playback.data["tick"].as_u64(), Some(ended));
    assert_eq!(
        playback.data["state_hash"],
        final_hash.to_string(),
        "the playback ends on the recording's hash"
    );
    // An order given during the playback is not taken: the regiment the
    // click chose stands as the recording has it.
    let ordered = playback.tree("ordered");
    assert_eq!(ordered.text("command.selection.0.order"), "idle");
    let end = playback.tree("end");
    assert_eq!(end.text("hud.phase"), "Ended");
    same(&run.tree("result"), &end);
}

/// §4f items 1 to 6, the battle's panels by the mouse alone: what they show
/// before a blow, the minimap's two buttons, a card's double click, the
/// command card's buttons, a right click on an enemy, and the counts as
/// soldiers fall. (Items 2, 3, 7 and 8 are `mouse_only_battle`'s.)
#[test]
fn the_battle_panels_check() {
    let script = "tests/app_scripts/battle_panels.json5";
    let source = std::fs::read_to_string(root().join(script)).unwrap();
    assert!(!source.contains("op: \"key\""), "the mouse alone");
    let run = play(
        "battle_panels",
        &[
            "tests/scenarios/bands/melee_hoplites_vs_hastati.json5",
            "--ai",
            "1",
        ],
    );
    // 1. Nothing lost, a full card.
    let start = run.tree("start");
    assert_eq!((start.side(0).killed, start.side(1).killed), (0, 0));
    assert_eq!(start.number("cards.0.strength"), start.side(0).alive);

    // 4 and 2. The minimap's left click takes the camera to the place
    // clicked (its middle is the field's, 800 by 600 m), a card's double
    // click to the regiment.
    let centre = |shot: &str| {
        let camera = &run.shot(shot)["camera"]["center"];
        (
            camera["x"].as_f64().expect("x"),
            camera["y"].as_f64().expect("y"),
        )
    };
    let middle = centre("at_the_middle");
    assert!(
        (middle.0 - 400.0).abs() < 5.0 && (middle.1 - 300.0).abs() < 5.0,
        "{middle:?}"
    );
    let regiment = centre("at_the_regiment");
    assert!(
        (regiment.0 - 300.0).abs() < 5.0 && (regiment.1 - 150.0).abs() < 5.0,
        "{regiment:?}"
    );

    // 5. The buttons did what they say.
    let ordered = run.tree("ordered");
    assert!(
        ordered
            .text("command.selection.0.formation")
            .starts_with("Line"),
        "F2: Line"
    );
    assert_eq!(ordered.text("command.run"), "Walk", "the run flag is on");
    assert!(
        ordered
            .text("command.selection.0.statuses")
            .starts_with("Shield wall"),
        "the ability is up"
    );

    // 6. As soldiers fall, the card and the casualties line count them.
    let fighting = run.tree("fighting");
    let fallen = fighting.side(0).killed + fighting.side(1).killed;
    assert!(fallen > 0);
    assert_eq!(
        fighting.number("cards.0.strength"),
        fighting.side(0).alive,
        "the card counts the same soldiers as the casualties line"
    );

    // What the clicks became, from the replay the surrender left.
    let replays = run.replays();
    assert_eq!(replays.len(), 1);
    let (_, replay) = read_replay(&replays[0]).unwrap_or_else(|e| panic!("{e:#}"));
    let mine: Vec<&CommandKind> = replay
        .commands
        .iter()
        .filter(|c| c.player.0 == 0)
        .map(|c| &c.kind)
        .collect();
    let has = |what: &str, test: &dyn Fn(&CommandKind) -> bool| {
        assert!(mine.iter().any(|k| test(k)), "no {what} in {mine:?}");
    };
    has(
        "formation order",
        &|k| matches!(k, CommandKind::SetFormation { template, .. } if template.to_string() == "rome:line"),
    );
    has("run order", &|k| {
        matches!(k, CommandKind::SetSpeedMode { .. })
    });
    has("ability", &|k| matches!(k, CommandKind::UseAbility { .. }));
    has("move from the minimap's right click", &|k| {
        matches!(k, CommandKind::Move { .. })
    });
    has("attack on the regiment under the right click", &|k| {
        matches!(k, CommandKind::AttackRegiment { .. })
    });
    has("surrender", &|k| matches!(k, CommandKind::Surrender));
}
