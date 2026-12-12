//! The reduced export of an agent session (`il_tests::session`, T4-071):
//! on a small transcript written for the test, every kind of entry gets its
//! role, a second message from a person is counted, a message of a kind the
//! reducer does not know is `other`, tool output is left out, and the
//! machine's home folder and its owner's address do not survive.

use il_tests::session::{count, reduce, scrub, to_lines};
use serde_json::{Value, json};

fn raw() -> String {
    let lines = vec![
        // Bookkeeping the export leaves out.
        json!({ "type": "custom-title", "title": "a title" }),
        json!({ "type": "attachment", "attachment": { "kind": "memory" } }),
        // The one sentence.
        json!({
            "type": "user", "isSidechain": false, "version": "2.1.336", "sessionId": "s-1",
            "timestamp": "2026-12-10T08:00:00Z", "origin": { "kind": "human" },
            "message": { "role": "user", "content": "build the game in docs/briefs/canaan.md" }
        }),
        json!({
            "type": "assistant", "isSidechain": false, "timestamp": "2026-12-10T08:00:05Z",
            "message": { "role": "assistant", "model": "claude-fable-5-2", "content": [
                { "type": "thinking", "thinking": "private reasoning about C:\\Users\\someone\\x" },
                { "type": "text", "text": "Reading the brief in C:\\Users\\someone\\projects\\il\\docs." },
                { "type": "tool_use", "id": "t1", "name": "Bash", "input": { "command": "cargo run -q -p il_cli -- new game canaan", "description": "Scaffold" } },
                { "type": "tool_use", "id": "t2", "name": "Read", "input": { "file_path": "/c/Users/someone/projects/il/docs/briefs/canaan.md" } }
            ] }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:00:09Z",
            "toolUseResult": { "stdout": "a great deal of output" },
            "permissionDecision": { "decision": "accept", "source": "config" },
            "message": { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "t1", "content": "wrote 112 files in C:\\Users\\someone" }
            ] }
        }),
        // A call the permission rules refused.
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:00:10Z",
            "permissionDecision": { "decision": "deny", "source": "config" },
            "message": { "role": "user", "content": [
                { "type": "tool_result", "tool_use_id": "t3", "is_error": true, "content": "Permission to use Bash with command python x.py has been denied." }
            ] }
        }),
        // A subagent's entries are its own transcript's.
        json!({ "type": "assistant", "isSidechain": true, "message": { "content": [{ "type": "text", "text": "a subagent" }] } }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:30:00Z",
            "origin": { "kind": "task-notification" },
            "message": { "role": "user", "content": "<task-notification> the guard finished </task-notification>" }
        }),
        json!({ "type": "system", "subtype": "compact_boundary", "timestamp": "2026-12-10T09:00:00Z" }),
        json!({ "type": "system", "subtype": "stop_hook_summary" }),
        json!({
            "type": "user", "isSidechain": false, "isCompactSummary": true, "timestamp": "2026-12-10T09:00:01Z",
            "message": { "role": "user", "content": "This session is being continued from a previous conversation" }
        }),
        json!({
            "type": "user", "isSidechain": false, "isMeta": true, "timestamp": "2026-12-10T09:00:02Z",
            "message": { "role": "user", "content": "[Image: original 10x10]" }
        }),
        // A second message from a person: the proof would have failed.
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T10:00:00Z",
            "origin": { "kind": "human" },
            "message": { "role": "user", "content": "continue, and write to someone@mail.example.org when done" }
        }),
        // Another session's message, and a kind the reducer does not know.
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T10:00:01Z",
            "origin": { "kind": "peer" },
            "message": { "role": "user", "content": "a hint from another session" }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T10:00:02Z",
            "origin": { "kind": "something-new" },
            "message": { "role": "user", "content": "who wrote this?" }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T10:00:03Z",
            "message": { "role": "user", "content": "no origin at all" }
        }),
    ];
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_entry_gets_its_role() {
    let export = reduce(&raw()).expect("the transcript reduces");
    let header = &export[0];
    assert_eq!(header["claude_code"], "2.1.336");
    assert_eq!(header["session"], "s-1");
    assert_eq!(header["model"], "claude-fable-5-2");
    assert_eq!(header["first"], "2026-12-10T08:00:00Z");
    assert_eq!(header["last"], "2026-12-10T10:00:03Z");
    assert_eq!(
        header["left_out"],
        json!({ "attachment": 1, "custom-title": 1, "sidechain": 1, "system": 1 })
    );
    let roles: Vec<&str> = export[1..]
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(
        roles,
        [
            "human",
            "assistant",
            "tool_result",
            "tool_result",
            "notification",
            "compaction",
            "summary",
            "meta",
            "human",
            "peer",
            "other",
            "other",
        ]
    );
    assert_eq!(header["messages"], roles.len());
    assert_eq!(header["roles"]["human"], 2);
    // What the proof's test asks of an export.
    assert_eq!(count(&export, "human"), 2, "the second message is counted");
    assert_eq!(count(&export, "peer"), 1);
    assert_eq!(
        count(&export, "other"),
        2,
        "an unknown kind is not passed over"
    );
    assert_eq!(export[1]["text"], "build the game in docs/briefs/canaan.md");
    // Messages are numbered in order.
    assert_eq!(export[1]["n"], 1);
    assert_eq!(export[12]["n"], 12);
}

#[test]
fn what_is_kept_and_what_is_not() {
    let export = reduce(&raw()).expect("the transcript reduces");
    let said = &export[2];
    assert_eq!(said["text"], "Reading the brief in ~\\projects\\il\\docs.");
    assert_eq!(
        said["tools"],
        json!([
            { "tool": "Bash", "target": "cargo run -q -p il_cli -- new game canaan" },
            { "tool": "Read", "target": "~/projects/il/docs/briefs/canaan.md" },
        ])
    );
    // A call that held says so and nothing more; a refused one says what
    // the answer was.
    assert_eq!(
        export[3],
        json!({ "role": "tool_result", "ok": true, "n": 3, "ts": "2026-12-10T08:00:09Z" })
    );
    assert_eq!(export[4]["ok"], false);
    assert_eq!(export[4]["refused"], true);
    assert!(
        export[4]["said"]
            .as_str()
            .unwrap()
            .starts_with("Permission to use Bash"),
        "{}",
        export[4]
    );
    let text = to_lines(&export);
    assert_eq!(text.lines().count(), export.len());
    for gone in [
        "private reasoning",
        "a great deal of output",
        "wrote 112 files",
        "someone",
        "a subagent",
        "This session is being continued",
    ] {
        assert!(!text.contains(gone), "`{gone}` is in the export:\n{text}");
    }
    assert!(text.contains("write to <email> when done"), "{text}");
}

#[test]
fn a_home_folder_becomes_a_tilde() {
    for (from, to) in [
        ("C:\\Users\\DANIEL\\projects\\x", "~\\projects\\x"),
        ("c:/Users/daniel/projects/x", "~/projects/x"),
        ("/c/Users/DANIEL/.claude/y", "~/.claude/y"),
        ("/mnt/c/Users/DANIEL/z", "~/z"),
        ("/home/runner/work", "~/work"),
        ("cd \"C:/Users/D E/x\"", "cd \"~ E/x\""),
        ("no path here: users/x", "no path here: users/x"),
        (
            "~\\.claude\\projects\\C--Users-DANIEL-projects-x\\s.jsonl",
            "~\\.claude\\projects\\~-projects-x\\s.jsonl",
        ),
        ("abC--Users-x", "abC--Users-x"),
        (
            "Co-Authored-By: Claude <noreply@anthropic.com>",
            "Co-Authored-By: Claude <noreply@anthropic.com>",
        ),
        ("guard@example.invalid", "guard@example.invalid"),
        ("mail a.b@c.org now", "mail <email> now"),
        ("rome:hastati@8 and x@y", "rome:hastati@8 and x@y"),
    ] {
        assert_eq!(scrub(from), to, "{from}");
    }
}

#[test]
fn a_line_that_is_not_json_is_an_error() {
    let err = reduce("{\"type\":\"user\"}\nnot json\n").unwrap_err();
    assert!(err.starts_with("line 2:"), "{err}");
}

/// A headless run (`claude -p "<sentence>"`) records its prompt with no
/// origin and `promptSource: "sdk"` (Claude Code 2.1.336, the rehearsal of
/// 2026-12-09). It is the one message a person typed, and anything fed to
/// such a run afterwards would be a second.
#[test]
fn a_headless_prompt_is_a_typed_message() {
    let lines = [
        json!({
            "type": "user", "isSidechain": false, "version": "2.1.336", "sessionId": "s-2",
            "timestamp": "2026-12-10T08:00:00Z", "promptSource": "sdk", "entrypoint": "sdk-cli",
            "message": { "role": "user", "content": "build the game in docs/briefs/canaan.md" }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:30:00Z",
            "promptSource": "system", "origin": { "kind": "task-notification", "producer": "session-task" },
            "message": { "role": "user", "content": "<task-notification> acceptance finished </task-notification>" }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:40:00Z",
            "promptSource": "sdk",
            "message": { "role": "user", "content": "and one more thing" }
        }),
        json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-10T08:50:00Z",
            "promptSource": "something-new",
            "message": { "role": "user", "content": "from where?" }
        }),
    ];
    let raw = lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let export = reduce(&raw).expect("the transcript reduces");
    let roles: Vec<&str> = export[1..]
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["human", "notification", "human", "other"]);
    assert_eq!(export[1]["origin"], "sdk");
    assert_eq!(export[1]["text"], "build the game in docs/briefs/canaan.md");
    assert_eq!(
        count(&export, "human"),
        2,
        "a message fed to the run later is counted"
    );
}
