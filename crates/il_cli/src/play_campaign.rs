//! The campaign in `il_cli play` (T5-028; Agent Interface Spec §6.9, TDD
//! §19): one campaign held in the process and played over the same lines
//! as a battle. A command is checked and carried out when it is given
//! (SIM-CAMP-001), so its verdict is in its own response; the campaign
//! advances only when the factions the agent plays have ended their turn.
//!
//! What an agent reads is written here field by field from the world's
//! [`CampaignView`]: the fair view of a faction is that faction's view and
//! is never the debug view with fields taken away. Everything is named as
//! the files name it: content and factions by Content ID, a province by
//! its id in the map file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use il_core::{FactionId, PlayerId, Scalar};
use il_data::json5::{FileId, parse_json5};
use il_data::{ContentId, Registries};
use il_sim_battle::BattleWorld;
use il_sim_campaign::{
    AiSubject, CampaignEvent, CampaignRecording, CampaignStart, CampaignView, CampaignWorld,
    PendingBattle, RecordedCommand, SetupError, Viewer, Waiting, WireCommand, WireError,
};
use serde_json::{Map, Value, json};

use crate::codes;
use crate::output::{CliError, ExitClass, display_path, game_fault, hash_text};
use crate::play::{Fields, PlayError, SNAPSHOT_CAP, make_parent, snapshot_name};

/// The most turns one `end_turn` may end, whatever it asks for.
pub const TURN_CAP: u64 = 1_000;

/// The first bytes of a campaign recording's comment line.
const RECORDING_NOTE: &str = "// il_cli play: campaign";

/// A snapshot kept by name: the world, and how much of the recording there
/// was when it was taken.
struct Mark {
    bytes: Vec<u8>,
    commands: usize,
    recorded: bool,
}

/// A loaded campaign and who plays it.
pub(crate) struct CampaignSession {
    pub(crate) world: CampaignWorld,
    /// The factions the agent gives orders for, in id order.
    agent: Vec<FactionId>,
    /// The Content IDs the agent's factions were named by at `load`, in the
    /// order it named them: the recording's `factions`.
    named: Vec<ContentId>,
    /// True until a debug observation or a restore is used.
    pub(crate) fair: bool,
    /// Every command the world took since the map's start. `None` once the
    /// world came from a snapshot file, which has no such list.
    recording: Option<Vec<RecordedCommand>>,
    marks: BTreeMap<String, Mark>,
}

/// What `restore { path }` of a campaign's file gives: the session, the
/// response's body, and the battle a save was written in.
pub(crate) type RestoredCampaign = (
    CampaignSession,
    Map<String, Value>,
    Option<il_save::CampaignBattle>,
);

/// Whether a file is a bare campaign snapshot (what `il_cli campaign run
/// --snapshot-at` writes) and not a file of the save container: the
/// container begins with its magic, a campaign snapshot with its version.
fn is_campaign_snapshot(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut head))
        .is_ok_and(|()| &head != b"ILSV")
}

/// Whether a file holds a campaign: a campaign save (T5-040, the save
/// container with the kind `campaign`) or a bare campaign snapshot. A
/// battle save and a replay are not.
pub(crate) fn is_campaign_file(path: &Path) -> bool {
    is_campaign_snapshot(path)
        || il_save::read_header(path).is_ok_and(|h| h.kind == il_save::SaveKind::Campaign)
}

/// The campaign of a file, on the loaded content: a campaign save through
/// `il_save::load_campaign` (the compatibility check, the migration, the
/// lenient restore under changed content, T5-040), or a bare snapshot,
/// which restores exactly or not at all.
pub(crate) fn read_campaign_file(
    path: &Path,
    regs: &Arc<Registries>,
) -> anyhow::Result<il_save::LoadedCampaign> {
    let refuse = |code, message: String| -> anyhow::Error {
        CliError::new(ExitClass::Stopped, code, message)
            .file(path)
            .into()
    };
    if !path.is_file() {
        return Err(refuse(
            codes::NOT_FOUND,
            format!("no snapshot at {}", path.display()),
        ));
    }
    if is_campaign_snapshot(path) {
        let bytes = std::fs::read(path).map_err(|e| {
            refuse(
                codes::NOT_FOUND,
                format!("no snapshot at {}: {e}", path.display()),
            )
        })?;
        let world = CampaignWorld::restore(&bytes, regs.clone()).map_err(|e| {
            refuse(
                codes::NOT_A_SAVE,
                format!(
                    "{} is no campaign snapshot of this build: {e}",
                    path.display()
                ),
            )
        })?;
        return Ok(il_save::LoadedCampaign {
            world,
            battle: None,
            rules_state: None,
            warnings: Vec::new(),
            battle_dropped: false,
        });
    }
    let file = il_save::read(path)
        .map_err(|e| refuse(codes::NOT_A_SAVE, format!("{}: {e}", path.display())))?;
    il_save::load_campaign(&file, regs).map_err(|e| {
        let code = match e {
            il_save::CampaignLoadError::Refused(_) => codes::CONTENT_DIFFERS,
            _ => codes::NOT_A_SAVE,
        };
        refuse(code, format!("{}: {e}", path.display()))
    })
}

/// Reads a campaign recording (JSON5): what `record { campaign }` writes
/// and `il_cli campaign run --commands` plays.
pub fn read_recording(path: &Path) -> anyhow::Result<CampaignRecording> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        CliError::new(
            ExitClass::Stopped,
            codes::NOT_FOUND,
            format!("no campaign recording at {}: {e}", path.display()),
        )
        .file(path)
    })?;
    let value = parse_json5(&text, FileId(0)).map_err(|e| {
        anyhow::Error::from(
            CliError::new(ExitClass::GameFault, il_data::codes::SYNTAX, e.to_string())
                .at(e.span.line, e.span.col)
                .file(path),
        )
    })?;
    serde_json::from_value(value.to_json()).map_err(|e| {
        game_fault(
            il_data::codes::INVALID_VALUE,
            format!("{} is no campaign recording: {e}", path.display()),
        )
    })
}

/// Writes a recording with its note as the first line, a command a line.
pub fn write_recording(
    path: &Path,
    recording: &CampaignRecording,
    note: &str,
) -> anyhow::Result<()> {
    use anyhow::Context;
    let mut text = format!(
        "{RECORDING_NOTE} {note}\n{{\n  \"campaign\": {},\n  \"seed\": {},\n  \"factions\": {},\n  \"commands\": [",
        serde_json::to_string(&recording.campaign)?,
        recording.seed,
        serde_json::to_string(&recording.factions)?,
    );
    for (i, command) in recording.commands.iter().enumerate() {
        text.push_str(if i == 0 { "\n    " } else { ",\n    " });
        text.push_str(&serde_json::to_string(command)?);
    }
    text.push_str(if recording.commands.is_empty() {
        "]\n}\n"
    } else {
        "\n  ]\n}\n"
    });
    make_parent(path)?;
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

fn faction_id(world: &CampaignWorld, id: FactionId) -> Value {
    json!(world.faction_content(id).as_str())
}

fn province_name(world: &CampaignWorld, id: il_core::ProvinceId) -> Value {
    world
        .map()
        .provinces
        .get(usize::from(id.0))
        .map_or(Value::Null, |p| json!(p.id))
}

/// Whose move it is, in the files' names.
pub(crate) fn waiting(world: &CampaignWorld) -> Value {
    match world.waiting() {
        Waiting::Orders(factions) => json!({
            "for": "orders",
            "factions": factions.iter().map(|f| faction_id(world, *f)).collect::<Vec<_>>(),
        }),
        Waiting::Battle(battle) => json!({ "for": "battle", "battle": battle.0 }),
        Waiting::Nothing => json!({ "for": "nothing" }),
    }
}

/// The variant's name, as the event serialises its tag. An exhaustive
/// match: a new event does not compile until [`event_json`] has been asked
/// what of it a faction may know.
pub fn event_name(event: &CampaignEvent) -> &'static str {
    match event {
        CampaignEvent::TurnStarted { .. } => "TurnStarted",
        CampaignEvent::TurnEnded { .. } => "TurnEnded",
        CampaignEvent::BattleRequested { .. } => "BattleRequested",
        CampaignEvent::BattleResolved { .. } => "BattleResolved",
        CampaignEvent::ProvinceCaptured { .. } => "ProvinceCaptured",
        CampaignEvent::ArmyMoved { .. } => "ArmyMoved",
        CampaignEvent::ArmiesMerged { .. } => "ArmiesMerged",
        CampaignEvent::ArmySplit { .. } => "ArmySplit",
        CampaignEvent::RegimentDisbanded { .. } => "RegimentDisbanded",
        CampaignEvent::ArmyCreated { .. } => "ArmyCreated",
        CampaignEvent::ArmyDestroyed { .. } => "ArmyDestroyed",
        CampaignEvent::GeneralDied { .. } => "GeneralDied",
        CampaignEvent::GeneralRansomed { .. } => "GeneralRansomed",
        CampaignEvent::TreatySigned { .. } => "TreatySigned",
        CampaignEvent::TreatyBroken { .. } => "TreatyBroken",
        CampaignEvent::WarDeclared { .. } => "WarDeclared",
        CampaignEvent::ProposalReceived { .. } => "ProposalReceived",
        CampaignEvent::ProposalAnswered { .. } => "ProposalAnswered",
        CampaignEvent::DiplomacyLapsed { .. } => "DiplomacyLapsed",
        CampaignEvent::AiCommandRejected { .. } => "AiCommandRejected",
        CampaignEvent::TechResearched { .. } => "TechResearched",
        CampaignEvent::BuildingCompleted { .. } => "BuildingCompleted",
        CampaignEvent::RegimentRecruited { .. } => "RegimentRecruited",
        CampaignEvent::RebellionSpawned { .. } => "RebellionSpawned",
        CampaignEvent::FactionDestroyed { .. } => "FactionDestroyed",
        CampaignEvent::CampaignWon { .. } => "CampaignWon",
    }
}

/// The battle a campaign's turn waits for, made ready to be fought
/// (T5-052): what `resolve { mode: "Play" }` opens and what the
/// application's Fight starts.
pub struct FoughtBattle {
    pub world: BattleWorld,
    /// The players nobody leads: the engine's from tick 1.
    pub engine: Vec<PlayerId>,
    /// The attacker's player and the defender's.
    pub players: [PlayerId; 2],
    /// Which of the two a person or an agent plays.
    pub played: [bool; 2],
    pub warnings: Vec<String>,
}

/// Builds the battle of `pending` on the campaign's registries. Side 0 is
/// the attacker and side 1 the defender (SIM-CAMP-044); a side whose
/// leading faction no person plays is the engine's.
pub fn fought_battle(
    campaign: &il_sim_campaign::CampaignWorld,
    pending: &il_sim_campaign::PendingBattle,
) -> anyhow::Result<FoughtBattle> {
    let setup = campaign.battle_setup(pending);
    let played = campaign.battle_players(pending);
    let side = |i: usize| setup.sides.get(i).map_or(PlayerId(i as u8), |s| s.player);
    let players = [side(0), side(1)];
    let engine: Vec<PlayerId> = setup
        .sides
        .iter()
        .zip(played)
        .filter(|(_, played)| !played)
        .map(|(side, _)| side.player)
        .collect();
    let world = BattleWorld::new(&setup, campaign.regs().clone())?;
    let warnings = world
        .setup_warnings()
        .iter()
        .map(ToString::to_string)
        .collect();
    Ok(FoughtBattle {
        world,
        engine,
        players,
        played,
        warnings,
    })
}

/// The name a campaign battle's session, replay and saves go by.
pub fn battle_stem(pending: &il_sim_campaign::PendingBattle) -> String {
    format!("battle_{}", pending.id.0)
}

/// Whether the factions of `agent` may know of an event (Agent Interface
/// Spec §6.9): what everyone knows (a turn's start and end, who owns a
/// province, what stands between two factions, who is destroyed and who
/// has won), and what is their own. An event of an army is known to its
/// faction, which the world is asked for while the army lives.
pub fn event_known(world: &CampaignWorld, event: &CampaignEvent, agent: &[FactionId]) -> bool {
    let mine = |f: &FactionId| agent.contains(f);
    let my_army = |a: &il_core::ArmyId| world.army(*a).is_some_and(|army| mine(&army.faction));
    let my_province = |p: &il_core::ProvinceId| {
        world
            .provinces()
            .get(usize::from(p.0))
            .is_some_and(|province| mine(&province.owner))
    };
    match event {
        CampaignEvent::TurnStarted { .. }
        | CampaignEvent::TurnEnded { .. }
        | CampaignEvent::ProvinceCaptured { .. }
        | CampaignEvent::TreatySigned { .. }
        | CampaignEvent::TreatyBroken { .. }
        | CampaignEvent::WarDeclared { .. }
        | CampaignEvent::FactionDestroyed { .. }
        | CampaignEvent::CampaignWon { .. } => true,
        CampaignEvent::BattleRequested {
            attacker, defender, ..
        } => mine(attacker) || mine(defender),
        // Who fought it is not in the event; the province's owner and the
        // winner are known to all, and a battle is seen by its neighbours.
        CampaignEvent::BattleResolved { .. } => true,
        CampaignEvent::ArmyCreated { army }
        | CampaignEvent::ArmyDestroyed { army }
        | CampaignEvent::ArmySplit { army, .. }
        | CampaignEvent::RegimentRecruited { army, .. } => my_army(army),
        CampaignEvent::ArmiesMerged { into, .. } => my_army(into),
        // A march is seen where an army is: by its own faction, and by
        // those who see the province it left or the one it entered.
        CampaignEvent::ArmyMoved {
            army,
            came_from,
            province,
        } => {
            my_army(army)
                || agent.iter().any(|f| {
                    world.sees_province(*f, *came_from) || world.sees_province(*f, *province)
                })
        }
        CampaignEvent::RegimentDisbanded { faction, .. }
        | CampaignEvent::GeneralDied { faction, .. } => mine(faction),
        CampaignEvent::GeneralRansomed { faction, by, .. } => mine(faction) || mine(by),
        CampaignEvent::ProposalReceived { from, to, .. }
        | CampaignEvent::ProposalAnswered { from, to, .. }
        | CampaignEvent::DiplomacyLapsed { from, to, .. } => mine(from) || mine(to),
        CampaignEvent::TechResearched { faction, .. }
        | CampaignEvent::AiCommandRejected { faction, .. } => mine(faction),
        CampaignEvent::BuildingCompleted { province, .. }
        | CampaignEvent::RebellionSpawned { province, .. } => my_province(province),
    }
}

/// An event as a line shows it: externally tagged, with a faction as its
/// Content ID, a province as its id in the map file and a hash as the
/// sixteen hex digits every tool prints.
pub fn event_json(world: &CampaignWorld, event: &CampaignEvent) -> Value {
    const FACTIONS: [&str; 9] = [
        "faction", "attacker", "defender", "by", "from", "to", "a", "b", "winner",
    ];
    let name = event_name(event);
    let mut value = serde_json::to_value(event).unwrap_or(Value::Null);
    if let Some(Value::Object(fields)) = value.get_mut(name) {
        for (key, field) in fields.iter_mut() {
            let number = field.as_u64();
            if FACTIONS.contains(&key.as_str()) {
                if let Some(n) = number.filter(|n| (*n as usize) < world.factions().len()) {
                    *field = faction_id(world, FactionId(n as u8));
                }
            } else if key == "province" || key == "came_from" {
                if let Some(n) = number {
                    *field = province_name(world, il_core::ProvinceId(n as u16));
                }
            } else if key == "hash"
                && let Some(n) = number
            {
                *field = json!(hash_text(n));
            }
        }
    }
    value
}

fn option<T>(value: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    value.map_or(Value::Null, f)
}

/// The observation of a view (Agent Interface Spec §6.9;
/// `docs/schemas/campaign-observation.schema.json`).
pub fn observation(world: &CampaignWorld, view: &CampaignView, agent: &[FactionId]) -> Value {
    let faction = |id: FactionId| faction_id(world, id);
    let province = |id: il_core::ProvinceId| province_name(world, id);

    let factions: Vec<Value> = view
        .factions
        .iter()
        .map(|f| {
            let mut row = Map::new();
            row.insert("faction".into(), json!(f.content.as_str()));
            let controller = if agent.contains(&f.id) {
                "agent"
            } else {
                "engine"
            };
            row.insert("controller".into(), json!(controller));
            row.insert("rebels".into(), json!(f.rebels));
            row.insert("destroyed".into(), json!(f.destroyed));
            row.insert("provinces".into(), json!(f.provinces));
            // What an engine faction chose at its last AiPhase: the debug
            // view alone.
            if !view.fair {
                let ai: Vec<Value> = f
                    .ai
                    .iter()
                    .map(|c| {
                        let about = match c.subject {
                            AiSubject::None => Value::Null,
                            AiSubject::Province(p) => json!({ "province": province(p) }),
                            AiSubject::Faction(other) => json!({ "faction": faction(other) }),
                            AiSubject::Army(a) => json!({ "army": a.0 }),
                        };
                        json!({
                            "category": c.channel.name(),
                            "action": c.action,
                            "score": crate::observe::rounded(c.score.to_f32_render(), 3),
                            "about": about,
                        })
                    })
                    .collect();
                row.insert("ai".into(), json!(ai));
            }
            if let Some(own) = &f.own {
                row.insert(
                    "own".into(),
                    json!({
                        "treasury": own.treasury,
                        "research": option(own.research.as_ref(), |(tech, points)| {
                            json!({ "tech": tech.as_str(), "points": points })
                        }),
                        "technologies": own.known.iter().map(ContentId::as_str).collect::<Vec<_>>(),
                        "budget": {
                            "tax": own.budget.tax,
                            "goods": own.budget.goods,
                            "trade": own
                                .budget
                                .trading
                                .iter()
                                .map(|(partner, gold)| json!({ "partner": faction(*partner), "gold": gold }))
                                .collect::<Vec<_>>(),
                            "upkeep": own.budget.upkeep,
                            "maintenance": own.budget.maintenance,
                            "net": own.budget.net(),
                        },
                        "research_points": own.research_points,
                        "researchable": own.researchable.iter().map(ContentId::as_str).collect::<Vec<_>>(),
                        "next_seq": own.next_seq,
                        "ended": own.ended,
                        // Its diplomatic orders that wait for the turn's
                        // resolution (T5-034).
                        "ordered": own
                            .ordered
                            .iter()
                            .map(|o| json!({ "target": faction(o.target), "action": o.action, "gold": o.gold }))
                            .collect::<Vec<_>>(),
                    }),
                );
            }
            Value::Object(row)
        })
        .collect();

    let provinces: Vec<Value> = view
        .provinces
        .iter()
        .map(|p| {
            let mut row = Map::new();
            row.insert("province".into(), json!(p.name));
            row.insert("owner".into(), faction(p.owner));
            row.insert("in_sight".into(), json!(p.in_sight));
            if let Some(own) = &p.own {
                row.insert(
                    "own".into(),
                    json!({
                        "population": own.population,
                        "tax_level": own.tax_level,
                        "public_order": own.public_order,
                        "buildings": own.buildings.iter().map(ContentId::as_str).collect::<Vec<_>>(),
                        "construction": option(own.construction.as_ref(), |(building, turns)| {
                            json!({
                                "building": building.as_str(),
                                "turns": turns,
                                "can_cancel": own.can_cancel_construction,
                            })
                        }),
                        "recruiting": own
                            .recruiting
                            .iter()
                            .enumerate()
                            .map(|(i, (unit, turns))| {
                                json!({
                                    "unit": unit.as_str(),
                                    "turns": turns,
                                    "can_cancel": own.can_cancel_recruiting.get(i).copied().unwrap_or(false),
                                })
                            })
                            .collect::<Vec<_>>(),
                        "unrest_turns": own.unrest_turns,
                        "captured_turn": own.captured_turn.map(|t| t.0),
                        "income": { "tax": own.income.tax, "goods": own.income.goods },
                        "growth": own.growth,
                        "order": {
                            "base": own.order.base,
                            "effects": own.order.effects,
                            "tax": own.order.tax,
                            "garrison": own.order.garrison,
                            "capture": own.order.capture,
                            "total": own.order.total,
                            "garrison_regiments": own.order.garrison_regiments,
                            "garrison_wanted": own.order.garrison_wanted,
                        },
                        "buildable": own.buildable.iter().map(ContentId::as_str).collect::<Vec<_>>(),
                        "recruit_pool": own.recruit_pool.iter().map(ContentId::as_str).collect::<Vec<_>>(),
                        "recruit_slots_free": own.recruit_slots_free,
                    }),
                );
            }
            Value::Object(row)
        })
        .collect();

    let armies: Vec<Value> = view
        .armies
        .iter()
        .map(|a| {
            let mut row = Map::new();
            row.insert("army".into(), json!(a.id.0));
            row.insert("faction".into(), faction(a.faction));
            row.insert("province".into(), province(a.province));
            row.insert(
                "general".into(),
                json!({ "unit": a.general_unit.as_str(), "rank": a.general_rank }),
            );
            row.insert(
                "regiments".into(),
                a.regiments
                    .iter()
                    .map(|r| {
                        json!({
                            "id": r.id,
                            "unit": r.unit.as_str(),
                            "count": r.count,
                            "experience_points": r.experience_points,
                        })
                    })
                    .collect(),
            );
            if let Some(own) = &a.own {
                row.insert(
                    "own".into(),
                    json!({
                        "general_wins": own.general_wins,
                        "general_name_key": own.general_name_key,
                        "movement_left": own.movement_left,
                        "path": own.path.iter().map(|p| province(*p)).collect::<Vec<_>>(),
                        "reach": own.reach,
                        "turns": own.turns,
                        "came_from": option(own.came_from, province),
                    }),
                );
            }
            Value::Object(row)
        })
        .collect();

    let relations: Vec<Value> = view
        .relations
        .iter()
        .map(|r| {
            let mut row = Map::new();
            row.insert("a".into(), faction(r.a));
            row.insert("b".into(), faction(r.b));
            row.insert("state".into(), json!(r.state));
            if let (Some(ab), Some(ba)) = (r.attitude_ab, r.attitude_ba) {
                row.insert("attitude_ab".into(), json!(ab));
                row.insert("attitude_ba".into(), json!(ba));
            }
            // What the next TurnEnd adds to each attitude, term by term
            // (decision of 2026-12-18).
            for (key, terms) in [("terms_ab", &r.terms_ab), ("terms_ba", &r.terms_ba)] {
                if let Some(t) = terms {
                    row.insert(
                        key.into(),
                        json!({
                            "personality": t.personality,
                            "border": t.border,
                            "common_enemy": t.common_enemy,
                            "relation": t.relation,
                            "grudge": t.grudge,
                            "fear": t.fear,
                            "drift": t.drift,
                            "change": t.change,
                        }),
                    );
                }
            }
            // What the first could propose to the second, and what it
            // would take (decision of 2026-12-16).
            for (key, offers) in [("offers_ab", &r.offers_ab), ("offers_ba", &r.offers_ba)] {
                if let Some(offers) = offers {
                    let rows: Vec<Value> = offers
                        .iter()
                        .map(|o| {
                            json!({
                                "action": o.action,
                                "accepted_now": o.accepted_now,
                                "gold_needed": o.gold_needed,
                            })
                        })
                        .collect();
                    row.insert(key.into(), Value::Array(rows));
                }
            }
            Value::Object(row)
        })
        .collect();

    let proposals: Vec<Value> = view
        .proposals
        .iter()
        .map(|p| {
            json!({
                "from": faction(p.from),
                "to": faction(p.to),
                "action": p.action,
                "gold": p.gold,
                "turn": p.turn.0,
            })
        })
        .collect();

    json!({
        "turn": view.turn.0,
        "season": view.season,
        "year": view.year,
        "phase": view.phase.name(),
        "hash": world.hash().to_string(),
        "view": if view.fair { "fair" } else { "debug" },
        "as": option(view.viewer, faction),
        "map": world.map_id().as_str(),
        "waiting": waiting(world),
        "winner": option(view.winner, faction),
        "factions": factions,
        "provinces": provinces,
        "armies": armies,
        "relations": relations,
        "proposals": proposals,
        "pending_battle": option(view.pending_battle.as_ref(), |b| {
            let forces = |side: &[il_sim_campaign::BattleForceView]| -> Vec<Value> {
                side.iter()
                    .map(|force| {
                        json!({
                            "army": force.army.map(|a| a.0),
                            "faction": faction(force.faction),
                            "general_rank": force.general_rank,
                            "reinforcement": force.reinforcement,
                            "regiments": force.regiments.iter().map(|r| json!({
                                "id": r.id,
                                "unit": r.unit.as_str(),
                                "count": r.count,
                                "experience_points": r.experience_points,
                            })).collect::<Vec<_>>(),
                        })
                    })
                    .collect()
            };
            json!({
                "battle": b.id.0,
                "province": province(b.province),
                "attacker": faction(b.attacker),
                "defender": faction(b.defender),
                "map": b.map.as_str(),
                "weather": b.weather,
                // The formula's reading of the two sides (SIM-CAMP-045):
                // whole strengths, the chance to three decimals.
                "strength_attacker": b.strength_attacker.floor_i32(),
                "strength_defender": b.strength_defender.floor_i32(),
                "attacker_chance": crate::observe::rounded(b.attacker_chance.to_f32_render(), 3),
                "attackers": forces(&b.attackers),
                "defenders": forces(&b.defenders),
            })
        }),
    })
}

impl CampaignSession {
    /// The header's turn, hash and phase.
    pub(crate) fn header(&self) -> (u32, String, &'static str) {
        (
            self.world.turn().0,
            self.world.hash().to_string(),
            self.world.phase().name(),
        )
    }

    /// `load { campaign, faction | factions, seed }`: the session and the
    /// response's body.
    pub(crate) fn load(
        regs: &Arc<Registries>,
        mut f: Fields,
    ) -> Result<(Self, Map<String, Value>), PlayError> {
        let campaign = f.need("campaign")?;
        let one = f.take("faction");
        let many = f.take("factions");
        let seed = f.uint("seed", 0, u64::MAX)?.unwrap_or(1);
        f.done("load")?;
        let content_id = |name: &str, value: &Value| {
            value
                .as_str()
                .and_then(|s| ContentId::new(s).ok())
                .ok_or_else(|| {
                    PlayError::bad_field(format!(
                        "{name}: expected a Content ID (`mod:item`), got {value}"
                    ))
                })
        };
        let map = content_id("campaign", &campaign)?;
        let humans: Vec<ContentId> = match (one, many) {
            (Some(_), Some(_)) => {
                return Err(PlayError::bad_field(
                    "faction: give `faction` (one) or `factions` (a list), not both",
                ));
            }
            (Some(one), None) => vec![content_id("faction", &one)?],
            (None, Some(Value::Array(list))) => list
                .iter()
                .map(|v| content_id("factions", v))
                .collect::<Result<_, _>>()?,
            (None, Some(other)) => {
                return Err(PlayError::bad_field(format!(
                    "factions: expected a list of faction ids, got {other}"
                )));
            }
            (None, None) => Vec::new(),
        };
        let start = CampaignStart {
            map,
            seed,
            humans: humans.clone(),
        };
        let world = CampaignWorld::new(&start, regs.clone()).map_err(|e| match &e {
            SetupError::UnknownMap(id) => {
                let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
                have.sort_unstable();
                PlayError::bad_field(if have.is_empty() {
                    format!("campaign: no campaign map `{id}`: the content has no campaign map")
                } else {
                    format!(
                        "campaign: no campaign map `{id}` in the content: it has {}",
                        have.join(", ")
                    )
                })
            }
            SetupError::HumanNotInCampaign(_)
            | SetupError::HumanIsRebels(_)
            | SetupError::HumanTwice(_) => PlayError::bad_field(format!("faction: {e}")),
            _ => PlayError::of(&anyhow::Error::new(e), &[]),
        })?;
        let session = Self::of(world, humans, true, Some(Vec::new()));
        let mut body = Map::new();
        body.insert("factions".into(), session.seats());
        body.insert("waiting".into(), waiting(&session.world));
        Ok((session, body))
    }

    fn of(
        world: CampaignWorld,
        named: Vec<ContentId>,
        fair: bool,
        recording: Option<Vec<RecordedCommand>>,
    ) -> Self {
        let agent = world
            .factions()
            .iter()
            .filter(|f| f.human)
            .map(|f| f.id)
            .collect();
        CampaignSession {
            world,
            agent,
            named,
            fair,
            recording,
            marks: BTreeMap::new(),
        }
    }

    /// The campaign's factions and who gives each its orders.
    fn seats(&self) -> Value {
        self.world
            .factions()
            .iter()
            .map(|f| {
                json!({
                    "faction": self.world.faction_content(f.id).as_str(),
                    "controller": if f.human { "agent" } else { "engine" },
                    "rebels": f.rebels,
                })
            })
            .collect()
    }

    /// A faction the agent plays, by the Content ID in `value`.
    fn seat(&self, name: &str, value: &Value) -> Result<FactionId, PlayError> {
        let id = value
            .as_str()
            .and_then(|s| ContentId::new(s).ok())
            .ok_or_else(|| {
                PlayError::bad_field(format!(
                    "{name}: expected a faction's Content ID, got {value}"
                ))
            })?;
        let Some(faction) = self.world.faction_of(&id) else {
            let known: Vec<&str> = self
                .world
                .factions()
                .iter()
                .map(|f| self.world.faction_content(f.id).as_str())
                .collect();
            return Err(PlayError::new(
                codes::PLAY_UNKNOWN_FACTION,
                format!(
                    "{id} is not a faction of this campaign (its factions: {})",
                    known.join(", ")
                ),
            ));
        };
        if !self.agent.contains(&faction) {
            return Err(PlayError::new(
                codes::PLAY_NOT_YOUR_FACTION,
                format!("{id} is played by the engine"),
            ));
        }
        Ok(faction)
    }

    /// The events of a request as the agent's factions may know them,
    /// each with the turn it happened in: `from` until a turn's end, the
    /// next turn after it.
    fn events(&self, from: u32, events: &[CampaignEvent]) -> Value {
        let mut turn = from;
        let mut rows = Vec::new();
        for event in events {
            if event_known(&self.world, event, &self.agent) {
                rows.push(json!({ "turn": turn, "event": event_json(&self.world, event) }));
            }
            if let CampaignEvent::TurnEnded { turn: ended, .. } = event {
                turn = ended.0 + 1;
            }
        }
        Value::Array(rows)
    }

    /// Gives the world one written command of `faction` and records it.
    fn give(
        &mut self,
        faction: FactionId,
        wire: WireCommand,
    ) -> Result<(u32, Vec<CampaignEvent>), PlayError> {
        let kind = self.world.resolve(&wire).map_err(|e| match &e {
            WireError::UnknownProvince(_) => {
                PlayError::new(il_sim_campaign::codes::UNKNOWN_PROVINCE, e.to_string())
            }
            WireError::UnknownFaction(_) => {
                PlayError::new(il_sim_campaign::codes::BAD_TARGET, e.to_string())
            }
            WireError::UnknownUnit(_)
            | WireError::UnknownBuilding(_)
            | WireError::UnknownTechnology(_)
            | WireError::PathAndTo => PlayError::bad_field(format!("kind: {e}")),
        })?;
        // A move ordered by its destination is recorded as the path the
        // engine found, so a replay walks the same provinces.
        let wire = match wire {
            WireCommand::MoveArmy { to: Some(_), .. } => self.world.wire(&kind),
            other => other,
        };
        let command = self.world.command(faction, kind);
        let turn = self.world.turn().0;
        let output = self.world.apply(&command).map_err(|rejection| {
            let code = rejection.reason.code();
            PlayError::new(
                code,
                format!(
                    "{} of {} was refused: {}",
                    wire.name(),
                    self.world.faction_content(faction),
                    codes::lookup(code.as_str()).map_or("", |info| info.title),
                ),
            )
        })?;
        if let Some(recording) = &mut self.recording {
            recording.push(RecordedCommand {
                turn,
                faction: self.world.faction_content(faction).clone(),
                kind: wire,
            });
        }
        Ok((command.seq, output.events))
    }

    /// The battle the turn waits for and which of the agent's factions
    /// answers it: the one `faction` names, or the first that leads a side
    /// of it.
    pub(crate) fn battle_to_answer(
        &self,
        faction: Option<&Value>,
    ) -> Result<(PendingBattle, FactionId), PlayError> {
        let Some(pending) = self.world.pending().cloned() else {
            return Err(PlayError::new(
                il_sim_campaign::codes::NO_BATTLE_PENDING,
                "no battle waits for an answer: the turn is not stopped at one",
            ));
        };
        let attacker = self.world.army(pending.attacker).map(|a| a.faction);
        let leads = |f: &FactionId| attacker == Some(*f) || pending.defender == *f;
        let faction = match faction {
            Some(value) => Some(self.seat("faction", value)?).filter(leads),
            None => self.agent.iter().copied().find(leads),
        };
        match faction {
            Some(faction) => Ok((pending, faction)),
            None => Err(PlayError::new(
                il_sim_campaign::codes::NOT_YOUR_BATTLE,
                format!(
                    "the battle is led by {} and {}, and no faction you named or play leads it",
                    attacker
                        .map_or_else(String::new, |f| self.world.faction_content(f).to_string()),
                    self.world.faction_content(pending.defender),
                ),
            )),
        }
    }

    /// Gives one command of `faction` and answers as `command` does:
    /// `applied`, the events and what the campaign waits for.
    pub(crate) fn answer(
        &mut self,
        faction: FactionId,
        wire: WireCommand,
    ) -> Result<Map<String, Value>, PlayError> {
        let turn = self.world.turn().0;
        let (seq, events) = self.give(faction, wire)?;
        let mut body = Map::new();
        body.insert("applied".into(), json!({ "turn": turn, "seq": seq }));
        body.insert("events".into(), self.events(turn, &events));
        body.insert("waiting".into(), waiting(&self.world));
        Ok(body)
    }

    /// `command { faction, kind }`.
    pub(crate) fn command(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let faction = f.need("faction")?;
        let kind = f.need("kind")?;
        f.done("command")?;
        let wire: WireCommand = serde_json::from_value(kind)
            .map_err(|e| PlayError::bad_field(format!("kind: not a campaign command ({e})")))?;
        let faction = self.seat("faction", &faction)?;
        let turn = self.world.turn().0;
        let moved = match &wire {
            WireCommand::MoveArmy { army, .. } => Some(il_core::ArmyId(*army)),
            _ => None,
        };
        // A result written by hand is taken when it is of the battle that
        // waits, and the session is no longer a fair one: `resolve` is how
        // a battle is fought or simulated.
        let by_hand = matches!(wire, WireCommand::ApplyBattleResult { .. });
        let (seq, events) = self.give(faction, wire)?;
        if by_hand {
            self.fair = false;
        }
        let mut body = Map::new();
        body.insert("applied".into(), json!({ "turn": turn, "seq": seq }));
        // A move answers with the path the army now has, how much of it
        // this turn covers and the turns all of it takes.
        if let Some(army) = moved.and_then(|id| self.world.army(id)) {
            let march = self.world.march(army, &army.path);
            body.insert(
                "march".into(),
                json!({
                    "path": army.path.iter().map(|p| province_name(&self.world, *p)).collect::<Vec<_>>(),
                    "reach": march.reach,
                    "turns": march.turns,
                }),
            );
        }
        body.insert("events".into(), self.events(turn, &events));
        body.insert("waiting".into(), waiting(&self.world));
        Ok(body)
    }

    /// `end_turn { faction? | turns? }`.
    pub(crate) fn end_turn(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let faction = f.take("faction");
        let turns = f.uint("turns", 1, TURN_CAP)?;
        f.done("end_turn")?;
        let mut events = Vec::new();
        let from = self.world.turn().0;
        match (faction, turns) {
            (Some(_), Some(_)) => {
                return Err(PlayError::bad_field(
                    "turns: `turns` ends whole turns for every faction you play; with `faction` one faction ends one turn",
                ));
            }
            (Some(faction), None) => {
                let faction = self.seat("faction", &faction)?;
                events.extend(self.give(faction, WireCommand::EndTurn)?.1);
            }
            (None, turns) => {
                for _ in 0..turns.unwrap_or(1) {
                    let turn = self.world.turn().0;
                    let waited: Vec<FactionId> = match self.world.waiting() {
                        Waiting::Orders(factions) => factions,
                        Waiting::Battle(_) => break,
                        Waiting::Nothing => Vec::new(),
                    };
                    if waited.is_empty() {
                        // Nobody is played, or those who were are destroyed:
                        // the engine plays the turn on.
                        events.extend(self.world.end_turn().events);
                    } else {
                        for faction in waited {
                            events.extend(self.give(faction, WireCommand::EndTurn)?.1);
                        }
                    }
                    if self.world.turn().0 == turn {
                        break;
                    }
                }
            }
        }
        let mut body = Map::new();
        body.insert("ended".into(), json!(self.world.turn().0 - from));
        body.insert("events".into(), self.events(from, &events));
        body.insert("waiting".into(), waiting(&self.world));
        Ok(body)
    }

    /// `observe { as }`.
    pub(crate) fn observe(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let who = f.need("as")?;
        f.done("observe")?;
        let viewer = if who.as_str() == Some("debug") {
            self.fair = false;
            Viewer::Debug
        } else {
            Viewer::Faction(self.seat("as", &who)?)
        };
        let view = self.world.view(viewer);
        let mut body = Map::new();
        body.insert(
            "observation".into(),
            observation(&self.world, &view, &self.agent),
        );
        Ok(body)
    }

    /// `snapshot { name, path? }`.
    pub(crate) fn snapshot(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let name = snapshot_name(&f.need("name")?)?;
        let path = f.string("path")?.map(PathBuf::from);
        f.done("snapshot")?;
        if !self.marks.contains_key(&name) && self.marks.len() >= SNAPSHOT_CAP {
            return Err(PlayError::bad_field(format!(
                "name: a session keeps at most {SNAPSHOT_CAP} snapshots; take this one under a name already used"
            )));
        }
        let bytes = self.world.snapshot();
        let mut body = Map::new();
        if let Some(path) = path {
            self.write_save(&path, None)?;
            body.insert("written".into(), json!([display_path(&path)]));
        }
        body.insert("snapshot_turn".into(), json!(self.world.turn().0));
        self.marks.insert(
            name,
            Mark {
                bytes,
                commands: self.recording.as_ref().map_or(0, Vec::len),
                recorded: self.recording.is_some(),
            },
        );
        Ok(body)
    }

    /// Writes the campaign as a campaign save (T5-040): the save container
    /// with the campaign's snapshot and, when one is being fought in the
    /// session, its battle.
    pub(crate) fn write_save(
        &self,
        path: &Path,
        battle: Option<il_save::CampaignBattle>,
    ) -> Result<(), PlayError> {
        let save = il_save::CampaignSave::of(&self.world, battle);
        make_parent(path)
            .and_then(|()| {
                use anyhow::Context;
                il_save::write(path, &save.header(&self.world), &save.to_bytes())
                    .with_context(|| format!("writing the save {}", path.display()))
            })
            .map_err(|e| PlayError::of(&e, &[path.to_path_buf()]))
    }

    /// `restore { name }`: back to a snapshot this session took, with the
    /// recording as it was then.
    pub(crate) fn restore_named(&mut self, name: &str) -> Result<Map<String, Value>, PlayError> {
        let mark = self.marks.get(name).ok_or_else(|| {
            PlayError::new(
                codes::PLAY_UNKNOWN_SNAPSHOT,
                format!("this session took no snapshot named \"{name}\""),
            )
        })?;
        let world = CampaignWorld::restore(&mark.bytes, self.world.regs().clone())
            .map_err(|e| PlayError::new(codes::FAILED, format!("restoring \"{name}\": {e}")))?;
        self.recording = match (self.recording.take(), mark.recorded) {
            (Some(mut commands), true) => {
                commands.truncate(mark.commands);
                Some(commands)
            }
            _ => None,
        };
        self.world = world;
        self.fair = false;
        let mut body = Map::new();
        body.insert("snapshot_turn".into(), json!(self.world.turn().0));
        body.insert("waiting".into(), waiting(&self.world));
        Ok(body)
    }

    /// `restore { path }` of a campaign save or a campaign snapshot file: a
    /// session of its own, with no recording of how the campaign came
    /// there, and the battle that was being fought when a save was
    /// written, for the caller to open. Under content that has changed
    /// since a save was written the body lists `warnings` (what was
    /// replaced or dropped, a battle that is not continued).
    pub(crate) fn restore_file(
        regs: &Arc<Registries>,
        path: &Path,
    ) -> Result<RestoredCampaign, PlayError> {
        let owned = path.to_path_buf();
        let loaded = read_campaign_file(path, regs)
            .map_err(|e| PlayError::of(&e, std::slice::from_ref(&owned)))?;
        let (world, battle, warnings) = (loaded.world, loaded.battle, loaded.warnings);
        let named = world
            .factions()
            .iter()
            .filter(|f| f.human)
            .map(|f| world.faction_content(f.id).clone())
            .collect();
        let session = Self::of(world, named, false, None);
        let mut body = Map::new();
        body.insert("snapshot_turn".into(), json!(session.world.turn().0));
        body.insert("factions".into(), session.seats());
        body.insert("waiting".into(), waiting(&session.world));
        if !warnings.is_empty() {
            body.insert("warnings".into(), json!(warnings));
        }
        Ok((session, body, battle))
    }

    /// `record { campaign }`: the session so far as a campaign recording.
    pub(crate) fn record(&mut self, mut f: Fields) -> Result<Map<String, Value>, PlayError> {
        let path = f.string("campaign")?.map(PathBuf::from);
        f.done("record")?;
        let Some(path) = path else {
            return Err(PlayError::bad_field(
                "campaign: missing (a campaign session records to `campaign`, the file to write)",
            ));
        };
        let Some(commands) = &self.recording else {
            return Err(PlayError::new(
                codes::FAILED,
                "a campaign restored from a snapshot file has no recording of how it came there",
            ));
        };
        let recording = CampaignRecording {
            campaign: self.world.map_id().clone(),
            seed: self.world.seed(),
            factions: self.named.clone(),
            commands: commands.clone(),
        };
        let note = format!(
            "{}, fair: {}, turn {}, final hash {}",
            recording.campaign,
            self.fair,
            self.world.turn().0,
            self.world.hash()
        );
        write_recording(&path, &recording, &note)
            .map_err(|e| PlayError::of(&e, std::slice::from_ref(&path)))?;
        let mut body = Map::new();
        body.insert("written".into(), json!([display_path(&path)]));
        Ok(body)
    }
}
