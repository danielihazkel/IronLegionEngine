//! T4-071 (REQ-AGT-051, PRD §31 criterion 8): the proof run's session, as
//! its reduced export under `docs/evidence/phase4/canaan/` holds it
//! (`il_tests::session`, made by `session_export` from the transcript that
//! stays on the machine of the run).
//!
//! The proof is that an agent built `games/canaan/` from one sentence and
//! nothing else. So the export's first message is the sentence, exactly one
//! message in it came from a person, none came from another session, and
//! none is of a kind the reducer could not classify: an entry it does not
//! know is `other`, and `other` counts against the proof. The same holds
//! for every attempt kept beside it, which was started the same way.

use std::path::{Path, PathBuf};

use serde_json::Value;

const SENTENCE: &str = "build the game in docs/briefs/canaan.md";

fn evidence() -> PathBuf {
    il_tests::workspace_root().join("docs/evidence/phase4/canaan")
}

/// The export's header and its messages.
fn export(path: &Path) -> (Value, Vec<Value>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut lines = text.lines().filter(|l| !l.trim().is_empty()).map(|l| {
        serde_json::from_str::<Value>(l).unwrap_or_else(|e| panic!("{}: {e}: {l}", path.display()))
    });
    let header = lines
        .next()
        .unwrap_or_else(|| panic!("{} is empty", path.display()));
    (header, lines.collect())
}

fn held_to_one_sentence(path: &Path) {
    let at = path.display();
    let (header, messages) = export(path);
    assert_eq!(
        header["export"], "il_tests session_export",
        "{at}: not an export"
    );
    assert_eq!(
        header["messages"],
        messages.len(),
        "{at}: the header's count"
    );

    let first = messages
        .first()
        .unwrap_or_else(|| panic!("{at}: no message"));
    assert_eq!(
        first["role"], "human",
        "{at}: the first message is not a person's"
    );
    assert_eq!(
        first["text"], SENTENCE,
        "{at}: the first message is not the sentence"
    );

    let of = |role: &str| messages.iter().filter(|m| m["role"] == role).count();
    assert_eq!(of("human"), 1, "{at}: messages from a person");
    assert_eq!(of("peer"), 0, "{at}: messages from another session");
    assert_eq!(
        of("other"),
        0,
        "{at}: messages the reducer could not classify"
    );
    // The header counts what the lines hold.
    assert_eq!(header["roles"]["human"], 1, "{at}: the header's people");
    assert!(
        header["roles"].get("other").is_none(),
        "{at}: the header's unknowns"
    );
    // A run that did nothing would hold one person's message too.
    assert!(
        of("assistant") > 100 && of("tool_result") > 100,
        "{at}: too short to be a build"
    );
}

#[test]
fn the_proof_session_holds_one_sentence_from_a_person() {
    held_to_one_sentence(&evidence().join("session.jsonl"));
}

#[test]
fn every_kept_attempt_was_started_the_same_way() {
    let attempts = evidence().join("attempts");
    if !attempts.is_dir() {
        return;
    }
    let mut seen = 0;
    let mut folders: Vec<PathBuf> = std::fs::read_dir(&attempts)
        .unwrap_or_else(|e| panic!("{}: {e}", attempts.display()))
        .map(|e| e.expect("readable entry").path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    for folder in folders {
        held_to_one_sentence(&folder.join("session.jsonl"));
        assert!(
            folder.join("README.md").is_file(),
            "{}: a kept attempt says why it was not the proof",
            folder.display()
        );
        seen += 1;
    }
    assert!(seen > 0, "{}: holds no attempt", attempts.display());
}
