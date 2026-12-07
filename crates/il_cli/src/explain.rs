//! `il_cli explain <code>` and `il_cli explain --list` (T4-010, Agent
//! Interface Spec §5.1): the paragraph and the fix hint behind a diagnostic
//! code, from the tables of `il_data`, `il_sim_battle` and this crate.

use std::io::Write;

use il_data::codes::CodeInfo;

use crate::codes;
use crate::output::stopped;

/// Prints one code's entry, or with `list` one `code  title` line per code
/// sorted by code, and returns the entries printed.
pub fn explain(
    code: Option<&str>,
    list: bool,
    out: &mut dyn Write,
) -> anyhow::Result<Vec<CodeInfo>> {
    if list {
        let all = codes::all();
        for info in &all {
            writeln!(out, "{:<36} {}", info.code.as_str(), info.title)?;
        }
        return Ok(all);
    }
    let Some(code) = code else {
        return Err(stopped(
            codes::USAGE,
            "explain takes a code, or --list for every code",
        ));
    };
    let Some(info) = codes::lookup(code) else {
        let all = codes::all();
        let nearest = il_data::text::nearest(code, all.iter().map(|i| i.code.as_str()))
            .map_or(String::new(), |n| format!("; did you mean {n}?"));
        return Err(stopped(
            codes::UNKNOWN_CODE,
            format!("no diagnostic code {code:?}{nearest}"),
        ));
    };
    writeln!(out, "{}: {}", info.code, info.title)?;
    writeln!(out)?;
    writeln!(out, "{}", info.explain)?;
    writeln!(out)?;
    writeln!(out, "Fix: {}", info.hint)?;
    Ok(vec![info])
}

/// The entries as the envelope's `data` (`$defs/explain` of the schema).
pub fn data(entries: &[CodeInfo]) -> serde_json::Value {
    let codes: Vec<serde_json::Value> = entries
        .iter()
        .map(|info| {
            serde_json::json!({
                "code": info.code.as_str(),
                "title": info.title,
                "explain": info.explain,
                "hint": info.hint,
            })
        })
        .collect();
    serde_json::json!({ "codes": codes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::{CliError, ExitClass};

    #[test]
    fn one_code_prints_its_title_paragraph_and_fix() {
        let mut out = Vec::new();
        let entries = explain(Some("content.unknown_reference"), false, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(
            text.starts_with(
                "content.unknown_reference: A content id that no loaded mod defines\n\n"
            )
        );
        assert!(text.contains("\n\nFix: "));
        assert_eq!(entries.len(), 1);
        assert_eq!(
            data(&entries)["codes"][0]["code"],
            "content.unknown_reference"
        );
    }

    #[test]
    fn the_list_holds_every_table_sorted() {
        let mut out = Vec::new();
        let entries = explain(None, true, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().count(), entries.len());
        for area in [
            "schema.", "content.", "merge.", "mod.", "locale.", "map.", "setup.", "command.",
            "check.", "cli.",
        ] {
            assert!(text.lines().any(|l| l.starts_with(area)), "{area}");
        }
        let mut sorted: Vec<&str> = text.lines().collect();
        sorted.sort_unstable();
        assert_eq!(sorted, text.lines().collect::<Vec<_>>());
    }

    #[test]
    fn an_unknown_code_stops_with_a_suggestion() {
        let err = explain(Some("content.unknown_refrence"), false, &mut Vec::new()).unwrap_err();
        let e = err.downcast_ref::<CliError>().unwrap();
        assert_eq!((e.class, e.code), (ExitClass::Stopped, codes::UNKNOWN_CODE));
        assert!(
            e.message
                .contains("did you mean content.unknown_reference?"),
            "{}",
            e.message
        );
    }
}
