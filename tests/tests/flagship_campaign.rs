//! T5-011: the flagship's campaign content is what its design page says
//! (`docs/briefs/mediterranean-campaign.md`): twenty provinces on three
//! shores, three powers with three provinces each and the rebels with the
//! rest, two battle maps for every terrain tag, a tree of seven
//! technologies a power, five building chains of three levels, and a unit
//! of the second tier for each power.
//!
//! That the map is what its script makes, byte for byte, and that
//! `campaign map check` finds nothing in it, is
//! `crates/il_cli/tests/campaign_map.rs`.

use std::collections::{BTreeMap, BTreeSet};

use il_data::{CampaignEdgeKind, CampaignMap, ContentId, Registries, TechEffect, UnitCategory};

fn flagship() -> Registries {
    il_data::load_roots(&[il_tests::workspace_root().join("game")]).expect("the flagship loads")
}

fn id(text: &str) -> ContentId {
    ContentId::new(text).expect("a content id")
}

fn map(regs: &Registries) -> &CampaignMap {
    regs.campaign_maps.get(
        regs.campaign_maps
            .lookup(&id("rome:mediterranean"))
            .expect("the flagship has its campaign map"),
    )
}

const POWERS: [&str; 3] = ["rome:rome", "greece:greece", "persia:persia"];

#[test]
fn twenty_provinces_three_powers_and_the_rebels() {
    let regs = flagship();
    assert_eq!(regs.campaign_maps.len(), 1);
    let map = map(&regs);
    assert_eq!(map.provinces.len(), 20);
    assert_eq!(map.goods.len(), 8);

    // Thirty edges, each written on both of its provinces; two cross the sea.
    let ends: usize = map.provinces.iter().map(|p| p.neighbours.len()).sum();
    assert_eq!(ends, 60);
    let sea: Vec<(&str, &str)> = map
        .provinces
        .iter()
        .flat_map(|p| {
            p.neighbours
                .iter()
                .filter(|n| n.kind == CampaignEdgeKind::Sea && p.id < n.province)
                .map(|n| (p.id.as_str(), n.province.as_str()))
        })
        .collect();
    assert_eq!(sea, [("apulia", "epirus"), ("attica", "ionia")]);

    // The powers in the design's order, three provinces and one army each.
    let start = &map.start;
    let listed: Vec<String> = start
        .factions
        .iter()
        .map(|f| f.faction.to_string())
        .collect();
    assert_eq!(listed, POWERS);
    for f in &start.factions {
        assert_eq!(f.provinces.len(), 3, "{}", f.faction);
        assert_eq!(f.treasury, 2000, "{}", f.faction);
        assert_eq!(f.armies.len(), 1, "{}", f.faction);
        assert_eq!(f.armies[0].regiments.len(), 4, "{}", f.faction);
    }
    assert!(start.relations.is_empty(), "peace between the powers");

    // The other eleven begin with the rebels, who field Rome's units.
    assert_eq!(start.rebels, id("rome:rebels"));
    let theirs = map
        .provinces
        .iter()
        .filter(|p| map.start_owner(&p.id).is_none())
        .count();
    assert_eq!(theirs, 11);
    let rebels = regs
        .factions
        .get(regs.factions.lookup(&id("rome:rebels")).unwrap());
    let fielded: Vec<String> = rebels.unit_ids.iter().map(ContentId::to_string).collect();
    assert_eq!(fielded, ["rome:hastati", "rome:velites", "rome:general"]);

    // A settlement of each tier a power: a capital of tier 3 among its three.
    for f in &start.factions {
        let best = f
            .provinces
            .iter()
            .map(|p| {
                map.provinces[map.province_index(p).unwrap() as usize]
                    .settlement
                    .tier
            })
            .max();
        assert_eq!(best, Some(3), "{}", f.faction);
    }
}

/// T5-011's Done when: every province terrain tag has at least two
/// candidate maps, counted as the loader counts a candidate (no
/// `settlement_tier_*` tag, a reinforcement edge for both sides).
#[test]
fn every_terrain_tag_has_two_battle_maps() {
    let regs = flagship();
    let mut candidates: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (_, m) in regs.maps.iter() {
        let siege = m
            .campaign_terrain_tags
            .iter()
            .any(|t| t.starts_with("settlement_tier_"));
        let both = [0u8, 1]
            .iter()
            .all(|side| m.reinforcement_edges.iter().any(|e| e.side == *side));
        if siege || !both {
            continue;
        }
        for tag in &m.campaign_terrain_tags {
            candidates.entry(tag).or_default().push(m.id.to_string());
        }
    }
    let tags = map(&regs).terrain_tags();
    assert_eq!(tags, BTreeSet::from(["forest", "hills", "plains", "river"]));
    for tag in tags {
        let maps = candidates.get(tag).map(Vec::as_slice).unwrap_or(&[]);
        assert!(maps.len() >= 2, "`{tag}` is fought on {maps:?} alone");
    }
}

#[test]
fn a_tree_of_seven_technologies_a_power_each_opening_the_great_walls() {
    let regs = flagship();
    assert_eq!(regs.technologies.len(), 21);
    let walls = regs.buildings.lookup(&id("rome:walls_3")).unwrap();
    for power in POWERS {
        let faction = regs.factions.get(regs.factions.lookup(&id(power)).unwrap());
        let tree: Vec<_> = regs
            .technologies
            .iter()
            .filter(|(_, t)| t.tree == faction.tech_tree)
            .map(|(_, t)| t)
            .collect();
        assert_eq!(tree.len(), 7, "{power}");
        let mut by_category: BTreeMap<&str, usize> = BTreeMap::new();
        for t in &tree {
            *by_category.entry(t.category.as_str()).or_default() += 1;
            assert!(
                (6..=16).contains(&t.cost_turns),
                "{}: {} points",
                t.id,
                t.cost_turns
            );
        }
        assert_eq!(
            by_category,
            BTreeMap::from([("economic", 2), ("military", 3), ("political", 2)]),
            "{power}"
        );
        let opens = tree
            .iter()
            .flat_map(|t| t.effects.iter())
            .filter(|e| matches!(e, TechEffect::UnlockBuilding { building, .. } if *building == Some(walls)))
            .count();
        assert_eq!(opens, 1, "{power}: one technology opens rome:walls_3");
    }
    // The rebels research nothing.
    let rebels = regs
        .factions
        .get(regs.factions.lookup(&id("rome:rebels")).unwrap());
    assert!(
        regs.technologies
            .iter()
            .all(|(_, t)| t.tree != rebels.tech_tree)
    );
}

#[test]
fn five_building_chains_of_three_levels() {
    let regs = flagship();
    let mut chains: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for (_, b) in regs.buildings.iter() {
        chains.entry(b.chain.as_str()).or_default().push(b.level);
        assert!(b.cultures.is_empty(), "{}: open to every culture", b.id);
    }
    for levels in chains.values_mut() {
        levels.sort_unstable();
    }
    let names: Vec<&str> = chains.keys().copied().collect();
    assert_eq!(names, ["barracks", "farm", "library", "market", "walls"]);
    assert!(chains.values().all(|l| l == &[1, 2, 3]), "{chains:?}");
}

/// The read of 2026-12-13: barracks II opens a unit for every power.
#[test]
fn every_power_recruits_a_unit_of_the_second_tier() {
    let regs = flagship();
    for power in POWERS {
        let faction = regs.factions.get(regs.factions.lookup(&id(power)).unwrap());
        let second: Vec<String> = faction
            .units
            .iter()
            .map(|h| regs.units.get(*h))
            .filter(|u| u.tier == 2 && u.category != UnitCategory::General)
            .map(|u| u.id.to_string())
            .collect();
        assert_eq!(second.len(), 1, "{power}: {second:?}");
    }
}
