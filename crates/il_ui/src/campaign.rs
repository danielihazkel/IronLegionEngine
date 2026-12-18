//! The campaign's panels (T5-051, TDD §11, REQ-UI-002): the bar along the
//! top (faction, date, treasury), the province with its settlement, the
//! armies that stand in it, the end of the turn, and the turn log.
//!
//! Every panel is a function over what the player's faction may know (the
//! fair [`CampaignView`], with the map and the content for names and
//! prices) and what is selected; it returns what was clicked as a
//! [`CampaignAction`], and the application turns that into a campaign
//! command. A panel shows no number the view does not hold, so nothing of
//! another faction's own things can appear in one. The AI's choices
//! ([`campaign_ai_overlay`]) come from the debug view and are drawn only
//! in a session started with `--debug-view`.

use std::collections::BTreeSet;
use std::fmt::Display;

use egui::RichText;
use il_core::{ArmyId, FactionId, ProvinceId, Scalar};
use il_data::{CampaignMap, ContentId, Locale, Registries};
use il_sim_campaign::{
    ArmyView, CampaignView, DiplomacyAction, FactionOwnView, ProvinceOwnView, Waiting,
};

use crate::campaign_affairs::{CampaignScreen, idle_notes};
use crate::widgets::{self, ButtonStyle};

/// Something a line of the turn log names.
#[derive(Clone, Debug, PartialEq)]
pub enum LogArg {
    /// A number, or text that is the same in every language.
    Text(String),
    /// A locale key, shown as its string.
    Key(String),
}

/// One line of the turn log: an order the player gave, or something the
/// player's faction saw happen.
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    pub turn: u32,
    /// The locale key of the line, with a `{name}` for each of `args`.
    pub key: &'static str,
    pub args: Vec<(&'static str, LogArg)>,
}

impl LogLine {
    pub fn new(turn: u32, key: &'static str) -> Self {
        Self {
            turn,
            key,
            args: Vec::new(),
        }
    }

    pub fn text(mut self, name: &'static str, value: impl Display) -> Self {
        self.args.push((name, LogArg::Text(value.to_string())));
        self
    }

    pub fn key(mut self, name: &'static str, key: impl Into<String>) -> Self {
        self.args.push((name, LogArg::Key(key.into())));
        self
    }

    /// The line in the locale's language.
    pub fn render(&self, locale: &Locale) -> String {
        let shown: Vec<(&str, String)> = self
            .args
            .iter()
            .map(|(name, arg)| {
                (
                    *name,
                    match arg {
                        LogArg::Text(t) => t.clone(),
                        LogArg::Key(k) => locale.get(k).to_string(),
                    },
                )
            })
            .collect();
        let args: Vec<(&str, &dyn Display)> = shown
            .iter()
            .map(|(name, text)| (*name, text as &dyn Display))
            .collect();
        locale.fmt(self.key, &args)
    }
}

/// What the panels draw from.
pub struct CampaignModel<'a> {
    /// The fair view of the player's faction.
    pub view: &'a CampaignView,
    pub map: &'a CampaignMap,
    pub regs: &'a Registries,
    pub province: Option<ProvinceId>,
    pub army: Option<ArmyId>,
    /// The regiments of the selected army ticked for a split.
    pub split: &'a BTreeSet<u32>,
    pub log: &'a [LogLine],
    /// The marches of the turn are being shown: a click passes over them.
    pub marching: bool,
    /// The turn's report is up (T5-054): the orders wait behind it.
    pub report: bool,
    /// The turn is being resolved: no order is taken.
    pub busy: bool,
}

/// A click on a panel.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignAction {
    EndTurn,
    SetTax {
        province: ProvinceId,
        level: u8,
    },
    Build {
        province: ProvinceId,
        building: ContentId,
    },
    CancelBuild {
        province: ProvinceId,
    },
    Recruit {
        province: ProvinceId,
        unit: ContentId,
    },
    CancelRecruit {
        province: ProvinceId,
        index: u16,
    },
    SelectArmy(ArmyId),
    Merge {
        into: ArmyId,
        from: ArmyId,
    },
    /// Ticks or unticks a regiment of the selected army for a split.
    ToggleSplit(u32),
    Split {
        army: ArmyId,
    },
    Disband {
        army: ArmyId,
        regiment: u32,
    },
    /// Clears the army's path.
    Halt {
        army: ArmyId,
    },
    /// Opens one of the screens over the map, or closes it if it is the
    /// one open (T5-053).
    Open(CampaignScreen),
    /// Closes the screen that is open.
    CloseScreen,
    Research {
        tech: ContentId,
    },
    Diplomacy {
        target: FactionId,
        action: DiplomacyAction,
        gold: i64,
    },
    /// Takes back the orders toward a faction that wait for the turn's
    /// end (T5-034).
    Withdraw {
        target: FactionId,
    },
    /// The turn report's Continue (T5-054).
    CloseReport,
}

/// The locale key of a faction's name.
pub fn faction_name_key<'a>(
    view: &CampaignView,
    regs: &'a Registries,
    faction: FactionId,
) -> &'a str {
    view.factions
        .get(usize::from(faction.0))
        .and_then(|f| regs.factions.lookup(&f.content))
        .map_or("il.campaign.unknown", |h| {
            regs.factions.get(h).name_key.as_str()
        })
}

/// The locale key of a unit type's name.
pub fn unit_name_key<'a>(regs: &'a Registries, unit: &ContentId) -> &'a str {
    regs.units.lookup(unit).map_or("il.campaign.unknown", |h| {
        regs.units.get(h).name_key.as_str()
    })
}

/// The locale key of a building's name.
pub fn building_name_key<'a>(regs: &'a Registries, building: &ContentId) -> &'a str {
    regs.buildings
        .lookup(building)
        .map_or("il.campaign.unknown", |h| {
            regs.buildings.get(h).name_key.as_str()
        })
}

/// The locale key of a province's name.
pub fn province_name_key(map: &CampaignMap, province: ProvinceId) -> &str {
    map.provinces
        .get(usize::from(province.0))
        .map_or("il.campaign.unknown", |p| p.name_key.as_str())
}

/// The locale key of a terrain tag: the six the engine shades have a
/// name, any other is "other ground".
pub fn terrain_key(tag: &str) -> &'static str {
    match tag {
        "plains" => "il.campaign.terrain.plains",
        "hills" => "il.campaign.terrain.hills",
        "forest" => "il.campaign.terrain.forest",
        "mountains" => "il.campaign.terrain.mountains",
        "river" => "il.campaign.terrain.river",
        "coast" => "il.campaign.terrain.coast",
        _ => "il.campaign.terrain.other",
    }
}

/// The season's name: a year of four turns has the four seasons; of any
/// other length its last turn is winter and the others are counted.
pub fn season_text(locale: &Locale, season: u8, per_year: u8) -> String {
    if per_year == 4 {
        let key = match season {
            0 => "il.campaign.season.spring",
            1 => "il.campaign.season.summer",
            2 => "il.campaign.season.autumn",
            _ => "il.campaign.season.winter",
        };
        return locale.get(key).to_string();
    }
    if season + 1 >= per_year {
        return locale.get("il.campaign.season.winter").to_string();
    }
    locale.fmt("il.campaign.season.nth", &[("n", &(season + 1))])
}

/// The year as it is written: before the era as "280 BC".
pub fn year_text(locale: &Locale, year: i32) -> String {
    if year < 0 {
        locale.fmt("il.campaign.year_bc", &[("year", &-year)])
    } else {
        locale.fmt("il.campaign.year_ad", &[("year", &year)])
    }
}

/// A number with its sign, as a change is written.
fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn own_faction(view: &CampaignView) -> Option<&FactionOwnView> {
    let me = view.viewer?;
    view.factions.get(usize::from(me.0))?.own.as_ref()
}

/// Whether the player's faction has orders to give.
pub fn may_order(model: &CampaignModel<'_>) -> bool {
    !model.busy
        && match (&model.view.waiting, model.view.viewer) {
            (Waiting::Orders(factions), Some(me)) => factions.contains(&me),
            _ => false,
        }
}

/// The bar along the top: whose campaign it is, the date, the treasury
/// and what a turn brings, and the buttons of the three screens.
pub fn campaign_top_bar(ctx: &egui::Context, model: &CampaignModel<'_>) -> Option<CampaignAction> {
    let mut action = None;
    let l = &model.regs.locale;
    let view = model.view;
    let per_year = model
        .regs
        .rules
        .campaign
        .as_ref()
        .map_or(4, |r| r.turns_per_year);
    widgets::window(
        ctx,
        "campaign_top",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 6.0))
                .resizable(false)
        },
        |ui| {
            ui.horizontal(|ui| {
                if let Some(me) = view.viewer {
                    let key = faction_name_key(view, model.regs, me);
                    widgets::label(ui, "faction", Some(key), RichText::new(l.get(key)).strong());
                }
                widgets::label(
                    ui,
                    "date",
                    Some("il.campaign.date"),
                    l.fmt(
                        "il.campaign.date",
                        &[
                            ("season", &season_text(l, view.season, per_year)),
                            ("year", &year_text(l, view.year)),
                            ("turn", &(view.turn.0 + 1)),
                        ],
                    ),
                );
                if let Some(own) = own_faction(view) {
                    widgets::label(
                        ui,
                        "treasury",
                        Some("il.campaign.treasury"),
                        l.fmt("il.campaign.treasury", &[("gold", &own.treasury)]),
                    );
                    widgets::label(
                        ui,
                        "income",
                        Some("il.campaign.income"),
                        l.fmt(
                            "il.campaign.income",
                            &[
                                ("net", &signed(own.budget.net())),
                                ("income", &own.budget.income()),
                                ("expenses", &own.budget.expenses()),
                            ],
                        ),
                    );
                    for screen in CampaignScreen::ALL {
                        if widgets::button_styled(
                            ui,
                            screen.name(),
                            Some(screen.title_key()),
                            l.get(screen.title_key()),
                            ButtonStyle {
                                small: true,
                                enabled: !model.busy,
                                ..ButtonStyle::default()
                            },
                        )
                        .clicked()
                        {
                            action = Some(CampaignAction::Open(screen));
                        }
                    }
                }
            });
        },
    );
    action
}

fn own_rows(
    ui: &mut egui::Ui,
    model: &CampaignModel<'_>,
    province: ProvinceId,
    own: &ProvinceOwnView,
    action: &mut Option<CampaignAction>,
) {
    let l = &model.regs.locale;
    let regs = model.regs;
    let orders = may_order(model);
    let treasury = own_faction(model.view).map_or(0, |f| f.treasury);
    widgets::label(
        ui,
        "population",
        Some("il.campaign.population"),
        l.fmt(
            "il.campaign.population",
            &[("n", &own.population), ("growth", &signed(own.growth))],
        ),
    );
    widgets::label(
        ui,
        "order",
        Some("il.campaign.order"),
        l.fmt("il.campaign.order", &[("n", &own.order.total)]),
    );
    widgets::label(
        ui,
        "order_terms",
        Some("il.campaign.order_terms"),
        RichText::new(l.fmt(
            "il.campaign.order_terms",
            &[
                ("base", &own.order.base),
                ("effects", &signed(i64::from(own.order.effects))),
                ("tax", &signed(i64::from(own.order.tax))),
                ("garrison", &signed(i64::from(own.order.garrison))),
                ("capture", &signed(i64::from(own.order.capture))),
            ],
        ))
        .weak(),
    );
    widgets::label(
        ui,
        "income",
        Some("il.campaign.province_income"),
        l.fmt(
            "il.campaign.province_income",
            &[("tax", &own.income.tax), ("goods", &own.income.goods)],
        ),
    );
    ui.horizontal(|ui| {
        widgets::label_key(ui, l, "tax_label", "il.campaign.tax_label");
        widgets::group(ui, "tax", |ui| {
            for (level, key) in [
                "il.campaign.tax.low",
                "il.campaign.tax.normal",
                "il.campaign.tax.high",
            ]
            .into_iter()
            .enumerate()
            {
                let level = level as u8;
                ui.add_enabled_ui(orders, |ui| {
                    if widgets::selectable(
                        ui,
                        &level.to_string(),
                        Some(key),
                        own.tax_level == level,
                        l.get(key),
                    )
                    .clicked()
                        && own.tax_level != level
                    {
                        *action = Some(CampaignAction::SetTax { province, level });
                    }
                });
            }
        });
    });

    ui.separator();
    widgets::strong_key(ui, l, "buildings", "il.campaign.buildings");
    if own.buildings.is_empty() && own.construction.is_none() {
        widgets::weak_key(ui, l, "no_buildings", "il.campaign.none");
    }
    widgets::group(ui, "built", |ui| {
        for building in &own.buildings {
            let key = building_name_key(regs, building);
            widgets::label(ui, building.as_str(), Some(key), l.get(key));
        }
    });
    if let Some((building, turns)) = &own.construction {
        ui.horizontal(|ui| {
            widgets::label(
                ui,
                "constructing",
                Some("il.campaign.constructing"),
                l.fmt(
                    "il.campaign.constructing",
                    &[
                        ("building", &l.get(building_name_key(regs, building))),
                        ("turns", turns),
                    ],
                ),
            );
            if own.can_cancel_construction
                && widgets::button_styled(
                    ui,
                    "cancel_build",
                    Some("il.campaign.cancel"),
                    l.get("il.campaign.cancel"),
                    ButtonStyle {
                        small: true,
                        enabled: orders,
                        ..ButtonStyle::default()
                    },
                )
                .clicked()
            {
                *action = Some(CampaignAction::CancelBuild { province });
            }
        });
    }
    widgets::group(ui, "build", |ui| {
        for building in &own.buildable {
            let Some(def) = regs
                .buildings
                .lookup(building)
                .map(|h| regs.buildings.get(h))
            else {
                continue;
            };
            let enabled = orders
                && own.construction.is_none()
                && treasury >= i64::from(def.cost)
                && treasury >= 0;
            if widgets::button_styled(
                ui,
                building.as_str(),
                Some("il.campaign.build_option"),
                l.fmt(
                    "il.campaign.build_option",
                    &[
                        ("building", &l.get(&def.name_key)),
                        ("cost", &def.cost),
                        ("turns", &def.build_turns),
                    ],
                ),
                ButtonStyle {
                    small: true,
                    enabled,
                    ..ButtonStyle::default()
                },
            )
            .clicked()
            {
                *action = Some(CampaignAction::Build {
                    province,
                    building: building.clone(),
                });
            }
        }
    });

    ui.separator();
    widgets::strong_key(ui, l, "recruitment", "il.campaign.recruitment");
    widgets::group(ui, "recruiting", |ui| {
        for (i, (unit, turns)) in own.recruiting.iter().enumerate() {
            ui.horizontal(|ui| {
                widgets::label(
                    ui,
                    &i.to_string(),
                    Some("il.campaign.recruiting"),
                    l.fmt(
                        "il.campaign.recruiting",
                        &[
                            ("unit", &l.get(unit_name_key(regs, unit))),
                            ("turns", turns),
                        ],
                    ),
                );
                if own.can_cancel_recruiting.get(i).copied().unwrap_or(false)
                    && widgets::button_styled(
                        ui,
                        &format!("cancel.{i}"),
                        Some("il.campaign.cancel"),
                        l.get("il.campaign.cancel"),
                        ButtonStyle {
                            small: true,
                            enabled: orders,
                            ..ButtonStyle::default()
                        },
                    )
                    .clicked()
                {
                    *action = Some(CampaignAction::CancelRecruit {
                        province,
                        index: i as u16,
                    });
                }
            });
        }
    });
    widgets::group(ui, "recruit", |ui| {
        for unit in &own.recruit_pool {
            let Some(def) = regs.units.lookup(unit).map(|h| regs.units.get(h)) else {
                continue;
            };
            let enabled = orders
                && own.recruit_slots_free > 0
                && treasury >= i64::from(def.cost)
                && treasury >= 0;
            if widgets::button_styled(
                ui,
                unit.as_str(),
                Some("il.campaign.recruit_option"),
                l.fmt(
                    "il.campaign.recruit_option",
                    &[
                        ("unit", &l.get(&def.name_key)),
                        ("cost", &def.cost),
                        ("upkeep", &def.upkeep),
                        ("turns", &def.recruit_turns),
                    ],
                ),
                ButtonStyle {
                    small: true,
                    enabled,
                    ..ButtonStyle::default()
                },
            )
            .clicked()
            {
                *action = Some(CampaignAction::Recruit {
                    province,
                    unit: unit.clone(),
                });
            }
        }
    });
}

/// The selected province and its settlement: what everyone knows of it,
/// and for the player's own its people, order, taxes, buildings and
/// recruitment, each with its control.
pub fn province_panel(ctx: &egui::Context, model: &CampaignModel<'_>) -> Option<CampaignAction> {
    let province = model.province?;
    let def = model.map.provinces.get(usize::from(province.0))?;
    let row = model.view.provinces.get(usize::from(province.0))?;
    let l = &model.regs.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_province",
        None,
        |w| {
            w.anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0))
                .resizable(false)
                .default_width(300.0)
        },
        |ui| {
            widgets::label(
                ui,
                "name",
                Some(&def.name_key),
                RichText::new(l.get(&def.name_key)).heading(),
            );
            widgets::label(
                ui,
                "owner",
                Some("il.campaign.owner"),
                l.fmt(
                    "il.campaign.owner",
                    &[(
                        "faction",
                        &l.get(faction_name_key(model.view, model.regs, row.owner)),
                    )],
                ),
            );
            widgets::label(
                ui,
                "settlement",
                Some("il.campaign.settlement"),
                l.fmt(
                    "il.campaign.settlement",
                    &[
                        ("name", &l.get(&def.settlement.name_key)),
                        ("tier", &def.settlement.tier),
                    ],
                ),
            );
            widgets::label(
                ui,
                "terrain",
                Some("il.campaign.terrain_line"),
                l.fmt(
                    "il.campaign.terrain_line",
                    &[("terrain", &l.get(terrain_key(&def.terrain)))],
                ),
            );
            widgets::group(ui, "goods", |ui| {
                for resource in &def.resources {
                    let name = model
                        .map
                        .goods
                        .iter()
                        .find(|g| g.kind == resource.kind)
                        .map_or("il.campaign.unknown", |g| g.name_key.as_str());
                    widgets::label(
                        ui,
                        &resource.kind,
                        Some("il.campaign.good"),
                        l.fmt(
                            "il.campaign.good",
                            &[("good", &l.get(name)), ("value", &resource.value)],
                        ),
                    );
                }
            });
            if let Some(own) = &row.own {
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| own_rows(ui, model, province, own, &mut action));
            }
        },
    );
    action
}

fn soldiers(army: &ArmyView) -> u32 {
    army.regiments.iter().map(|r| u32::from(r.count)).sum()
}

/// The armies that stand in the selected province, and the selected one
/// in full: its general, its march, its regiments, and for the player's
/// own the orders it takes.
pub fn army_panel(ctx: &egui::Context, model: &CampaignModel<'_>) -> Option<CampaignAction> {
    let province = model.province?;
    let here: Vec<&ArmyView> = model
        .view
        .armies
        .iter()
        .filter(|a| a.province == province)
        .collect();
    if here.is_empty() {
        return None;
    }
    let l = &model.regs.locale;
    let regs = model.regs;
    let orders = may_order(model);
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_army",
        Some(("il.campaign.armies", l.get("il.campaign.armies"))),
        |w| {
            w.anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 8.0))
                .collapsible(false)
                .resizable(false)
                .default_width(300.0)
        },
        |ui| {
            widgets::group(ui, "army", |ui| {
                for army in &here {
                    if widgets::selectable(
                        ui,
                        &army.id.0.to_string(),
                        Some("il.campaign.army_row"),
                        model.army == Some(army.id),
                        l.fmt(
                            "il.campaign.army_row",
                            &[
                                (
                                    "faction",
                                    &l.get(faction_name_key(model.view, regs, army.faction)),
                                ),
                                ("regiments", &army.regiments.len()),
                                ("soldiers", &soldiers(army)),
                            ],
                        ),
                    )
                    .clicked()
                    {
                        action = Some(CampaignAction::SelectArmy(army.id));
                    }
                }
            });
            let Some(army) = here.iter().find(|a| Some(a.id) == model.army) else {
                return;
            };
            ui.separator();
            widgets::label(
                ui,
                "general",
                Some("il.campaign.general"),
                l.fmt(
                    "il.campaign.general",
                    &[
                        ("unit", &l.get(unit_name_key(regs, &army.general_unit))),
                        ("rank", &army.general_rank),
                    ],
                ),
            );
            if let Some(own) = &army.own {
                widgets::label(
                    ui,
                    "movement",
                    Some("il.campaign.movement"),
                    l.fmt(
                        "il.campaign.movement",
                        &[(
                            "points",
                            &format!("{:.0}", own.movement_left.to_f32_render()),
                        )],
                    ),
                );
                if let Some(to) = own.path.last() {
                    ui.horizontal(|ui| {
                        widgets::label(
                            ui,
                            "marching",
                            Some("il.campaign.marching"),
                            l.fmt(
                                "il.campaign.marching",
                                &[
                                    ("to", &l.get(province_name_key(model.map, *to))),
                                    ("turns", &own.turns),
                                ],
                            ),
                        );
                        if widgets::button_styled(
                            ui,
                            "halt",
                            Some("il.campaign.halt"),
                            l.get("il.campaign.halt"),
                            ButtonStyle {
                                small: true,
                                enabled: orders,
                                ..ButtonStyle::default()
                            },
                        )
                        .clicked()
                        {
                            action = Some(CampaignAction::Halt { army: army.id });
                        }
                    });
                } else {
                    widgets::weak_key(ui, l, "move_hint", "il.campaign.move_hint");
                }
            }
            let mine = army.own.is_some();
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    widgets::group(ui, "regiment", |ui| {
                        for regiment in &army.regiments {
                            widgets::group(ui, regiment.id, |ui| {
                                ui.horizontal(|ui| {
                                    if mine {
                                        let mut ticked = model.split.contains(&regiment.id);
                                        if widgets::checkbox(ui, "split", None, &mut ticked, "")
                                            .changed()
                                        {
                                            action = Some(CampaignAction::ToggleSplit(regiment.id));
                                        }
                                    }
                                    widgets::label(
                                        ui,
                                        "row",
                                        Some("il.campaign.regiment"),
                                        l.fmt(
                                            "il.campaign.regiment",
                                            &[
                                                (
                                                    "unit",
                                                    &l.get(unit_name_key(regs, &regiment.unit)),
                                                ),
                                                ("count", &regiment.count),
                                                ("xp", &regiment.experience_points),
                                            ],
                                        ),
                                    );
                                    if mine
                                        && widgets::button_styled(
                                            ui,
                                            "disband",
                                            Some("il.campaign.disband"),
                                            l.get("il.campaign.disband"),
                                            ButtonStyle {
                                                small: true,
                                                enabled: orders,
                                                ..ButtonStyle::default()
                                            },
                                        )
                                        .clicked()
                                    {
                                        action = Some(CampaignAction::Disband {
                                            army: army.id,
                                            regiment: regiment.id,
                                        });
                                    }
                                });
                            });
                        }
                    });
                });
            if !mine {
                return;
            }
            ui.horizontal(|ui| {
                let ticked = army
                    .regiments
                    .iter()
                    .filter(|r| model.split.contains(&r.id))
                    .count();
                if widgets::button_styled(
                    ui,
                    "split",
                    Some("il.campaign.split"),
                    l.get("il.campaign.split"),
                    ButtonStyle {
                        small: true,
                        enabled: orders && ticked > 0 && ticked < army.regiments.len(),
                        ..ButtonStyle::default()
                    },
                )
                .clicked()
                {
                    action = Some(CampaignAction::Split { army: army.id });
                }
                widgets::group(ui, "merge", |ui| {
                    for other in here
                        .iter()
                        .filter(|o| o.id != army.id && o.faction == army.faction)
                    {
                        if widgets::button_styled(
                            ui,
                            &other.id.0.to_string(),
                            Some("il.campaign.merge"),
                            l.fmt("il.campaign.merge", &[("army", &other.id.0)]),
                            ButtonStyle {
                                small: true,
                                enabled: orders,
                                ..ButtonStyle::default()
                            },
                        )
                        .clicked()
                        {
                            action = Some(CampaignAction::Merge {
                                into: army.id,
                                from: other.id,
                            });
                        }
                    }
                });
            });
        },
    );
    action
}

/// The end of the turn: whose move it is, and the button that ends the
/// player's.
pub fn end_turn_panel(ctx: &egui::Context, model: &CampaignModel<'_>) -> Option<CampaignAction> {
    let l = &model.regs.locale;
    let orders = may_order(model);
    let phase = if orders {
        "il.campaign.phase.orders"
    } else if model.report {
        "il.campaign.phase.report"
    } else if model.marching {
        "il.campaign.phase.marches"
    } else if matches!(model.view.waiting, Waiting::Battle(_)) {
        "il.campaign.phase.battle"
    } else {
        "il.campaign.phase.resolving"
    };
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_turn",
        None,
        |w| {
            w.anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-8.0, -8.0))
                .resizable(false)
        },
        |ui| {
            ui.vertical_centered(|ui| {
                widgets::label_key(ui, l, "phase", phase);
                // What is left undone, each a way to its screen; the turn
                // ends all the same (decision of 2026-12-18). The notes
                // stand above the button, so the button, at the foot of
                // a panel anchored by its foot, never moves under a click.
                if orders {
                    widgets::group(ui, "idle", |ui| {
                        for (id, key, n, screen) in idle_notes(model) {
                            if widgets::clickable_label(
                                ui,
                                id,
                                Some(key),
                                RichText::new(l.fmt(key, &[("n", &n)])).weak(),
                            )
                            .clicked()
                            {
                                action = Some(CampaignAction::Open(screen));
                            }
                        }
                    });
                }
                if widgets::button_styled(
                    ui,
                    "end_turn",
                    Some("il.campaign.end_turn"),
                    RichText::new(l.get("il.campaign.end_turn")).heading(),
                    ButtonStyle {
                        enabled: orders,
                        ..ButtonStyle::default()
                    },
                )
                .clicked()
                {
                    action = Some(CampaignAction::EndTurn);
                }
            });
        },
    );
    action
}

/// The turn log: the orders given and what was seen to happen, the
/// newest line last.
pub fn turn_log(ctx: &egui::Context, model: &CampaignModel<'_>) {
    let l = &model.regs.locale;
    widgets::window(
        ctx,
        "campaign_log",
        Some(("il.campaign.log.title", l.get("il.campaign.log.title"))),
        |w| {
            w.anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(8.0, -8.0))
                .collapsible(false)
                .resizable(false)
                .default_width(360.0)
        },
        |ui| {
            egui::ScrollArea::vertical()
                .max_height(130.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if model.log.is_empty() {
                        widgets::weak_key(ui, l, "none", "il.campaign.log.none");
                    }
                    widgets::group(ui, "line", |ui| {
                        for (i, line) in model.log.iter().enumerate() {
                            widgets::label(ui, &i.to_string(), Some(line.key), line.render(l));
                        }
                    });
                });
        },
    );
}

/// What each engine faction chose at its last turn and how it scored it
/// (decision of 2026-12-17: only in a session started with the debug
/// flag). `debug` is the debug view, which alone holds the choices; the
/// action's name is the one its action set gives it.
pub fn campaign_ai_overlay(ctx: &egui::Context, debug: &CampaignView, regs: &Registries) {
    let l = &regs.locale;
    widgets::window(
        ctx,
        "campaign_ai",
        Some(("il.campaign.ai.title", l.get("il.campaign.ai.title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -8.0))
                .collapsible(false)
                .resizable(false)
        },
        |ui| {
            widgets::weak_key(ui, l, "not_fair", "il.campaign.ai.not_fair");
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| {
                    for faction in debug.factions.iter().filter(|f| !f.ai.is_empty()) {
                        widgets::group(ui, faction.id.0, |ui| {
                            let key = faction_name_key(debug, regs, faction.id);
                            widgets::label(
                                ui,
                                "name",
                                Some(key),
                                RichText::new(l.get(key)).strong(),
                            );
                            for (i, choice) in faction.ai.iter().enumerate() {
                                widgets::label(
                                    ui,
                                    &format!("choice.{i}"),
                                    None,
                                    RichText::new(format!(
                                        "{:?}  {}  {:.2}",
                                        choice.channel,
                                        choice.action,
                                        choice.score.to_f32_render()
                                    ))
                                    .monospace(),
                                );
                            }
                        });
                    }
                });
        },
    );
}
