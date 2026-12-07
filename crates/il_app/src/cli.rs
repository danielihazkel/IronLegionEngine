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
use il_cli::output::{CliError, ExitClass, classify};
use winit::event_loop::EventLoop;

use crate::app::{App, Launch, start_battle};
use crate::sim_thread::BattleHandle;
use crate::state::{AppState, MenuState};
use crate::{load_registries, replay_io, settings};

#[derive(Parser, Debug)]
#[command(name = "il_app", version, about = "Iron Legion Engine")]
pub(crate) struct Args {
    /// A `BattleSetup` scenario file in JSON5; without it the main menu opens.
    scenario: Option<PathBuf>,
    /// Mod root holding `mod.json5`, `content/` and `assets/`.
    #[arg(long, default_value = "game")]
    content_root: PathBuf,
    /// Extra mod folder to load after the game; repeatable (T1-082).
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Folder the main menu lists scenario files from.
    #[arg(long, default_value = "tests/scenarios")]
    scenarios_dir: PathBuf,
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
}

impl Args {
    /// The paths the line names, for a "not found" diagnostic to point at.
    fn inputs(&self) -> Vec<PathBuf> {
        let mut inputs: Vec<PathBuf> = self.replay.iter().chain(&self.scenario).cloned().collect();
        inputs.push(self.content_root.clone());
        inputs.extend(self.mods.iter().cloned());
        inputs
    }
}

/// Runs the application on a command line (the first item is the program
/// name) and returns the process exit code. A line clap refuses exits 2;
/// `--help` and `--version` exit 0.
pub fn main_from<I, T>(args: I) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args = match Args::try_parse_from(args) {
        Ok(args) => args,
        Err(e) => {
            use clap::error::ErrorKind;
            let _ = e.print();
            return match e.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => ExitClass::Ok.code(),
                _ => ExitClass::Stopped.code(),
            };
        }
    };
    match run_windowed(&args) {
        Ok(()) => ExitClass::Ok.code(),
        Err(e) => {
            // The words `main` returning the error used to print.
            eprintln!("Error: {e:?}");
            classify(&e, &args.inputs()).class.code()
        }
    }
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

/// The window: the main menu, a battle from a scenario, or a replay.
fn run_windowed(args: &Args) -> anyhow::Result<()> {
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
    let (user_settings, warning) = settings::load(&settings_path);
    if let Some(w) = warning {
        eprintln!("settings: {w} (defaults used)");
    }
    let threads = args.threads.unwrap_or(user_settings.threads);
    let launch = Launch {
        content_root: args.content_root.clone(),
        mods: args.mods.clone(),
        scenarios_dir: args.scenarios_dir.clone(),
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
        settings: user_settings,
        settings_path,
        mute: args.mute,
        single_thread_render: args.single_thread_render,
        single_thread_sim: args.single_thread_sim,
    };
    let threaded = !args.single_thread_sim;
    let state = match (&args.replay, &args.scenario) {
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
            AppState::MainMenu(MenuState::scan(&args.scenarios_dir, mods))
        }
    };

    let event_loop = EventLoop::new().context("creating the event loop")?;
    let mut app = App::new(state, launch, regs, hot_reload);
    event_loop
        .run_app(&mut app)
        .context("running the event loop")?;
    Ok(())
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
        assert_eq!(args.scenarios_dir, PathBuf::from("tests/scenarios"));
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
