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
                        widgets::label(ui, "created", None, &e.created);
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
