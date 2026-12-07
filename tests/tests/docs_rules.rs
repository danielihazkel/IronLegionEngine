//! T4-005 (PRD v0.3, SAD ADR-018): rules about the documents that a command
//! can check.
//!
//! - The embedded scripting language is retired. A document may still name
//!   it, but only where the line says it is gone (a retirement note, a
//!   superseded decision), inside a change log, or in the closed task list
//!   of Phases 0 to 2, which is history. The schemas never name it.
//! - Every section the README's traceability matrix cites exists in the
//!   document of its column, so the matrix cannot point at a section that a
//!   task has not written yet.

use std::path::PathBuf;

/// Names of the retired design, matched as whole words, case-sensitively.
const RETIRED_WORDS: &[&str] = &[
    "Lua",
    "lua",
    "mlua",
    "il_script",
    "ScriptHost",
    "scripts_root",
    "script_state",
];

/// A line that names the retired design says so with one of these (compared
/// in lower case): retired, retirement, retires; superseded, superseding;
/// dropped.
const MARKERS: &[&str] = &["retire", "supersed", "dropped"];

/// The closed task list: a record of what was planned and done then.
const HISTORY: &[&str] = &["07-tasks-phase-0-2.md"];

fn docs_dir() -> PathBuf {
    il_tests::workspace_root().join("docs")
}

fn read(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Files directly under `dir` with the extension `ext`, sorted.
fn files(dir: &std::path::Path, ext: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("readable entry").path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ext))
        .collect();
    out.sort();
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `line` holds `word` with no letter, digit or underscore on
/// either side.
fn has_word(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(i, _)| {
        let before = line[..i].chars().next_back();
        let after = line[i + word.len()..].chars().next();
        !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
    })
}

fn names_the_retired_design(line: &str) -> bool {
    RETIRED_WORDS.iter().any(|w| has_word(line, w))
}

#[test]
fn the_retired_scripting_language_is_named_only_where_it_is_marked_retired() {
    let mut violations = Vec::new();
    let mut marked = 0;
    for path in files(&docs_dir(), "md") {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if HISTORY.contains(&name.as_str()) {
            continue;
        }
        let mut in_change_log = false;
        for (i, line) in read(&path).lines().enumerate() {
            if line.starts_with('#') {
                in_change_log = line.to_lowercase().contains("change log");
            }
            if !names_the_retired_design(line) {
                continue;
            }
            let lower = line.to_lowercase();
            if in_change_log || MARKERS.iter().any(|m| lower.contains(m)) {
                marked += 1;
            } else {
                let shown: String = line.chars().take(160).collect();
                violations.push(format!("docs/{name}:{}: {shown}", i + 1));
            }
        }
    }
    for path in files(&docs_dir().join("schemas"), "json") {
        for (i, line) in read(&path).lines().enumerate() {
            if names_the_retired_design(line) {
                let name = path.file_name().unwrap().to_string_lossy();
                violations.push(format!("docs/schemas/{name}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "lines that name the retired scripting design without saying it is retired:\n  {}",
        violations.join("\n  ")
    );
    // The retirement itself is recorded (PRD change log, SAD ADR-010 and
    // ADR-018): a count of zero would mean the scan read nothing.
    assert!(
        marked >= 5,
        "only {marked} retirement notes found; did the scan run?"
    );
}

/// The section numbers a matrix cell cites: every `§` followed by digits and
/// dots (`§5.2`, `§4.13`).
fn cited_sections(cell: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in cell.match_indices('§') {
        let number: String = cell[i + '§'.len_utf8()..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let number = number.trim_end_matches('.').to_string();
        if !number.is_empty() {
            out.push(number);
        }
    }
    out
}

/// The section numbers a document's headings carry: `## 5. Crate view` is
/// `5`, `### 5.2 Dependency rules` is `5.2`.
fn heading_numbers(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with('#'))
        .filter_map(|l| {
            let title = l.trim_start_matches('#').trim_start();
            let number: String = title
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            let number = number.trim_end_matches('.').to_string();
            (!number.is_empty()).then_some(number)
        })
        .collect()
}

#[test]
fn every_section_the_traceability_matrix_cites_exists() {
    // The matrix's columns after the area and its prefix.
    const COLUMNS: &[&str] = &[
        "02-sad.md",
        "03-simulation-spec.md",
        "04-tdd.md",
        "05-networking-spec.md",
        "06-modding-sdk-spec.md",
    ];
    let headings: Vec<Vec<String>> = COLUMNS
        .iter()
        .map(|file| heading_numbers(&read(&docs_dir().join(file))))
        .collect();

    let readme = read(&docs_dir().join("README.md"));
    let start = readme
        .find("## Traceability matrix")
        .expect("the README has its traceability matrix");
    let rows: Vec<Vec<&str>> = readme[start..]
        .lines()
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .filter(|l| l.starts_with('|') && !l.starts_with("|---") && !l.starts_with("| PRD area"))
        .map(|l| l.trim().trim_matches('|').split(" | ").collect())
        .collect();
    assert!(rows.len() >= 20, "found only {} matrix rows", rows.len());

    let mut missing = Vec::new();
    let mut agent_row_cites = 0;
    for row in &rows {
        assert_eq!(
            row.len(),
            2 + COLUMNS.len(),
            "a row with other columns: {row:?}"
        );
        let area = row[0].trim();
        for (col, file) in COLUMNS.iter().enumerate() {
            for section in cited_sections(row[2 + col]) {
                if area == "Agent interface" {
                    agent_row_cites += 1;
                }
                if !headings[col].contains(&section) {
                    missing.push(format!("{area}: {file} has no §{section}"));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "docs/README.md cites sections that do not exist:\n  {}",
        missing.join("\n  ")
    );
    assert!(
        agent_row_cites >= 6,
        "the Agent interface row cites {agent_row_cites} sections; it should name where the area is written"
    );
}
