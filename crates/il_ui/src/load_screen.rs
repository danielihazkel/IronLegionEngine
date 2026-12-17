//! The load screen (T2-091, REQ-UI-007, decision 14): the battle saves the
//! app found, each with its header's time, tick and summary; a save the
//! loaded content cannot read is listed greyed with the reason.

use std::path::PathBuf;

use egui::RichText;
use il_data::Locale;

use crate::widgets;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveEntry {
    pub path: PathBuf,
    /// The file name.
    pub name: String,
    /// The header's `created`.
    pub created: String,
    pub tick: Option<u32>,
    pub summary: String,
    /// `None` when the file can be loaded, else why not (localised).
    pub problem: Option<String>,
    /// A campaign's save (T5-041); a battle's otherwise.
    pub campaign: bool,
    /// The campaign's turn, counted from 0 as the header has it.
    pub turn: Option<u32>,
    /// It loads, and this is said first: what the compatibility check
    /// warns of under changed content (Modding SDK §8).
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadAction {
    Load(PathBuf),
    Back,
}

/// Draws the screen; returns the click, if any.
pub fn load_screen(
    ctx: &egui::Context,
    entries: &[SaveEntry],
    locale: &Locale,
) -> Option<LoadAction> {
    let l = locale;
    let mut action = None;
    widgets::window(
        ctx,
        "load",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 24.0))
                .resizable(true)
                .default_width(640.0)
        },
        |ui| {
            widgets::heading_key(ui, l, "title", "il.load.title");
            if entries.is_empty() {
                widgets::label_key(ui, l, "none", "il.load.none");
            }
            egui::Grid::new("il_load").striped(true).show(ui, |ui| {
                for (i, e) in entries.iter().enumerate() {
                    widgets::group(ui, format!("save.{i}"), |ui| {
                        widgets::label(ui, "name", None, RichText::new(&e.name).monospace());
                        let kind = if e.campaign {
                            "il.load.kind.campaign"
                        } else {
                            "il.load.kind.battle"
                        };
                        widgets::label_key(ui, l, "kind", kind);
                        widgets::label(ui, "created", None, &e.created);
                        widgets::label(
                            ui,
                            "turn",
                            e.turn.map(|_| "il.load.turn"),
                            match e.turn {
                                Some(t) => l.fmt("il.load.turn", &[("turn", &(t + 1))]),
                                None => String::new(),
                            },
                        );
                        widgets::label(
                            ui,
                            "tick",
                            None,
                            match e.tick {
                                Some(t) => crate::panels::clock(il_core::Tick(t)),
                                None => String::new(),
                            },
                        );
                        widgets::label(ui, "summary", None, &e.summary);
                        match &e.problem {
                            None => {
                                if widgets::button_key(ui, l, "load", "il.load.load").clicked() {
                                    action = Some(LoadAction::Load(e.path.clone()));
                                }
                                if let Some(warning) = &e.warning {
                                    widgets::label(
                                        ui,
                                        "warning",
                                        Some("il.load.warning"),
                                        RichText::new(
                                            l.fmt("il.load.warning", &[("what", warning)]),
                                        )
                                        .weak(),
                                    );
                                }
                            }
                            Some(p) => {
                                widgets::label(ui, "problem", None, RichText::new(p).weak());
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            if widgets::button_key(ui, l, "back", "il.menu.back").clicked() {
                action = Some(LoadAction::Back);
            }
        },
    );
    action
}

/// The name being typed for a campaign's save (T5-041).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveDialogState {
    pub name: String,
}

pub struct SaveDialogModel<'a> {
    /// The name can be a file's: Save is offered.
    pub valid: bool,
    /// A save of this name exists and is replaced.
    pub replaces: bool,
    pub locale: &'a Locale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDialogAction {
    Save,
    Cancel,
}

/// Asks for the name of a save; returns the click, if any.
pub fn save_dialog(
    ctx: &egui::Context,
    state: &mut SaveDialogState,
    model: &SaveDialogModel<'_>,
) -> Option<SaveDialogAction> {
    let l = model.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "save_as",
        Some(("il.save.title", l.get("il.save.title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(360.0)
        },
        |ui| {
            ui.horizontal(|ui| {
                widgets::label_key(ui, l, "name_label", "il.save.name");
                widgets::text_edit(ui, "name", Some("il.save.name"), &mut state.name, |t| {
                    t.desired_width(240.0)
                });
            });
            if !model.valid {
                widgets::label_key(ui, l, "bad_name", "il.save.bad_name");
            } else if model.replaces {
                widgets::label_key(ui, l, "replaces", "il.save.replaces");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button_styled(
                    ui,
                    "save",
                    Some("il.save.save"),
                    l.get("il.save.save"),
                    widgets::ButtonStyle {
                        enabled: model.valid,
                        ..widgets::ButtonStyle::default()
                    },
                )
                .clicked()
                {
                    action = Some(SaveDialogAction::Save);
                }
                if widgets::button_key(ui, l, "cancel", "il.save.cancel").clicked() {
                    action = Some(SaveDialogAction::Cancel);
                }
            });
        },
    );
    action
}
