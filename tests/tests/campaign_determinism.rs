//! T5-027 (REQ-SIM-002, REQ-TEST-002): a campaign is deterministic. The
//! flagship's campaign, played by the engine alone, gives the same
//! `turn,hash` lines twice, another seed gives others, and a run restored
//! from a snapshot taken at the midpoint gives the lines of the unbroken
//! run from there on.
//!
//! T5-029: the same holds for the thirty powers of `tests/mods/campaign_30`
//! over a hundred turns, where every faction is the engine's and each turn
//! holds some hundreds of their choices.
//!
//! The committed log of twenty turns is one of the guard's hash goldens
//! (`tests/golden/hash_logs/campaign_mediterranean.txt`), which CI runs on
//! Windows and on Linux.

use std::path::{Path, PathBuf};

use il_cli::campaign::{CampaignRunOptions, CampaignRunReport, run};

const MAP: &str = "rome:mediterranean";
const TURNS: u32 = 40;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("campaign_determinism_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn options() -> CampaignRunOptions {
    let mut opts = CampaignRunOptions::new(MAP, TURNS);
    opts.content_root = il_tests::game_root();
    opts
}

fn play(opts: &CampaignRunOptions) -> (CampaignRunReport, String) {
    let mut text = Vec::new();
    let report = run(opts, &mut text).expect("the flagship's campaign runs");
    (report, String::from_utf8(text).unwrap())
}

#[test]
fn two_runs_give_the_same_lines_and_another_seed_others() {
    let (first, lines) = play(&options());
    let (second, again) = play(&options());
    assert_eq!(lines, again);
    assert_eq!(first.hashes, second.hashes);
    assert_eq!(lines.lines().count(), TURNS as usize);
    assert_eq!((first.from_turn, first.turn), (0, TURNS));
    // A line is the turn reached and sixteen hex digits.
    for (i, line) in lines.lines().enumerate() {
        let (turn, hash) = line.split_once(',').expect("turn,hash");
        assert_eq!(turn.parse::<u32>().unwrap(), i as u32 + 1);
        assert_eq!(hash.len(), 16, "{line}");
        assert_eq!(hash, first.hashes[i].1.to_string());
    }
    // No two turns hash alike: the turn number is hashed.
    let mut seen: Vec<_> = first.hashes.iter().map(|(_, h)| *h).collect();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), TURNS as usize);

    let mut other = options();
    other.seed = 2;
    let (third, _) = play(&other);
    assert_ne!(third.hashes[0].1, first.hashes[0].1);

    // A line every K turns is the K-th line of the full log.
    let mut sparse = options();
    sparse.hash_every = 10;
    let (fourth, _) = play(&sparse);
    let want: Vec<_> = first
        .hashes
        .iter()
        .filter(|(turn, _)| turn.0 % 10 == 0)
        .copied()
        .collect();
    assert_eq!(fourth.hashes, want);
}

#[test]
fn a_restore_at_the_midpoint_goes_on_to_the_same_hashes() {
    let dir = scratch("restore");
    let snapshot = dir.join("mid.bin");
    let mut whole = options();
    whole.snapshot_at = Some(TURNS / 2);
    whole.snapshot_out = Some(snapshot.clone());
    let (unbroken, _) = play(&whole);
    assert_eq!(unbroken.snapshot.as_deref(), Some(snapshot.as_path()));

    let mut resumed = options();
    resumed.restore_from = Some(snapshot);
    // The seed is the snapshot's own, whatever the options say.
    resumed.seed = 99;
    let (rest, lines) = play(&resumed);
    assert_eq!(
        (rest.from_turn, rest.turn, rest.seed),
        (TURNS / 2, TURNS, 1)
    );
    assert_eq!(rest.hashes, unbroken.hashes[(TURNS / 2) as usize..]);
    assert_eq!(lines.lines().count(), (TURNS / 2) as usize);
}

#[test]
fn the_table_has_a_row_a_faction_a_turn() {
    let dir = scratch("table");
    let file = dir.join("deep/table.jsonl");
    let mut opts = options();
    opts.turns = 8;
    opts.table = Some(file.clone());
    let (report, _) = play(&opts);
    let rows: Vec<serde_json::Value> = std::fs::read_to_string(&file)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON row"))
        .collect();
    // The start and eight turns, four factions each.
    assert_eq!(rows.len(), 9 * 4);
    assert_eq!(report.rows, rows.len());
    let first = &rows[0];
    assert_eq!(first["turn"], 0);
    assert_eq!(first["faction"], "rome:rome");
    assert_eq!(first["provinces"], 3);
    assert_eq!(first["treasury"], 2000);
    assert_eq!(
        (first["armies"].as_u64(), first["regiments"].as_u64()),
        (Some(1), Some(4))
    );
    assert_eq!(first["wars"], 0);
    let rebels = &rows[3];
    assert_eq!(rebels["rebels"], true);
    assert_eq!(rebels["provinces"], 11);
    let last = rows.last().unwrap();
    assert_eq!(
        (last["turn"].as_u64(), last["year"].as_i64()),
        (Some(8), Some(-278))
    );
    for row in &rows {
        for column in [
            "turn",
            "season",
            "year",
            "faction",
            "rebels",
            "destroyed",
            "provinces",
            "treasury",
            "armies",
            "regiments",
            "soldiers",
            "wars",
        ] {
            assert!(!row[column].is_null(), "{column} in {row}");
        }
    }
}

/// `c30:generated`, the test campaign of thirty powers (T5-012), played by
/// the engine alone for a hundred turns.
fn thirty(turns: u32) -> CampaignRunOptions {
    let mut opts = CampaignRunOptions::new("c30:generated", turns);
    opts.content_root = il_tests::game_root();
    opts.mods = vec![il_tests::workspace_root().join("tests/mods/campaign_30")];
    opts.hash_every = 1;
    opts
}

#[test]
fn thirty_powers_play_a_hundred_turns_the_same_twice_and_across_a_restore() {
    const HUNDRED: u32 = 100;
    let dir = scratch("thirty");
    let snapshot = dir.join("mid.bin");
    let mut whole = thirty(HUNDRED);
    whole.snapshot_at = Some(HUNDRED / 2);
    whole.snapshot_out = Some(snapshot.clone());
    let (first, lines) = play(&whole);
    let (second, again) = play(&thirty(HUNDRED));
    assert_eq!(lines, again);
    assert_eq!(first.hashes, second.hashes);
    assert_eq!(first.hashes.len(), HUNDRED as usize);
    assert_eq!(first.events, second.events);
    // It is a campaign with something in it, and the engine's factions
    // gave no command the rules refused.
    for event in [
        "WarDeclared",
        "ProvinceCaptured",
        "TechResearched",
        "BuildingCompleted",
    ] {
        assert!(first.events.get(event).copied().unwrap_or(0) > 0, "{event}");
    }
    assert!(first.ai_rejected.is_empty(), "{:?}", first.ai_rejected);

    let mut resumed = thirty(HUNDRED);
    resumed.restore_from = Some(snapshot);
    let (rest, _) = play(&resumed);
    assert_eq!((rest.from_turn, rest.turn), (HUNDRED / 2, HUNDRED));
    assert_eq!(rest.hashes, first.hashes[(HUNDRED / 2) as usize..]);

    // Another seed is another campaign.
    let mut other = thirty(10);
    other.seed = 2;
    let (third, _) = play(&other);
    assert_ne!(third.hashes[..], first.hashes[..10]);

    // Timing a run changes none of its hashes.
    let mut timed = thirty(10);
    timed.asserts = vec![il_cli::campaign::parse_turn_assert("turn_ms.max >= 0").unwrap()];
    let (measured, _) = play(&timed);
    assert_eq!(measured.hashes[..], first.hashes[..10]);
    assert_eq!(measured.turn_ms.as_ref().unwrap().ms.len(), 10);
    assert!(measured.asserts[0].passed);
}

/// T5-073: what `il_cli accept` holds a game's campaign to is the same
/// run. The check plays the campaign twice from its start and once through
/// a restore at the midpoint, ends on the hash of `il_cli campaign run`,
/// and says so of a campaign too short to have a midpoint.
#[test]
fn the_acceptance_check_is_the_same_run_and_names_its_midpoint() {
    let regs = il_cli::load_registries(&il_tests::game_root()).expect("the flagship loads");
    let map = il_data::ContentId::new(MAP).unwrap();
    let file = Path::new("game/accept.json5");
    let held = il_cli::checks::campaign_determinism(file, &map, 1, TURNS, &regs)
        .expect("the flagship's campaign reproduces itself");
    assert_eq!((held.turns, held.snapshot_at), (TURNS, TURNS / 2));
    let (report, _) = play(&options());
    assert_eq!(Some(held.hash), report.hashes.last().map(|(_, hash)| *hash));

    // The engine's own orders, counted as the runner counts them.
    let mut world = il_cli::checks::campaign_start(&map, 1, &regs).unwrap();
    let played = il_cli::checks::campaign_turns(&mut world, TURNS).unwrap();
    assert_eq!(played.hashes.len(), TURNS as usize);
    assert_eq!(played.hashes.last(), Some(&held.hash));
    assert_eq!(played.refused.len(), report.ai_rejected.len());

    let short = il_cli::checks::campaign_determinism(file, &map, 1, 1, &regs).unwrap_err();
    let said = format!("{short:#}");
    assert!(said.contains("no midpoint"), "{said}");
}
