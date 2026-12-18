//! Iron Legion headless campaign simulation (TDD §9, Simulation Spec §14).
//!
//! The campaign is plain data walked in id order (decision of 2026-12-13):
//! factions, provinces and armies in `Vec`s and a `BTreeMap`, stepped once
//! a turn by a fixed list of functions. No entity store, no scheduler, no
//! threads; all arithmetic is `Scalar` and integers.
//!
//! As built by T5-020 this is the skeleton: the world is made from a
//! campaign map's start block, takes commands, ends turns, hashes,
//! snapshots and is viewed. Every step of a turn but the last, destruction
//! and victory, does nothing until its task (see [`turn`]).

pub mod ai;
pub mod apply_result;
pub mod autoresolve;
pub mod battle;
pub mod codes;
pub mod command;
pub mod diplomacy;
pub mod economy;
pub mod event;
pub mod hash;
pub mod order;
pub mod phase;
pub mod recruit;
pub mod research;
pub mod route;
pub mod snapshot;
pub mod turn;
pub mod view;
pub mod wire;
pub mod world;

pub use ai::{AiChoice, AiSubject};
pub use apply_result::result_fits;
pub use autoresolve::{Odds, odds, statistical};
pub use command::{
    AutoResolveMode, CampaignCommand, CampaignCommandKind, DiplomacyAction, RejectReason, Rejection,
};
pub use diplomacy::{AttitudeTerms, OfferNeed};
pub use economy::{Budget, ProvinceIncome};
pub use event::{CampaignEvent, CampaignOutput, TreatyKind};
pub use order::OrderTerms;
pub use phase::{TurnPhase, Waiting};
pub use route::March;
pub use snapshot::{CAMPAIGN_SNAPSHOT_VERSION, RestoreNote, SnapshotError};
pub use view::{
    AiChoiceView, ArmyOwnView, ArmyView, BattleForceView, CampaignView, FactionOwnView,
    FactionView, OrderedView, PendingBattleView, ProposalView, ProvinceOwnView, ProvinceView,
    RegimentView, RelationView, Viewer,
};
pub use wire::{CampaignRecording, RecordedCommand, ReplayError, WireCommand, WireError};
pub use world::{
    Army, CampaignRegiment, CampaignStart, CampaignWorld, DiplomacyOrder, Faction, General, Offer,
    PendingBattle, Province, Relation, Relations, SetupError,
};
