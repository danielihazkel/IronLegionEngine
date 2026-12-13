//! `CampaignMap` (Modding SDK §4.15, Simulation Spec SIM-CAMP-010,
//! `campaign-map.schema.json`; T5-010): the provinces, the edges of the
//! province graph and the state a new campaign starts from.
//!
//! `resolve` checks what one map can be checked for by itself: its ids,
//! its graph, its geometry and its start block. What needs the other
//! registries (a battle map for every terrain tag, a general's category,
//! a building's level against its settlement, the rules files a campaign
//! needs) is checked by the pipeline once every kind is built.

use std::collections::{BTreeMap, BTreeSet};

use il_core::{S, Scalar, StateHasher, V2, impl_hashable_fieldless_enum};
use serde::Deserialize;

use crate::codes;
use crate::content_id::ContentId;
use crate::de::{de_point, de_points, de_s};
use crate::faction::Faction;
use crate::handle::Handle;
use crate::registry::{ContentKind, Lookup, ResolveError};
use crate::schema::KindTag;
use crate::technology::Building;
use crate::unit_type::UnitType;

/// The extent of a campaign map, in map units (nominally kilometres).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CampaignSize {
    #[serde(deserialize_with = "de_s")]
    pub w: S,
    #[serde(deserialize_with = "de_s")]
    pub h: S,
}

/// A good the map's provinces may hold.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Good {
    pub kind: String,
    pub name_key: String,
}

/// A good a province yields each turn (SIM-CAMP-020).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Resource {
    pub kind: String,
    /// Gold a turn before building effects.
    pub value: u32,
}

/// What an edge of the province graph crosses (SIM-CAMP-011).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum CampaignEdgeKind {
    Land = 0,
    RiverCrossing = 1,
    MountainPass = 2,
    Sea = 3,
}
impl_hashable_fieldless_enum!(CampaignEdgeKind);

/// An edge of the province graph, as its province lists it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CampaignEdge {
    /// The id of the province at the other end.
    pub province: String,
    /// Its index in `CampaignMap::provinces`, set by `resolve`.
    #[serde(skip)]
    pub to: u16,
    /// Movement points on a road, before the kind's multiplier.
    #[serde(deserialize_with = "de_s")]
    pub cost: S,
    pub kind: CampaignEdgeKind,
    #[serde(default)]
    pub road: bool,
}

/// A province's one settlement.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Settlement {
    /// 1 to 3.
    pub tier: u8,
    pub name_key: String,
    #[serde(deserialize_with = "de_point")]
    pub at: V2,
    /// Buildings standing at the start.
    #[serde(default, rename = "buildings")]
    pub building_ids: Vec<ContentId>,
    #[serde(skip)]
    pub buildings: Vec<Handle<Building>>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProvinceDef {
    pub id: String,
    pub name_key: String,
    #[serde(deserialize_with = "de_points")]
    pub polygon: Vec<V2>,
    /// A terrain tag, matched against a battle map's
    /// `campaign_terrain_tags` (SIM-CAMP-013).
    pub terrain: String,
    #[serde(default)]
    pub resources: Vec<Resource>,
    pub settlement: Settlement,
    pub population: u32,
    pub neighbours: Vec<CampaignEdge>,
}

/// A regiment of a starting army.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StartRegiment {
    pub unit_type: ContentId,
    #[serde(skip)]
    pub unit: Option<Handle<UnitType>>,
    /// Soldiers; the unit type's `regiment_size` when absent.
    #[serde(default)]
    pub count: Option<u16>,
    /// Experience level, 0 to 9.
    #[serde(default)]
    pub experience: u8,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StartArmy {
    pub province: String,
    /// Index of `province`, set by `resolve`.
    #[serde(skip)]
    pub at: u16,
    pub general: ContentId,
    #[serde(skip)]
    pub general_unit: Option<Handle<UnitType>>,
    #[serde(default = "d_one_u8")]
    pub general_rank: u8,
    #[serde(default)]
    pub general_name_key: Option<String>,
    pub regiments: Vec<StartRegiment>,
}

fn d_one_u8() -> u8 {
    1
}

/// One playing faction's start.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StartFaction {
    pub faction: ContentId,
    #[serde(skip)]
    pub handle: Option<Handle<Faction>>,
    pub provinces: Vec<String>,
    pub treasury: i64,
    #[serde(default)]
    pub armies: Vec<StartArmy>,
}

/// What stands between two factions at turn 0 when it is not peace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum StartRelationState {
    War = 0,
    Trade = 1,
    Alliance = 2,
}
impl_hashable_fieldless_enum!(StartRelationState);

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StartRelation {
    pub a: ContentId,
    pub b: ContentId,
    pub state: StartRelationState,
}

/// The state a new campaign starts from. Authoritative: a faction's own
/// `starting_provinces` is read only for a faction this block leaves out.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StartDef {
    #[serde(default)]
    pub turn: u32,
    pub year: i32,
    pub rebels: ContentId,
    #[serde(skip)]
    pub rebels_handle: Option<Handle<Faction>>,
    pub factions: Vec<StartFaction>,
    #[serde(default)]
    pub relations: Vec<StartRelation>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CampaignMap {
    pub id: ContentId,
    pub name_key: String,
    pub size: CampaignSize,
    #[serde(default)]
    pub goods: Vec<Good>,
    pub provinces: Vec<ProvinceDef>,
    pub start: StartDef,
    #[serde(default)]
    pub deprecated: Option<String>,
}

impl CampaignMap {
    /// The index of the province with this id.
    pub fn province_index(&self, id: &str) -> Option<u16> {
        self.provinces
            .iter()
            .position(|p| p.id == id)
            .map(|i| i as u16)
    }

    /// The index in `start.factions` of the faction that owns a province
    /// at the start; `None` for a province that begins with the rebels.
    pub fn start_owner(&self, province: &str) -> Option<usize> {
        self.start
            .factions
            .iter()
            .position(|f| f.provinces.iter().any(|p| p == province))
    }

    /// The terrain tags the map's provinces carry, each once, sorted.
    pub fn terrain_tags(&self) -> BTreeSet<&str> {
        self.provinces.iter().map(|p| p.terrain.as_str()).collect()
    }
}

/// Even-odd point-in-polygon (crossing number), as the battle map's.
fn polygon_contains(poly: &[V2], p: V2) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if (a.y <= p.y) != (b.y <= p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn hash_text(h: &mut StateHasher, text: &str) {
    h.write_u32(text.len() as u32);
    h.write_bytes(text.as_bytes());
}

impl CampaignMap {
    fn fault(
        &self,
        errors: &mut Vec<ResolveError>,
        code: codes::Code,
        field: String,
        message: String,
        expected: &str,
    ) {
        errors.push(
            ResolveError::new(field, self.id.clone(), Self::TAG)
                .with_message(code, message)
                .with_expected(expected),
        );
    }

    /// Ids, edges and reachability (SIM-CAMP-010, Modding SDK §4.15).
    fn resolve_graph(&mut self, errors: &mut Vec<ResolveError>) {
        let mut index: BTreeMap<String, u16> = BTreeMap::new();
        for (i, p) in self.provinces.iter().enumerate() {
            if index.insert(p.id.clone(), i as u16).is_some() {
                self.fault(
                    errors,
                    codes::CAMPAIGN_BAD_GRAPH,
                    format!("provinces[{i}].id"),
                    format!("two provinces have the id {:?}", p.id),
                    "an id no other province of the map has",
                );
            }
        }
        // Resolve the far end of every edge.
        let mut faults = Vec::new();
        for (i, p) in self.provinces.iter_mut().enumerate() {
            let mut seen = BTreeSet::new();
            for (j, e) in p.neighbours.iter_mut().enumerate() {
                let field = format!("provinces[{i}].neighbours[{j}]");
                match index.get(&e.province) {
                    None => faults.push((
                        format!("{field}.province"),
                        format!(
                            "{:?} lists the neighbour {:?}, which is no province of the map",
                            p.id, e.province
                        ),
                        "the id of another province of the map",
                    )),
                    Some(&to) if to as usize == i => faults.push((
                        format!("{field}.province"),
                        format!("{:?} lists itself as a neighbour", p.id),
                        "the id of another province of the map",
                    )),
                    Some(&to) => {
                        e.to = to;
                        if !seen.insert(to) {
                            faults.push((
                                format!("{field}.province"),
                                format!("{:?} lists the neighbour {:?} twice", p.id, e.province),
                                "one edge between two provinces",
                            ));
                        }
                    }
                }
                if e.kind == CampaignEdgeKind::Sea && e.road {
                    faults.push((
                        format!("{field}.road"),
                        format!(
                            "the sea edge from {:?} to {:?} has a road",
                            p.id, e.province
                        ),
                        "road: false on a sea edge",
                    ));
                }
            }
        }
        // Every edge is written on both of its provinces, alike.
        for (i, p) in self.provinces.iter().enumerate() {
            for (j, e) in p.neighbours.iter().enumerate() {
                let Some(&to) = index.get(&e.province) else {
                    continue;
                };
                if to as usize == i {
                    continue;
                }
                let back = self.provinces[to as usize]
                    .neighbours
                    .iter()
                    .find(|b| b.province == p.id);
                let same =
                    back.is_some_and(|b| b.cost == e.cost && b.kind == e.kind && b.road == e.road);
                if !same {
                    let how = if back.is_some() {
                        "with another cost, kind or road"
                    } else {
                        "not at all"
                    };
                    faults.push((
                        format!("provinces[{i}].neighbours[{j}]"),
                        format!(
                            "{:?} lists an edge to {:?}, which lists it back {how}",
                            p.id, e.province
                        ),
                        "the same edge on both provinces: the same cost, kind and road",
                    ));
                }
            }
        }
        let had_faults = !faults.is_empty();
        for (field, message, expected) in faults {
            self.fault(errors, codes::CAMPAIGN_BAD_GRAPH, field, message, expected);
        }
        // Every province can be reached from the first.
        if !had_faults && !self.provinces.is_empty() {
            let mut reached = vec![false; self.provinces.len()];
            let mut stack = vec![0usize];
            reached[0] = true;
            while let Some(at) = stack.pop() {
                for e in &self.provinces[at].neighbours {
                    let to = e.to as usize;
                    if !reached[to] {
                        reached[to] = true;
                        stack.push(to);
                    }
                }
            }
            for (i, p) in self.provinces.iter().enumerate() {
                if !reached[i] {
                    self.fault(
                        errors,
                        codes::CAMPAIGN_BAD_GRAPH,
                        format!("provinces[{i}].neighbours"),
                        format!(
                            "{:?} cannot be reached from {:?} over the map's edges",
                            p.id, self.provinces[0].id
                        ),
                        "an edge, of kind sea if need be, that joins it to the rest of the map",
                    );
                }
            }
        }
    }

    /// Outlines inside the map, settlements inside their outlines, goods
    /// the map names.
    fn resolve_geometry(&self, errors: &mut Vec<ResolveError>) {
        let goods: BTreeSet<&str> = self.goods.iter().map(|g| g.kind.as_str()).collect();
        if goods.len() != self.goods.len() {
            self.fault(
                errors,
                codes::INCONSISTENT,
                "goods".to_string(),
                "the map names a good twice".to_string(),
                "each kind once",
            );
        }
        let (w, h) = (self.size.w, self.size.h);
        for (i, p) in self.provinces.iter().enumerate() {
            let outside = p
                .polygon
                .iter()
                .any(|v| v.x < S::ZERO || v.y < S::ZERO || v.x > w || v.y > h);
            if outside {
                self.fault(
                    errors,
                    codes::CAMPAIGN_BAD_GEOMETRY,
                    format!("provinces[{i}].polygon"),
                    format!(
                        "the outline of {:?} leaves the map ({} by {})",
                        p.id, self.size.w, self.size.h
                    ),
                    "every vertex inside size",
                );
            }
            if !polygon_contains(&p.polygon, p.settlement.at) {
                self.fault(
                    errors,
                    codes::CAMPAIGN_BAD_GEOMETRY,
                    format!("provinces[{i}].settlement.at"),
                    format!(
                        "the settlement of {:?} at [{}, {}] lies outside the province's outline",
                        p.id, p.settlement.at.x, p.settlement.at.y
                    ),
                    "a point inside the province's polygon",
                );
            }
            for (j, r) in p.resources.iter().enumerate() {
                if !goods.contains(r.kind.as_str()) {
                    self.fault(
                        errors,
                        codes::INCONSISTENT,
                        format!("provinces[{i}].resources[{j}].kind"),
                        format!(
                            "{:?} yields {:?}, which the map's goods do not name",
                            p.id, r.kind
                        ),
                        "one of the map's goods",
                    );
                }
            }
        }
    }

    /// The start block: factions, provinces owned once, armies at home.
    fn resolve_start(&mut self, lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        self.start.rebels_handle = lookup.handle::<Faction>(&self.start.rebels);
        if self.start.rebels_handle.is_none() {
            errors.push(ResolveError::new(
                "start.rebels",
                self.start.rebels.clone(),
                KindTag::Faction,
            ));
        }
        let province_ids: BTreeMap<String, u16> = self
            .provinces
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.clone(), i as u16))
            .collect();
        let rebels = self.start.rebels.clone();
        let mut faults: Vec<(String, String, &'static str)> = Vec::new();
        let mut listed: BTreeSet<ContentId> = BTreeSet::new();
        let mut owned: BTreeMap<String, ContentId> = BTreeMap::new();
        for (i, f) in self.start.factions.iter_mut().enumerate() {
            let at = format!("start.factions[{i}]");
            f.handle = lookup.handle::<Faction>(&f.faction);
            if f.handle.is_none() {
                errors.push(ResolveError::new(
                    format!("{at}.faction"),
                    f.faction.clone(),
                    KindTag::Faction,
                ));
            }
            if f.faction == rebels {
                faults.push((
                    format!("{at}.faction"),
                    format!(
                        "{} is the map's rebels and cannot be a playing faction",
                        f.faction
                    ),
                    "a faction other than start.rebels",
                ));
            }
            if !listed.insert(f.faction.clone()) {
                faults.push((
                    format!("{at}.faction"),
                    format!("{} is listed twice", f.faction),
                    "each faction once",
                ));
            }
            for (j, p) in f.provinces.iter().enumerate() {
                if !province_ids.contains_key(p) {
                    faults.push((
                        format!("{at}.provinces[{j}]"),
                        format!(
                            "{} starts with {p:?}, which is no province of the map",
                            f.faction
                        ),
                        "the id of a province of the map",
                    ));
                } else if let Some(other) = owned.insert(p.clone(), f.faction.clone()) {
                    faults.push((
                        format!("{at}.provinces[{j}]"),
                        format!("{p:?} starts with both {other} and {}", f.faction),
                        "a province owned by one faction",
                    ));
                }
            }
            for (j, army) in f.armies.iter_mut().enumerate() {
                let army_at = format!("{at}.armies[{j}]");
                match province_ids.get(&army.province) {
                    Some(&index) if f.provinces.contains(&army.province) => army.at = index,
                    _ => faults.push((
                        format!("{army_at}.province"),
                        format!(
                            "an army of {} starts in {:?}, which is not one of its provinces",
                            f.faction, army.province
                        ),
                        "one of the faction's own provinces",
                    )),
                }
                army.general_unit = lookup.handle::<UnitType>(&army.general);
                if army.general_unit.is_none() {
                    errors.push(ResolveError::new(
                        format!("{army_at}.general"),
                        army.general.clone(),
                        KindTag::Unit,
                    ));
                }
                for (k, r) in army.regiments.iter_mut().enumerate() {
                    r.unit = lookup.handle::<UnitType>(&r.unit_type);
                    if r.unit.is_none() {
                        errors.push(ResolveError::new(
                            format!("{army_at}.regiments[{k}].unit_type"),
                            r.unit_type.clone(),
                            KindTag::Unit,
                        ));
                    }
                }
            }
        }
        let mut pairs = BTreeSet::new();
        for (i, r) in self.start.relations.iter().enumerate() {
            let at = format!("start.relations[{i}]");
            for (name, id) in [("a", &r.a), ("b", &r.b)] {
                if !listed.contains(id) {
                    faults.push((
                        format!("{at}.{name}"),
                        format!("{id} is not one of start.factions"),
                        "a faction the start block lists",
                    ));
                }
            }
            let pair = if r.a <= r.b {
                (r.a.clone(), r.b.clone())
            } else {
                (r.b.clone(), r.a.clone())
            };
            if r.a == r.b || !pairs.insert(pair) {
                faults.push((
                    at,
                    format!(
                        "the relation of {} and {} is given twice, or with itself",
                        r.a, r.b
                    ),
                    "one entry for a pair of two different factions",
                ));
            }
        }
        for (field, message, expected) in faults {
            self.fault(errors, codes::CAMPAIGN_BAD_START, field, message, expected);
        }
    }
}

impl ContentKind for CampaignMap {
    const DIR: &'static str = "campaign";
    const TAG: KindTag = KindTag::CampaignMap;

    fn id(&self) -> &ContentId {
        &self.id
    }

    fn resolve(&mut self, lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        for (i, p) in self.provinces.iter_mut().enumerate() {
            p.settlement.buildings.clear();
            for (j, id) in p.settlement.building_ids.iter().enumerate() {
                match lookup.handle::<Building>(id) {
                    Some(h) => p.settlement.buildings.push(h),
                    None => errors.push(ResolveError::new(
                        format!("provinces[{i}].settlement.buildings[{j}]"),
                        id.clone(),
                        KindTag::Building,
                    )),
                }
            }
        }
        self.resolve_graph(errors);
        self.resolve_geometry(errors);
        self.resolve_start(lookup, errors);
    }

    /// Everything the campaign simulation reads. Outlines and display
    /// names are for the renderer and are left out.
    fn hash_content(&self, h: &mut StateHasher) {
        h.write(&self.id);
        h.write(&self.size.w);
        h.write(&self.size.h);
        h.write_u32(self.provinces.len() as u32);
        for p in &self.provinces {
            hash_text(h, &p.id);
            hash_text(h, &p.terrain);
            h.write_u32(p.resources.len() as u32);
            for r in &p.resources {
                hash_text(h, &r.kind);
                h.write_u32(r.value);
            }
            h.write_u8(p.settlement.tier);
            h.write(&p.settlement.at.x);
            h.write(&p.settlement.at.y);
            h.write(&p.settlement.building_ids);
            h.write_u32(p.population);
            h.write_u32(p.neighbours.len() as u32);
            for e in &p.neighbours {
                hash_text(h, &e.province);
                h.write(&e.cost);
                h.write(&e.kind);
                h.write_u8(u8::from(e.road));
            }
        }
        let s = &self.start;
        h.write_u32(s.turn);
        h.write_i32(s.year);
        h.write(&s.rebels);
        h.write_u32(s.factions.len() as u32);
        for f in &s.factions {
            h.write(&f.faction);
            h.write_u32(f.provinces.len() as u32);
            for p in &f.provinces {
                hash_text(h, p);
            }
            h.write_i64(f.treasury);
            h.write_u32(f.armies.len() as u32);
            for a in &f.armies {
                hash_text(h, &a.province);
                h.write(&a.general);
                h.write_u8(a.general_rank);
                h.write_u32(a.regiments.len() as u32);
                for r in &a.regiments {
                    h.write(&r.unit_type);
                    h.write_u16(r.count.unwrap_or(0));
                    h.write_u8(r.experience);
                }
            }
        }
        h.write_u32(s.relations.len() as u32);
        for r in &s.relations {
            h.write(&r.a);
            h.write(&r.b);
            h.write(&r.state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> CampaignMap {
        let text = include_str!("../../../docs/schemas/examples/campaign-map.two_shores.json5");
        let value = crate::json5::parse_json5(text, crate::json5::FileId(0))
            .expect("the example parses")
            .to_json();
        serde_json::from_value(value).expect("the example is a campaign map")
    }

    /// The graph and geometry checks need no other registry.
    fn graph_faults(map: &mut CampaignMap) -> Vec<String> {
        let mut errors = Vec::new();
        map.resolve_graph(&mut errors);
        map.resolve_geometry(&mut errors);
        errors
            .into_iter()
            .map(|e| format!("{} {}", e.code.expect("a code"), e.field))
            .collect()
    }

    #[test]
    fn the_worked_example_has_a_sound_graph() {
        let mut map = example();
        assert_eq!(graph_faults(&mut map), Vec::<String>::new());
        assert_eq!(map.provinces[0].neighbours[1].to, 2, "ostia to delos");
        assert_eq!(map.province_index("naxos"), Some(3));
        assert_eq!(map.start_owner("veii"), Some(0));
        assert_eq!(map.start_owner("naxos"), None, "the rebels'");
        assert_eq!(
            map.terrain_tags().into_iter().collect::<Vec<_>>(),
            ["forest", "hills", "plains"]
        );
    }

    #[test]
    fn a_one_way_edge_a_sea_road_and_an_island_are_refused() {
        let mut one_way = example();
        one_way.provinces[1].neighbours.clear();
        let faults = graph_faults(&mut one_way);
        assert!(
            faults.contains(&"campaign.bad_graph provinces[0].neighbours[0]".to_string()),
            "{faults:?}"
        );

        let mut sea_road = example();
        sea_road.provinces[0].neighbours[1].road = true;
        let faults = graph_faults(&mut sea_road);
        assert!(
            faults.contains(&"campaign.bad_graph provinces[0].neighbours[1].road".to_string()),
            "{faults:?}"
        );

        let mut island = example();
        island.provinces[0].neighbours.truncate(1);
        island.provinces[2].neighbours.truncate(1);
        let faults = graph_faults(&mut island);
        assert_eq!(
            faults,
            [
                "campaign.bad_graph provinces[2].neighbours",
                "campaign.bad_graph provinces[3].neighbours"
            ]
        );

        let mut outside = example();
        outside.provinces[3].settlement.at = outside.provinces[0].settlement.at;
        let faults = graph_faults(&mut outside);
        assert_eq!(faults, ["campaign.bad_geometry provinces[3].settlement.at"]);
    }

    fn hash(map: &CampaignMap) -> u64 {
        let mut h = StateHasher::new();
        map.hash_content(&mut h);
        h.finish().0
    }

    #[test]
    fn the_hash_follows_what_the_simulation_reads() {
        let a = hash(&example());
        let mut cheaper = example();
        cheaper.provinces[0].neighbours[1].cost = crate::de::s(300.0);
        let mut renamed = example();
        renamed.provinces[0].name_key = "rome.provinces.other.name".to_string();
        assert_ne!(a, hash(&cheaper));
        assert_eq!(a, hash(&renamed));
    }
}
