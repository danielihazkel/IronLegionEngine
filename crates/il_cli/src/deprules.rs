//! SAD §5.2 hard dependency rules, enforced by parsing every crate manifest
//! (T0-051; a library since T4-051, so that `il_cli guard` checks them
//! without building anything and `tests/tests/dep_rules.rs` checks the same
//! tables).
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
//!   pulls in the GPU, the window, the UI, audio playback or `rand`. So do
//!   `il_mapedit` and `il_cli` itself (T4-043).

use std::path::{Path, PathBuf};

use anyhow::Context;

pub const SIM_CRATES: &[&str] = &[
    "il_core",
    "il_data",
    "il_ai",
    "il_sim_battle",
    "il_sim_campaign",
];

/// Crates a simulation crate may never pull in, directly or as a dev/build dependency.
pub const FORBIDDEN_IN_SIM: &[&str] = &[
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
/// `il_editor` (T3-003 rule, T3-060 crate) reads the sim for `NavGrid` and
/// `LoadedMap` and draws through `il_render` and `il_ui`; never `il_app`.
/// Since T4-043 the document and the tools' edits are `il_mapedit`'s, which
/// the editor puts a camera, panels and gestures on. Since T5-050 the
/// renderer and the interface read the campaign as they read a battle:
/// `il_sim_campaign` for its view types.
pub const PRESENTATION_ALLOWED: &[(&str, &[&str])] = &[
    (
        "il_render",
        &["il_core", "il_data", "il_sim_battle", "il_sim_campaign"],
    ),
    (
        "il_ui",
        &["il_core", "il_data", "il_sim_battle", "il_sim_campaign"],
    ),
    ("il_audio", &["il_core", "il_data", "il_sim_battle"]),
    (
        "il_editor",
        &[
            "il_core",
            "il_data",
            "il_sim_battle",
            "il_mapedit",
            "il_render",
            "il_ui",
        ],
    ),
];

/// Tool crates that are neither simulation nor presentation, and the
/// workspace crates each may depend on. `il_assets` (T4-033, Agent Interface
/// Spec §8) makes and checks what is seen and heard without drawing or
/// playing it: `il_cli` calls it, so it must stay free of everything the
/// headless tools are free of. `il_mapedit` (T4-043, TDD §16) is the map
/// editor without a renderer or a UI: it keeps the editor's `glam` vector
/// maths and nothing else of the presentation side. `il_cli` itself is in
/// the table since T4-043: every workspace crate it calls is a sim crate or
/// one of these two, so no path from the headless tool reaches a GPU, a
/// window or an audio device. Each row: the crate, the workspace crates it
/// may depend on, and the otherwise forbidden external crates it may use.
pub const TOOLS_ALLOWED: &[(&str, &[&str], &[&str])] = &[
    ("il_assets", &["il_core", "il_data"], &[]),
    (
        "il_mapedit",
        &["il_core", "il_data", "il_sim_battle"],
        &["glam"],
    ),
    (
        "il_cli",
        &[
            "il_core",
            "il_data",
            "il_ai",
            "il_sim_battle",
            "il_sim_campaign",
            "il_save",
            "il_assets",
            "il_mapedit",
        ],
        &[],
    ),
];

/// External crates a tool crate must not pull in.
pub const TOOLS_FORBIDDEN: &[&str] = &[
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

/// External crates a presentation crate must not pull in.
pub const PRESENTATION_FORBIDDEN: &[(&str, &[&str])] = &[
    ("il_render", &["winit"]),
    ("il_ui", &["wgpu"]),
    ("il_audio", &["wgpu", "winit", "egui"]),
];

/// External crates a game's rules crate may never pull in (the sim crates'
/// own bans; T4-001, Agent Interface Spec §4).
pub const FORBIDDEN_IN_GAME_RULES: &[&str] = &[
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

/// The crates of the retired scripting design (SAD ADR-018, T4-005).
pub const RETIRED: &[&str] = &["il_script", "mlua"];

const DEP_TABLES: &[&str] = &["dependencies", "dev-dependencies", "build-dependencies"];

/// Which rule an edge breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// A simulation crate pulls in something it may not.
    Sim,
    /// An engine crate depends on `game_rules`.
    EngineOnGame,
    /// A presentation crate reads past the sim, or names a banned library.
    Presentation,
    /// A tool crate leaves the CPU.
    Tools,
    /// A game's rules crate depends on more than the sim.
    GameRules,
    /// A manifest names a crate of the retired scripting design.
    Scripting,
    /// A crate the rules name has no manifest.
    Missing,
}

impl Rule {
    /// The words a failure opens with.
    pub fn title(self) -> &'static str {
        match self {
            Rule::Sim => "SAD §5.2 dependency rule (a simulation crate)",
            Rule::EngineOnGame => "REQ-VIS-020 (an engine crate depends on game_rules)",
            Rule::Presentation => "SAD §5.2 presentation rule",
            Rule::Tools => "SAD §5.2 tool crate rule",
            Rule::GameRules => "SAD §5.2 game rules crate rule",
            Rule::Scripting => "SAD ADR-018 (a retired scripting crate is named)",
            Rule::Missing => "SAD §5.2 (a crate the rules name is missing)",
        }
    }
}

/// One broken edge: `il_core depends on il_render`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    pub rule: Rule,
    pub message: String,
    /// The manifest to open.
    pub manifest: PathBuf,
}

/// The manifest of every crate under `crates/`, by package name, sorted.
pub fn crate_manifests(root: &Path) -> anyhow::Result<Vec<(String, PathBuf, toml::Table)>> {
    let crates_dir = root.join("crates");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&crates_dir)
        .with_context(|| format!("reading {}", crates_dir.display()))?
    {
        let manifest = entry?.path().join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let table = read_manifest(&manifest)?;
        let name = table
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .with_context(|| format!("{}: no package.name", manifest.display()))?
            .to_string();
        out.push((name, manifest, table));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    anyhow::ensure!(
        !out.is_empty(),
        "no crate manifests found under {}",
        crates_dir.display()
    );
    Ok(out)
}

fn read_manifest(path: &Path) -> anyhow::Result<toml::Table> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    text.parse()
        .with_context(|| format!("{}: not TOML", path.display()))
}

/// Every crate a manifest names: its three dependency tables and the same
/// three under each `[target.<cfg>]` (T4-030: `il_audio` names `kira` for
/// Windows only, and a rule must still see it).
pub fn dependency_names(table: &toml::Table) -> Vec<String> {
    let mut names = Vec::new();
    let mut scopes = vec![table];
    if let Some(targets) = table.get("target").and_then(|v| v.as_table()) {
        scopes.extend(targets.values().filter_map(|v| v.as_table()));
    }
    for scope in scopes {
        for key in DEP_TABLES {
            if let Some(deps) = scope.get(*key).and_then(|v| v.as_table()) {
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
    }
    names
}

/// `game/rules/Cargo.toml` and every `games/<id>/rules/Cargo.toml`.
pub fn game_rules_manifests(root: &Path) -> anyhow::Result<Vec<(PathBuf, toml::Table)>> {
    let mut paths = Vec::new();
    let flagship = root.join("game/rules/Cargo.toml");
    if flagship.is_file() {
        paths.push(flagship);
    }
    if let Ok(entries) = std::fs::read_dir(root.join("games")) {
        for entry in entries {
            let manifest = entry?.path().join("rules/Cargo.toml");
            if manifest.is_file() {
                paths.push(manifest);
            }
        }
    }
    paths.sort();
    paths
        .into_iter()
        .map(|path| Ok((path.clone(), read_manifest(&path)?)))
        .collect()
}

/// What a rules crate with these dependencies breaks, one line per edge.
pub fn game_rules_violations(manifest: &str, deps: &[String]) -> Vec<String> {
    deps.iter()
        .filter(|dep| {
            (dep.starts_with("il_") && !SIM_CRATES.contains(&dep.as_str()))
                || FORBIDDEN_IN_GAME_RULES.contains(&dep.as_str())
        })
        .map(|dep| format!("{manifest} depends on {dep}"))
        .collect()
}

/// What a tool crate with these dependencies breaks.
pub fn tool_violations(
    name: &str,
    allowed: &[&str],
    excepted: &[&str],
    deps: &[String],
) -> Vec<String> {
    deps.iter()
        .filter(|dep| {
            let workspace_crate = dep.starts_with("il_") || *dep == "game_rules";
            (workspace_crate && !allowed.contains(&dep.as_str()))
                || (TOOLS_FORBIDDEN.contains(&dep.as_str()) && !excepted.contains(&dep.as_str()))
        })
        .map(|dep| format!("{name} depends on {dep}"))
        .collect()
}

/// Every `Cargo.toml` of the workspace: the root, each crate, the tests and
/// benches packages, and the game rules crates.
pub fn every_manifest_path(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = [
        "Cargo.toml",
        "tests/Cargo.toml",
        "benches/Cargo.toml",
        "game/rules/Cargo.toml",
    ]
    .iter()
    .map(|p| root.join(p))
    .filter(|p| p.is_file())
    .collect();
    for parent in ["crates", "games"] {
        let Ok(entries) = std::fs::read_dir(root.join(parent)) else {
            continue;
        };
        for entry in entries.flatten() {
            let dir = entry.path();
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

fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Every edge of the workspace under `root` that breaks a rule, in the
/// rules' order. Empty for a workspace that keeps them all.
pub fn violations(root: &Path) -> anyhow::Result<Vec<Violation>> {
    let manifests = crate_manifests(root)?;
    let mut out = Vec::new();
    let find = |name: &str| manifests.iter().find(|(n, _, _)| n == name);

    for (name, path, table) in &manifests {
        let deps = dependency_names(table);
        if SIM_CRATES.contains(&name.as_str()) {
            for dep in deps
                .iter()
                .filter(|d| FORBIDDEN_IN_SIM.contains(&d.as_str()))
            {
                out.push(Violation {
                    rule: Rule::Sim,
                    message: format!("{name} depends on {dep}"),
                    manifest: path.clone(),
                });
            }
        }
        if name.starts_with("il_") && deps.iter().any(|d| d == "game_rules") {
            out.push(Violation {
                rule: Rule::EngineOnGame,
                message: format!("{name} depends on game_rules"),
                manifest: path.clone(),
            });
        }
    }
    for sim in SIM_CRATES {
        if find(sim).is_none() {
            out.push(Violation {
                rule: Rule::Missing,
                message: format!("missing crate {sim}"),
                manifest: root.join("crates").join(sim).join("Cargo.toml"),
            });
        }
    }

    for (crate_name, allowed) in PRESENTATION_ALLOWED {
        let Some((_, path, table)) = find(crate_name) else {
            out.push(Violation {
                rule: Rule::Missing,
                message: format!("missing crate {crate_name}"),
                manifest: root.join("crates").join(crate_name).join("Cargo.toml"),
            });
            continue;
        };
        let forbidden = PRESENTATION_FORBIDDEN
            .iter()
            .find(|(n, _)| n == crate_name)
            .map_or(&[][..], |(_, f)| *f);
        for dep in dependency_names(table) {
            let workspace_crate = dep.starts_with("il_") || dep == "game_rules";
            if (workspace_crate && !allowed.contains(&dep.as_str()))
                || forbidden.contains(&dep.as_str())
            {
                out.push(Violation {
                    rule: Rule::Presentation,
                    message: format!("{crate_name} depends on {dep}"),
                    manifest: path.clone(),
                });
            }
        }
    }

    for (crate_name, allowed, excepted) in TOOLS_ALLOWED {
        let Some((_, path, table)) = find(crate_name) else {
            out.push(Violation {
                rule: Rule::Missing,
                message: format!("missing crate {crate_name}"),
                manifest: root.join("crates").join(crate_name).join("Cargo.toml"),
            });
            continue;
        };
        for message in tool_violations(crate_name, allowed, excepted, &dependency_names(table)) {
            out.push(Violation {
                rule: Rule::Tools,
                message,
                manifest: path.clone(),
            });
        }
    }

    for (path, table) in game_rules_manifests(root)? {
        for message in game_rules_violations(&shown(root, &path), &dependency_names(&table)) {
            out.push(Violation {
                rule: Rule::GameRules,
                message,
                manifest: path.clone(),
            });
        }
    }

    if root.join("crates/il_script").exists() {
        out.push(Violation {
            rule: Rule::Scripting,
            message: "crates/il_script exists: the scripting host is retired".to_string(),
            manifest: root.join("crates/il_script/Cargo.toml"),
        });
    }
    for path in every_manifest_path(root) {
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        for (i, line) in text.lines().enumerate() {
            let code = line.split('#').next().unwrap_or("");
            let named = code
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .any(|word| RETIRED.contains(&word));
            if named {
                out.push(Violation {
                    rule: Rule::Scripting,
                    message: format!("{}:{}: {}", shown(root, &path), i + 1, line.trim()),
                    manifest: path.clone(),
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deps(text: &str) -> Vec<String> {
        dependency_names(&text.parse::<toml::Table>().expect("parses"))
    }

    #[test]
    fn target_specific_and_renamed_dependencies_are_seen() {
        let found = deps(
            "[dependencies]\na = \"1\"\n[target.'cfg(windows)'.dependencies]\nb = { version = \"1\", package = \"real_b\" }\n[target.'cfg(unix)'.dev-dependencies]\nc = \"1\"\n",
        );
        // Target tables come in the order of their keys: `cfg(unix)` first.
        assert_eq!(found, ["a", "c", "real_b"]);
    }

    #[test]
    fn the_rules_bite_on_the_edges_they_name() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(
            game_rules_violations("x", &names(&["il_core", "il_sim_campaign", "serde"])).is_empty()
        );
        for bad in ["il_render", "il_cli", "il_app", "il_save", "egui", "rand"] {
            assert_eq!(game_rules_violations("x", &names(&[bad])).len(), 1, "{bad}");
        }
        let assets =
            |text: &str| tool_violations("il_assets", &["il_core", "il_data"], &[], &deps(text));
        assert!(assets("[dependencies]\nil_data = \"1\"\npng = \"1\"").is_empty());
        assert_eq!(assets("[dependencies]\nil_audio = \"1\"").len(), 1);
        assert_eq!(assets("[dependencies]\nil_render = \"1\"").len(), 1);
        assert_eq!(assets("[dev-dependencies]\nwgpu = \"1\"").len(), 1);
        assert_eq!(
            assets("[target.'cfg(windows)'.dependencies]\nkira = \"1\"").len(),
            1
        );
    }
}
