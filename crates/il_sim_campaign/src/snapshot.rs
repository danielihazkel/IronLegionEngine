//! Snapshot and restore of a campaign (TDD §9).
//!
//! A snapshot holds everything the hash covers and everything needed to
//! go on, in any state, a pending battle included. Content handles are
//! written as Content IDs and resolved again on restore, as in a battle's
//! snapshot, so a registry that changed its order does not corrupt a save.
//!
//! `restore` is exact: every Content ID the snapshot names must exist.
//! `restore_lenient` (T5-040, Modding SDK §8) is for a save loaded under
//! content that has changed since: what the content no longer has is
//! replaced or dropped, kind by kind, and each such thing is a
//! [`RestoreNote`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use il_core::{ArmyId, FactionId, ProvinceId, S, Turn};
use il_data::{ContentId, Registries, UnitCategory};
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

/// What a lenient restore did about a Content ID the content no longer
/// has (Modding SDK §8): one note a regiment, a general, a queue entry, a
/// building or a technology.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RestoreNote {
    /// A regiment's unit: the regiment is now of `il:missing_unit`.
    UnitReplaced(ContentId),
    /// A general's unit: the army is led by a captain of its faction.
    GeneralReplaced(ContentId),
    /// A unit in training: the recruitment is gone, its gold with it.
    RecruitDropped(ContentId),
    /// A building standing or under construction: gone.
    BuildingDropped(ContentId),
    /// A technology known or being researched: forgotten.
    TechnologyDropped(ContentId),
}

impl RestoreNote {
    /// The Content ID the content no longer has.
    pub fn id(&self) -> &ContentId {
        match self {
            Self::UnitReplaced(id)
            | Self::GeneralReplaced(id)
            | Self::RecruitDropped(id)
            | Self::BuildingDropped(id)
            | Self::TechnologyDropped(id) => id,
        }
    }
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

    /// The world a snapshot was taken of, on the loaded content. Exact:
    /// a Content ID the content has not is [`SnapshotError::UnknownContent`].
    pub fn restore(bytes: &[u8], regs: Arc<Registries>) -> Result<Self, SnapshotError> {
        Self::restore_with(bytes, regs, false).map(|(world, _)| world)
    }

    /// The world of a snapshot on content that has changed since it was
    /// taken (T5-040, Modding SDK §8), and what was done about each
    /// Content ID the content no longer has:
    ///
    /// - a regiment's unit becomes the placeholder `il:missing_unit`, which
    ///   `regs` must then hold (`Registries::with_missing_unit`;
    ///   [`CampaignWorld::snapshot_needs_missing_unit`] says whether);
    /// - a general's unit becomes his faction's captain;
    /// - a recruitment of the unit, a building standing or being built and
    ///   a technology known or being researched are dropped;
    /// - a faction or the campaign map the content has not, or a map whose
    ///   provinces are not the snapshot's, is an error as in `restore`.
    ///
    /// On content that has everything the snapshot names the world is
    /// `restore`'s and the notes are empty.
    pub fn restore_lenient(
        bytes: &[u8],
        regs: Arc<Registries>,
    ) -> Result<(Self, Vec<RestoreNote>), SnapshotError> {
        Self::restore_with(bytes, regs, true)
    }

    /// Whether a snapshot names a regiment's unit the content has not, the
    /// placeholder itself included: a lenient restore then needs registries
    /// with `il:missing_unit`.
    pub fn snapshot_needs_missing_unit(
        bytes: &[u8],
        regs: &Registries,
    ) -> Result<bool, SnapshotError> {
        let snap = decode(bytes)?;
        Ok(snap
            .armies
            .iter()
            .flat_map(|a| &a.regiments)
            .any(|r| regs.units.lookup(&r.unit).is_none()))
    }

    fn restore_with(
        bytes: &[u8],
        regs: Arc<Registries>,
        lenient: bool,
    ) -> Result<(Self, Vec<RestoreNote>), SnapshotError> {
        let snap = decode(bytes)?;
        let mut notes: Vec<RestoreNote> = Vec::new();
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
        // `Ok(None)` is a thing the content no longer has, which a lenient
        // restore replaces or drops and an exact one refuses.
        let unit = |id: &ContentId| found(regs.units.lookup(id), id, lenient);
        let building = |id: &ContentId| found(regs.buildings.lookup(id), id, lenient);
        let tech = |id: &ContentId| found(regs.technologies.lookup(id), id, lenient);
        let missing_unit = regs.missing_unit();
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
                match tech(id)? {
                    Some(t) => {
                        known.insert(t);
                    }
                    None => notes.push(RestoreNote::TechnologyDropped(id.clone())),
                }
            }
            let research = match &f.research {
                None => None,
                Some((id, points)) => match tech(id)? {
                    Some(t) => Some((t, *points)),
                    None => {
                        notes.push(RestoreNote::TechnologyDropped(id.clone()));
                        None
                    }
                },
            };
            factions.push(Faction {
                id: FactionId(i as u8),
                content: regs
                    .factions
                    .lookup(&f.content)
                    .ok_or_else(|| unknown(&f.content))?,
                human: f.human,
                rebels: f.rebels,
                treasury: f.treasury,
                research,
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
            let mut buildings = Vec::with_capacity(p.buildings.len());
            for id in &p.buildings {
                match building(id)? {
                    Some(b) => buildings.push(b),
                    None => notes.push(RestoreNote::BuildingDropped(id.clone())),
                }
            }
            let construction = match &p.construction {
                None => None,
                Some((id, turns)) => match building(id)? {
                    Some(b) => Some((b, *turns)),
                    None => {
                        notes.push(RestoreNote::BuildingDropped(id.clone()));
                        None
                    }
                },
            };
            let mut recruiting = Vec::with_capacity(p.recruiting.len());
            for (id, turns) in &p.recruiting {
                match unit(id)? {
                    Some(u) => recruiting.push((u, *turns)),
                    None => notes.push(RestoreNote::RecruitDropped(id.clone())),
                }
            }
            provinces.push(Province {
                id: ProvinceId(i as u16),
                owner: p.owner,
                population: p.population,
                tax_level: p.tax_level,
                public_order: p.public_order,
                buildings,
                construction,
                recruiting,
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
                let unit = match unit(&r.unit)? {
                    Some(u) => u,
                    None => {
                        notes.push(RestoreNote::UnitReplaced(r.unit.clone()));
                        missing_unit.ok_or_else(|| unknown(&r.unit))?
                    }
                };
                regiments.push(CampaignRegiment {
                    id: r.id,
                    unit,
                    count: r.count,
                    experience_points: r.experience_points,
                });
            }
            let general_unit = match unit(&a.general_unit)? {
                Some(u) => u,
                None => {
                    // The captain of his faction, as `captain_unit` finds
                    // him: the first general in its roster.
                    let faction: &Faction = &factions[usize::from(a.faction.0)];
                    let captain = regs
                        .factions
                        .get(faction.content)
                        .units
                        .iter()
                        .copied()
                        .find(|u| regs.units.get(*u).category == UnitCategory::General)
                        .ok_or_else(|| unknown(&a.general_unit))?;
                    notes.push(RestoreNote::GeneralReplaced(a.general_unit.clone()));
                    captain
                }
            };
            armies.insert(
                a.id,
                Army {
                    id: a.id,
                    faction: a.faction,
                    province: a.province,
                    general: General {
                        unit: general_unit,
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

        let world = CampaignWorld {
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
        };
        Ok((world, notes))
    }
}

/// What a lookup found, or what to do about nothing found.
fn found<T>(handle: Option<T>, id: &ContentId, lenient: bool) -> Result<Option<T>, SnapshotError> {
    match handle {
        Some(h) => Ok(Some(h)),
        None if lenient => Ok(None),
        None => Err(SnapshotError::UnknownContent(id.clone())),
    }
}

/// A snapshot's bytes as its fields. The version is the first: it is read
/// before the rest, so an old snapshot is named as old and not as broken.
fn decode(bytes: &[u8]) -> Result<Snap, SnapshotError> {
    let (found, _) = postcard::take_from_bytes::<u32>(bytes)
        .map_err(|e| SnapshotError::Decode(e.to_string()))?;
    if found != CAMPAIGN_SNAPSHOT_VERSION {
        return Err(SnapshotError::Version {
            found,
            expected: CAMPAIGN_SNAPSHOT_VERSION,
        });
    }
    postcard::from_bytes(bytes).map_err(|e| SnapshotError::Decode(e.to_string()))
}

#[cfg(test)]
mod tests {
    use il_data::{ContentId, MISSING_UNIT};

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::economy::tests::{ROME, flagship, id, regs};
    use crate::world::CampaignStart;

    /// The flagship's content with a unit, a general, a building and a
    /// technology the flagship has not: what a save was written with
    /// before a mod was taken away.
    fn richer() -> Arc<Registries> {
        let base = regs();
        let mut more = (*base).clone();
        let mut unit = base
            .units
            .get(base.units.lookup(&id("rome:hastati")).unwrap())
            .clone();
        unit.id = id("gone:spearmen");
        more.units.insert(unit).unwrap();
        let general = base
            .units
            .iter()
            .find(|(_, u)| u.category == UnitCategory::General)
            .unwrap()
            .1;
        let mut general = general.clone();
        general.id = id("gone:warlord");
        more.units.insert(general).unwrap();
        let mut building = base.buildings.iter().next().unwrap().1.clone();
        building.id = id("gone:hall");
        more.buildings.insert(building).unwrap();
        let mut technology = base.technologies.iter().next().unwrap().1.clone();
        technology.id = id("gone:lore");
        more.technologies.insert(technology).unwrap();
        Arc::new(more)
    }

    /// A campaign on the richer content that uses each of the four.
    fn saved_with_more() -> (CampaignWorld, Vec<u8>) {
        let more = richer();
        let start = CampaignStart {
            map: id("rome:mediterranean"),
            seed: 1,
            humans: vec![id("rome:rome")],
        };
        let mut world = CampaignWorld::new(&start, more.clone()).unwrap();
        let unit = more.units.lookup(&id("gone:spearmen")).unwrap();
        let general = more.units.lookup(&id("gone:warlord")).unwrap();
        let building = more.buildings.lookup(&id("gone:hall")).unwrap();
        let technology = more.technologies.lookup(&id("gone:lore")).unwrap();
        let army = world
            .armies
            .values_mut()
            .find(|a| a.faction == ROME)
            .unwrap();
        army.regiments[0].unit = unit;
        army.general.unit = general;
        world.provinces[0].buildings.push(building);
        world.provinces[1].construction = Some((building, 2));
        world.provinces[0].recruiting.push((unit, 1));
        world.factions[0].known.insert(technology);
        world.factions[1].research = Some((technology, 3));
        let bytes = world.snapshot();
        (world, bytes)
    }

    #[test]
    fn on_unchanged_content_a_lenient_restore_is_the_exact_one() {
        let mut world = flagship();
        world
            .apply(&world.command(ROME, CampaignCommandKind::EndTurn))
            .unwrap();
        let bytes = world.snapshot();
        assert!(!CampaignWorld::snapshot_needs_missing_unit(&bytes, &regs()).unwrap());
        let exact = CampaignWorld::restore(&bytes, regs()).unwrap();
        let (lenient, notes) = CampaignWorld::restore_lenient(&bytes, regs()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(lenient.hash(), world.hash());
        assert_eq!(lenient.snapshot(), exact.snapshot());
        assert_eq!(lenient.snapshot(), bytes);
    }

    #[test]
    fn what_the_content_no_longer_has_is_replaced_or_dropped_kind_by_kind() {
        let (_, bytes) = saved_with_more();
        // Exact: refused, naming the first thing that is gone.
        assert!(matches!(
            CampaignWorld::restore(&bytes, regs()),
            Err(SnapshotError::UnknownContent(_))
        ));
        // Lenient without the placeholder: the regiment has nothing to
        // become.
        assert!(CampaignWorld::snapshot_needs_missing_unit(&bytes, &regs()).unwrap());
        assert_eq!(
            CampaignWorld::restore_lenient(&bytes, regs()).err(),
            Some(SnapshotError::UnknownContent(id("gone:spearmen")))
        );
        let with = Arc::new(regs().with_missing_unit().unwrap());
        let (world, mut notes) = CampaignWorld::restore_lenient(&bytes, with.clone()).unwrap();
        notes.sort();
        let gone = |text: &str| -> ContentId { id(text) };
        assert_eq!(
            notes,
            vec![
                RestoreNote::UnitReplaced(gone("gone:spearmen")),
                RestoreNote::GeneralReplaced(gone("gone:warlord")),
                RestoreNote::RecruitDropped(gone("gone:spearmen")),
                RestoreNote::BuildingDropped(gone("gone:hall")),
                RestoreNote::BuildingDropped(gone("gone:hall")),
                RestoreNote::TechnologyDropped(gone("gone:lore")),
                RestoreNote::TechnologyDropped(gone("gone:lore")),
            ]
        );
        let army = world.armies.values().find(|a| a.faction == ROME).unwrap();
        assert_eq!(
            with.units.id_of(army.regiments[0].unit).as_str(),
            MISSING_UNIT
        );
        assert_eq!(Some(army.general.unit), world.captain_unit(ROME));
        let fresh = flagship();
        assert_eq!(world.provinces[0].buildings, fresh.provinces[0].buildings);
        assert_eq!(world.provinces[1].construction, None);
        assert_eq!(world.provinces[0].recruiting, fresh.provinces[0].recruiting);
        assert_eq!(world.factions[0].known, fresh.factions[0].known);
        assert_eq!(world.factions[1].research, None);

        // The world goes on, and a save of it loads again: it names the
        // placeholder, which is then no missing thing.
        let mut world = world;
        world
            .apply(&world.command(ROME, CampaignCommandKind::EndTurn))
            .unwrap();
        let again = world.snapshot();
        assert!(CampaignWorld::snapshot_needs_missing_unit(&again, &regs()).unwrap());
        let (back, notes) = CampaignWorld::restore_lenient(&again, with.clone()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.hash(), world.hash());
        assert_eq!(
            CampaignWorld::restore(&again, with).unwrap().hash(),
            world.hash()
        );
    }

    #[test]
    fn a_faction_the_content_has_not_refuses_even_a_lenient_restore() {
        let more = {
            let base = regs();
            let mut more = (*base).clone();
            let rome = base.factions.lookup(&id("rome:rome")).unwrap();
            let mut faction = base.factions.get(rome).clone();
            faction.id = id("gone:league");
            more.factions.insert(faction).unwrap();
            Arc::new(more)
        };
        let mut world = CampaignWorld::new(
            &CampaignStart {
                map: id("rome:mediterranean"),
                seed: 1,
                humans: vec![id("rome:rome")],
            },
            more.clone(),
        )
        .unwrap();
        world.factions[1].content = more.factions.lookup(&id("gone:league")).unwrap();
        let bytes = world.snapshot();
        assert_eq!(
            CampaignWorld::restore_lenient(&bytes, regs()).err(),
            Some(SnapshotError::UnknownContent(id("gone:league")))
        );
    }
}
