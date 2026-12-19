//! Diplomacy (SIM-CAMP-030, 031): what one faction may ask of another, the
//! orders kept for Resolution, treaties made and broken, and what each
//! faction thinks of each other.

use il_core::{ArmyId, FactionId, ProvinceId, S, Scalar};
use il_data::DiplomacyRules;
use serde::{Deserialize, Serialize};

use crate::command::{DiplomacyAction, RejectReason};
use crate::economy::{PARTS, parts};
use crate::event::{CampaignEvent, TreatyKind};
use crate::world::{CampaignWorld, DiplomacyOrder, Offer, Relation};

type Events = Vec<CampaignEvent>;

/// A proposal one faction could make to another now, and what it would
/// take (decision of 2026-12-16).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferNeed {
    pub action: DiplomacyAction,
    /// Whether it would be accepted with no gold; unknown of a faction a
    /// person plays.
    pub accepted_now: Option<bool>,
    /// The least gold that has it accepted: above zero to be paid, below
    /// to be asked for. None where no gold tips it, or a person answers.
    pub gold_needed: Option<i64>,
}

/// What the next TurnEnd adds to one faction's attitude toward another as
/// things stand (SIM-CAMP-031): each term is the weight it adds, zero
/// where it does not hold (decision of 2026-12-18).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttitudeTerms {
    /// The faction's own character: its loyalty less its aggression.
    pub personality: S,
    /// Their lands touch.
    pub border: S,
    /// Both are at war with a third.
    pub common_enemy: S,
    /// The relation's own weight: weariness of a war, a trade, an
    /// alliance; nothing at peace.
    pub relation: S,
    /// They were at war within `grudge_turns` and are no longer.
    pub grudge: S,
    /// The other is more than `fear_ratio` times as strong.
    pub fear: S,
    /// The pull toward zero, taken after the others and never across it.
    pub drift: S,
    /// What the TurnEnd adds in all: the terms' sum, the attitude held
    /// within −100 and 100.
    pub change: S,
}

/// What the terms of every pair are read from (`attitude_ground`).
pub(crate) struct AttitudeGround {
    powers: Vec<FactionId>,
    /// `faction_strength` of each faction, by its number.
    strength: Vec<S>,
    /// `border[a * n + b]`: a province of `a` has a neighbour of `b`.
    border: Vec<bool>,
    n: usize,
}

/// The proposal that leads on from a relation, and the treaty it makes.
fn proposal(action: DiplomacyAction) -> Option<(Relation, Relation, TreatyKind)> {
    match action {
        DiplomacyAction::ProposePeace => Some((Relation::War, Relation::Peace, TreatyKind::Peace)),
        DiplomacyAction::ProposeTrade => {
            Some((Relation::Peace, Relation::Trade, TreatyKind::Trade))
        }
        DiplomacyAction::ProposeAlliance => {
            Some((Relation::Trade, Relation::Alliance, TreatyKind::Alliance))
        }
        _ => None,
    }
}

impl CampaignWorld {
    pub(crate) fn diplomacy_rules(&self) -> &DiplomacyRules {
        self.regs
            .rules
            .diplomacy
            .as_ref()
            .expect("a campaign world is only built with its rules")
    }

    /// A faction that takes part in diplomacy: not the rebels, not
    /// destroyed.
    fn power(&self, faction: FactionId) -> bool {
        self.factions
            .get(usize::from(faction.0))
            .is_some_and(|f| !f.rebels && !f.destroyed)
    }

    fn powers(&self) -> Vec<FactionId> {
        self.factions
            .iter()
            .map(|f| f.id)
            .filter(|&f| self.power(f))
            .collect()
    }

    fn open_offer(&self, from: FactionId, to: FactionId) -> Option<&Offer> {
        self.relations
            .offers
            .iter()
            .find(|o| o.from == from && o.to == to)
    }

    /// What a `Diplomacy` of `me` would be refused for as things stand,
    /// the questions in this order: whom it names, gold where none
    /// belongs, the relation (or the offer it answers), the gold itself.
    pub fn diplomacy_check(
        &self,
        me: FactionId,
        target: FactionId,
        action: DiplomacyAction,
        gold: i64,
    ) -> Result<(), RejectReason> {
        if target == me || !self.power(target) {
            return Err(RejectReason::BadTarget);
        }
        let treasury = self.factions[usize::from(me.0)].treasury;
        let state = self.relations.state(me, target);
        if let Some((from, _, _)) = proposal(action) {
            if state != from {
                return Err(RejectReason::BadDiplomacy);
            }
            if gold > 0 && treasury < gold {
                return Err(RejectReason::CannotAfford);
            }
            return Ok(());
        }
        if gold != 0 {
            return Err(RejectReason::BadGold);
        }
        match action {
            DiplomacyAction::DeclareWar if matches!(state, Relation::Peace | Relation::Trade) => {
                Ok(())
            }
            DiplomacyAction::Break if matches!(state, Relation::Trade | Relation::Alliance) => {
                Ok(())
            }
            DiplomacyAction::DeclareWar | DiplomacyAction::Break => Err(RejectReason::BadDiplomacy),
            DiplomacyAction::Decline => self
                .open_offer(target, me)
                .map(|_| ())
                .ok_or(RejectReason::NoOffer),
            // An offer that asks for gold is accepted by one who has it.
            _ => match self.open_offer(target, me) {
                None => Err(RejectReason::NoOffer),
                Some(offer) if offer.gold < 0 && treasury < -offer.gold => {
                    Err(RejectReason::CannotAfford)
                }
                Some(_) => Ok(()),
            },
        }
    }

    /// `Diplomacy`: checked now and kept for Resolution (SIM-CAMP-001).
    pub(crate) fn order_diplomacy(&mut self, order: DiplomacyOrder) -> Result<(), RejectReason> {
        self.diplomacy_check(order.faction, order.target, order.action, order.gold)?;
        self.diplomacy_queue.push(order);
        Ok(())
    }

    /// Resolution's first step: the orders kept, in `(faction, seq)`
    /// order, each checked again against what the ones before it left.
    pub(crate) fn apply_diplomacy(&mut self, events: &mut Events) {
        let mut queue = std::mem::take(&mut self.diplomacy_queue);
        queue.sort_by_key(|o| (o.faction.0, o.seq));
        for order in queue {
            let (me, target) = (order.faction, order.target);
            if self
                .diplomacy_check(me, target, order.action, order.gold)
                .is_err()
            {
                events.push(CampaignEvent::DiplomacyLapsed {
                    from: me,
                    to: target,
                    action: order.action,
                });
                continue;
            }
            match order.action {
                DiplomacyAction::DeclareWar => self.declare_war(me, target, events),
                DiplomacyAction::Break => self.break_treaty(me, target, events),
                DiplomacyAction::Accept => self.answer(me, target, true, events),
                DiplomacyAction::Decline => self.answer(me, target, false, events),
                _ => self.propose(&order, events),
            }
        }
    }

    /// The relation of two, and no offer between them outlives it.
    fn set_relation(&mut self, a: FactionId, b: FactionId, state: Relation) {
        self.relations.set_state(a, b, state);
        self.relations
            .offers
            .retain(|o| !((o.from == a && o.to == b) || (o.from == b && o.to == a)));
    }

    /// A broken treaty: every power thinks `broken_treaty` less of the
    /// one who broke it, at once.
    fn broken(
        &mut self,
        breaker: FactionId,
        other: FactionId,
        kind: TreatyKind,
        events: &mut Events,
    ) {
        let cost = S::from_i32(i32::from(self.diplomacy_rules().broken_treaty));
        let least = S::from_i32(-100);
        for f in self.powers() {
            if f != breaker {
                let at = self.relations.at(f, breaker);
                self.relations.attitude[at] = (self.relations.attitude[at] - cost).max(least);
            }
        }
        events.push(CampaignEvent::TreatyBroken {
            a: breaker,
            b: other,
            kind,
        });
    }

    /// `DeclareWar`: from trade it breaks the treaty, and so does a war
    /// within `grudge_turns` of the peace the two made. The target's
    /// allies go to war with the declarer, save one that is the
    /// declarer's ally too; a trade of theirs with the declarer is broken
    /// by the declarer (decisions of 2026-12-16).
    fn declare_war(&mut self, me: FactionId, target: FactionId, events: &mut Events) {
        let allies: Vec<FactionId> = self
            .powers()
            .into_iter()
            .filter(|&c| {
                c != me && c != target && self.relations.state(c, target) == Relation::Alliance
            })
            .collect();
        let grudge = u32::from(self.diplomacy_rules().grudge_turns);
        let soon = self
            .relations
            .last_war(me, target)
            .is_some_and(|peace| self.turn.0.saturating_sub(peace.0) < grudge);
        if self.relations.state(me, target) == Relation::Trade {
            self.broken(me, target, TreatyKind::Trade, events);
        } else if soon {
            self.broken(me, target, TreatyKind::Peace, events);
        }
        self.set_relation(me, target, Relation::War);
        events.push(CampaignEvent::WarDeclared { a: me, b: target });
        for ally in allies {
            match self.relations.state(ally, me) {
                Relation::War | Relation::Alliance => continue,
                Relation::Trade => self.broken(me, ally, TreatyKind::Trade, events),
                Relation::Peace => {}
            }
            self.set_relation(ally, me, Relation::War);
            events.push(CampaignEvent::WarDeclared { a: ally, b: me });
        }
    }

    /// `Break`: trade or alliance to peace, a broken treaty. Allies who
    /// part send their armies home.
    fn break_treaty(&mut self, me: FactionId, target: FactionId, events: &mut Events) {
        let kind = match self.relations.state(me, target) {
            Relation::Alliance => TreatyKind::Alliance,
            _ => TreatyKind::Trade,
        };
        let homes = self.homes(me, target);
        self.broken(me, target, kind, events);
        self.set_relation(me, target, Relation::Peace);
        self.send_home(homes, events);
    }

    /// Where each army of the two that stands in a province of the other
    /// goes when they part: the nearest province friendly to it that is
    /// not the other's and holds no army hostile to it, by movement cost
    /// as things stand before they part, the lower province id of two as
    /// near; none when there is no such province.
    fn homes(&self, a: FactionId, b: FactionId) -> Vec<(ArmyId, Option<ProvinceId>)> {
        self.armies
            .values()
            .filter_map(|army| {
                let other = if army.faction == a {
                    b
                } else if army.faction == b {
                    a
                } else {
                    return None;
                };
                if self.provinces[usize::from(army.province.0)].owner != other {
                    return None;
                }
                let (cost, _) = self.costs_from(army.faction, army.province, None);
                let mut best: Option<(ProvinceId, S)> = None;
                for (i, c) in cost.iter().enumerate() {
                    let Some(c) = c else { continue };
                    let province = ProvinceId(i as u16);
                    if self.provinces[i].owner != other
                        && self.refuge(army.faction, province)
                        && best.is_none_or(|(_, least)| *c < least)
                    {
                        best = Some((province, *c));
                    }
                }
                Some((army.id, best.map(|(province, _)| province)))
            })
            .collect()
    }

    fn send_home(&mut self, homes: Vec<(ArmyId, Option<ProvinceId>)>, events: &mut Events) {
        for (id, home) in homes {
            match home {
                Some(province) => {
                    let army = self.armies.get_mut(&id).expect("listed from the armies");
                    let came_from = army.province;
                    army.province = province;
                    army.path.clear();
                    army.came_from = None;
                    events.push(CampaignEvent::ArmyMoved {
                        army: id,
                        came_from,
                        province,
                    });
                }
                None => {
                    self.armies.remove(&id);
                    events.push(CampaignEvent::ArmyDestroyed { army: id });
                }
            }
        }
    }

    /// A proposal applied: one to a faction a person plays stays open for
    /// its answer; an engine faction answers at once (SIM-CAMP-031).
    fn propose(&mut self, order: &DiplomacyOrder, events: &mut Events) {
        let (from, to) = (order.faction, order.target);
        if self.factions[usize::from(to.0)].human {
            self.relations
                .offers
                .retain(|o| !(o.from == from && o.to == to));
            self.relations.offers.push(Offer {
                from,
                to,
                action: order.action,
                gold: order.gold,
                turn: self.turn,
            });
            self.relations.offers.sort_by_key(|o| (o.from.0, o.to.0));
            events.push(CampaignEvent::ProposalReceived {
                from,
                to,
                action: order.action,
                gold: order.gold,
            });
            return;
        }
        // One asked for gold it has not declines, as it would for any
        // other reason: its treasury is not the proposer's to learn.
        let has = order.gold >= 0 || self.factions[usize::from(to.0)].treasury >= -order.gold;
        let accepted = has && self.would_accept(to, from, order.action, order.gold);
        self.conclude(from, to, order.action, order.gold, accepted, events);
    }

    /// `Accept` or `Decline` of the open offer of `from` to `me`.
    fn answer(&mut self, me: FactionId, from: FactionId, accept: bool, events: &mut Events) {
        let Some(at) = self
            .relations
            .offers
            .iter()
            .position(|o| o.from == from && o.to == me)
        else {
            return;
        };
        let offer = self.relations.offers.remove(at);
        // The proposer pays what it offered, if it still can.
        let paid = offer.gold <= 0 || self.factions[usize::from(from.0)].treasury >= offer.gold;
        self.conclude(from, me, offer.action, offer.gold, accept && paid, events);
    }

    /// The end of a proposal: answered, and when accepted the gold moves
    /// and the treaty stands.
    fn conclude(
        &mut self,
        from: FactionId,
        to: FactionId,
        action: DiplomacyAction,
        gold: i64,
        accepted: bool,
        events: &mut Events,
    ) {
        events.push(CampaignEvent::ProposalAnswered {
            from,
            to,
            action,
            accepted,
        });
        let Some((_, state, kind)) = proposal(action).filter(|_| accepted) else {
            return;
        };
        self.factions[usize::from(from.0)].treasury -= gold;
        self.factions[usize::from(to.0)].treasury += gold;
        // Peace sends home the armies that stand in the other's land, by
        // the ways the war left open to them.
        let homes = match kind {
            TreatyKind::Peace => self.homes(from, to),
            _ => Vec::new(),
        };
        self.set_relation(from, to, state);
        if kind == TreatyKind::Peace {
            let (i, j) = (self.relations.at(from, to), self.relations.at(to, from));
            self.relations.last_war[i] = Some(self.turn);
            self.relations.last_war[j] = Some(self.turn);
        }
        events.push(CampaignEvent::TreatySigned {
            a: from,
            b: to,
            kind,
        });
        self.send_home(homes, events);
    }

    /// The threshold a proposal must reach with `answerer`, less what it
    /// thinks of `proposer`, in millionths of an attitude point.
    fn wanting(&self, answerer: FactionId, proposer: FactionId, action: DiplomacyAction) -> i128 {
        let t = &self.diplomacy_rules().accept_threshold;
        let threshold = match action {
            DiplomacyAction::ProposePeace => t.peace,
            DiplomacyAction::ProposeTrade => t.trade,
            _ => t.alliance,
        };
        i128::from(threshold) * PARTS - parts(self.relations.attitude(answerer, proposer))
    }

    /// SIM-CAMP-031: an engine faction accepts when its attitude toward
    /// the proposer plus `gold × offer_scale` reaches the action's
    /// threshold.
    pub fn would_accept(
        &self,
        answerer: FactionId,
        proposer: FactionId,
        action: DiplomacyAction,
        gold: i64,
    ) -> bool {
        let scale = parts(self.diplomacy_rules().offer_scale);
        i128::from(gold) * scale >= self.wanting(answerer, proposer, action)
    }

    /// The proposal `proposer` could make to `answerer` as they stand,
    /// with what it would take; nothing between allies, or with a faction
    /// that takes no part in diplomacy.
    pub fn offer_needs(&self, proposer: FactionId, answerer: FactionId) -> Vec<OfferNeed> {
        if proposer == answerer || !self.power(proposer) || !self.power(answerer) {
            return Vec::new();
        }
        let action = match self.relations.state(proposer, answerer) {
            Relation::War => DiplomacyAction::ProposePeace,
            Relation::Peace => DiplomacyAction::ProposeTrade,
            Relation::Trade => DiplomacyAction::ProposeAlliance,
            Relation::Alliance => return Vec::new(),
        };
        if self.factions[usize::from(answerer.0)].human {
            return vec![OfferNeed {
                action,
                accepted_now: None,
                gold_needed: None,
            }];
        }
        let wanting = self.wanting(answerer, proposer, action);
        let scale = parts(self.diplomacy_rules().offer_scale);
        let gold_needed = if scale > 0 {
            let gold = wanting.div_euclid(scale) + i128::from(wanting.rem_euclid(scale) != 0);
            Some(gold.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64)
        } else {
            (wanting <= 0).then_some(0)
        };
        vec![OfferNeed {
            action,
            accepted_now: Some(wanting <= 0),
            gold_needed,
        }]
    }

    /// What a faction's armies count for where one fears another: a
    /// soldier by his unit's strength and his regiment's level, as the
    /// battle formula counts him (SIM-CAMP-045).
    pub fn faction_strength(&self, faction: FactionId) -> S {
        let step = self.regs.rules.combat.exp_step;
        self.armies
            .values()
            .filter(|a| a.faction == faction)
            .flat_map(|a| a.regiments.iter())
            .map(|r| {
                let level = S::ONE + step * S::from_i32(i32::from(self.level(r.experience_points)));
                S::from_i32(i32::from(r.count))
                    * self.regs.units.get(r.unit).soldier_strength()
                    * level
            })
            .fold(S::ZERO, |sum, v| sum + v)
    }

    /// TurnEnd: an offer no answer came for by the end of the turn after
    /// it was made is gone.
    pub(crate) fn lapse_offers(&mut self, events: &mut Events) {
        let turn = self.turn;
        for offer in self.relations.offers.iter().filter(|o| o.turn != turn) {
            events.push(CampaignEvent::DiplomacyLapsed {
                from: offer.from,
                to: offer.to,
                action: offer.action,
            });
        }
        self.relations.offers.retain(|o| o.turn == turn);
    }

    /// What the attitudes' terms are read from, gathered once for every
    /// pair: none of it changes while a TurnEnd moves the attitudes.
    pub(crate) fn attitude_ground(&self) -> AttitudeGround {
        let n = self.factions.len();
        let strength = (0..n)
            .map(|f| self.faction_strength(FactionId(f as u8)))
            .collect();
        let mut border = vec![false; n * n];
        for (i, province) in self.map().provinces.iter().enumerate() {
            let owner = usize::from(self.provinces[i].owner.0);
            for edge in &province.neighbours {
                let other = usize::from(self.provinces[usize::from(edge.to)].owner.0);
                border[owner * n + other] = true;
            }
        }
        AttitudeGround {
            powers: self.powers(),
            strength,
            border,
            n,
        }
    }

    /// SIM-CAMP-031: what the next TurnEnd adds to what `a` thinks of `b`
    /// as things stand, term by term. Both are powers.
    pub(crate) fn attitude_terms_on(
        &self,
        ground: &AttitudeGround,
        a: FactionId,
        b: FactionId,
    ) -> AttitudeTerms {
        let rules = self.diplomacy_rules();
        let w = &rules.w;
        let (ia, ib) = (usize::from(a.0), usize::from(b.0));
        let person = &self
            .regs
            .factions
            .get(self.factions[ia].content)
            .diplomacy_personality;
        let state = self.relations.state(a, b);
        let held = |holds: bool, weight: S| if holds { weight } else { S::ZERO };
        let fought = self.relations.last_war(a, b).is_some_and(|peace| {
            self.turn.0.saturating_sub(peace.0) < u32::from(rules.grudge_turns)
        });
        let mut terms = AttitudeTerms {
            personality: w.personality * (person.loyalty - person.aggression),
            border: held(ground.border[ia * ground.n + ib], w.border),
            common_enemy: held(
                ground.powers.iter().any(|&c| {
                    c != a && c != b && self.relations.hostile(a, c) && self.relations.hostile(b, c)
                }),
                w.common_enemy,
            ),
            relation: match state {
                Relation::War => w.war_weariness,
                Relation::Trade => w.trade,
                Relation::Alliance => w.alliance,
                Relation::Peace => S::ZERO,
            },
            grudge: held(state != Relation::War && fought, w.grudge),
            fear: held(
                ground.strength[ib] > rules.fear_ratio * ground.strength[ia],
                w.fear,
            ),
            drift: S::ZERO,
            change: S::ZERO,
        };
        let delta = terms.personality
            + terms.border
            + terms.common_enemy
            + terms.relation
            + terms.grudge
            + terms.fear;
        let (most, least) = (S::from_i32(100), S::from_i32(-100));
        let now = self.relations.attitude(a, b);
        let moved = (now + delta).clamp(least, most);
        let settled = if moved > S::ZERO {
            (moved - w.drift).max(S::ZERO)
        } else if moved < S::ZERO {
            (moved + w.drift).min(S::ZERO)
        } else {
            moved
        };
        terms.drift = settled - moved;
        terms.change = settled - now;
        terms
    }

    /// What the next TurnEnd adds to what `a` thinks of `b`, term by
    /// term; none where either takes no part in diplomacy.
    pub fn attitude_terms(&self, a: FactionId, b: FactionId) -> Option<AttitudeTerms> {
        (a != b && self.power(a) && self.power(b))
            .then(|| self.attitude_terms_on(&self.attitude_ground(), a, b))
    }

    /// TurnEnd (SIM-CAMP-031): what each power thinks of each other moves
    /// by the weights of what holds between them, then drifts toward
    /// zero and never across it.
    pub(crate) fn attitudes_step(&mut self) {
        let ground = self.attitude_ground();
        for &a in &ground.powers {
            for &b in &ground.powers {
                if a == b {
                    continue;
                }
                let change = self.attitude_terms_on(&ground, a, b).change;
                let at = self.relations.at(a, b);
                self.relations.attitude[at] = self.relations.attitude[at] + change;
            }
        }
    }

    /// `WithdrawDiplomacy`: the orders of `me` toward `target` that wait
    /// for Resolution are taken back, all of them (SIM-CAMP-030).
    pub(crate) fn withdraw_diplomacy(
        &mut self,
        me: FactionId,
        target: FactionId,
    ) -> Result<(), RejectReason> {
        let before = self.diplomacy_queue.len();
        self.diplomacy_queue
            .retain(|o| !(o.faction == me && o.target == target));
        if self.diplomacy_queue.len() == before {
            return Err(RejectReason::NothingToWithdraw);
        }
        Ok(())
    }

    /// The `Diplomacy` orders of a faction that wait for Resolution, in
    /// the order it gave them.
    pub fn ordered(&self, me: FactionId) -> Vec<&DiplomacyOrder> {
        let mut orders: Vec<_> = self
            .diplomacy_queue
            .iter()
            .filter(|o| o.faction == me)
            .collect();
        orders.sort_by_key(|o| o.seq);
        orders
    }
}

/// T5-024's tests. The map is `cm:marches` of `tests/mods/campaign_marches`:
/// Rome (roma, via, campus, vadum; armies 0 to 2), Greece (ripa, polis;
/// armies 3 and 4) and Persia (satrap; army 5), Rome at war with both and
/// the two allied. Rome's lands touch Greece's, Greece's touch Persia's.
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use il_core::Turn;
    use il_data::{ContentId, Registries};

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::economy::tests as shared;
    use crate::view::{OrderedView, Viewer};
    use crate::world::CampaignStart;
    use DiplomacyAction::{
        Accept, Break, DeclareWar, Decline, ProposeAlliance, ProposePeace, ProposeTrade,
    };
    use Relation::{Alliance, Peace, Trade, War};

    const ROME: FactionId = FactionId(0);
    const GREECE: FactionId = FactionId(1);
    const PERSIA: FactionId = FactionId(2);
    const REBELS: FactionId = FactionId(3);
    const ROMA: ProvinceId = ProvinceId(0);
    const RIPA: ProvinceId = ProvinceId(4);
    const POLIS: ProvinceId = ProvinceId(5);
    const SATRAP: ProvinceId = ProvinceId(6);
    const ACTIONS: [DiplomacyAction; 7] = [
        DeclareWar,
        Break,
        ProposePeace,
        ProposeTrade,
        ProposeAlliance,
        Accept,
        Decline,
    ];

    fn regs() -> Arc<Registries> {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        Arc::clone(REGS.get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let roots = [root.join("game"), root.join("tests/mods/campaign_marches")];
            Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test maps"))
        }))
    }

    fn marches(humans: &[&str]) -> CampaignWorld {
        let id = |text: &str| ContentId::new(text).expect("a content id");
        let start = CampaignStart {
            map: id("cm:marches"),
            seed: 1,
            humans: humans.iter().map(|h| id(h)).collect(),
        };
        let mut world = CampaignWorld::new(&start, regs()).expect("the campaign starts");
        // The engine's factions give no orders here: one rule at a time.
        world.set_engine_idle(true);
        world
    }

    /// The relation of two, each thinking `attitude` of the other.
    fn stand(w: &mut CampaignWorld, a: FactionId, b: FactionId, state: Relation, attitude: i32) {
        w.relations.set_state(a, b, state);
        for at in [w.relations.at(a, b), w.relations.at(b, a)] {
            w.relations.attitude[at] = S::from_i32(attitude);
        }
    }

    /// The map with a person playing Rome and the three powers at peace,
    /// thinking nothing of each other.
    fn quiet() -> CampaignWorld {
        let mut w = marches(&["rome:rome"]);
        for (a, b) in [(ROME, GREECE), (ROME, PERSIA), (GREECE, PERSIA)] {
            stand(&mut w, a, b, Peace, 0);
        }
        w
    }

    /// The order as the command gives it, from whoever.
    fn ask(
        w: &mut CampaignWorld,
        me: FactionId,
        target: FactionId,
        action: DiplomacyAction,
        gold: i64,
    ) -> Result<(), RejectReason> {
        let seq = w.diplomacy_queue.len() as u32;
        w.order_diplomacy(DiplomacyOrder {
            faction: me,
            seq,
            target,
            action,
            gold,
        })
    }

    fn resolve(w: &mut CampaignWorld) -> Events {
        let mut events = Vec::new();
        w.apply_diplomacy(&mut events);
        events
    }

    fn att(w: &CampaignWorld, a: FactionId, b: FactionId) -> S {
        w.relations.attitude(a, b)
    }

    fn points(hundredths: i32) -> S {
        S::from_i32(hundredths) / S::from_i32(100)
    }

    fn treasury(w: &CampaignWorld, faction: FactionId) -> i64 {
        w.factions[usize::from(faction.0)].treasury
    }

    /// T5-024's first criterion: every action from every relation, with
    /// whether it is taken, the relation it leaves and what it costs in
    /// attitude. Greece, the engine's, thinks 50 of Rome: enough to take
    /// any proposal.
    #[test]
    fn every_action_from_every_relation_is_taken_or_refused_as_the_rule_says() {
        for state in [War, Peace, Trade, Alliance] {
            for action in ACTIONS {
                let case = format!("{action:?} from {state:?}");
                let mut w = quiet();
                stand(&mut w, ROME, GREECE, state, 50);
                let expected = match (state, action) {
                    (Peace | Trade, DeclareWar) => Ok(War),
                    (Trade | Alliance, Break) => Ok(Peace),
                    (War, ProposePeace) => Ok(Peace),
                    (Peace, ProposeTrade) => Ok(Trade),
                    (Trade, ProposeAlliance) => Ok(Alliance),
                    (_, Accept | Decline) => Err(RejectReason::NoOffer),
                    _ => Err(RejectReason::BadDiplomacy),
                };
                assert_eq!(
                    ask(&mut w, ROME, GREECE, action, 0),
                    expected.map(|_| ()),
                    "{case}"
                );
                let Ok(next) = expected else {
                    assert!(w.diplomacy_queue.is_empty(), "{case}");
                    continue;
                };
                // Nothing changes before Resolution.
                assert_eq!(w.relations.state(ROME, GREECE), state, "{case}");
                let events = resolve(&mut w);
                assert_eq!(w.relations.state(ROME, GREECE), next, "{case}");
                assert_eq!(w.relations.state(GREECE, ROME), next, "{case}");
                assert!(w.diplomacy_queue.is_empty());

                // A treaty broken costs its breaker 20 with everyone, at
                // once; nothing else moves an attitude here.
                let broken = matches!((state, action), (Trade, DeclareWar) | (_, Break));
                let cost = if broken { 20 } else { 0 };
                assert_eq!(att(&w, GREECE, ROME), S::from_i32(50 - cost), "{case}");
                assert_eq!(att(&w, PERSIA, ROME), S::from_i32(-cost), "{case}");
                assert_eq!(att(&w, ROME, GREECE), S::from_i32(50), "{case}");
                assert_eq!(att(&w, ROME, PERSIA), S::ZERO, "{case}");
                let kind = if state == Alliance {
                    TreatyKind::Alliance
                } else {
                    TreatyKind::Trade
                };
                let breaking = CampaignEvent::TreatyBroken {
                    a: ROME,
                    b: GREECE,
                    kind,
                };
                assert_eq!(events.contains(&breaking), broken, "{case}");
                match action {
                    DeclareWar => assert_eq!(
                        events.last(),
                        Some(&CampaignEvent::WarDeclared { a: ROME, b: GREECE }),
                        "{case}"
                    ),
                    Break => assert_eq!(events, [breaking], "{case}"),
                    _ => {
                        let signed = proposal(action).expect("a proposal").2;
                        assert_eq!(
                            events,
                            [
                                CampaignEvent::ProposalAnswered {
                                    from: ROME,
                                    to: GREECE,
                                    action,
                                    accepted: true,
                                },
                                CampaignEvent::TreatySigned {
                                    a: ROME,
                                    b: GREECE,
                                    kind: signed,
                                },
                            ],
                            "{case}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_order_names_a_power_other_than_oneself_and_gold_rides_on_proposals_only() {
        let mut w = quiet();
        for action in ACTIONS {
            assert_eq!(
                ask(&mut w, ROME, ROME, action, 0),
                Err(RejectReason::BadTarget)
            );
            assert_eq!(
                ask(&mut w, ROME, REBELS, action, 0),
                Err(RejectReason::BadTarget)
            );
            assert_eq!(
                ask(&mut w, ROME, FactionId(9), action, 0),
                Err(RejectReason::BadTarget)
            );
        }
        w.factions[usize::from(PERSIA.0)].destroyed = true;
        assert_eq!(
            ask(&mut w, ROME, PERSIA, ProposeTrade, 0),
            Err(RejectReason::BadTarget)
        );
        for action in [DeclareWar, Break, Accept, Decline] {
            assert_eq!(
                ask(&mut w, ROME, GREECE, action, 5),
                Err(RejectReason::BadGold),
                "{action:?}"
            );
        }
        // A proposer has what it offers; what it asks for is not checked.
        let all = treasury(&w, ROME);
        assert_eq!(
            ask(&mut w, ROME, GREECE, ProposeTrade, all + 1),
            Err(RejectReason::CannotAfford)
        );
        assert_eq!(ask(&mut w, ROME, GREECE, ProposeTrade, all), Ok(()));
        assert_eq!(ask(&mut w, ROME, GREECE, ProposeTrade, -1_000_000), Ok(()));
    }

    /// SIM-CAMP-031 and the decision of 2026-12-16: an engine faction
    /// takes an offer when its attitude and the gold reach the threshold
    /// (trade 10, 0.02 a coin), and the view says what that takes.
    #[test]
    fn an_engine_faction_takes_what_its_attitude_and_the_gold_reach() {
        let need = |w: &CampaignWorld| w.offer_needs(ROME, GREECE);
        let one = |action, accepted_now, gold_needed| {
            vec![OfferNeed {
                action,
                accepted_now: Some(accepted_now),
                gold_needed: Some(gold_needed),
            }]
        };
        let mut w = quiet();
        // Trade from an attitude of 0: ten points short, 500 gold.
        assert_eq!(need(&w), one(ProposeTrade, false, 500));
        // Of 9.75: a quarter point short, 12.5 gold, so 13.
        let at = w.relations.at(GREECE, ROME);
        w.relations.attitude[at] = points(975);
        assert_eq!(need(&w), one(ProposeTrade, false, 13));
        // Of 30: twenty points to spare, so 1000 may be asked for.
        w.relations.attitude[at] = S::from_i32(30);
        assert_eq!(need(&w), one(ProposeTrade, true, -1000));
        // Peace from −60 wants −45: 750. Alliance from 20 wants 40: 1000.
        stand(&mut w, ROME, GREECE, War, -60);
        assert_eq!(need(&w), one(ProposePeace, false, 750));
        stand(&mut w, ROME, GREECE, Trade, 20);
        assert_eq!(need(&w), one(ProposeAlliance, false, 1000));
        // Allies have nothing left to propose; the rebels take no part;
        // what a person would answer is not the engine's to say.
        stand(&mut w, ROME, GREECE, Alliance, 0);
        assert_eq!(need(&w), []);
        assert_eq!(w.offer_needs(ROME, REBELS), []);
        assert_eq!(w.offer_needs(GREECE, ROME), []);
        stand(&mut w, ROME, GREECE, Peace, 0);
        assert_eq!(
            w.offer_needs(GREECE, ROME),
            [OfferNeed {
                action: ProposeTrade,
                accepted_now: None,
                gold_needed: None,
            }]
        );

        // One coin short is declined and nothing moves.
        let (rome, greece) = (treasury(&w, ROME), treasury(&w, GREECE));
        ask(&mut w, ROME, GREECE, ProposeTrade, 499).unwrap();
        let events = resolve(&mut w);
        assert_eq!(
            events,
            [CampaignEvent::ProposalAnswered {
                from: ROME,
                to: GREECE,
                action: ProposeTrade,
                accepted: false,
            }]
        );
        assert_eq!(w.relations.state(ROME, GREECE), Peace);
        assert_eq!((treasury(&w, ROME), treasury(&w, GREECE)), (rome, greece));
        assert_eq!(
            att(&w, GREECE, ROME),
            S::ZERO,
            "a decline moves no attitude"
        );
        // The gold named is taken, and paid.
        ask(&mut w, ROME, GREECE, ProposeTrade, 500).unwrap();
        resolve(&mut w);
        assert_eq!(w.relations.state(ROME, GREECE), Trade);
        assert_eq!(
            (treasury(&w, ROME), treasury(&w, GREECE)),
            (rome - 500, greece + 500)
        );

        // Asking: at 30 Greece pays up to 1000 for the trade, no more,
        // and not what its treasury does not hold.
        for (asked, holds, taken) in [(1000, 2000, true), (1001, 2000, false), (1000, 999, false)] {
            let mut w = quiet();
            stand(&mut w, ROME, GREECE, Peace, 30);
            w.factions[usize::from(GREECE.0)].treasury = holds;
            let rome = treasury(&w, ROME);
            ask(&mut w, ROME, GREECE, ProposeTrade, -asked).unwrap();
            resolve(&mut w);
            assert_eq!(w.relations.state(ROME, GREECE) == Trade, taken, "{asked}");
            let paid = if taken { asked } else { 0 };
            assert_eq!(treasury(&w, ROME), rome + paid);
            assert_eq!(treasury(&w, GREECE), holds - paid);
        }
        // Gold offered to a faction in debt is not held against it.
        let mut w = quiet();
        w.factions[usize::from(GREECE.0)].treasury = -900;
        ask(&mut w, ROME, GREECE, ProposeTrade, 500).unwrap();
        resolve(&mut w);
        assert_eq!(w.relations.state(ROME, GREECE), Trade);
    }

    /// An offer to a faction a person plays waits for its answer.
    #[test]
    fn an_open_offer_is_accepted_or_declined_by_the_one_it_was_made_to() {
        for (state, action, next) in [
            (War, ProposePeace, Peace),
            (Peace, ProposeTrade, Trade),
            (Trade, ProposeAlliance, Alliance),
        ] {
            for accept in [true, false] {
                let case = format!("{action:?} {accept}");
                let mut w = quiet();
                stand(&mut w, ROME, GREECE, state, 0);
                ask(&mut w, GREECE, ROME, action, 300).unwrap();
                let events = resolve(&mut w);
                assert_eq!(
                    events,
                    [CampaignEvent::ProposalReceived {
                        from: GREECE,
                        to: ROME,
                        action,
                        gold: 300,
                    }],
                    "{case}"
                );
                assert_eq!(w.relations.offers().len(), 1);
                assert_eq!(w.relations.state(ROME, GREECE), state, "{case}");
                // It is Rome's to answer, and nobody else's offer is.
                assert_eq!(
                    ask(&mut w, ROME, PERSIA, Accept, 0),
                    Err(RejectReason::NoOffer)
                );
                assert_eq!(
                    ask(&mut w, GREECE, ROME, Accept, 0),
                    Err(RejectReason::NoOffer)
                );
                let (rome, greece) = (treasury(&w, ROME), treasury(&w, GREECE));
                let answer = if accept { Accept } else { Decline };
                ask(&mut w, ROME, GREECE, answer, 0).unwrap();
                let events = resolve(&mut w);
                assert!(w.relations.offers().is_empty(), "{case}");
                assert_eq!(
                    events[0],
                    CampaignEvent::ProposalAnswered {
                        from: GREECE,
                        to: ROME,
                        action,
                        accepted: accept,
                    },
                    "{case}"
                );
                if accept {
                    assert_eq!(w.relations.state(ROME, GREECE), next, "{case}");
                    assert_eq!(
                        (treasury(&w, ROME), treasury(&w, GREECE)),
                        (rome + 300, greece - 300)
                    );
                    let kind = proposal(action).unwrap().2;
                    assert_eq!(
                        events[1],
                        CampaignEvent::TreatySigned {
                            a: GREECE,
                            b: ROME,
                            kind,
                        }
                    );
                } else {
                    assert_eq!(w.relations.state(ROME, GREECE), state, "{case}");
                    assert_eq!((treasury(&w, ROME), treasury(&w, GREECE)), (rome, greece));
                    assert_eq!(events.len(), 1);
                }
            }
        }
    }

    #[test]
    fn an_offer_is_replaced_lapses_dies_with_the_relation_and_needs_its_gold() {
        let offer = |w: &mut CampaignWorld, gold| {
            ask(w, GREECE, ROME, ProposeTrade, gold).unwrap();
            resolve(w);
        };
        // A new proposal replaces the open one.
        let mut w = quiet();
        offer(&mut w, 100);
        offer(&mut w, -250);
        assert_eq!(w.relations.offers().len(), 1);
        assert_eq!(w.relations.offers()[0].gold, -250);
        // It asks Rome for gold: Rome accepts only with the gold in hand.
        w.factions[0].treasury = 249;
        assert_eq!(
            ask(&mut w, ROME, GREECE, Accept, 0),
            Err(RejectReason::CannotAfford)
        );
        assert_eq!(ask(&mut w, ROME, GREECE, Decline, 0), Ok(()));
        w.diplomacy_queue.clear();
        // It outlives the TurnEnd of its own turn and not the next one.
        let mut events = Vec::new();
        w.lapse_offers(&mut events);
        assert_eq!((w.relations.offers().len(), events.len()), (1, 0));
        w.turn = Turn(w.turn.0 + 1);
        w.lapse_offers(&mut events);
        assert!(w.relations.offers().is_empty());
        assert_eq!(
            events,
            [CampaignEvent::DiplomacyLapsed {
                from: GREECE,
                to: ROME,
                action: ProposeTrade,
            }]
        );

        // A change of the relation ends it: Rome declares war instead,
        // and its `Accept`, ordered after, finds nothing when its turn
        // comes at Resolution.
        let mut w = quiet();
        offer(&mut w, 0);
        ask(&mut w, ROME, GREECE, DeclareWar, 0).unwrap();
        ask(&mut w, ROME, GREECE, Accept, 0).unwrap();
        let events = resolve(&mut w);
        assert!(w.relations.offers().is_empty());
        assert_eq!(w.relations.state(ROME, GREECE), War);
        assert_eq!(
            events,
            [
                CampaignEvent::WarDeclared { a: ROME, b: GREECE },
                CampaignEvent::DiplomacyLapsed {
                    from: ROME,
                    to: GREECE,
                    action: Accept,
                },
            ]
        );

        // The proposer pays what it offered if it still can: if not, the
        // acceptance comes to a refusal.
        let mut w = quiet();
        offer(&mut w, 400);
        w.factions[usize::from(GREECE.0)].treasury = 399;
        ask(&mut w, ROME, GREECE, Accept, 0).unwrap();
        let events = resolve(&mut w);
        assert_eq!(w.relations.state(ROME, GREECE), Peace);
        assert_eq!(
            events,
            [CampaignEvent::ProposalAnswered {
                from: GREECE,
                to: ROME,
                action: ProposeTrade,
                accepted: false,
            }]
        );
    }

    /// Decision of 2026-12-16: the target's allies join against the
    /// declarer; one allied to both stays out; one that trades with the
    /// declarer joins, the trade broken by the declarer; the declarer's
    /// own allies are not pulled in.
    #[test]
    fn the_targets_allies_join_the_war_save_an_ally_of_both() {
        for (with_rome, joins) in [
            (Peace, true),
            (Trade, true),
            (Alliance, false),
            (War, false),
        ] {
            let mut w = quiet();
            stand(&mut w, GREECE, PERSIA, Alliance, 0);
            stand(&mut w, ROME, PERSIA, with_rome, 0);
            ask(&mut w, ROME, GREECE, DeclareWar, 0).unwrap();
            let events = resolve(&mut w);
            assert_eq!(w.relations.state(ROME, GREECE), War);
            assert_eq!(w.relations.state(GREECE, PERSIA), Alliance);
            let after = if with_rome == Alliance { Alliance } else { War };
            assert_eq!(w.relations.state(ROME, PERSIA), after, "{with_rome:?}");
            let joined = CampaignEvent::WarDeclared { a: PERSIA, b: ROME };
            assert_eq!(events.contains(&joined), joins, "{with_rome:?}");
            let broken = CampaignEvent::TreatyBroken {
                a: ROME,
                b: PERSIA,
                kind: TreatyKind::Trade,
            };
            assert_eq!(events.contains(&broken), with_rome == Trade);
            let cost = if with_rome == Trade { -20 } else { 0 };
            assert_eq!(att(&w, GREECE, ROME), S::from_i32(cost), "{with_rome:?}");
            assert_eq!(att(&w, PERSIA, ROME), S::from_i32(cost), "{with_rome:?}");
        }
        let mut w = quiet();
        stand(&mut w, ROME, PERSIA, Alliance, 0);
        ask(&mut w, ROME, GREECE, DeclareWar, 0).unwrap();
        let events = resolve(&mut w);
        assert_eq!(w.relations.state(PERSIA, GREECE), Peace);
        assert_eq!(events, [CampaignEvent::WarDeclared { a: ROME, b: GREECE }]);
    }

    /// Decision of 2026-12-16: a war within `grudge_turns` (12) of the
    /// peace the two made is a broken treaty, and none after.
    #[test]
    fn a_war_soon_after_peace_is_a_broken_treaty() {
        for (later, broken) in [(0, true), (11, true), (12, false)] {
            let mut w = quiet();
            stand(&mut w, ROME, GREECE, War, 0);
            assert_eq!(w.relations.last_war(ROME, GREECE), None);
            ask(&mut w, ROME, GREECE, ProposePeace, 0).unwrap();
            resolve(&mut w);
            assert_eq!(w.relations.last_war(GREECE, ROME), Some(w.turn));
            w.turn = Turn(w.turn.0 + later);
            ask(&mut w, ROME, GREECE, DeclareWar, 0).unwrap();
            let events = resolve(&mut w);
            let breaking = CampaignEvent::TreatyBroken {
                a: ROME,
                b: GREECE,
                kind: TreatyKind::Peace,
            };
            assert_eq!(events.contains(&breaking), broken, "{later} turns later");
            let cost = if broken { -20 } else { 0 };
            assert_eq!(att(&w, PERSIA, ROME), S::from_i32(cost));
            assert_eq!(att(&w, GREECE, ROME), S::from_i32(cost));
            assert_eq!(w.relations.state(ROME, GREECE), War);
        }
    }

    /// SIM-CAMP-030: at a peace, and when allies part, an army in the
    /// other's land goes to the nearest province friendly to it, or is
    /// disbanded where there is none.
    #[test]
    fn armies_in_the_others_land_go_home_when_two_make_peace_or_part() {
        let mut w = marches(&["rome:rome"]);
        let place = |w: &mut CampaignWorld, army: u16, at: ProvinceId| {
            w.armies.get_mut(&ArmyId(army)).expect("an army").province = at;
        };
        // Rome's army 2 has taken the road to polis and means to go on;
        // Persia's army 5 stands with its ally in ripa.
        place(&mut w, 2, POLIS);
        w.armies.get_mut(&ArmyId(2)).unwrap().path = vec![SATRAP];
        place(&mut w, 5, RIPA);
        // Greece thinks −60 of Rome and peace wants −45: 750 gold.
        assert_eq!(w.offer_needs(ROME, GREECE)[0].gold_needed, Some(750));
        ask(&mut w, ROME, GREECE, ProposePeace, 750).unwrap();
        let events = resolve(&mut w);
        assert_eq!(w.relations.state(ROME, GREECE), Peace);
        // Home is roma, over the sea from polis (300), nearer than vadum
        // by the pass and the ford.
        let rome = &w.armies[&ArmyId(2)];
        assert_eq!(
            (rome.province, rome.path.len(), rome.came_from),
            (ROMA, 0, None)
        );
        assert_eq!(
            events.last(),
            Some(&CampaignEvent::ArmyMoved {
                army: ArmyId(2),
                came_from: POLIS,
                province: ROMA,
            })
        );
        // The peace was between those two: Persia's army stays.
        assert_eq!(w.armies[&ArmyId(5)].province, RIPA);

        // Greece leaves its ally: Persia's army goes back to satrap.
        ask(&mut w, GREECE, PERSIA, Break, 0).unwrap();
        let events = resolve(&mut w);
        assert_eq!(w.relations.state(GREECE, PERSIA), Peace);
        assert_eq!(
            events,
            [
                CampaignEvent::TreatyBroken {
                    a: GREECE,
                    b: PERSIA,
                    kind: TreatyKind::Alliance,
                },
                CampaignEvent::ArmyMoved {
                    army: ArmyId(5),
                    came_from: RIPA,
                    province: SATRAP,
                },
            ]
        );
        assert_eq!(att(&w, ROME, GREECE), S::from_i32(-60 - 20));

        // No province to go to: Rome's armies stand in both of Greece's
        // when Persia leaves the alliance with a Greek army in satrap.
        let mut w = marches(&["rome:rome"]);
        place(&mut w, 4, SATRAP);
        place(&mut w, 0, RIPA);
        place(&mut w, 1, POLIS);
        ask(&mut w, PERSIA, GREECE, Break, 0).unwrap();
        let events = resolve(&mut w);
        assert!(!w.armies.contains_key(&ArmyId(4)));
        assert_eq!(
            events.last(),
            Some(&CampaignEvent::ArmyDestroyed { army: ArmyId(4) })
        );
    }

    /// SIM-CAMP-031: the terms one by one, on a map with no army (so
    /// nobody fears anybody) and three powers at peace thinking nothing
    /// of each other. Every sum drifts a quarter point toward zero.
    #[test]
    fn an_attitude_moves_by_what_holds_between_the_two_and_drifts_to_zero() {
        let bare = || {
            let mut w = quiet();
            w.armies.clear();
            w
        };
        let step = |w: &mut CampaignWorld| w.attitudes_step();

        // Rome and Persia share no border: nothing holds, nothing moves.
        // Rome and Greece do: −0.5, drifting back to −0.25.
        let mut w = bare();
        step(&mut w);
        assert_eq!(att(&w, ROME, PERSIA), S::ZERO);
        assert_eq!(att(&w, PERSIA, ROME), S::ZERO);
        assert_eq!(att(&w, ROME, GREECE), points(-25));
        assert_eq!(att(&w, GREECE, PERSIA), points(-25));
        // The rebels are at war with all and are nobody's common enemy;
        // nothing is thought of them or by them.
        assert_eq!(att(&w, ROME, REBELS), S::ZERO);
        assert_eq!(att(&w, REBELS, ROME), S::ZERO);

        // A relation's own term: trade +0.5, alliance +1, and a war
        // thaws by 0.5 a turn.
        for (state, from, to) in [
            (Trade, 0, 25),
            (Alliance, 0, 75),
            (War, 0, 25),
            (War, -40, -3925),
        ] {
            let mut w = bare();
            stand(&mut w, ROME, PERSIA, state, from);
            step(&mut w);
            assert_eq!(att(&w, ROME, PERSIA), points(to), "{state:?} from {from}");
            assert_eq!(att(&w, PERSIA, ROME), points(to), "{state:?} from {from}");
        }

        // A grudge for the twelve turns after a peace: −1.
        let mut w = bare();
        let (i, j) = (w.relations.at(ROME, PERSIA), w.relations.at(PERSIA, ROME));
        w.relations.last_war[i] = Some(w.turn);
        w.relations.last_war[j] = Some(w.turn);
        w.turn = Turn(w.turn.0 + 11);
        step(&mut w);
        assert_eq!(att(&w, ROME, PERSIA), points(-75));
        w.turn = Turn(w.turn.0 + 1);
        step(&mut w);
        assert_eq!(att(&w, ROME, PERSIA), points(-50), "only the drift");

        // Fear of one more than 1.5 times as strong: −0.5. Greece alone
        // has an army: both neighbours fear it, and it fears nobody.
        let mut w = quiet();
        w.armies.retain(|_, a| a.faction == GREECE);
        assert!(w.faction_strength(GREECE) > S::ZERO);
        assert_eq!(w.faction_strength(ROME), S::ZERO);
        step(&mut w);
        assert_eq!(att(&w, ROME, GREECE), points(-75), "border and fear");
        assert_eq!(att(&w, PERSIA, GREECE), points(-75));
        assert_eq!(att(&w, GREECE, ROME), points(-25), "border only");
        assert_eq!(att(&w, ROME, PERSIA), S::ZERO);

        // The ends: never above 100, and the drift never crosses zero.
        let mut w = bare();
        stand(&mut w, ROME, PERSIA, Alliance, 100);
        step(&mut w);
        assert_eq!(att(&w, ROME, PERSIA), points(9975));
        let at = w.relations.at(GREECE, PERSIA);
        w.relations.attitude[at] = points(60);
        step(&mut w);
        assert_eq!(att(&w, GREECE, PERSIA), S::ZERO, "0.6 − 0.5, then to zero");
    }

    /// T5-024's second criterion: two powers at war with a third power
    /// warm toward each other turn by turn. Greece and Persia both fight
    /// Rome here; without that war the border between them cools them.
    #[test]
    fn a_common_enemy_warms_two_factions_toward_each_other_over_turns() {
        let greek = |w: &CampaignWorld| att(w, GREECE, PERSIA);
        // No person plays: the engine's factions give no orders yet, so
        // the turns pass and nothing but the attitudes moves here.
        let mut w = marches(&[]);
        stand(&mut w, GREECE, PERSIA, Peace, 0);
        assert!(w.relations.hostile(GREECE, ROME) && w.relations.hostile(PERSIA, ROME));
        // +1 for the common enemy, −0.5 for the border, 0.25 of drift.
        let mut last = greek(&w);
        for turn in 1..=6 {
            w.end_turn();
            assert_eq!(greek(&w), points(25 * turn), "turn {turn}");
            assert!(greek(&w) > last);
            assert!(att(&w, PERSIA, GREECE) >= S::ZERO, "the other way too");
            last = greek(&w);
        }
        // Toward the enemy the war itself thaws, from −60 by a quarter a
        // turn (weariness +0.5, the border −0.5, the drift +0.25).
        assert_eq!(att(&w, GREECE, ROME), points(-6000 + 25 * 6));

        // The same turns with Rome at peace with Persia: no common enemy,
        // and the border cools the two by a quarter point a turn.
        let mut w = marches(&[]);
        stand(&mut w, GREECE, PERSIA, Peace, 0);
        stand(&mut w, ROME, PERSIA, Peace, 0);
        for turn in 1..=6 {
            w.end_turn();
            assert_eq!(greek(&w), points(-25 * turn), "turn {turn}");
        }
    }

    #[test]
    fn attitudes_start_from_the_relations_of_the_map() {
        // War −60, alliance 40; nothing toward the rebels.
        let w = marches(&[]);
        assert_eq!(att(&w, ROME, GREECE), S::from_i32(-60));
        assert_eq!(att(&w, PERSIA, ROME), S::from_i32(-60));
        assert_eq!(att(&w, GREECE, PERSIA), S::from_i32(40));
        assert_eq!(att(&w, ROME, REBELS), S::ZERO);
        // Peace 0 in the flagship; trade 20 on the test map of two shores.
        let w = shared::flagship();
        assert_eq!(att(&w, shared::ROME, shared::GREECE), S::ZERO);
        let w = shared::world_of("ck:two_shores", &["rome:rome"]);
        assert_eq!(w.relations.state(shared::ROME, shared::GREECE), Trade);
        assert_eq!(att(&w, shared::GREECE, shared::ROME), S::from_i32(20));
    }

    /// The command itself, through a turn of the flagship: Rome reads
    /// what a trade with Greece takes, offers it, and is paid for the
    /// trade from that turn's end on.
    #[test]
    fn a_proposal_ordered_in_the_phase_is_answered_at_resolution_and_the_trade_pays() {
        let mut w = shared::flagship();
        let (rome, greece) = (shared::ROME, shared::GREECE);
        let to_greece = |action, gold| CampaignCommandKind::Diplomacy {
            target: greece,
            action,
            gold,
        };
        assert_eq!(
            shared::order(&mut w, to_greece(DeclareWar, 1)).map(|_| ()),
            Err(RejectReason::BadGold)
        );
        assert_eq!(
            shared::order(&mut w, to_greece(ProposePeace, 0)).map(|_| ()),
            Err(RejectReason::BadDiplomacy)
        );
        let gold = w.offer_needs(rome, greece)[0]
            .gold_needed
            .expect("gold tips it");
        assert_eq!(gold, 500);
        assert!(w.budget(rome).trading.is_empty());
        shared::order(&mut w, to_greece(ProposeTrade, gold)).expect("the order is kept");
        assert_eq!(w.relations.state(rome, greece), Peace, "until Resolution");
        let before = treasury(&w, greece);
        let events = shared::end_turn(&mut w);
        assert!(events.contains(&CampaignEvent::TreatySigned {
            a: rome,
            b: greece,
            kind: TreatyKind::Trade,
        }));
        assert_eq!(w.relations.state(rome, greece), Trade);
        // The trade paid at this very TurnEnd, and goes on paying.
        let trade = w.budget(rome).trading;
        assert_eq!(trade.len(), 1);
        assert!(trade[0].0 == greece && trade[0].1 > 0, "{trade:?}");
        assert!(treasury(&w, greece) > before + gold);
        // And the two warm to each other by the trade: its weight, with
        // what Greece's own character adds (its loyalty less its
        // aggression, by the personality weight), less the drift. The
        // character is the flagship's tuning, so it is read, not written.
        let person = &w
            .regs
            .factions
            .get(w.factions[usize::from(greece.0)].content)
            .diplomacy_personality;
        let weights = &w.diplomacy_rules().w;
        let expected = weights.trade + weights.personality * (person.loyalty - person.aggression)
            - weights.drift;
        assert_eq!(att(&w, greece, rome), expected);
    }

    /// T5-034 (SIM-CAMP-030): an order that waits is listed in the
    /// faction's own view, `WithdrawDiplomacy` takes back those toward
    /// the faction it names, and the turn resolves without them.
    #[test]
    fn a_waiting_order_is_listed_and_withdrawn_and_nothing_comes_of_it() {
        let mut w = shared::flagship();
        w.set_engine_idle(true);
        let (rome, greece, persia) = (shared::ROME, shared::GREECE, shared::PERSIA);
        let withdraw = |w: &mut CampaignWorld, target| {
            shared::order(w, CampaignCommandKind::WithdrawDiplomacy { target }).map(|_| ())
        };
        let ordered = |w: &CampaignWorld| {
            w.view(Viewer::Faction(rome)).factions[usize::from(rome.0)]
                .own
                .clone()
                .expect("a faction's own row")
                .ordered
        };
        let war = |target| CampaignCommandKind::Diplomacy {
            target,
            action: DeclareWar,
            gold: 0,
        };
        let waits = |target| OrderedView {
            target,
            action: DeclareWar,
            gold: 0,
        };
        assert_eq!(
            withdraw(&mut w, greece),
            Err(RejectReason::NothingToWithdraw)
        );
        assert!(ordered(&w).is_empty());
        shared::order(&mut w, war(greece)).expect("the order is kept");
        shared::order(&mut w, war(persia)).expect("the order is kept");
        assert_eq!(ordered(&w), [waits(greece), waits(persia)]);
        // No other faction's view holds them.
        let theirs = w.view(Viewer::Faction(greece));
        assert!(theirs.factions[usize::from(rome.0)].own.is_none());

        assert_eq!(withdraw(&mut w, greece), Ok(()));
        assert_eq!(ordered(&w), [waits(persia)]);
        assert_eq!(
            withdraw(&mut w, greece),
            Err(RejectReason::NothingToWithdraw)
        );
        // Itself, the rebels and no faction at all have no order to them.
        for target in [rome, FactionId(3), FactionId(99)] {
            assert_eq!(
                withdraw(&mut w, target),
                Err(RejectReason::NothingToWithdraw)
            );
        }

        let events = shared::end_turn(&mut w);
        assert!(events.contains(&CampaignEvent::WarDeclared { a: rome, b: persia }));
        assert_eq!(w.relations.state(rome, persia), War);
        assert_eq!(w.relations.state(rome, greece), Peace);
        assert!(ordered(&w).is_empty(), "the turn took what waited");
    }

    /// T5-034 (SIM-CAMP-031): the terms the view shows of an attitude are
    /// what the TurnEnd adds to it, term by term, for every pair.
    #[test]
    fn the_terms_of_an_attitude_are_what_the_turns_end_adds() {
        // Rome at war with both, Greece and Persia allied; Rome's lands
        // touch Greece's and Greece's touch Persia's.
        let mut w = marches(&["rome:rome"]);
        let rules = w.diplomacy_rules().clone();
        let weights = &rules.w;
        let powers = [ROME, GREECE, PERSIA];
        let terms = |w: &CampaignWorld, a, b| w.attitude_terms(a, b).expect("two powers");
        let sum = |t: &AttitudeTerms| {
            t.personality + t.border + t.common_enemy + t.relation + t.grudge + t.fear + t.drift
        };

        let allies = terms(&w, GREECE, PERSIA);
        assert_eq!(allies.relation, weights.alliance);
        assert_eq!(allies.common_enemy, weights.common_enemy);
        assert_eq!(allies.border, weights.border);
        assert_eq!(allies.grudge, S::ZERO);
        let foes = terms(&w, ROME, PERSIA);
        assert_eq!(foes.relation, weights.war_weariness);
        assert_eq!(foes.common_enemy, S::ZERO);
        assert_eq!(foes.border, S::ZERO, "their lands do not touch");
        assert_eq!(terms(&w, ROME, GREECE).border, weights.border);

        for _ in 0..3 {
            let mut expected = Vec::new();
            for a in powers {
                for b in powers {
                    if a != b {
                        let t = terms(&w, a, b);
                        assert_eq!(sum(&t), t.change, "{a:?} of {b:?}: {t:?}");
                        expected.push((a, b, att(&w, a, b) + t.change));
                    }
                }
            }
            w.attitudes_step();
            for (a, b, attitude) in expected {
                assert_eq!(att(&w, a, b), attitude, "{a:?} of {b:?}");
            }
        }

        // An attitude at its bound goes no further, and the change says so.
        stand(&mut w, GREECE, PERSIA, Alliance, 100);
        let held = terms(&w, GREECE, PERSIA);
        assert!(sum(&held) > held.change);
        assert_eq!(
            att(&w, GREECE, PERSIA) + held.change,
            S::from_i32(100) - weights.drift
        );

        // The rebels have no attitude to move, and a faction none of itself.
        assert_eq!(w.attitude_terms(ROME, REBELS), None);
        assert_eq!(w.attitude_terms(ROME, ROME), None);

        // The fair view: a faction reads the terms of its own pairs, both
        // ways, and of no other.
        let view = w.view(Viewer::Faction(ROME));
        for r in &view.relations {
            let mine = r.a == ROME || r.b == ROME;
            let both = r.a != REBELS && r.b != REBELS;
            assert_eq!(r.terms_ab.is_some(), mine && both, "{:?} {:?}", r.a, r.b);
            assert_eq!(r.terms_ba.is_some(), mine && both);
            if let Some(t) = r.terms_ab {
                assert_eq!(t, terms(&w, r.a, r.b));
            }
            if let Some(t) = r.terms_ba {
                assert_eq!(t, terms(&w, r.b, r.a));
            }
        }
        let all = w.view(Viewer::Debug);
        let pair = all
            .relations
            .iter()
            .find(|r| r.a == GREECE && r.b == PERSIA)
            .expect("the pair");
        assert_eq!(pair.terms_ab, Some(terms(&w, GREECE, PERSIA)));
    }

    /// T5-070: the acceptance table over the flagship's three powers
    /// (SIM-CAMP-031). For every power asked by every other, in each
    /// relation a proposal can be made from, at attitudes on both sides
    /// of the threshold: the gold that tips it is `(threshold − attitude)
    /// / offer_scale`, the offer is taken from exactly that gold on, and
    /// the view says the same. Rome, Greece and Persia are three
    /// characters, and the table is one: a character moves the attitude
    /// turn by turn (its `personality` term), never the answer to an
    /// attitude.
    #[test]
    fn the_flagships_powers_accept_by_relation_attitude_and_gold_alone() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
        let regs = Arc::new(il_data::load_roots(&[root]).expect("the flagship loads"));
        let id = |text: &str| ContentId::new(text).expect("a content id");
        let start = CampaignStart {
            map: id("rome:mediterranean"),
            seed: 1,
            humans: Vec::new(),
        };
        let mut w = CampaignWorld::new(&start, regs.clone()).expect("the campaign starts");
        w.set_engine_idle(true);
        let powers = ["rome:rome", "greece:greece", "persia:persia"]
            .map(|f| w.faction_of(&id(f)).expect("a power of the flagship"));
        let character = |f: FactionId| {
            regs.factions
                .get(w.factions[usize::from(f.0)].content)
                .diplomacy_personality
                .clone()
        };
        assert_ne!(character(powers[0]), character(powers[1]));
        assert_ne!(character(powers[1]), character(powers[2]));
        assert_ne!(character(powers[0]), character(powers[2]));

        // The flagship's numbers: fifty gold buy a point of attitude.
        let rules = w.diplomacy_rules().clone();
        let t = &rules.accept_threshold;
        assert_eq!((t.peace, t.trade, t.alliance), (-45, 10, 40));
        assert_eq!(rules.offer_scale * S::from_i32(50), S::ONE);
        let table = [
            (War, ProposePeace, i32::from(t.peace)),
            (Peace, ProposeTrade, i32::from(t.trade)),
            (Trade, ProposeAlliance, i32::from(t.alliance)),
        ];
        let mut rows = 0;
        for answerer in powers {
            for proposer in powers {
                if proposer == answerer {
                    continue;
                }
                for (state, action, threshold) in table {
                    for attitude in [-100, -60, -46, -45, -44, 0, 9, 10, 11, 39, 40, 41, 100] {
                        stand(&mut w, proposer, answerer, state, attitude);
                        let tips = i64::from(threshold - attitude) * 50;
                        assert_eq!(
                            w.offer_needs(proposer, answerer),
                            [OfferNeed {
                                action,
                                accepted_now: Some(attitude >= threshold),
                                gold_needed: Some(tips),
                            }],
                            "{proposer:?} to {answerer:?}, {state:?} at {attitude}"
                        );
                        for gold in [tips - 1, tips, tips + 1, 0, -500, 500] {
                            assert_eq!(
                                w.would_accept(answerer, proposer, action, gold),
                                gold >= tips,
                                "{proposer:?} to {answerer:?}, {state:?} at {attitude}, {gold} gold"
                            );
                            rows += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(rows, 6 * 3 * 13 * 6);
    }
}
