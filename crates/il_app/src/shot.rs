//! `il_app shot`: a battle at a tick as a PNG and a sidecar that says what
//! was drawn (T4-030, Agent Interface Spec §7.1, REQ-AGT-020).
//!
//! The battle is stepped headless to the tick, the frame is built by the
//! builder the window uses (`crate::scene`), drawn into the offscreen target
//! and read back. Beside the image goes `<name>.json`
//! (`docs/schemas/capture.schema.json`); an agent reads that first. The
//! command checks every capture structurally: the image is not blank, and
//! what the renderer drew agrees with a count taken straight from the
//! simulation's frame ([`world_counts`]), not from the renderer.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use glam::Vec2;
use il_cli::autoresolve::{AiPlayers, engine_feed};
use il_cli::codes;
use il_cli::output::{
    CliError, DiagnosticOut, ExitClass, Outcome, bad_argument, display_path, hash_text,
};
use il_core::{PlayerId, RegimentId, Scalar, TICK_SECONDS, Tick};
use il_data::Registries;
use il_data::codes::Code;
use il_data::json5::{FileId, parse_json5};
use il_render::{
    AtlasId, CULL_PAD_METRES, Camera, ClearColour, DETAIL_Z1, DETAIL_Z2, DebugFlags, DetailTier,
    FrameScene, LineScene, RenderSnapshot, Renderer, SpriteScene, TerrainMesh, coverage,
};
use il_sim_battle::components::SoldierState;
use il_sim_battle::{BattleFrame, BattleWorld, ScriptedCommands};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::app::{App, Flow, Launch};
use crate::audio_log::{AudioTap, LogWriter, TapSetup};
use crate::campaign_shot::{self, CampaignCamera, CampaignShot};
use crate::cli::require_dirs;
use crate::gfx::{self, AdapterArg};
use crate::replay_io;
use crate::scene::{self, SceneInputs};
use crate::script::ScriptRun;
use crate::session::BattleSession;
use crate::sim_thread::BattleHandle;
use crate::state::AppState;

const SHOTS_SCHEMA: &str = include_str!("../../../docs/schemas/shots.schema.json");
pub(crate) const CAPTURE_SCHEMA: &str = include_str!("../../../docs/schemas/capture.schema.json");

/// Metres kept free around what a fit frames, when the request names none.
const DEFAULT_MARGIN_M: f32 = 60.0;

#[derive(clap::Args, Debug)]
pub(crate) struct ShotArgs {
    /// A scenario file to draw a tick of.
    scenario: Option<PathBuf>,
    /// A recorded battle (`.ilrp`) to draw a tick of, in place of a scenario.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// A capture list (`shots.json5`): every entry is drawn. Paths inside
    /// the list are relative to the list's folder.
    #[arg(long)]
    list: Option<PathBuf>,
    /// The tick to draw, exactly (nothing is blended toward the next).
    #[arg(long)]
    tick: Option<u32>,
    /// A campaign map (`rome:mediterranean`) to draw, in place of a battle
    /// (T5-050): the campaign as it stands after `--turn` turns the engine
    /// played alone. With it only --turn, --faction, --hover, --select,
    /// --camera (`{fit: "map", margin}` or `{center: {x, y}, zoom}`),
    /// --seed, --name and --size describe the shot.
    #[arg(long, value_name = "MAP")]
    campaign: Option<String>,
    /// With --campaign: the turn to draw (default 0, the start).
    #[arg(long)]
    turn: Option<u32>,
    /// With --campaign: draw what this faction sees (`rome:rome`); without
    /// it every army is drawn and no province is dimmed.
    #[arg(long)]
    faction: Option<String>,
    /// With --campaign: the province drawn as under the pointer.
    #[arg(long, value_name = "PROVINCE")]
    hover: Option<String>,
    /// With --campaign: the province drawn as selected.
    #[arg(long, value_name = "PROVINCE")]
    select: Option<String>,
    /// The folder the images and their sidecars are written into.
    #[arg(long)]
    out: PathBuf,
    /// The file stem of the image and the sidecar; by default the source's
    /// stem and the tick (`ai_skirmish_300_t600`).
    #[arg(long)]
    name: Option<String>,
    /// Where the camera looks, as JSON5: `{center: {x, y}, zoom, rotation}`
    /// or `{fit: "map" | "armies" | "army" | "regiment", side, regiment,
    /// margin_m, max_zoom, rotation}`. Default `{fit: "armies"}`.
    #[arg(long)]
    camera: Option<String>,
    /// Draw under this side's fog of war; without it everything is drawn.
    #[arg(long)]
    observer: Option<u8>,
    /// A debug overlay to draw on top (repeatable): nav_grid, slots, paths,
    /// anchors, spatial, morale, flow, los, ai.
    #[arg(long = "overlay")]
    overlays: Vec<String>,
    /// The battle's panels over the world, as the local player (player 0)
    /// has them: the application's own frame of the battle paused at the
    /// tick (T4-031).
    #[arg(long)]
    ui: bool,
    /// The image size, `WIDTHxHEIGHT` (default 1280x800).
    #[arg(long)]
    size: Option<String>,
    /// Overrides the scenario's seed.
    #[arg(long)]
    seed: Option<u64>,
    /// Players handed to the engine AI at tick 1: `all`, `none` or a list
    /// (`0,1`). Default: the scenario as written.
    #[arg(long)]
    ai: Option<String>,
    /// With `--list`: draw only the entries of these names (repeatable).
    #[arg(long = "only")]
    only: Vec<String>,
    /// The graphics adapter that draws.
    #[arg(long, value_enum, default_value_t = AdapterArg::Auto)]
    adapter: AdapterArg,
    /// Mod root holding `mod.json5`, `content/` and `assets/`. Default: the
    /// list's folder when it is a game folder, else `game`.
    #[arg(long)]
    content_root: Option<PathBuf>,
    /// Extra mod folder to load after the game; repeatable.
    #[arg(long = "mod")]
    mods: Vec<PathBuf>,
    /// Simulation worker threads (the hashes do not depend on it).
    #[arg(long, default_value_t = 1)]
    threads: usize,
    /// Write the sound log of the battle up to the shot's tick here (Agent
    /// Interface Spec §7.4): every decision of the sound router as a JSON
    /// line, heard each tick from where the shot's camera would stand at
    /// that tick. One shot only, not a `--list`.
    #[arg(long, value_name = "FILE")]
    audio_log: Option<PathBuf>,
    /// Print one JSON envelope on standard output (Agent Interface Spec §5.1).
    #[arg(long)]
    pub(crate) json: bool,
}

impl ShotArgs {
    /// The paths the line names, for a "not found" diagnostic to point at.
    pub(crate) fn inputs(&self) -> Vec<PathBuf> {
        self.list
            .iter()
            .chain(&self.replay)
            .chain(&self.scenario)
            .chain(&self.content_root)
            .chain(&self.mods)
            .cloned()
            .collect()
    }
}

/// What the battle is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Scenario(PathBuf),
    Replay(PathBuf),
    /// A campaign map, by its Content ID (T5-050): no file.
    Campaign(PathBuf),
}

impl Source {
    fn path(&self) -> &Path {
        match self {
            Source::Scenario(p) | Source::Replay(p) | Source::Campaign(p) => p,
        }
    }
}

/// Where a shot was asked for: a fault in a list is a fault of the game's
/// files (exit code 1, with the file), one in the flags is the invocation's
/// (exit code 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Flags,
    List(PathBuf),
}

impl Origin {
    pub(crate) fn fault(&self, code: Code, message: impl Into<String>) -> anyhow::Error {
        match self {
            Origin::Flags => CliError::new(ExitClass::Stopped, code, message).into(),
            Origin::List(file) => CliError::new(ExitClass::GameFault, code, message)
                .file(file)
                .into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FitKind {
    Map,
    Armies,
    Army,
    Regiment,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub(crate) struct Point {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

/// `shots.schema.json`'s `camera`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum CameraRequest {
    Fit {
        fit: FitKind,
        #[serde(default)]
        side: Option<u8>,
        #[serde(default)]
        regiment: Option<u32>,
        #[serde(default)]
        margin_m: Option<f32>,
        #[serde(default)]
        max_zoom: Option<f32>,
        #[serde(default)]
        rotation: Option<u8>,
    },
    Placed {
        center: Point,
        zoom: f32,
        #[serde(default)]
        rotation: Option<u8>,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
enum AiEntry {
    /// `"all"`.
    Word(String),
    Players(Vec<u8>),
}

/// One entry of `shots.schema.json`.
#[derive(Clone, Debug, Deserialize)]
struct ShotEntry {
    name: String,
    scenario: String,
    tick: u32,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    ai: Option<AiEntry>,
    camera: Value,
    #[serde(default)]
    observer: Option<u8>,
    #[serde(default)]
    overlays: Vec<String>,
    #[serde(default)]
    ui: bool,
    #[serde(default)]
    size: Option<[u32; 2]>,
}

/// A shot of a campaign map as a list writes it (T5-050).
#[derive(Clone, Debug, Deserialize)]
struct CampaignEntry {
    name: String,
    campaign: String,
    #[serde(default)]
    turn: u32,
    #[serde(default)]
    seed: Option<u64>,
    #[serde(default)]
    faction: Option<String>,
    camera: Value,
    #[serde(default)]
    hover: Option<String>,
    #[serde(default)]
    select: Option<String>,
    #[serde(default)]
    size: Option<[u32; 2]>,
}

/// A list's entries are read one at a time: a battle's or a campaign's,
/// by whether it names a `campaign`.
#[derive(Clone, Debug, Deserialize)]
struct ListFile {
    #[serde(default)]
    size: Option<[u32; 2]>,
    shots: Vec<Value>,
}

/// One capture, resolved from the flags or from a list entry.
#[derive(Clone, Debug)]
struct Shot {
    name: String,
    source: Source,
    tick: u32,
    seed: Option<u64>,
    ai: AiPlayers,
    /// The camera as it was asked for (the sidecar's `request`).
    request: Value,
    camera: CameraRequest,
    observer: Option<u8>,
    overlays: Vec<String>,
    /// The battle's panels are drawn over the world.
    ui: bool,
    size: (u32, u32),
    origin: Origin,
    /// A shot of a campaign map and no battle: `tick` is then its turn,
    /// `source` its map, `camera` unused.
    campaign: Option<CampaignShot>,
}

/// Everything to draw, and where the content is.
#[derive(Debug)]
struct ShotPlan {
    shots: Vec<Shot>,
    content_root: PathBuf,
}

/// The overlay names of `shots.schema.json` as renderer flags.
pub(crate) fn overlay_flags(names: &[String]) -> DebugFlags {
    let mut flags = DebugFlags::default();
    for name in names {
        match name.as_str() {
            "nav_grid" => flags.nav_grid = true,
            "slots" => flags.slots = true,
            "paths" => flags.paths = true,
            "anchors" => flags.anchors = true,
            "spatial" => flags.spatial_cells = true,
            "morale" => flags.morale = true,
            "flow" => flags.flow = true,
            "los" => flags.los = true,
            "ai" => flags.ai = true,
            // The schema lists the names; anything else never gets here.
            _ => {}
        }
    }
    flags
}

/// The schema of one definition of `shots.schema.json` (`shot`, `camera`).
fn sub_schema(def: &str) -> String {
    let full: Value = serde_json::from_str(SHOTS_SCHEMA).expect("shots.schema.json is JSON");
    json!({
        "$schema": full["$schema"],
        "$ref": format!("#/$defs/{def}"),
        "$defs": full["$defs"],
    })
    .to_string()
}

/// The schema's complaints about `value` as one message, or nothing.
pub(crate) fn refused_by(schema: &str, value: &Value) -> Option<String> {
    let problems = il_data::schema::validate_free(schema, value);
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// `a/../b` as `b`, with forward slashes when printed: a list names its
/// scenarios relative to its own folder, the sidecar from the working
/// directory.
fn normalised(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped =
                    matches!(out.components().next_back(), Some(Component::Normal(_))) && out.pop();
                if !popped {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A file stem as a capture name: lower case, `[a-z0-9_]`.
fn name_from(path: &Path, tick: u32) -> String {
    let stem: String = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let stem = if stem.is_empty() { "shot" } else { &stem };
    let mut name = format!("{stem}_t{tick}");
    if name.len() > 64 {
        name = name.split_off(name.len() - 64);
    }
    name
}

fn entry_to_shot(
    entry: ShotEntry,
    source: Source,
    default_size: (u32, u32),
    origin: &Origin,
) -> anyhow::Result<Shot> {
    let ai = match entry.ai {
        None => AiPlayers::None,
        Some(AiEntry::Word(word)) if word == "all" => AiPlayers::All,
        Some(AiEntry::Word(word)) => {
            return Err(origin.fault(
                codes::CAPTURE_BAD_LIST,
                format!("ai: {word:?} is not \"all\" or a list of players"),
            ));
        }
        Some(AiEntry::Players(list)) => {
            AiPlayers::Players(list.into_iter().map(PlayerId).collect())
        }
    };
    let camera: CameraRequest = serde_json::from_value(entry.camera.clone())
        .map_err(|e| origin.fault(codes::CAPTURE_BAD_LIST, format!("camera: {e}")))?;
    Ok(Shot {
        name: entry.name,
        source,
        tick: entry.tick,
        seed: entry.seed,
        ai,
        request: entry.camera,
        camera,
        observer: entry.observer,
        overlays: entry.overlays,
        ui: entry.ui,
        size: entry.size.map_or(default_size, |[w, h]| (w, h)),
        origin: origin.clone(),
        campaign: None,
    })
}

fn campaign_entry_to_shot(
    entry: CampaignEntry,
    default_size: (u32, u32),
    origin: &Origin,
) -> anyhow::Result<Shot> {
    let camera: CampaignCamera = serde_json::from_value(entry.camera.clone())
        .map_err(|e| origin.fault(codes::CAPTURE_BAD_LIST, format!("camera: {e}")))?;
    Ok(Shot {
        name: entry.name,
        source: Source::Campaign(PathBuf::from(&entry.campaign)),
        tick: entry.turn,
        seed: entry.seed,
        ai: AiPlayers::None,
        request: entry.camera,
        camera: CameraRequest::Fit {
            fit: FitKind::Map,
            side: None,
            regiment: None,
            margin_m: None,
            max_zoom: None,
            rotation: None,
        },
        observer: None,
        overlays: Vec::new(),
        ui: false,
        size: entry.size.map_or(default_size, |[w, h]| (w, h)),
        origin: origin.clone(),
        campaign: Some(CampaignShot {
            map: entry.campaign,
            faction: entry.faction,
            hover: entry.hover,
            select: entry.select,
            camera,
        }),
    })
}

/// A `--list`: the file parsed, checked against the schema, every entry
/// resolved, the names unique, `--only` applied.
fn plan_list(list: &Path, only: &[String]) -> anyhow::Result<Vec<Shot>> {
    let origin = Origin::List(list.to_path_buf());
    let text = std::fs::read_to_string(list)
        .with_context(|| format!("reading the capture list {}", list.display()))?;
    let value = parse_json5(&text, FileId(0))
        .map_err(|e| {
            CliError::new(
                ExitClass::GameFault,
                il_data::codes::SYNTAX,
                e.message.clone(),
            )
            .file(list)
            .at(e.span.line, e.span.col)
        })?
        .to_json();
    if let Some(problems) = refused_by(SHOTS_SCHEMA, &value) {
        return Err(origin.fault(codes::CAPTURE_BAD_LIST, problems));
    }
    let file: ListFile = serde_json::from_value(value)
        .map_err(|e| origin.fault(codes::CAPTURE_BAD_LIST, e.to_string()))?;
    let default_size = file.size.map_or(gfx::DEFAULT_SIZE, |[w, h]| (w, h));
    let folder = list.parent().unwrap_or(Path::new(""));
    let mut names = BTreeSet::new();
    let mut shots = Vec::new();
    for value in file.shots {
        let bad = |e: serde_json::Error| origin.fault(codes::CAPTURE_BAD_LIST, e.to_string());
        let shot = if value.get("campaign").is_some() {
            let entry: CampaignEntry = serde_json::from_value(value).map_err(bad)?;
            campaign_entry_to_shot(entry, default_size, &origin)?
        } else {
            let entry: ShotEntry = serde_json::from_value(value).map_err(bad)?;
            let source = Source::Scenario(normalised(&folder.join(&entry.scenario)));
            entry_to_shot(entry, source, default_size, &origin)?
        };
        if !names.insert(shot.name.clone()) {
            return Err(origin.fault(
                codes::CAPTURE_DUPLICATE_NAME,
                format!("two shots are named {:?}", shot.name),
            ));
        }
        shots.push(shot);
    }
    for name in only {
        if !names.contains(name) {
            return Err(bad_argument(format!(
                "--only: the list has no shot named {name:?}"
            )));
        }
    }
    if !only.is_empty() {
        shots.retain(|s| only.contains(&s.name));
    }
    Ok(shots)
}

/// One shot from the flags: built as a list entry, so the same schema says
/// what a name, a size, a camera and an overlay may be.
/// A shot of a campaign map given by flags (T5-050).
fn plan_campaign_flags(args: &ShotArgs, map: &str) -> anyhow::Result<Shot> {
    if args.scenario.is_some()
        || args.replay.is_some()
        || args.tick.is_some()
        || args.observer.is_some()
        || !args.overlays.is_empty()
        || args.ui
        || args.ai.is_some()
        || args.audio_log.is_some()
    {
        return Err(bad_argument(
            "--campaign draws a campaign map and no battle: beside it only --turn, --faction, \
             --hover, --select, --camera, --seed, --name and --size describe the shot",
        ));
    }
    if !args.only.is_empty() {
        return Err(bad_argument("--only picks entries of a --list"));
    }
    let turn = args.turn.unwrap_or(0);
    let camera = match &args.camera {
        None => json!({ "fit": "map" }),
        Some(text) => parse_json5(text, FileId(0))
            .map_err(|e| bad_argument(format!("--camera: {e}")))?
            .to_json(),
    };
    let stem: String = map
        .rsplit(':')
        .next()
        .unwrap_or(map)
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut entry = json!({
        "name": args.name.clone().unwrap_or_else(|| format!("{stem}_turn{turn}")),
        "campaign": map,
        "turn": turn,
        "camera": camera,
    });
    if let Some(seed) = args.seed {
        entry["seed"] = json!(seed);
    }
    for (key, value) in [
        ("faction", &args.faction),
        ("hover", &args.hover),
        ("select", &args.select),
    ] {
        if let Some(value) = value {
            entry[key] = json!(value);
        }
    }
    if let Some(text) = &args.size {
        let (w, h) = gfx::parse_size(text)?;
        entry["size"] = json!([w, h]);
    }
    if let Some(problems) = refused_by(&sub_schema("shot"), &entry) {
        return Err(Origin::Flags.fault(codes::CAPTURE_BAD_LIST, problems));
    }
    let entry: CampaignEntry = serde_json::from_value(entry)
        .map_err(|e| Origin::Flags.fault(codes::CAPTURE_BAD_LIST, e.to_string()))?;
    campaign_entry_to_shot(entry, gfx::DEFAULT_SIZE, &Origin::Flags)
}

fn plan_flags(args: &ShotArgs) -> anyhow::Result<Shot> {
    if let Some(map) = &args.campaign {
        return plan_campaign_flags(args, map);
    }
    if args.turn.is_some()
        || args.faction.is_some()
        || args.hover.is_some()
        || args.select.is_some()
    {
        return Err(bad_argument(
            "--turn, --faction, --hover and --select describe a shot of a campaign: give --campaign <map>",
        ));
    }
    let source = match (&args.scenario, &args.replay) {
        (Some(s), None) => Source::Scenario(s.clone()),
        (None, Some(r)) => Source::Replay(r.clone()),
        (Some(_), Some(_)) => {
            return Err(bad_argument(
                "give a scenario or --replay, not both: a shot is of one battle",
            ));
        }
        (None, None) => {
            return Err(bad_argument(
                "nothing to draw: give a scenario, --replay <file> or --list <shots.json5>",
            ));
        }
    };
    let Some(tick) = args.tick else {
        return Err(bad_argument("--tick is required: which tick to draw"));
    };
    if matches!(source, Source::Replay(_)) && (args.seed.is_some() || args.ai.is_some()) {
        return Err(bad_argument(
            "--seed and --ai change a battle; a replay is one already (drop them with --replay)",
        ));
    }
    if !args.only.is_empty() {
        return Err(bad_argument("--only picks entries of a --list"));
    }
    let camera = match &args.camera {
        None => json!({ "fit": "armies" }),
        Some(text) => parse_json5(text, FileId(0))
            .map_err(|e| bad_argument(format!("--camera: {e}")))?
            .to_json(),
    };
    let mut entry = json!({
        "name": args.name.clone().unwrap_or_else(|| name_from(source.path(), tick)),
        "scenario": display_path(source.path()),
        "tick": tick,
        "camera": camera,
        "overlays": args.overlays,
        "ui": args.ui,
    });
    if let Some(seed) = args.seed {
        entry["seed"] = json!(seed);
    }
    if let Some(side) = args.observer {
        entry["observer"] = json!(side);
    }
    match args.ai.as_deref().map(AiPlayers::parse).transpose()? {
        Some(AiPlayers::All) => entry["ai"] = json!("all"),
        Some(AiPlayers::Players(list)) => {
            entry["ai"] = json!(list.iter().map(|p| p.0).collect::<Vec<u8>>());
        }
        Some(AiPlayers::None) | None => {}
    }
    if let Some(text) = &args.size {
        let (w, h) = gfx::parse_size(text)?;
        entry["size"] = json!([w, h]);
    }
    if let Some(problems) = refused_by(&sub_schema("shot"), &entry) {
        return Err(Origin::Flags.fault(codes::CAPTURE_BAD_LIST, problems));
    }
    let entry: ShotEntry = serde_json::from_value(entry)
        .map_err(|e| Origin::Flags.fault(codes::CAPTURE_BAD_LIST, e.to_string()))?;
    entry_to_shot(entry, source, gfx::DEFAULT_SIZE, &Origin::Flags)
}

/// Everything the line asks for, checked before anything is loaded or
/// drawn.
fn plan(args: &ShotArgs) -> anyhow::Result<ShotPlan> {
    let shots = match &args.list {
        Some(list) => {
            let per_shot = args.scenario.is_some()
                || args.replay.is_some()
                || args.tick.is_some()
                || args.name.is_some()
                || args.camera.is_some()
                || args.observer.is_some()
                || !args.overlays.is_empty()
                || args.ui
                || args.size.is_some()
                || args.seed.is_some()
                || args.ai.is_some()
                || args.audio_log.is_some()
                || args.campaign.is_some()
                || args.turn.is_some()
                || args.faction.is_some()
                || args.hover.is_some()
                || args.select.is_some();
            if per_shot {
                return Err(bad_argument(
                    "--list draws the entries as the list writes them: beside it only --out, \
                     --only, --adapter, --content-root, --mod, --threads and --json are taken",
                ));
            }
            plan_list(list, &args.only)?
        }
        None => vec![plan_flags(args)?],
    };
    let content_root = args.content_root.clone().unwrap_or_else(|| {
        // A game's list lies in its game folder (Agent Interface Spec §4).
        args.list
            .as_deref()
            .and_then(Path::parent)
            .filter(|folder| folder.join("mod.json5").is_file())
            .map_or_else(|| PathBuf::from("game"), Path::to_path_buf)
    });
    Ok(ShotPlan {
        shots,
        content_root,
    })
}

/// The simulation's own counts for a capture, taken from the frame and
/// never from the renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldCounts {
    /// Living soldiers in the battle.
    pub soldiers: u32,
    /// Regiments with a living soldier.
    pub regiments: u32,
    /// Living soldiers the observer may see inside the camera's bounds.
    pub in_view: u32,
    /// Of `in_view`, those standing in formation (neither routing nor
    /// withdrawing): where blocks are drawn they are the blocks.
    pub in_view_in_formation: u32,
}

/// Counts what a frame of `camera` must show: the tick's own positions, the
/// observer's fog, the camera's world bounds with the renderer's cull pad.
pub fn world_counts(
    frame: &BattleFrame,
    camera: &Camera,
    screen: Vec2,
    observer: Option<u8>,
) -> WorldCounts {
    let (min, max) = camera.visible_bounds(screen, CULL_PAD_METRES);
    let mut counts = WorldCounts {
        regiments: frame.regiments().filter(|r| r.soldier_count > 0).count() as u32,
        ..WorldCounts::default()
    };
    for s in frame.soldiers_unordered() {
        counts.soldiers += 1;
        let p = Vec2::new(s.pos.x.to_f32_render(), s.pos.y.to_f32_render());
        let inside = p.x >= min.x && p.y >= min.y && p.x <= max.x && p.y <= max.y;
        if !inside || observer.is_some_and(|side| !frame.visible(side, s.regiment)) {
            continue;
        }
        counts.in_view += 1;
        if !matches!(s.state, SoldierState::Routing | SoldierState::Withdrawing) {
            counts.in_view_in_formation += 1;
        }
    }
    counts
}

/// Places the camera a request describes on the battle as it stands.
pub(crate) fn place_camera(
    request: &CameraRequest,
    frame: &BattleFrame,
    screen: Vec2,
    origin: &Origin,
) -> anyhow::Result<Camera> {
    let (fit, side, regiment, margin_m, max_zoom, rotation) = match *request {
        CameraRequest::Placed {
            center,
            zoom,
            rotation,
        } => {
            let mut camera = Camera::new(Vec2::new(center.x, center.y));
            camera.zoom = zoom.clamp(Camera::MIN_ZOOM, Camera::MAX_ZOOM);
            camera.rotation = rotation.unwrap_or(0) & 3;
            return Ok(camera);
        }
        CameraRequest::Fit {
            fit,
            side,
            regiment,
            margin_m,
            max_zoom,
            rotation,
        } => (
            fit,
            side,
            regiment,
            margin_m.unwrap_or(DEFAULT_MARGIN_M),
            max_zoom.unwrap_or(Camera::MAX_ZOOM),
            rotation.unwrap_or(0),
        ),
    };
    let (min, max) = if fit == FitKind::Map {
        let map = frame.map();
        (
            Vec2::ZERO,
            Vec2::new(map.width.to_f32_render(), map.height.to_f32_render()),
        )
    } else {
        let wanted = |r: &il_sim_battle::RegimentRow| match fit {
            FitKind::Army => Some(r.side) == side,
            FitKind::Regiment => Some(r.side) == side && Some(r.id) == regiment.map(RegimentId),
            _ => true,
        };
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for r in frame
            .regiments()
            .filter(|r| r.soldier_count > 0 && wanted(r))
        {
            let anchor = Vec2::new(
                r.anchor_pos.x.to_f32_render(),
                r.anchor_pos.y.to_f32_render(),
            );
            min = min.min(anchor);
            max = max.max(anchor);
        }
        if !min.x.is_finite() {
            let what = match fit {
                FitKind::Army => format!("side {} has no living regiment", side.unwrap_or(0)),
                FitKind::Regiment => format!(
                    "side {} has no living regiment {}",
                    side.unwrap_or(0),
                    regiment.unwrap_or(0)
                ),
                _ => "the battle has no living regiment".to_string(),
            };
            return Err(origin.fault(
                codes::CAPTURE_BAD_CAMERA,
                format!("{what} at tick {}", frame.tick().0),
            ));
        }
        (min, max)
    };
    Ok(Camera::fit(min, max, screen, margin_m, max_zoom, rotation))
}

/// Where a shot's sound log goes and where its samples are.
struct SoundLog {
    file: PathBuf,
    assets_root: PathBuf,
}

/// The battle of a shot, stepped to its tick.
#[cfg(test)]
fn battle_at_tick(
    shot: &Shot,
    regs: &Arc<Registries>,
    threads: usize,
) -> anyhow::Result<(BattleSession, u64)> {
    battle_heard(shot, regs, threads, None).map(|(session, seed, _)| (session, seed))
}

/// [`battle_at_tick`], with every tick on the way heard into `sound`'s log
/// (T4-033): the listener of a tick is the shot's camera placed on the
/// battle as it stands at that tick, and where it cannot be placed (the
/// army it frames is gone) the last place it stood. Also returns the
/// records written.
fn battle_heard(
    shot: &Shot,
    regs: &Arc<Registries>,
    threads: usize,
    sound: Option<&SoundLog>,
) -> anyhow::Result<(BattleSession, u64, Option<u64>)> {
    let mut session = match &shot.source {
        Source::Scenario(path) => {
            let mut scenario = il_cli::load_scenario(path)?;
            if let Some(seed) = shot.seed {
                scenario.setup.seed = seed;
            }
            // The stream `autoresolve` feeds: the engine takes its players at
            // tick 1 and their scripted commands are left out.
            let (taken, kept) = engine_feed(&scenario, &shot.ai);
            let mut world = BattleWorld::new(&scenario.setup, regs.clone())
                .with_context(|| format!("setting up {}", path.display()))?;
            world.set_threads(threads.max(1));
            BattleSession::new(world, PlayerId(0), ScriptedCommands::new(kept), taken)
        }
        Source::Replay(path) => replay_io::load_replay(path, regs.clone(), threads.max(1))?,
        Source::Campaign(_) => anyhow::bail!("a campaign shot has no battle to step"),
    };
    let seed = session.world.setup().map_or(0, |s| s.seed);
    if let Some(sound) = sound {
        let (request, origin) = (shot.camera, shot.origin.clone());
        let screen = Vec2::new(shot.size.0 as f32, shot.size.1 as f32);
        let mut last = None;
        let tap = AudioTap::new(
            &session.world,
            TapSetup {
                assets_root: &sound.assets_root,
                scenario: match &shot.source {
                    Source::Scenario(path) => Some(path),
                    Source::Replay(_) | Source::Campaign(_) => None,
                },
                observer: shot.observer.or(session.observer_side()),
                screen: shot.size,
                listener: Box::new(move |frame| {
                    if let Ok(camera) = place_camera(&request, frame, screen, &origin) {
                        last = Some(camera);
                    }
                    last
                }),
            },
            LogWriter::create(&sound.file)?,
        )?;
        session.set_audio_tap(tap);
    }
    let reached = session.step_headless_to(Tick(shot.tick));
    let records = match session.take_audio_tap() {
        Some(tap) => Some(tap.finish().with_context(|| {
            format!(
                "writing the sound log {}",
                sound.map_or_else(String::new, |s| s.file.display().to_string())
            )
        })?),
        None => None,
    };
    if let Some(tick) = session.replay_mismatch() {
        return Err(CliError::new(
            ExitClass::GameFault,
            codes::REPLAY_DIVERGED,
            format!(
                "the replay no longer reproduces: tick {} has another hash than the recording",
                tick.0
            ),
        )
        .file(shot.source.path())
        .into());
    }
    if reached.0 < shot.tick {
        let why = match &shot.source {
            Source::Scenario(_) | Source::Campaign(_) => "the battle ended at",
            Source::Replay(_) => "the replay ends at",
        };
        return Err(shot.origin.fault(
            codes::CAPTURE_TICK_OUT_OF_REACH,
            format!(
                "shot {:?} asks for tick {}, but {why} tick {}",
                shot.name, shot.tick, reached.0
            ),
        ));
    }
    Ok((session, seed, records))
}

/// A number as the sidecar prints it: three decimals are finer than a pixel
/// at any zoom, and an `f32` widened to `f64` would print its noise.
pub(crate) fn rounded(x: f32) -> f64 {
    (f64::from(x) * 1000.0).round() / 1000.0
}

/// What a capture's sidecar says of the battle in it.
pub(crate) struct BattleBlock {
    /// The sidecar's `battle`.
    pub value: Value,
    /// Soldiers drawn as sprites, corpses apart.
    pub soldiers: u32,
    pub blocks: u32,
    pub world: WorldCounts,
}

/// What [`battle_block`] is told of the frame that was drawn.
pub(crate) struct Drawn<'a> {
    pub frame: &'a BattleFrame,
    pub snapshot: &'a RenderSnapshot,
    pub camera: Camera,
    pub screen: Vec2,
    pub observer: Option<u8>,
    pub side_colours: &'a il_render::SideColours,
    pub overlays: &'a [String],
    /// The camera as it was asked for.
    pub request: &'a Value,
    pub line_segments: usize,
    pub state_hash: u64,
}

/// The `battle` block of a sidecar (`capture.schema.json`): the tick, the
/// camera and its bounds, what was drawn and what the simulation says
/// there was to draw. `il_app shot` and a script's `shot` write the same.
pub(crate) fn battle_block(d: &Drawn<'_>) -> BattleBlock {
    let snapshot = d.snapshot;
    let world = world_counts(d.frame, &d.camera, d.screen, d.observer);
    let corpses = snapshot.counts.corpses;
    let soldiers = snapshot.counts.visible_soldiers - corpses;
    let blocks = snapshot.counts.blocks;
    let sides = d.frame.sides().len().max(
        snapshot
            .regiments
            .iter()
            .map(|r| usize::from(r.side) + 1)
            .max()
            .unwrap_or(0),
    );
    let mut by_side = vec![(0u32, 0u32); sides];
    for r in &snapshot.regiments {
        let entry = &mut by_side[usize::from(r.side)];
        entry.0 += r.drawn_soldiers;
        entry.1 += u32::from(r.drawn_block);
    }
    let camera = d.camera;
    let (min, max) = camera.visible_bounds(d.screen, 0.0);
    let value = json!({
        "tick": d.frame.tick().0,
        "state_hash": hash_text(d.state_hash),
        "camera": {
            "center": { "x": rounded(camera.center.x), "y": rounded(camera.center.y) },
            "zoom": rounded(camera.zoom),
            "rotation": camera.rotation,
        },
        "bounds": {
            "min": { "x": rounded(min.x), "y": rounded(min.y) },
            "max": { "x": rounded(max.x), "y": rounded(max.y) },
        },
        "request": d.request,
        "tier": snapshot.tier.label(),
        "weather": weather_label(d.frame),
        "observer": d.observer,
        "side_colours": (0..d.frame.sides().len())
            .map(|s| {
                let [r, g, b, _] = d.side_colours.of(s as u8);
                format!("#{r:02x}{g:02x}{b:02x}")
            })
            .collect::<Vec<_>>(),
        "overlays": d.overlays,
        "drawn": {
            "soldiers": soldiers,
            "blocks": blocks,
            "corpses": corpses,
            "projectiles": snapshot.projectiles.len(),
            "ghosts": snapshot.ghosts.len(),
            "regiments": snapshot.regiments.iter().filter(|r| r.drawn_soldiers > 0 || r.drawn_block).count(),
            "lines": d.line_segments,
            "by_side": by_side.iter().map(|(s, b)| json!({ "soldiers": s, "blocks": b })).collect::<Vec<_>>(),
        },
        "world": {
            "soldiers": world.soldiers,
            "regiments": world.regiments,
            "in_view_soldiers": world.in_view,
            "in_view_in_formation": world.in_view_in_formation,
        },
    });
    BattleBlock {
        value,
        soldiers,
        blocks,
        world,
    }
}

/// What draws: the renderer with the game's sheets, and the frame buffers.
struct Stage {
    regs: Arc<Registries>,
    /// Where the content is, for the application a UI capture starts.
    content_root: PathBuf,
    mods: Vec<PathBuf>,
    adapter: AdapterArg,
    threads: usize,
    renderer: Renderer,
    atlases: Vec<AtlasId>,
    block_set: Option<u16>,
    out: PathBuf,
    /// `--audio-log`: the battle is heard on its way to the tick.
    sound: Option<SoundLog>,
    snapshot: RenderSnapshot,
    sprites: SpriteScene,
    lines: LineScene,
}

/// The battle's weather as a sidecar names it; a frame without a setup
/// (none in a capture) is clear.
fn weather_label(frame: &BattleFrame) -> &'static str {
    match frame.setup().map(|s| s.weather) {
        Some(il_sim_battle::Weather::Rain) => "rain",
        Some(il_sim_battle::Weather::Fog) => "fog",
        Some(il_sim_battle::Weather::Clear) | None => "clear",
    }
}

/// One capture as written: its sidecar and the checks that did not hold.
struct Captured {
    sidecar: Value,
    image: PathBuf,
    failed: Vec<DiagnosticOut>,
    /// Records of the sound log, when one was asked for.
    sound_records: Option<u64>,
}

fn capture(shot: &Shot, stage: &mut Stage) -> anyhow::Result<Captured> {
    if let Some(campaign) = &shot.campaign {
        let captured = campaign_shot::capture(
            &campaign_shot::Request {
                name: &shot.name,
                size: shot.size,
                turn: shot.tick,
                seed: shot.seed,
                camera_request: &shot.request,
                origin: &shot.origin,
                shot: campaign,
            },
            &stage.regs,
            &mut stage.renderer,
            &stage.out,
        )?;
        return Ok(Captured {
            sidecar: captured.sidecar,
            image: captured.image,
            failed: captured.failed,
            sound_records: None,
        });
    }
    let (session, seed, sound_records) =
        battle_heard(shot, &stage.regs, stage.threads, stage.sound.as_ref())?;
    if shot.ui {
        return capture_ui(shot, stage, session, seed, sound_records);
    }
    let flags = overlay_flags(&shot.overlays);
    let frame = BattleFrame::capture(&session.world, scene::frame_detail(flags));
    let screen = Vec2::new(shot.size.0 as f32, shot.size.1 as f32);
    let camera = place_camera(&shot.camera, &frame, screen, &shot.origin)?;

    stage.renderer.resize(shot.size.0, shot.size.1);
    stage
        .renderer
        .set_terrain(&TerrainMesh::build(frame.map(), &stage.regs));
    let selected = BTreeSet::new();
    let side_colours = il_render::SideColours::of_battle(&frame, &stage.regs);
    let inputs = SceneInputs {
        view: &frame,
        regs: &stage.regs,
        camera,
        screen,
        // The tick itself: nothing is blended toward the next.
        alpha: 1.0,
        time: shot.tick as f32 * TICK_SECONDS,
        selected: &selected,
        corpses: session.corpses(),
        observer_side: shot.observer,
        detail_z1: DETAIL_Z1,
        detail_z2: DETAIL_Z2,
        block_set: stage.block_set,
        atlases: &stage.atlases,
        side_colours: &side_colours,
        debug: flags,
        flow_side: shot.observer.unwrap_or(0),
    };
    scene::build_battle_scene(
        &inputs,
        &mut stage.snapshot,
        &mut stage.sprites,
        &mut stage.lines,
    );
    let drawn = stage
        .renderer
        .render(
            &FrameScene {
                clear: ClearColour::FIELD,
                camera: Some(camera),
                sprites: &stage.sprites,
                lines: &stage.lines,
                fills: None,
                overlay: None,
                tint: il_render::FieldTint::of_battle(&frame, &stage.regs),
            },
            None,
        )
        .context("drawing the frame")?;
    anyhow::ensure!(drawn, "the offscreen frame was not drawn");
    let image = stage
        .renderer
        .read_back()
        .context("reading the frame back")?;
    let covered = coverage(&image, ClearColour::FIELD);

    let block = battle_block(&Drawn {
        frame: &frame,
        snapshot: &stage.snapshot,
        camera,
        screen,
        observer: shot.observer,
        side_colours: &side_colours,
        overlays: &shot.overlays,
        request: &shot.request,
        line_segments: stage.lines.segment_count(),
        state_hash: session.world.hash().0,
    });
    let snapshot = &stage.snapshot;
    let (soldiers, blocks, world) = (block.soldiers, block.blocks, block.world);
    let image_path = stage.out.join(format!("{}.png", shot.name));
    let sidecar_path = stage.out.join(format!("{}.json", shot.name));
    let adapter = stage.renderer.adapter();
    let sidecar = json!({
        "capture_version": 1,
        "name": shot.name,
        "image": display_path(&image_path),
        "size": [shot.size.0, shot.size.1],
        "kind": "battle",
        "engine_version": env!("CARGO_PKG_VERSION"),
        "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
        "frame": 0,
        "coverage": (f64::from(covered) * 10_000.0).round() / 10_000.0,
        "ui": false,
        "source": {
            "from": match shot.source { Source::Scenario(_) => "scenario", Source::Replay(_) => "replay", Source::Campaign(_) => "campaign" },
            "path": display_path(shot.source.path()),
            "seed": seed,
            "content_hash": hash_text(stage.regs.content_registry_hash),
        },
        "battle": block.value,
    });
    if let Some(problems) = refused_by(CAPTURE_SCHEMA, &sidecar) {
        anyhow::bail!(
            "the sidecar of {:?} does not match capture.schema.json: {problems}",
            shot.name
        );
    }

    // The folder is made only now: a shot that is refused writes nothing.
    std::fs::create_dir_all(&stage.out)
        .with_context(|| format!("creating {}", stage.out.display()))?;
    let png = il_cli::genart::encode_png(&image.pixels, image.width, image.height)?;
    std::fs::write(&image_path, png)
        .with_context(|| format!("writing {}", image_path.display()))?;
    let mut text = serde_json::to_string_pretty(&sidecar)?;
    text.push('\n');
    std::fs::write(&sidecar_path, text)
        .with_context(|| format!("writing {}", sidecar_path.display()))?;

    // The structural checks (Agent Interface Spec §7.1).
    let mut failed = Vec::new();
    let mut fail = |code: Code, message: String| {
        failed.push(DiagnosticOut::error(code, message).file(&sidecar_path));
    };
    if covered <= 0.0 {
        fail(
            codes::CAPTURE_BLANK,
            format!("shot {:?}: every pixel is the clear colour", shot.name),
        );
    }
    // Blocks stand for the soldiers in formation only where a block sheet
    // exists; without one the far tier draws every soldier as a sprite.
    let aggregated = snapshot.tier == DetailTier::Aggregation && stage.block_set.is_some();
    let expected = if aggregated {
        world.in_view - world.in_view_in_formation
    } else {
        world.in_view
    };
    if soldiers != expected {
        fail(
            codes::CAPTURE_COUNTS,
            format!(
                "shot {:?}: {soldiers} soldiers drawn as sprites at the {} tier, but the battle has {expected} to draw inside the camera's bounds",
                shot.name,
                snapshot.tier.label()
            ),
        );
    }
    if aggregated && world.in_view_in_formation > 0 && blocks == 0 {
        fail(
            codes::CAPTURE_NO_BLOCKS,
            format!(
                "shot {:?}: {} soldiers stand in formation inside the camera's bounds and no block was drawn",
                shot.name, world.in_view_in_formation
            ),
        );
    }
    Ok(Captured {
        sidecar,
        image: image_path,
        failed,
        sound_records,
    })
}

/// A capture with the battle's panels over the world (T4-031, Agent
/// Interface Spec §7.1): the application itself, without a window, around
/// the battle as it stands at the shot's tick, paused there, and one step
/// of a script, the shot. The panels are the local player's, so the fog is
/// that player's too.
fn capture_ui(
    shot: &Shot,
    stage: &Stage,
    mut session: BattleSession,
    seed: u64,
    sound_records: Option<u64>,
) -> anyhow::Result<Captured> {
    let unsupported = |why: String| -> anyhow::Error {
        CliError::new(
            ExitClass::Stopped,
            codes::CAPTURE_UI_UNSUPPORTED,
            format!("shot {:?} asks for the battle UI {why}", shot.name),
        )
        .into()
    };
    let side = session.observer_side();
    match (shot.observer, side) {
        (Some(asked), Some(own)) if asked != own => {
            return Err(unsupported(format!(
                "as side {asked} sees it, and the panels are the local player's, who commands side {own}"
            )));
        }
        (Some(asked), None) => {
            return Err(unsupported(format!(
                "as side {asked} sees it, and the local player commands no side of this battle"
            )));
        }
        _ => {}
    }
    // The camera is placed here first, so that a request that cannot be
    // met is refused as every capture's is.
    let frame = BattleFrame::capture(&session.world, scene::frame_detail(DebugFlags::default()));
    let screen = Vec2::new(shot.size.0 as f32, shot.size.1 as f32);
    place_camera(&shot.camera, &frame, screen, &shot.origin)?;
    drop(frame);

    session.set_paused(true);
    let file = crate::script::from_value(json!({
        "script_version": 1,
        "name": shot.name,
        "size": [shot.size.0, shot.size.1],
        "steps": [{
            "op": "shot",
            "name": shot.name,
            "camera": shot.request,
            "overlays": shot.overlays,
            "ui": true,
        }],
    }))?;
    // Whatever the application would keep for itself goes into a folder
    // that is removed again.
    let own = stage.out.join(format!(".{}.app", shot.name));
    let launch = Launch {
        content_root: stage.content_root.clone(),
        mods: stage.mods.clone(),
        scenarios_dir: stage.content_root.join("scenarios"),
        threads: stage.threads.max(1),
        bench_sprites: false,
        ai: Vec::new(),
        replays_dir: own.join("replays"),
        saves_dir: own.join("saves"),
        debug_view: false,
        settings: crate::settings::Settings::default(),
        settings_path: own.join("settings.json5"),
        mute: true,
        single_thread_render: true,
        single_thread_sim: true,
        window_size: Some(shot.size),
        perf: None,
        json: false,
        audio_log: None,
    };
    let state = AppState::Battle(Box::new(BattleHandle::new(session, false)));
    // Nothing watches the files under a capture.
    #[cfg_attr(not(feature = "dev"), allow(clippy::let_unit_value))]
    let no_reload = crate::HotReloadHandle::default();
    let mut app = App::new(state, launch, stage.regs.clone(), no_reload);
    app.show_profiler = false;
    app.script = Some(Box::new(ScriptRun::new(
        file,
        shot.source.path(),
        &stage.out,
    )));
    let renderer = gfx::open_offscreen(shot.size, stage.adapter)?;
    app.open_offscreen(shot.size, renderer)?;
    while app.frame() == Flow::Continue {}
    let mut run = app.script.take().expect("the script rode the whole run");
    run.close(&mut app);
    drop(app);
    let _ = std::fs::remove_dir_all(&own);
    let (outcome, _) = run.outcome();
    if let Some(found) = outcome.diagnostics.first() {
        anyhow::bail!("shot {:?} with the UI: {}", shot.name, found.message);
    }

    // The sidecar the step wrote, made this command's own: where the
    // picture came from is the scenario or the replay, not a script.
    let image_path = stage.out.join(format!("{}.png", shot.name));
    let sidecar_path = stage.out.join(format!("{}.json", shot.name));
    let text = std::fs::read_to_string(&sidecar_path)
        .with_context(|| format!("reading {}", sidecar_path.display()))?;
    let mut sidecar: Value = serde_json::from_str(&text)?;
    sidecar["kind"] = json!("battle");
    sidecar["frame"] = json!(0);
    sidecar["source"] = json!({
        "from": match shot.source { Source::Scenario(_) => "scenario", Source::Replay(_) => "replay", Source::Campaign(_) => "campaign" },
        "path": display_path(shot.source.path()),
        "seed": seed,
        "content_hash": hash_text(stage.regs.content_registry_hash),
    });
    if let Some(problems) = refused_by(CAPTURE_SCHEMA, &sidecar) {
        anyhow::bail!(
            "the sidecar of {:?} does not match capture.schema.json: {problems}",
            shot.name
        );
    }
    let mut text = serde_json::to_string_pretty(&sidecar)?;
    text.push('\n');
    std::fs::write(&sidecar_path, text)
        .with_context(|| format!("writing {}", sidecar_path.display()))?;

    // The structural checks of §7.1, from what the sidecar says was drawn,
    // and one of this capture's own: the panels are there.
    let mut failed = Vec::new();
    let mut fail = |code: Code, message: String| {
        failed.push(DiagnosticOut::error(code, message).file(&sidecar_path));
    };
    let number = |pointer: &str| {
        sidecar
            .pointer(pointer)
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    if sidecar["coverage"].as_f64().unwrap_or(0.0) <= 0.0 {
        fail(
            codes::CAPTURE_BLANK,
            format!("shot {:?}: every pixel is the clear colour", shot.name),
        );
    }
    let tier = sidecar["battle"]["tier"].as_str().unwrap_or_default();
    let aggregated = tier == DetailTier::Aggregation.label() && stage.block_set.is_some();
    let in_view = number("/battle/world/in_view_soldiers");
    let in_formation = number("/battle/world/in_view_in_formation");
    let soldiers = number("/battle/drawn/soldiers");
    let expected = if aggregated {
        in_view - in_formation
    } else {
        in_view
    };
    if soldiers != expected {
        fail(
            codes::CAPTURE_COUNTS,
            format!(
                "shot {:?}: {soldiers} soldiers drawn as sprites at the {tier} tier, but the battle has {expected} to draw inside the camera's bounds",
                shot.name
            ),
        );
    }
    if aggregated && in_formation > 0 && number("/battle/drawn/blocks") == 0 {
        fail(
            codes::CAPTURE_NO_BLOCKS,
            format!(
                "shot {:?}: {in_formation} soldiers stand in formation inside the camera's bounds and no block was drawn",
                shot.name
            ),
        );
    }
    if number("/widgets") == 0 {
        fail(
            codes::CAPTURE_BLANK,
            format!(
                "shot {:?}: the UI was asked for and no widget was drawn",
                shot.name
            ),
        );
    }
    Ok(Captured {
        sidecar,
        image: image_path,
        failed,
        sound_records,
    })
}

/// Runs the command: plans, loads the game, opens the renderer, draws
/// every shot. Text goes to `out`, one line a shot.
pub(crate) fn run(args: &ShotArgs, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let plan = plan(args)?;
    require_dirs(std::iter::once(&plan.content_root).chain(&args.mods))?;
    let regs = il_cli::load_registries_with_mods(&plan.content_root, &args.mods)?;
    let first = plan.shots.first().map_or(gfx::DEFAULT_SIZE, |s| s.size);
    let mut renderer = gfx::open_offscreen(first, args.adapter)?;
    let assets_root = plan.content_root.join("assets");
    let mut atlases = Vec::new();
    for (_, set) in regs.sprite_sets.iter() {
        atlases.push(
            renderer
                .load_atlas(set, &assets_root)
                .with_context(|| format!("loading the sprite sheet of {}", set.id.as_str()))?,
        );
    }
    let mut stage = Stage {
        block_set: il_render::block_set_index(&regs),
        regs,
        content_root: plan.content_root.clone(),
        mods: args.mods.clone(),
        adapter: args.adapter,
        threads: args.threads,
        renderer,
        atlases,
        out: args.out.clone(),
        sound: args.audio_log.as_ref().map(|file| SoundLog {
            file: file.clone(),
            assets_root: assets_root.clone(),
        }),
        snapshot: RenderSnapshot::default(),
        sprites: SpriteScene::default(),
        lines: LineScene::default(),
    };

    let mut sidecars = Vec::new();
    let mut failed = Vec::new();
    for shot in &plan.shots {
        let captured = capture(shot, &mut stage)?;
        if shot.campaign.is_some() {
            let campaign = &captured.sidecar["campaign"];
            writeln!(
                out,
                "shot {}: {}x{}, campaign {} at turn {}, {} provinces, {} armies, coverage {} -> {}",
                shot.name,
                shot.size.0,
                shot.size.1,
                campaign["map"].as_str().unwrap_or("?"),
                campaign["turn"],
                campaign["drawn"]["provinces"],
                campaign["drawn"]["armies"],
                captured.sidecar["coverage"],
                display_path(&captured.image),
            )?;
            for d in &captured.failed {
                writeln!(out, "  FAILED {}: {}", d.code, d.message)?;
            }
            sidecars.push(captured.sidecar);
            failed.extend(captured.failed);
            continue;
        }
        let battle = &captured.sidecar["battle"];
        writeln!(
            out,
            "shot {}: {}x{}, tick {}, {} tier, {} soldiers, {} blocks, coverage {} -> {}",
            shot.name,
            shot.size.0,
            shot.size.1,
            battle["tick"],
            battle["tier"].as_str().unwrap_or("?"),
            battle["drawn"]["soldiers"],
            battle["drawn"]["blocks"],
            captured.sidecar["coverage"],
            display_path(&captured.image),
        )?;
        for d in &captured.failed {
            writeln!(out, "  FAILED {}: {}", d.code, d.message)?;
        }
        if let (Some(records), Some(file)) = (captured.sound_records, &args.audio_log) {
            writeln!(
                out,
                "  sound log: {records} records to tick {} -> {}",
                shot.tick,
                display_path(file)
            )?;
        }
        sidecars.push(captured.sidecar);
        failed.extend(captured.failed);
    }
    let adapter = stage.renderer.adapter();
    writeln!(
        out,
        "{} shot(s), {} check(s) failed; drawn by {} ({}, {})",
        sidecars.len(),
        failed.len(),
        adapter.name,
        adapter.backend,
        adapter.kind.label()
    )?;
    let data = json!({
        "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
        "out": display_path(&args.out),
        "shots": sidecars,
    });
    let mut failed = failed.into_iter();
    Ok(match failed.next() {
        None => Outcome::ok(data),
        Some(first) => Outcome::failed(ExitClass::GameFault, data, first).with(failed),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_cli::output::classify;
    use il_render::{SnapshotInput, build_snapshot};
    use il_sim_battle::FrameDetail;

    fn args(line: &[&str]) -> ShotArgs {
        use clap::Parser;
        #[derive(Parser)]
        struct Line {
            #[command(flatten)]
            shot: ShotArgs,
        }
        Line::try_parse_from(std::iter::once("shot").chain(line.iter().copied()))
            .expect("the line parses")
            .shot
    }

    fn refused(line: &[&str]) -> (ExitClass, String, String) {
        let err = plan(&args(line)).expect_err("the plan is refused");
        let outcome = classify(&err, &[]);
        (
            outcome.class,
            outcome.diagnostics[0].code.clone(),
            err.to_string(),
        )
    }

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn a_shot_from_flags_takes_the_schemas_defaults() {
        let plan = plan(&args(&[
            "tests/scenarios/ai_skirmish_300.json5",
            "--tick",
            "600",
            "--out",
            "target/shots",
        ]))
        .expect("the plan holds");
        assert_eq!(plan.content_root, PathBuf::from("game"));
        let [shot] = plan.shots.as_slice() else {
            panic!("one shot");
        };
        assert_eq!(shot.name, "ai_skirmish_300_t600");
        assert_eq!(shot.tick, 600);
        assert_eq!(shot.size, gfx::DEFAULT_SIZE);
        assert_eq!(shot.ai, AiPlayers::None);
        assert_eq!(shot.request, json!({ "fit": "armies" }));
        assert!(matches!(
            shot.camera,
            CameraRequest::Fit {
                fit: FitKind::Armies,
                ..
            }
        ));
        assert_eq!(shot.observer, None);
        assert!(shot.overlays.is_empty());
        assert_eq!(shot.origin, Origin::Flags);
    }

    #[test]
    fn every_flag_of_a_shot_reaches_it() {
        let plan = plan(&args(&[
            "--replay",
            "replays/a b.ilrp",
            "--tick",
            "12",
            "--out",
            "o",
            "--name",
            "close_up",
            "--camera",
            "{center: {x: 10.5, y: 20}, zoom: 30, rotation: 3}",
            "--observer",
            "1",
            "--overlay",
            "morale",
            "--overlay",
            "spatial",
            "--size",
            "640x400",
            "--content-root",
            "games/canaan",
        ]))
        .expect("the plan holds");
        assert_eq!(plan.content_root, PathBuf::from("games/canaan"));
        let shot = &plan.shots[0];
        assert_eq!(shot.name, "close_up");
        assert_eq!(
            shot.source,
            Source::Replay(PathBuf::from("replays/a b.ilrp"))
        );
        assert_eq!(shot.size, (640, 400));
        assert_eq!(shot.observer, Some(1));
        assert_eq!(
            shot.camera,
            CameraRequest::Placed {
                center: Point { x: 10.5, y: 20.0 },
                zoom: 30.0,
                rotation: Some(3)
            }
        );
        let flags = overlay_flags(&shot.overlays);
        assert!(flags.morale && flags.spatial_cells && !flags.ai);
        // A scenario's seed and players.
        let plan = super::plan(&args(&[
            "s.json5", "--tick", "0", "--out", "o", "--seed", "9", "--ai", "0, 1",
        ]))
        .expect("the plan holds");
        assert_eq!(plan.shots[0].seed, Some(9));
        assert_eq!(
            plan.shots[0].ai,
            AiPlayers::Players(vec![PlayerId(0), PlayerId(1)])
        );
        assert_eq!(plan.shots[0].name, "s_t0");
        let all = super::plan(&args(&[
            "s.json5", "--tick", "1", "--out", "o", "--ai", "all",
        ]))
        .expect("the plan holds");
        assert_eq!(all.shots[0].ai, AiPlayers::All);
    }

    #[test]
    fn what_the_flags_cannot_ask_stops_the_command_before_anything_runs() {
        let stopped = |line: &[&str], code: &str, word: &str| {
            let (class, got, message) = refused(line);
            assert_eq!(class, ExitClass::Stopped, "{line:?}");
            assert_eq!(got, code, "{line:?}: {message}");
            assert!(message.contains(word), "{line:?}: {message}");
        };
        stopped(&["--out", "o"], "cli.bad_argument", "nothing to draw");
        stopped(&["s.json5", "--out", "o"], "cli.bad_argument", "--tick");
        stopped(
            &["s.json5", "--replay", "r.ilrp", "--tick", "1", "--out", "o"],
            "cli.bad_argument",
            "not both",
        );
        stopped(
            &[
                "--replay", "r.ilrp", "--tick", "1", "--out", "o", "--seed", "3",
            ],
            "cli.bad_argument",
            "a replay",
        );
        stopped(
            &["s.json5", "--tick", "1", "--out", "o", "--only", "a"],
            "cli.bad_argument",
            "--only",
        );
        stopped(
            &["s.json5", "--tick", "1", "--out", "o", "--size", "10x10"],
            "cli.bad_argument",
            "--size",
        );
        stopped(
            &["s.json5", "--tick", "1", "--out", "o", "--ai", "x"],
            "cli.bad_argument",
            "--ai",
        );
        stopped(
            &["s.json5", "--tick", "1", "--out", "o", "--camera", "{fit: "],
            "cli.bad_argument",
            "--camera",
        );
        // The schema's own rules: a fit without its side, an unknown
        // overlay, a name that is not a file stem, a zoom out of range.
        for line in [
            &[
                "s.json5",
                "--tick",
                "1",
                "--out",
                "o",
                "--camera",
                "{fit: 'army'}",
            ][..],
            &["s.json5", "--tick", "1", "--out", "o", "--overlay", "fog"],
            &[
                "s.json5",
                "--tick",
                "1",
                "--out",
                "o",
                "--name",
                "Front Line",
            ],
            &[
                "s.json5",
                "--tick",
                "1",
                "--out",
                "o",
                "--camera",
                "{center: {x: 1, y: 2}, zoom: 500}",
            ],
        ] {
            let (class, code, _) = refused(line);
            assert_eq!(
                (class, code.as_str()),
                (ExitClass::Stopped, "capture.bad_list"),
                "{line:?}"
            );
        }
        stopped(
            &["--list", "l.json5", "--out", "o", "--tick", "3"],
            "cli.bad_argument",
            "--list draws the entries",
        );
    }

    #[test]
    fn a_list_resolves_its_paths_from_its_own_folder() {
        let dir = std::env::temp_dir().join(format!("il_shot_plan_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("game")).unwrap();
        let list = dir.join("game").join("shots.json5");
        std::fs::write(dir.join("game").join("mod.json5"), "{}").unwrap();
        std::fs::write(
            &list,
            r#"{
              size: [800, 600],
              shots: [
                { name: "a", scenario: "../scenarios/x.json5", tick: 5, camera: { fit: "map" }, ai: "all" },
                { name: "b", scenario: "s/y.json5", tick: 0, camera: { fit: "army", side: 1 },
                  size: [320, 200], observer: 1, overlays: ["ai"], ai: [1] },
              ],
            }"#,
        )
        .unwrap();
        let line = [
            "--list".to_string(),
            list.display().to_string(),
            "--out".to_string(),
            "o".to_string(),
        ];
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        let plan = plan(&args(&line)).expect("the list plans");
        // The list lies in a game folder: that is the content root.
        assert_eq!(plan.content_root, dir.join("game"));
        assert_eq!(plan.shots.len(), 2);
        let (a, b) = (&plan.shots[0], &plan.shots[1]);
        assert_eq!(
            a.source,
            Source::Scenario(dir.join("scenarios").join("x.json5"))
        );
        assert_eq!((a.size, a.tick, &a.ai), ((800, 600), 5, &AiPlayers::All));
        assert_eq!(
            b.source,
            Source::Scenario(dir.join("game").join("s").join("y.json5"))
        );
        assert_eq!(b.size, (320, 200));
        assert_eq!(b.ai, AiPlayers::Players(vec![PlayerId(1)]));
        assert_eq!(b.origin, Origin::List(list.clone()));

        // `--only` picks entries; a name the list lacks is the line's fault.
        let mut only = line.clone();
        only.extend(["--only", "b"]);
        let picked = super::plan(&args(&only)).expect("the list plans");
        assert_eq!(picked.shots.len(), 1);
        assert_eq!(picked.shots[0].name, "b");
        let mut missing = line.clone();
        missing.extend(["--only", "zz"]);
        let (class, code, _) = refused(&missing);
        assert_eq!(
            (class, code.as_str()),
            (ExitClass::Stopped, "cli.bad_argument")
        );

        // What is wrong in the list is a fault of the game's files, with
        // the file: a name twice, a field the schema refuses, broken text.
        let faults = [
            (
                r#"{ shots: [ { name: "a", scenario: "x", tick: 1, camera: { fit: "map" } },
                             { name: "a", scenario: "y", tick: 2, camera: { fit: "map" } } ] }"#,
                "capture.duplicate_name",
            ),
            (
                r#"{ shots: [ { name: "a", scenario: "x", tick: -1, camera: { fit: "map" } } ] }"#,
                "capture.bad_list",
            ),
            (r#"{ shots: [ "#, "schema.syntax"),
        ];
        for (text, code) in faults {
            std::fs::write(&list, text).unwrap();
            let err = super::plan(&args(&line)).expect_err(code);
            let outcome = classify(&err, &[]);
            assert_eq!(outcome.class, ExitClass::GameFault, "{code}");
            assert_eq!(outcome.diagnostics[0].code, code);
            assert!(
                outcome.diagnostics[0].file.is_some(),
                "{code} names the list"
            );
        }
        // The UI in a list is planned like `--ui` (T4-031): a shot the
        // application itself draws.
        std::fs::write(
            &list,
            r#"{ shots: [ { name: "a", scenario: "x", tick: 1, camera: { fit: "map" }, ui: true } ] }"#,
        )
        .unwrap();
        let planned = super::plan(&args(&line)).expect("a list with a UI shot is planned");
        assert!(planned.shots[0].ui);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_and_paths_are_made_plain() {
        assert_eq!(
            name_from(Path::new("a/My Battle-2.json5"), 40),
            "my_battle_2_t40"
        );
        assert_eq!(name_from(Path::new(""), 1), "shot_t1");
        assert!(name_from(Path::new(&"x".repeat(100)), 7).len() <= 64);
        assert_eq!(
            normalised(Path::new("game/../tests/./s/x.json5")),
            PathBuf::from("tests/s/x.json5")
        );
        assert_eq!(normalised(Path::new("../a/../b")), PathBuf::from("../b"));
        // An `f32` widened to `f64` carries noise (6.4 is 6.400000095…).
        assert_eq!(rounded(6.4), 6.4);
        assert_eq!(rounded(-0.000_4), 0.0);
    }

    /// The flagship skirmish a few seconds into the fight.
    fn skirmish(tick: u32) -> (BattleSession, Arc<Registries>) {
        let regs = il_cli::load_registries(&root().join("game")).expect("the game loads");
        let shot = Shot {
            name: "t".to_string(),
            source: Source::Scenario(root().join("tests/scenarios/ai_skirmish_300.json5")),
            tick,
            seed: None,
            ai: AiPlayers::All,
            request: json!({ "fit": "armies" }),
            camera: CameraRequest::Fit {
                fit: FitKind::Armies,
                side: None,
                regiment: None,
                margin_m: None,
                max_zoom: None,
                rotation: None,
            },
            observer: None,
            ui: false,
            overlays: Vec::new(),
            size: gfx::DEFAULT_SIZE,
            origin: Origin::Flags,
            campaign: None,
        };
        let (session, seed) = battle_at_tick(&shot, &regs, 1).expect("the battle steps");
        assert_eq!(session.world.tick(), Tick(tick));
        assert_eq!(seed, session.world.setup().unwrap().seed);
        (session, regs)
    }

    /// The count the checks compare with is the snapshot's at every tier,
    /// with and without fog, for cameras that hold all, some and none of
    /// the battle. No adapter is needed: this is the rule, not the pixels.
    #[test]
    fn the_worlds_count_is_what_the_snapshot_draws() {
        let (session, regs) = skirmish(500);
        let frame = BattleFrame::capture(&session.world, FrameDetail::default());
        let screen = Vec2::new(1280.0, 800.0);
        let selected = BTreeSet::new();
        let block_set = il_render::block_set_index(&regs);
        assert!(block_set.is_some(), "the flagship has a block sheet");
        let fit = place_camera(
            &CameraRequest::Fit {
                fit: FitKind::Armies,
                side: None,
                regiment: None,
                margin_m: None,
                max_zoom: None,
                rotation: None,
            },
            &frame,
            screen,
            &Origin::Flags,
        )
        .expect("the armies are there");
        let mut cases = 0;
        for observer in [None, Some(0), Some(1)] {
            for zoom in [2.0, 6.0, 12.0, 30.0, 96.0] {
                for rotation in [0, 1] {
                    for shift in [Vec2::ZERO, Vec2::new(40.0, -25.0), Vec2::new(900.0, 900.0)] {
                        let mut camera = fit;
                        camera.zoom = zoom;
                        camera.rotation = rotation;
                        camera.center += shift;
                        let world = world_counts(&frame, &camera, screen, observer);
                        let mut snap = RenderSnapshot::default();
                        build_snapshot(
                            &frame,
                            &SnapshotInput {
                                alpha: 1.0,
                                camera,
                                screen,
                                selected: &selected,
                                corpses: session.corpses(),
                                observer_side: observer,
                                detail_z1: DETAIL_Z1,
                                detail_z2: DETAIL_Z2,
                                block_set,
                            },
                            &mut snap,
                        );
                        let drawn = snap.counts.visible_soldiers - snap.counts.corpses;
                        let expected = if snap.tier == DetailTier::Aggregation {
                            world.in_view - world.in_view_in_formation
                        } else {
                            world.in_view
                        };
                        assert_eq!(
                            drawn, expected,
                            "observer {observer:?} zoom {zoom} rotation {rotation} shift {shift}"
                        );
                        assert_eq!(world.soldiers, snap.counts.soldiers);
                        if snap.tier == DetailTier::Aggregation && world.in_view_in_formation > 0 {
                            assert!(snap.counts.blocks > 0, "zoom {zoom} shift {shift}");
                        }
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 90);
        // The whole battle is in view when the camera frames the armies far
        // out, and nothing of it far off the map.
        let mut far = fit;
        far.zoom = Camera::MIN_ZOOM;
        let all = world_counts(&frame, &far, screen, None);
        assert_eq!(all.in_view, all.soldiers);
        assert!(all.soldiers > 200 && all.regiments > 1);
        far.center += Vec2::splat(50_000.0);
        assert_eq!(world_counts(&frame, &far, screen, None).in_view, 0);
    }

    #[test]
    fn a_fit_frames_what_it_names_or_says_what_is_missing() {
        let (session, _) = skirmish(1);
        let frame = BattleFrame::capture(&session.world, FrameDetail::default());
        let screen = Vec2::new(1280.0, 800.0);
        let fit = |fit, side, regiment| CameraRequest::Fit {
            fit,
            side,
            regiment,
            margin_m: Some(10.0),
            max_zoom: Some(40.0),
            rotation: Some(1),
        };
        let place = |request: &CameraRequest| place_camera(request, &frame, screen, &Origin::Flags);
        // The map: its centre, a quarter turn round.
        let map = place(&fit(FitKind::Map, None, None)).unwrap();
        let size = Vec2::new(
            frame.map().width.to_f32_render(),
            frame.map().height.to_f32_render(),
        );
        assert_eq!(map.center, size * 0.5);
        assert_eq!(map.rotation, 1);
        // One side's army sits on that side's regiments; one regiment on its
        // anchor, as close as the cap allows.
        let first = frame
            .regiments()
            .find(|r| r.side == 1)
            .expect("side 1 has a regiment");
        let army = place(&fit(FitKind::Army, Some(1), None)).unwrap();
        let armies = place(&fit(FitKind::Armies, None, None)).unwrap();
        assert_ne!(army.center, armies.center);
        let one = place(&fit(FitKind::Regiment, Some(1), Some(first.id.0))).unwrap();
        assert_eq!(
            one.center,
            Vec2::new(
                first.anchor_pos.x.to_f32_render(),
                first.anchor_pos.y.to_f32_render()
            )
        );
        assert_eq!(one.zoom, 40.0);
        // A placement is taken as written.
        let placed = place(&CameraRequest::Placed {
            center: Point { x: 5.0, y: 6.0 },
            zoom: 30.0,
            rotation: None,
        })
        .unwrap();
        assert_eq!(
            (placed.center, placed.zoom, placed.rotation),
            (Vec2::new(5.0, 6.0), 30.0, 0)
        );
        // What is not there.
        for request in [
            fit(FitKind::Army, Some(7), None),
            fit(FitKind::Regiment, Some(0), Some(first.id.0)),
            fit(FitKind::Regiment, Some(1), Some(9_999)),
        ] {
            let err = place(&request).expect_err("nothing to frame");
            let outcome = classify(&err, &[]);
            assert_eq!(outcome.diagnostics[0].code, "capture.bad_camera");
            assert_eq!(outcome.class, ExitClass::Stopped);
        }
    }

    #[test]
    fn a_tick_past_the_battles_end_is_out_of_reach() {
        let regs = il_cli::load_registries(&root().join("game")).expect("the game loads");
        let mut shot = Shot {
            name: "late".to_string(),
            source: Source::Scenario(root().join("tests/scenarios/ai_skirmish_300.json5")),
            tick: 4_000_000,
            seed: None,
            ai: AiPlayers::All,
            request: json!({ "fit": "map" }),
            camera: CameraRequest::Fit {
                fit: FitKind::Map,
                side: None,
                regiment: None,
                margin_m: None,
                max_zoom: None,
                rotation: None,
            },
            observer: None,
            ui: false,
            overlays: Vec::new(),
            size: gfx::DEFAULT_SIZE,
            origin: Origin::List(PathBuf::from("game/shots.json5")),
            campaign: None,
        };
        let err = battle_at_tick(&shot, &regs, 1)
            .err()
            .expect("the battle ends first");
        let outcome = classify(&err, &[]);
        assert_eq!(outcome.diagnostics[0].code, "capture.tick_out_of_reach");
        assert_eq!(
            outcome.class,
            ExitClass::GameFault,
            "a list's fault is the game's"
        );
        assert!(err.to_string().contains("the battle ended at tick"));
        // Tick 0 is the battle as it was set up.
        shot.tick = 0;
        let (session, _) = battle_at_tick(&shot, &regs, 1).expect("tick 0 needs no step");
        assert_eq!(session.world.tick(), Tick(0));
    }
}
