//! The campaign's panels drawn headless with a filled model (T5-051): the
//! widgets a view gives, what a click on one returns, and what is left
//! out of another faction's province. The clicks of a whole turn are
//! `crates/il_app/tests/script.rs`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use glam::Vec2;
use il_data::{ContentId, Registries};
use il_sim_campaign::{CampaignStart, CampaignView, CampaignWorld, Viewer};
use il_ui::widgets::{Value, WidgetRecord};
use il_ui::{
    Button, CampaignAction, CampaignModel, Injected, InputState, LogLine, UiContext, army_panel,
    campaign_ai_overlay, campaign_top_bar, end_turn_panel, inject, province_panel, turn_log,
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
        campaign_top_bar(ctx, model);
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
