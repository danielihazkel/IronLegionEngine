//! The campaign's save body (T5-040; TDD §14, REQ-SAVE-002, 003, 004).
//!
//! A [`CampaignSave`] is the campaign's snapshot, the battle that was
//! being fought when it was written (if one was), and a place for the
//! state of the game's rules crate. It is the body of a file of
//! [`SaveKind::Campaign`] with schema version [`CAMPAIGN_SAVE_VERSION`].
//!
//! [`load_campaign`] is the whole way in: the compatibility check on the
//! header, the migration of an older body, and the restore, exact when the
//! content is what wrote the save and lenient when it has changed.

use std::collections::BTreeMap;
use std::sync::Arc;

use il_core::FactionId;
use il_data::{MISSING_UNIT, Registries};
use il_sim_campaign::{CampaignWorld, RestoreNote, SnapshotError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::compat::{self, Compat};
use crate::{BattleSave, Migrate, MigrateError, SaveError, SaveFile, SaveHeader, SaveKind};

/// Schema version of the [`CampaignSave`] body. It changes with the body's
/// own fields and with the two snapshots inside it (the campaign's and the
/// battle's): each change adds a step to [`CAMPAIGN_STEPS`].
/// 0: the campaign's snapshot alone (never written by a build that shipped;
/// the chain's first step and its test). 1: the battle in progress and the
/// rules crate's state (T5-040).
pub const CAMPAIGN_SAVE_VERSION: u32 = 1;

/// A battle of the campaign that was being fought when the save was
/// written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampaignBattle {
    /// The battle as a battle save: its snapshot, its recording so far and
    /// what was still to be fed. The sides the engine commands were handed
    /// over at tick 1 and are in the snapshot; `local_player` is the seat
    /// of the one who plays.
    pub save: BattleSave,
    /// The faction that answers the battle the campaign waits for: its
    /// result is applied in this faction's name.
    pub faction: FactionId,
}

/// A campaign as it is saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CampaignSave {
    /// `CampaignWorld::snapshot`: the whole campaign, the battle it waits
    /// for included.
    pub campaign: Vec<u8>,
    /// The battle being fought, when the save was made inside one.
    pub battle: Option<CampaignBattle>,
    /// The event and mission state of the game's rules crate
    /// (REQ-MOD-012); `None` until Phase 7.
    pub rules_state: Option<Vec<u8>>,
}

impl CampaignSave {
    /// The save of a campaign at this moment.
    pub fn of(world: &CampaignWorld, battle: Option<CampaignBattle>) -> Self {
        CampaignSave {
            campaign: world.snapshot(),
            battle,
            rules_state: None,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("save types are postcard-serialisable")
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        postcard::from_bytes(bytes).map_err(|e| SaveError::Decode(e.to_string()))
    }

    /// The header of this save of `world`: the campaign's turn, the tick
    /// of the battle inside it, and a line for the load screen (the map,
    /// who is played, the turn, the battle).
    pub fn header(&self, world: &CampaignWorld) -> SaveHeader {
        let played: Vec<&str> = world
            .factions()
            .iter()
            .filter(|f| f.human)
            .map(|f| world.faction_content(f.id).as_str())
            .collect();
        let mut summary = format!(
            "{}, {}, turn {}",
            world.map_id(),
            if played.is_empty() {
                "the engine alone".to_string()
            } else {
                played.join(" and ")
            },
            world.turn().0
        );
        let tick = self.battle.as_ref().map(|b| b.save.replay.ticks());
        if let (Some(tick), Some(pending)) = (tick, world.pending()) {
            summary.push_str(&format!(", battle {} at tick {tick}", pending.id.0));
        }
        let mut header = crate::header_for(
            world.regs(),
            SaveKind::Campaign,
            CAMPAIGN_SAVE_VERSION,
            tick,
            summary,
        );
        header.turn = Some(world.turn().0);
        header
    }

    /// The container's bytes for this save of `world`.
    pub fn encode(&self, world: &CampaignWorld) -> Vec<u8> {
        crate::encode(&self.header(world), &self.to_bytes())
    }
}

/// One step of the chain: the body of the version of its index, as the
/// body of the next.
type Step = fn(&[u8]) -> Result<Vec<u8>, String>;

/// The migrations of a campaign save's body (REQ-SAVE-003), the step that
/// reads version `n` at index `n`. A change of the body adds its step here
/// and raises [`CAMPAIGN_SAVE_VERSION`]; a step that cannot carry a save
/// over says why, and the load is refused with that.
const CAMPAIGN_STEPS: &[Step] = &[campaign_v0_to_v1];

/// Version 0: the campaign's snapshot and nothing else.
#[derive(Serialize, Deserialize)]
struct CampaignSaveV0 {
    campaign: Vec<u8>,
}

fn campaign_v0_to_v1(body: &[u8]) -> Result<Vec<u8>, String> {
    let old: CampaignSaveV0 = postcard::from_bytes(body).map_err(|e| e.to_string())?;
    let new = CampaignSave {
        campaign: old.campaign,
        battle: None,
        rules_state: None,
    };
    Ok(new.to_bytes())
}

/// A campaign save's body of version `from` as a body of
/// [`CAMPAIGN_SAVE_VERSION`], step by step.
pub fn migrate_campaign(from: u32, mut body: Vec<u8>) -> Result<Vec<u8>, MigrateError> {
    if from > CAMPAIGN_SAVE_VERSION {
        return Err(MigrateError::Newer {
            found: from,
            newest: CAMPAIGN_SAVE_VERSION,
        });
    }
    for version in from..CAMPAIGN_SAVE_VERSION {
        let step = CAMPAIGN_STEPS
            .get(version as usize)
            .ok_or(MigrateError::NoStep { from: version })?;
        body = step(&body).map_err(|reason| MigrateError::Step {
            from: version,
            reason,
        })?;
    }
    Ok(body)
}

impl Migrate for CampaignSave {
    fn migrate(from: u32, body: Vec<u8>) -> Result<Vec<u8>, MigrateError> {
        migrate_campaign(from, body)
    }
}

/// Why a campaign save did not load.
#[derive(Debug, Error)]
pub enum CampaignLoadError {
    #[error(transparent)]
    Save(#[from] SaveError),
    /// The compatibility check's refusal (Modding SDK §8), in its words.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Migrate(#[from] MigrateError),
    /// The campaign's snapshot does not restore: a faction or the map the
    /// content has not, or a snapshot of another version.
    #[error("cannot load: {0}")]
    Snapshot(#[from] SnapshotError),
}

/// A campaign save, loaded.
#[derive(Debug)]
pub struct LoadedCampaign {
    /// The campaign. Its registries (`world.regs()`) are the loaded
    /// content, with the placeholder unit appended when the save needs it:
    /// a battle of this campaign is made with them.
    pub world: CampaignWorld,
    /// The battle to go on with, under content that has not changed.
    pub battle: Option<CampaignBattle>,
    pub rules_state: Option<Vec<u8>>,
    /// What the person is told: the compatibility check's warnings, what
    /// was replaced or dropped, and a battle that was not continued.
    pub warnings: Vec<String>,
    /// The save had a battle in progress and the content has changed: the
    /// battle is gone and the campaign waits at its choice (the owner's
    /// decision 53).
    pub battle_dropped: bool,
}

/// Loads a campaign save on the loaded content.
///
/// 1. The file is a campaign's, and the compatibility check does not
///    refuse it ([`compat::check`]).
/// 2. An older body is migrated to [`CAMPAIGN_SAVE_VERSION`].
/// 3. Under the content that wrote it (the same content hash) the campaign
///    is restored exactly and its battle is kept. Under changed content
///    the restore is lenient (`CampaignWorld::restore_lenient`: units
///    become `il:missing_unit`, buildings and technologies are dropped, a
///    missing faction refuses) and a battle in progress is dropped, since
///    it could not go on truly under other rules.
pub fn load_campaign(
    file: &SaveFile,
    regs: &Arc<Registries>,
) -> Result<LoadedCampaign, CampaignLoadError> {
    let header = &file.header;
    if header.kind != SaveKind::Campaign {
        return Err(SaveError::Kind {
            found: header.kind,
            expected: SaveKind::Campaign,
        }
        .into());
    }
    let mut warnings = match compat::check(header, regs, CAMPAIGN_SAVE_VERSION) {
        Compat::Ok => Vec::new(),
        Compat::Warn(warnings) => warnings,
        Compat::Refuse(reason) => return Err(CampaignLoadError::Refused(reason)),
    };
    let body = migrate_campaign(header.schema_version, file.body.clone())?;
    let save = CampaignSave::from_bytes(&body)?;
    let changed = !crate::content_matches(header, regs);

    // A regiment whose unit is gone needs the placeholder to become; so
    // does one a save written after such a load names it for.
    let regs = if CampaignWorld::snapshot_needs_missing_unit(&save.campaign, regs)? {
        match regs.with_missing_unit() {
            Some(with) => Arc::new(with),
            None => Arc::clone(regs),
        }
    } else {
        Arc::clone(regs)
    };
    let (world, notes) = if changed {
        CampaignWorld::restore_lenient(&save.campaign, regs)?
    } else {
        (CampaignWorld::restore(&save.campaign, regs)?, Vec::new())
    };
    warnings.extend(describe(&notes));

    let battle_dropped = changed && save.battle.is_some();
    let battle = if changed { None } else { save.battle };
    if battle_dropped {
        warnings.push(
            "the battle in progress is not continued under changed content: the campaign waits at the battle's choice"
                .to_string(),
        );
    }
    if battle.is_some() && world.pending().is_none() {
        return Err(SaveError::Decode(
            "the save holds a battle and its campaign waits for none".to_string(),
        )
        .into());
    }
    Ok(LoadedCampaign {
        world,
        battle,
        rules_state: save.rules_state,
        warnings,
        battle_dropped,
    })
}

/// The notes of a lenient restore as sentences, one a Content ID and what
/// became of it, with how many.
fn describe(notes: &[RestoreNote]) -> Vec<String> {
    let mut counts: BTreeMap<&RestoreNote, u32> = BTreeMap::new();
    for note in notes {
        *counts.entry(note).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(note, n)| {
            let id = note.id();
            match note {
                RestoreNote::UnitReplaced(_) => format!(
                    "the content no longer has the unit `{id}`: {n} regiment(s) of it are now `{MISSING_UNIT}`"
                ),
                RestoreNote::GeneralReplaced(_) => format!(
                    "the content no longer has the general `{id}`: {n} army(ies) he led are led by a captain"
                ),
                RestoreNote::RecruitDropped(_) => format!(
                    "the content no longer has the unit `{id}`: {n} recruitment(s) of it are dropped"
                ),
                RestoreNote::BuildingDropped(_) => format!(
                    "the content no longer has the building `{id}`: dropped from {n} province(s)"
                ),
                RestoreNote::TechnologyDropped(_) => format!(
                    "the content no longer has the technology `{id}`: dropped from {n} faction(s)"
                ),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use il_core::{PlayerId, StateHash};
    use il_data::ContentId;
    use il_sim_battle::BattleSetup;
    use il_sim_campaign::{CampaignCommandKind, CampaignStart};

    use super::*;
    use crate::{Replay, decode};

    fn id(text: &str) -> ContentId {
        ContentId::new(text).expect("a content id")
    }

    /// The flagship, which has a campaign.
    fn regs() -> Arc<Registries> {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        Arc::clone(REGS.get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            Arc::new(il_data::load_roots(&[root.join("game")]).expect("the flagship loads"))
        }))
    }

    /// The flagship with a unit in Rome's roster, a building and a
    /// technology more, as a mod that has since been taken away gave them.
    fn richer() -> Arc<Registries> {
        let base = regs();
        let mut more = (*base).clone();
        let mut unit = base
            .units
            .get(base.units.lookup(&id("rome:hastati")).unwrap())
            .clone();
        unit.id = id("gone:spearmen");
        let unit = more.units.insert(unit).unwrap();
        // The factions again in their order, so that every handle stands,
        // with the unit in Rome's roster.
        let mut factions = il_data::Registry::new();
        for (_, faction) in base.factions.iter() {
            let mut faction = faction.clone();
            if faction.id == id("rome:rome") {
                faction.units.push(unit);
            }
            factions.insert(faction).unwrap();
        }
        more.factions = factions;
        let rome = base
            .factions
            .get(base.factions.lookup(&id("rome:rome")).unwrap());
        let mut building = base
            .buildings
            .iter()
            .map(|(_, b)| b)
            .filter(|b| b.level == 1 && b.prerequisites.is_empty())
            .filter(|b| b.cultures.is_empty() || b.cultures.contains(&rome.culture))
            .min_by_key(|b| b.cost)
            .expect("a first building Rome may build")
            .clone();
        building.id = id("gone:hall");
        building.chain = "gone_hall".to_string();
        more.buildings.insert(building).unwrap();
        let mut technology = base
            .technologies
            .iter()
            .map(|(_, t)| t)
            .find(|t| t.tree == rome.tech_tree && t.prerequisites.is_empty())
            .expect("a first technology of Rome's tree")
            .clone();
        technology.id = id("gone:lore");
        more.technologies.insert(technology).unwrap();
        more.mods.push(il_data::ModInfo {
            id: "gone".to_string(),
            version: "1.2.0".to_string(),
            dependencies: vec!["rome".to_string()],
        });
        // Other content is another hash.
        more.content_registry_hash ^= 1;
        Arc::new(more)
    }

    fn campaign(regs: &Arc<Registries>, turns: u32) -> CampaignWorld {
        let start = CampaignStart {
            map: id("rome:mediterranean"),
            seed: 7,
            humans: vec![id("rome:rome")],
        };
        let mut world = CampaignWorld::new(&start, regs.clone()).expect("the campaign starts");
        let rome = world.factions().iter().find(|f| f.human).unwrap().id;
        for _ in 0..turns {
            let command = world.command(rome, CampaignCommandKind::EndTurn);
            world.apply(&command).expect("a turn ends");
            assert!(world.pending().is_none(), "no battle in a quiet opening");
        }
        world
    }

    fn file_of(world: &CampaignWorld, save: &CampaignSave) -> SaveFile {
        decode(&save.encode(world)).expect("what was encoded decodes")
    }

    fn a_battle() -> CampaignBattle {
        let setup: BattleSetup =
            serde_json::from_str(r#"{ "map_id": "rome:test_field", "seed": 1, "sides": [] }"#)
                .unwrap();
        CampaignBattle {
            save: BattleSave {
                snapshot: vec![1, 2, 3],
                replay: Replay {
                    setup,
                    commands: vec![],
                    ai_commands: vec![],
                    hashes: vec![StateHash(1), StateHash(2)],
                    checkpoints: vec![],
                    ended_tick: None,
                },
                script: vec![],
                local_player: PlayerId(0),
                scenario_stem: "battle_1".into(),
            },
            faction: FactionId(0),
        }
    }

    /// The Done when's round trip: the campaign of a save is the campaign
    /// that was saved, hash for hash, and goes on alike.
    #[test]
    fn a_campaign_save_round_trips_with_its_hash() {
        let regs = regs();
        let mut world = campaign(&regs, 3);
        let save = CampaignSave::of(&world, None);
        let file = file_of(&world, &save);
        assert_eq!(file.header.kind, SaveKind::Campaign);
        assert_eq!(file.header.schema_version, CAMPAIGN_SAVE_VERSION);
        assert_eq!(file.header.turn, Some(world.turn().0));
        assert_eq!(file.header.tick, None);
        assert_eq!(
            file.header.summary,
            format!("rome:mediterranean, rome:rome, turn {}", world.turn().0)
        );
        assert_eq!(CampaignSave::from_bytes(&file.body).unwrap(), save);

        let loaded = load_campaign(&file, &regs).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert!(loaded.battle.is_none() && !loaded.battle_dropped);
        assert_eq!(loaded.world.hash(), world.hash());
        // Both play the same next turn.
        let mut back = loaded.world;
        for w in [&mut world, &mut back] {
            let rome = w.factions().iter().find(|f| f.human).unwrap().id;
            let command = w.command(rome, CampaignCommandKind::EndTurn);
            w.apply(&command).unwrap();
        }
        assert_eq!(back.hash(), world.hash());
    }

    /// The Done when's fixture: a body of version 0, which no build wrote,
    /// is carried over by the chain and loads.
    #[test]
    fn a_version_0_fixture_migrates_and_loads() {
        let regs = regs();
        let world = campaign(&regs, 2);
        let v0 = postcard::to_allocvec(&CampaignSaveV0 {
            campaign: world.snapshot(),
        })
        .unwrap();
        let mut header = CampaignSave::of(&world, None).header(&world);
        header.schema_version = 0;
        // As it is, a version-0 body is no version-1 body.
        assert_ne!(v0, CampaignSave::of(&world, None).to_bytes());
        let migrated = <CampaignSave as Migrate>::migrate(0, v0.clone()).unwrap();
        assert_eq!(
            CampaignSave::from_bytes(&migrated).unwrap(),
            CampaignSave::of(&world, None)
        );
        let file = SaveFile { header, body: v0 };
        let loaded = load_campaign(&file, &regs).unwrap();
        assert_eq!(loaded.world.hash(), world.hash());
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);

        // The chain's edges: nothing to do, a version from the future, a
        // body that is not what its version says.
        let now = CampaignSave::of(&world, None).to_bytes();
        assert_eq!(
            migrate_campaign(CAMPAIGN_SAVE_VERSION, now.clone()).unwrap(),
            now
        );
        assert!(matches!(
            migrate_campaign(CAMPAIGN_SAVE_VERSION + 1, now),
            Err(MigrateError::Newer { .. })
        ));
        assert!(matches!(
            migrate_campaign(0, vec![0xff, 0xff, 0xff]),
            Err(MigrateError::Step { from: 0, .. })
        ));
        assert_eq!(CAMPAIGN_STEPS.len() as u32, CAMPAIGN_SAVE_VERSION);
    }

    /// Modding SDK §8, row 4: a mod of the save is gone and nothing needs
    /// it. Its units become the placeholder, its buildings and
    /// technologies are dropped, and the campaign goes on.
    #[test]
    fn a_save_of_a_mod_that_is_gone_loads_with_its_content_replaced_or_dropped() {
        let more = richer();
        let mut world = campaign(&more, 0);
        let regs_now = regs();
        let rome = world.factions().iter().find(|f| f.human).unwrap().id;
        // Rome uses what the mod gave: it recruits the unit, builds the
        // building and researches the technology in its capital.
        let latium = world.province_of("latium").expect("Rome's capital");
        for kind in [
            CampaignCommandKind::Recruit {
                province: latium,
                unit: more.units.lookup(&id("gone:spearmen")).unwrap(),
            },
            CampaignCommandKind::Build {
                province: latium,
                building: more.buildings.lookup(&id("gone:hall")).unwrap(),
            },
            CampaignCommandKind::Research {
                tech: more.technologies.lookup(&id("gone:lore")).unwrap(),
            },
            CampaignCommandKind::EndTurn,
            CampaignCommandKind::EndTurn,
        ] {
            let name = kind.name();
            let command = world.command(rome, kind);
            if let Err(rejected) = world.apply(&command) {
                panic!("{name}: {:?}", rejected.reason);
            }
        }
        assert!(world.pending().is_none());
        let spearmen = |world: &CampaignWorld, unit: &str| {
            world
                .view(il_sim_campaign::Viewer::Debug)
                .armies
                .iter()
                .flat_map(|a| a.regiments.clone())
                .filter(|r| r.unit.as_str() == unit)
                .count()
        };
        assert_eq!(
            spearmen(&world, "gone:spearmen"),
            1,
            "the recruits have joined"
        );
        let save = CampaignSave::of(&world, Some(a_battle()));
        let file = file_of(&world, &save);

        let loaded = load_campaign(&file, &regs_now).unwrap();
        let text = loaded.warnings.join("\n");
        assert!(text.contains("\"gone\" 1.2.0 is not enabled"), "{text}");
        assert!(
            text.contains(
                "the unit `gone:spearmen`: 1 regiment(s) of it are now `il:missing_unit`"
            ),
            "{text}"
        );
        assert!(
            text.contains("the building `gone:hall`: dropped from"),
            "{text}"
        );
        assert!(
            text.contains("the technology `gone:lore`: dropped from"),
            "{text}"
        );
        // The battle that was in progress is not continued.
        assert!(loaded.battle_dropped && loaded.battle.is_none());
        assert!(
            text.contains("the battle in progress is not continued"),
            "{text}"
        );
        // The placeholder is in the campaign's registries and nowhere in
        // the game's.
        assert!(loaded.world.regs().missing_unit().is_some());
        assert!(regs_now.missing_unit().is_none());
        assert_eq!(spearmen(&loaded.world, MISSING_UNIT), 1);
        assert_eq!(spearmen(&loaded.world, "gone:spearmen"), 0);

        // Saved again and loaded again: the placeholder is named by the
        // save and found for it.
        let mut world = loaded.world;
        let command = world.command(rome, CampaignCommandKind::EndTurn);
        world.apply(&command).unwrap();
        let again = file_of(&world, &CampaignSave::of(&world, None));
        let back = load_campaign(&again, &regs_now).unwrap();
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        assert_eq!(back.world.hash(), world.hash());
    }

    /// The owner's decision 53 on its own: the same mods, other files.
    #[test]
    fn changed_files_warn_and_drop_the_battle_and_unchanged_ones_keep_it() {
        let regs = regs();
        let world = campaign(&regs, 1);
        let save = CampaignSave::of(&world, Some(a_battle()));
        let mut file = file_of(&world, &save);
        // Unchanged content: the battle is the caller's to go on with, and
        // a campaign that waits for none cannot hold one.
        assert!(matches!(
            load_campaign(&file, &regs),
            Err(CampaignLoadError::Save(SaveError::Decode(_)))
        ));
        file.header.content_registry_hash ^= 1;
        let loaded = load_campaign(&file, &regs).unwrap();
        assert!(loaded.battle_dropped && loaded.battle.is_none());
        assert_eq!(loaded.world.hash(), world.hash());
        assert_eq!(
            loaded.warnings,
            vec![
                "the game's files have changed since the save was written".to_string(),
                "the battle in progress is not continued under changed content: the campaign waits at the battle's choice"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn what_is_no_campaign_save_or_is_refused_does_not_load() {
        let regs = regs();
        let world = campaign(&regs, 0);
        let save = CampaignSave::of(&world, None);
        let mut file = file_of(&world, &save);
        file.header.kind = SaveKind::Battle;
        assert!(matches!(
            load_campaign(&file, &regs),
            Err(CampaignLoadError::Save(SaveError::Kind { .. }))
        ));
        let mut file = file_of(&world, &save);
        file.header.schema_version = CAMPAIGN_SAVE_VERSION + 1;
        let refused = load_campaign(&file, &regs).unwrap_err();
        assert!(
            matches!(refused, CampaignLoadError::Refused(_)),
            "{refused}"
        );
        assert!(
            refused
                .to_string()
                .starts_with("cannot load: the save's format is version 2")
        );
        // A mod of the save that an enabled mod depends on (row 5).
        let mut file = file_of(&world, &save);
        file.header.mods.push(("rome_base".into(), "0.9.0".into()));
        let mut needy = (*regs).clone();
        needy.mods[0].dependencies.push("rome_base".into());
        let refused = load_campaign(&file, &Arc::new(needy)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!(
                "cannot load: save requires \"rome_base\" 0.9.0 (dependency of \"{}\")",
                regs.mods[0].id
            )
        );
    }
}
