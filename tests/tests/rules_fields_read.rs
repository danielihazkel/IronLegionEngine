//! T2-010's deferred check, made permanent in T2-113 (plan I16): every
//! property of every `rules-*.schema.json` must be read by a simulation
//! system, or carry a recorded reason for not being read yet.
//!
//! "Read" is a whole-word match of the property's leaf name in the source
//! of `il_sim_battle` or `il_ai`. The three files of the campaign (T5-010)
//! have their own list, `AWAITED`, and their own readers. The allow-list names the fields read
//! elsewhere or by a later phase; a field that is neither read nor listed
//! fails the test and is either wired up or removed from the rules file,
//! its schema and Simulation Spec §15.1.

use std::path::{Path, PathBuf};

/// Fields not read by a sim system, with the reason (kept while the reason
/// holds; the Simulation Spec §15.1 table names the same phases).
const ALLOWED_UNREAD: &[(&str, &str)] = &[
    (
        "corpse_ticks",
        "render-only: il_app keeps corpses for this long (SIM-CORE-008)",
    ),
    (
        "fled_return_fraction",
        "Phase 5: the campaign returns this fraction of the fled (SIM-FLOW-018)",
    ),
    (
        "state_mults.steady",
        "read through StateMultsTable::for_state in il_data (SIM-MOR-004)",
    ),
    (
        "state_mults.unsettled",
        "read through StateMultsTable::for_state in il_data (SIM-MOR-004)",
    ),
    (
        "state_mults.shaken",
        "read through StateMultsTable::for_state in il_data (SIM-MOR-004)",
    ),
    (
        "state_mults.broken",
        "read through StateMultsTable::for_state in il_data (SIM-MOR-004)",
    ),
    (
        "state_mults.routing",
        "read through StateMultsTable::for_state in il_data (SIM-MOR-004)",
    ),
];

/// The tunables of the three rules files a game needs only when it uses
/// them (T5-010; `campaign.json5`, `diplomacy.json5`, `weather.json5`),
/// with the task that reads each. They were specified and loaded before
/// the campaign was built: a task that reads a field takes it off this
/// list, and the list is empty but for the tints when Phase 5 closes.
///
/// "Read" is stricter here than for the battle's files, since their leaf
/// names are common words: a campaign or diplomacy field is read when the
/// source of `il_sim_campaign` names it, and a weather field when the
/// battle names the struct that holds the three of a kind
/// (`WeatherKindRules`).
const AWAITED: &[(&str, &str)] = &[
    (
        "victory_province_share",
        "T5-020: the world's start and its end (SIM-CAMP-005)",
    ),
    (
        "default_treasury",
        "T5-020: the world's start and its end (SIM-CAMP-005)",
    ),
    (
        "base_movement",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "no_road_mult",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "river_crossing_mult",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "mountain_pass_mult",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "max_regiments_per_army",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "reinforce_delay_ticks",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "garrison_per_tier",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "battle_time_limit",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "weather_by_season",
        "T5-021: movement, interception and the battle's setup (SIM-CAMP-011..015, 044)",
    ),
    (
        "tax_rate",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "tax_default_level",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "trade_rate",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "upkeep_growth",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "free_upkeep",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "debt_morale",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "order_base",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "tax_unrest",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "garrison_wanted",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "garrison_unrest",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "capture_unrest",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "capture_unrest_turns",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "rebel_turns",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "rebel_size_per_pop",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "rebel_max_regiments",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "base_growth",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "tax_growth",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "population_cap",
        "T5-022: the economy, public order and population (SIM-CAMP-020..024)",
    ),
    (
        "turns_per_year",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "winter_attrition",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "research_base",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "recruit_tier_base",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "recruit_slots_base",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "general_max_rank",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "wins_per_rank",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "exp_per_level",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    (
        "replenish_rate",
        "T5-023: seasons, research, recruitment, experience and replenishment (SIM-CAMP-003, 040..043)",
    ),
    ("initial_att.war", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("initial_att.peace", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("initial_att.trade", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    (
        "initial_att.alliance",
        "T5-024: diplomacy (SIM-CAMP-030, 031)",
    ),
    ("w.border", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.common_enemy", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.trade", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.alliance", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.war_weariness", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.grudge", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.fear", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.personality", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("w.drift", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("grudge_turns", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("fear_ratio", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("broken_treaty", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    ("offer_scale", "T5-024: diplomacy (SIM-CAMP-030, 031)"),
    (
        "accept_threshold.peace",
        "T5-024: diplomacy (SIM-CAMP-030, 031)",
    ),
    (
        "accept_threshold.trade",
        "T5-024: diplomacy (SIM-CAMP-030, 031)",
    ),
    (
        "accept_threshold.alliance",
        "T5-024: diplomacy (SIM-CAMP-030, 031)",
    ),
    (
        "ransom_per_rank",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.k",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.general_bonus",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.defender_bonus",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.hills_bonus",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.river_bonus",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.winner_loss",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.loser_loss",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.loser_loss_max",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.fled_share",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.general_death_chance",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "autoresolve.max_ticks",
        "T5-025: the battle's result and auto-resolve (SIM-CAMP-044, 045)",
    ),
    (
        "clear.los_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "clear.accuracy_penalty",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "clear.fatigue_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "rain.los_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "rain.accuracy_penalty",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "rain.fatigue_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "fog.los_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "fog.accuracy_penalty",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "fog.fatigue_mult",
        "T5-030: weather in a battle (SIM-WTH-001..003)",
    ),
    (
        "clear.tint",
        "render-only: the screen tint of a weather, laid over the field by il_app from T5-030 (SIM-WTH-003)",
    ),
    (
        "rain.tint",
        "render-only: the screen tint of a weather, laid over the field by il_app from T5-030 (SIM-WTH-003)",
    ),
    (
        "fog.tint",
        "render-only: the screen tint of a weather, laid over the field by il_app from T5-030 (SIM-WTH-003)",
    ),
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("tests/ lives directly under the workspace root")
        .to_path_buf()
}

/// Every `.rs` file under `dir`, concatenated.
fn sources(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).expect("source dir exists") {
        let path = entry.expect("readable entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(&path).expect("source readable"));
            out.push('\n');
        }
    }
}

/// Whole-word occurrence of `word` in `text`.
fn mentions(text: &str, word: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
    })
}

#[test]
fn every_rule_field_is_read_by_a_system_or_listed() {
    let root = workspace_root();
    let mut src = String::new();
    sources(&root.join("crates/il_sim_battle/src"), &mut src);
    sources(&root.join("crates/il_ai/src"), &mut src);
    let weather_read = mentions(&src, "WeatherKindRules");
    let mut campaign_src = String::new();
    sources(&root.join("crates/il_sim_campaign/src"), &mut campaign_src);

    // The one walker over the rules schemas, which `il_cli describe rules`
    // lists by too (T4-011): `(schema file, dotted property path)`.
    let fields = il_data::schema::rule_fields();
    let mut files: Vec<&str> = fields.iter().map(|(k, _)| k.schema_file()).collect();
    files.dedup();
    assert_eq!(files.len(), 11, "eleven rules schemas: {files:?}");
    let props: Vec<(String, String)> = fields
        .iter()
        .filter(|(kind, _)| !kind.rules_file_is_optional())
        .map(|(kind, path)| (kind.schema_file().to_owned(), path.clone()))
        .collect();
    // The three files of T5-010, held to their own list.
    let later: Vec<(il_data::KindTag, String)> = fields
        .iter()
        .filter(|(kind, _)| kind.rules_file_is_optional())
        .cloned()
        .collect();
    assert!(later.len() > 60, "{} campaign rule fields", later.len());
    let mut faults = Vec::new();
    for (kind, path) in &later {
        let leaf = path.rsplit('.').next().unwrap();
        let read = match kind {
            il_data::KindTag::RulesWeather => weather_read && leaf != "tint",
            _ => mentions(&campaign_src, leaf),
        };
        let listed = AWAITED.iter().any(|(p, _)| p == path);
        match (read, listed) {
            (false, false) => faults.push(format!(
                "{}: {path} is read by nothing and awaited by no task",
                kind.schema_file()
            )),
            (true, true) => faults.push(format!(
                "{}: {path} is read now: take it off AWAITED",
                kind.schema_file()
            )),
            _ => {}
        }
    }
    for (path, _) in AWAITED {
        if !later.iter().any(|(_, p)| p == path) {
            faults.push(format!("AWAITED names {path}, which no schema has"));
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(props.len() > 100, "{} rule fields found", props.len());

    let mut unread = Vec::new();
    let mut listed_but_read = Vec::new();
    for (file, path) in &props {
        let leaf = path.rsplit('.').next().unwrap();
        let read = mentions(&src, leaf);
        let listed = ALLOWED_UNREAD.iter().any(|(p, _)| p == path);
        match (read, listed) {
            (false, false) => unread.push(format!("{file}: {path}")),
            (true, true) if !path.starts_with("state_mults.") => {
                listed_but_read.push(format!("{file}: {path}"));
            }
            _ => {}
        }
    }
    assert!(
        unread.is_empty(),
        "rule fields no simulation system reads (wire them up, or list them with a reason):\n  {}",
        unread.join("\n  ")
    );
    assert!(
        listed_but_read.is_empty(),
        "fields on the allow-list that a system now reads (drop them from the list):\n  {}",
        listed_but_read.join("\n  ")
    );
    for (path, _) in ALLOWED_UNREAD {
        assert!(
            props.iter().any(|(_, p)| p == path),
            "allow-listed field {path} no longer exists in any schema"
        );
    }
}
