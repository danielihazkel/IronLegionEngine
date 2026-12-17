//! `il_cli describe` (T4-011, Agent Interface Spec §5.4, TDD §19,
//! REQ-AGT-001): what the engine has, said by the engine. An agent that
//! builds a game asks here what content kinds there are and where their
//! files go, what a loaded item holds, which tunables the rules have, which
//! Commands a player can give and why one is refused, which inputs an AI
//! consideration can read, and which diagnostics exist.
//!
//! Every table is taken from the thing it describes: the kinds from
//! [`KindTag`], a registry from the merged content, the tunables from the
//! rules schemas (the walker `tests/tests/rules_fields_read.rs` uses), the
//! Commands and the AI inputs through exhaustive matches on `CommandKind`
//! and `InputId`, the diagnostics from the code tables. A new kind, field,
//! Command or input cannot be added without appearing here.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use il_core::{Angle, PlayerId, RegimentId, S, Scalar, V2};
use il_data::codes::Code;
use il_data::load_order::ModSet;
use il_data::pipeline::{merged_json, merged_singleton_json};
use il_data::schema::{self, KindTag};
use il_data::{ContentId, Diagnostics, InputId, InputScope};
use il_sim_battle::codes as sim;
use il_sim_battle::{AbilityTarget, CommandKind, FireMode, SpeedMode};
use serde_json::{Value, json};

use crate::codes;
use crate::output::{ContentError, bad_argument};

/// What `il_cli describe` is asked for.
pub enum What {
    /// Every content kind: its folder, its schema, its SDK section.
    Kinds,
    /// The loaded items of one kind, merged over every mod, as an author
    /// would have written them in one file.
    Registry {
        /// The kind's folder under `content/` (`units`, `ai/profiles`).
        kind: String,
        /// One item only.
        id: Option<String>,
    },
    /// Every tunable of the rules files with its value.
    Rules,
    /// Every Command a player can give.
    Commands,
    /// Every input an AI consideration can read.
    AiInputs,
    /// Every diagnostic code.
    Diagnostics,
    /// The engine's own layer: its strings and its default bindings.
    Interface,
}

/// Options of `il_cli describe`.
pub struct DescribeOptions {
    pub what: What,
    /// The game (`registry` and `rules` only).
    pub content_root: PathBuf,
    /// Mods loaded after the game, in order (`registry` and `rules` only).
    pub mods: Vec<PathBuf>,
}

/// Prints the description as text and returns it as the envelope's `data`
/// (the envelope's `command` says which description it is).
pub fn describe(opts: &DescribeOptions, out: &mut dyn Write) -> anyhow::Result<Value> {
    match &opts.what {
        What::Kinds => kinds(out),
        What::Registry { kind, id } => registry(opts, kind, id.as_deref(), out),
        What::Rules => rules(opts, out),
        What::Commands => commands(out),
        What::AiInputs => ai_inputs(out),
        What::Diagnostics => diagnostics(out),
        What::Interface => interface(out),
    }
}

// ------------------------------------------------------------------ kinds

/// The name of a kind in these tables: the folder of a registry kind
/// (`units`), `rules/<file>` of a rules file, `manifest`, `input/bindings`.
pub fn kind_name(kind: KindTag) -> String {
    if let Some(dir) = kind.content_dir() {
        dir.to_string()
    } else if let Some(file) = kind.rules_file() {
        format!("rules/{file}")
    } else {
        match kind {
            KindTag::Manifest => "manifest".to_string(),
            _ => "input/bindings".to_string(),
        }
    }
}

/// Where a mod keeps the files of a kind, from the mod's root.
fn kind_path(kind: KindTag) -> String {
    if let Some(dir) = kind.content_dir() {
        format!("content/{dir}/*.json5")
    } else if let Some(file) = kind.rules_file() {
        format!("content/rules/{file}.json5")
    } else {
        match kind {
            KindTag::Manifest => "mod.json5".to_string(),
            _ => "content/input/bindings.json5".to_string(),
        }
    }
}

/// The section of the Modding SDK Spec (`docs/06-modding-sdk-spec.md`)
/// that describes a kind.
pub fn sdk_section(kind: KindTag) -> &'static str {
    match kind {
        KindTag::Manifest => "2.2",
        KindTag::Unit => "4.1",
        KindTag::Formation => "4.2",
        KindTag::Faction => "4.3",
        KindTag::Ability => "4.4",
        KindTag::Map => "4.7",
        KindTag::AiActionSet | KindTag::AiProfile => "4.8",
        KindTag::RulesMovement
        | KindTag::RulesFormation
        | KindTag::RulesCombat
        | KindTag::RulesMorale
        | KindTag::RulesFatigue
        | KindTag::RulesGeneral
        | KindTag::RulesVisibility
        | KindTag::RulesBattleFlow
        | KindTag::RulesCampaign
        | KindTag::RulesDiplomacy
        | KindTag::RulesWeather => "4.9",
        KindTag::InputBindings => "4.11",
        KindTag::GroupFormation | KindTag::Zone | KindTag::SpriteSet => "4.12",
        KindTag::SoundSet => "4.14",
        KindTag::Technology => "4.5",
        KindTag::Building => "4.6",
        KindTag::CampaignMap => "4.15",
        KindTag::MusicSet => "4.16",
    }
}

fn kinds(out: &mut dyn Write) -> anyhow::Result<Value> {
    let mut rows = Vec::new();
    for kind in KindTag::ALL {
        let name = kind_name(kind);
        let path = kind_path(kind);
        let file = kind.schema_file();
        let schema_name = crate::schemas::name_of(file);
        let section = sdk_section(kind);
        writeln!(
            out,
            "{name:<18} {path:<34} schema {schema_name:<20} SDK §{section:<5} {}",
            kind.label()
        )?;
        rows.push(json!({
            "kind": name,
            "label": kind.label(),
            "path": path,
            "schema": schema_name,
            "schema_file": format!("docs/schemas/{file}"),
            "sdk": section,
            "registry": kind.content_dir().is_some(),
        }));
    }
    Ok(json!({ "kinds": rows }))
}

// --------------------------------------------------------------- registry

/// The mod set of the game and its mods, with the failure `il_cli` gives
/// any content that does not resolve.
fn mod_set(content_root: &Path, mods: &[PathBuf]) -> anyhow::Result<ModSet> {
    let mut roots = vec![content_root.to_path_buf()];
    roots.extend(mods.iter().cloned());
    il_data::discover_set(&roots).map_err(|d| content_error(content_root, roots, d))
}

fn content_error(content_root: &Path, roots: Vec<PathBuf>, d: Diagnostics) -> anyhow::Error {
    ContentError {
        content_root: content_root.to_path_buf(),
        roots,
        diagnostics: d,
    }
    .into()
}

/// The merged objects of a registry kind.
pub(crate) fn merged(
    kind: KindTag,
    set: &ModSet,
) -> Result<BTreeMap<ContentId, Value>, Diagnostics> {
    match kind {
        KindTag::Unit => merged_json::<il_data::UnitType>(set),
        KindTag::Formation => merged_json::<il_data::FormationTemplate>(set),
        KindTag::GroupFormation => merged_json::<il_data::GroupFormationTemplate>(set),
        KindTag::Faction => merged_json::<il_data::Faction>(set),
        KindTag::Zone => merged_json::<il_data::ZoneType>(set),
        KindTag::Map => merged_json::<il_data::MapDef>(set),
        KindTag::SpriteSet => merged_json::<il_data::SpriteSet>(set),
        KindTag::SoundSet => merged_json::<il_data::SoundSet>(set),
        KindTag::Ability => merged_json::<il_data::Ability>(set),
        KindTag::AiActionSet => merged_json::<il_data::AiActionSet>(set),
        KindTag::AiProfile => merged_json::<il_data::AiProfile>(set),
        KindTag::Technology => merged_json::<il_data::Technology>(set),
        KindTag::Building => merged_json::<il_data::Building>(set),
        KindTag::CampaignMap => merged_json::<il_data::CampaignMap>(set),
        KindTag::MusicSet => merged_json::<il_data::MusicSet>(set),
        KindTag::Manifest
        | KindTag::RulesMovement
        | KindTag::RulesFormation
        | KindTag::RulesCombat
        | KindTag::RulesMorale
        | KindTag::RulesFatigue
        | KindTag::RulesGeneral
        | KindTag::RulesVisibility
        | KindTag::RulesBattleFlow
        | KindTag::RulesCampaign
        | KindTag::RulesDiplomacy
        | KindTag::RulesWeather
        | KindTag::InputBindings => Ok(BTreeMap::new()),
    }
}

fn registry(
    opts: &DescribeOptions,
    kind: &str,
    id: Option<&str>,
    out: &mut dyn Write,
) -> anyhow::Result<Value> {
    let names: Vec<&str> = KindTag::ALL
        .iter()
        .filter_map(|k| k.content_dir())
        .collect();
    let Some(tag) = KindTag::ALL
        .into_iter()
        .find(|k| k.content_dir() == Some(kind))
    else {
        let nearest = il_data::text::nearest(kind, names.iter().copied())
            .map_or(String::new(), |n| format!("; did you mean {n}?"));
        return Err(bad_argument(format!(
            "--kind {kind}: not a registry kind{nearest} (the kinds: {})",
            names.join(", ")
        )));
    };
    // The load first: content that does not validate fails here as it does
    // everywhere, and only what loaded is listed.
    let regs = crate::load_registries_with_mods(&opts.content_root, &opts.mods)?;
    let set = mod_set(&opts.content_root, &opts.mods)?;
    let mut roots = vec![opts.content_root.clone()];
    roots.extend(opts.mods.iter().cloned());
    let items = merged(tag, &set).map_err(|d| content_error(&opts.content_root, roots, d))?;
    let loaded = |item: &ContentId| loaded_ids(&regs, tag).contains(item);
    let mut rows = Vec::new();
    for (item, value) in &items {
        if !loaded(item) || id.is_some_and(|want| want != item.as_str()) {
            continue;
        }
        writeln!(out, "{item}")?;
        let text = serde_json::to_string_pretty(value)?;
        for line in text.lines() {
            writeln!(out, "  {line}")?;
        }
        rows.push(json!({ "id": item.as_str(), "value": value }));
    }
    if let Some(want) = id
        && rows.is_empty()
    {
        let all: Vec<&str> = items.keys().map(ContentId::as_str).collect();
        let nearest = il_data::text::nearest(want, all.iter().copied())
            .map_or(String::new(), |n| format!("; did you mean {n}?"));
        return Err(bad_argument(format!(
            "--id {want}: no loaded item of kind {kind} has this id{nearest}"
        )));
    }
    Ok(json!({
        "kind": kind,
        "content_hash": crate::output::hash_text(regs.content_registry_hash),
        "items": rows,
    }))
}

/// The ids a registry holds after the load.
fn loaded_ids(regs: &il_data::Registries, kind: KindTag) -> Vec<ContentId> {
    match kind {
        KindTag::Unit => regs.units.ids().cloned().collect(),
        KindTag::Formation => regs.formations.ids().cloned().collect(),
        KindTag::GroupFormation => regs.group_formations.ids().cloned().collect(),
        KindTag::Faction => regs.factions.ids().cloned().collect(),
        KindTag::Zone => regs.zones.ids().cloned().collect(),
        KindTag::Map => regs.maps.ids().cloned().collect(),
        KindTag::SpriteSet => regs.sprite_sets.ids().cloned().collect(),
        KindTag::SoundSet => regs.sound_sets.ids().cloned().collect(),
        KindTag::Ability => regs.abilities.ids().cloned().collect(),
        KindTag::AiActionSet => regs.ai_action_sets.ids().cloned().collect(),
        KindTag::AiProfile => regs.ai_profiles.ids().cloned().collect(),
        KindTag::Technology => regs.technologies.ids().cloned().collect(),
        KindTag::Building => regs.buildings.ids().cloned().collect(),
        KindTag::CampaignMap => regs.campaign_maps.ids().cloned().collect(),
        KindTag::MusicSet => regs.music_sets.ids().cloned().collect(),
        _ => Vec::new(),
    }
}

// ------------------------------------------------------------------ rules

/// The units a tunable is given in: the values of `x-unit` in the rules
/// schemas. `ticks` are simulation ticks, 20 a second; `fraction` is a
/// share where 1 is the whole (0.15 is 15 %); `multiplier` is a factor on
/// another value; `morale` is points of the 0 to 100 scale and `fatigue`
/// of the 0 to 1 scale; `turns` are campaign turns and `gold` the
/// campaign's money (T5-010); `number` has no dimension; `flag` is a boolean,
/// `choice` one of a list, `table` an object of several values.
pub const UNITS: [&str; 19] = [
    "ticks",
    "m",
    "m/s2",
    "deg",
    "deg/s",
    "fraction",
    "multiplier",
    "morale",
    "morale/s",
    "fatigue",
    "fatigue/s",
    "hp",
    "count",
    "turns",
    "gold",
    "number",
    "flag",
    "choice",
    "table",
];

/// The SIM rule ids a description names (`SIM-MOR-003`), in order, once
/// each.
pub fn rule_ids(description: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes = description.as_bytes();
    let mut i = 0;
    while let Some(at) = description[i..].find("SIM-") {
        let start = i + at;
        let mut end = start + 4;
        while end < bytes.len() && bytes[end].is_ascii_uppercase() {
            end += 1;
        }
        let letters = end - (start + 4);
        if letters > 0 && end < bytes.len() && bytes[end] == b'-' {
            let digits_from = end + 1;
            let mut stop = digits_from;
            while stop < bytes.len() && bytes[stop].is_ascii_digit() {
                stop += 1;
            }
            if stop > digits_from {
                let id = description[start..stop].to_string();
                if !out.contains(&id) {
                    out.push(id);
                }
                end = stop;
            }
        }
        i = end;
    }
    out
}

/// The value at a dotted path of a rules object.
fn value_at<'a>(root: Option<&'a Value>, path: &str) -> Option<&'a Value> {
    let mut cur = root?;
    for seg in path.split('.') {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// The schema node of a rules leaf: its own node, where `x-unit` and the
/// description stand.
fn leaf_node(kind: KindTag, path: &str) -> Option<&'static Value> {
    let mut cur = &schema::schema(kind).raw;
    for seg in path.split('.') {
        cur = cur.get("properties")?.get(seg)?;
    }
    Some(cur)
}

fn compact(value: Option<&Value>) -> String {
    value.map_or("(not set)".to_string(), Value::to_string)
}

fn rules(opts: &DescribeOptions, out: &mut dyn Write) -> anyhow::Result<Value> {
    let set = mod_set(&opts.content_root, &opts.mods)?;
    let game = mod_set(&opts.content_root, &[])?;
    let mut roots = vec![opts.content_root.clone()];
    roots.extend(opts.mods.iter().cloned());
    let mut rows = Vec::new();
    let mut current = None;
    let mut merged_file = None;
    let mut game_file = None;
    for (kind, path) in schema::rule_fields() {
        let file = kind.rules_file().expect("a rules kind");
        if current != Some(kind) {
            current = Some(kind);
            merged_file = merged_singleton_json(&set, "rules", file)
                .map_err(|d| content_error(&opts.content_root, roots.clone(), d))?;
            game_file = merged_singleton_json(&game, "rules", file)
                .map_err(|d| content_error(&opts.content_root, roots.clone(), d))?;
        }
        let node = leaf_node(kind, &path);
        let text = |key: &str| node.and_then(|n| n.get(key)).and_then(Value::as_str);
        let description = text("description").unwrap_or("");
        let unit = text("x-unit");
        let value = value_at(merged_file.as_ref(), &path);
        let default = value_at(game_file.as_ref(), &path);
        let ids = rule_ids(description);
        let name = format!("rules.{file}.{path}");
        let changed = if value == default {
            String::new()
        } else {
            format!(" (the game's own: {})", compact(default))
        };
        writeln!(
            out,
            "{name} = {}{changed} [{}] {}",
            compact(value),
            unit.unwrap_or("?"),
            ids.join(" ")
        )?;
        writeln!(out, "    {description}")?;
        let mut row = json!({
            "field": name,
            "file": file,
            "path": path,
            "value": value,
            "default": default,
            "unit": unit,
            "rules": ids,
            "description": description,
        });
        for key in ["type", "minimum", "maximum", "exclusiveMinimum", "enum"] {
            if let Some(v) = node.and_then(|n| n.get(key)) {
                row[key] = v.clone();
            }
        }
        rows.push(row);
    }
    Ok(json!({ "fields": rows }))
}

// --------------------------------------------------------------- commands

/// One field of a Command.
pub struct FieldDoc {
    pub name: &'static str,
    /// How the field is written in JSON.
    pub ty: &'static str,
    /// False for a field a Command may leave out.
    pub required: bool,
    pub meaning: &'static str,
}

/// What `describe commands` says of one Command kind.
pub struct CommandDoc {
    /// The variant's name, the key of the Command in a scenario file.
    pub kind: &'static str,
    pub summary: &'static str,
    pub fields: &'static [FieldDoc],
    /// The battle phases that take the Command; in any other it is
    /// rejected with `command.wrong_phase`.
    pub phases: &'static [&'static str],
    /// Why the simulation rejects it, beyond the two every Command shares.
    pub rejections: &'static [Code],
}

/// What every Command can be rejected for.
pub const COMMON_REJECTIONS: [Code; 2] = [sim::STALE_TICK, sim::WRONG_PHASE];

const REGIMENTS: FieldDoc = FieldDoc {
    name: "regiments",
    ty: "[regiment id]",
    required: true,
    meaning: "The regiments the Command addresses; every one must exist and belong to the player, or the whole Command is rejected.",
};
const ORDERS: &[&str] = &["Battle", "Pursuit"];
const FROM_DEPLOYMENT: &[&str] = &["Deployment", "Battle", "Pursuit"];
const DEPLOYMENT: &[&str] = &["Deployment"];
const ALWAYS: &[&str] = &["Deployment", "Battle", "Pursuit", "Ended"];
/// What a Command for regiments is rejected for.
const OWNED: [Code; 3] = [sim::UNKNOWN_REGIMENT, sim::NOT_OWNER, sim::ROUTING];

/// The description of a Command kind. The match is exhaustive: a new
/// variant of `CommandKind` does not compile without its entry.
pub fn command_doc(kind: &CommandKind) -> CommandDoc {
    match kind {
        CommandKind::Move { .. } => CommandDoc {
            kind: "Move",
            summary: "Each regiment goes to the point (clamped to the map) and reforms there. An engaged regiment breaks off, pays the disengage shock (SIM-MOR-025) and ignores `facing`.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "target",
                    ty: "[x, y] in metres",
                    required: true,
                    meaning: "Where the regiment's anchor goes.",
                },
                FieldDoc {
                    name: "facing",
                    ty: "angle in radians, counter-clockwise from +x, or null",
                    required: false,
                    meaning: "The facing to turn to on arrival; without it the regiment stays as it arrived.",
                },
                FieldDoc {
                    name: "speed",
                    ty: "\"Walk\" | \"Run\" | \"March\"",
                    required: true,
                    meaning: "The speed mode of this order.",
                },
            ],
            phases: ORDERS,
            rejections: &OWNED,
        },
        CommandKind::AttackRegiment { .. } => CommandDoc {
            kind: "AttackRegiment",
            summary: "Each regiment chases the target regiment and fights it (SIM-CMBT-004), at the speed mode it already has. Changing target while engaged pays the disengage shock.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "target",
                    ty: "regiment id",
                    required: true,
                    meaning: "An enemy regiment with soldiers left that every addressed regiment's side can see.",
                },
            ],
            phases: ORDERS,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::INVALID_TARGET,
                sim::NOT_VISIBLE,
            ],
        },
        CommandKind::AttackMove { .. } => CommandDoc {
            kind: "AttackMove",
            summary: "Each regiment goes to the point and attacks the enemy it meets on the way (SIM-CMBT-005), at the speed mode it already has.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "target",
                    ty: "[x, y] in metres",
                    required: true,
                    meaning: "Where the regiment's anchor goes.",
                },
            ],
            phases: ORDERS,
            rejections: &OWNED,
        },
        CommandKind::Halt { .. } => CommandDoc {
            kind: "Halt",
            summary: "Each regiment stops where it stands and its order ends.",
            fields: &[REGIMENTS],
            phases: ORDERS,
            rejections: &OWNED,
        },
        CommandKind::SetFormation { .. } => CommandDoc {
            kind: "SetFormation",
            summary: "Each regiment morphs into the formation template (SIM-FORM-032). Every regiment's unit types must list the template, or none changes.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "template",
                    ty: "content id of a formation",
                    required: true,
                    meaning: "The formation template to take.",
                },
                FieldDoc {
                    name: "ranks",
                    ty: "integer or null",
                    required: false,
                    meaning: "The depth asked for; without it the template's own.",
                },
            ],
            phases: FROM_DEPLOYMENT,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::COMMAND_UNKNOWN_CONTENT,
                sim::FORMATION_NOT_ALLOWED,
            ],
        },
        CommandKind::SetFacing { .. } => CommandDoc {
            kind: "SetFacing",
            summary: "Each regiment turns in place to the facing, by a wheel or an about-face.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "facing",
                    ty: "angle in radians, counter-clockwise from +x",
                    required: true,
                    meaning: "The facing to take.",
                },
            ],
            phases: FROM_DEPLOYMENT,
            rejections: &OWNED,
        },
        CommandKind::SetSpeedMode { .. } => CommandDoc {
            kind: "SetSpeedMode",
            summary: "Sets the speed mode of each regiment's order; `AttackRegiment`, `AttackMove` and `GroupFormation` keep it.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "mode",
                    ty: "\"Walk\" | \"Run\" | \"March\"",
                    required: true,
                    meaning: "The speed mode.",
                },
            ],
            phases: ORDERS,
            rejections: &OWNED,
        },
        CommandKind::GroupFormation { .. } => CommandDoc {
            kind: "GroupFormation",
            summary: "Arranges the regiments as one body by a group formation template: each is given a place and a depth, and moves there at the speed mode it already has.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "template",
                    ty: "content id of a group formation",
                    required: true,
                    meaning: "The group formation template.",
                },
                FieldDoc {
                    name: "anchor",
                    ty: "[x, y] in metres",
                    required: true,
                    meaning: "The centre of the arrangement.",
                },
                FieldDoc {
                    name: "facing",
                    ty: "angle in radians, counter-clockwise from +x",
                    required: true,
                    meaning: "The facing of the arrangement.",
                },
                FieldDoc {
                    name: "width",
                    ty: "metres",
                    required: true,
                    meaning: "The width the arrangement may take.",
                },
            ],
            phases: ORDERS,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::COMMAND_UNKNOWN_CONTENT,
            ],
        },
        CommandKind::FireMode { .. } => CommandDoc {
            kind: "FireMode",
            summary: "Sets how each regiment shoots (SIM-PROJ-001); every one must be of a unit with a `ranged` block. The target is chosen anew under the new mode.",
            fields: &[
                REGIMENTS,
                FieldDoc {
                    name: "mode",
                    ty: "\"FireAtWill\" | \"Hold\" | { \"Target\": regiment id }",
                    required: true,
                    meaning: "Shoot at what comes in range, do not shoot, or shoot at one visible enemy regiment with soldiers left.",
                },
            ],
            phases: ORDERS,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::NOT_RANGED,
                sim::INVALID_TARGET,
                sim::NOT_VISIBLE,
            ],
        },
        CommandKind::UseAbility { .. } => CommandDoc {
            kind: "UseAbility",
            summary: "The regiment uses an ability of its unit type or of its living general (SIM-ABIL-003).",
            fields: &[
                FieldDoc {
                    name: "regiment",
                    ty: "regiment id",
                    required: true,
                    meaning: "The regiment that uses the ability; it must exist and belong to the player.",
                },
                FieldDoc {
                    name: "ability",
                    ty: "content id of an ability",
                    required: true,
                    meaning: "The ability.",
                },
                FieldDoc {
                    name: "target",
                    ty: "\"SelfTarget\" | { \"Point\": [x, y] } | { \"Regiment\": regiment id }",
                    required: true,
                    meaning: "What the ability is aimed at; the form must fit the ability's `targeting`.",
                },
            ],
            phases: ORDERS,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::COMMAND_UNKNOWN_CONTENT,
                sim::ABILITY_NOT_OWNED,
                sim::ABILITY_ON_COOLDOWN,
                sim::ABILITY_NO_ENERGY,
                sim::ABILITY_BAD_TARGET,
                sim::ABILITY_OUT_OF_RANGE,
                sim::ABILITY_ENGAGED,
                sim::ABILITY_MOVING,
            ],
        },
        CommandKind::Withdraw { .. } => CommandDoc {
            kind: "Withdraw",
            summary: "Each regiment marches for its side's escape edge and leaves the battle (SIM-FLOW-014); its soldiers count as withdrawn. A routing or shattered regiment ignores it without a rejection.",
            fields: &[REGIMENTS],
            phases: ORDERS,
            rejections: &[sim::UNKNOWN_REGIMENT, sim::NOT_OWNER],
        },
        CommandKind::Deploy { .. } => CommandDoc {
            kind: "Deploy",
            summary: "Places a regiment during the deployment (SIM-FLOW-011): its anchor moves to the position and its soldiers stand on their slots.",
            fields: &[
                FieldDoc {
                    name: "regiment",
                    ty: "regiment id",
                    required: true,
                    meaning: "The regiment to place; it must exist and belong to the player.",
                },
                FieldDoc {
                    name: "position",
                    ty: "[x, y] in metres",
                    required: true,
                    meaning: "Where the anchor goes; inside the side's deployment polygon.",
                },
                FieldDoc {
                    name: "facing",
                    ty: "angle in radians, counter-clockwise from +x",
                    required: true,
                    meaning: "The facing to stand in.",
                },
                FieldDoc {
                    name: "template",
                    ty: "content id of a formation, or null",
                    required: false,
                    meaning: "A formation template to take first; it is not checked against the unit's list here.",
                },
            ],
            phases: DEPLOYMENT,
            rejections: &[
                sim::UNKNOWN_REGIMENT,
                sim::NOT_OWNER,
                sim::ROUTING,
                sim::OUTSIDE_DEPLOYMENT_ZONE,
                sim::COMMAND_UNKNOWN_CONTENT,
            ],
        },
        CommandKind::ConfirmDeployment => CommandDoc {
            kind: "ConfirmDeployment",
            summary: "Every side the player owns confirms its deployment; the battle begins once every side has (SIM-FLOW-011).",
            fields: &[],
            phases: DEPLOYMENT,
            rejections: &[],
        },
        CommandKind::Pause => CommandDoc {
            kind: "Pause",
            summary: "Recorded for replays and peers; the simulation does nothing with it (SIM-DET-008).",
            fields: &[],
            phases: ALWAYS,
            rejections: &[],
        },
        CommandKind::SetSpeed { .. } => CommandDoc {
            kind: "SetSpeed",
            summary: "Recorded for replays and peers; the simulation does nothing with it (SIM-DET-008).",
            fields: &[FieldDoc {
                name: "mult_x100",
                ty: "integer",
                required: true,
                meaning: "The game speed the application runs at, in hundredths (100 is real time).",
            }],
            phases: ALWAYS,
            rejections: &[],
        },
        CommandKind::Surrender => CommandDoc {
            kind: "Surrender",
            summary: "Every side the player owns gives up and is defeated at the end of the tick (SIM-FLOW-017).",
            fields: &[],
            phases: FROM_DEPLOYMENT,
            rejections: &[],
        },
        CommandKind::TransferControl { .. } => CommandDoc {
            kind: "TransferControl",
            summary: "Hands every side of player `from` to player `to`; 255 is the engine AI. Only `from` itself or the engine may send it; from anyone else it is rejected with `command.wrong_phase`.",
            fields: &[
                FieldDoc {
                    name: "from",
                    ty: "player id",
                    required: true,
                    meaning: "The player whose sides are handed over.",
                },
                FieldDoc {
                    name: "to",
                    ty: "player id",
                    required: true,
                    meaning: "The player who takes them; 255 is the engine AI.",
                },
            ],
            phases: FROM_DEPLOYMENT,
            rejections: &[],
        },
    }
}

/// One Command of every kind, as an example of its shape. A test compares
/// the kinds with the variants written in `enum CommandKind`.
pub fn command_examples() -> Vec<CommandKind> {
    let at = |x: i32, y: i32| V2::new(S::from_i32(x), S::from_i32(y));
    let id = |s: &str| ContentId::new(s).expect("a content id");
    let east = Angle::new(S::ZERO);
    vec![
        CommandKind::Move {
            regiments: vec![RegimentId(0), RegimentId(1)],
            target: at(520, 150),
            facing: None,
            speed: SpeedMode::Run,
        },
        CommandKind::AttackRegiment {
            regiments: vec![RegimentId(0)],
            target: RegimentId(9),
        },
        CommandKind::AttackMove {
            regiments: vec![RegimentId(0)],
            target: at(520, 150),
        },
        CommandKind::Halt {
            regiments: vec![RegimentId(0)],
        },
        CommandKind::SetFormation {
            regiments: vec![RegimentId(0)],
            template: id("rome:line"),
            ranks: Some(4),
        },
        CommandKind::SetFacing {
            regiments: vec![RegimentId(0)],
            facing: east,
        },
        CommandKind::SetSpeedMode {
            regiments: vec![RegimentId(0)],
            mode: SpeedMode::March,
        },
        CommandKind::GroupFormation {
            regiments: vec![RegimentId(0), RegimentId(1), RegimentId(2)],
            template: id("rome:battle_line"),
            anchor: at(400, 200),
            facing: east,
            width: S::from_i32(300),
        },
        CommandKind::FireMode {
            regiments: vec![RegimentId(3)],
            mode: FireMode::Target(RegimentId(9)),
        },
        CommandKind::UseAbility {
            regiment: RegimentId(0),
            ability: id("rome:testudo"),
            target: AbilityTarget::SelfTarget,
        },
        CommandKind::Withdraw {
            regiments: vec![RegimentId(0)],
        },
        CommandKind::Deploy {
            regiment: RegimentId(0),
            position: at(400, 150),
            facing: east,
            template: None,
        },
        CommandKind::ConfirmDeployment,
        CommandKind::Pause,
        CommandKind::SetSpeed { mult_x100: 200 },
        CommandKind::Surrender,
        CommandKind::TransferControl {
            from: PlayerId(0),
            to: PlayerId::ENGINE_AI,
        },
    ]
}

fn code_row(code: Code) -> Value {
    let title = codes::lookup(code.as_str()).map_or("", |info| info.title);
    json!({ "code": code.as_str(), "title": title })
}

fn commands(out: &mut dyn Write) -> anyhow::Result<Value> {
    let mut rows = Vec::new();
    for example in command_examples() {
        let doc = command_doc(&example);
        let shape = serde_json::to_value(&example)?;
        writeln!(out, "{}  [{}]", doc.kind, doc.phases.join(", "))?;
        writeln!(out, "    {}", doc.summary)?;
        for f in doc.fields {
            let optional = if f.required { "" } else { " (optional)" };
            writeln!(out, "    {}: {}{optional}. {}", f.name, f.ty, f.meaning)?;
        }
        if !doc.rejections.is_empty() {
            let list: Vec<&str> = doc.rejections.iter().map(|c| c.as_str()).collect();
            writeln!(out, "    rejected for: {}", list.join(", "))?;
        }
        writeln!(out, "    example: {shape}")?;
        let fields: Vec<Value> = doc
            .fields
            .iter()
            .map(|f| {
                json!({
                    "name": f.name,
                    "type": f.ty,
                    "required": f.required,
                    "description": f.meaning,
                })
            })
            .collect();
        rows.push(json!({
            "kind": doc.kind,
            "summary": doc.summary,
            "fields": fields,
            "phases": doc.phases,
            "rejections": doc.rejections.iter().map(|c| code_row(*c)).collect::<Vec<_>>(),
            "example": shape,
        }));
    }
    let common: Vec<Value> = COMMON_REJECTIONS.iter().map(|c| code_row(*c)).collect();
    writeln!(
        out,
        "every Command can also be rejected for: {}",
        COMMON_REJECTIONS
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    )?;

    // The campaign's commands (T5-028), in the written form of the play
    // protocol and of a campaign recording.
    use crate::describe_campaign::{
        ORDER_REJECTIONS, campaign_command_doc, campaign_command_examples,
    };
    writeln!(out)?;
    writeln!(
        out,
        "campaign commands (a campaign session of `il_cli play`, a campaign recording):"
    )?;
    let mut campaign = Vec::new();
    for example in campaign_command_examples() {
        let doc = campaign_command_doc(&example);
        let shape = serde_json::to_value(&example)?;
        let built = if doc.built { "" } else { ", not built yet" };
        writeln!(out, "{}  [{}{built}]", doc.kind, doc.phase)?;
        writeln!(out, "    {}", doc.summary)?;
        for f in doc.fields {
            let optional = if f.required { "" } else { " (optional)" };
            writeln!(out, "    {}: {}{optional}. {}", f.name, f.ty, f.meaning)?;
        }
        if !doc.rejections.is_empty() {
            let list: Vec<&str> = doc.rejections.iter().map(|c| c.as_str()).collect();
            writeln!(out, "    refused for: {}", list.join(", "))?;
        }
        writeln!(out, "    example: {shape}")?;
        let fields: Vec<Value> = doc
            .fields
            .iter()
            .map(|f| {
                json!({
                    "name": f.name,
                    "type": f.ty,
                    "required": f.required,
                    "description": f.meaning,
                })
            })
            .collect();
        campaign.push(json!({
            "kind": doc.kind,
            "summary": doc.summary,
            "fields": fields,
            "phases": [doc.phase],
            "rejections": doc.rejections.iter().map(|c| code_row(*c)).collect::<Vec<_>>(),
            "built": doc.built,
            "example": shape,
        }));
    }
    let orders: Vec<Value> = ORDER_REJECTIONS.iter().map(|c| code_row(*c)).collect();
    // Every command's rule is built since T5-024; the note on one that
    // is not comes back with the first command a later task adds.
    let waiting = campaign.iter().any(|row| row["built"] == false);
    let not_built = if waiting {
        format!(
            "; one whose rule is not built yet for {}",
            il_sim_campaign::codes::NOT_BUILT
        )
    } else {
        String::new()
    };
    writeln!(
        out,
        "every campaign command can also be refused for: {}{not_built}",
        ORDER_REJECTIONS
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    )?;
    Ok(json!({
        "commands": rows,
        "common_rejections": common,
        "campaign_commands": campaign,
        "campaign_common_rejections": orders,
    }))
}

// -------------------------------------------------------------- AI inputs

/// Every input, in the order of the Simulation Spec's tables (regiment
/// scope, then army scope). A test compares it with the schema's list.
pub const INPUTS: [InputId; 54] = [
    InputId::Constant,
    InputId::DistanceToNearestEnemy,
    InputId::StrengthRatio,
    InputId::EnemyShare,
    InputId::OwnMorale,
    InputId::OwnFatigue,
    InputId::Engaged,
    InputId::EngagedFrontal,
    InputId::IsFlankExposed,
    InputId::EnemyFlankOpen,
    InputId::CavalryApproaching,
    InputId::InfantryThreat,
    InputId::EnemyRangedInRange,
    InputId::EnemyInOwnRange,
    InputId::FriendlyInLineOfFire,
    InputId::Outnumbered,
    InputId::SlotError,
    InputId::Ammo,
    InputId::Charging,
    InputId::ArmyStrengthRatio,
    InputId::ArmyMoraleMean,
    InputId::ArmyFatigueMean,
    InputId::TerrainAdvantage,
    InputId::TimeRemaining,
    InputId::Aggression,
    InputId::CasualtyFraction,
    InputId::EnemyVisible,
    InputId::ProvinceValue,
    InputId::AttackOdds,
    InputId::MarchTurns,
    InputId::OwnerIsRebels,
    InputId::Threat,
    InputId::GarrisonDeficit,
    InputId::ArmyShortfall,
    InputId::CompositionNeed,
    InputId::Affordable,
    InputId::PaybackTurns,
    InputId::BuildingWorth,
    InputId::Unrest,
    InputId::InDebt,
    InputId::Attitude,
    InputId::PowerRatio,
    InputId::CampaignAggression,
    InputId::Expansionism,
    InputId::Greed,
    InputId::Loyalty,
    InputId::WarTurns,
    InputId::WarLosses,
    InputId::WarGains,
    InputId::WarsNow,
    InputId::TradeGain,
    InputId::Borders,
    InputId::TechCost,
    InputId::UpkeepShare,
];

/// `(raw value, meaning)` of an input: what it yields before a
/// consideration divides it by its `scale` (SIM-AI-010, SIM-AI-021). The
/// match is exhaustive: a new input does not compile without its entry.
pub fn input_doc(input: InputId) -> (&'static str, &'static str) {
    match input {
        InputId::Constant => ("1", "Always 1: an action scored by its `base` alone."),
        InputId::DistanceToNearestEnemy => (
            "metres",
            "The distance to the nearest visible enemy regiment; 100000 when none is visible.",
        ),
        InputId::StrengthRatio => (
            "0 to 1",
            "Own strength over own plus the nearest visible enemy's, by soldiers times unit cost; 1 with no enemy visible.",
        ),
        InputId::EnemyShare => ("0 to 1", "1 minus `strength_ratio`."),
        InputId::OwnMorale => ("0 to 1", "The regiment's morale over 100."),
        InputId::OwnFatigue => ("0 to 1", "The mean fatigue of the regiment's soldiers."),
        InputId::Engaged => ("0 or 1", "1 while the regiment is in melee."),
        InputId::EngagedFrontal => (
            "0 or 1",
            "1 while engaged with the nearest enemy inside the unit's `frontal_arc_deg`.",
        ),
        InputId::IsFlankExposed => (
            "metres",
            "The distance to the nearest other regiment of the own side; 100000 when there is none.",
        ),
        InputId::EnemyFlankOpen => (
            "0 or 1",
            "1 when the nearest enemy has this regiment outside its frontal arc.",
        ),
        InputId::CavalryApproaching => (
            "metres",
            "The distance to the nearest visible enemy cavalry whose order moves it; 100000 when there is none.",
        ),
        InputId::InfantryThreat => (
            "metres",
            "The distance to the nearest visible enemy that is not cavalry; 100000 when there is none.",
        ),
        InputId::EnemyRangedInRange => (
            "0 or 1",
            "1 when a visible enemy with a `ranged` block has this regiment's anchor within its range plus the regiment's half width.",
        ),
        InputId::EnemyInOwnRange => (
            "0 or 1",
            "1 when the unit has a `ranged` block and a visible enemy's anchor lies within its range.",
        ),
        InputId::FriendlyInLineOfFire => (
            "0 or 1",
            "1 when the unit shoots direct and an own regiment stands within `combat.friendly_block_dist` plus its half width of the line to the nearest enemy.",
        ),
        InputId::Outnumbered => (
            "0 to 1",
            "Enemy soldiers within `morale.outnumber_radius` over those plus the regiment's own.",
        ),
        InputId::SlotError => (
            "metres",
            "The distance from the regiment's anchor to its slot in the army plan; 0 without a slot.",
        ),
        InputId::Ammo => (
            "0 to 1",
            "The ammunition left over the unit's full load, for ranged and skirmisher units; 0 for any other.",
        ),
        InputId::Charging => (
            "0 or 1",
            "1 while the side's army plan is charging (SIM-AI-011).",
        ),
        InputId::ArmyStrengthRatio => (
            "0 to 1",
            "Own strength over own plus the visible enemy's, by soldiers times unit cost over standing regiments; 1 with nothing visible.",
        ),
        InputId::ArmyMoraleMean => (
            "0 to 1",
            "The mean morale of the side's standing regiments over 100.",
        ),
        InputId::ArmyFatigueMean => (
            "0 to 1",
            "The mean fatigue of the side's standing regiments.",
        ),
        InputId::TerrainAdvantage => (
            "0 to 1",
            "0.5 plus half the height of the own line over the target's, in units of `combat.height_ref`, held to 0..1: above 0.5 is higher ground.",
        ),
        InputId::TimeRemaining => (
            "0 to 1",
            "The fraction of the battle's `time_limit_ticks` still left.",
        ),
        InputId::Aggression => ("0 to 1", "The AI profile's `aggression`."),
        InputId::CasualtyFraction => (
            "0 to 1",
            "1 minus the side's living soldiers over its initial count.",
        ),
        InputId::EnemyVisible => (
            "0 or 1",
            "1 when the side sees at least one enemy regiment.",
        ),
        InputId::ProvinceValue => (
            "gold",
            "What the province in question is worth a turn: the value of its goods and 100 for each tier of its settlement, which the map tells everyone.",
        ),
        InputId::AttackOdds => (
            "0..1",
            "The chance the formula gives the army of winning the battle for the province, against the defence it sees there or, unseen, guesses from the settlement's tier.",
        ),
        InputId::MarchTurns => (
            "turns",
            "The turns the army needs to walk to the province or the army in question.",
        ),
        InputId::OwnerIsRebels => ("0/1", "1 when the rebels hold the province in question."),
        InputId::Threat => (
            "ratio",
            "For a province of the faction's own: the strength of the hostile armies it sees next to it over the strength that stands in it, garrison counted; 0 with nobody near.",
        ),
        InputId::GarrisonDeficit => (
            "regiments",
            "The regiments the province lacks of the floor the faction keeps there (`min_garrison`, or what keeps its public order from going negative).",
        ),
        InputId::ArmyShortfall => (
            "regiments",
            "The regiments the faction lacks: the floors of all its provinces and a field army of `army_strength_target` times the strongest defence it sees or guesses next to its land, less the regiments it has and those in training.",
        ),
        InputId::CompositionNeed => (
            "0..1",
            "For a unit to recruit: how far the share of its category among the faction's regiments is below the profile's `composition`; 1 when the profile names none.",
        ),
        InputId::Affordable => (
            "ratio",
            "The treasury over the price of the thing in question (a unit, a building).",
        ),
        InputId::PaybackTurns => (
            "turns",
            "For a building: its cost over the gold a turn it adds; 1000 when it adds none.",
        ),
        InputId::BuildingWorth => (
            "0..1",
            "For a building: 1 when it gives what the province lacks and gold does not measure (a higher recruit tier, research, order where order is low, a garrison on a border), else 0.3.",
        ),
        InputId::Unrest => (
            "points",
            "How far below zero the public order of the province in question will be at the turn's end; 0 when it is not.",
        ),
        InputId::InDebt => (
            "0/1",
            "1 while the faction's treasury or its turn's net income is negative.",
        ),
        InputId::Attitude => (
            "0..1",
            "The faction's attitude toward the faction in question, from 0 (-100) to 1 (+100).",
        ),
        InputId::PowerRatio => (
            "ratio",
            "The faction's strength over the strength of the faction in question, as the attitude rule's fear counts both (SIM-CAMP-031).",
        ),
        InputId::CampaignAggression => {
            ("0..1", "`diplomacy_personality.aggression` of the faction.")
        }
        InputId::Expansionism => (
            "0..1",
            "`diplomacy_personality.expansionism` of the faction.",
        ),
        InputId::Greed => ("0..1", "`diplomacy_personality.greed` of the faction."),
        InputId::Loyalty => ("0..1", "`diplomacy_personality.loyalty` of the faction."),
        InputId::WarTurns => (
            "turns",
            "The turns the war with the faction in question has lasted.",
        ),
        InputId::WarLosses => (
            "provinces",
            "The provinces the faction in question has taken from this one in their war.",
        ),
        InputId::WarGains => (
            "provinces",
            "The provinces this faction has taken from the faction in question in their war.",
        ),
        InputId::WarsNow => (
            "wars",
            "The powers the faction is at war with (the rebels are not counted).",
        ),
        InputId::TradeGain => (
            "gold",
            "The gold a turn a trade with the faction in question would bring as things stand.",
        ),
        InputId::Borders => (
            "0/1",
            "1 when a province of the faction in question lies next to one of this faction's.",
        ),
        InputId::TechCost => ("turns", "The `cost_turns` of the technology in question."),
        InputId::UpkeepShare => (
            "0..1",
            "For a regiment to disband: its unit's upkeep over the dearest upkeep among the faction's regiments.",
        ),
    }
}

/// The name of an input as content writes it (`own_morale`).
pub fn input_name(input: InputId) -> String {
    serde_json::to_value(input)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn ai_inputs(out: &mut dyn Write) -> anyhow::Result<Value> {
    let mut rows = Vec::new();
    for input in INPUTS {
        let name = input_name(input);
        let scope = match input.scope() {
            None => "any",
            Some(InputScope::Regiment) => "regiment",
            Some(InputScope::Army) => "army",
            Some(InputScope::Campaign) => "campaign",
        };
        let (raw, meaning) = input_doc(input);
        writeln!(out, "{name:<26} {scope:<9} {raw:<8} {meaning}")?;
        rows.push(json!({
            "input": name,
            "scope": scope,
            "raw": raw,
            "description": meaning,
        }));
    }
    Ok(json!({ "inputs": rows }))
}

// -------------------------------------------------------------- interface

/// What every game inherits (T5-055, `il_data::engine`): each string of
/// the engine's interface with its English text, and each action with its
/// default keys. A game's `locale/<lang>.json5` names an `il.*` key, and
/// its `content/input/bindings.json5` an action, only to change it.
fn interface(out: &mut dyn Write) -> anyhow::Result<Value> {
    let strings = il_data::engine::strings();
    let bindings = il_data::engine::bindings();
    writeln!(out, "strings ({}):", strings.len())?;
    for (key, text) in &strings {
        writeln!(out, "  {key:<44} {text}")?;
    }
    writeln!(out, "bindings ({}):", bindings.bindings.len())?;
    for b in &bindings.bindings {
        writeln!(out, "  {:<28} {}", b.action, b.keys.join(", "))?;
    }
    Ok(json!({
        "strings": strings
            .iter()
            .map(|(key, text)| json!({ "key": key, "text": text }))
            .collect::<Vec<_>>(),
        "bindings": bindings
            .bindings
            .iter()
            .map(|b| json!({ "action": b.action, "keys": b.keys }))
            .collect::<Vec<_>>(),
    }))
}

// ------------------------------------------------------------ diagnostics

fn diagnostics(out: &mut dyn Write) -> anyhow::Result<Value> {
    let all = codes::all();
    for info in &all {
        writeln!(out, "{}: {}", info.code, info.title)?;
        writeln!(out, "    {}", info.explain)?;
        writeln!(out, "    Fix: {}", info.hint)?;
    }
    Ok(crate::explain::data(&all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_ids_are_read_out_of_a_description() {
        assert_eq!(
            rule_ids("Morale at or below which a regiment is Shaken (SIM-MOR-003)."),
            ["SIM-MOR-003"]
        );
        assert_eq!(
            rule_ids("SIM-CMBT-010 and SIM-PROJ-4, again SIM-CMBT-010; not SIM- or SIM-x-1."),
            ["SIM-CMBT-010", "SIM-PROJ-4"]
        );
        assert!(rule_ids("No rule here.").is_empty());
    }

    /// The `required` mark of every field is what the simulation's own
    /// reader does: a Command without the field reads exactly when the
    /// field is optional. And a field the table does not name is not in the
    /// Command.
    #[test]
    fn the_fields_are_the_ones_a_command_is_read_with() {
        for example in command_examples() {
            let doc = command_doc(&example);
            let shape = serde_json::to_value(&example).unwrap();
            let Some(object) = shape.as_object() else {
                assert_eq!(shape, doc.kind, "a Command without fields is its name");
                assert!(doc.fields.is_empty(), "{}", doc.kind);
                continue;
            };
            let (name, body) = object.iter().next().unwrap();
            assert_eq!(name, doc.kind);
            let body = body.as_object().unwrap();
            let named: Vec<&str> = doc.fields.iter().map(|f| f.name).collect();
            let written: Vec<&str> = body.keys().map(String::as_str).collect();
            let mut sorted = named.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, written, "{}", doc.kind);
            for field in doc.fields {
                let mut without = body.clone();
                without.remove(field.name);
                let reads = serde_json::from_value::<CommandKind>(json!({ name: without })).is_ok();
                assert_eq!(reads, !field.required, "{}.{}", doc.kind, field.name);
            }
        }
    }

    #[test]
    fn every_rejection_has_an_explain_entry() {
        for example in command_examples() {
            for code in command_doc(&example)
                .rejections
                .iter()
                .chain(&COMMON_REJECTIONS)
            {
                assert!(codes::lookup(code.as_str()).is_some(), "{code}");
            }
        }
    }

    #[test]
    fn every_input_is_listed_once_with_its_scope() {
        let mut names: Vec<String> = INPUTS.iter().map(|i| input_name(*i)).collect();
        assert!(names.iter().all(|n| !n.is_empty()));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), INPUTS.len());
    }
}
