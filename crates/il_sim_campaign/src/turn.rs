//! A turn: taking commands and playing the turn on (SIM-CAMP-001).
//!
//! `apply` checks a command for its faction and the phase and carries it
//! out at once. When the last played faction has ended its turn the world
//! runs on by itself through the `AiPhase`, `Resolution` and `TurnEnd` and
//! rests again in the next turn's `PlayerPhase`.
//!
//! As built by T5-020 the steps below are named and ordered and do
//! nothing, each until the task its comment names; the one that works is
//! the last, destruction and victory.

use il_core::{FactionId, S, Scalar};

use crate::command::{CampaignCommand, CampaignCommandKind, RejectReason, Rejection};
use crate::event::{CampaignEvent, CampaignOutput};
use crate::phase::TurnPhase;
use crate::world::{CampaignWorld, Relation};

type Events = Vec<CampaignEvent>;
type Step = fn(&mut CampaignWorld, &mut Events);

/// `Resolution`, in order. `move_armies` is where a battle will stop the
/// turn (T5-021).
const RESOLUTION: [(&str, Step); 2] = [
    ("apply_diplomacy", apply_diplomacy),
    ("move_armies", move_armies),
];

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
        .chain(RESOLUTION.iter().map(|(name, _)| *name))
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
            return match &self.pending {
                Some(pending) if pending.id == *battle => refuse(RejectReason::NotBuilt), // T5-025
                _ => refuse(RejectReason::NoBattlePending),
            };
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

    fn everyone_has_ended(&self) -> bool {
        self.factions
            .iter()
            .all(|f| !f.human || f.destroyed || f.ended)
    }

    /// The command's own checks and its effect. Ownership is checked for
    /// every command; the rule itself only where it is built.
    fn carry_out(
        &mut self,
        command: &CampaignCommand,
        _events: &mut Events,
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
            // T5-021: movement and the armies' own commands.
            CampaignCommandKind::MoveArmy { army, path } => {
                own_army(self, army)?;
                if path
                    .iter()
                    .any(|p| usize::from(p.0) >= self.provinces.len())
                {
                    return Err(RejectReason::UnknownProvince);
                }
                Err(RejectReason::NotBuilt)
            }
            CampaignCommandKind::MergeArmies { into, from } => {
                own_army(self, into)?;
                own_army(self, from)?;
                Err(RejectReason::NotBuilt)
            }
            CampaignCommandKind::SplitArmy { army, regiments } => {
                own_army(self, army)?;
                let has = &self.armies[army].regiments;
                if regiments.iter().any(|r| !has.iter().any(|x| x.id == *r)) {
                    return Err(RejectReason::UnknownRegiment);
                }
                Err(RejectReason::NotBuilt)
            }
            CampaignCommandKind::DisbandRegiment { army, regiment } => {
                own_army(self, army)?;
                if !self.armies[army]
                    .regiments
                    .iter()
                    .any(|x| x.id == *regiment)
                {
                    return Err(RejectReason::UnknownRegiment);
                }
                Err(RejectReason::NotBuilt)
            }
            // T5-022: the economy's commands.
            CampaignCommandKind::Recruit { province, .. }
            | CampaignCommandKind::Build { province, .. } => {
                own_province(self, *province)?;
                Err(RejectReason::NotBuilt)
            }
            // T5-023.
            CampaignCommandKind::Research { .. } => Err(RejectReason::NotBuilt),
            // T5-024: kept for Resolution once it is built.
            CampaignCommandKind::Diplomacy { target, .. } => {
                match self.factions.get(usize::from(target.0)) {
                    Some(other) if other.id != me && !other.rebels => Err(RejectReason::NotBuilt),
                    _ => Err(RejectReason::BadTarget),
                }
            }
            CampaignCommandKind::AutoResolve { .. }
            | CampaignCommandKind::ApplyBattleResult { .. } => Err(RejectReason::NoBattlePending),
        }
    }

    /// From the end of the `PlayerPhase` to the next one.
    fn play_on(&mut self, events: &mut Events) {
        self.phase = TurnPhase::AiPhase;
        ai_phase(self, events);
        self.phase = TurnPhase::Resolution;
        for (_, step) in RESOLUTION {
            step(self, events);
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
}

/// `TurnStart`: every faction may order again, and the world rests in the
/// `PlayerPhase`. Movement points are given here from T5-021
/// (SIM-CAMP-011).
pub(crate) fn turn_start(world: &mut CampaignWorld, _events: &mut Events) {
    world.phase = TurnPhase::TurnStart;
    for faction in &mut world.factions {
        faction.ended = false;
    }
    for army in world.armies.values_mut() {
        army.movement_left = S::ZERO;
    }
    world.phase = TurnPhase::PlayerPhase;
}

/// T5-026: each engine faction, in ascending id, decides from its own
/// view and gives the commands a person would (SIM-CAMP-050).
fn ai_phase(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-024: the diplomacy actions kept during the phases, in
/// `(faction, seq)` order (SIM-CAMP-030).
fn apply_diplomacy(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-021: every army with a path, in ascending id, each finishing its
/// move before the next begins (SIM-CAMP-011, 012).
fn move_armies(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-022: income and expenses (SIM-CAMP-020, 021).
fn economy(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-022 (SIM-CAMP-024).
fn population(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-022: public order and rebellions (SIM-CAMP-023).
fn public_order(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-022 (SIM-CAMP-022).
fn construction(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-023 (SIM-CAMP-040).
fn research(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-023 (SIM-CAMP-041).
fn recruitment(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-023 (SIM-CAMP-043).
fn replenish(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-023: winter attrition (SIM-CAMP-003).
fn winter(_world: &mut CampaignWorld, _events: &mut Events) {}

/// T5-024 (SIM-CAMP-031).
fn attitudes(_world: &mut CampaignWorld, _events: &mut Events) {}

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
        CampaignWorld::new(
            &CampaignStart {
                map: id("rome:mediterranean"),
                seed: 1,
                humans: humans.iter().map(|h| id(h)).collect(),
            },
            regs,
        )
        .expect("the flagship's campaign starts")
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
