//! Snapshot and restore of a campaign (TDD §9).
//!
//! A snapshot holds everything the hash covers and everything needed to
//! go on, in any state, a pending battle included. Content handles are
//! written as Content IDs and resolved again on restore, as in a battle's
//! snapshot, so a registry that changed its order does not corrupt a save.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use il_core::{ArmyId, FactionId, ProvinceId, S, Turn};
use il_data::{ContentId, Registries};
use serde::{Deserialize, Serialize};

use crate::phase::TurnPhase;
use crate::world::{
    Army, CampaignRegiment, CampaignRng, CampaignWorld, DiplomacyOrder, Faction, General, Offer,
    PendingBattle, Province, Relation, Relations,
};

/// Bumped whenever the encoding changes; `il_save` migrations key on it.
/// 1: the skeleton (T5-020). 2: a pending battle keeps the armies that
/// fight it (T5-021).
pub const CAMPAIGN_SNAPSHOT_VERSION: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SnapshotError {
    #[error("not a campaign snapshot: {0}")]
    Decode(String),
    #[error("campaign snapshot version {found}, and this engine reads version {expected}")]
    Version { found: u32, expected: u32 },
    #[error("the snapshot names {0}, which the loaded content has not")]
    UnknownContent(ContentId),
    #[error("the game has no rules/{0}.json5, which a campaign needs")]
    MissingRules(&'static str),
    #[error("the snapshot does not fit the map {map}: {what}")]
    MapChanged { map: ContentId, what: String },
}

#[derive(Serialize, Deserialize)]
struct FactionSnap {
    content: ContentId,
    human: bool,
    rebels: bool,
    treasury: i64,
    research: Option<(ContentId, u16)>,
    known: Vec<ContentId>,
    destroyed: bool,
    next_seq: u32,
    ended: bool,
}

#[derive(Serialize, Deserialize)]
struct ProvinceSnap {
    owner: FactionId,
    population: u32,
    tax_level: u8,
    public_order: i16,
    buildings: Vec<ContentId>,
    construction: Option<(ContentId, u16)>,
    recruiting: Vec<(ContentId, u16)>,
    unrest_turns: u8,
    captured_turn: Option<Turn>,
}

#[derive(Serialize, Deserialize)]
struct RegimentSnap {
    id: u32,
    unit: ContentId,
    count: u16,
    experience_points: u32,
}

#[derive(Serialize, Deserialize)]
struct ArmySnap {
    id: ArmyId,
    faction: FactionId,
    province: ProvinceId,
    general_unit: ContentId,
    general_rank: u8,
    general_wins: u16,
    general_name_key: Option<String>,
    regiments: Vec<RegimentSnap>,
    movement_left: S,
    path: Vec<ProvinceId>,
    came_from: Option<ProvinceId>,
}

#[derive(Serialize, Deserialize)]
struct Snap {
    version: u32,
    map: ContentId,
    seed: u64,
    turn: Turn,
    phase: TurnPhase,
    winner: Option<FactionId>,
    factions: Vec<FactionSnap>,
    provinces: Vec<ProvinceSnap>,
    armies: Vec<ArmySnap>,
    relation_state: Vec<Relation>,
    attitude: Vec<S>,
    last_war: Vec<Option<Turn>>,
    offers: Vec<Offer>,
    war_since: Vec<Option<Turn>>,
    war_taken: Vec<u16>,
    ai_choices: Vec<Vec<crate::ai::AiChoice>>,
    engine_idle: bool,
    pending: Option<PendingBattle>,
    diplomacy_queue: Vec<DiplomacyOrder>,
    next_army: u16,
    next_regiment: u32,
    battles_this_turn: u16,
    rng: CampaignRng,
}

impl CampaignWorld {
    /// The world as bytes: postcard, the version first.
    pub fn snapshot(&self) -> Vec<u8> {
        let regs = &self.regs;
        let unit = |h| regs.units.id_of(h).clone();
        let building = |h| regs.buildings.id_of(h).clone();
        let tech = |h| regs.technologies.id_of(h).clone();
        let snap = Snap {
            version: CAMPAIGN_SNAPSHOT_VERSION,
            map: regs.campaign_maps.id_of(self.map).clone(),
            seed: self.seed,
            turn: self.turn,
            phase: self.phase,
            winner: self.winner,
            factions: self
                .factions
                .iter()
                .map(|f| FactionSnap {
                    content: regs.factions.id_of(f.content).clone(),
                    human: f.human,
                    rebels: f.rebels,
                    treasury: f.treasury,
                    research: f.research.map(|(t, points)| (tech(t), points)),
                    known: f.known.iter().map(|&t| tech(t)).collect(),
                    destroyed: f.destroyed,
                    next_seq: f.next_seq,
                    ended: f.ended,
                })
                .collect(),
            provinces: self
                .provinces
                .iter()
                .map(|p| ProvinceSnap {
                    owner: p.owner,
                    population: p.population,
                    tax_level: p.tax_level,
                    public_order: p.public_order,
                    buildings: p.buildings.iter().map(|&b| building(b)).collect(),
                    construction: p.construction.map(|(b, turns)| (building(b), turns)),
                    recruiting: p
                        .recruiting
                        .iter()
                        .map(|&(u, turns)| (unit(u), turns))
                        .collect(),
                    unrest_turns: p.unrest_turns,
                    captured_turn: p.captured_turn,
                })
                .collect(),
            armies: self
                .armies
                .values()
                .map(|a| ArmySnap {
                    id: a.id,
                    faction: a.faction,
                    province: a.province,
                    general_unit: unit(a.general.unit),
                    general_rank: a.general.rank,
                    general_wins: a.general.wins,
                    general_name_key: a.general.name_key.clone(),
                    regiments: a
                        .regiments
                        .iter()
                        .map(|r| RegimentSnap {
                            id: r.id,
                            unit: unit(r.unit),
                            count: r.count,
                            experience_points: r.experience_points,
                        })
                        .collect(),
                    movement_left: a.movement_left,
                    path: a.path.clone(),
                    came_from: a.came_from,
                })
                .collect(),
            relation_state: self.relations.state.clone(),
            attitude: self.relations.attitude.clone(),
            last_war: self.relations.last_war.clone(),
            offers: self.relations.offers.clone(),
            war_since: self.relations.war_since.clone(),
            war_taken: self.relations.war_taken.clone(),
            ai_choices: self.ai_choices.clone(),
            engine_idle: self.engine_idle,
            pending: self.pending.clone(),
            diplomacy_queue: self.diplomacy_queue.clone(),
            next_army: self.next_army,
            next_regiment: self.next_regiment,
            battles_this_turn: self.battles_this_turn,
            rng: self.rng.clone(),
        };
        postcard::to_allocvec(&snap).expect("a campaign snapshot always encodes")
    }

    /// The world a snapshot was taken of, on the loaded content.
    pub fn restore(bytes: &[u8], regs: Arc<Registries>) -> Result<Self, SnapshotError> {
        // The version is the first field: read it before the rest, so an
        // old snapshot is named as old and not as broken.
        let (found, _) = postcard::take_from_bytes::<u32>(bytes)
            .map_err(|e| SnapshotError::Decode(e.to_string()))?;
        if found != CAMPAIGN_SNAPSHOT_VERSION {
            return Err(SnapshotError::Version {
                found,
                expected: CAMPAIGN_SNAPSHOT_VERSION,
            });
        }
        let snap: Snap =
            postcard::from_bytes(bytes).map_err(|e| SnapshotError::Decode(e.to_string()))?;
        if regs.rules.campaign.is_none() {
            return Err(SnapshotError::MissingRules("campaign"));
        }
        if regs.rules.diplomacy.is_none() {
            return Err(SnapshotError::MissingRules("diplomacy"));
        }
        if regs.rules.weather.is_none() {
            return Err(SnapshotError::MissingRules("weather"));
        }
        let unknown = |id: &ContentId| SnapshotError::UnknownContent(id.clone());
        let map = regs
            .campaign_maps
            .lookup(&snap.map)
            .ok_or_else(|| unknown(&snap.map))?;
        let unit = |id: &ContentId| regs.units.lookup(id).ok_or_else(|| unknown(id));
        let building = |id: &ContentId| regs.buildings.lookup(id).ok_or_else(|| unknown(id));
        let tech = |id: &ContentId| regs.technologies.lookup(id).ok_or_else(|| unknown(id));
        let changed = |what: String| SnapshotError::MapChanged {
            map: snap.map.clone(),
            what,
        };

        let province_count = regs.campaign_maps.get(map).provinces.len();
        if snap.provinces.len() != province_count {
            return Err(changed(format!(
                "{} provinces in the snapshot, {province_count} on the map",
                snap.provinces.len()
            )));
        }
        let n = snap.factions.len();
        if n == 0
            || n > 255
            || snap.relation_state.len() != n * n
            || snap.attitude.len() != n * n
            || snap.last_war.len() != n * n
        {
            return Err(changed(format!("the tables of {n} factions are not whole")));
        }
        let faction_ok = |id: FactionId| usize::from(id.0) < n;
        let province_ok = |id: ProvinceId| usize::from(id.0) < province_count;

        let mut factions = Vec::with_capacity(n);
        for (i, f) in snap.factions.iter().enumerate() {
            let mut known = BTreeSet::new();
            for id in &f.known {
                known.insert(tech(id)?);
            }
            factions.push(Faction {
                id: FactionId(i as u8),
                content: regs
                    .factions
                    .lookup(&f.content)
                    .ok_or_else(|| unknown(&f.content))?,
                human: f.human,
                rebels: f.rebels,
                treasury: f.treasury,
                research: match &f.research {
                    None => None,
                    Some((id, points)) => Some((tech(id)?, *points)),
                },
                known,
                destroyed: f.destroyed,
                next_seq: f.next_seq,
                ended: f.ended,
            });
        }

        let mut provinces = Vec::with_capacity(province_count);
        for (i, p) in snap.provinces.iter().enumerate() {
            if !faction_ok(p.owner) {
                return Err(changed(format!("province {i} is owned by no faction")));
            }
            provinces.push(Province {
                id: ProvinceId(i as u16),
                owner: p.owner,
                population: p.population,
                tax_level: p.tax_level,
                public_order: p.public_order,
                buildings: p
                    .buildings
                    .iter()
                    .map(&building)
                    .collect::<Result<_, _>>()?,
                construction: match &p.construction {
                    None => None,
                    Some((id, turns)) => Some((building(id)?, *turns)),
                },
                recruiting: p
                    .recruiting
                    .iter()
                    .map(|(id, turns)| Ok((unit(id)?, *turns)))
                    .collect::<Result<_, SnapshotError>>()?,
                unrest_turns: p.unrest_turns,
                captured_turn: p.captured_turn,
            });
        }

        let mut armies = BTreeMap::new();
        for a in &snap.armies {
            if !faction_ok(a.faction)
                || !province_ok(a.province)
                || !a.path.iter().copied().all(province_ok)
                || !a.came_from.is_none_or(province_ok)
            {
                return Err(changed(format!(
                    "army {} stands nowhere on the map",
                    a.id.0
                )));
            }
            let mut regiments = Vec::with_capacity(a.regiments.len());
            for r in &a.regiments {
                regiments.push(CampaignRegiment {
                    id: r.id,
                    unit: unit(&r.unit)?,
                    count: r.count,
                    experience_points: r.experience_points,
                });
            }
            armies.insert(
                a.id,
                Army {
                    id: a.id,
                    faction: a.faction,
                    province: a.province,
                    general: General {
                        unit: unit(&a.general_unit)?,
                        rank: a.general_rank,
                        wins: a.general_wins,
                        name_key: a.general_name_key.clone(),
                    },
                    regiments,
                    movement_left: a.movement_left,
                    path: a.path.clone(),
                    came_from: a.came_from,
                },
            );
        }

        Ok(CampaignWorld {
            regs,
            map,
            seed: snap.seed,
            turn: snap.turn,
            phase: snap.phase,
            winner: snap.winner.filter(|w| faction_ok(*w)),
            factions,
            provinces,
            armies,
            relations: Relations {
                n,
                state: snap.relation_state,
                attitude: snap.attitude,
                last_war: snap.last_war,
                offers: snap.offers,
                war_since: snap.war_since,
                war_taken: snap.war_taken,
            },
            ai_choices: snap.ai_choices,
            engine_idle: snap.engine_idle,
            pending: snap.pending,
            diplomacy_queue: snap.diplomacy_queue,
            next_army: snap.next_army,
            next_regiment: snap.next_regiment,
            battles_this_turn: snap.battles_this_turn,
            rng: snap.rng,
        })
    }
}
