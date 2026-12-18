//! The load report (T5-054, REQ-PERF-006, Agent Interface Spec §7.3): how
//! long the battles a scripted run opened took to stand in Deployment.
//!
//! `il_app --script F --perf-report R [--assert "load_ms <= 10000"]` plays
//! the script and writes `R` (`load-report.schema.json`): a row a battle
//! the run opened, from the choice of Fight (or from the load of a save
//! with a battle in it) to the first frame of the battle, and `load_ms`,
//! the longest of them. The time is this machine's and differs from run
//! to run, so it is in the report and not in the script's own outcome.

use std::io::Write;
use std::path::PathBuf;

use anyhow::Context;
use il_cli::codes;
use il_cli::output::{DiagnosticOut, bad_argument, display_path};
use il_render::AdapterDesc;
use serde_json::json;

use crate::app::LoadTime;
use crate::perf::{Assertion, Metric, PerfArgs, machine, parse_assert, rounded};

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/load-report.schema.json");

/// What `--perf-report` asks of a scripted run, checked before anything
/// loads.
#[derive(Clone, Debug)]
pub(crate) struct LoadPlan {
    pub report: PathBuf,
    pub asserts: Vec<Assertion>,
}

impl LoadPlan {
    /// `None` without `--perf-report`.
    pub(crate) fn from_args(args: &PerfArgs) -> anyhow::Result<Option<Self>> {
        let Some(report) = args.perf_report.clone() else {
            return Ok(None);
        };
        if args.from_tick.is_some()
            || args.ticks.is_some()
            || !args.zoom_sweep.is_empty()
            || args.stages
        {
            return Err(bad_argument(
                "--script with --perf-report measures the loads of the battles the script opens; --from-tick, --ticks, --zoom-sweep and --stages belong to a measured run of a scenario",
            ));
        }
        let asserts = args
            .asserts
            .iter()
            .map(|a| parse_assert(a))
            .collect::<anyhow::Result<Vec<_>>>()?;
        for a in &asserts {
            if a.metric != Metric::LoadMs {
                return Err(bad_argument(format!(
                    "--assert {}: a scripted run measures only load_ms, the time a battle takes to open",
                    a.expr
                )));
            }
        }
        Ok(Some(Self { report, asserts }))
    }
}

/// What the report says of the run beside its loads.
pub(crate) struct LoadFacts<'a> {
    pub script: &'a str,
    pub offscreen: bool,
    pub size: (u32, u32),
    /// The adapter of an offscreen run; a window's is the system's.
    pub adapter: Option<&'a AdapterDesc>,
    pub threads: usize,
}

/// The longest load, in milliseconds; `None` when no battle was opened.
pub(crate) fn longest(loads: &[LoadTime]) -> Option<f64> {
    loads.iter().map(|l| l.ms).reduce(f64::max)
}

/// Writes the report and a line a load and an assertion to `out`; what
/// did not hold comes back as diagnostics. An assertion over a run that
/// opened no battle has not held: nothing was measured.
pub(crate) fn finish(
    plan: &LoadPlan,
    facts: &LoadFacts<'_>,
    loads: &[LoadTime],
    out: &mut dyn Write,
) -> anyhow::Result<Vec<DiagnosticOut>> {
    let worst = longest(loads);
    let verdicts: Vec<Option<bool>> = plan
        .asserts
        .iter()
        .map(|a| worst.map(|ms| a.op.holds(ms, a.limit)))
        .collect();
    let report = json!({
        "report_version": 1,
        "engine_version": env!("CARGO_PKG_VERSION"),
        "machine": machine(),
        "script": facts.script,
        "offscreen": facts.offscreen,
        "size": [facts.size.0, facts.size.1],
        "adapter": facts.adapter.map(|a| json!({
            "name": a.name,
            "backend": a.backend,
            "kind": a.kind.label(),
        })),
        "threads": facts.threads,
        "loads": loads.iter().map(|l| json!({
            "soldiers": l.soldiers,
            "regiments": l.regiments,
            "ms": rounded(l.ms, 1),
        })).collect::<Vec<_>>(),
        "load_ms": worst.map(|ms| rounded(ms, 1)),
        "asserts": plan.asserts.iter().zip(&verdicts).map(|(a, v)| json!({
            "expr": a.expr,
            "metric": a.metric.name(),
            "op": a.op.text(),
            "limit": a.limit,
            "value": worst.map(|ms| rounded(ms, 1)),
            "passed": v.unwrap_or(false),
        })).collect::<Vec<_>>(),
    });
    let problems = il_data::schema::validate_free(REPORT_SCHEMA, &report);
    if !problems.is_empty() {
        anyhow::bail!(
            "the report does not match load-report.schema.json: {}",
            problems.join("; ")
        );
    }
    if let Some(dir) = plan.report.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut text = serde_json::to_string_pretty(&report)?;
    text.push('\n');
    std::fs::write(&plan.report, text)
        .with_context(|| format!("writing {}", plan.report.display()))?;

    for (i, l) in loads.iter().enumerate() {
        writeln!(
            out,
            "load {}: {} soldiers in {} regiments, {:.0} ms",
            i + 1,
            l.soldiers,
            l.regiments,
            l.ms
        )?;
    }
    if loads.is_empty() {
        writeln!(out, "load: the script opened no battle")?;
    }
    let mut failed = Vec::new();
    for (a, v) in plan.asserts.iter().zip(&verdicts) {
        let measured = worst.map_or("not measured".to_string(), |x| format!("{x:.2}"));
        if *v == Some(true) {
            writeln!(out, "assert {}: {measured}, holds", a.expr)?;
        } else {
            writeln!(out, "assert {}: {measured}, FAILED", a.expr)?;
            failed.push(
                DiagnosticOut::error(
                    codes::PERF_THRESHOLD,
                    format!("{} did not hold: measured {measured}", a.expr),
                )
                .file(&plan.report),
            );
        }
    }
    writeln!(out, "report -> {}", display_path(&plan.report))?;
    Ok(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn args(asserts: &[&str]) -> PerfArgs {
        PerfArgs {
            perf_report: Some(PathBuf::from("target/test_load_report/unused.json")),
            asserts: asserts.iter().map(|a| a.to_string()).collect(),
            ..PerfArgs::default()
        }
    }

    #[test]
    fn a_scripted_run_takes_only_the_load_metric_and_no_plan_of_ticks() {
        assert!(LoadPlan::from_args(&PerfArgs::default()).unwrap().is_none());
        let plan = LoadPlan::from_args(&args(&["load_ms <= 10000"]))
            .unwrap()
            .expect("a plan");
        assert_eq!(plan.asserts[0].expr, "load_ms <= 10000");
        assert!(LoadPlan::from_args(&args(&["tick_ms.p95 <= 50"])).is_err());
        let ticks = PerfArgs {
            ticks: Some(600),
            ..args(&[])
        };
        assert!(LoadPlan::from_args(&ticks).is_err());
    }

    /// The report matches its schema, names the longest load, and an
    /// assertion over no load at all has not held.
    #[test]
    fn the_report_names_the_longest_load_and_nothing_measured_does_not_pass() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test_load_report");
        let _ = std::fs::remove_dir_all(&dir);
        let plan = LoadPlan {
            report: dir.join("load.json"),
            ..LoadPlan::from_args(&args(&["load_ms <= 10000", "load_ms < 1000"]))
                .unwrap()
                .unwrap()
        };
        let facts = LoadFacts {
            script: "campaign_load",
            offscreen: true,
            size: (1280, 800),
            adapter: None,
            threads: 8,
        };
        let loads = [
            LoadTime {
                ms: 900.0,
                soldiers: 600,
                regiments: 6,
            },
            LoadTime {
                ms: 2345.67,
                soldiers: 10_251,
                regiments: 53,
            },
        ];
        assert_eq!(longest(&loads), Some(2345.67));
        let mut text = Vec::new();
        let failed = finish(&plan, &facts, &loads, &mut text).unwrap();
        assert_eq!(failed.len(), 1, "the second threshold did not hold");
        let report: Value =
            serde_json::from_str(&std::fs::read_to_string(&plan.report).unwrap()).unwrap();
        assert_eq!(report["load_ms"], 2345.7);
        assert_eq!(report["loads"][1]["soldiers"], 10_251);
        assert_eq!(report["asserts"][0]["passed"], true);
        assert_eq!(report["asserts"][1]["passed"], false);
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.contains("load 2: 10251 soldiers in 53 regiments, 2346 ms"),
            "{text}"
        );
        assert!(
            text.contains("assert load_ms <= 10000: 2345.67, holds"),
            "{text}"
        );

        let mut text = Vec::new();
        let failed = finish(&plan, &facts, &[], &mut text).unwrap();
        assert_eq!(failed.len(), 2, "nothing measured is not a pass");
        let report: Value =
            serde_json::from_str(&std::fs::read_to_string(&plan.report).unwrap()).unwrap();
        assert!(report["load_ms"].is_null());
        assert_eq!(report["asserts"][0]["passed"], false);
    }
}
