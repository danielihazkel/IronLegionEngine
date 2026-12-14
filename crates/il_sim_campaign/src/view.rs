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
use serde::{Deserialize, Serialize};

use crate::command::DiplomacyAction;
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
    /// The sequence number its next command carries.
    pub next_seq: u32,
    pub ended: bool,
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
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvinceOwnView {
    pub population: u32,
    pub tax_level: u8,
    pub public_order: i16,
    pub buildings: Vec<ContentId>,
    pub construction: Option<(ContentId, u16)>,
    pub recruiting: Vec<(ContentId, u16)>,
    pub unrest_turns: u8,
    pub captured_turn: Option<Turn>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvinceView {
    pub id: ProvinceId,
    /// Its id in the map file, where its outline, terrain, goods,
    /// settlement and edges are.
    pub name: String,
    pub owner: FactionId,
    pub own: Option<ProvinceOwnView>,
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingBattleView {
    pub id: BattleId,
    pub province: ProvinceId,
    pub attacker: FactionId,
    pub defender: FactionId,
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
                    next_seq: f.next_seq,
                    ended: f.ended,
                }),
            })
            .collect();

        let provinces = self
            .provinces
            .iter()
            .map(|p| ProvinceView {
                id: p.id,
                name: map.provinces[usize::from(p.id.0)].id.clone(),
                owner: p.owner,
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
                    unrest_turns: p.unrest_turns,
                    captured_turn: p.captured_turn,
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
                own: knows(a.faction).then(|| ArmyOwnView {
                    general_wins: a.general.wins,
                    general_name_key: a.general.name_key.clone(),
                    movement_left: a.movement_left,
                    path: a.path.clone(),
                    came_from: a.came_from,
                }),
            })
            .collect();

        let n = self.factions.len();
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

        // A battle is shown to those who fight it; the debug view has it.
        let pending_battle = self.pending.as_ref().and_then(|battle| {
            let attacker = self.armies.get(&battle.attacker).map(|a| a.faction)?;
            me.is_none_or(|f| f == attacker || f == battle.defender)
                .then_some(PendingBattleView {
                    id: battle.id,
                    province: battle.province,
                    attacker,
                    defender: battle.defender,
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
