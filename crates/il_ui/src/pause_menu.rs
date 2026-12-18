//! The pause menu (T2-090, plan decision 10): Escape or the HUD's Menu
//! button pauses the battle and opens it; Resume restores the previous
//! pause state, Surrender sends the `Surrender` command, Settings opens
//! the settings screen (T2-091) and Quit returns to the main menu after the
//! replay is written (T2-101).

use il_data::Locale;

use crate::widgets::{self, ButtonStyle};

pub struct PauseModel<'a> {
    /// Over a battle: Surrender is offered. False on a campaign's map
    /// (T5-052), where there is nothing to surrender.
    pub battle: bool,
    /// A spectator or an ended battle cannot surrender.
    pub can_surrender: bool,
    /// The settings screen exists (T2-091); hidden until then.
    pub has_settings: bool,
    /// A campaign or a battle of one (T5-041): Save, which asks for a
    /// name, and Load, which lists the saves.
    pub saves: bool,
    /// The campaign can be saved now; a battle that ended cannot.
    pub can_save: bool,
    pub locale: &'a Locale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseAction {
    Resume,
    Surrender,
    Settings,
    Quit,
    Save,
    Load,
}

/// Draws the menu; returns the click, if any.
pub fn pause_menu(ctx: &egui::Context, model: &PauseModel<'_>) -> Option<PauseAction> {
    let l = model.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "pause",
        Some(("il.pause.title", l.get("il.pause.title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(240.0)
        },
        |ui| {
            ui.vertical_centered_justified(|ui| {
                if widgets::button_key(ui, l, "resume", "il.pause.resume").clicked() {
                    action = Some(PauseAction::Resume);
                }
                if model.battle
                    && widgets::button_styled(
                        ui,
                        "surrender",
                        Some("il.pause.surrender"),
                        l.get("il.pause.surrender"),
                        ButtonStyle {
                            enabled: model.can_surrender,
                            ..ButtonStyle::default()
                        },
                    )
                    .clicked()
                {
                    action = Some(PauseAction::Surrender);
                }
                if model.saves {
                    if widgets::button_styled(
                        ui,
                        "save",
                        Some("il.pause.save"),
                        l.get("il.pause.save"),
                        ButtonStyle {
                            enabled: model.can_save,
                            ..ButtonStyle::default()
                        },
                    )
                    .clicked()
                    {
                        action = Some(PauseAction::Save);
                    }
                    if widgets::button_key(ui, l, "load", "il.pause.load").clicked() {
                        action = Some(PauseAction::Load);
                    }
                }
                if model.has_settings
                    && widgets::button_key(ui, l, "settings", "il.pause.settings").clicked()
                {
                    action = Some(PauseAction::Settings);
                }
                if widgets::button_key(ui, l, "quit", "il.pause.quit").clicked() {
                    action = Some(PauseAction::Quit);
                }
            });
        },
    );
    action
}
