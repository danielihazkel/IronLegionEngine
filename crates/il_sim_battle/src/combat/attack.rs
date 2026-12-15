//! Stage 10: `melee_attack` and `apply_outcomes` (T2-021; SIM-CMBT-010,
//! SIM-CMBT-011, SIM-CMBT-013..018, TDD §8.1).
//!
//! `melee_attack` runs in parallel over fighting soldiers: each one counts
//! its cooldown down and, at zero and within reach, rolls one attack with
//! `hash_draw(combat_melee, tick, id, 0)` and records an `AttackOutcome`
//! into a shared buffer. `apply_outcomes` then sorts the buffer by
//! attacker id and applies the damage in that order (SAD §8 rule 2),
//! queuing every soldier whose hp crossed zero for Stage 15.

use std::sync::Mutex;

use bevy_ecs::prelude::*;
use il_core::{RegimentId, S, Scalar, SoldierId, StreamId, hash_draw};
use il_data::{Layout, UnitCategory};

use crate::combat::formulas::{
    Arc, arc_mults, attack_arc, aura_attack_mult, braced, charge_mults, cooldown_ticks,
    experience_mult, fatigue_mults, hit_probability, melee_damage, morale_mults, terrain_charge_at,
    terrain_defence_at,
};
use crate::components::{
    Body, Combat, Facing, FatigueC, FormationState, Fsm, Health, MeleeState, Morale, MoraleState,
    Order, Pos, Rank, Regiment, Soldier, SoldierState,
};
use crate::resources::{Clock, Ids, MapRes, MeleeGateRes, Regs, Rng};

/// One attack, hit or miss (TDD §8.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackOutcome {
    pub attacker: SoldierId,
    pub target: SoldierId,
    pub hit: bool,
    pub damage: S,
    pub arc: Arc,
}

/// The attacks of the current tick, in thread order until `apply_outcomes`
/// sorts them (transient: empty at Stage 17, never snapshotted).
#[derive(Resource, Default)]
pub struct Outcomes(pub Mutex<Vec<AttackOutcome>>);

/// One soldier whose hp crossed zero this tick. `killer_regiment` is
/// resolved when the kill is recorded so a shooter that fell while its
/// projectile flew still credits its regiment (T2-030).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kill {
    pub victim: SoldierId,
    pub killer: Option<SoldierId>,
    pub killer_regiment: Option<RegimentId>,
}

/// The kills of this tick in application order; drained by Stage 15
/// `resolve_deaths`. Transient.
#[derive(Resource, Debug, Default)]
pub struct Kills(pub Vec<Kill>);

type Attacker<'w, 's> = Query<
    'w,
    's,
    (
        &'static Soldier,
        &'static Pos,
        &'static Body,
        &'static Facing,
        &'static Rank,
        &'static Fsm,
        &'static FatigueC,
        &'static mut MeleeState,
    ),
>;
type AttackerItem<'a> = (
    &'a Soldier,
    &'a Pos,
    &'a Body,
    &'a Facing,
    &'a Rank,
    &'a Fsm,
    &'a FatigueC,
    Mut<'a, MeleeState>,
);
type Defender<'w, 's> = Query<
    'w,
    's,
    (
        &'static Soldier,
        &'static Pos,
        &'static Body,
        &'static Facing,
        &'static FatigueC,
    ),
>;
type RegimentRead<'w, 's> = Query<
    'w,
    's,
    (
        &'static Regiment,
        &'static Order,
        &'static FormationState,
        &'static Combat,
        &'static Morale,
    ),
>;

struct Ctx<'a, 'w, 's> {
    ids: &'a Ids,
    regs: &'a il_data::Registries,
    map: &'a crate::map::LoadedMap,
    defenders: &'a Defender<'w, 's>,
    regiments: &'a RegimentRead<'w, 's>,
    gate: &'a MeleeGateRes,
    tick: il_core::Tick,
    seed: u64,
    out: &'a Mutex<Vec<AttackOutcome>>,
}

impl Ctx<'_, '_, '_> {
    fn attack(
        &self,
        (soldier, pos, body, facing, rank, fsm, fatigue, mut melee): AttackerItem<'_>,
    ) {
        if fsm.state != SoldierState::Fighting {
            return;
        }
        let Some(target) = melee.target else {
            return;
        };
        // SIM-CMBT-010: count down; attack at zero.
        if melee.cooldown > 0 {
            melee.cooldown -= 1;
            return;
        }
        let Some(te) = self.ids.soldier_entity(target) else {
            return;
        };
        let Ok((other, pos_j, body_j, facing_j, fatigue_j)) = self.defenders.get(te) else {
            return;
        };
        let (Some(ri), Some(rj)) = (
            self.ids
                .regiment_entity(soldier.regiment)
                .and_then(|e| self.regiments.get(e).ok()),
            self.ids
                .regiment_entity(other.regiment)
                .and_then(|e| self.regiments.get(e).ok()),
        ) else {
            return;
        };
        let (_, order_i, form_i, combat_i, morale_i) = ri;
        let (_, order_j, form_j, combat_j, morale_j) = rj;
        let rules = &self.regs.rules;
        let c = &rules.combat;
        let unit_i = self.regs.units.get(soldier.unit);
        let unit_j = self.regs.units.get(other.unit);
        let template_i = self.regs.formations.get(form_i.template);
        let template_j = self.regs.formations.get(form_j.template);

        // SIM-CMBT-001 / SIM-CMBT-012: within reach, or wait (cooldown stays 0).
        let second_rank =
            rank.rank == 1 && (unit_i.second_rank_attack || template_i.layout == Layout::Phalanx);
        let reach = if second_rank {
            unit_i.reach + c.second_rank_reach_bonus
        } else {
            unit_i.reach
        };
        let p_i = pos.p;
        let p_j = pos_j.p;
        if p_i.distance(p_j) > body.r + body_j.r + reach {
            return;
        }

        // SIM-CMBT-014 / SIM-CMBT-015.
        let arc = attack_arc(facing_j.theta, p_i - p_j, unit_j.frontal_arc_deg);
        let charging = self.tick.0 < combat_i.charge_until.0;
        let braced_j = braced(
            unit_j.anti_cavalry_bonus,
            form_j.integrity,
            order_j.kind,
            combat_j.engaged,
            arc,
            c,
        );
        let negated = braced_j && soldier.category == UnitCategory::Cavalry;
        // SIM-CMBT-019 (T4-071): the ground under the two soldiers scales
        // the bonus; read only inside a window that is not negated.
        let charge_bonus = if charging && !negated {
            unit_i.charge_bonus * terrain_charge_at(self.map, self.regs, p_i, p_j)
        } else {
            unit_i.charge_bonus
        };
        let (charge_mult, charge_dmg_mult) = charge_mults(charge_bonus, charging, negated, c);
        let arc_i = attack_arc(facing.theta, p_j - p_i, unit_i.frontal_arc_deg);
        let anti_cav_i = if other.category == UnitCategory::Cavalry
            && braced(
                unit_i.anti_cavalry_bonus,
                form_i.integrity,
                order_i.kind,
                combat_i.engaged,
                arc_i,
                c,
            ) {
            S::ONE + unit_i.anti_cavalry_bonus
        } else {
            S::ONE
        };

        // SIM-CMBT-011.
        let fm_i = fatigue_mults(fatigue.f, &rules.fatigue);
        let fm_j = fatigue_mults(fatigue_j.f, &rules.fatigue);
        let mm_i = morale_mults(morale_i.state, &rules.morale);
        let mm_j = morale_mults(morale_j.state, &rules.morale);
        let exp = experience_mult(combat_i.experience, c);
        // SIM-ABIL-005 (T2-050): each regiment's status multipliers.
        let ri = self.ids.regiment_index(soldier.regiment);
        let st_i = self.gate.status(ri);
        let st_j = self.gate.status(self.ids.regiment_index(other.regiment));
        // SIM-CMBT-017 (T5-030): each soldier's unit adds the `attack` or
        // `defence` of its experience tier at its regiment's level, before
        // every multiplier.
        let tier_attack = unit_i
            .experience_tier(combat_i.experience)
            .map_or(S::ZERO, |t| t.attack);
        let tier_defence = unit_j
            .experience_tier(combat_j.experience)
            .map_or(S::ZERO, |t| t.defence);
        let a = (unit_i.attack + tier_attack)
            * fm_i.attack
            * mm_i.attack
            * (S::ONE + template_i.integrity_bonus_attack * form_i.integrity)
            * charge_mult
            * exp
            * st_i.attack
            * aura_attack_mult(
                ri.and_then(|i| self.gate.in_aura.get(i).copied())
                    .unwrap_or(false),
                &rules.general,
            )
            * anti_cav_i;
        let (dmg_mult, def_mult) = arc_mults(arc, c);
        let terrain = terrain_defence_at(self.map, self.regs, p_i, p_j);
        let d = (unit_j.defence + tier_defence)
            * fm_j.defence
            * mm_j.defence
            * (S::ONE + template_j.integrity_bonus_defence * form_j.integrity)
            * def_mult
            * terrain
            * st_j.defence;
        let p = hit_probability(a, d, c);
        // SIM-MOR-034 (T2-042, plan G22): routers are easier to hit.
        let p = if matches!(
            morale_j.state,
            MoraleState::Routing | MoraleState::Shattered
        ) {
            (p * c.pursuit_hit_mult).min(c.max_hit)
        } else {
            p
        };
        // SIM-DET-002: draw index 0 is the hit roll.
        let hit = hash_draw::<S>(self.seed, self.tick, soldier.id.0, 0) < p;
        let damage = if hit {
            melee_damage(
                unit_i.damage,
                st_j.armour(unit_j.armour),
                unit_i.armour_penetration,
                charge_dmg_mult * dmg_mult * exp * st_i.damage,
                c,
            )
        } else {
            S::ZERO
        };
        self.out
            .lock()
            .expect("outcome buffer")
            .push(AttackOutcome {
                attacker: soldier.id,
                target,
                hit,
                damage,
                arc,
            });
        melee.cooldown = cooldown_ticks(
            unit_i.attack_interval_ticks,
            fm_i.interval,
            mm_i.interval,
            st_i.attack_interval,
        );
    }
}

/// Stage 10 `melee_attack` (parallel; writes only its own `MeleeState`).
#[allow(clippy::too_many_arguments)]
pub fn melee_attack(
    mut attackers: Attacker,
    defenders: Defender,
    regiments: RegimentRead,
    ids: Res<Ids>,
    regs: Res<Regs>,
    map: Res<MapRes>,
    clock: Res<Clock>,
    rng: Res<Rng>,
    outcomes: Res<Outcomes>,
    gate: Res<MeleeGateRes>,
) {
    let ctx = Ctx {
        ids: &ids,
        regs: &regs.0,
        map: &map.0,
        defenders: &defenders,
        regiments: &regiments,
        gate: &gate,
        tick: clock.tick,
        seed: rng.draw_seed(StreamId::CombatMelee),
        out: &outcomes.0,
    };
    let ctx = &ctx;
    let run = |item: AttackerItem<'_>| ctx.attack(item);
    let parallel = bevy_tasks::ComputeTaskPool::try_get().is_some_and(|p| p.thread_num() > 1);
    if parallel {
        attackers.par_iter_mut().for_each(run);
    } else {
        attackers.iter_mut().for_each(run);
    }
}

/// Stage 10 `apply_outcomes` (SIM-CMBT-018): hits land in ascending
/// attacker id; a soldier whose hp crosses zero is queued in `Kills` for
/// Stage 15 with its killer. Damage on a soldier already at or below zero
/// is applied and ignored, so the order of hits within a tick cannot
/// change who is credited.
pub fn apply_outcomes(world: &mut World) {
    let mut outcomes = {
        let buffer = world.resource::<Outcomes>();
        core::mem::take(&mut *buffer.0.lock().expect("outcome buffer"))
    };
    if outcomes.is_empty() {
        return;
    }
    outcomes.sort_by_key(|o| o.attacker);
    let tick = world.resource::<Clock>().tick;
    let mut kills = Vec::new();
    for o in &outcomes {
        let Some(e) = world.resource::<Ids>().soldier_entity(o.target) else {
            continue;
        };
        // SIM-MOR-019 (T2-041): the target's regiment remembers the arc of
        // every attack, hit or miss, for the `flanked` factor.
        if let Some(rid) = world.get::<Soldier>(e).map(|s| s.regiment)
            && let Some(re) = world.resource::<Ids>().regiment_entity(rid)
            && let Some(mut morale) = world.get_mut::<Morale>(re)
        {
            morale.arc_hit[o.arc as usize] = tick;
        }
        if !o.hit {
            continue;
        }
        let Some(mut health) = world.get_mut::<Health>(e) else {
            continue;
        };
        let before = health.hp;
        health.hp = before - o.damage;
        if before > S::ZERO && health.hp <= S::ZERO {
            let killer_regiment = world
                .resource::<Ids>()
                .soldier_entity(o.attacker)
                .and_then(|ae| world.get::<Soldier>(ae))
                .map(|s| s.regiment);
            kills.push(Kill {
                victim: o.target,
                killer: Some(o.attacker),
                killer_regiment,
            });
        }
    }
    world.resource_mut::<Kills>().0.extend(kills);
}
