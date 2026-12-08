//! The editor session (T3-060, TDD §16): the map session of `il_mapedit`
//! (the document, its history, the active tool and every edit, T4-043)
//! with the editor's view of it: the camera, the terrain the renderer
//! shows, and what the frame's input and panel clicks do. The app owns the
//! window, the frame job and the transitions; it hands the session the
//! frame's input (`EditorInput`) and applies the `EditorEffect`s that come
//! back.

use glam::Vec2;
use il_core::Scalar;
use il_data::Registries;
use il_mapedit::brush::Block;
use il_mapedit::document::Saved;
use il_mapedit::session::{MapSession, MapView, ground_height};
use il_mapedit::vector::{Feature, record_points, to_vec2};
use il_render::terrain::project;
use il_render::{Camera, LineScene, TerrainMesh, nav_grid_lines, side_tint};
use il_sim_battle::LoadedMap;
use il_ui::{Action, Bindings, Gesture, InputState};

use crate::panels::{self, PanelAction};
use crate::tools;

pub use il_mapedit::session::{
    BRUSH_MAX_M, BRUSH_MIN_M, BrushSettings, MetaDraft, Tool, VectorSettings,
};

const BRUSH_STEP: f32 = 1.25;
/// The time a single click's dab counts for, seconds.
const CLICK_DT: f32 = 0.1;
const CURSOR: [u8; 4] = [255, 255, 255, 200];
/// A polyline in progress and the selected feature's vertex handles.
const DRAFT: [u8; 4] = [255, 220, 80, 230];
/// Structures and siege points (inert until Phase 6).
const INERT: [u8; 4] = [170, 170, 170, 220];

/// What the app hands the session each frame.
pub struct EditorInput<'a> {
    pub bindings: &'a Bindings,
    pub input: &'a InputState,
    /// The window in physical pixels.
    pub screen: Vec2,
    pub dt: f32,
    /// egui owns the pointer (a panel is under it) or the keyboard (a text
    /// field is focused): the tools stay idle.
    pub pointer_over_ui: bool,
    pub keyboard_in_ui: bool,
}

/// What the app must do after a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorEffect {
    /// The terrain changed: upload `session.view.terrain` with the next job.
    TerrainChanged,
    /// A save landed (already noted on screen; the app logs it).
    Saved(Saved),
    QuitToMenu,
}

/// Colours of the editor's line overlays.
const BORDER: [u8; 4] = [255, 255, 255, 120];
const RIVER: [u8; 4] = [90, 150, 230, 220];
const RIVER_EDGE: [u8; 4] = [90, 150, 230, 120];
/// Metres per outline segment along a polygon edge (they follow the ground).
const OUTLINE_STEP_M: f32 = 8.0;
/// Width of the reinforcement edge band, metres inside the map edge.
const EDGE_BAND_M: f32 = 6.0;

/// What the editor shows of a map session and holds between frames: the
/// core tells it when the map changed (`MapView`), and it keeps the terrain
/// mesh in step.
pub struct EditorView {
    pub camera: Camera,
    /// The CPU terrain mesh the renderer draws; `terrain_dirty` asks the app
    /// to upload it again.
    pub terrain: TerrainMesh,
    pub terrain_dirty: bool,
    /// The Escape menu.
    pub menu_open: bool,
    /// Quit was asked once with unsaved changes; the next Quit goes.
    pub quit_armed: bool,
    /// The nav preview overlay (T3-063): `F5` or the panel's checkbox.
    pub show_nav: bool,
    /// The vertex a select drag moves.
    pub dragging: Option<(Feature, usize)>,
    /// The ground point under the cursor this frame.
    pub cursor_world: Option<Vec2>,
    pub(crate) camera_framed: bool,
}

impl MapView for EditorView {
    fn open(loaded: &LoadedMap, regs: &Registries) -> Self {
        let centre = Vec2::new(
            loaded.width.to_f32_render() * 0.5,
            loaded.height.to_f32_render() * 0.5,
        );
        Self {
            camera: Camera::new(centre),
            terrain: TerrainMesh::build(loaded, regs),
            terrain_dirty: true,
            menu_open: false,
            quit_armed: false,
            show_nav: false,
            dragging: None,
            cursor_world: None,
            camera_framed: false,
        }
    }

    fn rebuilt(&mut self, loaded: &LoadedMap, regs: &Registries) {
        self.terrain = TerrainMesh::build(loaded, regs);
        self.terrain_dirty = true;
    }

    fn heights_patched(&mut self, loaded: &LoadedMap, block: Block) {
        self.terrain
            .patch_heights(loaded, block.i0, block.j0, block.i1, block.j1);
        self.terrain_dirty = true;
    }

    fn zones_patched(&mut self, loaded: &LoadedMap, regs: &Registries, block: Block) {
        self.terrain
            .patch_zones(loaded, regs, block.i0, block.j0, block.i1, block.j1);
        self.terrain_dirty = true;
    }

    fn palette_grew(&mut self, loaded: &LoadedMap, regs: &Registries) {
        self.terrain.refresh_palette(loaded, regs);
    }

    fn touched(&mut self) {
        self.quit_armed = false;
    }

    fn resized(&mut self) {
        self.camera_framed = false;
    }
}

/// The map session as the GUI editor holds it. Everything that edits the
/// map is `MapSession`'s own; what reads the frame's input and draws is
/// [`EditorSessionExt`].
pub type EditorSession = MapSession<EditorView>;

/// The editor's half of the session: the frame's input, the panels and the
/// overlays.
pub trait EditorSessionExt {
    /// The frame's keys and gestures (the camera keys are the app's).
    fn handle_input(&mut self, input: &EditorInput<'_>) -> Vec<EditorEffect>;
    /// Draws the panels and applies their clicks.
    fn ui(&mut self, ctx: &egui::Context) -> Vec<EditorEffect>;
    /// The frame's line overlays: the map border, zone polygons in their
    /// type's colour, rivers with their width, the deployment polygons per
    /// side and the reinforcement edge bands.
    fn build_lines(&self, screen: Vec2, lines: &mut LineScene);
    /// The ground point under screen pixel `s`: the height-zero pick
    /// refined against the terrain so a hill is hit where it is drawn.
    fn ground_point(&self, s: Vec2, screen: Vec2) -> Vec2;
    /// The vertex nearest screen point `cursor` within
    /// [`PICK_PX`](crate::tools::PICK_PX), over every feature (the selected
    /// one first on a tie).
    fn pick_vertex_at(&self, cursor: Vec2, screen: Vec2) -> Option<(Feature, usize)>;
    /// Centres the camera on the feature `field` names and selects it.
    fn focus_field(&mut self, field: &str);
}

/// Frames the whole map the first time the window size is known.
fn ensure_framed(s: &mut EditorSession, screen: Vec2) {
    if s.view.camera_framed || screen.x <= 1.0 {
        return;
    }
    s.view.camera_framed = true;
    let w = s.loaded.width.to_f32_render() + 2.0 * OUTLINE_STEP_M;
    let h = s.loaded.height.to_f32_render() + 2.0 * OUTLINE_STEP_M;
    let fit = (screen.x / w).min(screen.y / (h * s.view.camera.pitch));
    s.view.camera.zoom = fit.clamp(Camera::MIN_ZOOM, Camera::DEFAULT_ZOOM);
}

/// The brushes' gestures: a click is one dab, a drag a stroke of one
/// dab per frame; one history step per gesture.
fn brush_input(s: &mut EditorSession, input: &EditorInput<'_>) {
    if !matches!(s.tool, Tool::HeightBrush | Tool::ZoneBrush) {
        return;
    }
    let (b, i) = (input.bindings, input.input);
    if let Some(drag) = i.drag(b, Action::EditorPaint) {
        if !s.stroking() && input.pointer_over_ui {
            return;
        }
        let at = s.ground_point(drag.to, input.screen);
        if !s.stroking() {
            s.begin_stroke(at);
        }
        s.dab(at, input.dt);
        return;
    }
    if s.stroking() {
        s.end_stroke();
    }
    if input.pointer_over_ui {
        return;
    }
    if let Some(Gesture::Click { pos, .. }) = i.gesture(b, Action::EditorPaint) {
        let at = s.ground_point(pos, input.screen);
        s.begin_stroke(at);
        s.dab(at, CLICK_DT);
        s.end_stroke();
    }
}

impl EditorSessionExt for EditorSession {
    fn handle_input(&mut self, input: &EditorInput<'_>) -> Vec<EditorEffect> {
        ensure_framed(self, input.screen);
        let mut effects = Vec::new();
        let (b, i) = (input.bindings, input.input);
        if input.keyboard_in_ui {
            return effects;
        }
        if i.pressed(b, Action::PauseMenu) {
            if self.draft.is_empty() {
                self.view.menu_open = !self.view.menu_open;
                self.view.quit_armed = false;
            } else {
                // Escape drops a polyline or polygon in progress first.
                self.draft.clear();
            }
        }
        if i.pressed(b, Action::QuickSave)
            && let Some(saved) = self.save()
        {
            effects.push(EditorEffect::Saved(saved));
        }
        if i.pressed(b, Action::EditorUndo) {
            self.undo();
        }
        if i.pressed(b, Action::EditorRedo) {
            self.redo();
        }
        if i.pressed(b, Action::DebugNavGrid) {
            self.view.show_nav = !self.view.show_nav;
        }
        let grow = i.pressed(b, Action::EditorBrushGrow);
        let shrink = i.pressed(b, Action::EditorBrushShrink);
        if grow || shrink {
            let f = if grow { BRUSH_STEP } else { 1.0 / BRUSH_STEP };
            let r = match self.tool {
                Tool::ZoneBrush => &mut self.brush.zone_radius,
                _ => &mut self.brush.radius,
            };
            *r = (*r * f).clamp(BRUSH_MIN_M, BRUSH_MAX_M);
        }
        self.view.cursor_world = i.cursor().map(|c| self.ground_point(c, input.screen));
        brush_input(self, input);
        tools::vector_input(self, input);
        self.nav.poll(&self.loaded, &self.regs);
        if std::mem::take(&mut self.view.terrain_dirty) {
            effects.push(EditorEffect::TerrainChanged);
        }
        effects
    }

    fn ground_point(&self, s: Vec2, screen: Vec2) -> Vec2 {
        let cam = &self.view.camera;
        let mut p = cam.screen_to_world(s, screen);
        for _ in 0..3 {
            let h = ground_height(&self.loaded, p);
            p = cam.screen_to_world(s + Vec2::new(0.0, h * cam.zoom * cam.elevation), screen);
        }
        p
    }

    fn pick_vertex_at(&self, cursor: Vec2, screen: Vec2) -> Option<(Feature, usize)> {
        tools::pick_vertex_at(self, cursor, screen)
    }

    fn focus_field(&mut self, field: &str) {
        tools::focus_field(self, field);
    }

    fn ui(&mut self, ctx: &egui::Context) -> Vec<EditorEffect> {
        let actions = panels::draw(ctx, self);
        let mut effects = Vec::new();
        for action in actions {
            match action {
                PanelAction::Undo => self.undo(),
                PanelAction::Redo => self.redo(),
                PanelAction::Save => {
                    if let Some(saved) = self.save() {
                        effects.push(EditorEffect::Saved(saved));
                    }
                }
                PanelAction::SetTarget(t) => {
                    self.target = t;
                    self.view.quit_armed = false;
                    self.refresh_diagnostics();
                }
                PanelAction::ShowNav(on) => self.view.show_nav = on,
                PanelAction::Focus(field) => self.focus_field(&field),
                PanelAction::OpenMenu => {
                    self.view.menu_open = true;
                    self.view.quit_armed = false;
                }
                PanelAction::CloseMenu => {
                    self.view.menu_open = false;
                    self.view.quit_armed = false;
                }
                PanelAction::Quit => {
                    if self.doc.dirty && !self.view.quit_armed {
                        self.view.quit_armed = true;
                    } else {
                        effects.push(EditorEffect::QuitToMenu);
                    }
                }
                PanelAction::Tool(tool) => {
                    self.end_stroke();
                    self.draft.clear();
                    self.tool = tool;
                }
                PanelAction::Brush(settings) => self.brush = settings,
                PanelAction::Vector(settings) => self.vector = settings,
                PanelAction::Finish => self.tool_finish(),
                PanelAction::Cancel => self.draft.clear(),
                PanelAction::DeleteSelected => self.delete_selected(),
                PanelAction::ToggleEdge(side, edge) => self.toggle_edge(side, edge),
                PanelAction::MetaEdit(draft) => self.meta = draft,
                PanelAction::MetaApply => self.apply_meta(),
            }
        }
        if std::mem::take(&mut self.view.terrain_dirty) {
            effects.push(EditorEffect::TerrainChanged);
        }
        effects
    }

    fn build_lines(&self, screen: Vec2, lines: &mut LineScene) {
        let map = &self.loaded;
        let cam = &self.view.camera;
        let (w, h) = (map.width.to_f32_render(), map.height.to_f32_render());
        ground_polyline(
            map,
            cam,
            screen,
            &[
                Vec2::ZERO,
                Vec2::new(w, 0.0),
                Vec2::new(w, h),
                Vec2::new(0.0, h),
            ],
            true,
            BORDER,
            lines,
        );
        for z in &self.doc.def.zones {
            let colour = z.zone.map_or([255, 255, 255, 200], |hd| {
                let c = self.regs.zones.get(hd).colour.0;
                [c[0], c[1], c[2], 220]
            });
            let pts: Vec<Vec2> = z
                .polygon
                .iter()
                .map(|p| Vec2::new(p.x.to_f32_render(), p.y.to_f32_render()))
                .collect();
            ground_polyline(map, cam, screen, &pts, true, colour, lines);
        }
        for r in &self.doc.def.rivers {
            let pts: Vec<Vec2> = r
                .points
                .iter()
                .map(|p| Vec2::new(p.x.to_f32_render(), p.y.to_f32_render()))
                .collect();
            ground_polyline(map, cam, screen, &pts, false, RIVER, lines);
            let half = r.width.to_f32_render() * 0.5;
            for side in [-1.0, 1.0] {
                let offset: Vec<Vec2> = pts
                    .windows(2)
                    .flat_map(|s| {
                        let d = (s[1] - s[0]).normalize_or_zero();
                        let n = Vec2::new(-d.y, d.x) * half * side;
                        [s[0] + n, s[1] + n]
                    })
                    .collect();
                for seg in offset.chunks(2) {
                    ground_polyline(map, cam, screen, seg, false, RIVER_EDGE, lines);
                }
            }
        }
        // From the document, so a dragged vertex moves its outline at once.
        for d in &self.doc.def.deployment {
            let pts: Vec<Vec2> = d.polygon.iter().map(|p| to_vec2(*p)).collect();
            ground_polyline(map, cam, screen, &pts, true, side_tint(d.side), lines);
        }
        for rec in self
            .doc
            .def
            .structures
            .iter()
            .chain(&self.doc.def.siege_points)
        {
            let pts = record_points(rec);
            if pts.len() == 1 {
                let p = pts[0];
                for d in [Vec2::new(3.0, 3.0), Vec2::new(3.0, -3.0)] {
                    ground_polyline(map, cam, screen, &[p - d, p + d], false, INERT, lines);
                }
            } else {
                ground_polyline(map, cam, screen, &pts, false, INERT, lines);
            }
        }
        if self.view.show_nav
            && let Some(grid) = &self.nav.grid
        {
            nav_grid_lines(grid, map, cam, screen, lines, true);
        }
        if !self.draft.is_empty() {
            let mut pts = self.draft.clone();
            pts.extend(self.view.cursor_world);
            ground_polyline(map, cam, screen, &pts, false, DRAFT, lines);
        }
        if let Some(f) = self.selected
            && let Some(pts) = self.feature_points(f)
        {
            for p in pts {
                let s = project(map, cam, screen, p);
                lines.circle(s, 4.0, 8, DRAFT);
            }
        }
        let radius = match self.tool {
            Tool::HeightBrush => Some(self.brush.radius),
            Tool::ZoneBrush => Some(self.brush.zone_radius),
            _ => None,
        };
        if let (Some(r), Some(c)) = (radius, self.view.cursor_world) {
            let ring: Vec<Vec2> = (0..48)
                .map(|k| {
                    let a = k as f32 / 48.0 * std::f32::consts::TAU;
                    c + Vec2::new(a.cos(), a.sin()) * r
                })
                .collect();
            ground_polyline(map, cam, screen, &ring, true, CURSOR, lines);
        }
        for e in &self.doc.def.reinforcement_edges {
            let tint = side_tint(e.side);
            let b = EDGE_BAND_M;
            let (a, c) = match e.edge {
                il_data::MapEdge::South => (Vec2::new(0.0, b), Vec2::new(w, b)),
                il_data::MapEdge::North => (Vec2::new(0.0, h - b), Vec2::new(w, h - b)),
                il_data::MapEdge::West => (Vec2::new(b, 0.0), Vec2::new(b, h)),
                il_data::MapEdge::East => (Vec2::new(w - b, 0.0), Vec2::new(w - b, h)),
            };
            ground_polyline(map, cam, screen, &[a, c], false, tint, lines);
        }
    }
}

/// A polyline drawn along the ground, each edge in `OUTLINE_STEP_M` steps.
fn ground_polyline(
    map: &LoadedMap,
    camera: &Camera,
    screen: Vec2,
    points: &[Vec2],
    closed: bool,
    colour: [u8; 4],
    lines: &mut LineScene,
) {
    let n = points.len();
    if n < 2 {
        return;
    }
    let edges = if closed { n } else { n - 1 };
    for k in 0..edges {
        let a = points[k];
        let b = points[(k + 1) % n];
        let steps = ((b - a).length() / OUTLINE_STEP_M).ceil().max(1.0) as u32;
        let mut prev = project(map, camera, screen, a);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let cur = project(map, camera, screen, a + (b - a) * t);
            lines.segment(prev, cur, colour);
            prev = cur;
        }
    }
}
