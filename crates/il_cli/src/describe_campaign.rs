//! `il_cli describe commands`, the campaign's half (T5-028; Agent Interface
//! Spec §5.3 and §6.9): every command a campaign takes, in the written
//! form the play protocol and a campaign recording use, with its fields,
//! the phase that takes it, what it can be refused for and whether its
//! rule is built yet.
//!
//! [`campaign_command_doc`] is an exhaustive match on the written form, so
//! a new command does not compile without its row; a test holds each row's
//! fields to what the reader takes.

use il_data::ContentId;
use il_data::codes::Code;
use il_sim_battle::BattleResult;
use il_sim_battle::interface::BattleSummary;
use il_sim_campaign::codes as order;
use il_sim_campaign::{AutoResolveMode, DiplomacyAction, WireCommand};

use crate::describe::FieldDoc;

/// What `describe commands` says of one campaign command.
pub struct CampaignCommandDoc {
    /// The variant's name, the key of the command on the wire.
    pub kind: &'static str,
    pub summary: &'static str,
    pub fields: &'static [FieldDoc],
    /// The phase of a turn that takes the command.
    pub phase: &'static str,
    /// Why the campaign refuses it, beyond what every command shares.
    pub rejections: &'static [Code],
    /// False while the command's rule waits for its task: the command is
    /// read and checked, and refused with `order.not_built`.
    pub built: bool,
}

/// What every order of a faction can be refused for.
pub const ORDER_REJECTIONS: [Code; 5] = [
    order::UNKNOWN_FACTION,
    order::FACTION_DESTROYED,
    order::BATTLE_PENDING,
    order::NOT_YOUR_PHASE,
    order::OUT_OF_SEQUENCE,
];

const ARMY: FieldDoc = FieldDoc {
    name: "army",
    ty: "army number",
    required: true,
    meaning: "One of the faction's own armies, by the `army` of its row in the observation.",
};

const PROVINCE: FieldDoc = FieldDoc {
    name: "province",
    ty: "province id",
    required: true,
    meaning: "One of the faction's own provinces, by its id in the campaign map file.",
};

const BATTLE: FieldDoc = FieldDoc {
    name: "battle",
    ty: "battle number",
    required: true,
    meaning: "The battle the turn waits for: `waiting.battle` of the response.",
};

const ORDERS: &str = "PlayerPhase";
const ANSWERS: &str = "Resolution";

/// The row of a command.
pub fn campaign_command_doc(command: &WireCommand) -> CampaignCommandDoc {
    match command {
        WireCommand::MoveArmy { .. } => CampaignCommandDoc {
            kind: "MoveArmy",
            summary: "Gives an army the provinces to walk, by `path` or by its destination `to`; it walks them when the turn ends, as far as its movement reaches, and stops for a battle where it meets an enemy (SIM-CAMP-011, 012). With neither, the army halts. The response's `march` gives the path, the steps this turn covers and the turns all of it takes.",
            fields: &[
                ARMY,
                FieldDoc {
                    name: "path",
                    ty: "[province id]",
                    required: false,
                    meaning: "The provinces in the order they are walked, the army's own left out: the first a neighbour of the one it stands in, each a neighbour of the one before.",
                },
                FieldDoc {
                    name: "to",
                    ty: "province id",
                    required: false,
                    meaning: "The province to go to, in place of `path`: the engine finds the cheapest path over the provinces the army may enter.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_ARMY,
                order::NOT_YOUR_ARMY,
                order::UNKNOWN_PROVINCE,
                order::PATH_NOT_CONNECTED,
                order::PATH_CLOSED,
            ],
            built: true,
        },
        WireCommand::Recruit { .. } => CampaignCommandDoc {
            kind: "Recruit",
            summary: "Queues a regiment of a unit type in a province's settlement, paid for at once; after the unit's `recruit_turns` TurnEnds it appears at full size in the faction's army of the lowest id there that has room, else in a new army under a captain (SIM-CAMP-041).",
            fields: &[
                PROVINCE,
                FieldDoc {
                    name: "unit",
                    ty: "content id of a unit type",
                    required: true,
                    meaning: "A unit type of the province's `recruit_pool` in the observation.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_PROVINCE,
                order::NOT_YOUR_PROVINCE,
                order::IN_DEBT,
                order::NOT_IN_POOL,
                order::NO_RECRUIT_SLOT,
                order::CANNOT_AFFORD,
            ],
            built: true,
        },
        WireCommand::Build { .. } => CampaignCommandDoc {
            kind: "Build",
            summary: "Starts a building in a province's settlement, paid for at once; it stands after its `build_turns` TurnEnds, in the place of the level below it, and one building is under construction in a settlement at a time (SIM-CAMP-022).",
            fields: &[
                PROVINCE,
                FieldDoc {
                    name: "building",
                    ty: "content id of a building",
                    required: true,
                    meaning: "The building: one the province's `buildable` in the observation lists (the next of its chain there, within the settlement's tier).",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_PROVINCE,
                order::NOT_YOUR_PROVINCE,
                order::IN_DEBT,
                order::ALREADY_BUILDING,
                order::CANNOT_BUILD,
                order::CANNOT_AFFORD,
            ],
            built: true,
        },
        WireCommand::Research { .. } => CampaignCommandDoc {
            kind: "Research",
            summary: "Sets the technology the faction's research points go to from this turn's end; one under way is dropped with its points (SIM-CAMP-040).",
            fields: &[FieldDoc {
                name: "tech",
                ty: "content id of a technology",
                required: true,
                meaning: "A technology of the faction's `researchable` in the observation.",
            }],
            phase: ORDERS,
            rejections: &[order::CANNOT_RESEARCH],
            built: true,
        },
        WireCommand::SetTax { .. } => CampaignCommandDoc {
            kind: "SetTax",
            summary: "Sets a province's tax level, which the turn's end reads for income, growth and public order (SIM-CAMP-020).",
            fields: &[
                PROVINCE,
                FieldDoc {
                    name: "level",
                    ty: "0 | 1 | 2",
                    required: true,
                    meaning: "Low, normal or high.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_PROVINCE,
                order::NOT_YOUR_PROVINCE,
                order::BAD_TAX_LEVEL,
            ],
            built: true,
        },
        WireCommand::MergeArmies { .. } => CampaignCommandDoc {
            kind: "MergeArmies",
            summary: "Joins two of the faction's armies that stand in one province. The general of the higher rank leads the merged army and the other leaves, `into`'s on a tie; the event `ArmiesMerged` names whose leads. The merged army has the lesser movement of the two and no path (SIM-CAMP-002).",
            fields: &[
                FieldDoc {
                    name: "into",
                    ty: "army number",
                    required: true,
                    meaning: "The army that remains.",
                },
                FieldDoc {
                    name: "from",
                    ty: "army number",
                    required: true,
                    meaning: "The army whose regiments it takes; its number is not used again.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_ARMY,
                order::NOT_YOUR_ARMY,
                order::NOT_SAME_PROVINCE,
                order::TOO_MANY_REGIMENTS,
            ],
            built: true,
        },
        WireCommand::SplitArmy { .. } => CampaignCommandDoc {
            kind: "SplitArmy",
            summary: "Takes regiments out of an army into a new one in the same province, under a captain of rank 0 and with the movement the army has; the event `ArmySplit` gives its number (SIM-CAMP-002).",
            fields: &[
                ARMY,
                FieldDoc {
                    name: "regiments",
                    ty: "[regiment id]",
                    required: true,
                    meaning: "The regiments that leave, by the `id` of each in the army's row.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_ARMY,
                order::NOT_YOUR_ARMY,
                order::UNKNOWN_REGIMENT,
                order::LAST_REGIMENT,
            ],
            built: true,
        },
        WireCommand::DisbandRegiment { .. } => CampaignCommandDoc {
            kind: "DisbandRegiment",
            summary: "Dismisses a regiment of an army; its upkeep ends. An army whose last regiment is dismissed is gone (SIM-CAMP-002).",
            fields: &[
                ARMY,
                FieldDoc {
                    name: "regiment",
                    ty: "regiment id",
                    required: true,
                    meaning: "The regiment, by its `id` in the army's row.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_ARMY,
                order::NOT_YOUR_ARMY,
                order::UNKNOWN_REGIMENT,
            ],
            built: true,
        },
        WireCommand::Diplomacy { .. } => CampaignCommandDoc {
            kind: "Diplomacy",
            summary: "Declares war on another faction, breaks a treaty with it, proposes one, or answers its proposal. It is checked when given and takes effect when the turn is resolved, in the order given, if it still holds then (`DiplomacyLapsed` if not). An engine faction answers a proposal at once (`ProposalAnswered`): the pair's `offers_ab` or `offers_ba` in the observation says what it would take (SIM-CAMP-030, 031).",
            fields: &[
                FieldDoc {
                    name: "target",
                    ty: "content id of a faction",
                    required: true,
                    meaning: "Another faction of the campaign: not the rebels, not one destroyed.",
                },
                FieldDoc {
                    name: "action",
                    ty: "\"DeclareWar\" | \"Break\" | \"ProposePeace\" | \"ProposeTrade\" | \"ProposeAlliance\" | \"Accept\" | \"Decline\"",
                    required: true,
                    meaning: "What is done. `DeclareWar` from peace or trade; `Break` from trade or alliance; `ProposePeace` from war, `ProposeTrade` from peace, `ProposeAlliance` from trade; `Accept` and `Decline` answer the target's open proposal (`proposals` in the observation).",
                },
                FieldDoc {
                    name: "gold",
                    ty: "integer",
                    required: false,
                    meaning: "On a proposal only: what the proposer pays when it is accepted; negative asks the target to pay. 0 without it.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::BAD_TARGET,
                order::BAD_DIPLOMACY,
                order::BAD_GOLD,
                order::NO_OFFER,
                order::CANNOT_AFFORD,
            ],
            built: true,
        },
        WireCommand::EndTurn => CampaignCommandDoc {
            kind: "EndTurn",
            summary: "The faction has given its orders. When every played faction has ended, the turn runs on to the next PlayerPhase, or stops at a battle (SIM-CAMP-001).",
            fields: &[],
            phase: ORDERS,
            rejections: &[],
            built: true,
        },
        WireCommand::AutoResolve { .. } => CampaignCommandDoc {
            kind: "AutoResolve",
            summary: "Answers the battle the turn waits for by the formula, without a battle (SIM-CAMP-045). In `il_cli play` the request `resolve` gives it for you.",
            fields: &[
                BATTLE,
                FieldDoc {
                    name: "mode",
                    ty: "\"Statistical\" | \"Simulated\"",
                    required: true,
                    meaning: "`Statistical`: by the strengths of the two sides. `Simulated` is refused here: the campaign steps no battle, and `resolve { mode: \"Simulated\" }` runs it and sends its result.",
                },
            ],
            phase: ANSWERS,
            rejections: &[
                order::NO_BATTLE_PENDING,
                order::NOT_YOUR_BATTLE,
                order::SIMULATED_ELSEWHERE,
            ],
            built: true,
        },
        WireCommand::ApplyBattleResult { .. } => CampaignCommandDoc {
            kind: "ApplyBattleResult",
            summary: "Answers the battle the turn waits for with the result of the battle as it was fought (SIM-CAMP-044).",
            fields: &[
                BATTLE,
                FieldDoc {
                    name: "result",
                    ty: "a battle's result",
                    required: true,
                    meaning: "The `result` a battle session answers with once the battle has ended: the battle of the `BattleRequested` setup, with exactly its regiments. Sent by hand it ends the session's `fair` flag; `resolve` with `Play` or `Simulated` sends it for you.",
                },
            ],
            phase: ANSWERS,
            rejections: &[
                order::NO_BATTLE_PENDING,
                order::NOT_YOUR_BATTLE,
                order::BAD_RESULT,
            ],
            built: true,
        },
        WireCommand::CancelBuild { .. } => CampaignCommandDoc {
            kind: "CancelBuild",
            summary: "Calls off the construction a province was given in this turn; its cost comes back whole and the settlement may be given another. After a TurnEnd a construction stands (SIM-CAMP-022).",
            fields: &[PROVINCE],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_PROVINCE,
                order::NOT_YOUR_PROVINCE,
                order::NOTHING_TO_CANCEL,
                order::NOT_THIS_TURN,
            ],
            built: true,
        },
        WireCommand::CancelRecruit { .. } => CampaignCommandDoc {
            kind: "CancelRecruit",
            summary: "Calls off a recruitment a province was given in this turn; its cost comes back whole and its slot is free. After a TurnEnd a recruitment stands (SIM-CAMP-041).",
            fields: &[
                PROVINCE,
                FieldDoc {
                    name: "index",
                    ty: "integer from 0",
                    required: true,
                    meaning: "The recruitment's place in the province's `recruiting` in the observation; those after it move up one.",
                },
            ],
            phase: ORDERS,
            rejections: &[
                order::UNKNOWN_PROVINCE,
                order::NOT_YOUR_PROVINCE,
                order::NOTHING_TO_CANCEL,
                order::NOT_THIS_TURN,
            ],
            built: true,
        },
        WireCommand::WithdrawDiplomacy { .. } => CampaignCommandDoc {
            kind: "WithdrawDiplomacy",
            summary: "Takes back the `Diplomacy` orders this faction gave toward the target in this turn, all of them: they wait for the turn's resolution and take no effect if withdrawn before `end_turn`. The faction's `ordered` in the observation lists what waits (SIM-CAMP-030).",
            fields: &[FieldDoc {
                name: "target",
                ty: "content id of a faction",
                required: true,
                meaning: "A faction of the campaign: the `target` of a row of `ordered`.",
            }],
            phase: ORDERS,
            rejections: &[order::BAD_TARGET, order::NOTHING_TO_WITHDRAW],
            built: true,
        },
    }
}

/// One command of every kind, in the order of the written form's variants.
/// A test compares the kinds with the variants written in `enum
/// WireCommand`.
pub fn campaign_command_examples() -> Vec<WireCommand> {
    let id = |s: &str| ContentId::new(s).expect("a content id");
    vec![
        WireCommand::MoveArmy {
            army: 0,
            path: vec!["etruria".into(), "cisalpina".into()],
            to: None,
        },
        WireCommand::Recruit {
            province: "latium".into(),
            unit: id("rome:hastati"),
        },
        WireCommand::Build {
            province: "latium".into(),
            building: id("rome:barracks_2"),
        },
        WireCommand::Research {
            tech: id("rome:roads"),
        },
        WireCommand::SetTax {
            province: "latium".into(),
            level: 2,
        },
        WireCommand::MergeArmies { into: 0, from: 3 },
        WireCommand::SplitArmy {
            army: 0,
            regiments: vec![2, 3],
        },
        WireCommand::DisbandRegiment {
            army: 0,
            regiment: 2,
        },
        WireCommand::Diplomacy {
            target: id("greece:greece"),
            action: DiplomacyAction::ProposeTrade,
            gold: 0,
        },
        WireCommand::EndTurn,
        WireCommand::AutoResolve {
            battle: 65536,
            mode: AutoResolveMode::Statistical,
        },
        WireCommand::ApplyBattleResult {
            battle: 65536,
            result: Box::new(BattleResult {
                winner: Some(0),
                duration_ticks: 2400,
                sides: Vec::new(),
                summary: BattleSummary::default(),
            }),
        },
        WireCommand::CancelBuild {
            province: "latium".into(),
        },
        WireCommand::CancelRecruit {
            province: "latium".into(),
            index: 0,
        },
        WireCommand::WithdrawDiplomacy {
            target: id("greece:greece"),
        },
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::codes;

    /// The variants of `enum WireCommand`, read from the source. A checkout
    /// may end its lines either way, so the text is read with one ending.
    fn variants_in_source() -> Vec<String> {
        let source = include_str!("../../il_sim_campaign/src/wire.rs").replace("\r\n", "\n");
        let body = source
            .split_once("pub enum WireCommand {")
            .expect("the enum")
            .1;
        let body = body.split_once("\n}\n").expect("its end").0;
        body.lines()
            .filter(|line| line.starts_with("    ") && !line.starts_with("     "))
            .map(str::trim)
            .filter(|line| line.chars().next().is_some_and(char::is_uppercase))
            .map(|line| line.trim_end_matches(['{', ',', ' ']).trim().to_string())
            .collect()
    }

    #[test]
    fn every_variant_has_its_example_in_the_enums_order() {
        let kinds: Vec<&str> = campaign_command_examples()
            .iter()
            .map(|c| campaign_command_doc(c).kind)
            .collect();
        let variants = variants_in_source();
        assert_eq!(variants.len(), 15, "{variants:?}");
        assert_eq!(kinds, variants);
        for example in campaign_command_examples() {
            assert_eq!(campaign_command_doc(&example).kind, example.name());
        }
    }

    /// The `required` mark of every field is what the reader does, and a
    /// field the table does not name is not in the command.
    #[test]
    fn the_fields_are_the_ones_a_command_is_read_with() {
        for example in campaign_command_examples() {
            let doc = campaign_command_doc(&example);
            let shape = serde_json::to_value(&example).unwrap();
            let Some(object) = shape.as_object() else {
                assert_eq!(shape, doc.kind, "a command without fields is its name");
                assert!(doc.fields.is_empty(), "{}", doc.kind);
                continue;
            };
            let (name, body) = object.iter().next().unwrap();
            assert_eq!(name, doc.kind);
            let body = body.as_object().unwrap();
            let mut named: Vec<&str> = doc.fields.iter().map(|f| f.name).collect();
            named.sort_unstable();
            let written: Vec<&str> = body.keys().map(String::as_str).collect();
            // A field the example leaves out (`MoveArmy.to`, written only
            // when it is given) is optional and read all the same.
            for field in doc.fields.iter().filter(|f| !written.contains(&f.name)) {
                assert!(!field.required, "{}.{}", doc.kind, field.name);
                let mut with = body.clone();
                with.insert(field.name.into(), json!("latium"));
                with.remove("path");
                assert!(
                    serde_json::from_value::<WireCommand>(json!({ name: with })).is_ok(),
                    "{}.{} is read",
                    doc.kind,
                    field.name
                );
            }
            named.retain(|n| written.contains(n));
            assert_eq!(named, written, "{}", doc.kind);
            for field in doc.fields.iter().filter(|f| written.contains(&f.name)) {
                let mut without = body.clone();
                without.remove(field.name);
                let reads = serde_json::from_value::<WireCommand>(json!({ name: without })).is_ok();
                assert_eq!(reads, !field.required, "{}.{}", doc.kind, field.name);
            }
            let mut with_more = body.clone();
            with_more.insert("surplus".into(), json!(1));
            assert!(
                serde_json::from_value::<WireCommand>(json!({ name: with_more })).is_err(),
                "{}: a field it has not is refused",
                doc.kind
            );
        }
    }

    #[test]
    fn every_rejection_has_an_explain_entry() {
        for example in campaign_command_examples() {
            for code in campaign_command_doc(&example)
                .rejections
                .iter()
                .chain(&ORDER_REJECTIONS)
            {
                assert!(codes::lookup(code.as_str()).is_some(), "{code}");
            }
        }
    }
}
