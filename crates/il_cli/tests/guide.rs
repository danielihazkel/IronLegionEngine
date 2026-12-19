//! The guides are held to the command line (T4-060, REQ-AGT-050): the
//! agent guide, and since T5-074 the campaign guide beside it.
//!
//! - every `il_cli` subcommand is shown by a line of one of the guides;
//! - every `il_cli` line the guides, the skills and a scaffolded game's
//!   `CLAUDE.md` show parses against the real command tree, so none names a
//!   command or a flag that does not exist;
//! - each guide's examples run: the lines of its `sh` blocks, in order, in
//!   an empty folder of its own, on the game the first of them scaffolds.
//!
//! Two kinds of line are not run here. A full `accept` (fifty seeds a band)
//! is the ignored twin's, which the nightly runs in release on both
//! systems; and `sh engine` blocks (the guard, `git`, `gh`) are parsed, with
//! their packages and tests held to exist by `tests/tests/docs_rules.rs`:
//! they change the repository, and the guard is the job that runs this
//! test. The `il_app` lines are `crates/il_app/tests/guide.rs`'s.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use il_cli::guide::{Line, Tool, command_lines, leaf_of, leaves};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/il_cli lies two levels under the workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The agent guide: the path of a game.
const GUIDE: &str = "docs/11-agent-guide.md";
/// The campaign guide: the path of a game's campaign (T5-074).
const CAMPAIGN_GUIDE: &str = "docs/12-campaign-guide.md";

/// The documents that show command lines: the guides, each skill of the
/// kit, and the page a scaffolded game gets (its placeholders filled).
fn documents() -> Vec<(String, String)> {
    let mut docs = vec![
        (GUIDE.to_string(), read(GUIDE)),
        (CAMPAIGN_GUIDE.to_string(), read(CAMPAIGN_GUIDE)),
        (
            "templates/game/CLAUDE.md".to_string(),
            read("templates/game/CLAUDE.md")
                .replace("{{id}}", "demo")
                .replace("{{ns}}", "demo"),
        ),
    ];
    let skills = root().join(".claude/skills");
    let mut names: Vec<String> = std::fs::read_dir(&skills)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let rel = format!(".claude/skills/{name}/SKILL.md");
        if root().join(&rel).is_file() {
            docs.push((rel.clone(), read(&rel)));
        }
    }
    docs
}

fn cli_lines(text: &str, of: &str) -> Vec<Line> {
    command_lines(text)
        .unwrap_or_else(|e| panic!("{of}: {e}"))
        .into_iter()
        .filter(|l| l.tool == Tool::Cli)
        .collect()
}

fn parse(line: &Line) -> Result<clap::ArgMatches, clap::Error> {
    let mut words = vec!["il_cli".to_string()];
    words.extend(line.args.iter().cloned());
    il_cli::cli::command().try_get_matches_from(words)
}

#[test]
fn every_il_cli_line_parses() {
    let mut faults = Vec::new();
    let mut seen = 0;
    for (name, text) in documents() {
        for line in cli_lines(&text, &name) {
            seen += 1;
            if let Err(e) = parse(&line) {
                let first = e.to_string().lines().next().unwrap_or_default().to_string();
                faults.push(format!("{name}:{}: `{}`: {first}", line.at, line.text));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "command lines the tool refuses:\n{}",
        faults.join("\n")
    );
    // An empty scan would pass everything.
    assert!(seen >= 50, "only {seen} il_cli lines were found");
}

#[test]
fn the_guides_show_every_subcommand() {
    let shown: BTreeSet<String> = [GUIDE, CAMPAIGN_GUIDE]
        .iter()
        .flat_map(|guide| cli_lines(&read(guide), guide))
        .filter_map(|l| parse(&l).ok())
        .map(|m| leaf_of(&m))
        .collect();
    let missing: Vec<String> = leaves(&il_cli::cli::command())
        .into_iter()
        .filter(|leaf| !shown.contains(leaf))
        .collect();
    assert!(
        missing.is_empty(),
        "neither {GUIDE} nor {CAMPAIGN_GUIDE} shows a line for: {missing:?}"
    );
    // The campaign's own commands are the campaign guide's to show.
    let campaign: BTreeSet<String> = cli_lines(&read(CAMPAIGN_GUIDE), CAMPAIGN_GUIDE)
        .iter()
        .filter_map(|l| parse(l).ok())
        .map(|m| leaf_of(&m))
        .collect();
    for leaf in [
        "new campaign",
        "campaign map apply",
        "campaign map check",
        "campaign map plot",
        "campaign run",
        "campaign bands",
    ] {
        assert!(
            campaign.contains(leaf),
            "{CAMPAIGN_GUIDE} shows no `{leaf}`"
        );
    }
}

/// A folder under `target/` for one test, emptied: the guide's lines are
/// run with it as the working directory, so `games/demo` and `target/…` in
/// them are this folder's.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/guide").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// A full acceptance: `accept` without `--quick`, `--only` or `--skip`.
fn is_full_accept(line: &Line) -> bool {
    line.args.first().map(String::as_str) == Some("accept")
        && !line
            .args
            .iter()
            .any(|a| a == "--quick" || a == "--only" || a == "--skip")
}

/// Runs the `sh` lines of the guide `name` for `il_cli` in order and
/// returns how many ran. `slow` chooses the full acceptance lines too.
fn run_the_guide(name: &str, dir: &Path, slow: bool) -> usize {
    let guide = read(name);
    let all = command_lines(&guide).expect("the guide scans");
    // Nothing but the two tools stands in a block that is run.
    for line in all.iter().filter(|l| l.runs()) {
        assert!(
            line.tool != Tool::Other,
            "{name}:{}: `{}` is in an `sh` block, which the tests run: only il_cli and il_app lines belong there (`sh engine` for the rest)",
            line.at,
            line.text
        );
    }
    let mut ran = 0;
    for line in all.iter().filter(|l| l.runs() && l.tool == Tool::Cli) {
        if is_full_accept(line) && !slow {
            continue;
        }
        let mut args = line.args.clone();
        if args.first().map(String::as_str) == Some("accept") {
            // The checks that draw need the application, which this package
            // does not build: `crates/il_app/tests/accept.rs` holds them on
            // a scaffold, and the nightly's acceptance in full.
            args.extend(["--skip", "captures", "--skip", "app_scripts"].map(String::from));
        }
        let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
            .current_dir(dir)
            .args(&args)
            .output()
            .expect("il_cli runs");
        assert!(
            out.status.success(),
            "{name}:{}: `{}` exits {:?}\n{}\n{}",
            line.at,
            line.text,
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        ran += 1;
    }
    ran
}

#[test]
fn the_guides_loop_runs() {
    let dir = scratch("loop");
    let ran = run_the_guide(GUIDE, &dir, false);
    assert!(ran >= 25, "only {ran} lines of the guide ran");
    // What the lines say they make is there.
    for made in [
        "games/demo/mod.json5",
        "target/sheets/demo",
        "target/plot/demo_map.png",
        "target/demo.ilrp",
        "target/play/demo.jsonl",
        "target/inspect/demo",
        "target/plot/demo.png",
        "target/accept/demo/report.md",
    ] {
        assert!(dir.join(made).exists(), "the guide's lines left no {made}");
    }
    // The worked session reached a result on each of its two branches.
    let session = std::fs::read_to_string(dir.join("target/play/demo.jsonl")).unwrap();
    let results = session
        .lines()
        .filter(|l| l.contains("\"request\":\"result\"") || l.contains("\"request\": \"result\""))
        .filter(|l| l.contains("\"winner\""))
        .count();
    assert_eq!(results, 2, "{session}");
}

/// T5-074: the campaign guide's lines, in an empty folder of their own: a
/// scaffold, `new campaign` on it, and every tool of a campaign on what
/// that wrote, to the quick acceptance.
#[test]
fn the_campaign_guides_loop_runs() {
    let dir = scratch("campaign_loop");
    let ran = run_the_guide(CAMPAIGN_GUIDE, &dir, false);
    assert!(ran >= 18, "only {ran} lines of the campaign guide ran");
    for made in [
        "games/demo/content/campaign/land.json5",
        "games/demo/assets/music/theme.wav",
        "target/plot/land.png",
        "target/plot/land.json",
        "target/play/campaign.jsonl",
        "target/campaign/land.jsonl",
        "target/accept/demo/campaign_bands.txt",
        "target/accept/demo/report.md",
    ] {
        assert!(dir.join(made).exists(), "the guide's lines left no {made}");
    }
    // The session stopped at a battle and resolved it two ways.
    let session = std::fs::read_to_string(dir.join("target/play/campaign.jsonl")).unwrap();
    let resolved = session
        .lines()
        .filter(|l| l.contains("\"request\":\"resolve\"") && l.contains("\"result\":"))
        .count();
    assert_eq!(resolved, 2, "{session}");
    // The table has a row a faction a turn, the turn of the start too.
    let table = std::fs::read_to_string(dir.join("target/campaign/land.jsonl")).unwrap();
    assert_eq!(table.lines().count(), 3 * 21, "{table}");
}

#[test]
#[ignore = "a full acceptance, fifty seeds a band: the nightly runs it in release (--ignored)"]
fn the_guides_loop_runs_to_its_full_acceptance() {
    for (guide, name) in [(GUIDE, "full"), (CAMPAIGN_GUIDE, "campaign_full")] {
        let dir = scratch(name);
        run_the_guide(guide, &dir, true);
        let report = std::fs::read_to_string(dir.join("target/accept/demo/report.json")).unwrap();
        let report: serde_json::Value = serde_json::from_str(&report).unwrap();
        assert_eq!(report["quick"], false, "{guide}");
        assert_eq!(report["passed"], true, "{guide}");
        assert_eq!(
            report["partial"], true,
            "{guide}: the drawing checks were left out"
        );
    }
}
