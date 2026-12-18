//! The performance report (T4-032, Agent Interface Spec §7.3, REQ-AGT-022):
//! `il_app <scenario> --perf-report <file>` steps the battle to a tick,
//! measures tick time and frames over a number of ticks, one zoom step
//! after another, and writes `docs/schemas/perf-report.schema.json`.
//!
//! [`PerfRun`] is the measurement itself and knows nothing of windows: the
//! window's frame loop (`App::frame`) and the offscreen loop
//! ([`run_offscreen`]) both feed it the tick samples of the simulation, the
//! build time of every frame they hand over and the renderer's sample of
//! every frame it drew. It is the one place in the engine where wall-clock
//! time becomes data.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use glam::Vec2;
use il_cli::bench::Summary;
use il_cli::codes;
use il_cli::output::{CliError, DiagnosticOut, ExitClass, Outcome, bad_argument, display_path};
use il_core::{PlayerId, TICK_SECONDS, Tick};
use il_data::Registries;
use il_render::{
    AdapterDesc, AdapterKind, Camera, ClearColour, DETAIL_Z1, DETAIL_Z2, DebugFlags, DetailTier,
    FrameScene, LineScene, RenderSnapshot, SpriteScene, TerrainMesh,
};
use il_sim_battle::{BattleFrame, FrameDetail, Stage};
use serde_json::{Value, json};

use crate::app::start_battle;
use crate::audio_log::{AudioTap, Listener, LogWriter, TapSetup};
use crate::gfx::{self, AdapterArg};
use crate::profiler::TickSample;
use crate::scene::{self, SceneInputs};
use crate::session::BattleSession;
use crate::sim_thread::BattleHandle;

const REPORT_SCHEMA: &str = include_str!("../../../docs/schemas/perf-report.schema.json");

/// Ticks measured when `--ticks` is absent: thirty seconds of battle.
pub const DEFAULT_TICKS: u32 = 600;
/// A zoom filter `@4` names the step whose zoom is this close to 4.
const ZOOM_EPSILON: f64 = 1e-3;

/// The flags of a measured run; every one needs `--perf-report`.
#[derive(clap::Args, Debug, Clone, Default)]
pub(crate) struct PerfArgs {
    /// Measure the battle instead of playing it and write the performance
    /// report here (T4-032): tick time, and frames per zoom step. Needs a
    /// scenario. The run forces vsync off, mutes, hides the profiler, takes
    /// no input and reads no settings file unless `--settings` names one.
    #[arg(long, value_name = "FILE")]
    pub perf_report: Option<PathBuf>,
    /// The tick the battle is stepped to, headless, before measuring begins.
    #[arg(long, requires = "perf_report")]
    pub from_tick: Option<u32>,
    /// Ticks measured from there (default 600), shared equally among the
    /// zoom steps.
    #[arg(long, requires = "perf_report")]
    pub ticks: Option<u32>,
    /// Zooms in pixels per metre, in the order held (`96,24,12,8,4,2`);
    /// without it one step at the camera's own zoom.
    #[arg(long, value_delimiter = ',', requires = "perf_report")]
    pub zoom_sweep: Vec<f32>,
    /// Add the tick broken down by schedule stage to the report.
    #[arg(long, requires = "perf_report")]
    pub stages: bool,
    /// A threshold the run must hold (repeatable): `tick_ms.p95 <= 50`,
    /// `fps.min >= 30`, `fps.mean@<=4 >= 60`. A failed one exits 1; a frame
    /// threshold on a software adapter is not evaluated and exits 3.
    #[arg(long = "assert", value_name = "EXPR", requires = "perf_report")]
    pub asserts: Vec<String>,
}

/// What an assertion reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Metric {
    TickMean,
    TickP95,
    TickMax,
    FpsMean,
    FpsLow,
    FpsMin,
    FrameMean,
    FrameP95,
    FrameMax,
    /// The time a battle takes to open in a scripted run (T5-054): the
    /// one metric of a load report, and of no other run.
    LoadMs,
}

impl Metric {
    const ALL: [Metric; 10] = [
        Metric::TickMean,
        Metric::TickP95,
        Metric::TickMax,
        Metric::FpsMean,
        Metric::FpsLow,
        Metric::FpsMin,
        Metric::FrameMean,
        Metric::FrameP95,
        Metric::FrameMax,
        Metric::LoadMs,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Metric::TickMean => "tick_ms.mean",
            Metric::TickP95 => "tick_ms.p95",
            Metric::TickMax => "tick_ms.max",
            Metric::FpsMean => "fps.mean",
            Metric::FpsLow => "fps.low",
            Metric::FpsMin => "fps.min",
            Metric::FrameMean => "frame_ms.mean",
            Metric::FrameP95 => "frame_ms.p95",
            Metric::FrameMax => "frame_ms.max",
            Metric::LoadMs => "load_ms",
        }
    }

    /// Frame metrics are measured per zoom step and mean nothing on a
    /// software adapter; tick metrics are measured once, anywhere.
    pub fn is_frame(self) -> bool {
        !matches!(
            self,
            Metric::TickMean | Metric::TickP95 | Metric::TickMax | Metric::LoadMs
        )
    }
}

/// The comparison of an assertion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn text(self) -> &'static str {
        match self {
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
        }
    }

    pub fn holds(self, value: f64, limit: f64) -> bool {
        match self {
            Cmp::Lt => value < limit,
            Cmp::Le => value <= limit,
            Cmp::Gt => value > limit,
            Cmp::Ge => value >= limit,
        }
    }

    /// Whether a larger value is the worse one for this comparison.
    fn larger_is_worse(self) -> bool {
        matches!(self, Cmp::Lt | Cmp::Le)
    }
}

/// How a zoom filter compares a step's zoom with its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomOp {
    Eq,
    Le,
    Ge,
}

impl ZoomOp {
    pub(crate) fn text(self) -> &'static str {
        match self {
            ZoomOp::Eq => "=",
            ZoomOp::Le => "<=",
            ZoomOp::Ge => ">=",
        }
    }
}

/// `@4`, `@<=4`, `@>=24`: the zoom steps a frame metric must hold at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomFilter {
    pub op: ZoomOp,
    pub value: f64,
}

impl ZoomFilter {
    pub fn selects(&self, zoom: f64) -> bool {
        match self.op {
            ZoomOp::Eq => (zoom - self.value).abs() <= ZOOM_EPSILON,
            ZoomOp::Le => zoom <= self.value + ZOOM_EPSILON,
            ZoomOp::Ge => zoom >= self.value - ZOOM_EPSILON,
        }
    }
}

/// One `--assert`.
#[derive(Clone, Debug, PartialEq)]
pub struct Assertion {
    /// The expression in its one spelling: `fps.mean@<=4 >= 60`.
    pub expr: String,
    pub metric: Metric,
    pub zoom: Option<ZoomFilter>,
    pub op: Cmp,
    pub limit: f64,
}

/// An assertion's outcome; both `None` when it was not evaluated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub value: Option<f64>,
    pub passed: Option<bool>,
}

/// A number of the grammar at the head of `text`: digits, optionally a
/// point and more digits. Returns it as written and the rest.
fn number(text: &str) -> Option<(&str, &str)> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(text);
    if whole == 0 {
        return None;
    }
    let mut end = whole;
    if text[end..].starts_with('.') {
        let fraction = digits(&text[end + 1..]);
        if fraction == 0 {
            return None;
        }
        end += 1 + fraction;
    }
    Some(text.split_at(end))
}

/// Parses `<metric>[@[<=|>=]<zoom>] <op> <number>` (Agent Interface Spec
/// §7.3). What does not parse is the line's fault (exit code 2).
pub fn parse_assert(text: &str) -> anyhow::Result<Assertion> {
    let refused = |why: &str| {
        bad_argument(format!(
            "--assert {text:?}: {why} (the form is `<metric>[@[<=|>=]<zoom>] <op> <number>`, as in `tick_ms.p95 <= 50`, `fps.min >= 30`, `fps.mean@<=4 >= 60`)"
        ))
    };
    let rest = text.trim();
    let (metric, rest) = Metric::ALL
        .iter()
        .find_map(|m| rest.strip_prefix(m.name()).map(|r| (*m, r)))
        .ok_or_else(|| {
refused("it names no metric (tick_ms.mean|p95|max, fps.mean|low|min, frame_ms.mean|p95|max, or load_ms in a scripted run)")
        })?;
    let (zoom, rest) = match rest.strip_prefix('@') {
        None => (None, rest),
        Some(r) => {
            if !metric.is_frame() {
                return Err(refused(if metric == Metric::LoadMs {
                    "a load takes no zoom filter"
                } else {
                    "a tick metric takes no zoom filter"
                }));
            }
            let (op, r) = if let Some(r) = r.strip_prefix("<=") {
                (ZoomOp::Le, r)
            } else if let Some(r) = r.strip_prefix(">=") {
                (ZoomOp::Ge, r)
            } else {
                (ZoomOp::Eq, r)
            };
            let (digits, r) = number(r).ok_or_else(|| refused("the zoom filter has no number"))?;
            let value: f64 = digits
                .parse()
                .map_err(|_| refused("the zoom does not read"))?;
            if !(f64::from(Camera::MIN_ZOOM)..=f64::from(Camera::MAX_ZOOM)).contains(&value) {
                return Err(refused("the zoom is outside 2 to 96 pixels per metre"));
            }
            (Some((ZoomFilter { op, value }, digits)), r)
        }
    };
    let rest = rest.trim_start();
    let (op, rest) = if let Some(r) = rest.strip_prefix("<=") {
        (Cmp::Le, r)
    } else if let Some(r) = rest.strip_prefix(">=") {
        (Cmp::Ge, r)
    } else if let Some(r) = rest.strip_prefix('<') {
        (Cmp::Lt, r)
    } else if let Some(r) = rest.strip_prefix('>') {
        (Cmp::Gt, r)
    } else {
        return Err(refused("it has no comparison (<, <=, >, >=)"));
    };
    let (digits, rest) =
        number(rest.trim_start()).ok_or_else(|| refused("the comparison has no number"))?;
    if !rest.trim().is_empty() {
        return Err(refused("something follows the number"));
    }
    let limit: f64 = digits
        .parse()
        .map_err(|_| refused("the number does not read"))?;
    let filter = match &zoom {
        None => String::new(),
        Some((f, written)) => format!(
            "@{}{written}",
            if f.op == ZoomOp::Eq { "" } else { f.op.text() }
        ),
    };
    Ok(Assertion {
        expr: format!("{}{filter} {} {digits}", metric.name(), op.text()),
        metric,
        zoom: zoom.map(|(f, _)| f),
        op,
        limit,
    })
}

/// A measured run as the flags ask for it, checked before anything loads.
#[derive(Clone, Debug)]
pub struct PerfPlan {
    pub report: PathBuf,
    pub from_tick: u32,
    pub ticks: u32,
    /// The zoom steps in order; empty for one step at the camera's zoom.
    pub zooms: Vec<f32>,
    pub stages: bool,
    pub asserts: Vec<Assertion>,
}

impl PerfPlan {
    /// `None` without `--perf-report`.
    pub(crate) fn from_args(args: &PerfArgs) -> anyhow::Result<Option<Self>> {
        let Some(report) = args.perf_report.clone() else {
            return Ok(None);
        };
        let ticks = args.ticks.unwrap_or(DEFAULT_TICKS);
        if ticks == 0 {
            return Err(bad_argument("--ticks: a run measures at least one tick"));
        }
        for zoom in &args.zoom_sweep {
            if !(Camera::MIN_ZOOM..=Camera::MAX_ZOOM).contains(zoom) {
                return Err(bad_argument(format!(
                    "--zoom-sweep: {zoom} is outside {} to {} pixels per metre",
                    Camera::MIN_ZOOM,
                    Camera::MAX_ZOOM
                )));
            }
        }
        let steps = args.zoom_sweep.len().max(1) as u32;
        if !ticks.is_multiple_of(steps) {
            return Err(bad_argument(format!(
                "--ticks {ticks} cannot be shared equally among {steps} zoom steps"
            )));
        }
        let asserts = args
            .asserts
            .iter()
            .map(|a| parse_assert(a))
            .collect::<anyhow::Result<Vec<_>>>()?;
        if let Some(a) = asserts.iter().find(|a| a.metric == Metric::LoadMs) {
            return Err(bad_argument(format!(
                "--assert {}: load_ms is the time a battle takes to open in a scripted run; give --script with --perf-report",
                a.expr
            )));
        }
        let plan = Self {
            report,
            from_tick: args.from_tick.unwrap_or(0),
            ticks,
            zooms: args.zoom_sweep.clone(),
            stages: args.stages,
            asserts,
        };
        if !plan.zooms.is_empty() {
            plan.check_filters(&plan.zooms)?;
        }
        Ok(Some(plan))
    }

    /// The zoom step the tick `tick` belongs to in a run of `steps` zoom
    /// steps; `None` once the measured ticks are over.
    pub fn step_at(&self, tick: u32, steps: usize) -> Option<usize> {
        if tick >= self.from_tick + self.ticks {
            return None;
        }
        let share = (self.ticks / steps.max(1) as u32).max(1);
        let since = tick.saturating_sub(self.from_tick);
        Some(((since / share) as usize).min(steps.saturating_sub(1)))
    }

    /// The listener of a measured run's sound log (`--audio-log`, T4-033):
    /// the camera the run draws with, as a function of the tick alone. It
    /// starts as `first` (the camera at `--from-tick`), takes each zoom
    /// step's zoom, and on the first tick of a step looks at the battle's
    /// focus, where it stays for the step. The measured ticks are heard,
    /// `--from-tick` + 1 to `--from-tick` + `--ticks`; the drawn frames'
    /// own timing decides nothing, so two runs write the same log.
    pub fn listener(&self, first: Camera) -> Listener {
        let plan = self.clone();
        let zooms = if plan.zooms.is_empty() {
            vec![first.zoom]
        } else {
            plan.zooms.clone()
        };
        let mut camera = first;
        let mut current = None;
        Box::new(move |frame| {
            let tick = frame.tick().0;
            if tick <= plan.from_tick || tick > plan.from_tick + plan.ticks {
                return None;
            }
            // The last measured tick is heard with the last step's camera.
            let step = plan.step_at(tick.min(plan.from_tick + plan.ticks - 1), zooms.len())?;
            camera.zoom = zooms[step];
            if current != Some(step) {
                current = Some(step);
                if let Some(focus) = scene::battle_focus(frame) {
                    camera.center = focus;
                }
            }
            Some(camera)
        })
    }

    /// A zoom filter that names no step of the run is the line's fault.
    fn check_filters(&self, zooms: &[f32]) -> anyhow::Result<()> {
        for a in &self.asserts {
            if let Some(filter) = &a.zoom
                && !zooms.iter().any(|z| filter.selects(f64::from(*z)))
            {
                return Err(bad_argument(format!(
                    "--assert {:?}: no zoom step matches its filter (the steps: {})",
                    a.expr,
                    zooms
                        .iter()
                        .map(|z| z.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
        Ok(())
    }
}

/// What the report says about the run besides its measurements.
#[derive(Clone, Debug)]
pub struct RunFacts {
    pub scenario: PathBuf,
    pub seed: u64,
    pub soldiers: u32,
    pub regiments: u32,
    pub threads: usize,
    pub sim_thread: bool,
    pub render_thread: bool,
    pub offscreen: bool,
    pub vsync: bool,
}

/// One zoom step as measured.
#[derive(Clone, Debug)]
pub struct StepReport {
    pub zoom: f64,
    pub tier: DetailTier,
    pub ticks: u32,
    pub frames: u32,
    pub skipped: u32,
    pub frame_ms: Summary,
    pub build_ms: Option<Summary>,
    pub render_ms: Option<Summary>,
    pub soldiers: u32,
    pub blocks: u32,
}

/// Frames per second of a frame time; 0 for no time.
fn per_second(ms: f64) -> f64 {
    if ms > 0.0 { 1000.0 / ms } else { 0.0 }
}

impl StepReport {
    fn value(&self, metric: Metric) -> f64 {
        match metric {
            Metric::FpsMean => per_second(self.frame_ms.mean_ms),
            Metric::FpsLow => per_second(self.frame_ms.p95_ms),
            Metric::FpsMin => per_second(self.frame_ms.max_ms),
            Metric::FrameMean => self.frame_ms.mean_ms,
            Metric::FrameP95 => self.frame_ms.p95_ms,
            Metric::FrameMax => self.frame_ms.max_ms,
            // Not a step's: the tick is the run's, a load a scripted run's.
            Metric::TickMean | Metric::TickP95 | Metric::TickMax | Metric::LoadMs => 0.0,
        }
    }
}

impl Assertion {
    /// The value measured (over several steps the worst one's) and whether
    /// the threshold holds at every step the filter names. A frame metric
    /// on a software adapter is not evaluated: that adapter's frame rate
    /// says nothing about the game.
    pub fn evaluate(&self, tick: &Summary, steps: &[StepReport], software: bool) -> Verdict {
        if !self.metric.is_frame() {
            let value = match self.metric {
                Metric::TickMean => tick.mean_ms,
                Metric::TickP95 => tick.p95_ms,
                _ => tick.max_ms,
            };
            return Verdict {
                value: Some(value),
                passed: Some(self.op.holds(value, self.limit)),
            };
        }
        if software {
            return Verdict {
                value: None,
                passed: None,
            };
        }
        let mut worst: Option<f64> = None;
        for step in steps
            .iter()
            .filter(|s| self.zoom.is_none_or(|f| f.selects(s.zoom)))
        {
            let v = step.value(self.metric);
            worst = Some(match worst {
                None => v,
                Some(w) if self.op.larger_is_worse() => w.max(v),
                Some(w) => w.min(v),
            });
        }
        Verdict {
            value: worst,
            // No step matched: the plan refuses that before the run.
            passed: worst.map(|v| self.op.holds(v, self.limit)),
        }
    }
}

/// What one zoom step gathers while it runs.
#[derive(Debug)]
struct StepAcc {
    zoom: f32,
    tier: DetailTier,
    /// Frames built and handed to the renderer.
    submitted: u32,
    build_ms: Vec<f64>,
    render_ms: Vec<f64>,
    /// When each drawn frame was finished, in order.
    drawn_at: Vec<Instant>,
    soldiers: u32,
    blocks: u32,
}

/// A measured run in progress.
pub struct PerfRun {
    plan: PerfPlan,
    facts: RunFacts,
    steps: Vec<StepAcc>,
    ticks: Vec<TickSample>,
    started: Option<Instant>,
    /// The step the last frame belonged to.
    current: Option<usize>,
}

impl PerfRun {
    pub fn new(plan: PerfPlan, facts: RunFacts) -> Self {
        Self {
            plan,
            facts,
            steps: Vec::new(),
            ticks: Vec::new(),
            started: None,
            current: None,
        }
    }

    /// True for the first frame of a step: the caller then aims the camera
    /// (`scene::battle_focus`), once, so every frame of the step looks at
    /// the same ground.
    pub fn enters(&mut self, step: usize) -> bool {
        let entering = self.current != Some(step);
        self.current = Some(step);
        entering
    }

    pub fn plan(&self) -> &PerfPlan {
        &self.plan
    }

    pub fn has_begun(&self) -> bool {
        self.started.is_some()
    }

    /// Fixes the zoom steps once the camera exists: the sweep's, or one
    /// step at the camera's own zoom.
    pub fn begin(&mut self, camera_zoom: f32, now: Instant) -> anyhow::Result<()> {
        let zooms = if self.plan.zooms.is_empty() {
            vec![camera_zoom]
        } else {
            self.plan.zooms.clone()
        };
        self.plan.check_filters(&zooms)?;
        self.steps = zooms
            .into_iter()
            .map(|zoom| StepAcc {
                zoom,
                tier: DetailTier::Detailed,
                submitted: 0,
                build_ms: Vec::new(),
                render_ms: Vec::new(),
                drawn_at: Vec::new(),
                soldiers: 0,
                blocks: 0,
            })
            .collect();
        self.started = Some(now);
        Ok(())
    }

    /// Ticks each zoom step lasts.
    pub fn share(&self) -> u32 {
        self.plan.ticks / self.steps.len().max(1) as u32
    }

    /// The last measured tick.
    pub fn end_tick(&self) -> u32 {
        self.plan.from_tick + self.plan.ticks
    }

    /// The step a frame that shows `tick` belongs to; `None` once the
    /// measured ticks are over.
    pub fn step_of(&self, tick: u32) -> Option<usize> {
        self.plan.step_at(tick, self.steps.len())
    }

    pub fn zoom(&self, step: usize) -> f32 {
        self.steps[step].zoom
    }

    /// The tag the renderer's samples of a step's frames carry (0 is a
    /// frame outside the measurement).
    pub fn tag(step: usize) -> u32 {
        step as u32 + 1
    }

    /// A frame of `step` was built in `build_ms` and handed over.
    pub fn built(
        &mut self,
        step: usize,
        build_ms: f64,
        tier: DetailTier,
        soldiers: u32,
        blocks: u32,
    ) {
        let s = &mut self.steps[step];
        s.submitted += 1;
        s.build_ms.push(build_ms);
        s.tier = tier;
        s.soldiers = soldiers;
        s.blocks = blocks;
    }

    /// The renderer's account of one frame.
    pub fn rendered(&mut self, tag: u32, at: Instant, render_ms: f64, drawn: bool) {
        let Some(s) = (tag as usize)
            .checked_sub(1)
            .and_then(|i| self.steps.get_mut(i))
        else {
            return;
        };
        if drawn {
            s.render_ms.push(render_ms);
            s.drawn_at.push(at);
        }
    }

    /// The simulation's timing of the ticks it stepped; those outside the
    /// measured range are dropped.
    pub fn tick_samples(&mut self, samples: &[TickSample]) {
        let (from, end) = (self.plan.from_tick, self.end_tick());
        self.ticks
            .extend(samples.iter().filter(|s| s.tick > from && s.tick <= end));
    }

    /// Whether the run has taken far longer than its ticks last: a battle
    /// that stands still (paused, ended, a window that never draws) must
    /// end in an error, not hang.
    pub fn overdue(&self, now: Instant) -> bool {
        let allowed =
            Duration::from_secs_f64(f64::from(self.plan.ticks) * f64::from(TICK_SECONDS) * 10.0)
                + Duration::from_secs(120);
        self.started
            .is_some_and(|t| now.saturating_duration_since(t) > allowed)
    }

    /// Ends the run: the report is built, checked against its schema and
    /// written; the assertions decide the outcome.
    pub fn finish(
        mut self,
        size: (u32, u32),
        adapter: &AdapterDesc,
        out: &mut dyn Write,
    ) -> anyhow::Result<Outcome> {
        let plan = &self.plan;
        self.ticks.sort_by_key(|s| s.tick);
        self.ticks.dedup_by_key(|s| s.tick);
        if self.ticks.len() != plan.ticks as usize {
            anyhow::bail!(
                "{} of the {} measured ticks were timed; the report would not say what it claims",
                self.ticks.len(),
                plan.ticks
            );
        }
        let mut totals: Vec<f64> = self.ticks.iter().map(|s| f64::from(s.total_ms)).collect();
        let tick = Summary::of(&mut totals);
        let share = self.share();
        let mut steps = Vec::with_capacity(self.steps.len());
        for s in &mut self.steps {
            if s.drawn_at.len() < 2 {
                anyhow::bail!(
                    "{} frame(s) were drawn at zoom {} ({} built): nothing to measure there (a hidden or minimised window and a locked screen draw nothing)",
                    s.drawn_at.len(),
                    s.zoom,
                    s.submitted
                );
            }
            let mut intervals: Vec<f64> = s
                .drawn_at
                .windows(2)
                .map(|w| w[1].saturating_duration_since(w[0]).as_secs_f64() * 1000.0)
                .collect();
            let frames = s.drawn_at.len() as u32;
            steps.push(StepReport {
                zoom: f64::from(s.zoom),
                tier: s.tier,
                ticks: share,
                frames,
                skipped: s.submitted.saturating_sub(frames),
                frame_ms: Summary::of(&mut intervals),
                build_ms: (!s.build_ms.is_empty()).then(|| Summary::of(&mut s.build_ms)),
                render_ms: (!s.render_ms.is_empty()).then(|| Summary::of(&mut s.render_ms)),
                soldiers: s.soldiers,
                blocks: s.blocks,
            });
        }
        let software = adapter.kind == AdapterKind::Software;
        let verdicts: Vec<Verdict> = plan
            .asserts
            .iter()
            .map(|a| a.evaluate(&tick, &steps, software))
            .collect();

        let mut report = json!({
            "report_version": 1,
            "engine_version": env!("CARGO_PKG_VERSION"),
            "machine": machine(),
            "scenario": display_path(&self.facts.scenario),
            "seed": self.facts.seed,
            "soldiers": self.facts.soldiers,
            "regiments": self.facts.regiments,
            "from_tick": plan.from_tick,
            "ticks": plan.ticks,
            "threads": self.facts.threads.max(1),
            "sim_thread": self.facts.sim_thread,
            "render_thread": self.facts.render_thread,
            "offscreen": self.facts.offscreen,
            "vsync": self.facts.vsync,
            "size": [size.0, size.1],
            "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
            "tick_ms": spread(&tick, 3),
            "sweep": steps.iter().map(step_json).collect::<Vec<_>>(),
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
        if plan.stages {
            let stages: Vec<Value> = Stage::ALL
                .iter()
                .map(|stage| {
                    let mut ms: Vec<f64> = self
                        .ticks
                        .iter()
                        .map(|s| f64::from(s.stages[stage.index()]))
                        .collect();
                    json!({ "name": stage.name(), "ms": spread(&Summary::of(&mut ms), 4) })
                })
                .collect();
            report["stages"] = Value::Array(stages);
        }
        let problems = il_data::schema::validate_free(REPORT_SCHEMA, &report);
        if !problems.is_empty() {
            anyhow::bail!(
                "the report does not match perf-report.schema.json: {}",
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
            "perf {}: {} soldiers, ticks {}..{}, {} thread(s), {}x{}, {} ({}, {}){}",
            display_path(&self.facts.scenario),
            self.facts.soldiers,
            plan.from_tick + 1,
            self.end_tick(),
            self.facts.threads.max(1),
            size.0,
            size.1,
            adapter.name,
            adapter.backend,
            adapter.kind.label(),
            if self.facts.offscreen {
                ", offscreen"
            } else {
                ""
            },
        )?;
        writeln!(
            out,
            "tick: mean {:.2} ms, p95 {:.2}, max {:.2}",
            tick.mean_ms, tick.p95_ms, tick.max_ms
        )?;
        for s in &steps {
            writeln!(
                out,
                "zoom {} ({}): {} frames, {} skipped, fps mean {:.1} low {:.1} min {:.1}, {} soldiers, {} blocks",
                s.zoom,
                s.tier.label(),
                s.frames,
                s.skipped,
                s.value(Metric::FpsMean),
                s.value(Metric::FpsLow),
                s.value(Metric::FpsMin),
                s.soldiers,
                s.blocks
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
                        "{skipped} frame assertion(s) were not evaluated: {} is a software adapter, and its frame rate says nothing about the game; run on the target machine's GPU",
                        adapter.name
                    ),
                )
                .file(&plan.report),
            ),
            None => Outcome::ok(report),
        })
    }
}

pub(crate) fn rounded(x: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (x * scale).round() / scale
}

pub(crate) fn spread(s: &Summary, places: i32) -> Value {
    json!({
        "mean": rounded(s.mean_ms, places),
        "p95": rounded(s.p95_ms, places),
        "max": rounded(s.max_ms, places),
    })
}

fn step_json(s: &StepReport) -> Value {
    let mut step = json!({
        "zoom": rounded(s.zoom, 3),
        "tier": s.tier.label(),
        "ticks": s.ticks,
        "frames": s.frames,
        "skipped": s.skipped,
        "fps": {
            "mean": rounded(s.value(Metric::FpsMean), 2),
            "low": rounded(s.value(Metric::FpsLow), 2),
            "min": rounded(s.value(Metric::FpsMin), 2),
        },
        "frame_ms": spread(&s.frame_ms, 3),
        "drawn": { "soldiers": s.soldiers, "blocks": s.blocks },
    });
    if let Some(b) = &s.build_ms {
        step["build_ms"] = spread(b, 3);
    }
    if let Some(r) = &s.render_ms {
        step["render_ms"] = spread(r, 3);
    }
    step
}

/// The machine measured: two reports compare only when it is the same.
pub(crate) fn machine() -> Value {
    use sysinfo::{CpuRefreshKind, RefreshKind, System};
    let system =
        System::new_with_specifics(RefreshKind::nothing().with_cpu(CpuRefreshKind::nothing()));
    let cpu = system
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    // The name and the build: "Windows 11 Pro (26200)", "Linux (Ubuntu 24.04) (6.8.0)".
    let os = match (System::long_os_version(), System::kernel_version()) {
        (Some(name), Some(build)) => format!("{name} ({build})"),
        (Some(name), None) => name,
        (None, _) => std::env::consts::OS.to_string(),
    };
    json!({
        "os": os,
        "cpu": cpu,
        "logical_cores": std::thread::available_parallelism().map_or(1, usize::from),
    })
}

/// The battle of a measured run, stepped headless to `--from-tick` and held
/// there, paused, until the first frame is about to be drawn (a window
/// takes a second to open, and the first zoom step must not lose that
/// second's ticks), with what the report says of it.
pub(crate) fn measured_session(
    scenario: &Path,
    regs: Arc<Registries>,
    threads: usize,
    ai: Vec<PlayerId>,
    plan: &PerfPlan,
) -> anyhow::Result<(BattleSession, u64, u32, u32)> {
    let mut session = start_battle(scenario, regs, threads, ai)?;
    let seed = session.setup().map_or(0, |s| s.seed);
    let (soldiers, regiments) = {
        let view = session.world.view();
        (
            view.regiments().map(|r| r.soldier_count).sum(),
            view.regiments().count() as u32,
        )
    };
    let reached = session.step_headless_to(Tick(plan.from_tick));
    if reached.0 < plan.from_tick || session.result().is_some() {
        return Err(bad_argument(format!(
            "--from-tick {}: the battle ended at tick {}",
            plan.from_tick, reached.0
        )));
    }
    session.set_speed(1.0);
    session.set_paused(true);
    Ok((session, seed, soldiers, regiments))
}

/// The error of a battle that ends inside the measured ticks.
pub(crate) fn ended_early(plan: &PerfPlan, tick: u32) -> anyhow::Error {
    bad_argument(format!(
        "the battle ended at tick {tick}, before the {} ticks from tick {} were over; measure fewer ticks or an earlier stretch",
        plan.ticks, plan.from_tick
    ))
}

/// The error of a run that stands still.
pub(crate) fn stood_still(tick: u32) -> anyhow::Error {
    CliError::new(
        ExitClass::Stopped,
        codes::FAILED,
        format!("the measured run stood still at tick {tick}: the battle did not advance in the time its ticks should take ten times over"),
    )
    .into()
}

/// What the offscreen run is given.
pub(crate) struct OffscreenRun<'a> {
    pub scenario: &'a Path,
    pub content_root: &'a Path,
    pub mods: &'a [PathBuf],
    pub threads: usize,
    pub ai: Vec<PlayerId>,
    pub sim_thread: bool,
    pub size: (u32, u32),
    pub adapter: AdapterArg,
    /// `--audio-log`: the measured ticks are heard into this file.
    pub audio_log: Option<&'a Path>,
}

/// `--offscreen --perf-report`: the same measurement with no window. The
/// frames are drawn into the texture as fast as they come and never
/// presented, on the wall clock, so the report measures drawing without a
/// display (Agent Interface Spec §7.3); no UI is built.
pub(crate) fn run_offscreen(
    inputs: &OffscreenRun<'_>,
    plan: PerfPlan,
    out: &mut dyn Write,
) -> anyhow::Result<Outcome> {
    let regs = il_cli::load_registries_with_mods(inputs.content_root, inputs.mods)?;
    let mut renderer = gfx::open_offscreen(inputs.size, inputs.adapter)?;
    let assets_root = inputs.content_root.join("assets");
    let mut atlases = Vec::new();
    for (_, set) in regs.sprite_sets.iter() {
        atlases.push(
            renderer
                .load_atlas(set, &assets_root)
                .with_context(|| format!("loading the sprite sheet of {}", set.id.as_str()))?,
        );
    }
    let block_set = il_render::block_set_index(&regs);
    let (mut session, seed, soldiers, regiments) = measured_session(
        inputs.scenario,
        regs.clone(),
        inputs.threads,
        inputs.ai.clone(),
        &plan,
    )?;
    let screen = Vec2::new(inputs.size.0 as f32, inputs.size.1 as f32);
    if let Some(file) = inputs.audio_log {
        let at_start = BattleFrame::capture(&session.world, FrameDetail::default());
        let tap = AudioTap::new(
            &session.world,
            TapSetup {
                assets_root: &assets_root,
                scenario: Some(inputs.scenario),
                observer: session.observer_side(),
                screen: inputs.size,
                listener: plan.listener(scene::first_camera(&at_start, screen)),
            },
            LogWriter::create(file)?,
        )?;
        session.set_audio_tap(tap);
    }
    let mut run = PerfRun::new(
        plan,
        RunFacts {
            scenario: inputs.scenario.to_path_buf(),
            seed,
            soldiers,
            regiments,
            threads: inputs.threads,
            sim_thread: inputs.sim_thread,
            render_thread: false,
            offscreen: true,
            vsync: false,
        },
    );
    let mut handle = BattleHandle::new_measured(session, inputs.sim_thread);
    renderer.set_terrain(&TerrainMesh::build(handle.view().map(), &regs));
    let tint = il_render::FieldTint::of_battle(handle.view(), &regs);
    let mut camera = scene::first_camera(handle.view(), screen);
    let selected = std::collections::BTreeSet::new();
    let (mut snapshot, mut sprites, mut lines) = (
        RenderSnapshot::default(),
        SpriteScene::default(),
        LineScene::default(),
    );
    // One frame before the clock starts: the first submit carries the
    // sheets to the adapter, which a software one takes a second over
    // (T4-041: a sheet per unit, with its mask), and a run that begins
    // cold would count that against its first zoom step. A window has
    // drawn many frames before its measured ticks.
    renderer
        .render(
            &FrameScene {
                clear: ClearColour::FIELD,
                camera: Some(camera),
                sprites: &sprites,
                lines: &lines,
                fills: None,
                overlay: None,
                tint,
            },
            None,
        )
        .context("drawing the first frame")?;
    renderer.finish().context("waiting for the first frame")?;
    let started = Instant::now();
    run.begin(camera.zoom, started)?;
    handle.set_paused(false);
    loop {
        let now = Instant::now();
        if handle.update(now) {
            run.tick_samples(&handle.frame().tick_samples);
        }
        let tick = handle.view().tick().0;
        let Some(step) = run.step_of(tick) else {
            break;
        };
        if handle.frame().result.is_some() {
            return Err(ended_early(run.plan(), tick));
        }
        if run.overdue(now) {
            return Err(stood_still(tick));
        }
        camera.zoom = run.zoom(step);
        if run.enters(step)
            && let Some(focus) = scene::battle_focus(handle.view())
        {
            camera.center = focus;
        }
        let build_start = Instant::now();
        scene::build_battle_scene(
            &SceneInputs {
                view: handle.view(),
                regs: &regs,
                camera,
                screen,
                alpha: handle.alpha(now),
                time: now.saturating_duration_since(started).as_secs_f32(),
                selected: &selected,
                corpses: handle.corpses(),
                observer_side: handle.observer_side(),
                detail_z1: DETAIL_Z1,
                detail_z2: DETAIL_Z2,
                block_set,
                atlases: &atlases,
                side_colours: handle.side_colours(),
                debug: DebugFlags::default(),
                flow_side: 0,
            },
            &mut snapshot,
            &mut sprites,
            &mut lines,
        );
        let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;
        let render_start = Instant::now();
        let drawn = renderer
            .render(
                &FrameScene {
                    clear: ClearColour::FIELD,
                    camera: Some(camera),
                    sprites: &sprites,
                    lines: &lines,
                    fills: None,
                    overlay: None,
                    tint,
                },
                None,
            )
            .context("drawing a frame")?;
        renderer.finish().context("waiting for the frame")?;
        let at = Instant::now();
        run.built(
            step,
            build_ms,
            snapshot.tier,
            snapshot.counts.visible_soldiers - snapshot.counts.corpses,
            snapshot.counts.blocks,
        );
        run.rendered(
            PerfRun::tag(step),
            at,
            at.saturating_duration_since(render_start).as_secs_f64() * 1000.0,
            drawn,
        );
    }
    // Before the report: the simulation may be a tick or two past the
    // measured ones by now, which the log's listener does not hear.
    let sound = match (inputs.audio_log, handle.call(BattleSession::take_audio_tap)) {
        (Some(file), Some(Some(tap))) => {
            let records = tap
                .finish()
                .with_context(|| format!("writing the sound log {}", file.display()))?;
            Some((file, records))
        }
        _ => None,
    };
    let outcome = run.finish(inputs.size, renderer.adapter(), out)?;
    if let Some((file, records)) = sound {
        writeln!(
            out,
            "sound log: {records} records -> {}",
            display_path(file)
        )?;
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_cli::output::classify;

    fn refused(text: &str) -> String {
        let err = parse_assert(text).expect_err(text);
        assert_eq!(classify(&err, &[]).class, ExitClass::Stopped, "{text}");
        err.to_string()
    }

    #[test]
    fn the_grammar_reads_the_specs_examples() {
        let a = parse_assert("tick_ms.p95 <= 50").unwrap();
        assert_eq!((a.metric, a.op, a.limit), (Metric::TickP95, Cmp::Le, 50.0));
        assert_eq!(a.zoom, None);
        assert_eq!(a.expr, "tick_ms.p95 <= 50");

        let a = parse_assert("fps.min>=30").unwrap();
        assert_eq!((a.metric, a.op, a.limit), (Metric::FpsMin, Cmp::Ge, 30.0));
        assert_eq!(a.expr, "fps.min >= 30", "one spelling in the report");

        let a = parse_assert("  fps.mean@<=4   >=  60 ").unwrap();
        assert_eq!(a.metric, Metric::FpsMean);
        assert_eq!(
            a.zoom,
            Some(ZoomFilter {
                op: ZoomOp::Le,
                value: 4.0
            })
        );
        assert_eq!(a.expr, "fps.mean@<=4 >= 60");

        let a = parse_assert("frame_ms.max@12.5 < 33.4").unwrap();
        assert_eq!((a.metric, a.op, a.limit), (Metric::FrameMax, Cmp::Lt, 33.4));
        assert_eq!(a.zoom.unwrap().op, ZoomOp::Eq);
        assert_eq!(a.expr, "frame_ms.max@12.5 < 33.4");
        assert_eq!(
            parse_assert("fps.low@>=24 > 0").unwrap().zoom.unwrap().op,
            ZoomOp::Ge
        );

        // Every metric of the schema has its name, and every spelling the
        // parser writes matches the schema's own pattern for `expr`.
        let schema: Value = serde_json::from_str(REPORT_SCHEMA).unwrap();
        let metrics = schema["$defs"]["assert"]["properties"]["metric"]["enum"]
            .as_array()
            .unwrap();
        // (`load_ms` is the load report's, of a scripted run: T5-054.)
        let names: Vec<&str> = Metric::ALL
            .iter()
            .filter(|m| **m != Metric::LoadMs)
            .map(|m| m.name())
            .collect();
        assert_eq!(
            parse_assert("load_ms <= 10000").unwrap().metric,
            Metric::LoadMs
        );
        assert!(
            parse_assert("load_ms@4 <= 10000").is_err(),
            "a load has no zoom"
        );
        assert_eq!(
            metrics
                .iter()
                .map(|m| m.as_str().unwrap())
                .collect::<Vec<_>>(),
            names
        );
    }

    #[test]
    fn what_is_not_the_grammar_is_the_lines_fault() {
        for (text, why) in [
            ("", "no metric"),
            ("fps >= 30", "no metric"),
            ("fps.median >= 30", "no metric"),
            ("tick_ms.p95@4 <= 50", "tick metric takes no zoom"),
            ("fps.min@ >= 30", "no number"),
            ("fps.min@1 >= 30", "outside 2 to 96"),
            ("fps.min@200 >= 30", "outside 2 to 96"),
            ("fps.min 30", "no comparison"),
            ("fps.min == 30", "no comparison"),
            ("fps.min >=", "no number"),
            ("fps.min >= -3", "no number"),
            ("fps.min >= 30.", "no number"),
            ("fps.min >= 1e3", "something follows"),
            ("fps.min >= 30 fps", "something follows"),
        ] {
            let message = refused(text);
            assert!(message.contains("--assert"), "{text}: {message}");
            let _ = why;
        }
    }

    fn args(line: &[&str]) -> PerfArgs {
        use clap::Parser;
        #[derive(Parser)]
        struct Line {
            #[command(flatten)]
            perf: PerfArgs,
        }
        Line::try_parse_from(std::iter::once("perf").chain(line.iter().copied()))
            .expect("the line parses")
            .perf
    }

    #[test]
    fn a_plan_shares_its_ticks_among_the_zoom_steps() {
        assert!(PerfPlan::from_args(&args(&[])).unwrap().is_none());
        let plan = PerfPlan::from_args(&args(&["--perf-report", "r.json"]))
            .unwrap()
            .unwrap();
        assert_eq!((plan.from_tick, plan.ticks), (0, DEFAULT_TICKS));
        assert!(plan.zooms.is_empty() && plan.asserts.is_empty() && !plan.stages);

        let plan = PerfPlan::from_args(&args(&[
            "--perf-report",
            "r.json",
            "--from-tick",
            "2100",
            "--ticks",
            "1200",
            "--zoom-sweep",
            "96,24,12,8,4,2",
            "--stages",
            "--assert",
            "fps.mean@<=4 >= 60",
            "--assert",
            "tick_ms.mean <= 50",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(plan.zooms, [96.0, 24.0, 12.0, 8.0, 4.0, 2.0]);
        assert_eq!(plan.asserts.len(), 2);
        let mut run = PerfRun::new(plan, facts());
        run.begin(13.0, Instant::now()).unwrap();
        assert_eq!(run.share(), 200);
        assert_eq!(run.end_tick(), 3300);
        assert_eq!(run.step_of(2100), Some(0));
        assert_eq!(run.step_of(2299), Some(0));
        assert_eq!(run.step_of(2300), Some(1));
        assert_eq!(run.step_of(3299), Some(5));
        assert_eq!(run.step_of(3300), None);
        assert_eq!(run.zoom(4), 4.0);
        // A step is entered once: that is when the camera is aimed.
        assert!(run.enters(0) && !run.enters(0) && run.enters(1) && !run.enters(1));

        for (line, why) in [
            (
                &["--perf-report", "r", "--ticks", "0"][..],
                "at least one tick",
            ),
            (
                &[
                    "--perf-report",
                    "r",
                    "--ticks",
                    "100",
                    "--zoom-sweep",
                    "4,8,12",
                ],
                "shared equally",
            ),
            (&["--perf-report", "r", "--zoom-sweep", "1"], "outside"),
            (&["--perf-report", "r", "--zoom-sweep", "97"], "outside"),
            (&["--perf-report", "r", "--assert", "fps > x"], "--assert"),
            (
                &[
                    "--perf-report",
                    "r",
                    "--zoom-sweep",
                    "8,12",
                    "--assert",
                    "fps.min@<=4 >= 30",
                ],
                "no zoom step matches",
            ),
        ] {
            let err = PerfPlan::from_args(&args(line)).expect_err(why);
            assert_eq!(classify(&err, &[]).class, ExitClass::Stopped, "{line:?}");
            assert!(err.to_string().contains(why), "{line:?}: {err}");
        }
        // Without a sweep the one step is the camera's: the filter is
        // checked when the camera is known.
        let plan = PerfPlan::from_args(&args(&[
            "--perf-report",
            "r",
            "--assert",
            "fps.min@<=4 >= 30",
        ]))
        .unwrap()
        .unwrap();
        let mut run = PerfRun::new(plan, facts());
        let err = run
            .begin(13.0, Instant::now())
            .expect_err("zoom 13 is above 4");
        assert_eq!(classify(&err, &[]).class, ExitClass::Stopped);
    }

    fn facts() -> RunFacts {
        RunFacts {
            scenario: PathBuf::from("tests/scenarios/x.json5"),
            seed: 7,
            soldiers: 300,
            regiments: 6,
            threads: 1,
            sim_thread: true,
            render_thread: false,
            offscreen: true,
            vsync: false,
        }
    }

    fn step(zoom: f64, mean: f64, p95: f64, max: f64) -> StepReport {
        StepReport {
            zoom,
            tier: DetailTier::Reduced,
            ticks: 10,
            frames: 100,
            skipped: 0,
            frame_ms: Summary {
                mean_ms: mean,
                p95_ms: p95,
                max_ms: max,
            },
            build_ms: None,
            render_ms: None,
            soldiers: 1,
            blocks: 0,
        }
    }

    #[test]
    fn an_assertion_holds_at_every_step_its_filter_names() {
        let tick = Summary {
            mean_ms: 20.0,
            p95_ms: 40.0,
            max_ms: 60.0,
        };
        // 100 FPS at zoom 24, 50 at zoom 4, 25 at zoom 2 (means).
        let steps = [
            step(24.0, 10.0, 12.5, 20.0),
            step(4.0, 20.0, 25.0, 40.0),
            step(2.0, 40.0, 50.0, 100.0),
        ];
        let verdict = |text: &str, software: bool| {
            parse_assert(text)
                .unwrap()
                .evaluate(&tick, &steps, software)
        };
        let v = verdict("tick_ms.p95 <= 50", false);
        assert_eq!((v.value, v.passed), (Some(40.0), Some(true)));
        assert_eq!(verdict("tick_ms.max < 60", false).passed, Some(false));
        assert_eq!(verdict("tick_ms.mean > 19.9", true).passed, Some(true));

        // Every step: the worst is the slowest.
        let v = verdict("fps.mean >= 30", false);
        assert_eq!((v.value, v.passed), (Some(25.0), Some(false)));
        // Only the steps at or below zoom 4.
        let v = verdict("fps.mean@<=4 >= 25", false);
        assert_eq!((v.value, v.passed), (Some(25.0), Some(true)));
        // Only the step at zoom 4, and at or above it.
        assert_eq!(verdict("fps.mean@4 >= 50", false).value, Some(50.0));
        assert_eq!(verdict("fps.mean@>=4 >= 60", false).value, Some(50.0));
        assert_eq!(verdict("fps.low@24 >= 80", false).passed, Some(true));
        assert_eq!(verdict("fps.min@24 > 50", false).passed, Some(false));
        // An upper bound's worst value is the largest.
        let v = verdict("frame_ms.p95 <= 33.4", false);
        assert_eq!((v.value, v.passed), (Some(50.0), Some(false)));
        assert_eq!(verdict("frame_ms.max@>=4 <= 40", false).passed, Some(true));

        // A software adapter: frame metrics are not evaluated, tick ones are.
        let v = verdict("fps.mean >= 30", true);
        assert_eq!((v.value, v.passed), (None, None));
        assert_eq!(verdict("frame_ms.mean <= 1", true).passed, None);
        assert_eq!(verdict("tick_ms.p95 <= 50", true).passed, Some(true));
    }

    /// A run fed by hand: 4 ticks, two zoom steps, frames 10 ms apart.
    fn fed(asserts: &[&str], dir: &str) -> (PerfRun, PathBuf) {
        let report = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join("perf_unit")
            .join(dir)
            .join("report.json");
        let _ = std::fs::remove_file(&report);
        let mut line = vec![
            "--perf-report".to_string(),
            report.to_str().unwrap().to_string(),
            "--from-tick".into(),
            "100".into(),
            "--ticks".into(),
            "4".into(),
            "--zoom-sweep".into(),
            "24,4".into(),
            "--stages".into(),
        ];
        for a in asserts {
            line.push("--assert".into());
            line.push((*a).to_string());
        }
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let plan = PerfPlan::from_args(&args(&line)).unwrap().unwrap();
        let mut run = PerfRun::new(plan, facts());
        let t0 = Instant::now();
        run.begin(13.0, t0).unwrap();
        let samples: Vec<TickSample> = (99..=106)
            .map(|tick| TickSample {
                tick,
                total_ms: 5.0 + (tick - 99) as f32,
                stages: [0.25; Stage::COUNT],
            })
            .collect();
        // Fed twice over, as an unread frame's history reaches the next.
        run.tick_samples(&samples[..5]);
        run.tick_samples(&samples[3..]);
        for step in 0..2 {
            for frame in 0..5u32 {
                run.built(step, 1.5, DetailTier::Reduced, 40 + frame, step as u32);
                let at = t0 + Duration::from_millis(u64::from(step as u32 * 1000 + frame * 10));
                // The third frame of the second step is built and never drawn.
                run.rendered(PerfRun::tag(step), at, 2.0, !(step == 1 && frame == 2));
            }
        }
        // A frame outside the measurement is nobody's.
        run.rendered(0, t0, 9.0, true);
        run.rendered(7, t0, 9.0, true);
        (run, report)
    }

    fn adapter(kind: AdapterKind) -> AdapterDesc {
        AdapterDesc {
            name: "Test Adapter".to_string(),
            backend: "vulkan",
            kind,
        }
    }

    #[test]
    fn a_finished_run_writes_a_report_its_schema_accepts() {
        let (run, path) = fed(
            &["tick_ms.max <= 12", "fps.mean >= 60", "fps.min@4 >= 60"],
            "gpu",
        );
        let mut text = Vec::new();
        let outcome = run
            .finish((640, 400), &adapter(AdapterKind::Gpu), &mut text)
            .unwrap();
        // fps.min at zoom 4 is 50: the undrawn frame left a 20 ms gap.
        assert_eq!(outcome.class, ExitClass::GameFault);
        assert_eq!(outcome.diagnostics.len(), 1);
        assert_eq!(outcome.diagnostics[0].code, "check.perf_threshold");
        let report: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            report, outcome.data,
            "the file is what the envelope carries"
        );
        assert!(il_data::schema::validate_free(REPORT_SCHEMA, &report).is_empty());
        // Ticks 101 to 104 took 7, 8, 9 and 10 ms.
        assert_eq!(
            report["tick_ms"],
            json!({ "mean": 8.5, "p95": 10.0, "max": 10.0 })
        );
        assert_eq!(report["stages"].as_array().unwrap().len(), Stage::COUNT);
        assert_eq!(report["stages"][0]["name"], "ApplyCommands");
        assert_eq!(report["stages"][0]["ms"]["mean"], 0.25);
        let sweep = report["sweep"].as_array().unwrap();
        assert_eq!(sweep.len(), 2);
        assert_eq!(sweep[0]["zoom"], 24.0);
        assert_eq!(sweep[0]["ticks"], 2);
        assert_eq!(
            (&sweep[0]["frames"], &sweep[0]["skipped"]),
            (&json!(5), &json!(0))
        );
        assert_eq!(
            sweep[0]["fps"],
            json!({ "mean": 100.0, "low": 100.0, "min": 100.0 })
        );
        assert_eq!(sweep[0]["build_ms"]["mean"], 1.5);
        assert_eq!(sweep[0]["render_ms"]["max"], 2.0);
        assert_eq!(sweep[0]["drawn"], json!({ "soldiers": 44, "blocks": 0 }));
        assert_eq!(
            (&sweep[1]["frames"], &sweep[1]["skipped"]),
            (&json!(4), &json!(1))
        );
        assert_eq!(sweep[1]["fps"]["min"], 50.0);
        assert_eq!(sweep[1]["frame_ms"]["max"], 20.0);
        let asserts = report["asserts"].as_array().unwrap();
        assert_eq!(asserts[0]["passed"], true);
        assert_eq!(asserts[0]["value"], 10.0);
        assert_eq!(asserts[1]["passed"], true);
        assert_eq!(asserts[2]["passed"], false);
        assert_eq!(asserts[2]["zoom"], json!({ "op": "=", "value": 4.0 }));
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.contains("assert fps.min@4 >= 60: 50.00, FAILED"),
            "{text}"
        );
        assert!(
            text.contains("zoom 24 (reduced): 5 frames, 0 skipped"),
            "{text}"
        );
    }

    #[test]
    fn a_software_adapter_leaves_frame_assertions_unevaluated() {
        let (run, path) = fed(&["tick_ms.max <= 12", "fps.mean >= 60"], "software");
        let outcome = run
            .finish((640, 400), &adapter(AdapterKind::Software), &mut Vec::new())
            .unwrap();
        assert_eq!(outcome.class, ExitClass::CapabilityMissing);
        assert_eq!(outcome.diagnostics[0].code, "cli.capability_missing");
        assert!(path.is_file(), "the report is written in every case");
        let asserts = &outcome.data["asserts"];
        assert_eq!(asserts[0]["passed"], true);
        assert_eq!(asserts[1]["passed"], Value::Null);
        assert_eq!(asserts[1]["value"], Value::Null);
        assert_eq!(outcome.data["adapter"]["kind"], "software");

        // A failed tick assertion outranks the missing capability.
        let (run, _) = fed(&["tick_ms.max <= 9", "fps.mean >= 60"], "software_failed");
        let outcome = run
            .finish((640, 400), &adapter(AdapterKind::Software), &mut Vec::new())
            .unwrap();
        assert_eq!(outcome.class, ExitClass::GameFault);
        assert_eq!(outcome.diagnostics[0].code, "check.perf_threshold");

        // No assertion, or only tick ones: a software adapter is no fault.
        let (run, _) = fed(&["tick_ms.max <= 12"], "software_ticks");
        let outcome = run
            .finish((640, 400), &adapter(AdapterKind::Software), &mut Vec::new())
            .unwrap();
        assert_eq!(outcome.class, ExitClass::Ok);
    }

    #[test]
    fn a_run_that_measured_nothing_is_an_error_not_a_pass() {
        // A zoom step without two drawn frames.
        let (mut run, path) = fed(&[], "undrawn");
        run.steps[0].drawn_at.truncate(1);
        let err = run
            .finish((640, 400), &adapter(AdapterKind::Gpu), &mut Vec::new())
            .expect_err("one frame gives no interval");
        assert!(err.to_string().contains("zoom 24"), "{err}");
        assert!(!path.exists(), "no report of nothing");
        // A tick the simulation never timed.
        let (mut run, _) = fed(&[], "untimed");
        run.ticks.retain(|s| s.tick != 102);
        let err = run
            .finish((640, 400), &adapter(AdapterKind::Gpu), &mut Vec::new())
            .expect_err("three of four ticks");
        assert!(err.to_string().contains("3 of the 4"), "{err}");
        // A run far past its time is overdue.
        let (run, _) = fed(&[], "overdue");
        let t = run.started.unwrap();
        assert!(!run.overdue(t + Duration::from_secs(60)));
        assert!(run.overdue(t + Duration::from_secs(200)));
    }
}
