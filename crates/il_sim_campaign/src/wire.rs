//! Commands as they are written down (SIM-CAMP-002): on the wire of the
//! play protocol and in a recording a command names content by Content ID,
//! a faction by its Content ID and a province by its id in the map file,
//! so what was written stays true when the content's registries change
//! their order. The world's own form holds handles and numbers.
//!
//! A [`CampaignRecording`] is a campaign as it was played: the map, the
//! seed, the factions someone played and every command the world took, in
//! the order it took them. Played again from the map's start it gives the
//! same hashes, which is what makes a played campaign a test.

use il_core::{ArmyId, BattleId, FactionId, ProvinceId};
use il_data::ContentId;
use il_sim_battle::BattleResult;
use serde::{Deserialize, Serialize};

use crate::command::{
    AutoResolveMode, CampaignCommandKind, DiplomacyAction, RejectReason, Rejection,
};
use crate::event::CampaignOutput;
use crate::world::{CampaignStart, CampaignWorld, SetupError};

/// A command's kind in its written form, externally tagged as a battle's
/// `CommandKind` is: `{ "SetTax": { "province": "latium", "level": 2 } }`,
/// or the bare name of a kind without fields, `"EndTurn"`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum WireCommand {
    MoveArmy {
        army: u16,
        /// Province ids in the order they are walked, the army's own left
        /// out. Empty, and without `to`, it halts the army.
        #[serde(default)]
        path: Vec<String>,
        /// Or the province to go to: the engine finds the cheapest path
        /// over what the army may enter (SIM-CAMP-011).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    Recruit {
        province: String,
        unit: ContentId,
    },
    Build {
        province: String,
        building: ContentId,
    },
    Research {
        tech: ContentId,
    },
    SetTax {
        province: String,
        level: u8,
    },
    MergeArmies {
        into: u16,
        from: u16,
    },
    SplitArmy {
        army: u16,
        regiments: Vec<u32>,
    },
    DisbandRegiment {
        army: u16,
        regiment: u32,
    },
    Diplomacy {
        /// The Content ID of the faction it is aimed at.
        target: ContentId,
        action: DiplomacyAction,
        /// What the proposer pays on acceptance; negative asks for it.
        #[serde(default)]
        gold: i64,
    },
    EndTurn,
    AutoResolve {
        battle: u32,
        mode: AutoResolveMode,
    },
    ApplyBattleResult {
        battle: u32,
        result: Box<BattleResult>,
    },
    CancelBuild {
        province: String,
    },
    CancelRecruit {
        province: String,
        /// The recruitment's place in the province's `recruiting`, from 0.
        index: u16,
    },
    WithdrawDiplomacy {
        /// The Content ID of the faction the waiting orders are aimed at.
        target: ContentId,
    },
}

impl WireCommand {
    /// The variant's name.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::MoveArmy { .. } => "MoveArmy",
            Self::Recruit { .. } => "Recruit",
            Self::Build { .. } => "Build",
            Self::Research { .. } => "Research",
            Self::SetTax { .. } => "SetTax",
            Self::MergeArmies { .. } => "MergeArmies",
            Self::SplitArmy { .. } => "SplitArmy",
            Self::DisbandRegiment { .. } => "DisbandRegiment",
            Self::Diplomacy { .. } => "Diplomacy",
            Self::EndTurn => "EndTurn",
            Self::AutoResolve { .. } => "AutoResolve",
            Self::ApplyBattleResult { .. } => "ApplyBattleResult",
            Self::CancelBuild { .. } => "CancelBuild",
            Self::CancelRecruit { .. } => "CancelRecruit",
            Self::WithdrawDiplomacy { .. } => "WithdrawDiplomacy",
        }
    }
}

/// What a written command names that the content or the map has not.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("no unit type {0} in the loaded content")]
    UnknownUnit(ContentId),
    #[error("no building {0} in the loaded content")]
    UnknownBuilding(ContentId),
    #[error("no technology {0} in the loaded content")]
    UnknownTechnology(ContentId),
    #[error("{0} is not a faction of this campaign")]
    UnknownFaction(ContentId),
    #[error("the campaign map has no province {0:?}")]
    UnknownProvince(String),
    #[error("MoveArmy takes `path` or `to`, and this one has both")]
    PathAndTo,
}

/// One command of a recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedCommand {
    /// The turn it was given in.
    pub turn: u32,
    /// The Content ID of the faction that gave it.
    pub faction: ContentId,
    pub kind: WireCommand,
}

/// A campaign as it was played.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CampaignRecording {
    /// The campaign map's Content ID.
    pub campaign: ContentId,
    pub seed: u64,
    /// The factions someone played, in the order they were named.
    #[serde(default)]
    pub factions: Vec<ContentId>,
    /// Every command the world took, in the order it took them.
    #[serde(default)]
    pub commands: Vec<RecordedCommand>,
}

/// Why a recording does not play again.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ReplayError {
    #[error(transparent)]
    Setup(#[from] SetupError),
    #[error("command {index} of the recording ({kind}, turn {turn}): {error}")]
    Wire {
        index: usize,
        kind: &'static str,
        turn: u32,
        error: WireError,
    },
    #[error("command {index} of the recording ({kind}, turn {turn}) was refused: {reason}")]
    Refused {
        index: usize,
        kind: &'static str,
        turn: u32,
        reason: RejectReason,
    },
    #[error(
        "command {index} of the recording is of turn {turn}, which is behind the campaign's turn {now}"
    )]
    OutOfOrder { index: usize, turn: u32, now: u32 },
}

impl CampaignRecording {
    /// What the recording's campaign starts from.
    pub fn start(&self) -> CampaignStart {
        CampaignStart {
            map: self.campaign.clone(),
            seed: self.seed,
            humans: self.factions.clone(),
        }
    }

    /// Gives `world` the recording's commands of the turn it stands at,
    /// from `*next` on, and moves `*next` past them. The commands of a
    /// turn end with the `EndTurn` that played the turn on, so the world
    /// may stand at the next turn afterwards; where the recording has no
    /// more to say of a turn the caller ends it (`CampaignWorld::end_turn`).
    pub fn feed(
        &self,
        world: &mut CampaignWorld,
        next: &mut usize,
    ) -> Result<Vec<CampaignOutput>, ReplayError> {
        let turn = world.turn().0;
        let mut outputs = Vec::new();
        while let Some(recorded) = self.commands.get(*next) {
            if recorded.turn > turn || world.turn().0 != turn {
                break;
            }
            let index = *next;
            let kind = recorded.kind.name();
            if recorded.turn < turn {
                return Err(ReplayError::OutOfOrder {
                    index,
                    turn: recorded.turn,
                    now: turn,
                });
            }
            let wire = |error| ReplayError::Wire {
                index,
                kind,
                turn,
                error,
            };
            let faction = world
                .faction_of(&recorded.faction)
                .ok_or_else(|| wire(WireError::UnknownFaction(recorded.faction.clone())))?;
            let command = world.command(faction, world.resolve(&recorded.kind).map_err(wire)?);
            match world.apply(&command) {
                Ok(output) => outputs.push(output),
                Err(Rejection { reason, .. }) => {
                    return Err(ReplayError::Refused {
                        index,
                        kind,
                        turn,
                        reason,
                    });
                }
            }
            *next += 1;
        }
        Ok(outputs)
    }
}

impl CampaignWorld {
    /// A written command in the world's own form: content by handle, a
    /// faction and a province by number. An army, a regiment or a battle
    /// is a number in both forms, and whether it exists is `apply`'s to say.
    pub fn resolve(&self, wire: &WireCommand) -> Result<CampaignCommandKind, WireError> {
        let regs = self.regs();
        let province = |name: &String| {
            self.province_of(name)
                .ok_or_else(|| WireError::UnknownProvince(name.clone()))
        };
        Ok(match wire {
            WireCommand::MoveArmy { army, path, to } => {
                let army = ArmyId(*army);
                let path = match to {
                    None => path.iter().map(province).collect::<Result<_, _>>()?,
                    Some(_) if !path.is_empty() => return Err(WireError::PathAndTo),
                    // Where no way leads, the destination alone is the
                    // path, and `apply` says why it cannot be walked.
                    Some(to) => {
                        let to = province(to)?;
                        self.route(army, to).unwrap_or_else(|| vec![to])
                    }
                };
                CampaignCommandKind::MoveArmy { army, path }
            }
            WireCommand::Recruit { province: p, unit } => CampaignCommandKind::Recruit {
                province: province(p)?,
                unit: regs
                    .units
                    .lookup(unit)
                    .ok_or_else(|| WireError::UnknownUnit(unit.clone()))?,
            },
            WireCommand::Build {
                province: p,
                building,
            } => CampaignCommandKind::Build {
                province: province(p)?,
                building: regs
                    .buildings
                    .lookup(building)
                    .ok_or_else(|| WireError::UnknownBuilding(building.clone()))?,
            },
            WireCommand::Research { tech } => CampaignCommandKind::Research {
                tech: regs
                    .technologies
                    .lookup(tech)
                    .ok_or_else(|| WireError::UnknownTechnology(tech.clone()))?,
            },
            WireCommand::SetTax { province: p, level } => CampaignCommandKind::SetTax {
                province: province(p)?,
                level: *level,
            },
            WireCommand::CancelBuild { province: p } => CampaignCommandKind::CancelBuild {
                province: province(p)?,
            },
            WireCommand::CancelRecruit { province: p, index } => {
                CampaignCommandKind::CancelRecruit {
                    province: province(p)?,
                    index: *index,
                }
            }
            WireCommand::MergeArmies { into, from } => CampaignCommandKind::MergeArmies {
                into: ArmyId(*into),
                from: ArmyId(*from),
            },
            WireCommand::SplitArmy { army, regiments } => CampaignCommandKind::SplitArmy {
                army: ArmyId(*army),
                regiments: regiments.clone(),
            },
            WireCommand::DisbandRegiment { army, regiment } => {
                CampaignCommandKind::DisbandRegiment {
                    army: ArmyId(*army),
                    regiment: *regiment,
                }
            }
            WireCommand::Diplomacy {
                target,
                action,
                gold,
            } => CampaignCommandKind::Diplomacy {
                target: self
                    .faction_of(target)
                    .ok_or_else(|| WireError::UnknownFaction(target.clone()))?,
                action: *action,
                gold: *gold,
            },
            WireCommand::WithdrawDiplomacy { target } => CampaignCommandKind::WithdrawDiplomacy {
                target: self
                    .faction_of(target)
                    .ok_or_else(|| WireError::UnknownFaction(target.clone()))?,
            },
            WireCommand::EndTurn => CampaignCommandKind::EndTurn,
            WireCommand::AutoResolve { battle, mode } => CampaignCommandKind::AutoResolve {
                battle: BattleId(*battle),
                mode: *mode,
            },
            WireCommand::ApplyBattleResult { battle, result } => {
                CampaignCommandKind::ApplyBattleResult {
                    battle: BattleId(*battle),
                    result: result.clone(),
                }
            }
        })
    }

    /// The written form of a command of the world's.
    pub fn wire(&self, kind: &CampaignCommandKind) -> WireCommand {
        let regs = self.regs();
        let map = self.map();
        let province = |id: &ProvinceId| {
            map.provinces
                .get(usize::from(id.0))
                .map_or_else(|| format!("#{}", id.0), |p| p.id.clone())
        };
        let faction = |id: FactionId| self.faction_content(id).clone();
        match kind {
            CampaignCommandKind::MoveArmy { army, path } => WireCommand::MoveArmy {
                army: army.0,
                path: path.iter().map(province).collect(),
                to: None,
            },
            CampaignCommandKind::Recruit { province: p, unit } => WireCommand::Recruit {
                province: province(p),
                unit: regs.units.id_of(*unit).clone(),
            },
            CampaignCommandKind::Build {
                province: p,
                building,
            } => WireCommand::Build {
                province: province(p),
                building: regs.buildings.id_of(*building).clone(),
            },
            CampaignCommandKind::Research { tech } => WireCommand::Research {
                tech: regs.technologies.id_of(*tech).clone(),
            },
            CampaignCommandKind::SetTax { province: p, level } => WireCommand::SetTax {
                province: province(p),
                level: *level,
            },
            CampaignCommandKind::CancelBuild { province: p } => WireCommand::CancelBuild {
                province: province(p),
            },
            CampaignCommandKind::CancelRecruit { province: p, index } => {
                WireCommand::CancelRecruit {
                    province: province(p),
                    index: *index,
                }
            }
            CampaignCommandKind::MergeArmies { into, from } => WireCommand::MergeArmies {
                into: into.0,
                from: from.0,
            },
            CampaignCommandKind::SplitArmy { army, regiments } => WireCommand::SplitArmy {
                army: army.0,
                regiments: regiments.clone(),
            },
            CampaignCommandKind::DisbandRegiment { army, regiment } => {
                WireCommand::DisbandRegiment {
                    army: army.0,
                    regiment: *regiment,
                }
            }
            CampaignCommandKind::Diplomacy {
                target,
                action,
                gold,
            } => WireCommand::Diplomacy {
                target: faction(*target),
                action: *action,
                gold: *gold,
            },
            CampaignCommandKind::WithdrawDiplomacy { target } => WireCommand::WithdrawDiplomacy {
                target: faction(*target),
            },
            CampaignCommandKind::EndTurn => WireCommand::EndTurn,
            CampaignCommandKind::AutoResolve { battle, mode } => WireCommand::AutoResolve {
                battle: battle.0,
                mode: *mode,
            },
            CampaignCommandKind::ApplyBattleResult { battle, result } => {
                WireCommand::ApplyBattleResult {
                    battle: battle.0,
                    result: result.clone(),
                }
            }
        }
    }
}
