//! `il_app --perf-report <file> --campaign <map>`: the frame rate of a
//! campaign map (T5-050, Agent Interface Spec §7.3, REQ-AGT-022).
//!
//! A campaign has no tick, so the plan is counted in frames: `--frames N`
//! shared equally among the zoom steps of `--zoom-sweep` (one step that
//! shows the map whole without it). Each frame is built as a window's is
//! (the map's triangles projected, the names laid out by the interface)
//! and drawn; the report (`campaign-perf-report.schema.json`) says how
//! long the frames took, and `--assert` holds a frame metric to a
//! threshold as a battle's run does.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::Context;
use glam::Vec2;
use il_cli::bench::Summary;
use il_cli::codes;
use il_cli::output::{DiagnosticOut, ExitClass, Outcome, bad_argument, display_path};
use il_data::ContentId;
use il_render::{
    AdapterKind, Camera, CampaignMesh, CampaignSnapshotInput, DetailTier, EguiPaint,
    settlement_half,
};
use il_sim_campaign::Viewer;
use il_ui::{UiContext, map_labels, province_labels};
use serde_json::{Value, json};

use crate::campaign_shot::{self, CampaignScenes, DEFAULT_SEED};
use crate::gfx::{self, AdapterArg};
use crate::perf::{Assertion, Metric, StepReport, Verdict, machine, parse_assert, rounded, spread};
use crate::shot::Origin;

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/campaign-perf-report.schema.json");

/// Frames measured when `--frames` is not given.
const DEFAULT_FRAMES: u32 = 600;

/// The flags of a campaign's measured run; each needs `--campaign`.
#[derive(clap::Args, Debug, Clone, Default)]
pub(crate) struct CampaignPerfArgs {
    /// A campaign map (`rome:mediterranean`). With --faction: play that
    /// faction's campaign on it (T5-051). With --perf-report: measure the
    /// drawing of the map in place of a battle (T5-050); the plan is
    /// counted in frames (--frames), --zoom-sweep takes pixels a map unit
    /// (0.4 to 16), --assert the frame metrics, and it needs --offscreen.
    #[arg(long, value_name = "MAP")]
    pub campaign: Option<String>,
    /// The turn the engine plays the campaign to before measuring.
    #[arg(long, requires = "campaign")]
    pub turn: Option<u32>,
    /// The faction you play (`rome:rome`); in a measured run, the faction
    /// whose view is drawn (without it every army is drawn).
    #[arg(long, requires = "campaign")]
    pub faction: Option<String>,
    /// Frames measured (default 600), shared equally among the zoom steps.
    #[arg(long, requires = "campaign")]
    pub frames: Option<u32>,
    /// The campaign's seed (default 1).
    #[arg(long, requires = "campaign")]
    pub seed: Option<u64>,
}

/// A campaign's measured run as the flags ask for it, checked before
/// anything loads.
#[derive(Clone, Debug)]
pub(crate) struct CampaignPerfPlan {
    pub report: PathBuf,
    pub map: String,
    pub turn: u32,
    pub seed: u64,
    pub faction: Option<String>,
    pub frames: u32,
    /// The zoom steps in order; empty for one step that shows the map whole.
    pub zooms: Vec<f32>,
    pub asserts: Vec<Assertion>,
}

impl CampaignPerfPlan {
    pub(crate) fn new(
        args: &CampaignPerfArgs,
        map: &str,
        report: &Path,
        zoom_sweep: &[f32],
        asserts: &[String],
    ) -> anyhow::Result<Self> {
        let frames = args.frames.unwrap_or(DEFAULT_FRAMES);
        for zoom in zoom_sweep {
            if !(Camera::CAMPAIGN_MIN_ZOOM..=Camera::CAMPAIGN_MAX_ZOOM).contains(zoom) {
                return Err(bad_argument(format!(
                    "--zoom-sweep: {zoom} is outside {} to {} pixels a map unit",
                    Camera::CAMPAIGN_MIN_ZOOM,
                    Camera::CAMPAIGN_MAX_ZOOM
                )));
            }
        }
        let steps = zoom_sweep.len().max(1) as u32;
        if !frames.is_multiple_of(steps) {
            return Err(bad_argument(format!(
                "--frames {frames} cannot be shared equally among {steps} zoom steps"
            )));
        }
        if frames / steps < 2 {
            return Err(bad_argument(
                "--frames: a zoom step measures at least two frames (a frame time is the time between two)",
            ));
        }
        let asserts = asserts
            .iter()
            .map(|a| parse_assert(a))
            .collect::<anyhow::Result<Vec<_>>>()?;
        for a in &asserts {
            if !a.metric.is_frame() {
                return Err(bad_argument(format!(
                    "--assert {}: a campaign has no tick; its run measures frames (fps.mean, fps.low, fps.min, frame_ms.mean, frame_ms.p95, frame_ms.max)",
                    a.expr
                )));
            }
            let held = |zoom: f64| a.zoom.is_none_or(|f| f.selects(zoom));
            if !zoom_sweep.is_empty() && !zoom_sweep.iter().any(|z| held(f64::from(*z))) {
                return Err(bad_argument(format!(
                    "--assert {}: no step of --zoom-sweep is at such a zoom",
                    a.expr
                )));
            }
        }
        Ok(CampaignPerfPlan {
            report: report.to_path_buf(),
            map: map.to_string(),
            turn: args.turn.unwrap_or(0),
            seed: args.seed.unwrap_or(DEFAULT_SEED),
            faction: args.faction.clone(),
            frames,
            zooms: zoom_sweep.to_vec(),
            asserts,
        })
    }
}

/// Where a run draws and what content it loads.
pub(crate) struct CampaignPerfRun<'a> {
    pub content_root: &'a Path,
    pub mods: &'a [PathBuf],
    pub size: (u32, u32),
    pub adapter: AdapterArg,
}

/// Runs the plan with no window and writes the report.
pub(crate) fn run_offscreen(
    inputs: &CampaignPerfRun<'_>,
    plan: &CampaignPerfPlan,
    out: &mut dyn Write,
) -> anyhow::Result<Outcome> {
    let regs = il_cli::load_registries_with_mods(inputs.content_root, inputs.mods)?;
    let world = campaign_shot::open(&regs, &plan.map, plan.seed, plan.turn, &Origin::Flags)?;
    let viewer = match &plan.faction {
        None => Viewer::Debug,
        Some(name) => {
            let known = ContentId::new(name)
                .ok()
                .and_then(|id| world.faction_of(&id));
            Viewer::Faction(known.ok_or_else(|| {
                Origin::Flags.fault(
                    codes::CAPTURE_UNKNOWN_CAMPAIGN,
                    format!("no faction `{name}` in the campaign `{}`", plan.map),
                )
            })?)
        }
    };
    let view = world.view(viewer);
    let map = world.map();
    let mesh = CampaignMesh::build(map);
    let mut renderer = gfx::open_offscreen(inputs.size, inputs.adapter)?;
    let screen = Vec2::new(inputs.size.0 as f32, inputs.size.1 as f32);
    let fit = Camera::campaign_fit(mesh.size, screen, 40.0);
    let zooms: Vec<f32> = if plan.zooms.is_empty() {
        vec![fit.zoom]
    } else {
        plan.zooms.clone()
    };
    let share = plan.frames / zooms.len() as u32;
    let input = CampaignSnapshotInput {
        view: &view,
        map,
        regs: &regs,
        hover: None,
        select: None,
        selected_army: None,
    };
    let mut scenes = CampaignScenes::default();
    let mut ui = UiContext::headless(inputs.size, 1.0);
    let mut steps = Vec::new();
    let mut drawn_json = Vec::new();
    for zoom in &zooms {
        let camera = Camera::campaign(mesh.size * 0.5, *zoom);
        let mut build_ms = Vec::with_capacity(share as usize);
        let mut render_ms = Vec::with_capacity(share as usize);
        let mut drawn_at = Vec::with_capacity(share as usize);
        let mut names = 0;
        // One frame more than measured: the first of a step lays the
        // names out and warms the pipelines, and is not counted.
        for frame in 0..=share {
            let build_start = Instant::now();
            scenes.build(&input, &mesh, &camera, screen);
            let labels = province_labels(
                map,
                |p| camera.world_to_screen(p, 0.0, screen),
                screen,
                settlement_half(3) + 5.0,
            );
            let mut ui_out = ui.run(None, |ctx| map_labels(ctx, &regs.locale, &labels));
            names = ui.widgets().iter().filter(|w| w.visible).count();
            let built = Instant::now();
            let drawn = renderer
                .render(
                    &scenes.frame(),
                    Some(&mut EguiPaint {
                        textures_delta: &mut ui_out.textures_delta,
                        primitives: &ui_out.primitives,
                        pixels_per_point: ui_out.pixels_per_point,
                    }),
                )
                .context("drawing a frame")?;
            anyhow::ensure!(drawn, "the offscreen frame was not drawn");
            renderer.finish().context("waiting for the frame")?;
            let at = Instant::now();
            if frame == 0 {
                // The interval to the first measured frame starts here.
                drawn_at.push(at);
                continue;
            }
            build_ms.push(built.saturating_duration_since(build_start).as_secs_f64() * 1000.0);
            render_ms.push(at.saturating_duration_since(built).as_secs_f64() * 1000.0);
            drawn_at.push(at);
        }
        let mut intervals: Vec<f64> = drawn_at
            .windows(2)
            .map(|w| w[1].saturating_duration_since(w[0]).as_secs_f64() * 1000.0)
            .collect();
        drawn_json.push(json!({
            "triangles": scenes.fills.triangle_count(),
            "marker_triangles": scenes.overlay.triangle_count(),
            "names": names,
        }));
        steps.push(StepReport {
            zoom: f64::from(*zoom),
            // A campaign map has no detail tiers; the field is a battle's.
            tier: DetailTier::Detailed,
            ticks: 0,
            frames: share,
            skipped: 0,
            frame_ms: Summary::of(&mut intervals),
            build_ms: Some(Summary::of(&mut build_ms)),
            render_ms: Some(Summary::of(&mut render_ms)),
            soldiers: 0,
            blocks: 0,
        });
    }

    let adapter = renderer.adapter();
    let software = adapter.kind == AdapterKind::Software;
    let no_tick = Summary::default();
    let verdicts: Vec<Verdict> = plan
        .asserts
        .iter()
        .map(|a| a.evaluate(&no_tick, &steps, software))
        .collect();
    let fps = |s: &StepReport, metric: Metric| {
        let ms = match metric {
            Metric::FpsMean => s.frame_ms.mean_ms,
            Metric::FpsLow => s.frame_ms.p95_ms,
            _ => s.frame_ms.max_ms,
        };
        if ms > 0.0 { 1000.0 / ms } else { 0.0 }
    };
    let sweep: Vec<Value> = steps
        .iter()
        .zip(&drawn_json)
        .map(|(s, drawn)| {
            json!({
                "zoom": rounded(s.zoom, 3),
                "frames": s.frames,
                "fps": {
                    "mean": rounded(fps(s, Metric::FpsMean), 2),
                    "low": rounded(fps(s, Metric::FpsLow), 2),
                    "min": rounded(fps(s, Metric::FpsMin), 2),
                },
                "frame_ms": spread(&s.frame_ms, 3),
                "build_ms": spread(&s.build_ms.unwrap_or_default(), 3),
                "render_ms": spread(&s.render_ms.unwrap_or_default(), 3),
                "drawn": drawn,
            })
        })
        .collect();
    let report = json!({
        "report_version": 1,
        "engine_version": env!("CARGO_PKG_VERSION"),
        "machine": machine(),
        "campaign": plan.map,
        "turn": world.turn().0,
        "seed": plan.seed,
        "faction": plan.faction,
        "provinces": mesh.provinces.len(),
        "armies": scenes.snapshot.armies.len(),
        "frames": plan.frames,
        "offscreen": true,
        "vsync": false,
        "size": [inputs.size.0, inputs.size.1],
        "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
        "sweep": sweep,
        "asserts": plan.asserts.iter().zip(&verdicts).map(|(a, v)| json!({
            "expr": a.expr,
            "metric": a.metric.name(),
            "zoom": a.zoom.map(|f| json!({ "op": f.op.text(), "value": f.value })),
            "op": a.op.text(),
            "limit": a.limit,
            "value": v.value.map(|x| rounded(x, 3)),
            "passed": v.passed,
        })).collect::<Vec<_>>(),
    });
    let problems = il_data::schema::validate_free(REPORT_SCHEMA, &report);
    if !problems.is_empty() {
        anyhow::bail!(
            "the report does not match campaign-perf-report.schema.json: {}",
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

    writeln!(
        out,
        "perf campaign {}: turn {}, {} provinces, {} armies, {} frames, {}x{}, {} ({}, {}), offscreen",
        plan.map,
        world.turn().0,
        mesh.provinces.len(),
        scenes.snapshot.armies.len(),
        plan.frames,
        inputs.size.0,
        inputs.size.1,
        adapter.name,
        adapter.backend,
        adapter.kind.label(),
    )?;
    for (s, drawn) in steps.iter().zip(&drawn_json) {
        writeln!(
            out,
            "zoom {}: {} frames, fps mean {:.1} low {:.1} min {:.1}, {} triangles, {} names",
            rounded(s.zoom, 3),
            s.frames,
            fps(s, Metric::FpsMean),
            fps(s, Metric::FpsLow),
            fps(s, Metric::FpsMin),
            drawn["triangles"].as_u64().unwrap_or(0)
                + drawn["marker_triangles"].as_u64().unwrap_or(0),
            drawn["names"],
        )?;
    }
    let mut failed = Vec::new();
    let mut skipped = 0;
    for (a, v) in plan.asserts.iter().zip(&verdicts) {
        let measured = v
            .value
            .map_or("not measured".to_string(), |x| format!("{x:.2}"));
        match v.passed {
            Some(true) => writeln!(out, "assert {}: {measured}, holds", a.expr)?,
            Some(false) => {
                writeln!(out, "assert {}: {measured}, FAILED", a.expr)?;
                failed.push(
                    DiagnosticOut::error(
                        codes::PERF_THRESHOLD,
                        format!("{} did not hold: measured {measured}", a.expr),
                    )
                    .file(&plan.report),
                );
            }
            None => {
                writeln!(out, "assert {}: not evaluated (software adapter)", a.expr)?;
                skipped += 1;
            }
        }
    }
    writeln!(out, "report -> {}", display_path(&plan.report))?;
    let mut failed = failed.into_iter();
    Ok(match failed.next() {
        Some(first) => Outcome::failed(ExitClass::GameFault, report, first).with(failed),
        None if skipped > 0 => Outcome::failed(
            ExitClass::CapabilityMissing,
            report,
            DiagnosticOut::error(
                codes::CAPABILITY_MISSING,
                format!(
                    "{skipped} frame assertion(s) were not evaluated: {} is a software adapter, and its frame rate says nothing about the game",
                    adapter.name
                ),
            )
            .file(&plan.report),
        ),
        None => Outcome::ok(report),
    })
}
