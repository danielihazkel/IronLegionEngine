//! `SpriteSet`: the frame table of one sprite sheet (`sprite-set.schema.json`,
//! TDD §10.1). Render-only, so it is neither hashed nor read by the sim.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::content_id::ContentId;
use crate::registry::ContentKind;
use crate::schema::KindTag;

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Anim {
    pub first: u32,
    pub count: u32,
    pub fps: f32,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SpriteSet {
    pub id: ContentId,
    /// PNG path relative to the mod's assets root.
    pub atlas: String,
    pub frame_w: u32,
    pub frame_h: u32,
    #[serde(default = "d_facings")]
    pub facings: u32,
    pub columns: u32,
    /// Pixel of a frame that sits on the ground position.
    pub origin: [f32; 2],
    /// The states by name. The engine plays `idle` and `walk` always,
    /// `attack` for a soldier who is fighting when the set has it, and
    /// shows the last frame of `die` for the fallen (T4-044).
    pub anims: BTreeMap<String, Anim>,
    /// The team mask (T4-044): an 8-bit grey PNG the size of the sheet,
    /// white where the side's colour applies in full. Without one the
    /// whole sheet is tinted.
    #[serde(default)]
    pub mask: Option<String>,
    /// The card icon, a PNG the battle UI shows on a regiment's card.
    #[serde(default)]
    pub icon: Option<String>,
    /// The icon's team mask, the size of the icon.
    #[serde(default)]
    pub icon_mask: Option<String>,
    #[serde(default)]
    pub deprecated: Option<String>,
}

fn d_facings() -> u32 {
    8
}

impl SpriteSet {
    /// The column a corpse is drawn with: the last frame of `die`.
    pub fn corpse_column(&self) -> Option<u32> {
        self.anims
            .get("die")
            .filter(|a| a.count > 0)
            .map(|a| a.first + a.count - 1)
    }
}

impl ContentKind for SpriteSet {
    const DIR: &'static str = "sprites";
    const TAG: KindTag = KindTag::SpriteSet;

    fn id(&self) -> &ContentId {
        &self.id
    }
}
