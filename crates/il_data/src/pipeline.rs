//! The load pipeline over a resolved `ModSet` (TDD §3.3 steps 3–6): parse
//! every content file of every mod in load order, merge per kind (T1-022),
//! validate the merged objects (T1-021), register every valid id (pass 1),
//! deserialise and resolve references (pass 2), compute the hashes.
//! Diagnostics are collected across all mods before failing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::ability::Ability;
use crate::ai::{AiActionSet, AiProfile};
use crate::campaign_map::CampaignMap;
use crate::codes;
use crate::content_id::ContentId;
use crate::diagnostic::{Diagnostic, Diagnostics};
use crate::faction::Faction;
use crate::formation::{FormationTemplate, GroupFormationTemplate};
use crate::json5::{PathSeg, Span, SpannedValue};
use crate::load_order::ModSet;
use crate::loader::{json5_files, parse_content_file};
use crate::locale::load_locales;
use crate::map_def::MapDef;
use crate::merge::{ApplyCtx, KindAccumulator, MergedItem, merge_singleton};
use crate::music_set::MusicSet;
use crate::registries::{ModInfo, Registries};
use crate::registry::{ContentKind, Lookup, Registry, ResolveError};
use crate::rules::{
    BattleFlowRules, CombatRules, FatigueRules, FormationRules, GeneralRules, InputBindings,
    MoraleRules, MovementRules, Rules, VisibilityRules,
};
use crate::schema::KindTag;
use crate::sound_set::SoundSet;
use crate::source::Sources;
use crate::sprite_set::SpriteSet;
use crate::technology::{Building, Technology};
use crate::text::nearest;
use crate::unit_type::UnitType;
use crate::validate::{validate_merged, validate_value};
use crate::zone::ZoneType;

/// Parses and merges every file of `T::DIR` across the mod set.
pub fn merge_kind<T: ContentKind>(
    set: &ModSet,
    sources: &mut Sources,
    diags: &mut Diagnostics,
) -> KindAccumulator {
    let mut acc = KindAccumulator::new(T::TAG);
    for (mod_index, m) in set.mods.iter().enumerate() {
        let dir = m.content_dir().join(T::DIR);
        if !dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        if let Err(e) = json5_files(&dir, &mut files) {
            diags.push(Diagnostic::new(
                codes::UNREADABLE,
                &dir,
                format!("cannot list: {e}"),
            ));
            continue;
        }
        let mut objects = Vec::new();
        for abs in &files {
            let rel = abs.strip_prefix(&m.root).unwrap_or(abs);
            let file_id = sources.add(mod_index, &m.manifest.id, rel, abs);
            let display = sources.display(file_id);
            match parse_content_file(abs, &display, file_id) {
                Ok(values) => objects.extend(values),
                Err(d) => diags.push(*d),
            }
        }
        let namespaces: Vec<String> = m.namespaces().map(str::to_string).collect();
        let ctx = ApplyCtx {
            mod_index,
            mod_id: &m.manifest.id,
            namespaces: &namespaces,
            sources,
        };
        acc.apply_mod(objects, &ctx, diags);
    }
    acc
}

/// A merged singleton file (`content/<dir>/<stem>.json5`), or `None` when no
/// enabled mod ships it.
pub struct Singleton {
    pub value: Option<SpannedValue>,
}

/// Merges `content/<dir>/<stem>.json5` across the mod set.
pub fn merge_singleton_file(
    set: &ModSet,
    dir: &str,
    stem: &str,
    sources: &mut Sources,
    diags: &mut Diagnostics,
) -> Singleton {
    let mut value: Option<SpannedValue> = None;
    for (mod_index, m) in set.mods.iter().enumerate() {
        let rel = Path::new(&m.manifest.content_root)
            .join(dir)
            .join(format!("{stem}.json5"));
        let abs = m.root.join(&rel);
        if !abs.is_file() {
            continue;
        }
        let file_id = sources.add(mod_index, &m.manifest.id, &rel, &abs);
        let display = sources.display(file_id);
        let objects = match parse_content_file(&abs, &display, file_id) {
            Ok(v) => v,
            Err(d) => {
                diags.push(*d);
                continue;
            }
        };
        let namespaces: Vec<String> = m.namespaces().map(str::to_string).collect();
        let ctx = ApplyCtx {
            mod_index,
            mod_id: &m.manifest.id,
            namespaces: &namespaces,
            sources,
        };
        for obj in objects {
            merge_singleton(&mut value, obj, &ctx, diags);
        }
    }
    Singleton { value }
}

/// The ids of `acc` whose merged object passes the schema.
fn valid_ids(
    acc: &KindAccumulator,
    sources: &Sources,
    diags: &mut Diagnostics,
) -> BTreeSet<ContentId> {
    acc.items
        .iter()
        .filter(|(_, item)| validate_merged(acc.kind, item, sources, diags))
        .map(|(id, _)| id.clone())
        .collect()
}

/// `formations[1]`, `zones[0].type` → path segments.
fn parse_field_path(field: &str) -> Vec<PathSeg<'_>> {
    let mut out = Vec::new();
    for part in field.split('.') {
        let (name, rest) = part.split_once('[').unwrap_or((part, ""));
        if !name.is_empty() {
            out.push(PathSeg::Key(name));
        }
        for idx in rest.split('[') {
            if let Some(n) = idx.strip_suffix(']')
                && let Ok(i) = n.parse::<usize>()
            {
                out.push(PathSeg::Index(i));
            }
        }
    }
    out
}

type Tombstones = BTreeMap<KindTag, BTreeMap<ContentId, Span>>;

fn resolve_diagnostic(
    item: &MergedItem,
    err: &ResolveError,
    lookup: &Lookup,
    tombstones: &Tombstones,
    sources: &Sources,
) -> Diagnostic {
    let segs = parse_field_path(&err.field);
    let span = item
        .value
        .at_path(&segs)
        .map_or(item.defined_at, |v| v.span);
    let message = match &err.message {
        Some(m) => m.clone(),
        None => {
            let deleted = tombstones
                .get(&err.kind)
                .and_then(|t| t.get(&err.id))
                .map(|s| {
                    let f = sources.get(s.file);
                    format!(
                        "; deleted by {:?} ({}:{}:{})",
                        f.mod_id, f.rel, s.line, s.col
                    )
                })
                .unwrap_or_default();
            format!(
                "unknown reference in {} {:?}{deleted}",
                err.field,
                err.id.as_str()
            )
        }
    };
    let mut hint = None;
    let expected = match &err.expected {
        Some(e) => e.clone(),
        None => {
            let mut expected = format!("an existing {} ContentId", err.kind.label());
            if let Some(n) = nearest(err.id.as_str(), lookup.ids(err.kind).map(ContentId::as_str)) {
                expected.push_str(&format!("; nearest: {n:?}"));
                hint = Some(format!("nearest: {n}"));
            }
            expected
        }
    };
    let mut diag = Diagnostic::new(
        err.code.unwrap_or(codes::UNKNOWN_REFERENCE),
        sources.display(span.file),
        message,
    )
    .at(span.line, span.col)
    .field(err.field.clone())
    .expected(expected);
    diag.hint = hint;
    diag
}

/// The insertion order of a kind: every slot of the previous registry first
/// (hot reload keeps indices), then the new valid ids in ContentId order.
fn layout<T: ContentKind>(
    prev: Option<&Registry<T>>,
    valid: &BTreeSet<ContentId>,
) -> Vec<ContentId> {
    let mut order: Vec<ContentId> = Vec::new();
    if let Some(prev) = prev {
        order.extend(prev.all_ids().cloned());
    }
    for id in valid {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    order
}

/// Deserialises and resolves the valid items of `acc` in `order` (pass 2):
/// ContentId order on a cold load, the previous layout on a hot reload.
/// Ids of `order` that no longer exist keep the previous item in a slot
/// marked removed.
#[allow(clippy::too_many_arguments)]
fn build_registry<T: ContentKind>(
    acc: &KindAccumulator,
    valid: &BTreeSet<ContentId>,
    order: &[ContentId],
    prev: Option<&Registry<T>>,
    lookup: &Lookup,
    tombstones: &Tombstones,
    sources: &Sources,
    diags: &mut Diagnostics,
) -> Registry<T> {
    let mut registry = Registry::new();
    for id in order {
        let Some(item) = acc.items.get(id).filter(|_| valid.contains(id)) else {
            if let Some(prev) = prev
                && let Some(h) = prev.lookup_any(id)
            {
                registry.insert_removed(prev.get(h).clone());
            }
            continue;
        };
        let mut typed: T = match serde_json::from_value(item.value.to_json()) {
            Ok(t) => t,
            Err(e) => {
                let span = item.defined_at;
                diags.push(
                    Diagnostic::new(
                        codes::LOADER_MISMATCH,
                        sources.display(span.file),
                        format!(
                            "internal: the schema accepted {} {id} but the loader cannot read it: {e}",
                            T::TAG.label()
                        ),
                    )
                    .at(span.line, span.col),
                );
                continue;
            }
        };
        let mut errors = Vec::new();
        typed.resolve(lookup, &mut errors);
        if !errors.is_empty() {
            // References to items that failed their own validation are not
            // reported again; the item is still dropped.
            for err in errors.iter().filter(|e| !lookup.is_invalid(e.kind, &e.id)) {
                diags.push(resolve_diagnostic(item, err, lookup, tombstones, sources));
            }
            continue;
        }
        registry
            .insert(typed)
            .expect("ids are unique in a BTreeMap");
    }
    registry
}

fn build_singleton<T: serde::de::DeserializeOwned>(
    single: &Singleton,
    kind: KindTag,
    what: &str,
    sources: &Sources,
    diags: &mut Diagnostics,
    set: &ModSet,
) -> Option<T> {
    let Some(value) = &single.value else {
        let game = set.mods.first().map_or("game", |m| m.manifest.id.as_str());
        diags.push(Diagnostic::new(
            codes::MISSING_FILE,
            format!("{game}/{what}"),
            "missing: no enabled mod ships this file and every field is required".to_string(),
        ));
        return None;
    };
    let file = sources.display(value.span.file);
    if !validate_value(kind, value, &file, diags) {
        return None;
    }
    match serde_json::from_value::<T>(value.to_json()) {
        Ok(t) => Some(t),
        Err(e) => {
            diags.push(
                Diagnostic::new(
                    codes::LOADER_MISMATCH,
                    file,
                    format!(
                        "internal: the schema accepted {what} but the loader cannot read it: {e}"
                    ),
                )
                .at(value.span.line, value.span.col),
            );
            None
        }
    }
}

/// [`build_singleton`] for a file a game needs only when it uses it
/// (T5-010): absent is `None` and no diagnostic; present is checked like
/// any other.
fn build_optional_singleton<T: serde::de::DeserializeOwned>(
    single: &Singleton,
    kind: KindTag,
    what: &str,
    sources: &Sources,
    diags: &mut Diagnostics,
) -> Option<T> {
    let value = single.value.as_ref()?;
    let file = sources.display(value.span.file);
    if !validate_value(kind, value, &file, diags) {
        return None;
    }
    match serde_json::from_value::<T>(value.to_json()) {
        Ok(t) => Some(t),
        Err(e) => {
            diags.push(
                Diagnostic::new(
                    codes::LOADER_MISMATCH,
                    file,
                    format!(
                        "internal: the schema accepted {what} but the loader cannot read it: {e}"
                    ),
                )
                .at(value.span.line, value.span.col),
            );
            None
        }
    }
}

/// What a campaign map needs of the other registries (Modding SDK §4.15,
/// T5-010), checked once every kind is built and only when no error was
/// found before (the handles are then true): the campaign's rules files,
/// a battle map for every terrain tag, generals that are generals, units
/// their faction fields, and starting buildings their settlement may hold.
fn check_campaigns(
    regs: &Registries,
    acc: &KindAccumulator,
    buildings_acc: &KindAccumulator,
    set: &ModSet,
    sources: &Sources,
    diags: &mut Diagnostics,
) {
    // A chain has one building a level.
    let mut levels: BTreeMap<(&str, u8), &ContentId> = BTreeMap::new();
    for (_, b) in regs.buildings.iter() {
        if let Some(first) = levels.insert((b.chain.as_str(), b.level), &b.id)
            && let Some(item) = buildings_acc.items.get(&b.id)
        {
            let span = item
                .value
                .at_path(&[PathSeg::Key("level")])
                .map_or(item.defined_at, |v| v.span);
            diags.push(
                Diagnostic::new(
                    codes::INCONSISTENT,
                    sources.display(span.file),
                    format!(
                        "{} and {first} are both level {} of the chain {:?}",
                        b.id, b.level, b.chain
                    ),
                )
                .at(span.line, span.col)
                .field("level")
                .expected("one building for each level of a chain"),
            );
        }
    }
    let fought = fought_tags(regs);
    let game = set.mods.first().map_or("game", |m| m.manifest.id.as_str());
    let mut rules_reported = false;
    for (_, map) in regs.campaign_maps.iter() {
        let Some(item) = acc.items.get(&map.id) else {
            continue; // kept from a previous layout (hot reload)
        };
        for (code, field, message, expected) in
            campaign_map_faults(regs, map, &fought, game, !rules_reported)
        {
            rules_reported |= code == codes::CAMPAIGN_MISSING_RULES;
            let span = item
                .value
                .at_path(&parse_field_path(&field))
                .map_or(item.defined_at, |v| v.span);
            diags.push(
                Diagnostic::new(code, sources.display(span.file), message)
                    .at(span.line, span.col)
                    .field(field)
                    .expected(expected.to_string()),
            );
        }
    }
}

/// The terrain tags a field battle can be fought on (SIM-CAMP-013): those
/// of the battle maps that are no siege map and have a reinforcement edge
/// for both sides.
fn fought_tags(regs: &Registries) -> BTreeSet<&str> {
    let mut fought: BTreeSet<&str> = BTreeSet::new();
    for (_, m) in regs.maps.iter() {
        let siege = m
            .campaign_terrain_tags
            .iter()
            .any(|t| t.starts_with("settlement_tier_"));
        let both = [0u8, 1]
            .iter()
            .all(|side| m.reinforcement_edges.iter().any(|e| e.side == *side));
        if !siege && both {
            fought.extend(m.campaign_terrain_tags.iter().map(String::as_str));
        }
    }
    fought
}

/// A fault of a campaign map: its code, the field, the message and what
/// was expected there.
type CampaignFault = (codes::Code, String, String, &'static str);

/// What one resolved campaign map lacks in the other registries: the
/// rules files (when `rules` asks for them), a battle map for a terrain
/// tag, a general that is one, units of the faction, buildings the
/// settlement may hold.
fn campaign_map_faults(
    regs: &Registries,
    map: &CampaignMap,
    fought: &BTreeSet<&str>,
    game: &str,
    rules: bool,
) -> Vec<CampaignFault> {
    let mut faults: Vec<CampaignFault> = Vec::new();
    if rules {
        for (present, name) in [
            (regs.rules.campaign.is_some(), "campaign"),
            (regs.rules.diplomacy.is_some(), "diplomacy"),
            (regs.rules.weather.is_some(), "weather"),
        ] {
            if !present {
                faults.push((
                    codes::CAMPAIGN_MISSING_RULES,
                    "id".to_string(),
                    format!(
                        "the campaign map {} needs {game}/content/rules/{name}.json5, which no enabled mod ships",
                        map.id
                    ),
                    "content/rules/campaign.json5, diplomacy.json5 and weather.json5",
                ));
            }
        }
    }
    // The engine may play any faction the start names (T5-026).
    for (i, f) in map.start.factions.iter().enumerate() {
        let Some(handle) = f.handle else { continue };
        let faction = regs.factions.get(handle);
        let played = faction
            .ai_profile_handle
            .map(|p| regs.ai_profiles.get(p))
            .is_some_and(|p| p.campaign.is_some() && p.campaign_set.is_some());
        if !played {
            faults.push((
                codes::CAMPAIGN_NO_AI,
                format!("start.factions[{i}].faction"),
                format!(
                    "{} begins the campaign {} but its AI profile {} lacks a `campaign` block or a campaign action set, so the engine could not play it",
                    f.faction, map.id, faction.ai_profile
                ),
                "an AI profile with a `campaign` block and an action set of scope `campaign` in `action_sets`",
            ));
        }
    }
    for (i, p) in map.provinces.iter().enumerate() {
        if !fought.contains(p.terrain.as_str()) {
            let have: Vec<&str> = fought.iter().copied().collect();
            faults.push((
                codes::CAMPAIGN_NO_BATTLE_MAP,
                format!("provinces[{i}].terrain"),
                format!(
                    "no battle map can stand for the terrain {:?} of {:?}; the tags that have a map: {}",
                    p.terrain,
                    p.id,
                    if have.is_empty() {
                        "none".to_string()
                    } else {
                        have.join(", ")
                    }
                ),
                "a tag carried by a battle map that has reinforcement edges for both sides",
            ));
        }
        let mut chains = BTreeSet::new();
        for (j, h) in p.settlement.buildings.iter().enumerate() {
            let b = regs.buildings.get(*h);
            let field = format!("provinces[{i}].settlement.buildings[{j}]");
            if b.level > p.settlement.tier {
                faults.push((
                    codes::CAMPAIGN_BAD_START,
                    field.clone(),
                    format!(
                        "{} is level {} and the settlement of {:?} is tier {}",
                        b.id, b.level, p.id, p.settlement.tier
                    ),
                    "a building whose level is at most the settlement's tier",
                ));
            }
            if !chains.insert(b.chain.as_str()) {
                faults.push((
                    codes::CAMPAIGN_BAD_START,
                    field,
                    format!(
                        "the settlement of {:?} starts with two buildings of the chain {:?}",
                        p.id, b.chain
                    ),
                    "one building of a chain",
                ));
            }
        }
    }
    for (i, f) in map.start.factions.iter().enumerate() {
        let Some(faction) = f.handle.map(|h| regs.factions.get(h)) else {
            continue;
        };
        for (j, army) in f.armies.iter().enumerate() {
            let army_at = format!("start.factions[{i}].armies[{j}]");
            if let Some(h) = army.general_unit {
                let unit = regs.units.get(h);
                if unit.category != crate::UnitCategory::General {
                    faults.push((
                        codes::CAMPAIGN_BAD_START,
                        format!("{army_at}.general"),
                        format!("{} leads an army and is not of category general", unit.id),
                        "a unit type of category general",
                    ));
                } else if !faction.units.contains(&h) {
                    faults.push((
                        codes::CAMPAIGN_BAD_START,
                        format!("{army_at}.general"),
                        format!("{} is not one of the units of {}", unit.id, faction.id),
                        "one of the faction's units",
                    ));
                }
            }
            for (k, r) in army.regiments.iter().enumerate() {
                if let Some(h) = r.unit
                    && !faction.units.contains(&h)
                {
                    faults.push((
                        codes::CAMPAIGN_BAD_START,
                        format!("{army_at}.regiments[{k}].unit_type"),
                        format!(
                            "{} is not one of the units of {}",
                            regs.units.get(h).id,
                            faction.id
                        ),
                        "one of the faction's units",
                    ));
                }
            }
        }
    }
    faults
}

/// One campaign map document, checked as the loader checks a file of the
/// game (T5-013): its schema, its own graph, geometry and start block
/// (`CampaignMap::resolve`), and what it needs of the loaded content. The
/// resolved map comes back with the faults, which have no place in a file:
/// the caller knows where the document came from (`il_cli campaign map`
/// builds it from a script). `Err` is a document that is no campaign map
/// at all.
pub fn check_campaign_map(
    regs: &Registries,
    value: &serde_json::Value,
) -> Result<(CampaignMap, Vec<Diagnostic>), String> {
    let problems = crate::schema::validate_free(
        &crate::schema::schema(KindTag::CampaignMap).raw.to_string(),
        value,
    );
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let mut map: CampaignMap = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
    let mut lookup = Lookup::new();
    lookup.register(
        KindTag::Faction,
        regs.factions.iter().map(|(h, f)| (&f.id, h.index())),
    );
    lookup.register(
        KindTag::Unit,
        regs.units.iter().map(|(h, u)| (&u.id, h.index())),
    );
    lookup.register(
        KindTag::Building,
        regs.buildings.iter().map(|(h, b)| (&b.id, h.index())),
    );
    let mut errors = Vec::new();
    map.resolve(&lookup, &mut errors);
    let mut diags = Vec::new();
    for err in &errors {
        let (message, expected) = match (&err.message, &err.expected) {
            (Some(m), e) => (m.clone(), e.clone()),
            (None, e) => {
                let near = nearest(err.id.as_str(), lookup.ids(err.kind).map(ContentId::as_str));
                let mut expected = e
                    .clone()
                    .unwrap_or_else(|| format!("an existing {} ContentId", err.kind.label()));
                if let Some(n) = near {
                    expected.push_str(&format!("; nearest: {n:?}"));
                }
                (
                    format!("unknown reference in {} {:?}", err.field, err.id.as_str()),
                    Some(expected),
                )
            }
        };
        let mut d = Diagnostic::new(
            err.code.unwrap_or(codes::UNKNOWN_REFERENCE),
            PathBuf::new(),
            message,
        )
        .field(err.field.clone());
        d.expected = expected;
        diags.push(d);
    }
    let game = regs.mods.first().map_or("game", |m| m.id.as_str());
    for (code, field, message, expected) in
        campaign_map_faults(regs, &map, &fought_tags(regs), game, true)
    {
        diags.push(
            Diagnostic::new(code, PathBuf::new(), message)
                .field(field)
                .expected(expected.to_string()),
        );
    }
    Ok((map, diags))
}

/// The merged objects of one kind as plain JSON, for tools and golden tests.
pub fn merged_json<T: ContentKind>(
    set: &ModSet,
) -> Result<BTreeMap<ContentId, serde_json::Value>, Diagnostics> {
    let mut sources = Sources::new();
    let mut diags = Diagnostics::new();
    let acc = merge_kind::<T>(set, &mut sources, &mut diags);
    let out = acc
        .items
        .iter()
        .map(|(id, item): (&ContentId, &MergedItem)| (id.clone(), item.value.to_json()))
        .collect();
    diags.into_result(out)
}

/// The merged object of one singleton file (`content/<dir>/<stem>.json5`)
/// as plain JSON, or `None` when no enabled mod ships it; for tools
/// (`il_cli describe rules`, T4-011).
pub fn merged_singleton_json(
    set: &ModSet,
    dir: &str,
    stem: &str,
) -> Result<Option<serde_json::Value>, Diagnostics> {
    let mut sources = Sources::new();
    let mut diags = Diagnostics::new();
    let single = merge_singleton_file(set, dir, stem, &mut sources, &mut diags);
    diags.into_result(single.value.map(|v| v.to_json()))
}

/// The outcome of a load: registries when there were no errors, plus every
/// diagnostic (warnings included) either way.
pub struct LoadReport {
    pub registries: Option<Registries>,
    pub diagnostics: Diagnostics,
}

/// Loads every registry from a resolved mod set.
pub fn load(set: &ModSet) -> Result<Registries, Diagnostics> {
    let report = load_report(set);
    match report.registries {
        Some(regs) => Ok(regs),
        None => Err(report.diagnostics),
    }
}

/// [`load`] keeping the warnings of a successful load (for `il_cli validate`).
pub fn load_report(set: &ModSet) -> LoadReport {
    load_report_with_prev(set, None)
}

/// Resolves the load order of the mods under `roots` (first root = game).
pub fn discover_set(roots: &[PathBuf]) -> Result<ModSet, Diagnostics> {
    let found = crate::discover::discover(roots)?;
    ModSet::all(&found).map_err(|errors| {
        Diagnostics(
            errors
                .iter()
                .map(|e| {
                    Diagnostic::new(
                        e.code(),
                        roots
                            .first()
                            .map_or(Path::new("."), |p| p.as_path())
                            .join("mod.json5"),
                        e.to_string(),
                    )
                })
                .collect(),
        )
    })
}

/// [`load_report`] laying the registries out like `prev` (hot reload):
/// every previous slot keeps its index, deleted ids stay as removed slots,
/// new ids are appended.
pub fn load_report_with_prev(set: &ModSet, prev: Option<&Registries>) -> LoadReport {
    let mut sources = Sources::new();
    let mut diags = Diagnostics::new();

    // Parse and merge.
    let units = merge_kind::<UnitType>(set, &mut sources, &mut diags);
    let formations = merge_kind::<FormationTemplate>(set, &mut sources, &mut diags);
    let group_formations = merge_kind::<GroupFormationTemplate>(set, &mut sources, &mut diags);
    let factions = merge_kind::<Faction>(set, &mut sources, &mut diags);
    let zones = merge_kind::<ZoneType>(set, &mut sources, &mut diags);
    let maps = merge_kind::<MapDef>(set, &mut sources, &mut diags);
    let sprite_sets = merge_kind::<SpriteSet>(set, &mut sources, &mut diags);
    let sound_sets = merge_kind::<SoundSet>(set, &mut sources, &mut diags);
    let abilities = merge_kind::<Ability>(set, &mut sources, &mut diags);
    let ai_action_sets = merge_kind::<AiActionSet>(set, &mut sources, &mut diags);
    let ai_profiles = merge_kind::<AiProfile>(set, &mut sources, &mut diags);
    let technologies = merge_kind::<Technology>(set, &mut sources, &mut diags);
    let buildings = merge_kind::<Building>(set, &mut sources, &mut diags);
    let campaign_maps = merge_kind::<CampaignMap>(set, &mut sources, &mut diags);
    let music_sets = merge_kind::<MusicSet>(set, &mut sources, &mut diags);
    let movement = merge_singleton_file(set, "rules", "movement", &mut sources, &mut diags);
    let formation_rules = merge_singleton_file(set, "rules", "formation", &mut sources, &mut diags);
    let combat_rules = merge_singleton_file(set, "rules", "combat", &mut sources, &mut diags);
    let morale_rules = merge_singleton_file(set, "rules", "morale", &mut sources, &mut diags);
    let fatigue_rules = merge_singleton_file(set, "rules", "fatigue", &mut sources, &mut diags);
    let general_rules = merge_singleton_file(set, "rules", "general", &mut sources, &mut diags);
    let visibility_rules =
        merge_singleton_file(set, "rules", "visibility", &mut sources, &mut diags);
    let battle_flow_rules =
        merge_singleton_file(set, "rules", "battle_flow", &mut sources, &mut diags);
    let campaign_rules = merge_singleton_file(set, "rules", "campaign", &mut sources, &mut diags);
    let diplomacy_rules = merge_singleton_file(set, "rules", "diplomacy", &mut sources, &mut diags);
    let weather_rules = merge_singleton_file(set, "rules", "weather", &mut sources, &mut diags);
    let input = merge_singleton_file(set, "input", "bindings", &mut sources, &mut diags);
    let locale = load_locales(set, &mut sources, &mut diags);

    // Pass 1: validate, fix the layout, register every valid id.
    let mut lookup = Lookup::new();
    let mut tombstones: Tombstones = BTreeMap::new();
    macro_rules! pass1 {
        ($acc:expr, $field:ident) => {{
            let valid = valid_ids(&$acc, &sources, &mut diags);
            let order = layout(prev.map(|p| &p.$field), &valid);
            lookup.register(
                $acc.kind,
                order
                    .iter()
                    .enumerate()
                    .filter(|(_, id)| valid.contains(*id))
                    .map(|(i, id)| (id, i as u32)),
            );
            lookup.register_invalid(
                $acc.kind,
                $acc.items.keys().filter(|id| !valid.contains(*id)),
            );
            tombstones.insert(
                $acc.kind,
                $acc.tombstones
                    .iter()
                    .map(|(id, t)| (id.clone(), t.span))
                    .collect(),
            );
            (valid, order)
        }};
    }
    let (units_ok, units_order) = pass1!(units, units);
    let (formations_ok, formations_order) = pass1!(formations, formations);
    let (group_ok, group_order) = pass1!(group_formations, group_formations);
    let (factions_ok, factions_order) = pass1!(factions, factions);
    let (zones_ok, zones_order) = pass1!(zones, zones);
    let (maps_ok, maps_order) = pass1!(maps, maps);
    let (sprites_ok, sprites_order) = pass1!(sprite_sets, sprite_sets);
    let (sounds_ok, sounds_order) = pass1!(sound_sets, sound_sets);
    let (abilities_ok, abilities_order) = pass1!(abilities, abilities);
    let (sets_ok, sets_order) = pass1!(ai_action_sets, ai_action_sets);
    let (profiles_ok, profiles_order) = pass1!(ai_profiles, ai_profiles);
    let (techs_ok, techs_order) = pass1!(technologies, technologies);
    let (buildings_ok, buildings_order) = pass1!(buildings, buildings);
    let (campaigns_ok, campaigns_order) = pass1!(campaign_maps, campaign_maps);
    let (music_ok, music_order) = pass1!(music_sets, music_sets);

    // Pass 2: deserialise and resolve.
    let movement: Option<MovementRules> = build_singleton(
        &movement,
        KindTag::RulesMovement,
        "content/rules/movement.json5",
        &sources,
        &mut diags,
        set,
    );
    let formation: Option<FormationRules> = build_singleton(
        &formation_rules,
        KindTag::RulesFormation,
        "content/rules/formation.json5",
        &sources,
        &mut diags,
        set,
    );
    let combat: Option<CombatRules> = build_singleton(
        &combat_rules,
        KindTag::RulesCombat,
        "content/rules/combat.json5",
        &sources,
        &mut diags,
        set,
    );
    let morale: Option<MoraleRules> = build_singleton(
        &morale_rules,
        KindTag::RulesMorale,
        "content/rules/morale.json5",
        &sources,
        &mut diags,
        set,
    );
    let fatigue: Option<FatigueRules> = build_singleton(
        &fatigue_rules,
        KindTag::RulesFatigue,
        "content/rules/fatigue.json5",
        &sources,
        &mut diags,
        set,
    );
    let general: Option<GeneralRules> = build_singleton(
        &general_rules,
        KindTag::RulesGeneral,
        "content/rules/general.json5",
        &sources,
        &mut diags,
        set,
    );
    let visibility: Option<VisibilityRules> = build_singleton(
        &visibility_rules,
        KindTag::RulesVisibility,
        "content/rules/visibility.json5",
        &sources,
        &mut diags,
        set,
    );
    let battle_flow: Option<BattleFlowRules> = build_singleton(
        &battle_flow_rules,
        KindTag::RulesBattleFlow,
        "content/rules/battle_flow.json5",
        &sources,
        &mut diags,
        set,
    );
    let rules = match (
        movement,
        formation,
        combat,
        morale,
        fatigue,
        general,
        visibility,
        battle_flow,
    ) {
        (
            Some(movement),
            Some(formation),
            Some(combat),
            Some(morale),
            Some(fatigue),
            Some(general),
            Some(visibility),
            Some(battle_flow),
        ) => Rules {
            movement,
            formation,
            combat,
            morale,
            fatigue,
            general,
            visibility,
            battle_flow,
            campaign: None,
            diplomacy: None,
            weather: None,
        },
        _ => Rules::zeroed(),
    };
    // The three files a game needs only when it uses them (T5-010): one
    // that is there is checked in full, one that is not is `None`.
    let mut rules = rules;
    rules.campaign = build_optional_singleton(
        &campaign_rules,
        KindTag::RulesCampaign,
        "content/rules/campaign.json5",
        &sources,
        &mut diags,
    );
    rules.diplomacy = build_optional_singleton(
        &diplomacy_rules,
        KindTag::RulesDiplomacy,
        "content/rules/diplomacy.json5",
        &sources,
        &mut diags,
    );
    rules.weather = build_optional_singleton(
        &weather_rules,
        KindTag::RulesWeather,
        "content/rules/weather.json5",
        &sources,
        &mut diags,
    );
    if let (Some(c), Some(value)) = (&rules.campaign, &campaign_rules.value)
        && c.weather_by_season.len() != usize::from(c.turns_per_year)
    {
        let span = value
            .at_path(&[PathSeg::Key("weather_by_season")])
            .map_or(value.span, |v| v.span);
        diags.push(
            Diagnostic::new(
                codes::INCONSISTENT,
                sources.display(span.file),
                format!(
                    "weather_by_season has {} entries and turns_per_year is {}",
                    c.weather_by_season.len(),
                    c.turns_per_year
                ),
            )
            .at(span.line, span.col)
            .field("weather_by_season")
            .expected("one entry a season, winter last"),
        );
    }
    // The engine's default bindings, then the game's own entries (T5-055):
    // the file is a game's only if it changes a key, and its entry for an
    // action, coming later, replaces the engine's.
    let own_bindings = build_optional_singleton::<InputBindings>(
        &input,
        KindTag::InputBindings,
        "content/input/bindings.json5",
        &sources,
        &mut diags,
    );
    let mut input = crate::engine::bindings();
    input
        .bindings
        .extend(own_bindings.into_iter().flat_map(|own| own.bindings));

    macro_rules! pass2 {
        ($acc:expr, $ok:expr, $order:expr, $field:ident) => {
            build_registry(
                &$acc,
                &$ok,
                &$order,
                prev.map(|p| &p.$field),
                &lookup,
                &tombstones,
                &sources,
                &mut diags,
            )
        };
    }
    // Action sets first: profiles check the scope of the sets they name.
    let ai_action_sets = pass2!(ai_action_sets, sets_ok, sets_order, ai_action_sets);
    lookup.register_action_set_scopes(ai_action_sets.iter().map(|(_, s)| (s.id.clone(), s.scope)));
    let mut regs = Registries {
        units: pass2!(units, units_ok, units_order, units),
        formations: pass2!(formations, formations_ok, formations_order, formations),
        group_formations: pass2!(group_formations, group_ok, group_order, group_formations),
        factions: pass2!(factions, factions_ok, factions_order, factions),
        zones: pass2!(zones, zones_ok, zones_order, zones),
        maps: pass2!(maps, maps_ok, maps_order, maps),
        sprite_sets: pass2!(sprite_sets, sprites_ok, sprites_order, sprite_sets),
        sound_sets: pass2!(sound_sets, sounds_ok, sounds_order, sound_sets),
        abilities: pass2!(abilities, abilities_ok, abilities_order, abilities),
        ai_action_sets,
        ai_profiles: pass2!(ai_profiles, profiles_ok, profiles_order, ai_profiles),
        technologies: pass2!(technologies, techs_ok, techs_order, technologies),
        buildings: pass2!(buildings, buildings_ok, buildings_order, buildings),
        campaign_maps: pass2!(campaign_maps, campaigns_ok, campaigns_order, campaign_maps),
        music_sets: pass2!(music_sets, music_ok, music_order, music_sets),
        rules,
        input,
        locale,
        mods: set
            .mods
            .iter()
            .map(|m| ModInfo {
                id: m.manifest.id.clone(),
                version: m.manifest.version.to_string(),
                dependencies: m
                    .manifest
                    .dependencies
                    .iter()
                    .map(|d| d.id.clone())
                    .collect(),
            })
            .collect(),
        mod_list_hash: set.mod_list_hash(),
        content_registry_hash: 0,
    };
    load_heightmaps(&mut regs.maps, &maps, set, &sources, &mut diags);
    // Only when everything else resolved: a registry that lost an item to
    // an error is shorter than the lookup its handles were made from, so a
    // handle read here would name the wrong item (T5-011).
    if !diags.has_errors() {
        check_campaigns(&regs, &campaign_maps, &buildings, set, &sources, &mut diags);
    }
    regs.content_registry_hash = regs.compute_content_hash();
    LoadReport {
        registries: if diags.has_errors() { None } else { Some(regs) },
        diagnostics: diags,
    }
}

/// Reads every map's `.hgt` sidecar (16-bit little-endian raw samples,
/// `cols × rows` per `MapDef::heightmap_dims`) from the assets root of the
/// mod that last wrote `heightmap.path`; a missing or mis-sized file is a
/// diagnostic at that field (T1-030).
fn load_heightmaps(
    maps: &mut Registry<MapDef>,
    acc: &KindAccumulator,
    set: &ModSet,
    sources: &Sources,
    diags: &mut Diagnostics,
) {
    for (_, map) in maps.iter_mut() {
        let Some(item) = acc.items.get(&map.id) else {
            continue; // kept from a previous layout (hot reload)
        };
        let span = item
            .value
            .at_path(&[PathSeg::Key("heightmap"), PathSeg::Key("path")])
            .map_or(item.defined_at, |v| v.span);
        let file = sources.get(span.file);
        let abs = set.mods[file.mod_index]
            .assets_dir()
            .join(&map.heightmap.path);
        let (cols, rows) = map.heightmap_dims();
        let expected = (cols as usize) * (rows as usize);
        let diag = |message: String| {
            Diagnostic::new(codes::BAD_HEIGHTMAP, sources.display(span.file), message)
                .at(span.line, span.col)
                .field("heightmap.path")
        };
        match std::fs::read(&abs) {
            Ok(bytes) if bytes.len() == expected * 2 => {
                map.heightmap.samples = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
            }
            Ok(bytes) => diags.push(
                diag(format!(
                    "heightmap {} holds {} bytes",
                    abs.display(),
                    bytes.len()
                ))
                .expected(format!(
                    "{cols} x {rows} 16-bit samples = {} bytes for size {} x {} at cell {}",
                    expected * 2,
                    map.size.w,
                    map.size.h,
                    map.heightmap.cell
                )),
            ),
            Err(e) => diags.push(diag(format!(
                "cannot read heightmap {}: {e}",
                abs.display()
            ))),
        }
    }
}

/// Discovers, orders and loads the mods under `roots` (first root = game).
pub fn load_roots(roots: &[PathBuf]) -> Result<Registries, Diagnostics> {
    load(&discover_set(roots)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_core::{S, Scalar};

    fn scratch(name: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/il_data_test/pipeline")
            .join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn game_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game")
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_dir(&entry.path(), &target);
            } else {
                std::fs::copy(entry.path(), target).unwrap();
            }
        }
    }

    /// A copy of game/ (content only) under the scratch dir, so tests can
    /// edit it.
    fn game_copy(name: &str) -> PathBuf {
        let base = scratch(name);
        let dst = base.join("game");
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::copy(game_dir().join("mod.json5"), dst.join("mod.json5")).unwrap();
        copy_dir(&game_dir().join("content"), &dst.join("content"));
        copy_dir(&game_dir().join("assets/maps"), &dst.join("assets/maps"));
        dst
    }

    fn write_mod(dir: &Path, manifest: &str, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("mod.json5"), manifest).unwrap();
        for (rel, text) in files {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }

    const MYMOD: &str = r#"{ id: "mymod", name_key: "mymod.mod.name", version: "1.0.0", engine_version: "*", dependencies: [{ id: "rome", version: ">=0.1.0" }] }"#;

    fn unit(id: &str, hp: u32) -> String {
        format!(
            r#"{{ id: "{id}", name_key: "t.units.x.name", category: "infantry",
        hp: {hp}, speed_walk: 1.6, speed_run: 4.0, attack: 1, defence: 1, damage: 1,
        formations: ["rome:line"], sprite_set: "rome:sprites_hastati", cost: 1, upkeep: 1 }}"#
        )
    }

    #[test]
    fn game_root_populates_every_phase_1_registry() {
        let regs = load_roots(&[game_dir()]).unwrap_or_else(|e| panic!("{e}"));
        assert!(!regs.units.is_empty());
        assert!(!regs.formations.is_empty());
        assert!(!regs.group_formations.is_empty());
        assert!(!regs.factions.is_empty());
        assert!(!regs.zones.is_empty());
        assert!(!regs.sprite_sets.is_empty());
        let map = regs.maps.get(
            regs.maps
                .lookup(&ContentId::new("rome:test_field").unwrap())
                .unwrap(),
        );
        let (cols, rows) = map.heightmap_dims();
        assert_eq!((cols, rows), (201, 151));
        assert_eq!(map.heightmap.samples.len(), 201 * 151);
        assert_eq!(regs.zones.id_of(map.base_zone()).as_str(), "rome:open");
        assert_eq!(regs.rules.movement.nav_cell, S::from_f32_data(4.0));
        assert_eq!(regs.rules.formation.swap_passes, 2);
        // Phase 2 rules files (T2-010): one field per file proves each loaded.
        assert_eq!(regs.rules.combat.retarget_period_ticks, 4);
        assert_eq!(regs.rules.morale.max_routs, 2);
        assert_eq!(regs.rules.fatigue.thresholds[1], S::from_f32_data(0.5));
        assert_eq!(regs.rules.general.hp_mult, S::from_f32_data(3.0));
        assert_eq!(regs.rules.visibility.period_ticks, 10);
        assert_eq!(regs.rules.battle_flow.pursuit_ticks, 2400);
        let ford = regs.zones.get(
            regs.zones
                .lookup(&ContentId::new("rome:ford").unwrap())
                .unwrap(),
        );
        assert!(ford.ford && ford.defence_mult == S::ONE);
        assert!(!regs.input.keys_for("camera_pan_up").is_empty());
        assert_eq!(regs.locale.get("rome.units.hastati.name"), "Hastati");
        assert_eq!(regs.locale.get("rome.zones.ford.name"), "Ford");
        let h = regs
            .units
            .lookup(&ContentId::new("rome:hastati").unwrap())
            .unwrap();
        let hastati = regs.units.get(h);
        assert_eq!(
            hastati.formations.len(),
            5,
            "line, column, loose, square (T2-080) and the cohort (T3-040)"
        );
        // T2-080: the AI kinds and the faction's resolved profile.
        // T5-026: the campaign action set and a profile for each power.
        assert_eq!(regs.ai_action_sets.len(), 3);
        assert_eq!(regs.ai_profiles.len(), 4);
        let profile = regs.ai_profiles.get(
            regs.ai_profiles
                .lookup(&ContentId::new("rome:default_ai").unwrap())
                .unwrap(),
        );
        assert_eq!(
            regs.ai_action_sets
                .id_of(profile.army_set.unwrap())
                .as_str(),
            "rome:army_default"
        );
        assert_eq!(
            regs.ai_action_sets
                .id_of(profile.regiment_set.unwrap())
                .as_str(),
            "rome:regiment_default"
        );
        let rome = regs.factions.get(
            regs.factions
                .lookup(&ContentId::new("rome:rome").unwrap())
                .unwrap(),
        );
        assert_eq!(
            regs.ai_profiles
                .id_of(rome.ai_profile_handle.unwrap())
                .as_str(),
            "rome:rome_ai"
        );
        assert_eq!(
            regs.formations.id_of(hastati.default_formation()).as_str(),
            "rome:line"
        );
        assert_eq!(
            regs.sprite_sets.id_of(hastati.sprite_set()).as_str(),
            "rome:sprites_hastati"
        );
        assert_eq!(regs.mods.len(), 1);
        assert_ne!(regs.content_registry_hash, 0);
        assert_ne!(regs.mod_list_hash, 0);
    }

    #[test]
    fn a_second_mod_overrides_a_game_unit_by_merge() {
        let game = game_copy("override");
        let mods = game.parent().unwrap().join("mods");
        write_mod(
            &mods.join("mymod"),
            MYMOD,
            &[(
                "content/units/tweak.json5",
                r#"{ id: "rome:hastati", hp: 150, speed_walk: 2.5 }"#,
            )],
        );
        let regs = load_roots(&[game, mods]).unwrap_or_else(|e| panic!("{e}"));
        let h = regs
            .units
            .lookup(&ContentId::new("rome:hastati").unwrap())
            .unwrap();
        assert_eq!(regs.units.get(h).hp, S::from_f32_data(150.0));
        assert_eq!(regs.units.get(h).speed_walk, S::from_f32_data(2.5));
        assert_eq!(regs.mods.len(), 2);
    }

    #[test]
    fn merged_result_errors_name_both_locations() {
        let game = game_copy("provenance");
        let mods = game.parent().unwrap().join("mods");
        write_mod(
            &mods.join("mymod"),
            MYMOD,
            &[(
                "content/units/tweak.json5",
                "{\n  id: \"rome:hastati\",\n  armour: -2,\n}",
            )],
        );
        let err = load_roots(&[game, mods]).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        let text = err.0[0].to_string();
        assert!(
            text.starts_with("rome/content/units/hastati.json5:"),
            "{text}"
        );
        assert!(
            text.contains(" armour: after merge by \"mymod\" (content/units/tweak.json5:3:11): value -2 out of range (expected 0..=100)"),
            "{text}"
        );
    }

    #[test]
    fn handles_resolve_regardless_of_file_order_and_registries_sort_by_id() {
        let game = game_copy("order");
        std::fs::write(
            game.join("content/units/a_first.json5"),
            unit("rome:zed", 1),
        )
        .unwrap();
        std::fs::write(
            game.join("content/factions/z_last.json5"),
            r##"{ id: "rome:late", name_key: "rome.factions.late.name", culture: "latin", colour_primary: "#000000", colour_secondary: "#ffffff", units: ["rome:zed", "rome:hastati"], ai_profile: "rome:default_ai", tech_tree: "rome:y" }"##,
        )
        .unwrap();
        let regs = load_roots(&[game]).unwrap_or_else(|e| panic!("{e}"));
        let ids: Vec<&str> = regs.units.ids().map(ContentId::as_str).collect();
        assert!(
            ids.windows(2).all(|w| w[0] < w[1]),
            "ContentId order: {ids:?}"
        );
        assert!(ids.contains(&"rome:zed") && ids.contains(&"rome:hastati"));
        let f = regs.factions.get(
            regs.factions
                .lookup(&ContentId::new("rome:late").unwrap())
                .unwrap(),
        );
        assert_eq!(f.units.len(), 2);
        assert_eq!(regs.units.id_of(f.units[0]).as_str(), "rome:zed");
    }

    #[test]
    fn unknown_references_are_positioned_with_a_suggestion() {
        let game = game_copy("unknown_ref");
        std::fs::write(
            game.join("content/units/bad.json5"),
            "{\n  id: \"rome:bad\", name_key: \"t.units.x.name\", category: \"infantry\",\n  hp: 1, speed_walk: 1.6, speed_run: 4.0, attack: 1, defence: 1, damage: 1,\n  formations: [\"rome:line\", \"rome:lin\"],\n  sprite_set: \"rome:sprites_hastati\", cost: 1, upkeep: 1,\n}",
        )
        .unwrap();
        let err = load_roots(&[game]).unwrap_err();
        assert_eq!(err.len(), 1, "{err}");
        assert_eq!(
            err.0[0].to_string(),
            "rome/content/units/bad.json5:4:29 formations[1]: unknown reference in formations[1] \"rome:lin\" (expected an existing formation template ContentId; nearest: \"rome:line\")"
        );
    }

    #[test]
    fn rules_require_every_field_and_the_file() {
        let game = game_copy("rules_missing_field");
        let path = game.join("content/rules/formation.json5");
        // Checkouts may carry CRLF (CI on Windows): normalise before editing.
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n")
            .replace("  swap_passes: 2,\n", "");
        std::fs::write(&path, text).unwrap();
        let err = load_roots(&[game]).unwrap_err();
        assert!(
            err.0
                .iter()
                .any(|d| d.message == "missing required field \"swap_passes\""
                    && d.file.to_string_lossy().replace('\\', "/")
                        == "rome/content/rules/formation.json5"),
            "{err}"
        );

        let game = game_copy("rules_missing_file");
        std::fs::remove_file(game.join("content/rules/movement.json5")).unwrap();
        let err = load_roots(&[game]).unwrap_err();
        assert!(
            err.0
                .iter()
                .any(|d| d.file.to_string_lossy().replace('\\', "/")
                    == "rome/content/rules/movement.json5"
                    && d.message.starts_with("missing")),
            "{err}"
        );
    }

    #[test]
    fn a_mod_can_tweak_one_rule_and_the_hash_changes() {
        let game = game_copy("rules_tweak");
        let mods = game.parent().unwrap().join("mods");
        let base = load_roots(std::slice::from_ref(&game)).unwrap();
        write_mod(
            &mods.join("mymod"),
            MYMOD,
            &[("content/rules/movement.json5", "{ paths_per_tick: 16 }")],
        );
        let regs = load_roots(&[game, mods]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(regs.rules.movement.paths_per_tick, 16);
        assert_eq!(
            regs.rules.movement.nav_cell,
            S::from_f32_data(4.0),
            "other fields inherited"
        );
        assert_ne!(regs.content_registry_hash, base.content_registry_hash);
        assert_ne!(regs.mod_list_hash, base.mod_list_hash);
    }

    #[test]
    fn content_hash_ignores_file_layout_whitespace_key_order_and_number_spelling() {
        let a = game_copy("hash_a");
        let base = load_roots(&[a]).unwrap();

        // Same content: unit moved to another file, a key reordered, comments,
        // whitespace, and integer-valued floats spelled differently.
        let b = game_copy("hash_b");
        let text = std::fs::read_to_string(b.join("content/units/hastati.json5"))
            .unwrap()
            .replace("\r\n", "\n");
        std::fs::remove_file(b.join("content/units/hastati.json5")).unwrap();
        let reordered = text
            .replace("  hp: 100,\n", "")
            .replace(
                "  mass: 80,\n",
                "  mass: 80.0, // heavier spelling\n  hp: 1e2,\n",
            )
            .replace("  speed_walk: 1.6,", "\n\n  speed_walk:   1.60,");
        assert_ne!(reordered, text);
        std::fs::write(b.join("content/units/zz_moved.json5"), reordered).unwrap();
        let same = load_roots(&[b]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(same.content_registry_hash, base.content_registry_hash);
        assert_eq!(same.units.len(), base.units.len());

        // A value change is visible.
        let c = game_copy("hash_c");
        let text = std::fs::read_to_string(c.join("content/units/hastati.json5")).unwrap();
        std::fs::write(
            c.join("content/units/hastati.json5"),
            text.replace("hp: 100,", "hp: 101,"),
        )
        .unwrap();
        let changed = load_roots(&[c]).unwrap();
        assert_ne!(changed.content_registry_hash, base.content_registry_hash);
    }

    /// T5-055: a game with no `il` key and no bindings file has every
    /// string and every key of the engine's; what it names replaces the
    /// engine's, key by key and action by action, and nothing of it is in
    /// the content hash.
    #[test]
    fn a_game_inherits_the_engines_strings_and_bindings_and_names_what_it_changes() {
        let game = game_copy("engine_layer");
        assert!(!game.join("locale").exists());
        assert!(!game.join("content/input").exists());
        let plain = load_roots(std::slice::from_ref(&game)).unwrap();
        for (key, text) in crate::engine::strings() {
            assert_eq!(plain.locale.get(&key), text, "{key}");
        }
        let defaults = crate::engine::bindings();
        assert_eq!(plain.input, defaults);
        let pan = defaults.keys_for("camera_pan_up").to_vec();
        assert!(!pan.is_empty());

        std::fs::create_dir_all(game.join("locale")).unwrap();
        std::fs::write(
            game.join("locale/en.json5"),
            r#"{ il: { app: { title: "Canaan" } } }"#,
        )
        .unwrap();
        std::fs::create_dir_all(game.join("content/input")).unwrap();
        std::fs::write(
            game.join("content/input/bindings.json5"),
            r#"{ bindings: [{ action: "select_all", keys: ["Ctrl+Q"] }, { action: "order_halt", keys: [] }] }"#,
        )
        .unwrap();
        let own = load_roots(&[game]).unwrap();
        assert_eq!(own.locale.get("il.app.title"), "Canaan");
        let other = crate::engine::strings()
            .into_iter()
            .find(|(key, _)| key != "il.app.title")
            .unwrap();
        assert_eq!(own.locale.get(&other.0), other.1);
        assert_eq!(own.input.keys_for("select_all"), ["Ctrl+Q"]);
        assert!(own.input.keys_for("order_halt").is_empty(), "unbound");
        assert_eq!(own.input.keys_for("camera_pan_up"), pan);
        assert_eq!(own.content_registry_hash, plain.content_registry_hash);
    }

    /// T5-040: the placeholder unit is appended to a copy, after every
    /// unit, and moves nothing of the game's.
    #[test]
    fn the_placeholder_unit_is_appended_to_a_copy_and_moves_nothing() {
        let regs = load_roots(&[game_dir()]).unwrap();
        assert!(regs.missing_unit().is_none());
        let with = regs.with_missing_unit().expect("the flagship has units");
        let placeholder = with.missing_unit().expect("appended");
        assert_eq!(with.units.len(), regs.units.len() + 1);
        assert_eq!(placeholder.index() as usize, regs.units.len());
        for (h, unit) in regs.units.iter() {
            assert_eq!(with.units.get(h).id, unit.id);
        }
        assert_eq!(with.content_registry_hash, regs.content_registry_hash);
        let unit = with.units.get(placeholder);
        assert_eq!(unit.id.as_str(), crate::registries::MISSING_UNIT);
        assert_ne!(unit.category, crate::UnitCategory::General);
        let cheapest = regs
            .units
            .iter()
            .filter(|(_, u)| u.category != crate::UnitCategory::General)
            .map(|(_, u)| u.cost)
            .min()
            .unwrap();
        assert_eq!(unit.cost, cheapest);
        assert_ne!(
            with.locale.get(&unit.name_key),
            unit.name_key,
            "it has a name"
        );
        assert!(
            regs.factions
                .iter()
                .all(|(_, f)| !f.units.contains(&placeholder))
        );
        // Asked again, the copy has it already.
        let again = with.with_missing_unit().unwrap();
        assert_eq!(again.units.len(), with.units.len());
    }

    #[test]
    fn later_mods_override_locale_keys_and_bad_leaves_are_diagnostics() {
        let game = game_copy("locale");
        std::fs::create_dir_all(game.join("locale")).unwrap();
        std::fs::write(game.join("locale/en.json5"), r#"{ rome: { units: { hastati: { name: "Hastati" } } }, il: { app: { title: "Iron Legion" } } }"#).unwrap();
        let mods = game.parent().unwrap().join("mods");
        write_mod(
            &mods.join("mymod"),
            MYMOD,
            &[
                (
                    "locale/en.json5",
                    r#"{ rome: { units: { hastati: { name: "Spearmen" } } }, mymod: { mod: { name: "My Mod" } } }"#,
                ),
                (
                    "locale/de.json5",
                    r#"{ mymod: { mod: { name: "Mein Mod" } } }"#,
                ),
            ],
        );
        let regs = load_roots(&[game.clone(), mods.clone()]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(regs.locale.get("rome.units.hastati.name"), "Spearmen");
        assert_eq!(regs.locale.get("il.app.title"), "Iron Legion");
        assert_eq!(regs.locale.get("mymod.mod.name"), "My Mod");
        assert_eq!(
            regs.locale.languages().collect::<Vec<_>>(),
            vec!["de", "en"]
        );

        std::fs::write(
            mods.join("mymod/locale/en.json5"),
            "{ mymod: { mod: { name: 7 } } }",
        )
        .unwrap();
        let err = load_roots(&[game, mods]).unwrap_err();
        assert!(
            err.0.iter().any(|d| d.field == "mymod.mod.name"
                && d.file.to_string_lossy().replace('\\', "/") == "mymod/locale/en.json5"),
            "{err}"
        );
    }

    #[test]
    fn diagnostics_are_collected_across_mods() {
        let game = game_copy("collect");
        std::fs::write(game.join("content/units/a.json5"), "{ id: 5 }").unwrap();
        let mods = game.parent().unwrap().join("mods");
        write_mod(
            &mods.join("mymod"),
            MYMOD,
            &[
                ("content/units/b.json5", "not json5"),
                ("content/units/c.json5", "{ id: \"mymod:c\" }"),
            ],
        );
        let err = load_roots(&[game, mods]).unwrap_err();
        let mut files: Vec<String> = err
            .0
            .iter()
            .map(|d| d.file.to_string_lossy().replace('\\', "/"))
            .collect();
        files.dedup();
        assert_eq!(
            files,
            vec![
                "rome/content/units/a.json5",
                "mymod/content/units/b.json5",
                "mymod/content/units/c.json5"
            ],
            "{err}"
        );
    }
}
