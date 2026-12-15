//! Pure melee formulas (T2-021; SIM-CMBT-010..017, SIM-FAT-004,
//! SIM-MOR-004, TDD §8.1). Every tunable comes from `Rules`; the fatigue,
//! morale, status and aura multipliers are wired here so the systems that
//! produce them (T2-040, T2-041, T2-050, T2-043) only have to feed values.

use il_core::{Angle, S, Scalar, TICKS_PER_SECOND, V2};
use il_data::{
    CombatRules, Effect, FatigueRules, GeneralRules, MoraleRules, MovementRules, ProjectileArc,
    Registries, Stat, StateMults,
};

use crate::components::{MoraleState, OrderKind, StatusEffect};
use crate::movement::regiment::deg_to_rad;

/// SIM-CMBT-014: where an attack comes from, seen by the defender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Arc {
    Front = 0,
    Flank = 1,
    Rear = 2,
}

/// SIM-CMBT-014: attacks from more than this many degrees off the
/// defender's facing are rear attacks; the frontal arc is per unit.
pub const FLANK_HALF_ARC_DEG: i32 = 150;

/// SIM-CMBT-011: `clamp(base_hit + hit_scale × (A − D) / (A + D), min_hit, max_hit)`.
pub fn hit_probability(a: S, d: S, r: &CombatRules) -> S {
    let sum = a + d;
    let p = if sum > S::ZERO {
        r.base_hit + r.hit_scale * (a - d) / sum
    } else {
        r.base_hit
    };
    p.clamp(r.min_hit, r.max_hit)
}

/// SIM-CMBT-013: `max(dmg × mults − armour × (1 − pen), min_damage)`.
pub fn melee_damage(dmg: S, armour: S, pen: S, mults: S, r: &CombatRules) -> S {
    (dmg * mults - armour * (S::ONE - pen)).max(r.min_damage)
}

/// SIM-CMBT-014: the arc of an attacker at `to_attacker` (defender to
/// attacker) against a defender facing `defender_facing`; a coincident
/// attacker counts as frontal.
pub fn attack_arc(defender_facing: Angle<S>, to_attacker: V2, frontal_arc_deg: S) -> Arc {
    if to_attacker == V2::ZERO {
        return Arc::Front;
    }
    let off = defender_facing
        .delta(Angle::from_direction(to_attacker))
        .abs();
    if off <= deg_to_rad(frontal_arc_deg * S::HALF) {
        Arc::Front
    } else if off <= deg_to_rad(S::from_i32(FLANK_HALF_ARC_DEG)) {
        Arc::Flank
    } else {
        Arc::Rear
    }
}

/// SIM-CMBT-014: `(damage multiplier, defence multiplier)` of an arc.
pub fn arc_mults(arc: Arc, r: &CombatRules) -> (S, S) {
    match arc {
        Arc::Front => (S::ONE, S::ONE),
        Arc::Flank => (r.flank_dmg_mult, r.flank_def_mult),
        Arc::Rear => (r.rear_dmg_mult, r.rear_def_mult),
    }
}

/// SIM-FAT-004 multipliers at fatigue `f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FatigueMults {
    pub speed: S,
    pub attack: S,
    pub defence: S,
    pub interval: S,
}

/// SIM-FAT-004: continuous in `f` (`1` everywhere at `f = 0`).
pub fn fatigue_mults(f: S, r: &FatigueRules) -> FatigueMults {
    FatigueMults {
        speed: S::ONE - r.speed_loss * f,
        attack: S::ONE - r.attack_loss * f,
        defence: S::ONE - r.defence_loss * f,
        interval: S::ONE + r.interval_gain * f,
    }
}

/// SIM-MOR-004: the multipliers of a morale state (Shattered reads the
/// routing row).
pub fn morale_mults(state: MoraleState, r: &MoraleRules) -> &StateMults {
    r.state_mults.for_state(state as u8)
}

/// SIM-ABIL-005: the multipliers of a regiment's active status effects,
/// one per `Stat` (identity when none). Multiplicative parts multiply
/// across every status (once per status, whatever its stack count);
/// additive parts sum, scaled by the stack count, and join the
/// multiplier as `+ add` except for armour (`unit.armour × armour_mult +
/// armour_add`, in points) and `morale_per_s` (purely additive, morale per
/// second). A hostile status (applied by an enemy) contributes its debuff
/// effects only, and its `fear` (SIM-MOR-018, T4-071), which a status of
/// the regiment's own side never does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StatMults {
    /// SIM-MOR-018: a hostile status with a `fear` effect is active.
    pub fear: bool,
    pub attack: S,
    pub defence: S,
    pub armour_mult: S,
    pub armour_add: S,
    pub damage: S,
    pub speed: S,
    pub attack_interval: S,
    pub morale_per_s: S,
    pub fatigue_rate: S,
    pub los_radius: S,
    pub accuracy: S,
}

impl Default for StatMults {
    fn default() -> Self {
        Self {
            fear: false,
            attack: S::ONE,
            defence: S::ONE,
            armour_mult: S::ONE,
            armour_add: S::ZERO,
            damage: S::ONE,
            speed: S::ONE,
            attack_interval: S::ONE,
            morale_per_s: S::ZERO,
            fatigue_rate: S::ONE,
            los_radius: S::ONE,
            accuracy: S::ONE,
        }
    }
}

impl StatMults {
    /// `unit.armour` under these statuses.
    pub fn armour(&self, armour: S) -> S {
        armour * self.armour_mult + self.armour_add
    }
}

/// SIM-ABIL-005: the multipliers of `statuses` (see `StatMults`).
pub fn status_mults(statuses: &[StatusEffect], regs: &Registries) -> StatMults {
    let mut m = StatMults::default();
    for s in statuses {
        let a = regs.abilities.get(s.source);
        let stacks = S::from_i32(i32::from(s.stacks.max(1)));
        for e in &a.effects {
            let (stat, mult, add) = match e {
                Effect::Buff { stat, mult, add } if !s.hostile => (*stat, *mult, *add * stacks),
                Effect::Debuff { stat, mult, add } => (*stat, *mult, *add * stacks),
                // SIM-MOR-018: fear is an enemy's doing or nobody's.
                Effect::Fear => {
                    m.fear |= s.hostile;
                    continue;
                }
                _ => continue,
            };
            let slot = match stat {
                Stat::Attack => &mut m.attack,
                Stat::Defence => &mut m.defence,
                Stat::Armour => {
                    m.armour_mult = m.armour_mult * mult;
                    m.armour_add = m.armour_add + add;
                    continue;
                }
                Stat::Damage => &mut m.damage,
                Stat::Speed => &mut m.speed,
                Stat::AttackInterval => &mut m.attack_interval,
                Stat::MoralePerS => {
                    m.morale_per_s = m.morale_per_s + add;
                    continue;
                }
                Stat::FatigueRate => &mut m.fatigue_rate,
                Stat::LosRadius => &mut m.los_radius,
                Stat::Accuracy => &mut m.accuracy,
            };
            *slot = *slot * mult + add;
        }
    }
    m
}

/// SIM-GEN-002: `1 + general.aura_attack` inside a living general's aura
/// (the Stage 9 gate's `in_aura`), else 1.
pub fn aura_attack_mult(in_aura: bool, r: &GeneralRules) -> S {
    if in_aura {
        S::ONE + r.aura_attack
    } else {
        S::ONE
    }
}

/// SIM-CMBT-017: `1 + exp_step × experience`.
pub fn experience_mult(experience: u8, r: &CombatRules) -> S {
    S::ONE + r.exp_step * S::from_i32(i32::from(experience))
}

/// SIM-CMBT-015: `(charge_mult, charge_dmg_mult)`; both `1` outside the
/// window or when a braced anti-cavalry defender negates the charge.
pub fn charge_mults(charge_bonus: S, charging: bool, negated: bool, r: &CombatRules) -> (S, S) {
    if charging && !negated {
        (
            S::ONE + charge_bonus,
            S::ONE + charge_bonus * r.charge_dmg_share,
        )
    } else {
        (S::ONE, S::ONE)
    }
}

/// SIM-CMBT-015: a unit with an anti-cavalry bonus is braced when it is
/// not moving (an Idle order, or engaged), its integrity is at least
/// `brace_integrity`, and the attack comes through its frontal arc.
pub fn braced(
    anti_cavalry_bonus: S,
    integrity: S,
    order: OrderKind,
    engaged: bool,
    arc: Arc,
    r: &CombatRules,
) -> bool {
    anti_cavalry_bonus > S::ZERO
        && integrity >= r.brace_integrity
        && (order == OrderKind::Idle || engaged)
        && arc == Arc::Front
}

/// SIM-CMBT-016: `zone.defence_mult × ford_mult × (1 + height_defence ×
/// sat((h_j − h_i) / height_ref))` with `sat` clamping to `[−1, 1]`;
/// `h_j` is the defender's height.
pub fn terrain_defence_mult(
    zone_defence_mult: S,
    ford: bool,
    h_j: S,
    h_i: S,
    movement: &MovementRules,
    r: &CombatRules,
) -> S {
    let ford_mult = if ford {
        movement.ford_defence_mult
    } else {
        S::ONE
    };
    let sat = if r.height_ref > S::ZERO {
        ((h_j - h_i) / r.height_ref).clamp(-S::ONE, S::ONE)
    } else {
        S::ZERO
    };
    zone_defence_mult * ford_mult * (S::ONE + r.height_defence * sat)
}

/// SIM-CMBT-016 read off the map: the defender's zone (`defence_mult`,
/// `ford`) at `p_defender` and both heights, through
/// [`terrain_defence_mult`]. The melee calls this for every attack, so a
/// test of it covers the production path (T3-042).
pub fn terrain_defence_at(
    map: &crate::map::LoadedMap,
    regs: &il_data::Registries,
    p_attacker: V2,
    p_defender: V2,
) -> S {
    let (zone_mult, ford) = map.zone_at(p_defender).map_or((S::ONE, false), |h| {
        let z = regs.zones.get(h);
        (z.defence_mult, z.ford)
    });
    terrain_defence_mult(
        zone_mult,
        ford,
        map.height_at(p_defender),
        map.height_at(p_attacker),
        &regs.rules.movement,
        &regs.rules.combat,
    )
}

/// SIM-CMBT-019: the ground's multiplier on a charge bonus, the lesser of
/// the `charge_mult` of the zone the attacker stands in and of the zone
/// its target stands in, never below 0. A charge made into a mire, or out
/// of one, is as weak as the worse ground.
pub fn terrain_charge_mult(zone_attacker: S, zone_defender: S) -> S {
    zone_attacker.min(zone_defender).max(S::ZERO)
}

/// SIM-CMBT-019 read off the map: both soldiers' zones through
/// [`terrain_charge_mult`] (ground outside every zone type is firm). The
/// melee calls this for every attack inside a charge window.
pub fn terrain_charge_at(
    map: &crate::map::LoadedMap,
    regs: &il_data::Registries,
    p_attacker: V2,
    p_defender: V2,
) -> S {
    let at = |p: V2| {
        map.zone_at(p)
            .map_or(S::ONE, |h| regs.zones.get(h).charge_mult)
    };
    terrain_charge_mult(at(p_attacker), at(p_defender))
}

/// SIM-CMBT-010: the attack interval scaled by the fatigue, morale and
/// status multipliers, rounded to the nearest tick, at least 2.
pub fn cooldown_ticks(base: u16, fatigue_interval: S, morale_interval: S, status: S) -> u16 {
    let x = S::from_i32(i32::from(base)) * fatigue_interval * morale_interval * status;
    let ticks = (x + S::HALF).floor_i32().max(2);
    u16::try_from(ticks).unwrap_or(u16::MAX)
}

// ------------------------------------------------------------- ranged (T2-030)

/// SIM-PROJ-002: `1 + height_range × clamp((h_shooter − h_target) /
/// height_ref, −1, 1)`; shooting downhill reaches further.
pub fn range_mult(h_shooter: S, h_target: S, height_range: S, height_ref: S) -> S {
    let sat = if height_ref > S::ZERO {
        ((h_shooter - h_target) / height_ref).clamp(-S::ONE, S::ONE)
    } else {
        S::ZERO
    };
    S::ONE + height_range * sat
}

/// SIM-PROJ-005: whole ticks of flight over distance `d`, at least 1. A
/// direct arc flies at `speed`; an indirect arc launches at 45° with the
/// speed that lands at `d` (`sqrt(d × g)`), capped at `speed`, so its flight
/// time is `d × √2 / v`. Rounded up so the projectile never lands early.
pub fn flight_ticks(arc: ProjectileArc, d: S, speed: S, gravity: S) -> u32 {
    if d <= S::ZERO || speed <= S::ZERO {
        return 1;
    }
    let seconds = match arc {
        ProjectileArc::Direct => d / speed,
        ProjectileArc::Indirect => {
            let v = (d * gravity.max(S::ZERO)).sqrt().min(speed);
            if v <= S::ZERO {
                return 1;
            }
            d * S::from_i32(2).sqrt() / v
        }
    };
    let ticks = seconds * S::from_i32(TICKS_PER_SECOND as i32);
    let floor = ticks.floor_i32();
    let whole = if S::from_i32(floor) < ticks {
        floor + 1
    } else {
        floor
    };
    u32::try_from(whole.max(1)).unwrap_or(1)
}

/// SIM-PROJ-005: the arc's apex height, `combat.direct_apex` for a direct
/// shot and `d / 4` for a 45° lob.
pub fn apex_height(arc: ProjectileArc, d: S, r: &CombatRules) -> S {
    match arc {
        ProjectileArc::Direct => r.direct_apex,
        ProjectileArc::Indirect => d / S::from_i32(4),
    }
}

/// SIM-PROJ-004: the aim offset at angle `draw × 2π` and length `d × (1 −
/// accuracy) × scatter_scale × accuracy_penalty`, the weather's
/// (SIM-WTH-002, `WeatherRes`, T5-030): `1` changes nothing.
pub fn scatter(d: S, accuracy: S, scatter_scale: S, accuracy_penalty: S, draw: S) -> V2 {
    let angle = draw * S::TAU;
    let length = d * (S::ONE - accuracy) * scatter_scale * accuracy_penalty;
    V2::new(angle.cos(), angle.sin()) * length
}

/// SIM-PROJ-008 (plan decision 11): the area of a regiment's footprint,
/// the bounding box of its formation slots grown by the soldier radius on
/// every side; `0` for a regiment without slots (the caller falls back to
/// the extent circle).
pub fn footprint_area(slots: &[crate::formation::Slot], radius: S) -> S {
    let mut first = true;
    let (mut x0, mut x1, mut y0, mut y1) = (S::ZERO, S::ZERO, S::ZERO, S::ZERO);
    for s in slots {
        if first {
            (x0, x1, y0, y1) = (s.offset.x, s.offset.x, s.offset.y, s.offset.y);
            first = false;
        } else {
            x0 = x0.min(s.offset.x);
            x1 = x1.max(s.offset.x);
            y0 = y0.min(s.offset.y);
            y1 = y1.max(s.offset.y);
        }
    }
    if first {
        return S::ZERO;
    }
    let two_r = radius * S::from_i32(2);
    (x1 - x0 + two_r) * (y1 - y0 + two_r)
}

/// SIM-PROJ-008: `stat_hit_base × clamp(soldiers / area, 0, 1)`.
pub fn stat_hit_probability(soldiers: u32, area: S, r: &CombatRules) -> S {
    if area <= S::ZERO {
        return S::ZERO;
    }
    let density = (S::from_i32(soldiers as i32) / area).clamp(S::ZERO, S::ONE);
    r.stat_hit_base * density
}

/// SIM-PROJ-006: `max(damage − armour × (1 − pen), min_damage)` times the
/// arc's damage multiplier (SIM-CMBT-014), halved by `shield_mult` when a
/// shielded soldier is hit from the front.
pub fn ranged_damage(damage: S, armour: S, pen: S, arc: Arc, shield: bool, r: &CombatRules) -> S {
    let base = (damage - armour * (S::ONE - pen)).max(r.min_damage);
    let (dmg_mult, _) = arc_mults(arc, r);
    let shield_mult = if shield && arc == Arc::Front {
        r.shield_mult
    } else {
        S::ONE
    };
    base * dmg_mult * shield_mult
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_mult_clamps_symmetrically() {
        let hr = S::from_f32_data(0.2);
        let href = S::from_i32(5);
        assert_eq!(range_mult(S::ZERO, S::ZERO, hr, href), S::ONE);
        // 2.5 m above the target: half the reference height.
        assert_eq!(
            range_mult(S::from_f32_data(2.5), S::ZERO, hr, href),
            S::from_f32_data(1.1)
        );
        // Far above or below saturates at ±height_range.
        assert_eq!(
            range_mult(S::from_i32(50), S::ZERO, hr, href),
            S::from_f32_data(1.2)
        );
        assert_eq!(
            range_mult(S::ZERO, S::from_i32(50), hr, href),
            S::from_f32_data(0.8)
        );
        assert_eq!(range_mult(S::from_i32(3), S::ZERO, hr, S::ZERO), S::ONE);
    }

    #[test]
    fn flight_time_goldens() {
        let g = S::from_f32_data(9.81);
        let speed = S::from_i32(20);
        assert_eq!(
            flight_ticks(ProjectileArc::Direct, S::from_i32(20), speed, g),
            20
        );
        assert_eq!(
            flight_ticks(ProjectileArc::Direct, S::from_i32(35), speed, g),
            35
        );
        // 35.01 m rounds up to the next tick.
        assert_eq!(
            flight_ticks(ProjectileArc::Direct, S::from_f32_data(35.01), speed, g),
            36
        );
        // 45° lob over 40 m: v = sqrt(392.4) = 19.81 < 20, T = 40√2 / 19.81 = 2.856 s.
        assert_eq!(
            flight_ticks(ProjectileArc::Indirect, S::from_i32(40), speed, g),
            58
        );
        // Capped launch speed: 120 m at 20 m/s takes 120√2 / 20 = 8.485 s.
        assert_eq!(
            flight_ticks(ProjectileArc::Indirect, S::from_i32(120), speed, g),
            170
        );
        // The archer's real numbers: 120 m at 40 m/s, v = sqrt(1177) = 34.3.
        assert_eq!(
            flight_ticks(
                ProjectileArc::Indirect,
                S::from_i32(120),
                S::from_i32(40),
                g
            ),
            99
        );
        assert_eq!(flight_ticks(ProjectileArc::Direct, S::ZERO, speed, g), 1);
        assert_eq!(
            flight_ticks(ProjectileArc::Direct, S::from_i32(5), S::ZERO, g),
            1
        );
    }

    #[test]
    fn apex_and_scatter() {
        let mut r = il_data::Rules::zeroed().combat;
        r.direct_apex = S::from_i32(2);
        assert_eq!(
            apex_height(ProjectileArc::Direct, S::from_i32(40), &r),
            S::from_i32(2)
        );
        assert_eq!(
            apex_height(ProjectileArc::Indirect, S::from_i32(40), &r),
            S::from_i32(10)
        );
        // 35 m at accuracy 0.5 and scale 0.15: a 2.625 m offset.
        let scale = S::from_f32_data(0.15);
        let off = scatter(S::from_i32(35), S::HALF, scale, S::ONE, S::ZERO);
        assert!((off.length() - S::from_f32_data(2.625)).abs() < S::from_f32_data(1e-4));
        assert!(off.x > S::ZERO && off.y.abs() < S::from_f32_data(1e-4));
        // A quarter turn points along +y; perfect accuracy scatters nothing.
        let up = scatter(
            S::from_i32(35),
            S::HALF,
            scale,
            S::ONE,
            S::from_f32_data(0.25),
        );
        assert!(up.y > S::from_i32(2) && up.x.abs() < S::from_f32_data(1e-4));
        assert_eq!(
            scatter(S::from_i32(35), S::ONE, scale, S::ONE, S::HALF),
            V2::ZERO
        );
        // SIM-WTH-002: rain's 1.3 scatters 1.3 times as wide, the same way.
        let wet = scatter(
            S::from_i32(35),
            S::HALF,
            scale,
            S::from_f32_data(1.3),
            S::ZERO,
        );
        assert!((wet.length() - S::from_f32_data(3.4125)).abs() < S::from_f32_data(1e-4));
        assert!(wet.x > off.x && wet.y.abs() < S::from_f32_data(1e-4));
    }

    #[test]
    fn footprint_and_statistical_hit_probability() {
        use crate::formation::Slot;
        let slot = |x: f32, y: f32| Slot {
            offset: V2::from_f32_data(x, y),
            facing_offset: Angle::ZERO,
            rank: 0,
            file: 0,
            category: None,
        };
        let r = S::from_f32_data(0.4);
        // A 3 x 2 grid at 1 m spacing: 2 m by 1 m, plus 0.8 m of radius on
        // both axes: 2.8 x 1.8.
        let slots = [
            slot(0.0, 0.0),
            slot(1.0, 0.0),
            slot(2.0, 0.0),
            slot(0.0, 1.0),
            slot(1.0, 1.0),
            slot(2.0, 1.0),
        ];
        let area = footprint_area(&slots, r);
        assert!((area - S::from_f32_data(5.04)).abs() < S::from_f32_data(1e-4));
        assert_eq!(footprint_area(&[], r), S::ZERO);
        let mut c = il_data::Rules::zeroed().combat;
        c.stat_hit_base = S::from_f32_data(0.6);
        // Six soldiers on 5.04 m²: density clamps to 1.
        assert_eq!(stat_hit_probability(6, area, &c), S::from_f32_data(0.6));
        // Half density.
        let p = stat_hit_probability(3, S::from_i32(6), &c);
        assert!((p - S::from_f32_data(0.3)).abs() < S::from_f32_data(1e-6));
        assert_eq!(stat_hit_probability(3, S::ZERO, &c), S::ZERO);
    }

    #[test]
    fn ranged_damage_floor_arc_and_shield() {
        let mut r = il_data::Rules::zeroed().combat;
        r.min_damage = S::ONE;
        r.flank_dmg_mult = S::from_f32_data(1.25);
        r.rear_dmg_mult = S::from_f32_data(1.5);
        r.shield_mult = S::HALF;
        let dmg = S::from_i32(30);
        let armour = S::from_i32(8);
        let pen = S::from_f32_data(0.3);
        // 30 − 8 × 0.7 = 24.4 from the front, unshielded.
        let front = ranged_damage(dmg, armour, pen, Arc::Front, false, &r);
        assert!((front - S::from_f32_data(24.4)).abs() < S::from_f32_data(1e-4));
        // A shield halves a frontal hit only.
        assert_eq!(
            ranged_damage(dmg, armour, pen, Arc::Front, true, &r),
            front * S::HALF
        );
        assert_eq!(
            ranged_damage(dmg, armour, pen, Arc::Flank, true, &r),
            front * S::from_f32_data(1.25)
        );
        assert_eq!(
            ranged_damage(dmg, armour, pen, Arc::Rear, false, &r),
            front * S::from_f32_data(1.5)
        );
        // The floor applies before the multipliers.
        assert_eq!(
            ranged_damage(S::ONE, S::from_i32(100), S::ZERO, Arc::Rear, false, &r),
            S::from_f32_data(1.5)
        );
    }

    fn sf(v: f32) -> S {
        S::from_f32_data(v)
    }

    fn rules() -> il_data::Rules {
        let mut r = il_data::Rules::zeroed();
        let c = &mut r.combat;
        c.base_hit = S::HALF;
        c.hit_scale = S::HALF;
        c.min_hit = sf(0.05);
        c.max_hit = sf(0.95);
        c.min_damage = S::ONE;
        c.flank_dmg_mult = sf(1.25);
        c.rear_dmg_mult = sf(1.5);
        c.flank_def_mult = sf(0.8);
        c.rear_def_mult = sf(0.6);
        c.height_defence = sf(0.15);
        c.height_ref = S::from_i32(5);
        c.exp_step = sf(0.03);
        c.charge_dmg_share = S::HALF;
        c.brace_integrity = sf(0.7);
        r.movement.ford_defence_mult = sf(0.7);
        let f = &mut r.fatigue;
        f.speed_loss = sf(0.3);
        f.attack_loss = sf(0.3);
        f.defence_loss = sf(0.2);
        f.interval_gain = sf(0.4);
        r.morale.state_mults.routing.attack = S::ZERO;
        r.morale.state_mults.routing.speed = sf(1.1);
        r
    }

    #[test]
    fn hit_probability_is_monotonic_and_clamped() {
        let r = rules();
        let c = &r.combat;
        assert_eq!(hit_probability(sf(30.0), sf(30.0), c), S::HALF);
        let mut last = S::ZERO;
        for a in 1..200 {
            let p = hit_probability(S::from_i32(a), sf(30.0), c);
            assert!(p >= last, "not monotonic in attack at {a}");
            last = p;
        }
        let mut last = S::ONE;
        for d in 1..200 {
            let p = hit_probability(sf(30.0), S::from_i32(d), c);
            assert!(p <= last, "not anti-monotonic in defence at {d}");
            last = p;
        }
        assert_eq!(hit_probability(sf(1000.0), S::ZERO, c), sf(0.95));
        assert_eq!(hit_probability(S::ZERO, sf(1000.0), c), sf(0.05));
        assert_eq!(hit_probability(S::ZERO, S::ZERO, c), S::HALF);
    }

    #[test]
    fn damage_has_a_floor_and_honours_penetration() {
        let r = rules();
        let c = &r.combat;
        assert_eq!(
            melee_damage(sf(30.0), sf(8.0), S::ZERO, S::ONE, c),
            sf(22.0)
        );
        assert_eq!(
            melee_damage(sf(30.0), sf(8.0), S::HALF, S::ONE, c),
            sf(26.0)
        );
        assert_eq!(melee_damage(sf(5.0), sf(80.0), S::ZERO, S::ONE, c), S::ONE);
        assert_eq!(
            melee_damage(sf(30.0), S::ZERO, S::ZERO, sf(1.5), c),
            sf(45.0)
        );
    }

    #[test]
    fn arcs_follow_the_frontal_arc_and_the_150_degree_flank_limit() {
        let facing = Angle::new(S::ZERO); // +x
        let from = |deg: f32| {
            let a: S = Angle::<S>::from_degrees_data(deg).radians();
            V2::new(a.cos(), a.sin())
        };
        let arc = |deg: f32| attack_arc(facing, from(deg), sf(120.0));
        assert_eq!(arc(0.0), Arc::Front);
        assert_eq!(arc(59.0), Arc::Front);
        assert_eq!(arc(-59.0), Arc::Front);
        assert_eq!(arc(61.0), Arc::Flank);
        assert_eq!(arc(149.0), Arc::Flank);
        assert_eq!(arc(-149.0), Arc::Flank);
        assert_eq!(arc(151.0), Arc::Rear);
        assert_eq!(arc(180.0), Arc::Rear);
        assert_eq!(attack_arc(facing, V2::ZERO, sf(120.0)), Arc::Front);
        let r = rules();
        assert_eq!(arc_mults(Arc::Rear, &r.combat), (sf(1.5), sf(0.6)));
    }

    #[test]
    fn charge_is_negated_only_by_a_braced_defender() {
        let r = rules();
        let c = &r.combat;
        assert_eq!(charge_mults(sf(0.8), true, false, c), (sf(1.8), sf(1.4)));
        assert_eq!(charge_mults(sf(0.8), true, true, c), (S::ONE, S::ONE));
        assert_eq!(charge_mults(sf(0.8), false, false, c), (S::ONE, S::ONE));
        // Braced: bonus, integrity, standing (Idle or engaged), frontal.
        assert!(braced(
            S::HALF,
            sf(0.9),
            OrderKind::Idle,
            false,
            Arc::Front,
            c
        ));
        assert!(braced(
            S::HALF,
            sf(0.9),
            OrderKind::Move,
            true,
            Arc::Front,
            c
        ));
        assert!(!braced(
            S::ZERO,
            sf(0.9),
            OrderKind::Idle,
            false,
            Arc::Front,
            c
        ));
        assert!(!braced(
            S::HALF,
            sf(0.5),
            OrderKind::Idle,
            false,
            Arc::Front,
            c
        ));
        assert!(!braced(
            S::HALF,
            sf(0.9),
            OrderKind::Move,
            false,
            Arc::Front,
            c
        ));
        assert!(!braced(
            S::HALF,
            sf(0.9),
            OrderKind::Idle,
            false,
            Arc::Flank,
            c
        ));
    }

    #[test]
    fn fatigue_and_morale_multipliers_match_the_rules() {
        let r = rules();
        let fresh = fatigue_mults(S::ZERO, &r.fatigue);
        assert_eq!(
            fresh,
            FatigueMults {
                speed: S::ONE,
                attack: S::ONE,
                defence: S::ONE,
                interval: S::ONE
            }
        );
        let spent = fatigue_mults(S::ONE, &r.fatigue);
        assert_eq!(
            spent,
            FatigueMults {
                speed: sf(0.7),
                attack: sf(0.7),
                defence: sf(0.8),
                interval: sf(1.4)
            }
        );
        assert_eq!(morale_mults(MoraleState::Routing, &r.morale).speed, sf(1.1));
        assert_eq!(
            morale_mults(MoraleState::Shattered, &r.morale).speed,
            sf(1.1)
        );
        assert_eq!(experience_mult(0, &r.combat), S::ONE);
        assert_eq!(experience_mult(9, &r.combat), sf(1.27));
    }

    #[test]
    fn terrain_defence_clamps_the_height_term_symmetrically() {
        let r = rules();
        let m = |zone: f32, ford: bool, hj: f32, hi: f32| {
            terrain_defence_mult(sf(zone), ford, sf(hj), sf(hi), &r.movement, &r.combat)
        };
        assert_eq!(m(1.0, false, 0.0, 0.0), S::ONE);
        assert_eq!(m(1.0, false, 5.0, 0.0), sf(1.15));
        assert_eq!(m(1.0, false, 50.0, 0.0), sf(1.15));
        assert_eq!(m(1.0, false, 0.0, 50.0), sf(0.85));
        assert_eq!(m(1.0, true, 0.0, 0.0), sf(0.7));
        assert!((m(0.8, false, 2.5, 0.0) - sf(0.86)).abs() < sf(1e-5));
    }

    #[test]
    fn cooldown_rounds_to_the_nearest_tick_with_a_floor_of_two() {
        assert_eq!(cooldown_ticks(30, S::ONE, S::ONE, S::ONE), 30);
        assert_eq!(cooldown_ticks(30, sf(1.4), sf(1.05), S::ONE), 44); // 44.1
        assert_eq!(cooldown_ticks(30, sf(1.4), sf(1.15), S::ONE), 48); // 48.3
        assert_eq!(cooldown_ticks(1, S::ONE, S::ONE, S::ONE), 2);
        assert_eq!(cooldown_ticks(0, S::ONE, S::ONE, S::ONE), 2);
    }
}
