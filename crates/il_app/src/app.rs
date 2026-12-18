//! The winit application handler: window, renderer, input, the app state
//! machine and the frame loop (T1-050, T1-051, T1-052, T1-061, T1-062,
//! T1-070; SAD §6.1, TDD §15).
//!
//! Every key and mouse gesture goes through `il_ui::InputState` and the
//! `Bindings` loaded from `content/input/bindings.json5`; nothing here names
//! a key code (REQ-INP-005). The frame: poll input → intents → commands
//! sent to the battle's handle → take the newest frame from the sim
//! thread (T3-032; with `--single-thread-sim` the handle steps the session
//! inline: accumulator, capped catch-up) → snapshot with `alpha` from the
//! frame's clock → scene → egui → one `FrameJob` to the render host (the
//! render thread of T3-030, or the renderer inline with
//! `--single-thread-render`) → apply the state transition. The main thread
//! then waits until the job was picked up, at most one display period.

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use glam::Vec2;
use il_audio::{MusicInput, MusicScene};
use il_cli::output::Outcome;
use il_core::{PlayerId, RegimentId, Scalar, V2};
use il_data::{ContentId, Registries};
use il_editor::{
    BlankMap, EditorEffect, EditorInput, EditorSession, EditorSessionExt, MapDocument,
};
use il_render::{
    AtlasId, AtlasUpload, Camera, ClearColour, DebugFlags, FrameJob, FrameSample, LineScene,
    RenderHost, RenderSnapshot, SpriteScene, TerrainMesh, UiFrame, ground_height,
};
use il_sim_battle::{
    BattleFrame, BattlePhase, BattleSetup, BattleWorld, ScriptedCommands, SpeedMode,
};
use il_ui::{
    Action, Bindings, CardAction, CardStripModel, CommandAction, DragFormation, Gesture, HudAction,
    HudModel, InputState, MinimapAction, MinimapInput, OrderContext, PauseAction, PauseModel,
    Selection, UiContext, UiIntent, battle_hud, card_strip, casualties_line, command_card,
    commands_for, drag_formation, drag_formation_preview, event_panel, own_regiments, pause_menu,
    pick_enemy_regiment, pick_regiment, preset_deploy_commands, profiler_overlay, regiments_in_box,
    regiments_of_type_on_screen, selection_box, selection_centroid,
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::HotReloadHandle;
use crate::audio::AppAudio;
use crate::audio_log::LogWriter;
use crate::battle_ui::{self, Armed, BattleUi};
use crate::bench::SpriteBench;
use crate::menus::draft_from;
use crate::perf::{self, PerfRun};
use crate::profiler::FrameTimer;
use crate::scene::{self, SceneInputs, frame_detail};
use crate::session::BattleSession;
use crate::settings::{self, Settings};
use crate::sim_thread::BattleHandle;
use crate::state::{AppState, MenuState, Transition};

/// Frames between title refreshes (the title shows the tick and sim cost).
const TITLE_EVERY_FRAMES: u32 = 15;
/// Keyboard pan speed in screen pixels per second.
const KEY_PAN_PX_PER_S: f32 = 700.0;
/// Edge-scroll band in pixels and speed in pixels per second.
const EDGE_BAND_PX: f32 = 10.0;
const EDGE_PAN_PX_PER_S: f32 = 600.0;
/// Zoom factor per mouse-wheel line or key press.
const WHEEL_ZOOM_STEP: f32 = 1.15;
/// Speed multiplier range for the speed keys.
const MIN_SPEED: f32 = 0.125;
const MAX_SPEED: f32 = 8.0;
/// Length of the drag preview's facing arrow as a fraction of the drag width.
const PREVIEW_ARROW_FRACTION: f32 = 0.25;
/// The preview arrow is never shorter than this many metres.
const PREVIEW_ARROW_MIN_M: f32 = 6.0;
/// Highest formation hotkey the app polls (`formation_1`..`formation_9`).
const FORMATION_HOTKEYS: u8 = 9;
/// Developer tooling compiled in (`dev` feature): profiler and debug overlays.
const DEV: bool = cfg!(feature = "dev");
/// The pacing deadline when the monitor's refresh rate is unknown (T3-030).
const DEFAULT_FRAME_PERIOD: Duration = Duration::from_micros(16_667);
/// Frame jobs kept ready so no frame allocates its scene buffers.
const JOB_POOL: usize = 2;
/// Frames a measured run goes on drawing after its last tick, so that the
/// renderer's account of the last measured frames has arrived (T4-032).
const PERF_DRAIN_FRAMES: u32 = 3;

/// What the app needs to start battles from the menu.
pub struct Launch {
    /// Mod root holding `mod.json5`, `content/` and `assets/`.
    pub content_root: PathBuf,
    /// Extra mod roots after the game, in load order.
    pub mods: Vec<PathBuf>,
    /// Where the main menu looks for scenario files.
    pub scenarios_dir: PathBuf,
    /// Simulation worker threads.
    pub threads: usize,
    /// Render the synthetic sprite bench instead of the game (T1-051).
    pub bench_sprites: bool,
    /// Players handed to the engine AI at tick 1 (`--ai`, T2-081).
    pub ai: Vec<PlayerId>,
    /// Where replays are written (T2-101, plan decision 17).
    pub replays_dir: PathBuf,
    /// Where the quick save lives (T2-101, plan decision 14).
    pub saves_dir: PathBuf,
    /// `--debug-view`: a campaign of this session may show the engine
    /// factions' choices, one loaded from a save too (T5-041).
    pub debug_view: bool,
    /// The user's settings and where they are saved (T2-091).
    pub settings: Settings,
    pub settings_path: PathBuf,
    /// `--mute`: the master volume starts at 0 (T2-100).
    pub mute: bool,
    /// `--single-thread-render`: the renderer on the main thread (T3-030).
    pub single_thread_render: bool,
    /// `--single-thread-sim`: the sim steps on the main thread (T3-032).
    pub single_thread_sim: bool,
    /// `--size`: the window's inner size in physical pixels.
    pub window_size: Option<(u32, u32)>,
    /// `--perf-report`: the measurement this window runs and exits with
    /// (T4-032); the app takes it.
    pub perf: Option<PerfRun>,
    /// `--json`: the measured run's text goes to standard error.
    pub json: bool,
    /// `--audio-log`: the sound log every battle of the window is written
    /// into (T4-033); the app takes it.
    pub audio_log: Option<LogWriter>,
}

/// The campaign a battle on screen is fought for (T5-052): it waits here
/// while the state is the battle, and takes the battle's result when the
/// player continues. Any other way out of the battle drops it.
pub(crate) struct Parked {
    pub(crate) session: Box<crate::campaign::CampaignSession>,
    pub(crate) battle: il_core::BattleId,
    /// The campaign map's camera, put back on the way out of the battle.
    pub(crate) camera: Option<Camera>,
}

/// The loading screen is up (T5-054, decision of 2026-12-18): what it
/// says, and the transition applied once a frame has shown it.
pub(crate) struct Loading {
    pub(crate) model: il_ui::LoadingModel,
    then: Transition,
    /// The frame that only measured the screen has passed.
    measured: bool,
}

/// How long a battle took to open: from the choice of Fight, or from the
/// load of a save that holds a battle, to the first frame of the battle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadTime {
    pub ms: f64,
    pub soldiers: u32,
    pub regiments: u32,
}

pub struct App {
    pub(crate) state: AppState,
    pub(crate) parked: Option<Parked>,
    pub(crate) loading: Option<Loading>,
    /// When the load being timed began.
    load_started: Option<Instant>,
    /// Every battle load of this run, in order.
    pub(crate) loads: Vec<LoadTime>,
    pub(crate) launch: Launch,
    pub(crate) regs: Arc<Registries>,
    #[allow(dead_code, reason = "unused without the dev feature")]
    pub(crate) hot_reload: HotReloadHandle,
    pub(crate) window: Option<Arc<Window>>,
    /// The render thread, or the renderer inline (T3-030).
    pub(crate) renderer: Option<RenderHost>,
    /// The window's inner size in physical pixels (the surface follows it
    /// through the next job's `resize`).
    pub(crate) surface_size: (u32, u32),
    pub(crate) pending_resize: Option<(u32, u32)>,
    pub(crate) pending_vsync: Option<bool>,
    pub(crate) pending_terrain: Option<Arc<TerrainMesh>>,
    pub(crate) pending_clear_terrain: bool,
    pub(crate) pending_atlases: Vec<AtlasUpload>,
    /// Spare jobs with their buffers allocated.
    pub(crate) job_pool: Vec<FrameJob>,
    /// When the last job was handed over: the pacing deadline's origin.
    pub(crate) last_submit: Option<Instant>,
    /// One display period, from the monitor's refresh rate.
    pub(crate) frame_period: Duration,
    /// Smoothed main-thread frame build time, milliseconds (frame start to
    /// the hand-over).
    pub(crate) build_ms: f32,
    pub(crate) ui: Option<UiContext>,
    pub(crate) input: InputState,
    pub(crate) bindings: Bindings,
    pub(crate) selection: Selection,
    /// The run toggle: new movement orders run instead of walk.
    pub(crate) run: bool,
    /// The main thread's frame time (the stage rows come with each frame).
    pub(crate) frame_timer: FrameTimer,
    pub(crate) show_profiler: bool,
    /// Debug overlays (T1-054), `dev` builds only.
    pub(crate) debug: DebugFlags,
    /// One atlas per sprite set, in registry order.
    pub(crate) atlases: Vec<AtlasId>,
    /// The card icons of the sprite sets, in the sides' colours (T4-044).
    pub(crate) card_icons: crate::icons::CardIcons,
    /// Registry index of the aggregation block sheet, if the content has
    /// one (T3-031; looked up when a battle starts).
    pub(crate) block_set: Option<u16>,
    pub(crate) camera: Option<Camera>,
    pub(crate) snapshot: RenderSnapshot,
    pub(crate) scene: SpriteScene,
    pub(crate) lines: LineScene,
    /// The weather's tint of the battle on screen (T5-030), set with its
    /// scene and carried by every frame's job.
    pub(crate) field_tint: il_render::FieldTint,
    pub(crate) bench: Option<SpriteBench>,
    /// The measured run in progress (T4-032, `--perf-report`).
    pub(crate) perf: Option<PerfRun>,
    /// How the measured run ended; the command's outcome once the window
    /// has closed.
    pub(crate) perf_result: Option<anyhow::Result<Outcome>>,
    /// The mark this frame's job carries: its zoom step, 0 outside one.
    pub(crate) perf_tag: u32,
    /// Frames drawn since the measured ticks were over.
    pub(crate) perf_after: u32,
    pub(crate) frame_samples: Vec<FrameSample>,
    /// Requested this frame, applied after rendering.
    pub(crate) transition: Option<Transition>,
    /// The battle screen's panels' state (T2-090).
    pub(crate) battle_ui: BattleUi,
    /// The settings' `ui_scale` (1.0 until T2-091).
    pub(crate) ui_scale_user: f32,
    /// The egui zoom factor last applied (decision 7).
    pub(crate) zoom_applied: f32,
    /// The audio engine and router (T2-100).
    pub(crate) audio: AppAudio,
    /// This battle's replay has been written (once per battle, T2-101).
    pub(crate) replay_written: bool,
    /// The replay file the last write produced (shown on the result window).
    pub(crate) last_replay: Option<PathBuf>,
    pub(crate) started: Instant,
    /// The frame loop's clock (T4-031).
    pub(crate) clock: AppClock,
    /// Set by whatever ends the application; the frame returns it.
    pub(crate) exit: bool,
    /// The script that drives the application, if one does (T4-031).
    pub(crate) script: Option<Box<crate::script::ScriptRun>>,
    /// One frame without the panels painted: a script's shot with
    /// `ui: false`.
    pub(crate) hide_ui: bool,
    /// The frame being made is one nobody looks at (a scripted run with no
    /// window, between its captures): the renderer keeps its one-time
    /// changes and draws nothing.
    pub(crate) hold_frame: bool,
    /// The overlays a script's shot asked for, over the developer's own.
    pub(crate) shot_overlays: Option<DebugFlags>,
    /// The kinds of the battle's events since the script last looked.
    pub(crate) script_events: Vec<&'static str>,
    /// Line segments of the last frame drawn (a capture's sidecar).
    pub(crate) last_line_segments: usize,
    pub(crate) last_frame: Option<Instant>,
    pub(crate) frames: u32,
    /// Wall time the sim spent stepping since the last title refresh.
    pub(crate) step_seconds: f64,
    pub(crate) ticks_since_title: u32,
}

/// Parses the registry's bindings with the settings' overrides (T2-091),
/// printing what it had to skip.
fn load_bindings(regs: &Registries, user: &Settings) -> Bindings {
    let (bindings, errors) = settings::effective_bindings(regs, user);
    for e in errors {
        eprintln!("bindings: {e}");
    }
    bindings
}

/// Builds a session for a setup built in memory (the custom battle builder
/// or a rematch, T2-091).
pub fn start_from_setup(
    setup: BattleSetup,
    stem: String,
    regs: Arc<Registries>,
    threads: usize,
    ai: Vec<PlayerId>,
) -> anyhow::Result<BattleSession> {
    let mut world = BattleWorld::new(&setup, regs).map_err(|e| anyhow!("{e}"))?;
    world.set_threads(threads);
    Ok(BattleSession::new(world, PlayerId(0), ScriptedCommands::default(), ai).with_stem(stem))
}

/// Builds a session for a scenario file (the main menu's "custom battle").
pub fn start_battle(
    path: &Path,
    regs: Arc<Registries>,
    threads: usize,
    ai: Vec<PlayerId>,
) -> anyhow::Result<BattleSession> {
    let scenario = il_cli::load_scenario(path)?;
    let mut world = BattleWorld::new(&scenario.setup, regs).map_err(|e| anyhow!("{e}"))?;
    world.set_threads(threads);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "battle".to_string());
    Ok(BattleSession::new(world, PlayerId(0), scenario.script(), ai).with_stem(stem))
}

/// Builds the editor session for a registry map or a blank one (T3-060);
/// `mod_roots` are the loaded mod folders in load order (the source of the
/// map's header comment and the save quick picks), `target` prefills the
/// save folder.
pub fn open_editor(
    map: Option<ContentId>,
    blank: Option<BlankMap>,
    regs: Arc<Registries>,
    mod_roots: Vec<PathBuf>,
    target: Option<PathBuf>,
) -> anyhow::Result<EditorSession> {
    let doc = match (map, blank) {
        (Some(id), _) => MapDocument::from_registry(&regs, &id, &mod_roots)?,
        (None, Some(b)) => MapDocument::blank(&b, &regs)?,
        (None, None) => bail!("nothing to open"),
    };
    Ok(EditorSession::open(doc, regs, mod_roots, target)?)
}

/// What a frame asks of the loop that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    /// The application is done: the player left, a measured run or a
    /// script ended.
    Exit,
}

/// Where the frame loop's time comes from (T4-031).
#[derive(Clone, Copy, Debug)]
pub enum AppClock {
    /// The machine's clock: a window.
    Wall,
    /// Frames of one fixed length counted from `start`: the application
    /// without a window. A frame takes [`AppClock::FRAME`] of the
    /// application's time however long the machine needed for it, so two
    /// runs given the same input step the same ticks in the same frames.
    Fixed { start: Instant, frames: u32 },
}

impl AppClock {
    /// The length of a fixed frame: a sixtieth of a second, three frames
    /// to a tick at speed 1.
    pub const FRAME: Duration = Duration::from_nanos(16_666_667);

    pub fn fixed() -> Self {
        Self::Fixed {
            start: Instant::now(),
            frames: 0,
        }
    }

    pub fn is_fixed(&self) -> bool {
        matches!(self, Self::Fixed { .. })
    }

    /// The time it is: the machine's, or the current frame's.
    pub fn now(&self) -> Instant {
        match self {
            Self::Wall => Instant::now(),
            Self::Fixed { start, frames } => *start + Self::FRAME * *frames,
        }
    }

    /// On the fixed clock, how long the run has lasted by its frames.
    pub fn fixed_elapsed(&self) -> Option<Duration> {
        match self {
            Self::Wall => None,
            Self::Fixed { frames, .. } => Some(Self::FRAME * *frames),
        }
    }

    fn end_frame(&mut self) {
        if let Self::Fixed { frames, .. } = self {
            *frames += 1;
        }
    }
}

fn speed_mode(run: bool) -> SpeedMode {
    if run { SpeedMode::Run } else { SpeedMode::Walk }
}

impl App {
    pub fn new(
        mut state: AppState,
        mut launch: Launch,
        regs: Arc<Registries>,
        hot_reload: HotReloadHandle,
    ) -> Self {
        // T5-052: a campaign given on the command line plays its turns
        // where the battles of this window step.
        if let AppState::Campaign(session) = &mut state {
            session.set_workers(!launch.single_thread_sim, launch.threads);
            session.set_saves(Some(launch.saves_dir.clone()));
        }
        let perf = launch.perf.take();
        let bindings = load_bindings(&regs, &launch.settings);
        let ui_scale_user = launch.settings.ui_scale;
        let mut audio = AppAudio::new(launch.mute, &launch.settings.volume);
        if let Some(log) = launch.audio_log.take() {
            audio.set_log(log);
        }
        audio.load_music(&regs, &launch.content_root.join("assets"));
        // T3-031: the block sheet, looked up once here so a battle given on
        // the command line (no transition) has it too.
        let block_set = il_render::block_set_index(&regs);
        let card_icons = crate::icons::CardIcons::new(launch.content_root.join("assets"));
        Self {
            state,
            parked: None,
            loading: None,
            load_started: None,
            loads: Vec::new(),
            launch,
            regs,
            hot_reload,
            window: None,
            renderer: None,
            surface_size: (1, 1),
            pending_resize: None,
            pending_vsync: None,
            pending_terrain: None,
            pending_clear_terrain: false,
            pending_atlases: Vec::new(),
            job_pool: (0..JOB_POOL).map(|_| FrameJob::default()).collect(),
            last_submit: None,
            frame_period: DEFAULT_FRAME_PERIOD,
            build_ms: 0.0,
            ui: None,
            input: InputState::new(),
            bindings,
            selection: Selection::new(),
            run: false,
            frame_timer: FrameTimer::default(),
            // A measured run draws what a player sees: no profiler.
            show_profiler: DEV && perf.is_none(),
            debug: DebugFlags::default(),
            atlases: Vec::new(),
            card_icons,
            block_set,
            camera: None,
            snapshot: RenderSnapshot::default(),
            scene: SpriteScene::default(),
            lines: LineScene::default(),
            field_tint: il_render::FieldTint::NONE,
            bench: None,
            perf,
            perf_result: None,
            perf_tag: 0,
            perf_after: 0,
            frame_samples: Vec::new(),
            transition: None,
            battle_ui: BattleUi::default(),
            ui_scale_user,
            zoom_applied: 1.0,
            audio,
            replay_written: false,
            last_replay: None,
            started: Instant::now(),
            clock: AppClock::Wall,
            exit: false,
            script: None,
            hide_ui: false,
            hold_frame: false,
            shot_overlays: None,
            script_events: Vec::new(),
            last_line_segments: 0,
            last_frame: None,
            frames: 0,
            step_seconds: 0.0,
            ticks_since_title: 0,
        }
    }

    /// The menu the app returns to: rescans the scenario folder.
    pub fn menu(&self) -> MenuState {
        let mut mods = vec![self.launch.content_root.clone()];
        mods.extend(self.launch.mods.iter().cloned());
        MenuState::scan(&self.launch.scenarios_dir, mods)
    }

    /// Decodes every sprite set of the registry, in registry order, so the
    /// snapshot's sprite-set index maps straight onto `atlases`; the upload
    /// travels with the next frame job (T3-030).
    fn load_atlases(&mut self) -> anyhow::Result<()> {
        let assets_root = self.launch.content_root.join("assets");
        for (_, set) in self.regs.sprite_sets.iter() {
            // The sheet, and its team mask when the set names one (T4-044).
            self.pending_atlases
                .push(AtlasUpload::load(set, &assets_root)?);
            self.atlases.push(AtlasId(self.atlases.len() as u32));
        }
        Ok(())
    }

    /// Builds the battle's terrain mesh (T1-053); the next job uploads it.
    fn load_terrain(&mut self) {
        let mesh = match &self.state {
            AppState::Battle(session) => TerrainMesh::build(session.view().map(), &self.regs),
            // T3-060: the editor's document, rebuilt by the session on edits.
            AppState::Editor(session) => session.view.terrain.clone(),
            // A campaign map is drawn as filled outlines, with no terrain.
            AppState::MainMenu(_) | AppState::Campaign(_) => {
                self.pending_terrain = None;
                self.pending_clear_terrain = true;
                return;
            }
        };
        self.pending_terrain = Some(Arc::new(mesh));
        self.pending_clear_terrain = false;
    }

    /// Per-battle state reset when a battle starts or ends.
    fn reset_battle_state(&mut self) {
        self.camera = None;
        self.selection = Selection::new();
        self.run = false;
        self.frame_timer = FrameTimer::default();
        self.snapshot = RenderSnapshot::default();
        self.scene = SpriteScene::default();
        self.lines.clear();
        self.battle_ui = BattleUi::default();
        self.replay_written = false;
        self.audio.stop_battle();
        self.block_set = il_render::block_set_index(&self.regs);
        self.load_terrain();
    }

    /// Writes the battle's replay once (T2-101, decision 17): at the end,
    /// on quit, on a load over it and on the window closing. A playback
    /// records nothing.
    fn write_replay_now(&mut self) {
        let Some(session) = self.state.session_mut() else {
            return;
        };
        if self.replay_written || session.is_replay() {
            return;
        }
        // The recording lives with the session (on the sim thread).
        let Some(replay) = session
            .call(|s| (!s.hashes().is_empty()).then(|| s.replay()))
            .flatten()
        else {
            return;
        };
        let stem = session.scenario_stem().to_string();
        self.replay_written = true;
        let Some(replay) = replay else {
            return;
        };
        // On the fixed clock the file is named after the run's own time,
        // counted from 1970: the same script names the same file.
        let written = match self.clock.fixed_elapsed() {
            Some(elapsed) => {
                let path = il_cli::session::replay_path(
                    &self.launch.replays_dir,
                    &stem,
                    std::time::UNIX_EPOCH + elapsed,
                );
                let summary = il_cli::session::summary(&stem, &replay.setup);
                il_cli::session::write_replay_file(&path, &self.regs, &replay, summary)
                    .map(|()| path)
            }
            None => {
                crate::replay_io::write_replay(&self.launch.replays_dir, &stem, &self.regs, &replay)
            }
        };
        match written {
            Ok(path) => {
                eprintln!("replay written to {}", path.display());
                self.last_replay = Some(path);
            }
            Err(e) => eprintln!("replay not written: {e:#}"),
        }
    }

    /// Ctrl+S (decision 14, plan I13): the quick save, refused after the
    /// end and in a playback.
    fn quick_save(&mut self) {
        // A battle of a campaign is saved with its campaign (T5-041).
        if self.parked.is_some() {
            let path = self
                .launch
                .saves_dir
                .join(crate::campaign_saves::CAMPAIGN_QUICK);
            self.save_campaign(&path);
            return;
        }
        let path = self.launch.saves_dir.join(crate::replay_io::QUICK_SAVE);
        let regs = self.regs.clone();
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let l = &regs.locale;
        let save = session
            .call(|s| (!s.is_replay() && s.world.phase() != BattlePhase::Ended).then(|| s.save()));
        let save = match save {
            Some(Some(Some(save))) => save,
            Some(None) => {
                let text = l.get("il.replay.not_now").to_string();
                session.note(text);
                return;
            }
            _ => return,
        };
        let text = match crate::replay_io::write_save(&path, &regs, &save) {
            Ok(()) => l.fmt("il.replay.saved", &[("path", &path.display())]),
            Err(e) => l.fmt("il.replay.save_failed", &[("error", &format!("{e:#}"))]),
        };
        session.note(text);
    }

    /// Opens or closes the pause menu (decision 10): opening pauses, closing
    /// restores the pause state from before.
    fn toggle_pause_menu(&mut self) {
        let open = !self.battle_ui.pause_open;
        let Some(session) = self.state.session_mut() else {
            return;
        };
        if open {
            self.battle_ui.pause_was_paused = session.paused();
            if !session.paused() {
                session.set_paused(true);
            }
        } else if !self.battle_ui.pause_was_paused && session.paused() {
            session.set_paused(false);
        }
        self.battle_ui.pause_open = open;
        self.refresh_title();
    }

    /// Queues the commands the intents mean for the current selection
    /// (REQ-INP-006); the keys and the panels both end here.
    fn send_intents(&mut self, intents: &[UiIntent]) {
        if intents.is_empty() || self.selection.is_empty() {
            return;
        }
        let run = self.run;
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let mut kinds = Vec::new();
        {
            let ctx = OrderContext {
                view: session.view(),
                regiments: &self.selection.regiments,
                speed: speed_mode(run),
            };
            for intent in intents {
                kinds.extend(commands_for(intent, &ctx));
            }
        }
        for kind in kinds {
            session.queue(kind);
        }
    }

    /// Opens the application with no window (T4-031): frames of `size`
    /// pixels drawn into a texture, a UI that takes injected input, the
    /// fixed clock. What [`resumed`](ApplicationHandler::resumed) does for
    /// a window, without one.
    pub fn open_offscreen(
        &mut self,
        size: (u32, u32),
        renderer: il_render::Renderer,
    ) -> anyhow::Result<()> {
        self.surface_size = (size.0.max(1), size.1.max(1));
        self.renderer = Some(RenderHost::offscreen(renderer));
        self.load_atlases()?;
        self.load_terrain();
        self.ui = Some(UiContext::headless(self.surface_size, 1.0));
        self.clock = AppClock::fixed();
        self.started = self.clock.now();
        self.audio.fixed_frames();
        Ok(())
    }

    /// The last frame as an image; an offscreen application only.
    pub fn read_frame(&self) -> Result<il_render::Rgba8Image, il_render::RenderError> {
        match self.renderer.as_ref() {
            Some(host) => host.read_back(),
            None => Err(il_render::RenderError::NotOffscreen),
        }
    }

    /// The camera of what is on screen: the battle's, the editor's, none
    /// in a menu.
    pub(crate) fn view_camera(&mut self) -> Option<Camera> {
        match &self.state {
            AppState::Battle(_) | AppState::Campaign(_) => Some(*self.camera_mut()),
            AppState::Editor(session) => Some(session.view.camera),
            AppState::MainMenu(_) => None,
        }
    }

    /// Points the camera of what is on screen.
    pub(crate) fn set_view_camera(&mut self, camera: Camera) {
        match &mut self.state {
            AppState::Battle(_) | AppState::Campaign(_) => self.camera = Some(camera),
            AppState::Editor(session) => session.view.camera = camera,
            AppState::MainMenu(_) => {}
        }
    }

    pub(crate) fn screen(&self) -> Vec2 {
        let (w, h) = self.surface_size;
        Vec2::new(w.max(1) as f32, h.max(1) as f32)
    }

    /// Camera framing every regiment anchor the first time it is needed:
    /// centred on their bounding box, zoomed out (never past the default)
    /// until the box fits the window with a margin.
    pub(crate) fn camera_mut(&mut self) -> &mut Camera {
        if self.camera.is_none() {
            let screen = self.screen();
            let camera = match &self.state {
                AppState::Battle(session) => scene::first_camera(session.view(), screen),
                // T5-051: a campaign opens with its whole map in view.
                AppState::Campaign(session) => session.first_camera(screen),
                _ => Camera::new(Vec2::ZERO),
            };
            self.camera = Some(camera);
        }
        self.camera.as_mut().expect("camera set above")
    }

    /// The camera the keys drive: the editor's own in the editor state
    /// (T3-060), else the battle camera.
    fn current_camera_mut(&mut self) -> &mut Camera {
        if self.state.is_editor() {
            match &mut self.state {
                AppState::Editor(s) => &mut s.view.camera,
                _ => unreachable!("checked above"),
            }
        } else {
            self.camera_mut()
        }
    }

    /// Camera bindings (REQ-INP-004): key pan, edge scroll, snap rotation,
    /// wheel and key zoom about the cursor, drag pan.
    fn apply_camera_input(&mut self, dt: f32) {
        let screen = self.screen();
        let b = &self.bindings;
        let input = &self.input;
        let mut pan = Vec2::ZERO;
        if input.held(b, Action::CameraPanLeft) {
            pan.x += 1.0;
        }
        if input.held(b, Action::CameraPanRight) {
            pan.x -= 1.0;
        }
        if input.held(b, Action::CameraPanUp) {
            pan.y += 1.0;
        }
        if input.held(b, Action::CameraPanDown) {
            pan.y -= 1.0;
        }
        if pan != Vec2::ZERO {
            pan = pan.normalize() * KEY_PAN_PX_PER_S * dt;
        }
        let drag = input.drag(b, Action::CameraDrag);
        if let Some(c) = input.cursor()
            && drag.is_none()
        {
            let mut edge = Vec2::ZERO;
            if c.x <= EDGE_BAND_PX {
                edge.x += 1.0;
            } else if c.x >= screen.x - EDGE_BAND_PX {
                edge.x -= 1.0;
            }
            if c.y <= EDGE_BAND_PX {
                edge.y += 1.0;
            } else if c.y >= screen.y - EDGE_BAND_PX {
                edge.y -= 1.0;
            }
            pan += edge * EDGE_PAN_PX_PER_S * dt;
        }
        if drag.is_some() {
            pan += input.cursor_delta();
        }
        let rotate = i8::from(input.pressed(b, Action::CameraRotateRight))
            - i8::from(input.pressed(b, Action::CameraRotateLeft));
        let zoom_lines = input.wheel_for(b, Action::CameraZoomIn)
            - input.wheel_for(b, Action::CameraZoomOut)
            + f32::from(input.pressed(b, Action::CameraZoomIn))
            - f32::from(input.pressed(b, Action::CameraZoomOut));
        let anchor = input.cursor().unwrap_or(screen * 0.5);

        if pan != Vec2::ZERO {
            self.current_camera_mut().pan_screen(pan);
        }
        // T5-051: the campaign map keeps north up and has its own zoom range.
        let campaign = self.state.is_campaign();
        if rotate != 0 && !campaign {
            self.current_camera_mut().rotate(rotate);
        }
        if zoom_lines != 0.0 {
            let factor = WHEEL_ZOOM_STEP.powf(zoom_lines);
            if campaign {
                self.current_camera_mut()
                    .campaign_zoom_at(factor, anchor, screen);
            } else {
                self.current_camera_mut().zoom_at(factor, anchor, screen);
            }
        }
    }

    /// Developer toggles, pause, speed and the pause menu (bindings
    /// `toggle_profiler`, `debug_*`, `pause`, `speed_up`, `speed_down`,
    /// `pause_menu`; Escape first disarms an attack-move, plan I4).
    fn apply_toggles(&mut self) {
        if self.input.pressed(&self.bindings, Action::PauseMenu) {
            if self.battle_ui.save_as.is_some() || self.battle_ui.load_list.is_some() {
                // T5-041: Escape first closes the save dialog or the list.
                self.battle_ui.save_as = None;
                self.battle_ui.load_list = None;
            } else if self.battle_ui.armed.is_some() {
                self.battle_ui.armed = None;
            } else {
                self.toggle_pause_menu();
            }
        }
        // T2-101: the quick save and load; a campaign's battle has the
        // campaign's quick slot (T5-041).
        if self.input.pressed(&self.bindings, Action::QuickSave) {
            self.quick_save();
        }
        if self.input.pressed(&self.bindings, Action::QuickLoad) {
            let name = if self.parked.is_some() {
                crate::campaign_saves::CAMPAIGN_QUICK
            } else {
                crate::replay_io::QUICK_SAVE
            };
            self.transition = Some(Transition::LoadSave(self.launch.saves_dir.join(name)));
        }
        let b = &self.bindings;
        let input = &self.input;
        if DEV {
            if input.pressed(b, Action::ToggleProfiler) {
                self.show_profiler = !self.show_profiler;
            }
            let flags = &mut self.debug;
            for (action, flag) in [
                (Action::DebugNavGrid, &mut flags.nav_grid),
                (Action::DebugSlots, &mut flags.slots),
                (Action::DebugPaths, &mut flags.paths),
                (Action::DebugAnchors, &mut flags.anchors),
                (Action::DebugSpatial, &mut flags.spatial_cells),
                (Action::DebugMorale, &mut flags.morale),
                (Action::DebugFlow, &mut flags.flow),
                (Action::DebugLos, &mut flags.los),
                (Action::DebugAi, &mut flags.ai),
            ] {
                if input.pressed(b, action) {
                    *flag = !*flag;
                }
            }
        }
        // SIM-FLOW-011 (T2-070): Enter ends the deployment.
        if input.pressed(b, Action::ConfirmDeployment)
            && let Some(session) = self.state.session_mut()
        {
            session.queue(il_sim_battle::CommandKind::ConfirmDeployment);
        }
        let b = &self.bindings;
        let input = &self.input;
        let mut hud = None;
        if input.pressed(b, Action::Pause) {
            hud = Some(HudAction::TogglePause);
        }
        if input.pressed(b, Action::SpeedUp) {
            hud = Some(HudAction::SpeedUp);
        }
        if input.pressed(b, Action::SpeedDown) {
            hud = Some(HudAction::SpeedDown);
        }
        if let Some(action) = hud {
            self.hud_action(action);
        }
    }

    /// Pause and speed go to the session (as commands and multipliers); the
    /// Menu button opens the pause menu; Confirm ends the deployment.
    fn hud_action(&mut self, action: HudAction) {
        if action == HudAction::OpenMenu {
            if !self.battle_ui.pause_open {
                self.toggle_pause_menu();
            }
            return;
        }
        let Some(session) = self.state.session_mut() else {
            return;
        };
        match action {
            HudAction::TogglePause => {
                let paused = session.paused();
                session.set_paused(!paused);
            }
            HudAction::SpeedUp => session.set_speed((session.speed() * 2.0).min(MAX_SPEED)),
            HudAction::SpeedDown => session.set_speed((session.speed() * 0.5).max(MIN_SPEED)),
            HudAction::ConfirmDeployment => {
                session.queue(il_sim_battle::CommandKind::ConfirmDeployment);
            }
            HudAction::OpenMenu => {}
        }
        self.refresh_title();
    }

    /// The pause menu's clicks (decision 10).
    fn pause_action(&mut self, action: PauseAction) {
        match action {
            PauseAction::Resume => self.toggle_pause_menu(),
            PauseAction::Surrender => {
                if let Some(session) = self.state.session_mut() {
                    session.surrender();
                }
                self.toggle_pause_menu();
            }
            // T2-091: the settings screen over the paused battle.
            PauseAction::Settings => {
                self.battle_ui.settings = Some(Box::new(il_ui::SettingsState::new(draft_from(
                    &self.launch.settings,
                    &self.regs,
                ))));
            }
            PauseAction::Quit => self.transition = Some(Transition::QuitToMenu),
            PauseAction::Save => self.open_save_dialog(),
            PauseAction::Load => self.open_load_list(),
        }
    }

    /// The card strip's clicks (decision 8).
    fn card_actions(&mut self, actions: &[CardAction]) {
        for action in actions {
            match *action {
                CardAction::Select { id, add } => self.selection.click(Some(id), add),
                CardAction::Centre(id) => {
                    let anchor = self
                        .state
                        .session()
                        .and_then(|s| s.view().regiment(id))
                        .map(|r| {
                            Vec2::new(
                                r.anchor_pos.x.to_f32_render(),
                                r.anchor_pos.y.to_f32_render(),
                            )
                        });
                    if let Some(a) = anchor {
                        self.camera_mut().center = a;
                    }
                }
            }
        }
    }

    /// The command card's clicks (decision 9): the same intents as the keys.
    fn command_action(&mut self, action: CommandAction) {
        let intent = match action {
            CommandAction::Halt => UiIntent::Halt,
            CommandAction::ArmAttackMove => {
                self.battle_ui.armed = match self.battle_ui.armed {
                    Some(Armed::AttackMove) => None,
                    None => Some(Armed::AttackMove),
                };
                return;
            }
            CommandAction::Withdraw => UiIntent::Withdraw,
            CommandAction::ToggleFire => UiIntent::ToggleFire,
            CommandAction::ToggleRun => {
                self.run = !self.run;
                UiIntent::SpeedMode(speed_mode(self.run))
            }
            CommandAction::Formation(n) => UiIntent::Formation(n),
            CommandAction::Ability(n) => {
                let cursor = self
                    .input
                    .cursor()
                    .and_then(|c| self.camera.map(|cam| cam.screen_to_world(c, self.screen())))
                    .unwrap_or(Vec2::ZERO);
                UiIntent::Ability { slot: n, cursor }
            }
            CommandAction::Preset(template) => {
                // During the deployment the preset re-lays the whole side,
                // selection or not (decision 6).
                let deploying = self
                    .state
                    .session()
                    .is_some_and(|s| s.view().phase() == BattlePhase::Deployment);
                if deploying {
                    if let Some(session) = self.state.session_mut()
                        && let Some(side) = session.observer_side()
                    {
                        let kinds = preset_deploy_commands(session.view(), side, &template);
                        for kind in kinds {
                            session.queue(kind);
                        }
                    }
                    return;
                }
                UiIntent::GroupPreset { template }
            }
        };
        self.send_intents(&[intent]);
    }

    /// The minimap's clicks (decision 11).
    fn minimap_action(&mut self, action: MinimapAction) {
        match action {
            MinimapAction::Pan(world) => self.camera_mut().center = world,
            MinimapAction::Order(world) => self.send_intents(&[UiIntent::Move { target: world }]),
        }
    }

    /// Selection gestures (REQ-INP-002): click, shift-click, box, double
    /// click by type, select all, control groups. Only the local player's
    /// regiments can be selected.
    fn apply_selection_input(&mut self) {
        let screen = self.screen();
        let Some(camera) = self.camera else {
            return;
        };
        // An armed cursor owns the left button (plan I4).
        if self.battle_ui.armed.is_some() {
            return;
        }
        let Some(session) = self.state.session() else {
            return;
        };
        let player = session.local_player();
        let view = session.view();
        let b = &self.bindings;
        let input = &self.input;
        let picker = Picker {
            view,
            camera,
            screen,
            player,
        };

        // Gestures, most specific first: a double click is also a click, so
        // the type selection must win over the plain one.
        if let Some(Gesture::Click { pos, .. }) = input.gesture(b, Action::SelectType) {
            let hit = picker.pick(pos);
            if let Some(id) = hit {
                let ids = regiments_of_type_on_screen(view, &picker.project(), player, id, screen);
                self.selection.set(ids);
            } else {
                self.selection.click(None, false);
            }
        } else if let Some(Gesture::Click { pos, .. }) = input.gesture(b, Action::SelectAdd) {
            self.selection.click(picker.pick(pos), true);
        } else if let Some(Gesture::Click { pos, .. }) = input.gesture(b, Action::Select) {
            self.selection.click(picker.pick(pos), false);
        }
        if let Some(Gesture::DragEnd { from, to, .. }) = input.gesture(b, Action::BoxSelectAdd) {
            self.selection.box_select(picker.in_box(from, to), true);
        } else if let Some(Gesture::DragEnd { from, to, .. }) = input.gesture(b, Action::BoxSelect)
        {
            self.selection.box_select(picker.in_box(from, to), false);
        }
        if input.pressed(b, Action::SelectAll) {
            self.selection.set(own_regiments(view, player));
        }
        for n in 0..il_ui::GROUPS {
            let group = n as u8;
            if input.pressed(b, Action::GroupSet(group)) {
                self.selection.set_group(n);
            }
            if input.pressed(b, Action::GroupRecall(group)) {
                self.selection.recall_group(n, input.mods().shift);
            }
        }
        // Regiments that died or changed hands leave every set.
        let own = own_regiments(view, player);
        self.selection.retain(|id| own.contains(&id));
    }

    /// Orders (REQ-INP-003): right click moves, or attacks a visible enemy
    /// under the cursor; right drag lays a line (T1-062 gesture); the armed
    /// attack-move cursor's left click (T2-090); halt, withdraw, run toggle,
    /// formation and ability hotkeys. Every intent becomes Commands queued
    /// on the session (REQ-INP-006).
    fn apply_order_input(&mut self) {
        let screen = self.screen();
        let Some(camera) = self.camera else {
            return;
        };
        if self.selection.is_empty() {
            self.battle_ui.armed = None;
            return;
        }
        let Some(session) = self.state.session() else {
            return;
        };
        let b = &self.bindings;
        let input = &self.input;
        let unproject = |p: Vec2| camera.screen_to_world(p, screen);
        let mut intents: Vec<UiIntent> = Vec::new();
        let mut armed = self.battle_ui.armed;
        if input.pressed(b, Action::OrderAttackMove) {
            armed = match armed {
                Some(Armed::AttackMove) => None,
                None => Some(Armed::AttackMove),
            };
        }
        if armed == Some(Armed::AttackMove) {
            // The armed cursor: a left click on the ground attack-moves, a
            // right click only cancels (plan decision 5).
            if let Some(Gesture::Click { pos, .. }) = input.gesture(b, Action::Select) {
                intents.push(UiIntent::AttackMove {
                    target: unproject(pos),
                });
                armed = None;
            } else if input.gesture(b, Action::OrderMove).is_some()
                || input.gesture(b, Action::OrderDragFormation).is_some()
            {
                armed = None;
            }
        } else if let Some(Gesture::DragEnd { from, to, .. }) =
            input.gesture(b, Action::OrderDragFormation)
        {
            let centroid = selection_centroid(session.view(), &self.selection.regiments)
                .unwrap_or(unproject(from));
            let flip = input.held(b, Action::OrderFlipFacing);
            if let Some(drag) = drag_formation(unproject(from), unproject(to), centroid, flip) {
                intents.push(UiIntent::DragFormation(drag));
            }
        } else if let Some(Gesture::Click { pos, .. }) = input.gesture(b, Action::OrderMove) {
            let view = session.view();
            let enemy = session.observer_side().and_then(|side| {
                let picker = Picker {
                    view,
                    camera,
                    screen,
                    player: session.local_player(),
                };
                pick_enemy_regiment(view, &picker.project(), camera.zoom, side, pos)
            });
            intents.push(match enemy {
                Some(target) => UiIntent::AttackRegiment { target },
                None => UiIntent::Move {
                    target: unproject(pos),
                },
            });
        }
        self.battle_ui.armed = armed;
        if input.pressed(b, Action::OrderHalt) {
            intents.push(UiIntent::Halt);
        }
        if input.pressed(b, Action::OrderWithdraw) {
            intents.push(UiIntent::Withdraw);
        }
        if input.pressed(b, Action::ToggleRun) {
            self.run = !self.run;
            intents.push(UiIntent::SpeedMode(speed_mode(self.run)));
        }
        if input.pressed(b, Action::ToggleFire) {
            intents.push(UiIntent::ToggleFire);
        }
        for n in 1..=il_ui::orders::ABILITY_HOTKEYS {
            if input.pressed(b, Action::Ability(n)) {
                let cursor = input.cursor().map(unproject).unwrap_or(Vec2::ZERO);
                intents.push(UiIntent::Ability { slot: n, cursor });
            }
        }
        for n in 1..=FORMATION_HOTKEYS {
            if input.pressed(b, Action::Formation(n)) {
                intents.push(UiIntent::Formation(n));
            }
        }
        self.send_intents(&intents);
    }

    /// The drag-formation preview (line and facing arrow) while the right
    /// button is down, in screen pixels.
    fn drag_preview(&self) -> Option<(Vec2, Vec2, Vec2)> {
        let session = self.state.session()?;
        let camera = self.camera?;
        let drag = self
            .input
            .drag(&self.bindings, Action::OrderDragFormation)?;
        if self.selection.is_empty() {
            return None;
        }
        let screen = self.screen();
        let from = camera.screen_to_world(drag.from, screen);
        let to = camera.screen_to_world(drag.to, screen);
        let centroid =
            selection_centroid(session.view(), &self.selection.regiments).unwrap_or(from);
        let flip = self.input.held(&self.bindings, Action::OrderFlipFacing);
        let DragFormation {
            anchor,
            forward,
            width,
        } = drag_formation(from, to, centroid, flip)?;
        let tip = anchor + forward * (width * PREVIEW_ARROW_FRACTION).max(PREVIEW_ARROW_MIN_M);
        Some((drag.from, drag.to, camera.world_to_screen(tip, 0.0, screen)))
    }

    /// Polls the hot reload (`dev` builds): swaps the app's registries,
    /// bindings and block sheet and returns the new registries for the
    /// state to take (the battle's world, the editor's document).
    fn poll_hot_reload(&mut self) -> Option<Arc<Registries>> {
        #[cfg(feature = "dev")]
        {
            let hr = self.hot_reload.as_mut()?;
            let swapped = hr.poll();
            for event in hr.take_events() {
                match event {
                    il_data::hot_reload::ReloadEvent::Failed(diags) => {
                        eprintln!("hot reload rejected (previous content kept):\n{diags}");
                    }
                    other => eprintln!("hot reload: {other:?}"),
                }
            }
            let regs = swapped?;
            self.bindings = load_bindings(&regs, &self.launch.settings);
            self.block_set = il_render::block_set_index(&regs);
            self.audio
                .load_music(&regs, &self.launch.content_root.join("assets"));
            self.regs = regs.clone();
            Some(regs)
        }
        #[cfg(not(feature = "dev"))]
        {
            None
        }
    }

    /// The overlays of the frame being made: a capture's own while one is
    /// posed, else the ones switched on by hand, which are developer
    /// tooling in the window.
    fn overlays(&self) -> DebugFlags {
        match self.shot_overlays {
            Some(flags) => flags,
            None if DEV => self.debug,
            None => DebugFlags::default(),
        }
    }

    /// Takes the battle's newest frame (hot reload and the overlays' needs
    /// sent first; with `--single-thread-sim` this steps the sim).
    fn advance_battle(&mut self, dt: f64) {
        let reloaded = self.poll_hot_reload();
        // A capture's overlays need their share of the frame as the
        // window's do (the slots, the paths): found by T4-052, whose check
        // of docs/08 §4 item 5 read a `paths` capture with no path on it.
        let detail = frame_detail(self.overlays());
        let clock = self.clock;
        let Some(session) = self.state.session_mut() else {
            return;
        };
        if clock.is_fixed() {
            session.set_frame_time(clock.now());
        }
        if let Some(regs) = reloaded {
            session.replace_registries(regs);
            // A sprite set's index or icon may have changed with the content.
            self.card_icons.clear();
        }
        session.set_detail(detail);
        let mut ticks = 0;
        if session.update(clock.now()) {
            let f = session.frame();
            ticks = f.ticks;
            self.step_seconds += f.step_seconds;
            self.audio.collect(&f.events);
            if self.script.is_some() {
                self.script_events
                    .extend(f.events.iter().map(il_cli::play::event_name));
            }
            if let Some(run) = self.perf.as_mut() {
                run.tick_samples(&f.tick_samples);
            }
        }
        self.ticks_since_title += ticks;
        self.frame_timer.frame(dt, ticks);
    }

    /// The editor's frame (T3-060): hot reload, the frame's keys and
    /// gestures, then the line overlays (the panels run with egui below).
    fn editor_frame(&mut self, dt: f32, screen: Vec2) {
        let reloaded = self.poll_hot_reload();
        let (pointer_over_ui, keyboard_in_ui) = self.ui.as_ref().map_or((false, false), |ui| {
            (ui.wants_pointer(), ui.wants_keyboard())
        });
        let Some(session) = self.state.editor_mut() else {
            return;
        };
        if let Some(regs) = reloaded {
            session.set_registries(regs);
        }
        let effects = session.handle_input(&EditorInput {
            bindings: &self.bindings,
            input: &self.input,
            screen,
            dt,
            pointer_over_ui,
            keyboard_in_ui,
        });
        self.lines.clear();
        session.build_lines(screen, &mut self.lines);
        self.apply_editor_effects(effects);
    }

    /// What the editor asked the app for.
    fn apply_editor_effects(&mut self, effects: Vec<EditorEffect>) {
        for effect in effects {
            match effect {
                EditorEffect::TerrainChanged => {
                    if let Some(session) = self.state.editor() {
                        self.pending_terrain = Some(Arc::new(session.view.terrain.clone()));
                        self.pending_clear_terrain = false;
                    }
                }
                EditorEffect::Saved(saved) => {
                    eprintln!(
                        "map saved: {} and {}",
                        saved.json5.display(),
                        saved.hgt.display()
                    );
                }
                EditorEffect::QuitToMenu => self.transition = Some(Transition::QuitToMenu),
            }
        }
    }

    /// T2-100: the frame's events to the audio router, starting the
    /// battle's sound set on the first frame a session is up.
    fn route_audio(&mut self, screen: Vec2) {
        let camera = *self.camera_mut();
        let Some(session) = self.state.session() else {
            return;
        };
        let observer_side = session.observer_side();
        if !self.audio.has_battle() {
            // The side the player came with, not the one they own in this
            // frame: under `--ai` the engine takes it at tick 1, and the
            // first frame that is heard may already be past it.
            let came_as = session.came_as();
            let view = session.view();
            let faction = came_as
                .and_then(|s| view.sides().get(usize::from(s)))
                .map(|s| s.faction.clone());
            let assets_root = self.launch.content_root.join("assets");
            let seed = session.setup().map(|s| s.seed);
            self.audio
                .start_battle(&self.regs, faction.as_ref(), &assets_root, seed, came_as);
        }
        // The application's clock: on the fixed one a frame is a sixtieth
        // of a second however long the machine took, so the router's
        // intervals and the sound log do not depend on it (T5-060).
        let now_ms = self
            .clock
            .now()
            .saturating_duration_since(self.started)
            .as_millis() as u64;
        self.audio
            .frame(session.view(), &camera, screen, now_ms, observer_side);
    }

    /// T5-060: where the player is, to the music director; once a frame,
    /// in every state.
    fn music_frame(&mut self) {
        let now_ms = self
            .clock
            .now()
            .saturating_duration_since(self.started)
            .as_millis() as u64;
        let mut input = MusicInput {
            scene: MusicScene::Menu,
            faction: None,
            engaged: 0,
            hold: false,
            ended: None,
            now_ms,
        };
        let battle_faction;
        match &self.state {
            AppState::MainMenu(_) | AppState::Editor(_) => {}
            AppState::Campaign(campaign) => {
                input.scene = MusicScene::Campaign;
                input.faction = campaign
                    .view
                    .factions
                    .get(usize::from(campaign.faction.0))
                    .map(|f| &f.content);
            }
            AppState::Battle(session) => {
                let view = session.view();
                let side = self.audio.listening_side(session.observer_side());
                battle_faction = crate::audio::observer_faction(view, side);
                input.scene = MusicScene::Battle;
                input.faction = battle_faction.as_ref();
                input.engaged = crate::audio::engaged(view);
                input.hold = view.phase() == BattlePhase::Pursuit;
                // A draw, or a battle nobody here fights, is nobody's
                // victory: the battle's own music stays.
                input.ended = session.result().and_then(|r| Some(r.winner? == side?));
            }
        }
        self.audio.music(&input);
    }

    /// The measured run's part of a frame (T4-032): starts it on the first
    /// frame (the battle was held paused until now), puts the camera at the
    /// zoom of the step the shown tick belongs to and marks the frame with
    /// it. False once the run is over and the window is closing.
    fn perf_frame(&mut self) -> bool {
        let now = Instant::now();
        let camera_zoom = self.camera_mut().zoom;
        let Some((tick, ended)) = self
            .state
            .session()
            .map(|s| (s.view().tick().0, s.result().is_some()))
        else {
            return true;
        };
        let Some(run) = self.perf.as_mut() else {
            return true;
        };
        let mut begun_now = false;
        let step = if run.has_begun() {
            Ok(())
        } else {
            begun_now = true;
            run.begin(camera_zoom, now)
        }
        .and_then(|()| match run.step_of(tick) {
            Some(_) if ended => Err(perf::ended_early(run.plan(), tick)),
            Some(_) if run.overdue(now) => Err(perf::stood_still(tick)),
            step => Ok(step.map(|i| (i, run.zoom(i), run.enters(i)))),
        });
        match step {
            Ok(Some((step, zoom, entering))) => {
                self.perf_tag = PerfRun::tag(step);
                // Each step looks at the fight as it stands when it begins.
                let focus = self
                    .state
                    .session()
                    .filter(|_| entering)
                    .and_then(|s| scene::battle_focus(s.view()));
                let camera = self.camera_mut();
                camera.zoom = zoom;
                if let Some(focus) = focus {
                    camera.center = focus;
                }
                if begun_now && let Some(session) = self.state.session_mut() {
                    session.set_paused(false);
                }
                true
            }
            Ok(None) => {
                self.perf_tag = 0;
                self.perf_after += 1;
                if self.perf_after > PERF_DRAIN_FRAMES {
                    self.finish_perf(None);
                    return false;
                }
                true
            }
            Err(e) => {
                self.finish_perf(Some(e));
                false
            }
        }
    }

    /// Ends the measured run: the report is written (or the error kept)
    /// and the window closes; `il_app::cli` turns the result into the
    /// command's exit code.
    fn finish_perf(&mut self, error: Option<anyhow::Error>) {
        let run = self.perf.take();
        let result = match (error, run, self.renderer.as_ref()) {
            (Some(e), _, _) => Err(e),
            (None, Some(mut run), Some(host)) => {
                host.take_samples(&mut self.frame_samples);
                for s in self.frame_samples.drain(..) {
                    run.rendered(s.tag, s.at, f64::from(s.render_ms), s.drawn);
                }
                let adapter = host.adapter().clone();
                if self.launch.json {
                    run.finish(self.surface_size, &adapter, &mut std::io::stderr().lock())
                } else {
                    run.finish(self.surface_size, &adapter, &mut std::io::stdout().lock())
                }
            }
            _ => Err(anyhow!("the measured run ended without a renderer")),
        };
        self.perf_result = Some(result);
        self.exit = true;
    }

    /// Builds the render snapshot, the line scene and the sprite scene for
    /// the battle through the builder the capture command shares (T4-030).
    fn build_battle_scene(&mut self, screen: Vec2, time: f32) {
        let camera = *self.camera_mut();
        let Some(session) = self.state.session() else {
            return;
        };
        let view = session.view();
        // SIM-WTH-003 (T5-030): the battle's weather tints the field.
        self.field_tint = il_render::FieldTint::of_battle(view, &self.regs);
        let inputs = SceneInputs {
            view,
            regs: &self.regs,
            camera,
            screen,
            alpha: session.alpha(self.clock.now()),
            time,
            selected: &self.selection.regiments,
            corpses: session.corpses(),
            // SIM-VIS-004 (T2-060): the local player's fog of war.
            observer_side: session.observer_side(),
            // REQ-RNDR-004 (T3-031): the tier from the Video settings.
            detail_z1: self.launch.settings.detail_z1,
            detail_z2: self.launch.settings.detail_z2,
            block_set: self.block_set,
            atlases: &self.atlases,
            side_colours: session.side_colours(),
            debug: self.overlays(),
            // The flow overlay shows the selected regiment's side (else 0).
            flow_side: self
                .selection
                .regiments
                .first()
                .and_then(|id| view.regiment(*id))
                .map_or(0, |r| r.side),
        };
        scene::build_battle_scene(
            &inputs,
            &mut self.snapshot,
            &mut self.scene,
            &mut self.lines,
        );
    }

    /// Assembles this frame's job from the scenes, the UI and whatever is
    /// pending (resize, vsync, terrain, sheets) and hands it to the render
    /// host (T3-030). The scene buffers swap into the job and a recycled
    /// job's buffers swap back, so no frame allocates.
    fn submit_frame(&mut self, ui: Option<UiFrame>) {
        let Some(host) = self.renderer.as_mut() else {
            return;
        };
        let mut job = host
            .recycle()
            .or_else(|| self.job_pool.pop())
            .unwrap_or_default();
        match (&self.bench, &self.state) {
            // The bench draws the same 32k instances every frame.
            (Some(bench), _) => job.sprites = bench.scene.clone(),
            (None, AppState::Battle(_)) => {
                std::mem::swap(&mut job.sprites, &mut self.scene);
                job.camera = self.camera;
            }
            // T3-060: the editor draws its terrain and lines, no sprites.
            (None, AppState::Editor(session)) => job.camera = Some(session.view.camera),
            // T5-051: the campaign map is projected here, and no
            // battlefield is drawn under it.
            (None, AppState::Campaign(_)) => job.camera = None,
            (None, AppState::MainMenu(_)) => {}
        }
        let campaign = self.bench.is_none() && self.state.is_campaign();
        if let (true, AppState::Campaign(session)) = (campaign, &mut self.state) {
            std::mem::swap(&mut job.fills, &mut session.fills);
            std::mem::swap(&mut job.overlay, &mut session.overlay);
        }
        self.last_line_segments = self.lines.segment_count();
        std::mem::swap(&mut job.lines, &mut self.lines);
        job.ui = ui;
        job.clear = if campaign {
            ClearColour::SEA
        } else {
            ClearColour::FIELD
        };
        // A recycled job keeps its last tint: every frame sets its own.
        job.tint = match (&self.bench, &self.state) {
            (None, AppState::Battle(_)) => self.field_tint,
            _ => il_render::FieldTint::NONE,
        };
        job.resize = self.pending_resize.take();
        job.vsync = self.pending_vsync.take();
        job.terrain = self.pending_terrain.take();
        job.clear_terrain = std::mem::take(&mut self.pending_clear_terrain);
        job.atlases.append(&mut self.pending_atlases);
        job.tag = self.perf_tag;
        if std::mem::take(&mut self.hold_frame) {
            host.hold(job);
        } else {
            host.submit(job);
        }
        self.last_submit = Some(Instant::now());
        if let Some(run) = self.perf.as_mut() {
            host.take_samples(&mut self.frame_samples);
            for s in self.frame_samples.drain(..) {
                run.rendered(s.tag, s.at, f64::from(s.render_ms), s.drawn);
            }
        }
        if let Some(e) = host.stats().error {
            eprintln!("fatal render error: {e}");
            std::process::exit(1);
        }
    }

    /// On the fixed clock (T4-031) a battle is told the frame's time before
    /// anything of the frame reaches it. A request sent first (a script's
    /// key that changes the speed) started the battle's pacing at the
    /// machine's time, and how many ticks the first frame then stepped
    /// depended on how fast the machine had drawn the frames before it:
    /// none on one system, four on another (found by T5-060's campaign
    /// script, whose battle stood at tick 4 in its first frame on Linux).
    fn stamp_battle_time(&mut self) {
        let clock = self.clock;
        if clock.is_fixed()
            && let Some(session) = self.state.session_mut()
        {
            session.set_frame_time(clock.now());
        }
    }

    /// One frame: the input since the last, the battle's or the editor's
    /// step, the panels, the picture. A script that drives the application
    /// (T4-031) acts before the frame and looks at it after.
    pub fn frame(&mut self) -> Flow {
        self.stamp_battle_time();
        if let Some(mut script) = self.script.take() {
            script.before_frame(self);
            self.script = Some(script);
        }
        // Again: the script may have opened a battle.
        self.stamp_battle_time();
        self.frame_inner();
        if let Some(mut script) = self.script.take() {
            script.after_frame(self);
            self.script = Some(script);
        }
        // The frame's transition is applied once the frame has been
        // looked at: a script's record of it names the state it showed.
        self.apply_transition();
        self.clock.end_frame();
        if self.exit {
            Flow::Exit
        } else {
            Flow::Continue
        }
    }

    fn frame_inner(&mut self) {
        // T3-030 pacing: the previous job must have been picked up, or one
        // display period must have passed (then it is replaced and counted).
        if let (Some(host), Some(t)) = (self.renderer.as_ref(), self.last_submit) {
            host.wait_taken(t + self.frame_period);
        }
        let now = self.clock.now();
        let dt = self
            .last_frame
            .map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        self.last_frame = Some(now);
        let since_start = now.saturating_duration_since(self.started);
        self.input.begin_frame(since_start.as_secs_f64());
        if let Some(ui) = self.ui.as_mut() {
            ui.set_time(since_start.as_secs_f64());
        }
        let screen = self.screen();
        let time = since_start.as_secs_f32();
        // The profiler's build row starts after the sim step (T3-030).
        let mut build_start = now;

        if let Some(bench) = self.bench.as_mut() {
            if self.frames > 0 {
                bench.record(dt);
            }
            if bench.done() {
                let pass = bench.report();
                self.exit = true;
                if !pass {
                    std::process::exit(2);
                }
                return;
            }
        } else if self.state.is_battle() {
            // T2-091: a settings screen capturing a chord owns the input.
            let capturing = self.capturing_chord();
            // T4-032: a measured run takes no input; its camera is the sweep's.
            let measuring = self.perf.is_some();
            if capturing {
                self.capture_chord();
            } else if !measuring {
                self.apply_camera_input(dt as f32);
                self.apply_toggles();
                self.apply_selection_input();
                self.apply_order_input();
            }
            self.advance_battle(dt);
            if measuring && !self.perf_frame() {
                return;
            }
            build_start = Instant::now();
            if !measuring && self.state.session().is_some_and(|s| s.result().is_some()) {
                self.write_replay_now();
            }
            self.build_battle_scene(screen, time);
            self.route_audio(screen);
        } else if self.state.is_editor() {
            // T3-060: the editor's frame.
            self.apply_camera_input(dt as f32);
            self.editor_frame(dt as f32, screen);
            build_start = Instant::now();
        } else if self.state.is_campaign() {
            // T5-051: the campaign's frame.
            if !self.capturing_chord() {
                self.apply_camera_input(dt as f32);
            }
            self.campaign_frame(dt as f32, screen);
            build_start = Instant::now();
        }
        self.music_frame();

        let drag_preview = self.drag_preview();
        let mut ui_out = None;
        // REQ-UI-006 (decision 7): text scales with the window height.
        if let Some(ui) = self.ui.as_ref() {
            let native = ui.native_scale(self.window.as_deref());
            let logical_height = (screen.y / native).max(1.0);
            let zoom = battle_ui::zoom_factor(logical_height, self.ui_scale_user);
            if (zoom - self.zoom_applied).abs() > 1e-3 {
                ui.ctx().set_zoom_factor(zoom);
                self.zoom_applied = zoom;
            }
        }
        if let (Some(ui), None) = (self.ui.as_mut(), &self.bench) {
            let window = self.window.as_deref();
            match &self.state {
                AppState::Battle(session) => {
                    let mut stats = session.frame().stats.clone();
                    self.frame_timer.fill(&mut stats);
                    stats.sim_thread = session.is_threaded();
                    stats.frame_age_ms = now
                        .saturating_duration_since(session.frame().clock.at)
                        .as_secs_f32()
                        * 1000.0;
                    stats.build_ms = self.build_ms;
                    if let Some(host) = self.renderer.as_ref() {
                        let rs = host.stats();
                        stats.render_ms = rs.render_ms;
                        stats.render_fps = rs.fps;
                        stats.frames_dropped = rs.dropped;
                        stats.render_thread = host.is_threaded();
                    }
                    stats.soldiers = self.snapshot.counts.soldiers;
                    stats.regiments = self.snapshot.counts.regiments;
                    stats.visible_soldiers = self.snapshot.counts.visible_soldiers;
                    stats.blocks = self.snapshot.counts.blocks;
                    stats.tier = self
                        .regs
                        .locale
                        .get(match self.snapshot.tier {
                            il_render::DetailTier::Detailed => "il.lod.detailed",
                            il_render::DetailTier::Reduced => "il.lod.reduced",
                            il_render::DetailTier::Aggregation => "il.lod.aggregation",
                        })
                        .to_string();
                    stats.accumulator_alpha = session.alpha(now);
                    let show_profiler = self.show_profiler;
                    let box_drag = self
                        .input
                        .drag(&self.bindings, Action::BoxSelect)
                        .or_else(|| self.input.drag(&self.bindings, Action::BoxSelectAdd))
                        .map(|d| (d.from, d.to));
                    let phase = session.view().phase();
                    let hud = HudModel {
                        tick: session.view().tick(),
                        phase: self
                            .regs
                            .locale
                            .get(match phase {
                                BattlePhase::Deployment => "il.battle.phase.deployment",
                                BattlePhase::Battle => "il.battle.phase.battle",
                                BattlePhase::Pursuit => "il.battle.phase.pursuit",
                                BattlePhase::Ended => "il.battle.phase.ended",
                            })
                            .to_string(),
                        deploying: phase == BattlePhase::Deployment,
                        paused: session.paused(),
                        speed: session.speed(),
                        run: self.run,
                        commands: session.frame().fed_commands + session.frame().ai_commands,
                        locale: &self.regs.locale,
                    };
                    let locale = &self.regs.locale;
                    let events: Vec<_> = session.events().iter().cloned().collect();
                    // T2-090: the panels' models.
                    let rows = battle_ui::selection_rows(session, &self.selection);
                    let card_icons = &mut self.card_icons;
                    let icon_ctx = ui.ctx().clone();
                    let cards = battle_ui::card_models(
                        session,
                        &self.selection,
                        &mut |index, set, side| card_icons.get(&icon_ctx, index, set, side),
                    );
                    let card_model = CardStripModel {
                        cards: &cards,
                        locale,
                    };
                    let command = battle_ui::command_model(
                        session,
                        &self.selection,
                        &rows,
                        &self.regs,
                        self.run,
                        self.battle_ui.armed,
                    );
                    let tallies = battle_ui::tallies(session);
                    let camera = self.camera.unwrap_or_else(|| Camera::new(Vec2::ZERO));
                    let mini = battle_ui::minimap_data(
                        session,
                        &self.selection.regiments,
                        &camera,
                        screen,
                    );
                    let map = session.view().map();
                    let minimap_input = MinimapInput {
                        map,
                        zone_colours: &mini.zone_colours,
                        zone_crossing: &mini.zone_crossing,
                        discs: &mini.discs,
                        blocks: &mini.blocks,
                        viewport: mini.viewport,
                    };
                    // T5-041: a campaign's battle is saved and loaded from
                    // its pause menu.
                    let in_campaign = self.parked.is_some();
                    let pause = PauseModel {
                        battle: true,
                        can_surrender: session.observer_side().is_some()
                            && phase != BattlePhase::Ended
                            && !session.is_replay(),
                        has_settings: true,
                        saves: in_campaign,
                        can_save: phase != BattlePhase::Ended,
                        locale,
                    };
                    let save_name = crate::campaign_saves::name_state(
                        &self.launch.saves_dir,
                        self.battle_ui.save_as.as_ref(),
                    );
                    let save_as = &mut self.battle_ui.save_as;
                    let load_list = self.battle_ui.load_list.as_deref();
                    let mut saves_click = (None, None);
                    let result_sides = session
                        .result()
                        .map(|r| battle_ui::result_sides(session, r))
                        .unwrap_or_default();
                    // T5-052: a campaign's battle goes back to its campaign.
                    let continues = self.parked.is_some();
                    let can_rematch =
                        !continues && !session.is_replay() && session.setup().is_some();
                    let battle_settings = &mut self.battle_ui.settings;
                    let mut settings_click = None;
                    let pause_open = self.battle_ui.pause_open;
                    let loading = self.loading.as_ref().map(|l| l.model.clone());
                    let armed = self.battle_ui.armed;
                    let replay_path = self.last_replay.as_ref().map(|p| p.display().to_string());
                    let minimap = &mut self.battle_ui.minimap;
                    let mut hud_click = None;
                    let mut card_clicks = Vec::new();
                    let mut command_click = None;
                    let mut minimap_click = None;
                    let mut pause_click = None;
                    let mut result_click = None;
                    let out = ui.run(window, |ctx| {
                        if show_profiler {
                            profiler_overlay(ctx, locale, &stats);
                            event_panel(ctx, locale, &events);
                        }
                        if let Some((from, to)) = box_drag {
                            selection_box(ctx, from, to);
                        }
                        if let Some((from, to, tip)) = drag_preview {
                            drag_formation_preview(ctx, from, to, tip);
                        }
                        if armed.is_some() {
                            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                        }
                        casualties_line(ctx, &tallies, locale);
                        card_clicks = card_strip(ctx, &card_model);
                        command_click = command_card(ctx, &command);
                        minimap_click = minimap.show(ctx, &minimap_input);
                        hud_click = battle_hud(ctx, &hud);
                        if save_as.is_some() || load_list.is_some() {
                            saves_click = crate::campaign_saves::overlays(
                                ctx, save_as, save_name, load_list, locale,
                            );
                        } else if pause_open {
                            pause_click = pause_menu(ctx, &pause);
                        }
                        if let Some(state) = battle_settings.as_mut() {
                            settings_click = il_ui::settings_screen(ctx, state, locale, true);
                        }
                        // T2-070/T2-091: the result screen once the battle ended.
                        if let Some(result) = session.result() {
                            result_click = il_ui::result_screen(
                                ctx,
                                &il_ui::ResultScreenModel {
                                    winner: result.winner,
                                    duration: il_ui::clock(il_core::Tick(result.duration_ticks)),
                                    sides: &result_sides,
                                    replay_path: replay_path.as_deref(),
                                    can_rematch,
                                    continues,
                                    locale,
                                },
                            );
                        }
                        // T5-054: a save with a battle in it is about to open.
                        if let Some(loading) = &loading {
                            il_ui::loading_screen(ctx, loading, locale);
                        }
                    });
                    ui_out = Some(out);
                    if let Some(action) = hud_click {
                        self.hud_action(action);
                    }
                    self.card_actions(&card_clicks);
                    if let Some(action) = command_click {
                        self.command_action(action);
                    }
                    if let Some(action) = minimap_click {
                        self.minimap_action(action);
                    }
                    if let Some(action) = pause_click {
                        self.pause_action(action);
                    }
                    self.saves_clicks(saves_click.0, saves_click.1);
                    match result_click {
                        Some(il_ui::ResultAction::Menu) => {
                            self.transition = Some(Transition::QuitToMenu);
                        }
                        Some(il_ui::ResultAction::Rematch) => self.rematch(),
                        Some(il_ui::ResultAction::Continue) => {
                            self.transition = Some(Transition::ContinueCampaign);
                        }
                        None => {}
                    }
                    if let Some(action) = settings_click
                        && let Some(mut state) = self.battle_ui.settings.take()
                        && !self.settings_action(&mut state, action)
                    {
                        self.battle_ui.settings = Some(state);
                    }
                }
                AppState::MainMenu(_) | AppState::Editor(_) | AppState::Campaign(_) => {}
            }
        }
        // T5-051: the campaign's panels (the session needs `&mut`).
        if self.state.is_campaign()
            && self.bench.is_none()
            && let Some(mut ui) = self.ui.take()
        {
            let window = self.window.clone();
            let out = self.campaign_panels(&mut ui, window.as_deref());
            ui_out = Some(out);
            self.ui = Some(ui);
        }
        // T3-060: the editor's panels (the session needs `&mut`, so the
        // egui context is taken out for the call).
        if self.state.is_editor()
            && self.bench.is_none()
            && let Some(mut ui) = self.ui.take()
        {
            let window = self.window.clone();
            let mut effects = Vec::new();
            let out = ui.run(window.as_deref(), |ctx| {
                if let AppState::Editor(session) = &mut self.state {
                    effects = session.ui(ctx);
                }
            });
            ui_out = Some(out);
            self.ui = Some(ui);
            self.apply_editor_effects(effects);
        }
        // T2-091: the menu screens (they need the app mutably, so the
        // egui context is taken out for the call).
        if matches!(self.state, AppState::MainMenu(_)) && self.bench.is_none() {
            if self.capturing_chord() {
                self.capture_chord();
            }
            if let Some(mut ui) = self.ui.take() {
                let window = self.window.clone();
                let (out, exit) = self.menu_frame(&mut ui, window.as_deref());
                ui_out = Some(out);
                self.ui = Some(ui);
                if exit {
                    self.exit = true;
                }
            }
        }
        // A shot without the panels still applies the UI's textures.
        let hide_ui = std::mem::take(&mut self.hide_ui);
        let ui_frame = ui_out.map(|o| UiFrame {
            textures_delta: o.textures_delta,
            primitives: if hide_ui { Vec::new() } else { o.primitives },
            pixels_per_point: o.pixels_per_point,
        });
        let build_ms = build_start.elapsed().as_secs_f32() * 1000.0;
        if let (Some(run), Some(step)) =
            (self.perf.as_mut(), (self.perf_tag as usize).checked_sub(1))
        {
            let counts = &self.snapshot.counts;
            run.built(
                step,
                f64::from(build_ms),
                self.snapshot.tier,
                counts.visible_soldiers - counts.corpses,
                counts.blocks,
            );
        }
        self.build_ms = if self.frames == 0 {
            build_ms
        } else {
            self.build_ms * 0.9 + build_ms * 0.1
        };
        self.submit_frame(ui_frame);
        self.note_loaded();

        self.input.end_frame();
        self.frames += 1;
        if self.frames.is_multiple_of(TITLE_EVERY_FRAMES) {
            self.refresh_title();
        }
    }

    /// Puts the loading screen up for `then` (T5-054): the frames drawn
    /// until the transition is applied show it, and the load is timed
    /// from `since` (now, without one). With nothing to say of what is
    /// loaded the transition is taken as any other.
    pub(crate) fn begin_loading(
        &mut self,
        model: Option<il_ui::LoadingModel>,
        then: Transition,
        since: Option<Instant>,
    ) {
        self.load_started = Some(since.unwrap_or_else(Instant::now));
        match model {
            Some(model) if self.ui.is_some() => {
                self.loading = Some(Loading {
                    model,
                    then,
                    measured: false,
                });
            }
            _ => self.transition = Some(then),
        }
    }

    /// What the loading screen says of a save that opens in a battle;
    /// `None` for any other transition.
    fn loading_for(&self, transition: &Transition) -> Option<il_ui::LoadingModel> {
        let Transition::LoadSave(path) = transition else {
            return None;
        };
        if !crate::campaign_saves::is_campaign(path) {
            return None;
        }
        let header = il_save::read_header(path).ok()?;
        header.tick?;
        Some(il_ui::LoadingModel::Save {
            summary: header.summary,
        })
    }

    /// Whether a battle's load is being timed.
    pub(crate) fn timing_load(&self) -> bool {
        self.load_started.is_some()
    }

    /// The first frame of a battle has been drawn: a load that was being
    /// timed is over.
    fn note_loaded(&mut self) {
        if !self.state.is_battle() {
            return;
        }
        let Some(started) = self.load_started.take() else {
            return;
        };
        self.loads.push(LoadTime {
            ms: started.elapsed().as_secs_f64() * 1000.0,
            soldiers: self.snapshot.counts.soldiers,
            regiments: self.snapshot.counts.regiments,
        });
    }

    /// Applies the frame's state transition (SAD §6.1).
    fn apply_transition(&mut self) {
        let transition = match self.loading.take() {
            // The loading screen has been drawn: now what it stood for,
            // and nothing a click under it may have asked for.
            Some(mut loading) => {
                self.transition = None;
                // A window is measured in the frame it opens in and shown
                // in the next: the screen stays for that one.
                if !loading.measured && self.ui.as_ref().is_some_and(UiContext::laying_out) {
                    loading.measured = true;
                    self.loading = Some(loading);
                    return;
                }
                loading.then
            }
            None => {
                let Some(transition) = self.transition.take() else {
                    return;
                };
                // A save that opens in a battle shows the loading screen
                // for a frame first.
                if self.ui.is_some()
                    && let Some(model) = self.loading_for(&transition)
                {
                    self.begin_loading(Some(model), transition, None);
                    return;
                }
                transition
            }
        };
        self.apply(transition);
        // A load that did not end in a battle is not a battle's load.
        if !self.state.is_battle() {
            self.load_started = None;
        }
    }

    fn apply(&mut self, transition: Transition) {
        // T5-052: the campaign's transitions.
        match transition {
            Transition::StartCampaign { map, faction, seed } => {
                self.start_campaign(&map, &faction, seed);
                return;
            }
            Transition::FightCampaignBattle => {
                self.fight_campaign_battle();
                return;
            }
            Transition::ContinueCampaign => {
                self.continue_campaign();
                return;
            }
            // T5-041: a campaign's save opens its campaign, on the map or
            // inside the battle it was written in.
            Transition::LoadSave(path) if crate::campaign_saves::is_campaign(&path) => {
                self.load_campaign(&path);
                return;
            }
            _ => {}
        }
        // Leaving a battle writes its replay first (T2-101, decision 17).
        if matches!(transition, Transition::QuitToMenu | Transition::LoadSave(_)) {
            self.write_replay_now();
        }
        let regs = self.regs.clone();
        let regs_build = regs.clone();
        let regs_load = regs.clone();
        let regs_editor = regs.clone();
        let threads = self.launch.threads;
        let threaded = !self.launch.single_thread_sim;
        let ai = self.launch.ai.clone();
        let menu = self.menu();
        let mod_roots = menu.mods.clone();
        let target = self.editor_target();
        let state = std::mem::replace(&mut self.state, AppState::MainMenu(MenuState::default()));
        self.state = state.apply(
            transition,
            |path| start_battle(path, regs, threads, ai).map(|s| BattleHandle::new(s, threaded)),
            |setup, stem, ai| {
                start_from_setup(setup, stem, regs_build, threads, ai)
                    .map(|s| BattleHandle::new(s, threaded))
            },
            |path| {
                crate::replay_io::load_save(path, regs_load, threads)
                    .map(|s| BattleHandle::new(s, threaded))
            },
            |map, blank| open_editor(map, blank, regs_editor, mod_roots, target),
            || menu,
        );
        // Whatever replaced the battle, its campaign is left with it.
        self.parked = None;
        self.reset_battle_state();
        self.refresh_title();
    }

    /// The New campaign form's Start (T5-052): the campaign opens on its
    /// map; a start the content refuses stays in the menu with the reason.
    fn start_campaign(&mut self, map: &ContentId, faction: &ContentId, seed: u64) {
        match crate::campaign::CampaignSession::start(self.regs.clone(), map, faction, seed, false)
        {
            Ok(mut session) => {
                session.set_workers(!self.launch.single_thread_sim, self.launch.threads);
                session.set_saves(Some(self.launch.saves_dir.clone()));
                self.state = AppState::Campaign(Box::new(session));
                self.parked = None;
                self.reset_battle_state();
            }
            Err(e) => {
                if let AppState::MainMenu(menu) = &mut self.state {
                    menu.error = Some(format!("{map}: {e:#}"));
                }
            }
        }
        self.refresh_title();
    }

    /// The battle's choice was Fight (T5-052): the battle the campaign's
    /// turn waits for opens as a battle of this window, the player on
    /// their side, and the campaign waits beside it. A battle that cannot
    /// be opened leaves the campaign at the choice with the reason.
    fn fight_campaign_battle(&mut self) {
        let threads = self.launch.threads;
        let threaded = !self.launch.single_thread_sim;
        let camera = self.camera;
        let state = std::mem::replace(&mut self.state, AppState::MainMenu(MenuState::default()));
        let AppState::Campaign(mut session) = state else {
            self.state = state;
            return;
        };
        // The choice is answered, whatever a click under the loading
        // screen asked for.
        session.wants_fight = false;
        session.fight_chosen = None;
        match session.open_battle(threads, &self.launch.ai) {
            Ok((battle, id)) => {
                self.state = AppState::Battle(Box::new(BattleHandle::new(battle, threaded)));
                self.parked = Some(Parked {
                    session,
                    battle: id,
                    camera,
                });
                self.reset_battle_state();
            }
            Err(e) => {
                session.battle_failed(&e);
                self.state = AppState::Campaign(session);
            }
        }
        self.refresh_title();
    }

    /// Opens a campaign's save (T5-041): on its map, or in the battle it
    /// was written in with the campaign waiting beside it. A save that
    /// does not load leaves for the main menu with the reason, as a
    /// battle's does.
    fn load_campaign(&mut self, path: &Path) {
        // The battle being left writes its replay first, as for any load.
        self.write_replay_now();
        let threaded = !self.launch.single_thread_sim;
        let loaded = crate::campaign_saves::load(
            path,
            &self.regs,
            self.launch.threads,
            self.launch.debug_view,
        );
        match loaded {
            Ok(loaded) => {
                let mut session = loaded.session;
                session.set_workers(threaded, self.launch.threads);
                session.set_saves(Some(self.launch.saves_dir.clone()));
                match loaded.battle {
                    Some((battle, id)) => {
                        self.state =
                            AppState::Battle(Box::new(BattleHandle::new(battle, threaded)));
                        self.parked = Some(Parked {
                            session,
                            battle: id,
                            camera: None,
                        });
                    }
                    None => {
                        self.state = AppState::Campaign(session);
                        self.parked = None;
                    }
                }
            }
            Err(e) => {
                let mut menu = self.menu();
                menu.error = Some(self.regs.locale.fmt(
                    "il.load.failed",
                    &[
                        ("path", &path.display() as &dyn std::fmt::Display),
                        ("error", &format!("{e:#}")),
                    ],
                ));
                self.state = AppState::MainMenu(menu);
                self.parked = None;
            }
        }
        self.reset_battle_state();
        self.refresh_title();
    }

    /// Saves the campaign to `path` (T5-041): from its map, or from a
    /// battle of it with the battle inside the save.
    pub(crate) fn save_campaign(&mut self, path: &Path) {
        if let AppState::Campaign(session) = &mut self.state {
            session.save_to(path);
            return;
        }
        let regs = self.regs.clone();
        let l = &regs.locale;
        let Some(parked) = self.parked.as_ref() else {
            return;
        };
        let faction = parked.session.faction;
        let Some(session) = self.state.session_mut() else {
            return;
        };
        let save = session.call(|s| {
            (!s.is_replay() && s.world.phase() != BattlePhase::Ended).then(|| s.file_save())
        });
        let save = match save {
            Some(Some(Some(save))) => save,
            Some(None) => {
                session.note(l.get("il.replay.not_now").to_string());
                return;
            }
            _ => return,
        };
        let battle = il_save::CampaignBattle { save, faction };
        let written = crate::campaign_saves::write(path, parked.session.world(), Some(battle));
        let text = match written {
            Ok(()) => l.fmt("il.replay.saved", &[("path", &path.display())]),
            Err(e) => l.fmt("il.replay.save_failed", &[("error", &format!("{e:#}"))]),
        };
        session.note(text);
    }

    /// The pause menu's Save (T5-041): the dialog with a name offered.
    pub(crate) fn open_save_dialog(&mut self) {
        let name = match (&self.state, &self.parked) {
            (AppState::Campaign(session), _) => session.offered_save_name(),
            (_, Some(parked)) => parked.session.offered_save_name(),
            _ => return,
        };
        self.battle_ui.save_as = Some(il_ui::SaveDialogState { name });
    }

    /// The pause menu's Load and the defeat screen's: the saves listed.
    pub(crate) fn open_load_list(&mut self) {
        self.battle_ui.load_list = Some(crate::menus::save_entries(
            &self.launch.saves_dir,
            &self.regs,
        ));
    }

    /// Whether the name in the save dialog can be a file's, and whether a
    /// save of that name exists.
    pub(crate) fn save_name_state(&self) -> (bool, bool) {
        crate::campaign_saves::name_state(&self.launch.saves_dir, self.battle_ui.save_as.as_ref())
    }

    /// The clicks of the save dialog and of the load list (T5-041).
    pub(crate) fn saves_clicks(
        &mut self,
        save: Option<il_ui::SaveDialogAction>,
        load: Option<il_ui::LoadAction>,
    ) {
        match save {
            Some(il_ui::SaveDialogAction::Save) => {
                let path = self.battle_ui.save_as.take().and_then(|s| {
                    crate::campaign_saves::named_path(&self.launch.saves_dir, &s.name)
                });
                if let Some(path) = path {
                    self.save_campaign(&path);
                    // Saved: back to the game.
                    if self.state.is_campaign() {
                        self.battle_ui.pause_open = false;
                    } else if self.battle_ui.pause_open {
                        self.toggle_pause_menu();
                    }
                }
            }
            Some(il_ui::SaveDialogAction::Cancel) => self.battle_ui.save_as = None,
            None => {}
        }
        match load {
            Some(il_ui::LoadAction::Load(path)) => {
                self.transition = Some(Transition::LoadSave(path));
            }
            Some(il_ui::LoadAction::Back) => self.battle_ui.load_list = None,
            None => {}
        }
    }

    /// Continue on the result screen of a campaign's battle (T5-052): the
    /// campaign takes the result and the turn goes on where it stopped.
    fn continue_campaign(&mut self) {
        let Some(result) = self.state.session().and_then(|s| s.result().cloned()) else {
            return;
        };
        let Some(parked) = self.parked.take() else {
            return;
        };
        self.write_replay_now();
        let mut session = parked.session;
        session.fought(parked.battle, result);
        self.state = AppState::Campaign(session);
        self.reset_battle_state();
        self.camera = parked.camera;
        self.refresh_title();
    }

    /// The result screen's Rematch (decision 12): the same setup with the
    /// next seed, the same `--ai` list and stem.
    fn rematch(&mut self) {
        let Some(session) = self.state.session() else {
            return;
        };
        let Some(setup) = session.setup() else {
            return;
        };
        let mut setup = setup.clone();
        setup.seed = setup.seed.wrapping_add(1);
        self.transition = Some(Transition::StartSetup {
            setup: Box::new(setup),
            stem: session.scenario_stem().to_string(),
            ai: self.launch.ai.clone(),
        });
    }

    /// ` — replay 120/600`, ` — replay OK` or ` — replay MISMATCH at tick
    /// N` in a playback (decision 18).
    fn replay_suffix(&self) -> String {
        let Some(session) = self.state.session() else {
            return String::new();
        };
        if !session.is_replay() {
            return String::new();
        }
        let l = &self.regs.locale;
        let f = session.frame();
        let text = match f.replay_mismatch {
            Some(tick) => l.fmt("il.replay.title_mismatch", &[("tick", &tick.0)]),
            None if f.replay_finished => l.get("il.replay.title_ok").to_string(),
            None => l.fmt(
                "il.replay.title_playing",
                &[
                    ("tick", &session.view().tick().0 as &dyn Display),
                    ("ticks", &session.replay_ticks()),
                ],
            ),
        };
        format!(" — {text}")
    }

    fn refresh_title(&mut self) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        let title = match (&self.bench, &self.state) {
            (Some(bench), _) => {
                format!("Iron Legion — sprite bench — frame {}", bench.frames_done)
            }
            (None, AppState::MainMenu(_)) => self.regs.locale.get("il.app.title").to_string(),
            (None, AppState::Campaign(_)) => self.campaign_title().unwrap_or_default(),
            (None, AppState::Editor(session)) => {
                let l = &self.regs.locale;
                l.fmt(
                    "il.app.editor_title",
                    &[
                        ("title", &l.get("il.app.title") as &dyn Display),
                        ("map", &session.title_suffix()),
                        ("zoom", &format!("{:.1}", session.view.camera.zoom)),
                        ("rot", &session.view.camera.rotation),
                    ],
                )
            }
            (None, AppState::Battle(session)) => {
                let per_tick_ms = if self.ticks_since_title > 0 {
                    self.step_seconds * 1000.0 / f64::from(self.ticks_since_title)
                } else {
                    0.0
                };
                let cam = self.camera.unwrap_or_else(|| Camera::new(Vec2::ZERO));
                let l = &self.regs.locale;
                let run = if self.run {
                    format!(" ({})", l.get("il.battle.running"))
                } else {
                    String::new()
                };
                let paused = if session.paused() {
                    format!(" — {}", l.get("il.battle.paused"))
                } else {
                    String::new()
                };
                l.fmt(
                    "il.app.battle_title",
                    &[
                        ("title", &l.get("il.app.title") as &dyn Display),
                        ("tick", &session.view().tick().0),
                        ("drawn", &self.snapshot.counts.visible_soldiers),
                        ("total", &self.snapshot.counts.soldiers),
                        ("ms", &format!("{per_tick_ms:.2}")),
                        ("speed", &format!("{:.2}", session.speed())),
                        ("selected", &self.selection.len()),
                        ("run", &run),
                        ("commands", &session.frame().fed_commands),
                        ("zoom", &format!("{:.1}", cam.zoom)),
                        ("rot", &cam.rotation),
                        ("paused", &paused),
                    ],
                ) + &debug_suffix(self.debug)
                    + &ai_suffix(session.view(), self.debug)
                    + &self.replay_suffix()
            }
        };
        window.set_title(&title);
        self.step_seconds = 0.0;
        self.ticks_since_title = 0;
    }
}

/// Hit testing through the frame's camera (`il_ui` never sees `Camera`, so
/// it gets a projection closure).
struct Picker<'a> {
    view: &'a BattleFrame,
    camera: Camera,
    screen: Vec2,
    player: PlayerId,
}

impl Picker<'_> {
    fn project(&self) -> impl Fn(V2) -> Vec2 + '_ {
        let map = self.view.map();
        move |w: V2| {
            let p = Vec2::new(w.x.to_f32_render(), w.y.to_f32_render());
            self.camera
                .world_to_screen(p, ground_height(map, p), self.screen)
        }
    }

    fn pick(&self, cursor: Vec2) -> Option<RegimentId> {
        pick_regiment(
            self.view,
            &self.project(),
            self.camera.zoom,
            self.player,
            cursor,
        )
    }

    fn in_box(&self, a: Vec2, b: Vec2) -> std::collections::BTreeSet<RegimentId> {
        regiments_in_box(self.view, &self.project(), self.player, a, b)
    }
}

/// ` — dbg: nav slots` for the enabled overlays, empty when none.
/// With the AI overlay on, each engine-owned side's stance (T2-081).
fn ai_suffix(view: &BattleFrame, flags: DebugFlags) -> String {
    if !flags.ai {
        return String::new();
    }
    let stances: Vec<String> = view
        .sides()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.player == PlayerId::ENGINE_AI)
        .map(|(i, _)| {
            let stance = view.ai_plan(i as u8).map_or("no plan".to_string(), |p| {
                format!("{:?}", p.stance).to_lowercase()
            });
            format!("s{i} {stance}")
        })
        .collect();
    if stances.is_empty() {
        String::new()
    } else {
        format!(" — ai: {}", stances.join(", "))
    }
}

/// What the enabled overlays need captured in each frame (T3-032).
fn debug_suffix(flags: DebugFlags) -> String {
    let names = [
        (flags.nav_grid, "nav"),
        (flags.slots, "slots"),
        (flags.paths, "paths"),
        (flags.anchors, "anchors"),
        (flags.spatial_cells, "cells"),
        (flags.morale, "morale"),
        (flags.flow, "flow"),
        (flags.los, "los"),
        (flags.ai, "ai"),
    ];
    let on: Vec<&str> = names.iter().filter(|(f, _)| *f).map(|(_, n)| *n).collect();
    if on.is_empty() {
        String::new()
    } else {
        format!(" — dbg: {}", on.join(" "))
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title("Iron Legion");
        let attributes = match self.launch.window_size {
            Some((w, h)) => attributes.with_inner_size(winit::dpi::PhysicalSize::new(w, h)),
            None => attributes.with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0)),
        };
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("cannot create the window: {e}");
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        self.surface_size = (size.width.max(1), size.height.max(1));
        if let Some(mhz) = window
            .current_monitor()
            .and_then(|m| m.refresh_rate_millihertz())
            .filter(|mhz| *mhz > 0)
        {
            self.frame_period = Duration::from_secs_f64(1000.0 / f64::from(mhz));
        }
        match RenderHost::new(
            window.clone(),
            size.width,
            size.height,
            self.launch.single_thread_render,
        ) {
            Ok(r) => {
                r.set_sampling(self.perf.is_some());
                self.renderer = Some(r);
            }
            Err(e) => {
                eprintln!("cannot initialise the renderer: {e}");
                event_loop.exit();
                return;
            }
        }
        if let Err(e) = self.load_atlases() {
            eprintln!("cannot load the sprite sheets: {e:#}");
            event_loop.exit();
            return;
        }
        self.load_terrain();
        self.ui = Some(UiContext::new(&window));
        self.window = Some(window);
        // T2-091: vsync and fullscreen from the settings file.
        self.apply_window_settings();
        if self.launch.bench_sprites {
            self.pending_vsync = Some(false);
            let (w, h) = self.surface_size;
            self.bench = Some(SpriteBench::new(&self.atlases, w as f32, h as f32));
        }
        event_loop.set_control_flow(ControlFlow::Poll);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let consumed = match (self.ui.as_mut(), self.window.as_ref()) {
            (Some(ui), Some(window)) => ui.on_window_event(window, &event),
            _ => false,
        };
        self.input.on_window_event(&event, consumed);
        match event {
            WindowEvent::CloseRequested => {
                self.write_replay_now();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                self.surface_size = (size.width.max(1), size.height.max(1));
                self.pending_resize = Some(self.surface_size);
            }
            WindowEvent::RedrawRequested => {
                let flow = self.frame();
                if flow == Flow::Exit {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
    }

    /// The render thread joins while the window still exists (T3-030).
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.renderer = None;
    }
}
