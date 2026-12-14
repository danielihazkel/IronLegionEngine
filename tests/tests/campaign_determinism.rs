//! T5-027 (REQ-SIM-002, REQ-TEST-002): a campaign is deterministic. The
//! flagship's campaign, played by the engine alone, gives the same
//! `turn,hash` lines twice, another seed gives others, and a run restored
//! from a snapshot taken at the midpoint gives the lines of the unbroken
//! run from there on.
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
