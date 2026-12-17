//! `Registries`: every content kind after a load (TDD §3.2), plus the two
//! hashes peers and saves compare (Networking Spec §4.2, SAD §5.3).

use il_core::StateHasher;

use crate::ability::Ability;
use crate::ai::{AiActionSet, AiProfile};
use crate::campaign_map::CampaignMap;
use crate::faction::Faction;
use crate::formation::{FormationTemplate, GroupFormationTemplate};
use crate::locale::Locale;
use crate::map_def::MapDef;
use crate::music_set::MusicSet;
use crate::registry::{ContentKind, Registry};
use crate::rules::{InputBindings, Rules};
use crate::sound_set::SoundSet;
use crate::sprite_set::SpriteSet;
use crate::technology::{Building, Technology};
use crate::unit_type::UnitType;
use crate::zone::ZoneType;

/// One loaded mod, for save headers and the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModInfo {
    pub id: String,
    pub version: String,
    /// The ids of the mods its manifest depends on (T5-040): what the save
    /// compatibility check needs of a manifest (Modding SDK §8).
    pub dependencies: Vec<String>,
}

/// The id of the engine's placeholder unit (Modding SDK §8, T5-040): what
/// a regiment of a save becomes when the content no longer has its unit.
pub const MISSING_UNIT: &str = "il:missing_unit";
/// The placeholder's name, one of the engine's own strings.
pub const MISSING_UNIT_NAME_KEY: &str = "il.units.missing_unit.name";

#[derive(Clone, Debug)]
pub struct Registries {
    pub units: Registry<UnitType>,
    pub formations: Registry<FormationTemplate>,
    pub group_formations: Registry<GroupFormationTemplate>,
    pub factions: Registry<Faction>,
    pub zones: Registry<ZoneType>,
    pub maps: Registry<MapDef>,
    pub sprite_sets: Registry<SpriteSet>,
    /// T2-100 (audio only, not hashed).
    pub sound_sets: Registry<SoundSet>,
    /// T2-050.
    pub abilities: Registry<Ability>,
    /// T2-080.
    pub ai_action_sets: Registry<AiActionSet>,
    pub ai_profiles: Registry<AiProfile>,
    /// T5-010: the campaign's kinds. Empty in a game of battles.
    pub technologies: Registry<Technology>,
    pub buildings: Registry<Building>,
    pub campaign_maps: Registry<CampaignMap>,
    /// Audio only, not hashed.
    pub music_sets: Registry<MusicSet>,
    pub rules: Rules,
    pub input: InputBindings,
    /// Every mod's `locale/*.json5`, merged in load order.
    pub locale: Locale,
    /// Mods in load order.
    pub mods: Vec<ModInfo>,
    /// xxh3 over `(id, version)` in load order.
    pub mod_list_hash: u64,
    /// xxh3 over every sim-relevant content field, kinds in a fixed order and
    /// items in ContentId order; independent of file order, whitespace, key
    /// order and registry layout.
    pub content_registry_hash: u64,
}

impl Default for Registries {
    /// Empty registries with zeroed rules: for tests and tools that build a
    /// `BattleWorld` without content. Real loads go through the pipeline.
    fn default() -> Self {
        Self {
            units: Registry::new(),
            formations: Registry::new(),
            group_formations: Registry::new(),
            factions: Registry::new(),
            zones: Registry::new(),
            maps: Registry::new(),
            sprite_sets: Registry::new(),
            sound_sets: Registry::new(),
            abilities: Registry::new(),
            ai_action_sets: Registry::new(),
            ai_profiles: Registry::new(),
            technologies: Registry::new(),
            buildings: Registry::new(),
            campaign_maps: Registry::new(),
            music_sets: Registry::new(),
            rules: Rules::zeroed(),
            input: InputBindings::default(),
            locale: Locale::default(),
            mods: Vec::new(),
            mod_list_hash: 0,
            content_registry_hash: 0,
        }
    }
}

fn hash_registry<T: ContentKind>(reg: &Registry<T>, h: &mut StateHasher) {
    h.write_u32(reg.len() as u32);
    for (_, item) in reg.iter() {
        item.hash_content(h);
    }
}

/// A registry added after games had shipped (T5-010): hashed, behind its
/// tag, only when it holds something, so a game without items of the kind
/// keeps the hash it had before the kind existed.
fn hash_later_registry<T: ContentKind>(tag: u8, reg: &Registry<T>, h: &mut StateHasher) {
    if !reg.is_empty() {
        h.write_u8(tag);
        hash_registry(reg, h);
    }
}

impl Registries {
    /// The placeholder unit, in registries [`Registries::with_missing_unit`]
    /// made.
    pub fn missing_unit(&self) -> Option<crate::Handle<UnitType>> {
        crate::ContentId::new(MISSING_UNIT)
            .ok()
            .and_then(|id| self.units.lookup(&id))
    }

    /// These registries with the placeholder unit appended after every
    /// unit (T5-040), for a save that names a unit the content no longer
    /// has. No game's registries hold it otherwise: nothing a game loads
    /// changes its handles, its counts or its content hash, which is kept
    /// as loaded. The placeholder is a copy of the cheapest unit that is
    /// no general (the lowest `cost`, then the lowest Content ID) under
    /// the id [`MISSING_UNIT`] and the engine's name for it, so it draws
    /// and fights; no faction's roster names it. `None` when the content
    /// has no unit to copy; `self` copied as it is when it has the
    /// placeholder already.
    pub fn with_missing_unit(&self) -> Option<Registries> {
        if self.missing_unit().is_some() {
            return Some(self.clone());
        }
        let id = crate::ContentId::new(MISSING_UNIT).ok()?;
        let (_, like) = self
            .units
            .iter()
            .filter(|(_, u)| u.category != crate::UnitCategory::General)
            .min_by(|(_, a), (_, b)| a.cost.cmp(&b.cost).then_with(|| a.id.cmp(&b.id)))?;
        let mut placeholder = like.clone();
        placeholder.id = id;
        placeholder.name_key = MISSING_UNIT_NAME_KEY.to_string();
        let mut out = self.clone();
        out.units.insert(placeholder).ok()?;
        Some(out)
    }

    /// Recomputes `content_registry_hash` from the typed content.
    pub fn compute_content_hash(&self) -> u64 {
        let mut h = StateHasher::new();
        hash_registry(&self.units, &mut h);
        hash_registry(&self.formations, &mut h);
        hash_registry(&self.group_formations, &mut h);
        hash_registry(&self.factions, &mut h);
        hash_registry(&self.zones, &mut h);
        hash_registry(&self.maps, &mut h);
        hash_registry(&self.abilities, &mut h);
        hash_registry(&self.ai_action_sets, &mut h);
        hash_registry(&self.ai_profiles, &mut h);
        self.rules.hash_content(&mut h);
        hash_later_registry(0xD1, &self.technologies, &mut h);
        hash_later_registry(0xD2, &self.buildings, &mut h);
        hash_later_registry(0xD3, &self.campaign_maps, &mut h);
        h.finish().0
    }
}
