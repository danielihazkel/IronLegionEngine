//! The scenario warnings of `il_cli validate` (T5-084, Agent Interface Spec
//! §5.5): each game under `tests/games/warnings/`, laid over a scaffold, is
//! answered with warnings of its one code and of no other; a fresh scaffold,
//! the flagship and the proof game raise none; and what a scenario's own
//! `lint_allow` excuses comes back as a note with the file's reason.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the workspace root exists")
}

/// A fresh folder under `target/` for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = root().join("target/il_cli_test/scenario_lint").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// Runs `il_cli <args> --json` from the workspace root, requires the exit
/// code and returns the envelope.
fn envelope(args: &[&str], exit: i32) -> serde_json::Value {
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(args)
        .arg("--json")
        .output()
        .expect("il_cli runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(
        out.status.code(),
        Some(exit),
        "{args:?}\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("{args:?}: {e}\n{stdout}"))
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A scaffold of the corpus's game (`broken`, namespace `bk`) in `dir`.
fn scaffold(dir: &Path) -> String {
    let game = dir.join("broken");
    let text = game.to_string_lossy().into_owned();
    envelope(
        &["new", "game", "broken", "--namespace", "bk", "--out", &text],
        0,
    );
    text
}

/// `(severity, code)` of every diagnostic of an envelope.
fn found(e: &serde_json::Value) -> Vec<(String, String)> {
    e["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["severity"].as_str().unwrap().to_string(),
                d["code"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn each_warned_game_is_answered_with_its_code_and_no_other() {
    let corpus = [
        "tired_on_arrival",
        "missile_outranges_approach",
        "two_deaths_break",
        "charge_window_short",
        "limit_before_contact",
        "waiver_unused",
    ];
    let folder = root().join("tests/games/warnings");
    let mut listed: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    listed.sort();
    let mut expected: Vec<String> = corpus.iter().map(|c| c.to_string()).collect();
    expected.sort();
    assert_eq!(listed, expected);

    // The scaffold itself raises nothing, so each warning below is the
    // overlay's.
    let plain = scaffold(&scratch("plain"));
    let e = envelope(&["validate", &plain, "--deny-warnings"], 0);
    assert_eq!(found(&e), vec![], "{e}");
    assert_eq!(e["data"]["scenarios"], 2);
    assert_eq!(e["data"]["notes"], 0);

    for name in corpus {
        let game = scaffold(&scratch(name));
        copy_tree(&folder.join(name), Path::new(&game));
        let code = format!("scenario.{name}");
        let e = envelope(&["validate", &game], 0);
        let all = found(&e);
        assert!(!all.is_empty(), "{name}");
        assert!(
            all.iter().all(|(s, c)| s == "warning" && *c == code),
            "{name}: {all:?}"
        );
        assert_eq!(e["data"]["warnings"], all.len(), "{name}");
        assert_eq!(e["data"]["errors"], 0, "{name}");
        for d in e["diagnostics"].as_array().unwrap() {
            assert!(
                d["file"].as_str().is_some_and(|f| f.ends_with(".json5")),
                "{d}"
            );
            assert!(d["field"].as_str().is_some_and(|f| !f.is_empty()), "{d}");
            assert!(d["hint"].as_str().is_some_and(|h| !h.is_empty()), "{d}");
        }
        // A warning is refused only when warnings are denied.
        envelope(&["validate", &game, "--deny-warnings"], 1);
        // The code explains itself.
        let x = envelope(&["explain", &code], 0);
        assert_eq!(x["data"]["codes"][0]["code"], code.as_str(), "{x}");
    }
}

/// The task's Done when, second half: the flagship validates with none of
/// them, and so does the proof game. What their scenarios mean to do is in
/// each file's `lint_allow`, and comes back as a note with its reason.
#[test]
fn the_shipped_games_validate_with_none_and_say_what_they_allow() {
    for (game, notes) in [("game", true), ("games/canaan", true)] {
        let e = envelope(&["validate", game, "--deny-warnings"], 0);
        let all = found(&e);
        assert_eq!(e["data"]["warnings"], 0, "{game}: {all:?}");
        assert!(
            all.iter()
                .all(|(s, c)| s == "note" && c.starts_with("scenario.")),
            "{game}: {all:?}"
        );
        assert_eq!(e["data"]["notes"], all.len(), "{game}");
        assert_eq!(!all.is_empty(), notes, "{game}");
        for d in e["diagnostics"].as_array().unwrap() {
            let message = d["message"].as_str().unwrap();
            assert!(message.contains("Allowed by the file: "), "{message}");
        }
        assert!(e["data"]["scenarios"].as_u64().unwrap() > 0, "{game}");
    }
    // The text form says nothing of a note unless asked.
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(["validate", "game"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains("note:"), "{text}");
    let out = Command::new(env!("CARGO_BIN_EXE_il_cli"))
        .current_dir(root())
        .args(["validate", "game", "--verbose"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("note: "), "{text}");
    assert!(text.contains("findings allowed by their files"), "{text}");
    // The ticks an AI-led side needs, beside the file's limit.
    assert!(
        text.lines().any(|l| l
            .contains("ai_vs_charge.json5: side 1, led by the AI, needs at least")
            && l.ends_with("the limit is 12000")),
        "{text}"
    );
}
