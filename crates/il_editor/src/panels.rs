//! The editor's egui panels (T3-060, TDD §16): the top bar (the map's id,
//! undo, redo, save, the target mod folder with its quick picks, the menu
//! button and the last note), the left tool panel with the map summary,
//! and the Escape menu. Panels draw the session and return clicks; the
//! session applies them. Every label is an `il.editor.*` locale key.

use std::fmt::Display;

use egui::RichText;
use il_data::{ContentId, Locale, MapEdge};
use il_ui::widgets::{self, ButtonStyle, ChoiceItem};

use crate::brush::{Falloff, HeightOp};
use crate::session::{
    BRUSH_MAX_M, BRUSH_MIN_M, BrushSettings, EditorSession, MetaDraft, Tool, VectorSettings,
};

/// What a panel click asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelAction {
    Undo,
    Redo,
    Save,
    SetTarget(String),
    OpenMenu,
    CloseMenu,
    Quit,
    Tool(Tool),
    /// The brush parameters changed (T3-061).
    Brush(BrushSettings),
    /// The vector tools' parameters changed (T3-062).
    Vector(VectorSettings),
    /// Commit or drop the polyline or polygon in progress.
    Finish,
    Cancel,
    DeleteSelected,
    ToggleEdge(u8, MapEdge),
    /// The metadata fields as typed; `MetaApply` commits them.
    MetaEdit(MetaDraft),
    MetaApply,
    /// The nav preview checkbox (T3-063).
    ShowNav(bool),
    /// Centre on the feature a diagnostic's field names.
    Focus(String),
}

const EDGES: &[(MapEdge, &str)] = &[
    (MapEdge::North, "il.editor.edge_north"),
    (MapEdge::South, "il.editor.edge_south"),
    (MapEdge::West, "il.editor.edge_west"),
    (MapEdge::East, "il.editor.edge_east"),
];

const WEATHERS: &[&str] = &["clear", "rain", "fog"];

const STRUCTURES: &[(&str, &str)] = &[
    ("wall", "il.editor.structure_wall"),
    ("gate", "il.editor.structure_gate"),
    ("tower", "il.editor.structure_tower"),
];

const SIEGE_POINTS: &[(&str, &str)] = &[
    ("ladder", "il.editor.siege_ladder"),
    ("ram", "il.editor.siege_ram"),
    ("tower", "il.editor.siege_tower"),
];

/// The folder the top bar offers for a first save.
const SCRATCH_ROOT: &str = "tests/mods/editor_out";

/// The colour of a failure shown in a panel.
const ERROR_RED: egui::Color32 = egui::Color32::from_rgb(255, 120, 120);

/// The last word of a locale key, the widget's own name: `north` of
/// `il.editor.edge_north`.
fn last_word(key: &str) -> &str {
    key.rsplit('_').next().unwrap_or(key)
}

fn enabled(on: bool) -> ButtonStyle {
    ButtonStyle {
        enabled: on,
        ..ButtonStyle::default()
    }
}

/// A zone type picker over every loaded zone type. A type that is not
/// loaded stays in the list while the document holds it.
fn zone_choice(ui: &mut egui::Ui, id: &str, s: &EditorSession, value: &mut ContentId) {
    let mut ids: Vec<&ContentId> = s.regs.zones.all_ids().collect();
    ids.sort();
    let held = value.clone();
    if !ids.contains(&&held) {
        ids.push(&held);
    }
    let items: Vec<ChoiceItem> = ids
        .iter()
        .map(|id| ChoiceItem::plain(id.as_str()))
        .collect();
    let mut index = ids.iter().position(|id| **id == held).unwrap_or(0);
    if widgets::choice(ui, id, None, &mut index, &items)
        && let Some(picked) = ids.get(index)
    {
        *value = (*picked).clone();
    }
}

/// The vector tools' controls, the draft's Finish and Cancel, the select
/// tool's selection (T3-062).
fn vector_controls(ui: &mut egui::Ui, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    let mut v = s.vector.clone();
    let side = |ui: &mut egui::Ui, side: &mut u8| {
        widgets::slider(ui, "side", Some("il.editor.side"), side, 0..=7, |sl| {
            sl.text(l.get("il.editor.side"))
        });
    };
    match s.tool {
        Tool::River => {
            widgets::slider(
                ui,
                "river_width",
                Some("il.editor.width"),
                &mut v.river_width,
                2.0..=80.0,
                |sl| sl.text(l.get("il.editor.width")),
            );
        }
        Tool::Road => {
            zone_choice(ui, "road_zone", s, &mut v.road_zone);
            widgets::slider(
                ui,
                "road_width",
                Some("il.editor.width"),
                &mut v.road_width,
                2.0..=40.0,
                |sl| sl.text(l.get("il.editor.width")),
            );
        }
        Tool::Polygon => {
            zone_choice(ui, "polygon_zone", s, &mut v.polygon_zone);
            widgets::weak_key(ui, l, "polygon_hint", "il.editor.polygon_hint");
        }
        Tool::Deployment => {
            side(ui, &mut v.side);
            widgets::label_key(ui, l, "edges", "il.editor.edges");
            ui.horizontal_wrapped(|ui| {
                for (edge, key) in EDGES {
                    let on = s
                        .doc
                        .def
                        .reinforcement_edges
                        .iter()
                        .any(|e| e.side == v.side && e.edge == *edge);
                    let id = format!("edge.{}", last_word(key));
                    if widgets::selectable(ui, &id, Some(key), on, l.get(key)).clicked() {
                        out.push(PanelAction::ToggleEdge(v.side, *edge));
                    }
                }
            });
        }
        Tool::Structure => {
            ui.horizontal(|ui| {
                for (kind, key) in STRUCTURES {
                    let id = format!("structure.{kind}");
                    if widgets::selectable(ui, &id, Some(key), v.structure == *kind, l.get(key))
                        .clicked()
                    {
                        v.structure = kind;
                    }
                }
            });
            side(ui, &mut v.side);
            widgets::weak_key(ui, l, "inert_hint", "il.editor.inert_hint");
        }
        Tool::SiegePoint => {
            ui.horizontal(|ui| {
                for (kind, key) in SIEGE_POINTS {
                    let id = format!("siege.{kind}");
                    if widgets::selectable(ui, &id, Some(key), v.siege == *kind, l.get(key))
                        .clicked()
                    {
                        v.siege = kind;
                    }
                }
            });
            widgets::weak_key(ui, l, "siege_hint", "il.editor.siege_hint");
        }
        Tool::Select => {
            widgets::weak_key(ui, l, "select_hint", "il.editor.select_hint");
            if let Some(f) = s.selected {
                // Which feature is selected, as the document names it.
                widgets::label(ui, "selected", None, format!("{f:?}"));
                if widgets::button_key(ui, l, "delete", "il.editor.delete").clicked() {
                    out.push(PanelAction::DeleteSelected);
                }
            }
        }
        Tool::HeightBrush | Tool::ZoneBrush => {}
    }
    if !s.draft.is_empty() {
        widgets::label(
            ui,
            "draft",
            Some("il.editor.draft_line"),
            l.fmt("il.editor.draft_line", &[("n", &s.draft.len())]),
        );
        ui.horizontal(|ui| {
            if widgets::button_key(ui, l, "finish", "il.editor.finish").clicked() {
                out.push(PanelAction::Finish);
            }
            if widgets::button_key(ui, l, "cancel", "il.editor.cancel").clicked() {
                out.push(PanelAction::Cancel);
            }
        });
    }
    if v != s.vector {
        out.push(PanelAction::Vector(v));
    }
}

/// The metadata fields over the session's draft, `editor.tools.meta.*`;
/// Apply commits them.
fn metadata(ui: &mut egui::Ui, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    let mut m = s.meta.clone();
    egui::Grid::new("il_editor_meta")
        .num_columns(2)
        .show(ui, |ui| {
            widgets::label_key(ui, l, "id.label", "il.editor.new_id");
            widgets::text_edit(ui, "id", Some("il.editor.new_id"), &mut m.id, |t| t);
            ui.end_row();
            widgets::label_key(ui, l, "name_key.label", "il.editor.name_key");
            widgets::text_edit(
                ui,
                "name_key",
                Some("il.editor.name_key"),
                &mut m.name_key,
                |t| t,
            );
            ui.end_row();
            widgets::label_key(ui, l, "size.label", "il.editor.new_size");
            ui.horizontal(|ui| {
                for (id, v) in ["width", "height"].into_iter().zip(m.size.iter_mut()) {
                    widgets::drag_value(
                        ui,
                        id,
                        Some("il.editor.new_size"),
                        v,
                        Some(1.0..=8192.0),
                        |d| d,
                    );
                }
            });
            ui.end_row();
            widgets::label_key(ui, l, "tags.label", "il.editor.tags_label");
            widgets::text_edit(ui, "tags", Some("il.editor.tags_label"), &mut m.tags, |t| t);
            ui.end_row();
            widgets::label_key(ui, l, "weather.label", "il.editor.weather_label");
            ui.horizontal(|ui| {
                for w in WEATHERS {
                    let mut on = m.weather.iter().any(|x| x == w);
                    let key = format!("il.weather.{w}");
                    if widgets::checkbox(
                        ui,
                        &format!("weather.{w}"),
                        Some(&key),
                        &mut on,
                        l.get(&key),
                    )
                    .changed()
                    {
                        if on {
                            m.weather.push((*w).to_string());
                        } else {
                            m.weather.retain(|x| x != w);
                        }
                    }
                }
            });
            ui.end_row();
            widgets::label_key(ui, l, "base_zone.label", "il.editor.new_base_zone");
            zone_choice(ui, "base_zone", s, &mut m.base_zone);
            ui.end_row();
        });
    if m != s.meta {
        out.push(PanelAction::MetaEdit(m.clone()));
    }
    let changed = m != MetaDraft::of(&s.doc);
    if widgets::button_styled(
        ui,
        "apply",
        Some("il.editor.apply"),
        l.get("il.editor.apply"),
        enabled(changed),
    )
    .clicked()
    {
        out.push(PanelAction::MetaApply);
    }
}

/// Where the tool window sits, below the top bar (logical points).
const TOOLS_TOP: f32 = 72.0;

/// The tools the panel lists with their locale keys.
const TOOLS: &[(Tool, &str)] = &[
    (Tool::Select, "il.editor.tool_select"),
    (Tool::HeightBrush, "il.editor.tool_height"),
    (Tool::ZoneBrush, "il.editor.tool_zone"),
    (Tool::River, "il.editor.tool_river"),
    (Tool::Road, "il.editor.tool_road"),
    (Tool::Polygon, "il.editor.tool_polygon"),
    (Tool::Deployment, "il.editor.tool_deployment"),
    (Tool::Structure, "il.editor.tool_structure"),
    (Tool::SiegePoint, "il.editor.tool_siege"),
];

const OPS: &[(HeightOp, &str)] = &[
    (HeightOp::Raise, "il.editor.op_raise"),
    (HeightOp::Lower, "il.editor.op_lower"),
    (HeightOp::Smooth, "il.editor.op_smooth"),
    (HeightOp::Flatten, "il.editor.op_flatten"),
];

const FALLOFFS: &[(Falloff, &str)] = &[
    (Falloff::Smooth, "il.editor.falloff_smooth"),
    (Falloff::Linear, "il.editor.falloff_linear"),
    (Falloff::Constant, "il.editor.falloff_constant"),
];

/// The brush controls of the active tool; pushes `Brush` when one changed.
fn brush_controls(ui: &mut egui::Ui, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    let mut b = s.brush.clone();
    match s.tool {
        Tool::HeightBrush => {
            widgets::label_key(ui, l, "op", "il.editor.op");
            ui.horizontal_wrapped(|ui| {
                for (op, key) in OPS {
                    let id = format!("op.{}", last_word(key));
                    if widgets::selectable(ui, &id, Some(key), b.op == *op, l.get(key)).clicked() {
                        b.op = *op;
                    }
                }
            });
            widgets::label_key(ui, l, "falloff", "il.editor.falloff");
            ui.horizontal_wrapped(|ui| {
                for (f, key) in FALLOFFS {
                    let id = format!("falloff.{}", last_word(key));
                    if widgets::selectable(ui, &id, Some(key), b.falloff == *f, l.get(key))
                        .clicked()
                    {
                        b.falloff = *f;
                    }
                }
            });
            widgets::slider(
                ui,
                "radius",
                Some("il.editor.radius"),
                &mut b.radius,
                BRUSH_MIN_M..=BRUSH_MAX_M,
                |sl| sl.logarithmic(true).text(l.get("il.editor.radius")),
            );
            widgets::slider(
                ui,
                "strength",
                Some("il.editor.strength"),
                &mut b.strength,
                0.1..=40.0,
                |sl| sl.logarithmic(true).text(l.get("il.editor.strength")),
            );
        }
        Tool::ZoneBrush => {
            zone_choice(ui, "zone", s, &mut b.zone);
            widgets::slider(
                ui,
                "zone_radius",
                Some("il.editor.radius"),
                &mut b.zone_radius,
                BRUSH_MIN_M..=BRUSH_MAX_M,
                |sl| sl.logarithmic(true).text(l.get("il.editor.radius")),
            );
            widgets::weak_key(ui, l, "zone_hint", "il.editor.zone_hint");
        }
        _ => {}
    }
    if b != s.brush {
        out.push(PanelAction::Brush(b));
    }
}

/// The nav preview toggle and the document's problems, errors first;
/// a click on one centres the camera on its feature (T3-063).
fn diagnostics_panel(
    ctx: &egui::Context,
    s: &EditorSession,
    l: &Locale,
    out: &mut Vec<PanelAction>,
) {
    widgets::window(
        ctx,
        "editor.diagnostics",
        Some((
            "il.editor.diagnostics_title",
            l.get("il.editor.diagnostics_title"),
        )),
        |w| {
            w.anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 72.0))
                .resizable(false)
                .default_width(320.0)
        },
        |ui| {
            let mut on = s.view.show_nav;
            if widgets::checkbox(
                ui,
                "show_nav",
                Some("il.editor.show_nav"),
                &mut on,
                l.get("il.editor.show_nav"),
            )
            .changed()
            {
                out.push(PanelAction::ShowNav(on));
            }
            if s.view.show_nav && s.nav.busy() {
                widgets::weak_key(ui, l, "nav_updating", "il.editor.nav_updating");
            }
            ui.separator();
            if s.diagnostics.is_empty() {
                widgets::weak_key(ui, l, "no_problems", "il.editor.no_problems");
            }
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for (i, d) in s.diagnostics.iter().enumerate() {
                        let error = d.severity == il_data::Severity::Error;
                        let (key, colour) = if error {
                            ("il.editor.severity_error", ERROR_RED)
                        } else {
                            (
                                "il.editor.severity_warning",
                                egui::Color32::from_rgb(255, 200, 90),
                            )
                        };
                        // The severity's word, then the diagnostic's own
                        // field and message.
                        let text = format!("{} · {} · {}", l.get(key), d.field, d.message);
                        if widgets::clickable_label(
                            ui,
                            &format!("problem.{i}"),
                            None,
                            RichText::new(text).color(colour),
                        )
                        .clicked()
                        {
                            out.push(PanelAction::Focus(d.field.clone()));
                        }
                    }
                });
        },
    );
}

/// Draws every panel; returns the clicks in order.
pub fn draw(ctx: &egui::Context, s: &EditorSession) -> Vec<PanelAction> {
    let l = s.locale();
    let mut out = Vec::new();
    top_bar(ctx, s, l, &mut out);
    tool_panel(ctx, s, l, &mut out);
    diagnostics_panel(ctx, s, l, &mut out);
    if s.view.menu_open {
        menu(ctx, s, l, &mut out);
    }
    out
}

fn top_bar(ctx: &egui::Context, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    widgets::window(
        ctx,
        "editor.top",
        None,
        |w| {
            w.anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, 8.0))
                .resizable(false)
        },
        |ui| {
            ui.horizontal_wrapped(|ui| {
                // The map's id, and the mark of unsaved changes.
                let (key, mark) = if s.doc.dirty {
                    (Some("il.editor.dirty_mark"), l.get("il.editor.dirty_mark"))
                } else {
                    (None, "")
                };
                widgets::label(
                    ui,
                    "map",
                    key,
                    RichText::new(format!("{}{mark}", s.doc.def.id.as_str())).strong(),
                );
                ui.separator();
                if widgets::button_styled(
                    ui,
                    "undo",
                    Some("il.editor.undo"),
                    l.get("il.editor.undo"),
                    enabled(s.history.can_undo()),
                )
                .clicked()
                {
                    out.push(PanelAction::Undo);
                }
                if widgets::button_styled(
                    ui,
                    "redo",
                    Some("il.editor.redo"),
                    l.get("il.editor.redo"),
                    enabled(s.history.can_redo()),
                )
                .clicked()
                {
                    out.push(PanelAction::Redo);
                }
                ui.separator();
                widgets::label_key(ui, l, "target.label", "il.editor.target");
                let mut target = s.target.clone();
                let field =
                    widgets::text_edit(ui, "target", Some("il.editor.target"), &mut target, |t| {
                        t.hint_text(l.get("il.editor.target_hint"))
                            .desired_width(280.0)
                    });
                if field.changed() {
                    out.push(PanelAction::SetTarget(target.clone()));
                }
                // The folders a save can go to, by their names.
                for (i, root) in s.mod_roots.iter().enumerate() {
                    let name = root
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| root.display().to_string());
                    if widgets::small_button(ui, &format!("root.{i}"), None, name).clicked() {
                        out.push(PanelAction::SetTarget(
                            root.display().to_string().replace('\\', "/"),
                        ));
                    }
                }
                let scratch = SCRATCH_ROOT.rsplit('/').next().unwrap_or(SCRATCH_ROOT);
                if widgets::small_button(ui, "root.scratch", None, scratch).clicked() {
                    out.push(PanelAction::SetTarget(SCRATCH_ROOT.to_string()));
                }
                if widgets::button_styled(
                    ui,
                    "save",
                    Some("il.editor.save"),
                    l.get("il.editor.save"),
                    enabled(s.can_save()),
                )
                .clicked()
                {
                    out.push(PanelAction::Save);
                }
                ui.separator();
                if widgets::button_key(ui, l, "menu", "il.editor.menu").clicked() {
                    out.push(PanelAction::OpenMenu);
                }
            });
            if let Some(note) = &s.note {
                // What the last save or edit said.
                let text = if s.note_is_error {
                    RichText::new(note).color(ERROR_RED)
                } else {
                    RichText::new(note).weak()
                };
                widgets::label(ui, "note", None, text);
            }
        },
    );
}

fn tool_panel(ctx: &egui::Context, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    widgets::window(
        ctx,
        "editor.tools",
        None,
        |w| {
            w.anchor(egui::Align2::LEFT_TOP, egui::vec2(8.0, TOOLS_TOP))
                .resizable(false)
                .default_width(220.0)
        },
        |ui| {
            widgets::heading_key(ui, l, "title", "il.editor.tools");
            for (tool, key) in TOOLS {
                let id = format!("tool.{}", last_word(key));
                if widgets::selectable(ui, &id, Some(key), s.tool == *tool, l.get(key)).clicked() {
                    out.push(PanelAction::Tool(*tool));
                }
            }
            brush_controls(ui, s, l, out);
            vector_controls(ui, s, l, out);
            ui.separator();
            widgets::heading_key(ui, l, "map_title", "il.editor.map_title");
            widgets::group(ui, "meta", |ui| metadata(ui, s, l, out));
            let def = &s.doc.def;
            widgets::label(
                ui,
                "counts",
                Some("il.editor.counts"),
                l.fmt(
                    "il.editor.counts",
                    &[
                        ("zones", &def.zones.len() as &dyn Display),
                        ("rivers", &def.rivers.len()),
                        ("sides", &def.deployment.len()),
                        ("edges", &def.reinforcement_edges.len()),
                    ],
                ),
            );
            ui.separator();
            widgets::label(
                ui,
                "history",
                Some("il.editor.history_line"),
                RichText::new(l.fmt(
                    "il.editor.history_line",
                    &[("steps", &s.history.undo_len())],
                ))
                .weak(),
            );
        },
    );
}

fn menu(ctx: &egui::Context, s: &EditorSession, l: &Locale, out: &mut Vec<PanelAction>) {
    widgets::window(
        ctx,
        "editor.menu",
        Some(("il.editor.menu_title", l.get("il.editor.menu_title"))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(260.0)
        },
        |ui| {
            ui.vertical_centered_justified(|ui| {
                if widgets::button_key(ui, l, "resume", "il.editor.resume").clicked() {
                    out.push(PanelAction::CloseMenu);
                }
                if widgets::button_styled(
                    ui,
                    "save",
                    Some("il.editor.save"),
                    l.get("il.editor.save"),
                    enabled(s.can_save()),
                )
                .clicked()
                {
                    out.push(PanelAction::Save);
                }
                if s.view.quit_armed {
                    widgets::label(
                        ui,
                        "unsaved",
                        Some("il.editor.unsaved"),
                        RichText::new(l.get("il.editor.unsaved"))
                            .color(egui::Color32::from_rgb(255, 180, 80)),
                    );
                }
                if widgets::button_key(ui, l, "quit", "il.editor.quit").clicked() {
                    out.push(PanelAction::Quit);
                }
            });
        },
    );
}
