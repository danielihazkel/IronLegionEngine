//! `il_cli autoresolve` end to end (T2-071): the four-phase scenario ends
//! with a winner and prints a result that parses back; a tick cap that cuts
//! the battle short reports no winner and `ended == false`.

use std::path::{Path, PathBuf};

use il_cli::autoresolve::{AiPlayers, AutoresolveOptions, autoresolve, engine_feed};
use il_cli::session::SessionCore;
use il_core::{PlayerId, Tick};
use il_sim_battle::{
    BattleResult, BattleWorld, Command, CommandKind, NoopObserver, ScriptedCommands,
};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn options(max_ticks: Option<u32>) -> AutoresolveOptions {
    AutoresolveOptions {
        scenario: root().join("tests/scenarios/phases_all_four.json5"),
        max_ticks,
        threads: 1,
        report: None,
        content_root: root().join("game"),
        mods: Vec::new(),
        ai: AiPlayers::None,
        record_replay: None,
    }
}

/// T2-082 (plan decision 17): by default every side goes to the engine and
/// the script is dropped; the AI-versus-AI skirmish ends with a winner.
/// (The four-phase scenario's blind armies aim at each other's zone
/// centres, which on the test map never brings them within sight.)
#[test]
fn the_default_hands_every_side_to_the_engine() {
    let mut out = Vec::new();
    let opts = AutoresolveOptions {
        ai: AiPlayers::All,
        scenario: root().join("tests/scenarios/ai_skirmish_300.json5"),
        max_ticks: Some(12_000),
        ..options(None)
    };
    let (result, ended) = autoresolve(&opts, &mut out).unwrap();
    assert!(ended);
    assert!(result.winner.is_some(), "{result:?}");
    assert!(result.duration_ticks > 0);
    let total_killed = result.summary.total_killed;
    assert!(total_killed > 0, "the armies fought: {result:?}");
}

#[test]
fn the_four_phase_scenario_resolves_to_a_winner() {
    let mut out = Vec::new();
    let (result, ended) = autoresolve(&options(None), &mut out).unwrap();
    assert!(ended);
    assert_eq!(result.winner, Some(0));
    let parsed: BattleResult = serde_json::from_slice(&out).unwrap();
    assert_eq!(parsed, result);
    assert!(result.duration_ticks > 0);
}

#[test]
fn a_tick_cap_cuts_the_battle_short_without_a_winner() {
    let mut out = Vec::new();
    let (result, ended) = autoresolve(&options(Some(5)), &mut out).unwrap();
    assert!(!ended);
    assert_eq!(result.winner, None);
    assert_eq!(result.duration_ticks, 0, "still deploying at tick 5");
}

/// T4-020: the session core feeds a battle exactly as `autoresolve`'s own
/// loop fed it before the two were made one (the scripted commands kept,
/// then at tick 1 the hand-overs to the engine, issued as the engine), so a
/// replay recorded through the core is the replay that loop recorded. The
/// loop is kept here, written out, as the reference.
#[test]
fn the_session_core_records_what_autoresolves_loop_recorded() {
    const TICKS: u32 = 300;
    let regs = il_cli::load_registries(&root().join("game")).unwrap();
    let scenario =
        il_cli::load_scenario(&root().join("tests/scenarios/phases_all_four.json5")).unwrap();
    // One player handed over and one kept, so both halves of the feed show.
    let hand_over = AiPlayers::Players(vec![scenario.setup.sides[1].player]);
    let (taken, kept) = engine_feed(&scenario, &hand_over);
    assert!(!taken.is_empty(), "a player is handed to the engine");

    let mut world = BattleWorld::new(&scenario.setup, regs.clone()).unwrap();
    let mut script = ScriptedCommands::new(kept.clone());
    let mut reference = il_save::Replay {
        setup: scenario.setup.clone(),
        commands: Vec::new(),
        ai_commands: Vec::new(),
        hashes: Vec::new(),
        checkpoints: Vec::new(),
        ended_tick: None,
    };
    for _ in 0..TICKS {
        let next = world.tick().next();
        let mut commands = script.take_for(next);
        if next == Tick(1) {
            commands.extend(taken.iter().enumerate().map(|(seq, from)| Command {
                tick: Tick(1),
                player: PlayerId::ENGINE_AI,
                seq: seq as u16,
                kind: CommandKind::TransferControl {
                    from: *from,
                    to: PlayerId::ENGINE_AI,
                },
            }));
        }
        let out = world.step(&commands);
        reference.commands.extend(commands);
        reference.ai_commands.extend(out.ai_commands);
        reference.hashes.push(out.hash);
    }

    let world = BattleWorld::new(&scenario.setup, regs.clone()).unwrap();
    let mut core = SessionCore::new(world, ScriptedCommands::new(kept), taken);
    for _ in 0..TICKS {
        core.step(&mut NoopObserver);
    }
    let recorded = core.replay().expect("the world has a setup");
    assert!(!recorded.commands.is_empty() && !recorded.ai_commands.is_empty());
    assert_eq!(recorded, reference);
    assert_eq!(recorded.to_bytes(), reference.to_bytes());
    assert!(il_save::verify(&recorded, regs, 1).unwrap().ok());
}
