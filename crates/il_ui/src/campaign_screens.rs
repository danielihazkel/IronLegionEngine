//! The campaign's screens over its map (T5-052): the New campaign form of
//! the main menu, the choice a battle of the player's waits for, the line
//! shown while the engine fights one, and the screens a campaign ends
//! with. Each is a function over a model that returns the click.

use egui::RichText;
use il_core::Scalar;
use il_data::{CampaignMap, ContentId, Locale, Registries};
use il_sim_battle::Weather;
use il_sim_campaign::{BattleForceView, CampaignView, PendingBattleView};

use crate::campaign::{faction_name_key, province_name_key, unit_name_key};
use crate::widgets::{self, ButtonStyle, ChoiceItem};

/// A campaign map a game offers, and the factions a person may take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CampaignChoice {
    pub id: ContentId,
    pub name_key: String,
    /// The factions of its start, in their order: id and name key.
    pub factions: Vec<(ContentId, String)>,
}

/// What the New campaign form chooses from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewCampaignCatalog {
    pub maps: Vec<CampaignChoice>,
}

impl NewCampaignCatalog {
    /// Every campaign map of the content that is not withdrawn, by id.
    pub fn of(regs: &Registries) -> Self {
        let mut maps: Vec<CampaignChoice> = regs
            .campaign_maps
            .iter()
            .filter(|(_, map)| map.deprecated.is_none())
            .map(|(_, map)| CampaignChoice {
                id: map.id.clone(),
                name_key: map.name_key.clone(),
                factions: map
                    .start
                    .factions
                    .iter()
                    .map(|f| {
                        let name = regs
                            .factions
                            .lookup(&f.faction)
                            .map_or_else(String::new, |h| regs.factions.get(h).name_key.clone());
                        (f.faction.clone(), name)
                    })
                    .collect(),
            })
            .collect();
        maps.sort_by(|a, b| a.id.cmp(&b.id));
        Self { maps }
    }
}

/// The form's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCampaignState {
    /// Index into the catalog's maps.
    pub map: usize,
    /// Index into that map's factions.
    pub faction: usize,
    pub seed: String,
}

impl NewCampaignState {
    pub fn new(seed: u64) -> Self {
        Self {
            map: 0,
            faction: 0,
            seed: seed.to_string(),
        }
    }

    /// The seed, when the field holds a whole number.
    pub fn seed(&self) -> Option<u64> {
        self.seed.trim().parse().ok()
    }

    /// The map and the faction chosen, and the seed: what a campaign is
    /// started with. `None` while the form cannot start one.
    pub fn chosen(&self, catalog: &NewCampaignCatalog) -> Option<(ContentId, ContentId, u64)> {
        let map = catalog.maps.get(self.map)?;
        let (faction, _) = map.factions.get(self.faction)?;
        Some((map.id.clone(), faction.clone(), self.seed()?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewCampaignAction {
    Start,
    Back,
}

/// The New campaign form: the campaign, the faction to play, the seed.
pub fn new_campaign_screen(
    ctx: &egui::Context,
    state: &mut NewCampaignState,
    catalog: &NewCampaignCatalog,
    l: &Locale,
) -> Option<NewCampaignAction> {
    let mut action = None;
    widgets::window(
        ctx,
        "new_campaign",
        Some(("il.new_campaign.title", l.get("il.new_campaign.title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
        },
        |ui| {
            if catalog.maps.is_empty() {
                widgets::label_key(ui, l, "none", "il.new_campaign.none");
            } else {
                let maps: Vec<ChoiceItem> = catalog
                    .maps
                    .iter()
                    .map(|m| ChoiceItem {
                        value: m.id.to_string(),
                        text: l.get(&m.name_key).to_string(),
                    })
                    .collect();
                ui.horizontal(|ui| {
                    widgets::label_key(ui, l, "map_label", "il.new_campaign.map");
                    if widgets::choice(
                        ui,
                        "map",
                        Some("il.new_campaign.map"),
                        &mut state.map,
                        &maps,
                    ) {
                        state.faction = 0;
                    }
                });
                state.map = state.map.min(catalog.maps.len() - 1);
                let factions: Vec<ChoiceItem> = catalog.maps[state.map]
                    .factions
                    .iter()
                    .map(|(id, name)| ChoiceItem {
                        value: id.to_string(),
                        text: l.get(name).to_string(),
                    })
                    .collect();
                state.faction = state.faction.min(factions.len().saturating_sub(1));
                ui.horizontal(|ui| {
                    widgets::label_key(ui, l, "faction_label", "il.new_campaign.faction");
                    widgets::choice(
                        ui,
                        "faction",
                        Some("il.new_campaign.faction"),
                        &mut state.faction,
                        &factions,
                    );
                });
                ui.horizontal(|ui| {
                    widgets::label_key(ui, l, "seed_label", "il.new_campaign.seed");
                    widgets::text_edit(
                        ui,
                        "seed",
                        Some("il.new_campaign.seed"),
                        &mut state.seed,
                        |t| t.desired_width(160.0),
                    );
                });
                if state.seed().is_none() {
                    widgets::label_key(ui, l, "bad_seed", "il.new_campaign.bad_seed");
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button_styled(
                    ui,
                    "start",
                    Some("il.new_campaign.start"),
                    l.get("il.new_campaign.start"),
                    ButtonStyle {
                        enabled: state.chosen(catalog).is_some(),
                        ..ButtonStyle::default()
                    },
                )
                .clicked()
                {
                    action = Some(NewCampaignAction::Start);
                }
                if widgets::button_key(ui, l, "back", "il.new_campaign.back").clicked() {
                    action = Some(NewCampaignAction::Back);
                }
            });
        },
    );
    action
}

/// What the battle's choice shows: the battle as those who fight it see
/// it (decision of 2026-12-15: both forces, the ground and the odds).
pub struct BattleChoiceModel<'a> {
    pub view: &'a CampaignView,
    pub map: &'a CampaignMap,
    pub regs: &'a Registries,
    pub battle: &'a PendingBattleView,
    /// Why the battle could not be opened, when Fight was tried and failed.
    pub error: Option<&'a str>,
}

/// How the player has a battle of theirs resolved (SIM-CAMP-044).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BattleChoice {
    /// Fought here, the player commanding their side.
    Fight,
    /// The engine plays both sides, unseen.
    Simulate,
    /// The formula's result at once.
    Formula,
}

pub fn weather_key(weather: Weather) -> &'static str {
    match weather {
        Weather::Clear => "il.weather.clear",
        Weather::Rain => "il.weather.rain",
        Weather::Fog => "il.weather.fog",
    }
}

fn forces(
    ui: &mut egui::Ui,
    id: &str,
    title: &str,
    forces: &[BattleForceView],
    m: &BattleChoiceModel<'_>,
) {
    let l = &m.regs.locale;
    widgets::group(ui, id, |ui| {
        ui.vertical(|ui| {
            widgets::label(
                ui,
                "title",
                Some(title),
                RichText::new(l.get(title)).strong(),
            );
            for (i, force) in forces.iter().enumerate() {
                let faction = l.get(faction_name_key(m.view, m.regs, force.faction));
                let mut line = match force.army {
                    Some(army) => l.fmt(
                        "il.campaign.battle.army",
                        &[("faction", &faction), ("army", &army.0)],
                    ),
                    None => l.fmt("il.campaign.battle.garrison", &[("faction", &faction)]),
                };
                if let Some(rank) = force.general_rank.filter(|r| *r > 0) {
                    line.push_str(" · ");
                    line.push_str(&l.fmt("il.campaign.battle.general", &[("rank", &rank)]));
                }
                if force.reinforcement {
                    line.push_str(" · ");
                    line.push_str(l.get("il.campaign.battle.arrives"));
                }
                widgets::label(ui, &format!("{i}.force"), None, line);
                for (j, regiment) in force.regiments.iter().enumerate() {
                    widgets::label(
                        ui,
                        &format!("{i}.regiment.{j}"),
                        Some("il.campaign.battle.regiment"),
                        l.fmt(
                            "il.campaign.battle.regiment",
                            &[
                                ("unit", &l.get(unit_name_key(m.regs, &regiment.unit))),
                                ("count", &regiment.count),
                            ],
                        ),
                    );
                }
            }
        });
    });
}

/// The choice a battle of the player's waits for.
pub fn battle_choice(ctx: &egui::Context, m: &BattleChoiceModel<'_>) -> Option<BattleChoice> {
    let l = &m.regs.locale;
    let b = m.battle;
    let mut choice = None;
    widgets::window(
        ctx,
        "campaign_battle",
        Some((
            "il.campaign.battle.title",
            l.get("il.campaign.battle.title"),
        )),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(560.0)
        },
        |ui| {
            widgets::label(
                ui,
                "where",
                Some("il.campaign.battle.where"),
                RichText::new(l.fmt(
                    "il.campaign.battle.where",
                    &[
                        (
                            "attacker",
                            &l.get(faction_name_key(m.view, m.regs, b.attacker)),
                        ),
                        (
                            "defender",
                            &l.get(faction_name_key(m.view, m.regs, b.defender)),
                        ),
                        ("province", &l.get(province_name_key(m.map, b.province))),
                    ],
                ))
                .heading(),
            );
            let ground = m
                .regs
                .maps
                .lookup(&b.map)
                .map_or("il.campaign.unknown", |h| {
                    m.regs.maps.get(h).name_key.as_str()
                });
            widgets::label(
                ui,
                "ground",
                Some("il.campaign.battle.ground"),
                l.fmt(
                    "il.campaign.battle.ground",
                    &[
                        ("map", &l.get(ground)),
                        ("weather", &l.get(weather_key(b.weather))),
                    ],
                ),
            );
            widgets::label(
                ui,
                "odds",
                Some("il.campaign.battle.odds"),
                l.fmt(
                    "il.campaign.battle.odds",
                    &[
                        (
                            "attacker",
                            &format!("{:.0}", b.strength_attacker.to_f32_render()),
                        ),
                        (
                            "defender",
                            &format!("{:.0}", b.strength_defender.to_f32_render()),
                        ),
                        (
                            "chance",
                            &format!("{:.0}", b.attacker_chance.to_f32_render() * 100.0),
                        ),
                    ],
                ),
            );
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.horizontal_top(|ui| {
                        forces(
                            ui,
                            "attackers",
                            "il.campaign.battle.attackers",
                            &b.attackers,
                            m,
                        );
                        forces(
                            ui,
                            "defenders",
                            "il.campaign.battle.defenders",
                            &b.defenders,
                            m,
                        );
                    });
                });
            if let Some(error) = m.error {
                widgets::label(
                    ui,
                    "error",
                    Some("il.campaign.battle.failed"),
                    l.fmt("il.campaign.battle.failed", &[("error", &error)]),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                for (id, key, c) in [
                    ("fight", "il.campaign.battle.fight", BattleChoice::Fight),
                    (
                        "simulate",
                        "il.campaign.battle.simulate",
                        BattleChoice::Simulate,
                    ),
                    (
                        "formula",
                        "il.campaign.battle.formula",
                        BattleChoice::Formula,
                    ),
                ] {
                    if widgets::button_key(ui, l, id, key).clicked() {
                        choice = Some(c);
                    }
                }
            });
        },
    );
    choice
}

/// How far a battle the engine fights has come.
pub struct SimulatingModel<'a> {
    pub tick: u32,
    /// The tick it is cut at if it has not ended by then.
    pub max_ticks: u32,
    /// Each side's name and the soldiers it has left.
    pub sides: &'a [(String, u32)],
    pub locale: &'a Locale,
}

/// The line shown while the engine fights a battle. True when the player
/// stops waiting: the formula's result is taken in the battle's place.
pub fn simulating(ctx: &egui::Context, m: &SimulatingModel<'_>) -> bool {
    let l = m.locale;
    let mut stop = false;
    widgets::window(
        ctx,
        "campaign_simulating",
        Some((
            "il.campaign.simulating.title",
            l.get("il.campaign.simulating.title"),
        )),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
        },
        |ui| {
            let fraction = if m.max_ticks == 0 {
                0.0
            } else {
                (f64::from(m.tick) / f64::from(m.max_ticks)) as f32
            };
            widgets::bar(
                ui,
                "progress",
                Some("il.campaign.simulating.tick"),
                fraction,
                l.fmt(
                    "il.campaign.simulating.tick",
                    &[("tick", &m.tick), ("max", &m.max_ticks)],
                ),
                |b| b,
            );
            for (i, (name, standing)) in m.sides.iter().enumerate() {
                widgets::label(
                    ui,
                    &format!("side.{i}"),
                    Some("il.campaign.simulating.side"),
                    l.fmt(
                        "il.campaign.simulating.side",
                        &[("side", name), ("count", standing)],
                    ),
                );
            }
            ui.add_space(8.0);
            stop = widgets::button_key(ui, l, "stop", "il.campaign.simulating.stop").clicked();
        },
    );
    stop
}

/// What an ending screen's click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndAction {
    /// The load screen.
    Load,
    /// Leave the campaign for the main menu.
    Menu,
    /// Close the screen and play on.
    PlayOn,
}

/// The player's faction is destroyed (decision of 2026-12-17).
pub struct DefeatModel<'a> {
    /// The faction's name.
    pub faction: &'a str,
    /// "Winter, 271 BC · turn 37".
    pub date: &'a str,
    /// The faction that took its last province, when one did.
    pub by: Option<&'a str>,
    pub turns: u32,
    /// The most provinces it held while this session played it.
    pub peak_provinces: u16,
    /// A load screen exists to go to.
    pub can_load: bool,
    pub locale: &'a Locale,
}

pub fn defeat_screen(ctx: &egui::Context, m: &DefeatModel<'_>) -> Option<EndAction> {
    let l = m.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_defeat",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
        },
        |ui| {
            widgets::label(
                ui,
                "title",
                Some("il.campaign.defeat.title"),
                RichText::new(l.fmt("il.campaign.defeat.title", &[("faction", &m.faction)]))
                    .heading(),
            );
            widgets::label(ui, "date", None, m.date);
            if let Some(by) = m.by {
                widgets::label(
                    ui,
                    "by",
                    Some("il.campaign.defeat.by"),
                    l.fmt("il.campaign.defeat.by", &[("by", &by)]),
                );
            }
            widgets::label(
                ui,
                "figures",
                Some("il.campaign.defeat.figures"),
                l.fmt(
                    "il.campaign.defeat.figures",
                    &[("turns", &m.turns), ("provinces", &m.peak_provinces)],
                ),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if m.can_load
                    && widgets::button_key(ui, l, "load", "il.campaign.defeat.load").clicked()
                {
                    action = Some(EndAction::Load);
                }
                if widgets::button_key(ui, l, "menu", "il.campaign.defeat.menu").clicked() {
                    action = Some(EndAction::Menu);
                }
            });
        },
    );
    action
}

/// A faction has won the campaign; play may go on (SIM-CAMP-006).
pub struct VictoryModel<'a> {
    /// The winner's name.
    pub winner: &'a str,
    /// The winner is the player's faction.
    pub yours: bool,
    pub date: &'a str,
    pub turns: u32,
    pub locale: &'a Locale,
}

pub fn victory_screen(ctx: &egui::Context, m: &VictoryModel<'_>) -> Option<EndAction> {
    let l = m.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_victory",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(420.0)
        },
        |ui| {
            widgets::label(
                ui,
                "title",
                Some("il.campaign.victory.title"),
                RichText::new(l.fmt("il.campaign.victory.title", &[("faction", &m.winner)]))
                    .heading(),
            );
            widgets::label_key(
                ui,
                l,
                "whose",
                if m.yours {
                    "il.campaign.victory.yours"
                } else {
                    "il.campaign.victory.theirs"
                },
            );
            widgets::label(
                ui,
                "figures",
                Some("il.campaign.victory.figures"),
                l.fmt(
                    "il.campaign.victory.figures",
                    &[("date", &m.date), ("turns", &m.turns)],
                ),
            );
            ui.add_space(8.0);
            if widgets::button_key(ui, l, "play_on", "il.campaign.victory.play_on").clicked() {
                action = Some(EndAction::PlayOn);
            }
        },
    );
    action
}
