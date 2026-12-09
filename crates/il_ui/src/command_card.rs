//! The command card (T2-090, REQ-UI-001, plan decision 9): the selected
//! regiments' rows (the T1-070 selection card, plan I7) and, under them,
//! every order a key can give: halt, attack-move (arms the cursor),
//! withdraw, the fire and run toggles, the first selected unit type's
//! formation templates, the ability slots and the group-formation presets.
//! Every button yields the `CommandAction` the app turns into the same
//! `UiIntent` the key would (REQ-INP-006). During the deployment the card
//! keeps only the formations and the presets, which then re-lay the whole
//! side in its zone (decision 6).

use std::fmt::Display;

use egui::{Color32, RichText};
use il_data::{ContentId, Locale};
use il_sim_battle::FireMode;

use crate::panels::SelectedRegiment;
use crate::widgets::{self, ButtonStyle, ChoiceItem};

/// One ability slot as the card shows it (T2-050 lines).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilitySlot {
    /// 1-based slot (the `ability_n` key).
    pub key: u8,
    pub name: String,
    /// Localised readiness (`ready` or the cooldown).
    pub state: String,
    pub ready: bool,
}

pub struct CommandCardModel<'a> {
    pub selection: &'a [SelectedRegiment],
    /// The first selected ranged regiment's fire mode; `None` without one.
    pub fire: Option<FireMode>,
    /// The run toggle.
    pub run: bool,
    pub armed_attack_move: bool,
    /// `(formation_n key, localised name)` of the first selected unit type.
    pub formations: Vec<(u8, String)>,
    pub abilities: Vec<AbilitySlot>,
    /// Group-formation presets: `(template id, localised name)`.
    pub presets: Vec<(ContentId, String)>,
    pub deploying: bool,
    pub locale: &'a Locale,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandAction {
    Halt,
    /// Arm (or disarm) the attack-move cursor.
    ArmAttackMove,
    Withdraw,
    ToggleFire,
    ToggleRun,
    /// `formation_n`.
    Formation(u8),
    /// `ability_n`.
    Ability(u8),
    /// A group-formation preset.
    Preset(ContentId),
}

/// The selected regiments' rows (unit, soldiers, formation, order, morale,
/// fatigue, abilities, statuses).
pub fn selection_grid(ui: &mut egui::Ui, rows: &[SelectedRegiment], l: &Locale) {
    egui::Grid::new("selection").striped(true).show(ui, |ui| {
        for r in rows {
            widgets::group(ui, format!("selection.{}", r.id.0), |ui| {
                widgets::label(
                    ui,
                    "id",
                    None,
                    RichText::new(format!("#{}", r.id.0)).monospace(),
                );
                widgets::label(ui, "unit", None, &r.unit);
                widgets::label(
                    ui,
                    "soldiers",
                    Some("il.battle.soldiers"),
                    l.fmt("il.battle.soldiers", &[("count", &r.soldiers)]),
                );
                widgets::label(
                    ui,
                    "formation",
                    Some("il.battle.formation"),
                    l.fmt(
                        "il.battle.formation",
                        &[
                            ("formation", &r.formation as &dyn Display),
                            ("ranks", &r.ranks),
                        ],
                    ),
                );
                widgets::label(ui, "order", None, &r.order);
                widgets::label(ui, "morale", None, &r.morale);
                widgets::label(ui, "fatigue", None, &r.fatigue);
                widgets::label(ui, "abilities", None, r.abilities.join(" \u{b7} "));
                widgets::label(ui, "statuses", None, r.statuses.join(" \u{b7} "));
            });
            ui.end_row();
        }
    });
}

/// Draws the card; returns the click, if any. Nothing is drawn outside the
/// deployment when nothing is selected.
pub fn command_card(ctx: &egui::Context, model: &CommandCardModel<'_>) -> Option<CommandAction> {
    if model.selection.is_empty() && !model.deploying {
        return None;
    }
    let l = model.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "command",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -8.0))
                .resizable(false)
        },
        |ui| {
            if model.selection.is_empty() {
                widgets::label_key(ui, l, "none_selected", "il.command.none_selected");
            } else {
                selection_grid(ui, model.selection, l);
            }
            ui.separator();
            if !model.deploying && !model.selection.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if widgets::button_key(ui, l, "halt", "il.command.halt").clicked() {
                        action = Some(CommandAction::Halt);
                    }
                    let (key, fill) = if model.armed_attack_move {
                        (
                            "il.command.attack_move_armed",
                            Some(Color32::from_rgb(120, 60, 30)),
                        )
                    } else {
                        ("il.command.attack_move", None)
                    };
                    if widgets::button_styled(
                        ui,
                        "attack_move",
                        Some(key),
                        l.get(key),
                        ButtonStyle {
                            fill,
                            ..ButtonStyle::default()
                        },
                    )
                    .clicked()
                    {
                        action = Some(CommandAction::ArmAttackMove);
                    }
                    if widgets::button_key(ui, l, "withdraw", "il.command.withdraw").clicked() {
                        action = Some(CommandAction::Withdraw);
                    }
                    if let Some(fire) = model.fire {
                        let key = if fire == FireMode::Hold {
                            "il.command.fire_at_will"
                        } else {
                            "il.command.hold_fire"
                        };
                        if widgets::button_key(ui, l, "fire", key).clicked() {
                            action = Some(CommandAction::ToggleFire);
                        }
                    }
                    let key = if model.run {
                        "il.command.walk"
                    } else {
                        "il.command.run"
                    };
                    if widgets::button_key(ui, l, "run", key).clicked() {
                        action = Some(CommandAction::ToggleRun);
                    }
                });
            }
            if !model.formations.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for (key, name) in &model.formations {
                        let text = l.fmt(
                            "il.command.keyed",
                            &[("key", &format!("F{key}") as &dyn Display), ("name", name)],
                        );
                        if widgets::button(
                            ui,
                            &format!("formation.{key}"),
                            Some("il.command.keyed"),
                            text,
                        )
                        .clicked()
                        {
                            action = Some(CommandAction::Formation(*key));
                        }
                    }
                });
            }
            if !model.deploying && !model.abilities.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for a in &model.abilities {
                        let text = l.fmt(
                            "il.battle.ability",
                            &[
                                ("key", &a.key as &dyn Display),
                                ("name", &a.name),
                                ("state", &a.state),
                            ],
                        );
                        if widgets::button_styled(
                            ui,
                            &format!("ability.{}", a.key),
                            Some("il.battle.ability"),
                            text,
                            ButtonStyle {
                                enabled: a.ready,
                                ..ButtonStyle::default()
                            },
                        )
                        .clicked()
                        {
                            action = Some(CommandAction::Ability(a.key));
                        }
                    }
                });
            }
            if !model.presets.is_empty() {
                let key = if model.deploying {
                    "il.command.preset_deploy"
                } else {
                    "il.command.preset"
                };
                let items: Vec<ChoiceItem> = model
                    .presets
                    .iter()
                    .map(|(id, name)| ChoiceItem {
                        value: id.to_string(),
                        text: name.clone(),
                    })
                    .collect();
                if let Some(picked) = widgets::menu(ui, "presets", Some(key), l.get(key), &items) {
                    action = Some(CommandAction::Preset(model.presets[picked].0.clone()));
                }
            }
        },
    );
    action
}
