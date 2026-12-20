//! The engine's factions on the campaign map (SIM-CAMP-050, 051; T5-026).
//!
//! In the `AiPhase` every engine faction but the rebels, in ascending id,
//! makes one decision a category (economy, army, research, diplomacy) and
//! then one for each of its armies (expansion). A decision is the best
//! pair of an action of the faction's campaign action set and a candidate
//! the action could apply to (a province, a faction, a unit, a building, a
//! technology, a regiment): every pair is scored through `il_ai::select`
//! with the inputs of that candidate, the highest score at or above its
//! action's threshold wins, the first of equals. What wins becomes the
//! command a person would give and takes the path a person's takes
//! (`carry_out`): one that is refused raises `AiCommandRejected`.
//!
//! The faction decides from what it may know (SIM-CAMP-004): its own
//! things in full, the map, the relations, the armies in the provinces it
//! sees. The defence of a province it does not see is guessed as the
//! militia of the settlement's tier.

use il_ai::InputProvider;
use il_core::{ArmyId, FactionId, ProvinceId, RngStream, S, Scalar, Turn};
use il_data::{
    ActionDef, ActionKind, AiActionSet, AiProfile, Building, BuildingEffectKind, Channel, Handle,
    InputId, Technology, TreatyName, UnitType,
};
use serde::{Deserialize, Serialize};

use crate::command::{CampaignCommandKind, DiplomacyAction};
use crate::event::CampaignEvent;
use crate::world::{CampaignWorld, Relation};

type Events = Vec<CampaignEvent>;

/// What a choice is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiSubject {
    None,
    Province(ProvinceId),
    Faction(FactionId),
    Army(ArmyId),
}

/// What a faction chose in one category at its last `AiPhase`. Kept, so
/// that two runs can be held to each other choice by choice and the debug
/// view can show why a faction did what it did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiChoice {
    pub channel: Channel,
    /// Index into the faction's campaign action set.
    pub action: u16,
    pub score: S,
    pub subject: AiSubject,
}

/// The inputs of one candidate: what is named has its value, `Constant`
/// is 1, everything else 0.
#[derive(Clone, Default)]
struct Facts(Vec<(InputId, S)>);

impl Facts {
    fn with(mut self, id: InputId, value: S) -> Self {
        self.0.push((id, value));
        self
    }
}

impl InputProvider for Facts {
    fn input(&self, id: InputId) -> S {
        if id == InputId::Constant {
            return S::ONE;
        }
        self.0
            .iter()
            .rev()
            .find(|(i, _)| *i == id)
            .map_or(S::ZERO, |(_, v)| *v)
    }
}

fn whole(v: i64) -> S {
    S::from_i32(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
}

fn flag(v: bool) -> S {
    if v { S::ONE } else { S::ZERO }
}

fn ratio(a: S, b: S) -> S {
    if b > S::ZERO {
        a / b
    } else {
        S::from_i32(1000)
    }
}

/// A candidate with what choosing it would do.
struct Candidate {
    facts: Facts,
    subject: AiSubject,
    /// The commands, in order, for each action kind that may take it.
    commands: Vec<CampaignCommandKind>,
    /// Which action may take it.
    fits: fn(&ActionKind, &Candidate) -> bool,
    /// Step of a tax change, category of a technology, treaty: what an
    /// action's own fields are held against.
    step: i8,
    category: Option<String>,
    treaty: Option<TreatyName>,
    kind: u8,
}

/// The best pair of an action of `channel` and a candidate.
fn choose<'a>(
    set: &'a AiActionSet,
    channel: Channel,
    candidates: &[Candidate],
    rng: &mut RngStream,
) -> Option<(usize, &'a ActionDef, S, usize)> {
    let mut best: Option<(usize, &ActionDef, S, usize)> = None;
    for (at, candidate) in candidates.iter().enumerate() {
        let mut eligible = |_: usize, action: &ActionDef| (candidate.fits)(&action.kind, candidate);
        if let Some(choice) = il_ai::select(
            set,
            channel,
            &mut eligible,
            &candidate.facts,
            Some(&mut *rng),
        ) && best.is_none_or(|b| choice.score > b.2)
        {
            best = Some((choice.index, choice.action, choice.score, at));
        }
    }
    best
}

/// Candidate kinds, for `fits`.
mod kind {
    pub const ATTACK: u8 = 0;
    pub const DEFEND: u8 = 1;
    pub const MERGE: u8 = 2;
    pub const RECRUIT: u8 = 3;
    pub const DISBAND: u8 = 4;
    pub const BUILD: u8 = 5;
    pub const TAX: u8 = 6;
    pub const RESEARCH: u8 = 7;
    pub const WAR: u8 = 8;
    pub const TRADE: u8 = 9;
    pub const ALLIANCE: u8 = 10;
    pub const PEACE: u8 = 11;
    pub const BREAK: u8 = 12;
}

fn fits(action: &ActionKind, c: &Candidate) -> bool {
    match action {
        ActionKind::AttackProvince => c.kind == kind::ATTACK,
        ActionKind::DefendProvince => c.kind == kind::DEFEND,
        ActionKind::MergeArmies => c.kind == kind::MERGE,
        ActionKind::Recruit => c.kind == kind::RECRUIT,
        ActionKind::Disband => c.kind == kind::DISBAND,
        ActionKind::Build => c.kind == kind::BUILD,
        ActionKind::SetTax { step } => c.kind == kind::TAX && *step == c.step,
        ActionKind::ResearchCategory { category } => {
            c.kind == kind::RESEARCH && (category.is_none() || *category == c.category)
        }
        ActionKind::DeclareWar => c.kind == kind::WAR,
        ActionKind::ProposeTrade => c.kind == kind::TRADE,
        ActionKind::ProposeAlliance => c.kind == kind::ALLIANCE,
        ActionKind::ProposePeace => c.kind == kind::PEACE,
        ActionKind::BreakTreaty { treaty } => c.kind == kind::BREAK && Some(*treaty) == c.treaty,
        _ => false,
    }
}

fn candidate(kind: u8, facts: Facts, subject: AiSubject) -> Candidate {
    Candidate {
        facts,
        subject,
        commands: Vec::new(),
        fits,
        step: 0,
        category: None,
        treaty: None,
        kind,
    }
}

impl CampaignWorld {
    /// What each faction chose at its last `AiPhase`, by faction id; empty
    /// for a faction that is played, the rebels and one that has no
    /// campaign AI.
    pub fn ai_choices(&self, faction: FactionId) -> &[AiChoice] {
        self.ai_choices
            .get(usize::from(faction.0))
            .map_or(&[], Vec::as_slice)
    }

    /// From now on the engine's factions give no orders of their own
    /// (`true`) or give them again (`false`). They answer offers either
    /// way. For a test of one rule and a turn summed by hand, where what
    /// the other factions choose to do would be in the way; part of the
    /// state, so hashed and snapshotted.
    pub fn set_engine_idle(&mut self, idle: bool) {
        self.engine_idle = idle;
    }

    pub fn engine_idle(&self) -> bool {
        self.engine_idle
    }

    /// The faction's profile and its campaign action set, when it has both.
    pub(crate) fn ai_of(&self, faction: FactionId) -> Option<(&AiProfile, &AiActionSet)> {
        let content = self.factions[usize::from(faction.0)].content;
        let profile = self
            .regs
            .ai_profiles
            .get(self.regs.factions.get(content).ai_profile_handle?);
        profile.campaign.as_ref()?;
        Some((profile, self.regs.ai_action_sets.get(profile.campaign_set?)))
    }

    /// The turn each war began and what it has cost, kept for the
    /// factions' decisions: a pair found at war is noted from this turn
    /// on, a pair found at peace forgets its war.
    fn note_wars(&mut self) {
        let n = self.relations.n;
        for a in 0..n {
            for b in 0..n {
                let at = a * n + b;
                if self.relations.state[at] == Relation::War {
                    if self.relations.war_since[at].is_none() {
                        self.relations.war_since[at] = Some(self.turn);
                    }
                } else {
                    self.relations.war_since[at] = None;
                    self.relations.war_taken[at] = 0;
                }
            }
        }
    }

    fn my_regiments_at(&self, me: FactionId, province: ProvinceId) -> usize {
        self.armies
            .values()
            .filter(|a| a.faction == me && a.province == province)
            .map(|a| a.regiments.len())
            .sum()
    }

    /// The regiments the faction keeps standing in a province of its own:
    /// the profile's `min_garrison`, or what keeps its public order from
    /// going negative, whichever is more (SIM-CAMP-051).
    pub fn ai_floor(&self, province: ProvinceId, min_garrison: u8) -> u16 {
        let terms = self.order_terms(province);
        let owner = self.provinces[usize::from(province.0)].owner;
        let standing: usize = self
            .armies
            .values()
            .filter(|a| a.province == province && self.relations.friendly(a.faction, owner))
            .map(|a| a.regiments.len())
            .sum();
        let walls = i32::from(terms.garrison_regiments) - standing as i32;
        let unrest = i32::from(self.rules().garrison_unrest).max(1);
        let other = terms.base + terms.effects + terms.tax + terms.capture;
        // The most regiments it may lack with its order still at zero.
        let may_lack = if other < 0 { 0 } else { other / unrest };
        let needed = (i32::from(terms.garrison_wanted) - may_lack - walls).max(0);
        u16::try_from(needed)
            .unwrap_or(0)
            .max(u16::from(min_garrison))
    }

    /// Public order of an own province at the turn's end if its tax were
    /// `level`.
    fn order_at_tax(&self, province: ProvinceId, level: u8) -> i32 {
        let terms = self.order_terms(province);
        let unrest = &self.rules().tax_unrest;
        (terms.total - terms.tax - i32::from(unrest[usize::from(level.min(2))])).clamp(-100, 100)
    }

    fn borders(&self, me: FactionId, other: FactionId) -> bool {
        self.provinces.iter().any(|p| {
            p.owner == me
                && self.map().provinces[usize::from(p.id.0)]
                    .neighbours
                    .iter()
                    .any(|e| self.provinces[usize::from(e.to)].owner == other)
        })
    }

    /// The defence, in regiments, the faction sees or guesses in a
    /// province that is not friendly to it.
    fn seen_defence(&self, me: FactionId, province: ProvinceId) -> u16 {
        let tier = self.map().provinces[usize::from(province.0)]
            .settlement
            .tier;
        let militia = u16::from(self.rules().garrison_per_tier[usize::from(tier.clamp(1, 3)) - 1]);
        if !self.sees_province(me, province) {
            return militia;
        }
        let owner = self.provinces[usize::from(province.0)].owner;
        let armies: usize = self
            .armies
            .values()
            .filter(|a| a.province == province && self.relations.friendly(a.faction, owner))
            .map(|a| a.regiments.len())
            .sum();
        militia.saturating_add(u16::try_from(armies).unwrap_or(u16::MAX))
    }

    /// `ArmyShortfall`: the floors of every province and a field army,
    /// less the regiments the faction has and trains.
    fn army_shortfall(&self, me: FactionId, profile: &AiProfile) -> i64 {
        let campaign = profile.campaign.as_ref().expect("checked by ai_of");
        let mut floors = 0i64;
        let mut training = 0i64;
        let mut strongest = 1u16;
        for p in self.provinces.iter().filter(|p| p.owner == me) {
            floors += i64::from(self.ai_floor(p.id, campaign.min_garrison));
            training += p.recruiting.len() as i64;
            for edge in &self.map().provinces[usize::from(p.id.0)].neighbours {
                let other = ProvinceId(edge.to);
                if !self.province_friendly_to(other, me) {
                    strongest = strongest.max(self.seen_defence(me, other));
                }
            }
        }
        let wanted = campaign.army_strength_target * S::from_i32(i32::from(strongest));
        let field =
            (wanted.floor_i32() + i32::from(S::from_i32(wanted.floor_i32()) < wanted)).max(1);
        let have: usize = self
            .armies
            .values()
            .filter(|a| a.faction == me)
            .map(|a| a.regiments.len())
            .sum();
        floors + i64::from(field) - have as i64 - training
    }

    /// What every candidate of the faction shares.
    fn faction_facts(&self, me: FactionId, profile: &AiProfile) -> Facts {
        let content = self.factions[usize::from(me.0)].content;
        let p = &self.regs.factions.get(content).diplomacy_personality;
        let budget = self.budget(me);
        let wars = self
            .factions
            .iter()
            .filter(|f| {
                !f.rebels && !f.destroyed && self.relations.state(me, f.id) == Relation::War
            })
            .count();
        Facts::default()
            .with(InputId::CampaignAggression, p.aggression)
            .with(InputId::Expansionism, p.expansionism)
            .with(InputId::Greed, p.greed)
            .with(InputId::Loyalty, p.loyalty)
            .with(
                InputId::InDebt,
                flag(budget.net() < 0 || self.factions[usize::from(me.0)].treasury < 0),
            )
            .with(InputId::WarsNow, whole(wars as i64))
            .with(
                InputId::ArmyShortfall,
                whole(self.army_shortfall(me, profile).max(0)),
            )
    }

    /// The faction's net income were one regiment of `unit` added.
    fn net_with_regiment(&self, me: FactionId, unit: Handle<UnitType>) -> i64 {
        let mut what_if = self.clone();
        if let Some(army) = what_if.armies.values_mut().find(|a| a.faction == me) {
            army.regiments.push(crate::world::CampaignRegiment {
                id: u32::MAX,
                unit,
                count: 0,
                experience_points: 0,
            });
            what_if.budget(me).net()
        } else {
            self.budget(me).net() - i64::from(self.regs.units.get(unit).upkeep)
        }
    }

    /// The faction's net income were `building` standing in `province`.
    fn net_with_building(&self, province: ProvinceId, building: Handle<Building>) -> i64 {
        let me = self.provinces[usize::from(province.0)].owner;
        let mut what_if = self.clone();
        let chain = &self.regs.buildings.get(building).chain;
        let state = &mut what_if.provinces[usize::from(province.0)];
        state
            .buildings
            .retain(|b| self.regs.buildings.get(*b).chain != *chain);
        state.buildings.push(building);
        what_if.budget(me).net()
    }

    fn building_worth(&self, province: ProvinceId, building: Handle<Building>) -> S {
        let def = self.regs.buildings.get(building);
        let me = self.provinces[usize::from(province.0)].owner;
        let has = |kind| def.effect(kind).is_some();
        let on_border = self.map().provinces[usize::from(province.0)]
            .neighbours
            .iter()
            .any(|e| !self.province_friendly_to(ProvinceId(e.to), me));
        let tier_up = def
            .effect(BuildingEffectKind::RecruitTier)
            .is_some_and(|v| v.floor_i32() > i32::from(self.recruit_tier(province)));
        let wanted = has(BuildingEffectKind::Research)
            || has(BuildingEffectKind::BattleMorale)
            || tier_up
            || (has(BuildingEffectKind::PublicOrder) && self.order_terms(province).total < 10)
            || (has(BuildingEffectKind::Garrison) && on_border);
        if wanted {
            S::ONE
        } else {
            S::from_i32(3) / S::from_i32(10)
        }
    }

    // ------------------------------------------------------------ economy

    fn economy_candidates(&self, me: FactionId, common: &Facts) -> Vec<Candidate> {
        let faction = &self.factions[usize::from(me.0)];
        let net = self.budget(me).net();
        let mut found = Vec::new();
        for p in self.provinces.iter().filter(|p| p.owner == me) {
            let now = self.order_terms(p.id).total;
            // A level up, where order can bear it; a level down, where
            // order is below zero.
            if p.tax_level < 2 && self.order_at_tax(p.id, p.tax_level + 1) >= 0 {
                let mut c = candidate(kind::TAX, common.clone(), AiSubject::Province(p.id));
                c.step = 1;
                c.commands.push(CampaignCommandKind::SetTax {
                    province: p.id,
                    level: p.tax_level + 1,
                });
                found.push(c);
            }
            if p.tax_level > 0 && now < 0 {
                let facts = common.clone().with(InputId::Unrest, whole(i64::from(-now)));
                let mut c = candidate(kind::TAX, facts, AiSubject::Province(p.id));
                c.step = -1;
                c.commands.push(CampaignCommandKind::SetTax {
                    province: p.id,
                    level: p.tax_level - 1,
                });
                found.push(c);
            }
            if faction.treasury < 0 || net < 0 {
                continue;
            }
            for building in self.buildable(p.id) {
                let def = self.regs.buildings.get(building);
                let cost = i64::from(def.cost);
                if cost > faction.treasury {
                    continue;
                }
                let after = self.net_with_building(p.id, building);
                if after < 0 {
                    continue;
                }
                let gain = after - net;
                let payback = if gain > 0 {
                    ratio(whole(cost), whole(gain))
                } else {
                    S::from_i32(1000)
                };
                let facts = common
                    .clone()
                    .with(InputId::PaybackTurns, payback)
                    .with(InputId::BuildingWorth, self.building_worth(p.id, building))
                    .with(
                        InputId::Affordable,
                        ratio(whole(faction.treasury), whole(cost.max(1))),
                    );
                let mut c = candidate(kind::BUILD, facts, AiSubject::Province(p.id));
                c.commands.push(CampaignCommandKind::Build {
                    province: p.id,
                    building,
                });
                found.push(c);
            }
        }
        found
    }

    // --------------------------------------------------------------- army

    fn army_candidates(
        &self,
        me: FactionId,
        profile: &AiProfile,
        common: &Facts,
    ) -> Vec<Candidate> {
        let campaign = profile.campaign.as_ref().expect("checked by ai_of");
        let faction = &self.factions[usize::from(me.0)];
        let net = self.budget(me).net();
        let mine: Vec<&crate::world::Army> =
            self.armies.values().filter(|a| a.faction == me).collect();
        let mut found = Vec::new();
        if faction.treasury >= 0 && net >= 0 {
            let total: usize = mine.iter().map(|a| a.regiments.len()).sum();
            for p in self.provinces.iter().filter(|p| p.owner == me) {
                if p.recruiting.len() >= usize::from(self.recruit_slots(p.id)) {
                    continue;
                }
                for unit in self.recruit_pool(p.id) {
                    let def = self.regs.units.get(unit);
                    let cost = i64::from(def.cost);
                    if cost > faction.treasury || self.net_with_regiment(me, unit) < 0 {
                        continue;
                    }
                    let wanted = campaign
                        .composition
                        .iter()
                        .find(|c| c.category == def.category)
                        .map(|c| c.fraction);
                    let need = match wanted {
                        None if campaign.composition.is_empty() => S::ONE,
                        None => S::ZERO,
                        Some(fraction) => {
                            let of_it = mine
                                .iter()
                                .flat_map(|a| a.regiments.iter())
                                .filter(|r| self.regs.units.get(r.unit).category == def.category)
                                .count();
                            let share = if total == 0 {
                                S::ZERO
                            } else {
                                whole(of_it as i64) / whole(total as i64)
                            };
                            (fraction - share).max(S::ZERO)
                        }
                    };
                    let facts = common.clone().with(InputId::CompositionNeed, need).with(
                        InputId::Affordable,
                        ratio(whole(faction.treasury), whole(cost.max(1))),
                    );
                    let mut c = candidate(kind::RECRUIT, facts, AiSubject::Province(p.id));
                    c.commands.push(CampaignCommandKind::Recruit {
                        province: p.id,
                        unit,
                    });
                    found.push(c);
                }
            }
        } else {
            // In debt it disbands, once no tax can be raised: what stands
            // beyond a province's floor, the dearest to keep first.
            let can_tax = self.provinces.iter().any(|p| {
                p.owner == me && p.tax_level < 2 && self.order_at_tax(p.id, p.tax_level + 1) >= 0
            });
            let dearest = mine
                .iter()
                .flat_map(|a| a.regiments.iter())
                .map(|r| self.regs.units.get(r.unit).upkeep)
                .max()
                .unwrap_or(0);
            if !can_tax && dearest > 0 {
                for army in &mine {
                    let own = self.provinces[usize::from(army.province.0)].owner == me;
                    let floor = if own {
                        usize::from(self.ai_floor(army.province, campaign.min_garrison))
                    } else {
                        0
                    };
                    if self.my_regiments_at(me, army.province) <= floor {
                        continue;
                    }
                    for regiment in &army.regiments {
                        let upkeep = self.regs.units.get(regiment.unit).upkeep;
                        let facts = common.clone().with(
                            InputId::UpkeepShare,
                            ratio(whole(i64::from(upkeep)), whole(i64::from(dearest))),
                        );
                        let mut c = candidate(kind::DISBAND, facts, AiSubject::Army(army.id));
                        c.commands.push(CampaignCommandKind::DisbandRegiment {
                            army: army.id,
                            regiment: regiment.id,
                        });
                        found.push(c);
                    }
                }
            }
        }
        found
    }

    // ----------------------------------------------------------- research

    fn research_candidates(&self, me: FactionId, common: &Facts) -> Vec<Candidate> {
        if self.factions[usize::from(me.0)].research.is_some() {
            return Vec::new();
        }
        self.researchable(me)
            .into_iter()
            .map(|tech: Handle<Technology>| {
                let def = self.regs.technologies.get(tech);
                let facts = common
                    .clone()
                    .with(InputId::TechCost, whole(i64::from(def.cost_turns)));
                let mut c = candidate(kind::RESEARCH, facts, AiSubject::None);
                c.category = Some(def.category.clone());
                c.commands.push(CampaignCommandKind::Research { tech });
                c
            })
            .collect()
    }

    // ---------------------------------------------------------- diplomacy

    /// The gold a turn a trade with `other` would bring as things stand.
    fn trade_gain(&self, me: FactionId, other: FactionId) -> i64 {
        let mut what_if = self.clone();
        what_if.relations.set_state(me, other, Relation::Trade);
        what_if
            .trade_income(me)
            .iter()
            .find(|(partner, _)| *partner == other)
            .map_or(0, |(_, gold)| *gold)
    }

    fn diplomacy_candidates(&self, me: FactionId, common: &Facts) -> Vec<Candidate> {
        let faction = &self.factions[usize::from(me.0)];
        let mine = self.faction_strength(me);
        let grudge = u32::from(self.diplomacy_rules().grudge_turns);
        let mut found = Vec::new();
        for other in self.factions.iter().filter(|f| f.id != me) {
            if other.rebels || other.destroyed {
                continue;
            }
            let them = other.id;
            let state = self.relations.state(me, them);
            let n = self.relations.n;
            let (to, from) = (
                usize::from(me.0) * n + usize::from(them.0),
                usize::from(them.0) * n + usize::from(me.0),
            );
            let attitude =
                (self.relations.attitude(me, them) + S::from_i32(100)) / S::from_i32(200);
            let power = ratio(mine, self.faction_strength(them));
            let facts = common
                .clone()
                .with(InputId::Attitude, attitude)
                .with(InputId::PowerRatio, power)
                .with(InputId::Borders, flag(self.borders(me, them)));
            let offered = self
                .relations
                .offers
                .iter()
                .any(|o| o.from == me && o.to == them);
            let order = |action, gold| CampaignCommandKind::Diplomacy {
                target: them,
                action,
                gold,
            };
            match state {
                Relation::War => {
                    let since = self.relations.war_since[to].unwrap_or(self.turn);
                    let (lost, won) = (
                        i64::from(self.relations.war_taken[from]),
                        i64::from(self.relations.war_taken[to]),
                    );
                    // Losing, it adds the gold it can spare: what the other
                    // asks, up to half its treasury.
                    let losing = lost > won || power < S::ONE;
                    let spare = (faction.treasury / 2).max(0);
                    let asked = self
                        .offer_needs(me, them)
                        .first()
                        .and_then(|need| need.gold_needed)
                        .unwrap_or(spare);
                    let gold = if losing { asked.clamp(0, spare) } else { 0 };
                    let taken = other.human
                        || self.would_accept(them, me, DiplomacyAction::ProposePeace, gold);
                    if !offered && taken {
                        let facts = facts
                            .clone()
                            .with(
                                InputId::WarTurns,
                                whole(i64::from(self.turn.0.saturating_sub(since.0))),
                            )
                            .with(InputId::WarLosses, whole(lost))
                            .with(InputId::WarGains, whole(won));
                        let mut c = candidate(kind::PEACE, facts, AiSubject::Faction(them));
                        c.commands.push(order(DiplomacyAction::ProposePeace, gold));
                        found.push(c);
                    }
                }
                Relation::Peace => {
                    // A war soon after a peace is a treaty broken
                    // (SIM-CAMP-030): it waits out the grudge.
                    let fresh = self
                        .relations
                        .last_war(me, them)
                        .is_some_and(|t: Turn| self.turn.0.saturating_sub(t.0) < grudge);
                    if !fresh {
                        let mut c = candidate(kind::WAR, facts.clone(), AiSubject::Faction(them));
                        c.commands.push(order(DiplomacyAction::DeclareWar, 0));
                        found.push(c);
                    }
                    let taken = other.human
                        || self.would_accept(them, me, DiplomacyAction::ProposeTrade, 0);
                    if !offered && taken {
                        let facts = facts
                            .clone()
                            .with(InputId::TradeGain, whole(self.trade_gain(me, them)));
                        let mut c = candidate(kind::TRADE, facts, AiSubject::Faction(them));
                        c.commands.push(order(DiplomacyAction::ProposeTrade, 0));
                        found.push(c);
                    }
                }
                Relation::Trade | Relation::Alliance => {
                    let mut c = candidate(kind::BREAK, facts.clone(), AiSubject::Faction(them));
                    c.treaty = Some(if state == Relation::Trade {
                        TreatyName::Trade
                    } else {
                        TreatyName::Alliance
                    });
                    c.commands.push(order(DiplomacyAction::Break, 0));
                    found.push(c);
                    let taken = other.human
                        || self.would_accept(them, me, DiplomacyAction::ProposeAlliance, 0);
                    if state == Relation::Trade && !offered && taken {
                        let mut c =
                            candidate(kind::ALLIANCE, facts.clone(), AiSubject::Faction(them));
                        c.commands.push(order(DiplomacyAction::ProposeAlliance, 0));
                        found.push(c);
                    }
                }
            }
        }
        // Only what the rules would take now.
        found.retain(|c| {
            c.commands.iter().all(|k| match k {
                CampaignCommandKind::Diplomacy {
                    target,
                    action,
                    gold,
                } => self.diplomacy_check(me, *target, *action, *gold).is_ok(),
                _ => true,
            })
        });
        found
    }

    // ---------------------------------------------------------- expansion

    /// The attacker's chance, by the formula, were `army` to fight for
    /// `province` now against what the faction sees there.
    fn attack_odds(&self, army: ArmyId, province: ProvinceId) -> S {
        let me = self.armies[&army].faction;
        let setup = if self.sees_province(me, province) {
            self.battle_at(army, province)
        } else {
            let mut guess = self.clone();
            guess
                .armies
                .retain(|_, a| a.province != province || a.faction == me);
            guess.battle_at(army, province)
        };
        setup
            .and_then(|s| crate::autoresolve::odds(&s, &self.regs))
            .map_or(S::ONE, |o| o.attacker_chance)
    }

    /// Where `army` could go, and the commands that send it. `keep` of its
    /// regiments stay behind as the province's floor, under a captain.
    fn march_candidates(
        &self,
        me: FactionId,
        army: ArmyId,
        keep: usize,
        profile: &AiProfile,
        common: &Facts,
    ) -> Vec<Candidate> {
        let campaign = profile.campaign.as_ref().expect("checked by ai_of");
        // The world as it would be with the floor split off.
        let mut split = None;
        let mut after = self.clone();
        if keep > 0 {
            let stay: Vec<u32> = self.armies[&army]
                .regiments
                .iter()
                .take(keep)
                .map(|r| r.id)
                .collect();
            let kind = CampaignCommandKind::SplitArmy {
                army,
                regiments: stay,
            };
            let command = after.command(me, kind.clone());
            if after.carry_out(&command, &mut Vec::new()).is_err() {
                return Vec::new();
            }
            split = Some(kind);
        }
        let here = after.armies[&army].province;
        let (cost, before) = after.costs_from(me, here, None);
        let path_to = |to: ProvinceId| -> Option<Vec<ProvinceId>> {
            cost[usize::from(to.0)]?;
            let mut path = Vec::new();
            let mut at = to.0;
            while ProvinceId(at) != here {
                path.push(ProvinceId(at));
                at = before[usize::from(at)]?;
            }
            path.reverse();
            Some(path)
        };
        let friendly = |p: &ProvinceId| after.province_friendly_to(*p, me);
        let send = |c: &mut Candidate, path: Vec<ProvinceId>| {
            c.commands.extend(split.clone());
            c.commands
                .push(CampaignCommandKind::MoveArmy { army, path });
        };
        let turns =
            |path: &[ProvinceId]| whole(i64::from(after.march(&after.armies[&army], path).turns));
        let size = after.armies[&army].regiments.len();
        let most = usize::from(self.rules().max_regiments_per_army);
        let mut found = Vec::new();
        for p in &after.provinces {
            if p.id == here {
                continue;
            }
            let Some(path) = path_to(p.id) else { continue };
            let (inner, _) = path.split_at(path.len() - 1);
            if !inner.iter().all(friendly) {
                continue;
            }
            let owner = &after.factions[usize::from(p.owner.0)];
            if after.relations.hostile(p.owner, me) {
                // A province of the rebels or of an enemy it sees, or one
                // it stands next to.
                if !(after.sees_province(me, p.id) || path.len() == 1) {
                    continue;
                }
                let def = &after.map().provinces[usize::from(p.id.0)];
                let value: i64 = def
                    .resources
                    .iter()
                    .map(|r| i64::from(r.value))
                    .sum::<i64>()
                    + 100 * i64::from(def.settlement.tier);
                let facts = common
                    .clone()
                    .with(InputId::ProvinceValue, whole(value))
                    .with(InputId::AttackOdds, after.attack_odds(army, p.id))
                    .with(InputId::MarchTurns, turns(&path))
                    .with(InputId::OwnerIsRebels, flag(owner.rebels));
                let mut c = candidate(kind::ATTACK, facts, AiSubject::Province(p.id));
                send(&mut c, path);
                found.push(c);
            } else if p.owner == me {
                let floor = usize::from(after.ai_floor(p.id, campaign.min_garrison));
                let standing = after.my_regiments_at(me, p.id);
                let deficit = floor.saturating_sub(standing);
                let threat = after.threat(me, p.id);
                if deficit > 0 || threat > S::ZERO {
                    let facts = common
                        .clone()
                        .with(InputId::GarrisonDeficit, whole(deficit as i64))
                        .with(InputId::Threat, threat)
                        .with(InputId::MarchTurns, turns(&path));
                    let mut c = candidate(kind::DEFEND, facts, AiSubject::Province(p.id));
                    send(&mut c, path.clone());
                    found.push(c);
                }
                // An army of its own to join: the higher id walks to the
                // lower, so that two do not pass each other.
                for other in after.armies.values() {
                    if other.faction == me
                        && other.province == p.id
                        && other.id < army
                        && other.regiments.len() + size <= most
                    {
                        let facts = common.clone().with(InputId::MarchTurns, turns(&path));
                        let mut c = candidate(kind::MERGE, facts, AiSubject::Army(other.id));
                        send(&mut c, path.clone());
                        found.push(c);
                    }
                }
            }
        }
        found
    }

    /// `Threat`: the hostile armies the faction sees next to a province
    /// of its own, over what stands in it.
    fn threat(&self, me: FactionId, province: ProvinceId) -> S {
        let strength = |a: &crate::world::Army| {
            a.regiments
                .iter()
                .map(|r| {
                    S::from_i32(i32::from(r.count)) * self.regs.units.get(r.unit).soldier_strength()
                })
                .fold(S::ZERO, |sum, v| sum + v)
        };
        let near = &self.map().provinces[usize::from(province.0)].neighbours;
        let hostile = self
            .armies
            .values()
            .filter(|a| {
                self.relations.hostile(a.faction, me)
                    && near.iter().any(|e| ProvinceId(e.to) == a.province)
                    && self.sees_province(me, a.province)
            })
            .map(strength)
            .fold(S::ZERO, |sum, v| sum + v);
        if hostile <= S::ZERO {
            return S::ZERO;
        }
        let militia = self
            .militia_unit(me)
            .map(|u| self.regs.units.get(u))
            .map_or(S::ZERO, |u| {
                S::from_i32(
                    i32::from(u.regiment_size) * i32::from(self.garrison_regiments(province)),
                ) * u.soldier_strength()
            });
        let standing = self
            .armies
            .values()
            .filter(|a| a.faction == me && a.province == province)
            .map(strength)
            .fold(militia, |sum, v| sum + v);
        ratio(hostile, standing)
    }

    // ------------------------------------------------------------- phase

    fn give(
        &mut self,
        me: FactionId,
        commands: Vec<CampaignCommandKind>,
        events: &mut Events,
    ) -> bool {
        for kind in commands {
            let command = self.command(me, kind);
            match self.carry_out(&command, events) {
                Ok(()) => self.factions[usize::from(me.0)].next_seq += 1,
                Err(reason) => {
                    events.push(CampaignEvent::AiCommandRejected {
                        faction: me,
                        reason,
                    });
                    return false;
                }
            }
        }
        true
    }

    /// One faction's `AiPhase`.
    fn ai_turn(&mut self, me: FactionId, rng: &mut RngStream, events: &mut Events) {
        let Some((profile, set)) = self.ai_of(me) else {
            return;
        };
        let (profile, set) = (profile.clone(), set.clone());
        let min_garrison = profile.campaign.as_ref().map_or(0, |c| c.min_garrison);
        let mut choices = Vec::new();
        // One decision a category, each seeing what the one before did.
        for channel in [
            Channel::Economy,
            Channel::Army,
            Channel::Research,
            Channel::Diplomacy,
        ] {
            let common = self.faction_facts(me, &profile);
            let candidates = match channel {
                Channel::Economy => self.economy_candidates(me, &common),
                Channel::Army => self.army_candidates(me, &profile, &common),
                Channel::Research => self.research_candidates(me, &common),
                _ => self.diplomacy_candidates(me, &common),
            };
            let Some((index, _, score, at)) = choose(&set, channel, &candidates, rng) else {
                continue;
            };
            let chosen = &candidates[at];
            choices.push(AiChoice {
                channel,
                action: index as u16,
                score,
                subject: chosen.subject,
            });
            self.give(me, chosen.commands.clone(), events);
        }

        // Its armies that stand together are one army.
        loop {
            let most = usize::from(self.rules().max_regiments_per_army);
            let pair = self.armies.values().find_map(|a| {
                self.armies
                    .values()
                    .find(|b| {
                        a.faction == me
                            && b.faction == me
                            && b.id > a.id
                            && b.province == a.province
                            && a.regiments.len() + b.regiments.len() <= most
                    })
                    .map(|b| (a.id, b.id))
            });
            let Some((into, from)) = pair else { break };
            if !self.give(
                me,
                vec![CampaignCommandKind::MergeArmies { into, from }],
                events,
            ) {
                break;
            }
        }

        // Then each army, in id order: what is not needed where it stands
        // goes where the best action sends it.
        let mut best: Option<AiChoice> = None;
        // The regiments already decided to stay, by province: an army
        // counts on those alone for the floor, never on one still to
        // decide or on its way out.
        let mut staying: std::collections::BTreeMap<ProvinceId, usize> =
            std::collections::BTreeMap::new();
        let mine: Vec<ArmyId> = self
            .armies
            .values()
            .filter(|a| a.faction == me)
            .map(|a| a.id)
            .collect();
        for id in mine {
            let Some(army) = self.armies.get(&id) else {
                continue;
            };
            let (here, size, marching) =
                (army.province, army.regiments.len(), !army.path.is_empty());
            let own = self.provinces[usize::from(here.0)].owner == me;
            let floor = if own {
                usize::from(self.ai_floor(here, min_garrison))
            } else {
                0
            };
            let others = staying.get(&here).copied().unwrap_or(0);
            let keep = floor.saturating_sub(others).min(size);
            let common = self.faction_facts(me, &profile);
            let candidates = if keep < size {
                self.march_candidates(me, id, keep, &profile, &common)
            } else {
                Vec::new()
            };
            let chosen = choose(&set, Channel::Expansion, &candidates, rng);
            *staying.entry(here).or_insert(0) += if chosen.is_some() { keep } else { size };
            match chosen {
                Some((index, _, score, at)) => {
                    let chosen = &candidates[at];
                    if best.as_ref().is_none_or(|b| score > b.score) {
                        best = Some(AiChoice {
                            channel: Channel::Expansion,
                            action: index as u16,
                            score,
                            subject: chosen.subject,
                        });
                    }
                    self.give(me, chosen.commands.clone(), events);
                }
                // Nowhere to go: it halts where it stands.
                None if marching => {
                    self.give(
                        me,
                        vec![CampaignCommandKind::MoveArmy {
                            army: id,
                            path: Vec::new(),
                        }],
                        events,
                    );
                }
                None => {}
            }
        }
        choices.extend(best);
        let at = usize::from(me.0);
        if self.ai_choices.len() <= at {
            self.ai_choices.resize(at + 1, Vec::new());
        }
        self.ai_choices[at] = choices;
    }
}

/// The `AiPhase` (SIM-CAMP-050): every engine faction but the rebels, in
/// ascending id.
pub(crate) fn ai_phase(world: &mut CampaignWorld, events: &mut Events) {
    world.note_wars();
    if world.engine_idle {
        return;
    }
    let mut rng = world.rng.ai.clone();
    let n = world.factions.len();
    world.ai_choices.resize(n, Vec::new());
    for at in 0..n {
        let faction = &world.factions[at];
        let me = faction.id;
        if faction.human || faction.rebels || faction.destroyed {
            world.ai_choices[at].clear();
            continue;
        }
        world.ai_turn(me, &mut rng, events);
    }
    world.rng.ai = rng;
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use il_core::Turn;
    use il_data::{ContentId, Registries};

    use super::*;
    use crate::command::DiplomacyAction::{Break, ProposePeace};
    use crate::economy::tests::{self as shared, GREECE, PERSIA, REBELS, ROME};
    use crate::event::TreatyKind;
    use crate::world::{CampaignRegiment, CampaignStart};

    fn id(text: &str) -> ContentId {
        ContentId::new(text).expect("a content id")
    }

    fn loaded(test_mod: &str) -> Arc<Registries> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let roots = [root.join("game"), root.join("tests/mods").join(test_mod)];
        Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test mod"))
    }

    /// The marches (T5-021): seven provinces in a row, Rome at war with
    /// Greece and Persia, who are allies; the three powers of the plain
    /// character there. Every faction is the engine's, and it plays.
    fn marches() -> CampaignWorld {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        let regs = Arc::clone(REGS.get_or_init(|| loaded("campaign_marches")));
        let start = CampaignStart {
            map: id("cm:marches"),
            seed: 1,
            humans: Vec::new(),
        };
        CampaignWorld::new(&start, regs).expect("the campaign starts")
    }

    fn thirty(seed: u64) -> CampaignWorld {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        let regs = Arc::clone(REGS.get_or_init(|| loaded("campaign_30")));
        let start = CampaignStart {
            map: id("c30:generated"),
            seed,
            humans: Vec::new(),
        };
        CampaignWorld::new(&start, regs).expect("the campaign starts")
    }

    /// The flagship's campaign with the engine on every side, playing.
    fn flagship() -> CampaignWorld {
        let mut w = shared::world_of("rome:mediterranean", &[]);
        w.set_engine_idle(false);
        w
    }

    fn phase(w: &mut CampaignWorld) -> Events {
        let mut events = Vec::new();
        ai_phase(w, &mut events);
        events
    }

    /// The name of what `faction` chose in `channel` at the last phase.
    fn chose(
        w: &CampaignWorld,
        faction: FactionId,
        channel: Channel,
    ) -> Option<(String, AiSubject)> {
        let (_, set) = w.ai_of(faction)?;
        w.ai_choices(faction)
            .iter()
            .find(|c| c.channel == channel)
            .map(|c| (set.actions[usize::from(c.action)].name.clone(), c.subject))
    }

    fn stand(w: &mut CampaignWorld, a: FactionId, b: FactionId, state: Relation, attitude: i32) {
        w.relations.set_state(a, b, state);
        for at in [w.relations.at(a, b), w.relations.at(b, a)] {
            w.relations.attitude[at] = S::from_i32(attitude);
        }
    }

    fn rejected(events: &[CampaignEvent]) -> Vec<&CampaignEvent> {
        events
            .iter()
            .filter(|e| matches!(e, CampaignEvent::AiCommandRejected { .. }))
            .collect()
    }

    /// T5-026's Done when: thirty powers and the rebels play a hundred
    /// turns; a war is declared, a technology researched, a building
    /// completed and a province captured; no faction gives itself a
    /// command the rules refuse; and a second run from the same start
    /// makes the same choices, turn by turn.
    #[test]
    fn thirty_factions_play_a_hundred_turns_and_a_second_run_chooses_alike() {
        let (mut a, mut b) = (thirty(30), thirty(30));
        let n = a.factions.len();
        assert_eq!(n, 31);
        let (mut wars, mut techs, mut buildings, mut captures) = (0, 0, 0, 0);
        let mut chosen = 0usize;
        for turn in 0..100 {
            let events = a.end_turn().events;
            let again = b.end_turn().events;
            assert_eq!(a.turn(), Turn(turn + 1), "no battle waits for a person");
            assert_eq!(
                rejected(&events),
                Vec::<&CampaignEvent>::new(),
                "turn {turn}"
            );
            for f in 0..n {
                let f = FactionId(f as u8);
                assert_eq!(
                    a.ai_choices(f),
                    b.ai_choices(f),
                    "turn {turn}, faction {f:?}"
                );
                chosen += a.ai_choices(f).len();
            }
            assert_eq!(events, again, "turn {turn}");
            assert_eq!(a.hash(), b.hash(), "turn {turn}");
            for event in &events {
                match event {
                    CampaignEvent::WarDeclared { .. } => wars += 1,
                    CampaignEvent::TechResearched { .. } => techs += 1,
                    CampaignEvent::BuildingCompleted { .. } => buildings += 1,
                    CampaignEvent::ProvinceCaptured { .. } => captures += 1,
                    _ => {}
                }
            }
        }
        assert!(
            wars >= 1 && techs >= 1 && buildings >= 1 && captures >= 1,
            "wars {wars}, technologies {techs}, buildings {buildings}, captures {captures}"
        );
        assert!(chosen > 1000, "{chosen} choices in a hundred turns");
        // Another seed plays another campaign: the map's start is the
        // same, so it is the choices' noise and the battles that differ.
        let mut other = thirty(31);
        for _ in 0..30 {
            other.end_turn();
        }
        let mut same = thirty(30);
        for _ in 0..30 {
            same.end_turn();
        }
        assert_ne!(other.hash(), same.hash());
    }

    /// The choices are state: a snapshot carries them, and the world that
    /// comes back plays on as the first does.
    #[test]
    fn the_choices_are_snapshotted_and_a_restored_world_plays_on_alike() {
        let mut w = flagship();
        for _ in 0..3 {
            w.end_turn();
        }
        assert!(!w.ai_choices(GREECE).is_empty());
        let mut back =
            CampaignWorld::restore(&w.snapshot(), Arc::clone(&w.regs)).expect("restores");
        assert_eq!(back.hash(), w.hash());
        for f in [ROME, GREECE, PERSIA, REBELS] {
            assert_eq!(back.ai_choices(f), w.ai_choices(f));
        }
        for _ in 0..3 {
            assert_eq!(back.end_turn().events, w.end_turn().events);
        }
        assert_eq!(back.hash(), w.hash());
    }

    /// Who decides: every engine faction but the rebels. A played faction
    /// decides nothing, and with the engine idle nobody does.
    #[test]
    fn a_played_faction_and_the_rebels_decide_nothing() {
        let mut w = shared::world_of("rome:mediterranean", &["rome:rome"]);
        w.set_engine_idle(false);
        let events = shared::end_turn(&mut w);
        assert!(w.ai_choices(ROME).is_empty());
        assert!(w.ai_choices(REBELS).is_empty());
        assert!(!w.ai_choices(GREECE).is_empty() && !w.ai_choices(PERSIA).is_empty());
        assert!(rejected(&events).is_empty());
        // A command sent from outside for an engine faction is refused
        // as before: the engine alone orders for it.
        let command = w.command(GREECE, CampaignCommandKind::EndTurn);
        assert!(w.apply(&command).is_err());

        let mut idle = shared::world_of("rome:mediterranean", &["rome:rome"]);
        assert!(idle.engine_idle());
        shared::end_turn(&mut idle);
        assert!(idle.ai_choices(GREECE).is_empty());
        assert!(idle.armies.values().all(|a| a.path.is_empty()));
    }

    /// Decision of 2026-12-16: in debt a faction neither recruits nor
    /// builds; it raises the tax where public order can bear it, and only
    /// then disbands what stands beyond a province's floor, the dearest to
    /// keep first.
    #[test]
    fn a_faction_in_debt_raises_its_taxes_and_then_disbands_the_dearest() {
        let mut w = marches();
        let roma = w.province_of("roma").expect("a province of the map");
        // A regiment dearer to keep than the hastati, in the capital.
        let principes = w.regs.units.lookup(&id("rome:principes")).expect("a unit");
        let dear = w.next_regiment;
        w.next_regiment += 1;
        w.armies
            .values_mut()
            .find(|a| a.faction == ROME && a.province == roma)
            .expect("an army in the capital")
            .regiments
            .push(CampaignRegiment {
                id: dear,
                unit: principes,
                count: 120,
                experience_points: 0,
            });
        w.factions[usize::from(ROME.0)].treasury = -5000;
        let mine = |w: &CampaignWorld| -> Vec<ProvinceId> {
            w.provinces
                .iter()
                .filter(|p| p.owner == ROME)
                .map(|p| p.id)
                .collect()
        };
        let floors: Vec<(ProvinceId, usize)> = mine(&w)
            .into_iter()
            .map(|p| {
                (
                    p,
                    usize::from(w.ai_floor(p, 1)).min(w.my_regiments_at(ROME, p)),
                )
            })
            .collect();
        let can_tax = |w: &CampaignWorld| {
            mine(w).into_iter().any(|p| {
                let level = w.provinces[usize::from(p.0)].tax_level;
                level < 2 && w.order_at_tax(p, level + 1) >= 0
            })
        };
        assert!(can_tax(&w), "the map leaves Rome a tax to raise");

        let mut disbanded = Vec::new();
        let mut raised = 0;
        for _ in 0..16 {
            let could = can_tax(&w);
            let events = phase(&mut w);
            assert!(rejected(&events).is_empty());
            let gone: Vec<u32> = events
                .iter()
                .filter_map(|e| match e {
                    CampaignEvent::RegimentDisbanded {
                        faction, regiment, ..
                    } if *faction == ROME => Some(*regiment),
                    _ => None,
                })
                .collect();
            if could {
                // The tax first; nothing is disbanded while another can
                // still rise after it.
                assert_eq!(
                    chose(&w, ROME, Channel::Economy).map(|c| c.0).as_deref(),
                    Some("raise_tax_in_debt")
                );
                assert!(gone.is_empty() || !can_tax(&w));
                raised += 1;
            }
            disbanded.extend(gone);
            // In debt it neither recruits nor builds.
            for p in mine(&w) {
                let state = &w.provinces[usize::from(p.0)];
                assert!(state.recruiting.is_empty() && state.construction.is_none());
            }
        }
        assert!(raised >= 1);
        assert_eq!(
            disbanded.first(),
            Some(&dear),
            "the dearest to keep goes first"
        );
        assert!(disbanded.len() >= 2, "{disbanded:?}");
        // And it stops at each province's floor.
        for (province, floor) in floors {
            assert!(w.my_regiments_at(ROME, province) >= floor, "{province:?}");
        }
        assert_eq!(
            chose(&w, ROME, Channel::Army),
            None,
            "nothing is left to disband"
        );
    }

    /// Decision of 2026-12-16: a faction that has lost a province in a
    /// war proposes peace and adds gold it can spare, as much as the
    /// other asks; the other answers by the acceptance rule.
    #[test]
    fn a_faction_losing_ground_sues_for_peace_with_gold() {
        // Nothing lost: Greece does not sue for it.
        let mut calm = marches();
        phase(&mut calm);
        let first = chose(&calm, GREECE, Channel::Diplomacy).map(|c| c.0);
        assert_ne!(first.as_deref(), Some("sue_for_peace_losing"));

        let mut w = marches();
        let taken = w.relations.at(ROME, GREECE);
        w.relations.war_taken[taken] = 2;
        // Rich enough that what it builds and recruits first leaves the gold.
        w.factions[usize::from(GREECE.0)].treasury = 20_000;
        let treasury = w.factions[usize::from(GREECE.0)].treasury;
        let asked = w.offer_needs(GREECE, ROME)[0]
            .gold_needed
            .expect("an engine faction has a price");
        assert!(asked > 0, "Rome would not make peace for nothing: {asked}");
        let events = phase(&mut w);
        assert!(rejected(&events).is_empty());
        assert_eq!(
            chose(&w, GREECE, Channel::Diplomacy),
            Some(("sue_for_peace_losing".to_string(), AiSubject::Faction(ROME)))
        );
        assert_eq!(w.relations.war_since(GREECE, ROME), Some(Turn(0)));
        let order = w
            .diplomacy_queue
            .iter()
            .find(|o| o.faction == GREECE)
            .expect("Greece ordered it")
            .clone();
        assert_eq!((order.target, order.action), (ROME, ProposePeace));
        assert_eq!(order.gold, asked);
        assert!(order.gold <= treasury / 2, "what it can spare");
        // Rome takes it, the gold changes hands, and the war is over
        // between the two.
        let before = w.factions[usize::from(GREECE.0)].treasury;
        let mut events = Vec::new();
        w.apply_diplomacy(&mut events);
        assert!(events.iter().any(|e| matches!(
            e,
            CampaignEvent::TreatySigned {
                kind: TreatyKind::Peace,
                ..
            }
        )));
        assert_eq!(w.relations.state(ROME, GREECE), Relation::Peace);
        assert_eq!(w.factions[usize::from(GREECE.0)].treasury, before - asked);
        // The war forgotten, its count goes with it at the next phase.
        phase(&mut w);
        assert_eq!(w.relations.war_since(GREECE, ROME), None);
        assert_eq!(w.relations.war_taken(ROME, GREECE), 0);
    }

    /// Decision of 2026-12-16, in the world: at the plain character (a
    /// loyalty of 0.5) a faction drops a trade partner it dislikes and far
    /// outmatches, keeps one it does not dislike, and never betrays an
    /// ally.
    #[test]
    fn a_trade_partner_disliked_and_outmatched_is_dropped_and_an_ally_is_not() {
        let world = |state: Relation, attitude: i32| {
            let mut w = marches();
            // Rome out of it, and Persia without an army: Greece far
            // outmatches it.
            w.factions[usize::from(ROME.0)].destroyed = true;
            w.armies.retain(|_, a| a.faction != PERSIA);
            stand(&mut w, GREECE, PERSIA, state, attitude);
            let events = phase(&mut w);
            assert!(rejected(&events).is_empty());
            w
        };
        let w = world(Relation::Trade, -80);
        assert_eq!(
            chose(&w, GREECE, Channel::Diplomacy),
            Some(("break_trade".to_string(), AiSubject::Faction(PERSIA)))
        );
        assert!(
            w.diplomacy_queue
                .iter()
                .any(|o| o.faction == GREECE && o.target == PERSIA && o.action == Break)
        );
        let w = world(Relation::Trade, 20);
        assert!(w.diplomacy_queue.iter().all(|o| o.action != Break));
        let w = world(Relation::Alliance, -80);
        assert!(w.diplomacy_queue.iter().all(|o| o.action != Break));
    }

    /// The same decision in the flagship's numbers: loyalty alone moves a
    /// faction from never breaking a treaty to betraying an ally.
    #[test]
    fn the_flagships_action_set_makes_loyalty_decide_who_breaks_a_treaty() {
        let w = flagship();
        let set = w.regs.ai_action_sets.get(
            w.regs
                .ai_action_sets
                .lookup(&id("rome:campaign_default"))
                .expect("the set"),
        );
        let action = |name: &str| {
            set.actions
                .iter()
                .find(|a| a.name == name)
                .unwrap_or_else(|| panic!("the action {name}"))
        };
        // A partner on the border, disliked (-80) and outmatched four to one.
        let facts = |loyalty: i32| {
            Facts::default()
                .with(InputId::Borders, S::ONE)
                .with(InputId::Attitude, S::from_i32(10) / S::from_i32(100))
                .with(InputId::PowerRatio, S::from_i32(4))
                .with(InputId::Loyalty, S::from_i32(loyalty) / S::from_i32(100))
        };
        let breaks = |name: &str, loyalty: i32| {
            let a = action(name);
            il_ai::score(a, &facts(loyalty), None) >= a.threshold
        };
        // Greece's loyalty, the plain one, Persia's, and a traitor's.
        assert!(!breaks("break_trade", 85) && !breaks("break_alliance", 85));
        assert!(breaks("break_trade", 50) && !breaks("break_alliance", 50));
        assert!(breaks("break_trade", 30) && !breaks("break_alliance", 30));
        assert!(breaks("break_trade", 15) && breaks("break_alliance", 15));
        // Liked, the partner is kept at any loyalty; a match for it, at
        // the plain one.
        let liked = facts(15).with(InputId::Attitude, S::from_i32(70) / S::from_i32(100));
        let matched = facts(50).with(InputId::PowerRatio, S::ONE);
        for name in ["break_trade", "break_alliance"] {
            let a = action(name);
            assert!(il_ai::score(a, &liked, None) < a.threshold, "{name}");
            assert!(il_ai::score(a, &matched, None) < a.threshold, "{name}");
        }
    }

    /// SIM-CAMP-051: no army leaves a province of its faction below the
    /// floor, the greater of the profile's `min_garrison` and what keeps
    /// the province's public order from going negative. Thirty turns of
    /// the flagship, every power, every province, each AiPhase.
    #[test]
    fn no_army_marches_off_and_leaves_its_province_below_the_floor() {
        let mut w = flagship();
        let mut marches_seen = 0;
        for turn in 0..30 {
            // The phase as the turn will play it, on a copy.
            let mut after = w.clone();
            let events = phase(&mut after);
            assert!(rejected(&events).is_empty(), "turn {turn}");
            for faction in [ROME, GREECE, PERSIA] {
                let Some((profile, _)) = after.ai_of(faction) else {
                    panic!("the powers have a campaign AI");
                };
                let min = profile
                    .campaign
                    .as_ref()
                    .expect("checked by ai_of")
                    .min_garrison;
                for p in after.provinces.iter().filter(|p| p.owner == faction) {
                    let here = |a: &&crate::world::Army| a.faction == faction && a.province == p.id;
                    let all: usize = after
                        .armies
                        .values()
                        .filter(here)
                        .map(|a| a.regiments.len())
                        .sum();
                    let staying: usize = after
                        .armies
                        .values()
                        .filter(here)
                        .filter(|a| a.path.is_empty())
                        .map(|a| a.regiments.len())
                        .sum();
                    marches_seen += usize::from(staying < all);
                    let floor = usize::from(after.ai_floor(p.id, min));
                    assert!(
                        staying >= floor.min(all),
                        "turn {turn}: {faction:?} leaves {staying} of {all} in {:?}, floor {floor}",
                        p.id
                    );
                }
            }
            w.end_turn();
        }
        assert!(marches_seen > 10, "armies did march: {marches_seen}");
    }
}
