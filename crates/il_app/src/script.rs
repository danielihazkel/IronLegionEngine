//! The scripted application (T4-031, Agent Interface Spec §7.2,
//! REQ-AGT-021): a list of steps performed through the input a player's
//! mouse and keys make.
//!
//! A [`ScriptRun`] rides on the application's frame loop. Before a frame
//! it looks at what the last frame drew (the widgets `il_ui` recorded, the
//! battle's tick and events) and either finishes the step it is on or
//! injects the next piece of its input (`il_ui::inject`) and lets a frame
//! pass. Nothing reaches behind the UI: a click is a pointer that moves,
//! presses and releases over the rectangle the widget was drawn in, a key
//! is the chord the bindings give the action. The two exceptions are
//! `open`, which goes to a menu screen as the root's button would, and
//! `set`, which hands a widget its value (its wrapper takes it as an edit
//! by the player).
//!
//! Time is frames and ticks. Without a window the frames have a fixed
//! length (`AppClock::Fixed`), so a run repeats: the same trees, the same
//! ticks, the same final state hash.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::Context;
use glam::Vec2;
use il_cli::codes;
use il_cli::output::{CliError, DiagnosticOut, ExitClass, Outcome, display_path, hash_text};
use il_data::codes::Code;
use il_data::json5::{FileId, parse_json5};
use il_render::{ClearColour, coverage};
use il_sim_battle::BattlePhase;
use il_ui::widgets::{self, Kind, Value as Held, WidgetRecord};
use il_ui::{Action, Button, Injected, Mods, Trigger};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::App;
use crate::shot::{self, CameraRequest, Origin};
use crate::state::{AppState, MenuScreen, Transition};

const SCRIPT_SCHEMA: &str = include_str!("../../../docs/schemas/app-script.schema.json");
const TREE_SCHEMA: &str = include_str!("../../../docs/schemas/widget-tree.schema.json");

/// Frames a double click rests before its first press (two thirds of a
/// second): see `click_plan`.
const DOUBLE_CLICK_REST_FRAMES: usize = 40;

/// Frames the application draws before the first step: the first screen
/// laid out and held still.
const WARM_FRAMES: u32 = 3;
/// Frames a step that names a widget gives the UI to draw it and hold it
/// still (a screen that has just opened is laid out over two frames).
const SETTLE_FRAMES: u32 = 12;
/// Frames a wait counted in ticks lets pass without a tick before it says
/// the battle stands still.
const STALL_FRAMES: u32 = 600;
const DEFAULT_TIMEOUT_TICKS: u32 = 12_000;
const DEFAULT_TIMEOUT_FRAMES: u32 = 600;
const DEFAULT_DRAG_FRAMES: u32 = 6;

/// `app-script.schema.json`'s `widget`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum WidgetRef {
    Id {
        id: String,
    },
    Key {
        key: String,
        #[serde(default)]
        nth: usize,
    },
}

impl std::fmt::Display for WidgetRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id { id } => write!(f, "`{id}`"),
            Self::Key { key, nth: 0 } => write!(f, "with the key `{key}`"),
            Self::Key { key, nth } => write!(f, "number {nth} with the key `{key}`"),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Ground {
    x: f32,
    y: f32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ButtonName {
    #[default]
    Left,
    Right,
}

impl ButtonName {
    fn button(self) -> Button {
        match self {
            Self::Left => Button::Left,
            Self::Right => Button::Right,
        }
    }
}

/// A field that may be `null` and may be absent, told apart.
fn present<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// `app-script.schema.json`'s `step`.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Step {
    Open {
        screen: String,
    },
    Click {
        #[serde(default)]
        widget: Option<WidgetRef>,
        #[serde(default)]
        ground: Option<Ground>,
        /// A province of the campaign map, by its id in the map file.
        #[serde(default)]
        province: Option<String>,
        /// An army drawn on the campaign map, by its number.
        #[serde(default)]
        army: Option<u32>,
        #[serde(default)]
        button: ButtonName,
        #[serde(default)]
        modifiers: Vec<String>,
        #[serde(default)]
        double: bool,
    },
    Drag {
        from: Ground,
        to: Ground,
        #[serde(default)]
        button: ButtonName,
        #[serde(default)]
        modifiers: Vec<String>,
        #[serde(default)]
        frames: Option<u32>,
    },
    Set {
        widget: WidgetRef,
        value: Value,
    },
    Key {
        action: String,
        #[serde(default)]
        frames: Option<u32>,
    },
    Wait {
        #[serde(default)]
        ticks: Option<u32>,
        #[serde(default)]
        until_tick: Option<u32>,
        #[serde(default)]
        frames: Option<u32>,
        #[serde(default)]
        event: Option<String>,
        #[serde(default)]
        phase: Option<String>,
        #[serde(default)]
        state: Option<String>,
        /// Until the campaign has reached this turn (0 at its start).
        #[serde(default)]
        turn: Option<u32>,
        #[serde(default)]
        widget: Option<WidgetRef>,
        #[serde(default)]
        timeout_ticks: Option<u32>,
        #[serde(default)]
        timeout_frames: Option<u32>,
    },
    Shot {
        name: String,
        #[serde(default)]
        camera: Option<Value>,
        #[serde(default)]
        overlays: Vec<String>,
        #[serde(default)]
        ui: Option<bool>,
    },
    Tree {
        name: String,
    },
    Assert {
        #[serde(default)]
        widget: Option<WidgetRef>,
        #[serde(default)]
        exists: Option<bool>,
        #[serde(default)]
        enabled: Option<bool>,
        #[serde(default, deserialize_with = "present")]
        value: Option<Value>,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        state: Option<String>,
        #[serde(default)]
        phase: Option<String>,
        #[serde(default, deserialize_with = "present")]
        winner: Option<Option<u8>>,
    },
    Quit,
}

impl Step {
    fn op(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Click { .. } => "click",
            Self::Drag { .. } => "drag",
            Self::Set { .. } => "set",
            Self::Key { .. } => "key",
            Self::Wait { .. } => "wait",
            Self::Shot { .. } => "shot",
            Self::Tree { .. } => "tree",
            Self::Assert { .. } => "assert",
            Self::Quit => "quit",
        }
    }
}

/// An application script as its file holds it.
#[derive(Clone, Debug, Deserialize)]
pub struct ScriptFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    size: Option<[u32; 2]>,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    timeout_ticks: Option<u32>,
    #[serde(default)]
    timeout_frames: Option<u32>,
    steps: Vec<Step>,
}

impl ScriptFile {
    /// The frame's size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size.map_or(crate::gfx::DEFAULT_SIZE, |[w, h]| (w, h))
    }

    /// The language the script wants the UI in.
    pub fn locale(&self) -> &str {
        self.locale.as_deref().unwrap_or("en")
    }
}

/// Reads a script and holds it to its schema. A file that is not one is a
/// fault of the game's files (exit code 1): nothing has run.
/// A script made by the application itself (`shot --ui` is one step).
pub(crate) fn from_value(value: Value) -> anyhow::Result<ScriptFile> {
    if let Some(problems) = shot::refused_by(SCRIPT_SCHEMA, &value) {
        anyhow::bail!("the script the application made for itself is not one: {problems}");
    }
    Ok(serde_json::from_value(value)?)
}

pub fn load(path: &Path) -> anyhow::Result<ScriptFile> {
    let fault = |message: String| -> anyhow::Error {
        CliError::new(ExitClass::GameFault, codes::APP_SCRIPT_INVALID, message)
            .file(path)
            .into()
    };
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading the application script {}", path.display()))
        .map_err(|e| {
            CliError::new(ExitClass::Stopped, codes::NOT_FOUND, format!("{e:#}")).file(path)
        })?;
    let value = parse_json5(&text, FileId(0))
        .map_err(|e| {
            CliError::new(
                ExitClass::GameFault,
                il_data::codes::SYNTAX,
                e.message.clone(),
            )
            .file(path)
            .at(e.span.line, e.span.col)
        })?
        .to_json();
    if let Some(problems) = shot::refused_by(SCRIPT_SCHEMA, &value) {
        return Err(fault(problems));
    }
    let file: ScriptFile = serde_json::from_value(value).map_err(|e| fault(e.to_string()))?;
    let mut shots = BTreeSet::new();
    let mut trees = BTreeSet::new();
    for (i, step) in file.steps.iter().enumerate() {
        let fresh = match step {
            Step::Shot { name, .. } => shots.insert(name.as_str()),
            Step::Tree { name } => trees.insert(name.as_str()),
            Step::Key { action, .. } => {
                if Action::from_name(action).is_none() {
                    return Err(fault(format!(
                        "step {i}: no action is named {action:?} (see `il_cli describe commands` and the input bindings)"
                    )));
                }
                true
            }
            _ => true,
        };
        if !fresh {
            return Err(fault(format!(
                "step {i}: two `{}` steps write the same name",
                step.op()
            )));
        }
    }
    Ok(file)
}

/// Why a step failed.
#[derive(Clone, Debug)]
struct Failure {
    index: usize,
    op: &'static str,
    code: Code,
    message: String,
}

/// A step's failure before it knows its index.
struct Fail(Code, String);

fn fail<T>(code: Code, message: impl Into<String>) -> Result<T, Fail> {
    Err(Fail(code, message.into()))
}

enum Progress {
    /// The step is over; the next begins in this same frame.
    Done,
    /// Let a frame pass and look again.
    Frame,
    /// The script is over.
    Quit,
}

/// What a step keeps between its frames.
#[derive(Default)]
struct Scratch {
    /// Frames spent looking for the step's widget.
    sought: u32,
    /// Frames the step has let pass.
    frames: u32,
    /// The input still to make, a batch a frame.
    plan: Option<VecDeque<Vec<Injected>>>,
    /// A press must land on the UI (true) or on the ground (false).
    lands_on_ui: bool,
    /// The widget a `set` gave its value.
    set: Option<String>,
    /// A wait's tick when it began, the last tick seen and the frames
    /// since it changed.
    from_tick: Option<u32>,
    last_tick: Option<u32>,
    still: u32,
    /// An `open` that left a battle or the editor first.
    left: bool,
    opened: bool,
    /// A `shot` whose frame has been asked for.
    posed: bool,
}

/// A script being run.
pub struct ScriptRun {
    file: ScriptFile,
    path: PathBuf,
    out: PathBuf,
    index: usize,
    scratch: Scratch,
    /// The widgets of the last frame, and where each stood the frame
    /// before (tenths of a point).
    last: Vec<WidgetRecord>,
    before: BTreeMap<String, [i32; 4]>,
    /// The state, the screen, the tick and the turn that frame showed,
    /// before the transition it ended with: what a tree of its widgets is
    /// headed with.
    shown: (&'static str, &'static str, Option<u32>, Option<u32>),
    /// The battle's events since the step began.
    events: Vec<&'static str>,
    lines: Vec<String>,
    captures: Vec<String>,
    trees: Vec<String>,
    skipped: Vec<String>,
    failed: Option<Failure>,
    done: bool,
    facts: Value,
    /// Frames in a row a step waited for a panel being laid out.
    deferred: u32,
}

fn rect_key(r: egui::Rect) -> [i32; 4] {
    let t = |v: f32| (v * 10.0).round() as i32;
    [t(r.min.x), t(r.min.y), t(r.width()), t(r.height())]
}

fn mods_of(names: &[String]) -> Mods {
    Mods {
        ctrl: names.iter().any(|m| m == "ctrl"),
        shift: names.iter().any(|m| m == "shift"),
        alt: names.iter().any(|m| m == "alt"),
    }
}

fn phase_name(phase: BattlePhase) -> &'static str {
    match phase {
        BattlePhase::Deployment => "Deployment",
        BattlePhase::Battle => "Battle",
        BattlePhase::Pursuit => "Pursuit",
        BattlePhase::Ended => "Ended",
    }
}

fn state_name(app: &App) -> &'static str {
    match &app.state {
        AppState::MainMenu(_) => "main_menu",
        AppState::Battle(_) => "battle",
        AppState::Editor(_) => "editor",
        AppState::Campaign(_) => "campaign",
    }
}

/// The screen inside the state (`widget-tree.schema.json`, `screen`).
fn screen_name(app: &App) -> &'static str {
    // T5-054: the one frame before a battle is built.
    if app.loading.is_some() {
        return "loading";
    }
    match &app.state {
        AppState::MainMenu(menu) => match menu.screen {
            MenuScreen::Root => "root",
            MenuScreen::Scenarios => "scenarios",
            MenuScreen::CustomBattle(_) => "custom_battle",
            MenuScreen::Settings(_) => "settings",
            MenuScreen::Load(_) => "load",
            MenuScreen::Editor(_) => "editor",
            MenuScreen::NewCampaign(_) => "new_campaign",
        },
        AppState::Battle(session) => {
            if app.battle_ui.settings.is_some() {
                "settings"
            } else if app.battle_ui.save_as.is_some() {
                "save_as"
            } else if app.battle_ui.load_list.is_some() {
                "load"
            } else if session.result().is_some() {
                "result"
            } else if app.battle_ui.pause_open {
                "pause_menu"
            } else {
                "hud"
            }
        }
        AppState::Editor(_) => "map",
        // T5-052: the screen that waits over the campaign's map, if one does.
        AppState::Campaign(session) => {
            use crate::campaign::Dialog;
            if app.battle_ui.settings.is_some() {
                "settings"
            } else if app.battle_ui.save_as.is_some() {
                "save_as"
            } else if app.battle_ui.load_list.is_some() {
                "load"
            } else if app.battle_ui.pause_open {
                "pause_menu"
            } else {
                match session.dialog() {
                    Dialog::None => session.screen.map_or("map", |s| s.name()),
                    Dialog::Choice => "battle_choice",
                    Dialog::Report => "report",
                    Dialog::Simulating => "simulating",
                    Dialog::Outcome => "result",
                    Dialog::Defeat => "defeat",
                    Dialog::Victory => "victory",
                }
            }
        }
    }
}

fn tick_of(app: &App) -> Option<u32> {
    app.state.session().map(|s| s.view().tick().0)
}

/// The campaign's turn, 0 at its start.
fn turn_of(app: &App) -> Option<u32> {
    app.state.campaign().map(|s| s.turn())
}

fn held_json(value: &Held) -> Value {
    match value {
        Held::None => Value::Null,
        Held::Bool(b) => json!(b),
        Held::Number(n) => {
            // A whole number prints as one; a fraction to six places.
            if n.fract() == 0.0 && n.abs() < 9.0e15 {
                json!(*n as i64)
            } else {
                json!((n * 1.0e6).round() / 1.0e6)
            }
        }
        Held::Text(t) => json!(t),
    }
}

/// Whether a widget that holds `held` holds what a script calls `wanted`.
fn holds(held: &Held, wanted: &Value) -> bool {
    match (held, wanted) {
        (Held::None, Value::Null) => true,
        (Held::Bool(a), Value::Bool(b)) => a == b,
        (Held::Number(a), Value::Number(b)) => b
            .as_f64()
            .is_some_and(|b| (a - b).abs() <= 1.0e-4 * b.abs().max(1.0)),
        (Held::Text(a), Value::String(b)) => a == b,
        _ => false,
    }
}

impl ScriptRun {
    pub fn new(file: ScriptFile, path: &Path, out: &Path) -> Self {
        Self {
            file,
            path: path.to_path_buf(),
            out: out.to_path_buf(),
            index: 0,
            scratch: Scratch::default(),
            last: Vec::new(),
            before: BTreeMap::new(),
            shown: ("main_menu", "root", None, None),
            events: Vec::new(),
            lines: Vec::new(),
            captures: Vec::new(),
            trees: Vec::new(),
            skipped: Vec::new(),
            failed: None,
            done: false,
            facts: Value::Null,
            deferred: 0,
        }
    }

    pub(crate) fn name(&self) -> String {
        self.file.name.clone().unwrap_or_else(|| {
            self.path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
    }

    /// Acts on what the last frame showed: finishes steps, and injects the
    /// input of the one that needs a frame.
    pub(crate) fn before_frame(&mut self, app: &mut App) {
        if self.done {
            app.exit = true;
            return;
        }
        // Without a window only a captured frame is looked at: the others
        // are made in full and not drawn.
        // A load being timed draws its frames, the battle's first among
        // them: that frame is part of what a player waits for.
        app.hold_frame = app.window.is_none() && !app.timing_load();
        if app.frames < WARM_FRAMES {
            return;
        }
        // A panel that has just opened is measured in one frame and shown
        // in the next; the step looks at what a player would see.
        if app.ui.as_ref().is_some_and(|ui| ui.laying_out()) && self.deferred < SETTLE_FRAMES {
            self.deferred += 1;
            return;
        }
        self.deferred = 0;
        self.events.append(&mut app.script_events);
        loop {
            let Some(step) = self.file.steps.get(self.index).cloned() else {
                self.finish(app);
                return;
            };
            match self.step(&step, app) {
                Ok(Progress::Frame) => {
                    self.scratch.frames += 1;
                    return;
                }
                Ok(done) => {
                    self.lines
                        .push(format!("step {} {}: ok", self.index, step.op()));
                    self.index += 1;
                    self.scratch = Scratch::default();
                    self.events.clear();
                    if matches!(done, Progress::Quit) {
                        self.finish(app);
                        return;
                    }
                }
                Err(Fail(code, message)) => {
                    self.lines.push(format!(
                        "step {} {}: FAILED: {message}",
                        self.index,
                        step.op()
                    ));
                    self.failed = Some(Failure {
                        index: self.index,
                        op: step.op(),
                        code,
                        message,
                    });
                    self.finish(app);
                    return;
                }
            }
        }
    }

    /// Keeps what the frame drew for the next look.
    pub(crate) fn after_frame(&mut self, app: &mut App) {
        self.before = self
            .last
            .iter()
            .map(|w| (w.id.clone(), rect_key(w.rect)))
            .collect();
        self.last = app
            .ui
            .as_ref()
            .map(|ui| ui.widgets().to_vec())
            .unwrap_or_default();
        self.shown = (
            state_name(app),
            screen_name(app),
            tick_of(app),
            turn_of(app),
        );
    }

    fn finish(&mut self, app: &mut App) {
        self.done = true;
        app.exit = true;
        let state_hash = app
            .state
            .session_mut()
            .and_then(|s| s.call(|s| s.world.hash().0))
            .or_else(|| app.state.campaign().map(|s| s.hash().0));
        self.facts = json!({
            "state": state_name(app),
            "screen": screen_name(app),
            "tick": tick_of(app),
            "state_hash": state_hash.map(hash_text),
            "frames": app.frames,
        });
        // A campaign's run says the turn it came to.
        if let (Some(turn), Some(facts)) = (turn_of(app), self.facts.as_object_mut()) {
            facts.insert("turn".to_string(), json!(turn));
        }
    }

    /// Ends a run the application left before the script did (its window
    /// was closed, a click chose Exit): the step it was on has failed.
    pub fn close(&mut self, app: &mut App) {
        if self.done {
            return;
        }
        if let Some(step) = self.file.steps.get(self.index) {
            let message = "the application closed before the step was over".to_string();
            self.lines.push(format!(
                "step {} {}: FAILED: {message}",
                self.index,
                step.op()
            ));
            self.failed = Some(Failure {
                index: self.index,
                op: step.op(),
                code: codes::APP_STEP_FAILED,
                message,
            });
        }
        self.finish(app);
    }

    /// The run's outcome and the lines it printed: exit code 0 when every
    /// step held, 1 with the failed step's diagnostic otherwise.
    pub fn outcome(self) -> (Outcome, Vec<String>) {
        let name = self.name();
        let failed = self.failed.as_ref().map(|f| {
            json!({ "index": f.index, "op": f.op, "code": f.code.as_str(), "message": f.message })
        });
        let steps_run = match &self.failed {
            Some(f) => f.index,
            None => self.index,
        };
        let mut data = json!({
            "script": display_path(&self.path),
            "name": name,
            "steps": self.file.steps.len(),
            "steps_run": steps_run,
            "failed": failed,
            "captures": self.captures,
            "trees": self.trees,
            "skipped_shots": self.skipped,
        });
        if let (Some(data), Some(facts)) = (data.as_object_mut(), self.facts.as_object()) {
            for (k, v) in facts {
                data.insert(k.clone(), v.clone());
            }
        }
        let mut lines = self.lines;
        let outcome = match self.failed {
            None => {
                lines.push(format!(
                    "script {name}: {steps_run} steps, {} captures, {} trees",
                    self.captures.len(),
                    self.trees.len()
                ));
                Outcome::ok(data)
            }
            Some(f) => Outcome::failed(
                ExitClass::GameFault,
                data,
                DiagnosticOut::error(
                    f.code,
                    format!("step {} (`{}`): {}", f.index, f.op, f.message),
                )
                .file(&self.path),
            ),
        };
        (outcome, lines)
    }

    // ------------------------------------------------------------ lookups

    /// The widget a reference names in the last frame. A key names the
    /// widgets that show it in draw order; where a label and a control
    /// share one (a row of the settings), the controls.
    fn find(&self, r: &WidgetRef) -> Option<&WidgetRecord> {
        match r {
            WidgetRef::Id { id } => self.last.iter().find(|w| w.id == *id),
            WidgetRef::Key { key, nth } => {
                let all = || self.last.iter().filter(|w| w.key.as_deref() == Some(key));
                let controls = || all().filter(|w| !matches!(w.kind, Kind::Label | Kind::Panel));
                if controls().next().is_some() {
                    controls().nth(*nth)
                } else {
                    all().nth(*nth)
                }
            }
        }
    }

    fn still(&self, w: &WidgetRecord) -> bool {
        self.before.get(&w.id) == Some(&rect_key(w.rect))
    }

    /// The widget of a step that acts on one, once it is drawn and holds
    /// still; `None` while the UI is given another frame.
    fn target(&mut self, r: &WidgetRef, app: &App) -> Result<Option<WidgetRecord>, Fail> {
        let found = self.find(r).cloned();
        let patient = self.scratch.sought < SETTLE_FRAMES;
        self.scratch.sought += 1;
        // A widget scrolled out of sight is scrolled to, as a player's
        // wheel would bring it.
        if let (Some(w), Some(ui)) = (found.as_ref(), app.ui.as_ref())
            && !w.visible
        {
            widgets::request_show(ui.ctx(), &w.id);
        }
        match found {
            Some(w) if w.visible && self.still(&w) => Ok(Some(w)),
            _ if patient => Ok(None),
            Some(w) if w.visible => fail(
                codes::APP_STEP_FAILED,
                format!(
                    "the widget `{}` did not hold still for a frame in {SETTLE_FRAMES} frames, so a pointer could not be aimed at it",
                    w.id
                ),
            ),
            Some(w) => fail(
                codes::APP_WIDGET_MISSING,
                format!(
                    "the widget `{}` is drawn out of sight (scrolled or clipped away)",
                    w.id
                ),
            ),
            None => fail(
                codes::APP_WIDGET_MISSING,
                format!(
                    "no widget {r} is in the frame (state {}, screen {}, {} widgets)",
                    state_name(app),
                    screen_name(app),
                    self.last.len()
                ),
            ),
        }
    }

    /// The pixel of the frame a ground point is drawn at.
    fn project(app: &mut App, p: Ground) -> Result<Vec2, Fail> {
        let screen = app.screen();
        let Some(camera) = app.view_camera() else {
            return fail(
                codes::APP_STEP_FAILED,
                "a ground point needs a battle or the editor's map on screen",
            );
        };
        let at = camera.world_to_screen(Vec2::new(p.x, p.y), 0.0, screen);
        if !(at.x >= 0.0 && at.y >= 0.0 && at.x < screen.x && at.y < screen.y) {
            let (min, max) = camera.visible_bounds(screen, 0.0);
            return fail(
                codes::APP_POINT_OUT_OF_VIEW,
                format!(
                    "the ground point ({}, {}) is outside the camera's view, which shows x {:.0} to {:.0}, y {:.0} to {:.0}",
                    p.x, p.y, min.x, max.x, min.y, max.y
                ),
            );
        }
        Ok(at)
    }

    /// The pixel of the frame a click on a province or on an army of the
    /// campaign map goes to: a point of the province that is under no
    /// panel and on no banner, or the middle of the army's banner.
    fn campaign_point(
        app: &mut App,
        province: Option<&str>,
        army: Option<u32>,
    ) -> Result<Vec2, Fail> {
        let screen = app.screen();
        let state = state_name(app);
        let camera = app.view_camera();
        let (Some(session), Some(camera)) = (app.state.campaign(), camera) else {
            return fail(
                codes::APP_STEP_FAILED,
                format!(
                    "a province or an army is clicked on a campaign's map; the application is in the state {state}"
                ),
            );
        };
        if let Some(id) = army {
            return match session.markers.iter().find(|(a, _)| u32::from(a.0) == id) {
                Some((_, at)) => Ok(*at),
                None => fail(
                    codes::APP_STEP_FAILED,
                    format!(
                        "no army {id} is drawn on the map; drawn are: {}",
                        session
                            .markers
                            .iter()
                            .map(|(a, _)| a.0.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ),
            };
        }
        let name = province.unwrap_or_default();
        let Some(id) = session.world.province_of(name) else {
            return fail(
                codes::APP_STEP_FAILED,
                format!(
                    "the campaign map has no province {name:?}; it has: {}",
                    session
                        .world
                        .map()
                        .provinces
                        .iter()
                        .map(|p| p.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        };
        // A point under a panel is the panel's: a player could not click
        // the map there.
        let free = |at: Vec2| {
            app.ui.as_ref().is_none_or(|ui| {
                let scale = ui.ctx().pixels_per_point();
                ui.ctx()
                    .layer_id_at(egui::pos2(at.x / scale, at.y / scale))
                    .is_none_or(|layer| layer.order == egui::Order::Background)
            })
        };
        match session.province_point(id, &camera, screen, free) {
            Some(at) => Ok(at),
            None => fail(
                codes::APP_POINT_OUT_OF_VIEW,
                format!(
                    "no point of the province {name:?} is in view, under no panel and on no army's banner; move the camera (the `camera_*` actions) or click another"
                ),
            ),
        }
    }

    /// Plays the next batch of the step's input; `Done` after the frame
    /// that followed the last.
    fn play(&mut self, app: &mut App) -> Result<Progress, Fail> {
        let lands_on_ui = self.scratch.lands_on_ui;
        let Some(plan) = self.scratch.plan.as_mut() else {
            return Ok(Progress::Done);
        };
        let Some(batch) = plan.pop_front() else {
            return Ok(Progress::Done);
        };
        let Some(ui) = app.ui.as_mut() else {
            return fail(codes::APP_STEP_FAILED, "the application has no UI yet");
        };
        for event in batch {
            let consumed = il_ui::inject(ui, &mut app.input, event);
            if let Injected::Button { pressed: true, .. } = event
                && consumed != lands_on_ui
            {
                return if lands_on_ui {
                    fail(
                        codes::APP_STEP_FAILED,
                        "the press did not land on the UI: the widget is not under the pointer",
                    )
                } else {
                    fail(
                        codes::APP_STEP_FAILED,
                        "the ground point is under a panel of the UI; a player could not click it",
                    )
                };
            }
        }
        Ok(Progress::Frame)
    }

    fn click_plan(at: Vec2, button: Button, mods: Mods, double: bool) -> VecDeque<Vec<Injected>> {
        let down = Injected::Button {
            button,
            pressed: true,
        };
        let up = Injected::Button {
            button,
            pressed: false,
        };
        let mut plan = VecDeque::from([vec![Injected::Mods(mods), Injected::Move(at)]]);
        if double {
            // The UI library counts a third click within 0.6 s of the first
            // as a triple, wherever the first one landed: a double click
            // right after another step's click would be read as one. A hand
            // is never that quick; neither is the script.
            plan.extend(std::iter::repeat_n(Vec::new(), DOUBLE_CLICK_REST_FRAMES));
        }
        for _ in 0..if double { 2 } else { 1 } {
            plan.push_back(vec![down]);
            plan.push_back(vec![up]);
        }
        plan.push_back(vec![Injected::Mods(Mods::NONE)]);
        plan
    }

    // -------------------------------------------------------------- steps

    fn step(&mut self, step: &Step, app: &mut App) -> Result<Progress, Fail> {
        match step {
            Step::Quit => Ok(Progress::Quit),
            Step::Open { screen } => self.open(screen, app),
            Step::Click {
                widget,
                ground,
                province,
                army,
                button,
                modifiers,
                double,
            } => {
                if self.scratch.plan.is_none() {
                    let at = match (widget, ground) {
                        (Some(r), _) => {
                            let Some(w) = self.target(r, app)? else {
                                return Ok(Progress::Frame);
                            };
                            self.over_widget(&w, app)?
                        }
                        (None, Some(p)) => Self::project(app, *p)?,
                        (None, None) if province.is_some() || army.is_some() => {
                            Self::campaign_point(app, province.as_deref(), *army)?
                        }
                        (None, None) => {
                            return fail(
                                codes::APP_STEP_FAILED,
                                "a click needs a widget, a ground point, a province or an army",
                            );
                        }
                    };
                    self.scratch.lands_on_ui = widget.is_some();
                    self.scratch.plan = Some(Self::click_plan(
                        at,
                        button.button(),
                        mods_of(modifiers),
                        *double,
                    ));
                }
                self.play(app)
            }
            Step::Drag {
                from,
                to,
                button,
                modifiers,
                frames,
            } => {
                if self.scratch.plan.is_none() {
                    let a = Self::project(app, *from)?;
                    let b = Self::project(app, *to)?;
                    let n = frames.unwrap_or(DEFAULT_DRAG_FRAMES).max(2);
                    let button = button.button();
                    let mut plan = VecDeque::from([
                        vec![Injected::Mods(mods_of(modifiers)), Injected::Move(a)],
                        vec![Injected::Button {
                            button,
                            pressed: true,
                        }],
                    ]);
                    for i in 1..=n {
                        plan.push_back(vec![Injected::Move(a + (b - a) * (i as f32 / n as f32))]);
                    }
                    plan.push_back(vec![Injected::Button {
                        button,
                        pressed: false,
                    }]);
                    plan.push_back(vec![Injected::Mods(Mods::NONE)]);
                    self.scratch.lands_on_ui = false;
                    self.scratch.plan = Some(plan);
                }
                self.play(app)
            }
            Step::Key { action, frames } => {
                if self.scratch.plan.is_none() {
                    self.scratch.plan = Some(Self::key_plan(action, frames.unwrap_or(1), app)?);
                }
                self.play(app)
            }
            Step::Set { widget, value } => self.set(widget, value, app),
            Step::Wait { .. } => self.wait(step, app),
            Step::Shot {
                name,
                camera,
                overlays,
                ui,
            } => self.shot(name, camera.as_ref(), overlays, ui.unwrap_or(true), app),
            Step::Tree { name } => {
                self.write_tree(name, app)?;
                Ok(Progress::Done)
            }
            Step::Assert { .. } => self.assert(step, app),
        }
    }

    /// Where a pointer reaches the widget, in pixels; fails for one that
    /// is disabled or under another panel.
    fn over_widget(&self, w: &WidgetRecord, app: &App) -> Result<Vec2, Fail> {
        if !w.enabled {
            return fail(
                codes::APP_WIDGET_DISABLED,
                format!("the widget `{}` is disabled", w.id),
            );
        }
        let Some(ui) = app.ui.as_ref() else {
            return fail(codes::APP_STEP_FAILED, "the application has no UI yet");
        };
        let centre = w.clip.center();
        let on_top = ui.ctx().layer_id_at(centre);
        if on_top != Some(w.layer) {
            let cover = self
                .last
                .iter()
                .find(|other| other.kind == Kind::Panel && Some(other.layer) == on_top)
                .map_or_else(|| "another layer".to_string(), |p| format!("`{}`", p.id));
            return fail(
                codes::APP_STEP_FAILED,
                format!("the widget `{}` is covered by {cover}", w.id),
            );
        }
        let scale = ui.ctx().pixels_per_point();
        Ok(Vec2::new(centre.x * scale, centre.y * scale))
    }

    fn key_plan(action: &str, frames: u32, app: &App) -> Result<VecDeque<Vec<Injected>>, Fail> {
        let Some(action_id) = Action::from_name(action) else {
            return fail(
                codes::APP_STEP_FAILED,
                format!("no action is named {action:?}"),
            );
        };
        let chords = app.bindings.chords(action_id);
        let frames = frames.max(1) as usize;
        let mut plan = VecDeque::new();
        if let Some(chord) = chords.iter().find_map(|c| match c.trigger {
            Trigger::Key(code) => Some((c.mods, code)),
            _ => None,
        }) {
            let (mods, code) = chord;
            plan.push_back(vec![
                Injected::Mods(mods),
                Injected::Key {
                    code,
                    pressed: true,
                },
            ]);
            for _ in 1..frames {
                plan.push_back(Vec::new());
            }
            plan.push_back(vec![
                Injected::Key {
                    code,
                    pressed: false,
                },
                Injected::Mods(Mods::NONE),
            ]);
        } else if let Some((mods, lines)) = chords.iter().find_map(|c| match c.trigger {
            Trigger::WheelUp => Some((c.mods, 1.0)),
            Trigger::WheelDown => Some((c.mods, -1.0)),
            _ => None,
        }) {
            plan.push_back(vec![Injected::Mods(mods), Injected::Wheel(lines)]);
            for _ in 1..frames {
                plan.push_back(vec![Injected::Wheel(lines)]);
            }
            plan.push_back(vec![Injected::Mods(Mods::NONE)]);
        } else if chords.is_empty() {
            return fail(
                codes::APP_STEP_FAILED,
                format!("the action `{action}` has no binding"),
            );
        } else {
            return fail(
                codes::APP_STEP_FAILED,
                format!(
                    "the action `{action}` is bound to the mouse; a `click` or a `drag` makes that gesture"
                ),
            );
        }
        Ok(plan)
    }

    fn open(&mut self, screen: &str, app: &mut App) -> Result<Progress, Fail> {
        if self.scratch.opened {
            return Ok(Progress::Done);
        }
        if !matches!(app.state, AppState::MainMenu(_)) {
            if !self.scratch.left {
                self.scratch.left = true;
                app.transition = Some(Transition::QuitToMenu);
            } else if self.scratch.frames > self.timeout_frames(None) {
                return fail(
                    codes::APP_TIMEOUT,
                    "the application did not return to the main menu",
                );
            }
            return Ok(Progress::Frame);
        }
        app.open_screen(screen)
            .map_err(|e| Fail(codes::APP_STEP_FAILED, e))?;
        self.scratch.opened = true;
        Ok(Progress::Frame)
    }

    fn set(&mut self, r: &WidgetRef, value: &Value, app: &mut App) -> Result<Progress, Fail> {
        if let Some(id) = self.scratch.set.clone() {
            // The frame after: the widget holds it, or says what it holds.
            let Some(w) = self.last.iter().find(|w| w.id == id) else {
                return fail(
                    codes::APP_WIDGET_MISSING,
                    format!("the widget `{id}` left the frame when it was given its value"),
                );
            };
            let taken = holds(&w.value, value)
                || (w.kind == Kind::Choice
                    && (value.is_number() || w.text.as_deref() == value.as_str()));
            return if taken {
                Ok(Progress::Done)
            } else {
                fail(
                    codes::APP_STEP_FAILED,
                    format!(
                        "the widget `{id}` was given {value} and holds {}",
                        held_json(&w.value)
                    ),
                )
            };
        }
        let Some(w) = self.target(r, app)? else {
            return Ok(Progress::Frame);
        };
        if !w.enabled {
            return fail(
                codes::APP_WIDGET_DISABLED,
                format!("the widget `{}` is disabled", w.id),
            );
        }
        let held = match (w.kind, value) {
            (Kind::Checkbox, Value::Bool(b)) => Held::Bool(*b),
            (Kind::Slider, Value::Number(n)) => Held::Number(n.as_f64().unwrap_or(0.0)),
            (Kind::Text, Value::String(s)) => Held::Text(s.clone()),
            (Kind::Choice, Value::String(s)) => Held::Text(s.clone()),
            (Kind::Choice, Value::Number(n)) => Held::Number(n.as_f64().unwrap_or(-1.0)),
            (kind, _) => {
                return fail(
                    codes::APP_STEP_FAILED,
                    format!(
                        "the widget `{}` is a {} and cannot be given {value}: a checkbox takes true or false, a slider a number, a text field a string, a choice an option's key, content id or index",
                        w.id,
                        kind.name()
                    ),
                );
            }
        };
        let Some(ui) = app.ui.as_ref() else {
            return fail(codes::APP_STEP_FAILED, "the application has no UI yet");
        };
        widgets::request_set(ui.ctx(), &w.id, held);
        self.scratch.set = Some(w.id);
        Ok(Progress::Frame)
    }

    fn timeout_ticks(&self, own: Option<u32>) -> u32 {
        own.or(self.file.timeout_ticks)
            .unwrap_or(DEFAULT_TIMEOUT_TICKS)
    }

    fn timeout_frames(&self, own: Option<u32>) -> u32 {
        own.or(self.file.timeout_frames)
            .unwrap_or(DEFAULT_TIMEOUT_FRAMES)
    }

    fn wait(&mut self, step: &Step, app: &mut App) -> Result<Progress, Fail> {
        let Step::Wait {
            ticks,
            until_tick,
            frames,
            event,
            phase,
            state,
            turn,
            widget,
            timeout_ticks,
            timeout_frames,
        } = step
        else {
            return Ok(Progress::Done);
        };
        let waited = self.scratch.frames;
        if let Some(wanted) = turn {
            let Some(now) = turn_of(app) else {
                return fail(
                    codes::APP_STEP_FAILED,
                    format!(
                        "a wait on a turn needs a campaign; the application is in the state {}",
                        state_name(app)
                    ),
                );
            };
            // The turn is reached once its marches were shown and the
            // campaign waits for the player again (T5-052).
            let waits = app.state.campaign().is_some_and(|s| s.idle());
            if now >= *wanted && waits {
                return Ok(Progress::Done);
            }
            if waited > self.timeout_frames(*timeout_frames) {
                return fail(
                    codes::APP_TIMEOUT,
                    format!("the campaign is in turn {now} after {waited} frames, not {wanted}"),
                );
            }
            return Ok(Progress::Frame);
        }
        if let Some(n) = frames {
            return Ok(if waited >= *n {
                Progress::Done
            } else {
                Progress::Frame
            });
        }
        if let Some(wanted) = state {
            if state_name(app) == wanted {
                return Ok(Progress::Done);
            }
            if waited > self.timeout_frames(*timeout_frames) {
                return fail(
                    codes::APP_TIMEOUT,
                    format!(
                        "the application is in the state {} after {waited} frames, not {wanted}",
                        state_name(app)
                    ),
                );
            }
            return Ok(Progress::Frame);
        }
        if let Some(r) = widget {
            if self.find(r).is_some_and(|w| self.still(w)) {
                return Ok(Progress::Done);
            }
            if waited > self.timeout_frames(*timeout_frames) {
                return fail(
                    codes::APP_TIMEOUT,
                    format!(
                        "no widget {r} after {waited} frames (state {}, screen {})",
                        state_name(app),
                        screen_name(app)
                    ),
                );
            }
            return Ok(Progress::Frame);
        }
        // The rest count the battle's ticks.
        let Some(session) = app.state.session() else {
            return fail(
                codes::APP_STEP_FAILED,
                format!(
                    "a wait on the battle needs a battle; the application is in the state {}",
                    state_name(app)
                ),
            );
        };
        let tick = session.view().tick().0;
        let now_phase = session.view().phase();
        let from = *self.scratch.from_tick.get_or_insert(tick);
        let reached = if let Some(n) = ticks {
            tick >= from + n
        } else if let Some(t) = until_tick {
            tick >= *t
        } else if let Some(kind) = event {
            self.events.iter().any(|e| e == kind)
        } else if let Some(p) = phase {
            phase_name(now_phase) == p
        } else {
            true
        };
        if reached {
            return Ok(Progress::Done);
        }
        let what = if let Some(n) = ticks {
            format!("{n} ticks to pass")
        } else if let Some(t) = until_tick {
            format!("tick {t}")
        } else if let Some(kind) = event {
            format!("an event `{kind}`")
        } else {
            format!("the phase {}", phase.as_deref().unwrap_or(""))
        };
        if self.scratch.last_tick == Some(tick) {
            self.scratch.still += 1;
        } else {
            self.scratch.still = 0;
            self.scratch.last_tick = Some(tick);
        }
        if now_phase == BattlePhase::Ended && phase.as_deref() != Some("Ended") {
            return fail(
                codes::APP_TIMEOUT,
                format!("the battle ended at tick {tick} while the script waited for {what}"),
            );
        }
        if self.scratch.still > STALL_FRAMES {
            return fail(
                codes::APP_TIMEOUT,
                format!(
                    "the battle stood at tick {tick} for {STALL_FRAMES} frames (phase {}; paused, or a deployment not confirmed) while the script waited for {what}",
                    phase_name(now_phase)
                ),
            );
        }
        let limit = self.timeout_ticks(*timeout_ticks);
        if ticks.is_none() && tick.saturating_sub(from) > limit {
            return fail(
                codes::APP_TIMEOUT,
                format!(
                    "{limit} ticks passed (tick {tick}, phase {}) while the script waited for {what}",
                    phase_name(now_phase)
                ),
            );
        }
        Ok(Progress::Frame)
    }

    fn assert(&mut self, step: &Step, app: &mut App) -> Result<Progress, Fail> {
        let Step::Assert {
            widget,
            exists,
            enabled,
            value,
            text,
            state,
            phase,
            winner,
        } = step
        else {
            return Ok(Progress::Done);
        };
        let mut wrong: Vec<String> = Vec::new();
        if let Some(wanted) = state
            && state_name(app) != wanted
        {
            wrong.push(format!(
                "the application is in the state {}, not {wanted}",
                state_name(app)
            ));
        }
        let session = app.state.session();
        if let Some(wanted) = phase {
            match session.map(|s| phase_name(s.view().phase())) {
                Some(p) if p == wanted => {}
                Some(p) => wrong.push(format!("the battle is in the phase {p}, not {wanted}")),
                None => wrong.push(format!("no battle is on, so none is in the phase {wanted}")),
            }
        }
        if let Some(wanted) = winner {
            match session.and_then(|s| s.result()) {
                Some(result) if result.winner == *wanted => {}
                Some(result) => wrong.push(format!(
                    "the winner is {}, not {}",
                    result
                        .winner
                        .map_or_else(|| "nobody (a draw)".to_string(), |w| format!("side {w}")),
                    wanted.map_or_else(|| "nobody (a draw)".to_string(), |w| format!("side {w}")),
                )),
                None => wrong.push("no battle has ended, so there is no winner".to_string()),
            }
        }
        if let Some(r) = widget {
            // A widget drawn in a list but scrolled out of sight is in the
            // frame: an assertion is about what the UI holds.
            let found = self.find(r);
            let settled = found.is_some_and(|w| self.still(w));
            match (found, exists) {
                (Some(w), Some(false)) => {
                    wrong.push(format!("the widget `{}` is in the frame", w.id))
                }
                (None, Some(false)) => {}
                (None, _) => wrong.push(format!(
                    "no widget {r} is in the frame (state {}, screen {})",
                    state_name(app),
                    screen_name(app)
                )),
                (Some(w), _) => {
                    if !settled && self.scratch.sought < SETTLE_FRAMES {
                        wrong.push(format!("the widget `{}` is still being laid out", w.id));
                    }
                    if let Some(on) = enabled
                        && w.enabled != *on
                    {
                        wrong.push(format!(
                            "the widget `{}` is {}",
                            w.id,
                            if w.enabled { "enabled" } else { "disabled" }
                        ));
                    }
                    if let Some(wanted) = value
                        && !holds(&w.value, wanted)
                    {
                        wrong.push(format!(
                            "the widget `{}` holds {}, not {wanted}",
                            w.id,
                            held_json(&w.value)
                        ));
                    }
                    if let Some(wanted) = text
                        && w.text.as_deref() != Some(wanted.as_str())
                    {
                        wrong.push(format!(
                            "the widget `{}` shows {:?}, not {wanted:?}",
                            w.id,
                            w.text.as_deref().unwrap_or("")
                        ));
                    }
                }
            }
        }
        if wrong.is_empty() {
            return Ok(Progress::Done);
        }
        // What a widget shows follows the click that changed it by a
        // frame or two; the application's state by one.
        self.scratch.sought += 1;
        if self.scratch.sought <= SETTLE_FRAMES {
            return Ok(Progress::Frame);
        }
        fail(codes::APP_ASSERT_FAILED, wrong.join("; "))
    }

    // ------------------------------------------------------ what it writes

    fn write_text(&self, path: &Path, text: &str) -> Result<(), Fail> {
        std::fs::create_dir_all(&self.out)
            .and_then(|()| std::fs::write(path, text))
            .map_err(|e| {
                Fail(
                    codes::APP_STEP_FAILED,
                    format!("cannot write {}: {e}", path.display()),
                )
            })
    }

    /// The widget tree of the last frame (`widget-tree.schema.json`).
    fn tree(&self, app: &App) -> Value {
        let scale = app
            .ui
            .as_ref()
            .map_or(1.0, |ui| ui.ctx().pixels_per_point());
        let px = |v: f32| (f64::from(v * scale) * 10.0).round() / 10.0;
        let widgets: Vec<Value> = self
            .last
            .iter()
            .map(|w| {
                json!({
                    "id": w.id,
                    "kind": w.kind.name(),
                    "key": w.key,
                    "text": w.text,
                    "rect": {
                        "x": px(w.rect.min.x),
                        "y": px(w.rect.min.y),
                        "w": px(w.rect.width()),
                        "h": px(w.rect.height()),
                    },
                    "enabled": w.enabled,
                    "value": held_json(&w.value),
                    "parent": w.parent,
                })
            })
            .collect();
        let (w, h) = app.surface_size;
        let mut tree = json!({
            "tree_version": 1,
            "frame": app.frames.saturating_sub(1),
            "tick": self.shown.2,
            "state": self.shown.0,
            "screen": self.shown.1,
            "size": [w, h],
            "pixels_per_point": (f64::from(scale) * 1000.0).round() / 1000.0,
            "locale": app.regs.locale.language(),
            "widgets": widgets,
        });
        if let (Some(turn), Some(tree)) = (self.shown.3, tree.as_object_mut()) {
            tree.insert("turn".to_string(), json!(turn));
        }
        tree
    }

    fn write_tree(&mut self, name: &str, app: &App) -> Result<(), Fail> {
        let tree = self.tree(app);
        if let Some(problems) = shot::refused_by(TREE_SCHEMA, &tree) {
            return fail(
                codes::APP_STEP_FAILED,
                format!("the widget tree does not match widget-tree.schema.json: {problems}"),
            );
        }
        let path = self.out.join(format!("{name}.tree.json"));
        let mut text = serde_json::to_string_pretty(&tree).unwrap_or_default();
        text.push('\n');
        self.write_text(&path, &text)?;
        self.trees.push(display_path(&path));
        Ok(())
    }

    fn shot(
        &mut self,
        name: &str,
        camera: Option<&Value>,
        overlays: &[String],
        ui: bool,
        app: &mut App,
    ) -> Result<Progress, Fail> {
        if !self.scratch.posed {
            // The frame the shot is of: the camera placed, the overlays
            // on, the panels left out if asked.
            if let Some(request) = camera {
                let request: CameraRequest = serde_json::from_value(request.clone())
                    .map_err(|e| Fail(codes::APP_STEP_FAILED, e.to_string()))?;
                let screen = app.screen();
                let placed = match &app.state {
                    AppState::Battle(session) => {
                        shot::place_camera(&request, session.view(), screen, &Origin::Flags)
                            .map_err(|e| Fail(codes::CAPTURE_BAD_CAMERA, format!("{e:#}")))?
                    }
                    _ => {
                        return fail(
                            codes::APP_STEP_FAILED,
                            "a shot's camera needs a battle on screen",
                        );
                    }
                };
                app.set_view_camera(placed);
            }
            if !overlays.is_empty() {
                app.shot_overlays = Some(shot::overlay_flags(overlays));
            }
            app.hide_ui = !ui;
            app.hold_frame = false;
            self.scratch.posed = true;
            return Ok(Progress::Frame);
        }
        app.shot_overlays = None;
        let image = match app.read_frame() {
            Ok(image) => image,
            // A window's frame is not read back: the script goes on, and
            // the outcome says which shots it did not take.
            Err(il_render::RenderError::NotOffscreen) => {
                self.skipped.push(name.to_string());
                return Ok(Progress::Done);
            }
            Err(e) => {
                return fail(
                    codes::APP_STEP_FAILED,
                    format!("reading the frame back: {e}"),
                );
            }
        };
        // A campaign's frame is cleared to the sea.
        let clear = if app.state.is_campaign() {
            ClearColour::SEA
        } else {
            ClearColour::FIELD
        };
        let covered = coverage(&image, clear);
        let image_path = self.out.join(format!("{name}.png"));
        let sidecar_path = self.out.join(format!("{name}.json"));
        let screen = app.screen();
        let line_segments = app.last_line_segments;
        let state_hash = app
            .state
            .session_mut()
            .and_then(|s| s.call(|s| s.world.hash().0));
        let camera_now = app.view_camera();
        // Without a camera of its own the shot is of the camera as the
        // script left it, and says so as a placement.
        let request = camera.cloned().unwrap_or_else(|| {
            camera_now.map_or(Value::Null, |c| {
                json!({
                    "center": { "x": shot::rounded(c.center.x), "y": shot::rounded(c.center.y) },
                    "zoom": shot::rounded(c.zoom),
                    "rotation": c.rotation,
                })
            })
        });
        let battle = match (&app.state, camera_now, state_hash) {
            (AppState::Battle(session), Some(camera), Some(state_hash)) => {
                shot::battle_block(&shot::Drawn {
                    frame: session.view(),
                    snapshot: &app.snapshot,
                    camera,
                    screen,
                    observer: session.observer_side(),
                    side_colours: session.side_colours(),
                    overlays,
                    request: &request,
                    line_segments,
                    state_hash,
                })
                .value
            }
            _ => Value::Null,
        };
        let seed = app
            .state
            .session()
            .and_then(|s| s.setup())
            .map(|setup| setup.seed);
        let adapter = app
            .renderer
            .as_ref()
            .map(|host| host.adapter().clone())
            .ok_or_else(|| Fail(codes::APP_STEP_FAILED, "no renderer".to_string()))?;
        let mut source = json!({
            "from": "script",
            "path": display_path(&self.path),
            "step": self.index,
            "content_hash": hash_text(app.regs.content_registry_hash),
        });
        if let (Some(seed), Some(source)) = (seed, source.as_object_mut()) {
            source.insert("seed".to_string(), json!(seed));
        }
        let mut sidecar = json!({
            "capture_version": 1,
            "name": name,
            "image": display_path(&image_path),
            "size": [image.width, image.height],
            "kind": "ui",
            "engine_version": env!("CARGO_PKG_VERSION"),
            "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
            "frame": app.frames.saturating_sub(1),
            "coverage": (f64::from(covered) * 10_000.0).round() / 10_000.0,
            "ui": ui,
            "source": source,
            "battle": battle,
        });
        if let (true, Some(sidecar)) = (ui, sidecar.as_object_mut()) {
            sidecar.insert("widgets".to_string(), json!(self.last.len()));
        }
        if let Some(problems) = shot::refused_by(shot::CAPTURE_SCHEMA, &sidecar) {
            return fail(
                codes::APP_STEP_FAILED,
                format!("the sidecar of {name:?} does not match capture.schema.json: {problems}"),
            );
        }
        let png = il_cli::genart::encode_png(&image.pixels, image.width, image.height)
            .map_err(|e| Fail(codes::APP_STEP_FAILED, format!("{e:#}")))?;
        std::fs::create_dir_all(&self.out)
            .and_then(|()| std::fs::write(&image_path, png))
            .map_err(|e| {
                Fail(
                    codes::APP_STEP_FAILED,
                    format!("cannot write {}: {e}", image_path.display()),
                )
            })?;
        let mut text = serde_json::to_string_pretty(&sidecar).unwrap_or_default();
        text.push('\n');
        self.write_text(&sidecar_path, &text)?;
        self.captures.push(display_path(&image_path));
        if covered <= 0.0 {
            return fail(
                codes::CAPTURE_BLANK,
                format!("shot {name:?}: every pixel is the clear colour"),
            );
        }
        Ok(Progress::Done)
    }
}
