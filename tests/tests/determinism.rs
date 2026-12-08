//! T0-050: determinism over every scenario (REQ-TEST-002, TDD §17).
//!
//! For each file in `tests/scenarios/` (the classic corpus), each band file
//! under `tests/scenarios/bands/` (T2-112, stepped through the band
//! harness's `SeedDriver` so its morale pins and general kills apply) and
//! the 10k fight `perf_10k.json5` and the 20k fight `large/perf_20k.json5`
//! (T3-026): run the file's determinism budget
//! (`determinism: { ticks, snapshot_at }`, default 10,000 / 5,000) with 1
//! thread and with 8 threads, feeding the scenario's scripted commands
//! (T1-081), and compare the per-tick hash vectors; snapshot the 1-thread
//! run at `snapshot_at`, restore into a fresh world, run to the end and
//! compare the tail. Failures name the first divergent tick. The three
//! corpora are separate tests so cargo runs them side by side.
//!
//! The check itself is `il_cli::checks::determinism` (T4-050): `il_cli
//! accept` holds a game's scenarios to the same four runs.

use std::path::Path;

use il_cli::checks::{Entry, Strictness};
use il_tests::{band_scenario_files, game_regs, scenario_files};

/// Runs every file's four runs; a failure is the library's message, which
/// names the file and the first divergent tick.
fn check_corpus(files: &[Entry], strict: Strictness) {
    let regs = game_regs();
    for entry in files {
        // Plain scenarios reject nothing; band and perf files (AI-driven,
        // with the documented one-tick race) must reject the same count
        // every tick instead (plan I13).
        assert!(entry.strictness() == strict, "{}", entry.name());
        il_cli::checks::determinism(entry, &regs, None).unwrap_or_else(|e| panic!("{e:#}"));
    }
}

fn plain(path: &Path) -> Entry {
    Entry::plain(path).unwrap_or_else(|e| panic!("{e:#}"))
}

/// The classic corpus: every top-level scenario but the 10k fight.
#[test]
fn every_scenario_is_deterministic_across_threads_and_restore() {
    let files: Vec<_> = scenario_files()
        .iter()
        .filter(|p| p.file_stem().is_none_or(|s| s != "perf_10k"))
        .map(|p| plain(p))
        .collect();
    assert!(!files.is_empty());
    let (ai, scripted): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|f| il_cli::bands::ai_driven(&f.scenario));
    check_corpus(&scripted, Strictness::NoRejections);
    check_corpus(&ai, Strictness::SameRejections);
}

/// The band files (T2-112): pins and harness applied, the file's own seed.
#[test]
fn every_band_scenario_is_deterministic_across_threads_and_restore() {
    let files: Vec<_> = band_scenario_files()
        .iter()
        .map(|p| Entry::band(p).unwrap_or_else(|e| panic!("{e:#}")))
        .collect();
    assert!(!files.is_empty());
    check_corpus(&files, Strictness::SameRejections);
}

/// The 10k fight (T2-111/T2-112) for its short budget.
#[test]
fn the_ten_thousand_fight_is_deterministic_across_threads_and_restore() {
    let path = il_tests::scenario_dir().join("perf_10k.json5");
    check_corpus(&[plain(&path)], Strictness::SameRejections);
}

/// The 20k fight (T3-024/T3-026) for its short budget (400 ticks, the
/// snapshot at 200); the file lives under `large/`, which the classic
/// corpus does not walk.
#[test]
fn the_twenty_thousand_fight_is_deterministic_across_threads_and_restore() {
    let path = il_tests::scenario_dir().join("large/perf_20k.json5");
    check_corpus(&[plain(&path)], Strictness::SameRejections);
}

#[test]
fn cli_run_prints_the_same_hashes_as_the_library() {
    // Mirrors the exit checklist: `il_cli run idle_1000 --ticks 10000
    // --hash-every 1000` twice gives identical output.
    let path = il_tests::scenario_dir().join("idle_1000.json5");
    let mut opts = il_cli::RunOptions::new(&path, 2_000);
    opts.hash_every = 500;
    opts.content_root = il_tests::game_root();
    let mut out_a = Vec::new();
    let a = il_cli::run(&opts, &mut out_a).unwrap();
    let mut out_b = Vec::new();
    let b = il_cli::run(&opts, &mut out_b).unwrap();
    assert_eq!(a, b);
    assert_eq!(out_a, out_b);
    assert_eq!(a.len(), 4);
    let text = String::from_utf8(out_a).unwrap();
    assert_eq!(text.lines().count(), 4);
    assert!(text.starts_with("500,"));
    assert_eq!(text.lines().next().unwrap().len(), "500,".len() + 16);
}
