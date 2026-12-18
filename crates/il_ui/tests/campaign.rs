//! The campaign's panels drawn headless with a filled model (T5-051): the
//! widgets a view gives, what a click on one returns, and what is left
//! out of another faction's province. The clicks of a whole turn are
//! `crates/il_app/tests/script.rs`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use glam::Vec2;
use il_data::{ContentId, Registries};
use il_sim_campaign::{
    CampaignCommandKind, CampaignStart, CampaignView, CampaignWorld, DiplomacyAction, Viewer,
};
use il_ui::widgets::{Value, WidgetRecord};
use il_ui::{
    AffairsState, CampaignScreen, diplomacy_screen, idle_notes, overview_screen, research_screen,
};
use il_ui::{
    BattleChoice, BattleChoiceModel, Button, CampaignAction, CampaignModel, DefeatModel, EndAction,
    Injected, InputState, LoadAction, LogLine, NewCampaignAction, NewCampaignCatalog,
    NewCampaignState, PauseAction, PauseModel, SaveDialogAction, SaveDialogModel, SaveDialogState,
    SaveEntry, SimulatingModel, UiContext, VictoryModel, army_panel, battle_choice,
    campaign_ai_overlay, campaign_top_bar, defeat_screen, end_turn_panel, inject, load_screen,
    new_campaign_screen, pause_menu, province_panel, save_dialog, simulating, turn_log,
    victory_screen,
};
use il_ui::{
    LoadingModel, ReportGroup, TurnReport, loading_screen, proposals_to, report_is_due, turn_report,
};

fn regs() -> Arc<Registries> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game");
    Arc::new(il_data::load_roots(&[root]).unwrap_or_else(|e| panic!("{e}")))
}

fn world(regs: &Arc<Registries>) -> CampaignWorld {
    let id = |text: &str| ContentId::new(text).unwrap();
    let start = CampaignStart {
        map: id("rome:mediterranean"),
        seed: 1,
        humans: vec![id("rome:rome")],
    };
    CampaignWorld::new(&start, regs.clone()).expect("the flagship's campaign starts")
}

struct Drawn {
    widgets: Vec<WidgetRecord>,
    actions: Vec<CampaignAction>,
}

impl Drawn {
    fn find(&self, id: &str) -> &WidgetRecord {
        self.widgets
            .iter()
            .find(|w| w.id == id)
            .unwrap_or_else(|| panic!("no widget `{id}`"))
    }

    fn has(&self, id: &str) -> bool {
        self.widgets.iter().any(|w| w.id == id)
    }
}

/// Every panel over `model`, in a frame of 1280 by 800.
fn frame(ui: &mut UiContext, model: &CampaignModel<'_>) -> Drawn {
    let mut actions = Vec::new();
    let mut out = ui.run(None, |ctx| {
        actions.extend(campaign_top_bar(ctx, model));
        actions.extend(province_panel(ctx, model));
        actions.extend(army_panel(ctx, model));
        actions.extend(end_turn_panel(ctx, model));
        turn_log(ctx, model);
    });
    // No renderer applies the font texture here (epaint asserts otherwise).
    out.textures_delta.clear();
    Drawn {
        widgets: ui.widgets().to_vec(),
        actions,
    }
}

/// Draws until the panels are laid out, then clicks the widget `id` as a
/// pointer does and returns what the panels reported.
fn click(model: &CampaignModel<'_>, id: &str) -> Vec<CampaignAction> {
    let mut ui = UiContext::headless((1280, 800), 1.0);
    let mut input = InputState::new();
    for _ in 0..3 {
        frame(&mut ui, model);
    }
    let drawn = frame(&mut ui, model);
    let at = drawn.find(id).clip.center();
    let scale = ui.ctx().pixels_per_point();
    let mut actions = Vec::new();
    for event in [
        Injected::Move(Vec2::new(at.x * scale, at.y * scale)),
        Injected::Button {
            button: Button::Left,
            pressed: true,
        },
        Injected::Button {
            button: Button::Left,
            pressed: false,
        },
    ] {
        inject(&mut ui, &mut input, event);
        actions.extend(frame(&mut ui, model).actions);
    }
    actions.extend(frame(&mut ui, model).actions);
    actions
}

fn model<'a>(
    view: &'a CampaignView,
    world: &'a CampaignWorld,
    regs: &'a Registries,
    province: &str,
    split: &'a BTreeSet<u32>,
    log: &'a [LogLine],
) -> CampaignModel<'a> {
    let province = world.province_of(province).expect("the province");
    CampaignModel {
        view,
        map: world.map(),
        regs,
        province: Some(province),
        army: view
            .armies
            .iter()
            .find(|a| a.province == province)
            .map(|a| a.id),
        split,
        log,
        marching: false,
        report: false,
        busy: false,
    }
}

#[test]
fn an_own_province_shows_its_controls_and_a_click_is_its_command() {
    let regs = regs();
    let world = world(&regs);
    let rome = world
        .faction_of(&ContentId::new("rome:rome").unwrap())
        .unwrap();
    let view = world.view(Viewer::Faction(rome));
    let split = BTreeSet::new();
    let log = [LogLine::new(0, "il.campaign.log.end_turn")];
    let m = model(&view, &world, &regs, "latium", &split, &log);
    let latium = m.province.unwrap();

    let mut ui = UiContext::headless((1280, 800), 1.0);
    frame(&mut ui, &m);
    let drawn = frame(&mut ui, &m);
    assert!(drawn.actions.is_empty(), "no click without a pointer");
    assert_eq!(
        drawn.find("campaign_top.treasury").text.as_deref(),
        Some("Treasury 2000")
    );
    assert_eq!(
        drawn.find("campaign_province.tax.1").value,
        Value::Bool(true)
    );
    assert_eq!(
        drawn.find("campaign_province.tax.0").value,
        Value::Bool(false)
    );
    let own = view.provinces[usize::from(latium.0)].own.as_ref().unwrap();
    for building in &own.buildable {
        assert!(
            drawn
                .find(&format!("campaign_province.build.{building}"))
                .enabled
        );
    }
    for unit in &own.recruit_pool {
        assert!(drawn.has(&format!("campaign_province.recruit.{unit}")));
    }
    assert!(
        !drawn.has("campaign_province.cancel_build"),
        "nothing is ordered yet"
    );
    assert!(drawn.find("campaign_turn.end_turn").enabled);
    assert!(
        !drawn.find("campaign_army.split").enabled,
        "no regiment is ticked"
    );
    assert_eq!(
        drawn.find("campaign_log.line.0").key.as_deref(),
        Some("il.campaign.log.end_turn")
    );

    assert_eq!(
        click(&m, "campaign_turn.end_turn"),
        [CampaignAction::EndTurn]
    );
    assert_eq!(
        click(&m, "campaign_province.tax.2"),
        [CampaignAction::SetTax {
            province: latium,
            level: 2
        }]
    );
    assert_eq!(
        click(&m, "campaign_province.build.rome:farm_1"),
        [CampaignAction::Build {
            province: latium,
            building: ContentId::new("rome:farm_1").unwrap()
        }]
    );
    assert_eq!(
        click(&m, "campaign_province.recruit.rome:velites"),
        [CampaignAction::Recruit {
            province: latium,
            unit: ContentId::new("rome:velites").unwrap()
        }]
    );
    let army = m.army.unwrap();
    assert_eq!(
        click(&m, "campaign_army.regiment.1.disband"),
        [CampaignAction::Disband { army, regiment: 1 }]
    );
    assert_eq!(
        click(&m, "campaign_army.regiment.2.split"),
        [CampaignAction::ToggleSplit(2)]
    );
    // With a regiment ticked the split is offered.
    let ticked = BTreeSet::from([2]);
    let with = CampaignModel {
        split: &ticked,
        ..model(&view, &world, &regs, "latium", &ticked, &log)
    };
    assert_eq!(
        click(&with, "campaign_army.split"),
        [CampaignAction::Split { army }]
    );
}

#[test]
fn a_turn_being_played_takes_no_order() {
    let regs = regs();
    let world = world(&regs);
    let rome = world
        .faction_of(&ContentId::new("rome:rome").unwrap())
        .unwrap();
    let view = world.view(Viewer::Faction(rome));
    let split = BTreeSet::new();
    let busy = CampaignModel {
        busy: true,
        ..model(&view, &world, &regs, "latium", &split, &[])
    };
    let mut ui = UiContext::headless((1280, 800), 1.0);
    frame(&mut ui, &busy);
    let drawn = frame(&mut ui, &busy);
    assert!(!drawn.find("campaign_turn.end_turn").enabled);
    assert!(!drawn.find("campaign_province.build.rome:farm_1").enabled);
    assert!(!drawn.find("campaign_province.recruit.rome:velites").enabled);
    assert_eq!(
        drawn.find("campaign_turn.phase").key.as_deref(),
        Some("il.campaign.phase.resolving")
    );
    assert!(drawn.has("campaign_log.none"), "an empty log says so");
}

#[test]
fn another_factions_province_shows_what_everyone_knows() {
    let regs = regs();
    let world = world(&regs);
    let rome = world
        .faction_of(&ContentId::new("rome:rome").unwrap())
        .unwrap();
    let view = world.view(Viewer::Faction(rome));
    let split = BTreeSet::new();
    let m = model(&view, &world, &regs, "attica", &split, &[]);
    let mut ui = UiContext::headless((1280, 800), 1.0);
    frame(&mut ui, &m);
    let drawn = frame(&mut ui, &m);
    assert_eq!(
        drawn.find("campaign_province.name").text.as_deref(),
        Some("Attica")
    );
    assert!(drawn.has("campaign_province.owner") && drawn.has("campaign_province.terrain"));
    for hidden in [
        "population",
        "order",
        "income",
        "tax.0",
        "buildings",
        "recruitment",
    ] {
        assert!(
            !drawn.has(&format!("campaign_province.{hidden}")),
            "{hidden} is the owner's to know"
        );
    }
    // Attica is out of Rome's sight at the start: no army is listed.
    assert!(
        !drawn
            .widgets
            .iter()
            .any(|w| w.id.starts_with("campaign_army"))
    );
    // No province selected: no province panel at all.
    let none = CampaignModel {
        province: None,
        army: None,
        ..m
    };
    frame(&mut ui, &none);
    let drawn = frame(&mut ui, &none);
    assert!(
        !drawn
            .widgets
            .iter()
            .any(|w| w.id.starts_with("campaign_province"))
    );
    assert!(drawn.has("campaign_turn.end_turn") && drawn.has("campaign_top.date"));
}

#[test]
fn a_log_line_is_rendered_through_the_locale() {
    let regs = regs();
    let line = LogLine::new(3, "il.campaign.log.build")
        .key("building", "rome.buildings.farm_1.name")
        .key("province", "rome.provinces.latium.name");
    assert_eq!(line.render(&regs.locale), "Ordered Farms in Latium");
    regs.locale.set_show_keys(true);
    assert_eq!(line.render(&regs.locale), "il.campaign.log.build");
    regs.locale.set_show_keys(false);
    let refused = LogLine::new(3, "il.campaign.refused.other").text("reason", "bad_gold");
    assert_eq!(refused.render(&regs.locale), "Refused (bad_gold)");
}

#[test]
fn the_ai_overlay_lists_what_the_debug_view_holds() {
    let regs = regs();
    let mut world = world(&regs);
    world.end_turn();
    let debug = world.view(Viewer::Debug);
    let deciding = debug.factions.iter().filter(|f| !f.ai.is_empty()).count();
    assert!(
        deciding >= 2,
        "the engine's powers chose something in their first turn"
    );
    let mut ui = UiContext::headless((1280, 800), 1.0);
    for _ in 0..2 {
        let mut out = ui.run(None, |ctx| campaign_ai_overlay(ctx, &debug, &regs));
        out.textures_delta.clear();
    }
    let choices = ui
        .widgets()
        .iter()
        .filter(|w| w.id.starts_with("campaign_ai.") && w.id.contains(".choice."))
        .count();
    assert_eq!(
        choices,
        debug.factions.iter().map(|f| f.ai.len()).sum::<usize>()
    );
    // The fair view has none to list.
    let rome = world
        .faction_of(&ContentId::new("rome:rome").unwrap())
        .unwrap();
    assert!(
        world
            .view(Viewer::Faction(rome))
            .factions
            .iter()
            .all(|f| f.ai.is_empty())
    );
}

/// Draws `screen` until it is laid out, clicks the widget `id` and returns
/// what the screen answered in the frames of the click.
fn click_on<T: Clone + PartialEq + std::fmt::Debug>(
    id: &str,
    mut screen: impl FnMut(&egui::Context) -> Option<T>,
) -> Vec<T> {
    let mut ui = UiContext::headless((1280, 800), 1.0);
    let mut input = InputState::new();
    let mut answers = Vec::new();
    let mut frame = |ui: &mut UiContext, answers: &mut Vec<T>| {
        let mut out = ui.run(None, |ctx| answers.extend(screen(ctx)));
        out.textures_delta.clear();
    };
    for _ in 0..4 {
        frame(&mut ui, &mut answers);
    }
    assert!(answers.is_empty(), "no click without a pointer");
    let at = ui
        .widgets()
        .iter()
        .find(|w| w.id == id)
        .unwrap_or_else(|| panic!("no widget `{id}`"))
        .clip
        .center();
    let scale = ui.ctx().pixels_per_point();
    for event in [
        Injected::Move(Vec2::new(at.x * scale, at.y * scale)),
        Injected::Button {
            button: Button::Left,
            pressed: true,
        },
        Injected::Button {
            button: Button::Left,
            pressed: false,
        },
    ] {
        inject(&mut ui, &mut input, event);
        frame(&mut ui, &mut answers);
    }
    frame(&mut ui, &mut answers);
    answers
}

/// The widgets one frame of `screen` draws once it is laid out.
fn drawn(mut screen: impl FnMut(&egui::Context)) -> Vec<WidgetRecord> {
    let mut ui = UiContext::headless((1280, 800), 1.0);
    for _ in 0..3 {
        let mut out = ui.run(None, |ctx| screen(ctx));
        out.textures_delta.clear();
    }
    ui.widgets().to_vec()
}

fn text_of<'a>(widgets: &'a [WidgetRecord], id: &str) -> &'a str {
    widgets
        .iter()
        .find(|w| w.id == id)
        .unwrap_or_else(|| panic!("no widget `{id}`"))
        .text
        .as_deref()
        .unwrap_or_default()
}

#[test]
fn the_new_campaign_form_offers_the_games_campaigns_and_their_factions() {
    let regs = regs();
    let catalog = NewCampaignCatalog::of(&regs);
    let flagship = catalog
        .maps
        .iter()
        .position(|m| m.id.as_str() == "rome:mediterranean")
        .expect("the flagship's campaign");
    let factions: Vec<&str> = catalog.maps[flagship]
        .factions
        .iter()
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(factions, ["rome:rome", "greece:greece", "persia:persia"]);
    assert!(
        !factions.contains(&"rome:rebels"),
        "nobody plays the rebels"
    );

    let mut state = NewCampaignState::new(7);
    state.map = flagship;
    state.faction = 1;
    assert_eq!(
        state.chosen(&catalog),
        Some((
            ContentId::new("rome:mediterranean").unwrap(),
            ContentId::new("greece:greece").unwrap(),
            7
        ))
    );
    let l = &regs.locale;
    let mut start = state.clone();
    assert_eq!(
        click_on("new_campaign.start", |ctx| new_campaign_screen(
            ctx, &mut start, &catalog, l
        )),
        [NewCampaignAction::Start]
    );
    assert_eq!(
        click_on("new_campaign.back", |ctx| new_campaign_screen(
            ctx, &mut start, &catalog, l
        )),
        [NewCampaignAction::Back]
    );
    // A seed that is no number: said, and nothing starts.
    let mut bad = state.clone();
    bad.seed = "seven".into();
    assert_eq!(bad.chosen(&catalog), None);
    let widgets = drawn(|ctx| {
        new_campaign_screen(ctx, &mut bad, &catalog, l);
    });
    assert!(widgets.iter().any(|w| w.id == "new_campaign.bad_seed"));
    assert!(
        !widgets
            .iter()
            .find(|w| w.id == "new_campaign.start")
            .unwrap()
            .enabled
    );
    // A game with no campaign says so.
    let none = NewCampaignCatalog::default();
    let widgets = drawn(|ctx| {
        new_campaign_screen(ctx, &mut NewCampaignState::new(1), &none, l);
    });
    assert!(widgets.iter().any(|w| w.id == "new_campaign.none"));
}

/// Rome's army sent at Samnium and the turn ended: the battle waits.
fn at_the_battle(regs: &Arc<Registries>) -> (CampaignWorld, CampaignView) {
    use il_sim_campaign::CampaignCommandKind as Kind;
    let mut world = world(regs);
    let rome = world
        .faction_of(&ContentId::new("rome:rome").unwrap())
        .unwrap();
    let samnium = world.province_of("samnium").unwrap();
    let army = world.armies().find(|a| a.faction == rome).unwrap().id;
    for kind in [
        Kind::MoveArmy {
            army,
            path: vec![samnium],
        },
        Kind::EndTurn,
    ] {
        let command = world.command(rome, kind);
        world.apply(&command).unwrap_or_else(|r| panic!("{r}"));
    }
    let view = world.view(Viewer::Faction(rome));
    (world, view)
}

#[test]
fn the_battles_choice_shows_both_forces_and_answers_a_click() {
    let regs = regs();
    let (world, view) = at_the_battle(&regs);
    let battle = view.pending_battle.as_ref().expect("the battle waits");
    let model = BattleChoiceModel {
        view: &view,
        map: world.map(),
        regs: &regs,
        battle,
        error: None,
    };
    let widgets = drawn(|ctx| {
        battle_choice(ctx, &model);
    });
    assert_eq!(
        text_of(&widgets, "campaign_battle.where"),
        "Rome attacks Rebels in Samnium"
    );
    assert!(text_of(&widgets, "campaign_battle.ground").starts_with("Ground: "));
    assert!(text_of(&widgets, "campaign_battle.odds").contains("in 100"));
    assert_eq!(
        text_of(&widgets, "campaign_battle.attackers.0.force"),
        "Rome · army 0 · general of rank 1"
    );
    assert_eq!(
        text_of(&widgets, "campaign_battle.defenders.0.force"),
        "Rebels · garrison"
    );
    let rows = |side: &str| {
        widgets
            .iter()
            .filter(|w| {
                w.id.starts_with(&format!("campaign_battle.{side}.")) && w.id.contains(".regiment.")
            })
            .count()
    };
    assert_eq!(rows("attackers"), 4);
    assert_eq!(
        rows("defenders"),
        battle
            .defenders
            .iter()
            .map(|f| f.regiments.len())
            .sum::<usize>()
    );
    // The two forces stand side by side, each a column.
    let left = widgets
        .iter()
        .find(|w| w.id == "campaign_battle.attackers.0.regiment.0")
        .unwrap();
    let below = widgets
        .iter()
        .find(|w| w.id == "campaign_battle.attackers.0.regiment.1")
        .unwrap();
    let right = widgets
        .iter()
        .find(|w| w.id == "campaign_battle.defenders.0.regiment.0")
        .unwrap();
    assert!(below.rect.min.y > left.rect.min.y, "a regiment a row");
    assert!(
        right.rect.min.x > left.rect.max.x,
        "the defenders beside the attackers"
    );
    assert!(!widgets.iter().any(|w| w.id == "campaign_battle.error"));

    for (id, choice) in [
        ("campaign_battle.fight", BattleChoice::Fight),
        ("campaign_battle.simulate", BattleChoice::Simulate),
        ("campaign_battle.formula", BattleChoice::Formula),
    ] {
        assert_eq!(click_on(id, |ctx| battle_choice(ctx, &model)), [choice]);
    }
    // A battle that could not be opened says why.
    let failed = BattleChoiceModel {
        error: Some("no such map"),
        ..model
    };
    let widgets = drawn(|ctx| {
        battle_choice(ctx, &failed);
    });
    assert_eq!(
        text_of(&widgets, "campaign_battle.error"),
        "The battle could not be opened: no such map"
    );
}

#[test]
fn the_waiting_and_the_ending_screens_draw_and_answer() {
    let regs = regs();
    let l = &regs.locale;
    let sides = [("Rome".to_string(), 431u32), ("Rebels".to_string(), 77)];
    let fighting = SimulatingModel {
        tick: 1200,
        max_ticks: 48_000,
        sides: &sides,
        locale: l,
    };
    let widgets = drawn(|ctx| {
        simulating(ctx, &fighting);
    });
    assert_eq!(
        text_of(&widgets, "campaign_simulating.progress"),
        "tick 1200 of at most 48000"
    );
    assert_eq!(
        text_of(&widgets, "campaign_simulating.side.1"),
        "Rebels · soldiers: 77"
    );
    assert_eq!(
        click_on("campaign_simulating.stop", |ctx| simulating(ctx, &fighting)
            .then_some(())),
        [()]
    );

    let fallen = DefeatModel {
        faction: "Rome",
        date: "Winter, 271 BC · turn 37",
        by: Some("Persia"),
        turns: 36,
        peak_provinces: 5,
        can_load: true,
        locale: l,
    };
    let widgets = drawn(|ctx| {
        defeat_screen(ctx, &fallen);
    });
    assert_eq!(
        text_of(&widgets, "campaign_defeat.title"),
        "Rome has fallen"
    );
    assert_eq!(
        text_of(&widgets, "campaign_defeat.by"),
        "Its last land was taken by Persia"
    );
    assert_eq!(
        text_of(&widgets, "campaign_defeat.figures"),
        "Turns played: 36 · most provinces held: 5"
    );
    assert_eq!(
        click_on("campaign_defeat.menu", |ctx| defeat_screen(ctx, &fallen)),
        [EndAction::Menu]
    );
    assert_eq!(
        click_on("campaign_defeat.load", |ctx| defeat_screen(ctx, &fallen)),
        [EndAction::Load]
    );
    // With no load screen to go to and nobody named, neither is shown.
    let alone = DefeatModel {
        by: None,
        can_load: false,
        ..fallen
    };
    let widgets = drawn(|ctx| {
        defeat_screen(ctx, &alone);
    });
    assert!(
        !widgets
            .iter()
            .any(|w| w.id == "campaign_defeat.load" || w.id == "campaign_defeat.by")
    );

    let won = VictoryModel {
        winner: "Rome",
        yours: true,
        date: "Spring, 262 BC · turn 73",
        turns: 72,
        locale: l,
    };
    let widgets = drawn(|ctx| {
        victory_screen(ctx, &won);
    });
    assert_eq!(
        text_of(&widgets, "campaign_victory.title"),
        "Rome has won the campaign"
    );
    assert!(text_of(&widgets, "campaign_victory.whose").starts_with("Your share"));
    assert_eq!(
        click_on("campaign_victory.play_on", |ctx| victory_screen(ctx, &won)),
        [EndAction::PlayOn]
    );
    let theirs = VictoryModel {
        yours: false,
        ..won
    };
    let widgets = drawn(|ctx| {
        victory_screen(ctx, &theirs);
    });
    assert!(text_of(&widgets, "campaign_victory.whose").starts_with("Another power"));

    // Under --show-keys neither ending screen shows a word of its own.
    regs.locale.set_show_keys(true);
    let mut shown = drawn(|ctx| {
        defeat_screen(ctx, &fallen);
    });
    shown.extend(drawn(|ctx| {
        victory_screen(ctx, &won);
    }));
    regs.locale.set_show_keys(false);
    for w in shown.iter().filter(|w| {
        w.id.ends_with(".title")
            || w.id.ends_with(".figures")
            || w.id.ends_with(".by")
            || w.id.ends_with(".whose")
            || w.id.ends_with(".menu")
            || w.id.ends_with(".play_on")
    }) {
        let text = w.text.as_deref().unwrap_or_default();
        assert!(text.starts_with("il.campaign."), "{} shows {text:?}", w.id);
    }
}

/// T5-041: the pause menu of a campaign offers Save and Load, the save
/// dialog takes a name, and the load screen tells a campaign's save from
/// a battle's, with its turn and what its load warns of.
#[test]
fn a_campaign_is_saved_by_name_and_its_saves_are_listed() {
    let regs = regs();
    let l = &regs.locale;
    let pause = |saves: bool, can_save: bool| PauseModel {
        battle: false,
        can_surrender: false,
        has_settings: true,
        saves,
        can_save,
        locale: l,
    };
    let widgets = drawn(|ctx| {
        pause_menu(ctx, &pause(true, false));
    });
    let save = widgets.iter().find(|w| w.id == "pause.save").unwrap();
    assert!(!save.enabled, "nothing to save while the turn is played");
    assert!(widgets.iter().any(|w| w.id == "pause.load"));
    assert!(!widgets.iter().any(|w| w.id == "pause.surrender"));
    assert_eq!(
        click_on("pause.save", |ctx| pause_menu(ctx, &pause(true, true))),
        [PauseAction::Save]
    );
    assert_eq!(
        click_on("pause.load", |ctx| pause_menu(ctx, &pause(true, true))),
        [PauseAction::Load]
    );
    let widgets = drawn(|ctx| {
        pause_menu(ctx, &pause(false, false));
    });
    assert!(
        !widgets
            .iter()
            .any(|w| w.id == "pause.save" || w.id == "pause.load")
    );

    // The dialog: a name that can be a file's is saved under.
    let dialog = |valid: bool, replaces: bool| SaveDialogModel {
        valid,
        replaces,
        locale: l,
    };
    let mut state = SaveDialogState {
        name: "rome_280_bc_spring".into(),
    };
    assert_eq!(
        click_on("save_as.save", |ctx| save_dialog(
            ctx,
            &mut state,
            &dialog(true, false)
        )),
        [SaveDialogAction::Save]
    );
    assert_eq!(
        click_on("save_as.cancel", |ctx| save_dialog(
            ctx,
            &mut state,
            &dialog(true, false)
        )),
        [SaveDialogAction::Cancel]
    );
    let widgets = drawn(|ctx| {
        save_dialog(ctx, &mut state, &dialog(true, true));
    });
    assert!(widgets.iter().any(|w| w.id == "save_as.replaces"));
    assert!(!widgets.iter().any(|w| w.id == "save_as.bad_name"));
    let widgets = drawn(|ctx| {
        save_dialog(ctx, &mut state, &dialog(false, false));
    });
    assert!(widgets.iter().any(|w| w.id == "save_as.bad_name"));
    assert!(
        !widgets
            .iter()
            .find(|w| w.id == "save_as.save")
            .unwrap()
            .enabled
    );

    // The list.
    let entry = |name: &str| SaveEntry {
        path: std::path::PathBuf::from("saves").join(name),
        name: name.into(),
        created: "2026-12-17T10:00:00Z".into(),
        tick: None,
        summary: "rome:mediterranean, rome:rome, turn 3".into(),
        problem: None,
        campaign: true,
        turn: Some(3),
        warning: None,
    };
    let entries = vec![
        entry("autosave_1.ilsv"),
        SaveEntry {
            tick: Some(400),
            warning: Some("the game's files have changed".into()),
            ..entry("campaign_quick.ilsv")
        },
        SaveEntry {
            problem: Some("cannot load: a newer format".into()),
            ..entry("newer.ilsv")
        },
        SaveEntry {
            campaign: false,
            turn: None,
            tick: Some(1200),
            summary: "a battle".into(),
            ..entry("quick.ilsv")
        },
    ];
    let widgets = drawn(|ctx| {
        load_screen(ctx, &entries, l);
    });
    assert_eq!(text_of(&widgets, "load.save.0.kind"), "Campaign");
    assert_eq!(
        text_of(&widgets, "load.save.0.turn"),
        "turn 4",
        "counted from 1"
    );
    assert!(!widgets.iter().any(|w| w.id == "load.save.0.warning"));
    assert_eq!(
        text_of(&widgets, "load.save.1.warning"),
        "Loads with a warning: the game's files have changed"
    );
    assert!(widgets.iter().any(|w| w.id == "load.save.1.load"));
    assert_eq!(
        text_of(&widgets, "load.save.2.problem"),
        "cannot load: a newer format"
    );
    assert!(!widgets.iter().any(|w| w.id == "load.save.2.load"));
    assert_eq!(text_of(&widgets, "load.save.3.kind"), "Battle");
    assert_eq!(text_of(&widgets, "load.save.3.turn"), "");
    assert_eq!(
        click_on("load.save.1.load", |ctx| load_screen(ctx, &entries, l)),
        [LoadAction::Load(
            std::path::PathBuf::from("saves").join("campaign_quick.ilsv")
        )]
    );
}

/// T5-053: the three screens over the map draw from the fair view of the
/// player's faction, and a click on one is the order it names. Diplomacy
/// shows what a proposal takes and what waits for the turn's end, the
/// research tree asks before a switch that loses points, the overview
/// lists the budget term by term.
#[test]
fn the_three_screens_draw_and_a_click_is_its_order() {
    let regs = regs();
    let mut world = world(&regs);
    let id = |text: &str| ContentId::new(text).unwrap();
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let greece = world.faction_of(&id("greece:greece")).unwrap();
    let persia = world.faction_of(&id("persia:persia")).unwrap();
    let order = |world: &mut CampaignWorld, kind: CampaignCommandKind| {
        let command = world.command(rome, kind);
        world.apply(&command).expect("the order is taken");
    };
    let split = BTreeSet::new();
    let log: [LogLine; 0] = [];
    let tech = |name: &str| regs.technologies.lookup(&id(name)).expect("a technology");

    // The first turn: nothing researched, nothing ordered.
    {
        let view = world.view(Viewer::Faction(rome));
        let m = model(&view, &world, &regs, "latium", &split, &log);
        let notes = idle_notes(&m);
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].3, CampaignScreen::Research);
        assert_eq!(
            click(&m, "campaign_turn.idle.research"),
            [CampaignAction::Open(CampaignScreen::Research)]
        );
        assert_eq!(
            click(&m, "campaign_top.diplomacy"),
            [CampaignAction::Open(CampaignScreen::Diplomacy)]
        );

        let mut state = AffairsState::default();
        let widgets = drawn(|ctx| {
            diplomacy_screen(ctx, &m, &mut state);
        });
        assert_eq!(
            text_of(&widgets, "campaign_diplomacy.greece:greece.relation"),
            "at peace"
        );
        assert_eq!(
            text_of(&widgets, "campaign_diplomacy.greece:greece.need"),
            "needs 500 gold"
        );
        assert!(
            text_of(&widgets, "campaign_diplomacy.greece:greece.terms").contains("its character"),
            "the attitude's terms are named"
        );
        assert!(
            !widgets
                .iter()
                .any(|w| w.id.starts_with("campaign_diplomacy.rebels")),
            "the rebels take no part"
        );
        // The proposal carries the gold that tips it.
        assert_eq!(
            click_on("campaign_diplomacy.greece:greece.propose", |ctx| {
                diplomacy_screen(ctx, &m, &mut state)
            }),
            [CampaignAction::Diplomacy {
                target: greece,
                action: DiplomacyAction::ProposeTrade,
                gold: 500,
            }]
        );
        assert_eq!(
            click_on("campaign_diplomacy.persia:persia.declare_war", |ctx| {
                diplomacy_screen(ctx, &m, &mut state)
            }),
            [CampaignAction::Diplomacy {
                target: persia,
                action: DiplomacyAction::DeclareWar,
                gold: 0,
            }]
        );
        assert_eq!(
            click_on("campaign_diplomacy.close", |ctx| diplomacy_screen(
                ctx, &m, &mut state
            )),
            [CampaignAction::CloseScreen]
        );

        // With no point gathered a technology is ordered at once.
        let widgets = drawn(|ctx| {
            research_screen(ctx, &m, &mut state);
        });
        assert_eq!(
            text_of(&widgets, "campaign_research.current"),
            "Nothing is being researched: no points are gathered"
        );
        assert_eq!(
            text_of(&widgets, "campaign_research.tech.rome:aqueducts.state"),
            "12 points · needs Roads"
        );
        assert_eq!(
            click_on("campaign_research.tech.rome:roads.research", |ctx| {
                research_screen(ctx, &m, &mut state)
            }),
            [CampaignAction::Research {
                tech: id("rome:roads")
            }]
        );
        assert_eq!(state.switch_to, None);

        let widgets = drawn(|ctx| {
            overview_screen(ctx, &m);
        });
        assert_eq!(
            text_of(&widgets, "campaign_overview.budget.tax"),
            "Taxes +840"
        );
        assert_eq!(
            text_of(&widgets, "campaign_overview.budget.net"),
            "In all +720"
        );
        assert!(
            widgets
                .iter()
                .any(|w| w.id == "campaign_overview.provinces.latium")
        );
        assert!(widgets.iter().any(|w| w.id == "campaign_overview.armies.0"));
    }

    // An order toward Persia waits, a technology is under way, and the
    // turn ends with a trade offered to Greece.
    order(
        &mut world,
        CampaignCommandKind::Research {
            tech: tech("rome:manipular_drill"),
        },
    );
    order(
        &mut world,
        CampaignCommandKind::Diplomacy {
            target: persia,
            action: DiplomacyAction::DeclareWar,
            gold: 0,
        },
    );
    {
        let view = world.view(Viewer::Faction(rome));
        let m = model(&view, &world, &regs, "latium", &split, &log);
        let mut state = AffairsState::default();
        let widgets = drawn(|ctx| {
            diplomacy_screen(ctx, &m, &mut state);
        });
        assert_eq!(
            text_of(&widgets, "campaign_diplomacy.persia:persia.ordered.0"),
            "Ordered for the turn's end: a declaration of war"
        );
        let war = widgets
            .iter()
            .find(|w| w.id == "campaign_diplomacy.persia:persia.declare_war")
            .expect("the button");
        assert!(!war.enabled, "one order toward a power at a time");
        assert_eq!(
            click_on("campaign_diplomacy.persia:persia.withdraw", |ctx| {
                diplomacy_screen(ctx, &m, &mut state)
            }),
            [CampaignAction::Withdraw { target: persia }]
        );
        assert!(idle_notes(&m).is_empty(), "a technology is under way");
    }
    order(
        &mut world,
        CampaignCommandKind::WithdrawDiplomacy { target: persia },
    );
    order(
        &mut world,
        CampaignCommandKind::Diplomacy {
            target: greece,
            action: DiplomacyAction::ProposeTrade,
            gold: 500,
        },
    );
    order(&mut world, CampaignCommandKind::EndTurn);

    // A turn on: a point is gathered, the trade pays, Persia has proposed.
    let view = world.view(Viewer::Faction(rome));
    let m = model(&view, &world, &regs, "latium", &split, &log);
    assert!(
        view.proposals
            .iter()
            .any(|p| p.from == persia && p.to == rome),
        "Persia's proposal of the first turn: {:?}",
        view.proposals
    );
    let notes = idle_notes(&m);
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].2, notes[0].3), (1, CampaignScreen::Diplomacy));
    let mut state = AffairsState::default();
    assert_eq!(
        click_on("campaign_diplomacy.persia:persia.accept", |ctx| {
            diplomacy_screen(ctx, &m, &mut state)
        }),
        [CampaignAction::Diplomacy {
            target: persia,
            action: DiplomacyAction::Accept,
            gold: 0,
        }]
    );
    let widgets = drawn(|ctx| {
        diplomacy_screen(ctx, &m, &mut state);
    });
    assert_eq!(
        text_of(&widgets, "campaign_diplomacy.greece:greece.relation"),
        "trading"
    );

    // The switch asks first, and only its yes is the order.
    let none: Vec<CampaignAction> = click_on("campaign_research.tech.rome:roads.research", |ctx| {
        research_screen(ctx, &m, &mut state)
    });
    assert!(none.is_empty(), "the click raised the question: {none:?}");
    assert_eq!(state.switch_to, Some(id("rome:roads")));
    let widgets = drawn(|ctx| {
        research_screen(ctx, &m, &mut state);
    });
    assert_eq!(
        text_of(&widgets, "campaign_research.switch.question"),
        "Abandon Manipular drill for Roads? Its 1 of 6 points will be lost."
    );
    assert_eq!(
        click_on("campaign_research.switch.yes", |ctx| research_screen(
            ctx, &m, &mut state
        )),
        [CampaignAction::Research {
            tech: id("rome:roads")
        }]
    );
    assert_eq!(state.switch_to, None);
    state.switch_to = Some(id("rome:roads"));
    let kept: Vec<CampaignAction> = click_on("campaign_research.switch.no", |ctx| {
        research_screen(ctx, &m, &mut state)
    });
    assert!(kept.is_empty());
    assert_eq!(state.switch_to, None);

    let widgets = drawn(|ctx| {
        overview_screen(ctx, &m);
    });
    assert!(
        widgets
            .iter()
            .any(|w| w.id == "campaign_overview.budget.trade.greece:greece"),
        "the trade is a term of the budget"
    );

    // A turn being played takes no order from a screen either.
    let busy = CampaignModel { busy: true, ..m };
    let widgets = drawn(|ctx| {
        diplomacy_screen(ctx, &busy, &mut state);
    });
    let accept = widgets
        .iter()
        .find(|w| w.id == "campaign_diplomacy.persia:persia.accept")
        .expect("the button");
    assert!(!accept.enabled);
}

/// T5-054: the turn report draws every group it has a line for, in
/// their order, and the proposals made to the player with their answers;
/// an answer given shows as ordered, with Withdraw. A report with no line
/// and no proposal is not due. The loading screen says what is coming.
#[test]
fn the_turn_report_and_the_loading_screen_draw_and_answer() {
    let regs = regs();
    let mut world = world(&regs);
    let id = |text: &str| ContentId::new(text).unwrap();
    let rome = world.faction_of(&id("rome:rome")).unwrap();
    let persia = world.faction_of(&id("persia:persia")).unwrap();
    let split = BTreeSet::new();
    let log: [LogLine; 0] = [];
    let date = "Summer, 280 BC · turn 2";

    // The first turn has nothing behind it.
    let quiet = TurnReport::default();
    {
        let view = world.view(Viewer::Faction(rome));
        assert!(quiet.is_empty());
        assert!(!report_is_due(&quiet, &view), "no line and no proposal");
    }

    // A turn on, the two other powers have each proposed a trade.
    let command = world.command(rome, CampaignCommandKind::EndTurn);
    world.apply(&command).expect("the turn ends");
    let mut report = TurnReport::default();
    let faction = |f: &str| format!("{}.factions.{f}.name", f);
    let lines = [
        (
            ReportGroup::Research,
            LogLine::new(1, "il.campaign.log.tech_researched")
                .key("faction", faction("rome"))
                .key("tech", "rome.technologies.roads.name"),
        ),
        (
            ReportGroup::Powers,
            LogLine::new(1, "il.campaign.log.war_declared")
                .key("a", faction("greece"))
                .key("b", faction("persia")),
        ),
        (
            ReportGroup::Lands,
            LogLine::new(1, "il.campaign.log.rebellion")
                .key("province", "rome.provinces.etruria.name"),
        ),
        (
            ReportGroup::Generals,
            LogLine::new(1, "il.campaign.log.general_died").key("faction", faction("rome")),
        ),
        (
            ReportGroup::Powers,
            LogLine::new(1, "il.campaign.log.faction_destroyed").key("faction", faction("persia")),
        ),
    ];
    for (group, line) in lines {
        report.add(group, line);
    }
    {
        let view = world.view(Viewer::Faction(rome));
        // Greece and Persia have each proposed a trade.
        assert_eq!(proposals_to(&view, rome).count(), 2, "{:?}", view.proposals);
        assert!(report_is_due(&quiet, &view), "a proposal alone is a report");
        let m = CampaignModel {
            busy: true,
            report: true,
            ..model(&view, &world, &regs, "latium", &split, &log)
        };
        let widgets = drawn(|ctx| {
            turn_report(ctx, &m, &report, date);
        });
        assert_eq!(
            text_of(&widgets, "campaign_report.title"),
            "Summer, 280 BC · turn 2: what the turn brought"
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.proposals.persia:persia.offer"),
            "Persia proposes a trade agreement"
        );
        assert!(
            text_of(&widgets, "campaign_report.proposals.persia:persia.brings")
                .starts_with("Accepted, each of you is paid")
        );
        // The groups in their order, each line under its own.
        let titles: Vec<&str> = widgets
            .iter()
            .filter(|w| w.id.starts_with("campaign_report.") && w.id.ends_with(".title"))
            .map(|w| w.id.as_str())
            .collect();
        assert_eq!(
            titles,
            [
                "campaign_report.title",
                "campaign_report.proposals.title",
                "campaign_report.powers.title",
                "campaign_report.lands.title",
                "campaign_report.generals.title",
                "campaign_report.research.title",
            ]
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.powers.0"),
            "Greek city-states declared war on Persia"
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.powers.1"),
            "Persia is destroyed"
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.lands.0"),
            "Etruria has risen in rebellion"
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.generals.0"),
            "A general of Rome fell"
        );
        assert_eq!(
            text_of(&widgets, "campaign_report.research.0"),
            "Rome learned Roads"
        );
        // The model is busy under a dialog; the report's own buttons are not.
        for (button, action) in [
            ("accept", DiplomacyAction::Accept),
            ("decline", DiplomacyAction::Decline),
        ] {
            assert_eq!(
                click_on(
                    &format!("campaign_report.proposals.persia:persia.{button}"),
                    |ctx| turn_report(ctx, &m, &report, date)
                ),
                [CampaignAction::Diplomacy {
                    target: persia,
                    action,
                    gold: 0,
                }]
            );
        }
        assert_eq!(
            click_on("campaign_report.continue", |ctx| turn_report(
                ctx, &m, &report, date
            )),
            [CampaignAction::CloseReport]
        );
        // The End turn panel says what waits.
        let widgets = drawn(|ctx| {
            end_turn_panel(ctx, &m);
        });
        assert_eq!(
            text_of(&widgets, "campaign_turn.phase"),
            "The turn's report waits"
        );
    }

    // The answer given: shown as ordered, and taken back from here.
    let command = world.command(
        rome,
        CampaignCommandKind::Diplomacy {
            target: persia,
            action: DiplomacyAction::Decline,
            gold: 0,
        },
    );
    world.apply(&command).expect("the answer is taken");
    let view = world.view(Viewer::Faction(rome));
    let m = CampaignModel {
        busy: true,
        report: true,
        ..model(&view, &world, &regs, "latium", &split, &log)
    };
    let widgets = drawn(|ctx| {
        turn_report(ctx, &m, &quiet, date);
    });
    assert_eq!(
        text_of(&widgets, "campaign_report.proposals.persia:persia.answer"),
        "Ordered for the turn's end: refusal"
    );
    assert!(
        !widgets
            .iter()
            .any(|w| w.id == "campaign_report.proposals.persia:persia.accept"),
        "answered"
    );
    assert!(
        widgets
            .iter()
            .any(|w| w.id == "campaign_report.proposals.greece:greece.accept"),
        "the other proposal still waits"
    );
    assert!(
        !widgets
            .iter()
            .any(|w| w.id == "campaign_report.powers.title"),
        "a group with no line is not drawn"
    );
    assert_eq!(
        click_on("campaign_report.proposals.persia:persia.withdraw", |ctx| {
            turn_report(ctx, &m, &quiet, date)
        }),
        [CampaignAction::Withdraw { target: persia }]
    );

    // The loading screen: a battle, and a save.
    let l = &regs.locale;
    let battle = LoadingModel::Battle {
        province: "rome.provinces.samnium.name".to_string(),
        attacker: "rome.factions.rome.name".to_string(),
        defender: "rome.factions.rebels.name".to_string(),
    };
    let widgets = drawn(|ctx| loading_screen(ctx, &battle, l));
    assert_eq!(
        text_of(&widgets, "loading.title"),
        "Marching to the field in Samnium"
    );
    assert_eq!(text_of(&widgets, "loading.sides"), "Rome against Rebels");
    let save = LoadingModel::Save {
        summary: "Rome, turn 3, in a battle".to_string(),
    };
    let widgets = drawn(|ctx| loading_screen(ctx, &save, l));
    assert_eq!(text_of(&widgets, "loading.title"), "Opening the save");
    assert_eq!(
        text_of(&widgets, "loading.summary"),
        "Rome, turn 3, in a battle"
    );
}
