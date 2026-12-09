//! Reading a document's command lines (T4-060): the agent guide, the skills
//! and a scaffolded game's `CLAUDE.md` are held to the command line by
//! tests, which parse every `il_cli` and `il_app` line they show against the
//! real clap trees and run the guide's examples on a scaffolded game
//! (`crates/il_cli/tests/guide.rs`, `crates/il_app/tests/guide.rs`,
//! `tests/tests/docs_rules.rs`). This module is what those tests share.
//!
//! What counts as a command line:
//!
//! - every line of a fenced block whose info string starts with `sh`
//!   (`sh` blocks are run in order by the tests; `sh engine` blocks, the
//!   path that changes the engine or the repository, are parsed and their
//!   packages and tests checked to exist, not run);
//! - every inline code span that starts with `il_cli `, `il_app ` or
//!   `cargo ` (parsed, never run).
//!
//! `il_cli <args>` in a document stands for
//! `cargo run -q -p il_cli -- <args>`, and likewise `il_app`.

/// Which program a command line starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// `il_cli <args>` or `cargo run … -p il_cli -- <args>`.
    Cli,
    /// `il_app <args>` or `cargo run … -p il_app -- <args>`.
    App,
    /// Anything else: `cargo test`, `git`, `gh`.
    Other,
}

/// One command line of a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub tool: Tool,
    /// The words after the program (for [`Tool::Other`], every word).
    pub args: Vec<String>,
    /// The line as the document shows it, without its comment.
    pub text: String,
    /// The line of the document it stands on, from 1.
    pub at: usize,
    /// The info string of its fenced block (`sh`, `sh engine`); `None` for
    /// an inline code span.
    pub fence: Option<String>,
}

impl Line {
    /// A line the tests run: one of a block fenced exactly `sh`.
    pub fn runs(&self) -> bool {
        self.fence.as_deref() == Some("sh")
    }
}

/// Splits a line as a shell would, for the plain cases documents use: words
/// at white space, `"…"` and `'…'` kept whole without their quotes, and a
/// `#` at the start of a word beginning a comment that ends the line.
pub fn split(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut open = false;
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                open = true;
            }
            None if c.is_whitespace() => {
                if open {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            None if c == '#' && !open => break,
            None => {
                word.push(c);
                open = true;
            }
        }
    }
    if let Some(q) = quote {
        return Err(format!("a {q} that is never closed"));
    }
    if open {
        words.push(word);
    }
    Ok(words)
}

/// The command a list of words is: the program and what follows it.
fn tool_of(words: &[String]) -> (Tool, Vec<String>) {
    let first = words.first().map(String::as_str);
    let short = match first {
        Some("il_cli") => Some(Tool::Cli),
        Some("il_app") => Some(Tool::App),
        _ => None,
    };
    if let Some(tool) = short {
        return (tool, words[1..].to_vec());
    }
    if first == Some("cargo") && words.get(1).map(String::as_str) == Some("run") {
        let package = words
            .iter()
            .position(|w| w == "-p")
            .and_then(|i| words.get(i + 1))
            .map(String::as_str);
        let tool = match package {
            Some("il_cli") => Some(Tool::Cli),
            Some("il_app") => Some(Tool::App),
            _ => None,
        };
        if let Some(tool) = tool {
            let rest = match words.iter().position(|w| w == "--") {
                Some(i) => words[i + 1..].to_vec(),
                None => Vec::new(),
            };
            return (tool, rest);
        }
    }
    (Tool::Other, words.to_vec())
}

fn line_of(text: &str, at: usize, fence: Option<&str>) -> Result<Option<Line>, String> {
    let words = split(text).map_err(|e| format!("line {at}: {e}"))?;
    if words.is_empty() {
        return Ok(None);
    }
    let (tool, args) = tool_of(&words);
    // What the document shows, without the comment `split` dropped.
    let shown = match text.find(" #") {
        Some(i) if split(&text[..i]).is_ok_and(|w| w == words) => text[..i].trim_end(),
        _ => text.trim(),
    };
    Ok(Some(Line {
        tool,
        args,
        text: shown.to_string(),
        at,
        fence: fence.map(str::to_string),
    }))
}

/// Every command line of a Markdown document, in order.
pub fn command_lines(markdown: &str) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    // The info string of the fenced block the scan is inside.
    let mut fence: Option<String> = None;
    for (i, raw) in markdown.lines().enumerate() {
        let at = i + 1;
        let trimmed = raw.trim();
        if let Some(info) = trimmed.strip_prefix("```") {
            fence = match fence {
                Some(_) => None,
                None => Some(info.trim().to_string()),
            };
            continue;
        }
        match &fence {
            Some(info) if info == "sh" || info.starts_with("sh ") => {
                if let Some(line) = line_of(trimmed, at, Some(info))? {
                    lines.push(line);
                }
            }
            Some(_) => {}
            None => {
                for span in raw.split('`').skip(1).step_by(2) {
                    let starts = ["il_cli ", "il_app ", "cargo "]
                        .iter()
                        .any(|p| span.starts_with(p));
                    if !starts {
                        continue;
                    }
                    if let Some(line) = line_of(span, at, None)? {
                        lines.push(line);
                    }
                }
            }
        }
    }
    if fence.is_some() {
        return Err("a fenced block that is never closed".to_string());
    }
    Ok(lines)
}

/// The words of a document, as a reader meets them: everything between
/// white space, code included.
pub fn words(markdown: &str) -> usize {
    markdown.split_whitespace().count()
}

/// The leaf subcommands of a clap tree, by their full names (`map apply`).
pub fn leaves(command: &clap::Command) -> Vec<String> {
    fn walk(command: &clap::Command, prefix: &str, into: &mut Vec<String>) {
        for sub in command.get_subcommands() {
            let name = format!("{prefix}{}", sub.get_name());
            if sub.get_subcommands().next().is_some() {
                walk(sub, &format!("{name} "), into);
            } else {
                into.push(name);
            }
        }
    }
    let mut into = Vec::new();
    walk(command, "", &mut into);
    into
}

/// The leaf a parsed line reached (`map apply`), or the empty string when
/// the line named no subcommand.
pub fn leaf_of(matches: &clap::ArgMatches) -> String {
    let mut names = Vec::new();
    let mut at = matches;
    while let Some((name, sub)) = at.subcommand() {
        names.push(name.to_string());
        at = sub;
    }
    names.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_quotes_and_comments() {
        assert_eq!(
            split(r#"il_cli guard --bless-hashes "spears reach further"   # a reason"#).unwrap(),
            ["il_cli", "guard", "--bless-hashes", "spears reach further"]
        );
        assert_eq!(
            split("il_app shot x.json5 --camera \"{fit: 'map'}\"").unwrap(),
            ["il_app", "shot", "x.json5", "--camera", "{fit: 'map'}"]
        );
        assert_eq!(split("a b#c").unwrap(), ["a", "b#c"]);
        assert!(split("a \"b").is_err());
        assert_eq!(split("   ").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_documents_command_lines() {
        let doc = "Run `il_cli explain cli.not_found` or `validate` alone.\n\n```sh\ncargo run -q -p il_cli -- validate games/demo --deny-warnings   # clean\n# a comment line\n\ncargo run --release -q -p il_app -- shot --list games/demo/shots.json5 --out target/shots\n```\n\n```sh engine\ncargo test -p il_sim_battle\ngit switch -c game/demo\n```\n\n```json\n{ \"il_cli\": 1 }\n```\n";
        let lines = command_lines(doc).unwrap();
        let seen: Vec<(Tool, &str, bool)> = lines
            .iter()
            .map(|l| (l.tool, l.args[0].as_str(), l.runs()))
            .collect();
        assert_eq!(
            seen,
            [
                (Tool::Cli, "explain", false),
                (Tool::Cli, "validate", true),
                (Tool::App, "shot", true),
                (Tool::Other, "cargo", false),
                (Tool::Other, "git", false),
            ]
        );
        assert_eq!(lines[0].fence, None);
        assert_eq!(lines[1].at, 4);
        assert_eq!(
            lines[1].text,
            "cargo run -q -p il_cli -- validate games/demo --deny-warnings"
        );
        assert_eq!(lines[3].fence.as_deref(), Some("sh engine"));
        assert!(command_lines("```sh\nil_cli guard\n").is_err());
    }

    #[test]
    fn the_leaves_of_a_tree() {
        let tree = crate::cli::command();
        let all = leaves(&tree);
        assert!(all.contains(&"map apply".to_string()), "{all:?}");
        assert!(all.contains(&"new game".to_string()));
        assert!(!all.contains(&"map".to_string()));
        let parsed = tree
            .try_get_matches_from(["il_cli", "describe", "kinds"])
            .unwrap();
        assert_eq!(leaf_of(&parsed), "describe kinds");
    }
}
