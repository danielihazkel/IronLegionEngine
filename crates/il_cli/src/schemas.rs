//! `il_cli schema` (T4-011, Agent Interface Spec §5.4, REQ-AGT-001): the
//! JSON Schemas of `docs/schemas/`, printed by the binary that enforces
//! them. The content kinds' schemas are the ones `il_data` validates with;
//! the rest (scenario files, this CLI's output, the play protocol, the
//! application's reports) are embedded here. A test compares the list with
//! the folder, so a schema added to the folder is printed by the engine.

use std::io::Write;

use il_data::schema::KindTag;
use serde_json::{Value, json};

use crate::output::bad_argument;

macro_rules! embedded {
    ($($file:literal),* $(,)?) => {
        [$(($file, include_str!(concat!("../../../docs/schemas/", $file)))),*]
    };
}

/// The schemas that describe no content kind, by file name.
const OTHER: [(&str, &str); 25] = embedded![
    "accept-report.schema.json",
    "accept.schema.json",
    "app-script.schema.json",
    "audio-log.schema.json",
    "campaign-bands.schema.json",
    "campaign-map-plot.schema.json",
    "campaign-map-script.schema.json",
    "campaign-observation.schema.json",
    "campaign-perf-report.schema.json",
    "capture.schema.json",
    "cli-output.schema.json",
    "contact-sheet.schema.json",
    "load-report.schema.json",
    "map-plot.schema.json",
    "map-script.schema.json",
    "music-recipe.schema.json",
    "observation.schema.json",
    "perf-report.schema.json",
    "play.schema.json",
    "plot.schema.json",
    "scenario.schema.json",
    "shots.schema.json",
    "sound-recipe.schema.json",
    "sprite-recipe.schema.json",
    "widget-tree.schema.json",
];

/// The name a schema is asked for by: its file name without
/// `.schema.json` (`unit-type`).
pub fn name_of(file: &str) -> &str {
    file.strip_suffix(".schema.json").unwrap_or(file)
}

/// Every schema as `(file name, text)`, sorted by file name.
pub fn all() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&str, &str)> = KindTag::ALL
        .iter()
        .map(|k| (k.schema_file(), k.schema_text()))
        .chain(OTHER)
        .collect();
    out.sort_unstable_by_key(|(file, _)| *file);
    out
}

/// The text of the schema with this file name (`accept.schema.json`).
pub fn text(file: &str) -> Option<&'static str> {
    all().into_iter().find(|(f, _)| *f == file).map(|(_, t)| t)
}

/// The schema asked for: by its name (`unit-type`), its file name
/// (`unit-type.schema.json`), or the name `describe kinds` gives the kind
/// it describes (`units`, `rules/combat`).
fn find(name: &str) -> Option<(&'static str, &'static str)> {
    let by_kind = KindTag::ALL
        .into_iter()
        .find(|k| crate::describe::kind_name(*k) == name)
        .map(KindTag::schema_file);
    all()
        .into_iter()
        .find(|(file, _)| *file == name || name_of(file) == name || by_kind == Some(*file))
}

/// Prints one schema as its file is written, or with `list` one name per
/// line with the schema's title, and returns the envelope's `data`.
pub fn schema(name: Option<&str>, list: bool, out: &mut dyn Write) -> anyhow::Result<Value> {
    if list {
        let mut rows = Vec::new();
        for (file, text) in all() {
            let parsed: Value = serde_json::from_str(text)?;
            let title = parsed.get("title").and_then(Value::as_str).unwrap_or("");
            writeln!(out, "{:<22} {title}", name_of(file))?;
            rows.push(json!({
                "name": name_of(file),
                "file": format!("docs/schemas/{file}"),
                "title": title,
            }));
        }
        return Ok(json!({ "schemas": rows }));
    }
    let Some(name) = name else {
        return Err(bad_argument(
            "schema takes a name, or --list for every schema",
        ));
    };
    let Some((file, text)) = find(name) else {
        let names: Vec<&str> = all().iter().map(|(file, _)| name_of(file)).collect();
        let nearest = il_data::text::nearest(name, names.iter().copied())
            .map_or(String::new(), |n| format!("; did you mean {n}?"));
        return Err(bad_argument(format!(
            "no schema {name:?}{nearest} (`il_cli schema --list` names them)"
        )));
    };
    out.write_all(text.as_bytes())?;
    if !text.ends_with('\n') {
        writeln!(out)?;
    }
    let parsed: Value = serde_json::from_str(text)?;
    Ok(json!({
        "name": name_of(file),
        "file": format!("docs/schemas/{file}"),
        "schema": parsed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schema_is_found_by_name_file_and_kind() {
        let by_name = find("unit-type").unwrap();
        assert_eq!(by_name.0, "unit-type.schema.json");
        assert_eq!(find("unit-type.schema.json").unwrap().0, by_name.0);
        assert_eq!(find("units").unwrap().0, by_name.0);
        assert_eq!(find("rules/combat").unwrap().0, "rules-combat.schema.json");
        assert_eq!(find("scenario").unwrap().0, "scenario.schema.json");
        assert!(find("unit").is_none());
    }

    #[test]
    fn the_list_is_sorted_and_without_repeats() {
        let files: Vec<&str> = all().iter().map(|(file, _)| *file).collect();
        let mut sorted = files.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(files, sorted);
        assert_eq!(files.len(), KindTag::ALL.len() + OTHER.len());
    }
}
