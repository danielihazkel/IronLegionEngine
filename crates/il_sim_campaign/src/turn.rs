//! A turn: taking commands and playing the turn on (SIM-CAMP-001).
//!
//! `apply` checks a command for its faction and the phase and carries it
//! out at once. When the last played faction has ended its turn the world
//! runs on by itself through the `AiPhase`, `Resolution` and `TurnEnd` and
//! rests again in the next turn's `PlayerPhase`.
//!
//! The steps below are named and ordered; one that does nothing yet waits
//! for the task its comment names. Built so far: the armies' movement,
//! where a battle stops the turn (T5-021), and the last step, destruction
//! and victory.
//!
//! Resolution is the one phase that can stop in the middle. A move that
//! meets an enemy leaves a `PendingBattle` and returns; the battle's
//! answer goes on from the army after the attacker (`resolve_on`). Nothing
//! else is kept for it: the armies still to move are those of a greater id.

use il_core::{ArmyId, BattleId, FactionId, ProvinceId, S, Scalar};

use crate::battle::Meeting;
use crate::command::{
    AutoResolveMode, CampaignCommand, CampaignCommandKind, RejectReason, Rejection,
};
use crate::event::{CampaignEvent, CampaignOutput};
use crate::phase::TurnPhase;
use crate::world::{Army, CampaignWorld, DiplomacyOrder, General, PendingBattle, Relation};

type Events = Vec<CampaignEvent>;
type Step = fn(&mut CampaignWorld, &mut Events);

/// `Resolution`, in order. `move_armies` is where a battle stops the turn.
const RESOLUTION: [&str; 2] = ["apply_diplomacy", "move_armies"];

/// `TurnEnd`, in order.
const TURN_END: [(&str, Step); 10] = [
    ("economy", economy),
    ("population", population),
    ("public_order", public_order),
    ("construction", construction),
    ("research", research),
    ("recruitment", recruitment),
    ("replenish", replenish),
    ("winter", winter),
    ("attitudes", attitudes),
    ("destruction_and_victory", destruction_and_victory),
];

/// The names of a turn's steps in the order they run, for the documents'
/// test and the tools.
pub fn step_names() -> Vec<&'static str> {
    core::iter::once("ai_phase")
        .chain(RESOLUTION.iter().copied())
        .chain(TURN_END.iter().map(|(name, _)| *name))
        .collect()
}

impl CampaignWorld {
    /// One command of one faction. `EndTurn` of the last faction waited
    /// for plays the turn on.
    pub fn apply(&mut self, command: &CampaignCommand) -> Result<CampaignOutput, Rejection> {
        let refuse = |reason| {
            Err(Rejection {
                command: command.clone(),
                reason,
            })
        };
        let Some(faction) = self.factions.get(usize::from(command.faction.0)) else {
            return refuse(RejectReason::UnknownFaction);
        };
        if faction.destroyed {
            return refuse(RejectReason::FactionDestroyed);
        }
        // A battle's answer is taken only while that battle waits, and
        // while one waits nothing else is.
        let answers = matches!(
            command.kind,
            CampaignCommandKind::AutoResolve { .. } | CampaignCommandKind::ApplyBattleResult { .. }
        );
        if answers {
            let (CampaignCommandKind::AutoResolve { battle, .. }
            | CampaignCommandKind::ApplyBattleResult { battle, .. }) = &command.kind
            else {
                unreachable!("matched above");
            };
            let Some(pending) = self.pending.clone().filter(|p| p.id == *battle) else {
                return refuse(RejectReason::NoBattlePending);
            };
            // Either leader that a person plays may answer; the first
            // valid answer decides.
            let attacker = self.army(pending.attacker).map(|a| a.faction);
            let leads = attacker == Some(command.faction) || pending.defender == command.faction;
            if !faction.human || !leads {
                return refuse(RejectReason::NotYourBattle);
            }
            if command.seq != faction.next_seq {
                return refuse(RejectReason::OutOfSequence);
            }
            let (result, mode) = match &command.kind {
                CampaignCommandKind::AutoResolve {
                    mode: AutoResolveMode::Simulated,
                    ..
                } => return refuse(RejectReason::SimulatedElsewhere),
                CampaignCommandKind::AutoResolve { mode, .. } => {
                    (self.formula_result(&pending), Some(*mode))
                }
                CampaignCommandKind::ApplyBattleResult { result, .. } => {
                    if !crate::apply_result::result_fits(&self.battle_setup(&pending), result) {
                        return refuse(RejectReason::BadResult);
                    }
                    ((**result).clone(), None)
                }
                _ => unreachable!("matched above"),
            };
            let mut events = Vec::new();
            self.pending = None;
            self.settle(&pending, &result, mode, &mut events);
            self.factions[usize::from(command.faction.0)].next_seq += 1;
            // The turn goes on from the army after the attacker.
            self.resolve_on(Some(pending.attacker), &mut events);
            return Ok(CampaignOutput {
                events,
                waiting: self.waiting(),
            });
        }
        if self.pending.is_some() {
            return refuse(RejectReason::BattlePending);
        }
        if !faction.human || faction.ended || self.phase != TurnPhase::PlayerPhase {
            return refuse(RejectReason::NotYourPhase);
        }
        if command.seq != faction.next_seq {
            return refuse(RejectReason::OutOfSequence);
        }
        let mut events = Vec::new();
        if let Err(reason) = self.carry_out(command, &mut events) {
            return refuse(reason);
        }
        self.factions[usize::from(command.faction.0)].next_seq += 1;
        if self.everyone_has_ended() {
            self.play_on(&mut events);
        }
        Ok(CampaignOutput {
            events,
            waiting: self.waiting(),
        })
    }

    /// `EndTurn` for every faction still to order, and the turn played on:
    /// what `il_cli campaign run` and the tests call. While a battle waits
    /// it does nothing.
    pub fn end_turn(&mut self) -> CampaignOutput {
        let mut events = Vec::new();
        if self.pending.is_none() && self.phase == TurnPhase::PlayerPhase {
            for faction in &mut self.factions {
                if faction.human && !faction.destroyed && !faction.ended {
                    faction.ended = true;
                    faction.next_seq += 1;
                }
            }
            self.play_on(&mut events);
        }
        CampaignOutput {
            events,
            waiting: self.waiting(),
        }
    }

    /// The battle that waits, answered by the formula whoever leads it:
    /// what `il_cli campaign run` does where a recording says no more of a
    /// turn. With no battle waiting it does nothing.
    pub fn resolve_waiting(&mut self) -> CampaignOutput {
        let mut events = Vec::new();
        if let Some(pending) = self.pending.take() {
            let result = self.formula_result(&pending);
            let mode = Some(AutoResolveMode::Statistical);
            self.settle(&pending, &result, mode, &mut events);
            self.resolve_on(Some(pending.attacker), &mut events);
        }
        CampaignOutput {
            events,
            waiting: self.waiting(),
        }
    }

    fn everyone_has_ended(&self) -> bool {
        self.factions
            .iter()
            .all(|f| !f.human || f.destroyed || f.ended)
    }

    /// The command's own checks and its effect. Ownership is checked for
    /// every command; the rule itself only where it is built.
    pub(crate) fn carry_out(
        &mut self,
        command: &CampaignCommand,
        events: &mut Events,
    ) -> Result<(), RejectReason> {
        let me = command.faction;
        let own_army = |world: &CampaignWorld, id| match world.armies.get(id) {
            None => Err(RejectReason::UnknownArmy),
            Some(army) if army.faction != me => Err(RejectReason::NotYourArmy),
            Some(_) => Ok(()),
        };
        let own_province = |world: &CampaignWorld, id: il_core::ProvinceId| match world
            .provinces
            .get(usize::from(id.0))
        {
            None => Err(RejectReason::UnknownProvince),
            Some(province) if province.owner != me => Err(RejectReason::NotYourProvince),
            Some(_) => Ok(()),
        };
        match &command.kind {
            CampaignCommandKind::EndTurn => {
                self.factions[usize::from(me.0)].ended = true;
                Ok(())
            }
            CampaignCommandKind::SetTax { province, level } => {
                own_province(self, *province)?;
                if *level > 2 {
                    return Err(RejectReason::BadTaxLevel);
                }
                self.provinces[usize::from(province.0)].tax_level = *level;
                Ok(())
            }
            // The path is kept; the army walks it in Resolution
            // (SIM-CAMP-011). An empty path halts.
            CampaignCommandKind::MoveArmy { army, path } => {
                own_army(self, army)?;
                self.check_path(&self.armies[army], path)?;
                self.armies
                    .get_mut(army)
                    .expect("checked above")
                    .path
                    .clone_from(path);
                Ok(())
            }
            // `from` joins `into` and is gone. The general of the higher
            // rank leads, `into`'s on a tie (decision of 2026-12-15).
            CampaignCommandKind::MergeArmies { into, from } => {
                own_army(self, into)?;
                own_army(self, from)?;
                let (kept, gone) = (&self.armies[into], &self.armies[from]);
                if into == from || kept.province != gone.province {
                    return Err(RejectReason::NotSameProvince);
                }
                let most = usize::from(self.rules().max_regiments_per_army);
                if kept.regiments.len() + gone.regiments.len() > most {
                    return Err(RejectReason::TooManyRegiments);
                }
                let gone = self.armies.remove(from).expect("checked above");
                let kept = self.armies.get_mut(into).expect("checked above");
                let leader = if gone.general.rank > kept.general.rank {
                    kept.general = gone.general;
                    *from
                } else {
                    *into
                };
                kept.regiments.extend(gone.regiments);
                if gone.movement_left < kept.movement_left {
                    kept.movement_left = gone.movement_left;
                }
                kept.path.clear();
                events.push(CampaignEvent::ArmiesMerged {
                    into: *into,
                    merged: *from,
                    leader,
                });
                Ok(())
            }
            // The named regiments leave as a new army under a rank-0
            // captain, where the army stands and with the movement it has.
            CampaignCommandKind::SplitArmy { army, regiments } => {
                own_army(self, army)?;
                let has = &self.armies[army].regiments;
                if regiments.iter().any(|r| !has.iter().any(|x| x.id == *r)) {
                    return Err(RejectReason::UnknownRegiment);
                }
                let mut named = regiments.clone();
                named.sort_unstable();
                named.dedup();
                if named.is_empty() || named.len() >= has.len() {
                    return Err(RejectReason::LastRegiment);
                }
                let captain = self.captain_unit(me);
                let id = ArmyId(self.next_army);
                self.next_army += 1;
                let source = self.armies.get_mut(army).expect("checked above");
                let (taken, kept): (Vec<_>, Vec<_>) = core::mem::take(&mut source.regiments)
                    .into_iter()
                    .partition(|r| named.binary_search(&r.id).is_ok());
                source.regiments = kept;
                let split = Army {
                    id,
                    faction: me,
                    province: source.province,
                    general: General {
                        unit: captain.unwrap_or(source.general.unit),
                        rank: 0,
                        wins: 0,
                        name_key: None,
                    },
                    regiments: taken,
                    movement_left: source.movement_left,
                    path: Vec::new(),
                    came_from: source.came_from,
                };
                self.armies.insert(id, split);
                events.push(CampaignEvent::ArmySplit {
                    army: *army,
                    new_army: id,
                });
                Ok(())
            }
            // An army whose last regiment is disbanded is gone.
            CampaignCommandKind::DisbandRegiment { army, regiment } => {
                own_army(self, army)?;
                let source = self.armies.get_mut(army).expect("checked above");
                let Some(at) = source.regiments.iter().position(|x| x.id == *regiment) else {
                    return Err(RejectReason::UnknownRegiment);
                };
                source.regiments.remove(at);
                let empty = source.regiments.is_empty();
                events.push(CampaignEvent::RegimentDisbanded {
                    faction: me,
                    army: *army,
                    regiment: *regiment,
                });
                if empty {
                    self.armies.remove(army);
                    events.push(CampaignEvent::ArmyDestroyed { army: *army });
                }
                Ok(())
            }
            CampaignCommandKind::Build { province, building } => {
                own_province(self, *province)?;
                self.build(*province, *building)
            }
            CampaignCommandKind::Recruit { province, unit } => {
                own_province(self, *province)?;
                self.recruit(*province, *unit)
            }
            CampaignCommandKind::CancelBuild { province } => {
                own_province(self, *province)?;
                self.cancel_build(*province)
            }
            CampaignCommandKind::CancelRecruit { province, index } => {
                own_province(self, *province)?;
                self.cancel_recruit(*province, *index)
            }
            CampaignCommandKind::Research { tech } => self.set_research(me, *tech),
            CampaignCommandKind::WithdrawDiplomacy { target } => {
                self.withdraw_diplomacy(me, *target)
            }
            // Checked now, kept for Resolution (SIM-CAMP-030).
            CampaignCommandKind::Diplomacy {
                target,
                action,
                gold,
            } => self.order_diplomacy(DiplomacyOrder {
                faction: me,
                seq: command.seq,
                target: *target,
                action: *action,
                gold: *gold,
            }),
            CampaignCommandKind::AutoResolve { .. }
            | CampaignCommandKind::ApplyBattleResult { .. } => Err(RejectReason::NoBattlePending),
        }
    }

    /// From the end of the `PlayerPhase` to the next one.
    fn play_on(&mut self, events: &mut Events) {
        self.phase = TurnPhase::AiPhase;
        ai_phase(self, events);
        self.phase = TurnPhase::Resolution;
        apply_diplomacy(self, events);
        self.resolve_on(None, events);
    }

    /// Resolution from the army after `after` on (from the first with
    /// `None`), then the rest of the turn. A move that meets an enemy
    /// stops it here with the battle pending; the battle's answer calls
    /// this again with the attacker (SIM-CAMP-001).
    pub(crate) fn resolve_on(&mut self, after: Option<ArmyId>, events: &mut Events) {
        if move_armies(self, after, events) {
            return;
        }
        // Points left at TurnEnd are lost (SIM-CAMP-011).
        for army in self.armies.values_mut() {
            army.movement_left = S::ZERO;
        }
        self.phase = TurnPhase::TurnEnd;
        for (_, step) in TURN_END {
            step(self, events);
        }
        let ended = self.turn;
        self.turn = self.turn.next();
        self.battles_this_turn = 0;
        events.push(CampaignEvent::TurnEnded {
            turn: ended,
            hash: self.hash(),
        });
        turn_start(self, events);
        events.push(CampaignEvent::TurnStarted { turn: self.turn });
    }

    /// One army's move in Resolution: its path edge by edge while its
    /// points last (SIM-CAMP-011). True when it met an enemy and a battle
    /// now waits (SIM-CAMP-012).
    fn move_army(&mut self, id: ArmyId, events: &mut Events) -> bool {
        let Some(army) = self.armies.get(&id) else {
            return false;
        };
        let faction = army.faction;
        // A rebel army standing in a province the rebels do not own
        // attacks it at its turn, as if it had just entered.
        if army.path.is_empty() {
            if self.factions[usize::from(faction.0)].rebels
                && let Some(meeting) = self.meeting(army)
            {
                return self.meet(id, meeting, events);
            }
            return false;
        }
        // An edge is crossed when the points cover it, or when none were
        // spent this turn: an edge dearer than a whole turn is crossed
        // alone.
        let mut fresh = true;
        loop {
            let army = &self.armies[&id];
            let Some(&next) = army.path.first() else {
                break;
            };
            let from = army.province;
            // A path that a treaty has closed since it was ordered ends
            // before the closed province.
            let cost = match self.edge(from, next) {
                Some(edge) if self.may_enter(faction, next) => self.edge_cost(edge),
                _ => {
                    self.armies.get_mut(&id).expect("read above").path.clear();
                    break;
                }
            };
            if !(army.movement_left >= cost || fresh) {
                break;
            }
            let army = self.armies.get_mut(&id).expect("read above");
            army.movement_left = if army.movement_left > cost {
                army.movement_left - cost
            } else {
                S::ZERO
            };
            army.came_from = Some(from);
            army.province = next;
            army.path.remove(0);
            fresh = false;
            events.push(CampaignEvent::ArmyMoved {
                army: id,
                came_from: from,
                province: next,
            });
            if let Some(meeting) = self.meeting(&self.armies[&id]) {
                return self.meet(id, meeting, events);
            }
        }
        false
    }

    /// The army's move is over where it met the enemy. With a defender a
    /// battle is requested and the turn waits (true); a hostile province
    /// that nothing defends is taken at once.
    fn meet(&mut self, id: ArmyId, meeting: Meeting, events: &mut Events) -> bool {
        let army = self.armies.get_mut(&id).expect("the army that moved");
        army.path.clear();
        army.movement_left = S::ZERO;
        let (province, faction) = (army.province, army.faction);
        if meeting.undefended() {
            self.capture(province, faction, events);
            return false;
        }
        let battle = PendingBattle {
            id: BattleId::new(self.turn.0, self.battles_this_turn),
            attacker: id,
            province,
            defender: meeting.defender,
            defender_army: meeting.defender_army,
            garrison: meeting.garrison,
            attackers: meeting.attackers,
            defenders: meeting.defenders,
        };
        self.battles_this_turn += 1;
        // A battle no person leads is resolved by the formula on the spot
        // and the turn goes on (SIM-CAMP-045, decision of 2026-12-15).
        if self.battle_players(&battle) == [false, false] {
            let result = self.formula_result(&battle);
            self.settle(&battle, &result, Some(AutoResolveMode::Statistical), events);
            return false;
        }
        events.push(CampaignEvent::BattleRequested {
            id: battle.id,
            province,
            attacker: faction,
            defender: battle.defender,
            setup: Box::new(self.battle_setup(&battle)),
        });
        self.pending = Some(battle);
        true
    }

    /// The statistical resolver's result of a battle of this turn.
    fn formula_result(&self, battle: &PendingBattle) -> il_sim_battle::BattleResult {
        crate::autoresolve::statistical(
            &self.battle_setup(battle),
            self.regs(),
            self.seed,
            battle.id.turn(),
            battle.id.index(),
        )
        .expect("a campaign has its rules and a battle two sides")
    }

    /// SIM-CAMP-012: the province changes owner. What was being built and
    /// recruited there is dropped without refund, its tax level is the
    /// default again, its count of unruly turns starts anew and the turn
    /// is noted. Its buildings stand and work for the new owner (decision
    /// of 2026-12-16).
    pub(crate) fn capture(&mut self, province: ProvinceId, by: FactionId, events: &mut Events) {
        let tax = self.rules().tax_default_level;
        let turn = self.turn;
        let state = &mut self.provinces[usize::from(province.0)];
        let from = state.owner;
        state.owner = by;
        state.construction = None;
        state.recruiting.clear();
        state.tax_level = tax;
        state.unrest_turns = 0;
        state.captured_turn = Some(turn);
        // What a war has cost and brought, for the factions' decisions.
        if self.relations.state(by, from) == crate::world::Relation::War {
            let at = self.relations.at(by, from);
            let taken = &mut self.relations.war_taken[at];
            *taken = taken.saturating_add(1);
        }
        events.push(CampaignEvent::ProvinceCaptured { province, by, from });
    }
}

/// `TurnStart`: every army gets its movement points (SIM-CAMP-011), every
/// faction may order again, and the world rests in the `PlayerPhase`.
pub(crate) fn turn_start(world: &mut CampaignWorld, _events: &mut Events) {
    world.phase = TurnPhase::TurnStart;
    for faction in &mut world.factions {
        faction.ended = false;
    }
    let points: Vec<(ArmyId, S)> = world
        .armies
        .values()
        .map(|army| (army.id, world.movement_points(army)))
        .collect();
    for (id, points) in points {
        world
            .armies
            .get_mut(&id)
            .expect("listed above")
            .movement_left = points;
    }
    world.phase = TurnPhase::PlayerPhase;
}

/// T5-026: each engine faction, in ascending id, decides from its own
/// view and gives the commands a person would (SIM-CAMP-050).
fn ai_phase(world: &mut CampaignWorld, events: &mut Events) {
    crate::ai::ai_phase(world, events);
}

/// The diplomacy orders kept during the phases, in `(faction, seq)`
/// order (SIM-CAMP-030).
fn apply_diplomacy(world: &mut CampaignWorld, events: &mut Events) {
    world.apply_diplomacy(events);
}

/// Every army with an id above `after`, ascending, each finishing its
/// move before the next begins (SIM-CAMP-011, 012). True when a move met
/// an enemy and the turn waits for that battle.
fn move_armies(world: &mut CampaignWorld, after: Option<ArmyId>, events: &mut Events) -> bool {
    let ids: Vec<ArmyId> = world
        .armies
        .keys()
        .copied()
        .filter(|id| after.is_none_or(|a| *id > a))
        .collect();
    ids.into_iter().any(|id| world.move_army(id, events))
}

/// Income and expenses (SIM-CAMP-020, 021): every faction's treasury
/// changes by its budget, in ascending id. The rebels have no economy.
fn economy(world: &mut CampaignWorld, _events: &mut Events) {
    for i in 0..world.factions.len() {
        let net = world.budget(FactionId(i as u8)).net();
        world.factions[i].treasury += net;
    }
}

/// SIM-CAMP-024: every province's people grow or shrink by its rate.
fn population(world: &mut CampaignWorld, _events: &mut Events) {
    for i in 0..world.provinces.len() {
        let change = world.growth(ProvinceId(i as u16));
        let people = &mut world.provinces[i].population;
        *people = u32::try_from(i64::from(*people) + change).unwrap_or(0);
    }
}

/// Public order and rebellions (SIM-CAMP-023): each province's order is
/// set anew, and one that has been below zero at `rebel_turns` TurnEnds in
/// a row raises a rebel army and counts again. Provinces the rebels own
/// are not counted.
fn public_order(world: &mut CampaignWorld, events: &mut Events) {
    let rebel_turns = world.rules().rebel_turns.max(1);
    for i in 0..world.provinces.len() {
        let id = ProvinceId(i as u16);
        if world.factions[usize::from(world.provinces[i].owner.0)].rebels {
            world.provinces[i].public_order = 0;
            world.provinces[i].unrest_turns = 0;
            continue;
        }
        let order = world.order_terms(id).total;
        let state = &mut world.provinces[i];
        state.public_order = order as i16;
        if order >= 0 {
            state.unrest_turns = 0;
            continue;
        }
        state.unrest_turns = state.unrest_turns.saturating_add(1);
        if u16::from(state.unrest_turns) >= rebel_turns {
            state.unrest_turns = 0;
            world.rebellion(id, events);
        }
    }
}

/// SIM-CAMP-022: a building whose last TurnEnd this is stands, in the
/// place of the level below it.
fn construction(world: &mut CampaignWorld, events: &mut Events) {
    for i in 0..world.provinces.len() {
        let Some((building, turns)) = world.provinces[i].construction else {
            continue;
        };
        if turns > 1 {
            world.provinces[i].construction = Some((building, turns - 1));
            continue;
        }
        let chain = &world.regs.buildings.get(building).chain;
        let below = world.provinces[i]
            .buildings
            .iter()
            .position(|&b| world.regs.buildings.get(b).chain == *chain);
        let state = &mut world.provinces[i];
        state.construction = None;
        match below {
            Some(at) => state.buildings[at] = building,
            None => state.buildings.push(building),
        }
        events.push(CampaignEvent::BuildingCompleted {
            province: ProvinceId(i as u16),
            building: world.regs.buildings.id_of(building).clone(),
        });
    }
}

/// SIM-CAMP-040: each faction's research gains its points, in ascending
/// id, and a technology that has its cost is known. Points beyond the
/// cost are lost, and a faction researching nothing gathers none.
fn research(world: &mut CampaignWorld, events: &mut Events) {
    for i in 0..world.factions.len() {
        let Some((tech, points)) = world.factions[i].research else {
            continue;
        };
        let points = points.saturating_add(world.research_points(FactionId(i as u8)));
        if points < world.regs.technologies.get(tech).cost_turns {
            world.factions[i].research = Some((tech, points));
            continue;
        }
        world.factions[i].research = None;
        world.factions[i].known.insert(tech);
        events.push(CampaignEvent::TechResearched {
            faction: FactionId(i as u8),
            tech: world.regs.technologies.id_of(tech).clone(),
        });
    }
}

/// SIM-CAMP-041.
fn recruitment(world: &mut CampaignWorld, events: &mut Events) {
    world.recruitment_step(events);
}

/// SIM-CAMP-043.
fn replenish(world: &mut CampaignWorld, _events: &mut Events) {
    world.replenish_step();
}

/// Winter attrition (SIM-CAMP-003).
fn winter(world: &mut CampaignWorld, events: &mut Events) {
    world.winter_step(events);
}

/// SIM-CAMP-031, and the offers nobody answered (SIM-CAMP-030).
fn attitudes(world: &mut CampaignWorld, events: &mut Events) {
    world.lapse_offers(events);
    world.attitudes_step();
}

/// SIM-CAMP-005. A faction other than the rebels that owns no province and
/// has no army is destroyed: its treaties end. Then a faction wins, once,
/// when it owns at least `ceil(victory_province_share × provinces)`
/// provinces and more than any other, or is the only one left that is
/// neither destroyed nor the rebels.
fn destruction_and_victory(world: &mut CampaignWorld, events: &mut Events) {
    let n = world.factions.len();
    let mut owned = vec![0usize; n];
    for province in &world.provinces {
        owned[usize::from(province.owner.0)] += 1;
    }
    let mut has_army = vec![false; n];
    for army in world.armies.values() {
        has_army[usize::from(army.faction.0)] = true;
    }
    for i in 0..n {
        let faction = &world.factions[i];
        if faction.rebels || faction.destroyed || owned[i] > 0 || has_army[i] {
            continue;
        }
        let id = FactionId(i as u8);
        world.factions[i].destroyed = true;
        world.factions[i].research = None;
        for other in 0..n {
            let other = FactionId(other as u8);
            if matches!(
                world.relations.state(id, other),
                Relation::Trade | Relation::Alliance
            ) {
                world.relations.set_state(id, other, Relation::Peace);
            }
        }
        world
            .relations
            .offers
            .retain(|o| o.from != id && o.to != id);
        world
            .diplomacy_queue
            .retain(|o| o.faction != id && o.target != id);
        events.push(CampaignEvent::FactionDestroyed { faction: id });
    }
    if world.winner.is_some() {
        return;
    }
    let share = world.rules().victory_province_share * S::from_i32(world.provinces.len() as i32);
    let floor = share.floor_i32();
    let needed = if S::from_i32(floor) < share {
        floor + 1
    } else {
        floor
    }
    .max(1) as usize;
    let contenders: Vec<usize> = (0..n)
        .filter(|&i| !world.factions[i].rebels && !world.factions[i].destroyed)
        .collect();
    let winner = if let [only] = contenders[..] {
        Some(only)
    } else {
        contenders.iter().copied().find(|&i| {
            owned[i] >= needed
                && contenders
                    .iter()
                    .all(|&other| other == i || owned[other] < owned[i])
        })
    };
    if let Some(i) = winner {
        let id = FactionId(i as u8);
        world.winner = Some(id);
        events.push(CampaignEvent::CampaignWon { faction: id });
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use il_core::ProvinceId;
    use il_data::ContentId;

    use super::*;
    use crate::world::CampaignStart;

    fn flagship(humans: &[&str]) -> CampaignWorld {
        let game = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
        let regs = Arc::new(il_data::load_roots(&[game]).expect("the flagship loads"));
        let id = |text: &str| ContentId::new(text).unwrap();
        let mut world = CampaignWorld::new(
            &CampaignStart {
                map: id("rome:mediterranean"),
                seed: 1,
                humans: humans.iter().map(|h| id(h)).collect(),
            },
            regs,
        )
        .expect("the flagship's campaign starts");
        // The engine's factions give no orders here: one rule at a time.
        world.set_engine_idle(true);
        world
    }

    #[test]
    fn the_steps_of_a_turn_are_in_the_rules_order() {
        assert_eq!(
            step_names(),
            [
                "ai_phase",
                "apply_diplomacy",
                "move_armies",
                "economy",
                "population",
                "public_order",
                "construction",
                "research",
                "recruitment",
                "replenish",
                "winter",
                "attitudes",
                "destruction_and_victory",
            ]
        );
    }

    #[test]
    fn a_faction_with_nothing_is_destroyed_and_a_share_of_the_map_wins() {
        let mut w = flagship(&["greece:greece"]);
        let (rome, greece, persia, rebels) =
            (FactionId(0), FactionId(1), FactionId(2), FactionId(3));
        w.relations.set_state(greece, persia, Relation::Alliance);

        // Nine provinces of twenty are not half.
        let mut given = 0;
        for province in &mut w.provinces {
            if province.owner == rebels && given < 6 {
                province.owner = rome;
                given += 1;
            }
        }
        assert_eq!(w.provinces_of(rome), 9);
        let out = w.end_turn();
        assert_eq!(w.winner(), None);
        assert_eq!(out.events.len(), 2, "{:?}", out.events);

        // Greece loses its provinces and keeps its army: it lives.
        for province in &mut w.provinces {
            if province.owner == greece {
                province.owner = rebels;
            }
        }
        w.end_turn();
        assert!(!w.factions[1].destroyed);
        assert_eq!(w.waiting(), crate::Waiting::Orders(vec![greece]));

        // Without its army it is destroyed: its treaties end, it is waited
        // for no more and gives no command.
        w.armies.retain(|_, army| army.faction != greece);
        let out = w.end_turn();
        assert!(
            out.events
                .contains(&CampaignEvent::FactionDestroyed { faction: greece })
        );
        assert!(w.factions[1].destroyed);
        assert_eq!(w.relations.state(greece, persia), Relation::Peace);
        assert_eq!(w.waiting(), crate::Waiting::Nothing);
        let command = w.command(greece, CampaignCommandKind::EndTurn);
        assert_eq!(
            w.apply(&command).unwrap_err().reason,
            RejectReason::FactionDestroyed
        );
        assert_eq!(w.winner(), None, "two powers are left and neither has half");

        // The tenth province is half the map, and more than any other has.
        let free = w.provinces.iter().position(|p| p.owner == rebels).unwrap();
        w.provinces[free].owner = rome;
        let out = w.end_turn();
        assert!(
            out.events
                .contains(&CampaignEvent::CampaignWon { faction: rome })
        );
        assert_eq!(w.winner(), Some(rome));
        // Once: the campaign goes on and says it no more.
        let out = w.end_turn();
        assert_eq!(out.events.len(), 2);
        assert_eq!(w.winner(), Some(rome));
    }

    #[test]
    fn the_last_power_standing_wins_and_the_rebels_never_do() {
        let mut w = flagship(&[]);
        let rebels = FactionId(3);
        // The rebels take all but one province: no power has half, and the
        // rebels do not win.
        for (i, province) in w.provinces.iter_mut().enumerate() {
            if i > 0 {
                province.owner = rebels;
            }
        }
        let first = w.provinces[0].owner;
        assert_eq!(w.provinces[0].id, ProvinceId(0));
        w.end_turn();
        assert_eq!(w.winner(), None, "the others still have their armies");
        w.armies.retain(|_, army| army.faction == first);
        let out = w.end_turn();
        assert_eq!(
            out.events
                .iter()
                .filter(|e| matches!(e, CampaignEvent::FactionDestroyed { .. }))
                .count(),
            2
        );
        assert_eq!(w.winner(), Some(first));
    }
}
