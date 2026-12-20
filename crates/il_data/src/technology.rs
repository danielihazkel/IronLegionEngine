//! `Technology` and `Building` (Simulation Spec SIM-CAMP-022 and 040,
//! Modding SDK §4.5 and §4.6, `technology.schema.json`,
//! `building.schema.json`; T5-010). Data only: the campaign simulation
//! reads them from T5-022 and T5-023.

use il_core::{S, StateHasher, impl_hashable_fieldless_enum};
use serde::Deserialize;

use crate::content_id::ContentId;
use crate::de::de_s;
use crate::handle::Handle;
use crate::registry::{ContentKind, Lookup, ResolveError};
use crate::schema::KindTag;
use crate::unit_type::UnitType;

/// A number of a faction that a technology's `modifier` changes
/// (SIM-CAMP-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum FactionStat {
    TaxMult = 0,
    Production = 1,
    Movement = 2,
    Upkeep = 3,
    Growth = 4,
    PublicOrder = 5,
    Research = 6,
    Morale = 7,
    RecruitExperience = 8,
}
impl_hashable_fieldless_enum!(FactionStat);

impl FactionStat {
    /// Whether the value is a factor (the others are added).
    pub fn multiplies(self) -> bool {
        matches!(
            self,
            FactionStat::TaxMult
                | FactionStat::Production
                | FactionStat::Movement
                | FactionStat::Upkeep
        )
    }
}

/// One effect of a technology.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TechEffect {
    /// Opens a unit type to the faction's recruitment.
    UnlockUnit {
        target: ContentId,
        #[serde(skip)]
        unit: Option<Handle<UnitType>>,
    },
    /// Opens a building to the faction's settlements.
    UnlockBuilding {
        target: ContentId,
        #[serde(skip)]
        building: Option<Handle<Building>>,
    },
    /// Changes one of the faction's numbers while the technology is known.
    Modifier {
        stat: FactionStat,
        #[serde(deserialize_with = "de_s")]
        value: S,
    },
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Technology {
    pub id: ContentId,
    pub name_key: String,
    #[serde(default)]
    pub description_key: Option<String>,
    /// The tree it belongs to: a tag, matched against `Faction.tech_tree`.
    pub tree: ContentId,
    pub category: String,
    #[serde(default, rename = "prerequisites")]
    pub prerequisite_ids: Vec<ContentId>,
    #[serde(skip)]
    pub prerequisites: Vec<Handle<Technology>>,
    /// Research points it takes.
    pub cost_turns: u16,
    #[serde(default)]
    pub effects: Vec<TechEffect>,
    /// Cultures that may research it; empty = all.
    #[serde(default)]
    pub cultures: Vec<String>,
    #[serde(default)]
    pub deprecated: Option<String>,
}

fn hash_text(h: &mut StateHasher, text: &str) {
    h.write_u32(text.len() as u32);
    h.write_bytes(text.as_bytes());
}

impl ContentKind for Technology {
    const DIR: &'static str = "technologies";
    const TAG: KindTag = KindTag::Technology;

    fn id(&self) -> &ContentId {
        &self.id
    }

    fn resolve(&mut self, lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        self.prerequisites.clear();
        for (i, id) in self.prerequisite_ids.iter().enumerate() {
            if *id == self.id {
                errors.push(
                    ResolveError::new(format!("prerequisites[{i}]"), id.clone(), Self::TAG)
                        .with_message(
                            crate::codes::INCONSISTENT,
                            "a technology cannot be its own prerequisite",
                        )
                        .with_expected("another technology of the same tree"),
                );
                continue;
            }
            match lookup.handle::<Technology>(id) {
                Some(h) => self.prerequisites.push(h),
                None => errors.push(ResolveError::new(
                    format!("prerequisites[{i}]"),
                    id.clone(),
                    Self::TAG,
                )),
            }
        }
        for (i, effect) in self.effects.iter_mut().enumerate() {
            match effect {
                TechEffect::UnlockUnit { target, unit } => {
                    *unit = lookup.handle::<UnitType>(target);
                    if unit.is_none() {
                        errors.push(ResolveError::new(
                            format!("effects[{i}].target"),
                            target.clone(),
                            KindTag::Unit,
                        ));
                    }
                }
                TechEffect::UnlockBuilding { target, building } => {
                    *building = lookup.handle::<Building>(target);
                    if building.is_none() {
                        errors.push(ResolveError::new(
                            format!("effects[{i}].target"),
                            target.clone(),
                            KindTag::Building,
                        ));
                    }
                }
                TechEffect::Modifier { .. } => {}
            }
        }
    }

    fn hash_content(&self, h: &mut StateHasher) {
        h.write(&self.id);
        h.write(&self.tree);
        hash_text(h, &self.category);
        h.write(&self.prerequisite_ids);
        h.write_u16(self.cost_turns);
        h.write_u32(self.effects.len() as u32);
        for effect in &self.effects {
            match effect {
                TechEffect::UnlockUnit { target, .. } => {
                    h.write_u8(0);
                    h.write(target);
                }
                TechEffect::UnlockBuilding { target, .. } => {
                    h.write_u8(1);
                    h.write(target);
                }
                TechEffect::Modifier { stat, value } => {
                    h.write_u8(2);
                    h.write(stat);
                    h.write(value);
                }
            }
        }
        h.write_u32(self.cultures.len() as u32);
        for culture in &self.cultures {
            hash_text(h, culture);
        }
    }
}

/// What a building does for its province or its faction (SIM-CAMP-022).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum BuildingEffectKind {
    /// Units of `tier` up to the value may be recruited; the greatest counts.
    RecruitTier = 0,
    /// More recruitments at once.
    RecruitSlots = 1,
    TaxMult = 2,
    Production = 3,
    Growth = 4,
    PublicOrder = 5,
    /// Regiments added to the settlement's garrison.
    Garrison = 6,
    /// Research points a turn.
    Research = 7,
    /// Morale points every regiment of the faction that holds the
    /// province starts its battles with (SIM-CAMP-022, T5-072).
    BattleMorale = 8,
}
impl_hashable_fieldless_enum!(BuildingEffectKind);

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BuildingEffect {
    pub kind: BuildingEffectKind,
    #[serde(deserialize_with = "de_s")]
    pub value: S,
}

/// What a building's `prerequisites` entry turned out to name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prerequisite {
    Building(Handle<Building>),
    Technology(Handle<Technology>),
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Building {
    pub id: ContentId,
    pub name_key: String,
    #[serde(default)]
    pub description_key: Option<String>,
    /// A settlement holds one building of a chain.
    pub chain: String,
    /// 1 to 3: level `n` needs a settlement of tier `n` and the level below.
    #[serde(default = "d_one_u8")]
    pub level: u8,
    pub cost: u32,
    pub build_turns: u16,
    pub maintenance: u32,
    #[serde(default, rename = "prerequisites")]
    pub prerequisite_ids: Vec<ContentId>,
    /// Resolved from `prerequisites`: each a building or a technology.
    #[serde(skip)]
    pub prerequisites: Vec<Prerequisite>,
    #[serde(default)]
    pub effects: Vec<BuildingEffect>,
    #[serde(default)]
    pub cultures: Vec<String>,
    #[serde(default)]
    pub deprecated: Option<String>,
}

fn d_one_u8() -> u8 {
    1
}

impl Building {
    /// The sum of the effects of one kind.
    pub fn effect(&self, kind: BuildingEffectKind) -> Option<S> {
        let mut found = None;
        for e in self.effects.iter().filter(|e| e.kind == kind) {
            found = Some(found.map_or(e.value, |sum: S| sum + e.value));
        }
        found
    }
}

impl ContentKind for Building {
    const DIR: &'static str = "buildings";
    const TAG: KindTag = KindTag::Building;

    fn id(&self) -> &ContentId {
        &self.id
    }

    fn resolve(&mut self, lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        self.prerequisites.clear();
        for (i, id) in self.prerequisite_ids.iter().enumerate() {
            if let Some(h) = lookup.handle::<Building>(id) {
                if *id == self.id {
                    errors.push(
                        ResolveError::new(format!("prerequisites[{i}]"), id.clone(), Self::TAG)
                            .with_message(
                                crate::codes::INCONSISTENT,
                                "a building cannot be its own prerequisite",
                            )
                            .with_expected("another building, or a technology"),
                    );
                } else {
                    self.prerequisites.push(Prerequisite::Building(h));
                }
            } else if let Some(h) = lookup.handle::<Technology>(id) {
                self.prerequisites.push(Prerequisite::Technology(h));
            } else if !lookup.is_invalid(KindTag::Technology, id) {
                errors.push(
                    ResolveError::new(format!("prerequisites[{i}]"), id.clone(), Self::TAG)
                        .with_message(
                            crate::codes::UNKNOWN_REFERENCE,
                            format!(
                                "unknown reference in prerequisites[{i}] {:?}: neither a building nor a technology",
                                id.as_str()
                            ),
                        )
                        .with_expected("an existing building or technology ContentId"),
                );
            }
        }
    }

    fn hash_content(&self, h: &mut StateHasher) {
        h.write(&self.id);
        hash_text(h, &self.chain);
        h.write_u8(self.level);
        h.write_u32(self.cost);
        h.write_u16(self.build_turns);
        h.write_u32(self.maintenance);
        h.write(&self.prerequisite_ids);
        h.write_u32(self.effects.len() as u32);
        for e in &self.effects {
            h.write(&e.kind);
            h.write(&e.value);
        }
        h.write_u32(self.cultures.len() as u32);
        for culture in &self.cultures {
            hash_text(h, culture);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_parse_by_their_kind() {
        let tech: Technology = serde_json::from_value(serde_json::json!({
            "id": "rome:roads", "name_key": "rome.tech.roads", "tree": "rome:tree",
            "category": "economic", "cost_turns": 4,
            "effects": [
                { "kind": "unlock_unit", "target": "rome:principes" },
                { "kind": "unlock_building", "target": "rome:walls_3" },
                { "kind": "modifier", "stat": "tax_mult", "value": 1.1 },
            ],
        }))
        .expect("parses");
        assert_eq!(tech.effects.len(), 3);
        assert!(matches!(
            &tech.effects[2],
            TechEffect::Modifier {
                stat: FactionStat::TaxMult,
                ..
            }
        ));
        assert!(FactionStat::TaxMult.multiplies());
        assert!(!FactionStat::Morale.multiplies());

        let b: Building = serde_json::from_value(serde_json::json!({
            "id": "rome:walls_1", "name_key": "rome.buildings.walls_1", "chain": "walls",
            "cost": 300, "build_turns": 2, "maintenance": 10,
            "effects": [{ "kind": "garrison", "value": 1 }, { "kind": "public_order", "value": 5 }],
        }))
        .expect("parses");
        assert_eq!(b.level, 1);
        assert_eq!(
            b.effect(BuildingEffectKind::Garrison),
            Some(crate::de::s(1.0))
        );
        assert_eq!(b.effect(BuildingEffectKind::Research), None);

        // T5-072: a holy place.
        let shrine: Building = serde_json::from_value(serde_json::json!({
            "id": "rome:shrine", "name_key": "rome.buildings.shrine", "chain": "shrine",
            "cost": 300, "build_turns": 2, "maintenance": 0,
            "effects": [{ "kind": "battle_morale", "value": 8 }],
        }))
        .expect("parses");
        assert_eq!(
            shrine.effect(BuildingEffectKind::BattleMorale),
            Some(crate::de::s(8.0))
        );
    }
}
