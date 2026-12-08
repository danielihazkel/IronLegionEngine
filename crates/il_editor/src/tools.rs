//! The vector tools' and the select tool's gestures (T3-062, TDD §16):
//! clicks that add a point or finish a polyline, and the select tool's
//! pick, drag, insert and delete by screen position. The edits themselves
//! are the core's (`il_mapedit::tools`, T4-043), which a map script calls
//! too.

use glam::Vec2;
use il_mapedit::vector::{Feature, pick_edge, pick_vertex};
use il_render::terrain::project;
use il_ui::{Action, Gesture};

use crate::session::{EditorInput, EditorSession, EditorSessionExt, Tool};

/// Pixels within which a click picks a vertex or an edge.
pub const PICK_PX: f32 = 8.0;

/// The vector tools' gestures: `editor_paint` clicks add a point (or
/// place a point record), `editor_alt` finishes; the select tool picks,
/// drags, inserts and deletes vertices.
pub(crate) fn vector_input(s: &mut EditorSession, input: &EditorInput<'_>) {
    let (b, i) = (input.bindings, input.input);
    if s.tool == Tool::Select {
        select_input(s, input);
        return;
    }
    if !matches!(
        s.tool,
        Tool::River
            | Tool::Road
            | Tool::Polygon
            | Tool::Deployment
            | Tool::Structure
            | Tool::SiegePoint
    ) || input.pointer_over_ui
    {
        return;
    }
    if let Some(Gesture::Click { pos, .. }) = i.gesture(b, Action::EditorPaint) {
        let at = s.ground_point(pos, input.screen);
        s.tool_click(at);
    }
    if let Some(Gesture::Click { .. }) = i.gesture(b, Action::EditorAlt) {
        s.tool_finish();
    }
}

/// The vertex nearest screen point `cursor` within [`PICK_PX`], over
/// every feature (the selected one first on a tie).
pub(crate) fn pick_vertex_at(
    s: &EditorSession,
    cursor: Vec2,
    screen: Vec2,
) -> Option<(Feature, usize)> {
    let mut best: Option<(Feature, usize, f32)> = None;
    let mut feats = s.features();
    if let Some(sel) = s.selected {
        feats.retain(|f| *f != sel);
        feats.insert(0, sel);
    }
    for f in feats {
        let Some(pts) = s.feature_points(f) else {
            continue;
        };
        let scr: Vec<Vec2> = pts
            .iter()
            .map(|p| project(&s.loaded, &s.view.camera, screen, *p))
            .collect();
        if let Some((k, d)) = pick_vertex(&scr, cursor, PICK_PX)
            && best.is_none_or(|(_, _, bd)| d < bd)
        {
            best = Some((f, k, d));
        }
    }
    best.map(|(f, k, _)| (f, k))
}

/// The edge nearest `cursor` within [`PICK_PX`]: the feature, the index
/// the new vertex takes.
fn pick_edge_at(s: &EditorSession, cursor: Vec2, screen: Vec2) -> Option<(Feature, usize)> {
    let mut best: Option<(Feature, usize, f32)> = None;
    for f in s.features() {
        let Some(pts) = s.feature_points(f) else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        let scr: Vec<Vec2> = pts
            .iter()
            .map(|p| project(&s.loaded, &s.view.camera, screen, *p))
            .collect();
        if let Some((k, _, d)) = pick_edge(&scr, f.closed(), cursor, PICK_PX)
            && best.is_none_or(|(_, _, bd)| d < bd)
        {
            best = Some((f, k + 1, d));
        }
    }
    best.map(|(f, k, _)| (f, k))
}

/// The select tool: a click on a vertex selects its feature, on an
/// edge inserts a vertex there, elsewhere clears the selection; a drag
/// from a vertex moves it (one history step, the view rebuilt at the
/// end); `editor_alt` on a vertex deletes it.
fn select_input(s: &mut EditorSession, input: &EditorInput<'_>) {
    let (b, i, screen) = (input.bindings, input.input, input.screen);
    if let Some(drag) = i.drag(b, Action::EditorPaint) {
        if s.view.dragging.is_none() {
            if input.pointer_over_ui {
                return;
            }
            let Some((f, k)) = pick_vertex_at(s, drag.from, screen) else {
                return;
            };
            s.begin_edit();
            s.view.dragging = Some((f, k));
            s.selected = Some(f);
        }
        if let Some((f, k)) = s.view.dragging {
            let at = s.ground_point(drag.to, screen);
            s.move_vertex(f, k, at);
        }
        return;
    }
    if s.view.dragging.take().is_some() {
        s.edited();
    }
    if input.pointer_over_ui {
        return;
    }
    if let Some(Gesture::Click { pos, .. }) = i.gesture(b, Action::EditorPaint) {
        if let Some((f, _)) = pick_vertex_at(s, pos, screen) {
            s.selected = Some(f);
        } else if let Some((f, k)) = pick_edge_at(s, pos, screen) {
            let at = s.ground_point(pos, screen);
            s.insert_vertex(f, k, at);
        } else {
            s.selected = None;
        }
    }
    if let Some(Gesture::Click { pos, .. }) = i.gesture(b, Action::EditorAlt)
        && let Some((f, k)) = pick_vertex_at(s, pos, screen)
    {
        s.delete_vertex(f, k);
    }
}

/// Centres the camera on the feature `field` names and selects it.
pub(crate) fn focus_field(s: &mut EditorSession, field: &str) {
    let Some(f) = s.feature_of_field(field) else {
        return;
    };
    let Some(pts) = s.feature_points(f).filter(|p| !p.is_empty()) else {
        return;
    };
    let sum = pts.iter().fold(Vec2::ZERO, |a, p| a + *p);
    s.view.camera.center = sum / pts.len() as f32;
    s.selected = Some(f);
}
