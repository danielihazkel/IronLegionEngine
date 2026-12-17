//! T5-020: the campaign world's skeleton on the flagship's start.
//!
//! A turn ends with a hash that is checked in here; a snapshot restores to
//! the same world and the two play the same ten turns; a command given
//! out of its phase is refused with its reason and changes nothing; a
//! faction's view holds its own things and no other faction's.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use il_core::{ArmyId, BattleId, FactionId, ProvinceId, StateHash, Turn};
use il_data::{ContentId, Registries};
use il_sim_campaign::{
    AutoResolveMode, CAMPAIGN_SNAPSHOT_VERSION, CampaignCommandKind, CampaignEvent, CampaignStart,
    CampaignWorld, DiplomacyAction, RejectReason, Relation, SetupError, SnapshotError, TurnPhase,
    Viewer, Waiting,
};

/// The hash of the flagship's campaign, seed 1, the engine playing every
/// faction, after one `end_turn`. It moves whenever a step of the turn is
/// built or the flagship's start changes; say which in the commit.
const AFTER_ONE_TURN: u64 = 0x37f5_bf9c_5e35_fea2;

fn flagship() -> Arc<Registries> {
    static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
    Arc::clone(REGS.get_or_init(|| {
        let game = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
        Arc::new(il_data::load_roots(&[game]).expect("the flagship loads"))
    }))
}

fn id(text: &str) -> ContentId {
    ContentId::new(text).expect("a content id")
}

fn start(humans: &[&str]) -> CampaignStart {
    CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: humans.iter().map(|h| id(h)).collect(),
    }
}

/// The flagship's campaign with the engine's factions giving no orders:
/// the skeleton of a turn, one rule at a time.
fn world(humans: &[&str]) -> CampaignWorld {
    let mut world = playing(humans);
    world.set_engine_idle(true);
    world
}

/// The same with the engine's factions playing.
fn playing(humans: &[&str]) -> CampaignWorld {
    CampaignWorld::new(&start(humans), flagship()).expect("the flagship's campaign starts")
}

#[test]
fn the_flagship_start_is_what_its_map_says() {
    let w = world(&[]);
    let names: Vec<&str> = w
        .factions()
        .iter()
        .map(|f| w.faction_content(f.id).as_str())
        .collect();
    assert_eq!(
        names,
        ["rome:rome", "greece:greece", "persia:persia", "rome:rebels"]
    );
    assert!(w.factions()[3].rebels && !w.factions()[0].rebels);
    assert_eq!(w.provinces().len(), 20);
    let owned: Vec<usize> = (0..4).map(|f| w.provinces_of(FactionId(f))).collect();
    assert_eq!(owned, [3, 3, 3, 11]);
    assert_eq!(w.factions()[0].treasury, 2000);
    assert_eq!(w.factions()[3].treasury, 0);

    let armies: Vec<_> = w.armies().collect();
    assert_eq!(armies.len(), 3, "one army a power");
    for (i, army) in armies.iter().enumerate() {
        assert_eq!(army.id, ArmyId(i as u16));
        assert_eq!(army.faction, FactionId(i as u8));
        assert_eq!(army.regiments.len(), 4);
        assert_eq!(
            w.provinces()[usize::from(army.province.0)].owner,
            army.faction
        );
    }
    // Regiment numbers run on across the armies.
    assert_eq!(armies[2].regiments[3].id, 11);

    // The rebels fight everyone; the powers start at peace.
    let rebels = FactionId(3);
    for power in 0..3 {
        assert_eq!(w.relations().state(rebels, FactionId(power)), Relation::War);
        assert!(w.relations().hostile(FactionId(power), rebels));
    }
    assert_eq!(
        w.relations().state(FactionId(0), FactionId(1)),
        Relation::Peace
    );

    let latium = w.province_of("latium").expect("Latium is on the map");
    let province = &w.provinces()[usize::from(latium.0)];
    assert_eq!(province.owner, FactionId(0));
    assert_eq!(province.tax_level, 1, "campaign.tax_default_level");
    assert_eq!(province.buildings.len(), 1, "Rome starts with its barracks");

    assert_eq!((w.turn(), w.phase()), (Turn(0), TurnPhase::PlayerPhase));
    assert_eq!(
        w.waiting(),
        Waiting::Nothing,
        "the engine plays every faction"
    );
    assert_eq!(w.season_and_year(), (0, -280));
}

#[test]
fn a_turn_ends_with_its_golden_hash() {
    let mut w = world(&[]);
    let before = w.hash();
    let out = w.end_turn();
    assert_eq!(w.turn(), Turn(1));
    assert_eq!(w.phase(), TurnPhase::PlayerPhase);
    assert_eq!(out.waiting, Waiting::Nothing);
    let [
        CampaignEvent::TurnEnded {
            turn: Turn(0),
            hash,
        },
        CampaignEvent::TurnStarted { turn: Turn(1) },
    ] = out.events[..]
    else {
        panic!("a quiet turn ends and the next starts: {:?}", out.events);
    };
    assert_ne!(hash, before);
    assert_ne!(w.hash(), before);
    assert_eq!(
        w.hash(),
        StateHash(AFTER_ONE_TURN),
        "the campaign's hash after one turn moved: {}",
        w.hash()
    );
    // The same start gives the same hash, and another seed another.
    let mut again = world(&[]);
    again.end_turn();
    assert_eq!(again.hash(), w.hash());
    let mut other = CampaignWorld::new(
        &CampaignStart {
            seed: 2,
            ..start(&[])
        },
        flagship(),
    )
    .unwrap();
    other.end_turn();
    assert_ne!(other.hash(), w.hash());
    // Four turns are a year.
    for _ in 0..3 {
        w.end_turn();
    }
    assert_eq!(w.season_and_year(), (0, -279));
}

#[test]
fn a_snapshot_restores_the_world_and_ten_turns_match() {
    let mut w = world(&["rome:rome"]);
    let rome = FactionId(0);
    let latium = w.province_of("latium").unwrap();
    let tax = w.command(
        rome,
        CampaignCommandKind::SetTax {
            province: latium,
            level: 2,
        },
    );
    w.apply(&tax).expect("Rome sets its own tax");
    w.end_turn();
    w.end_turn();
    // Mid-phase too: a command given, the turn not ended.
    let tax = w.command(
        rome,
        CampaignCommandKind::SetTax {
            province: latium,
            level: 0,
        },
    );
    w.apply(&tax).unwrap();

    let bytes = w.snapshot();
    let mut restored = CampaignWorld::restore(&bytes, flagship()).expect("it restores");
    assert_eq!(restored.hash(), w.hash());
    assert_eq!(
        restored.snapshot(),
        bytes,
        "a restored world snapshots to the same bytes"
    );
    assert_eq!(restored.view(Viewer::Debug), w.view(Viewer::Debug));
    for turn in 0..10 {
        let (a, b) = (w.end_turn(), restored.end_turn());
        assert_eq!(a, b, "turn {turn}");
        assert_eq!(restored.hash(), w.hash(), "turn {turn}");
    }
    assert_eq!(w.turn(), Turn(12));

    // What is not a snapshot of this version says so.
    let mut old = bytes.clone();
    old[0] = old[0].wrapping_add(1);
    assert_eq!(
        CampaignWorld::restore(&old, flagship()).err(),
        Some(SnapshotError::Version {
            found: CAMPAIGN_SNAPSHOT_VERSION + 1,
            expected: CAMPAIGN_SNAPSHOT_VERSION
        })
    );
    assert!(matches!(
        CampaignWorld::restore(&bytes[..bytes.len() / 2], flagship()),
        Err(SnapshotError::Decode(_))
    ));
}

#[test]
fn a_command_out_of_its_phase_is_refused_with_the_reason() {
    let mut w = world(&["rome:rome", "greece:greece"]);
    let (rome, greece, persia) = (FactionId(0), FactionId(1), FactionId(2));
    assert_eq!(w.waiting(), Waiting::Orders(vec![rome, greece]));
    let latium = w.province_of("latium").unwrap();
    let attica = w.province_of("attica").unwrap();
    let set_tax = |province, level| CampaignCommandKind::SetTax { province, level };
    let refused = |w: &mut CampaignWorld, faction, kind| {
        let before = w.hash();
        let command = w.command(faction, kind);
        let rejection = w.apply(&command).expect_err("refused");
        assert_eq!(rejection.command, command);
        assert_eq!(w.hash(), before, "a refused command changes nothing");
        rejection.reason
    };

    // The engine's faction is given no command from outside.
    assert_eq!(
        refused(&mut w, persia, set_tax(latium, 0)),
        RejectReason::NotYourPhase
    );
    assert_eq!(
        refused(&mut w, FactionId(9), CampaignCommandKind::EndTurn),
        RejectReason::UnknownFaction
    );

    // Rome ends its turn: the turn waits for Greece, and Rome's phase is over.
    let end = w.command(rome, CampaignCommandKind::EndTurn);
    let out = w.apply(&end).expect("Rome ends its turn");
    assert!(out.events.is_empty());
    assert_eq!(out.waiting, Waiting::Orders(vec![greece]));
    assert_eq!(w.turn(), Turn(0));
    let reason = refused(&mut w, rome, set_tax(latium, 2));
    assert_eq!(reason, RejectReason::NotYourPhase);
    assert_eq!(reason.name(), "not_your_phase");
    assert_eq!(
        refused(&mut w, rome, CampaignCommandKind::EndTurn),
        RejectReason::NotYourPhase
    );

    // Greece's own checks, each with its reason.
    assert_eq!(
        refused(&mut w, greece, set_tax(latium, 0)),
        RejectReason::NotYourProvince
    );
    assert_eq!(
        refused(&mut w, greece, set_tax(ProvinceId(99), 0)),
        RejectReason::UnknownProvince
    );
    assert_eq!(
        refused(&mut w, greece, set_tax(attica, 3)),
        RejectReason::BadTaxLevel
    );
    let stale = il_sim_campaign::CampaignCommand {
        faction: greece,
        seq: 7,
        kind: set_tax(attica, 0),
    };
    assert_eq!(
        w.apply(&stale).unwrap_err().reason,
        RejectReason::OutOfSequence
    );
    let march = |army| CampaignCommandKind::MoveArmy {
        army,
        path: vec![attica],
    };
    assert_eq!(
        refused(&mut w, greece, march(ArmyId(0))),
        RejectReason::NotYourArmy
    );
    assert_eq!(
        refused(&mut w, greece, march(ArmyId(40))),
        RejectReason::UnknownArmy
    );
    // Its own army stands in Attica: no edge leads from there to itself.
    assert_eq!(
        refused(&mut w, greece, march(ArmyId(1))),
        RejectReason::PathNotConnected
    );
    let answer = CampaignCommandKind::AutoResolve {
        battle: BattleId::new(0, 0),
        mode: AutoResolveMode::Statistical,
    };
    assert_eq!(
        refused(&mut w, greece, answer),
        RejectReason::NoBattlePending
    );
    let to = |target| CampaignCommandKind::Diplomacy {
        target,
        action: DiplomacyAction::ProposeTrade,
        gold: 0,
    };
    assert_eq!(refused(&mut w, greece, to(greece)), RejectReason::BadTarget);
    assert_eq!(
        refused(&mut w, greece, to(FactionId(3))),
        RejectReason::BadTarget
    );
    // Peace is proposed from a war; the two are at peace.
    let peace = CampaignCommandKind::Diplomacy {
        target: rome,
        action: DiplomacyAction::ProposePeace,
        gold: 0,
    };
    assert_eq!(refused(&mut w, greece, peace), RejectReason::BadDiplomacy);

    // A command in its phase is carried out at once.
    let tax = w.command(greece, set_tax(attica, 0));
    assert_eq!(tax.seq, 0, "refused commands used no sequence number");
    w.apply(&tax).expect("Greece sets its own tax");
    assert_eq!(w.provinces()[usize::from(attica.0)].tax_level, 0);
    assert_eq!(w.command(greece, CampaignCommandKind::EndTurn).seq, 1);

    // The last faction waited for ends its turn, and the turn plays on.
    let end = w.command(greece, CampaignCommandKind::EndTurn);
    let out = w.apply(&end).unwrap();
    assert_eq!(out.events.len(), 2);
    assert_eq!(w.turn(), Turn(1));
    assert_eq!(out.waiting, Waiting::Orders(vec![rome, greece]));
}

#[test]
fn a_start_that_cannot_be_played_is_refused_by_name() {
    let refused = |start: CampaignStart| CampaignWorld::new(&start, flagship()).unwrap_err();
    assert_eq!(
        refused(CampaignStart {
            map: id("rome:atlantis"),
            ..start(&[])
        }),
        SetupError::UnknownMap(id("rome:atlantis"))
    );
    assert_eq!(
        refused(start(&["rome:rebels"])),
        SetupError::HumanIsRebels(id("rome:rebels"))
    );
    assert_eq!(
        refused(start(&["rome:carthage"])),
        SetupError::HumanNotInCampaign(id("rome:carthage"))
    );
    assert_eq!(
        refused(start(&["rome:rome", "rome:rome"])),
        SetupError::HumanTwice(id("rome:rome"))
    );
}

#[test]
fn a_faction_sees_its_own_things_and_no_other_factions() {
    let w = world(&["rome:rome"]);
    let rome = FactionId(0);
    let fair = w.view(Viewer::Faction(rome));
    let debug = w.view(Viewer::Debug);
    assert!(fair.fair && !debug.fair);
    assert_eq!(fair.viewer, Some(rome));
    assert_eq!((fair.turn, fair.season, fair.year), (Turn(0), 0, -280));
    assert_eq!(fair.waiting, Waiting::Orders(vec![rome]));

    // Everyone knows the map and who owns what.
    assert_eq!(fair.provinces.len(), 20);
    assert_eq!(fair.factions.len(), 4);
    assert_eq!(fair.factions[1].provinces, 3);
    for (mine, all) in fair.provinces.iter().zip(&debug.provinces) {
        assert_eq!(
            (mine.id, &mine.name, mine.owner),
            (all.id, &all.name, all.owner)
        );
        assert_eq!(mine.own.is_some(), mine.owner == rome, "{}", mine.name);
        assert!(all.own.is_some());
    }
    for faction in &fair.factions {
        assert_eq!(faction.own.is_some(), faction.id == rome);
    }
    assert_eq!(fair.factions[0].own.as_ref().unwrap().treasury, 2000);

    // Rome's own army is seen in full; the others stand far from its
    // provinces and are not seen at all.
    assert_eq!(debug.armies.len(), 3);
    assert!(debug.armies.iter().all(|a| a.own.is_some()));
    assert_eq!(fair.armies.len(), 1);
    assert_eq!(fair.armies[0].faction, rome);
    assert!(fair.armies[0].own.is_some());
    assert_eq!(fair.armies[0].regiments.len(), 4);

    // Every pair's state is known; an attitude only by its two.
    assert_eq!(fair.relations.len(), 6);
    for pair in &fair.relations {
        let party = pair.a == rome || pair.b == rome;
        assert_eq!(pair.attitude_ab.is_some(), party);
        assert_eq!(pair.attitude_ba.is_some(), party);
    }
    assert!(debug.relations.iter().all(|p| p.attitude_ab.is_some()));

    // What a faction sees is its own and its allies' provinces and those
    // next to them.
    let greece = w.view(Viewer::Faction(FactionId(1)));
    assert_eq!(greece.armies.len(), 1);
    assert!(w.sees_province(FactionId(1), w.province_of("epirus").unwrap()));
    assert!(!w.sees_province(FactionId(1), w.province_of("latium").unwrap()));

    // The view says of each province whether the viewer sees into it
    // (T5-050: the window dims the others): Rome its own three and the
    // three next to them, the debug view all, and no army is listed where
    // the viewer does not see.
    let lit: Vec<&str> = fair
        .provinces
        .iter()
        .filter(|p| p.in_sight)
        .map(|p| p.name.as_str())
        .collect();
    let mut expected = vec![
        "latium",
        "etruria",
        "campania",
        "cisalpina",
        "samnium",
        "apulia",
    ];
    expected.sort_unstable();
    let mut sorted = lit.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, expected);
    for p in &fair.provinces {
        assert_eq!(p.in_sight, w.sees_province(rome, p.id), "{}", p.name);
    }
    assert!(debug.provinces.iter().all(|p| p.in_sight));
    for view in [&fair, &greece] {
        for army in &view.armies {
            assert!(view.provinces[usize::from(army.province.0)].in_sight);
        }
    }
}
