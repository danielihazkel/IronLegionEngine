//! The editor's picker screen (T3-060): the main menu's Editor button opens
//! it; it lists the registry's maps to open and a New form (id, size,
//! height cell, base zone) for a blank one.

use egui::RichText;
use il_data::{ContentId, Locale, Registries};
use il_ui::widgets::{self, ChoiceItem};

use crate::document::BlankMap;

/// The largest map side the schema allows, metres.
pub const MAX_SIZE: f32 = 8192.0;
/// The largest height cell the schema allows, metres.
pub const MAX_CELL: f32 = 64.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PickerState {
    /// The registry's maps: id and localised name.
    pub maps: Vec<(ContentId, String)>,
    /// The zone types the New form offers as the base zone.
    pub zones: Vec<(ContentId, String)>,
    pub new_id: String,
    pub new_w: f32,
    pub new_h: f32,
    pub new_cell: f32,
    /// Index into `zones`.
    pub new_zone: usize,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickerAction {
    Open(ContentId),
    New(BlankMap),
    Back,
}

impl PickerState {
    /// Lists the content; the New form's id defaults to
    /// `<namespace>:new_map`, its base zone to the first passable type
    /// named `open` when there is one.
    pub fn new(regs: &Registries, namespace: &str) -> Self {
        let l = &regs.locale;
        let maps = regs
            .maps
            .iter()
            .map(|(_, m)| (m.id.clone(), l.get(&m.name_key).to_string()))
            .collect();
        let zones: Vec<(ContentId, String)> = regs
            .zones
            .iter()
            .filter(|(_, z)| z.passable)
            .map(|(_, z)| (z.id.clone(), l.get(&z.name_key).to_string()))
            .collect();
        let new_zone = zones
            .iter()
            .position(|(id, _)| id.as_str().ends_with(":open"))
            .unwrap_or(0);
        Self {
            maps,
            zones,
            new_id: format!("{namespace}:new_map"),
            new_w: 800.0,
            new_h: 600.0,
            new_cell: 4.0,
            new_zone,
            error: None,
        }
    }

    /// The form's blank map, or the localised reason it is not one.
    pub fn blank(&self, l: &Locale) -> Result<BlankMap, String> {
        let id = ContentId::new(self.new_id.trim())
            .map_err(|_| l.fmt("il.editor.bad_id", &[("id", &self.new_id)]))?;
        if !(self.new_w > 0.0
            && self.new_w <= MAX_SIZE
            && self.new_h > 0.0
            && self.new_h <= MAX_SIZE)
        {
            return Err(l.get("il.editor.bad_size").to_string());
        }
        if !(self.new_cell > 0.0 && self.new_cell <= MAX_CELL) {
            return Err(l.get("il.editor.bad_cell").to_string());
        }
        let base_zone = self
            .zones
            .get(self.new_zone)
            .map(|(id, _)| id.clone())
            .ok_or_else(|| l.get("il.editor.bad_zone").to_string())?;
        Ok(BlankMap {
            id,
            size: [self.new_w, self.new_h],
            height_cell: self.new_cell,
            base_zone,
        })
    }
}

/// Draws the screen; returns the click, if any.
pub fn picker_screen(
    ctx: &egui::Context,
    state: &mut PickerState,
    l: &Locale,
) -> Option<PickerAction> {
    let mut action = None;
    widgets::window(
        ctx,
        "editor.picker",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .resizable(false)
                .default_width(420.0)
        },
        |ui| {
            widgets::heading_key(ui, l, "title", "il.editor.picker_title");
            ui.add_space(8.0);
            widgets::label_key(ui, l, "open", "il.editor.open");
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    // A map is named by its id and shows its name too.
                    for (id, name) in &state.maps {
                        if widgets::button(
                            ui,
                            &format!("map.{}", id.as_str()),
                            None,
                            format!("{name}  ({})", id.as_str()),
                        )
                        .clicked()
                        {
                            action = Some(PickerAction::Open(id.clone()));
                        }
                    }
                });
            ui.separator();
            widgets::label_key(ui, l, "new_title", "il.editor.new_title");
            egui::Grid::new("il_editor_new")
                .num_columns(2)
                .show(ui, |ui| {
                    widgets::group(ui, "new", |ui| {
                        widgets::label_key(ui, l, "id.label", "il.editor.new_id");
                        widgets::text_edit(
                            ui,
                            "id",
                            Some("il.editor.new_id"),
                            &mut state.new_id,
                            |t| t,
                        );
                        ui.end_row();
                        widgets::label_key(ui, l, "size.label", "il.editor.new_size");
                        ui.horizontal(|ui| {
                            widgets::drag_value(
                                ui,
                                "width",
                                Some("il.editor.new_size"),
                                &mut state.new_w,
                                Some(1.0..=MAX_SIZE),
                                |d| d.speed(10.0),
                            );
                            widgets::label(ui, "size.times", None, "\u{d7}");
                            widgets::drag_value(
                                ui,
                                "height",
                                Some("il.editor.new_size"),
                                &mut state.new_h,
                                Some(1.0..=MAX_SIZE),
                                |d| d.speed(10.0),
                            );
                        });
                        ui.end_row();
                        widgets::label_key(ui, l, "cell.label", "il.editor.new_cell");
                        widgets::drag_value(
                            ui,
                            "cell",
                            Some("il.editor.new_cell"),
                            &mut state.new_cell,
                            Some(0.5..=MAX_CELL),
                            |d| d.speed(0.5),
                        );
                        ui.end_row();
                        widgets::label_key(ui, l, "base_zone.label", "il.editor.new_base_zone");
                        let zones: Vec<ChoiceItem> = state
                            .zones
                            .iter()
                            .map(|(id, name)| ChoiceItem {
                                value: id.as_str().to_string(),
                                text: name.clone(),
                            })
                            .collect();
                        widgets::choice(
                            ui,
                            "base_zone",
                            Some("il.editor.new_base_zone"),
                            &mut state.new_zone,
                            &zones,
                        );
                        ui.end_row();
                    });
                });
            if widgets::button_key(ui, l, "create", "il.editor.create").clicked() {
                match state.blank(l) {
                    Ok(b) => action = Some(PickerAction::New(b)),
                    Err(e) => state.error = Some(e),
                }
            }
            if let Some(e) = &state.error {
                widgets::label(
                    ui,
                    "error",
                    None,
                    RichText::new(e).color(egui::Color32::from_rgb(255, 120, 120)),
                );
            }
            ui.add_space(12.0);
            if widgets::button_key(ui, l, "back", "il.menu.back").clicked() {
                action = Some(PickerAction::Back);
            }
        },
    );
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn regs() -> Registries {
        let root: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game");
        il_data::load_roots(&[root]).unwrap_or_else(|d| panic!("{d}"))
    }

    #[test]
    fn the_form_validates_its_fields() {
        let regs = regs();
        let l = &regs.locale;
        let mut state = PickerState::new(&regs, "mymod");
        assert!(
            state
                .maps
                .iter()
                .any(|(id, _)| id.as_str() == "rome:test_field")
        );
        assert_eq!(state.zones[state.new_zone].0.as_str(), "rome:open");
        let blank = state.blank(l).unwrap();
        assert_eq!(blank.id.as_str(), "mymod:new_map");
        assert_eq!(blank.size, [800.0, 600.0]);
        state.new_id = "Bad Id".into();
        assert!(state.blank(l).is_err());
        state.new_id = "mymod:x".into();
        state.new_w = 0.0;
        assert!(state.blank(l).is_err());
        state.new_w = 100.0;
        state.new_cell = 100.0;
        assert!(state.blank(l).is_err());
    }

    /// The screen draws headless.
    #[test]
    fn the_picker_draws_headless() {
        let regs = regs();
        let mut state = PickerState::new(&regs, "rome");
        let ctx = egui::Context::default();
        ctx.begin_pass(egui::RawInput::default());
        assert!(picker_screen(&ctx, &mut state, &regs.locale).is_none());
        let mut out = ctx.end_pass();
        out.textures_delta.clear();
    }
}
