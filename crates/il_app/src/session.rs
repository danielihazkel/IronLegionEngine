//! `BattleSession`: the fixed-step accumulator around one `BattleWorld`
//! (SAD §6.1, TDD §15, REQ-SIM-031).
//!
//! Speed multipliers scale the accumulator, never the tick length. Pause sets
//! the multiplier to zero and is also recorded as a `Pause` command so replays
//! and peers see it (SIM-DET-008). Events and rejected commands are routed
//! to a ring the developer panel shows (T1-070 routing stub; audio subscribes
//! in its phase).
//!
//! The battle itself, the commands waiting for their tick and the recording
//! (what was fed, what the engine AI produced, every tick's hash; T2-101,
//! plan I1) are an [`il_cli::session::SessionCore`] (T4-020), the same one
//! `il_cli play` and `autoresolve` step, so a command is stamped and a battle
//! recorded in one place. The session derefs to it: `session.world`,
//! `hashes()`, `replay()` are the core's. What is here is what a window
//! adds: the wall clock, speed and pause, the local player, a playback's
//! expected hashes, the event ring and the corpses.

use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use il_cli::session::SessionCore;
use il_core::{PlayerId, Scalar, StateHash, TICK_SECONDS, Tick};
use il_data::Registries;
use il_render::Corpse;
use il_save::{BattleSave, Replay, SaveError};
use il_sim_battle::{
    BattleEvent, BattlePhase, BattleSetup, BattleWorld, CommandKind, NoopObserver,
    ScriptedCommands, StageObserver, StepOutput,
};
use il_ui::EventLine;

use crate::audio_log::AudioTap;

/// Wall seconds per simulation tick, as the accumulator's type.
pub const TICK: f64 = TICK_SECONDS as f64;

/// The sim never runs more than this many ticks in one frame; beyond it the
/// sim visibly slows instead of spiralling (`app.max_catchup_ticks`).
pub const MAX_CATCHUP_TICKS: u32 = 4;

/// Events kept for the developer panel.
pub const EVENT_RING: usize = 256;

/// Live play, or the watch-only playback of a recording (plan decision 18).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionMode {
    Live,
    Replay {
        /// The recorded hash per tick, tick 1 first.
        expected: Vec<StateHash>,
        /// The first tick whose hash differed from the recording.
        mismatch: Option<Tick>,
    },
}

pub struct BattleSession {
    /// The battle, the queued commands and the recording (T4-020).
    core: SessionCore,
    accumulator: f64,
    speed: f32,
    paused: bool,
    local_player: PlayerId,
    /// The last `EVENT_RING` events and rejections, oldest first.
    events: VecDeque<EventLine>,
    /// Lines ever pushed to `events` (the sim thread sends the new ones,
    /// T3-032).
    lines_pushed: u64,
    /// Fallen soldiers kept for `combat.corpse_ticks` (T2-022, SIM-CORE-008).
    corpses: Vec<Corpse>,
    /// The result carried by `Ended` (T2-070); the sim stops stepping then.
    result: Option<il_sim_battle::BattleResult>,
    mode: SessionMode,
    /// The sound log of a run with no window (T4-033): told every tick.
    audio_tap: Option<Box<AudioTap>>,
}

impl Deref for BattleSession {
    type Target = SessionCore;

    fn deref(&self) -> &SessionCore {
        &self.core
    }
}

impl DerefMut for BattleSession {
    fn deref_mut(&mut self) -> &mut SessionCore {
        &mut self.core
    }
}

impl BattleSession {
    pub fn new(
        world: BattleWorld,
        local_player: PlayerId,
        script: ScriptedCommands,
        ai_players: Vec<PlayerId>,
    ) -> Self {
        Self::over(SessionCore::new(world, script, ai_players), local_player)
    }

    /// The window's half around a core, with the setup check's soft
    /// findings opening the event ring (T3-040).
    fn over(core: SessionCore, local_player: PlayerId) -> Self {
        let warnings: Vec<String> = core
            .world
            .setup_warnings()
            .iter()
            .map(|w| format!("setup warning: {w}"))
            .collect();
        let mut session = Self {
            core,
            accumulator: 0.0,
            speed: 1.0,
            paused: false,
            local_player,
            events: VecDeque::with_capacity(EVENT_RING),
            lines_pushed: 0,
            corpses: Vec::new(),
            result: None,
            mode: SessionMode::Live,
            audio_tap: None,
        };
        for text in warnings {
            session.push_event(Tick::ZERO, text);
        }
        session
    }

    /// Hands every tick stepped from here on, with its events, to `tap`
    /// (`--audio-log` with no window, T4-033).
    pub fn set_audio_tap(&mut self, tap: AudioTap) {
        self.audio_tap = Some(Box::new(tap));
    }

    /// Takes the tap back, to end its log.
    pub fn take_audio_tap(&mut self) -> Option<AudioTap> {
        self.audio_tap.take().map(|tap| *tap)
    }

    /// Names the replay file after the scenario.
    pub fn with_stem(mut self, stem: impl Into<String>) -> Self {
        self.core = self.core.with_stem(stem);
        self
    }

    pub fn scenario_stem(&self) -> &str {
        self.core.stem()
    }

    /// Playback of a recording (plan decision 18): the setup's world, the
    /// fed commands as the script, the AI on (plan I1), no local commands.
    pub fn from_replay(
        replay: Replay,
        regs: Arc<Registries>,
        threads: usize,
    ) -> Result<Self, SaveError> {
        let (core, expected) = SessionCore::from_replay(replay, regs, threads)?;
        let mut s = Self::over(core, PlayerId(0));
        s.mode = SessionMode::Replay {
            expected,
            mismatch: None,
        };
        Ok(s)
    }

    /// Continues a battle save (plan I12, REQ-SAVE-006): the snapshot's
    /// world, the logs and hashes so far, the script's remainder.
    pub fn from_save(
        save: BattleSave,
        regs: Arc<Registries>,
        threads: usize,
    ) -> Result<Self, SaveError> {
        let local_player = save.local_player;
        Ok(Self::over(
            SessionCore::from_save(save, regs, threads)?,
            local_player,
        ))
    }

    pub fn mode(&self) -> &SessionMode {
        &self.mode
    }

    pub fn is_replay(&self) -> bool {
        matches!(self.mode, SessionMode::Replay { .. })
    }

    /// Playback: every recorded tick has been stepped.
    pub fn replay_finished(&self) -> bool {
        match &self.mode {
            SessionMode::Replay { expected, .. } => self.core.hashes().len() >= expected.len(),
            SessionMode::Live => false,
        }
    }

    /// Playback: the first tick that disagreed with the recording.
    pub fn replay_mismatch(&self) -> Option<Tick> {
        match &self.mode {
            SessionMode::Replay { mismatch, .. } => *mismatch,
            SessionMode::Live => None,
        }
    }

    /// The recording so far (T2-101); `None` for a world without a setup.
    pub fn replay(&self) -> Option<Replay> {
        self.core.replay()
    }

    /// A battle save of this moment (plan I12); `None` without a setup.
    pub fn save(&self) -> Option<BattleSave> {
        self.core.save(self.local_player)
    }

    /// The battle as a campaign's save holds it (T5-041): beside `save`,
    /// what is queued and not yet fed and, before the first tick, the
    /// hand-overs to the engine, so that a battle saved in its first
    /// frame keeps the sides the engine commands.
    pub fn file_save(&self) -> Option<BattleSave> {
        self.core.file_save(self.local_player)
    }

    /// The setup the world was built from (Rematch, T2-091).
    #[allow(dead_code, reason = "the result screen's Rematch arrives with T2-091")]
    pub fn setup(&self) -> Option<&BattleSetup> {
        self.world.setup()
    }

    /// The battle's result once the phase is Ended (T2-070).
    pub fn result(&self) -> Option<&il_sim_battle::BattleResult> {
        self.result.as_ref()
    }

    /// A line for the developer panel (quick save and load notes, T2-101).
    pub fn note(&mut self, text: String) {
        let tick = self.world.tick();
        self.push_event(tick, text);
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Sets the speed multiplier and records it as a command (`mult_x100`).
    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed.max(0.0);
        let mult_x100 = (self.speed * 100.0).round().clamp(0.0, f32::from(u16::MAX)) as u16;
        self.queue(CommandKind::SetSpeed { mult_x100 });
    }

    pub fn local_player(&self) -> PlayerId {
        self.local_player
    }

    /// The first side the local player owns: whose fog of war the window
    /// shows (T2-060); `None` for a spectator.
    pub fn observer_side(&self) -> Option<u8> {
        self.world
            .view()
            .sides()
            .iter()
            .position(|s| s.player == self.local_player)
            .map(|i| i as u8)
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Pauses or resumes; the `Pause` command is recorded either way.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.queue(CommandKind::Pause);
    }

    /// Queues a command from the local player for the next tick (the
    /// core stamps it). A playback accepts none (the recording is the only
    /// input).
    pub fn queue(&mut self, kind: CommandKind) {
        if self.is_replay() {
            return;
        }
        self.core.queue(self.local_player, kind);
    }

    /// Advances wall time by `dt` seconds and steps the sim zero or more
    /// times. Returns one `StepOutput` per tick stepped.
    #[allow(dead_code, reason = "headless convenience; the app always profiles")]
    pub fn advance(&mut self, dt: f64) -> Vec<StepOutput> {
        self.advance_with(dt, &mut NoopObserver)
    }

    /// [`advance`](Self::advance) with a stage observer (the profiler).
    pub fn advance_with(&mut self, dt: f64, observer: &mut dyn StageObserver) -> Vec<StepOutput> {
        let mult = if self.paused {
            0.0
        } else {
            f64::from(self.speed)
        };
        self.accumulator += dt.max(0.0) * mult;
        let cap = TICK * f64::from(MAX_CATCHUP_TICKS);
        if self.accumulator > cap {
            self.accumulator = cap;
        }
        let mut outputs = Vec::new();
        // SIM-FLOW-010 (T2-070): nothing moves after the end; a playback
        // stops at the recording's end (plan I14).
        while self.accumulator >= TICK
            && self.world.phase() != BattlePhase::Ended
            && !self.replay_finished()
        {
            outputs.push(self.step_once(observer));
            self.accumulator -= TICK;
        }
        if self.world.phase() == BattlePhase::Ended || self.replay_finished() {
            self.accumulator = 0.0;
        }
        outputs
    }

    /// Steps tick by tick, off the clock, until the battle stands at `tick`
    /// (T4-030: a capture is of a tick, not of a moment). Stops early when
    /// the battle ends or a playback runs out; returns the tick reached.
    /// The commands, the corpses and the hashes are those of a battle played
    /// to that tick, since every tick goes through the same `step_once`.
    pub fn step_headless_to(&mut self, tick: Tick) -> Tick {
        while self.world.tick() < tick
            && self.world.phase() != BattlePhase::Ended
            && !self.replay_finished()
        {
            self.step_once(&mut NoopObserver);
        }
        self.accumulator = 0.0;
        self.world.tick()
    }

    fn step_once(&mut self, observer: &mut dyn StageObserver) -> StepOutput {
        let next = self.world.tick().next();
        let index = self.core.hashes().len();
        // The core feeds the tick's commands and records the tick (T4-020).
        let out = self.core.step(observer);
        if let SessionMode::Replay { expected, mismatch } = &mut self.mode
            && mismatch.is_none()
            && expected.get(index).is_some_and(|h| *h != out.hash)
        {
            *mismatch = Some(next);
        }
        self.route_events(next, &out);
        if let Some(tap) = self.audio_tap.as_mut() {
            tap.tick(&self.core.world, &out.events);
        }
        out
    }

    /// Event routing (SAD §6.1): every event goes to the developer ring;
    /// `SoldierDied` also leaves a corpse (audio subscribes in its phase).
    fn route_events(&mut self, tick: Tick, out: &StepOutput) {
        let corpse_ticks = u32::from(self.world.registries().rules.combat.corpse_ticks);
        self.corpses
            .retain(|c| tick.0.saturating_sub(c.died.0) < corpse_ticks);
        for e in &out.events {
            if let BattleEvent::Ended { result } = e {
                self.result = Some((**result).clone());
            }
            if let BattleEvent::SoldierDied {
                id, regiment, pos, ..
            } = e
                && corpse_ticks > 0
                && let Some(row) = self.world.view().regiment(*regiment)
            {
                let regs = self.world.registries();
                self.corpses.push(Corpse {
                    id: *id,
                    pos: [pos.x.to_f32_render(), pos.y.to_f32_render()],
                    side: row.side,
                    sprite_set: regs.units.get(row.unit).sprite_set().index() as u16,
                    facing8: row.anchor_facing.to_facing8(),
                    died: tick,
                });
            }
            self.push_event(tick, format!("{e:?}"));
        }
        for (c, reason) in &out.rejected {
            self.push_event(
                tick,
                format!("rejected seq {} {:?}: {reason:?}", c.seq, c.kind),
            );
        }
    }

    fn push_event(&mut self, tick: Tick, text: String) {
        if self.events.len() == EVENT_RING {
            self.events.pop_front();
        }
        self.events.push_back(EventLine { tick, text });
        self.lines_pushed += 1;
    }

    /// Lines ever routed to the ring (T3-032): the last
    /// `lines_pushed - sent` lines of `events` are new since `sent`.
    pub fn lines_pushed(&self) -> u64 {
        self.lines_pushed
    }

    /// Routed events, oldest first.
    pub fn events(&self) -> &VecDeque<EventLine> {
        &self.events
    }

    /// Corpses still on the ground (T2-022).
    pub fn corpses(&self) -> &[Corpse] {
        &self.corpses
    }

    /// Interpolation factor for rendering: how far into the next tick wall
    /// time has advanced, in `[0, 1)`.
    #[allow(dead_code, reason = "consumed by build_snapshot from T1-052")]
    pub fn alpha(&self) -> f32 {
        (self.accumulator / TICK).clamp(0.0, 0.999_999) as f32
    }

    /// Wall seconds banked toward the next tick (T3-032: the frame clock).
    pub fn accumulator(&self) -> f64 {
        self.accumulator
    }

    /// How fast wall time feeds the accumulator now: the speed, or 0 while
    /// paused, after the end and at a playback's end (T3-032).
    pub fn multiplier(&self) -> f64 {
        if self.paused || self.world.phase() == BattlePhase::Ended || self.replay_finished() {
            0.0
        } else {
            f64::from(self.speed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_data::Registries;
    use il_sim_battle::BattlePhase;
    use std::path::Path;
    use std::sync::Arc;

    fn session() -> BattleSession {
        let world = BattleWorld::empty(42, Arc::new(Registries::default()), BattlePhase::Battle);
        BattleSession::new(world, PlayerId(0), ScriptedCommands::default(), Vec::new())
    }

    #[test]
    fn steps_once_per_tick_of_wall_time() {
        let mut s = session();
        assert!(s.advance(TICK * 0.5).is_empty());
        assert_eq!(s.advance(TICK * 0.5).len(), 1);
        assert_eq!(s.world.tick(), Tick(1));
        assert_eq!(s.advance(TICK * 2.0).len(), 2);
        assert_eq!(s.world.tick(), Tick(3));
        assert_eq!(s.hashes().len(), 3);
    }

    #[test]
    fn never_more_than_max_catchup_ticks_per_frame() {
        let mut s = session();
        assert_eq!(s.advance(10.0).len() as u32, MAX_CATCHUP_TICKS);
        // The excess is dropped, not carried: the next small frame steps at most once more.
        assert!(s.advance(TICK * 0.25).is_empty());
    }

    #[test]
    fn alpha_stays_in_unit_interval() {
        let mut s = session();
        s.advance(TICK * 0.75);
        let a = s.alpha();
        assert!((0.74..0.76).contains(&a));
        s.advance(TICK * 0.25);
        assert!(s.alpha() < 0.01);
    }

    #[test]
    fn pause_stops_time_and_records_a_command() {
        let mut s = session();
        s.set_paused(true);
        assert!(s.advance(1.0).is_empty());
        s.set_paused(false);
        let out = s.advance(TICK);
        assert_eq!(out.len(), 1);
        assert!(
            out[0].rejected.is_empty(),
            "Pause is a no-op, never rejected"
        );
        let kinds: Vec<_> = s
            .command_log()
            .iter()
            .map(|c| matches!(c.kind, CommandKind::Pause))
            .collect();
        assert_eq!(kinds, vec![true, true]);
        assert!(s.command_log().windows(2).all(|w| w[0].seq < w[1].seq));
    }

    #[test]
    fn rejected_commands_and_events_land_in_the_ring() {
        let mut s = session();
        s.queue(CommandKind::Halt {
            regiments: vec![il_core::RegimentId(7)],
        });
        s.advance(TICK);
        let lines: Vec<_> = s.events().iter().map(|l| l.text.clone()).collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("CommandRejected"), "{}", lines[0]);
        assert!(lines[1].starts_with("rejected seq 0"), "{}", lines[1]);
        assert_eq!(s.events()[0].tick, Tick(1));
        for _ in 0..EVENT_RING {
            s.queue(CommandKind::Halt {
                regiments: vec![il_core::RegimentId(7)],
            });
            s.advance(TICK);
        }
        assert_eq!(s.events().len(), EVENT_RING);
    }

    fn game_regs() -> Arc<Registries> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
        il_cli::load_registries(&root).unwrap_or_else(|e| panic!("{e:#}"))
    }

    /// A session over the flagship content with one five-man regiment.
    fn game_session() -> BattleSession {
        game_session_with_ai(Vec::new())
    }

    /// [`game_session`] with these players handed to the engine at tick 1.
    fn game_session_with_ai(ai_players: Vec<PlayerId>) -> BattleSession {
        use il_data::ContentId;
        use il_sim_battle::{BattleSetup, GeneralSetup, RegimentSetup, SideSetup};
        let regs = game_regs();
        let cid = |s: &str| ContentId::new(s).unwrap();
        let setup = BattleSetup {
            map_id: cid("rome:test_field"),
            seed: 1,
            weather: Default::default(),
            time_of_day: 12,
            time_limit_ticks: 48_000,
            reveal_deployment: false,
            sides: vec![SideSetup {
                faction: cid("rome:rome"),
                player: PlayerId(0),
                deployment_zone: 0,
                general: GeneralSetup {
                    unit_type: cid("rome:general"),
                    rank: 1,
                    name_key: String::new(),
                    bodyguard: None,
                },
                regiments: vec![RegimentSetup {
                    formation: None,
                    position: Some([300.0, 150.0]),
                    facing_deg: Some(0.0),
                    ..RegimentSetup::single(1, cid("rome:hastati"), 5)
                }],
                reinforcements: vec![],
                ai_profile: None,
            }],
            victory: Default::default(),
        };
        let world = BattleWorld::new(&setup, regs).unwrap();
        BattleSession::new(world, PlayerId(0), ScriptedCommands::default(), ai_players)
    }

    /// The AI-versus-AI skirmish of the determinism corpus, as a session.
    fn skirmish_session(regs: Arc<Registries>) -> BattleSession {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/scenarios/ai_skirmish_300.json5");
        let scenario = il_cli::load_scenario(&path).unwrap();
        let world = BattleWorld::new(&scenario.setup, regs).unwrap();
        BattleSession::new(world, PlayerId(0), scenario.script(), Vec::new())
            .with_stem("ai_skirmish_300")
    }

    fn run_to(s: &mut BattleSession, tick: u32) {
        while s.world.tick().0 < tick {
            s.advance(TICK);
        }
    }

    /// T2-081: `--ai` hands the listed players' sides to the engine at
    /// tick 1 and the AI's commands join the AI log (T2-101).
    #[test]
    fn ai_players_are_transferred_at_tick_one_and_logged() {
        let mut s = game_session_with_ai(vec![PlayerId(0)]);
        let outs = s.advance(TICK * 1.5);
        assert_eq!(outs.len(), 1);
        assert!(outs[0].rejected.is_empty(), "{:?}", outs[0].rejected);
        assert!(s.command_log().iter().any(|c| matches!(
            c.kind,
            CommandKind::TransferControl {
                from: PlayerId(0),
                to: PlayerId::ENGINE_AI
            }
        )));
        assert!(
            s.world.view().sides()[0].player == PlayerId::ENGINE_AI,
            "side 0 belongs to the engine"
        );
        // Whatever tick 1's Stage 1 decided for the new side is in the AI
        // log for tick 2 (a lone regiment with nobody in sight decides nothing).
        assert_eq!(s.ai_log().len(), outs[0].ai_commands.len());
        assert!(
            s.command_log()
                .iter()
                .all(|c| c.player != PlayerId::ENGINE_AI
                    || matches!(c.kind, CommandKind::TransferControl { .. }))
        );
    }

    #[test]
    fn a_death_leaves_a_corpse_that_expires() {
        let mut s = game_session();
        let regiment = s.world.regiment_ids().next().unwrap();
        let corpse_ticks = u32::from(s.world.registries().rules.combat.corpse_ticks);
        let out = StepOutput {
            hash: s.world.hash(),
            events: vec![BattleEvent::SoldierDied {
                id: il_core::SoldierId(0),
                regiment,
                killer: None,
                pos: il_core::V2::from_f32_data(300.0, 150.0),
            }],
            rejected: Vec::new(),
            ai_commands: Vec::new(),
        };
        s.route_events(Tick(1), &out);
        assert_eq!(s.corpses().len(), 1);
        assert_eq!(s.corpses()[0].died, Tick(1));
        let empty = StepOutput {
            hash: s.world.hash(),
            events: Vec::new(),
            rejected: Vec::new(),
            ai_commands: Vec::new(),
        };
        s.route_events(Tick(corpse_ticks), &empty);
        assert_eq!(s.corpses().len(), 1, "still within corpse_ticks");
        s.route_events(Tick(corpse_ticks + 1), &empty);
        assert!(s.corpses().is_empty(), "corpse outlived corpse_ticks");
    }

    #[test]
    fn speed_scales_the_accumulator_not_the_tick() {
        let mut s = session();
        s.set_speed(2.0);
        assert_eq!(s.advance(TICK).len(), 2);
        s.set_speed(0.5);
        assert!(s.advance(TICK).is_empty());
        assert_eq!(s.advance(TICK).len(), 1);
    }

    /// T2-101 (plan I1): a recording of an AI-driven battle holds the fed
    /// commands, the AI's commands apart, one hash per tick, and verifies
    /// by re-simulation with the AI on.
    #[test]
    fn a_recording_verifies_and_a_corrupted_hash_names_its_tick() {
        let regs = game_regs();
        let mut s = skirmish_session(regs.clone());
        s.set_paused(true);
        s.set_paused(false);
        run_to(&mut s, 200);
        let replay = s.replay().expect("the world has a setup");
        assert_eq!(replay.ticks(), 200);
        assert!(replay.ended_tick.is_none());
        assert!(
            !replay.ai_commands.is_empty(),
            "two engine sides decide something in 200 ticks"
        );
        assert!(
            replay
                .commands
                .iter()
                .all(|c| c.player != PlayerId::ENGINE_AI),
            "the AI's commands are not in the fed log"
        );
        assert_eq!(
            replay
                .commands
                .iter()
                .filter(|c| matches!(c.kind, CommandKind::Pause))
                .count(),
            2
        );
        let report = il_save::verify(&replay, regs.clone(), 1).unwrap();
        assert!(report.ok(), "{report:?}");
        assert_eq!(report.ticks, 200);
        // The same recording verifies on eight threads too.
        assert!(il_save::verify(&replay, regs.clone(), 8).unwrap().ok());
        let mut broken = replay.clone();
        broken.hashes[149] = StateHash(broken.hashes[149].0 ^ 1);
        let report = il_save::verify(&broken, regs, 1).unwrap();
        let d = report.divergence.expect("divergence found");
        assert_eq!(d.tick, Tick(150));
        assert_eq!(report.ticks, 150);
    }

    /// T2-101 (plan decision 14, REQ-SAVE-006): saving at tick 400 and
    /// loading in a fresh session gives the same hashes to tick 800 as the
    /// uninterrupted run, and the loaded session's replay covers the whole
    /// battle from tick 0.
    #[test]
    fn save_and_load_keep_the_hash_sequence() {
        let regs = game_regs();
        let mut s = skirmish_session(regs.clone());
        run_to(&mut s, 400);
        let save = s.save().expect("the world has a setup");
        assert_eq!(save.replay.ticks(), 400);
        assert_eq!(save.scenario_stem, "ai_skirmish_300");
        let bytes = save.to_bytes();
        run_to(&mut s, 800);
        let uninterrupted: Vec<StateHash> = s.hashes()[400..].to_vec();

        let loaded = BattleSave::from_bytes(&bytes).unwrap();
        let mut l = BattleSession::from_save(loaded, regs.clone(), 1).unwrap();
        assert_eq!(l.world.tick(), Tick(400));
        assert_eq!(l.hashes().len(), 400);
        assert_eq!(l.scenario_stem(), "ai_skirmish_300");
        run_to(&mut l, 800);
        assert_eq!(
            l.hashes()[400..],
            uninterrupted[..],
            "the hash sequence changed across save and load"
        );
        let replay = l.replay().unwrap();
        assert_eq!(replay.ticks(), 800);
        assert!(il_save::verify(&replay, regs, 1).unwrap().ok());
    }

    /// T4-022: a battle save written by an `il_cli play` session (`snapshot`
    /// with a `path`) is one the application loads. Taken at tick 0, with a
    /// command still queued and player 1 handed to the engine AI, it
    /// continues here to the hashes of the session that wrote it.
    #[test]
    fn a_play_sessions_save_loads_and_continues_to_its_hashes() {
        use il_cli::play::{Line, Protocol};
        use serde_json::{Value, json};
        let regs = game_regs();
        let dir = std::env::temp_dir().join(format!("il_app_play_save_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("start.ilsv");
        let scenario = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/scenarios/phases_all_four.json5");
        let mut play = Protocol::new(regs.clone());
        let mut ask = |request: Value| -> Value {
            let r = serde_json::to_value(play.handle(&Line::Text(request.to_string()))).unwrap();
            assert_eq!(r["ok"], true, "{request}: {r}");
            r
        };
        ask(
            json!({ "request": "load", "scenario": scenario.to_string_lossy(), "script": true, "ai": [1] }),
        );
        ask(json!({ "request": "command", "player": 0,
            "kind": { "Deploy": { "regiment": 0, "position": [300, 120], "facing": 1.5707964, "template": null } } }));
        ask(json!({ "request": "snapshot", "name": "start", "path": file.to_string_lossy() }));
        let ticks = [1u32, 100, 250, 400];
        let hashes: Vec<String> = ticks
            .iter()
            .map(|tick| {
                let r =
                    ask(json!({ "request": "step", "until": { "tick": tick }, "events": "none" }));
                assert!(r["rejected"].as_array().unwrap().is_empty(), "{r}");
                r["hash"].as_str().unwrap().to_string()
            })
            .collect();

        let mut loaded = crate::replay_io::load_save(&file, regs.clone(), 1).unwrap();
        assert_eq!(loaded.world.tick(), Tick(0));
        assert_eq!(loaded.local_player(), PlayerId(0));
        assert_eq!(loaded.scenario_stem(), "phases_all_four");
        for (tick, hash) in ticks.iter().zip(&hashes) {
            run_to(&mut loaded, *tick);
            assert_eq!(&loaded.world.hash().to_string(), hash, "tick {tick}");
        }
        assert!(
            loaded.command_log().iter().any(|c| matches!(
                c.kind,
                CommandKind::TransferControl {
                    from: PlayerId(1),
                    ..
                }
            )),
            "the hand-over rode in the save"
        );
        let replay = loaded.replay().unwrap();
        assert!(il_save::verify(&replay, regs, 1).unwrap().ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T2-101 (plan decision 18): a playback feeds the recording, accepts
    /// no local commands, stops at the recording's end and notices a hash
    /// that differs.
    #[test]
    fn playback_replays_the_recording_and_checks_every_hash() {
        let regs = game_regs();
        let mut s = skirmish_session(regs.clone());
        run_to(&mut s, 120);
        let replay = s.replay().unwrap();
        let mut p = BattleSession::from_replay(replay.clone(), regs.clone(), 1).unwrap();
        assert!(p.is_replay());
        p.queue(CommandKind::Surrender);
        run_to(&mut p, 120);
        assert!(p.replay_finished());
        assert_eq!(p.replay_mismatch(), None);
        assert_eq!(p.hashes(), replay.hashes.as_slice());
        assert!(
            p.advance(TICK * 3.0).is_empty(),
            "stops at the recording's end"
        );
        assert!(
            p.command_log()
                .iter()
                .all(|c| !matches!(c.kind, CommandKind::Surrender)),
            "no local command in a playback"
        );
        let mut broken = replay;
        broken.hashes[59] = StateHash(broken.hashes[59].0 ^ 1);
        let mut p = BattleSession::from_replay(broken, regs, 1).unwrap();
        run_to(&mut p, 120);
        assert_eq!(p.replay_mismatch(), Some(Tick(60)));
    }
}
