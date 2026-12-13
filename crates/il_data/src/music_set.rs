//! `MusicSet` (Modding SDK §4.16, TDD §12 `MusicState`,
//! `music-set.schema.json`; T5-010): which tracks play in which state of
//! the game. Audio only: never read by the simulation and not part of the
//! content hash. Played from T5-060.

use serde::Deserialize;

use crate::content_id::ContentId;
use crate::registry::{ContentKind, Lookup, ResolveError};
use crate::schema::KindTag;

/// The tracks of each state, paths under the assets root. An empty list
/// is silence.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MusicStates {
    #[serde(default)]
    pub menu: Vec<String>,
    #[serde(default)]
    pub campaign: Vec<String>,
    #[serde(default)]
    pub battle_calm: Vec<String>,
    #[serde(default)]
    pub battle_fight: Vec<String>,
    #[serde(default)]
    pub victory: Vec<String>,
    #[serde(default)]
    pub defeat: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MusicSet {
    pub id: ContentId,
    pub states: MusicStates,
    /// Milliseconds a change of state fades over.
    #[serde(default = "d_crossfade")]
    pub crossfade_ms: u32,
    /// Engaged soldiers at which a calm battle turns to the fight state.
    #[serde(default = "d_fight_on")]
    pub fight_on: u16,
    /// Engaged soldiers at or below which it may turn calm again.
    #[serde(default = "d_fight_off")]
    pub fight_off: u16,
    /// Milliseconds the count must stay at or below `fight_off` first.
    #[serde(default = "d_calm_hold")]
    pub calm_hold_ms: u32,
    /// Linear gain of every track.
    #[serde(default = "d_one")]
    pub gain: f32,
    #[serde(default)]
    pub deprecated: Option<String>,
}

fn d_crossfade() -> u32 {
    2000
}
fn d_fight_on() -> u16 {
    200
}
fn d_fight_off() -> u16 {
    50
}
fn d_calm_hold() -> u32 {
    8000
}
fn d_one() -> f32 {
    1.0
}

impl ContentKind for MusicSet {
    const DIR: &'static str = "music";
    const TAG: KindTag = KindTag::MusicSet;

    fn id(&self) -> &ContentId {
        &self.id
    }

    /// The one cross-field rule the schema cannot state.
    fn resolve(&mut self, _lookup: &Lookup, errors: &mut Vec<ResolveError>) {
        if self.fight_off >= self.fight_on {
            errors.push(
                ResolveError::new("fight_off", self.id.clone(), KindTag::MusicSet)
                    .with_message(
                        crate::codes::INCONSISTENT,
                        format!(
                            "fight_off ({}) must be below fight_on ({})",
                            self.fight_off, self.fight_on
                        ),
                    )
                    .with_expected("fight_off < fight_on"),
            );
        }
    }
}
