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
//!
//! T5-072: the campaign proof is held the same way, to its own sentence:
//! `docs/evidence/phase5/canaan-campaign/`. An agent gave that game a
//! campaign from one sentence and nothing else.

use std::path::{Path, PathBuf};

use serde_json::Value;

const SENTENCE: &str = "build the game in docs/briefs/canaan.md";
/// The campaign proof's (T5-072).
const CAMPAIGN_SENTENCE: &str = "build the campaign in docs/briefs/canaan-campaign.md";

fn evidence() -> PathBuf {
    il_tests::workspace_root().join("docs/evidence/phase4/canaan")
}

fn campaign_evidence() -> PathBuf {
    il_tests::workspace_root().join("docs/evidence/phase5/canaan-campaign")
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

fn held_to_one_sentence(path: &Path, sentence: &str) {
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
        first["text"], sentence,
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
    held_to_one_sentence(&evidence().join("session.jsonl"), SENTENCE);
}

/// T5-072: the campaign proof's session. Its sentence names the campaign's
/// brief, which is in the repository, and the page beside the export says
/// how it was run.
#[test]
fn the_campaign_proof_session_holds_one_sentence_from_a_person() {
    let folder = campaign_evidence();
    held_to_one_sentence(&folder.join("session.jsonl"), CAMPAIGN_SENTENCE);
    let brief = CAMPAIGN_SENTENCE
        .rsplit(' ')
        .next()
        .expect("the sentence ends in the brief's path");
    assert!(
        il_tests::workspace_root().join(brief).is_file(),
        "{brief}: the sentence names no file"
    );
    let page = std::fs::read_to_string(folder.join("README.md")).expect("the proof's page");
    assert!(page.contains(CAMPAIGN_SENTENCE), "the page gives the line");
    // An attempt kept beside it was started the same way.
    let attempts = folder.join("attempts");
    if attempts.is_dir() {
        for entry in std::fs::read_dir(&attempts).expect("readable") {
            let kept = entry.expect("readable entry").path();
            if kept.is_dir() {
                held_to_one_sentence(&kept.join("session.jsonl"), CAMPAIGN_SENTENCE);
            }
        }
    }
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
        held_to_one_sentence(&folder.join("session.jsonl"), SENTENCE);
        assert!(
            folder.join("README.md").is_file(),
            "{}: a kept attempt says why it was not the proof",
            folder.display()
        );
        seen += 1;
    }
    assert!(seen > 0, "{}: holds no attempt", attempts.display());
}
