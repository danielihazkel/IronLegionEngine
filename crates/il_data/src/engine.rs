//! The engine's own layer (T5-055): what every game inherits and names only
//! to change. Two files under `crates/il_data/engine/`, compiled in so that
//! a shipped engine carries them: the interface's strings
//! (`locale/en.json5`, the `il` block) and the default key bindings
//! (`input/bindings.json5`). The loader reads them before a game's own
//! files; a game's `il.*` key or its entry for an action replaces the
//! engine's. Nothing here enters the content hash, which covers what a
//! battle or a campaign is computed from.

use std::path::Path;

use crate::diagnostic::Diagnostics;
use crate::json5::{FileId, parse_json5};
use crate::rules::InputBindings;

/// The engine's interface strings in English, the fallback language.
pub const LOCALE_EN: &str = include_str!("../engine/locale/en.json5");

/// The engine's default key bindings.
pub const BINDINGS: &str = include_str!("../engine/input/bindings.json5");

/// The name diagnostics and tools give the strings' file.
pub const LOCALE_FILE: &str = "engine/locale/en.json5";

/// The engine's strings as `(key, text)` pairs in file order, every key
/// under `il.`. Empty only if the compiled-in file were broken, which
/// `engine::tests` rules out.
pub fn strings() -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if let Ok(value) = parse_json5(LOCALE_EN, FileId(0)) {
        let mut diags = Diagnostics::default();
        crate::locale::flatten(&value, "", &mut pairs, Path::new(LOCALE_FILE), &mut diags);
    }
    pairs
}

/// The engine's default bindings. Empty only if the compiled-in file were
/// broken, which `engine::tests` rules out.
pub fn bindings() -> InputBindings {
    parse_json5(BINDINGS, FileId(0))
        .ok()
        .and_then(|value| serde_json::from_value(value.to_json()).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::KindTag;

    #[test]
    fn the_engines_strings_parse_and_are_all_its_own() {
        let value = parse_json5(LOCALE_EN, FileId(0)).expect("the file parses");
        let mut pairs = Vec::new();
        let mut diags = Diagnostics::default();
        crate::locale::flatten(&value, "", &mut pairs, Path::new(LOCALE_FILE), &mut diags);
        assert!(diags.is_empty(), "{diags:?}");
        assert!(pairs.len() > 250, "{} strings", pairs.len());
        assert_eq!(pairs, strings());
        for (key, text) in &pairs {
            assert!(key.starts_with("il."), "{key}");
            assert!(!text.is_empty(), "{key}");
        }
        assert!(pairs.iter().any(|(k, _)| k == "il.app.title"));
    }

    #[test]
    fn the_engines_bindings_are_valid_by_the_schema_a_games_are_held_to() {
        let value = parse_json5(BINDINGS, FileId(0)).expect("the file parses");
        let mut diags = Diagnostics::default();
        assert!(crate::validate::validate_value(
            KindTag::InputBindings,
            &value,
            Path::new("engine/input/bindings.json5"),
            &mut diags,
        ));
        assert!(diags.is_empty(), "{diags:?}");
        let parsed = bindings();
        assert!(parsed.bindings.len() > 20, "{}", parsed.bindings.len());
        // One entry an action: a game's entry replaces it by coming later.
        let mut names: Vec<&str> = parsed.bindings.iter().map(|b| b.action.as_str()).collect();
        names.sort_unstable();
        let all = names.len();
        names.dedup();
        assert_eq!(names.len(), all);
    }
}
