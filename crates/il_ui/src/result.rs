//! The result screen (T2-091, REQ-UI-004; plan decision 15): the winner,
//! the duration, per side the general's fate and the loot, a table per side
//! with a row per regiment (unit, initial, survivors, killed, fled,
//! experience gained, ammo left), the replay file, Back and Rematch. The
//! app fills the rows from `BattleResult` and the setup's rosters so the
//! panel needs no registry.

use egui::RichText;
use il_data::Locale;

use crate::widgets;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultRow {
    /// Localised unit name.
    pub unit: String,
    pub initial: u16,
    pub survivors: u16,
    pub killed: u16,
    pub fled: u16,
    pub experience: u16,
    pub ammo: u16,
    /// A reinforcement group that never entered the field.
    pub arrived: bool,
    /// The unit groups of a mixed regiment (SIM-FORM-015, T3-041); empty
    /// for a single-unit regiment.
    pub parts: Vec<ResultPart>,
}

/// One unit group's counts under a mixed regiment's row (T3-041).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultPart {
    /// Localised unit name.
    pub unit: String,
    pub initial: u16,
    pub survivors: u16,
    pub killed: u16,
    pub fled: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultSide {
    /// Localised faction name.
    pub name: String,
    pub tint: [u8; 4],
    /// Localised general's fate.
    pub fate: String,
    pub loot: i64,
    pub rows: Vec<ResultRow>,
}

pub struct ResultScreenModel<'a> {
    pub winner: Option<u8>,
    /// `mm:ss`.
    pub duration: String,
    pub sides: &'a [ResultSide],
    pub replay_path: Option<&'a str>,
    /// A playback has no rematch.
    pub can_rematch: bool,
    /// A battle of a campaign (T5-052): the one way on is Continue, which
    /// hands the result to the campaign.
    pub continues: bool,
    pub locale: &'a Locale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultAction {
    Menu,
    /// The same setup with the next seed (decision 12).
    Rematch,
    /// Back to the campaign with this result (T5-052).
    Continue,
}

/// Draws the screen; returns the click, if any.
pub fn result_screen(ctx: &egui::Context, model: &ResultScreenModel<'_>) -> Option<ResultAction> {
    let l = model.locale;
    let mut action = None;
    widgets::window(
        ctx,
        "result",
        Some(("il.result.title", l.get("il.result.title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(true)
                .default_width(640.0)
        },
        |ui| {
            egui::ScrollArea::vertical()
                .max_height(600.0)
                .show(ui, |ui| {
                    match model.winner {
                        Some(side) => {
                            let name = model
                                .sides
                                .get(usize::from(side))
                                .map_or_else(|| side.to_string(), |s| s.name.clone());
                            widgets::label(
                                ui,
                                "winner",
                                Some("il.result.winner"),
                                RichText::new(l.fmt("il.result.winner", &[("side", &name)]))
                                    .heading(),
                            )
                        }
                        None => widgets::heading_key(ui, l, "winner", "il.result.draw"),
                    };
                    widgets::label(
                        ui,
                        "duration",
                        Some("il.result.duration"),
                        l.fmt("il.result.duration", &[("time", &model.duration)]),
                    );
                    for (i, side) in model.sides.iter().enumerate() {
                        ui.add_space(8.0);
                        widgets::group(ui, format!("side.{i}"), |ui| {
                            one_side(ui, i, side, l);
                        });
                    }
                    ui.add_space(8.0);
                    if let Some(path) = model.replay_path {
                        widgets::label(
                            ui,
                            "replay",
                            Some("il.result.replay"),
                            l.fmt("il.result.replay", &[("path", &path)]),
                        );
                    }
                    ui.horizontal(|ui| {
                        if model.continues {
                            if widgets::button_key(ui, l, "continue", "il.result.continue")
                                .clicked()
                            {
                                action = Some(ResultAction::Continue);
                            }
                            return;
                        }
                        if widgets::button_key(ui, l, "back", "il.result.back").clicked() {
                            action = Some(ResultAction::Menu);
                        }
                        if model.can_rematch
                            && widgets::button_key(ui, l, "rematch", "il.result.rematch").clicked()
                        {
                            action = Some(ResultAction::Rematch);
                        }
                    });
                });
        },
    );
    action
}

/// One side: its line, then a row per regiment and a sub-row per group of
/// a mixed one (T3-041).
fn one_side(ui: &mut egui::Ui, i: usize, side: &ResultSide, l: &Locale) {
    ui.horizontal(|ui| {
        let tint = egui::Color32::from_rgba_unmultiplied(
            side.tint[0],
            side.tint[1],
            side.tint[2],
            side.tint[3],
        );
        widgets::label(ui, "tint", None, RichText::new("\u{25a0}").color(tint));
        widgets::label(ui, "name", None, RichText::new(&side.name).strong());
        widgets::label(
            ui,
            "line",
            Some("il.result.side_line"),
            l.fmt(
                "il.result.side_line",
                &[("fate", &side.fate), ("loot", &side.loot)],
            ),
        );
    });
    egui::Grid::new(("il_result_side", i))
        .striped(true)
        .num_columns(7)
        .show(ui, |ui| {
            for name in [
                "unit",
                "initial",
                "survivors",
                "killed",
                "fled",
                "experience",
                "ammo",
            ] {
                widgets::strong_key(
                    ui,
                    l,
                    &format!("col.{name}"),
                    &format!("il.result.col.{name}"),
                );
            }
            ui.end_row();
            for (k, r) in side.rows.iter().enumerate() {
                widgets::group(ui, format!("row.{k}"), |ui| {
                    if r.arrived {
                        widgets::label(ui, "unit", None, &r.unit);
                    } else {
                        widgets::label(
                            ui,
                            "unit",
                            Some("il.result.never_arrived"),
                            RichText::new(l.fmt("il.result.never_arrived", &[("unit", &r.unit)]))
                                .weak(),
                        );
                    }
                    for (id, n) in [
                        ("initial", r.initial),
                        ("survivors", r.survivors),
                        ("killed", r.killed),
                        ("fled", r.fled),
                        ("experience", r.experience),
                        ("ammo", r.ammo),
                    ] {
                        widgets::label(ui, id, None, n.to_string());
                    }
                    ui.end_row();
                    for (j, p) in r.parts.iter().enumerate() {
                        widgets::group(ui, format!("part.{j}"), |ui| {
                            widgets::label(
                                ui,
                                "unit",
                                Some("il.result.part"),
                                RichText::new(l.fmt("il.result.part", &[("unit", &p.unit)])).weak(),
                            );
                            for (id, n) in [
                                ("initial", p.initial),
                                ("survivors", p.survivors),
                                ("killed", p.killed),
                                ("fled", p.fled),
                            ] {
                                widgets::label(ui, id, None, RichText::new(n.to_string()).weak());
                            }
                            widgets::blank(ui);
                            widgets::blank(ui);
                        });
                        ui.end_row();
                    }
                });
            }
        });
}
