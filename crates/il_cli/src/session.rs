//! `SessionCore`: one battle that is being played and recorded (T4-020,
//! TDD §15 and §19).
//!
//! This is the single implementation of how a command is stamped, in what
//! order a tick's commands are fed, and what a recording holds. `il_cli
//! play`, `autoresolve` and, through `il_app::session::BattleSession`, the
//! application all step a battle through it, so a battle an agent plays over
//! the protocol is recorded exactly as one a person plays in the window.
//!
//! What only a window needs (the wall-clock accumulator, speed and pause,
//! the local player, a playback's expected hashes, the event ring, the
//! corpses) stays in `BattleSession`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::Context;
use il_core::{PlayerId, StateHash, Tick};
use il_data::Registries;
use il_save::{BattleSave, Replay, SaveError, SaveKind};
use il_sim_battle::{
    BattlePhase, BattleSetup, BattleWorld, Command, CommandKind, RestoreError, SNAPSHOT_VERSION,
    Scenario, ScriptedCommands, Snapshot, StageObserver, StepOutput,
};

use crate::codes;
use crate::output::{CliError, ExitClass};

use crate::autoresolve::{AiPlayers, engine_feed};

/// A battle, the commands waiting for their tick, and the recording so far.
pub struct SessionCore {
    pub world: BattleWorld,
    /// Ticks between a command being given and the tick it runs in, on top
    /// of the one tick every command waits (0 until there is a network).
    input_delay: u32,
    /// The next sequence number of each player who has queued a command.
    seqs: BTreeMap<PlayerId, u16>,
    /// Commands queued and not yet fed, stamped for the tick they run in.
    pending: Vec<Command>,
    /// The scenario's scripted stream, fed tick by tick (T1-081).
    script: ScriptedCommands,
    /// Players whose sides go to the engine AI at tick 1 (`--ai`, T2-081).
    ai_players: Vec<PlayerId>,
    /// Every command handed to the sim, in order: the replay (T2-101).
    command_log: Vec<Command>,
    /// Every command the engine AI produced (`StepOutput.ai_commands`),
    /// kept apart from the fed ones (plan I1).
    ai_log: Vec<Command>,
    /// One state hash per completed tick.
    hashes: Vec<StateHash>,
    /// The scenario file's stem, for the names of the files written.
    stem: String,
}

/// A moment of a session to come back to (T4-022): the world, what was
/// queued and scripted then, and how long the recording was. Only the
/// session that took a mark can be rewound to it.
pub struct Mark {
    snapshot: Snapshot,
    threads: usize,
    seqs: BTreeMap<PlayerId, u16>,
    pending: Vec<Command>,
    script: ScriptedCommands,
    fed: usize,
    ai: usize,
    hashes: usize,
}

impl Mark {
    /// The tick the mark was taken at.
    pub fn tick(&self) -> Tick {
        self.snapshot.tick
    }
}

impl SessionCore {
    /// A session at the world's tick with nothing recorded. `ai_players`
    /// are handed to the engine AI at tick 1; `script` is fed tick by tick.
    pub fn new(world: BattleWorld, script: ScriptedCommands, ai_players: Vec<PlayerId>) -> Self {
        Self {
            world,
            input_delay: 0,
            seqs: BTreeMap::new(),
            pending: Vec::new(),
            script,
            ai_players,
            command_log: Vec::new(),
            ai_log: Vec::new(),
            hashes: Vec::new(),
            stem: String::from("battle"),
        }
    }

    /// A session of a scenario file as `autoresolve --ai` starts it: the
    /// players `ai` names go to the engine at tick 1. With `feed_script` the
    /// file's own commands are fed for the players that are kept; without
    /// it nothing is scripted. `seed` replaces the setup's.
    pub fn from_scenario(
        scenario: &Scenario,
        regs: Arc<Registries>,
        threads: usize,
        ai: &AiPlayers,
        seed: Option<u64>,
        feed_script: bool,
    ) -> anyhow::Result<Self> {
        let mut setup = scenario.setup.clone();
        if let Some(seed) = seed {
            setup.seed = seed;
        }
        let mut world = BattleWorld::new(&setup, regs)?;
        world.set_threads(threads.max(1));
        let (taken, kept) = engine_feed(scenario, ai);
        let script = if feed_script {
            ScriptedCommands::new(kept)
        } else {
            ScriptedCommands::default()
        };
        Ok(Self::new(world, script, taken))
    }

    /// The session that plays a recording back: the setup's world, the fed
    /// commands as the script, the AI on (plan I1). The recorded hashes are
    /// the caller's to compare.
    pub fn from_replay(
        replay: Replay,
        regs: Arc<Registries>,
        threads: usize,
    ) -> Result<(Self, Vec<StateHash>), SaveError> {
        let mut world =
            BattleWorld::new(&replay.setup, regs).map_err(|e| SaveError::Setup(e.to_string()))?;
        world.set_threads(threads.max(1));
        let core = Self::new(world, ScriptedCommands::new(replay.commands), Vec::new());
        Ok((core, replay.hashes))
    }

    /// Continues a battle save (plan I12, REQ-SAVE-006): the snapshot's
    /// world, the logs and hashes so far, the script's remainder. Every
    /// player's next sequence number follows the last one it used.
    pub fn from_save(
        save: BattleSave,
        regs: Arc<Registries>,
        threads: usize,
    ) -> Result<Self, SaveError> {
        let snapshot =
            Snapshot::from_bytes(&save.snapshot).map_err(|e| SaveError::Decode(e.to_string()))?;
        let mut world =
            BattleWorld::restore(&snapshot, regs).map_err(|e| SaveError::Decode(e.to_string()))?;
        world.set_threads(threads.max(1));
        let mut core = Self::new(world, ScriptedCommands::new(save.script), Vec::new());
        for c in &save.replay.commands {
            let next = c.seq.wrapping_add(1);
            let seq = core.seqs.entry(c.player).or_insert(0);
            *seq = (*seq).max(next);
        }
        core.command_log = save.replay.commands;
        core.ai_log = save.replay.ai_commands;
        core.hashes = save.replay.hashes;
        core.stem = save.scenario_stem;
        Ok(core)
    }

    /// Names the files this session writes after the scenario.
    #[must_use]
    pub fn with_stem(mut self, stem: impl Into<String>) -> Self {
        self.stem = stem.into();
        self
    }

    pub fn stem(&self) -> &str {
        &self.stem
    }

    /// The tick a command given now runs in: the next one, plus the input
    /// delay.
    pub fn target_tick(&self) -> Tick {
        Tick(self.world.tick().0 + 1 + self.input_delay)
    }

    /// Queues a command of `player` for [`target_tick`](Self::target_tick)
    /// with the player's next sequence number, and returns it as stamped.
    /// The sim judges it when that tick is stepped (SIM-CMD-001).
    pub fn queue(&mut self, player: PlayerId, kind: CommandKind) -> Command {
        let seq = self.seqs.entry(player).or_insert(0);
        let command = Command {
            tick: Tick(self.world.tick().0 + 1 + self.input_delay),
            player,
            seq: *seq,
            kind,
        };
        *seq = seq.wrapping_add(1);
        self.pending.push(command.clone());
        command
    }

    /// Starts every player's sequence numbers above the ones the script
    /// still holds for it, so a queued command and a scripted one never
    /// share `(player, seq)`: `il_cli play` names a rejected command by
    /// that pair.
    pub fn number_after_script(&mut self) {
        for c in self.script.remaining_commands() {
            let next = c.seq.wrapping_add(1);
            let seq = self.seqs.entry(c.player).or_insert(0);
            *seq = (*seq).max(next);
        }
    }

    /// Steps one tick. The tick's commands are fed in this order: the
    /// queued ones due, the script's, and at tick 1 one `TransferControl`
    /// per player handed to the engine AI, issued as the engine so that
    /// ownership passes (T2-081, SIM-CMD-002). Everything fed, everything
    /// the AI produced and the tick's hash join the recording.
    pub fn step(&mut self, observer: &mut dyn StageObserver) -> StepOutput {
        let next = self.world.tick().next();
        let (mut now, later): (Vec<Command>, Vec<Command>) =
            self.pending.drain(..).partition(|c| c.tick <= next);
        self.pending = later;
        now.extend(self.script.take_for(next));
        if next == Tick(1) {
            now.extend(self.hand_overs());
        }
        self.command_log.extend(now.iter().cloned());
        let out = self.world.step_observed(&now, observer);
        // Networking Spec §2.7: the AI's commands for the next tick are
        // kept apart from the fed ones (T2-101, plan I1).
        self.ai_log.extend(out.ai_commands.iter().cloned());
        self.hashes.push(out.hash);
        out
    }

    /// The tick-1 commands that hand `ai_players` to the engine AI, issued
    /// as the engine so that ownership passes (SIM-CMD-002).
    fn hand_overs(&self) -> impl Iterator<Item = Command> + '_ {
        self.ai_players
            .iter()
            .enumerate()
            .map(|(seq, from)| Command {
                tick: Tick(1),
                player: PlayerId::ENGINE_AI,
                seq: seq as u16,
                kind: CommandKind::TransferControl {
                    from: *from,
                    to: PlayerId::ENGINE_AI,
                },
            })
    }

    /// Whether the battle has ended (SIM-FLOW-010: nothing moves after).
    pub fn ended(&self) -> bool {
        self.world.phase() == BattlePhase::Ended
    }

    /// The recording so far (T2-101); `None` for a world without a setup.
    pub fn replay(&self) -> Option<Replay> {
        Some(Replay {
            setup: self.world.setup()?.clone(),
            commands: self.command_log.clone(),
            ai_commands: self.ai_log.clone(),
            hashes: self.hashes.clone(),
            checkpoints: Vec::new(),
            ended_tick: self.ended().then(|| self.world.tick().0),
        })
    }

    /// A battle save of this moment for `local`'s seat (plan I12); `None`
    /// without a setup.
    pub fn save(&self, local: PlayerId) -> Option<BattleSave> {
        Some(BattleSave {
            snapshot: self.world.snapshot().to_bytes(),
            replay: self.replay()?,
            script: self.script.remaining_commands().to_vec(),
            local_player: local,
            scenario_stem: self.stem.clone(),
        })
    }

    /// A battle save of this moment that stands on its own (T4-022): beside
    /// the script's remainder it carries, as scripted commands, what is
    /// queued and not yet fed and, at tick 0, the hand-overs to the engine
    /// AI. A session rebuilt from it, here or in the application, is fed
    /// what this one would have been fed.
    pub fn file_save(&self, local: PlayerId) -> Option<BattleSave> {
        let mut save = self.save(local)?;
        save.script.extend(self.pending.iter().cloned());
        if self.world.tick() == Tick::ZERO {
            save.script.extend(self.hand_overs());
        }
        Some(save)
    }

    /// The session as a scenario file (T4-022): the setup with every
    /// command fed so far, the tick-1 hand-overs among them, so that
    /// `il_cli run` on it steps to this session's hashes. `None` for a
    /// world without a setup.
    pub fn scenario(&self) -> Option<Scenario> {
        Some(Scenario {
            setup: self.world.setup()?.clone(),
            commands: self.command_log.clone(),
            determinism: None,
        })
    }

    /// This moment, to [`rewind`](Self::rewind) to.
    pub fn mark(&self) -> Mark {
        Mark {
            snapshot: self.world.snapshot(),
            threads: self.world.threads(),
            seqs: self.seqs.clone(),
            pending: self.pending.clone(),
            script: self.script.clone(),
            fed: self.command_log.len(),
            ai: self.ai_log.len(),
            hashes: self.hashes.len(),
        }
    }

    /// Goes back to a mark this session took: the world, the queued and
    /// scripted commands and the sequence numbers as they were, and the
    /// recording cut back to that tick, so that what is recorded afterwards
    /// holds only the branch that was kept. A restored world runs
    /// single-threaded (TDD §4.3); the mark's thread count is put back.
    pub fn rewind(&mut self, mark: &Mark) -> Result<(), RestoreError> {
        let mut world = BattleWorld::restore(&mark.snapshot, self.world.registries().clone())?;
        world.set_threads(mark.threads.max(1));
        self.world = world;
        self.seqs.clone_from(&mark.seqs);
        self.pending.clone_from(&mark.pending);
        self.script.clone_from(&mark.script);
        self.command_log.truncate(mark.fed);
        self.ai_log.truncate(mark.ai);
        self.hashes.truncate(mark.hashes);
        Ok(())
    }

    /// The players handed to the engine AI at tick 1.
    pub fn ai_players(&self) -> &[PlayerId] {
        &self.ai_players
    }

    /// The scripted commands not yet fed.
    pub fn scripted(&self) -> &[Command] {
        self.script.remaining_commands()
    }

    /// Commands queued and not yet fed.
    pub fn pending(&self) -> &[Command] {
        &self.pending
    }

    /// The commands fed to the sim so far.
    pub fn command_log(&self) -> &[Command] {
        &self.command_log
    }

    /// The commands the engine AI produced so far.
    pub fn ai_log(&self) -> &[Command] {
        &self.ai_log
    }

    /// One hash per completed tick.
    pub fn hashes(&self) -> &[StateHash] {
        &self.hashes
    }
}

/// `<dir>/<stem>-<YYYYMMDD-HHMMSS>.ilrp`.
pub fn replay_path(dir: &Path, stem: &str, now: SystemTime) -> PathBuf {
    let stem = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    dir.join(format!(
        "{stem}-{}.{}",
        il_save::file_stamp(now),
        il_save::REPLAY_EXTENSION
    ))
}

/// `<stem>: <sides> sides, <soldiers> soldiers` for a file's header.
pub fn summary(stem: &str, setup: &BattleSetup) -> String {
    let soldiers: u32 = setup
        .sides
        .iter()
        .flat_map(|s| s.regiments.iter().map(|r| u32::from(r.total())))
        .sum();
    format!("{stem}: {} sides, {soldiers} soldiers", setup.sides.len())
}

/// Writes a replay to `path` under a header with this `summary`.
pub fn write_replay_file(
    path: &Path,
    regs: &Registries,
    replay: &Replay,
    summary: String,
) -> anyhow::Result<()> {
    let header = il_save::header_for(
        regs,
        SaveKind::Replay,
        il_save::REPLAY_VERSION,
        Some(replay.ticks()),
        summary,
    );
    il_save::write(path, &header, &replay.to_bytes())
        .with_context(|| format!("writing the replay {}", path.display()))
}

/// Writes a replay under `dir`, named after `stem` and the time; returns
/// the file written.
// The wall clock names the file and nothing else: it never reaches the sim.
#[allow(clippy::disallowed_methods)]
pub fn write_replay(
    dir: &Path,
    stem: &str,
    regs: &Registries,
    replay: &Replay,
) -> anyhow::Result<PathBuf> {
    let path = replay_path(dir, stem, SystemTime::now());
    write_replay_file(&path, regs, replay, summary(stem, &replay.setup))?;
    Ok(path)
}

/// Writes a battle save to `path`.
pub fn write_save(path: &Path, regs: &Registries, save: &BattleSave) -> anyhow::Result<()> {
    let header = il_save::header_for(
        regs,
        SaveKind::Battle,
        SNAPSHOT_VERSION,
        Some(save.replay.ticks()),
        summary(&save.scenario_stem, &save.replay.setup),
    );
    il_save::write(path, &header, &save.to_bytes())
        .with_context(|| format!("writing the save {}", path.display()))
}

/// Reads a battle save written by this build with the loaded content
/// (`.ilsv`): the application's quick save, or a play session's snapshot.
pub fn read_save(path: &Path, regs: &Registries) -> anyhow::Result<BattleSave> {
    let refuse = |code, message: String| -> anyhow::Error {
        CliError::new(ExitClass::Stopped, code, message)
            .file(path)
            .into()
    };
    let file = match il_save::read(path) {
        Ok(file) => file,
        // A file that is not there, or cannot be read, is the path's fault.
        Err(e @ SaveError::Io(_)) => {
            return Err(anyhow::Error::new(e).context(format!("reading {}", path.display())));
        }
        Err(e) => return Err(refuse(codes::NOT_A_SAVE, e.to_string())),
    };
    if file.header.kind != SaveKind::Battle {
        return Err(refuse(
            codes::NOT_A_SAVE,
            format!("this file is a {:?}, not a battle save", file.header.kind),
        ));
    }
    if file.header.schema_version != SNAPSHOT_VERSION {
        return Err(refuse(
            codes::NOT_A_SAVE,
            format!(
                "save format version {} (this build reads {SNAPSHOT_VERSION})",
                file.header.schema_version
            ),
        ));
    }
    if !il_save::content_matches(&file.header, regs) {
        return Err(refuse(
            codes::CONTENT_DIFFERS,
            format!(
                "the loaded content differs from the content that wrote the save (mods {:?})",
                file.header.mods
            ),
        ));
    }
    BattleSave::from_bytes(&file.body).map_err(|e| refuse(codes::NOT_A_SAVE, e.to_string()))
}

/// Writes a scenario file: `note` as a first comment line, the setup, and
/// the commands one to a line. The file is JSON under a comment, which the
/// scenario reader takes (Modding SDK §4.13). A setup member that is unset
/// is left out, as an author leaves it out: the scenario schema has no
/// null for one.
pub fn write_scenario_file(path: &Path, scenario: &Scenario, note: &str) -> anyhow::Result<()> {
    fn without_nulls(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.retain(|_, v| !v.is_null());
                map.values_mut().for_each(without_nulls);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(without_nulls),
            _ => {}
        }
    }
    let mut setup = serde_json::to_value(&scenario.setup)?;
    without_nulls(&mut setup);
    let setup = serde_json::to_string_pretty(&setup)?;
    let open = setup
        .strip_suffix("\n}")
        .context("a setup serialises as an object")?;
    let mut text = format!("// {note}\n{open},\n  \"commands\": [");
    for (i, command) in scenario.commands.iter().enumerate() {
        text.push_str(if i == 0 { "\n    " } else { ",\n    " });
        text.push_str(&serde_json::to_string(command)?);
    }
    text.push_str(if scenario.commands.is_empty() {
        "]\n}\n"
    } else {
        "\n  ]\n}\n"
    });
    std::fs::write(path, text).with_context(|| format!("writing the scenario {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_sim_battle::NoopObserver;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn replay_paths_carry_the_stem_and_the_stamp() {
        let at = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let p = replay_path(Path::new("replays"), "my scenario/x", at);
        assert_eq!(
            p,
            PathBuf::from("replays").join("my_scenario_x-20231114-221320.ilrp")
        );
    }

    fn empty() -> SessionCore {
        let world = BattleWorld::empty(42, Arc::new(Registries::default()), BattlePhase::Battle);
        SessionCore::new(world, ScriptedCommands::default(), Vec::new())
    }

    /// SIM-CMD-001: a command runs in the tick after the one it was given
    /// in, and each player counts its own sequence.
    #[test]
    fn commands_are_stamped_for_the_next_tick_per_player() {
        let mut s = empty();
        let a = s.queue(PlayerId(0), CommandKind::Pause);
        let b = s.queue(PlayerId(1), CommandKind::Pause);
        let c = s.queue(PlayerId(0), CommandKind::Pause);
        assert_eq!((a.tick, a.seq), (Tick(1), 0));
        assert_eq!((b.tick, b.seq), (Tick(1), 0));
        assert_eq!((c.tick, c.seq), (Tick(1), 1));
        assert_eq!(s.pending().len(), 3);
        let out = s.step(&mut NoopObserver);
        assert!(out.rejected.is_empty(), "{:?}", out.rejected);
        assert!(s.pending().is_empty());
        assert_eq!(s.command_log(), [a, b, c]);
        assert_eq!(s.hashes(), [out.hash]);
        let d = s.queue(PlayerId(0), CommandKind::Pause);
        assert_eq!((d.tick, d.seq), (Tick(2), 2));
    }

    #[test]
    fn numbering_after_the_script_never_reuses_a_scripted_pair() {
        let scripted = |tick, seq| Command {
            tick: Tick(tick),
            player: PlayerId(0),
            seq,
            kind: CommandKind::Pause,
        };
        let world = BattleWorld::empty(42, Arc::new(Registries::default()), BattlePhase::Battle);
        let script = ScriptedCommands::new(vec![scripted(1, 0), scripted(5, 7)]);
        let mut s = SessionCore::new(world, script, Vec::new());
        s.number_after_script();
        assert_eq!(s.queue(PlayerId(0), CommandKind::Pause).seq, 8);
        assert_eq!(s.queue(PlayerId(1), CommandKind::Pause).seq, 0);
    }
}
