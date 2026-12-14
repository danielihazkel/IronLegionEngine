//! `il_cli validate <roots...>` (T1-027, REQ-TEST-005): loads the mods under
//! the given roots through the full pipeline and prints every diagnostic.

use std::io::Write;
use std::path::PathBuf;

use std::collections::BTreeMap;

use il_data::{Diagnostics, ModSet, ModWarning, discover, pipeline::load_report};

#[derive(Clone, Debug)]
pub struct ValidateOptions {
    /// Mod roots; the first is the game (`game/` by default).
    pub roots: Vec<PathBuf>,
    /// Treat warnings as failures.
    pub deny_warnings: bool,
    /// Also print the load order, both hashes and per-registry counts.
    pub verbose: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidateReport {
    pub errors: usize,
    pub warnings: usize,
    /// Mods in resolved load order.
    pub mods: Vec<String>,
    /// Every diagnostic that was printed, in pipeline order (T4-010); the
    /// load-order errors are among them, coded.
    pub diagnostics: Diagnostics,
    /// The load-order warnings, which are not tied to a file.
    pub mod_warnings: Vec<ModWarning>,
    /// The content registry hash, when the load succeeded.
    pub content_hash: Option<u64>,
    /// The mod list hash, when the load succeeded.
    pub mod_list_hash: Option<u64>,
    /// Loaded items per registry, when the load succeeded.
    pub counts: BTreeMap<&'static str, usize>,
    /// Scenario and band files read for the scenario warnings (T5-084).
    pub scenarios: usize,
    /// Scenario findings their own file allows (`lint_allow`), each with
    /// the file's reason: reported as notes, counted as nothing.
    pub notes: Vec<il_data::Diagnostic>,
}

impl ValidateReport {
    /// Exit status: clean, or only warnings when they are allowed.
    pub fn ok(&self, deny_warnings: bool) -> bool {
        self.errors == 0 && (!deny_warnings || self.warnings == 0)
    }
}

/// A scenario file as JSON (its `scenario` reference followed) and parsed;
/// `None` for a file that does not read, which `il_cli accept` reports.
fn read_scenario(path: &std::path::Path) -> Option<(serde_json::Value, il_sim_battle::Scenario)> {
    let text = std::fs::read_to_string(path).ok()?;
    let json = il_data::json5::parse_json5(&text, il_data::json5::FileId(0))
        .ok()?
        .to_json();
    let json = crate::resolve_scenario_reference(json, path).ok()?;
    let scenario = serde_json::from_value(json.clone()).ok()?;
    Some((json, scenario))
}

/// The campaign's registries that hold something, by name (T5-010): a
/// kind the game has no item of is not named, so that a game of battles
/// reads, and counts, as it did before the kinds existed.
fn later_counts(regs: &il_data::Registries) -> Vec<(&'static str, usize)> {
    [
        ("technologies", regs.technologies.len()),
        ("buildings", regs.buildings.len()),
        ("campaign_maps", regs.campaign_maps.len()),
        ("music_sets", regs.music_sets.len()),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .collect()
}

fn print_all(diags: &Diagnostics, out: &mut dyn Write) -> std::io::Result<()> {
    for d in diags.warnings() {
        writeln!(out, "{d}")?;
    }
    for d in diags.errors() {
        writeln!(out, "{d}")?;
    }
    Ok(())
}

/// Runs discovery, load-order resolution and the load pipeline, printing
/// warnings, then errors, then a summary line.
pub fn validate(opts: &ValidateOptions, out: &mut dyn Write) -> anyhow::Result<ValidateReport> {
    let found = match discover(&opts.roots) {
        Ok(f) => f,
        Err(diags) => {
            print_all(&diags, out)?;
            let report = ValidateReport {
                errors: diags.errors().count(),
                warnings: diags.warnings().count(),
                diagnostics: diags,
                ..ValidateReport::default()
            };
            writeln!(
                out,
                "{} errors, {} warnings (manifests)",
                report.errors, report.warnings
            )?;
            return Ok(report);
        }
    };
    let set = match ModSet::all(&found) {
        Ok(set) => set,
        Err(errors) => {
            for e in &errors {
                writeln!(out, "{e}")?;
            }
            writeln!(out, "{} errors, 0 warnings (load order)", errors.len())?;
            // The manifest of the mod an error names, else the first root.
            let file_of = |e: &il_data::LoadOrderError| {
                e.mod_id()
                    .and_then(|id| found.iter().find(|m| m.manifest.id == id))
                    .map(|m| m.root.join("mod.json5"))
                    .or_else(|| opts.roots.first().cloned())
                    .unwrap_or_default()
            };
            return Ok(ValidateReport {
                errors: errors.len(),
                diagnostics: Diagnostics(
                    errors
                        .iter()
                        .map(|e| il_data::Diagnostic::new(e.code(), file_of(e), e.to_string()))
                        .collect(),
                ),
                ..ValidateReport::default()
            });
        }
    };
    let mods: Vec<String> = set.mods.iter().map(|m| m.manifest.id.clone()).collect();
    for w in &set.warnings {
        writeln!(out, "warning: {w}")?;
    }
    let mut report = load_report(&set);
    // T5-084: the scenarios of each root, read with the content loaded. A
    // file that does not read is left to `il_cli accept`.
    let mut scenarios = 0;
    let mut notes = Vec::new();
    let mut approaches = Vec::new();
    if let Some(regs) = &report.registries {
        for root in &opts.roots {
            for path in crate::accept::scenario_files(root) {
                let Some((json, scenario)) = read_scenario(&path) else {
                    continue;
                };
                scenarios += 1;
                let limit = json["bands"]["tick_limit"].as_u64().map(|t| t as u32);
                let findings = crate::scenario_lint::lint(&scenario, limit, regs);
                let read = crate::scenario_lint::read(&path, &json, &findings);
                for d in read.warnings {
                    report.diagnostics.push(d);
                }
                notes.extend(read.notes);
                for a in crate::scenario_lint::approaches(&scenario, regs) {
                    approaches.push(format!(
                        "{}: side {}, led by the AI, needs at least {} ticks to reach its enemy ({:.0} m) and may stand up to {} more; the limit is {}",
                        crate::output::display_path(&path),
                        a.side,
                        a.least_ticks,
                        a.metres,
                        a.standoff_ticks,
                        limit.unwrap_or(scenario.setup.time_limit_ticks),
                    ));
                }
            }
        }
    }
    print_all(&report.diagnostics, out)?;
    let errors = report.diagnostics.errors().count();
    let warnings = report.diagnostics.warnings().count() + set.warnings.len();
    writeln!(
        out,
        "{errors} errors, {warnings} warnings in {} mod{} (order: {})",
        mods.len(),
        if mods.len() == 1 { "" } else { "s" },
        mods.join(", ")
    )?;
    if opts.verbose {
        for d in &notes {
            let text = d.to_string();
            writeln!(
                out,
                "note: {}",
                text.strip_prefix("warning: ").unwrap_or(&text)
            )?;
        }
        for line in &approaches {
            writeln!(out, "{line}")?;
        }
        if report.registries.is_some() {
            writeln!(
                out,
                "{scenarios} scenario files read, {} findings allowed by their files",
                notes.len()
            )?;
        }
    }
    if opts.verbose
        && let Some(regs) = &report.registries
    {
        writeln!(out, "mod list hash {:016x}", regs.mod_list_hash)?;
        writeln!(out, "content hash {:016x}", regs.content_registry_hash)?;
        // The campaign's kinds are named only when the game has items of
        // them (T5-010): a game of battles reads as it did.
        let mut later = String::new();
        for (name, count) in later_counts(regs) {
            later.push_str(&format!(" · {} {count}", name.replace('_', " ")));
        }
        writeln!(
            out,
            "units {} · formations {} · group formations {} · factions {} · zones {} · maps {} · sprite sets {} · sound sets {} · abilities {} · AI action sets {} · AI profiles {}{later} · locale languages {}",
            regs.units.len(),
            regs.formations.len(),
            regs.group_formations.len(),
            regs.factions.len(),
            regs.zones.len(),
            regs.maps.len(),
            regs.sprite_sets.len(),
            regs.sound_sets.len(),
            regs.abilities.len(),
            regs.ai_action_sets.len(),
            regs.ai_profiles.len(),
            regs.locale.languages().count()
        )?;
    }
    let mut counts = BTreeMap::new();
    if let Some(regs) = &report.registries {
        counts.extend([
            ("units", regs.units.len()),
            ("formations", regs.formations.len()),
            ("group_formations", regs.group_formations.len()),
            ("factions", regs.factions.len()),
            ("zones", regs.zones.len()),
            ("maps", regs.maps.len()),
            ("sprite_sets", regs.sprite_sets.len()),
            ("sound_sets", regs.sound_sets.len()),
            ("abilities", regs.abilities.len()),
            ("ai_action_sets", regs.ai_action_sets.len()),
            ("ai_profiles", regs.ai_profiles.len()),
            ("locale_languages", regs.locale.languages().count()),
        ]);
        counts.extend(later_counts(regs));
    }
    Ok(ValidateReport {
        errors,
        warnings,
        mods,
        content_hash: report.registries.as_ref().map(|r| r.content_registry_hash),
        mod_list_hash: report.registries.as_ref().map(|r| r.mod_list_hash),
        counts,
        diagnostics: report.diagnostics,
        mod_warnings: set.warnings.clone(),
        scenarios,
        notes,
    })
}
