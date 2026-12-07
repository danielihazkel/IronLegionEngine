//! SAD §5.2 hard dependency rules, enforced by parsing every crate manifest.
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

use std::path::{Path, PathBuf};

const SIM_CRATES: &[&str] = &[
    "il_core",
    "il_data",
    "il_ai",
    "il_sim_battle",
    "il_sim_campaign",
];

/// Crates a simulation crate may never pull in, directly or as a dev/build dependency.
const FORBIDDEN_IN_SIM: &[&str] = &[
    "wgpu",
    "winit",
    "egui",
    "egui-wgpu",
    "egui-winit",
    "kira",
    "rodio",
    "cpal",
    "rand",
    "glam",
    "game_rules",
    "il_render",
    "il_ui",
    "il_audio",
    "il_app",
    "il_cli",
    "il_save",
    "il_net",
    "il_editor",
];

/// Presentation crates and the workspace crates each may depend on (SAD §5.2).
const PRESENTATION_ALLOWED: &[(&str, &[&str])] = &[
    ("il_render", &["il_core", "il_data", "il_sim_battle"]),
    ("il_ui", &["il_core", "il_data", "il_sim_battle"]),
    ("il_audio", &["il_core", "il_data", "il_sim_battle"]),
    // T3-003 rule, T3-060 crate: the map editor reads the sim for `NavGrid`
    // and `LoadedMap` and draws through il_render and il_ui; never il_app.
    (
        "il_editor",
        &["il_core", "il_data", "il_sim_battle", "il_render", "il_ui"],
    ),
];

/// Presentation crates whose manifest does not exist yet: listed so the
/// rule applies the moment the crate lands, tolerated as missing until the
/// named task creates it (T3-003; `il_editor` arrived with T3-060).
const ARRIVES_LATER: &[(&str, &str)] = &[];

/// External crates a presentation crate must not pull in.
const PRESENTATION_FORBIDDEN: &[(&str, &[&str])] = &[
    ("il_render", &["winit"]),
    ("il_ui", &["wgpu"]),
    ("il_audio", &["wgpu", "winit", "egui"]),
];

/// External crates a game's rules crate may never pull in (the sim crates'
/// own bans; T4-001, Agent Interface Spec §4).
const FORBIDDEN_IN_GAME_RULES: &[&str] = &[
    "wgpu",
    "winit",
    "egui",
    "egui-wgpu",
    "egui-winit",
    "kira",
    "rodio",
    "cpal",
    "rand",
    "glam",
];

const DEP_TABLES: &[&str] = &["dependencies", "dev-dependencies", "build-dependencies"];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests/ lives directly under the workspace root")
        .to_path_buf()
}

fn crate_manifests() -> Vec<(String, toml::Table)> {
    let crates_dir = workspace_root().join("crates");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&crates_dir).expect("crates/ exists") {
        let dir = entry.expect("readable entry").path();
        let manifest = dir.join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&manifest).expect("manifest readable");
        let table: toml::Table = text.parse().expect("manifest parses as TOML");
        let name = table["package"]["name"]
            .as_str()
            .expect("package.name is a string")
            .to_string();
        out.push((name, table));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(
        !out.is_empty(),
        "no crate manifests found under {}",
        crates_dir.display()
    );
    out
}

fn dependency_names(table: &toml::Table) -> Vec<String> {
    let mut names = Vec::new();
    for key in DEP_TABLES {
        if let Some(deps) = table.get(*key).and_then(|v| v.as_table()) {
            for (name, value) in deps {
                // `foo = { package = "bar" }` renames; the real crate is `bar`.
                let real = value
                    .as_table()
                    .and_then(|t| t.get("package"))
                    .and_then(|p| p.as_str())
                    .unwrap_or(name);
                names.push(real.to_string());
            }
        }
    }
    names
}

#[test]
fn sim_crates_do_not_depend_on_forbidden_crates() {
    let mut violations = Vec::new();
    for (name, table) in crate_manifests() {
        if !SIM_CRATES.contains(&name.as_str()) {
            continue;
        }
        for dep in dependency_names(&table) {
            if FORBIDDEN_IN_SIM.contains(&dep.as_str()) {
                violations.push(format!("{name} depends on {dep}"));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "SAD §5.2 dependency rule violations:\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn no_engine_crate_depends_on_game_rules() {
    let mut violations = Vec::new();
    for (name, table) in crate_manifests() {
        if name.starts_with("il_") && dependency_names(&table).iter().any(|d| d == "game_rules") {
            violations.push(name);
        }
    }
    assert!(
        violations.is_empty(),
        "REQ-VIS-020: engine crates depending on game_rules: {violations:?}"
    );
}

#[test]
fn presentation_crates_only_read_the_sim() {
    let manifests = crate_manifests();
    let mut violations = Vec::new();
    for (crate_name, allowed) in PRESENTATION_ALLOWED {
        let Some((_, table)) = manifests.iter().find(|(n, _)| n == crate_name) else {
            if ARRIVES_LATER.iter().any(|(n, _)| n == crate_name) {
                continue;
            }
            panic!("missing crate {crate_name}");
        };
        let deps = dependency_names(table);
        for dep in &deps {
            let workspace_crate = dep.starts_with("il_") || dep == "game_rules";
            if workspace_crate && !allowed.contains(&dep.as_str()) {
                violations.push(format!("{crate_name} depends on {dep}"));
            }
        }
        if let Some((_, forbidden)) = PRESENTATION_FORBIDDEN.iter().find(|(n, _)| n == crate_name) {
            for dep in &deps {
                if forbidden.contains(&dep.as_str()) {
                    violations.push(format!("{crate_name} depends on {dep}"));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "SAD §5.2 presentation rule violations:\n  {}",
        violations.join("\n  ")
    );
}

#[test]
fn every_sim_crate_manifest_is_present() {
    let names: Vec<String> = crate_manifests().into_iter().map(|(n, _)| n).collect();
    for sim in SIM_CRATES {
        assert!(names.iter().any(|n| n == sim), "missing crate {sim}");
    }
}

/// `game/rules/Cargo.toml` and every `games/<id>/rules/Cargo.toml`, as
/// (path from the workspace root, manifest).
fn game_rules_manifests() -> Vec<(String, toml::Table)> {
    let root = workspace_root();
    let mut paths = vec![root.join("game/rules/Cargo.toml")];
    if let Ok(entries) = std::fs::read_dir(root.join("games")) {
        for entry in entries {
            let manifest = entry
                .expect("readable entry")
                .path()
                .join("rules/Cargo.toml");
            if manifest.is_file() {
                paths.push(manifest);
            }
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let table: toml::Table = text.parse().expect("manifest parses as TOML");
            let shown = path
                .strip_prefix(&root)
                .expect("under the workspace root")
                .to_string_lossy()
                .replace('\\', "/");
            (shown, table)
        })
        .collect()
}

/// What a rules crate with these dependencies breaks, one line per edge.
fn game_rules_violations(manifest: &str, deps: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for dep in deps {
        let engine_crate = dep.starts_with("il_");
        if (engine_crate && !SIM_CRATES.contains(&dep.as_str()))
            || FORBIDDEN_IN_GAME_RULES.contains(&dep.as_str())
        {
            out.push(format!("{manifest} depends on {dep}"));
        }
    }
    out
}

/// T4-001 (SAD §5.2, REQ-MOD-012): game Rust sits behind engine traits and
/// runs inside the simulation, so a rules crate depends on sim crates and on
/// nothing presentation-side. The flagship's crate is checked today and any
/// `games/<id>/rules` from the moment its folder exists.
#[test]
fn game_rules_crates_depend_only_on_sim_crates() {
    let manifests = game_rules_manifests();
    assert!(
        manifests
            .iter()
            .any(|(path, _)| path == "game/rules/Cargo.toml"),
        "the flagship's rules crate is missing"
    );
    let mut violations = Vec::new();
    for (path, table) in &manifests {
        violations.extend(game_rules_violations(path, &dependency_names(table)));
    }
    assert!(
        violations.is_empty(),
        "SAD §5.2 game rules crate violations:\n  {}",
        violations.join("\n  ")
    );

    // The rule bites: sim crates pass, everything presentation-side fails.
    let deps = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert!(game_rules_violations("x", &deps(&["il_core", "il_sim_campaign", "serde"])).is_empty());
    for bad in ["il_render", "il_cli", "il_app", "il_save", "egui", "rand"] {
        assert_eq!(game_rules_violations("x", &deps(&[bad])).len(), 1, "{bad}");
    }
}

/// Every `Cargo.toml` of the workspace: the root, each crate, the tests and
/// benches packages, and the game rules crates.
fn every_manifest_path() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut paths = vec![
        root.join("Cargo.toml"),
        root.join("tests/Cargo.toml"),
        root.join("benches/Cargo.toml"),
        root.join("game/rules/Cargo.toml"),
    ];
    for parent in ["crates", "games"] {
        let Ok(entries) = std::fs::read_dir(root.join(parent)) else {
            continue;
        };
        for entry in entries {
            let dir = entry.expect("readable entry").path();
            for manifest in [dir.join("Cargo.toml"), dir.join("rules/Cargo.toml")] {
                if manifest.is_file() {
                    paths.push(manifest);
                }
            }
        }
    }
    paths.sort();
    paths
}

/// T4-005 (SAD ADR-018, PRD v0.3): no scripting language is embedded. The
/// crate the retired design named was never built; it is not tolerated as
/// "arrives later" any more but forbidden: no manifest names `il_script` or
/// `mlua`, in any table, and no such crate folder exists.
#[test]
fn no_manifest_names_the_retired_scripting_crates() {
    const RETIRED: &[&str] = &["il_script", "mlua"];
    let root = workspace_root();
    assert!(
        !root.join("crates/il_script").exists(),
        "crates/il_script exists: the scripting host is retired (SAD ADR-018)"
    );
    let paths = every_manifest_path();
    assert!(paths.len() > 10, "found only {} manifests", paths.len());
    let mut violations = Vec::new();
    for path in paths {
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        for (i, line) in text.lines().enumerate() {
            let code = line.split('#').next().unwrap_or("");
            let named = code
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .any(|word| RETIRED.contains(&word));
            if named {
                violations.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "manifests naming a retired scripting crate:\n  {}",
        violations.join("\n  ")
    );
}
