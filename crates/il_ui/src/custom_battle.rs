//! The custom battle builder (T2-091, REQ-UI-007, REQ-SIM-063; plan
//! decision 12, I16, I17): a map from the registry (weather limited to its
//! `weather_allowed`, a seed, a time limit), two to four sides, each with a
//! faction, a controller (you, the engine AI, an idle player), a general and
//! roster rows of the faction's units. `to_setup` turns the draft into a
//! positionless `BattleSetup` (so the battle opens in Deployment) or names
//! what is wrong. The app writes the JSON5 file on Save.

use egui::RichText;
use il_core::PlayerId;
use il_data::{ContentId, Locale, UnitCategory};
use il_sim_battle::{
    BattleSetup, GeneralSetup, RegimentSetup, SOLDIER_CAP, SideSetup, UnitGroupSetup, VictoryRules,
    Weather,
};

/// Roster limits (decision 12).
pub const MIN_SIDES: usize = 2;
pub const MAX_SIDES: usize = 4;
pub const MAX_COUNT: u16 = 1000;
pub const MAX_EXPERIENCE: u8 = 9;
pub const TIME_LIMIT_MINUTES: (u32, u32) = (1, 120);
/// Ticks per minute of battle time.
pub const TICKS_PER_MINUTE: u32 = 1200;
/// The remove-row button (a minus sign, not a word).
const MINUS: &str = "\u{2212}";

use crate::widgets::{self, ChoiceItem};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitChoice {
    pub id: ContentId,
    pub name: String,
    pub category: UnitCategory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactionChoice {
    pub id: ContentId,
    pub name: String,
    /// The faction's units that are not generals.
    pub units: Vec<UnitChoice>,
    /// The faction's general-category units (every general in the registry
    /// when it lists none, plan I16).
    pub generals: Vec<UnitChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapChoice {
    pub id: ContentId,
    pub name: String,
    /// Deployment polygons: the most sides the map takes.
    pub zones: usize,
    /// `weather_allowed`, lower-case names.
    pub weather: Vec<String>,
}

/// What the builder offers, built by the app from the registries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuilderCatalog {
    pub maps: Vec<MapChoice>,
    pub factions: Vec<FactionChoice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controller {
    You,
    EngineAi,
    Idle,
}

/// One unit group of a regiment row (T3-041, SIM-FORM-012).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDraft {
    /// Index into the faction's `units`.
    pub unit: usize,
    pub count: u16,
    pub experience: u8,
}

/// One regiment of a side: its unit groups in order (one for a plain
/// regiment; `+ unit` adds another, SIM-FORM-012).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowDraft {
    pub groups: Vec<GroupDraft>,
}

impl RowDraft {
    pub fn single(unit: usize, count: u16, experience: u8) -> Self {
        Self {
            groups: vec![GroupDraft {
                unit,
                count,
                experience,
            }],
        }
    }

    /// Soldiers in the regiment.
    pub fn count(&self) -> u32 {
        self.groups.iter().map(|g| u32::from(g.count)).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideDraft {
    /// Index into the catalog's factions.
    pub faction: usize,
    pub controller: Controller,
    /// Index into the faction's `generals`.
    pub general: usize,
    pub rows: Vec<RowDraft>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuilderState {
    pub map: usize,
    pub seed: u64,
    /// Index into the map's weather list.
    pub weather: usize,
    pub time_limit_minutes: u32,
    pub sides: Vec<SideDraft>,
    /// The scenario file's stem for Save.
    pub name: String,
    /// The last failure (localised), shown under the buttons.
    pub error: Option<String>,
    /// Save asked once over an existing file; the next click overwrites.
    pub confirm_overwrite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuilderAction {
    Start,
    Save,
    /// Draw a fresh seed (the app owns the clock).
    RandomSeed,
    Back,
}

/// Why a draft is not a battle (`il.custom.err.*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    NoMap,
    TooFewSides,
    TooManySides { zones: usize },
    SeveralYou,
    EmptySide { side: usize },
    BadCount { side: usize },
    OverCap { soldiers: u32 },
    NoGeneral { side: usize },
}

impl BuildError {
    pub fn key(&self) -> &'static str {
        match self {
            BuildError::NoMap => "il.custom.err.no_map",
            BuildError::TooFewSides => "il.custom.err.too_few_sides",
            BuildError::TooManySides { .. } => "il.custom.err.too_many_sides",
            BuildError::SeveralYou => "il.custom.err.several_you",
            BuildError::EmptySide { .. } => "il.custom.err.empty_side",
            BuildError::BadCount { .. } => "il.custom.err.bad_count",
            BuildError::OverCap { .. } => "il.custom.err.over_cap",
            BuildError::NoGeneral { .. } => "il.custom.err.no_general",
        }
    }

    pub fn text(&self, l: &Locale) -> String {
        match self {
            BuildError::TooManySides { zones } => l.fmt(self.key(), &[("zones", zones)]),
            BuildError::EmptySide { side }
            | BuildError::BadCount { side }
            | BuildError::NoGeneral { side } => l.fmt(self.key(), &[("side", &(side + 1))]),
            BuildError::OverCap { soldiers } => {
                l.fmt(self.key(), &[("soldiers", soldiers), ("cap", &SOLDIER_CAP)])
            }
            _ => l.get(self.key()).to_string(),
        }
    }
}

fn weather_from(name: &str) -> Weather {
    match name {
        "rain" => Weather::Rain,
        "fog" => Weather::Fog,
        _ => Weather::Clear,
    }
}

impl BuilderState {
    /// Two sides: you with the first faction, the engine with the second (or
    /// the first again), one row of the faction's first unit each.
    pub fn default_for(catalog: &BuilderCatalog, seed: u64) -> Self {
        let side = |faction: usize, controller: Controller| SideDraft {
            faction,
            controller,
            general: 0,
            rows: vec![RowDraft::single(0, 120, 0)],
        };
        let second = usize::from(catalog.factions.len() > 1);
        Self {
            map: 0,
            seed,
            weather: 0,
            time_limit_minutes: 40,
            sides: vec![side(0, Controller::You), side(second, Controller::EngineAi)],
            name: format!("custom_{seed}"),
            error: None,
            confirm_overwrite: false,
        }
    }

    /// Soldiers in the draft, generals included.
    pub fn soldiers(&self) -> u32 {
        self.sides
            .iter()
            .map(|s| 1 + s.rows.iter().map(RowDraft::count).sum::<u32>())
            .sum()
    }

    /// The `BattleSetup` for the draft (plan I16): you are player 0, idle
    /// sides 1, 2, …, the engine's sides player 255 (decision 12);
    /// deployment zone = side index; no positions, so Deployment opens.
    pub fn to_setup(&self, catalog: &BuilderCatalog) -> Result<BattleSetup, BuildError> {
        let map = catalog.maps.get(self.map).ok_or(BuildError::NoMap)?;
        if self.sides.len() < MIN_SIDES {
            return Err(BuildError::TooFewSides);
        }
        if self.sides.len() > MAX_SIDES.min(map.zones) {
            return Err(BuildError::TooManySides { zones: map.zones });
        }
        if self
            .sides
            .iter()
            .filter(|s| s.controller == Controller::You)
            .count()
            > 1
        {
            return Err(BuildError::SeveralYou);
        }
        let soldiers = self.soldiers();
        if soldiers > SOLDIER_CAP {
            return Err(BuildError::OverCap { soldiers });
        }
        let mut next_idle = 1u8;
        let mut next_id = 1u32;
        let mut sides = Vec::new();
        for (i, s) in self.sides.iter().enumerate() {
            let faction = catalog.factions.get(s.faction).ok_or(BuildError::NoMap)?;
            if s.rows.is_empty() {
                return Err(BuildError::EmptySide { side: i });
            }
            let general = faction
                .generals
                .get(s.general)
                .ok_or(BuildError::NoGeneral { side: i })?;
            let player = match s.controller {
                Controller::You => PlayerId(0),
                Controller::EngineAi => PlayerId::ENGINE_AI,
                Controller::Idle => {
                    let p = PlayerId(next_idle);
                    next_idle += 1;
                    p
                }
            };
            let mut regiments = Vec::new();
            for r in &s.rows {
                if r.groups.is_empty() || r.count() > u32::from(u16::MAX) {
                    return Err(BuildError::BadCount { side: i });
                }
                let mut groups = Vec::with_capacity(r.groups.len());
                for g in &r.groups {
                    if g.count == 0 || g.count > MAX_COUNT {
                        return Err(BuildError::BadCount { side: i });
                    }
                    let unit = faction
                        .units
                        .get(g.unit)
                        .ok_or(BuildError::EmptySide { side: i })?;
                    groups.push(UnitGroupSetup {
                        unit_type: unit.id.clone(),
                        count: g.count,
                        experience: g.experience.min(MAX_EXPERIENCE),
                    });
                }
                // One group is the shorthand, more the composition
                // (SIM-FORM-012, T3-041).
                regiments.push(if groups.len() == 1 {
                    let g = groups.remove(0);
                    RegimentSetup {
                        experience: Some(g.experience),
                        ..RegimentSetup::single(next_id, g.unit_type, g.count)
                    }
                } else {
                    RegimentSetup::mixed(next_id, groups)
                });
                next_id += 1;
            }
            sides.push(SideSetup {
                faction: faction.id.clone(),
                player,
                deployment_zone: i as u8,
                general: GeneralSetup {
                    unit_type: general.id.clone(),
                    rank: 1,
                    name_key: String::new(),
                    bodyguard: None,
                },
                regiments,
                reinforcements: Vec::new(),
                ai_profile: None,
            });
        }
        Ok(BattleSetup {
            map_id: map.id.clone(),
            seed: self.seed,
            weather: map
                .weather
                .get(self.weather)
                .map_or(Weather::Clear, |w| weather_from(w)),
            time_of_day: 12,
            time_limit_ticks: self
                .time_limit_minutes
                .clamp(TIME_LIMIT_MINUTES.0, TIME_LIMIT_MINUTES.1)
                * TICKS_PER_MINUTE,
            reveal_deployment: false,
            sides,
            victory: VictoryRules::default(),
        })
    }
}

fn unit_items(units: &[UnitChoice]) -> Vec<ChoiceItem> {
    units
        .iter()
        .map(|u| ChoiceItem {
            value: u.id.to_string(),
            text: u.name.clone(),
        })
        .collect()
}

/// Draws the builder; returns the click, if any.
///
/// The panel is `custom`. A side is `custom.side.<n>`, a regiment of it
/// `…row.<k>`, a unit group of the regiment `…group.<g>` (`unit`, `count`,
/// `experience`).
pub fn custom_battle(
    ctx: &egui::Context,
    state: &mut BuilderState,
    catalog: &BuilderCatalog,
    locale: &Locale,
) -> Option<BuilderAction> {
    let l = locale;
    let mut action = None;
    widgets::window(
        ctx,
        "custom",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 24.0))
                .resizable(true)
                .default_width(760.0)
        },
        |ui| {
            widgets::heading_key(ui, l, "title", "il.custom.title");
            ui.add_space(8.0);
            egui::Grid::new("il_custom_top")
                .num_columns(2)
                .show(ui, |ui| {
                    widgets::label_key(ui, l, "map.label", "il.custom.map");
                    let maps: Vec<ChoiceItem> = catalog
                        .maps
                        .iter()
                        .map(|m| ChoiceItem {
                            value: m.id.to_string(),
                            text: m.name.clone(),
                        })
                        .collect();
                    if widgets::choice(ui, "map", Some("il.custom.map"), &mut state.map, &maps) {
                        state.weather = 0;
                    }
                    ui.end_row();
                    widgets::label_key(ui, l, "weather.label", "il.custom.weather");
                    let weather: Vec<ChoiceItem> = catalog
                        .maps
                        .get(state.map)
                        .map(|m| {
                            m.weather
                                .iter()
                                .map(|w| ChoiceItem {
                                    value: w.clone(),
                                    text: l.get(&format!("il.weather.{w}")).to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    widgets::choice(
                        ui,
                        "weather",
                        Some("il.custom.weather"),
                        &mut state.weather,
                        &weather,
                    );
                    ui.end_row();
                    widgets::label_key(ui, l, "seed.label", "il.custom.seed");
                    ui.horizontal(|ui| {
                        widgets::drag_value(
                            ui,
                            "seed",
                            Some("il.custom.seed"),
                            &mut state.seed,
                            None,
                            |d| d.speed(1.0),
                        );
                        if widgets::button_key(ui, l, "random", "il.custom.random").clicked() {
                            action = Some(BuilderAction::RandomSeed);
                        }
                    });
                    ui.end_row();
                    widgets::label_key(ui, l, "time_limit.label", "il.custom.time_limit");
                    widgets::slider(
                        ui,
                        "time_limit",
                        Some("il.custom.time_limit"),
                        &mut state.time_limit_minutes,
                        TIME_LIMIT_MINUTES.0..=TIME_LIMIT_MINUTES.1,
                        |s| s.suffix(l.get("il.custom.minutes")),
                    );
                    ui.end_row();
                });
            ui.separator();
            let mut remove_side = None;
            let n_sides = state.sides.len();
            for (i, side) in state.sides.iter_mut().enumerate() {
                ui.push_id(i, |ui| {
                    widgets::group(ui, format!("side.{i}"), |ui| {
                        if one_side(ui, i, side, catalog, n_sides, l) {
                            remove_side = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = remove_side {
                state.sides.remove(i);
            }
            let zones = catalog.maps.get(state.map).map_or(0, |m| m.zones);
            if state.sides.len() < MAX_SIDES.min(zones)
                && widgets::button_key(ui, l, "add_side", "il.custom.add_side").clicked()
            {
                let faction = state.sides.len() % catalog.factions.len().max(1);
                state.sides.push(SideDraft {
                    faction,
                    controller: Controller::EngineAi,
                    general: 0,
                    rows: vec![RowDraft::single(0, 120, 0)],
                });
            }
            widgets::label(
                ui,
                "total",
                Some("il.custom.total"),
                l.fmt(
                    "il.custom.total",
                    &[("soldiers", &state.soldiers()), ("cap", &SOLDIER_CAP)],
                ),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button_key(ui, l, "start", "il.custom.start").clicked() {
                    action = Some(BuilderAction::Start);
                }
                widgets::label_key(ui, l, "name.label", "il.custom.name");
                widgets::text_edit(ui, "name", Some("il.custom.name"), &mut state.name, |t| t);
                let save = if state.confirm_overwrite {
                    "il.custom.overwrite"
                } else {
                    "il.custom.save"
                };
                if widgets::button_key(ui, l, "save", save).clicked() {
                    action = Some(BuilderAction::Save);
                }
                if widgets::button_key(ui, l, "back", "il.menu.back").clicked() {
                    action = Some(BuilderAction::Back);
                }
            });
            if let Some(e) = &state.error {
                widgets::label(
                    ui,
                    "error",
                    None,
                    RichText::new(e).color(egui::Color32::from_rgb(255, 120, 120)),
                );
            }
        },
    );
    action
}

/// One side of the builder; true when its remove button was clicked.
fn one_side(
    ui: &mut egui::Ui,
    i: usize,
    side: &mut SideDraft,
    catalog: &BuilderCatalog,
    n_sides: usize,
    l: &Locale,
) -> bool {
    let mut remove = false;
    let faction = catalog.factions.get(side.faction);
    ui.horizontal(|ui| {
        widgets::label(
            ui,
            "title",
            Some("il.custom.side"),
            RichText::new(l.fmt("il.custom.side", &[("n", &(i + 1))])).strong(),
        );
        let factions: Vec<ChoiceItem> = catalog
            .factions
            .iter()
            .map(|f| ChoiceItem {
                value: f.id.to_string(),
                text: f.name.clone(),
            })
            .collect();
        if widgets::choice(ui, "faction", None, &mut side.faction, &factions) {
            side.general = 0;
            for r in &mut side.rows {
                for g in &mut r.groups {
                    g.unit = 0;
                }
            }
        }
        for (c, id, key) in [
            (Controller::You, "controller.you", "il.custom.you"),
            (
                Controller::EngineAi,
                "controller.engine",
                "il.custom.engine",
            ),
            (Controller::Idle, "controller.idle", "il.custom.idle"),
        ] {
            if widgets::selectable(ui, id, Some(key), side.controller == c, l.get(key)).clicked() {
                side.controller = c;
            }
        }
        if let Some(f) = faction {
            widgets::label_key(ui, l, "general.label", "il.custom.general");
            widgets::choice(
                ui,
                "general",
                Some("il.custom.general"),
                &mut side.general,
                &unit_items(&f.generals),
            );
        }
        if n_sides > MIN_SIDES
            && widgets::small_button_key(ui, l, "remove", "il.custom.remove_side").clicked()
        {
            remove = true;
        }
    });
    let mut remove_row = None;
    let n_rows = side.rows.len();
    // T3-041: a regiment is a column of unit groups; `+ unit` adds one
    // under the row, the minus on a group removes it, the minus on the
    // first group removes the regiment.
    egui::Grid::new("rows").num_columns(5).show(ui, |ui| {
        for (k, row) in side.rows.iter_mut().enumerate() {
            let mut remove_group = None;
            let n_groups = row.groups.len();
            for (gi, group) in row.groups.iter_mut().enumerate() {
                ui.push_id((k, gi), |ui| {
                    widgets::group(ui, format!("row.{k}.group.{gi}"), |ui| {
                        if let Some(f) = faction {
                            widgets::choice(
                                ui,
                                "unit",
                                None,
                                &mut group.unit,
                                &unit_items(&f.units),
                            );
                        }
                        widgets::drag_value(
                            ui,
                            "count",
                            Some("il.custom.soldiers"),
                            &mut group.count,
                            Some(1..=MAX_COUNT),
                            |d| d.suffix(l.get("il.custom.soldiers")),
                        );
                        widgets::drag_value(
                            ui,
                            "experience",
                            Some("il.custom.experience"),
                            &mut group.experience,
                            Some(0..=MAX_EXPERIENCE),
                            |d| d.prefix(l.get("il.custom.experience")),
                        );
                        if gi == 0 {
                            if widgets::small_button_key(ui, l, "add_unit", "il.custom.add_unit")
                                .clicked()
                            {
                                remove_group = Some(usize::MAX);
                            }
                            if n_rows > 1
                                && widgets::small_button(ui, "remove", None, MINUS).clicked()
                            {
                                remove_row = Some(k);
                            }
                        } else {
                            widgets::blank(ui);
                            if n_groups > 1
                                && widgets::small_button(ui, "remove", None, MINUS).clicked()
                            {
                                remove_group = Some(gi);
                            }
                        }
                    });
                });
                ui.end_row();
            }
            match remove_group {
                Some(usize::MAX) => row.groups.push(GroupDraft {
                    unit: 0,
                    count: 40,
                    experience: 0,
                }),
                Some(gi) => {
                    row.groups.remove(gi);
                }
                None => {}
            }
        }
    });
    if let Some(k) = remove_row {
        side.rows.remove(k);
    }
    if widgets::small_button_key(ui, l, "add_row", "il.custom.add_row").clicked() {
        side.rows.push(RowDraft::single(0, 120, 0));
    }
    ui.separator();
    remove
}
