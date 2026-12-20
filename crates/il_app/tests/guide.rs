//! The agent guide is held to the application's command line (T4-060,
//! REQ-AGT-050), as `crates/il_cli/tests/guide.rs` holds it to `il_cli`'s:
//!
//! - every flag of `il_app` and of `il_app shot` is named in the guide;
//! - every `il_app` line the guide, the skills and a scaffolded game's
//!   `CLAUDE.md` show parses against the real command line;
//! - the guide's `il_app` examples run, without a window on the software
//!   adapter, on a scaffolded game in an empty folder.
//!
//! The campaign guide (T5-074, `docs/12-campaign-guide.md`) is held the
//! same way: its `il_app` lines parse, and run on a scaffolded game that
//! `new campaign` gave a campaign.
//!
//! A machine with no software adapter fails the last: WARP ships with
//! Windows, lavapipe is `mesa-vulkan-drivers` on Linux.

use std::path::{Path, PathBuf};
use std::process::Command;

use il_cli::guide::{Line, Tool, command_lines};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(rel: &str) -> String {
    let path = root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The documents that show command lines: the guide, each skill of the kit,
/// and the page a scaffolded game gets (its placeholders filled).
fn documents() -> Vec<(String, String)> {
    let mut docs = vec![
        (
            "docs/11-agent-guide.md".to_string(),
            read("docs/11-agent-guide.md"),
        ),
        (CAMPAIGN_GUIDE.to_string(), read(CAMPAIGN_GUIDE)),
        (
            "templates/game/CLAUDE.md".to_string(),
            read("templates/game/CLAUDE.md")
                .replace("{{id}}", "demo")
                .replace("{{ns}}", "demo"),
        ),
    ];
    let mut names: Vec<String> = std::fs::read_dir(root().join(".claude/skills"))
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

/// The campaign guide: the path of a game's campaign (T5-074).
const CAMPAIGN_GUIDE: &str = "docs/12-campaign-guide.md";

fn app_lines(text: &str, of: &str) -> Vec<Line> {
    command_lines(text)
        .unwrap_or_else(|e| panic!("{of}: {e}"))
        .into_iter()
        .filter(|l| l.tool == Tool::App)
        .collect()
}

#[test]
fn every_il_app_line_parses() {
    let mut faults = Vec::new();
    let mut seen = 0;
    for (name, text) in documents() {
        for line in app_lines(&text, &name) {
            seen += 1;
            let mut words = vec!["il_app".to_string()];
            words.extend(line.args.iter().cloned());
            if let Err(e) = il_app::command().try_get_matches_from(words) {
                let first = e.to_string().lines().next().unwrap_or_default().to_string();
                faults.push(format!("{name}:{}: `{}`: {first}", line.at, line.text));
            }
        }
    }
    assert!(
        faults.is_empty(),
        "command lines the application refuses:\n{}",
        faults.join("\n")
    );
    assert!(seen >= 6, "only {seen} il_app lines were found");
}

#[test]
fn the_guide_names_every_flag() {
    let guide = read("docs/11-agent-guide.md");
    // The words of the guide that are flags, without what follows them.
    let named: Vec<&str> = guide
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|w| w.starts_with("--"))
        .collect();
    let app = il_app::command();
    let shot = app
        .find_subcommand("shot")
        .expect("il_app has the subcommand shot");
    let mut missing = Vec::new();
    let mut flags = 0;
    for (of, command) in [("il_app", &app), ("il_app shot", shot)] {
        for arg in command.get_arguments() {
            let Some(long) = arg.get_long() else {
                continue;
            };
            if long == "help" || long == "version" {
                continue;
            }
            flags += 1;
            let flag = format!("--{long}");
            if !named.contains(&flag.as_str()) {
                missing.push(format!("{of} {flag}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "docs/11-agent-guide.md does not name: {missing:?}"
    );
    assert!(flags >= 40, "only {flags} flags were found");
    // The subcommands too: there is one.
    let subs: Vec<&str> = app.get_subcommands().map(|c| c.get_name()).collect();
    assert_eq!(
        subs,
        ["shot"],
        "a new subcommand wants its place in the guide"
    );
}

#[test]
fn the_guides_il_app_lines_run() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("guide");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    // The game the guide's first line scaffolds, as that line makes it.
    let mut text = Vec::new();
    il_cli::newgame::new_game(
        &il_cli::newgame::NewGameOptions {
            id: "demo".to_string(),
            namespace: None,
            out: Some(dir.join("games/demo")),
        },
        &mut text,
    )
    .expect("the scaffold is written");

    let guide = read("docs/11-agent-guide.md");
    let mut ran = 0;
    for line in app_lines(&guide, "the guide").iter().filter(|l| l.runs()) {
        // A line that opens a window is no example a test can run.
        assert!(
            line.args.iter().any(|a| a == "--offscreen") || line.args[0] == "shot",
            "docs/11-agent-guide.md:{}: `{}` would open a window",
            line.at,
            line.text
        );
        let mut args = line.args.clone();
        if !args.iter().any(|a| a == "--adapter") {
            args.extend(["--adapter", "software"].map(String::from));
        }
        let out = Command::new(env!("CARGO_BIN_EXE_il_app"))
            .current_dir(&dir)
            .args(&args)
            .output()
            .expect("il_app runs");
        assert!(
            out.status.success(),
            "docs/11-agent-guide.md:{}: `{}` exits {:?}\n{}\n{}",
            line.at,
            line.text,
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        ran += 1;
    }
    assert!(ran >= 4, "only {ran} il_app lines of the guide ran");
    for made in [
        "target/shots/demo/field.png",
        "target/shots/demo/armies.json",
        "target/sound/demo.jsonl",
        "target/app_script/demo/first_contact.tree.json",
        "target/perf/demo.json",
    ] {
        assert!(dir.join(made).is_file(), "the guide's lines left no {made}");
    }
}

/// T5-074: the campaign guide's `il_app` lines run on a scaffolded game
/// with the campaign `new campaign` adds: the map drawn as a power sees
/// it, and the campaign played through the application by its script, a
/// battle settled and the next turn reached.
#[test]
fn the_campaign_guides_il_app_lines_run() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("campaign_guide");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    let game = dir.join("games/demo");
    let mut text = Vec::new();
    il_cli::newgame::new_game(
        &il_cli::newgame::NewGameOptions {
            id: "demo".to_string(),
            namespace: None,
            out: Some(game.clone()),
        },
        &mut text,
    )
    .expect("the scaffold is written");
    let made = il_cli::newcampaign::new_campaign(
        &il_cli::newcampaign::NewCampaignOptions {
            game,
            factions: Vec::new(),
        },
        &mut text,
    )
    .expect("the campaign is written");
    assert!(made.diagnostics.is_empty(), "{:?}", made.data);

    let guide = read(CAMPAIGN_GUIDE);
    let mut ran = 0;
    for line in app_lines(&guide, CAMPAIGN_GUIDE)
        .iter()
        .filter(|l| l.runs())
    {
        assert!(
            line.args.iter().any(|a| a == "--offscreen") || line.args[0] == "shot",
            "{CAMPAIGN_GUIDE}:{}: `{}` would open a window",
            line.at,
            line.text
        );
        let out = Command::new(env!("CARGO_BIN_EXE_il_app"))
            .current_dir(&dir)
            .args(&line.args)
            .output()
            .expect("il_app runs");
        assert!(
            out.status.success(),
            "{CAMPAIGN_GUIDE}:{}: `{}` exits {:?}\n{}\n{}",
            line.at,
            line.text,
            out.status.code(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        ran += 1;
    }
    assert_eq!(ran, 2, "the campaign guide's il_app lines");
    for made in [
        "target/shots/land/land_turn0.png",
        "target/shots/land/land_turn0.json",
        "target/app_script/campaign/choice.tree.json",
        "target/app_script/campaign/outcome.png",
        "target/app_script/campaign/next_turn.tree.json",
    ] {
        assert!(dir.join(made).is_file(), "the guide's lines left no {made}");
    }
    // The capture's sidecar has a row a province, the power's own lit.
    let sidecar = std::fs::read_to_string(dir.join("target/shots/land/land_turn0.json")).unwrap();
    let sidecar: serde_json::Value = serde_json::from_str(&sidecar).unwrap();
    assert_eq!(
        sidecar["campaign"]["provinces"].as_array().map(Vec::len),
        Some(6)
    );
}
