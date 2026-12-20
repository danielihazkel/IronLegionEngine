//! T4-010 (REQ-AGT-002, Agent Interface Spec §5.1): the corpus of broken
//! mods under `tests/mods/broken/`. Each folder is named after a diagnostic
//! code and holds the smallest mod that raises it; its `expect.json5` says at
//! which file and line. Together the folders raise every code of
//! `il_data::codes` that a file on disk can reach, so a code cannot ship
//! without a mod that shows it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use il_data::{Diagnostics, ModSet, discover, pipeline::load_report};

/// Codes no mod folder can raise through the load pipeline, with the reason.
const NOT_FILE_REACHABLE: &[(&str, &str)] = &[
    (
        "campaign.script_invalid",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.script_geometry",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.site_off_land",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.no_land",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.unreached_land",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.script_edge",
        "raised by `il_cli campaign map` on a campaign map script, which the loader never reads (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.overlap",
        "a warning of `il_cli campaign map check`, which the loader does not raise: the simulation reads the graph, not the outlines (crates/il_cli/tests/campaign_map.rs)",
    ),
    (
        "campaign.missing_rules",
        "needs a game without the campaign's rules files, and every folder here loads after the flagship, which has them; tests/tests/campaign_kinds.rs raises it over a copy of games/canaan without them",
    ),
    (
        "schema.unreadable",
        "needs the operating system to refuse a read; the loader's unit tests cover the path",
    ),
    (
        "schema.loader_mismatch",
        "an engine fault by definition: the schema and the Rust type disagree",
    ),
    (
        "mod.unknown_enabled",
        "needs an explicit enabled list; every command enables all mods it finds (load_order.rs tests)",
    ),
    (
        "mod.namespaces_ignored",
        "a manifest that only warns is returned without its warnings by `discover`, so the warning is never printed today",
    ),
    (
        "map.invalid_zones",
        "raised by the map editor's checks on a document, not by the loader (tests/tests/editor.rs)",
    ),
    (
        "map.no_deployment_zone",
        "raised by the map editor's checks on a document, not by the loader (tests/tests/editor.rs)",
    ),
    (
        "map.deployment_far_from_edge",
        "raised by the map editor's checks on a document, not by the loader (tests/tests/editor.rs)",
    ),
    (
        "map.river_without_crossing",
        "raised by the map editor's checks on a document, not by the loader (tests/tests/editor.rs)",
    ),
    (
        "map.high_ground_on_edge",
        "raised by the map editor's checks on a document, not by the loader (crates/il_cli/tests/map.rs)",
    ),
    (
        "map.script_invalid",
        "raised by `il_cli map` on a map script, which the loader never reads (tests/tests/map_script.rs)",
    ),
    (
        "map.script_op",
        "raised by `il_cli map` on a map script, which the loader never reads (tests/tests/map_script.rs)",
    ),
];

/// One diagnostic as the corpus compares it: code, file with forward
/// slashes (empty when the problem is not in a file), line (0 likewise).
type Row = (String, String, u32);

fn rows(diags: &Diagnostics) -> Vec<Row> {
    diags
        .0
        .iter()
        .map(|d| {
            (
                d.code.to_string(),
                d.file.to_string_lossy().replace('\\', "/"),
                d.line,
            )
        })
        .collect()
}

/// Everything loading `roots` reports: manifest diagnostics, or load-order
/// errors, or the load-order warnings and the pipeline's diagnostics.
fn yields(roots: &[PathBuf]) -> Vec<Row> {
    let found = match discover(roots) {
        Ok(found) => found,
        Err(diags) => return rows(&diags),
    };
    let set = match ModSet::all(&found) {
        Ok(set) => set,
        Err(errors) => {
            return errors
                .iter()
                .map(|e| (e.code().to_string(), String::new(), 0))
                .collect();
        }
    };
    let mut out: Vec<Row> = set
        .warnings
        .iter()
        .map(|w| (w.code.to_string(), String::new(), 0))
        .collect();
    out.extend(rows(&load_report(&set).diagnostics));
    out
}

fn corpus() -> Vec<PathBuf> {
    let root = il_tests::workspace_root().join("tests/mods/broken");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs
}

fn name(dir: &Path) -> String {
    dir.file_name().unwrap().to_string_lossy().into_owned()
}

fn expectations(dir: &Path) -> serde_json::Value {
    let path = dir.join("expect.json5");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .to_json()
}

fn produced(dir: &Path) -> Vec<Row> {
    let alone = expectations(dir)["alone"].as_bool().unwrap_or(false);
    let roots = if alone {
        vec![dir.to_path_buf()]
    } else {
        vec![il_tests::game_root(), dir.to_path_buf()]
    };
    yields(&roots)
}

#[test]
fn every_broken_mod_yields_its_code_at_its_file_and_line() {
    let mut failures = Vec::new();
    for dir in corpus() {
        let code = name(&dir);
        let rows = produced(&dir);
        let expect = expectations(&dir);
        let list = expect["expect"].as_array().cloned().unwrap_or_default();
        assert!(!list.is_empty(), "{code}: expect.json5 lists nothing");
        assert!(
            list.iter().any(|e| e["code"] == code.as_str()),
            "{code}: expect.json5 does not name the folder's own code"
        );
        for e in &list {
            let want_code = e["code"].as_str().unwrap();
            let want_file = e["file"].as_str();
            let want_line = e["line"].as_u64();
            let hit = rows.iter().any(|(c, file, line)| {
                c == want_code
                    && want_file.is_none_or(|f| file.ends_with(f))
                    && want_line.is_none_or(|l| u64::from(*line) == l)
            });
            if !hit {
                failures.push(format!("{code}: expected {e}, got {rows:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn the_corpus_reaches_every_data_code_a_file_can_reach() {
    let all: BTreeSet<&str> = il_data::codes::ALL
        .iter()
        .map(|i| i.code.as_str())
        .collect();
    let unreachable: BTreeSet<&str> = NOT_FILE_REACHABLE.iter().map(|(c, _)| *c).collect();
    for (code, reason) in NOT_FILE_REACHABLE {
        assert!(all.contains(code), "{code} is not a code of il_data");
        assert!(!reason.is_empty(), "{code} needs its reason");
    }
    let dirs = corpus();
    let mut raised = BTreeSet::new();
    for dir in &dirs {
        let code = name(dir);
        assert!(
            all.contains(code.as_str()),
            "{code}: no such code in il_data"
        );
        assert!(
            !unreachable.contains(code.as_str()),
            "{code} has a folder and is listed as unreachable"
        );
        assert!(
            produced(dir).iter().any(|(c, _, _)| *c == code),
            "{code}: the folder does not raise its own code"
        );
        raised.insert(code);
    }
    let raised: BTreeSet<&str> = raised.iter().map(String::as_str).collect();
    let wanted: BTreeSet<&str> = all.difference(&unreachable).copied().collect();
    let missing: Vec<&&str> = wanted.difference(&raised).collect();
    assert!(
        missing.is_empty(),
        "codes with neither a folder under tests/mods/broken/ nor a reason in NOT_FILE_REACHABLE: {missing:?}"
    );
}
