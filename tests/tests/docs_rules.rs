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
//! - The agent guide (T4-060) fits in one read, is where the README's map
//!   and the root `CLAUDE.md` send an agent, cites sections of docs/08 that
//!   exist, and names packages and tests that exist in the commands its
//!   tests do not run (`crates/il_cli/tests/guide.rs` runs the others).
//! - The Claude Code kit (T4-061): each skill under `.claude/skills/` is
//!   under a page, points into the guide at sections that exist, and shows
//!   no command line the guide does not show.
//! - The proof's brief (T4-070) is one page and names what Agent Interface
//!   Spec §12 says a brief names.
//! - What the guide says of a push is true: the branch an unattended run may
//!   push is one whose push starts CI.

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

/// The active task list.
const TASKS: &str = "09-tasks-phase-3-5.md";

/// Words that make a done-criterion wait for a person (REQ-TEST-007,
/// T4-052), compared in lower case.
const HUMAN_GATES: &[&str] = &[
    "the owner",
    "by eye",
    "by ear",
    "docs/08 check",
    "listening",
];

/// A done-criterion with what it quotes of its own history taken out: a
/// parenthesis that says what the criterion was rewritten from, a clause in
/// italics (`*read as:* …`) up to the next comma or full stop.
fn without_history(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    let mut skipping = false;
    for (i, c) in text.char_indices() {
        if depth == 0 && c == '(' {
            let rest = &text[i..];
            let end = rest.find(')').unwrap_or(rest.len());
            let inside = rest[..end].to_lowercase();
            if ["rewritten", "it asked", "was:", "formerly"]
                .iter()
                .any(|w| inside.contains(w))
            {
                skipping = true;
            }
        }
        if c == '(' {
            depth += 1;
        }
        if !skipping {
            out.push(c);
        }
        if c == ')' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                skipping = false;
            }
        }
    }
    out
}

/// T4-052, REQ-TEST-007: no open box of the active task list is closed by a
/// person's look. An unticked task's **Done when**, and an unticked exit
/// criterion, names no human gate outside a note of its own history.
#[test]
fn no_open_task_waits_for_a_person() {
    let text = read(&docs_dir().join(TASKS));
    let mut found = Vec::new();
    // Every task the list holds, ticked or not: what says the list was
    // read. The open ones fall to none as the phases close.
    let mut tasks = 0;
    let mut open_task: Option<String> = None;
    for line in text.lines() {
        let gated = |what: &str| {
            let plain = without_history(what).to_lowercase();
            HUMAN_GATES
                .iter()
                .filter(|g| plain.contains(*g))
                .copied()
                .collect::<Vec<_>>()
        };
        if let Some(rest) = line.strip_prefix("- [") {
            let open = rest.starts_with(' ');
            let title = rest.get(3..).unwrap_or("");
            match title.strip_prefix("**T") {
                // A task: `- [ ] **T4-052 Title** · …`; its criterion is on
                // a line of its own below.
                Some(id) => {
                    let id = id.split(' ').next().unwrap_or("");
                    open_task = open.then(|| format!("T{id}"));
                    tasks += 1;
                }
                // An exit criterion: the line is the criterion.
                None => {
                    open_task = None;
                    if open {
                        for gate in gated(title) {
                            found.push(format!("exit criterion `{title}` says \"{gate}\""));
                        }
                    }
                }
            }
        } else if line.starts_with('#') {
            open_task = None;
        } else if let (Some(task), Some(i)) = (&open_task, line.find("**Done when**")) {
            for gate in gated(&line[i..]) {
                found.push(format!("{task}'s Done when says \"{gate}\""));
            }
        }
    }
    assert!(
        tasks > 100,
        "found only {tasks} tasks: the list's shape changed and this test reads nothing"
    );
    assert!(
        found.is_empty(),
        "a done-criterion is a command an agent can run and read (REQ-TEST-007):\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn a_criterions_history_is_not_its_gate() {
    let rewritten =
        "**Done when** (rewritten 2026-12-07; it asked for the owner's re-run) the report holds.";
    assert!(!without_history(rewritten).contains("owner"));
    let plain = "**Done when** the owner plays it (twice) and likes it.";
    assert!(without_history(plain).contains("the owner"));
    assert!(without_history(plain).contains("(twice)"));
}

/// The strings between backticks.
fn code_spans(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// Whether some Rust file under `dir` defines the function `name`.
fn defines(dir: &std::path::Path, name: &str) -> bool {
    let needle = format!("fn {name}(");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let path = e.path();
        if path.is_dir() {
            path.file_name().is_some_and(|n| n != "target") && defines(&path, name)
        } else {
            path.extension().is_some_and(|x| x == "rs") && read(&path).contains(&needle)
        }
    })
}

/// What is wrong with a `cargo …` command of the checks table, if anything:
/// its package, its test file and its test function must exist.
fn command_fault(root: &std::path::Path, command: &str) -> Option<String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let after = |flag: &str| {
        words
            .iter()
            .position(|w| *w == flag)
            .and_then(|i| words.get(i + 1))
            .copied()
    };
    let package = after("-p")?;
    let dir = if package == "il_tests" {
        root.join("tests")
    } else {
        root.join("crates").join(package)
    };
    if !dir.join("Cargo.toml").is_file() {
        return Some(format!("no package `{package}`"));
    }
    if words.get(1) != Some(&"test") {
        // `cargo run -p il_cli -- …`: the package is what can be checked.
        return None;
    }
    // The words that are neither a flag nor a flag's value, before `--`.
    let mut names = Vec::new();
    let mut i = 2;
    while i < words.len() && words[i] != "--" {
        match words[i] {
            "-p" | "--test" | "--features" => i += 1,
            w if w.starts_with('-') => {}
            w => names.push(w),
        }
        i += 1;
    }
    let file = match after("--test") {
        Some(test) => {
            let file = dir.join("tests").join(format!("{test}.rs"));
            if !file.is_file() {
                return Some(format!("`{package}` has no test file `{test}.rs`"));
            }
            Some(file)
        }
        None => None,
    };
    for name in names {
        let there = match &file {
            Some(file) => read(file).contains(&format!("fn {name}(")),
            None => defines(&dir, name),
        };
        if !there {
            return Some(format!("no test `{name}` where the command looks"));
        }
    }
    None
}

/// T4-052: every numbered check of docs/08's walkthroughs has a row in the
/// table of §1a, and every row's command names a package, a test file and a
/// test that exist, and only files that exist.
#[test]
fn every_check_names_its_command() {
    let root = docs_dir().join("..");
    let text = read(&docs_dir().join("08-how-to-run.md"));
    let two = text
        .find("## Part two")
        .expect("docs/08 has its second part");
    let (one, two) = text.split_at(two);

    // The checks: a walkthrough's numbered items, or the walkthrough itself
    // when it has none. `## 2.` and `## 3.` say how to run the application
    // and what its keys are; their subsections and all of §4 are checks.
    let mut checks: Vec<String> = Vec::new();
    let mut section: Option<(String, u32)> = None;
    let mut close = |section: &mut Option<(String, u32)>| {
        if let Some((id, items)) = section.take() {
            if items == 0 {
                checks.push(format!("§{id}"));
            } else {
                checks.extend((1..=items).map(|k| format!("§{id}.{k}")));
            }
        }
    };
    let mut untwinned = Vec::new();
    let mut lines = two.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with('#') {
            close(&mut section);
            let id: String = line
                .trim_start_matches('#')
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            let is_check = line.starts_with("### ") || id == "4";
            if is_check && !id.is_empty() {
                // The line under the heading names the command.
                let named = lines
                    .clone()
                    .find(|l| !l.trim().is_empty())
                    .is_some_and(|l| {
                        l.starts_with("*Optional. The command that holds this check: `")
                    });
                if !named {
                    untwinned.push(format!("§{id}"));
                }
                section = Some((id, 0));
            }
        } else if let Some((_, items)) = &mut section {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            if digits > 0 && line[digits..].starts_with(". ") {
                *items = (*items).max(line[..digits].parse().unwrap_or(0));
            }
        }
    }
    close(&mut section);
    assert!(
        checks.len() >= 30,
        "found only {} checks: the document's shape changed and this test reads nothing",
        checks.len()
    );
    assert!(
        untwinned.is_empty(),
        "a walkthrough names its command under its heading: {untwinned:?}"
    );

    // The table: `| §4f.3 | what | the command | what it reads |`.
    let table = one
        .find("## 1a.")
        .map(|i| &one[i..])
        .expect("docs/08 has §1a");
    let rows: Vec<Vec<&str>> = table
        .lines()
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .filter(|l| l.starts_with("| §"))
        .map(|l| {
            l.trim()
                .trim_matches('|')
                .split(" | ")
                .map(str::trim)
                .collect()
        })
        .collect();
    let mut faults = Vec::new();
    for row in &rows {
        assert_eq!(row.len(), 4, "a row with other columns: {row:?}");
        let (id, command) = (row[0], row[2]);
        let commands: Vec<&str> = code_spans(command)
            .into_iter()
            .filter(|c| c.starts_with("cargo "))
            .collect();
        if commands.is_empty() {
            faults.push(format!("{id} names no command"));
        }
        for c in commands {
            if let Some(fault) = command_fault(&root, c) {
                faults.push(format!("{id}: `{c}`: {fault}"));
            }
        }
        for span in code_spans(command).into_iter().chain(code_spans(row[3])) {
            let is_path = ["tests/", "game/", "docs/", "crates/", ".github/"]
                .iter()
                .any(|p| span.starts_with(p));
            if is_path && !span.contains(['<', '*', ' ']) && !root.join(span).exists() {
                faults.push(format!("{id} names `{span}`, which is not there"));
            }
        }
    }
    let listed: Vec<&str> = rows.iter().map(|r| r[0]).collect();
    for check in &checks {
        if !listed.contains(&check.as_str()) {
            faults.push(format!("{check} has no row in §1a"));
        }
    }
    for id in &listed {
        if !checks.iter().any(|c| c == id) {
            faults.push(format!(
                "§1a has a row {id} for a check that part two does not have"
            ));
        }
    }

    // And no application script is left out of the document.
    for entry in std::fs::read_dir(root.join("tests/app_scripts"))
        .expect("tests/app_scripts")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let stem = name.trim_end_matches(".json5");
        if !text.contains(&name) && !text.contains(&format!("`{stem}`")) {
            faults.push(format!("docs/08 does not name tests/app_scripts/{name}"));
        }
    }
    assert!(
        faults.is_empty(),
        "docs/08 §1a, every check and its command:\n  {}",
        faults.join("\n  ")
    );
}

#[test]
fn a_command_that_names_nothing_is_a_fault() {
    let root = docs_dir().join("..");
    let ok = "cargo test -p il_tests --test docs_rules every_check_names_its_command";
    assert_eq!(command_fault(&root, ok), None);
    assert_eq!(
        command_fault(&root, "cargo test -p il_ui --test pick"),
        None
    );
    assert_eq!(
        command_fault(
            &root,
            "cargo run --release -p il_cli -- replay x.ilrp --verify"
        ),
        None
    );
    for wrong in [
        "cargo test -p il_nothing --test x",
        "cargo test -p il_tests --test no_such_file",
        "cargo test -p il_tests --test docs_rules no_such_test",
        "cargo test -p il_mapedit no_such_test_anywhere",
    ] {
        assert!(command_fault(&root, wrong).is_some(), "{wrong}");
    }
}

/// The agent guide and the limit that keeps it one read (T4-060's done
/// criterion): under this many words, code included.
const GUIDE: &str = "11-agent-guide.md";
const GUIDE_WORDS: usize = 3000;
/// The campaign guide (T5-074): the second path, shorter than the first.
const CAMPAIGN_GUIDE: &str = "12-campaign-guide.md";
const CAMPAIGN_GUIDE_WORDS: usize = 2500;

#[test]
fn the_guide_fits_in_one_read() {
    let guide = read(&docs_dir().join(GUIDE));
    let words = il_cli::guide::words(&guide);
    assert!(
        words < GUIDE_WORDS,
        "docs/{GUIDE} is {words} words; the limit is {GUIDE_WORDS}: point at the document that owns the detail instead of repeating it"
    );
    // A guide cut down to nothing would fit too.
    assert!(words > 1200, "docs/{GUIDE} is only {words} words");
    let campaign = il_cli::guide::words(&read(&docs_dir().join(CAMPAIGN_GUIDE)));
    assert!(
        campaign < CAMPAIGN_GUIDE_WORDS,
        "docs/{CAMPAIGN_GUIDE} is {campaign} words; the limit is {CAMPAIGN_GUIDE_WORDS}"
    );
    assert!(
        campaign > 1000,
        "docs/{CAMPAIGN_GUIDE} is only {campaign} words"
    );
}

#[test]
fn the_map_and_the_root_page_send_an_agent_to_the_guide() {
    let root = docs_dir().join("..");
    let readme = read(&docs_dir().join("README.md"));
    assert!(
        readme
            .lines()
            .any(|l| l.starts_with("| 11 |") && l.contains("(11-agent-guide.md)")),
        "docs/README.md: the document map has no row 11 for the guide"
    );
    assert!(
        readme
            .lines()
            .any(|l| l.starts_with("| 12 |") && l.contains("(12-campaign-guide.md)")),
        "docs/README.md: the document map has no row 12 for the campaign guide"
    );
    let order = readme
        .split("## Reading order")
        .nth(1)
        .expect("the README has a reading order");
    let first = order
        .lines()
        .find(|l| l.starts_with("0."))
        .expect("the reading order starts at 0");
    assert!(
        first.contains("(12-campaign-guide.md)"),
        "docs/README.md: the reading order's first line does not name the campaign guide: {first}"
    );
    // The first guide sends on to the second.
    assert!(
        read(&docs_dir().join(GUIDE)).contains("docs/12-campaign-guide.md"),
        "docs/{GUIDE} does not point at docs/{CAMPAIGN_GUIDE}"
    );
    assert!(
        first.contains("(11-agent-guide.md)") && first.contains("start here"),
        "docs/README.md: the reading order's first line does not start an agent at the guide: {first}"
    );
    for page in ["CLAUDE.md", "templates/game/CLAUDE.md"] {
        assert!(
            read(&root.join(page)).contains("docs/11-agent-guide.md"),
            "{page} does not point at docs/11-agent-guide.md"
        );
        assert!(
            read(&root.join(page)).contains("docs/12-campaign-guide.md"),
            "{page} does not point at docs/12-campaign-guide.md"
        );
    }
}

/// The lines of the guide that no test runs, because they change the engine
/// or the repository (`sh engine` blocks): a `cargo` line names a package
/// and tests that exist, and nothing but `cargo`, `git` and `gh` stands
/// there. (`il_cli guard` lines are parsed by `crates/il_cli/tests/guide.rs`.)
#[test]
fn the_guides_engine_commands_exist() {
    let root = docs_dir().join("..");
    let guide = read(&docs_dir().join(GUIDE));
    let lines = il_cli::guide::command_lines(&guide).expect("the guide scans");
    let mut faults = Vec::new();
    let mut seen = 0;
    for line in lines
        .iter()
        .filter(|l| l.fence.as_deref() == Some("sh engine"))
    {
        seen += 1;
        let program = line.text.split_whitespace().next().unwrap_or_default();
        match program {
            "cargo" => {
                if let Some(fault) = command_fault(&root, &line.text) {
                    faults.push(format!("line {}: `{}`: {fault}", line.at, line.text));
                }
            }
            "git" | "gh" => {}
            other => faults.push(format!(
                "line {}: `{}`: `{other}` is no program the guide may name",
                line.at, line.text
            )),
        }
    }
    assert!(
        faults.is_empty(),
        "docs/{GUIDE}:\n  {}",
        faults.join("\n  ")
    );
    assert!(seen >= 8, "only {seen} lines in `sh engine` blocks");
}

/// `§5c` in the guide is a section of docs/08, the document it points into
/// for every tool; so is each entry of its command table's last column.
#[test]
fn the_guide_cites_sections_of_how_to_run_that_exist() {
    let guide = read(&docs_dir().join(GUIDE));
    let how_to_run = read(&docs_dir().join("08-how-to-run.md"));
    let there: Vec<String> = how_to_run
        .lines()
        .filter(|l| l.starts_with('#'))
        .filter_map(|l| {
            let title = l.trim_start_matches('#').trim_start();
            let number: String = title
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            title[number.len()..].starts_with('.').then_some(number)
        })
        .collect();
    assert!(there.iter().any(|n| n == "5m"), "{there:?}");
    let mut cited = Vec::new();
    for (i, line) in guide.lines().enumerate() {
        // Sections of docs/08 are the ones cited with a letter, or on a
        // line that names the document.
        for (at, _) in line.match_indices('§') {
            let number: String = line[at + '§'.len_utf8()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            let lettered = number.chars().any(|c| c.is_ascii_lowercase());
            if lettered {
                cited.push((i + 1, number));
            }
        }
        // The command table: `| … | … | 5, 5f |`.
        if line.starts_with("| `il_cli ") {
            let last = line
                .trim_end()
                .trim_end_matches('|')
                .rsplit('|')
                .next()
                .unwrap_or_default();
            for number in last.split(',') {
                cited.push((i + 1, number.trim().to_string()));
            }
        }
    }
    let missing: Vec<String> = cited
        .iter()
        .filter(|(_, n)| !there.contains(n))
        .map(|(line, n)| format!("line {line}: §{n}"))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/{GUIDE} cites sections docs/08 does not have: {missing:?}"
    );
    assert!(cited.len() >= 20, "only {} citations", cited.len());
}

/// The recurring jobs the kit has a skill for (Agent Interface Spec §11):
/// four of the game's, and since T5-074 the campaign's. Each has the guide
/// it points into; the limit keeps each under a page.
const SKILLS: [(&str, &str); 5] = [
    ("new-game", GUIDE),
    ("playtest", GUIDE),
    ("make-assets", GUIDE),
    ("engine-change", GUIDE),
    ("campaign", CAMPAIGN_GUIDE),
];
const SKILL_WORDS: usize = 350;

/// The document a `§` on this line belongs to: the last one named before
/// it, the skill's own guide when none is (`the guide's §3`).
fn cited_document(before: &str, guide: &'static str) -> &'static str {
    let mut best = (0, guide);
    for (name, file) in [
        ("guide", guide),
        ("docs/11", GUIDE),
        ("docs/12", CAMPAIGN_GUIDE),
        ("docs/08", "08-how-to-run.md"),
        ("docs/10", "10-agent-interface-spec.md"),
        ("docs/04-tdd.md", "04-tdd.md"),
        ("docs/03-simulation-spec.md", "03-simulation-spec.md"),
    ] {
        if let Some(at) = before.rfind(name)
            && at >= best.0
        {
            best = (at, file);
        }
    }
    best.1
}

#[test]
fn each_skill_is_a_short_pointer_into_the_guide() {
    let root = docs_dir().join("..");
    let lines_of = |guide: &str| -> Vec<String> {
        il_cli::guide::command_lines(&read(&docs_dir().join(guide)))
            .expect("the guide scans")
            .into_iter()
            .map(|l| l.text)
            .collect()
    };
    // The kit is these five and nothing else.
    let mut there: Vec<String> = std::fs::read_dir(root.join(".claude/skills"))
        .expect(".claude/skills exists")
        .map(|e| {
            e.expect("readable entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    there.sort();
    let mut wanted: Vec<String> = SKILLS.iter().map(|(s, _)| (*s).to_string()).collect();
    wanted.sort();
    assert_eq!(there, wanted, ".claude/skills/");

    let mut faults = Vec::new();
    for (name, guide) in SKILLS {
        let guide_lines = lines_of(guide);
        let rel = format!(".claude/skills/{name}/SKILL.md");
        let text = read(&root.join(&rel));
        let mut fault = |what: String| faults.push(format!("{rel}: {what}"));
        // The front matter Claude Code reads: a name and a description.
        let mut parts = text.splitn(3, "---");
        let (before, front, body) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        if !before.trim().is_empty() || body.is_empty() {
            fault("no front matter between two `---` lines".to_string());
            continue;
        }
        let field = |key: &str| {
            front
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .map(str::trim)
                .unwrap_or_default()
        };
        if field("name:") != name {
            fault(format!("its name is `{}`", field("name:")));
        }
        let description = field("description:");
        if description.len() < 40 || description.len() > 1024 {
            fault(format!(
                "its description is {} characters; it says when to use the skill, in at most 1,024",
                description.len()
            ));
        }
        let words = il_cli::guide::words(body);
        if words >= SKILL_WORDS {
            fault(format!(
                "{words} words; a skill is under a page ({SKILL_WORDS})"
            ));
        }
        if !body.contains(&format!("docs/{guide}")) {
            fault(format!("does not point at docs/{guide}"));
        }
        // Every section it cites exists in the document it names.
        for (i, line) in body.lines().enumerate() {
            for (at, _) in line.match_indices('§') {
                let number: String = line[at + '§'.len_utf8()..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
                    .collect();
                let number = number.trim_end_matches('.').to_string();
                let file = cited_document(&line[..at], guide);
                let cited = read(&docs_dir().join(file));
                let has = cited.lines().filter(|l| l.starts_with('#')).any(|l| {
                    let title = l.trim_start_matches('#').trim_start();
                    title
                        .strip_prefix(number.as_str())
                        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with(' '))
                });
                if !has {
                    fault(format!("line {}: docs/{file} has no §{number}", i + 1));
                }
            }
        }
        // It shows no command the guide does not show.
        match il_cli::guide::command_lines(body) {
            Ok(lines) => {
                if lines.is_empty() {
                    fault("shows no command line".to_string());
                }
                for line in lines {
                    if !guide_lines.contains(&line.text) {
                        fault(format!(
                            "`{}` is no line of docs/{guide}: a skill states nothing its guide does not",
                            line.text
                        ));
                    }
                }
            }
            Err(e) => fault(e),
        }
    }
    assert!(faults.is_empty(), "the kit:\n  {}", faults.join("\n  "));
}

/// The proof's brief (T4-070): one page, and every item Agent Interface
/// Spec §12 lists is in it.
const BRIEF_WORDS: usize = 600;

#[test]
fn the_brief_is_one_page_and_names_what_a_brief_names() {
    let brief = read(&docs_dir().join("briefs/canaan.md"));
    let words = il_cli::guide::words(&brief);
    assert!(
        words <= BRIEF_WORDS,
        "docs/briefs/canaan.md is {words} words; a brief is one page ({BRIEF_WORDS})"
    );
    assert!(words > 250, "docs/briefs/canaan.md is only {words} words");
    let lower = brief.to_lowercase();
    let missing: Vec<&str> = [
        // The setting.
        "joshua",
        "canaan",
        "bronze age",
        // The two factions.
        "israel",
        "factions",
        // The unit types, among them these three.
        "tribal spearmen",
        "slingers",
        "chariots",
        // The map.
        "waters of merom",
        "marsh",
        "stream",
        "ridge",
        // The outcome bands, the captures, the one mechanic.
        "outcome band",
        "50 seeds",
        "captures",
        "shofar",
        "`fear`",
        // Where it is built and what holds it.
        "games/canaan",
        "canaan.accept.json5",
    ]
    .into_iter()
    .filter(|item| !lower.contains(item))
    .collect();
    assert!(
        missing.is_empty(),
        "docs/briefs/canaan.md does not name: {missing:?}"
    );
    // Four to six unit types beside the generals: the bullet list of them.
    let units = brief.lines().filter(|l| l.starts_with("- **")).count();
    assert!((6..=8).contains(&units), "{units} unit bullets");
    // The outcomes are a numbered list; the brief asks for at least four.
    let bands = brief
        .lines()
        .filter(|l| {
            l.split_once(". ")
                .is_some_and(|(n, _)| n.parse::<u8>().is_ok())
        })
        .count();
    assert!(bands >= 4, "{bands} numbered outcomes");
}

/// The campaign's brief (T5-075): one page too, and it names what the
/// owner decided the campaign proof asks for (2026-12-19): the two powers
/// and the cities, the start at Gilgal, the holy place as the one engine
/// change, the story's shape as campaign bands over 20 seeds.
#[test]
fn the_campaign_brief_is_one_page_and_names_what_was_decided() {
    let brief = read(&docs_dir().join("briefs/canaan-campaign.md"));
    let words = il_cli::guide::words(&brief);
    assert!(
        words <= BRIEF_WORDS,
        "docs/briefs/canaan-campaign.md is {words} words; a brief is one page ({BRIEF_WORDS})"
    );
    assert!(
        words > 250,
        "docs/briefs/canaan-campaign.md is only {words} words"
    );
    let lower = brief.to_lowercase();
    let missing: Vec<&str> = [
        // The setting and where the work goes.
        "joshua",
        "games/canaan",
        "game/canaan-campaign",
        "t5-072",
        "docs/12-campaign-guide.md",
        "canaan-campaign.accept.json5",
        // The land.
        "campaign map",
        "twelve to sixteen provinces",
        "four terrains",
        "battle map",
        "seasons",
        // The powers and their start.
        "israel",
        "gilgal alone",
        "hazor's league",
        "the cities of the land",
        "six technologies",
        "three levels",
        // The one engine change.
        "holy place",
        "`battle_morale`",
        "tabernacle",
        "whoever holds",
        "engine test",
        // What must hold, hear and show.
        "campaign bands",
        "20 seeds",
        "six states",
        "four campaign captures",
        "from the menu",
    ]
    .into_iter()
    .filter(|item| !lower.contains(item))
    .collect();
    assert!(
        missing.is_empty(),
        "docs/briefs/canaan-campaign.md does not name: {missing:?}"
    );
    // The five statements of the story's shape, a numbered list.
    let bands = brief
        .lines()
        .filter(|l| {
            l.split_once(". ")
                .is_some_and(|(n, _)| n.parse::<u8>().is_ok())
        })
        .count();
    assert_eq!(bands, 5, "numbered statements");
    // The sentence the proof is started with names this page.
    assert!(docs_dir().join("briefs/canaan-campaign.md").is_file());
}

/// The guide's finish line asks for a green CI run on the pushed branch and
/// says the push starts it. An unattended run can start CI no other way: it
/// may open no pull request and start no workflow but the nightly. So the
/// branches it may push are branches whose push starts CI (the first proof
/// run, 2026-12-10, found `ci.yml` started on `main` alone).
#[test]
fn a_push_of_a_games_branch_starts_ci() {
    let root = il_tests::workspace_root();
    let guide = read(&docs_dir().join(GUIDE));
    assert!(
        guide.contains("The push starts CI"),
        "docs/{GUIDE} no longer says what starts CI; this test holds that sentence true"
    );

    // A checkout on Windows may have turned the line ends.
    let ci = read(&root.join(".github/workflows/ci.yml")).replace("\r\n", "\n");
    let on = ci
        .split("\non:\n")
        .nth(1)
        .expect("ci.yml has an `on:` block");
    let on = on.split("\n\n").next().expect("the block has an end");
    let push = on
        .split("  push:\n")
        .nth(1)
        .expect("ci.yml starts on a push");
    let branches = push
        .lines()
        .next()
        .expect("the push names its branches")
        .trim();
    assert!(
        branches.starts_with("branches:") && branches.contains("\"game/**\""),
        "ci.yml's push trigger is `{branches}`: a push to `game/**` must start CI"
    );

    let settings = read(&root.join(".claude/unattended.settings.json"));
    let pushes: Vec<&str> = settings
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("(git push ") && !l.contains("--force") && !l.contains("main"))
        .collect();
    assert!(!pushes.is_empty(), "the unattended list allows no push");
    for line in pushes {
        assert!(
            line.contains(" origin game/*)"),
            "the unattended list allows `{line}`: a push it allows must be of a branch whose push starts CI"
        );
    }
}
