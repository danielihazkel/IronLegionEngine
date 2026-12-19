//! `il_cli new campaign <game folder>` (T5-074, Agent Interface Spec §4):
//! a campaign for a game that has none, between two of its factions.
//!
//! A game as `new game` leaves it fights battles and cannot hold a
//! campaign: it lacks the three rules files, a faction for the provinces
//! nobody starts with, an AI profile that plays a campaign, and a map.
//! This command adds them, with what a campaign is checked by: a map from
//! a campaign map script (six provinces, the two powers at its ends, free
//! towns between), technologies and buildings, a piece of music and the
//! set that names it, a campaign band, a play session, an application
//! script, a capture, and the manifest's `campaigns`. The result passes
//! `il_cli accept` as it stands; every file is a placeholder to rework.
//!
//! It writes new files and overwrites none. Four of the game's own files
//! it must change: each power's `ai_profile` line, the locale, the
//! acceptance manifest and the capture list. A change is made only where
//! the file has the shape a scaffold gave it; where it has not, the
//! command says what to write by hand (`todo`) and goes on.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use il_data::{Registries, UnitCategory};
use serde_json::json;

use crate::codes;
use crate::newgame::{adopt, lines_written, unix};
use crate::output::{CliError, ExitClass, Outcome, bad_argument, display_path};

/// What `il_cli new campaign` is asked for.
pub struct NewCampaignOptions {
    /// The game's folder.
    pub game: PathBuf,
    /// The two powers, each a faction's Content ID or the part of it after
    /// the namespace; empty for a game that has exactly two factions.
    pub factions: Vec<String>,
}

macro_rules! campaign {
    ($path:literal) => {
        (
            $path,
            include_str!(concat!("../../../templates/campaign/", $path)),
        )
    };
}

macro_rules! flagship {
    ($path:literal) => {
        ($path, include_str!(concat!("../../../game/", $path)))
    };
}

/// The campaign's own files: path in the game folder, text with its
/// placeholders. A test holds this list, [`FACTION`] and [`EDITS`] equal to
/// `templates/campaign/`.
pub const TEMPLATES: &[(&str, &str)] = &[
    campaign!("content/factions/free_towns.json5"),
    campaign!("content/units/town_militia.json5"),
    campaign!("content/units/town_captain.json5"),
    campaign!("assets_src/sprites/town_militia.json5"),
    campaign!("assets_src/sprites/town_captain.json5"),
    campaign!("content/buildings/farm.json5"),
    campaign!("content/buildings/market.json5"),
    campaign!("content/music/score.json5"),
    campaign!("assets_src/music/theme.json5"),
    campaign!("maps_src/campaign/land.json5"),
    campaign!("campaign_bands/first_years.json5"),
    campaign!("playtests/first_campaign.jsonl"),
    campaign!("app_scripts/first_campaign.json5"),
];

/// The files written once for each power: the template under
/// `templates/campaign/`, and where it goes (`{{f_item}}` is the faction's
/// id without its namespace).
pub const FACTION: &[(&str, &str, &str)] = &[
    (
        "faction/profile.json5",
        "content/ai/profiles/{{f_item}}_campaign.json5",
        include_str!("../../../templates/campaign/faction/profile.json5"),
    ),
    (
        "faction/technologies.json5",
        "content/technologies/{{f_item}}.json5",
        include_str!("../../../templates/campaign/faction/technologies.json5"),
    ),
];

/// What is added to a file the game already has: the fragment under
/// `templates/campaign/`, and the file.
pub const EDITS: &[(&str, &str, &str)] = &[
    (
        "edits/locale.part",
        LOCALE,
        include_str!("../../../templates/campaign/edits/locale.part"),
    ),
    (
        "edits/accept.part",
        crate::accept::MANIFEST,
        include_str!("../../../templates/campaign/edits/accept.part"),
    ),
    (
        "edits/shots.part",
        SHOTS,
        include_str!("../../../templates/campaign/edits/shots.part"),
    ),
];

/// The flagship's files a campaign starts with, the namespace changed.
pub const FLAGSHIP: &[(&str, &str)] = &[
    flagship!("content/rules/campaign.json5"),
    flagship!("content/rules/diplomacy.json5"),
    flagship!("content/rules/weather.json5"),
    flagship!("content/ai/actions/campaign_default.json5"),
];

const LOCALE: &str = "locale/en.json5";
const SHOTS: &str = "shots.json5";
/// The map script the command writes, and the item of the map it makes.
const MAP_SCRIPT: &str = "maps_src/campaign/land.json5";
const MAP_ITEM: &str = "land";
/// The provinces of [`MAP_SCRIPT`]: `{{t0}}` to `{{t5}}` are their terrains.
const PROVINCES: usize = 6;
/// What the manifest's minimums gain: the campaign as it is written.
const MINIMUMS: &str =
    "provinces: 6, technologies: 4, buildings: 4, music_tracks: 1, campaign_bands: 1,";

/// A faction that plays the campaign, as the content has it.
struct Power {
    /// The faction's Content ID, and the part after the namespace.
    id: String,
    item: String,
    /// Its name in the fallback language.
    name: String,
    general: String,
    /// Its units that are no general, as the faction lists them.
    fighters: Vec<String>,
    tree: String,
    /// The AI profile it names today, and that profile's action sets.
    profile: String,
    action_sets: Vec<String>,
    /// The categories of `fighters`, each once, in their order.
    categories: Vec<String>,
    sound_set: Option<String>,
}

/// `ns:item` in two.
fn split(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

fn power(regs: &Registries, id: &str) -> anyhow::Result<Power> {
    let (_, faction) = regs
        .factions
        .iter()
        .find(|(_, f)| f.id.as_str() == id)
        .expect("chosen among the registry's factions");
    let units: Vec<_> = faction.units.iter().map(|h| regs.units.get(*h)).collect();
    let general = units
        .iter()
        .find(|u| u.category == UnitCategory::General)
        .ok_or_else(|| {
            bad_argument(format!(
                "{id} has no unit of category `general` in `units`: a campaign's army needs one to lead it"
            ))
        })?;
    let fighters: Vec<_> = units
        .iter()
        .filter(|u| u.category != UnitCategory::General)
        .collect();
    if fighters.is_empty() {
        return Err(bad_argument(format!(
            "{id} has no unit but its general in `units`: a campaign's army needs regiments"
        )));
    }
    let profile = faction
        .ai_profile_handle
        .map(|h| regs.ai_profiles.get(h))
        .ok_or_else(|| {
            bad_argument(format!(
                "{id} names the AI profile {}, which the game does not have",
                faction.ai_profile
            ))
        })?;
    if profile.campaign_set.is_some() {
        return Err(bad_argument(format!(
            "the AI profile {} of {id} already has a campaign action set: the game has the start of a campaign, and `new campaign` adds one to a game that has none",
            profile.id
        )));
    }
    let mut categories: Vec<String> = Vec::new();
    for unit in &fighters {
        let name = serde_json::to_value(unit.category)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        if !categories.contains(&name) {
            categories.push(name);
        }
    }
    Ok(Power {
        id: id.to_string(),
        item: split(id).1.to_string(),
        name: regs.locale.get(&faction.name_key).to_string(),
        general: general.id.to_string(),
        fighters: fighters.iter().map(|u| u.id.to_string()).collect(),
        tree: faction.tech_tree.to_string(),
        profile: profile.id.to_string(),
        action_sets: profile
            .action_set_ids
            .iter()
            .map(ToString::to_string)
            .collect(),
        categories,
        sound_set: faction.sound_set.as_ref().map(ToString::to_string),
    })
}

/// The two powers: those named, or the game's two factions.
fn choose(regs: &Registries, named: &[String]) -> anyhow::Result<[String; 2]> {
    let have: Vec<&str> = regs.factions.iter().map(|(_, f)| f.id.as_str()).collect();
    let listed = if have.is_empty() {
        "none".to_string()
    } else {
        have.join(", ")
    };
    if named.is_empty() {
        return match have.as_slice() {
            [a, b] => Ok([(*a).to_string(), (*b).to_string()]),
            _ => Err(bad_argument(format!(
                "the game has {} factions ({listed}): name the two powers of the campaign with `--factions a,b`",
                have.len()
            ))),
        };
    }
    let mut chosen: Vec<String> = Vec::new();
    for name in named {
        let found = have
            .iter()
            .find(|id| **id == name.as_str() || split(id).1 == name.as_str())
            .ok_or_else(|| {
                bad_argument(format!(
                    "`{name}` is no faction of the game; its factions: {listed}"
                ))
            })?;
        if !chosen.iter().any(|c| c == found) {
            chosen.push((*found).to_string());
        }
    }
    match <[String; 2]>::try_from(chosen) {
        Ok(two) => Ok(two),
        Err(_) => Err(bad_argument(format!(
            "`--factions` takes two factions, the two powers of the campaign; the game's factions: {listed}"
        ))),
    }
}

/// The terrain tags a province may have: those of the game's battle maps
/// that have a reinforcement edge for both sides and are no siege map (the
/// loader's rule, `campaign.no_battle_map`).
fn terrains(regs: &Registries) -> Vec<String> {
    let mut tags = BTreeSet::new();
    for (_, map) in regs.maps.iter() {
        let siege = map
            .campaign_terrain_tags
            .iter()
            .any(|t| t.starts_with("settlement_tier_"));
        let both = [0u8, 1]
            .iter()
            .all(|side| map.reinforcement_edges.iter().any(|e| e.side == *side));
        if !siege && both {
            tags.extend(map.campaign_terrain_tags.iter().cloned());
        }
    }
    tags.into_iter().collect()
}

/// A share of an army in thousandths, as a number of a recipe: `0.7`.
fn share(thousandths: u32) -> String {
    if thousandths >= 1000 {
        return "1".to_string();
    }
    format!("0.{thousandths:03}")
        .trim_end_matches('0')
        .to_string()
}

/// The lines of a profile's `composition`: most of the army the first
/// category, the rest shared by the others.
fn composition(categories: &[String]) -> String {
    let others = categories.len().saturating_sub(1) as u32;
    let mut lines = String::new();
    for (i, category) in categories.iter().enumerate() {
        let part = match (i, others) {
            (_, 0) => 1000,
            (0, _) => 700,
            _ => 300 / others,
        };
        lines.push_str(&format!(
            "      {{ category: \"{category}\", fraction: {} }},\n",
            share(part)
        ));
    }
    lines
}

/// A template with every `{{key}}` of `values` filled.
fn fill(text: &str, values: &[(String, String)]) -> String {
    let mut text = unix(text);
    for (key, value) in values {
        text = text.replace(&format!("{{{{{key}}}}}"), value);
    }
    text
}

/// What a power puts into the templates under the prefix `p` (`a`, `b`,
/// or `f` in the files written for each).
fn values_of(p: &str, power: &Power) -> Vec<(String, String)> {
    let u0 = &power.fighters[0];
    let u1 = power.fighters.get(1).unwrap_or(u0);
    let mut sets = power.action_sets.clone();
    sets.push(format!("{}:campaign_default", split(&power.id).0));
    let sets: Vec<String> = sets.iter().map(|s| format!("\"{s}\"")).collect();
    let key = |name: &str| {
        if name.is_empty() {
            p.to_string()
        } else {
            format!("{p}_{name}")
        }
    };
    vec![
        (key("item"), power.item.clone()),
        (key("name"), power.name.clone()),
        (key("general"), power.general.clone()),
        (key("u0"), u0.clone()),
        (key("u1"), u1.clone()),
        (key("tree"), power.tree.clone()),
        (key("profile"), power.profile.clone()),
        (key("action_sets"), sets.join(", ")),
        (key("composition"), composition(&power.categories)),
        (key(""), power.id.clone()),
    ]
}

/// The lines of `text`, each with its line end.
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The locale with the campaign's strings: each section of `part` (a line
/// `name:` and the entries under it) goes into the block of that name
/// under `ns`, or into a new block there.
fn edit_locale(text: &str, ns: &str, part: &str) -> Result<String, String> {
    let all = lines(text);
    let open = all
        .iter()
        .position(|l| l.trim_end() == format!("  {ns}: {{"))
        .ok_or_else(|| format!("no line `  {ns}: {{` opens the namespace's block"))?;
    let close = all[open + 1..]
        .iter()
        .position(|l| matches!(l.trim_end(), "  }," | "  }"))
        .map(|i| open + 1 + i)
        .ok_or_else(|| format!("the block of `{ns}` has no closing line `  }},`"))?;
    // The sections of the fragment, and the entries of each.
    let mut sections: Vec<(&str, String)> = Vec::new();
    for line in lines(part) {
        match line.trim_end().strip_suffix(':') {
            Some(name) if !line.starts_with(' ') => sections.push((name, String::new())),
            _ => {
                if let Some((_, entries)) = sections.last_mut() {
                    entries.push_str(line);
                }
            }
        }
    }
    let mut out: Vec<String> = all.iter().map(|l| (*l).to_string()).collect();
    let mut fresh = String::new();
    for (name, entries) in sections {
        let block = all[open + 1..close].iter().position(|l| {
            l.strip_prefix("    ")
                .and_then(|rest| rest.strip_prefix(name))
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
        });
        match block.map(|i| open + 1 + i) {
            // The block is there and open: the entries go in at its head.
            Some(at) if all[at].trim_end() == format!("    {name}: {{") => {
                out[at].push_str(&entries);
            }
            Some(at) => {
                return Err(format!(
                    "line {} has `{name}` on one line; open it over several",
                    at + 1
                ));
            }
            None => fresh.push_str(&format!("    {name}: {{\n{entries}    }},\n")),
        }
    }
    if !fresh.is_empty() {
        out[open].push_str(
            "    // The campaign (`il_cli new campaign`): the land, its places and goods,\n    // what is researched and built.\n",
        );
        out[open].push_str(&fresh);
    }
    Ok(out.concat())
}

/// The manifest with `campaigns` and, where `minimums` stands on one line
/// as a scaffold wrote it, the campaign's minimums. The second value is
/// what was left for a hand.
fn edit_accept(text: &str, part: &str) -> Result<(String, Option<String>), String> {
    let all = lines(text);
    if all.iter().any(|l| l.trim_start().starts_with("campaigns")) {
        return Err("it already names `campaigns`".to_string());
    }
    let open = all
        .iter()
        .position(|l| l.trim_end() == "{")
        .ok_or("no line `{` opens the manifest")?;
    let mut out: Vec<String> = all.iter().map(|l| (*l).to_string()).collect();
    out[open].push_str(part);
    let mut todo = Some(format!("raise `minimums` by hand: {MINIMUMS}"));
    if let Some(at) = all.iter().position(|l| {
        let l = l.trim();
        l.starts_with("minimums: {") && l.ends_with("},")
    }) {
        let line = all[at].trim();
        let inner = line["minimums: {".len()..line.len() - "},".len()]
            .trim()
            .trim_end_matches(',');
        out[at] = format!("  minimums: {{\n    {inner},\n    {MINIMUMS}\n  }},\n");
        todo = None;
    }
    Ok((out.concat(), todo))
}

/// The capture list with the campaign's capture before the list's end.
fn edit_shots(text: &str, part: &str) -> Result<String, String> {
    let all = lines(text);
    let end = all
        .iter()
        .rposition(|l| l.trim_end() == "  ],")
        .ok_or("no line `  ],` ends the list of shots")?;
    let mut out: Vec<String> = all.iter().map(|l| (*l).to_string()).collect();
    out[end].insert_str(0, part);
    Ok(out.concat())
}

/// A faction's file with its `ai_profile` pointed at `new`.
fn edit_faction(text: &str, old: &str, new: &str) -> Result<String, String> {
    let all = lines(text);
    let quoted = format!("\"{old}\"");
    let at = all
        .iter()
        .position(|l| l.trim_start().starts_with("ai_profile:") && l.contains(&quoted))
        .ok_or_else(|| format!("no line `ai_profile: {quoted}`"))?;
    let mut out: Vec<String> = all.iter().map(|l| (*l).to_string()).collect();
    out[at] = out[at].replace(&quoted, &format!("\"{new}\""));
    Ok(out.concat())
}

/// The file under `content/factions/` that defines `id`.
fn faction_file(game: &Path, id: &str) -> Option<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(game.join("content/factions"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json5"))
        .collect();
    files.sort();
    let wanted = format!("id: \"{id}\"");
    files
        .into_iter()
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains(&wanted)))
}

/// Adds the campaign and reports what was written, changed and left.
pub fn new_campaign(opts: &NewCampaignOptions, out: &mut dyn Write) -> anyhow::Result<Outcome> {
    let dir = opts.game.as_path();
    let manifest = dir.join(crate::accept::MANIFEST);
    if !dir.join("mod.json5").is_file() || !manifest.is_file() {
        return Err(bad_argument(format!(
            "{} is no game folder (it needs `mod.json5` and `{}`): scaffold one with `il_cli new game <id>`",
            display_path(dir),
            crate::accept::MANIFEST
        )));
    }
    let regs = crate::load_registries(dir)?;
    if let Some((_, map)) = regs.campaign_maps.iter().next() {
        return Err(CliError::new(
            ExitClass::Stopped,
            codes::TARGET_EXISTS,
            format!(
                "the game already has a campaign map ({}); `new campaign` adds a campaign to a game that has none",
                map.id
            ),
        )
        .file(dir)
        .into());
    }
    let [a, b] = choose(&regs, &opts.factions)?;
    let (a, b) = (power(&regs, &a)?, power(&regs, &b)?);
    let ns = split(&a.id).0.to_string();
    let tags = terrains(&regs);
    if tags.is_empty() {
        // What each map of the game lacks, so that the fix is one line.
        let mut lacks: Vec<String> = regs
            .maps
            .iter()
            .map(|(_, map)| {
                let sides: Vec<String> = [0u8, 1]
                    .iter()
                    .filter(|side| !map.reinforcement_edges.iter().any(|e| e.side == **side))
                    .map(|side| format!("side {side}"))
                    .collect();
                if map.campaign_terrain_tags.is_empty() {
                    format!("{} has no tag", map.id)
                } else if sides.is_empty() {
                    format!("{} is a siege map", map.id)
                } else {
                    format!(
                        "{} has no reinforcement edge for {}",
                        map.id,
                        sides.join(" and ")
                    )
                }
            })
            .collect();
        if lacks.is_empty() {
            lacks.push("the game has no battle map".to_string());
        }
        return Err(bad_argument(format!(
            "a province's battles are fought on a battle map that carries its terrain as a tag and has a reinforcement edge for both sides, and the game has none: {}. In a map script: `{{ op: \"meta\", tags: [\"hills\"] }}` and `{{ op: \"edge\", side: 0, edge: \"south\", on: true }}`",
            lacks.join("; ")
        )));
    }

    let mut values = vec![
        ("ns".to_string(), ns.clone()),
        ("rebel_profile".to_string(), a.profile.clone()),
        (
            "rebel_sound_line".to_string(),
            a.sound_set
                .as_ref()
                .map_or_else(String::new, |s| format!("  sound_set: \"{s}\",\n")),
        ),
    ];
    for i in 0..PROVINCES {
        // The second tag first: a scaffold's two alternate from `hills`.
        values.push((format!("t{i}"), tags[(i + 1) % tags.len()].clone()));
    }
    values.extend(values_of("a", &a));
    values.extend(values_of("b", &b));

    // Every new file, and none of them there already.
    let mut files: Vec<(String, String)> = TEMPLATES
        .iter()
        .map(|(path, text)| ((*path).to_string(), fill(text, &values)))
        .collect();
    for power in [&a, &b] {
        let mut own = vec![("ns".to_string(), ns.clone())];
        own.extend(values_of("f", power));
        for (_, path, text) in FACTION {
            files.push((fill(path, &own), fill(text, &own)));
        }
    }
    files.extend(
        FLAGSHIP
            .iter()
            .map(|(path, text)| ((*path).to_string(), adopt(path, text, &ns))),
    );
    let there: Vec<String> = files
        .iter()
        .filter(|(path, _)| dir.join(path).exists())
        .map(|(path, _)| path.clone())
        .collect();
    if !there.is_empty() {
        return Err(CliError::new(
            ExitClass::Stopped,
            codes::TARGET_EXISTS,
            format!(
                "`new campaign` overwrites nothing, and the game has {} already",
                there.join(", ")
            ),
        )
        .file(dir)
        .into());
    }

    // The changes to the game's own files, worked out before anything is
    // written; one that cannot be made is told, with what to write.
    let part = |file: &str| {
        let (_, _, text) = EDITS
            .iter()
            .find(|(_, target, _)| *target == file)
            .expect("a fragment for each file");
        fill(text, &values)
    };
    let mut edits: Vec<(PathBuf, String)> = Vec::new();
    let mut todo: Vec<String> = Vec::new();
    let read = |file: &Path| std::fs::read_to_string(file).map(|t| unix(&t));
    for power in [&a, &b] {
        let new = format!("{ns}:{}_campaign_ai", power.item);
        let by_hand = format!(
            "set `ai_profile: \"{new}\"` in the faction file of {} (the profile that plays a campaign)",
            power.id
        );
        match faction_file(dir, &power.id) {
            Some(file) => match read(&file)
                .map_err(|e| e.to_string())
                .and_then(|t| edit_faction(&t, &power.profile, &new))
            {
                Ok(text) => edits.push((file, text)),
                Err(why) => todo.push(format!("{}: {why}; {by_hand}", display_path(&file))),
            },
            None => todo.push(by_hand),
        }
    }
    let locale = dir.join(LOCALE);
    match read(&locale)
        .map_err(|e| e.to_string())
        .and_then(|t| edit_locale(&t, &ns, &part(LOCALE)))
    {
        Ok(text) => edits.push((locale, text)),
        Err(why) => todo.push(format!(
            "{}: {why}; add the campaign's strings under `{ns}` by hand (`il_cli accept {} --only strings` lists each key)",
            display_path(&locale),
            display_path(dir)
        )),
    }
    match read(&manifest)
        .map_err(|e| e.to_string())
        .and_then(|t| edit_accept(&t, &part(crate::accept::MANIFEST)))
    {
        Ok((text, left)) => {
            edits.push((manifest.clone(), text));
            todo.extend(left.map(|l| format!("{}: {l}", display_path(&manifest))));
        }
        Err(why) => todo.push(format!(
            "{}: {why}; add `campaigns: [\"{ns}:{MAP_ITEM}\"]` by hand",
            display_path(&manifest)
        )),
    }
    let shots = dir.join(SHOTS);
    match read(&shots)
        .map_err(|e| e.to_string())
        .and_then(|t| edit_shots(&t, &part(SHOTS)))
    {
        Ok(text) => edits.push((shots, text)),
        Err(why) => todo.push(format!(
            "{}: {why}; add a campaign capture by hand: {{ name: \"campaign\", campaign: \"{ns}:{MAP_ITEM}\", turn: 0, faction: \"{}\", camera: {{ fit: \"map\" }} }}",
            display_path(&shots),
            a.id
        )),
    }

    let mut written: Vec<PathBuf> = Vec::new();
    for (path, text) in &files {
        let file = dir.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        std::fs::write(&file, text).with_context(|| format!("cannot write {}", file.display()))?;
        written.push(file);
    }
    for (file, text) in &edits {
        std::fs::write(file, text).with_context(|| format!("cannot write {}", file.display()))?;
    }

    // The pipeline, on the folder as it now is: recipes to sheets, samples
    // and the loop of music, then the map script to the map.
    let mut text = Vec::new();
    crate::assets::generate(dir, &[], &mut text)?;
    let apply = crate::campaign_map::ApplyOptions {
        source: crate::map::Source {
            what: dir.join(MAP_SCRIPT).to_string_lossy().into_owned(),
            content_root: dir.to_path_buf(),
            mods: Vec::new(),
        },
        out: dir.to_path_buf(),
        prune: false,
    };
    let built = crate::campaign_map::apply(&apply, &mut text)?;
    written.extend(lines_written(&String::from_utf8_lossy(&text)));

    let root = display_path(dir);
    let size = |file: &Path| std::fs::metadata(file).map_or(0, |m| m.len());
    for file in &written {
        writeln!(out, "wrote {} ({} bytes)", display_path(file), size(file))?;
    }
    for (file, _) in &edits {
        writeln!(out, "changed {} ({} bytes)", display_path(file), size(file))?;
    }
    for line in &todo {
        writeln!(out, "todo: {line}")?;
    }
    // The map is built from the game as it now stands: with a change left
    // to a hand the content may not load yet, and the script's own
    // diagnostics say why.
    let map_built = built.class == ExitClass::Ok;
    if !map_built {
        writeln!(
            out,
            "the map was not built ({} diagnostics): do what `todo` names, then `il_cli campaign map apply {} --out {root} --content-root {root}`",
            built.diagnostics.len(),
            display_path(&dir.join(MAP_SCRIPT)),
        )?;
    }
    writeln!(
        out,
        "{root}: campaign `{ns}:{MAP_ITEM}` for {} and {}, {} files written, {} changed{}",
        a.id,
        b.id,
        written.len(),
        edits.len(),
        if todo.is_empty() {
            String::new()
        } else {
            format!(", {} left to do by hand", todo.len())
        }
    )?;
    writeln!(out, "next: il_cli accept {root} --quick")?;
    let listed = |files: &[PathBuf]| -> Vec<serde_json::Value> {
        files
            .iter()
            .map(|file| json!({ "path": display_path(file), "bytes": size(file) }))
            .collect()
    };
    let changed: Vec<PathBuf> = edits.iter().map(|(file, _)| file.clone()).collect();
    Ok(Outcome {
        class: built.class,
        data: json!({
            "game": root,
            "campaign": format!("{ns}:{MAP_ITEM}"),
            "factions": [a.id, b.id],
            "rebels": format!("{ns}:free_towns"),
            "map_built": map_built,
            "written": listed(&written),
            "changed": listed(&changed),
            "todo": todo,
        }),
        diagnostics: built.diagnostics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCALE_TEXT: &str = "// Strings.\n{\n  il: {\n    campaign: { title: \"Mine\" },\n  },\n  dm: {\n    mod: { name: \"demo\" },\n    factions: {\n      north: { name: \"The North\" },\n    },\n  },\n}\n";
    const PART: &str = "campaign:\n      land: { name: \"The Land\" },\nfactions:\n      free_towns: { name: \"The Free Towns\" },\n";

    #[test]
    fn strings_go_into_the_namespaces_block_and_into_the_blocks_it_has() {
        let got = edit_locale(LOCALE_TEXT, "dm", PART).unwrap();
        // A new block at the head of the namespace, with its comment; the
        // engine's `campaign` block above is another namespace's.
        assert!(got.contains("  dm: {\n    // The campaign (`il_cli new campaign`)"));
        assert!(got.contains("    campaign: {\n      land: { name: \"The Land\" },\n    },\n"));
        assert!(got.contains("    campaign: { title: \"Mine\" },\n  },\n  dm: {"));
        // An entry at the head of a block that was there.
        assert!(got.contains(
            "    factions: {\n      free_towns: { name: \"The Free Towns\" },\n      north:"
        ));
        assert_eq!(got.matches("factions:").count(), 1);
        let parsed = il_data::json5::parse_json5(&got, il_data::json5::FileId(0))
            .expect("still JSON5")
            .to_json();
        assert_eq!(parsed["dm"]["campaign"]["land"]["name"], "The Land");
        assert_eq!(parsed["dm"]["factions"]["north"]["name"], "The North");
    }

    #[test]
    fn a_locale_of_another_shape_is_left_with_the_reason() {
        let no_block = edit_locale("{\n  other: {\n  },\n}\n", "dm", PART).unwrap_err();
        assert!(no_block.contains("`  dm: {`"), "{no_block}");
        let one_line = LOCALE_TEXT.replace(
            "    factions: {\n      north: { name: \"The North\" },\n    },\n",
            "    factions: { north: { name: \"The North\" } },\n",
        );
        let why = edit_locale(&one_line, "dm", PART).unwrap_err();
        assert!(why.contains("line 8") && why.contains("factions"), "{why}");
    }

    #[test]
    fn the_manifest_gains_its_campaign_and_the_minimums_of_one() {
        let text =
            "// What accept holds.\n{\n  minimums: { factions: 2, units: 6, shots: 2 },\n}\n";
        let (got, todo) = edit_accept(text, "  campaigns: [\"dm:land\"],\n").unwrap();
        assert_eq!(todo, None);
        assert_eq!(
            got,
            format!(
                "// What accept holds.\n{{\n  campaigns: [\"dm:land\"],\n  minimums: {{\n    factions: 2, units: 6, shots: 2,\n    {MINIMUMS}\n  }},\n}}\n"
            )
        );
        // Minimums over several lines are the game's to raise.
        let spread = "{\n  minimums: {\n    factions: 2,\n  },\n}\n";
        let (got, todo) = edit_accept(spread, "  campaigns: [\"dm:land\"],\n").unwrap();
        assert!(got.starts_with("{\n  campaigns: [\"dm:land\"],\n  minimums: {\n    factions: 2,"));
        assert!(todo.unwrap().contains("provinces: 6"));
        assert!(edit_accept(&got, "x").unwrap_err().contains("campaigns"));
    }

    #[test]
    fn a_capture_goes_before_the_lists_end_and_a_profile_into_its_line() {
        let shots = "{\n  shots: [\n    { name: \"field\" },\n  ],\n}\n";
        assert_eq!(
            edit_shots(shots, "    { name: \"campaign\" },\n").unwrap(),
            "{\n  shots: [\n    { name: \"field\" },\n    { name: \"campaign\" },\n  ],\n}\n"
        );
        assert!(edit_shots("{ shots: [] }\n", "x").is_err());
        let faction = "{\n  id: \"dm:north\",\n  ai_profile: \"dm:default_ai\", // battles\n}\n";
        assert_eq!(
            edit_faction(faction, "dm:default_ai", "dm:north_campaign_ai").unwrap(),
            "{\n  id: \"dm:north\",\n  ai_profile: \"dm:north_campaign_ai\", // battles\n}\n"
        );
        assert!(edit_faction(faction, "dm:other", "x").is_err());
    }

    #[test]
    fn an_army_is_mostly_its_first_category() {
        let of = |names: &[&str]| {
            composition(&names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            of(&["infantry"]),
            "      { category: \"infantry\", fraction: 1 },\n"
        );
        assert_eq!(
            of(&["infantry", "ranged"]),
            "      { category: \"infantry\", fraction: 0.7 },\n      { category: \"ranged\", fraction: 0.3 },\n"
        );
        assert!(of(&["infantry", "ranged", "cavalry"]).contains("fraction: 0.15 }"));
        assert_eq!(share(75), "0.075");
    }

    #[test]
    fn no_placeholder_survives_a_fill() {
        let power = Power {
            id: "dm:north".into(),
            item: "north".into(),
            name: "The North".into(),
            general: "dm:north_captain".into(),
            fighters: vec!["dm:north_spearman".into()],
            tree: "dm:north_tree".into(),
            profile: "dm:default_ai".into(),
            action_sets: vec!["dm:army_default".into()],
            categories: vec!["infantry".into()],
            sound_set: None,
        };
        let mut values = vec![
            ("ns".to_string(), "dm".to_string()),
            ("rebel_profile".to_string(), "dm:default_ai".to_string()),
            ("rebel_sound_line".to_string(), String::new()),
        ];
        values.extend((0..PROVINCES).map(|i| (format!("t{i}"), "hills".to_string())));
        values.extend(values_of("a", &power));
        values.extend(values_of("b", &power));
        values.extend(values_of("f", &power));
        let all = TEMPLATES
            .iter()
            .map(|(path, text)| (*path, *text))
            .chain(FACTION.iter().map(|(path, _, text)| (*path, *text)))
            .chain(EDITS.iter().map(|(path, _, text)| (*path, *text)));
        for (path, text) in all {
            let filled = fill(text, &values);
            assert!(!filled.contains("{{"), "{path} keeps a placeholder");
            assert!(!filled.contains('\r'), "{path} has a carriage return");
        }
        // One kind of unit fills both places of an army.
        let script = fill(TEMPLATES[9].1, &values);
        assert_eq!(script.matches("dm:north_spearman").count(), 6);
    }
}
