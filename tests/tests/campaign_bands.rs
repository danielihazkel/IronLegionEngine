//! T5-031: the flagship's campaign bands (REQ-TEST-004, Simulation Spec
//! §15.3.1). The files under `game/campaign_bands/` are held to the six
//! statements and run over their full seed counts and turns on every push:
//! twenty seeds of sixty turns take about a second, and a campaign is the
//! same on every system and in every build. The nightly workflow runs the
//! command itself in release, `il_cli campaign bands`.
//!
//! The steady campaign the bands hold is the owner's choice of 2026-12-16:
//! no power destroyed before turn 20, every power's treasury positive at
//! turn 10, a province changing hands by turn 30, each power having taken
//! one by turn 15, two powers at war by turn 40 and nobody the winner
//! before turn 60, each in at least 80 % of 20 seeds.

use il_cli::bands::band_files;
use il_cli::campaign_bands::{
    BandEvent, CampaignBandOptions, Clause, FOLDER, load_file, run_bands,
};
use il_tests::game_root;

fn options() -> CampaignBandOptions {
    let mut o = CampaignBandOptions::new(game_root().join(FOLDER));
    o.content_root = game_root();
    o.jobs = std::thread::available_parallelism().map_or(4, |n| n.get());
    o
}

/// The six statements are in the flagship's files, each asked of at least
/// 80 % of 20 seeds, beside the clause that no command of the engine's is
/// refused.
#[test]
fn the_flagships_files_state_the_steady_campaign() {
    let mut clauses = Vec::new();
    for path in band_files(&options().dir).unwrap_or_else(|e| panic!("{e:#}")) {
        let file = load_file(&path).unwrap_or_else(|e| panic!("{e:#}"));
        assert_eq!(file.campaign, "rome:mediterranean", "{}", path.display());
        assert!(file.bands.seeds >= 20, "{}", path.display());
        for a in file.bands.assertions {
            assert!(a.active, "{}", a.name);
            assert!(a.min_fraction >= 0.8, "{}", a.name);
            clauses.push(a.kind);
        }
    }
    let every = |f: &str| f == "*";
    let has = |what: &dyn Fn(&Clause) -> bool| clauses.iter().any(what);
    assert!(has(
        &|c| matches!(c, Clause::AliveAt { faction, turn: 20 } if every(faction))
    ));
    assert!(has(&|c| matches!(c,
        Clause::ValueAt { faction, column, turn: 10, min: Some(m), .. }
            if every(faction) && column == "treasury" && *m >= 1.0)));
    assert!(has(&|c| matches!(
        c,
        Clause::HappensBy {
            event: BandEvent::ProvinceCaptured,
            turn: 30,
            faction: None
        }
    )));
    assert!(has(&|c| matches!(c,
        Clause::HappensBy { event: BandEvent::ProvinceCaptured, turn: 15, faction: Some(f) }
            if every(f))));
    assert!(has(&|c| matches!(
        c,
        Clause::HappensBy {
            event: BandEvent::WarBetweenPowers,
            turn: 40,
            faction: None
        }
    )));
    assert!(has(&|c| matches!(
        c,
        Clause::NotBefore {
            event: BandEvent::Victory,
            turn: 60,
            faction: None
        }
    )));
    assert!(has(&|c| matches!(c, Clause::NoRejectedCommands)));
}

/// A cut run, as the guard's smoke makes it: one seed and a few turns. The
/// files load, the campaign they name plays, and the engine's factions
/// give no command the rules refuse; what the cut run did not reach is
/// skipped.
#[test]
fn the_flagships_files_play_a_few_turns() {
    let mut opts = options();
    opts.seeds = Some(1);
    opts.turns = Some(6);
    let report = run_bands(&opts, &mut std::io::sink()).unwrap_or_else(|e| panic!("{e:#}"));
    assert!(!report.files.is_empty());
    assert_eq!(report.failed, 0);
    assert_eq!(report.rejected, 0);
    assert!(
        report.passed >= 1,
        "the clause on refused commands is judged"
    );
    assert!(report.skipped >= 6, "the six statements read later turns");
}

/// The flagship's campaign bands over their full seed counts and turns.
#[test]
fn the_steady_campaign_holds() {
    let opts = options();
    let mut out = Vec::new();
    let report = run_bands(&opts, &mut out).unwrap_or_else(|e| panic!("{e:#}"));
    println!("{}", String::from_utf8_lossy(&out));
    assert_eq!(report.skipped, 0);
    assert_eq!(
        report.failed, 0,
        "{} campaign band assertions failed",
        report.failed
    );
    assert_eq!(report.rejected, 0);
}
