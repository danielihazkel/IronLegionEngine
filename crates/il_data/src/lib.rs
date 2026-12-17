//! Iron Legion data: JSON5 loading, registries, handles, diagnostics (TDD §3).
//!
//! Phase 1 builds the full content framework here: a span-carrying JSON5
//! parser, manifests, discovery and load order (T1-020); schema validation
//! (T1-021); override and merge semantics (T1-022); every registry, the
//! rules and the content hash (T1-023); localisation (T1-024); hot reload
//! (T1-025). The only crate that touches the filesystem at load.

pub mod ability;
pub mod ai;
pub mod campaign_map;
pub mod codes;
pub mod content_id;
pub mod de;
pub mod diagnostic;
pub mod discover;
pub mod engine;
pub mod faction;
pub mod formation;
pub mod handle;
#[cfg(feature = "hot-reload")]
pub mod hot_reload;
pub mod json5;
pub mod load_order;
pub mod loader;
pub mod locale;
pub mod manifest;
pub mod map_def;
pub mod merge;
pub mod music_set;
pub mod pipeline;
pub mod registries;
pub mod registry;
pub mod rules;
pub mod schema;
pub mod sound_set;
pub mod source;
pub mod sprite_set;
pub mod technology;
pub mod text;
pub mod unit_type;
pub mod validate;
pub mod zone;

pub use ability::{Ability, Effect, Stacking, Stat, Targeting};
pub use ai::{
    ActionDef, ActionKind, AiActionSet, AiProfile, CampaignProfile, Channel, Consideration, Curve,
    InputId, InputScope, TreatyName,
};
pub use campaign_map::{
    CampaignEdge, CampaignEdgeKind, CampaignMap, CampaignSize, Good, ProvinceDef, Resource,
    Settlement, StartArmy, StartDef, StartFaction, StartRegiment, StartRelation,
    StartRelationState,
};
pub use codes::{Code, CodeInfo};
pub use content_id::{ContentId, InvalidContentId};
pub use de::Rgb;
pub use diagnostic::{Diagnostic, Diagnostics, Severity};
pub use discover::discover;
pub use faction::{DiplomacyPersonality, Faction};
pub use formation::{FormationTemplate, GroupFormationTemplate, GroupKind, Layout, RoleZone};
pub use handle::Handle;
pub use load_order::{
    Edge, EdgeKind, LoadOrderError, LoadedMod, ModSet, ModWarning, resolve_load_order,
};
pub use locale::{FALLBACK_LANGUAGE, Locale};
pub use manifest::{Dependency, Manifest, ManifestWithPath, read_manifest};
pub use map_def::{
    DeploymentZone, HeightmapRef, MapDef, MapEdge, MapSize, ReinforcementEdge, River, ZonePolygon,
    heightmap_path_for, write_map,
};
pub use merge::{KindAccumulator, MergedItem, Tombstone};
pub use music_set::{MusicSet, MusicStates};
pub use pipeline::{check_campaign_map, discover_set, load, load_report, load_roots};
pub use registries::{MISSING_UNIT, MISSING_UNIT_NAME_KEY, ModInfo, Registries};
pub use registry::{ContentKind, DuplicateId, Lookup, Registry, ResolveError};
pub use rules::{
    AcceptThreshold, AttitudeWeights, AutoresolveRules, BattleFlowRules, Binding, CampaignRules,
    CombatRules, DiplomacyRules, FatigueRules, FormationRules, GeneralRules, InitialAttitude,
    InputBindings, MoraleRules, MoraleWeights, MovementRules, Rules, StateMults, StateMultsTable,
    TimeoutWinner, VisibilityRules, WeatherKindRules, WeatherRules, WeatherTint, WeatherWeights,
};
pub use schema::KindTag;
pub use sound_set::{EventSounds, Roar, SoundEvent, SoundSet, Zoom};
pub use source::{SourceFile, Sources};
pub use sprite_set::{Anim, SpriteSet};
pub use technology::{
    Building, BuildingEffect, BuildingEffectKind, FactionStat, Prerequisite, TechEffect, Technology,
};
pub use unit_type::{ExperienceTier, ProjectileArc, Ranged, UnitCategory, UnitSounds, UnitType};
pub use validate::{validate_merged, validate_value};
pub use zone::ZoneType;
