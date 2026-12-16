//! The statistical resolver (SIM-CAMP-045, SAD ADR-016, T5-025): a
//! `BattleResult` from the two sides of a `BattleSetup`, without a battle.
//!
//! It reads a setup and the loaded content and nothing of a campaign's
//! state, so the band harness holds it against battles of scenario files
//! (`autoresolve_matches`). Side 0 is the attacker and side 1 the
//! defender. All arithmetic is `Scalar` and integers; the curve has no
//! logarithm and no exponential.

use il_core::{S, Scalar, Tick, hash_draw};
use il_data::Registries;
use il_sim_battle::result::experience_gain;
use il_sim_battle::{
    BattleResult, BattleSetup, GeneralFate, RegimentResult, RegimentSetup, SideResult, SideSetup,
    UnitGroupResult,
};

use crate::battle::slot;

/// What the formula makes of a setup before the roll: each side's
/// strength and the attacker's chance of winning.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Odds {
    pub attacker: S,
    pub defender: S,
    /// In `[0, 1]`.
    pub attacker_chance: S,
}

fn whole(v: u32) -> S {
    S::from_i32(v.min(i32::MAX as u32) as i32)
}

fn floor(v: S) -> u32 {
    v.floor_i32().max(0) as u32
}

/// `Σ count × unit.soldier_strength × (1 + exp_step × level)` over a
/// regiment's groups: a soldier counts by his unit's own `strength`, or
/// without one by its fighting numbers, never by its price (decisions of
/// 2026-12-15).
fn regiment_strength(regiment: &RegimentSetup, regs: &Registries) -> S {
    let step = regs.rules.combat.exp_step;
    regiment
        .groups()
        .iter()
        .filter_map(|group| {
            let unit = regs.units.get(regs.units.lookup(&group.unit_type)?);
            let per_soldier = unit.soldier_strength();
            let level = S::ONE + step * whole(u32::from(group.experience));
            Some(whole(u32::from(group.count)) * per_soldier * level)
        })
        .fold(S::ZERO, |sum, v| sum + v)
}

/// A side's regiments, the reinforcements after the first deployment.
fn regiments(side: &SideSetup) -> impl Iterator<Item = &RegimentSetup> {
    side.regiments
        .iter()
        .chain(side.reinforcements.iter().flat_map(|g| g.regiments.iter()))
}

/// The regiment the side's general rides with.
fn bodyguard(side: &SideSetup) -> Option<u32> {
    side.general
        .bodyguard
        .or_else(|| side.regiments.first().map(|r| r.id))
}

/// Each side's regiments with their strengths, and the side's own with
/// its general's rank and, for the defender, the ground.
fn strengths(setup: &BattleSetup, regs: &Registries) -> Option<[(Vec<S>, S); 2]> {
    let rules = &regs.rules.campaign.as_ref()?.autoresolve;
    let [attacker, defender] = &setup.sides[..] else {
        return None;
    };
    let tagged = |tag: &str| {
        regs.maps.lookup(&setup.map_id).is_some_and(|h| {
            regs.maps
                .get(h)
                .campaign_terrain_tags
                .iter()
                .any(|t| t == tag)
        })
    };
    let on = |yes: bool, bonus: S| if yes { bonus } else { S::ZERO };
    let ground = S::ONE
        + rules.defender_bonus
        + on(tagged("hills"), rules.hills_bonus)
        + on(tagged("river"), rules.river_bonus);
    let side = |side: &SideSetup, ground: S| {
        let each: Vec<S> = regiments(side)
            .map(|r| regiment_strength(r, regs))
            .collect();
        let sum = each.iter().fold(S::ZERO, |sum, v| sum + *v);
        let general = S::ONE + rules.general_bonus * whole(u32::from(side.general.rank));
        (each, sum * general * ground)
    };
    Some([side(attacker, S::ONE), side(defender, ground)])
}

fn chance(attacker: S, defender: S, k: S) -> S {
    if defender <= S::ZERO {
        return S::ONE;
    }
    if attacker <= S::ZERO {
        return S::ZERO;
    }
    let r = attacker / defender;
    let x = k * (r - S::ONE / r) * S::HALF;
    ((S::ONE + x / (S::ONE + x * x).sqrt()) * S::HALF).clamp(S::ZERO, S::ONE)
}

/// The strengths and the attacker's chance; `None` for a setup that has
/// not two sides or a game without the campaign's rules.
pub fn odds(setup: &BattleSetup, regs: &Registries) -> Option<Odds> {
    let k = regs.rules.campaign.as_ref()?.autoresolve.k;
    let [(_, attacker), (_, defender)] = strengths(setup, regs)?;
    Some(Odds {
        attacker,
        defender,
        attacker_chance: chance(attacker, defender, k),
    })
}

/// `fraction` of every regiment, as whole soldiers: each loses the floor
/// of its share, and what the floors leave of the side's whole loss goes
/// a soldier each to the greatest remainders, the lower id on a tie.
fn losses(side: &SideSetup, fraction: S) -> Vec<u16> {
    let counts: Vec<(u32, u16)> = regiments(side).map(|r| (r.id, r.total())).collect();
    let total: u32 = counts.iter().map(|(_, c)| u32::from(*c)).sum();
    let mut lost: Vec<u16> = Vec::with_capacity(counts.len());
    let mut rest: Vec<(S, u32, usize)> = Vec::with_capacity(counts.len());
    for (i, (id, count)) in counts.iter().enumerate() {
        let exact = fraction * whole(u32::from(*count));
        let down = floor(exact).min(u32::from(*count));
        lost.push(down as u16);
        rest.push((exact - whole(down), *id, i));
    }
    let given: u32 = lost.iter().map(|l| u32::from(*l)).sum();
    let more = floor(fraction * whole(total))
        .min(total)
        .saturating_sub(given);
    rest.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(core::cmp::Ordering::Equal)
            .then(a.1.cmp(&b.1))
    });
    for (_, _, i) in rest.into_iter().take(more as usize) {
        if lost[i] < counts[i].1 {
            lost[i] += 1;
        }
    }
    lost
}

/// One regiment's row. `general` is the general's own figure, which a
/// battle counts into his bodyguard's: `Some(dead)` for that regiment.
fn row(
    regiment: &RegimentSetup,
    lost: u16,
    fled: u16,
    kills: u32,
    general: Option<bool>,
    regs: &Registries,
) -> RegimentResult {
    let flow = &regs.rules.battle_flow;
    let total = regiment.total();
    let survivors = total - lost - fled;
    // The groups share the regiment's losses in their order.
    let (mut lost_left, mut fled_left) = (lost, fled);
    let mut units: Vec<UnitGroupResult> = regiment
        .groups()
        .into_iter()
        .map(|group| {
            let killed = lost_left.min(group.count);
            lost_left -= killed;
            let fled = fled_left.min(group.count - killed);
            fled_left -= fled;
            UnitGroupResult {
                unit_type: group.unit_type,
                initial: group.count,
                survivors: group.count - killed - fled,
                killed,
                fled,
            }
        })
        .collect();
    let (rides, falls) = match general {
        Some(dead) => (1, u16::from(dead)),
        None => (0, 0),
    };
    if let Some(first) = units.first_mut() {
        first.initial += rides;
        first.killed += falls;
        first.survivors += rides - falls;
    }
    RegimentResult {
        id: regiment.id,
        initial: total + rides,
        survivors: survivors + rides - falls,
        fled,
        killed: lost + falls,
        experience_gain: experience_gain(kills, survivors > 0, flow.exp_per_kill, flow.exp_survive),
        ammo_left: 0,
        arrived: true,
        units,
    }
}

/// SIM-CAMP-045. `seed` is the campaign's, `turn` and `battle_index` the
/// battle's place in it; the roll and the general's draw are slots 3 and
/// 4 of the battle's draws. `None` for a setup that has not two sides or
/// a game without the campaign's rules.
pub fn statistical(
    setup: &BattleSetup,
    regs: &Registries,
    seed: u64,
    turn: u32,
    battle_index: u16,
) -> Option<BattleResult> {
    let rules = &regs.rules.campaign.as_ref()?.autoresolve;
    let flow = &regs.rules.battle_flow;
    let [(each_a, attacker), (each_d, defender)] = strengths(setup, regs)?;
    let draw = |slot| hash_draw::<S>(seed, Tick(turn), u32::from(battle_index), slot);
    let attacker_won = draw(slot::ROLL) < chance(attacker, defender, rules.k);
    let (winner, loser) = if attacker_won {
        (attacker, defender)
    } else {
        (defender, attacker)
    };
    // The winner loses less the weaker the loser was, the loser more the
    // stronger the winner.
    let (winner_loss, loser_loss) = if loser <= S::ZERO || winner <= S::ZERO {
        (S::ZERO, rules.loser_loss_max)
    } else {
        (
            rules.winner_loss * (loser / winner).min(S::ONE),
            (rules.loser_loss * (winner / loser).max(S::ONE)).min(rules.loser_loss_max),
        )
    };
    let general_dead = draw(slot::GENERAL) < rules.general_death_chance;

    let lost: Vec<Vec<u16>> = setup
        .sides
        .iter()
        .enumerate()
        .map(|(s, side)| {
            let won = (s == 0) == attacker_won;
            losses(side, if won { winner_loss } else { loser_loss })
        })
        .collect();
    let killed: Vec<u32> = lost
        .iter()
        .map(|side| side.iter().map(|l| u32::from(*l)).sum())
        .collect();
    let each = [each_a, each_d];
    let mut sides = Vec::with_capacity(2);
    let mut total_fled = 0u32;
    for (s, side) in setup.sides.iter().enumerate() {
        let won = (s == 0) == attacker_won;
        let fate_dead = !won && general_dead;
        let guard = bodyguard(side);
        // The other side's dead are credited by strength.
        let enemy_dead = killed[1 - s];
        let own_strength = each[s].iter().fold(S::ZERO, |sum, v| sum + *v);
        let mut rows = Vec::new();
        for (i, regiment) in regiments(side).enumerate() {
            let lost = lost[s][i];
            let left = regiment.total() - lost;
            let fled = if won {
                0
            } else {
                floor(rules.fled_share * whole(u32::from(left))).min(u32::from(left)) as u16
            };
            total_fled += u32::from(fled);
            let kills = if own_strength > S::ZERO {
                floor(whole(enemy_dead) * each[s][i] / own_strength)
            } else {
                0
            };
            let general = (guard == Some(regiment.id)).then_some(fate_dead);
            rows.push(row(regiment, lost, fled, kills, general, regs));
        }
        rows.sort_by_key(|r| r.id);
        sides.push(SideResult {
            regiments: rows,
            general_fate: if fate_dead {
                GeneralFate::Dead
            } else {
                GeneralFate::Alive
            },
            loot: if won {
                i64::from(floor(flow.loot_per_enemy_killed * whole(enemy_dead)))
            } else {
                0
            },
        });
    }
    // A general who fell is one more of his side's dead.
    let total_killed = killed[0] + killed[1] + u32::from(general_dead);
    Some(BattleResult {
        winner: Some(u8::from(!attacker_won)),
        duration_ticks: 0,
        sides,
        summary: il_sim_battle::interface::BattleSummary {
            total_killed,
            total_fled,
        },
    })
}
