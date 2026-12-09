//! The settings screen (T2-091, REQ-UI-007, REQ-INP-005; plan decision 13,
//! I10): Video (UI scale, vsync, fullscreen, sim threads, the two
//! level-of-detail thresholds of T3-031), Audio (the
//! volumes T2-100 will read) and Bindings (every action with its chords;
//! click a chord to capture the next key or mouse chord, Reset restores the
//! mods' default, a chord bound twice is flagged). Apply takes effect at
//! once, Save writes the file. The app owns the capture (it has the input
//! state) and the file (it has the settings); this panel edits a draft.

use il_data::Locale;

use crate::widgets::{self, ButtonStyle};

/// The remove-chord button (a minus sign, not a word).
const MINUS: &str = "\u{2212}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Video,
    Audio,
    Bindings,
}

/// One action's chords, editable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingRow {
    pub action: String,
    pub keys: Vec<String>,
    /// The mods' chords, for Reset.
    pub default_keys: Vec<String>,
}

/// The editable copy of the settings.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsDraft {
    pub ui_scale: f32,
    pub vsync: bool,
    pub fullscreen: bool,
    pub threads: usize,
    pub master: f32,
    pub effects: f32,
    pub music: f32,
    pub bindings: Vec<BindingRow>,
    /// The LOD thresholds, camera pixels per metre (T3-031; the app keeps
    /// `detail_z1 > detail_z2` when it applies them).
    pub detail_z1: f32,
    pub detail_z2: f32,
}

/// The slider range of the LOD thresholds: the camera's zoom range.
pub const DETAIL_RANGE: (f32, f32) = (2.0, 96.0);

/// A chord slot being captured: the row and the slot (`keys.len()` = a new
/// chord).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capture {
    pub row: usize,
    pub slot: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsState {
    pub draft: SettingsDraft,
    pub tab: Tab,
    pub capturing: Option<Capture>,
    /// Edited since the last Apply.
    pub dirty: bool,
    /// The last Save's outcome (localised).
    pub note: Option<String>,
}

impl SettingsState {
    pub fn new(draft: SettingsDraft) -> Self {
        Self {
            draft,
            tab: Tab::Video,
            capturing: None,
            dirty: false,
            note: None,
        }
    }

    /// Stores a captured chord into the slot being captured.
    pub fn captured(&mut self, chord: String) {
        if let Some(c) = self.capturing.take()
            && let Some(row) = self.draft.bindings.get_mut(c.row)
        {
            if c.slot < row.keys.len() {
                row.keys[c.slot] = chord;
            } else {
                row.keys.push(chord);
            }
            self.dirty = true;
        }
    }

    /// Actions bound to the same chord as `row`'s slot `k`, other than the row itself.
    pub fn conflicts(&self, row: usize, k: usize) -> Vec<String> {
        let Some(chord) = self.draft.bindings.get(row).and_then(|r| r.keys.get(k)) else {
            return Vec::new();
        };
        self.draft
            .bindings
            .iter()
            .enumerate()
            .filter(|(i, r)| *i != row && r.keys.iter().any(|c| c == chord))
            .map(|(_, r)| r.action.clone())
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsAction {
    Apply,
    Save,
    Back,
}

/// Draws the screen (a window over a battle, a panel from the menu).
pub fn settings_screen(
    ctx: &egui::Context,
    state: &mut SettingsState,
    locale: &Locale,
    over_battle: bool,
) -> Option<SettingsAction> {
    let mut action = None;
    let body = |ui: &mut egui::Ui| {
        widgets::heading_key(ui, locale, "title", "il.settings.title");
        ui.horizontal(|ui| {
            for (tab, id, key) in [
                (Tab::Video, "tab.video", "il.settings.video"),
                (Tab::Audio, "tab.audio", "il.settings.audio"),
                (Tab::Bindings, "tab.bindings", "il.settings.bindings"),
            ] {
                if widgets::selectable(ui, id, Some(key), state.tab == tab, locale.get(key))
                    .clicked()
                {
                    state.tab = tab;
                }
            }
        });
        ui.separator();
        match state.tab {
            Tab::Video => video_tab(ui, state, locale),
            Tab::Audio => audio_tab(ui, state, locale),
            Tab::Bindings => bindings_tab(ui, state, locale),
        }
        ui.separator();
        ui.horizontal(|ui| {
            if widgets::button_key(ui, locale, "apply", "il.settings.apply").clicked() {
                action = Some(SettingsAction::Apply);
            }
            if widgets::button_key(ui, locale, "save", "il.settings.save").clicked() {
                action = Some(SettingsAction::Save);
            }
            if widgets::button_key(ui, locale, "back", "il.menu.back").clicked() {
                action = Some(SettingsAction::Back);
            }
            if state.dirty {
                widgets::weak_key(ui, locale, "unapplied", "il.settings.unapplied");
            }
        });
        if let Some(n) = &state.note {
            // What the application said of the last apply or save.
            widgets::label(ui, "note", None, n);
        }
    };
    // One panel, `settings`, drawn two ways: a window over a battle, a
    // panel of the menu (each keeps its own size).
    if over_battle {
        widgets::window(
            ctx,
            "settings",
            Some(("il.settings.title", locale.get("il.settings.title"))),
            |w| {
                w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .collapsible(false)
                    .resizable(true)
                    .default_width(520.0)
            },
            |ui| {
                egui::ScrollArea::vertical()
                    .max_height(560.0)
                    .show(ui, body);
            },
        );
    } else {
        widgets::window(
            ctx,
            "settings",
            None,
            |w| {
                w.id(egui::Id::new("il_settings_menu"))
                    .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 24.0))
                    .resizable(true)
                    .default_width(640.0)
            },
            |ui| {
                egui::ScrollArea::vertical()
                    .max_height(700.0)
                    .show(ui, body);
            },
        );
    }
    action
}

/// A row of a settings grid: the label of `il.settings.<id>`, then the
/// widget `<id>`, which carries the same key.
fn row_label(ui: &mut egui::Ui, l: &Locale, id: &str) -> String {
    let key = format!("il.settings.{id}");
    widgets::label_key(ui, l, &format!("{id}.label"), &key);
    key
}

fn video_tab(ui: &mut egui::Ui, state: &mut SettingsState, l: &Locale) {
    let d = &mut state.draft;
    egui::Grid::new("il_settings_video")
        .num_columns(2)
        .show(ui, |ui| {
            let key = row_label(ui, l, "ui_scale");
            if widgets::slider(
                ui,
                "ui_scale",
                Some(&key),
                &mut d.ui_scale,
                0.5..=2.0,
                |s| s.step_by(0.05),
            )
            .changed()
            {
                state.dirty = true;
            }
            ui.end_row();
            let key = row_label(ui, l, "vsync");
            if widgets::checkbox(ui, "vsync", Some(&key), &mut d.vsync, "").changed() {
                state.dirty = true;
            }
            ui.end_row();
            let key = row_label(ui, l, "fullscreen");
            if widgets::checkbox(ui, "fullscreen", Some(&key), &mut d.fullscreen, "").changed() {
                state.dirty = true;
            }
            ui.end_row();
            let key = row_label(ui, l, "threads");
            if widgets::slider(ui, "threads", Some(&key), &mut d.threads, 1..=32, |s| s).changed() {
                state.dirty = true;
            }
            ui.end_row();
            for (id, v) in [
                ("detail_z1", &mut d.detail_z1),
                ("detail_z2", &mut d.detail_z2),
            ] {
                let key = row_label(ui, l, id);
                if widgets::slider(
                    ui,
                    id,
                    Some(&key),
                    v,
                    DETAIL_RANGE.0..=DETAIL_RANGE.1,
                    |s| s.logarithmic(true).step_by(0.5),
                )
                .changed()
                {
                    state.dirty = true;
                }
                ui.end_row();
            }
        });
    widgets::weak_key(ui, l, "threads_note", "il.settings.threads_note");
    widgets::weak_key(ui, l, "detail_note", "il.settings.detail_note");
}

fn audio_tab(ui: &mut egui::Ui, state: &mut SettingsState, l: &Locale) {
    let d = &mut state.draft;
    egui::Grid::new("il_settings_audio")
        .num_columns(2)
        .show(ui, |ui| {
            for (id, v) in [
                ("master", &mut d.master),
                ("effects", &mut d.effects),
                ("music", &mut d.music),
            ] {
                let key = row_label(ui, l, id);
                if widgets::slider(ui, id, Some(&key), v, 0.0..=1.0, |s| s).changed() {
                    state.dirty = true;
                }
                ui.end_row();
            }
        });
    widgets::weak_key(ui, l, "audio_note", "il.settings.audio_note");
}

/// The bindings: a row per action, `binding.<action>`, with a button per
/// chord (`key.<n>`, click to capture a new one), its minus (`remove.<n>`),
/// the plus (`add`) and, when the row is not the default, `reset`.
fn bindings_tab(ui: &mut egui::Ui, state: &mut SettingsState, l: &Locale) {
    widgets::weak_key(ui, l, "bindings_hint", "il.settings.bindings_hint");
    let capturing = state.capturing;
    let mut next_capture = None;
    let mut cancel = false;
    let mut edits: Vec<(usize, Edit)> = Vec::new();
    let armed = ButtonStyle {
        fill: Some(egui::Color32::from_rgb(120, 60, 30)),
        ..ButtonStyle::default()
    };
    egui::Grid::new("il_settings_bindings")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            widgets::strong_key(ui, l, "col.action", "il.settings.action");
            widgets::strong_key(ui, l, "col.chords", "il.settings.chords");
            widgets::blank(ui);
            ui.end_row();
            for (i, row) in state.draft.bindings.iter().enumerate() {
                widgets::group(ui, format!("binding.{}", row.action), |ui| {
                    widgets::label(
                        ui,
                        "action",
                        None,
                        egui::RichText::new(&row.action).monospace(),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (k, chord) in row.keys.iter().enumerate() {
                            let here = capturing == Some(Capture { row: i, slot: k });
                            let conflicts = state.conflicts(i, k);
                            let (key, text) = if here {
                                (
                                    Some("il.settings.press"),
                                    l.get("il.settings.press").to_string(),
                                )
                            } else if conflicts.is_empty() {
                                (None, chord.clone())
                            } else {
                                (
                                    Some("il.settings.conflict"),
                                    l.fmt(
                                        "il.settings.conflict",
                                        &[("chord", chord), ("actions", &conflicts.join(", "))],
                                    ),
                                )
                            };
                            let style = if conflicts.is_empty() && !here {
                                ButtonStyle::default()
                            } else {
                                armed
                            };
                            if widgets::button_styled(ui, &format!("key.{k}"), key, text, style)
                                .clicked()
                            {
                                next_capture = Some(Capture { row: i, slot: k });
                            }
                            if widgets::small_button(ui, &format!("remove.{k}"), None, MINUS)
                                .clicked()
                            {
                                edits.push((i, Edit::Remove(k)));
                            }
                        }
                        let adding = capturing
                            == Some(Capture {
                                row: i,
                                slot: row.keys.len(),
                            });
                        let (key, plus) = if adding {
                            (
                                Some("il.settings.press"),
                                l.get("il.settings.press").to_string(),
                            )
                        } else {
                            (None, "+".to_string())
                        };
                        if widgets::small_button(ui, "add", key, plus).clicked() {
                            next_capture = Some(Capture {
                                row: i,
                                slot: row.keys.len(),
                            });
                        }
                    });
                    if row.keys != row.default_keys
                        && widgets::small_button_key(ui, l, "reset", "il.settings.reset").clicked()
                    {
                        edits.push((i, Edit::Reset));
                    }
                });
                ui.end_row();
            }
        });
    if capturing.is_some()
        && widgets::button_key(ui, l, "cancel_capture", "il.settings.cancel_capture").clicked()
    {
        cancel = true;
    }
    for (i, e) in edits {
        if let Some(row) = state.draft.bindings.get_mut(i) {
            match e {
                Edit::Remove(k) => {
                    if k < row.keys.len() {
                        row.keys.remove(k);
                    }
                }
                Edit::Reset => row.keys = row.default_keys.clone(),
            }
            state.dirty = true;
        }
    }
    if let Some(c) = next_capture {
        state.capturing = Some(c);
    }
    if cancel {
        state.capturing = None;
    }
}

enum Edit {
    Remove(usize),
    Reset,
}
