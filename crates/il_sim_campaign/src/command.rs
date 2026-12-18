//! Campaign commands and why one is refused (SIM-CAMP-002, TDD §9).
//!
//! A command belongs to one faction and carries that faction's sequence
//! number. The world holds content by handle; on the wire and in a
//! recording a command names content by Content ID and a province by its
//! id in the map file (the play protocol's business, T5-028).

use core::fmt;

use il_core::{ArmyId, BattleId, FactionId, ProvinceId};
use il_data::{Building, Handle, Technology, UnitType};
use il_sim_battle::BattleResult;
use serde::{Deserialize, Serialize};

/// What one faction may ask of another (SIM-CAMP-030).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum DiplomacyAction {
    DeclareWar = 0,
    Break = 1,
    ProposePeace = 2,
    ProposeTrade = 3,
    ProposeAlliance = 4,
    Accept = 5,
    Decline = 6,
}
il_core::impl_hashable_fieldless_enum!(DiplomacyAction);

/// How a pending battle is resolved without being fought (SIM-CAMP-045).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum AutoResolveMode {
    Statistical = 0,
    Simulated = 1,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CampaignCommandKind {
    MoveArmy {
        army: ArmyId,
        path: Vec<ProvinceId>,
    },
    Recruit {
        province: ProvinceId,
        unit: Handle<UnitType>,
    },
    Build {
        province: ProvinceId,
        building: Handle<Building>,
    },
    Research {
        tech: Handle<Technology>,
    },
    SetTax {
        province: ProvinceId,
        level: u8,
    },
    MergeArmies {
        into: ArmyId,
        from: ArmyId,
    },
    SplitArmy {
        army: ArmyId,
        regiments: Vec<u32>,
    },
    DisbandRegiment {
        army: ArmyId,
        regiment: u32,
    },
    Diplomacy {
        target: FactionId,
        action: DiplomacyAction,
        gold: i64,
    },
    EndTurn,
    AutoResolve {
        battle: BattleId,
        mode: AutoResolveMode,
    },
    ApplyBattleResult {
        battle: BattleId,
        result: Box<BattleResult>,
    },
    /// Calls off the construction a province was given in this turn; its
    /// gold comes back (SIM-CAMP-022; T5-033).
    CancelBuild {
        province: ProvinceId,
    },
    /// Calls off a recruitment a province was given in this turn, by its
    /// place in the province's `recruiting`; its gold comes back
    /// (SIM-CAMP-041; T5-033).
    CancelRecruit {
        province: ProvinceId,
        index: u16,
    },
    /// Takes back the faction's `Diplomacy` orders toward `target` that
    /// wait for Resolution, all of them (SIM-CAMP-030; T5-034).
    WithdrawDiplomacy {
        target: FactionId,
    },
}

impl CampaignCommandKind {
    /// The name the tools print.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::MoveArmy { .. } => "move_army",
            Self::Recruit { .. } => "recruit",
            Self::Build { .. } => "build",
            Self::Research { .. } => "research",
            Self::SetTax { .. } => "set_tax",
            Self::MergeArmies { .. } => "merge_armies",
            Self::SplitArmy { .. } => "split_army",
            Self::DisbandRegiment { .. } => "disband_regiment",
            Self::Diplomacy { .. } => "diplomacy",
            Self::EndTurn => "end_turn",
            Self::AutoResolve { .. } => "auto_resolve",
            Self::ApplyBattleResult { .. } => "apply_battle_result",
            Self::CancelBuild { .. } => "cancel_build",
            Self::CancelRecruit { .. } => "cancel_recruit",
            Self::WithdrawDiplomacy { .. } => "withdraw_diplomacy",
        }
    }
}

/// One command of one faction. `seq` is the faction's sequence number: the
/// world accepts the number it expects next and no other, so a command
/// lost or sent twice is noticed (`CampaignWorld::command` fills it in).
#[derive(Clone, Debug, PartialEq)]
pub struct CampaignCommand {
    pub faction: FactionId,
    pub seq: u32,
    pub kind: CampaignCommandKind,
}

/// Why a command was refused. A refused command has no effect and uses no
/// sequence number.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    /// The faction number is none of the campaign's.
    UnknownFaction,
    /// A destroyed faction gives no command.
    FactionDestroyed,
    /// Given outside the faction's phase: the faction is the engine's, has
    /// ended its turn already, or the turn is being resolved.
    NotYourPhase,
    /// A battle waits for its result; only its answer is taken.
    BattlePending,
    /// An answer to a battle when none waits, or to another battle.
    NoBattlePending,
    /// Not the sequence number the world expects of the faction.
    OutOfSequence,
    UnknownArmy,
    NotYourArmy,
    UnknownProvince,
    NotYourProvince,
    /// A regiment number that is none of the army's.
    UnknownRegiment,
    /// A tax level above 2.
    BadTaxLevel,
    /// A step of a path that is no neighbour of the one before it.
    PathNotConnected,
    /// A step of a path into a province the army may not enter: one of a
    /// faction it is neither friendly to nor at war with.
    PathClosed,
    /// A merge of an army with itself, or of two that stand apart.
    NotSameProvince,
    /// A merge that would pass `campaign.max_regiments_per_army`.
    TooManyRegiments,
    /// A split that takes none of an army's regiments, or all of them.
    LastRegiment,
    /// A diplomacy action aimed at the faction itself, at no faction, or at
    /// the rebels.
    BadTarget,
    /// An answer to a battle from a faction that leads neither side of
    /// it, or that the engine plays.
    NotYourBattle,
    /// A result that is not of the battle that waits: other regiments,
    /// other counts, or numbers that do not add up.
    BadResult,
    /// `AutoResolve` with the mode `Simulated`: the campaign steps no
    /// battle; the tools run it and send its result.
    SimulatedElsewhere,
    /// The command's rule is built by a later task (Phase 5): until then it
    /// is refused after the checks above.
    NotBuilt,
    /// `Recruit` or `Build` of a faction whose treasury is below zero.
    InDebt,
    /// `Recruit` or `Build` that costs more than the treasury holds, a
    /// proposal that offers more gold than it, or an `Accept` of an
    /// offer that asks for more.
    CannotAfford,
    /// `Build` of a building the settlement may not have now: its tier,
    /// its chain, a prerequisite, the faction's culture or a technology
    /// stands in the way.
    CannotBuild,
    /// `Build` in a settlement that is building already.
    AlreadyBuilding,
    /// `Research` of a technology the faction may not research now: it is
    /// of another tree or culture, known already, or a prerequisite is
    /// not known.
    CannotResearch,
    /// `Recruit` of a unit type the settlement's pool does not hold.
    NotInPool,
    /// `Recruit` in a settlement whose recruitment slots are all in use.
    NoRecruitSlot,
    /// `Diplomacy` whose action the relation of the two does not allow.
    BadDiplomacy,
    /// `Accept` or `Decline` with no open offer of the target to answer.
    NoOffer,
    /// `Diplomacy` that carries gold on an action that is no proposal.
    BadGold,
    /// `CancelBuild` where nothing is being built, or `CancelRecruit` of a
    /// place the province's `recruiting` has not.
    NothingToCancel,
    /// `CancelBuild` or `CancelRecruit` of an order given in an earlier
    /// turn: it stands.
    NotThisTurn,
    /// `WithdrawDiplomacy` with no order of the faction toward the target
    /// waiting: none was given this turn, or it was withdrawn already.
    NothingToWithdraw,
}

impl RejectReason {
    /// The name the tools print.
    pub const fn name(self) -> &'static str {
        match self {
            Self::UnknownFaction => "unknown_faction",
            Self::FactionDestroyed => "faction_destroyed",
            Self::NotYourPhase => "not_your_phase",
            Self::BattlePending => "battle_pending",
            Self::NoBattlePending => "no_battle_pending",
            Self::OutOfSequence => "out_of_sequence",
            Self::UnknownArmy => "unknown_army",
            Self::NotYourArmy => "not_your_army",
            Self::UnknownProvince => "unknown_province",
            Self::NotYourProvince => "not_your_province",
            Self::UnknownRegiment => "unknown_regiment",
            Self::BadTaxLevel => "bad_tax_level",
            Self::PathNotConnected => "path_not_connected",
            Self::PathClosed => "path_closed",
            Self::NotSameProvince => "not_same_province",
            Self::TooManyRegiments => "too_many_regiments",
            Self::LastRegiment => "last_regiment",
            Self::BadTarget => "bad_target",
            Self::NotYourBattle => "not_your_battle",
            Self::BadResult => "bad_result",
            Self::SimulatedElsewhere => "simulated_elsewhere",
            Self::NotBuilt => "not_built",
            Self::InDebt => "in_debt",
            Self::CannotAfford => "cannot_afford",
            Self::CannotBuild => "cannot_build",
            Self::AlreadyBuilding => "already_building",
            Self::CannotResearch => "cannot_research",
            Self::NotInPool => "not_in_pool",
            Self::NoRecruitSlot => "no_recruit_slot",
            Self::BadDiplomacy => "bad_diplomacy",
            Self::NoOffer => "no_offer",
            Self::BadGold => "bad_gold",
            Self::NothingToCancel => "nothing_to_cancel",
            Self::NotThisTurn => "not_this_turn",
            Self::NothingToWithdraw => "nothing_to_withdraw",
        }
    }
}

impl fmt::Display for RejectReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A refused command with its reason.
#[derive(Clone, Debug, PartialEq)]
pub struct Rejection {
    pub command: CampaignCommand,
    pub reason: RejectReason,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} of faction {} refused: {}",
            self.command.kind.name(),
            self.command.faction.0,
            self.reason
        )
    }
}
