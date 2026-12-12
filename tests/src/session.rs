//! The reduced export of an agent session (T4-071, REQ-AGT-051): what is
//! committed as evidence that a game was built with no human help, and what
//! the test that counts the human messages reads.
//!
//! The input is a Claude Code session transcript (`<session id>.jsonl`), a
//! line an entry. Its format is internal to Claude Code and changes between
//! versions, so the export records the version it read, names every kind of
//! entry it left out, and gives an entry it cannot classify the role
//! `other`, which the proof's test refuses: a new kind of message cannot
//! pass unseen as "not human".
//!
//! One line of the export is one message, in order:
//!
//! - `human`: a message a person typed, with its text: one whose
//!   `origin.kind` is `human` (a window), or one with no origin whose
//!   `promptSource` is `sdk` (the prompt of a headless `claude -p`, and
//!   anything fed to such a run afterwards);
//! - `peer`: a message another session sent, with its text;
//! - `assistant`: the agent's own turn, with its text (its private
//!   reasoning is left out) and the tools it called, each with what it was
//!   aimed at (a command, a path, a pattern);
//! - `tool_result`: what came back, as `ok` and, when the call was refused
//!   or failed, the first words of the answer;
//! - `notification`: a background command of the session's own ending;
//! - `summary` and `compaction`: the session's context being summarised;
//! - `meta`: text the harness added;
//! - `other`: anything else that is a message.
//!
//! Tool output is left out (it is most of a transcript and holds the
//! machine's paths), and a home folder in what is kept becomes `~`.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// How much of a refused or failed tool call's answer is kept.
const RESULT_WORDS: usize = 240;
/// How much of a tool call's target is kept.
const TARGET_CHARS: usize = 400;

/// The export of a raw transcript: the header line, then a line a message.
pub fn reduce(raw: &str) -> Result<Vec<Value>, String> {
    let mut entries = Vec::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut roles: BTreeMap<String, usize> = BTreeMap::new();
    let mut version = Value::Null;
    let mut session = Value::Null;
    let mut model = Value::Null;
    let mut first = Value::Null;
    let mut last = Value::Null;
    for (i, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let e: Value =
            serde_json::from_str(line).map_err(|err| format!("line {}: {err}", i + 1))?;
        let kind = e["type"].as_str().unwrap_or("?").to_string();
        if e["isSidechain"] == true {
            *skipped.entry("sidechain".to_string()).or_default() += 1;
            continue;
        }
        let message = match kind.as_str() {
            "user" => Some(user(&e)),
            "assistant" => Some(assistant(&e)),
            "system" if e["subtype"] == "compact_boundary" => Some(json!({ "role": "compaction" })),
            _ => None,
        };
        let Some(mut message) = message else {
            *skipped.entry(kind).or_default() += 1;
            continue;
        };
        if version.is_null() && e["version"].is_string() {
            version = e["version"].clone();
        }
        if session.is_null() && e["sessionId"].is_string() {
            session = e["sessionId"].clone();
        }
        if model.is_null() && e["message"]["model"].is_string() {
            model = e["message"]["model"].clone();
        }
        if e["timestamp"].is_string() {
            if first.is_null() {
                first = e["timestamp"].clone();
            }
            last = e["timestamp"].clone();
        }
        let role = message["role"].as_str().unwrap_or("other").to_string();
        *roles.entry(role).or_default() += 1;
        let fields = message.as_object_mut().expect("a message is an object");
        fields.insert("n".to_string(), json!(entries.len() + 1));
        fields.insert("ts".to_string(), e["timestamp"].clone());
        entries.push(message);
    }
    let header = json!({
        "export": "il_tests session_export",
        "format": 1,
        "claude_code": version,
        "session": session,
        "model": model,
        "first": first,
        "last": last,
        "messages": entries.len(),
        "roles": roles,
        "left_out": skipped,
    });
    let mut lines = vec![header];
    lines.extend(entries);
    Ok(lines)
}

/// The text of a message's content: a string, or the `text` parts of a list.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn first_words(text: &str, most: usize) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.len() + word.len() + 1 > most {
            out.push_str(" …");
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn user(e: &Value) -> Value {
    let content = &e["message"]["content"];
    let results: Vec<&Value> = content
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|p| p["type"] == "tool_result")
                .collect()
        })
        .unwrap_or_default();
    if !results.is_empty() {
        let failed = results.iter().any(|r| r["is_error"] == true);
        let decision = e["permissionDecision"]["decision"].as_str();
        let refused = decision.is_some_and(|d| d != "accept") || !e["toolDenialKind"].is_null();
        let mut out = json!({ "role": "tool_result", "ok": !failed && !refused });
        if refused {
            out["refused"] = json!(true);
        }
        if failed || refused {
            let said: Vec<String> = results.iter().map(|r| text_of(&r["content"])).collect();
            out["said"] = json!(scrub(&first_words(&said.join(" "), RESULT_WORDS)));
        }
        return out;
    }
    let text = text_of(content);
    if e["isCompactSummary"] == true {
        return json!({ "role": "summary" });
    }
    let origin = e["origin"]["kind"].as_str();
    if e["isMeta"] == true {
        return json!({ "role": "meta", "origin": origin, "text": scrub(&first_words(&text, RESULT_WORDS)) });
    }
    // A headless run's prompt carries no origin: `promptSource` says it came
    // in on the command line (seen in the rehearsal of 2026-12-09).
    let typed = origin.is_none() && e["promptSource"] == "sdk";
    match origin {
        Some("human") => json!({ "role": "human", "origin": "human", "text": scrub(&text) }),
        None if typed => json!({ "role": "human", "origin": "sdk", "text": scrub(&text) }),
        Some("task-notification") => json!({
            "role": "notification",
            "origin": "task-notification",
            "text": scrub(&first_words(&text, RESULT_WORDS)),
        }),
        Some("peer") => json!({ "role": "peer", "origin": "peer", "text": scrub(&text) }),
        other => json!({ "role": "other", "origin": other, "text": scrub(&text) }),
    }
}

/// What a tool call was aimed at: the first of these its input holds.
const TARGETS: [&str; 9] = [
    "command",
    "file_path",
    "path",
    "pattern",
    "url",
    "skill",
    "query",
    "description",
    "prompt",
];

fn assistant(e: &Value) -> Value {
    let content = &e["message"]["content"];
    let mut tools = Vec::new();
    for part in content.as_array().into_iter().flatten() {
        if part["type"] != "tool_use" {
            continue;
        }
        let target = TARGETS
            .iter()
            .find_map(|k| part["input"][*k].as_str())
            .unwrap_or_default();
        let mut shown: String = target.chars().take(TARGET_CHARS).collect();
        if shown.len() < target.len() {
            shown.push_str(" …");
        }
        tools.push(json!({ "tool": part["name"], "target": scrub(&shown) }));
    }
    let mut out = json!({ "role": "assistant" });
    let text = text_of(content);
    if !text.is_empty() {
        out["text"] = json!(scrub(&text));
    }
    if !tools.is_empty() {
        out["tools"] = json!(tools);
    }
    out
}

/// A home folder becomes `~` (`C:\Users\name`, `C:/Users/name`,
/// `/c/Users/name`, `/mnt/c/Users/name`, `/home/name`), and an e-mail
/// address that is not a placeholder becomes `<email>`. So does the home
/// folder inside the name Claude Code gives a project's folder, a path with
/// its separators as dashes (`C--Users-name-projects-x`): the name there
/// ends at the next dash (seen in the proof run of 2026-12-11, where the
/// agent read a result file of its own session).
pub fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let starts = |at: usize, pattern: &str| {
        let p: Vec<char> = pattern.chars().collect();
        at + p.len() <= chars.len()
            && chars[at..at + p.len()]
                .iter()
                .zip(&p)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    };
    let homes = [
        "/mnt/c/users/",
        "/c/users/",
        ":\\users\\",
        ":/users/",
        "/home/",
    ];
    let mut i = 0;
    while i < chars.len() {
        // `C--Users-name-…`: a drive letter that starts a word.
        if chars[i].is_ascii_alphabetic()
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && starts(i + 1, "--users-")
        {
            let name_from = i + 1 + "--users-".len();
            let mut at = name_from;
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            if at > name_from {
                out.push('~');
                i = at;
                continue;
            }
        }
        let mut matched = None;
        for home in homes {
            // A drive's path starts one letter before its colon.
            let lead = usize::from(home.starts_with(':'));
            if i + lead < chars.len() && starts(i + lead, home) {
                if lead == 1 && !chars[i].is_ascii_alphabetic() {
                    continue;
                }
                matched = Some(i + lead + home.chars().count());
                break;
            }
        }
        match matched {
            Some(mut at) => {
                let name_from = at;
                while at < chars.len() && is_name(chars[at]) {
                    at += 1;
                }
                if at > name_from {
                    out.push('~');
                    i = at;
                    continue;
                }
                out.push(chars[i]);
                i += 1;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    emails(&out)
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '~')
}

fn emails(text: &str) -> String {
    const KEPT: [&str; 3] = ["noreply@anthropic.com", "@example.invalid", "@example.com"];
    let chars: Vec<char> = text.chars().collect();
    let local = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
    let domain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    // (from, to) of each address to replace.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (at, c) in chars.iter().enumerate() {
        if *c != '@' {
            continue;
        }
        let mut from = at;
        while from > 0 && local(chars[from - 1]) {
            from -= 1;
        }
        let mut to = at + 1;
        while to < chars.len() && domain(chars[to]) {
            to += 1;
        }
        let address: String = chars[from..to].iter().collect();
        let whole = from < at && address[address.find('@').unwrap_or(0)..].contains('.');
        if whole && !KEPT.iter().any(|k| address.ends_with(k)) {
            spans.push((from, to));
        }
    }
    let mut out = String::new();
    let mut i = 0;
    for (from, to) in spans {
        if from < i {
            continue;
        }
        out.extend(&chars[i..from]);
        out.push_str("<email>");
        i = to;
    }
    out.extend(&chars[i..]);
    out
}

/// How many messages of an export have the role.
pub fn count(export: &[Value], role: &str) -> usize {
    export.iter().filter(|m| m["role"] == role).count()
}

/// The export as text, a line a message.
pub fn to_lines(export: &[Value]) -> String {
    let mut out = String::new();
    for line in export {
        out.push_str(&line.to_string());
        out.push('\n');
    }
    out
}
