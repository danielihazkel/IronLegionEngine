//! REQ-LOC-001: every engine UI string comes from the locale. The check is
//! mechanical: each `"il.<key>"` literal in the UI and app sources must exist
//! in the flagship English locale, and no panel may call egui with a bare
//! English label.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests/ lives directly under the workspace root")
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every `"il.<a>.<b>"` literal in the given source trees.
fn engine_keys_in(dirs: &[&str]) -> BTreeSet<String> {
    let root = workspace_root();
    let mut files = Vec::new();
    for d in dirs {
        rust_files(&root.join(d), &mut files);
    }
    let mut keys = BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (i, _) in text.match_indices("\"il.") {
            let rest = &text[i + 1..];
            let end = rest.find('"').unwrap();
            let key = &rest[..end];
            if key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'.' || b == b'_')
                && key.split('.').count() >= 2
            {
                keys.insert(key.to_owned());
            }
        }
    }
    keys
}

#[test]
fn every_engine_key_used_by_the_ui_is_among_the_engines_strings() {
    let regs =
        il_data::load_roots(&[workspace_root().join("game")]).unwrap_or_else(|d| panic!("{d}"));
    let keys = engine_keys_in(&[
        "crates/il_ui/src",
        "crates/il_editor/src",
        "crates/il_app/src",
    ]);
    assert!(
        keys.len() >= 20,
        "expected the UI to reference engine keys, found {keys:?}"
    );
    let missing: Vec<&String> = keys.iter().filter(|k| !regs.locale.has(k)).collect();
    assert!(
        missing.is_empty(),
        "keys used by the UI but absent from crates/il_data/engine/locale/en.json5: {missing:?}"
    );
    // A lookup of every key returns text, not the key itself.
    for key in &keys {
        assert_ne!(
            regs.locale.get(key),
            key.as_str(),
            "{key} resolves to itself"
        );
    }
}

/// T4-050: the data half of the string check, as `il_cli accept` runs it on
/// any game. Every locale key the flagship's content names (a field ending
/// in `_key`) and every key of the engine's own UI has a string.
#[test]
fn every_key_the_flagship_names_has_a_string() {
    let roots = [workspace_root().join("game")];
    let regs = il_data::load_roots(&roots).unwrap_or_else(|d| panic!("{d}"));
    let set = il_data::discover_set(&roots).unwrap_or_else(|d| panic!("{d}"));
    let (content, engine) = il_cli::checks::string_count(&set).unwrap();
    assert!(
        content >= 30 && engine >= 200,
        "{content} and {engine} keys"
    );
    let missing = il_cli::checks::missing_strings(&regs, &set).unwrap();
    assert!(
        missing.is_empty(),
        "keys with no string in game/locale/en.json5: {missing:?}"
    );
    // The engine's keys are the engine's own strings (T5-055), which hold
    // every key the UI's sources use (the test above).
    let ui = engine_keys_in(&[
        "crates/il_ui/src",
        "crates/il_editor/src",
        "crates/il_app/src",
    ]);
    let known = il_cli::checks::engine_keys();
    let unknown: Vec<&String> = ui.iter().filter(|k| !known.contains(*k)).collect();
    assert!(unknown.is_empty(), "{unknown:?}");
}

/// A string literal's text, read from just past its opening quote.
fn literal(rest: &str) -> &str {
    &rest[..rest.find('"').unwrap_or(rest.len())]
}

/// The literal labels in a source text that are words: the text given to a
/// wrapper beside no key (`None, "…"`), a window's title beside its key
/// (`Some(("il.…", "…"))`), and the calls the panels made before the
/// wrappers. Symbols such as "+" and "×" are not words.
fn bare_labels(src: &str) -> Vec<String> {
    let src = src.split("#[cfg(test)]").next().unwrap_or(src);
    // A `\u{…}` escape is a symbol, whatever letters spell it.
    let wordy = |text: &str| {
        let mut rest = text;
        let mut plain = String::new();
        while let Some(i) = rest.find("\\u{") {
            plain.push_str(&rest[..i]);
            rest = rest[i..].split_once('}').map_or("", |(_, after)| after);
        }
        plain.push_str(rest);
        plain.bytes().any(|b| b.is_ascii_alphabetic())
    };
    let mut found = Vec::new();
    // A wrapper's text is the argument after its key.
    for (i, _) in src.match_indices("None,") {
        let rest = src[i + "None,".len()..].trim_start();
        if let Some(rest) = rest.strip_prefix('"')
            && wordy(literal(rest))
        {
            found.push(format!("None, \"{}\"", literal(rest)));
        }
    }
    for (i, _) in src.match_indices("Some((\"") {
        let rest = &src[i + "Some((\"".len()..];
        let after = rest[literal(rest).len()..].trim_start_matches('"');
        if let Some(title) = after.trim_start_matches(',').trim_start().strip_prefix('"')
            && wordy(literal(title))
        {
            found.push(format!("a title \"{}\"", literal(title)));
        }
    }
    for call in [
        "ui.label(\"",
        "ui.heading(\"",
        "ui.button(\"",
        "ui.small_button(\"",
        "ui.strong(\"",
        "ui.weak(\"",
        "ui.selectable_label(false, \"",
        "Button::new(\"",
        "Window::new(\"",
        ".selected_text(\"",
    ] {
        for (i, _) in src.match_indices(call) {
            let text = literal(&src[i + call.len()..]);
            // egui ids start with `il_`.
            if wordy(text) && !text.starts_with("il_") {
                found.push(format!("{call}{text}\""));
            }
        }
    }
    found
}

#[test]
fn panels_have_no_bare_english_labels() {
    // A string literal given as a widget's text is the only way a label
    // could bypass the locale. Every source that draws a panel is checked:
    // `il_ui` (the panels grew past panels.rs in T2-090), and since T4-031
    // the editor's panels and the application's own.
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in [
        "crates/il_ui/src",
        "crates/il_editor/src",
        "crates/il_app/src",
    ] {
        rust_files(&root.join(dir), &mut files);
    }
    for file in files {
        let src = std::fs::read_to_string(&file).unwrap();
        let bare = bare_labels(&src);
        assert!(
            bare.is_empty(),
            "bare labels in {}: {bare:?}",
            file.display()
        );
    }
    // The scan finds what it is for.
    assert_eq!(
        bare_labels(
            "widgets::label(ui, \"tools\", None, \"Tools\");\n\
             widgets::small_button(ui, \"faster\", None, \"+\");\n\
             widgets::label(ui, \"times\", None, \"\\u{d7}\");\n\
             widgets::button(ui, \"go\", Some(key), text);\n\
             widgets::window(ctx, \"menu\", Some((\"il.menu.title\", \"Menu\")), style, add);\n\
             widgets::label(\n    ui,\n    \"x\",\n    None,\n    \"Mod folder:\",\n);\n"
        ),
        [
            "None, \"Tools\"",
            "None, \"Mod folder:\"",
            "a title \"Menu\""
        ]
    );
}
