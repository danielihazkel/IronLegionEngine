//! ECS resources of the battle world (TDD §4.4, Phase 0 subset).

use std::collections::BTreeSet;
use std::sync::Arc;

use bevy_ecs::prelude::*;
use il_core::hash::{Hashable, StateHasher};
use il_core::{
    EventQueue, IdAllocator, PlayerId, ProjectileId, RegimentId, RngStream, S, Scalar, SoldierId,
    StateHash, StreamId, Tick, V2, impl_hashable_fieldless_enum, impl_hashable_struct,
};
use il_data::{ContentId, MapEdge, ProjectileArc, Registries};
use serde::{Deserialize, Serialize};

use crate::combat::formulas::StatMults;
use crate::command::{Command, RejectReason};
use crate::events::BattleEvent;
use crate::interface::{BattleSetup, Weather};
use crate::map::LoadedMap;
use crate::nav::NavGrid;
use crate::spatial::SpatialGrid;

/// The tick being simulated is `tick + 1`; `tick` counts completed ticks.
/// Incremented at the start of `step` so the hash at Stage 17 covers the
/// tick just simulated (TDD §15: commands are gathered for `tick() + 1`).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct Clock {
    pub tick: Tick,
}

/// SIM-FLOW-010..017.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum BattlePhase {
    Deployment = 0,
    Battle = 1,
    Pursuit = 2,
    Ended = 3,
}
impl_hashable_fieldless_enum!(BattlePhase);

#[derive(Resource, Clone, Copy, Debug)]
pub struct Phase(pub BattlePhase);

/// One seeded stream per system (SIM-DET-001).
#[derive(Resource, Clone, Debug, Serialize, Deserialize)]
pub struct Rng {
    pub seed: u64,
    pub streams: [RngStream; StreamId::COUNT],
}

impl Rng {
    pub fn from_seed(seed: u64) -> Self {
        Self {
            seed,
            streams: StreamId::ALL.map(|id| RngStream::from_seed(seed, id)),
        }
    }

    #[inline]
    pub fn stream(&mut self, id: StreamId) -> &mut RngStream {
        &mut self.streams[id.index()]
    }

    /// Seed for `hash_draw` calls belonging to `id` (SIM-DET-002).
    #[inline]
    pub fn draw_seed(&self, id: StreamId) -> u64 {
        RngStream::draw_seed(self.seed, id)
    }
}

impl Hashable for Rng {
    fn hash_state(&self, h: &mut StateHasher) {
        for s in &self.streams {
            s.hash_state(h);
        }
    }
}

/// Id allocators plus the id-sorted entity lists every order-dependent
/// system iterates (SIM-DET-003). The lists are derived data: rebuilt on
/// restore and maintained by spawn and death.
#[derive(Resource, Debug, Default)]
pub struct Ids {
    pub soldiers: IdAllocator<SoldierId>,
    pub regiments: IdAllocator<RegimentId>,
    pub projectiles: IdAllocator<ProjectileId>,
    /// Ascending by `SoldierId`.
    pub soldier_entities: Vec<(SoldierId, Entity)>,
    /// Ascending by `RegimentId`.
    pub regiment_entities: Vec<(RegimentId, Entity)>,
}

impl Ids {
    pub fn regiment_entity(&self, id: RegimentId) -> Option<Entity> {
        self.regiment_entities
            .binary_search_by_key(&id, |(rid, _)| *rid)
            .ok()
            .map(|i| self.regiment_entities[i].1)
    }

    /// Index of a regiment in `regiment_entities` (the per-tick gate is
    /// indexed the same way).
    pub fn regiment_index(&self, id: RegimentId) -> Option<usize> {
        self.regiment_entities
            .binary_search_by_key(&id, |(rid, _)| *rid)
            .ok()
    }

    pub fn soldier_entity(&self, id: SoldierId) -> Option<Entity> {
        self.soldier_entities
            .binary_search_by_key(&id, |(sid, _)| *sid)
            .ok()
            .map(|i| self.soldier_entities[i].1)
    }
}

/// Per-tick event buffer drained at Stage 17.
#[derive(Resource, Debug, Default)]
pub struct Events(pub EventQueue<BattleEvent>);

/// Stage 9 gate (T2-020, derived per tick): one entry per regiment in
/// `Ids.regiment_entities` order. Soldiers of regiments that cannot fight
/// or have no enemy within reach skip the per-soldier target search.
#[derive(Resource, Debug, Default)]
pub struct MeleeGateRes {
    pub side: Vec<u8>,
    pub may_fight: Vec<bool>,
    pub near_enemy: Vec<bool>,
    /// Farthest soldier from the anchor, metres.
    pub extent: Vec<il_core::S>,
    /// SIM-GEN-002 (T2-043): the anchor lies within its side's living,
    /// non-routing general's aura this tick.
    pub in_aura: Vec<bool>,
    /// SIM-ABIL-005 (T2-050): each regiment's cached status multipliers.
    pub status: Vec<StatMults>,
}

impl MeleeGateRes {
    /// The status multipliers of regiment index `i` (identity when the gate
    /// has not run for it).
    pub fn status(&self, i: Option<usize>) -> StatMults {
        i.and_then(|i| self.status.get(i).copied())
            .unwrap_or_default()
    }
}

/// Stage 9 ranged gate (T2-030, derived per tick): one entry per regiment
/// in `Ids.regiment_entities` order, written by `ranged_target` and read by
/// `ranged_fire`. `blockers` lists the friendly regiments whose extent
/// circle lies within `friendly_block_dist` of a direct-fire regiment
/// (SIM-PROJ-009); empty for indirect units and non-shooters.
#[derive(Resource, Debug, Default)]
pub struct RangedGateRes {
    pub may_fire: Vec<bool>,
    pub target: Vec<Option<RegimentId>>,
    pub volley_ready: Vec<bool>,
    pub blockers: Vec<Vec<RegimentId>>,
}

/// A projectile in flight (TDD §4.3, SIM-PROJ-005; T2-030). Everything is
/// fixed at launch: the position at tick `t` is `start + (end − start) × u`
/// and the height `apex × 4u(1 − u)` with `u = (t − launch) / (land −
/// launch)`, so nothing is integrated and a restore needs no rebuild.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Projectile {
    pub id: ProjectileId,
    pub shooter: SoldierId,
    pub shooter_regiment: RegimentId,
    pub side: u8,
    pub launch_tick: Tick,
    pub land_tick: Tick,
    pub start: V2,
    pub end: V2,
    pub apex: S,
    pub arc: ProjectileArc,
    pub damage: S,
    pub pen: S,
}

impl_hashable_struct!(Projectile {
    id,
    shooter,
    shooter_regiment,
    side,
    launch_tick,
    land_tick,
    start,
    end,
    apex,
    arc,
    damage,
    pen
});

impl Projectile {
    /// Flight fraction at `tick`, clamped to `[0, 1]`.
    pub fn progress(&self, tick: Tick) -> S {
        let total = self.land_tick.0.saturating_sub(self.launch_tick.0).max(1);
        let done = tick.0.saturating_sub(self.launch_tick.0).min(total);
        S::from_i32(done as i32) / S::from_i32(total as i32)
    }

    /// Ground-plane position at flight fraction `u`.
    pub fn position_at(&self, u: S) -> V2 {
        self.start.lerp(self.end, u)
    }

    /// Height above the ground at flight fraction `u` (SIM-PROJ-005).
    pub fn height_at(&self, u: S) -> S {
        self.apex * S::from_i32(4) * u * (S::ONE - u)
    }
}

/// The live projectiles (REQ-PERF-008): one `Vec` reserved at
/// `combat.projectile_cap` and never grown past it, kept ascending by id
/// (new ids are appended, landed ones removed in place). Hashed and
/// snapshotted as state.
#[derive(Resource, Debug, Default)]
pub struct Projectiles(pub Vec<Projectile>);

/// Damage waiting for its tick (TDD §4.4 `PendingDamage`; SIM-PROJ-006,
/// SIM-PROJ-008): a landed projectile's hit applies the same tick, a
/// statistical volley's after its flight time. Queue order is state (ties
/// on `(apply_tick, target)` apply in insertion order).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub apply_tick: Tick,
    pub target: SoldierId,
    pub damage: S,
    pub shooter: SoldierId,
    pub shooter_regiment: RegimentId,
}

impl_hashable_struct!(Pending {
    apply_tick,
    target,
    damage,
    shooter,
    shooter_regiment
});

#[derive(Resource, Debug, Default)]
pub struct PendingDamage(pub Vec<Pending>);

/// Content registries; sim code reads by handle only (SAD §3 principle 7).
#[derive(Resource, Clone)]
pub struct Regs(pub Arc<Registries>);

/// The battle terrain (TDD §4.4 `Map`), built from `BattleSetup.map_id`
/// at `new` and `restore`; immutable for the whole battle.
#[derive(Resource, Clone)]
pub struct MapRes(pub Arc<LoadedMap>);

/// Soldier positions at `movement.spatial_cell`, rebuilt at Stage 6
/// (TDD §5). Stage 4 reads the previous tick's build; Stage 7 this tick's.
#[derive(Resource, Clone)]
pub struct SpatialGridRes(pub SpatialGrid<SoldierId>);

/// Regiment anchors at `movement.anchor_cell`, for AI and visibility
/// queries (TDD §5).
#[derive(Resource, Clone)]
pub struct AnchorGridRes(pub SpatialGrid<RegimentId>);

/// The nav grid derived from the map; any mutation must be followed by
/// `flow::rebuild_flow_fields` (SIM-FLOW-003) (TDD §6.1); rebuilt on restore and
/// when gates change (Phase 6).
#[derive(Resource, Clone)]
pub struct NavGridRes(pub NavGrid);

/// The path search: `Hpa` since T3-020 (`AStar` in Phases 1 and 2). Its
/// abstract graph is derived from the nav grid and the movement rules,
/// rebuilt by `rebuild_derived` (never hashed or snapshotted); a world
/// built by `empty` leaves it unbuilt and `serve_path_requests` builds it
/// on the first request (`Hpa::ensure`).
#[derive(Resource, Default)]
pub struct PathfinderRes(pub crate::hpa::Hpa);

/// SIM-FLOW-001: one escape field per side (index = side number), derived
/// from the nav grid by `flow::rebuild_flow_fields` (T2-042); never hashed
/// or snapshotted. Empty until the sides exist.
#[derive(Resource, Clone, Debug, Default)]
pub struct FlowFields {
    pub fields: Vec<crate::flow::FlowField>,
}

impl FlowFields {
    pub fn for_side(&self, side: u8) -> Option<&crate::flow::FlowField> {
        self.fields.get(usize::from(side))
    }
}

/// Regiments waiting for a path, served ascending, `paths_per_tick` per
/// tick (SIM-MOVE-005). Derived: rebuilt from `Path.requested` on restore.
#[derive(Resource, Clone, Debug, Default)]
pub struct PathRequests(pub BTreeSet<RegimentId>);

// Rules are `il_data::Rules`, read through `Regs.0.rules` (T1-023), so a
// registry swap (hot reload) carries new tunables too.

/// One entry per side of `BattleSetup.sides`, index = side number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SideState {
    /// Owner of every regiment on this side (SIM-CMD-003); changed by
    /// `TransferControl`.
    pub player: PlayerId,
    pub faction: ContentId,
    pub deployment_zone: u8,
    pub deployment_confirmed: bool,
    pub defeated: bool,
    /// SIM-FLOW-017: `Surrender` was received (T2-070).
    pub surrendered: bool,
    /// SIM-FLOW-016: reinforcement groups of the setup already spawned, in
    /// setup order (T2-070).
    pub reinforcements_spawned: u8,
    /// SIM-FLOW-001: the map edge routing soldiers run for, chosen at spawn
    /// from the deployment polygon (T2-042; `West` until then).
    pub escape_edge: MapEdge,
    /// SIM-GEN-001: the general soldier and its bodyguard regiment
    /// (T2-043; `None` until then).
    pub general: Option<SoldierId>,
    pub general_regiment: Option<RegimentId>,
    /// SIM-GEN-003: set the tick the general dies; the id above is kept for
    /// the fate computation.
    pub general_dead: bool,
}

impl SideState {
    /// Hashes the side fields SIM-DET-004 lists (`MapEdge` as its
    /// discriminant: `il_data` types cannot implement `Hashable` here).
    pub fn hash_state(&self, h: &mut StateHasher) {
        h.write_u8(self.escape_edge as u8);
        self.deployment_confirmed.hash_state(h);
        self.defeated.hash_state(h);
        self.surrendered.hash_state(h);
        h.write_u8(self.reinforcements_spawned);
        self.general.hash_state(h);
        self.general_regiment.hash_state(h);
        self.general_dead.hash_state(h);
    }
}

/// SIM-MOR-014, 025, 026, 033: a one-time morale shock. The amount is
/// resolved from `Rules` when Stage 14 applies it, so the queue carries no
/// numbers and a hot reload of `morale.json5` takes effect immediately.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ShockKind {
    /// SIM-MOR-025: an engaged regiment ordered away.
    Disengage = 0,
    /// SIM-MOR-026: charged through the frontal arc (half penalty).
    ChargedFront = 1,
    /// SIM-MOR-026: charged from the flank or rear.
    ChargedFlank = 2,
    /// SIM-MOR-014: the side's general died (halved for Shaken or worse).
    GeneralDeath = 3,
    /// SIM-MOR-033: an ally within `rout_shock_radius` routed.
    Rout = 4,
}
impl_hashable_fieldless_enum!(ShockKind);

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Shock {
    pub regiment: RegimentId,
    pub kind: ShockKind,
}
impl_hashable_struct!(Shock { regiment, kind });

/// Shocks queued for Stage 14 (`morale_tick`), applied in queue order. The
/// queue crosses the tick boundary (death queues at Stage 15), so it is
/// hashed and snapshotted (plan decision 8).
#[derive(Resource, Clone, Debug, Default)]
pub struct MoraleShocks(pub Vec<Shock>);

/// What Stage 14 did to each regiment's morale in the last tick, ascending
/// regiment id (T5-080). Notes for observers: not state. Never hashed,
/// never snapshotted, and no system reads them.
#[derive(Resource, Clone, Debug, Default)]
pub struct MoraleNotes(pub Vec<crate::morale::MoraleNote>);

#[derive(Resource, Clone, Debug, Default)]
pub struct Sides(pub Vec<SideState>);

/// SIM-FLOW-010..015 timers and verdict (T2-070; declared with the layout in
/// T2-050). Hashed and snapshotted.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleFlow {
    /// Tick the Battle phase began.
    pub battle_start: Tick,
    /// Tick the Pursuit phase began; `Tick::ZERO` before it.
    pub pursuit_start: Tick,
    /// The winning side once the phase is Ended.
    pub winner: Option<u8>,
    /// Tick the phase became Ended (T2-071); `Tick::ZERO` before.
    pub ended_at: Tick,
}
impl_hashable_struct!(BattleFlow {
    battle_start,
    pursuit_start,
    winner,
    ended_at
});

/// The setup this battle was built from; stored in snapshots so restore can
/// re-resolve content ids (TDD §4.6). `None` only for `BattleWorld::empty`.
#[derive(Resource, Clone, Debug, Default)]
pub struct SetupRes(pub Option<BattleSetup>);

/// The battle's weather as the three numbers the simulation reads
/// (SIM-WTH-001..003, T5-030): the setup's weather looked up in the game's
/// `weather.json5`. All `1` in a world without a setup, and in clear
/// weather of a game without the file (a setup that names rain or fog
/// there is refused, `SetupError::NoWeatherRules`). Derived from the setup
/// and the rules, which a snapshot carries, so it is neither hashed nor
/// stored.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct WeatherRes {
    /// SIM-WTH-001: scales every regiment's sight radius.
    pub los_mult: S,
    /// SIM-WTH-002: scales the scatter length of a shot.
    pub accuracy_penalty: S,
    /// SIM-WTH-003: scales the whole fatigue rate, recovery included.
    pub fatigue_mult: S,
}

impl Default for WeatherRes {
    fn default() -> Self {
        Self {
            los_mult: S::ONE,
            accuracy_penalty: S::ONE,
            fatigue_mult: S::ONE,
        }
    }
}

impl WeatherRes {
    /// The numbers of `weather` in `rules`; `1` each without rules.
    pub fn of(weather: Weather, rules: Option<&il_data::rules::WeatherRules>) -> Self {
        let Some(rules) = rules else {
            return Self::default();
        };
        let kind: &il_data::rules::WeatherKindRules = match weather {
            Weather::Clear => &rules.clear,
            Weather::Rain => &rules.rain,
            Weather::Fog => &rules.fog,
        };
        Self {
            los_mult: kind.los_mult,
            accuracy_penalty: kind.accuracy_penalty,
            fatigue_mult: kind.fatigue_mult,
        }
    }
}

/// Commands handed to `step`, consumed by Stage 0.
#[derive(Resource, Debug, Default)]
pub struct CommandInbox(pub Vec<Command>);

/// Rejections collected during Stage 0, returned in `StepOutput`.
#[derive(Resource, Debug, Default)]
pub struct Rejected(pub Vec<(Command, RejectReason)>);

/// Events drained at Stage 17, returned in `StepOutput`.
#[derive(Resource, Debug, Default)]
pub struct StepEvents(pub Vec<BattleEvent>);

/// Hash computed at Stage 17 of the last step (or at construction).
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LastHash(pub StateHash);

/// Worker threads the schedule runs with (`1` = single-threaded executor).
#[derive(Resource, Clone, Copy, Debug)]
pub struct ThreadCount(pub usize);
