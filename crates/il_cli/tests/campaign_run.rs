//! `il_cli campaign run` on the built binary (T5-027, REQ-AGT-002): the
//! lines it prints are the library's, `--json` moves them to standard
//! error and answers with the envelope, a snapshot written by one run is
//! restored by the next, and a map the content has not stops the command
//! with exit code 2.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

const OUTPUT_SCHEMA: &str = include_str!("../../../docs/schemas/cli-output.schema.json");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("campaign_run_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn il_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .args(args)
        .current_dir(root())
        .output()
        .expect("il_cli starts")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn envelope(args: &[&str], exit: i32) -> Value {
    let mut line = args.to_vec();
    line.push("--json");
    let out = il_cli(&line);
    let stdout = text(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{line:?}\n{stdout}\n{}",
        text(&out.stderr)
    );
    let value: Value = serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    let problems = il_data::schema::validate_free(OUTPUT_SCHEMA, &value);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(value["command"], "campaign run");
    value
}

#[test]
fn the_binary_prints_the_librarys_lines() {
    let out = il_cli(&["campaign", "run", "rome:mediterranean", "--turns", "6"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let mut opts = il_cli::campaign::CampaignRunOptions::new("rome:mediterranean", 6);
    opts.content_root = root().join("game");
    let mut want = Vec::new();
    il_cli::campaign::run(&opts, &mut want).unwrap();
    assert_eq!(text(&out.stdout), text(&want));
    assert_eq!(text(&out.stdout).lines().count(), 6);

    // `--json`: the same lines on standard error, one envelope on standard
    // output.
    let line = [
        "campaign",
        "run",
        "rome:mediterranean",
        "--turns",
        "6",
        "--json",
    ];
    let json = il_cli(&line);
    assert_eq!(text(&json.stderr), text(&want));
    let e = envelope(&line[..5], 0);
    let d = &e["data"];
    assert_eq!(d["map"], "rome:mediterranean");
    assert_eq!(
        (
            d["seed"].as_u64(),
            d["from_turn"].as_u64(),
            d["turn"].as_u64()
        ),
        (Some(1), Some(0), Some(6))
    );
    let hashes = d["hashes"].as_array().unwrap();
    assert_eq!(hashes.len(), 6);
    for (line, row) in text(&want).lines().zip(hashes) {
        assert_eq!(
            line,
            format!("{},{}", row["turn"], row["hash"].as_str().unwrap())
        );
    }
    assert!(d["winner"].is_null() && d["snapshot"].is_null() && d["table"].is_null());
    assert_eq!(d["destroyed"].as_array().unwrap().len(), 0);
}

#[test]
fn a_snapshot_of_one_run_is_restored_by_the_next() {
    let dir = scratch("restore");
    let snapshot = dir.join("at3.bin");
    let snapshot = snapshot.to_str().unwrap();
    let table = dir.join("table.jsonl");
    let table = table.to_str().unwrap();
    let hash_log = dir.join("log.txt");
    let whole = envelope(
        &[
            "campaign",
            "run",
            "rome:mediterranean",
            "--turns",
            "6",
            "--seed",
            "7",
            "--snapshot-at",
            "3",
            "--snapshot-out",
            snapshot,
            "--table",
            table,
            "--hash-log",
            hash_log.to_str().unwrap(),
        ],
        0,
    );
    assert!(
        whole["data"]["snapshot"]
            .as_str()
            .unwrap()
            .ends_with("at3.bin")
    );
    assert_eq!(whole["data"]["rows"], 7 * 4);
    assert_eq!(
        std::fs::read_to_string(table).unwrap().lines().count(),
        7 * 4
    );
    // The lines went to the log, as `run --hash-log` sends a battle's.
    assert_eq!(
        std::fs::read_to_string(&hash_log).unwrap().lines().count(),
        6
    );

    let rest = envelope(
        &[
            "campaign",
            "run",
            "rome:mediterranean",
            "--turns",
            "6",
            "--restore-from",
            snapshot,
        ],
        0,
    );
    assert_eq!(rest["data"]["seed"], 7, "the snapshot's seed");
    assert_eq!(rest["data"]["from_turn"], 3);
    let all = whole["data"]["hashes"].as_array().unwrap();
    assert_eq!(rest["data"]["hashes"].as_array().unwrap()[..], all[3..]);

    // A seed cannot be given with a snapshot, which has its own.
    let both = il_cli(&[
        "campaign",
        "run",
        "rome:mediterranean",
        "--turns",
        "6",
        "--seed",
        "2",
        "--restore-from",
        snapshot,
    ]);
    assert_eq!(both.status.code(), Some(2));
    // A file that is no snapshot stops the command.
    let junk = dir.join("junk.bin");
    std::fs::write(&junk, b"not a snapshot").unwrap();
    let e = envelope(
        &[
            "campaign",
            "run",
            "rome:mediterranean",
            "--turns",
            "6",
            "--restore-from",
            junk.to_str().unwrap(),
        ],
        2,
    );
    assert_eq!(e["ok"], false);
}

#[test]
fn a_map_the_content_has_not_is_named_with_what_it_has() {
    let e = envelope(&["campaign", "run", "rome:atlantis", "--turns", "2"], 2);
    let d = &e["diagnostics"][0];
    assert_eq!(d["code"], "cli.bad_argument");
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .contains("rome:mediterranean"),
        "{d}"
    );
    // A game with no campaign says so (the SDK's example game of battles;
    // games/canaan was that game until it gained a campaign, T5-072).
    let e = envelope(
        &[
            "campaign",
            "run",
            "rome:land",
            "--turns",
            "2",
            "--content-root",
            "tests/mods/sdk_example/rome",
        ],
        2,
    );
    let message = e["diagnostics"][0]["message"].as_str().unwrap();
    assert!(message.contains("has no campaign map"), "{message}");
    // And a folder that is not there.
    let e = envelope(
        &[
            "campaign",
            "run",
            "rome:mediterranean",
            "--turns",
            "2",
            "--content-root",
            "games/nowhere",
        ],
        2,
    );
    assert_eq!(e["diagnostics"][0]["code"], "cli.not_found");
}

/// T5-029 (REQ-PERF-009): `--time` measures each turn and changes no hash;
/// a threshold that holds is printed, one that does not fails the command
/// with `check.perf_threshold`, and one that does not parse is the line's
/// fault.
#[test]
fn the_turns_are_timed_and_a_threshold_is_held() {
    let plain = il_cli(&["campaign", "run", "rome:mediterranean", "--turns", "5"]);
    let timed = il_cli(&[
        "campaign",
        "run",
        "rome:mediterranean",
        "--turns",
        "5",
        "--time",
        "--assert",
        "turn_ms.max <= 600000",
        "--assert",
        "turn_ms.p95<600000",
    ]);
    assert_eq!(timed.status.code(), Some(0), "{}", text(&timed.stderr));
    let (stdout, stderr) = (text(&timed.stdout), text(&timed.stderr));
    // The hash lines first, exactly those of the run that was not timed.
    let hashes: Vec<&str> = stdout.lines().take(5).collect();
    assert_eq!(hashes, text(&plain.stdout).lines().collect::<Vec<_>>());
    let rest: Vec<&str> = stdout.lines().skip(5).collect();
    assert_eq!(rest.len(), 3, "{stdout}");
    assert!(rest[0].starts_with("turn_ms: mean "), "{stdout}");
    assert!(rest[0].ends_with(" over 5 turns"), "{stdout}");
    assert!(
        rest[1].starts_with("assert turn_ms.max <= 600000: ") && rest[1].ends_with(", holds"),
        "{stdout}"
    );
    assert!(
        rest[2].starts_with("assert turn_ms.p95 < 600000: ") && rest[2].ends_with(", holds"),
        "{stdout}"
    );
    // A line a turn on standard error, the turn that was ended first.
    let lines: Vec<&str> = stderr
        .lines()
        .filter(|l| l.starts_with("# turn_ms "))
        .collect();
    assert_eq!(lines.len(), 5, "{stderr}");
    assert!(lines[0].starts_with("# turn_ms turn=0 ms="), "{stderr}");
    assert!(lines[4].starts_with("# turn_ms turn=4 ms="), "{stderr}");
    // Without `--time` nothing of it is printed.
    assert!(!text(&plain.stderr).contains("turn_ms"));
    assert!(!text(&plain.stdout).contains("turn_ms"));

    // The envelope carries the times and the verdicts; a threshold alone
    // measures too, and prints no line a turn.
    let held = [
        "campaign",
        "run",
        "rome:mediterranean",
        "--turns",
        "3",
        "--assert",
        "turn_ms.mean >= 0",
    ];
    let e = envelope(&held, 0);
    let t = &e["data"]["turn_ms"];
    assert_eq!(t["turns"].as_array().unwrap().len(), 3);
    assert!(t["max"].as_f64().unwrap() >= t["p95"].as_f64().unwrap());
    assert!(t["p95"].as_f64().unwrap() >= 0.0 && t["mean"].as_f64().unwrap() >= 0.0);
    let a = &e["data"]["asserts"][0];
    assert_eq!(a["expr"], "turn_ms.mean >= 0");
    assert_eq!(a["passed"], true);
    let mut line = held.to_vec();
    line.push("--json");
    assert!(!text(&il_cli(&line).stderr).contains("# turn_ms"));
    // A run that is not timed says so with a null.
    let e = envelope(
        &["campaign", "run", "rome:mediterranean", "--turns", "2"],
        0,
    );
    assert!(e["data"]["turn_ms"].is_null());
    assert_eq!(e["data"]["asserts"].as_array().unwrap().len(), 0);

    // A threshold no run can hold: exit 1, the code, and the run's data
    // all the same.
    let e = envelope(
        &[
            "campaign",
            "run",
            "rome:mediterranean",
            "--turns",
            "3",
            "--assert",
            "turn_ms.max < 0",
            "--assert",
            "turn_ms.mean >= 0",
        ],
        1,
    );
    assert_eq!(e["diagnostics"].as_array().unwrap().len(), 1);
    let d = &e["diagnostics"][0];
    assert_eq!(d["code"], "check.perf_threshold");
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .starts_with("turn_ms.max < 0 did not hold: measured "),
        "{d}"
    );
    assert_eq!(e["data"]["turn"], 3);
    assert_eq!(e["data"]["asserts"][0]["passed"], false);
    assert_eq!(e["data"]["asserts"][1]["passed"], true);

    // What does not parse: a battle's metric, no comparison, no number.
    for bad in [
        "tick_ms.max <= 50",
        "turn_ms.max 50",
        "turn_ms.max <= fast",
        "turn_ms.max <= 5 s",
    ] {
        let e = envelope(
            &[
                "campaign",
                "run",
                "rome:mediterranean",
                "--turns",
                "1",
                "--assert",
                bad,
            ],
            2,
        );
        assert_eq!(e["diagnostics"][0]["code"], "cli.bad_argument", "{bad}");
    }
}
