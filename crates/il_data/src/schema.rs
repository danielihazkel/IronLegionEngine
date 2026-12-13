//! Embedded JSON Schemas (draft 2020-12) and error wording (T1-021,
//! REQ-MOD-007). `docs/schemas/*.json` is the source of truth; the files are
//! compiled into the binary with `include_str!` so a shipped engine and its
//! documentation can never disagree.

use std::sync::LazyLock;

use jsonschema::error::ValidationErrorKind;
use jsonschema::{Draft, ValidationError, Validator};

use crate::codes::{self, Code};
use crate::text::nearest;

/// The content kinds that have a schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KindTag {
    Manifest,
    Unit,
    Formation,
    GroupFormation,
    Faction,
    Zone,
    Map,
    SpriteSet,
    /// T2-100.
    SoundSet,
    Ability,
    AiActionSet,
    AiProfile,
    RulesMovement,
    RulesFormation,
    RulesCombat,
    RulesMorale,
    RulesFatigue,
    RulesGeneral,
    RulesVisibility,
    RulesBattleFlow,
    InputBindings,
    // T5-010, appended: a kind's number is its place in `ALL`.
    Technology,
    Building,
    CampaignMap,
    MusicSet,
    RulesCampaign,
    RulesDiplomacy,
    RulesWeather,
}

impl KindTag {
    pub const ALL: [KindTag; 28] = [
        KindTag::Manifest,
        KindTag::Unit,
        KindTag::Formation,
        KindTag::GroupFormation,
        KindTag::Faction,
        KindTag::Zone,
        KindTag::Map,
        KindTag::SpriteSet,
        KindTag::SoundSet,
        KindTag::Ability,
        KindTag::AiActionSet,
        KindTag::AiProfile,
        KindTag::RulesMovement,
        KindTag::RulesFormation,
        KindTag::RulesCombat,
        KindTag::RulesMorale,
        KindTag::RulesFatigue,
        KindTag::RulesGeneral,
        KindTag::RulesVisibility,
        KindTag::RulesBattleFlow,
        KindTag::InputBindings,
        KindTag::Technology,
        KindTag::Building,
        KindTag::CampaignMap,
        KindTag::MusicSet,
        KindTag::RulesCampaign,
        KindTag::RulesDiplomacy,
        KindTag::RulesWeather,
    ];

    /// Human name used in messages.
    pub fn label(self) -> &'static str {
        match self {
            KindTag::Manifest => "mod manifest",
            KindTag::Unit => "unit type",
            KindTag::Formation => "formation template",
            KindTag::GroupFormation => "group formation",
            KindTag::Faction => "faction",
            KindTag::Zone => "zone type",
            KindTag::Map => "map",
            KindTag::SpriteSet => "sprite set",
            KindTag::SoundSet => "sound set",
            KindTag::Ability => "ability",
            KindTag::AiActionSet => "AI action set",
            KindTag::AiProfile => "AI profile",
            KindTag::RulesMovement => "movement rules",
            KindTag::RulesFormation => "formation rules",
            KindTag::RulesCombat => "combat rules",
            KindTag::RulesMorale => "morale rules",
            KindTag::RulesFatigue => "fatigue rules",
            KindTag::RulesGeneral => "general rules",
            KindTag::RulesVisibility => "visibility rules",
            KindTag::RulesBattleFlow => "battle-flow rules",
            KindTag::InputBindings => "input bindings",
            KindTag::Technology => "technology",
            KindTag::Building => "building",
            KindTag::CampaignMap => "campaign map",
            KindTag::MusicSet => "music set",
            KindTag::RulesCampaign => "campaign rules",
            KindTag::RulesDiplomacy => "diplomacy rules",
            KindTag::RulesWeather => "weather rules",
        }
    }

    /// The kind's schema: its file name under `docs/schemas/` and its text.
    fn embedded(self) -> (&'static str, &'static str) {
        macro_rules! embedded {
            ($file:literal) => {
                (
                    $file,
                    include_str!(concat!("../../../docs/schemas/", $file)),
                )
            };
        }
        match self {
            KindTag::Manifest => embedded!("mod-manifest.schema.json"),
            KindTag::Unit => embedded!("unit-type.schema.json"),
            KindTag::Formation => embedded!("formation-template.schema.json"),
            KindTag::GroupFormation => embedded!("group-formation.schema.json"),
            KindTag::Faction => embedded!("faction.schema.json"),
            KindTag::Zone => embedded!("zone-type.schema.json"),
            KindTag::Map => embedded!("map-def.schema.json"),
            KindTag::SpriteSet => embedded!("sprite-set.schema.json"),
            KindTag::SoundSet => embedded!("sound-set.schema.json"),
            KindTag::Ability => embedded!("ability.schema.json"),
            KindTag::AiActionSet => embedded!("ai-action-set.schema.json"),
            KindTag::AiProfile => embedded!("ai-profile.schema.json"),
            KindTag::RulesMovement => embedded!("rules-movement.schema.json"),
            KindTag::RulesFormation => embedded!("rules-formation.schema.json"),
            KindTag::RulesCombat => embedded!("rules-combat.schema.json"),
            KindTag::RulesMorale => embedded!("rules-morale.schema.json"),
            KindTag::RulesFatigue => embedded!("rules-fatigue.schema.json"),
            KindTag::RulesGeneral => embedded!("rules-general.schema.json"),
            KindTag::RulesVisibility => embedded!("rules-visibility.schema.json"),
            KindTag::RulesBattleFlow => embedded!("rules-battle_flow.schema.json"),
            KindTag::InputBindings => embedded!("input-bindings.schema.json"),
            KindTag::Technology => embedded!("technology.schema.json"),
            KindTag::Building => embedded!("building.schema.json"),
            KindTag::CampaignMap => embedded!("campaign-map.schema.json"),
            KindTag::MusicSet => embedded!("music-set.schema.json"),
            KindTag::RulesCampaign => embedded!("rules-campaign.schema.json"),
            KindTag::RulesDiplomacy => embedded!("rules-diplomacy.schema.json"),
            KindTag::RulesWeather => embedded!("rules-weather.schema.json"),
        }
    }

    /// The name of the kind's schema file under `docs/schemas/` (T4-011).
    pub fn schema_file(self) -> &'static str {
        self.embedded().0
    }

    /// The kind's schema as its file is written, compiled into the binary.
    pub fn schema_text(self) -> &'static str {
        self.embedded().1
    }

    /// The folder under a mod's `content/` that holds the items of a
    /// registry kind (`ContentKind::DIR` of its type); `None` for a kind
    /// that is one file (the manifest, a rules file, the input bindings).
    pub fn content_dir(self) -> Option<&'static str> {
        match self {
            KindTag::Unit => Some("units"),
            KindTag::Formation => Some("formations"),
            KindTag::GroupFormation => Some("group_formations"),
            KindTag::Faction => Some("factions"),
            KindTag::Zone => Some("zones"),
            KindTag::Map => Some("maps"),
            KindTag::SpriteSet => Some("sprites"),
            KindTag::SoundSet => Some("sounds"),
            KindTag::Ability => Some("abilities"),
            KindTag::AiActionSet => Some("ai/actions"),
            KindTag::AiProfile => Some("ai/profiles"),
            KindTag::Technology => Some("technologies"),
            KindTag::Building => Some("buildings"),
            KindTag::CampaignMap => Some("campaign"),
            KindTag::MusicSet => Some("music"),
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
            | KindTag::InputBindings => None,
        }
    }

    /// The name of a rules kind's file under `content/rules/`, without its
    /// extension; `None` for any other kind.
    pub fn rules_file(self) -> Option<&'static str> {
        match self {
            KindTag::RulesMovement => Some("movement"),
            KindTag::RulesFormation => Some("formation"),
            KindTag::RulesCombat => Some("combat"),
            KindTag::RulesMorale => Some("morale"),
            KindTag::RulesFatigue => Some("fatigue"),
            KindTag::RulesGeneral => Some("general"),
            KindTag::RulesVisibility => Some("visibility"),
            KindTag::RulesBattleFlow => Some("battle_flow"),
            KindTag::RulesCampaign => Some("campaign"),
            KindTag::RulesDiplomacy => Some("diplomacy"),
            KindTag::RulesWeather => Some("weather"),
            KindTag::Manifest
            | KindTag::Unit
            | KindTag::Formation
            | KindTag::GroupFormation
            | KindTag::Faction
            | KindTag::Zone
            | KindTag::Map
            | KindTag::SpriteSet
            | KindTag::SoundSet
            | KindTag::Ability
            | KindTag::AiActionSet
            | KindTag::AiProfile
            | KindTag::Technology
            | KindTag::Building
            | KindTag::CampaignMap
            | KindTag::MusicSet
            | KindTag::InputBindings => None,
        }
    }

    /// Whether a rules file is required only of a game that uses it
    /// (Modding SDK §4.9, T5-010): the campaign's two files and the
    /// weather's. The other eight are required of every game.
    pub fn rules_file_is_optional(self) -> bool {
        matches!(
            self,
            KindTag::RulesCampaign | KindTag::RulesDiplomacy | KindTag::RulesWeather
        )
    }
}

pub struct CompiledSchema {
    pub raw: serde_json::Value,
    pub validator: Validator,
}

fn build(raw: &serde_json::Value) -> Result<Validator, ValidationError<'static>> {
    jsonschema::options()
        .with_draft(Draft::Draft202012)
        .build(raw)
}

static SCHEMAS: LazyLock<Vec<CompiledSchema>> = LazyLock::new(|| {
    KindTag::ALL
        .iter()
        .map(|kind| {
            let raw: serde_json::Value =
                serde_json::from_str(kind.schema_text()).unwrap_or_else(|e| {
                    panic!("embedded schema for {} is not JSON: {e}", kind.label())
                });
            let validator = build(&raw)
                .unwrap_or_else(|e| panic!("embedded schema for {} is invalid: {e}", kind.label()));
            CompiledSchema { raw, validator }
        })
        .collect()
});

/// The compiled schema of a kind.
pub fn schema(kind: KindTag) -> &'static CompiledSchema {
    &SCHEMAS[kind as usize]
}

/// Every tunable of the rules files as `(kind, dotted path)`: the leaf
/// properties of the eleven rules schemas, in the order of [`KindTag::ALL`]
/// and of each schema's keys. A property that has `properties` of its own
/// is a group (`w.casualty_rate` is a field of `w`); anything else is a
/// leaf, a `$ref` to a table included (`state_mults.steady`). This is the
/// one walker: `tests/tests/rules_fields_read.rs` checks that a system
/// reads each field, and `il_cli describe rules` lists them (T4-011).
pub fn rule_fields() -> Vec<(KindTag, String)> {
    fn walk(
        node: &serde_json::Value,
        prefix: &str,
        kind: KindTag,
        out: &mut Vec<(KindTag, String)>,
    ) {
        let Some(props) = node.get("properties").and_then(|p| p.as_object()) else {
            return;
        };
        for (key, value) in props {
            if key.starts_with('$') {
                continue;
            }
            let path = format!("{prefix}{key}");
            if value.get("properties").is_some() {
                walk(value, &format!("{path}."), kind, out);
            } else {
                out.push((kind, path));
            }
        }
    }
    let mut out = Vec::new();
    for kind in KindTag::ALL {
        if kind.rules_file().is_some() {
            walk(&schema(kind).raw, "", kind, &mut out);
        }
    }
    out
}

/// Resolves a local `$ref` (`#/$defs/x`) inside `root`.
fn deref<'a>(root: &'a serde_json::Value, node: &'a serde_json::Value) -> &'a serde_json::Value {
    if let Some(r) = node.get("$ref").and_then(|r| r.as_str())
        && let Some(path) = r.strip_prefix("#/")
    {
        let mut cur = root;
        for seg in path.split('/') {
            match cur.get(seg) {
                Some(next) => cur = next,
                None => return node,
            }
        }
        return cur;
    }
    node
}

/// The schema node describing the instance at `path` (JSON pointer segments),
/// following `properties`, `items`, local `$ref`s and the array branch of a
/// `oneOf [array, listOp]` list field.
pub fn node_at<'a>(kind: KindTag, path: &[&str]) -> Option<&'a serde_json::Value> {
    let root = &schema(kind).raw;
    let mut cur = deref(root, root);
    for seg in path {
        let next = if seg.parse::<usize>().is_ok() && cur.get("items").is_some() {
            cur.get("items")?
        } else if let Some(p) = cur.get("properties").and_then(|p| p.get(seg)) {
            p
        } else {
            let one_of = cur.get("oneOf").and_then(|v| v.as_array())?;
            let arr = one_of
                .iter()
                .map(|b| deref(root, b))
                .find(|b| b.get("type").and_then(|t| t.as_str()) == Some("array"))?;
            arr.get("items")?
        };
        cur = deref(root, next);
    }
    Some(cur)
}

/// Property names accepted by the object at `path`.
pub fn property_names(kind: KindTag, path: &[&str]) -> Vec<&'static str> {
    node_at(kind, path)
        .and_then(|n| n.get("properties"))
        .and_then(|p| p.as_object())
        .map(|m| m.keys().map(String::as_str).collect())
        .unwrap_or_default()
}

fn fmt_number(v: &serde_json::Value) -> String {
    match v.as_f64() {
        Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
        Some(f) => format!("{f}"),
        None => v.to_string(),
    }
}

/// What a schema node accepts, for the `(expected ...)` suffix.
pub fn expected_of(node: Option<&serde_json::Value>) -> Option<String> {
    let node = node?;
    if let Some(e) = node.get("enum").and_then(|e| e.as_array()) {
        let opts: Vec<String> = e.iter().map(ToString::to_string).collect();
        return Some(format!("one of [{}]", opts.join(", ")));
    }
    if let Some(c) = node.get("const") {
        return Some(format!("exactly {c}"));
    }
    let ty = node.get("type").and_then(|t| t.as_str());
    let min = node
        .get("minimum")
        .map(|v| (fmt_number(v), true))
        .or_else(|| node.get("exclusiveMinimum").map(|v| (fmt_number(v), false)));
    let max = node
        .get("maximum")
        .map(|v| (fmt_number(v), true))
        .or_else(|| node.get("exclusiveMaximum").map(|v| (fmt_number(v), false)));
    match (min, max) {
        (Some((lo, lo_inc)), Some((hi, hi_inc))) => {
            return Some(format!(
                "{}{}..{}{}",
                if lo_inc { "" } else { ">" },
                lo,
                if hi_inc { "=" } else { "" },
                hi
            ));
        }
        (Some((lo, inc)), None) => return Some(format!("{} {lo}", if inc { ">=" } else { ">" })),
        (None, Some((hi, inc))) => return Some(format!("{} {hi}", if inc { "<=" } else { "<" })),
        (None, None) => {}
    }
    if let Some(p) = node.get("pattern").and_then(|p| p.as_str()) {
        return Some(format!("a string matching {p}"));
    }
    if let Some(d) = node.get("description").and_then(|d| d.as_str())
        && ty.is_none()
    {
        return Some(d.to_string());
    }
    ty.map(|t| match t {
        "integer" => "an integer".to_string(),
        "number" => "a number".to_string(),
        "string" => "a string".to_string(),
        "boolean" => "a boolean".to_string(),
        "array" => "an array".to_string(),
        "object" => "an object".to_string(),
        other => other.to_string(),
    })
}

/// A described validation error: where it points inside the instance (an
/// unknown key, or a list element), the message and the expected text.
pub struct Described {
    /// For `additionalProperties`: the offending key name.
    pub key: Option<String>,
    /// For an invalid element inside a list: its index.
    pub index: Option<usize>,
    /// The diagnostic code of this kind of schema failure (T4-010).
    pub code: Code,
    pub message: String,
    pub expected: Option<String>,
    /// A fix hint more specific than the code's (the nearest field name).
    pub hint: Option<String>,
}

impl Described {
    fn new(code: Code, message: String, expected: Option<String>) -> Self {
        Self {
            key: None,
            index: None,
            code,
            message,
            expected,
            hint: None,
        }
    }
}

/// Turns one validation error into user-facing wording. `path` is the
/// instance path as JSON pointer segments.
pub fn describe(kind: KindTag, path: &[&str], err: &ValidationError<'_>) -> Vec<Described> {
    let node = node_at(kind, path);
    describe_node(kind, path, node, err)
}

/// A list field may be `oneOf [array, listOp]`; the validator then reports
/// the whole list. Re-check each element against the array branch's item
/// schema so the diagnostic lands on the bad element.
fn describe_list_items(
    kind: KindTag,
    path: &[&str],
    items: &[serde_json::Value],
) -> Option<Vec<Described>> {
    let mut item_path: Vec<&str> = path.to_vec();
    item_path.push("0");
    let item_schema = node_at(kind, &item_path)?;
    let validator = build(item_schema).ok()?;
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(e) = validator.iter_errors(item).next() {
            for mut d in describe_node(kind, &item_path, Some(item_schema), &e) {
                d.index = Some(i);
                out.push(d);
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

fn describe_node(
    kind: KindTag,
    path: &[&str],
    node: Option<&serde_json::Value>,
    err: &ValidationError<'_>,
) -> Vec<Described> {
    let instance = err.instance();
    match err.kind() {
        ValidationErrorKind::Minimum { .. }
        | ValidationErrorKind::Maximum { .. }
        | ValidationErrorKind::ExclusiveMinimum { .. }
        | ValidationErrorKind::ExclusiveMaximum { .. } => vec![Described::new(
            codes::OUT_OF_RANGE,
            format!("value {} out of range", fmt_number(instance)),
            expected_of(node),
        )],
        ValidationErrorKind::Required { property } => {
            let name = property.as_str().unwrap_or("?");
            let mut sub: Vec<&str> = path.to_vec();
            sub.push(name);
            vec![Described::new(
                codes::MISSING_FIELD,
                format!("missing required field {name:?}"),
                expected_of(node_at(kind, &sub)),
            )]
        }
        ValidationErrorKind::AdditionalProperties { unexpected } => unexpected
            .iter()
            .map(|name| {
                let names = property_names(kind, path);
                let near = nearest(name, names.iter().copied());
                let hint = near.map_or(String::new(), |n| format!("; did you mean {n:?}?"));
                Described {
                    key: Some(name.to_string()),
                    index: None,
                    code: codes::UNKNOWN_FIELD,
                    message: format!("unknown field {name:?}{hint}"),
                    expected: None,
                    hint: near.map(|n| format!("nearest: {n}")),
                }
            })
            .collect(),
        ValidationErrorKind::Enum { options } => {
            let opts = options
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            vec![Described::new(
                codes::NOT_ALLOWED,
                format!("value {instance} is not allowed"),
                Some(format!("one of [{opts}]")),
            )]
        }
        ValidationErrorKind::Constant { expected_value } => vec![Described::new(
            codes::NOT_ALLOWED,
            format!("value {instance} is not allowed"),
            Some(format!("exactly {expected_value}")),
        )],
        ValidationErrorKind::Type { .. } => vec![Described::new(
            codes::WRONG_TYPE,
            format!("wrong type: found {}", json_type_name(instance)),
            expected_of(node),
        )],
        ValidationErrorKind::Pattern { pattern } => vec![Described::new(
            codes::BAD_FORMAT,
            format!("value {instance} does not match the required pattern"),
            Some(format!("a string matching {pattern}")),
        )],
        ValidationErrorKind::MinLength { limit } => vec![Described::new(
            codes::BAD_FORMAT,
            "string too short".to_string(),
            Some(format!("at least {limit} characters")),
        )],
        ValidationErrorKind::MaxLength { limit } => vec![Described::new(
            codes::BAD_FORMAT,
            "string too long".to_string(),
            Some(format!("at most {limit} characters")),
        )],
        ValidationErrorKind::MinItems { limit } => vec![Described::new(
            codes::WRONG_COUNT,
            "too few items".to_string(),
            Some(format!("at least {limit}")),
        )],
        ValidationErrorKind::MaxItems { limit } => vec![Described::new(
            codes::WRONG_COUNT,
            "too many items".to_string(),
            Some(format!("at most {limit}")),
        )],
        ValidationErrorKind::OneOfNotValid { .. } | ValidationErrorKind::AnyOf { .. } => {
            if let Some(items) = instance.as_array()
                && let Some(described) = describe_list_items(kind, path, items)
            {
                return described;
            }
            vec![Described::new(
                codes::INVALID_VALUE,
                format!("value is not valid for this field: {err}"),
                expected_of(node),
            )]
        }
        _ => vec![Described::new(codes::INVALID_VALUE, err.to_string(), None)],
    }
}

fn json_type_name(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "a boolean",
        serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => "an integer",
        serde_json::Value::Number(_) => "a number",
        serde_json::Value::String(_) => "a string",
        serde_json::Value::Array(_) => "an array",
        serde_json::Value::Object(_) => "an object",
    }
}

/// Validates `value` against any draft 2020-12 schema given as source text
/// and returns one `instance path: message` line per error, in schema
/// order (T3-002). The scenario schema (`docs/schemas/scenario.schema.json`)
/// is not a content kind, so the integration test validates the scenario
/// files through this instead of a `KindTag`; a schema that does not compile
/// is a single error line.
pub fn validate_free(schema_source: &str, value: &serde_json::Value) -> Vec<String> {
    let raw: serde_json::Value = match serde_json::from_str(schema_source) {
        Ok(v) => v,
        Err(e) => return vec![format!("schema is not JSON: {e}")],
    };
    let validator = match build(&raw) {
        Ok(v) => v,
        Err(e) => return vec![format!("schema is invalid: {e}")],
    };
    validator
        .iter_errors(value)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    /// T4-011: the folder a kind's table gives is the folder its type is
    /// loaded from, the fifteen registry kinds and the eleven rules files
    /// (T5-010) are told apart, and a schema's file name is the file its text came
    /// from.
    #[test]
    fn the_kind_tables_are_the_loaders() {
        use crate::registry::ContentKind;
        fn dir<T: ContentKind>() -> (KindTag, &'static str) {
            (T::TAG, T::DIR)
        }
        let loaded = [
            dir::<crate::UnitType>(),
            dir::<crate::FormationTemplate>(),
            dir::<crate::GroupFormationTemplate>(),
            dir::<crate::Faction>(),
            dir::<crate::ZoneType>(),
            dir::<crate::MapDef>(),
            dir::<crate::SpriteSet>(),
            dir::<crate::SoundSet>(),
            dir::<crate::Ability>(),
            dir::<crate::AiActionSet>(),
            dir::<crate::AiProfile>(),
            dir::<crate::Technology>(),
            dir::<crate::Building>(),
            dir::<crate::CampaignMap>(),
            dir::<crate::MusicSet>(),
        ];
        for (kind, folder) in loaded {
            assert_eq!(kind.content_dir(), Some(folder), "{}", kind.label());
        }
        let registries = KindTag::ALL.iter().filter(|k| k.content_dir().is_some());
        assert_eq!(registries.count(), loaded.len());
        let rules: Vec<&str> = KindTag::ALL.iter().filter_map(|k| k.rules_file()).collect();
        assert_eq!(rules.len(), 11);
        let optional: Vec<&str> = KindTag::ALL
            .iter()
            .filter(|k| k.rules_file_is_optional())
            .filter_map(|k| k.rules_file())
            .collect();
        assert_eq!(optional, ["campaign", "diplomacy", "weather"]);
        for (i, kind) in KindTag::ALL.iter().enumerate() {
            assert_eq!(*kind as usize, i, "{} is out of its place", kind.label());
        }
        let schemas = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/schemas");
        for kind in KindTag::ALL {
            assert!(
                kind.content_dir().is_none() || kind.rules_file().is_none(),
                "{}",
                kind.label()
            );
            let on_disk = std::fs::read_to_string(schemas.join(kind.schema_file())).unwrap();
            assert_eq!(on_disk, kind.schema_text(), "{}", kind.schema_file());
            if let Some(file) = kind.rules_file() {
                assert_eq!(kind.schema_file(), format!("rules-{file}.schema.json"));
            }
        }
        let fields = rule_fields();
        assert!(fields.len() > 100, "{} rule fields", fields.len());
        assert!(fields.contains(&(KindTag::RulesMorale, "w.casualty_rate".to_string())));
        assert!(fields.contains(&(KindTag::RulesMorale, "state_mults.steady".to_string())));
        assert!(fields.iter().all(|(k, _)| k.rules_file().is_some()));
    }

    #[test]
    fn every_embedded_schema_compiles() {
        for kind in KindTag::ALL {
            assert!(
                schema(kind).raw.get("properties").is_some(),
                "{}",
                kind.label()
            );
        }
    }

    #[test]
    fn node_lookup_follows_refs_items_and_one_of() {
        let acc = node_at(KindTag::Unit, &["ranged", "accuracy"]).unwrap();
        assert_eq!(expected_of(Some(acc)).as_deref(), Some("0..=1"));
        let ability = node_at(KindTag::Unit, &["abilities", "1"]).unwrap();
        assert!(
            ability.get("pattern").is_some(),
            "contentId def via oneOf/array/items/$ref"
        );
        let tier_xp = node_at(KindTag::Unit, &["experience_tiers", "0", "xp"]).unwrap();
        assert_eq!(expected_of(Some(tier_xp)).as_deref(), Some(">= 0"));
        assert!(property_names(KindTag::Unit, &[]).contains(&"armour"));
        assert!(property_names(KindTag::Unit, &["ranged"]).contains(&"accuracy"));
        assert_eq!(
            expected_of(node_at(KindTag::Unit, &["category"])).unwrap(),
            "one of [\"infantry\", \"cavalry\", \"ranged\", \"skirmisher\", \"general\", \"siege\"]"
        );
    }
}
