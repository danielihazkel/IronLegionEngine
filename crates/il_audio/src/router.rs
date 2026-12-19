//! `EventRouter`: battle events in, play requests and the roar gain out
//! (TDD §12, plan I2..I5).
//!
//! Pure: no clock, no device. The app passes the frame's wall time, the
//! camera, the engaged count and the regiment positions; the router keeps
//! only its rate-limit bookkeeping between frames.
//!
//! Every decision can be read (T4-033, Agent Interface Spec §7.4):
//! [`EventRouter::route_logged`] reports each play, each sound an event
//! asked for that was not started and why, and the zoom mix, to a
//! [`RouteLog`]. What a player would hear is checked from that log.

use std::collections::BTreeMap;

use il_core::{RegimentId, Scalar, Tick};
use il_data::{Handle, Registry, SoundEvent, SoundSet, UnitCategory, UnitType};
use il_sim_battle::BattleEvent;
use il_sim_battle::components::MoraleState;

use crate::music::MusicState;
use crate::sink::{AudioSink, MusicTrack, PlayRequest, SampleId};

/// Plays a frame may start at most (plan I5).
pub const MAX_PLAYS_PER_FRAME: usize = 8;
/// A sample whose length the sink never reported is assumed this long.
pub const DEFAULT_DURATION_MS: u32 = 300;

/// What the app knows about the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInput {
    /// World metres the camera looks at.
    pub camera_center: [f32; 2],
    /// Camera pixels per metre.
    pub zoom: f32,
    /// World bounds of the view (min, max).
    pub bounds: ([f32; 2], [f32; 2]),
    /// Soldiers of regiments whose `engaged` flag is set.
    pub engaged: u32,
    /// Wall milliseconds since the app started.
    pub now_ms: u64,
    /// The side whose victory is `victory` (a spectator hears `phase`).
    pub observer_side: Option<u8>,
    /// The sim tick the events came from (variant choice).
    pub tick: Tick,
}

/// A regiment's anchor this frame, for regiment-only events (plan I4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RegimentPos {
    pub id: RegimentId,
    pub side: u8,
    pub pos: [f32; 2],
    pub unit: Handle<UnitType>,
}

/// `sat(ln(zoom / far) / ln(near / far))`: 0 at or below `far` pixels per
/// metre, 1 at or above `near` (plan I3).
// What is heard, never what is simulated: the platform's logarithm may
// differ in its last bit between systems here (clippy.toml, T4-053).
#[allow(clippy::disallowed_methods)]
pub fn near_weight(zoom: f32, far: f32, near: f32) -> f32 {
    if !(far > 0.0 && near > far) || zoom <= 0.0 {
        return 0.0;
    }
    ((zoom / far).ln() / (near / far).ln()).clamp(0.0, 1.0)
}

/// `sat(engaged / ref) × (1 − 0.5 × near)` (plan I3).
pub fn roar_gain(engaged: u32, ref_engaged: u32, near: f32) -> f32 {
    if ref_engaged == 0 {
        return 0.0;
    }
    (engaged as f32 / ref_engaged as f32).clamp(0.0, 1.0) * (1.0 - 0.5 * near.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, Debug)]
struct EventTable {
    first: u16,
    count: u16,
    min_interval_ms: u32,
    max_voices: u8,
    gain: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct UnitOverride {
    charge: Option<SampleId>,
    die: Option<SampleId>,
    cavalry: bool,
}

/// One live voice: which event started it and when it ends.
#[derive(Clone, Copy, Debug)]
struct Voice {
    event: SoundEvent,
    ends_ms: u64,
}

/// Sample paths deduplicated into [`SampleId`]s.
#[derive(Default)]
struct Interner {
    samples: Vec<String>,
    by_path: BTreeMap<String, SampleId>,
}

impl Interner {
    fn intern(&mut self, path: &str) -> SampleId {
        if let Some(id) = self.by_path.get(path) {
            return *id;
        }
        let id = SampleId(self.samples.len() as u16);
        self.samples.push(path.to_owned());
        self.by_path.insert(path.to_owned(), id);
        id
    }

    fn len(&self) -> u16 {
        self.samples.len() as u16
    }
}

/// Why an event's sound was not started (the sound log's `reason`). The
/// order is the order the router asks in: the first that holds is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DropReason {
    /// The event has no sample in the set and the unit names none, or the
    /// sample's file did not load (its length was reported as 0).
    NoSample,
    /// Outside the camera's view plus the set's pad, or the event's
    /// regiment is not on the field any more.
    Culled,
    /// The camera is at or beyond the far zoom, where only the roar plays.
    Zoom,
    /// Inside the event's `min_interval_ms`, or a second one in a frame.
    Interval,
    /// The event's `max_voices` are all sounding.
    EventVoices,
    /// The set's `max_voices` are all sounding.
    SetVoices,
    /// The frame already started [`MAX_PLAYS_PER_FRAME`].
    FrameCap,
}

impl DropReason {
    pub const ALL: [Self; 7] = [
        Self::NoSample,
        Self::Culled,
        Self::Zoom,
        Self::Interval,
        Self::EventVoices,
        Self::SetVoices,
        Self::FrameCap,
    ];

    /// The reason as the sound log writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::NoSample => "no_sample",
            Self::Culled => "culled",
            Self::Zoom => "zoom",
            Self::Interval => "interval",
            Self::EventVoices => "event_voices",
            Self::SetVoices => "set_voices",
            Self::FrameCap => "frame_cap",
        }
    }
}

/// One decision of the router, as [`RouteLog`] is told it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteDecision {
    /// A sound was started.
    Play {
        tick: Tick,
        event: SoundEvent,
        /// The kind of battle event that caused it (`Charge`).
        source: &'static str,
        regiment: Option<RegimentId>,
        /// Where the battle event happened; `None` for events with no
        /// place.
        pos: Option<[f32; 2]>,
        sample: SampleId,
        /// Index among the event's samples; 0 for a unit's own sample.
        variant: u32,
        gain: f32,
        pan: f32,
        /// The sample's length, for which it holds a voice.
        length_ms: u32,
    },
    /// An event asked for a sound that was not started.
    Drop {
        tick: Tick,
        event: SoundEvent,
        source: &'static str,
        regiment: Option<RegimentId>,
        pos: Option<[f32; 2]>,
        reason: DropReason,
    },
    /// The zoom mix: reported in the first frame after the router is made
    /// or reset, and whenever a gain has moved by more than
    /// [`MIX_LOG_STEP`] since the last report.
    Mix {
        tick: Tick,
        zoom: f32,
        near: f32,
        engaged: u32,
        effects_gain: f32,
        roar_gain: f32,
    },
    /// The music changed (T5-060; told by the
    /// [`MusicDirector`](crate::MusicDirector), never by the router).
    Music {
        state: MusicState,
        /// The music set, counted as `MusicLibrary::set_ids` lists them.
        set: u16,
        /// The track asked for; `None` when the state has none (silence).
        track: Option<MusicTrack>,
        /// The track's place in the state's list.
        index: u32,
        crossfade_ms: u32,
        gain: f32,
        /// True when a playlist moved on; false for a change of state or
        /// of set.
        next: bool,
    },
}

/// A gain must move by more than this for a new [`RouteDecision::Mix`].
pub const MIX_LOG_STEP: f32 = 0.01;

/// Who the router tells its decisions to.
pub trait RouteLog {
    fn record(&mut self, decision: &RouteDecision);
}

/// The log of a run nobody reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLog;

impl RouteLog for NoLog {
    fn record(&mut self, _decision: &RouteDecision) {}
}

impl RouteLog for Vec<RouteDecision> {
    fn record(&mut self, decision: &RouteDecision) {
        self.push(*decision);
    }
}

/// The sound an event asks for, before any limit.
struct Request {
    event: SoundEvent,
    source: &'static str,
    regiment: Option<RegimentId>,
    pos: Option<[f32; 2]>,
    /// Variant salt: the regiment's or the soldier's id.
    salt: u64,
    /// The unit's own sample, which wins over the set's.
    own: Option<SampleId>,
    /// False when the event's regiment is not among the frame's anchors.
    placed: bool,
}

/// A play the frame decided on, before the rate limits.
struct Candidate {
    sample: SampleId,
    variant: u32,
    gain: f32,
    pan: f32,
}

pub struct EventRouter {
    /// Every sample path in [`SampleId`] order (the sink loads them in
    /// this order).
    samples: Vec<String>,
    durations: Vec<u32>,
    events: [Option<EventTable>; SoundEvent::ALL.len()],
    units: BTreeMap<Handle<UnitType>, UnitOverride>,
    roar_ref: u32,
    zoom_far: f32,
    zoom_near: f32,
    max_voices: u16,
    cull_pad: f32,
    last_play: BTreeMap<SoundEvent, u64>,
    voices: Vec<Voice>,
    /// The mix last reported to a log (effects, roar).
    logged_mix: Option<(f32, f32)>,
}

impl EventRouter {
    /// Builds the tables from a sound set and the units' overrides.
    pub fn new(set: &SoundSet, units: &Registry<UnitType>) -> Self {
        let mut interner = Interner::default();
        let mut events = [None; SoundEvent::ALL.len()];
        for (event, sounds) in &set.events {
            let first = interner.len();
            for p in &sounds.samples {
                interner.intern(p);
            }
            events[*event as usize] = Some(EventTable {
                first,
                count: interner.len().saturating_sub(first),
                min_interval_ms: sounds.min_interval_ms,
                max_voices: sounds.max_voices,
                gain: sounds.gain,
            });
        }
        let mut unit_overrides = BTreeMap::new();
        for (h, unit) in units.iter() {
            let cavalry = unit.category == UnitCategory::Cavalry;
            let charge = unit.sounds.charge.as_deref().map(|p| interner.intern(p));
            let die = unit.sounds.die.as_deref().map(|p| interner.intern(p));
            if cavalry || charge.is_some() || die.is_some() {
                unit_overrides.insert(
                    h,
                    UnitOverride {
                        charge,
                        die,
                        cavalry,
                    },
                );
            }
        }
        let samples = interner.samples;
        let durations = vec![DEFAULT_DURATION_MS; samples.len()];
        Self {
            samples,
            durations,
            events,
            units: unit_overrides,
            roar_ref: set.roar.ref_engaged,
            zoom_far: set.zoom.far,
            zoom_near: set.zoom.near,
            max_voices: set.max_voices,
            cull_pad: set.cull_pad_m,
            last_play: BTreeMap::new(),
            voices: Vec::new(),
            logged_mix: None,
        }
    }

    /// The sample paths in [`SampleId`] order, relative to the assets root.
    pub fn sample_paths(&self) -> &[String] {
        &self.samples
    }

    /// Sample lengths in milliseconds, in [`SampleId`] order (from the
    /// engine after loading, or from the files' headers where there is no
    /// device); missing entries keep the default. A length of 0 says the
    /// file did not load: its plays are dropped as `no_sample`.
    pub fn set_durations(&mut self, ms: &[u32]) {
        for (slot, d) in self.durations.iter_mut().zip(ms) {
            *slot = *d;
        }
    }

    /// Voices that have not ended by `now_ms`.
    pub fn live_voices(&self, now_ms: u64) -> usize {
        self.voices.iter().filter(|v| v.ends_ms > now_ms).count()
    }

    /// Forgets the rate-limit state and silences the sink (a battle ended
    /// or was dropped).
    pub fn reset(&mut self, sink: &mut dyn AudioSink) {
        self.last_play.clear();
        self.voices.clear();
        self.logged_mix = None;
        sink.stop_all();
    }

    /// Routes one frame's events.
    pub fn route(
        &mut self,
        f: &FrameInput,
        events: &[BattleEvent],
        regiments: &[RegimentPos],
        sink: &mut dyn AudioSink,
    ) {
        self.route_logged(f, events, regiments, sink, &mut NoLog);
    }

    /// [`route`](Self::route), telling `log` every decision in the order
    /// taken: the mix first when it moved, then one play or one drop for
    /// every event that asks for a sound. Events that are silent by design
    /// (a move order, a missed arrow) are not decisions.
    pub fn route_logged(
        &mut self,
        f: &FrameInput,
        events: &[BattleEvent],
        regiments: &[RegimentPos],
        sink: &mut dyn AudioSink,
        log: &mut dyn RouteLog,
    ) {
        let near = near_weight(f.zoom, self.zoom_far, self.zoom_near);
        let roar = roar_gain(f.engaged, self.roar_ref, near);
        sink.set_mix(near, roar);
        if self
            .logged_mix
            .is_none_or(|(e, r)| (e - near).abs() > MIX_LOG_STEP || (r - roar).abs() > MIX_LOG_STEP)
        {
            self.logged_mix = Some((near, roar));
            log.record(&RouteDecision::Mix {
                tick: f.tick,
                zoom: f.zoom,
                near,
                engaged: f.engaged,
                effects_gain: near,
                roar_gain: roar,
            });
        }
        self.voices.retain(|v| v.ends_ms > f.now_ms);

        let by_id: BTreeMap<RegimentId, &RegimentPos> =
            regiments.iter().map(|r| (r.id, r)).collect();
        let mut started = 0usize;
        for e in events {
            let Some(r) = self.request(f, e, &by_id) else {
                continue;
            };
            let decided = self
                .candidate(f, &r, near)
                .and_then(|c| self.admit(r.event, f.now_ms).map(|()| c))
                .and_then(|c| {
                    if started >= MAX_PLAYS_PER_FRAME {
                        Err(DropReason::FrameCap)
                    } else {
                        Ok(c)
                    }
                });
            let c = match decided {
                Ok(c) => c,
                Err(reason) => {
                    log.record(&RouteDecision::Drop {
                        tick: f.tick,
                        event: r.event,
                        source: r.source,
                        regiment: r.regiment,
                        pos: r.pos,
                        reason,
                    });
                    continue;
                }
            };
            let duration = self
                .durations
                .get(usize::from(c.sample.0))
                .copied()
                .unwrap_or(DEFAULT_DURATION_MS);
            self.voices.push(Voice {
                event: r.event,
                ends_ms: f.now_ms + u64::from(duration),
            });
            self.last_play.insert(r.event, f.now_ms);
            sink.play(&PlayRequest {
                sample: c.sample,
                gain: c.gain,
                pan: c.pan,
            });
            log.record(&RouteDecision::Play {
                tick: f.tick,
                event: r.event,
                source: r.source,
                regiment: r.regiment,
                pos: r.pos,
                sample: c.sample,
                variant: c.variant,
                gain: c.gain,
                pan: c.pan,
                length_ms: duration,
            });
            started += 1;
        }
    }

    /// The rate limits (plan I5): the event's interval and voice cap, the
    /// global voice cap.
    fn admit(&self, event: SoundEvent, now_ms: u64) -> Result<(), DropReason> {
        let Some(table) = self.events[event as usize] else {
            // A unit's own sample for an event the set leaves out: no
            // interval and no voice cap of its own, the set's cap holds.
            return if self.voices.len() < usize::from(self.max_voices) {
                Ok(())
            } else {
                Err(DropReason::SetVoices)
            };
        };
        if let Some(last) = self.last_play.get(&event)
            && now_ms.saturating_sub(*last) < u64::from(table.min_interval_ms)
            && now_ms != *last
        {
            return Err(DropReason::Interval);
        }
        if let Some(last) = self.last_play.get(&event)
            && *last == now_ms
            && table.min_interval_ms > 0
        {
            // Two plays in the same frame count as closer than any interval.
            return Err(DropReason::Interval);
        }
        let same = self.voices.iter().filter(|v| v.event == event).count();
        if same >= usize::from(table.max_voices) {
            return Err(DropReason::EventVoices);
        }
        if self.voices.len() < usize::from(self.max_voices) {
            Ok(())
        } else {
            Err(DropReason::SetVoices)
        }
    }

    /// Maps a battle event to the sound it asks for (plan I2); `None` for
    /// the events that are silent by design.
    fn request(
        &self,
        f: &FrameInput,
        e: &BattleEvent,
        by_id: &BTreeMap<RegimentId, &RegimentPos>,
    ) -> Option<Request> {
        // A regiment's event: its anchor is the place, its id the salt.
        let of_regiment = |event: SoundEvent, source: &'static str, id: RegimentId| {
            let anchor = by_id.get(&id);
            Request {
                event,
                source,
                regiment: Some(id),
                pos: anchor.map(|r| r.pos),
                salt: u64::from(id.0),
                own: None,
                placed: anchor.is_some(),
            }
        };
        let unplaced = |event: SoundEvent, source: &'static str, salt: u64| Request {
            event,
            source,
            regiment: None,
            pos: None,
            salt,
            own: None,
            placed: true,
        };
        Some(match e {
            BattleEvent::Charge { regiment: id, .. } => {
                let o = by_id
                    .get(id)
                    .and_then(|r| self.units.get(&r.unit).copied())
                    .unwrap_or_default();
                let event = if o.charge.is_none() && o.cavalry {
                    SoundEvent::CavalryCharge
                } else {
                    SoundEvent::Charge
                };
                Request {
                    own: o.charge,
                    ..of_regiment(event, "Charge", *id)
                }
            }
            BattleEvent::Engaged { regiment: id } => of_regiment(SoundEvent::Clash, "Engaged", *id),
            BattleEvent::VolleyFired { regiment: id, .. } => {
                of_regiment(SoundEvent::Volley, "VolleyFired", *id)
            }
            BattleEvent::ProjectileLanded { pos, hit: true, .. } => Request {
                pos: Some(world(pos)),
                ..unplaced(
                    SoundEvent::ArrowHit,
                    "ProjectileLanded",
                    (pos.x.to_f32_render() * 7.0) as u64,
                )
            },
            BattleEvent::SoldierDied {
                id, regiment, pos, ..
            } => {
                let o = by_id
                    .get(regiment)
                    .and_then(|r| self.units.get(&r.unit).copied())
                    .unwrap_or_default();
                let event = if o.die.is_none() && o.cavalry {
                    SoundEvent::CavalryDeath
                } else {
                    SoundEvent::Death
                };
                Request {
                    regiment: Some(*regiment),
                    pos: Some(world(pos)),
                    own: o.die,
                    ..unplaced(event, "SoldierDied", u64::from(id.0))
                }
            }
            BattleEvent::MoraleChanged {
                regiment: id,
                to: MoraleState::Routing,
                ..
            } => of_regiment(SoundEvent::Rout, "MoraleChanged", *id),
            BattleEvent::Rallied { regiment: id } => of_regiment(SoundEvent::Rally, "Rallied", *id),
            BattleEvent::Shattered { regiment: id } => {
                of_regiment(SoundEvent::Shatter, "Shattered", *id)
            }
            BattleEvent::GeneralDied { side, .. } => {
                unplaced(SoundEvent::GeneralDied, "GeneralDied", u64::from(*side))
            }
            BattleEvent::AbilityUsed { regiment: id, .. } => {
                of_regiment(SoundEvent::Ability, "AbilityUsed", *id)
            }
            BattleEvent::PhaseChanged { to, .. } => {
                unplaced(SoundEvent::Phase, "PhaseChanged", *to as u64 % 4)
            }
            BattleEvent::Ended { result } => {
                let event = match (result.winner, f.observer_side) {
                    (Some(w), Some(o)) if w == o => SoundEvent::Victory,
                    (Some(_), Some(_)) => SoundEvent::Defeat,
                    _ => SoundEvent::Phase,
                };
                unplaced(event, "Ended", 0)
            }
            _ => return None,
        })
    }

    /// Picks the variant and weighs the sound by where the listener is
    /// (plan I2, I3); the reason when there is nothing to play, nowhere to
    /// hear it from, or the camera is too far for a single sound.
    fn candidate(&self, f: &FrameInput, r: &Request, near: f32) -> Result<Candidate, DropReason> {
        let table = self.events[r.event as usize];
        let (sample, variant, gain) = match (r.own, table) {
            (Some(s), t) => (s, 0, t.map_or(1.0, |t| t.gain)),
            (None, Some(t)) if t.count > 0 => {
                let variant = (u64::from(f.tick.0) + r.salt) % u64::from(t.count);
                (SampleId(t.first + variant as u16), variant as u32, t.gain)
            }
            _ => return Err(DropReason::NoSample),
        };
        // The engine reports a file that did not load as a length of 0.
        if self.durations.get(usize::from(sample.0)) == Some(&0) {
            return Err(DropReason::NoSample);
        }
        if !r.placed {
            return Err(DropReason::Culled);
        }
        let (gain, pan) = match r.pos {
            None => (gain, 0.0),
            Some(p) => {
                let (min, max) = f.bounds;
                if p[0] < min[0] - self.cull_pad
                    || p[0] > max[0] + self.cull_pad
                    || p[1] < min[1] - self.cull_pad
                    || p[1] > max[1] + self.cull_pad
                {
                    return Err(DropReason::Culled);
                }
                let half = [(max[0] - min[0]) * 0.5, (max[1] - min[1]) * 0.5];
                let half_diag = (half[0] * half[0] + half[1] * half[1]).sqrt().max(1.0);
                let dx = p[0] - f.camera_center[0];
                let dy = p[1] - f.camera_center[1];
                let d = (dx * dx + dy * dy).sqrt();
                let falloff = (1.0 - 0.5 * d / half_diag).clamp(0.0, 1.0);
                let pan = (dx / half[0].max(1.0)).clamp(-1.0, 1.0);
                (gain * falloff, pan)
            }
        };
        // REQ-AUD-002: at or beyond the far zoom the effects track is at 0
        // and only the roar plays; a single sound started there would hold
        // a voice for nothing.
        if near <= 0.0 {
            return Err(DropReason::Zoom);
        }
        Ok(Candidate {
            sample,
            variant,
            gain,
            pan,
        })
    }
}

fn world(p: &il_core::V2) -> [f32; 2] {
    [p.x.to_f32_render(), p.y.to_f32_render()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_core::{SoldierId, V2};
    use il_data::{ContentId, EventSounds, Roar, Zoom};
    use il_sim_battle::BattlePhase;
    use il_sim_battle::BattleResult;

    use crate::sink::NullSink;

    fn set() -> SoundSet {
        let mut events = BTreeMap::new();
        let ev = |samples: &[&str], min_interval_ms: u32, max_voices: u8| EventSounds {
            samples: samples.iter().map(|s| (*s).to_owned()).collect(),
            min_interval_ms,
            max_voices,
            gain: 1.0,
        };
        events.insert(
            SoundEvent::Clash,
            ev(&["clash_1.wav", "clash_2.wav"], 200, 4),
        );
        events.insert(SoundEvent::Death, ev(&["death.wav"], 0, 2));
        events.insert(SoundEvent::CavalryDeath, ev(&["horse.wav"], 0, 2));
        events.insert(SoundEvent::Charge, ev(&["charge.wav"], 0, 4));
        events.insert(SoundEvent::Victory, ev(&["victory.wav"], 0, 1));
        events.insert(SoundEvent::Defeat, ev(&["defeat.wav"], 0, 1));
        events.insert(SoundEvent::Phase, ev(&["phase.wav"], 0, 1));
        SoundSet {
            id: ContentId::new("test:set").unwrap(),
            events,
            roar: Roar {
                sample: "roar.wav".to_owned(),
                ref_engaged: 100,
            },
            zoom: Zoom {
                far: 3.0,
                near: 24.0,
            },
            max_voices: 5,
            cull_pad_m: 10.0,
            deprecated: None,
        }
    }

    fn frame(zoom: f32, now_ms: u64) -> FrameInput {
        FrameInput {
            camera_center: [100.0, 100.0],
            zoom,
            bounds: ([0.0, 0.0], [200.0, 200.0]),
            engaged: 0,
            now_ms,
            observer_side: Some(0),
            tick: Tick(10),
        }
    }

    fn router() -> EventRouter {
        EventRouter::new(&set(), &Registry::new())
    }

    fn test_units() -> Registry<UnitType> {
        il_data::Registries::load_root(&test_game_root())
            .expect("the flagship content loads")
            .units
    }

    fn test_game_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game")
    }

    /// One regiment at the camera centre; any handle does for a router
    /// built without unit overrides.
    fn regs() -> Vec<RegimentPos> {
        let unit = test_units().iter().next().expect("one unit").0;
        vec![RegimentPos {
            id: RegimentId(0),
            side: 0,
            pos: [100.0, 100.0],
            unit,
        }]
    }

    fn engaged(id: u32) -> BattleEvent {
        BattleEvent::Engaged {
            regiment: RegimentId(id),
        }
    }

    fn died(id: u32, regiment: u32, pos: [f32; 2]) -> BattleEvent {
        BattleEvent::SoldierDied {
            id: SoldierId(id),
            regiment: RegimentId(regiment),
            killer: None,
            pos: V2::from_f32_data(pos[0], pos[1]),
        }
    }

    #[test]
    fn zoom_curve_endpoints_and_midpoint() {
        assert_eq!(near_weight(3.0, 3.0, 24.0), 0.0);
        assert_eq!(near_weight(2.0, 3.0, 24.0), 0.0);
        assert_eq!(near_weight(24.0, 3.0, 24.0), 1.0);
        assert_eq!(near_weight(96.0, 3.0, 24.0), 1.0);
        // Geometric midpoint of 3..24 is sqrt(72) ≈ 8.49.
        assert!((near_weight(72f32.sqrt(), 3.0, 24.0) - 0.5).abs() < 1e-4);
        assert_eq!(near_weight(12.0, 24.0, 3.0), 0.0, "far >= near is silent");
    }

    #[test]
    fn roar_follows_the_engaged_count_and_halves_near() {
        assert_eq!(roar_gain(0, 100, 0.0), 0.0);
        assert_eq!(roar_gain(100, 100, 0.0), 1.0);
        assert_eq!(roar_gain(500, 100, 0.0), 1.0);
        assert_eq!(roar_gain(100, 100, 1.0), 0.5);
        assert_eq!(roar_gain(100, 0, 0.0), 0.0);
    }

    #[test]
    fn far_zoom_plays_only_the_roar() {
        let mut r = router();
        let mut sink = NullSink::default();
        let mut f = frame(2.0, 1000);
        f.engaged = 50;
        let mut log = Vec::new();
        r.route_logged(&f, &[engaged(0)], &regs(), &mut sink, &mut log);
        assert_eq!(sink.mix, (0.0, 0.5));
        // T4-033: no single sound at or beyond the far zoom, where the
        // effects track is at 0; the clash is a drop with its reason and
        // holds no voice.
        assert!(sink.plays.is_empty());
        assert_eq!(r.live_voices(1000), 0);
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(matches!(
            log[0],
            RouteDecision::Mix {
                engaged: 50,
                effects_gain: 0.0,
                roar_gain: 0.5,
                ..
            }
        ));
        assert!(matches!(
            log[1],
            RouteDecision::Drop {
                event: SoundEvent::Clash,
                source: "Engaged",
                reason: DropReason::Zoom,
                ..
            }
        ));
        // Exactly at the far zoom is still far; a hair inside it plays.
        r.route(&frame(3.0, 1500), &[engaged(0)], &regs(), &mut sink);
        assert!(sink.plays.is_empty());
        r.route(&frame(3.1, 1600), &[engaged(0)], &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 1);
        let f = frame(48.0, 2000);
        r.route(&f, &[], &regs(), &mut sink);
        assert_eq!(sink.mix.0, 1.0);
    }

    #[test]
    fn min_interval_drops_the_second_clash() {
        let mut r = router();
        let mut sink = NullSink::default();
        r.route(&frame(12.0, 1000), &[engaged(0)], &regs(), &mut sink);
        r.route(&frame(12.0, 1100), &[engaged(0)], &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 1, "100 ms < 200 ms interval");
        r.route(&frame(12.0, 1250), &[engaged(0)], &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 2);
        // Two in one frame: only the first.
        r.route(
            &frame(12.0, 5000),
            &[engaged(0), engaged(0)],
            &regs(),
            &mut sink,
        );
        assert_eq!(sink.plays.len(), 3);
    }

    #[test]
    fn voice_caps_per_event_and_global() {
        let mut r = router();
        r.set_durations(&[1000; 8]);
        let mut sink = NullSink::default();
        let deaths: Vec<BattleEvent> = (0..6).map(|i| died(i, 0, [100.0, 100.0])).collect();
        r.route(&frame(12.0, 1000), &deaths, &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 2, "death max_voices 2");
        // Voices end after their duration.
        r.route(&frame(12.0, 2100), &deaths, &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 4);
        // The global cap of 5 over every event.
        let mut r = router();
        r.set_durations(&[10_000; 8]);
        let mut sink = NullSink::default();
        let mut events = vec![engaged(0)];
        events.extend((0..6).map(|i| died(i, 0, [100.0, 100.0])));
        events.push(BattleEvent::Charge {
            regiment: RegimentId(0),
            target: RegimentId(1),
        });
        events.push(BattleEvent::PhaseChanged {
            from: BattlePhase::Deployment,
            to: BattlePhase::Battle,
        });
        // A second charge would be the sixth voice; general_died has no
        // samples in this set and is silent.
        events.push(BattleEvent::Charge {
            regiment: RegimentId(0),
            target: RegimentId(1),
        });
        events.push(BattleEvent::GeneralDied {
            side: 0,
            soldier: SoldierId(1),
        });
        r.route(&frame(12.0, 1000), &events, &regs(), &mut sink);
        assert_eq!(
            sink.plays.len(),
            5,
            "clash, 2 deaths, charge, phase; the global cap"
        );
        assert_eq!(r.live_voices(1000), 5);
    }

    #[test]
    fn events_outside_the_view_are_culled_and_inside_are_panned() {
        let mut r = router();
        let mut sink = NullSink::default();
        let events = [
            died(1, 0, [400.0, 100.0]),
            died(2, 0, [190.0, 100.0]),
            died(3, 0, [100.0, 100.0]),
        ];
        r.route(&frame(12.0, 1000), &events, &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 2);
        assert!(
            sink.plays[0].pan > 0.8,
            "right of centre: {:?}",
            sink.plays[0]
        );
        assert!(
            sink.plays[0].gain < sink.plays[1].gain,
            "farther is quieter"
        );
        assert_eq!(sink.plays[1].pan, 0.0);
        assert_eq!(sink.plays[1].gain, 1.0);
    }

    #[test]
    fn cavalry_fall_back_to_their_own_samples_and_overrides_win() {
        let units = test_units();
        let cavalry = units
            .lookup(&ContentId::new("persia:cavalry").unwrap())
            .expect("cavalry");
        let hastati = units
            .lookup(&ContentId::new("rome:hastati").unwrap())
            .expect("hastati");
        let mut r = EventRouter::new(&set(), &units);
        let paths = r.sample_paths().to_vec();
        let horse = paths.iter().position(|p| p == "horse.wav").unwrap();
        let override_die = paths
            .iter()
            .position(|p| p == "sounds/cavalry_death.wav")
            .expect("the unit's own die sample is interned");
        let regiments = [
            RegimentPos {
                id: RegimentId(0),
                side: 0,
                pos: [100.0, 100.0],
                unit: cavalry,
            },
            RegimentPos {
                id: RegimentId(1),
                side: 0,
                pos: [100.0, 100.0],
                unit: hastati,
            },
        ];
        let mut sink = NullSink::default();
        r.route(
            &frame(12.0, 1000),
            &[died(1, 0, [100.0, 100.0]), died(2, 1, [100.0, 100.0])],
            &regiments,
            &mut sink,
        );
        assert_eq!(sink.plays.len(), 2);
        // The flagship cavalry carry `sounds.die`, so the override wins
        // over the set's cavalry_death.
        assert_eq!(usize::from(sink.plays[0].sample.0), override_die);
        assert_ne!(usize::from(sink.plays[0].sample.0), horse);
        let death = paths.iter().position(|p| p == "death.wav").unwrap();
        assert_eq!(usize::from(sink.plays[1].sample.0), death);
    }

    #[test]
    fn variant_choice_is_stable_for_the_same_tick_and_id() {
        let mut r = router();
        let mut sink = NullSink::default();
        r.route(&frame(12.0, 1000), &[engaged(0)], &regs(), &mut sink);
        let mut r2 = router();
        let mut sink2 = NullSink::default();
        r2.route(&frame(12.0, 1000), &[engaged(0)], &regs(), &mut sink2);
        assert_eq!(sink.plays, sink2.plays);
        let mut f = frame(12.0, 5000);
        f.tick = Tick(11);
        r.route(&f, &[engaged(0)], &regs(), &mut sink);
        assert_ne!(
            sink.plays[0].sample, sink.plays[1].sample,
            "the other clash variant"
        );
    }

    #[test]
    fn ended_maps_to_victory_defeat_or_phase() {
        let ended = |winner: Option<u8>| BattleEvent::Ended {
            result: Box::new(BattleResult {
                winner,
                duration_ticks: 1,
                sides: Vec::new(),
                summary: Default::default(),
            }),
        };
        let paths: Vec<String> = router().sample_paths().to_vec();
        let name = |s: &PlayRequest| paths[usize::from(s.sample.0)].clone();
        let mut r = router();
        let mut sink = NullSink::default();
        r.route(&frame(12.0, 1000), &[ended(Some(0))], &regs(), &mut sink);
        assert_eq!(name(&sink.plays[0]), "victory.wav");
        r.route(&frame(12.0, 2000), &[ended(Some(1))], &regs(), &mut sink);
        assert_eq!(name(&sink.plays[1]), "defeat.wav");
        r.route(&frame(12.0, 3000), &[ended(None)], &regs(), &mut sink);
        assert_eq!(name(&sink.plays[2]), "phase.wav");
        let mut f = frame(12.0, 4000);
        f.observer_side = None;
        r.route(&f, &[ended(Some(0))], &regs(), &mut sink);
        assert_eq!(
            name(&sink.plays[3]),
            "phase.wav",
            "a spectator hears the drum"
        );
    }

    /// What a log holds as (event, reason) of its drops, in order.
    fn drops(log: &[RouteDecision]) -> Vec<(SoundEvent, DropReason)> {
        log.iter()
            .filter_map(|d| match d {
                RouteDecision::Drop { event, reason, .. } => Some((*event, *reason)),
                _ => None,
            })
            .collect()
    }

    fn plays(log: &[RouteDecision]) -> usize {
        log.iter()
            .filter(|d| matches!(d, RouteDecision::Play { .. }))
            .count()
    }

    #[test]
    fn every_event_that_asks_for_a_sound_is_a_play_or_a_reasoned_drop() {
        let mut r = router();
        r.set_durations(&[10_000; 8]);
        let mut sink = NullSink::default();
        let mut log = Vec::new();
        let charge = |id: u32| BattleEvent::Charge {
            regiment: RegimentId(id),
            target: RegimentId(1),
        };
        let events = [
            engaged(0),                 // play
            engaged(0),                 // interval: a second one in the frame
            died(1, 0, [100.0, 100.0]), // play
            died(2, 0, [100.0, 100.0]), // play
            died(3, 0, [100.0, 100.0]), // event_voices: death holds 2
            died(4, 0, [900.0, 100.0]), // culled: off the view
            charge(0),                  // play
            charge(7),                  // culled: no such regiment on the field
            BattleEvent::GeneralDied {
                side: 0,
                soldier: SoldierId(1),
            }, // no_sample: this set has none
            BattleEvent::PhaseChanged {
                from: BattlePhase::Deployment,
                to: BattlePhase::Battle,
            }, // play: the fifth voice
            charge(0),                  // set_voices: the set holds 5
            // Silent by design: not a decision.
            BattleEvent::PathNotFound {
                regiment: RegimentId(0),
            },
        ];
        r.route_logged(&frame(12.0, 1000), &events, &regs(), &mut sink, &mut log);
        assert!(matches!(log[0], RouteDecision::Mix { .. }));
        assert_eq!(plays(&log), 5);
        assert_eq!(sink.plays.len(), 5, "the sink was asked what the log says");
        assert_eq!(
            drops(&log),
            [
                (SoundEvent::Clash, DropReason::Interval),
                (SoundEvent::Death, DropReason::EventVoices),
                (SoundEvent::Death, DropReason::Culled),
                (SoundEvent::Charge, DropReason::Culled),
                (SoundEvent::GeneralDied, DropReason::NoSample),
                (SoundEvent::Charge, DropReason::SetVoices),
            ]
        );
        assert_eq!(log.len(), 1 + 5 + 6, "one decision per asking event");
        // The first play says everything the log's line carries.
        let RouteDecision::Play {
            tick,
            event,
            source,
            regiment,
            pos,
            variant,
            gain,
            pan,
            length_ms,
            ..
        } = log[1]
        else {
            panic!("{:?}", log[1]);
        };
        assert_eq!(
            (tick, event, source, regiment, pos),
            (
                Tick(10),
                SoundEvent::Clash,
                "Engaged",
                Some(RegimentId(0)),
                Some([100.0, 100.0])
            )
        );
        assert_eq!((variant, gain, pan, length_ms), (0, 1.0, 0.0, 10_000));
    }

    #[test]
    fn a_sample_that_did_not_load_is_no_sample() {
        let mut r = router();
        // Samples are numbered in the events' order: the charge is 0, the
        // two clash variants 1 and 2; the second variant is missing.
        r.set_durations(&[400, 400, 0]);
        let mut sink = NullSink::default();
        let mut log = Vec::new();
        let mut f = frame(12.0, 1000);
        r.route_logged(&f, &[engaged(0)], &regs(), &mut sink, &mut log);
        assert_eq!(plays(&log), 1, "tick 10 + regiment 0 is variant 0");
        f.tick = Tick(11);
        f.now_ms = 5000;
        r.route_logged(&f, &[engaged(0)], &regs(), &mut sink, &mut log);
        assert_eq!(drops(&log), [(SoundEvent::Clash, DropReason::NoSample)]);
        assert_eq!(sink.plays.len(), 1);
    }

    #[test]
    fn the_ninth_play_of_a_frame_is_dropped_for_the_cap() {
        let mut set = set();
        set.max_voices = 64;
        set.events.get_mut(&SoundEvent::Death).unwrap().max_voices = 64;
        let mut r = EventRouter::new(&set, &Registry::new());
        let mut sink = NullSink::default();
        let mut log = Vec::new();
        let deaths: Vec<BattleEvent> = (0..10).map(|i| died(i, 0, [100.0, 100.0])).collect();
        r.route_logged(&frame(12.0, 1000), &deaths, &regs(), &mut sink, &mut log);
        assert_eq!(sink.plays.len(), MAX_PLAYS_PER_FRAME);
        assert_eq!(
            drops(&log),
            [(SoundEvent::Death, DropReason::FrameCap); 2],
            "the two past the eighth"
        );
    }

    #[test]
    fn the_mix_is_reported_first_and_when_a_gain_moves() {
        let mut r = router();
        let mut sink = NullSink::default();
        let mut log = Vec::new();
        let mut f = frame(12.0, 1000);
        r.route_logged(&f, &[], &regs(), &mut sink, &mut log);
        assert_eq!(log.len(), 1, "the first frame");
        r.route_logged(&f, &[], &regs(), &mut sink, &mut log);
        assert_eq!(log.len(), 1, "nothing moved");
        // One engaged soldier of a hundred moves the roar by 0.0075: under
        // the step. Two more carry it over.
        f.engaged = 1;
        r.route_logged(&f, &[], &regs(), &mut sink, &mut log);
        assert_eq!(log.len(), 1);
        f.engaged = 3;
        r.route_logged(&f, &[], &regs(), &mut sink, &mut log);
        assert_eq!(log.len(), 2);
        let RouteDecision::Mix {
            zoom,
            engaged,
            near,
            effects_gain,
            roar_gain,
            ..
        } = log[1]
        else {
            panic!("{:?}", log[1]);
        };
        assert_eq!((zoom, engaged), (12.0, 3));
        assert_eq!(near, effects_gain);
        assert!((roar_gain - 0.03 * (1.0 - 0.5 * near)).abs() < 1e-6);
        // A reset starts a new battle: its first frame reports again.
        r.reset(&mut sink);
        r.route_logged(&f, &[], &regs(), &mut sink, &mut log);
        assert_eq!(log.len(), 3);
    }

    #[test]
    fn reset_clears_the_limits_and_stops_the_sink() {
        let mut r = router();
        let mut sink = NullSink::default();
        r.route(&frame(12.0, 1000), &[engaged(0)], &regs(), &mut sink);
        r.reset(&mut sink);
        assert_eq!(sink.stops, 1);
        assert_eq!(r.live_voices(1000), 0);
        r.route(&frame(12.0, 1010), &[engaged(0)], &regs(), &mut sink);
        assert_eq!(sink.plays.len(), 2, "the interval was forgotten");
    }
}
