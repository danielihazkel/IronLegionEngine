//! Observations (T4-021; Agent Interface Spec §6.3 and §6.4, TDD §19,
//! REQ-AGT-010, REQ-AGT-012): the state of a battle at a tick as JSON, in
//! the shape of `docs/schemas/observation.schema.json`.
//!
//! [`observe`] reads a captured [`BattleFrame`] and nothing else. The fair
//! view is built by listing what a player may be shown (its own regiments
//! as their cards show them, the enemies its sides see, a mark for each one
//! they remember), never by taking the debug view and removing from it: a
//! field that is not written here cannot leak.
//!
//! Positions are `[x, y]` in metres rounded to a millimetre and angles are
//! radians rounded to four decimals, as a Command takes them.

// Rounding for print is the only arithmetic here; nothing feeds the sim.
#![allow(clippy::float_arithmetic)]

use il_core::{Angle, PlayerId, RegimentId, S, Scalar, StateHash, V2};
use il_sim_battle::components::{MoraleState, OrderKind, SoldierState};
use il_sim_battle::morale::fatigue::fatigue_state;
use il_sim_battle::{
    BattleFrame, BattlePhase, FireMode, FrameDetail, RegimentRow, Role, SoldierRow,
};
use serde_json::{Map, Value, json};

/// Whose eyes an observation is taken through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// What the UI may show this player (Agent Interface Spec §6.3).
    Fair(PlayerId),
    /// Everything, with exact values, paths and the engine AI's plans.
    Debug,
}

/// How much an observation holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    /// The header and every side's totals.
    Summary,
    /// Plus the regiment lists.
    Regiments,
    /// Plus a sample of the living soldiers.
    Soldiers,
}

impl Detail {
    pub const NAMES: [&'static str; 3] = ["summary", "regiments", "soldiers"];

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "summary" => Some(Detail::Summary),
            "regiments" => Some(Detail::Regiments),
            "soldiers" => Some(Detail::Soldiers),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Detail::Summary => "summary",
            Detail::Regiments => "regiments",
            Detail::Soldiers => "soldiers",
        }
    }
}

/// What a frame must be captured with for `view`: paths and plans are what
/// the debug view adds, and a fair view never asks the sim for them.
pub fn frame_detail(view: View) -> FrameDetail {
    let debug = view == View::Debug;
    FrameDetail {
        formation: false,
        paths: debug,
        spatial: false,
        ai: debug,
    }
}

/// `x` rounded to `places` decimals, as a JSON number.
pub(crate) fn rounded(x: f32, places: i32) -> Value {
    let scale = 10f64.powi(places);
    json!((f64::from(x) * scale).round() / scale)
}

/// A length or a coordinate: metres, to the millimetre.
fn metres(x: S) -> Value {
    rounded(x.to_f32_render(), 3)
}

/// A value the debug view gives exactly: four decimals.
fn exact(x: S) -> Value {
    rounded(x.to_f32_render(), 4)
}

fn pair(p: V2) -> Value {
    json!([metres(p.x), metres(p.y)])
}

fn angle(a: Angle<S>) -> Value {
    rounded(a.radians().to_f32_render(), 4)
}

pub(crate) fn phase_name(phase: BattlePhase) -> &'static str {
    match phase {
        BattlePhase::Deployment => "Deployment",
        BattlePhase::Battle => "Battle",
        BattlePhase::Pursuit => "Pursuit",
        BattlePhase::Ended => "Ended",
    }
}

fn morale_state_name(state: MoraleState) -> String {
    format!("{state:?}")
}

fn soldier_state_name(state: SoldierState) -> &'static str {
    match state {
        SoldierState::Idle => "Idle",
        SoldierState::MoveToSlot => "MoveToSlot",
        SoldierState::Fighting => "Fighting",
        SoldierState::Routing => "Routing",
        SoldierState::Withdrawing => "Withdrawing",
        SoldierState::Dead => "Dead",
    }
}

/// The frame as one viewer reads it.
struct Observer<'a> {
    frame: &'a BattleFrame,
    view: View,
    /// The sides of the fair view's player; empty in the debug view.
    own: Vec<u8>,
}

impl Observer<'_> {
    fn is_own(&self, row: &RegimentRow) -> bool {
        self.own.contains(&row.side)
    }

    /// Whether one of the player's sides sees the regiment now.
    fn sees(&self, id: RegimentId) -> bool {
        self.own.iter().any(|side| self.frame.visible(*side, id))
    }

    fn unit_id(&self, row: &RegimentRow) -> String {
        self.frame.regs().units.id_of(row.unit).to_string()
    }

    /// Every side's totals, as the casualties line counts them
    /// (`il_app::battle_ui::tallies`): alive is the soldier count, fled the
    /// fled plus the withdrawn, killed what is left of the initial strength.
    fn sides(&self) -> Value {
        let sides = self.frame.sides();
        let mut totals = vec![(0u32, 0u32, 0u32); sides.len()];
        for r in self.frame.regiments() {
            if let Some(t) = totals.get_mut(usize::from(r.side)) {
                let fled = u32::from(r.fled) + u32::from(r.withdrawn);
                t.0 += r.soldier_count;
                t.1 += u32::from(r.initial)
                    .saturating_sub(r.soldier_count)
                    .saturating_sub(fled);
                t.2 += fled;
            }
        }
        sides
            .iter()
            .zip(totals)
            .enumerate()
            .map(|(i, (side, (alive, killed, fled)))| {
                json!({
                    "side": i,
                    "player": side.player.0,
                    "faction": side.faction.to_string(),
                    "own": self.own.contains(&(i as u8)),
                    "alive": alive,
                    "killed": killed,
                    "fled": fled,
                })
            })
            .collect()
    }

    /// A regiment as its owner's cards show it; the debug view adds the
    /// exact values.
    fn regiment(&self, row: &RegimentRow) -> Value {
        let frame = self.frame;
        let regs = frame.regs();
        let debug = self.view == View::Debug;
        let groups: Vec<Value> = frame
            .regiment_units(row.id)
            .iter()
            .zip(frame.regiment_living_by_group(row.id))
            .map(|(group, alive)| {
                json!({ "unit": regs.units.id_of(group.unit).to_string(), "alive": alive })
            })
            .collect();
        let goes_somewhere = matches!(row.order, OrderKind::Move | OrderKind::AttackMove);
        let order = json!({
            "kind": format!("{:?}", row.order),
            "target": if goes_somewhere { pair(row.order_target) } else { Value::Null },
            "target_regiment": match row.order {
                OrderKind::AttackRegiment => json!(row.order_target_regiment.map(|r| r.0)),
                _ => Value::Null,
            },
            "speed": format!("{:?}", row.order_speed),
        });
        let fire = match row.fire {
            None => Value::Null,
            Some(mode) => {
                let (name, target) = match mode {
                    FireMode::FireAtWill => ("FireAtWill", row.fire_target),
                    FireMode::Hold => ("Hold", row.fire_target),
                    FireMode::Target(id) => ("Target", Some(id)),
                };
                json!({ "mode": name, "target": target.map(|r| r.0) })
            }
        };
        let abilities: Vec<Value> = frame
            .abilities(row.id)
            .iter()
            .map(|a| {
                json!({
                    "ability": regs.abilities.id_of(a.ability).to_string(),
                    "cooldown_ticks": a.cooldown,
                })
            })
            .collect();
        let statuses: Vec<Value> = frame
            .statuses(row.id)
            .iter()
            .map(|s| {
                json!({
                    "ability": regs.abilities.id_of(s.ability).to_string(),
                    "remaining_ticks": s.remaining,
                    "stacks": s.stacks,
                    "hostile": s.hostile,
                })
            })
            .collect();
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| {
            out.insert(key.to_string(), value);
        };
        put("id", json!(row.id.0));
        put("side", json!(row.side));
        put("unit", json!(self.unit_id(row)));
        put("groups", Value::Array(groups));
        put("pos", pair(row.anchor_pos));
        put("facing", angle(row.anchor_facing));
        put("strength", json!(row.soldier_count));
        put("initial", json!(row.initial));
        // The selection card prints morale with no decimals; a player is
        // shown no more than that.
        put(
            "morale",
            if debug {
                exact(row.morale)
            } else {
                rounded(row.morale.to_f32_render(), 0)
            },
        );
        put("morale_state", json!(morale_state_name(row.morale_state)));
        put(
            "fatigue_state",
            json!(format!(
                "{:?}",
                fatigue_state(row.fatigue_mean, &regs.rules.fatigue)
            )),
        );
        put("order", order);
        put("engaged", json!(row.engaged));
        put(
            "formation",
            json!(regs.formations.id_of(row.formation).to_string()),
        );
        put("ranks", json!(row.ranks));
        put("files", json!(row.files));
        put(
            "volleys",
            if row.fire.is_some() {
                json!(frame.ammo(row.id))
            } else {
                Value::Null
            },
        );
        put("fire", fire);
        put("abilities", Value::Array(abilities));
        put("statuses", Value::Array(statuses));
        if debug {
            put("fatigue", exact(row.fatigue_mean));
            put("integrity", exact(row.integrity));
            put("energy", exact(row.energy));
            put("rout_count", json!(row.rout_count));
            put("los_radius", metres(frame.los_radius(row.id)));
            let seen_by: Vec<u8> = (0..frame.sides().len() as u8)
                .filter(|side| frame.visible(*side, row.id))
                .collect();
            put("seen_by", json!(seen_by));
            let path: Vec<Value> = frame
                .path(row.id)
                .map(|p| {
                    p.waypoints
                        .iter()
                        .skip(usize::from(p.next))
                        .map(|w| pair(w.p))
                        .collect()
                })
                .unwrap_or_default();
            put("path", Value::Array(path));
        }
        Value::Object(out)
    }

    /// A regiment of another side in view: what its sprites show, and
    /// nothing else (the owner's decision of 2026-12-07).
    fn enemy(&self, row: &RegimentRow) -> Value {
        json!({
            "id": row.id.0,
            "side": row.side,
            "unit": self.unit_id(row),
            "pos": pair(row.anchor_pos),
            "facing": angle(row.anchor_facing),
            "strength": row.soldier_count,
            "routing": matches!(row.morale_state, MoraleState::Routing | MoraleState::Shattered),
            "withdrawing": row.order == OrderKind::Withdraw,
        })
    }

    /// The freshest memory the player's sides hold of a regiment none of
    /// them sees now.
    fn mark(&self, row: &RegimentRow) -> Option<Value> {
        let seen = self
            .own
            .iter()
            .filter_map(|side| self.frame.seen(*side, row.id))
            .max_by_key(|seen| seen.tick)?;
        Some(json!({
            "id": row.id.0,
            "side": row.side,
            "pos": pair(seen.pos),
            "facing": angle(seen.facing),
            "strength": seen.count,
            "seen_tick": seen.tick.0,
        }))
    }

    fn soldier(&self, s: &SoldierRow) -> Value {
        let mut out = Map::new();
        out.insert("id".to_string(), json!(s.id.0));
        out.insert("regiment".to_string(), json!(s.regiment.0));
        out.insert("pos".to_string(), pair(s.pos));
        out.insert("facing".to_string(), angle(s.facing));
        out.insert("state".to_string(), json!(soldier_state_name(s.state)));
        if self.view == View::Debug {
            out.insert("hp".to_string(), exact(s.hp));
            out.insert("fatigue".to_string(), exact(s.fatigue));
            out.insert("target".to_string(), json!(s.target.map(|t| t.0)));
            if let Some(ammo) = s.ammo {
                out.insert("ammo".to_string(), json!(ammo));
            }
        }
        Value::Object(out)
    }

    /// The engine's plan of each side it decides for.
    fn plans(&self) -> Value {
        (0..self.frame.sides().len() as u8)
            .filter_map(|side| {
                let plan = self.frame.ai_plan(side)?;
                let assignments: Vec<Value> = plan
                    .assignments
                    .iter()
                    .map(|a| {
                        let mut row = Map::new();
                        row.insert("regiment".to_string(), json!(a.regiment.0));
                        let (name, target) = match a.role {
                            Role::Line { .. } => ("Line", None),
                            Role::Skirmish { .. } => ("Skirmish", None),
                            Role::Reserve { .. } => ("Reserve", None),
                            Role::Flank { charge, .. } => ("Flank", charge),
                            Role::Counter { .. } => ("Counter", None),
                            Role::Screen { .. } => ("Screen", None),
                            Role::Committed { target } => ("Committed", Some(target)),
                            Role::Bodyguard => ("Bodyguard", None),
                        };
                        row.insert("role".to_string(), json!(name));
                        if let Some(slot) = a.role.slot() {
                            row.insert("slot".to_string(), pair(slot));
                        }
                        if let Some(target) = target {
                            row.insert("target".to_string(), json!(target.0));
                        }
                        Value::Object(row)
                    })
                    .collect();
                // Why the line steps or stands (T5-080): the note of the
                // side's last army decision, read as the AI read it.
                let note = self.frame.ai_line_note(side);
                let (advance, holding_for): (Value, Vec<&str>) = match note {
                    _ if plan.charging => (json!("charging"), Vec::new()),
                    None => (Value::Null, Vec::new()),
                    Some(n) if n.stepped => (json!("stepping"), Vec::new()),
                    Some(n) if n.to_strike > n.goal => (json!("holding"), vec!["not_dressed"]),
                    Some(n) if (n.skirmishing || n.tired) && !n.expired => {
                        let mut why = Vec::new();
                        if n.skirmishing {
                            why.push("waiting_for_missiles");
                        }
                        if n.tired {
                            why.push("resting");
                        }
                        (json!("holding"), why)
                    }
                    Some(_) => (json!("arrived"), Vec::new()),
                };
                let standoff = match plan.standoff_since {
                    None => Value::Null,
                    Some(since) => json!({
                        "since": since.0,
                        "ticks": self.frame.tick().0.saturating_sub(since.0),
                        "max_ticks": note.map(|n| n.standoff_max_ticks),
                    }),
                };
                Some(json!({
                    "side": side,
                    "stance": format!("{:?}", plan.stance),
                    "decided_at": plan.decided_at.0,
                    "target": pair(plan.target),
                    "line": {
                        "anchor": pair(plan.line_anchor),
                        "facing": angle(plan.line_facing),
                        "width": metres(plan.line_width),
                        "advance": advance,
                        "holding_for": holding_for,
                        "to_strike": note.map(|n| metres(n.to_strike)),
                        "goal": note.map(|n| metres(n.goal)),
                        "lag": note.map(|n| metres(n.lag)),
                        "lag_limit": note.map(|n| metres(n.lag_limit)),
                        "fatigue": note.map(|n| exact(n.fatigue)),
                    },
                    "standoff": standoff,
                    "formed": plan.formed,
                    "charging": plan.charging,
                    "assignments": assignments,
                }))
            })
            .collect()
    }
}

/// What Stage 14 did to a regiment's morale in the frame's tick, for its
/// trace (T5-080): each factor's signed morale per second (`w × x`,
/// SIM-MOR-010..024), the status effects' per second (SIM-MOR-027), the
/// morale taken at once by shocks, and whether the sum was cut to
/// `[0, 100]`. `after = before − shocks + (Σ factors + status) / 20`
/// unless `clamped`. `Null` when the frame holds no note of the regiment
/// (tick 0, a restored battle's first look, an empty regiment).
pub fn morale_trace(frame: &BattleFrame, id: RegimentId) -> Value {
    let Some(note) = frame.morale_note(id) else {
        return Value::Null;
    };
    let rates = il_sim_battle::morale::factor_rates(&note.x, &frame.regs().rules.morale.w);
    let factors: Map<String, Value> = il_sim_battle::morale::FACTOR_NAMES
        .iter()
        .zip(rates)
        // A factor at rest under a negative weight is zero, not minus zero.
        .map(|(name, rate)| ((*name).to_string(), exact(rate + S::ZERO)))
        .collect();
    json!({
        "before": exact(note.before),
        "after": exact(note.after),
        "shocks": exact(note.shocks),
        "status": exact(note.status_per_s),
        "clamped": note.clamped,
        "factors": factors,
    })
}

/// The rows `il_cli inspect --summary` prints (T5-080): one per regiment
/// of a debug observation at detail `regiments`, each value taken from the
/// observation as it stands.
pub fn summary_rows(observation: &Value) -> Vec<Value> {
    let tick = &observation["tick"];
    observation["regiments"]
        .as_array()
        .map(|all| {
            all.iter()
                .map(|r| {
                    json!({
                        "tick": tick,
                        "id": r["id"],
                        "side": r["side"],
                        "unit": r["unit"],
                        "pos": r["pos"],
                        "strength": r["strength"],
                        "initial": r["initial"],
                        "morale": r["morale"],
                        "morale_state": r["morale_state"],
                        "fatigue": r["fatigue"],
                        "fatigue_state": r["fatigue_state"],
                        "order": r["order"]["kind"],
                        "engaged": r["engaged"],
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The observation of `frame` for `view` at `detail`. `hash` is the state
/// hash of the frame's tick (a frame does not carry one). For a debug view
/// the frame must have been captured with [`frame_detail`]'s paths and
/// plans, or those lists come back empty. `max_soldiers` caps the soldier
/// list of detail `soldiers`: beyond it every k-th living soldier in
/// ascending id order is listed.
pub fn observe(
    frame: &BattleFrame,
    hash: StateHash,
    view: View,
    detail: Detail,
    max_soldiers: u32,
) -> Value {
    let own: Vec<u8> = match view {
        View::Fair(player) => frame
            .sides()
            .iter()
            .enumerate()
            .filter(|(_, side)| side.player == player)
            .map(|(i, _)| i as u8)
            .collect(),
        View::Debug => Vec::new(),
    };
    let o = Observer { frame, view, own };
    let map = frame.map();
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        out.insert(key.to_string(), value);
    };
    put("v", json!(1));
    put("tick", json!(frame.tick().0));
    put("phase", json!(phase_name(frame.phase())));
    put("hash", json!(hash.to_string()));
    put(
        "view",
        json!(match view {
            View::Fair(_) => "fair",
            View::Debug => "debug",
        }),
    );
    put(
        "as",
        match view {
            View::Fair(player) => json!(player.0),
            View::Debug => Value::Null,
        },
    );
    put("detail", json!(detail.name()));
    put(
        "map",
        json!({ "id": map.id.to_string(), "size": [metres(map.width), metres(map.height)] }),
    );
    put("sides", o.sides());
    if detail >= Detail::Regiments {
        match view {
            View::Debug => {
                put(
                    "regiments",
                    frame.regiments().map(|r| o.regiment(&r)).collect(),
                );
                put("plans", o.plans());
            }
            View::Fair(_) => {
                let mut regiments = Vec::new();
                let mut enemies = Vec::new();
                let mut marks = Vec::new();
                for r in frame.regiments() {
                    if o.is_own(&r) {
                        regiments.push(o.regiment(&r));
                    } else if o.sees(r.id) {
                        enemies.push(o.enemy(&r));
                    } else if let Some(mark) = o.mark(&r) {
                        marks.push(mark);
                    }
                }
                put("regiments", Value::Array(regiments));
                put("enemies", Value::Array(enemies));
                put("marks", Value::Array(marks));
            }
        }
    }
    if detail >= Detail::Soldiers {
        // A fair view lists the soldiers of the regiments it lists whole or
        // sees: one lookup table by regiment, filled once.
        let shown: std::collections::BTreeSet<RegimentId> = match view {
            View::Debug => frame.regiments().map(|r| r.id).collect(),
            View::Fair(_) => frame
                .regiments()
                .filter(|r| o.is_own(r) || o.sees(r.id))
                .map(|r| r.id)
                .collect(),
        };
        let mut soldiers: Vec<SoldierRow> = frame
            .soldiers_unordered()
            .filter(|s| s.state != SoldierState::Dead && shown.contains(&s.regiment))
            .collect();
        soldiers.sort_by_key(|s| s.id);
        let cap = max_soldiers.max(1) as usize;
        let every = soldiers.len().div_ceil(cap).max(1);
        put(
            "soldiers",
            soldiers
                .iter()
                .step_by(every)
                .map(|s| o.soldier(s))
                .collect(),
        );
        put("sampled_every", json!(every));
    }
    Value::Object(out)
}
