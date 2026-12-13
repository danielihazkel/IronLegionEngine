//! `Faction` (Modding SDK §4.3, `faction.schema.json`). `ai_profile`
//! resolves to a handle since T2-080. `tech_tree` is a tag: it has the
//! form of a ContentId, names no file, and is what a technology's `tree`
//! is matched against (T5-010).

use il_core::{S, StateHasher};
use serde::Deserialize;

use crate::ai::AiProfile;
use crate::content_id::ContentId;
use crate::de::{Rgb, de_s, s};
use crate::handle::Handle;
use crate::music_set::MusicSet;
use crate::registry::{ContentKind, Lookup, ResolveError};
use crate::schema::KindTag;
use crate::sound_set::SoundSet;
use crate::unit_type::UnitType;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DiplomacyPersonality {
    #[serde(deserialize_with = "de_s", default = "d_half")]
    pub aggression: S,
    #[serde(deserialize_with = "de_s", default = "d_half")]
    pub loyalty: S,
    #[serde(deserialize_with = "de_s", default = "d_half")]
    pub greed: S,
    #[serde(deserialize_with = "de_s", default = "d_half")]
    pub expansionism: S,
}

fn d_half() -> S {
    s(0.5)
}

impl Default for DiplomacyPersonality {
    fn default() -> Self {
        Self {
            aggression: d_half(),
            loyalty: d_half(),
            greed: d_half(),
            expansionism: d_half(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Faction {
    pub id: ContentId,
    pub name_key: String,
    pub culture: String,
    pub colour_primary: Rgb,
    pub colour_secondary: Rgb,
    #[serde(rename = "units")]
    pub unit_ids: Vec<ContentId>,
    #[serde(skip)]
    pub units: Vec<Handle<UnitType>>,
    #[serde(default)]
    pub starting_provinces: Vec<String>,
    pub ai_profile: ContentId,
    /// Resolved from `ai_profile` (T2-080).
    #[serde(skip)]
    pub ai_profile_handle: Option<Handle<AiProfile>>,
    #[serde(default)]
    pub diplomacy_personality: DiplomacyPersonality,
    pub tech_tree: ContentId,
    /// The battle sound set this faction's player hears (T2-100); the app
    /// falls back to the registry's first set when absent.
    #[serde(default)]
    pub sound_set: Option<ContentId>,
    #[serde(skip)]
    pub sound_set_handle: Option<Handle<SoundSet>>,
    /// The music set this faction's player hears (T5-010, played from
    /// T5-060); without it the first set by ContentId. Audio only.
    #[serde(default)]
    pub music_set: Option<ContentId>,
    #[serde(skip)]
    pub music_set_handle: Option<Handle<MusicSet>>,
    #[serde(default)]
    pub deprecated: Option<String>,
}

impl ContentKind for Faction {
    const DIR: &'static str = "factions";
    const TAG: KindTag = KindTag::Faction;

    fn id(&self) -> &ContentId {
        &self.id
    }

    fn resolve(&mut self, lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        self.units.clear();
        for (i, id) in self.unit_ids.iter().enumerate() {
            match lookup.handle::<UnitType>(id) {
                Some(h) => self.units.push(h),
                None => errors.push(ResolveError::new(
                    format!("units[{i}]"),
                    id.clone(),
                    KindTag::Unit,
                )),
            }
        }
        self.ai_profile_handle = lookup.handle::<AiProfile>(&self.ai_profile);
        if self.ai_profile_handle.is_none() {
            errors.push(ResolveError::new(
                "ai_profile",
                self.ai_profile.clone(),
                KindTag::AiProfile,
            ));
        }
        self.sound_set_handle = None;
        if let Some(id) = &self.sound_set {
            self.sound_set_handle = lookup.handle::<SoundSet>(id);
            if self.sound_set_handle.is_none() {
                errors.push(ResolveError::new(
                    "sound_set",
                    id.clone(),
                    KindTag::SoundSet,
                ));
            }
        }
        self.music_set_handle = None;
        if let Some(id) = &self.music_set {
            self.music_set_handle = lookup.handle::<MusicSet>(id);
            if self.music_set_handle.is_none() {
                errors.push(ResolveError::new(
                    "music_set",
                    id.clone(),
                    KindTag::MusicSet,
                ));
            }
        }
    }

    fn hash_content(&self, h: &mut StateHasher) {
        h.write(&self.id);
        h.write_bytes(self.culture.as_bytes());
        h.write_u8(0);
        h.write_bytes(&self.colour_primary.0);
        h.write_bytes(&self.colour_secondary.0);
        h.write(&self.unit_ids);
        h.write(&self.ai_profile);
        h.write(&self.diplomacy_personality.aggression);
        h.write(&self.diplomacy_personality.loyalty);
        h.write(&self.diplomacy_personality.greed);
        h.write(&self.diplomacy_personality.expansionism);
        h.write(&self.tech_tree);
    }
}
