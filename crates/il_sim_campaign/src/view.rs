//! What may be known of a campaign (SIM-CAMP-004, TDD §9).
//!
//! `view(Viewer::Faction(f))` is what `f` may know, the fair view: the
//! whole map with every owner, the state between every pair of factions,
//! its own things in full, the armies it sees and what others think of it.
//! `view(Viewer::Debug)` holds everything. The engine's campaign AI is
//! given only the fair view of its own faction, and the play protocol and
//! the window draw from the same struct.
//!
//! A row carries what everyone knows, and an `own` part that is `None`
//! where the viewer may not know it: so a fair view cannot hold a number
//! it should not, whatever reads it.

use il_core::{ArmyId, BattleId, FactionId, ProvinceId, S, Turn};
use il_data::ContentId;
use il_sim_battle::Weather;
use serde::{Deserialize, Serialize};

use crate::command::DiplomacyAction;
use crate::diplomacy::{AttitudeTerms, OfferNeed};
use crate::economy::{Budget, ProvinceIncome};
use crate::order::OrderTerms;
use crate::phase::{TurnPhase, Waiting};
use crate::world::{CampaignWorld, Relation};

/// Whose eyes a view is taken through.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Viewer {
    Faction(FactionId),
    Debug,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactionOwnView {
    pub treasury: i64,
    /// The technology being researched and the points gathered.
    pub research: Option<(ContentId, u16)>,
    pub known: Vec<ContentId>,
    /// What the next TurnEnd pays and costs it as things stand
    /// (SIM-CAMP-020, 021).
    pub budget: Budget,
    /// The points its research gains at a TurnEnd (SIM-CAMP-040).
    pub research_points: u16,
    /// The technologies a `Research` of it would be taken for now.
    pub researchable: Vec<ContentId>,
    /// The sequence number its next command carries.
    pub next_seq: u32,
    pub ended: bool,
    /// Its `Diplomacy` orders that wait for Resolution, in the order
    /// given; `WithdrawDiplomacy` takes those toward one faction back
    /// (T5-034).
    pub ordered: Vec<OrderedView>,
}

/// A `Diplomacy` order that waits for the turn's Resolution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderedView {
    pub target: FactionId,
    pub action: DiplomacyAction,
    pub gold: i64,
}

/// What an engine faction chose in one category at its last `AiPhase`
/// (SIM-CAMP-050): the debug view alone has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiChoiceView {
    pub channel: il_data::Channel,
    /// The action's name in the faction's campaign action set.
    pub action: String,
    pub score: S,
    pub subject: crate::ai::AiSubject,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FactionView {
    pub id: FactionId,
    pub content: ContentId,
    pub human: bool,
    pub rebels: bool,
    pub destroyed: bool,
    /// How many provinces it owns: owners are known to all.
    pub provinces: u16,
    pub own: Option<FactionOwnView>,
    /// Its choices at the last `AiPhase`, in the order it made them; empty
    /// in every fair view.
    pub ai: Vec<AiChoiceView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvinceOwnView {
    pub population: u32,
    pub tax_level: u8,
    pub public_order: i16,
    pub buildings: Vec<ContentId>,
    pub construction: Option<(ContentId, u16)>,
    pub recruiting: Vec<(ContentId, u16)>,
    /// The construction was ordered this turn: `CancelBuild` still calls
    /// it off, with its gold back (T5-033).
    #[serde(default)]
    pub can_cancel_construction: bool,
    /// For each of `recruiting`, in its order: ordered this turn, so
    /// `CancelRecruit` with its place still calls it off (T5-033).
    #[serde(default)]
    pub can_cancel_recruiting: Vec<bool>,
    pub unrest_turns: u8,
    pub captured_turn: Option<Turn>,
    /// What it pays its owner at the next TurnEnd as things stand.
    pub income: ProvinceIncome,
    /// What its population changes by at the next TurnEnd.
    pub growth: i64,
    /// Its public order as the next TurnEnd would set it, term by term.
    pub order: OrderTerms,
    /// The buildings its owner may order there now.
    pub buildable: Vec<ContentId>,
    /// The unit types its owner may recruit there (SIM-CAMP-041).
    pub recruit_pool: Vec<ContentId>,
    /// The recruitments it could still take on now.
    pub recruit_slots_free: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvinceView {
    pub id: ProvinceId,
    /// Its id in the map file, where its outline, terrain, goods,
    /// settlement and edges are.
    pub name: String,
    pub owner: FactionId,
    /// Whether the viewer sees what stands in the province (SIM-CAMP-004):
    /// its own, an ally's, or one next to those. Armies are listed only
    /// where this holds, so an empty province out of sight is not known
    /// to be empty. True of every province in the debug view.
    #[serde(default = "yes")]
    pub in_sight: bool,
    pub own: Option<ProvinceOwnView>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegimentView {
    pub id: u32,
    pub unit: ContentId,
    pub count: u16,
    pub experience_points: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmyOwnView {
    pub general_wins: u16,
    pub general_name_key: Option<String>,
    pub movement_left: S,
    pub path: Vec<ProvinceId>,
    /// The steps of `path` the army's points cover when this turn is
    /// resolved, if nothing stops it (SIM-CAMP-011).
    pub reach: u16,
    /// The turns the whole path takes, 1 when it arrives as this turn is
    /// resolved; 0 without a path.
    pub turns: u16,
    pub came_from: Option<ProvinceId>,
}

/// An army the viewer sees: its own, or one that stands in a province
/// friendly to the viewer or next to one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ArmyView {
    pub id: ArmyId,
    pub faction: FactionId,
    pub province: ProvinceId,
    pub general_unit: ContentId,
    pub general_rank: u8,
    pub regiments: Vec<RegimentView>,
    pub own: Option<ArmyOwnView>,
}

/// One pair of factions, `a` the lower id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelationView {
    pub a: FactionId,
    pub b: FactionId,
    pub state: Relation,
    /// What `a` thinks of `b`: known when the viewer is one of the two.
    pub attitude_ab: Option<S>,
    /// What `b` thinks of `a`.
    pub attitude_ba: Option<S>,
    /// What the next TurnEnd adds to `attitude_ab` as things stand, term
    /// by term: known with the attitude, none where either takes no part
    /// in diplomacy (T5-034).
    pub terms_ab: Option<AttitudeTerms>,
    /// The same of `attitude_ba`.
    pub terms_ba: Option<AttitudeTerms>,
    /// What `a` could propose to `b` now and what it would take: known
    /// to `a`.
    pub offers_ab: Option<Vec<OfferNeed>>,
    /// What `b` could propose to `a`: known to `b`.
    pub offers_ba: Option<Vec<OfferNeed>>,
}

/// An open proposal made by or to the viewer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProposalView {
    pub from: FactionId,
    pub to: FactionId,
    pub action: DiplomacyAction,
    pub gold: i64,
    pub turn: Turn,
}

/// One army of a battle, or the settlement's garrison.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BattleForceView {
    /// The army; none for the garrison.
    pub army: Option<ArmyId>,
    pub faction: FactionId,
    /// The rank of its general; none for a garrison that fights under an
    /// army's general.
    pub general_rank: Option<u8>,
    /// It enters during the battle (SIM-FLOW-016); false for those
    /// deployed at its start.
    pub reinforcement: bool,
    pub regiments: Vec<RegimentView>,
}

/// The battle the turn waits for, as those who fight it see it: both
/// forces whole, the ground and the weather (decision of 2026-12-15).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingBattleView {
    pub id: BattleId,
    pub province: ProvinceId,
    pub attacker: FactionId,
    pub defender: FactionId,
    /// The battle map it is fought on (SIM-CAMP-013).
    pub map: ContentId,
    pub weather: Weather,
    /// Each side's strength as the statistical resolver counts it, and
    /// the attacker's chance of winning by it (SIM-CAMP-045).
    pub strength_attacker: S,
    pub strength_defender: S,
    pub attacker_chance: S,
    /// The attacker's side, the army that leads it first.
    pub attackers: Vec<BattleForceView>,
    /// The defender's side: the army that leads it, the garrison, then
    /// those that join.
    pub defenders: Vec<BattleForceView>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampaignView {
    pub turn: Turn,
    /// 0 the year's first season; the last one is winter.
    pub season: u8,
    pub year: i32,
    pub phase: TurnPhase,
    pub waiting: Waiting,
    pub winner: Option<FactionId>,
    pub viewer: Option<FactionId>,
    /// True of a faction's view, false of the debug view.
    pub fair: bool,
    pub factions: Vec<FactionView>,
    pub provinces: Vec<ProvinceView>,
    pub armies: Vec<ArmyView>,
    pub relations: Vec<RelationView>,
    pub proposals: Vec<ProposalView>,
    pub pending_battle: Option<PendingBattleView>,
}

impl CampaignWorld {
    /// A province is friendly to a faction when the faction or one of its
    /// allies owns it.
    pub fn province_friendly_to(&self, province: ProvinceId, faction: FactionId) -> bool {
        self.relations
            .friendly(self.provinces[usize::from(province.0)].owner, faction)
    }

    /// Whether `faction` sees what stands in `province`: the province is
    /// friendly to it or next to one that is (SIM-CAMP-004).
    pub fn sees_province(&self, faction: FactionId, province: ProvinceId) -> bool {
        self.province_friendly_to(province, faction)
            || self.map().provinces[usize::from(province.0)]
                .neighbours
                .iter()
                .any(|edge| self.province_friendly_to(ProvinceId(edge.to), faction))
    }

    pub fn view(&self, viewer: Viewer) -> CampaignView {
        let regs = &self.regs;
        let map = self.map();
        let me = match viewer {
            Viewer::Faction(f) => Some(f),
            Viewer::Debug => None,
        };
        // What a row's owner alone may know is shown to that owner, and to
        // the debug view.
        let knows = |owner: FactionId| me.is_none_or(|f| f == owner);
        let (season, year) = self.season_and_year();
        // A number that is no faction's sees only what everyone knows.
        let real = me.is_none_or(|f| usize::from(f.0) < self.factions.len());

        let factions = self
            .factions
            .iter()
            .map(|f| FactionView {
                id: f.id,
                content: regs.factions.id_of(f.content).clone(),
                human: f.human,
                rebels: f.rebels,
                destroyed: f.destroyed,
                provinces: self.provinces_of(f.id) as u16,
                own: knows(f.id).then(|| FactionOwnView {
                    treasury: f.treasury,
                    research: f
                        .research
                        .map(|(t, points)| (regs.technologies.id_of(t).clone(), points)),
                    known: f
                        .known
                        .iter()
                        .map(|&t| regs.technologies.id_of(t).clone())
                        .collect(),
                    budget: self.budget(f.id),
                    research_points: self.research_points(f.id),
                    researchable: self
                        .researchable(f.id)
                        .into_iter()
                        .map(|t| regs.technologies.id_of(t).clone())
                        .collect(),
                    next_seq: f.next_seq,
                    ended: f.ended,
                    ordered: self
                        .ordered(f.id)
                        .into_iter()
                        .map(|o| OrderedView {
                            target: o.target,
                            action: o.action,
                            gold: o.gold,
                        })
                        .collect(),
                }),
                ai: match (me, self.ai_of(f.id)) {
                    (None, Some((_, set))) => self
                        .ai_choices(f.id)
                        .iter()
                        .map(|c| AiChoiceView {
                            channel: c.channel,
                            action: set
                                .actions
                                .get(usize::from(c.action))
                                .map(|a| a.name.clone())
                                .unwrap_or_default(),
                            score: c.score,
                            subject: c.subject,
                        })
                        .collect(),
                    _ => Vec::new(),
                },
            })
            .collect();

        let provinces = self
            .provinces
            .iter()
            .map(|p| ProvinceView {
                id: p.id,
                name: map.provinces[usize::from(p.id.0)].id.clone(),
                owner: p.owner,
                in_sight: match me {
                    None => true,
                    Some(f) => real && self.sees_province(f, p.id),
                },
                own: knows(p.owner).then(|| ProvinceOwnView {
                    population: p.population,
                    tax_level: p.tax_level,
                    public_order: p.public_order,
                    buildings: p
                        .buildings
                        .iter()
                        .map(|&b| regs.buildings.id_of(b).clone())
                        .collect(),
                    construction: p
                        .construction
                        .map(|(b, turns)| (regs.buildings.id_of(b).clone(), turns)),
                    recruiting: p
                        .recruiting
                        .iter()
                        .map(|&(u, turns)| (regs.units.id_of(u).clone(), turns))
                        .collect(),
                    can_cancel_construction: self.can_cancel_construction(p.id),
                    can_cancel_recruiting: self.can_cancel_recruiting(p.id),
                    unrest_turns: p.unrest_turns,
                    captured_turn: p.captured_turn,
                    income: self.province_income(p.id),
                    growth: self.growth(p.id),
                    order: self.order_terms(p.id),
                    buildable: self
                        .buildable(p.id)
                        .into_iter()
                        .map(|b| regs.buildings.id_of(b).clone())
                        .collect(),
                    recruit_pool: self
                        .recruit_pool(p.id)
                        .into_iter()
                        .map(|u| regs.units.id_of(u).clone())
                        .collect(),
                    recruit_slots_free: self
                        .recruit_slots(p.id)
                        .saturating_sub(p.recruiting.len() as u16),
                }),
            })
            .collect();

        let armies = self
            .armies
            .values()
            .filter(|a| {
                me.is_none_or(|f| a.faction == f || (real && self.sees_province(f, a.province)))
            })
            .map(|a| ArmyView {
                id: a.id,
                faction: a.faction,
                province: a.province,
                general_unit: regs.units.id_of(a.general.unit).clone(),
                general_rank: a.general.rank,
                regiments: a
                    .regiments
                    .iter()
                    .map(|r| RegimentView {
                        id: r.id,
                        unit: regs.units.id_of(r.unit).clone(),
                        count: r.count,
                        experience_points: r.experience_points,
                    })
                    .collect(),
                own: knows(a.faction).then(|| {
                    let march = self.march(a, &a.path);
                    ArmyOwnView {
                        general_wins: a.general.wins,
                        general_name_key: a.general.name_key.clone(),
                        movement_left: a.movement_left,
                        path: a.path.clone(),
                        reach: march.reach,
                        turns: march.turns,
                        came_from: a.came_from,
                    }
                }),
            })
            .collect();

        let n = self.factions.len();
        let ground = self.attitude_ground();
        let power = |f: FactionId| {
            let row = &self.factions[usize::from(f.0)];
            !row.rebels && !row.destroyed
        };
        let mut relations = Vec::with_capacity(n * n.saturating_sub(1) / 2);
        for a in 0..n {
            for b in a + 1..n {
                let (a, b) = (FactionId(a as u8), FactionId(b as u8));
                let party = me.is_none_or(|f| f == a || f == b);
                relations.push(RelationView {
                    a,
                    b,
                    state: self.relations.state(a, b),
                    attitude_ab: party.then(|| self.relations.attitude(a, b)),
                    attitude_ba: party.then(|| self.relations.attitude(b, a)),
                    terms_ab: (party && power(a) && power(b))
                        .then(|| self.attitude_terms_on(&ground, a, b)),
                    terms_ba: (party && power(a) && power(b))
                        .then(|| self.attitude_terms_on(&ground, b, a)),
                    offers_ab: me.is_none_or(|f| f == a).then(|| self.offer_needs(a, b)),
                    offers_ba: me.is_none_or(|f| f == b).then(|| self.offer_needs(b, a)),
                });
            }
        }

        let proposals = self
            .relations
            .offers()
            .iter()
            .filter(|o| me.is_none_or(|f| o.from == f || o.to == f))
            .map(|o| ProposalView {
                from: o.from,
                to: o.to,
                action: o.action,
                gold: o.gold,
                turn: o.turn,
            })
            .collect();

        // A battle is shown to those who fight it, whole: both forces, the
        // ground and the weather. The debug view has it.
        let pending_battle = self.pending.as_ref().and_then(|battle| {
            let attacker = self.armies.get(&battle.attacker)?;
            let force = |id: &ArmyId, reinforcement: bool| {
                self.armies.get(id).map(|a| BattleForceView {
                    army: Some(a.id),
                    faction: a.faction,
                    general_rank: Some(a.general.rank),
                    reinforcement,
                    regiments: a
                        .regiments
                        .iter()
                        .map(|r| RegimentView {
                            id: r.id,
                            unit: regs.units.id_of(r.unit).clone(),
                            count: r.count,
                            experience_points: r.experience_points,
                        })
                        .collect(),
                })
            };
            let mut attackers: Vec<BattleForceView> =
                force(&battle.attacker, false).into_iter().collect();
            attackers.extend(battle.attackers.iter().filter_map(|id| force(id, true)));
            let mut defenders: Vec<BattleForceView> = battle
                .defender_army
                .iter()
                .filter_map(|id| force(id, false))
                .collect();
            let setup = self.battle_setup(battle);
            if battle.garrison {
                defenders.push(BattleForceView {
                    army: None,
                    faction: self.provinces[usize::from(battle.province.0)].owner,
                    general_rank: battle.defender_army.is_none().then_some(0),
                    reinforcement: false,
                    regiments: setup.sides[1]
                        .regiments
                        .iter()
                        .filter(|r| r.id >= crate::battle::GARRISON_ID_BASE)
                        .filter_map(|r| {
                            Some(RegimentView {
                                id: r.id,
                                unit: r.first_unit()?.clone(),
                                count: r.total(),
                                experience_points: 0,
                            })
                        })
                        .collect(),
                });
            }
            defenders.extend(battle.defenders.iter().filter_map(|id| force(id, true)));
            let fights = |f: FactionId| {
                attackers
                    .iter()
                    .chain(&defenders)
                    .any(|side| side.faction == f)
                    || f == battle.defender
            };
            let odds = crate::autoresolve::odds(&setup, regs)?;
            me.is_none_or(fights).then_some(PendingBattleView {
                strength_attacker: odds.attacker,
                strength_defender: odds.defender,
                attacker_chance: odds.attacker_chance,
                id: battle.id,
                province: battle.province,
                attacker: attacker.faction,
                defender: battle.defender,
                map: setup.map_id,
                weather: setup.weather,
                attackers,
                defenders,
            })
        });

        CampaignView {
            turn: self.turn,
            season,
            year,
            phase: self.phase,
            waiting: self.waiting(),
            winner: self.winner,
            viewer: me,
            fair: me.is_some(),
            factions,
            provinces,
            armies,
            relations,
            proposals,
            pending_battle,
        }
    }
}
