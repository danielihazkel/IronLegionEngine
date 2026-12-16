//! The campaign's state and how it starts (TDD §9, Modding SDK §4.15).
//!
//! Ids are positions: a faction's number is its place in the map's start
//! block (factions the block leaves out after it, the rebels last), a
//! province's its place in the map file, an army's the order of its
//! creation, never reused. "Ascending id" is always that order.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use il_core::{
    ArmyId, BattleId, FactionId, ProvinceId, RngStream, S, Scalar, StateHasher, StreamId, Turn,
    impl_hashable_fieldless_enum,
};
use il_data::{
    Building, CampaignMap, CampaignRules, ContentId, Handle, Registries, StartRelationState,
    Technology, UnitType,
};
use serde::{Deserialize, Serialize};

use crate::command::{CampaignCommand, CampaignCommandKind, DiplomacyAction};
use crate::phase::{TurnPhase, Waiting};

/// What a campaign is started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignStart {
    /// A campaign map of the loaded content.
    pub map: ContentId,
    /// Seeds every draw the campaign makes.
    pub seed: u64,
    /// The factions a person or an agent plays; every other is the
    /// engine's. None for a campaign the engine plays alone.
    pub humans: Vec<ContentId>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    #[error("no campaign map {0} in the loaded content")]
    UnknownMap(ContentId),
    #[error("the game has no rules/{0}.json5, which a campaign needs (Modding SDK §4.9)")]
    MissingRules(&'static str),
    #[error("the map names the faction {0}, which the loaded content has not")]
    UnknownFaction(ContentId),
    #[error("the map's start names the unit type {0}, which the loaded content has not")]
    UnknownUnit(ContentId),
    #[error("the map's start names the province {0:?}, which the map has not")]
    UnknownProvince(String),
    #[error("{0} is not a faction of this campaign's start")]
    HumanNotInCampaign(ContentId),
    #[error("{0} is the rebels, whom nobody plays")]
    HumanIsRebels(ContentId),
    #[error("{0} is named twice among the played factions")]
    HumanTwice(ContentId),
    #[error("a campaign holds at most 255 factions and this start has {0}")]
    TooManyFactions(usize),
}

/// What stands between two factions (SIM-CAMP-030).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Relation {
    War = 0,
    Peace = 1,
    Trade = 2,
    Alliance = 3,
}
impl_hashable_fieldless_enum!(Relation);

#[derive(Clone, Debug, PartialEq)]
pub struct Faction {
    pub id: FactionId,
    pub content: Handle<il_data::Faction>,
    /// Played by a person or an agent; else the engine's.
    pub human: bool,
    pub rebels: bool,
    pub treasury: i64,
    /// The technology being researched and the points gathered toward it.
    pub research: Option<(Handle<Technology>, u16)>,
    pub known: BTreeSet<Handle<Technology>>,
    pub destroyed: bool,
    /// The sequence number its next command carries.
    pub next_seq: u32,
    /// It has ended its turn and waits for the others.
    pub ended: bool,
}

/// A province's state. What never changes (outline, terrain, goods,
/// settlement, edges) is read from the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Province {
    pub id: ProvinceId,
    pub owner: FactionId,
    pub population: u32,
    /// 0 to 2.
    pub tax_level: u8,
    pub public_order: i16,
    pub buildings: Vec<Handle<Building>>,
    /// The building going up and the turns it still takes.
    pub construction: Option<(Handle<Building>, u16)>,
    /// Each recruitment under way and the turns it still takes.
    pub recruiting: Vec<(Handle<UnitType>, u16)>,
    /// Turn ends in a row with public order below zero.
    pub unrest_turns: u8,
    pub captured_turn: Option<Turn>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct General {
    pub unit: Handle<UnitType>,
    /// 0 is a captain.
    pub rank: u8,
    pub wins: u16,
    pub name_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignRegiment {
    /// Unique in the campaign, never reused.
    pub id: u32,
    pub unit: Handle<UnitType>,
    pub count: u16,
    pub experience_points: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Army {
    pub id: ArmyId,
    pub faction: FactionId,
    pub province: ProvinceId,
    pub general: General,
    pub regiments: Vec<CampaignRegiment>,
    pub movement_left: S,
    /// The provinces still to walk, next first.
    pub path: Vec<ProvinceId>,
    /// The province it last left, where it falls back to.
    pub came_from: Option<ProvinceId>,
}

/// An open proposal of one faction to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub from: FactionId,
    pub to: FactionId,
    pub action: DiplomacyAction,
    pub gold: i64,
    /// The turn it was made in.
    pub turn: Turn,
}

/// A diplomacy command kept for Resolution (SIM-CAMP-001).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiplomacyOrder {
    pub faction: FactionId,
    pub seq: u32,
    pub target: FactionId,
    pub action: DiplomacyAction,
    pub gold: i64,
}

/// A battle the turn waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingBattle {
    pub id: BattleId,
    /// The army whose move met the enemy; the turn goes on from it.
    pub attacker: ArmyId,
    pub province: ProvinceId,
    /// The faction that leads the defence.
    pub defender: FactionId,
    /// Its army; none when the settlement's garrison stands alone.
    pub defender_army: Option<ArmyId>,
    /// The settlement's garrison fights beside the defender
    /// (SIM-CAMP-015).
    pub garrison: bool,
    /// The armies that join the attacker as reinforcements, ascending.
    pub attackers: Vec<ArmyId>,
    /// The armies that join the defender as reinforcements, ascending.
    pub defenders: Vec<ArmyId>,
}

/// Every pair of factions: `n × n` tables indexed `a × n + b`.
#[derive(Clone, Debug, PartialEq)]
pub struct Relations {
    pub(crate) n: usize,
    /// Symmetric.
    pub(crate) state: Vec<Relation>,
    /// `attitude[a × n + b]` is what `a` thinks of `b`, in `[−100, 100]`.
    pub(crate) attitude: Vec<S>,
    /// Symmetric: the turn the two last made their fighting end.
    pub(crate) last_war: Vec<Option<Turn>>,
    /// At most one from a faction to another, in `(from, to)` order.
    pub(crate) offers: Vec<Offer>,
    /// Symmetric: the turn the war between the two was first noted
    /// (T5-026; `ai::note_wars`), none while they are not at war.
    pub(crate) war_since: Vec<Option<Turn>>,
    /// `war_taken[a × n + b]` is the provinces `a` has taken from `b` in
    /// their war.
    pub(crate) war_taken: Vec<u16>,
}

impl Relations {
    fn new(n: usize) -> Self {
        Relations {
            n,
            state: vec![Relation::Peace; n * n],
            attitude: vec![S::ZERO; n * n],
            last_war: vec![None; n * n],
            offers: Vec::new(),
            war_since: vec![None; n * n],
            war_taken: vec![0; n * n],
        }
    }

    pub(crate) fn at(&self, a: FactionId, b: FactionId) -> usize {
        usize::from(a.0) * self.n + usize::from(b.0)
    }

    /// The number of factions.
    pub fn factions(&self) -> usize {
        self.n
    }

    pub fn state(&self, a: FactionId, b: FactionId) -> Relation {
        self.state[self.at(a, b)]
    }

    pub(crate) fn set_state(&mut self, a: FactionId, b: FactionId, state: Relation) {
        let (i, j) = (self.at(a, b), self.at(b, a));
        self.state[i] = state;
        self.state[j] = state;
    }

    /// What `a` thinks of `b`.
    pub fn attitude(&self, a: FactionId, b: FactionId) -> S {
        self.attitude[self.at(a, b)]
    }

    pub fn last_war(&self, a: FactionId, b: FactionId) -> Option<Turn> {
        self.last_war[self.at(a, b)]
    }

    /// The turn the war between the two was first noted by an `AiPhase`.
    pub fn war_since(&self, a: FactionId, b: FactionId) -> Option<Turn> {
        self.war_since[self.at(a, b)]
    }

    /// The provinces `a` has taken from `b` in their war.
    pub fn war_taken(&self, a: FactionId, b: FactionId) -> u16 {
        self.war_taken[self.at(a, b)]
    }

    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    /// The two fight each other. A faction is never hostile to itself.
    pub fn hostile(&self, a: FactionId, b: FactionId) -> bool {
        a != b && self.state(a, b) == Relation::War
    }

    /// The two are one, or allies.
    pub fn friendly(&self, a: FactionId, b: FactionId) -> bool {
        a == b || self.state(a, b) == Relation::Alliance
    }
}

/// The campaign's own random streams. They are not streams of a battle's
/// `Rng` (a new `StreamId` would move every battle's hash): each is a
/// `Campaign` stream seeded from the campaign seed and a tag of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignRng {
    /// The engine factions' choices (T5-026).
    pub ai: RngStream,
    /// Whatever else is drawn in order.
    pub events: RngStream,
}

impl CampaignRng {
    fn new(seed: u64) -> Self {
        let tagged = |tag: &[u8]| {
            let mut h = StateHasher::new();
            h.write_u64(seed);
            h.write_bytes(tag);
            RngStream::from_seed(h.finish().0, StreamId::Campaign)
        };
        CampaignRng {
            ai: tagged(b"campaign.ai"),
            events: tagged(b"campaign.events"),
        }
    }
}

/// A campaign. Built by [`CampaignWorld::new`] or
/// [`CampaignWorld::restore`]; changed only by `apply` and `end_turn`.
#[derive(Clone, Debug)]
pub struct CampaignWorld {
    pub(crate) regs: Arc<Registries>,
    pub(crate) map: Handle<CampaignMap>,
    pub(crate) seed: u64,
    pub(crate) turn: Turn,
    pub(crate) phase: TurnPhase,
    pub(crate) winner: Option<FactionId>,
    pub(crate) factions: Vec<Faction>,
    pub(crate) provinces: Vec<Province>,
    pub(crate) armies: BTreeMap<ArmyId, Army>,
    pub(crate) relations: Relations,
    pub(crate) pending: Option<PendingBattle>,
    pub(crate) diplomacy_queue: Vec<DiplomacyOrder>,
    pub(crate) next_army: u16,
    pub(crate) next_regiment: u32,
    /// Battles met so far this turn: the next battle's index.
    pub(crate) battles_this_turn: u16,
    /// What each engine faction chose at its last `AiPhase`, by faction
    /// id (T5-026).
    pub(crate) ai_choices: Vec<Vec<crate::ai::AiChoice>>,
    /// The engine's factions give no orders of their own (they still
    /// answer offers): see `set_engine_idle`.
    pub(crate) engine_idle: bool,
    pub(crate) rng: CampaignRng,
}

impl CampaignWorld {
    /// The world of turn `start.turn` of the map, resting in its
    /// `PlayerPhase`.
    pub fn new(start: &CampaignStart, regs: Arc<Registries>) -> Result<Self, SetupError> {
        let map_handle = regs
            .campaign_maps
            .lookup(&start.map)
            .ok_or_else(|| SetupError::UnknownMap(start.map.clone()))?;
        let rules = regs
            .rules
            .campaign
            .as_ref()
            .ok_or(SetupError::MissingRules("campaign"))?;
        if regs.rules.diplomacy.is_none() {
            return Err(SetupError::MissingRules("diplomacy"));
        }
        if regs.rules.weather.is_none() {
            return Err(SetupError::MissingRules("weather"));
        }
        let map = regs.campaign_maps.get(map_handle);
        let block = &map.start;

        let faction_handle = |id: &ContentId| {
            regs.factions
                .lookup(id)
                .ok_or_else(|| SetupError::UnknownFaction(id.clone()))
        };
        let unit_handle = |id: &ContentId| {
            regs.units
                .lookup(id)
                .ok_or_else(|| SetupError::UnknownUnit(id.clone()))
        };
        let province_index = |name: &str| {
            map.province_index(name)
                .ok_or_else(|| SetupError::UnknownProvince(name.to_owned()))
        };

        // Who owns what: the block first, which is authoritative.
        let rebels_handle = faction_handle(&block.rebels)?;
        let mut owner: Vec<Option<usize>> = vec![None; map.provinces.len()];
        let mut members: Vec<(Handle<il_data::Faction>, i64)> = Vec::new();
        for entry in &block.factions {
            let index = members.len();
            members.push((faction_handle(&entry.faction)?, entry.treasury));
            for name in &entry.provinces {
                owner[usize::from(province_index(name)?)] = Some(index);
            }
        }
        // Then a faction the block leaves out, which joins with those of
        // its own `starting_provinces` that are provinces of this map and
        // still nobody's: no army, the rules' default treasury.
        for (handle, faction) in regs.factions.iter() {
            if handle == rebels_handle || members.iter().any(|(h, _)| *h == handle) {
                continue;
            }
            let mut joined = false;
            for name in &faction.starting_provinces {
                let Some(p) = map.province_index(name) else {
                    continue;
                };
                if owner[usize::from(p)].is_none() {
                    owner[usize::from(p)] = Some(members.len());
                    joined = true;
                }
            }
            if joined {
                members.push((handle, rules.default_treasury));
            }
        }
        let rebels = members.len();
        if rebels + 1 > 255 {
            return Err(SetupError::TooManyFactions(rebels + 1));
        }

        let mut factions: Vec<Faction> = members
            .iter()
            .map(|&(content, treasury)| (content, treasury, false))
            .chain(core::iter::once((rebels_handle, 0, true)))
            .enumerate()
            .map(|(i, (content, treasury, is_rebels))| Faction {
                id: FactionId(i as u8),
                content,
                human: false,
                rebels: is_rebels,
                treasury,
                research: None,
                known: BTreeSet::new(),
                destroyed: false,
                next_seq: 0,
                ended: false,
            })
            .collect();

        for id in &start.humans {
            if *id == block.rebels {
                return Err(SetupError::HumanIsRebels(id.clone()));
            }
            let Some(faction) = factions
                .iter_mut()
                .find(|f| regs.factions.id_of(f.content) == id)
            else {
                return Err(SetupError::HumanNotInCampaign(id.clone()));
            };
            if faction.human {
                return Err(SetupError::HumanTwice(id.clone()));
            }
            faction.human = true;
        }

        let provinces: Vec<Province> = map
            .provinces
            .iter()
            .enumerate()
            .map(|(i, def)| Province {
                id: ProvinceId(i as u16),
                owner: FactionId(owner[i].unwrap_or(rebels) as u8),
                population: def.population,
                tax_level: rules.tax_default_level.min(2),
                public_order: 0,
                buildings: def.settlement.buildings.clone(),
                construction: None,
                recruiting: Vec::new(),
                unrest_turns: 0,
                captured_turn: None,
            })
            .collect();

        let mut armies = BTreeMap::new();
        let mut next_army: u16 = 0;
        let mut next_regiment: u32 = 0;
        for (index, entry) in block.factions.iter().enumerate() {
            for army in &entry.armies {
                let mut regiments = Vec::with_capacity(army.regiments.len());
                for regiment in &army.regiments {
                    let unit = unit_handle(&regiment.unit_type)?;
                    let size = regs.units.get(unit).regiment_size;
                    regiments.push(CampaignRegiment {
                        id: next_regiment,
                        unit,
                        count: regiment.count.unwrap_or(size),
                        experience_points: u32::from(regiment.experience.min(9))
                            * rules.exp_per_level,
                    });
                    next_regiment += 1;
                }
                let id = ArmyId(next_army);
                next_army += 1;
                armies.insert(
                    id,
                    Army {
                        id,
                        faction: FactionId(index as u8),
                        province: ProvinceId(province_index(&army.province)?),
                        general: General {
                            unit: unit_handle(&army.general)?,
                            rank: army.general_rank,
                            wins: 0,
                            name_key: army.general_name_key.clone(),
                        },
                        regiments,
                        movement_left: S::ZERO,
                        path: Vec::new(),
                        came_from: None,
                    },
                );
            }
        }

        let n = factions.len();
        let mut relations = Relations::new(n);
        let rebels_id = FactionId(rebels as u8);
        for other in 0..rebels {
            relations.set_state(rebels_id, FactionId(other as u8), Relation::War);
        }
        for relation in &block.relations {
            let find = |id: &ContentId| {
                factions
                    .iter()
                    .find(|f| regs.factions.id_of(f.content) == id)
                    .map(|f| f.id)
                    .ok_or_else(|| SetupError::UnknownFaction(id.clone()))
            };
            let (a, b) = (find(&relation.a)?, find(&relation.b)?);
            if a == b || a == rebels_id || b == rebels_id {
                continue;
            }
            relations.set_state(
                a,
                b,
                match relation.state {
                    StartRelationState::War => Relation::War,
                    StartRelationState::Trade => Relation::Trade,
                    StartRelationState::Alliance => Relation::Alliance,
                },
            );
        }

        // SIM-CAMP-031: what two powers think of each other starts from
        // their relation.
        let initial = regs
            .rules
            .diplomacy
            .as_ref()
            .map(|d| d.initial_att)
            .ok_or(SetupError::MissingRules("diplomacy"))?;
        for a in 0..rebels {
            for b in 0..rebels {
                let (a, b) = (FactionId(a as u8), FactionId(b as u8));
                if a != b {
                    let at = relations.at(a, b);
                    relations.attitude[at] = S::from_i32(i32::from(match relations.state(a, b) {
                        Relation::War => initial.war,
                        Relation::Peace => initial.peace,
                        Relation::Trade => initial.trade,
                        Relation::Alliance => initial.alliance,
                    }));
                }
            }
        }

        let mut world = CampaignWorld {
            map: map_handle,
            seed: start.seed,
            turn: Turn(block.turn),
            phase: TurnPhase::TurnStart,
            winner: None,
            factions: Vec::new(),
            provinces,
            armies,
            relations,
            pending: None,
            diplomacy_queue: Vec::new(),
            next_army,
            next_regiment,
            battles_this_turn: 0,
            ai_choices: Vec::new(),
            engine_idle: false,
            rng: CampaignRng::new(start.seed),
            regs: Arc::clone(&regs),
        };
        factions.shrink_to_fit();
        world.factions = factions;
        // The first turn starts without its `TurnStarted`: nobody is
        // listening yet.
        let mut events = Vec::new();
        crate::turn::turn_start(&mut world, &mut events);
        Ok(world)
    }

    pub fn regs(&self) -> &Arc<Registries> {
        &self.regs
    }

    /// The Content ID of the map the campaign is played on.
    pub fn map_id(&self) -> &ContentId {
        self.regs.campaign_maps.id_of(self.map)
    }

    /// The map the campaign is played on.
    pub fn map(&self) -> &CampaignMap {
        self.regs.campaign_maps.get(self.map)
    }

    pub(crate) fn rules(&self) -> &CampaignRules {
        self.regs
            .rules
            .campaign
            .as_ref()
            .expect("a campaign world is only built with its rules")
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn turn(&self) -> Turn {
        self.turn
    }

    pub fn phase(&self) -> TurnPhase {
        self.phase
    }

    /// The faction that has won, once one has (SIM-CAMP-005).
    pub fn winner(&self) -> Option<FactionId> {
        self.winner
    }

    pub fn factions(&self) -> &[Faction] {
        &self.factions
    }

    pub fn provinces(&self) -> &[Province] {
        &self.provinces
    }

    pub fn armies(&self) -> impl Iterator<Item = &Army> {
        self.armies.values()
    }

    pub fn army(&self, id: ArmyId) -> Option<&Army> {
        self.armies.get(&id)
    }

    pub fn relations(&self) -> &Relations {
        &self.relations
    }

    pub fn pending(&self) -> Option<&PendingBattle> {
        self.pending.as_ref()
    }

    /// The number of the faction with this Content ID.
    pub fn faction_of(&self, id: &ContentId) -> Option<FactionId> {
        self.factions
            .iter()
            .find(|f| self.regs.factions.id_of(f.content) == id)
            .map(|f| f.id)
    }

    /// The Content ID of a faction.
    pub fn faction_content(&self, id: FactionId) -> &ContentId {
        self.regs
            .factions
            .id_of(self.factions[usize::from(id.0)].content)
    }

    /// The number of the province with this id in the map file.
    pub fn province_of(&self, name: &str) -> Option<ProvinceId> {
        self.map().province_index(name).map(ProvinceId)
    }

    /// Whose move it is.
    pub fn waiting(&self) -> Waiting {
        if let Some(battle) = &self.pending {
            return Waiting::Battle(battle.id);
        }
        let orders: Vec<FactionId> = self
            .factions
            .iter()
            .filter(|f| f.human && !f.destroyed && !f.ended)
            .map(|f| f.id)
            .collect();
        if orders.is_empty() {
            Waiting::Nothing
        } else {
            Waiting::Orders(orders)
        }
    }

    /// A command of `faction` with the sequence number the world expects.
    pub fn command(&self, faction: FactionId, kind: CampaignCommandKind) -> CampaignCommand {
        let seq = self
            .factions
            .get(usize::from(faction.0))
            .map_or(0, |f| f.next_seq);
        CampaignCommand { faction, seq, kind }
    }

    /// The season of the turn, 0 the year's first and the last one winter,
    /// and the year (SIM-CAMP-003).
    pub fn season_and_year(&self) -> (u8, i32) {
        let per_year = u32::from(self.rules().turns_per_year.max(1));
        let season = (self.turn.0 % per_year) as u8;
        let year = self.map().start.year + (self.turn.0 / per_year) as i32;
        (season, year)
    }

    /// The provinces a faction owns.
    pub fn provinces_of(&self, faction: FactionId) -> usize {
        self.provinces.iter().filter(|p| p.owner == faction).count()
    }
}
