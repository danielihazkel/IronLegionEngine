//! Diagnostic codes of the campaign simulation (Agent Interface Spec §5.1,
//! TDD §3.5): the area `order`, a command a campaign refuses.
//!
//! The codes are names for the variants of [`RejectReason`]; `code()` is an
//! exhaustive match, so a new variant does not compile without a code.
//! Nothing here is hashed, stored in a snapshot or read by a step of the
//! turn.

use il_data::codes::Code;

use crate::command::RejectReason;

il_data::codes! {
    UNKNOWN_FACTION = "order.unknown_faction", "A command of a faction the campaign has not",
        "The command names a faction that is none of this campaign's: its start block does not list it, and it is not the rebels.",
        "Use a faction of the campaign: the observation's `factions` lists them.";
    FACTION_DESTROYED = "order.faction_destroyed", "A command of a destroyed faction",
        "A faction that owns no province and has no army is destroyed, and a destroyed faction gives no command (SIM-CAMP-005).",
        "Nothing can be ordered for it. The observation's `factions` says which factions still live.";
    NOT_YOUR_PHASE = "order.not_your_phase", "A command given outside its faction's phase",
        "A faction gives commands in the PlayerPhase of a turn, until it ends its turn. This command came for a faction the engine plays, for one that has already ended its turn, or while the turn was being resolved (SIM-CAMP-001).",
        "Give commands for a faction you play, before its `EndTurn`. Once every played faction has ended, the turn runs on and the next PlayerPhase opens: `waiting` in the response says whose orders the campaign waits for.";
    BATTLE_PENDING = "order.battle_pending", "A command while a battle waits for its result",
        "The turn stopped at a battle. Until that battle is answered the campaign takes nothing else (SIM-CAMP-012).",
        "Answer the battle first, with `AutoResolve` or `ApplyBattleResult` for the id `waiting` names.";
    NO_BATTLE_PENDING = "order.no_battle_pending", "An answer to a battle that does not wait",
        "`AutoResolve` and `ApplyBattleResult` answer the battle the turn is waiting for. No battle waits, or the id is another battle's.",
        "Read `waiting` in the response: it names the battle when there is one.";
    OUT_OF_SEQUENCE = "order.out_of_sequence", "A command with the wrong sequence number",
        "Each command of a faction carries the faction's next sequence number, counted from 0 over its commands that were taken. This one carried another number: a command was lost, or one was sent twice.",
        "Leave the numbering to the tool that sends the command; a faction's `next_seq` is in its own row of the observation.";
    UNKNOWN_ARMY = "order.unknown_army", "A command for an army that does not exist",
        "No army has this number: it never existed, or it was destroyed or merged away. Army numbers are never used again.",
        "Use an army number from the observation's `armies`.";
    NOT_YOUR_ARMY = "order.not_your_army", "A command for another faction's army",
        "A faction commands its own armies only.",
        "Use one of the faction's own armies: those whose row in the observation has an `own` part.";
    UNKNOWN_PROVINCE = "order.unknown_province", "A command that names a province the map has not",
        "The command names a province that is not on the campaign map.",
        "Use a province id of the map file: the observation's `provinces` lists them.";
    NOT_YOUR_PROVINCE = "order.not_your_province", "A command for another faction's province",
        "Taxes, buildings and recruitment are ordered in a faction's own provinces only.",
        "Use a province the faction owns: those whose row in the observation has an `own` part.";
    UNKNOWN_REGIMENT = "order.unknown_regiment", "A command for a regiment the army has not",
        "The command names a regiment number that is none of the army's.",
        "Use a regiment `id` from the army's row in the observation.";
    BAD_TAX_LEVEL = "order.bad_tax_level", "A tax level that does not exist",
        "A province is taxed at level 0, 1 or 2.",
        "Send 0, 1 or 2.";
    PATH_NOT_CONNECTED = "order.path_not_connected", "A path whose steps are not neighbours",
        "A path names the provinces an army walks, in order, its own province left out: the first must be next to the province the army stands in and each next to the one before. A step of this path is no neighbour of the one before it; or the move named a destination with `to` and no way leads there over provinces the army may enter (SIM-CAMP-011).",
        "Read `neighbours` of each province in the observation, or name the destination with `to` and let the engine find the cheapest path.";
    PATH_CLOSED = "order.path_closed", "A path through a province the army may not enter",
        "An army may enter a province of its own faction, of an ally, or of a faction it is at war with. A step of this path is a province of a faction it is merely at peace or trading with (SIM-CAMP-011).",
        "Walk round it, or change what stands between the two factions first: `relations` in the observation says what does.";
    NOT_SAME_PROVINCE = "order.not_same_province", "A merge of armies that do not stand together",
        "`MergeArmies` joins two different armies of the faction that stand in the same province. These two are one army, or stand in different provinces.",
        "Move one to the other first: an army's `province` is in its row of the observation.";
    TOO_MANY_REGIMENTS = "order.too_many_regiments", "A merge into an army that would be too large",
        "An army holds at most `campaign.max_regiments_per_army` regiments (20), and the two together have more.",
        "Split regiments off one of the two first (`SplitArmy`), or leave them as two armies: both fight a battle in their province, the second as reinforcements.";
    LAST_REGIMENT = "order.last_regiment", "A split that takes none or all of an army's regiments",
        "`SplitArmy` makes a new army of the regiments it names and leaves the rest. It must name at least one regiment and leave at least one.",
        "Name some of the army's regiments and not all of them. To move the whole army, order the army itself.";
    BAD_TARGET = "order.bad_target", "A diplomacy action with no one to receive it",
        "A diplomacy action is aimed at another faction of the campaign. This one was aimed at the faction itself, at a faction the campaign has not, or at the rebels, who make no treaties (SIM-CAMP-030).",
        "Aim it at another faction of the observation's `factions` that is not the rebels.";
    NOT_YOUR_BATTLE = "order.not_your_battle", "An answer to a battle the faction does not lead",
        "The battle the turn waits for is answered by a faction that leads one of its two sides and that a person or an agent plays: the attacker's, or the defender's. This faction leads neither, though an army of it may fight in it as an ally (SIM-CAMP-045).",
        "Answer for the attacker or the defender that `pending_battle` of the observation names, whichever you play.";
    BAD_RESULT = "order.bad_result", "A result that is not of the battle that waits",
        "`ApplyBattleResult` takes the result of the battle the turn waits for: two sides, each with exactly the regiments of the battle's setup, every regiment with the soldiers it went in with and with survivors, fled and killed that add up to them. This result names other regiments or other numbers (SIM-CAMP-044).",
        "Send the `result` of the battle that was fought from the `BattleRequested` setup, unchanged; or answer with `resolve` and let the engine make it.";
    SIMULATED_ELSEWHERE = "order.simulated_elsewhere", "A simulated auto-resolve asked of the campaign itself",
        "The campaign simulation steps no battle. A battle the engine plays for both sides is run by the tools, which then send its result as `ApplyBattleResult`; `AutoResolve` with the mode `Simulated` is therefore refused (SIM-CAMP-045).",
        "In `il_cli play` answer with `resolve { mode: \"Simulated\" }`, which runs the battle and applies its result; `AutoResolve` takes the mode `Statistical`.";
    NOT_BUILT = "order.not_built", "A command whose rule is not built yet",
        "The command is one of the campaign's, and what it names is the faction's own, but the rule that carries it out is built by a later task of Phase 5. It was refused and nothing changed.",
        "`il_cli describe commands` says which campaign commands are carried out today.";
    IN_DEBT = "order.in_debt", "Recruiting or building with a treasury below zero",
        "A faction whose treasury is below zero recruits nothing, builds nothing and replenishes no regiment, and its regiments enter a battle with lower morale (SIM-CAMP-021).",
        "Bring the treasury back to zero or above first: raise a tax level (`SetTax`), disband a regiment whose upkeep the faction cannot carry (`DisbandRegiment`), or wait for income. The observation's `budget` of the faction shows what a turn earns and costs.";
    CANNOT_AFFORD = "order.cannot_afford", "Recruiting or building that the treasury does not cover",
        "The cost of a recruit or of a building is paid when it is ordered, and the treasury holds less than that cost (SIM-CAMP-021). The same holds for the gold of diplomacy: a proposal that offers more gold than the treasury holds, or an `Accept` of an offer that asks for more (SIM-CAMP-030).",
        "Order something cheaper or wait a turn: the faction's `treasury` and `budget` are in the observation, a building's `cost` and a unit's `cost` in their files.";
    CANNOT_BUILD = "order.cannot_build", "A building the settlement may not have now",
        "A building of level n needs a settlement of tier n or more and the building of level n − 1 of its chain standing there (a first level: none of its chain yet); every entry of its `prerequisites` standing there or known to the faction; `cultures` empty or holding the faction's culture; and no technology of the faction's tree that still locks it (SIM-CAMP-022, 040). One of these does not hold.",
        "Order one of the buildings the province's `buildable` in the observation lists; a building missing from it waits for a lower level, a prerequisite or a technology.";
    ALREADY_BUILDING = "order.already_building", "A second building ordered in one settlement",
        "A settlement builds one thing at a time, and this one is building already (SIM-CAMP-022). There is no order that cancels a construction.",
        "Wait until the province's `construction` in the observation is empty: it names the building and the TurnEnds left.";
    CANNOT_RESEARCH = "order.cannot_research", "A technology the faction may not research now",
        "A faction researches the technologies of its own tree whose `cultures` allow it, once every technology in their `prerequisites` is known, and each only once (SIM-CAMP-040). This one is of another tree or culture, is known already, or waits for a prerequisite.",
        "Order one of the technologies the faction's `researchable` in the observation lists.";
    NOT_IN_POOL = "order.not_in_pool", "A unit type the settlement cannot recruit",
        "A settlement recruits the units of its owner's faction whose `tier` is within its recruit tier (`campaign.recruit_tier_base`, or the greatest `recruit_tier` of its buildings), that are no general, and that no technology of the faction's tree still locks (SIM-CAMP-041). This unit type is none of them.",
        "Order one of the unit types the province's `recruit_pool` in the observation lists; a higher barracks or the technology that unlocks the unit widens the pool.";
    NO_RECRUIT_SLOT = "order.no_recruit_slot", "A recruitment with every slot of the settlement in use",
        "A settlement has `campaign.recruit_slots_base` recruitments under way at once, more with a building's `recruit_slots`, and all of them are in use (SIM-CAMP-041).",
        "Wait for a recruitment there to finish (the province's `recruiting` names each unit and the TurnEnds left; `recruit_slots_free` counts what is open), or recruit in another settlement.";
    BAD_DIPLOMACY = "order.bad_diplomacy", "A diplomacy action the relation of the two does not allow",
        "Each action starts from a relation: `DeclareWar` from peace or trade (an ally is left by `Break` first), `Break` from trade or alliance, `ProposePeace` from war, `ProposeTrade` from peace, `ProposeAlliance` from trade (SIM-CAMP-030). The two factions stand in another one. The order is checked against the relation as it is when given, not as an order still waiting for the turn's end would leave it.",
        "Read the pair's `state` in the observation's `relations`; `offers_ab` or `offers_ba` there names the proposal the relation allows and what it would take.";
    NO_OFFER = "order.no_offer", "An answer to an offer that is not open",
        "`Accept` and `Decline` answer the open offer of the target faction to this one, and there is none: none was made, it was answered, the relation of the two changed, or it lapsed at the end of the turn after it was made (SIM-CAMP-030).",
        "Read `proposals` in the observation: each open offer with who made it, to whom, its action and its gold.";
    BAD_GOLD = "order.bad_gold", "Gold on a diplomacy action that carries none",
        "Only a proposal (`ProposePeace`, `ProposeTrade`, `ProposeAlliance`) carries `gold`: above zero the proposer pays it on acceptance, below zero it asks for it. Every other action takes `gold: 0` or no `gold` (SIM-CAMP-030).",
        "Leave `gold` out of the action, or send the gold with a proposal.";
    NOTHING_TO_CANCEL = "order.nothing_to_cancel", "A cancel where nothing is under way",
        "`CancelBuild` calls off the construction of a province and `CancelRecruit` one recruitment of it, named by its place in the province's `recruiting` from 0 (SIM-CAMP-022, SIM-CAMP-041). This province is building nothing, or has no recruitment at that place.",
        "Read the province's `construction` and `recruiting` in the observation; `can_cancel_construction` and `can_cancel_recruiting` say what may still be called off.";
    NOT_THIS_TURN = "order.not_this_turn", "A cancel of an order given in an earlier turn",
        "A construction or a recruitment can be called off, with its gold back, only in the turn it was ordered in: once a TurnEnd has passed over it, it stands (SIM-CAMP-022, SIM-CAMP-041).",
        "Let it finish. Only what `can_cancel_construction` and `can_cancel_recruiting` in the observation mark as true can be called off.";
    NOTHING_TO_WITHDRAW = "order.nothing_to_withdraw", "A withdrawal with no diplomatic order waiting",
        "`WithdrawDiplomacy` takes back the `Diplomacy` orders this faction gave toward the target in this turn, which wait for the turn's resolution (SIM-CAMP-030). None waits: none was given this turn, it was withdrawn already, or the target is another faction than the one the order named.",
        "Read `ordered` of the faction's own row in the observation: each waiting order with its target, action and gold. Once the turn is resolved an order has taken effect and cannot be taken back.";
}

impl RejectReason {
    /// The diagnostic code of this reason.
    pub const fn code(self) -> Code {
        match self {
            RejectReason::UnknownFaction => UNKNOWN_FACTION,
            RejectReason::FactionDestroyed => FACTION_DESTROYED,
            RejectReason::NotYourPhase => NOT_YOUR_PHASE,
            RejectReason::BattlePending => BATTLE_PENDING,
            RejectReason::NoBattlePending => NO_BATTLE_PENDING,
            RejectReason::OutOfSequence => OUT_OF_SEQUENCE,
            RejectReason::UnknownArmy => UNKNOWN_ARMY,
            RejectReason::NotYourArmy => NOT_YOUR_ARMY,
            RejectReason::UnknownProvince => UNKNOWN_PROVINCE,
            RejectReason::NotYourProvince => NOT_YOUR_PROVINCE,
            RejectReason::UnknownRegiment => UNKNOWN_REGIMENT,
            RejectReason::BadTaxLevel => BAD_TAX_LEVEL,
            RejectReason::PathNotConnected => PATH_NOT_CONNECTED,
            RejectReason::PathClosed => PATH_CLOSED,
            RejectReason::NotSameProvince => NOT_SAME_PROVINCE,
            RejectReason::TooManyRegiments => TOO_MANY_REGIMENTS,
            RejectReason::LastRegiment => LAST_REGIMENT,
            RejectReason::BadTarget => BAD_TARGET,
            RejectReason::NotYourBattle => NOT_YOUR_BATTLE,
            RejectReason::BadResult => BAD_RESULT,
            RejectReason::SimulatedElsewhere => SIMULATED_ELSEWHERE,
            RejectReason::NotBuilt => NOT_BUILT,
            RejectReason::InDebt => IN_DEBT,
            RejectReason::CannotAfford => CANNOT_AFFORD,
            RejectReason::CannotBuild => CANNOT_BUILD,
            RejectReason::AlreadyBuilding => ALREADY_BUILDING,
            RejectReason::CannotResearch => CANNOT_RESEARCH,
            RejectReason::NotInPool => NOT_IN_POOL,
            RejectReason::NoRecruitSlot => NO_RECRUIT_SLOT,
            RejectReason::BadDiplomacy => BAD_DIPLOMACY,
            RejectReason::NoOffer => NO_OFFER,
            RejectReason::BadGold => BAD_GOLD,
            RejectReason::NothingToCancel => NOTHING_TO_CANCEL,
            RejectReason::NotThisTurn => NOT_THIS_TURN,
            RejectReason::NothingToWithdraw => NOTHING_TO_WITHDRAW,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_its_code_and_its_name_is_the_codes_last_word() {
        let reasons = [
            RejectReason::UnknownFaction,
            RejectReason::FactionDestroyed,
            RejectReason::NotYourPhase,
            RejectReason::BattlePending,
            RejectReason::NoBattlePending,
            RejectReason::OutOfSequence,
            RejectReason::UnknownArmy,
            RejectReason::NotYourArmy,
            RejectReason::UnknownProvince,
            RejectReason::NotYourProvince,
            RejectReason::UnknownRegiment,
            RejectReason::BadTaxLevel,
            RejectReason::PathNotConnected,
            RejectReason::PathClosed,
            RejectReason::NotSameProvince,
            RejectReason::TooManyRegiments,
            RejectReason::LastRegiment,
            RejectReason::BadTarget,
            RejectReason::NotYourBattle,
            RejectReason::BadResult,
            RejectReason::SimulatedElsewhere,
            RejectReason::NotBuilt,
            RejectReason::InDebt,
            RejectReason::CannotAfford,
            RejectReason::CannotBuild,
            RejectReason::AlreadyBuilding,
            RejectReason::CannotResearch,
            RejectReason::NotInPool,
            RejectReason::NoRecruitSlot,
            RejectReason::BadDiplomacy,
            RejectReason::NoOffer,
            RejectReason::BadGold,
            RejectReason::NothingToCancel,
            RejectReason::NotThisTurn,
            RejectReason::NothingToWithdraw,
        ];
        assert_eq!(reasons.len(), ALL.len());
        for (reason, info) in reasons.iter().zip(ALL) {
            assert_eq!(reason.code(), info.code);
            assert_eq!(format!("order.{}", reason.name()), info.code.as_str());
            assert!(il_data::codes::is_well_formed(info.code.as_str()));
        }
    }
}
