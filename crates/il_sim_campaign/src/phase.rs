//! The phases of a turn and whose move it is (SIM-CAMP-001).

use il_core::{BattleId, FactionId, impl_hashable_fieldless_enum};
use serde::{Deserialize, Serialize};

/// Where a turn stands. The world rests in `PlayerPhase` while factions a
/// person or an agent plays have orders to give, and in `Resolution` while
/// a battle waits for its result; it passes through the others inside
/// `end_turn`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TurnPhase {
    TurnStart = 0,
    PlayerPhase = 1,
    AiPhase = 2,
    Resolution = 3,
    TurnEnd = 4,
}
impl_hashable_fieldless_enum!(TurnPhase);

impl TurnPhase {
    /// The name the tools print.
    pub const fn name(self) -> &'static str {
        match self {
            TurnPhase::TurnStart => "turn_start",
            TurnPhase::PlayerPhase => "player_phase",
            TurnPhase::AiPhase => "ai_phase",
            TurnPhase::Resolution => "resolution",
            TurnPhase::TurnEnd => "turn_end",
        }
    }
}

/// Whose move it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Waiting {
    /// The played factions that have not ended their turn, in id order.
    Orders(Vec<FactionId>),
    /// A battle to be resolved before the turn goes on.
    Battle(BattleId),
    /// Nobody: every faction is the engine's, and `end_turn` plays on.
    Nothing,
}
