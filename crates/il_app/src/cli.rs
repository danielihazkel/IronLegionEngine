//! The application's command line and its exit codes (TDD §15, Agent
//! Interface Spec §5.1): 0 the command did its job, 1 a fault in the game's
//! files, 2 anything else that stopped it, 3 a capability this machine
//! lacks. The codes and the error classes are `il_cli`'s, so the two tools
//! answer alike.

use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use il_cli::codes;
use il_cli::output::{
    CliError, DiagnosticOut, Envelope, ExitClass, Outcome, bad_argument, classify, stopped,
};
use winit::event_loop::EventLoop;

use crate::app::{App, Flow, Launch, start_battle};
use crate::audio_log::LogWriter;
use crate::campaign_perf::{self, CampaignPerfArgs, CampaignPerfPlan, CampaignPerfRun};
use crate::gfx::{self, AdapterArg};
use crate::perf::{self, OffscreenRun, PerfArgs, PerfPlan, PerfRun, RunFacts};
use crate::script::{self, ScriptRun};
use crate::shot::{self, ShotArgs};
use crate::sim_thread::BattleHandle;
use crate::state::{AppState, MenuState};
use crate::{load_registries, replay_io, settings};

#[derive(Parser, Debug)]
#[command(
    name = "il_app",
    version,
    about = "Iron Legion Engine",
    args_conflicts_with_subcommands = true
)]
pub(crate) struct Args {
    /// A command that needs no window; without one the application opens.
    #[command(subcommand)]
    command: Option<Sub>,
    /// A `BattleSetup` scenario file in JSON5; without it the main menu opens.
    scenario: Option<PathBuf>,
    /// Mod root holding `mod.json5`, `content/` and `assets/`.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod folder to load after the game; repeatable (T1-082).
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Folder the main menu lists scenario files from. Left out: the
    /// content root's `scenarios` when it has one (a game's own), else
    /// `tests/scenarios` (the flagship's).
    #[arg(long)]
    scenarios_dir: Option<PathBuf>,
    /// Simulation worker threads (`1` = single-threaded executor); the
    /// settings file's value when absent (T2-091).
    #[arg(long)]
    threads: Option<usize>,
    /// The settings file (T2-091); default `%APPDATA%\IronLegion\settings.json5`
    /// (or `$XDG_CONFIG_HOME` / `~/.config`), the working directory without one.
    #[arg(long)]
    settings: Option<PathBuf>,
    /// Render 32,768 synthetic sprites with vsync off, print the frame time,
    /// exit (T1-051 acceptance test).
    #[arg(long)]
    bench_sprites: bool,
    /// Show localisation keys instead of strings (REQ-LOC-001 check).
    #[arg(long)]
    show_keys: bool,
    /// Hand this player's sides to the engine AI at tick 1 (repeatable;
    /// T2-081): `--ai 1` makes any two-player scenario a fight against it.
    #[arg(long = "ai")]
    ai: Vec<u8>,
    /// Start with the master volume at 0 (T2-100); the settings file is
    /// not changed.
    #[arg(long)]
    mute: bool,
    /// Watch a recorded battle (`.ilrp`) instead of playing one (T2-101):
    /// no orders are taken; the title reports the hash check.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// Where replays are written at the end of every battle (T2-101);
    /// the settings file's `replays_dir` (default `replays`) when absent.
    #[arg(long)]
    replays_dir: Option<PathBuf>,
    /// Where the quick save lives (`quick.ilsv`; Ctrl+S / Ctrl+L, T2-101);
    /// the settings file's `saves_dir` (default `saves`) when absent.
    #[arg(long)]
    saves_dir: Option<PathBuf>,
    /// Keep the renderer on the main thread instead of the render thread
    /// (T3-030): for debugging, or a machine whose surface must stay there.
    #[arg(long)]
    single_thread_render: bool,
    /// Step the sim on the main thread instead of the sim thread (T3-032):
    /// for debugging and timing comparisons.
    #[arg(long)]
    single_thread_sim: bool,
    #[command(flatten)]
    perf: PerfArgs,
    #[command(flatten)]
    campaign: CampaignPerfArgs,
    /// In a campaign: let the engine factions' choices be shown over the
    /// map (the `debug_ai` key turns the overlay on). The window's title
    /// says that the view is not the fair one.
    #[arg(long, requires = "campaign")]
    debug_view: bool,
    /// Run with no window, drawing into a texture (Agent Interface Spec §7).
    /// Until the scripted application exists (T4-031) only a measured run
    /// (`--perf-report`) runs this way; it runs on Linux too.
    #[arg(long)]
    offscreen: bool,
    /// The window's inner size or the offscreen texture's, `WIDTHxHEIGHT`
    /// in pixels (default 1280x800).
    #[arg(long)]
    size: Option<String>,
    /// The graphics adapter an offscreen run draws on; a window takes the
    /// system's.
    #[arg(long, value_enum, default_value_t)]
    adapter: AdapterArg,
    /// Write the sound log here (Agent Interface Spec §7.4): every decision
    /// of the sound router as a JSON line, with or without an audio device.
    /// In a window the log follows the frames drawn; with `--offscreen` it
    /// follows the measured ticks and is the same on every run.
    #[arg(long, value_name = "FILE")]
    audio_log: Option<PathBuf>,
    /// A measured run or a script prints one JSON envelope on standard
    /// output (Agent Interface Spec §5.1); its text goes to standard error.
    #[arg(long)]
    json: bool,
    /// Run an application script (T4-031, Agent Interface Spec §7.2): a
    /// file of steps performed through the input a player's mouse and
    /// keys make. With `--offscreen` there is no window, the frames have a
    /// fixed length and the run repeats; in a window it runs in real time,
    /// to be watched.
    #[arg(long, value_name = "FILE")]
    script: Option<PathBuf>,
    /// Where a script's captures and widget trees go (default
    /// `target/app_script/<script's name>`), and its settings file,
    /// replays and saves unless those are named.
    #[arg(long, value_name = "DIR", requires = "script")]
    out: Option<PathBuf>,
}

/// The commands that run without a window (Agent Interface Spec §7).
#[derive(clap::Subcommand, Debug)]
enum Sub {
    /// Draw a battle at a tick into a PNG with a sidecar that says what was
    /// drawn (T4-030): a scenario or a replay at `--tick`, or every entry of
    /// a `--list`.
    Shot(ShotArgs),
}

impl Args {
    /// The folder of scenario files: the one named, else the content
    /// root's own, else the flagship's (T4-012).
    fn scenarios_dir(&self) -> PathBuf {
        if let Some(dir) = &self.scenarios_dir {
            return dir.clone();
        }
        let own = self.content_root.join("scenarios");
        if own.is_dir() {
            own
        } else {
            PathBuf::from("tests/scenarios")
        }
    }

    /// The paths the line names, for a "not found" diagnostic to point at.
    fn inputs(&self) -> Vec<PathBuf> {
        let mut inputs: Vec<PathBuf> = self.replay.iter().chain(&self.scenario).cloned().collect();
        inputs.push(self.content_root.clone());
        inputs.extend(self.mods.iter().cloned());
        inputs
    }
}

/// The whole command line as clap holds it, for the tests that hold a
/// document to it (T4-060): the agent guide names every flag, and every
/// `il_app` line it shows parses.
pub fn command() -> clap::Command {
    use clap::CommandFactory;
    Args::command()
}

/// Runs the application on a command line (the first item is the program
/// name) and returns the process exit code. A line clap refuses exits 2;
/// `--help` and `--version` exit 0.
pub fn main_from<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let line: Vec<OsString> = args.into_iter().map(Into::into).collect();
    let args = match Args::try_parse_from(&line) {
        Ok(args) => args,
        // The flag is looked for by hand: the line it stands on did not parse.
        Err(e) => return usage_error(&e, line.iter().skip(1).any(|a| a == "--json")),
    };
    match &args.command {
        Some(Sub::Shot(shot)) => {
            let result = if shot.json {
                shot::run(shot, &mut std::io::stderr().lock())
            } else {
                shot::run(shot, &mut std::io::stdout().lock())
            };
            finish("shot", shot.json, result, &shot.inputs())
        }
        None => {
            // A measured run ends as a command does, with an outcome.
            let measured = args.perf.perf_report.is_some() || args.offscreen;
            // The envelope's command: a script's run, or a measured one.
            let name = if args.script.is_some() {
                "script"
            } else {
                "perf"
            };
            let as_command = measured || args.script.is_some();
            match run_application(&args) {
                Ok(None) => ExitClass::Ok.code(),
                Ok(Some(outcome)) => finish(name, args.json, Ok(outcome), &args.inputs()),
                Err(e) if as_command => finish(name, args.json, Err(e), &args.inputs()),
                Err(e) => {
                    // The words `main` returning the error used to print.
                    eprintln!("Error: {e:?}");
                    classify(&e, &args.inputs()).class.code()
                }
            }
        }
    }
}

/// A command's end as `il_cli` ends one: an error is classified into its
/// exit code, and with `--json` standard output carries exactly one envelope
/// (the command's own text went to standard error).
fn finish(name: &str, json: bool, result: anyhow::Result<Outcome>, inputs: &[PathBuf]) -> u8 {
    let outcome = result.unwrap_or_else(|e| {
        eprintln!("Error: {e:?}");
        classify(&e, inputs)
    });
    let class = outcome.class;
    if json {
        print!("{}", Envelope::new(name, outcome).to_text());
    }
    class.code()
}

/// A command line clap refused. Help and version are not errors; anything
/// else exits 2, with an envelope when `--json` was on the line.
fn usage_error(e: &clap::Error, json: bool) -> u8 {
    use clap::error::ErrorKind;
    let _ = e.print();
    if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
        return ExitClass::Ok.code();
    }
    if json {
        let text = e.to_string();
        let first = text
            .lines()
            .next()
            .unwrap_or("the command line does not parse");
        let message = first.strip_prefix("error: ").unwrap_or(first);
        let outcome = Outcome::failed(
            ExitClass::Stopped,
            serde_json::Value::Null,
            DiagnosticOut::error(codes::USAGE, message),
        );
        print!("{}", Envelope::new("il_app", outcome).to_text());
    }
    ExitClass::Stopped.code()
}

/// A folder named on the command line must exist (exit code 2): the loader
/// skips a missing mod folder by design, which would turn a mistyped root
/// into a list of content errors.
pub(crate) fn require_dirs<'a>(dirs: impl IntoIterator<Item = &'a PathBuf>) -> anyhow::Result<()> {
    for dir in dirs {
        if !dir.is_dir() {
            return Err(CliError::new(
                ExitClass::Stopped,
                codes::NOT_FOUND,
                format!("no such folder: {}", dir.display()),
            )
            .file(dir)
            .into());
        }
    }
    Ok(())
}

/// A campaign map's measured run (T5-050): frames, with no window.
fn run_campaign_perf(
    args: &Args,
    map: &str,
    report: &std::path::Path,
    size: Option<(u32, u32)>,
) -> anyhow::Result<Outcome> {
    if args.scenario.is_some()
        || args.replay.is_some()
        || args.script.is_some()
        || args.bench_sprites
        || args.perf.from_tick.is_some()
        || args.perf.ticks.is_some()
        || args.perf.stages
        || args.audio_log.is_some()
        || !args.ai.is_empty()
    {
        return Err(bad_argument(
            "--perf-report --campaign measures a campaign map and no battle: beside it only \
             --turn, --faction, --seed, --frames, --zoom-sweep, --assert, --size, --adapter, \
             --content-root, --mod and --json are taken",
        ));
    }
    if !args.offscreen {
        return Err(bad_argument(
            "a campaign map is measured with no window: add --offscreen (the application has no campaign screen to open one on yet)",
        ));
    }
    let plan = CampaignPerfPlan::new(
        &args.campaign,
        map,
        report,
        &args.perf.zoom_sweep,
        &args.perf.asserts,
    )?;
    require_dirs(std::iter::once(&args.content_root).chain(&args.mods))?;
    let run = CampaignPerfRun {
        content_root: &args.content_root,
        mods: &args.mods,
        size: size.unwrap_or(gfx::DEFAULT_SIZE),
        adapter: args.adapter,
    };
    if args.json {
        campaign_perf::run_offscreen(&run, &plan, &mut std::io::stderr().lock())
    } else {
        campaign_perf::run_offscreen(&run, &plan, &mut std::io::stdout().lock())
    }
}

/// The line without a subcommand: the window, or a measured run with or
/// without one. `Some` is the outcome of a measured run.
fn run_application(args: &Args) -> anyhow::Result<Option<Outcome>> {
    let size = args.size.as_deref().map(gfx::parse_size).transpose()?;
    if let (Some(map), Some(report), None) = (
        &args.campaign.campaign,
        &args.perf.perf_report,
        &args.script,
    ) {
        return run_campaign_perf(args, map, report, size).map(Some);
    }
    if args.campaign.campaign.is_some() {
        // The line is held to what a campaign takes before anything loads.
        if args.scenario.is_some() || args.replay.is_some() || args.bench_sprites {
            return Err(bad_argument(
                "--campaign starts a campaign; a scenario, a replay or the sprite bench is another run",
            ));
        }
        if args.campaign.turn.is_some() || args.campaign.frames.is_some() {
            return Err(bad_argument(
                "--turn and --frames belong to a measured run of a campaign map (--perf-report); a campaign you play starts at its first turn",
            ));
        }
        if args.campaign.faction.is_none() {
            return Err(bad_argument(
                "--campaign needs --faction, the faction you play (e.g. --faction rome:rome)",
            ));
        }
    }
    if let Some(path) = &args.script {
        if args.bench_sprites {
            return Err(bad_argument(
                "--script drives the application; the sprite bench takes no script",
            ));
        }
        // T5-054: with a script, --perf-report is the load report.
        let load = crate::load_report::LoadPlan::from_args(&args.perf)?;
        return run_script(args, path, size, load.as_ref()).map(Some);
    }
    let plan = PerfPlan::from_args(&args.perf)?;
    if args.json && plan.is_none() {
        return Err(bad_argument(
            "--json prints the outcome of a measured run (--perf-report) or of a script (--script)",
        ));
    }
    if let Some(plan) = &plan {
        if args.replay.is_some() {
            return Err(bad_argument(
                "--perf-report measures a scenario, not a replay",
            ));
        }
        if args.scenario.is_none() {
            return Err(bad_argument("--perf-report needs a scenario to measure"));
        }
        if args.bench_sprites {
            return Err(bad_argument(
                "--perf-report and --bench-sprites are two measurements; ask for one",
            ));
        }
        // Before the battle is stepped to `--from-tick`, which can take long.
        let _ = plan;
    }
    if args.offscreen {
        let (Some(plan), Some(scenario)) = (plan, args.scenario.as_ref()) else {
            return Err(bad_argument(
                "--offscreen runs a measured run (--perf-report with a scenario) or a script (--script)",
            ));
        };
        require_dirs(std::iter::once(&args.content_root).chain(&args.mods))?;
        let threads = match (args.threads, &args.settings) {
            (Some(n), _) => n,
            (None, Some(path)) => settings::load(path).0.threads,
            (None, None) => settings::Settings::default().threads,
        };
        let run = OffscreenRun {
            scenario,
            content_root: &args.content_root,
            mods: &args.mods,
            threads,
            ai: args.ai.iter().map(|p| il_core::PlayerId(*p)).collect(),
            sim_thread: !args.single_thread_sim,
            size: size.unwrap_or(gfx::DEFAULT_SIZE),
            adapter: args.adapter,
            audio_log: args.audio_log.as_deref(),
        };
        let outcome = if args.json {
            perf::run_offscreen(&run, plan, &mut std::io::stderr().lock())
        } else {
            perf::run_offscreen(&run, plan, &mut std::io::stdout().lock())
        };
        return outcome.map(Some);
    }
    if args.adapter != AdapterArg::Auto {
        return Err(bad_argument(
            "--adapter chooses the adapter of an offscreen run; a window takes the system's",
        ));
    }
    run_windowed(args, plan, size)
}

/// The campaign a line starts the application in (T5-051): `--campaign MAP
/// --faction F [--seed S]`, the faction the player's and every other the
/// engine's.
fn campaign_state(
    args: &Args,
    regs: &std::sync::Arc<il_data::Registries>,
) -> anyhow::Result<AppState> {
    let id = |flag: &str, text: &str| {
        il_data::ContentId::new(text).map_err(|e| bad_argument(format!("{flag} {text:?}: {e}")))
    };
    let map = args.campaign.campaign.as_deref().unwrap_or_default();
    let faction = args.campaign.faction.as_deref().unwrap_or_default();
    let session = crate::campaign::CampaignSession::start(
        regs.clone(),
        &id("--campaign", map)?,
        &id("--faction", faction)?,
        args.campaign
            .seed
            .unwrap_or(crate::campaign_shot::DEFAULT_SEED),
        args.debug_view,
    )
    .map_err(|e| bad_argument(format!("{e:#}")))?;
    Ok(AppState::Campaign(Box::new(session)))
}

/// The application driven by a script (T4-031): without a window when
/// `--offscreen` is given, else in one. The outcome says how far the script
/// came; a step that failed is exit code 1.
fn run_script(
    args: &Args,
    path: &std::path::Path,
    size: Option<(u32, u32)>,
    load: Option<&crate::load_report::LoadPlan>,
) -> anyhow::Result<Outcome> {
    let file = script::load(path)?;
    let size = size.unwrap_or_else(|| file.size());
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "script".to_string());
    let out = args
        .out
        .clone()
        .unwrap_or_else(|| PathBuf::from("target/app_script").join(stem));
    if !args.offscreen {
        if !cfg!(windows) {
            return Err(CliError::new(
                ExitClass::CapabilityMissing,
                codes::CAPABILITY_MISSING,
                "a script in a window runs on Windows only; add --offscreen to run it without one",
            )
            .into());
        }
        if args.adapter != AdapterArg::Auto {
            return Err(bad_argument(
                "--adapter chooses the adapter of an offscreen run; a window takes the system's",
            ));
        }
    }
    require_dirs(std::iter::once(&args.content_root).chain(&args.mods))?;
    let (regs, hot_reload) = load_registries(&args.content_root, &args.mods)?;
    regs.locale.set_show_keys(args.show_keys);
    if file.locale() != regs.locale.language() {
        return Err(CliError::new(
            ExitClass::GameFault,
            codes::APP_SCRIPT_INVALID,
            format!(
                "the script asks for the locale {:?} and the game is shown in {:?} (it has: {})",
                file.locale(),
                regs.locale.language(),
                regs.locale.languages().collect::<Vec<_>>().join(", ")
            ),
        )
        .file(path)
        .into());
    }
    // A scripted run does not depend on who runs it, and leaves nothing
    // of its own outside its output folder: the default settings unless a
    // file is named, and its settings, replays and saves under `--out`.
    let settings_path = args
        .settings
        .clone()
        .unwrap_or_else(|| out.join("settings.json5"));
    let (user_settings, warning) = if args.settings.is_some() {
        settings::load(&settings_path)
    } else {
        (settings::Settings::default(), None)
    };
    if let Some(w) = warning {
        eprintln!("settings: {w} (defaults used)");
    }
    let threads = args.threads.unwrap_or(user_settings.threads);
    let audio_log = args
        .audio_log
        .as_deref()
        .map(LogWriter::create)
        .transpose()?;
    let launch = Launch {
        content_root: args.content_root.clone(),
        mods: args.mods.clone(),
        scenarios_dir: args.scenarios_dir(),
        threads,
        bench_sprites: false,
        ai: args.ai.iter().map(|p| il_core::PlayerId(*p)).collect(),
        replays_dir: args
            .replays_dir
            .clone()
            .unwrap_or_else(|| out.join("replays")),
        saves_dir: args.saves_dir.clone().unwrap_or_else(|| out.join("saves")),
        debug_view: args.debug_view,
        settings: user_settings,
        settings_path,
        // Without a window there is no device to play on; the sound log
        // (`--audio-log`) hears the run all the same.
        mute: args.mute || args.offscreen,
        single_thread_render: args.single_thread_render || args.offscreen,
        // On the fixed clock the battle steps inside the frame.
        single_thread_sim: args.single_thread_sim || args.offscreen,
        window_size: Some(size),
        perf: None,
        json: args.json,
        audio_log,
    };
    let threaded = !launch.single_thread_sim;
    let state = match (&args.replay, &args.scenario) {
        _ if args.campaign.campaign.is_some() => campaign_state(args, &regs)?,
        (Some(replay), _) => AppState::Battle(Box::new(BattleHandle::new(
            replay_io::load_replay(replay, regs.clone(), threads)?,
            threaded,
        ))),
        (None, Some(scenario)) => AppState::Battle(Box::new(BattleHandle::new(
            start_battle(scenario, regs.clone(), threads, launch.ai.clone())?,
            threaded,
        ))),
        (None, None) => {
            let mut mods = vec![args.content_root.clone()];
            mods.extend(args.mods.iter().cloned());
            AppState::MainMenu(MenuState::scan(&args.scenarios_dir(), mods))
        }
    };
    // No hot reload under a script: the watcher answers when the system gets
    // to it, and a run must not depend on that (nor on another program
    // touching the content meanwhile).
    #[cfg(feature = "dev")]
    let hot_reload = {
        drop(hot_reload);
        None
    };
    let mut app = App::new(state, launch, regs, hot_reload);
    // The developer panels hold measurements, which no two runs share; a
    // script opens them with the `toggle_profiler` action if it wants them.
    app.show_profiler = false;
    app.script = Some(Box::new(ScriptRun::new(file, path, &out)));
    let mut adapter = None;
    if args.offscreen {
        let renderer = gfx::open_offscreen(size, args.adapter)?;
        adapter = Some(renderer.adapter().clone());
        app.open_offscreen(size, renderer)?;
        while app.frame() == Flow::Continue {}
    } else {
        let event_loop = EventLoop::new().context("creating the event loop")?;
        event_loop
            .run_app(&mut app)
            .context("running the event loop")?;
    }
    let mut run = app.script.take().expect("the script rode the whole run");
    run.close(&mut app);
    let name = run.name();
    let (mut outcome, lines) = run.outcome();
    for line in lines {
        if args.json {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    }
    // T5-054: the loads the script made, and the thresholds over them. A
    // script that failed has its own fault to tell first.
    if let Some(plan) = load {
        let facts = crate::load_report::LoadFacts {
            script: &name,
            offscreen: args.offscreen,
            size,
            adapter: adapter.as_ref(),
            threads,
        };
        let failed = if args.json {
            crate::load_report::finish(plan, &facts, &app.loads, &mut std::io::stderr().lock())?
        } else {
            crate::load_report::finish(plan, &facts, &app.loads, &mut std::io::stdout().lock())?
        };
        if outcome.class == ExitClass::Ok && !failed.is_empty() {
            outcome.class = ExitClass::GameFault;
            outcome.diagnostics.extend(failed);
        }
    }
    Ok(outcome)
}

/// The window: the main menu, a battle from a scenario, a replay, or a
/// measured run of a scenario (T4-032).
fn run_windowed(
    args: &Args,
    plan: Option<PerfPlan>,
    size: Option<(u32, u32)>,
) -> anyhow::Result<Option<Outcome>> {
    // Agent Interface Spec §7 (D-9): the window is Windows-only until
    // Phase 8. The renderer hands the surface no display handle, which
    // only Windows does without.
    if !cfg!(windows) {
        return Err(CliError::new(
            ExitClass::CapabilityMissing,
            codes::CAPABILITY_MISSING,
            "the windowed application runs on Windows only; on this system il_app runs the \
             commands that need no window",
        )
        .into());
    }
    require_dirs(std::iter::once(&args.content_root).chain(&args.mods))?;
    let (regs, hot_reload) = load_registries(&args.content_root, &args.mods)?;
    regs.locale.set_show_keys(args.show_keys);
    // T2-091: the settings file first; the command line wins where given.
    let settings_path = args.settings.clone().unwrap_or_else(settings::default_path);
    // A measured run does not depend on who runs it: the defaults, unless
    // a settings file is named (Agent Interface Spec §7).
    let (user_settings, warning) = if plan.is_some() && args.settings.is_none() {
        (settings::Settings::default(), None)
    } else {
        settings::load(&settings_path)
    };
    if let Some(w) = warning {
        eprintln!("settings: {w} (defaults used)");
    }
    let threads = args.threads.unwrap_or(user_settings.threads);
    let measured = plan.is_some();
    let audio_log = args
        .audio_log
        .as_deref()
        .map(LogWriter::create)
        .transpose()?;
    let mut launch = Launch {
        content_root: args.content_root.clone(),
        mods: args.mods.clone(),
        scenarios_dir: args.scenarios_dir(),
        threads,
        bench_sprites: args.bench_sprites,
        ai: args.ai.iter().map(|p| il_core::PlayerId(*p)).collect(),
        replays_dir: args
            .replays_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from(&user_settings.replays_dir)),
        saves_dir: args
            .saves_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from(&user_settings.saves_dir)),
        debug_view: args.debug_view,
        settings: user_settings,
        settings_path,
        mute: args.mute || measured,
        single_thread_render: args.single_thread_render,
        single_thread_sim: args.single_thread_sim,
        window_size: size,
        perf: None,
        json: args.json,
        audio_log,
    };
    let threaded = !args.single_thread_sim;
    let state = match (&args.replay, &args.scenario) {
        _ if args.campaign.campaign.is_some() => campaign_state(args, &regs)?,
        (None, Some(path)) if measured => {
            let plan = plan.expect("measured");
            let (session, seed, soldiers, regiments) =
                perf::measured_session(path, regs.clone(), threads, launch.ai.clone(), &plan)?;
            launch.perf = Some(PerfRun::new(
                plan,
                RunFacts {
                    scenario: path.clone(),
                    seed,
                    soldiers,
                    regiments,
                    threads,
                    sim_thread: threaded,
                    render_thread: !args.single_thread_render,
                    offscreen: false,
                    vsync: false,
                },
            ));
            AppState::Battle(Box::new(BattleHandle::new_measured(session, threaded)))
        }
        (Some(replay), _) => AppState::Battle(Box::new(BattleHandle::new(
            replay_io::load_replay(replay, regs.clone(), threads)?,
            threaded,
        ))),
        (None, Some(path)) => AppState::Battle(Box::new(BattleHandle::new(
            start_battle(path, regs.clone(), threads, launch.ai.clone())?,
            threaded,
        ))),
        (None, None) => {
            let mut mods = vec![args.content_root.clone()];
            mods.extend(args.mods.iter().cloned());
            AppState::MainMenu(MenuState::scan(&args.scenarios_dir(), mods))
        }
    };

    let event_loop = EventLoop::new().context("creating the event loop")?;
    let mut app = App::new(state, launch, regs, hot_reload);
    event_loop
        .run_app(&mut app)
        .context("running the event loop")?;
    match app.perf_result.take() {
        Some(result) => result.map(Some),
        None if measured => Err(stopped(
            codes::FAILED,
            "the window closed before the measurement was over; no report was written",
        )),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_well_formed() {
        Args::command().debug_assert();
    }

    #[test]
    fn a_windowed_line_parses_with_its_defaults() {
        let args = Args::try_parse_from([
            "il_app",
            "tests/scenarios/ai_skirmish_300.json5",
            "--ai",
            "1",
            "--mod",
            "mods/a",
            "--threads",
            "8",
            "--single-thread-sim",
        ])
        .expect("the line parses");
        assert_eq!(
            args.scenario.as_deref(),
            Some(std::path::Path::new(
                "tests/scenarios/ai_skirmish_300.json5"
            ))
        );
        assert_eq!(args.content_root, PathBuf::from("game"));
        assert_eq!(args.scenarios_dir(), PathBuf::from("tests/scenarios"));
        // T4-012: a game with scenarios of its own lists those; a folder
        // named on the line wins.
        let game = std::env::temp_dir().join(format!("il_app_scenarios_{}", std::process::id()));
        std::fs::create_dir_all(game.join("scenarios")).unwrap();
        let line = ["il_app", "--content-root", game.to_str().unwrap()];
        let own = Args::try_parse_from(line).expect("the line parses");
        assert_eq!(own.scenarios_dir(), game.join("scenarios"));
        let named =
            Args::try_parse_from(line.iter().copied().chain(["--scenarios-dir", "elsewhere"]))
                .expect("the line parses");
        assert_eq!(named.scenarios_dir(), PathBuf::from("elsewhere"));
        std::fs::remove_dir_all(&game).unwrap();
        assert_eq!(args.ai, [1]);
        assert_eq!(args.threads, Some(8));
        assert!(args.single_thread_sim && !args.single_thread_render && !args.mute);
        assert_eq!(
            args.inputs(),
            [
                PathBuf::from("tests/scenarios/ai_skirmish_300.json5"),
                PathBuf::from("game"),
                PathBuf::from("mods/a"),
            ]
        );
    }

    #[test]
    fn help_exits_0_and_a_line_that_does_not_parse_exits_2() {
        assert_eq!(main_from(["il_app", "--help"]), 0);
        assert_eq!(main_from(["il_app", "--version"]), 0);
        assert_eq!(main_from(["il_app", "--no-such-flag"]), 2);
        assert_eq!(main_from(["il_app", "--threads", "many"]), 2);
    }

    /// Everything that can be wrong with the line is found before a window
    /// opens: a folder or a file that does not exist stops the command.
    #[cfg(windows)]
    #[test]
    fn a_missing_folder_or_scenario_exits_2_before_any_window() {
        assert_eq!(main_from(["il_app", "--content-root", "no/such/root"]), 2);
        let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../game");
        assert_eq!(
            main_from(["il_app", "no_such.json5", "--content-root", game]),
            2
        );
        assert_eq!(
            main_from(["il_app", "--replay", "no_such.ilrp", "--content-root", game]),
            2
        );
    }

    /// Off Windows there is no window: the capability is missing (exit 3).
    #[cfg(not(windows))]
    #[test]
    fn the_window_is_a_missing_capability_off_windows() {
        assert_eq!(main_from(["il_app"]), 3);
        assert_eq!(main_from(["il_app", "no_such.json5"]), 3);
    }

    /// T5-051: a campaign's line is held to what a campaign takes before
    /// anything loads or opens.
    #[test]
    fn a_campaign_line_needs_a_faction_and_takes_no_battle() {
        let args = Args::try_parse_from([
            "il_app",
            "--campaign",
            "rome:mediterranean",
            "--faction",
            "rome:rome",
            "--seed",
            "7",
            "--debug-view",
        ])
        .expect("the line parses");
        assert_eq!(
            args.campaign.campaign.as_deref(),
            Some("rome:mediterranean")
        );
        assert_eq!(args.campaign.seed, Some(7));
        assert!(args.debug_view);
        // The debug view is a campaign's; a faction is somebody's in one.
        assert_eq!(main_from(["il_app", "--debug-view"]), 2);
        assert_eq!(main_from(["il_app", "--faction", "rome:rome"]), 2);
        let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../game");
        let line = [
            "il_app",
            "--content-root",
            game,
            "--campaign",
            "rome:mediterranean",
        ];
        assert_eq!(main_from(line), 2, "no faction");
        let with = |more: &[&'static str]| {
            main_from(
                line.iter()
                    .copied()
                    .chain(["--faction", "rome:rome"])
                    .chain(more.iter().copied()),
            )
        };
        assert_eq!(
            with(&["--turn", "3"]),
            2,
            "a played campaign starts at its start"
        );
        assert_eq!(
            with(&["tests/scenarios/idle_1000.json5"]),
            2,
            "and is no battle"
        );
    }

    #[test]
    fn require_dirs_names_the_folder_that_is_missing() {
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        assert!(require_dirs([&here]).is_ok());
        let missing = here.join("no_such_folder");
        let err = require_dirs([&here, &missing]).expect_err("the folder is missing");
        let outcome = classify(&err, &[]);
        assert_eq!(outcome.class, ExitClass::Stopped);
        assert!(err.to_string().contains("no_such_folder"));
    }
}
