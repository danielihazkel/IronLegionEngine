//! Warnings for a battle that will not be the one meant (T5-084, Agent
//! Interface Spec §5.5): what `il_cli validate` says of a scenario read
//! with its content and rules, before anything is run.
//!
//! Five things a battle does that its numbers already say, each found by
//! arithmetic on the scenario, the units and the rules and by nothing
//! else: no tick is stepped. Each is a warning with a code of the area
//! `scenario`; a scenario that means what it does says so in its own
//! `lint_allow: [{ code, reason }]`, and the finding is then a note that
//! carries the reason.

// Estimates for a person or an agent to read; nothing here feeds the sim.
#![allow(clippy::float_arithmetic)]

use std::path::{Path, PathBuf};

use il_core::{PlayerId, Scalar, TICKS_PER_SECOND};
use il_data::codes::Code;
use il_data::{AiProfile, Diagnostic, Registries, UnitType};
use il_sim_battle::map::LoadedMap;
use il_sim_battle::morale::fatigue::{Activity, fatigue_rate};
use il_sim_battle::{CommandKind, Scenario};

use crate::codes;

/// One regiment of the scenario as the rules below read it.
struct Reg<'a> {
    /// RegimentId: the 0-based spawn order across sides.
    id: u32,
    side: usize,
    pos: (f32, f32),
    fatigue: f32,
    groups: Vec<(&'a UnitType, u16)>,
    /// `sides[i].regiments[j]`.
    field: String,
}

impl Reg<'_> {
    fn count(&self) -> u32 {
        self.groups.iter().map(|(_, n)| u32::from(*n)).sum()
    }

    /// The longest reach among its groups that carry a missile.
    fn missile(&self) -> Option<&il_data::Ranged> {
        self.groups
            .iter()
            .filter_map(|(u, _)| u.ranged.as_ref())
            .max_by(|a, b| a.range.to_f32_render().total_cmp(&b.range.to_f32_render()))
    }
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn f(x: il_core::S) -> f32 {
    x.to_f32_render()
}

/// The regiments of the scenario, placed where the file puts them or at
/// the centre of their side's deployment zone.
fn regiments<'a>(
    scenario: &Scenario,
    regs: &'a Registries,
    map: Option<&LoadedMap>,
) -> Vec<Reg<'a>> {
    let mut all = Vec::new();
    for (i, side) in scenario.setup.sides.iter().enumerate() {
        for (j, r) in side.regiments.iter().enumerate() {
            let groups: Vec<(&UnitType, u16)> = r
                .groups()
                .iter()
                .filter_map(|g| {
                    let unit = regs.units.get(regs.units.lookup(&g.unit_type)?);
                    Some((unit, g.count))
                })
                .collect();
            let pos = match (r.position, map) {
                (Some([x, y]), _) => (x, y),
                (None, Some(map)) => {
                    let c = il_sim_battle::flow_battle::zone_centre(map, side.deployment_zone);
                    (f(c.x), f(c.y))
                }
                (None, None) => (0.0, 0.0),
            };
            all.push(Reg {
                id: all.len() as u32,
                side: i,
                pos,
                fatigue: r.fatigue,
                groups,
                field: format!("sides[{i}].regiments[{j}]"),
            });
        }
    }
    all
}

/// The profile an engine-led side decides with: the side's own, else its
/// faction's.
fn profile_of<'a>(scenario: &Scenario, side: usize, regs: &'a Registries) -> Option<&'a AiProfile> {
    let s = scenario.setup.sides.get(side)?;
    let handle = match &s.ai_profile {
        Some(id) => regs.ai_profiles.lookup(id),
        None => regs
            .factions
            .lookup(&s.faction)
            .and_then(|h| regs.factions.get(h).ai_profile_handle),
    }?;
    Some(regs.ai_profiles.get(handle))
}

fn led_by_the_ai(scenario: &Scenario, side: usize) -> bool {
    scenario
        .setup
        .sides
        .get(side)
        .is_some_and(|s| s.player == PlayerId::ENGINE_AI)
}

/// The nearest regiment of another side, with its distance.
fn nearest_enemy<'r, 'a>(all: &'r [Reg<'a>], of: &Reg<'a>) -> Option<(&'r Reg<'a>, f32)> {
    all.iter()
        .filter(|e| e.side != of.side && e.count() > 0)
        .map(|e| (e, distance(e.pos, of.pos)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The middle of a side's regiments.
fn centroid(all: &[Reg<'_>], side: usize) -> Option<(f32, f32)> {
    let own: Vec<&Reg> = all.iter().filter(|r| r.side == side).collect();
    if own.is_empty() {
        return None;
    }
    let n = own.len() as f32;
    Some((
        own.iter().map(|r| r.pos.0).sum::<f32>() / n,
        own.iter().map(|r| r.pos.1).sum::<f32>() / n,
    ))
}

/// What the lint found in one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: Code,
    /// The JSON path the finding is about.
    pub field: String,
    pub message: String,
}

/// What an engine-led side needs to reach its enemy (T5-084): the least
/// ticks, its slowest line unit marching straight there, and the most it
/// may add by standing at its approach distance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Approach {
    pub side: usize,
    /// Metres the side has to cover (half the gap when the enemy is led by
    /// the AI too, and comes to meet it).
    pub metres: f32,
    pub least_ticks: u32,
    /// The profile's `standoff_max_ticks`.
    pub standoff_ticks: u32,
}

/// The approach of every engine-led side of the scenario.
pub fn approaches(scenario: &Scenario, regs: &Registries) -> Vec<Approach> {
    let map = loaded_map(scenario, regs);
    let all = regiments(scenario, regs, map.as_ref());
    approaches_of(scenario, regs, &all)
}

fn approaches_of(scenario: &Scenario, regs: &Registries, all: &[Reg<'_>]) -> Vec<Approach> {
    let mut out = Vec::new();
    for side in 0..scenario.setup.sides.len() {
        if !led_by_the_ai(scenario, side) {
            continue;
        }
        let (Some(profile), Some(centre)) = (profile_of(scenario, side, regs), centroid(all, side))
        else {
            continue;
        };
        let Some((enemy, gap)) = all
            .iter()
            .filter(|e| e.side != side && e.count() > 0)
            .map(|e| (e, distance(e.pos, centre)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
        else {
            continue;
        };
        let metres = if led_by_the_ai(scenario, enemy.side) {
            gap / 2.0
        } else {
            gap
        };
        // The line is the side's infantry and cavalry; a side of missiles
        // alone walks at their pace.
        let pace = |missiles: bool| {
            all.iter()
                .filter(|r| r.side == side && (missiles || r.missile().is_none()))
                .flat_map(|r| r.groups.iter().map(|(u, _)| f(u.speed_march)))
                .filter(|v| *v > 0.0)
                .min_by(|a, b| a.total_cmp(b))
        };
        let Some(speed) = pace(false).or_else(|| pace(true)) else {
            continue;
        };
        out.push(Approach {
            side,
            metres,
            least_ticks: (metres / speed * TICKS_PER_SECOND as f32).ceil() as u32,
            standoff_ticks: profile.standoff_max_ticks,
        });
    }
    out
}

fn loaded_map(scenario: &Scenario, regs: &Registries) -> Option<LoadedMap> {
    let handle = regs.maps.lookup(&scenario.setup.map_id)?;
    LoadedMap::from_def(regs.maps.get(handle), regs.rules.movement.zone_cell).ok()
}

/// The five warnings of T5-084 for one scenario. `tick_limit` is the
/// band's, for a band file.
pub fn lint(scenario: &Scenario, tick_limit: Option<u32>, regs: &Registries) -> Vec<Finding> {
    let map = loaded_map(scenario, regs);
    let all = regiments(scenario, regs, map.as_ref());
    let rules = &regs.rules;
    // SIM-WTH-003 (T5-030): the scenario's weather tires the walk too.
    let weather_fatigue =
        il_sim_battle::resources::WeatherRes::of(scenario.setup.weather, rules.weather.as_ref())
            .fatigue_mult;
    let mut out = Vec::new();

    // ---- tired on arrival ------------------------------------------------
    // The regiments a scripted order sends at the enemy walk the whole way
    // without a rest (an engine-led line rests at its approach distance,
    // SIM-AI-011, and is not judged here).
    let mut walkers: Vec<u32> = scenario
        .commands
        .iter()
        .filter_map(|c| match &c.kind {
            CommandKind::Move { regiments, .. }
            | CommandKind::AttackMove { regiments, .. }
            | CommandKind::AttackRegiment { regiments, .. } => Some(regiments.iter().map(|r| r.0)),
            _ => None,
        })
        .flatten()
        .collect();
    walkers.sort_unstable();
    walkers.dedup();
    let tired = f(rules.fatigue.thresholds[1]);
    for r in all.iter().filter(|r| walkers.contains(&r.id)) {
        if led_by_the_ai(scenario, r.side) {
            continue;
        }
        let Some((enemy, d)) = nearest_enemy(&all, r) else {
            continue;
        };
        // The worst of its groups: the one that tires most over the walk.
        let worst = r
            .groups
            .iter()
            .filter(|(u, _)| f(u.speed_walk) > 0.0)
            .map(|(u, _)| {
                let rate = f(fatigue_rate(
                    Activity::Walk,
                    u.armour,
                    u.fatigue_rate_mult,
                    il_core::S::ONE,
                    weather_fatigue,
                    &rules.fatigue,
                ));
                (*u, r.fatigue + rate * d / f(u.speed_walk))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((unit, arrives)) = worst
            && arrives >= tired
        {
            out.push(Finding {
                code: codes::SCENARIO_TIRED_ON_ARRIVAL,
                field: r.field.clone(),
                message: format!(
                    "regiment {} ({}) walks {:.0} m to its nearest enemy, regiment {}, and arrives with a fatigue of {:.2}: Tired begins at {:.2} (it starts at {:.2}; walking costs this unit {:.4} a metre)",
                    r.id,
                    unit.id,
                    d,
                    enemy.id,
                    arrives,
                    tired,
                    r.fatigue,
                    (arrives - r.fatigue) / d.max(1.0),
                ),
            });
        }
    }

    // ---- a missile that reaches the place the AI rests -------------------
    // An engine-led line stands at `approach_distance` from the enemy's
    // front for up to `standoff_max_ticks`. A missile of that enemy which
    // reaches the place from where it stands, and has the time there to
    // shoot everything it carries, decides the battle before it is joined.
    // An enemy the AI leads too is not judged: its missiles skirmish as its
    // own profile says, and that exchange is what the stand is for.
    for side in 0..scenario.setup.sides.len() {
        if !led_by_the_ai(scenario, side) {
            continue;
        }
        let (Some(profile), Some(centre)) =
            (profile_of(scenario, side, regs), centroid(&all, side))
        else {
            continue;
        };
        let approach = f(profile.approach_distance);
        for enemy_side in
            (0..scenario.setup.sides.len()).filter(|s| *s != side && !led_by_the_ai(scenario, *s))
        {
            // The enemy's front: its regiment nearest the side that closes.
            let Some(front) = all
                .iter()
                .filter(|e| e.side == enemy_side && e.count() > 0)
                .map(|e| distance(e.pos, centre))
                .min_by(|a, b| a.total_cmp(b))
            else {
                continue;
            };
            for m in all.iter().filter(|e| e.side == enemy_side) {
                let Some(missile) = m.missile() else {
                    continue;
                };
                // How far behind its own front the missile unit stands.
                let behind = (distance(m.pos, centre) - front).max(0.0);
                let range = f(missile.range);
                let volleys = profile.standoff_max_ticks / u32::from(missile.reload_ticks.max(1));
                if missile.ammo > 0
                    && range > approach + behind
                    && volleys >= u32::from(missile.ammo)
                {
                    out.push(Finding {
                        code: codes::SCENARIO_MISSILE_OUTRANGES_APPROACH,
                        field: m.field.clone(),
                        message: format!(
                            "regiment {} shoots {:.0} m and stands {:.0} m behind its side's front; side {side}, led by the AI, rests its line {:.0} m from that front (`approach_distance` of `{}`) for up to {} ticks (`standoff_max_ticks`), time for all {} of its volleys",
                            m.id,
                            range,
                            behind,
                            approach,
                            profile.id,
                            profile.standoff_max_ticks,
                            missile.ammo,
                        ),
                    });
                }
            }
        }
    }

    // ---- a regiment two deaths break -------------------------------------
    let reference = f(rules.morale.casualty_rate_ref);
    for r in &all {
        let n = r.count();
        if n > 0 && reference > 0.0 && (n as f32) * reference < 2.0 {
            out.push(Finding {
                code: codes::SCENARIO_TWO_DEATHS_BREAK,
                field: r.field.clone(),
                message: format!(
                    "regiment {} has {n} soldiers: its casualty factor is full at {:.1} deaths in five seconds (`morale.casualty_rate_ref` {reference} of its strength), so its second death already drains morale at the full `w.casualty_rate`; {} soldiers or more take two deaths without it",
                    r.id,
                    n as f32 * reference,
                    (2.0 / reference).ceil(),
                ),
            });
        }
    }

    // ---- a charge that ends before the regiment has struck ---------------
    let window = rules.combat.charge_window_ticks;
    let mut told: Vec<&il_data::ContentId> = Vec::new();
    for r in &all {
        for (u, _) in &r.groups {
            if window > 0
                && f(u.charge_bonus) > 0.0
                && u32::from(u.attack_interval_ticks) > u32::from(window)
                && !told.contains(&&u.id)
            {
                told.push(&u.id);
                out.push(Finding {
                    code: codes::SCENARIO_CHARGE_WINDOW_SHORT,
                    field: r.field.clone(),
                    message: format!(
                        "{} has a `charge_bonus` and strikes every {} ticks, its soldiers' first blows spread over that interval (SIM-CMBT-010); `combat.charge_window_ticks` is {window}, so the charge is over before some of them have struck once",
                        u.id, u.attack_interval_ticks,
                    ),
                });
            }
        }
    }

    // ---- a limit that ends before the AI arrives -------------------------
    let limit = tick_limit.unwrap_or(scenario.setup.time_limit_ticks);
    let what = if tick_limit.is_some() {
        "bands.tick_limit"
    } else {
        "time_limit_ticks"
    };
    for a in approaches_of(scenario, regs, &all) {
        if a.least_ticks > limit {
            out.push(Finding {
                code: codes::SCENARIO_LIMIT_BEFORE_CONTACT,
                field: what.to_string(),
                message: format!(
                    "side {}, led by the AI, needs at least {} ticks to reach its enemy ({:.0} m at its slowest line unit's march) and may stand up to {} more at its approach distance; `{what}` is {limit}",
                    a.side, a.least_ticks, a.metres, a.standoff_ticks,
                ),
            });
        }
    }
    out
}

/// The scenario's own `lint_allow: [{ code, reason }]`, as written.
pub fn waivers(json: &serde_json::Value) -> Vec<(String, String)> {
    json.get("lint_allow")
        .and_then(|v| v.as_array())
        .map(|all| {
            all.iter()
                .filter_map(|w| {
                    Some((
                        w.get("code")?.as_str()?.to_string(),
                        w.get("reason")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One file's findings as diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    /// A warning per finding the file does not allow, and one per
    /// `lint_allow` entry that allows nothing.
    pub warnings: Vec<Diagnostic>,
    /// One note per code the file's `lint_allow` names and the scenario
    /// raises: the first finding's message, how many more there are, and
    /// the reason the file gives.
    pub notes: Vec<Diagnostic>,
}

/// Sorts one file's findings by its own `lint_allow`.
pub fn read(path: &Path, json: &serde_json::Value, findings: &[Finding]) -> Read {
    let waived = waivers(json);
    let mut count = vec![0usize; waived.len()];
    let mut first: Vec<Option<&Finding>> = vec![None; waived.len()];
    let mut out = Read::default();
    for finding in findings {
        match waived
            .iter()
            .position(|(code, _)| code == finding.code.as_str())
        {
            Some(i) => {
                count[i] += 1;
                first[i].get_or_insert(finding);
            }
            None => out.warnings.push(
                Diagnostic::new(finding.code, PathBuf::from(path), finding.message.clone())
                    .field(finding.field.clone())
                    .warning(),
            ),
        }
    }
    for (i, (code, reason)) in waived.iter().enumerate() {
        match first[i] {
            Some(finding) => {
                let more = match count[i] - 1 {
                    0 => String::new(),
                    n => format!(" (and {n} more of this kind)"),
                };
                out.notes.push(
                    Diagnostic::new(
                        finding.code,
                        PathBuf::from(path),
                        format!("{}{more}. Allowed by the file: {reason}", finding.message),
                    )
                    .field(finding.field.clone())
                    .warning(),
                );
            }
            None => out.warnings.push(
                Diagnostic::new(
                    codes::SCENARIO_WAIVER_UNUSED,
                    PathBuf::from(path),
                    format!("`lint_allow` names `{code}`, which this scenario does not raise"),
                )
                .field(format!("lint_allow[{i}]"))
                .warning(),
            ),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(code: Code, field: &str) -> Finding {
        Finding {
            code,
            field: field.to_string(),
            message: format!("about {field}"),
        }
    }

    #[test]
    fn a_file_without_allowances_warns_of_every_finding() {
        let json = serde_json::json!({});
        let found = [
            finding(codes::SCENARIO_TWO_DEATHS_BREAK, "sides[0].regiments[0]"),
            finding(codes::SCENARIO_TWO_DEATHS_BREAK, "sides[1].regiments[0]"),
        ];
        let read = read(Path::new("a.json5"), &json, &found);
        assert_eq!(read.warnings.len(), 2);
        assert!(read.notes.is_empty());
        assert_eq!(read.warnings[1].field, "sides[1].regiments[0]");
        assert!(!read.warnings[0].is_error());
    }

    #[test]
    fn an_allowance_makes_one_note_of_its_code_and_leaves_the_rest() {
        let json = serde_json::json!({ "lint_allow": [
            { "code": "scenario.two_deaths_break", "reason": "the guard is meant to be brittle" },
        ]});
        let found = [
            finding(codes::SCENARIO_TWO_DEATHS_BREAK, "sides[0].regiments[0]"),
            finding(codes::SCENARIO_TIRED_ON_ARRIVAL, "sides[0].regiments[1]"),
            finding(codes::SCENARIO_TWO_DEATHS_BREAK, "sides[1].regiments[0]"),
        ];
        let read = read(Path::new("a.json5"), &json, &found);
        assert_eq!(read.warnings.len(), 1);
        assert_eq!(read.warnings[0].code, codes::SCENARIO_TIRED_ON_ARRIVAL);
        assert_eq!(read.notes.len(), 1);
        assert_eq!(read.notes[0].code, codes::SCENARIO_TWO_DEATHS_BREAK);
        assert_eq!(read.notes[0].field, "sides[0].regiments[0]");
        assert_eq!(
            read.notes[0].message,
            "about sides[0].regiments[0] (and 1 more of this kind). Allowed by the file: the guard is meant to be brittle"
        );
    }

    #[test]
    fn an_allowance_that_allows_nothing_is_a_warning() {
        let json = serde_json::json!({ "lint_allow": [
            { "code": "scenario.tired_on_arrival", "reason": "they were meant to walk far" },
        ]});
        let read = read(Path::new("a.json5"), &json, &[]);
        assert!(read.notes.is_empty());
        assert_eq!(read.warnings.len(), 1);
        assert_eq!(read.warnings[0].code, codes::SCENARIO_WAIVER_UNUSED);
        assert_eq!(read.warnings[0].field, "lint_allow[0]");
    }
}
