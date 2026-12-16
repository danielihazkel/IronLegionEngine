//! What a campaign tells its caller (TDD §9).

use il_core::{ArmyId, BattleId, FactionId, ProvinceId, StateHash, Turn};
use il_data::ContentId;
use il_sim_battle::BattleSetup;
use serde::{Deserialize, Serialize};

use crate::command::{AutoResolveMode, DiplomacyAction};
use crate::phase::Waiting;

/// The kind of a treaty that was signed or broken.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreatyKind {
    Peace,
    Trade,
    Alliance,
}

/// Something that happened. Content is named by Content ID, so an event
/// can be written out as it is: externally tagged, as a battle's events
/// are (`{ "TurnEnded": { "turn": 3, "hash": … } }`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CampaignEvent {
    TurnStarted {
        turn: Turn,
    },
    /// `turn` is the turn that ended; `hash` is taken after the turn number
    /// rose and before the next turn starts (SIM-CAMP-052).
    TurnEnded {
        turn: Turn,
        hash: StateHash,
    },
    BattleRequested {
        id: BattleId,
        province: ProvinceId,
        attacker: FactionId,
        defender: FactionId,
        setup: Box<BattleSetup>,
    },
    BattleResolved {
        id: BattleId,
        winner: Option<FactionId>,
        mode: Option<AutoResolveMode>,
    },
    ProvinceCaptured {
        province: ProvinceId,
        by: FactionId,
        from: FactionId,
    },
    /// An army crossed an edge in Resolution, from `came_from` into
    /// `province` (SIM-CAMP-011).
    ArmyMoved {
        army: ArmyId,
        came_from: ProvinceId,
        province: ProvinceId,
    },
    /// `merged` joined `into` and is gone; `leader` is the army of the two
    /// whose general leads the merged one (SIM-CAMP-002).
    ArmiesMerged {
        into: ArmyId,
        merged: ArmyId,
        leader: ArmyId,
    },
    /// Regiments of `army` left it as the new army `new_army`.
    ArmySplit {
        army: ArmyId,
        new_army: ArmyId,
    },
    RegimentDisbanded {
        faction: FactionId,
        army: ArmyId,
        regiment: u32,
    },
    ArmyCreated {
        army: ArmyId,
    },
    ArmyDestroyed {
        army: ArmyId,
    },
    GeneralDied {
        faction: FactionId,
        army: ArmyId,
    },
    GeneralRansomed {
        faction: FactionId,
        army: ArmyId,
        by: FactionId,
        gold: i64,
    },
    TreatySigned {
        a: FactionId,
        b: FactionId,
        kind: TreatyKind,
    },
    TreatyBroken {
        a: FactionId,
        b: FactionId,
        kind: TreatyKind,
    },
    WarDeclared {
        a: FactionId,
        b: FactionId,
    },
    ProposalReceived {
        from: FactionId,
        to: FactionId,
        action: DiplomacyAction,
        gold: i64,
    },
    ProposalAnswered {
        from: FactionId,
        to: FactionId,
        action: DiplomacyAction,
        accepted: bool,
    },
    /// A diplomacy order that came to nothing: what was ordered no longer
    /// held when Resolution reached it, or an offer found no answer in
    /// time (SIM-CAMP-030).
    DiplomacyLapsed {
        from: FactionId,
        to: FactionId,
        action: DiplomacyAction,
    },
    TechResearched {
        faction: FactionId,
        tech: ContentId,
    },
    BuildingCompleted {
        province: ProvinceId,
        building: ContentId,
    },
    RegimentRecruited {
        army: ArmyId,
        unit: ContentId,
    },
    RebellionSpawned {
        province: ProvinceId,
        army: ArmyId,
    },
    FactionDestroyed {
        faction: FactionId,
    },
    /// A command an engine faction gave itself was refused (T5-026): a
    /// fault of the campaign AI, which decides only what the rules take.
    AiCommandRejected {
        faction: FactionId,
        reason: crate::command::RejectReason,
    },
    CampaignWon {
        faction: FactionId,
    },
}

/// What a command, or a turn played on, gave: the events in the order they
/// happened and whose move it is now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampaignOutput {
    pub events: Vec<CampaignEvent>,
    pub waiting: Waiting,
}
