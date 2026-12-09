//! SAD §5.2 hard dependency rules, enforced by parsing every crate manifest.
//! The rules and their tables live in `il_cli::deprules` since T4-051, so
//! that `il_cli guard` checks them without building anything; each test
//! here holds one rule, as before.
//!
//! - Simulation crates (`il_core`, `il_data`, `il_ai`, `il_sim_battle`,
//!   `il_sim_campaign`) must not depend on rendering, windowing, UI, audio,
//!   OS-seeded randomness, or on any non-sim engine crate.
//! - No `il_*` crate may depend on `game_rules` (REQ-VIS-020).
//! - Presentation crates (`il_render`, `il_ui`, `il_audio`) read the sim
//!   through `il_core`, `il_data`, `il_sim_battle` only; the renderer never
//!   sees the window library, the UI never sees the GPU library, and the
//!   audio crate sees neither (T2-100). `il_editor` (T3-003) may also
//!   depend on `il_render` and `il_ui`, never on `il_app`.
//! - A game's rules crate (`game/rules`, `games/<id>/rules`) runs inside the
//!   simulation: of the workspace it may depend on the sim crates only, and
//!   it obeys their bans on GPU, window, UI, audio and `rand` (T4-001).
//! - No scripting language is embedded (SAD ADR-018): no manifest names the
//!   crates of the retired design (T4-005).
//! - The asset pipeline (`il_assets`, T4-033) works on the CPU: of the
//!   workspace it may depend on `il_core` and `il_data` only, and it never
//!   pulls in the GPU, the window, the UI, audio playback or `rand`.

use std::path::{Path, PathBuf};

use il_cli::deprules::{
    Rule, SIM_CRATES, crate_manifests, dependency_names, every_manifest_path, game_rules_manifests,
    game_rules_violations, tool_violations, violations,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests/ lives directly under the workspace root")
        .to_path_buf()
}

/// The edges of the workspace that break `rule`, one line each.
fn broken(rule: Rule) -> Vec<String> {
    violations(&workspace_root())
        .expect("the manifests read")
        .into_iter()
        .filter(|v| v.rule == rule)
        .map(|v| v.message)
        .collect()
}

/// T4-030: a dependency under a `[target.<cfg>]` table counts. The audio
/// crate's device library is the case in the tree.
#[test]
fn target_specific_dependencies_are_seen() {
    let table: toml::Table = r#"
        [dependencies]
        a = "1"
        [target.'cfg(windows)'.dependencies]
        b = { version = "1", package = "real_b" }
        [target.'cfg(unix)'.dev-dependencies]
        c = "1"
    "#
    .parse()
    .expect("the sample parses");
    // Target tables come in the order of their keys: `cfg(unix)` first.
    assert_eq!(dependency_names(&table), ["a", "c", "real_b"]);
    let (_, _, audio) = crate_manifests(&workspace_root())
        .expect("the manifests read")
        .into_iter()
        .find(|(name, _, _)| name == "il_audio")
        .expect("il_audio has a manifest");
    assert!(
        dependency_names(&audio).iter().any(|d| d == "kira"),
        "il_audio's Windows-only kira is seen by the rules"
    );
    assert!(
        audio["dependencies"]
            .as_table()
            .is_some_and(|d| !d.contains_key("kira")),
        "kira is named for Windows only, so the app builds on Linux without ALSA"
    );
}

#[test]
fn sim_crates_do_not_depend_on_forbidden_crates() {
    let found = broken(Rule::Sim);
    assert!(
        found.is_empty(),
        "SAD §5.2 dependency rule violations:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn no_engine_crate_depends_on_game_rules() {
    let found = broken(Rule::EngineOnGame);
    assert!(
        found.is_empty(),
        "REQ-VIS-020: engine crates depending on game_rules: {found:?}"
    );
}

#[test]
fn presentation_crates_only_read_the_sim() {
    let found = broken(Rule::Presentation);
    assert!(
        found.is_empty(),
        "SAD §5.2 presentation rule violations:\n  {}",
        found.join("\n  ")
    );
}

/// T4-033: the asset pipeline is a library the headless tools call. It
/// reads content through `il_data` and nothing else of the workspace, and
/// draws and plays nothing. T4-043: so are the map editor's core and
/// `il_cli` itself, which is thereby free of `wgpu`, `winit` and `egui`.
#[test]
fn tool_crates_stay_on_the_cpu() {
    let found = broken(Rule::Tools);
    assert!(
        found.is_empty(),
        "SAD §5.2 tool crate violations:\n  {}",
        found.join("\n  ")
    );
    // The rule bites on the edges it names.
    let breaks = |text: &str| {
        let deps = dependency_names(&text.parse::<toml::Table>().expect("parses"));
        !tool_violations("il_assets", &["il_core", "il_data"], &[], &deps).is_empty()
    };
    assert!(!breaks("[dependencies]\nil_data = \"1\"\npng = \"1\""));
    assert!(breaks("[dependencies]\nil_audio = \"1\""));
    assert!(breaks("[dependencies]\nil_render = \"1\""));
    assert!(breaks("[dev-dependencies]\nwgpu = \"1\""));
    assert!(breaks("[target.'cfg(windows)'.dependencies]\nkira = \"1\""));
}

#[test]
fn every_sim_crate_manifest_is_present() {
    let found = broken(Rule::Missing);
    assert!(found.is_empty(), "{found:?}");
    let names: Vec<String> = crate_manifests(&workspace_root())
        .expect("the manifests read")
        .into_iter()
        .map(|(n, _, _)| n)
        .collect();
    for sim in SIM_CRATES {
        assert!(names.iter().any(|n| n == sim), "missing crate {sim}");
    }
}

/// T4-001 (SAD §5.2, REQ-MOD-012): game Rust sits behind engine traits and
/// runs inside the simulation, so a rules crate depends on sim crates and on
/// nothing presentation-side. The flagship's crate is checked today and any
/// `games/<id>/rules` from the moment its folder exists.
#[test]
fn game_rules_crates_depend_only_on_sim_crates() {
    let root = workspace_root();
    let manifests = game_rules_manifests(&root).expect("the manifests read");
    assert!(
        manifests
            .iter()
            .any(|(path, _)| path.ends_with("game/rules/Cargo.toml")),
        "the flagship's rules crate is missing"
    );
    let found = broken(Rule::GameRules);
    assert!(
        found.is_empty(),
        "SAD §5.2 game rules crate violations:\n  {}",
        found.join("\n  ")
    );

    // The rule bites: sim crates pass, everything presentation-side fails.
    let deps = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert!(game_rules_violations("x", &deps(&["il_core", "il_sim_campaign", "serde"])).is_empty());
    for bad in ["il_render", "il_cli", "il_app", "il_save", "egui", "rand"] {
        assert_eq!(game_rules_violations("x", &deps(&[bad])).len(), 1, "{bad}");
    }
}

/// T4-005 (SAD ADR-018, PRD v0.3): no scripting language is embedded. The
/// crate the retired design named was never built; it is not tolerated as
/// "arrives later" any more but forbidden: no manifest names `il_script` or
/// `mlua`, in any table, and no such crate folder exists.
#[test]
fn no_manifest_names_the_retired_scripting_crates() {
    let paths = every_manifest_path(&workspace_root());
    assert!(paths.len() > 10, "found only {} manifests", paths.len());
    let found = broken(Rule::Scripting);
    assert!(
        found.is_empty(),
        "manifests naming a retired scripting crate:\n  {}",
        found.join("\n  ")
    );
}
