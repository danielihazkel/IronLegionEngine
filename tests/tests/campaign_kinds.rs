//! T5-010: the campaign's content kinds and the rules files a game needs
//! only when it uses them (Modding SDK §4.5, §4.6, §4.9, §4.15, §4.16).
//!
//! The broken campaign maps, one for each code a mod over the flagship can
//! raise, are in `tests/mods/broken/campaign.*` (`broken_mods.rs`).

use std::path::PathBuf;

use il_data::{ContentId, Diagnostics, Registries, TechEffect};

fn root(rel: &str) -> PathBuf {
    il_tests::workspace_root().join(rel)
}

fn load(roots: &[&str]) -> Result<Registries, Diagnostics> {
    let roots: Vec<PathBuf> = roots.iter().map(|r| root(r)).collect();
    il_data::load_roots(&roots)
}

fn id(text: &str) -> ContentId {
    ContentId::new(text).expect("a content id")
}

#[test]
fn a_mod_with_one_of_each_kind_fills_every_new_registry() {
    // Beside what the flagship has of each since T5-011.
    let game = load(&["game"]).expect("the flagship loads");
    let regs = load(&["game", "tests/mods/campaign_kinds"]).expect("the mod loads");
    assert_eq!(regs.technologies.len(), game.technologies.len() + 2);
    assert_eq!(regs.buildings.len(), game.buildings.len() + 3);
    assert_eq!(regs.campaign_maps.len(), game.campaign_maps.len() + 1);
    assert_eq!(regs.music_sets.len(), game.music_sets.len() + 1);

    // References are handles after the second pass.
    let drill = regs.technologies.lookup(&id("ck:drill")).unwrap();
    let roads = regs
        .technologies
        .get(regs.technologies.lookup(&id("ck:roads")).unwrap());
    assert_eq!(roads.prerequisites, [drill]);
    let barracks_2 = regs.buildings.lookup(&id("ck:barracks_2")).unwrap();
    let opened: Vec<_> = regs
        .technologies
        .get(drill)
        .effects
        .iter()
        .filter_map(|e| match e {
            TechEffect::UnlockBuilding { building, .. } => *building,
            _ => None,
        })
        .collect();
    assert_eq!(opened, [barracks_2]);
    assert_eq!(
        regs.buildings.get(barracks_2).prerequisites,
        [
            il_data::Prerequisite::Building(regs.buildings.lookup(&id("ck:barracks_1")).unwrap()),
            il_data::Prerequisite::Technology(drill),
        ]
    );

    let map = regs
        .campaign_maps
        .get(regs.campaign_maps.lookup(&id("ck:two_shores")).unwrap());
    assert_eq!(map.provinces.len(), 4);
    assert_eq!(map.provinces[0].settlement.buildings.len(), 1);
    assert_eq!(
        map.provinces[0].neighbours[1].to, 2,
        "the sea edge to delos"
    );
    let rome = &map.start.factions[0];
    assert_eq!(rome.handle, regs.factions.lookup(&id("rome:rome")));
    assert_eq!(rome.armies[0].at, 0);
    assert!(rome.armies[0].regiments.iter().all(|r| r.unit.is_some()));
    assert_eq!(
        map.start.rebels_handle,
        regs.factions.lookup(&id("persia:persia"))
    );

    // The flagship ships the three files a campaign needs.
    let rules = &regs.rules;
    assert!(rules.campaign.is_some() && rules.diplomacy.is_some() && rules.weather.is_some());
    assert_eq!(rules.campaign.as_ref().unwrap().weather_by_season.len(), 4);
}

#[test]
fn an_unknown_reference_is_reported_at_its_place() {
    let dir = std::env::temp_dir().join(format!("il_campaign_kinds_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("content/technologies")).unwrap();
    std::fs::write(
        dir.join("mod.json5"),
        r#"{ id: "bad", name_key: "bad.mod.name", version: "0.1.0", engine_version: "*",
  dependencies: [{ id: "rome", version: ">=0.1.0" }] }"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("content/technologies/t.json5"),
        r#"{
  id: "bad:drill",
  name_key: "bad.tech.drill.name",
  tree: "rome:tree",
  category: "military",
  cost_turns: 4,
  prerequisites: ["bad:nothing"],
  effects: [
    { kind: "unlock_unit", target: "rome:hastatii" },
  ],
}"#,
    )
    .unwrap();
    let roots = vec![root("game"), dir.clone()];
    let diags = il_data::load_roots(&roots).expect_err("two unknown references");
    let _ = std::fs::remove_dir_all(&dir);
    let found: Vec<(String, u32, String)> = diags
        .0
        .iter()
        .map(|d| (d.code.to_string(), d.line, d.message.clone()))
        .collect();
    assert!(
        found
            .iter()
            .any(|(code, line, _)| code == "content.unknown_reference" && *line == 7),
        "{found:?}"
    );
    assert!(
        found
            .iter()
            .any(|(code, line, message)| code == "content.unknown_reference"
                && *line == 9
                && message.contains("rome:hastatii")),
        "{found:?}"
    );
}

#[test]
fn one_changed_campaign_tunable_changes_the_content_hash() {
    let base = load(&["game"]).expect("the flagship loads");
    let changed = load(&["game", "tests/mods/trade_rate_override"]).expect("the override loads");
    assert_ne!(base.content_registry_hash, changed.content_registry_hash);
    let rate = |r: &Registries| r.rules.campaign.as_ref().unwrap().trade_rate;
    assert_ne!(rate(&base), rate(&changed));
    // Nothing else moved: a mod that changes no content leaves the hash.
    let again = load(&["game"]).unwrap();
    assert_eq!(base.content_registry_hash, again.content_registry_hash);
}

#[test]
fn a_campaign_map_without_the_campaigns_rules_is_refused() {
    // Canaan as it was before its campaign (T5-072): a copy of the game
    // without the three rules files and without its own campaign maps.
    let game = std::env::temp_dir().join(format!("il_canaan_battles_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&game);
    fn copy(from: &std::path::Path, to: &std::path::Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let (name, path) = (entry.file_name(), entry.path());
            let text = name.to_string_lossy();
            let left_out = (from.ends_with("content") && text == "campaign")
                || (from.ends_with("rules")
                    && ["campaign.json5", "diplomacy.json5", "weather.json5"]
                        .contains(&text.as_ref()))
                || (from.ends_with("assets") && text != "maps");
            if left_out {
                continue;
            }
            if path.is_dir() {
                copy(&path, &to.join(&name));
            } else {
                std::fs::copy(&path, to.join(&name)).unwrap();
            }
        }
    }
    for part in ["mod.json5", "content", "assets", "locale"] {
        let from = root("games/canaan").join(part);
        if from.is_dir() {
            copy(&from, &game.join(part));
        } else {
            std::fs::create_dir_all(&game).unwrap();
            std::fs::copy(&from, game.join(part)).unwrap();
        }
    }
    let result = il_data::load_roots(&[game.clone(), root("tests/mods/campaign_no_rules")]);
    let _ = std::fs::remove_dir_all(&game);
    let diags = result.expect_err("the copy ships no campaign rules");
    let missing: Vec<&str> = diags
        .0
        .iter()
        .filter(|d| d.code.as_str() == "campaign.missing_rules")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(missing.len(), 3, "{missing:?}");
    for file in ["campaign.json5", "diplomacy.json5", "weather.json5"] {
        assert!(
            missing.iter().any(|m| m.contains(file)),
            "{file}: {missing:?}"
        );
    }
    assert!(
        diags
            .0
            .iter()
            .filter(|d| d.code.as_str() == "campaign.missing_rules")
            .all(|d| d
                .file
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("content/campaign/jordan.json5")),
        "{diags}"
    );
}

/// A game of battles is what it was before the campaign's kinds existed:
/// it loads with no campaign or weather rules file, its new registries are
/// empty, and its content hash is the one recorded with the engine of the
/// commit before T5-010 (`il_cli validate <roots> --verbose`).
#[test]
fn games_without_a_campaign_load_and_hash_as_they_did() {
    // games/canaan was the second of these until it gained its campaign
    // (T5-072).
    for (roots, hash) in [(
        vec![
            "tests/mods/sdk_example/rome",
            "tests/mods/sdk_example/mymod",
        ],
        0x76eb_0e51_62a0_2364_u64,
    )] {
        let regs = load(&roots).unwrap_or_else(|d| panic!("{roots:?}: {d}"));
        assert!(regs.rules.campaign.is_none(), "{roots:?}");
        assert!(regs.rules.diplomacy.is_none(), "{roots:?}");
        assert!(regs.rules.weather.is_none(), "{roots:?}");
        assert!(regs.technologies.is_empty() && regs.buildings.is_empty());
        assert!(regs.campaign_maps.is_empty() && regs.music_sets.is_empty());
        assert_eq!(
            regs.content_registry_hash, hash,
            "{roots:?}: {:016x}",
            regs.content_registry_hash
        );
    }
}
