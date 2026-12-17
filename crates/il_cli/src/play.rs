//! `il_cli play` (T4-020; Agent Interface Spec §6, TDD §19, REQ-AGT-010):
//! one battle held in the process and played over JSON Lines, a request per
//! line in and a response per line out.
//!
//! [`Protocol`] is the state machine: a line in, a [`Response`] out, never a
//! panic and never an exit for anything a line contains. [`serve`] is the
//! loop around it: lines are read under a size cap, every response is
//! flushed as it is written, and the end of the input ends the session.
//!
//! The battle is an [`il_cli::session::SessionCore`](crate::session), so a
//! command given here is stamped and recorded exactly as the application
//! stamps a player's. There is no wall clock: the battle advances only when
//! a `step` request asks.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use il_core::{PlayerId, RegimentId, SoldierId};
use il_data::Registries;
use il_sim_battle::{
    BattleEvent, BattleFrame, BattlePhase, BattleView, BattleWorld, CommandKind, FrameStatics,
    NoopObserver, Scenario, ScriptedCommands, components::MoraleState,
};
use il_sim_campaign::{AutoResolveMode, WireCommand};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::autoresolve::AiPlayers;
use crate::codes;
use crate::observe::{Detail, View, frame_detail, observe, phase_name};
use crate::output::{classify, display_path, game_fault};
use crate::play_campaign::CampaignSession;
use crate::session::{Mark, SessionCore};

/// The protocol version every response carries as `v`.
pub const PROTOCOL_VERSION: u8 = 1;

/// The longest line read; a longer one is `play.bad_request`.
pub const LINE_CAP: usize = 1 << 20;

/// The most ticks one `step` may run, whatever it asks for.
pub const TICK_CAP: u32 = 200_000;

/// The bound of a `step { until }` that names none.
pub const DEFAULT_MAX_TICKS: u32 = 12_000;

/// The requests this build answers.
const REQUESTS: [&str; 11] = [
    "load", "step", "command", "observe", "snapshot", "restore", "result", "record", "end_turn",
    "resolve", "quit",
];

/// The most snapshots a session keeps by name: each holds a whole world.
pub const SNAPSHOT_CAP: usize = 16;

/// Every `BattleEvent` variant by name, for `step { until: { event } }`.
/// [`event_name`] is an exhaustive match, so a new variant does not compile
/// until it is named; a test holds this list to that function.
pub const EVENT_NAMES: [&str; 24] = [
    "CommandRejected",
    "PhaseChanged",
    "ControlTransferred",
    "PathNotFound",
    "Engaged",
    "Charge",
    "SoldierDied",
    "VolleyFired",
    "ProjectileLanded",
    "FireBlocked",
    "MoraleChanged",
    "Rallied",
    "Shattered",
    "SoldierFled",
    "GeneralDied",
    "AbilityUsed",
    "StatusExpired",
    "DeploymentConfirmed",
    "Surrendered",
    "Withdrawing",
    "SoldierWithdrew",
    "ReinforcementsArrived",
    "ReinforcementsDropped",
    "Ended",
];

/// The variant's name, as the event serialises its tag.
pub fn event_name(event: &BattleEvent) -> &'static str {
    use BattleEvent as E;
    match event {
        E::CommandRejected { .. } => "CommandRejected",
        E::PhaseChanged { .. } => "PhaseChanged",
        E::ControlTransferred { .. } => "ControlTransferred",
        E::PathNotFound { .. } => "PathNotFound",
        E::Engaged { .. } => "Engaged",
        E::Charge { .. } => "Charge",
        E::SoldierDied { .. } => "SoldierDied",
        E::VolleyFired { .. } => "VolleyFired",
        E::ProjectileLanded { .. } => "ProjectileLanded",
        E::FireBlocked { .. } => "FireBlocked",
        E::MoraleChanged { .. } => "MoraleChanged",
        E::Rallied { .. } => "Rallied",
        E::Shattered { .. } => "Shattered",
        E::SoldierFled { .. } => "SoldierFled",
        E::GeneralDied { .. } => "GeneralDied",
        E::AbilityUsed { .. } => "AbilityUsed",
        E::StatusExpired { .. } => "StatusExpired",
        E::DeploymentConfirmed { .. } => "DeploymentConfirmed",
        E::Surrendered { .. } => "Surrendered",
        E::Withdrawing { .. } => "Withdrawing",
        E::SoldierWithdrew { .. } => "SoldierWithdrew",
        E::ReinforcementsArrived { .. } => "ReinforcementsArrived",
        E::ReinforcementsDropped { .. } => "ReinforcementsDropped",
        E::Ended { .. } => "Ended",
    }
}

/// The regiment an event is about (not a charge's target or a blocker).
fn event_regiment(event: &BattleEvent) -> Option<RegimentId> {
    use BattleEvent as E;
    match event {
        E::PathNotFound { regiment }
        | E::Engaged { regiment }
        | E::Charge { regiment, .. }
        | E::SoldierDied { regiment, .. }
        | E::VolleyFired { regiment, .. }
        | E::FireBlocked { regiment, .. }
        | E::MoraleChanged { regiment, .. }
        | E::Rallied { regiment }
        | E::Shattered { regiment }
        | E::SoldierFled { regiment, .. }
        | E::AbilityUsed { regiment, .. }
        | E::StatusExpired { regiment, .. }
        | E::Withdrawing { regiment }
        | E::SoldierWithdrew { regiment, .. } => Some(*regiment),
        E::CommandRejected { .. }
        | E::PhaseChanged { .. }
        | E::ControlTransferred { .. }
        | E::ProjectileLanded { .. }
        | E::GeneralDied { .. }
        | E::DeploymentConfirmed { .. }
        | E::Surrendered { .. }
        | E::ReinforcementsArrived { .. }
        | E::ReinforcementsDropped { .. }
        | E::Ended { .. } => None,
    }
}

/// The side an event names outright.
fn event_side(event: &BattleEvent) -> Option<u8> {
    use BattleEvent as E;
    match event {
        E::GeneralDied { side, .. }
        | E::DeploymentConfirmed { side }
        | E::Surrendered { side }
        | E::ReinforcementsArrived { side }
        | E::ReinforcementsDropped { side, .. } => Some(*side),
        _ => None,
    }
}

/// The events that happen once per soldier: counted by default, listed only
/// with `events: "all"` (Agent Interface Spec §6.5).
fn per_soldier(event: &BattleEvent) -> bool {
    matches!(
        event,
        BattleEvent::SoldierDied { .. }
            | BattleEvent::SoldierFled { .. }
            | BattleEvent::SoldierWithdrew { .. }
            | BattleEvent::ProjectileLanded { .. }
    )
}

fn phase_of(name: &str) -> Option<BattlePhase> {
    [
        BattlePhase::Deployment,
        BattlePhase::Battle,
        BattlePhase::Pursuit,
        BattlePhase::Ended,
    ]
    .into_iter()
    .find(|p| phase_name(*p) == name)
}

/// Why a request was not carried out: the `error` of its response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlayError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl PlayError {
    /// An error of the protocol's own, with the code's standing hint.
    pub(crate) fn new(code: il_data::codes::Code, message: impl Into<String>) -> Self {
        Self {
            code: code.as_str().to_string(),
            message: message.into(),
            hint: codes::lookup(code.as_str()).map(|info| info.hint.to_string()),
        }
    }

    pub(crate) fn bad_field(message: impl Into<String>) -> Self {
        Self::new(codes::PLAY_BAD_FIELD, message)
    }

    /// The fault a `load` met, under the code `il_cli run` would exit with.
    pub(crate) fn of(err: &anyhow::Error, inputs: &[PathBuf]) -> Self {
        let outcome = classify(err, inputs);
        match outcome.diagnostics.into_iter().next() {
            Some(d) => Self {
                code: d.code,
                message: d.message,
                hint: d.hint,
            },
            None => Self::new(codes::FAILED, format!("{err:#}")),
        }
    }
}

/// One response line.
#[derive(Clone, Debug, Serialize)]
pub struct Response {
    pub v: u8,
    pub id: Value,
    pub ok: bool,
    pub request: Option<&'static str>,
    pub tick: Option<u32>,
    pub hash: Option<String>,
    pub phase: Option<&'static str>,
    /// A campaign session only (T5-028): the campaign's turn and the
    /// phase of that turn. A battle's responses do not have the two keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub campaign_phase: Option<&'static str>,
    pub fair: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<PlayError>,
    /// What the request adds to the header (Agent Interface Spec §6.2).
    #[serde(flatten)]
    pub body: Map<String, Value>,
}

/// A line as read: its text, or why it has none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Text(String),
    TooLong,
    NotUtf8,
}

/// Reads one line of at most `cap` bytes; `None` at the end of the input.
/// A longer line is read to its end and reported as [`Line::TooLong`], so
/// memory stays bounded whatever arrives.
pub fn read_line(input: &mut dyn BufRead, cap: usize) -> std::io::Result<Option<Line>> {
    let mut text: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut any = false;
    loop {
        let available = match input.fill_buf() {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if available.is_empty() {
            break;
        }
        any = true;
        let newline = available.iter().position(|b| *b == b'\n');
        let chunk = &available[..newline.unwrap_or(available.len())];
        if !too_long {
            if text.len() + chunk.len() > cap {
                too_long = true;
                text = Vec::new();
            } else {
                text.extend_from_slice(chunk);
            }
        }
        let used = newline.map_or(available.len(), |i| i + 1);
        input.consume(used);
        if newline.is_some() {
            break;
        }
    }
    if !any {
        return Ok(None);
    }
    if too_long {
        return Ok(Some(Line::TooLong));
    }
    if text.last() == Some(&b'\r') {
        text.pop();
    }
    Ok(Some(match String::from_utf8(text) {
        Ok(text) => Line::Text(text),
        Err(_) => Line::NotUtf8,
    }))
}

/// The fields of a request, taken one by one; what is left over at the end
/// is unknown and refused. Every message names its field.
pub(crate) struct Fields {
    map: Map<String, Value>,
}

impl Fields {
    /// Whether the request has this field, without taking it.
    fn has(&self, name: &str) -> bool {
        self.map.contains_key(name)
    }

    pub(crate) fn take(&mut self, name: &str) -> Option<Value> {
        self.map.remove(name)
    }

    pub(crate) fn need(&mut self, name: &str) -> Result<Value, PlayError> {
        self.take(name)
            .ok_or_else(|| PlayError::bad_field(format!("{name}: missing")))
    }

    /// A whole number in `min..=max`.
    pub(crate) fn uint(
        &mut self,
        name: &str,
        min: u64,
        max: u64,
    ) -> Result<Option<u64>, PlayError> {
        self.take(name)
            .map(|v| uint(name, &v, min, max))
            .transpose()
    }

    fn boolean(&mut self, name: &str) -> Result<Option<bool>, PlayError> {
        self.take(name)
            .map(|v| {
                v.as_bool().ok_or_else(|| {
                    PlayError::bad_field(format!("{name}: expected true or false, got {v}"))
                })
            })
            .transpose()
    }

    pub(crate) fn string(&mut self, name: &str) -> Result<Option<String>, PlayError> {
        self.take(name)
            .map(|v| match v {
                Value::String(s) if !s.is_empty() => Ok(s),
                other => Err(PlayError::bad_field(format!(
                    "{name}: expected a string, got {other}"
                ))),
            })
            .transpose()
    }

    /// One of `allowed`.
    fn word(
        &mut self,
        name: &str,
        allowed: &[&'static str],
    ) -> Result<Option<&'static str>, PlayError> {
        self.take(name)
            .map(|v| {
                v.as_str()
                    .and_then(|s| allowed.iter().find(|a| **a == s).copied())
                    .ok_or_else(|| {
                        PlayError::bad_field(format!(
                            "{name}: expected one of {}, got {v}",
                            allowed.join(", ")
                        ))
                    })
            })
            .transpose()
    }

    fn object(&mut self, name: &str) -> Result<Option<Map<String, Value>>, PlayError> {
        self.take(name)
            .map(|v| match v {
                Value::Object(map) => Ok(map),
                other => Err(PlayError::bad_field(format!(
                    "{name}: expected an object, got {other}"
                ))),
            })
            .transpose()
    }

    /// Refuses whatever was not taken.
    pub(crate) fn done(self, request: &str) -> Result<(), PlayError> {
        match self.map.keys().next() {
            None => Ok(()),
            Some(name) => Err(PlayError::bad_field(format!(
                "{name}: `{request}` has no such field"
            ))),
        }
    }
}

pub(crate) fn uint(name: &str, value: &Value, min: u64, max: u64) -> Result<u64, PlayError> {
    value
        .as_u64()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| {
            PlayError::bad_field(format!(
                "{name}: expected a whole number from {min} to {max}, got {value}"
            ))
        })
}

/// Whose knowledge filters what a `step` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Viewer {
    /// Everything, as the sim emitted it.
    Debug,
    /// What this player may know (Agent Interface Spec §6.5).
    Player(PlayerId),
    /// A session whose every player the engine holds: only what every
    /// player knows.
    Nobody,
}

/// What a viewer may know of the tick just stepped: the visibility is the
/// world's as that tick left it.
struct Fog<'w> {
    view: BattleView<'w>,
    viewer: Viewer,
    /// The sides the viewer's player owns.
    sides: Vec<u8>,
}

impl<'w> Fog<'w> {
    fn new(view: BattleView<'w>, viewer: Viewer) -> Self {
        let sides = match viewer {
            Viewer::Player(player) => view
                .sides()
                .iter()
                .enumerate()
                .filter(|(_, s)| s.player == player)
                .map(|(i, _)| i as u8)
                .collect(),
            Viewer::Debug | Viewer::Nobody => Vec::new(),
        };
        Self {
            view,
            viewer,
            sides,
        }
    }

    fn side_of(&self, regiment: RegimentId) -> Option<u8> {
        self.view.regiment(regiment).map(|row| row.side)
    }

    fn own(&self, regiment: RegimentId) -> bool {
        self.side_of(regiment)
            .is_some_and(|side| self.sides.contains(&side))
    }

    /// Own, or an enemy one of the viewer's sides sees.
    fn in_sight(&self, regiment: RegimentId) -> bool {
        self.own(regiment) || self.sides.iter().any(|s| self.view.visible(*s, regiment))
    }

    /// The event as the viewer may know it, or `None` when it may not.
    /// `fallen` maps the soldiers who died this tick to their regiments (a
    /// dead soldier is gone from the world by the time this is asked).
    fn known(
        &self,
        event: &BattleEvent,
        fallen: &BTreeMap<SoldierId, RegimentId>,
    ) -> Option<BattleEvent> {
        use BattleEvent as E;
        if self.viewer == Viewer::Debug {
            return Some(event.clone());
        }
        let known = match event {
            E::PhaseChanged { .. }
            | E::ControlTransferred { .. }
            | E::Surrendered { .. }
            | E::Ended { .. } => true,
            E::CommandRejected { player, .. } => self.viewer == Viewer::Player(*player),
            E::DeploymentConfirmed { side }
            | E::ReinforcementsArrived { side }
            | E::ReinforcementsDropped { side, .. }
            | E::GeneralDied { side, .. } => self.sides.contains(side),
            E::PathNotFound { regiment }
            | E::FireBlocked { regiment, .. }
            | E::AbilityUsed { regiment, .. }
            | E::StatusExpired { regiment, .. } => self.own(*regiment),
            E::Engaged { regiment }
            | E::Charge { regiment, .. }
            | E::VolleyFired { regiment, .. }
            | E::Rallied { regiment }
            | E::Shattered { regiment }
            | E::Withdrawing { regiment }
            | E::SoldierDied { regiment, .. }
            | E::SoldierFled { regiment, .. }
            | E::SoldierWithdrew { regiment, .. } => self.in_sight(*regiment),
            E::MoraleChanged { regiment, to, .. } => {
                self.own(*regiment) || (*to == MoraleState::Routing && self.in_sight(*regiment))
            }
            E::ProjectileLanded { hit, victim, .. } => {
                *hit && victim
                    .and_then(|id| {
                        fallen
                            .get(&id)
                            .copied()
                            .or_else(|| self.view.soldier(id).map(|row| row.regiment))
                    })
                    .is_some_and(|regiment| self.in_sight(regiment))
            }
        };
        if !known {
            return None;
        }
        // Who struck the blow is never a player's to know.
        Some(match event {
            E::SoldierDied {
                id, regiment, pos, ..
            } => E::SoldierDied {
                id: *id,
                regiment: *regiment,
                killer: None,
                pos: *pos,
            },
            other => other.clone(),
        })
    }
}

/// `{ "x": 1.0, "y": 2.0 }` anywhere in `value` becomes `[1.0, 2.0]`: the
/// protocol writes a position as a Command takes it.
fn positions_as_pairs(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.len() == 2
                && map.get("x").is_some_and(Value::is_number)
                && map.get("y").is_some_and(Value::is_number)
            {
                let x = map.remove("x").unwrap_or(Value::Null);
                let y = map.remove("y").unwrap_or(Value::Null);
                *value = Value::Array(vec![x, y]);
            } else {
                map.values_mut().for_each(positions_as_pairs);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(positions_as_pairs),
        _ => {}
    }
}

/// A value of the sim as the protocol prints it.
pub(crate) fn sim_json<T: Serialize>(value: &T) -> Value {
    let mut json = serde_json::to_value(value).unwrap_or(Value::Null);
    positions_as_pairs(&mut json);
    json
}

/// When a `step` stops.
enum Until {
    /// After this many ticks.
    Ticks,
    /// When the battle stands at this tick.
    Tick(u32),
    Phase(BattlePhase),
    Event {
        name: &'static str,
        regiment: Option<RegimentId>,
        side: Option<u8>,
    },
}

impl Until {
    /// The condition as the request wrote it; `None` for a count of ticks,
    /// which is a length and not a condition.
    fn asked(&self) -> Option<Value> {
        match self {
            Until::Ticks => None,
            Until::Tick(tick) => Some(json!({ "tick": tick })),
            Until::Phase(phase) => Some(json!({ "phase": sim_json(phase) })),
            Until::Event {
                name,
                regiment,
                side,
            } => {
                let mut asked = Map::new();
                asked.insert("event".to_string(), json!(name));
                if let Some(regiment) = regiment {
                    asked.insert("regiment".to_string(), json!(regiment.0));
                }
                if let Some(side) = side {
                    asked.insert("side".to_string(), json!(side));
                }
                Some(Value::Object(asked))
            }
        }
    }
}

/// Which events a `step` lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum EventDetail {
    /// Regiment- and battle-level events; per-soldier ones as counts.
    Default,
    All,
    /// The counts alone.
    None,
}

/// A loaded battle and who plays it.
struct Session {
    core: SessionCore,
    /// Every player of the setup with the sides it owns there, ascending.
    players: Vec<(PlayerId, Vec<u8>)>,
    /// The players the agent gives orders for.
    agent: Vec<PlayerId>,
    /// True until a debug view, debug events or a restore is used.
    fair: bool,
    /// What a frame of this battle shares with every other: the map, the
    /// nav grid, the setup.
    statics: Arc<FrameStatics>,
    /// The frame an `observe` is read from, refilled at each one.
    frame: BattleFrame,
    /// The snapshots taken in this session, by name.
    marks: BTreeMap<String, Mark>,
}

impl Session {
    /// A player the agent holds, or why `player` is not one.
    fn seat(&self, player: u64) -> Result<PlayerId, PlayError> {
        let id = PlayerId(player as u8);
        // Player 255 is the engine AI in every battle, with a side or not.
        if id != PlayerId::ENGINE_AI && !self.players.iter().any(|(p, _)| *p == id) {
            let known: Vec<String> = self.players.iter().map(|(p, _)| p.0.to_string()).collect();
            return Err(PlayError::new(
                codes::PLAY_UNKNOWN_PLAYER,
                format!(
                    "no side of the setup belongs to player {player} (its players: {})",
                    known.join(", ")
                ),
            ));
        }
        if !self.agent.contains(&id) {
            return Err(PlayError::new(
                codes::PLAY_NOT_YOUR_PLAYER,
                format!("player {player} is held by the engine AI"),
            ));
        }
        Ok(id)
    }

    /// `as`: a player the agent holds, or `"debug"`.
    fn viewer(&self, value: &Value) -> Result<Viewer, PlayError> {
        if value.as_str() == Some("debug") {
            return Ok(Viewer::Debug);
        }
        if value.is_string() {
            return Err(PlayError::bad_field(format!(
                "as: expected a player or \"debug\", got {value}"
            )));
        }
        let player = uint("as", value, 0, 255)?;
        self.seat(player).map(Viewer::Player)
    }
}

/// The protocol's state: the content, and the session once one is loaded.
pub struct Protocol {
    regs: Arc<Registries>,
    /// The battle loaded, if the session is a battle's.
    session: Option<Session>,
    /// The campaign loaded, if the session is a campaign's (T5-028). At
    /// most one of the two is there: a `load` of either replaces both.
    campaign: Option<CampaignSession>,
    /// The battle of the campaign that is being fought in `session`
    /// (`resolve` with the mode `Play`, T5-025): there with both.
    nested: Option<Nested>,
    quit: bool,
}

/// A campaign's battle opened as a battle session.
#[derive(Clone, Copy)]
struct Nested {
    battle: u32,
    /// The faction of the agent's that answers it.
    faction: il_core::FactionId,
}

impl Protocol {
    pub fn new(regs: Arc<Registries>) -> Self {
        Self {
            regs,
            session: None,
            campaign: None,
            nested: None,
            quit: false,
        }
    }

    /// Whether a `quit` was answered.
    pub fn finished(&self) -> bool {
        self.quit
    }

    /// Answers one line. Whatever the line holds, this returns a response
    /// and leaves the session usable.
    pub fn handle(&mut self, line: &Line) -> Response {
        let mut id = Value::Null;
        let mut name = None;
        let result = self.carry_out(line, &mut id, &mut name);
        // A battle of a campaign is open only while both are held.
        if self.session.is_none() || self.campaign.is_none() {
            self.nested = None;
        }
        let (tick, hash, phase, fair) = match &self.session {
            Some(s) => (
                Some(s.core.world.tick().0),
                Some(s.core.world.hash().to_string()),
                Some(phase_name(s.core.world.phase())),
                s.fair,
            ),
            None => (None, None, None, true),
        };
        // A campaign has a turn where a battle has a tick. While a battle
        // of the campaign is fought the response carries both, with the
        // battle's hash.
        let (turn, campaign_phase, hash, fair) = match &self.campaign {
            Some(c) => {
                let (turn, campaign_hash, phase) = c.header();
                match &self.session {
                    Some(_) => (Some(turn), Some(phase), hash, fair && c.fair),
                    None => (Some(turn), Some(phase), Some(campaign_hash), c.fair),
                }
            }
            None => (None, None, hash, fair),
        };
        let (ok, error, body) = match result {
            Ok(body) => (true, None, body),
            Err(error) => (false, Some(error), Map::new()),
        };
        Response {
            v: PROTOCOL_VERSION,
            id,
            ok,
            request: name,
            tick,
            hash,
            phase,
            turn,
            campaign_phase,
            fair,
            error,
            body,
        }
    }

    fn carry_out(
        &mut self,
        line: &Line,
        id: &mut Value,
        name: &mut Option<&'static str>,
    ) -> Result<Map<String, Value>, PlayError> {
        let bad = |message: String| PlayError::new(codes::PLAY_BAD_REQUEST, message);
        let text = match line {
            Line::Text(text) => text,
            Line::TooLong => {
                return Err(bad(format!("the line is longer than {LINE_CAP} bytes")));
            }
            Line::NotUtf8 => return Err(bad("the line is not UTF-8 text".to_string())),
        };
        let value: Value =
            serde_json::from_str(text).map_err(|e| bad(format!("the line is not JSON: {e}")))?;
        let Value::Object(map) = value else {
            return Err(bad(
                "the line is JSON but not an object with a `request`".to_string()
            ));
        };
        let mut fields = Fields { map };
        if let Some(given) = fields.take("id") {
            let fits = given.is_null() || given.is_string() || given.is_i64() || given.is_u64();
            if !fits {
                return Err(PlayError::bad_field(format!(
                    "id: expected a string, a whole number or null, got {given}"
                )));
            }
            *id = given;
        }
        let asked = fields.take("request");
        let known = asked
            .as_ref()
            .and_then(Value::as_str)
            .and_then(|s| REQUESTS.iter().find(|r| **r == s).copied());
        let Some(request) = known else {
            let what = match &asked {
                None => "the line has no `request`".to_string(),
                Some(other) => format!("unknown request {other}"),
            };
            return Err(PlayError::new(codes::PLAY_UNKNOWN_REQUEST, what));
        };
        *name = Some(request);
        // A campaign session answers the requests it shares with a battle
        // in its own way, has `end_turn` for `step`, and no `result`.
        if request == "load" && fields.has("campaign") {
            let (session, body) = CampaignSession::load(&self.regs, fields)?;
            self.session = None;
            self.campaign = Some(session);
            return Ok(body);
        }
        if matches!(request, "end_turn" | "resolve") {
            if self.nested.is_some() {
                return Err(PlayError::new(
                    codes::PLAY_BATTLE_OPEN,
                    format!(
                        "`{request}` waits for the battle that is being fought: step it to its end and send `result`"
                    ),
                ));
            }
            return match (&mut self.campaign, &self.session) {
                (Some(_), _) if request == "resolve" => self.resolve(fields),
                (Some(campaign), _) => campaign.end_turn(fields),
                (None, Some(_)) => Err(PlayError::new(
                    codes::PLAY_NOT_A_CAMPAIGN,
                    format!(
                        "`{request}` is a campaign's request, and this session holds a battle: `step` advances it"
                    ),
                )),
                (None, None) => Err(PlayError::new(
                    codes::PLAY_NO_SESSION,
                    format!("`{request}` needs a campaign: no `load` has succeeded yet"),
                )),
            };
        }
        if self.nested.is_some() {
            // The battle the campaign opened answers a battle's requests;
            // its result goes back to the campaign. A `load`, a `restore`
            // of a file and `quit` are the campaign session's own.
            let by_name = request == "restore" && !fields.has("path");
            match request {
                "step" => return self.step(fields),
                "command" => return self.command(fields),
                "observe" => return self.observe(fields),
                // With a `path` the file is the campaign's save with this
                // battle inside it (T5-040); the name marks the battle.
                "snapshot" if fields.has("path") => return self.nested_snapshot(fields),
                "snapshot" => return self.snapshot(fields),
                "record" => return self.record(fields),
                "result" => return self.nested_result(fields),
                "restore" if by_name => return self.restore(fields),
                _ => {}
            }
        }
        if self.campaign.is_some() {
            let restores_a_file = request == "restore" && fields.has("path");
            if matches!(request, "step" | "result") {
                return Err(PlayError::new(
                    codes::PLAY_NOT_A_BATTLE,
                    format!(
                        "`{request}` is a battle's request, and this session holds a campaign: `end_turn` advances it"
                    ),
                ));
            }
            if let Some(campaign) = self.campaign.as_mut().filter(|_| !restores_a_file) {
                return match request {
                    "command" => campaign.command(fields),
                    "observe" => campaign.observe(fields),
                    "snapshot" => campaign.snapshot(fields),
                    "record" => campaign.record(fields),
                    "restore" => {
                        let mut fields = fields;
                        let name = snapshot_name(&fields.need("name")?)?;
                        fields.done("restore")?;
                        campaign.restore_named(&name)
                    }
                    "load" => {
                        // A battle's load: it replaces the campaign only
                        // once it has succeeded.
                        let body = self.load(fields)?;
                        self.campaign = None;
                        Ok(body)
                    }
                    _ => {
                        fields.done(request)?;
                        self.quit = true;
                        Ok(Map::new())
                    }
                };
            }
        }
        if request == "restore"
            && let Some(Value::String(path)) = fields.map.get("path")
            && !fields.has("name")
            && crate::play_campaign::is_campaign_file(Path::new(path))
        {
            let path = PathBuf::from(path);
            let mut fields = fields;
            fields.take("path");
            let threads = fields.uint("threads", 1, 64)?;
            fields.done("restore")?;
            let (session, mut body, battle) = CampaignSession::restore_file(&self.regs, &path)?;
            // The battle the save was written in goes on where it stood,
            // on the campaign's registries (which hold the placeholder
            // unit when the save needs it).
            let opened = match battle {
                Some(battle) => {
                    let id = session
                        .world
                        .pending()
                        .map(|p| p.id.0)
                        .expect("a save's battle has its campaign battle waiting");
                    let regs = session.world.regs().clone();
                    let threads = threads.map_or(1, |t| t as usize);
                    let core = SessionCore::from_save(battle.save, regs, threads).map_err(|e| {
                        PlayError::of(&anyhow::Error::new(e), std::slice::from_ref(&path))
                    })?;
                    Some((id, battle.faction, core))
                }
                None => None,
            };
            self.session = None;
            self.nested = None;
            self.campaign = Some(session);
            if let Some((id, faction, core)) = opened {
                let tick = core.world.tick().0;
                body.insert("battle".to_string(), json!(id));
                body.insert("players".to_string(), self.open(core, false));
                body.insert("snapshot_tick".to_string(), json!(tick));
                self.nested = Some(Nested {
                    battle: id,
                    faction,
                });
            }
            return Ok(body);
        }
        match request {
            "load" => self.load(fields),
            "step" => self.step(fields),
            "command" => self.command(fields),
            "observe" => self.observe(fields),
            "snapshot" => self.snapshot(fields),
            "restore" => {
                let body = self.restore(fields)?;
                // A battle save restored while a campaign was held.
                if self.session.is_some() {
                    self.campaign = None;
                }
                Ok(body)
            }
            "record" => self.record(fields),
            "result" => self.result(fields),
            _ => {
                fields.done(request)?;
                self.quit = true;
                Ok(Map::new())
            }
        }
    }

    /// `resolve { mode, faction? }`: the answer to the battle a campaign's
    /// turn waits for (T5-025, Agent Interface Spec §6.9). `Statistical`
    /// takes the formula's result and `Simulated` that of the battle
    /// stepped here with the engine on both sides; `Play` opens the battle
    /// in this session, to be fought with a battle's requests.
    fn resolve(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        const MODES: [&str; 3] = ["Statistical", "Simulated", "Play"];
        let faction = f.take("faction");
        let mode = f.word("mode", &MODES)?.ok_or_else(|| {
            PlayError::bad_field("mode: `resolve` needs one of Statistical, Simulated, Play")
        })?;
        f.done("resolve")?;
        let campaign = self.campaign.as_mut().expect("the caller holds a campaign");
        // The campaign's registries: the loaded content, with the
        // placeholder unit when the campaign came from a save that needs
        // it (T5-040).
        let regs = campaign.world.regs().clone();
        let (pending, faction) = campaign.battle_to_answer(faction.as_ref())?;
        let setup = campaign.world.battle_setup(&pending);
        let battle = pending.id.0;
        let failed = |e: anyhow::Error| PlayError::of(&e, &[]);
        if mode == "Play" {
            // The sides no person leads are the engine's from tick 1.
            let played = campaign.world.battle_players(&pending);
            let engine: Vec<PlayerId> = setup
                .sides
                .iter()
                .zip(played)
                .filter(|(_, played)| !played)
                .map(|(side, _)| side.player)
                .collect();
            let world = BattleWorld::new(&setup, regs).map_err(|e| failed(e.into()))?;
            let warnings: Vec<String> = world
                .setup_warnings()
                .iter()
                .map(ToString::to_string)
                .collect();
            let core = SessionCore::new(world, ScriptedCommands::default(), engine)
                .with_stem(format!("battle_{battle}"));
            let mut body = Map::new();
            body.insert("battle".to_string(), json!(battle));
            body.insert("players".to_string(), self.open(core, true));
            body.insert("warnings".to_string(), json!(warnings));
            self.nested = Some(Nested { battle, faction });
            return Ok(body);
        }
        let (result, wire) = if mode == "Simulated" {
            let result = crate::autoresolve::simulate(&setup, regs).map_err(failed)?;
            let wire = WireCommand::ApplyBattleResult {
                battle,
                result: Box::new(result.clone()),
            };
            (Some(result), wire)
        } else {
            let world = &campaign.world;
            let (turn, index) = (pending.id.turn(), pending.id.index());
            let result = il_sim_campaign::statistical(&setup, &regs, world.seed(), turn, index);
            let mode = AutoResolveMode::Statistical;
            (result, WireCommand::AutoResolve { battle, mode })
        };
        let mut body = campaign.answer(faction, wire)?;
        body.insert(
            "result".to_string(),
            serde_json::to_value(result).unwrap_or(Value::Null),
        );
        Ok(body)
    }

    /// `snapshot { name, path }` inside a battle of a campaign: the named
    /// mark is the battle's, as without a path, and the file is the
    /// campaign's save with the battle in it (T5-040), which `restore {
    /// path }` opens again at this tick.
    fn nested_snapshot(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let path = f.string("path")?.map(PathBuf::from);
        let battle = match (&path, self.nested, &self.session) {
            (Some(_), Some(nested), Some(session)) => {
                let local = session.agent.first().copied().unwrap_or(PlayerId(0));
                let save = session.core.file_save(local).ok_or_else(|| {
                    PlayError::new(codes::FAILED, "a battle without a setup cannot be saved")
                })?;
                Some(il_save::CampaignBattle {
                    save,
                    faction: nested.faction,
                })
            }
            _ => None,
        };
        // The name is checked and the mark taken before the file is
        // written, so a refused name writes nothing.
        let mut body = self.snapshot(f)?;
        if let (Some(path), Some(battle), Some(campaign)) = (path, battle, &self.campaign) {
            campaign.write_save(&path, Some(battle))?;
            body.insert("written".to_string(), json!([display_path(&path)]));
            body.insert("snapshot_turn".to_string(), json!(campaign.world.turn().0));
        }
        Ok(body)
    }

    /// `result` of a battle of a campaign: once the battle has ended its
    /// result is applied as `ApplyBattleResult` applies it, the battle is
    /// closed and the session is the campaign's again.
    fn nested_result(&mut self, f: Fields) -> Result<Map<String, Value>, PlayError> {
        let mut body = self.result(f)?;
        let (Some(nested), Some(session), Some(campaign)) =
            (self.nested, &self.session, &mut self.campaign)
        else {
            return Ok(body);
        };
        let wire = WireCommand::ApplyBattleResult {
            battle: nested.battle,
            result: Box::new(session.core.world.result()),
        };
        body.extend(campaign.answer(nested.faction, wire)?);
        // What was seen of the battle by a debug view was seen of the
        // campaign.
        campaign.fair &= session.fair;
        self.session = None;
        self.nested = None;
        Ok(body)
    }

    fn session(&mut self, request: &str) -> Result<&mut Session, PlayError> {
        self.session.as_mut().ok_or_else(|| {
            PlayError::new(
                codes::PLAY_NO_SESSION,
                format!("`{request}` needs a battle: no `load` has succeeded yet"),
            )
        })
    }

    fn load(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let path = f.string("scenario")?;
        let inline = f.object("setup")?;
        let seed = f.uint("seed", 0, u64::MAX)?;
        let threads = f.uint("threads", 1, 64)?.unwrap_or(1) as usize;
        let ai = f.take("ai");
        let script = f.boolean("script")?.unwrap_or(false);
        f.done("load")?;

        let (scenario, stem, inputs): (Scenario, String, Vec<PathBuf>) = match (path, inline) {
            (Some(path), None) => {
                let file = PathBuf::from(&path);
                let scenario = crate::load_scenario(&file)
                    .map_err(|e| PlayError::of(&e, std::slice::from_ref(&file)))?;
                let stem = file
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (scenario, stem, vec![file])
            }
            (None, Some(setup)) => {
                let scenario = serde_json::from_value(Value::Object(setup)).map_err(|e| {
                    PlayError::of(
                        &game_fault(il_data::codes::INVALID_VALUE, format!("setup: {e}")),
                        &[],
                    )
                })?;
                (scenario, "play".to_string(), Vec::new())
            }
            _ => {
                return Err(PlayError::bad_field(
                    "load takes exactly one of `scenario` (a path) and `setup` (inline)",
                ));
            }
        };

        let mut players: BTreeMap<PlayerId, Vec<u8>> = BTreeMap::new();
        for (side, s) in scenario.setup.sides.iter().enumerate() {
            players.entry(s.player).or_default().push(side as u8);
        }
        let ai = match ai {
            None => AiPlayers::None,
            Some(Value::String(word)) if word == "none" => AiPlayers::None,
            Some(Value::String(word)) if word == "all" => AiPlayers::All,
            Some(Value::Array(list)) => {
                let mut taken = Vec::new();
                for item in &list {
                    let player = PlayerId(uint("ai", item, 0, 254)? as u8);
                    if !players.contains_key(&player) {
                        return Err(PlayError::new(
                            codes::PLAY_UNKNOWN_PLAYER,
                            format!("ai: no side of the setup belongs to player {}", player.0),
                        ));
                    }
                    taken.push(player);
                }
                AiPlayers::Players(taken)
            }
            Some(other) => {
                return Err(PlayError::bad_field(format!(
                    "ai: expected \"none\", \"all\" or a list of players, got {other}"
                )));
            }
        };

        let core =
            SessionCore::from_scenario(&scenario, self.regs.clone(), threads, &ai, seed, script)
                .map_err(|e| PlayError::of(&e, &inputs))?
                .with_stem(stem);
        let warnings: Vec<String> = core
            .world
            .setup_warnings()
            .iter()
            .map(ToString::to_string)
            .collect();
        let mut body = Map::new();
        body.insert("players".to_string(), self.open(core, true));
        body.insert("warnings".to_string(), json!(warnings));
        Ok(body)
    }

    /// Makes `core` the session's battle and returns its `players` rows.
    /// Commands the agent gives are numbered after the script's, and the
    /// snapshots of the battle it replaces go with it.
    fn open(&mut self, mut core: SessionCore, fair: bool) -> Value {
        core.number_after_script();
        let (players, agent) = seats(&core);
        let rows: Vec<Value> = players
            .iter()
            .map(|(player, sides)| {
                json!({
                    "player": player.0,
                    "sides": sides,
                    "controller": if agent.contains(player) { "agent" } else { "engine" },
                })
            })
            .collect();
        let statics = Arc::new(FrameStatics::of(&core.world));
        // The battle's own registries: a campaign from a save may fight
        // with the placeholder unit appended to them (T5-040).
        let regs = core.world.view().regs().clone();
        let frame = BattleFrame::new(regs, statics.clone());
        self.session = Some(Session {
            core,
            players,
            agent,
            fair,
            statics,
            frame,
            marks: BTreeMap::new(),
        });
        Value::Array(rows)
    }

    fn step(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let session = self.session("step")?;
        let ticks = f.uint("ticks", 1, u64::from(TICK_CAP))?;
        let until = f.object("until")?;
        let max_ticks = f.uint("max_ticks", 1, u64::from(TICK_CAP))?;
        let detail = match f.word("events", &["default", "all", "none"])? {
            Some("all") => EventDetail::All,
            Some("none") => EventDetail::None,
            _ => EventDetail::Default,
        };
        let viewer = match f.take("as") {
            Some(value) => session.viewer(&value)?,
            None => session
                .agent
                .first()
                .map_or(Viewer::Nobody, |p| Viewer::Player(*p)),
        };
        f.done("step")?;

        let (until, bound) = match (ticks, until) {
            (Some(n), None) => (
                Until::Ticks,
                (n as u32).min(max_ticks.map_or(TICK_CAP, |m| m as u32)),
            ),
            (None, Some(map)) => (
                parse_until(map)?,
                max_ticks.map_or(DEFAULT_MAX_TICKS, |m| m as u32),
            ),
            _ => {
                return Err(PlayError::bad_field(
                    "step takes exactly one of `ticks` and `until`",
                ));
            }
        };
        if viewer == Viewer::Debug {
            session.fair = false;
        }

        let fed_before = session.core.command_log().len();
        let mut stepped = 0u32;
        let mut events: Vec<Value> = Vec::new();
        let mut rejected: Vec<Value> = Vec::new();
        let mut losses: BTreeMap<RegimentId, [u32; 3]> = BTreeMap::new();
        let mut projectiles_hit = 0u32;
        let stopped = loop {
            // The condition asked for comes first: a step until the phase
            // Ended that reaches it stopped for the phase.
            match &until {
                Until::Tick(tick) if session.core.world.tick().0 >= *tick => break "tick",
                Until::Phase(phase) if session.core.world.phase() == *phase => break "phase",
                _ => {}
            }
            if session.core.ended() {
                break "ended";
            }
            if stepped >= bound {
                break if matches!(until, Until::Ticks) {
                    "ticks"
                } else {
                    "max_ticks"
                };
            }
            let out = session.core.step(&mut NoopObserver);
            stepped += 1;
            let tick = session.core.world.tick().0;
            for (command, reason) in &out.rejected {
                if session.agent.contains(&command.player) {
                    rejected.push(json!({
                        "tick": command.tick.0,
                        "player": command.player.0,
                        "seq": command.seq,
                        "code": reason.code().as_str(),
                        "reason": sim_json(reason),
                    }));
                }
            }
            let fallen: BTreeMap<SoldierId, RegimentId> = out
                .events
                .iter()
                .filter_map(|e| match e {
                    BattleEvent::SoldierDied { id, regiment, .. } => Some((*id, *regiment)),
                    _ => None,
                })
                .collect();
            let fog = Fog::new(session.core.world.view(), viewer);
            let mut came = false;
            for event in &out.events {
                let Some(known) = fog.known(event, &fallen) else {
                    continue;
                };
                if let Until::Event {
                    name,
                    regiment,
                    side,
                } = &until
                {
                    let of = event_regiment(&known);
                    came |= event_name(&known) == *name
                        && regiment.is_none_or(|r| of == Some(r))
                        && side.is_none_or(|s| {
                            event_side(&known) == Some(s)
                                || of.and_then(|r| fog.side_of(r)) == Some(s)
                        });
                }
                match &known {
                    BattleEvent::SoldierDied { regiment, .. } => {
                        losses.entry(*regiment).or_default()[0] += 1;
                    }
                    BattleEvent::SoldierFled { regiment, .. } => {
                        losses.entry(*regiment).or_default()[1] += 1;
                    }
                    BattleEvent::SoldierWithdrew { regiment, .. } => {
                        losses.entry(*regiment).or_default()[2] += 1;
                    }
                    BattleEvent::ProjectileLanded { hit: true, .. } => projectiles_hit += 1,
                    _ => {}
                }
                let listed = match detail {
                    EventDetail::All => true,
                    EventDetail::Default => !per_soldier(&known),
                    EventDetail::None => false,
                };
                if listed {
                    events.push(json!({ "tick": tick, "event": sim_json(&known) }));
                }
            }
            if came {
                break "event";
            }
        };

        let counts: Vec<Value> = losses
            .iter()
            .map(|(regiment, [died, fled, withdrew])| {
                json!({ "regiment": regiment.0, "died": died, "fled": fled, "withdrew": withdrew })
            })
            .collect();
        let mut body = Map::new();
        body.insert("stepped".to_string(), json!(stepped));
        body.insert("stopped".to_string(), json!(stopped));
        // A step that stopped before what it waited for says so by name:
        // `max_ticks` and `ended` alone read like a result (T5-089).
        if matches!(stopped, "max_ticks" | "ended")
            && let Some(asked) = until.asked()
        {
            body.insert("unmet".to_string(), asked);
        }
        body.insert("events".to_string(), Value::Array(events));
        body.insert(
            "counts".to_string(),
            json!({ "regiments": counts, "projectiles_hit": projectiles_hit }),
        );
        body.insert(
            "fed".to_string(),
            json!(session.core.command_log().len() - fed_before),
        );
        body.insert("rejected".to_string(), Value::Array(rejected));
        Ok(body)
    }

    fn command(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let session = self.session("command")?;
        let player = uint("player", &f.need("player")?, 0, 255)?;
        let kind = f.need("kind")?;
        f.done("command")?;
        let kind: CommandKind = serde_json::from_value(kind)
            .map_err(|e| PlayError::bad_field(format!("kind: not a Command ({e})")))?;
        let player = session.seat(player)?;
        if session.core.ended() {
            return Err(PlayError::new(
                codes::PLAY_BATTLE_ENDED,
                format!(
                    "the battle ended at tick {}; a command has no tick to run in",
                    session.core.world.tick().0
                ),
            ));
        }
        let command = session.core.queue(player, kind);
        let mut body = Map::new();
        body.insert(
            "queued".to_string(),
            json!({ "tick": command.tick.0, "seq": command.seq }),
        );
        Ok(body)
    }

    fn observe(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let session = self.session("observe")?;
        let who = f.need("as")?;
        let detail = f
            .word("detail", &Detail::NAMES)?
            .and_then(Detail::parse)
            .unwrap_or(Detail::Regiments);
        let max_soldiers = f.uint("max_soldiers", 1, 32_768)?.unwrap_or(2_000) as u32;
        f.done("observe")?;
        let view = match session.viewer(&who)? {
            Viewer::Player(player) => View::Fair(player),
            Viewer::Debug | Viewer::Nobody => View::Debug,
        };
        if view == View::Debug {
            session.fair = false;
        }
        // The frame holds what the view may be shown and no more: paths and
        // plans are captured for a debug view only.
        session.frame.capture_into(
            &session.core.world.view(),
            &session.statics,
            frame_detail(view),
        );
        let observation = observe(
            &session.frame,
            session.core.world.hash(),
            view,
            detail,
            max_soldiers,
        );
        let mut body = Map::new();
        body.insert("observation".to_string(), observation);
        Ok(body)
    }

    fn snapshot(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let regs = self.regs.clone();
        let session = self.session("snapshot")?;
        let name = snapshot_name(&f.need("name")?)?;
        let path = f.string("path")?.map(PathBuf::from);
        f.done("snapshot")?;
        if !session.marks.contains_key(&name) && session.marks.len() >= SNAPSHOT_CAP {
            return Err(PlayError::bad_field(format!(
                "name: a session keeps at most {SNAPSHOT_CAP} snapshots; take this one under a name already used"
            )));
        }
        let mut body = Map::new();
        if let Some(path) = path {
            // The seat the application gives the save: the agent's first
            // player, or the first seat when the engine plays them all.
            let local = session.agent.first().copied().unwrap_or(PlayerId(0));
            let save = session.core.file_save(local).ok_or_else(|| {
                PlayError::new(codes::FAILED, "a battle without a setup cannot be saved")
            })?;
            make_parent(&path)
                .and_then(|()| crate::session::write_save(&path, &regs, &save))
                .map_err(|e| PlayError::of(&e, std::slice::from_ref(&path)))?;
            body.insert("written".to_string(), json!([display_path(&path)]));
        }
        let mark = session.core.mark();
        body.insert("snapshot_tick".to_string(), json!(mark.tick().0));
        session.marks.insert(name, mark);
        Ok(body)
    }

    fn restore(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let name = f.take("name").map(|v| snapshot_name(&v)).transpose()?;
        let path = f.string("path")?.map(PathBuf::from);
        let threads = f.uint("threads", 1, 64)?;
        f.done("restore")?;
        let mut body = Map::new();
        match (name, path) {
            (Some(_), None) if threads.is_some() => {
                return Err(PlayError::bad_field(
                    "threads: a snapshot taken by name keeps the session's threads; `threads` goes with `path`",
                ));
            }
            (Some(name), None) => {
                let session = self.session("restore")?;
                let mark = session.marks.get(&name).ok_or_else(|| {
                    PlayError::new(
                        codes::PLAY_UNKNOWN_SNAPSHOT,
                        format!("this session took no snapshot named \"{name}\""),
                    )
                })?;
                session.core.rewind(mark).map_err(|e| {
                    PlayError::new(codes::FAILED, format!("restoring \"{name}\": {e}"))
                })?;
            }
            (None, Some(path)) => {
                // A save is a whole battle: the world, the recording so
                // far and what was still to be fed. It needs no `load`
                // before it, and replaces the battle of one there was.
                let threads = match (threads, &self.session) {
                    (Some(asked), _) => asked as usize,
                    (None, Some(session)) => session.core.world.threads(),
                    (None, None) => 1,
                };
                let inputs = std::slice::from_ref(&path);
                let save = crate::session::read_save(&path, &self.regs)
                    .map_err(|e| PlayError::of(&e, inputs))?;
                let core = SessionCore::from_save(save, self.regs.clone(), threads)
                    .map_err(|e| PlayError::of(&anyhow::Error::new(e), inputs))?;
                body.insert("players".to_string(), self.open(core, false));
            }
            _ => {
                return Err(PlayError::bad_field(
                    "restore takes exactly one of `name` (a snapshot of this session) and `path` (a save file)",
                ));
            }
        }
        let session = self.session("restore")?;
        session.fair = false;
        body.insert(
            "snapshot_tick".to_string(),
            json!(session.core.world.tick().0),
        );
        Ok(body)
    }

    fn record(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let regs = self.regs.clone();
        let session = self.session("record")?;
        let replay = f.string("replay")?.map(PathBuf::from);
        let scenario = f.string("scenario")?.map(PathBuf::from);
        f.done("record")?;
        if replay.is_none() && scenario.is_none() {
            return Err(PlayError::bad_field(
                "record takes `replay`, `scenario` or both (the files to write)",
            ));
        }
        let no_setup =
            || PlayError::new(codes::FAILED, "a battle without a setup cannot be recorded");
        let core = &session.core;
        let (tick, hash) = (core.world.tick().0, core.world.hash());
        let mut written = Vec::new();
        if let Some(path) = replay {
            let recording = core.replay().ok_or_else(no_setup)?;
            // The mark the session had when it was written rides in the
            // header's summary: no replay format version changes for it.
            let summary = format!(
                "{}; il_cli play, fair: {}",
                crate::session::summary(core.stem(), &recording.setup),
                session.fair
            );
            make_parent(&path)
                .and_then(|()| crate::session::write_replay_file(&path, &regs, &recording, summary))
                .map_err(|e| PlayError::of(&e, std::slice::from_ref(&path)))?;
            written.push(display_path(&path));
        }
        if let Some(path) = scenario {
            let played = core.scenario().ok_or_else(no_setup)?;
            let note = format!(
                "il_cli play: {}, fair: {}, {tick} ticks, final hash {hash}",
                core.stem(),
                session.fair
            );
            make_parent(&path)
                .and_then(|()| crate::session::write_scenario_file(&path, &played, &note))
                .map_err(|e| PlayError::of(&e, std::slice::from_ref(&path)))?;
            written.push(display_path(&path));
        }
        let mut body = Map::new();
        body.insert("written".to_string(), json!(written));
        Ok(body)
    }

    fn result(&mut self, f: Fields) -> Result<Map<String, Value>, PlayError> {
        let session = self.session("result")?;
        f.done("result")?;
        if !session.core.ended() {
            return Err(PlayError::new(
                codes::PLAY_NO_RESULT,
                format!(
                    "the battle has not ended (phase {} at tick {})",
                    phase_name(session.core.world.phase()),
                    session.core.world.tick().0
                ),
            ));
        }
        let mut body = Map::new();
        body.insert(
            "result".to_string(),
            serde_json::to_value(session.core.world.result()).unwrap_or(Value::Null),
        );
        Ok(body)
    }
}

/// A snapshot's name: lower-case letters, digits and underscores, at most
/// 64 of them.
pub(crate) fn snapshot_name(value: &Value) -> Result<String, PlayError> {
    value
        .as_str()
        .filter(|s| {
            (1..=64).contains(&s.len())
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
        .map(str::to_string)
        .ok_or_else(|| {
            PlayError::bad_field(format!(
                "name: expected 1 to 64 lower-case letters, digits or underscores, got {value}"
            ))
        })
}

/// The folder a file is written into, made if it is not there.
pub(crate) fn make_parent(path: &Path) -> anyhow::Result<()> {
    use anyhow::Context;
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => std::fs::create_dir_all(dir)
            .with_context(|| format!("creating the folder {}", dir.display())),
        _ => Ok(()),
    }
}

/// The players of a battle with the sides each owns in its setup, and
/// those among them the agent gives orders for: a player that is not the
/// engine AI, was not handed to it, and is not about to be (a hand-over
/// still waiting in the script of a battle saved at tick 0).
fn seats(core: &SessionCore) -> (Vec<(PlayerId, Vec<u8>)>, Vec<PlayerId>) {
    let mut players: BTreeMap<PlayerId, Vec<u8>> = BTreeMap::new();
    if let Some(setup) = core.world.setup() {
        for (side, s) in setup.sides.iter().enumerate() {
            players.entry(s.player).or_default().push(side as u8);
        }
    }
    let view = core.world.view();
    let owners: Vec<PlayerId> = view.sides().iter().map(|s| s.player).collect();
    let leaving: Vec<PlayerId> = core
        .scripted()
        .iter()
        .filter_map(|c| match c.kind {
            CommandKind::TransferControl { from, to } if to == PlayerId::ENGINE_AI => Some(from),
            _ => None,
        })
        .chain(core.ai_players().iter().copied())
        .collect();
    let agent = players
        .keys()
        .copied()
        .filter(|p| *p != PlayerId::ENGINE_AI && owners.contains(p) && !leaving.contains(p))
        .collect();
    (players.into_iter().collect(), agent)
}

/// `until`: exactly one of `tick`, `phase` and `event`; `regiment` and
/// `side` narrow an event.
fn parse_until(map: Map<String, Value>) -> Result<Until, PlayError> {
    let mut f = Fields { map };
    let tick = f.uint("tick", 1, u64::from(u32::MAX))?;
    let phase = f
        .word("phase", &["Deployment", "Battle", "Pursuit", "Ended"])?
        .and_then(phase_of);
    let event = f.take("event");
    let regiment = f.uint("regiment", 0, u64::from(u32::MAX))?;
    let side = f.uint("side", 0, 255)?;
    f.done("until")?;
    let event = event
        .map(|value| {
            value
                .as_str()
                .and_then(|s| EVENT_NAMES.iter().find(|n| **n == s).copied())
                .ok_or_else(|| {
                    PlayError::bad_field(format!(
                        "until.event: {value} is no event; the events are {}",
                        EVENT_NAMES.join(", ")
                    ))
                })
        })
        .transpose()?;
    if event.is_none() && (regiment.is_some() || side.is_some()) {
        return Err(PlayError::bad_field(
            "until: `regiment` and `side` narrow an `event`",
        ));
    }
    match (tick, phase, event) {
        (Some(tick), None, None) => Ok(Until::Tick(tick as u32)),
        (None, Some(phase), None) => Ok(Until::Phase(phase)),
        (None, None, Some(name)) => Ok(Until::Event {
            name,
            regiment: regiment.map(|r| RegimentId(r as u32)),
            side: side.map(|s| s as u8),
        }),
        _ => Err(PlayError::bad_field(
            "until takes exactly one of `tick`, `phase` and `event`",
        )),
    }
}

/// What `il_cli play` reports when its input ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PlayReport {
    /// Lines answered.
    pub requests: u32,
    /// Of those, the ones answered `ok: false`.
    pub refused: u32,
}

/// Answers `input` line by line on `out` until the input ends or a `quit`
/// is answered. Each response is flushed as it is written, so a caller that
/// waits for an answer before sending the next line never waits in vain.
pub fn serve(
    protocol: &mut Protocol,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> anyhow::Result<PlayReport> {
    let mut report = PlayReport::default();
    while let Some(line) = read_line(input, LINE_CAP)? {
        let response = protocol.handle(&line);
        report.requests += 1;
        if !response.ok {
            report.refused += 1;
        }
        serde_json::to_writer(&mut *out, &response)?;
        out.write_all(b"\n")?;
        out.flush()?;
        if protocol.finished() {
            break;
        }
    }
    Ok(report)
}

/// Options of `il_cli play`.
pub struct PlayOptions {
    /// Mod root holding `mod.json5` and `content/`.
    pub content_root: PathBuf,
    /// Extra mod folders loaded after the game.
    pub mods: Vec<PathBuf>,
    /// The requests, as a file of JSON Lines; standard input without it.
    pub script: Option<PathBuf>,
    /// Where the responses go; the caller's output without it.
    pub out: Option<PathBuf>,
}

/// Loads the content once, then serves a session from `input` to `out`.
pub fn play(
    opts: &PlayOptions,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> anyhow::Result<PlayReport> {
    let regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    serve(&mut Protocol::new(regs), input, out)
}

/// [`play`] with the requests and the responses where the options say: a
/// script file or standard input, an output file or `out`.
pub fn play_as_asked(opts: &PlayOptions, out: &mut dyn Write) -> anyhow::Result<PlayReport> {
    use anyhow::Context;
    let mut file_in;
    let mut stdin;
    let input: &mut dyn BufRead = match &opts.script {
        Some(path) => {
            let file = std::fs::File::open(path)
                .with_context(|| format!("reading the script {}", path.display()))?;
            file_in = std::io::BufReader::new(file);
            &mut file_in
        }
        None => {
            stdin = std::io::stdin().lock();
            &mut stdin
        }
    };
    match &opts.out {
        Some(path) => {
            make_parent(path)?;
            let file = std::fs::File::create(path)
                .with_context(|| format!("writing the responses to {}", path.display()))?;
            let mut file_out = std::io::BufWriter::new(file);
            let report = play(opts, input, &mut file_out)?;
            file_out.flush()?;
            Ok(report)
        }
        None => play(opts, input, out),
    }
}

/// The report as the envelope's `data`.
pub fn data(opts: &PlayOptions, report: &PlayReport) -> Value {
    json!({
        "content_root": display_path(Path::new(&opts.content_root)),
        "script": opts.script.as_deref().map(display_path),
        "out": opts.out.as_deref().map(display_path),
        "requests": report.requests,
        "refused": report.refused,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[u8], cap: usize) -> Vec<Line> {
        let mut input = std::io::BufReader::with_capacity(7, text);
        let mut out = Vec::new();
        while let Some(line) = read_line(&mut input, cap).unwrap() {
            out.push(line);
        }
        out
    }

    #[test]
    fn lines_are_read_whole_capped_and_without_their_line_ends() {
        let text = |s: &str| Line::Text(s.to_string());
        assert_eq!(
            lines(b"one\r\ntwo\n\nlast", 100),
            [text("one"), text("two"), text(""), text("last")]
        );
        assert_eq!(lines(b"", 100), []);
        assert_eq!(lines(b"\n", 100), [text("")]);
        // A line over the cap is skipped to its end; the next is read.
        assert_eq!(
            lines(b"0123456789ABCDEF\nok\n", 10),
            [Line::TooLong, text("ok")]
        );
        assert_eq!(lines(b"0123456789\n", 10), [text("0123456789")]);
        assert_eq!(lines(b"\xff\xfe\nok", 100), [Line::NotUtf8, text("ok")]);
    }

    #[test]
    fn positions_print_as_pairs() {
        let mut v =
            json!({ "SoldierDied": { "id": 3, "pos": { "x": 1.5, "y": 2.0 }, "killer": null } });
        positions_as_pairs(&mut v);
        assert_eq!(
            v,
            json!({ "SoldierDied": { "id": 3, "pos": [1.5, 2.0], "killer": null } })
        );
    }

    fn ask(p: &mut Protocol, line: &str) -> Value {
        serde_json::to_value(p.handle(&Line::Text(line.to_string()))).unwrap()
    }

    /// Before a `load` the header is empty, every request but `load` and
    /// `quit` is refused, and nothing a line holds ends the session.
    #[test]
    fn before_a_load_requests_are_refused_by_code() {
        let mut p = Protocol::new(Arc::new(Registries::default()));
        let cases = [
            ("", "play.bad_request"),
            ("[1, 2]", "play.bad_request"),
            ("{\"request\": \"jump\"}", "play.unknown_request"),
            ("{\"id\": 4}", "play.unknown_request"),
            ("{\"request\": \"step\", \"ticks\": 1}", "play.no_session"),
            ("{\"request\": \"result\"}", "play.no_session"),
            ("{\"request\": \"quit\", \"now\": true}", "play.bad_field"),
            ("{\"id\": 1.5, \"request\": \"quit\"}", "play.bad_field"),
            ("{\"request\": \"load\"}", "play.bad_field"),
            (
                "{\"request\": \"load\", \"scenario\": \"a\", \"setup\": {}}",
                "play.bad_field",
            ),
            (
                "{\"request\": \"load\", \"scenario\": \"no/such/file.json5\"}",
                "cli.not_found",
            ),
            (
                "{\"request\": \"load\", \"setup\": {\"sides\": 3}}",
                "schema.invalid_value",
            ),
        ];
        for (line, code) in cases {
            let r = ask(&mut p, line);
            assert_eq!(r["ok"], false, "{line}");
            assert_eq!(r["error"]["code"], code, "{line}: {r}");
            assert!(r["error"]["hint"].is_string(), "{line}: {r}");
            assert_eq!(r["v"], 1);
            assert!(r["tick"].is_null() && r["hash"].is_null() && r["phase"].is_null());
            assert_eq!(r["fair"], true);
            assert!(!p.finished());
        }
        assert_eq!(
            p.handle(&Line::TooLong).error.unwrap().code,
            "play.bad_request"
        );
        assert_eq!(
            p.handle(&Line::NotUtf8).error.unwrap().code,
            "play.bad_request"
        );
        let r = ask(&mut p, "{\"id\": \"last\", \"request\": \"quit\"}");
        assert_eq!(r["ok"], true);
        assert_eq!(r["id"], "last");
        assert_eq!(r["request"], "quit");
        assert!(r.get("error").is_none());
        assert!(p.finished());
    }

    #[test]
    fn until_takes_one_condition() {
        let until = |text: &str| {
            let Value::Object(map) = serde_json::from_str::<Value>(text).unwrap() else {
                panic!("an object")
            };
            parse_until(map)
        };
        assert!(matches!(until("{\"tick\": 40}"), Ok(Until::Tick(40))));
        assert!(matches!(
            until("{\"phase\": \"Pursuit\"}"),
            Ok(Until::Phase(BattlePhase::Pursuit))
        ));
        assert!(matches!(
            until("{\"event\": \"Engaged\", \"regiment\": 3}"),
            Ok(Until::Event {
                name: "Engaged",
                regiment: Some(RegimentId(3)),
                side: None
            })
        ));
        for bad in [
            "{}",
            "{\"tick\": 0}",
            "{\"tick\": 4, \"phase\": \"Battle\"}",
            "{\"phase\": \"Lunch\"}",
            "{\"event\": \"Tea\"}",
            "{\"regiment\": 3}",
            "{\"event\": \"Engaged\", \"soldier\": 1}",
        ] {
            let err = until(bad)
                .err()
                .unwrap_or_else(|| panic!("{bad} is refused"));
            assert_eq!(err.code, "play.bad_field", "{bad}");
        }
    }
}
