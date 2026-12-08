//! The map session without a renderer (T4-043, TDD §16): the document, its
//! history, the active tool and its parameters, the document as the sim
//! reads it, the nav preview and the diagnostics, and every edit a tool
//! makes. The GUI editor (`il_editor`) and a map script (`crate::script`)
//! call the same methods, so a map made by either is the same map.
//!
//! What draws the map is a [`MapView`]: the editor's holds a camera and a
//! terrain mesh and is told when to rebuild or patch them; a script's is
//! `()` and is told nothing.

use std::path::PathBuf;
use std::sync::Arc;

use glam::Vec2;
use il_core::{S, Scalar, V2};
use il_data::{ContentId, Diagnostic, Locale, Registries, read_manifest};
use il_sim_battle::{LoadedMap, MapError};

use crate::brush::{Block, Falloff, HeightDab, HeightOp, height_dab, zone_dab};
use crate::diagnostics::{check, has_errors};
use crate::document::{History, MapDocument, Saved};
use crate::preview::NavPreview;
use crate::vector::Feature;

/// The active tool (T3-060 select, T3-061 the brushes, T3-062 the vector
/// tools). The parameters live in [`BrushSettings`] and
/// [`VectorSettings`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Pick, drag, insert and delete vertices of every feature.
    Select,
    HeightBrush,
    ZoneBrush,
    /// A polyline appended to `rivers` with the panel's width.
    River,
    /// A polyline widened into a road zone polygon.
    Road,
    /// A zone polygon of the panel's type (fords and bridges included).
    Polygon,
    /// The deployment polygon of the panel's side (replacing the old one).
    Deployment,
    /// A wall polyline, or a gate or tower point (inert until Phase 6).
    Structure,
    /// A ladder, ram or tower point and its facing (inert until Phase 6).
    SiegePoint,
}

/// The vector tools' parameters, set in the tool panel (T3-062).
#[derive(Clone, Debug, PartialEq)]
pub struct VectorSettings {
    pub river_width: f32,
    pub road_width: f32,
    pub road_zone: ContentId,
    pub polygon_zone: ContentId,
    /// The side the deployment tool, the edge toggles and the structures'
    /// `faction_side` use.
    pub side: u8,
    /// `wall`, `gate` or `tower`.
    pub structure: &'static str,
    /// `ladder`, `ram` or `tower`.
    pub siege: &'static str,
}

/// The metadata panel's fields as typed, applied as one history step.
#[derive(Clone, Debug, PartialEq)]
pub struct MetaDraft {
    pub id: String,
    pub name_key: String,
    pub size: [f32; 2],
    /// Comma-separated.
    pub tags: String,
    pub weather: Vec<String>,
    pub base_zone: ContentId,
}

impl MetaDraft {
    pub fn of(doc: &MapDocument) -> Self {
        let d = &doc.def;
        Self {
            id: d.id.as_str().to_string(),
            name_key: d.name_key.clone(),
            size: [d.size.w.to_f32_render(), d.size.h.to_f32_render()],
            tags: d.campaign_terrain_tags.join(", "),
            weather: d.weather_allowed.clone(),
            base_zone: d.base_zone.clone(),
        }
    }
}

/// The brushes' parameters, set in the tool panel (T3-061).
#[derive(Clone, Debug, PartialEq)]
pub struct BrushSettings {
    pub op: HeightOp,
    pub falloff: Falloff,
    /// Height brush radius, metres.
    pub radius: f32,
    /// Metres per second (Raise, Lower) or approach rate per second.
    pub strength: f32,
    /// The zone type the zone brush paints.
    pub zone: ContentId,
    /// Zone brush radius, metres.
    pub zone_radius: f32,
}

/// Brush radius limits, metres; `editor_brush_grow` / `shrink` step by 25 %.
pub const BRUSH_MIN_M: f32 = 2.0;
pub const BRUSH_MAX_M: f32 = 400.0;

/// A stroke in progress: Flatten's target height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stroke {
    target: f32,
}

/// What shows a session's map, told when the map changed under it. Every
/// hook has an empty default: a view overrides the ones it draws from.
pub trait MapView: Sized {
    /// The view of a session that has just opened `loaded`.
    fn open(loaded: &LoadedMap, regs: &Registries) -> Self;
    /// `loaded` was rebuilt whole from the document (an edit committed, an
    /// undo or a redo, new registries).
    fn rebuilt(&mut self, _loaded: &LoadedMap, _regs: &Registries) {}
    /// The heights of `block` (height cells) changed under a brush.
    fn heights_patched(&mut self, _loaded: &LoadedMap, _block: Block) {}
    /// The zones of `block` (zone cells) changed under a brush.
    fn zones_patched(&mut self, _loaded: &LoadedMap, _regs: &Registries, _block: Block) {}
    /// The zone brush painted a type the map did not hold yet.
    fn palette_grew(&mut self, _loaded: &LoadedMap, _regs: &Registries) {}
    /// The document changed, or was saved: whatever the view was holding
    /// about its unsaved state (a quit asked once) no longer stands.
    fn touched(&mut self) {}
    /// The map's size changed.
    fn resized(&mut self) {}
}

/// A script has no view.
impl MapView for () {
    fn open(_: &LoadedMap, _: &Registries) -> Self {}
}

/// Terrain height at a float world position (what the renderer's
/// `ground_height` computes, here without the renderer).
pub fn ground_height(map: &LoadedMap, p: Vec2) -> f32 {
    map.height_at(V2::new(S::from_f32_data(p.x), S::from_f32_data(p.y)))
        .to_f32_render()
}

pub struct MapSession<V: MapView = ()> {
    pub doc: MapDocument,
    pub history: History,
    pub tool: Tool,
    pub regs: Arc<Registries>,
    /// The mod roots the app loaded, in load order (the quick picks).
    pub mod_roots: Vec<PathBuf>,
    /// The save target's path field.
    pub target: String,
    /// The document as the sim reads it, rebuilt with every committed edit.
    pub loaded: LoadedMap,
    /// The last save's or failure's text, shown in the editor's top bar.
    pub note: Option<String>,
    pub note_is_error: bool,
    /// The nav grid of the document, rebuilt off-thread after edits.
    pub nav: NavPreview,
    /// The document's problems; an error blocks Save (T3-063).
    pub diagnostics: Vec<Diagnostic>,
    pub brush: BrushSettings,
    pub vector: VectorSettings,
    /// The vector tool's points so far (T3-062).
    pub draft: Vec<Vec2>,
    /// The select tool's feature.
    pub selected: Option<Feature>,
    pub meta: MetaDraft,
    /// What draws the map.
    pub view: V,
    stroke: Option<Stroke>,
}

impl<V: MapView> MapSession<V> {
    /// Opens `doc`; `target` prefills the save path field.
    pub fn open(
        mut doc: MapDocument,
        regs: Arc<Registries>,
        mod_roots: Vec<PathBuf>,
        target: Option<PathBuf>,
    ) -> Result<Self, MapError> {
        doc.resolve_zones(&regs);
        let loaded = doc.to_loaded(&regs)?;
        let view = V::open(&loaded, &regs);
        let mut nav = NavPreview::new();
        nav.rebuild_now(&loaded, &regs);
        let mut zones: Vec<&ContentId> = regs.zones.all_ids().collect();
        zones.sort();
        let zone = zones
            .iter()
            .find(|z| z.as_str().ends_with(":forest"))
            .or(zones.first())
            .map_or_else(|| doc.def.base_zone.clone(), |z| (*z).clone());
        let brush = BrushSettings {
            op: HeightOp::Raise,
            falloff: Falloff::Smooth,
            radius: 40.0,
            strength: 4.0,
            zone,
            zone_radius: 16.0,
        };
        let pick = |suffix: &str, crossing: Option<bool>| -> ContentId {
            zones
                .iter()
                .find(|z| z.as_str().ends_with(suffix))
                .or_else(|| {
                    zones.iter().find(|z| {
                        crossing.is_none_or(|c| {
                            regs.zones
                                .lookup(z)
                                .is_some_and(|h| regs.zones.get(h).crossing == c)
                        })
                    })
                })
                .map_or_else(|| doc.def.base_zone.clone(), |z| (*z).clone())
        };
        let vector = VectorSettings {
            river_width: 12.0,
            road_width: 8.0,
            road_zone: pick(":road", Some(false)),
            polygon_zone: pick(":bridge", Some(true)),
            side: 0,
            structure: "wall",
            siege: "ladder",
        };
        let meta = MetaDraft::of(&doc);
        let mut s = Self {
            doc,
            history: History::new(),
            tool: Tool::Select,
            regs,
            mod_roots,
            target: target.map(|p| display(&p)).unwrap_or_default(),
            loaded,
            note: None,
            note_is_error: false,
            nav,
            diagnostics: Vec::new(),
            brush,
            vector,
            draft: Vec::new(),
            selected: None,
            meta,
            view,
            stroke: None,
        };
        s.refresh_diagnostics();
        Ok(s)
    }

    /// Re-runs the document's checks (after every edit and on a target
    /// change: the namespace warning reads the target's manifest).
    pub fn refresh_diagnostics(&mut self) {
        let namespaces = self.target_namespaces();
        self.diagnostics = check(&self.doc, &self.regs, namespaces.as_deref());
    }

    /// The namespaces the target mod may define new content in, as the
    /// loader has them (`LoadedMod::namespaces`, Modding SDK §3.5): the
    /// mod's id, and for the game (the first root) the `namespaces` its
    /// manifest declares. `None` with no target or no readable manifest.
    ///
    /// Until the Phase 3 audit (T3-080) this was the manifest's
    /// `namespaces` alone, which is empty for every mod but the game and
    /// was read as "not the game" even for the game, so every new id drew
    /// the warning.
    pub fn target_namespaces(&self) -> Option<Vec<String>> {
        let target = self.target.trim();
        if target.is_empty() {
            return None;
        }
        let root = std::path::Path::new(target);
        let same = |a: &std::path::Path, b: &std::path::Path| {
            a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
        };
        let is_game = self.mod_roots.first().is_some_and(|g| same(g, root));
        let m = read_manifest(root, is_game).ok()?.manifest;
        let mut namespaces = vec![m.id];
        for n in m.namespaces {
            if !namespaces.contains(&n) {
                namespaces.push(n);
            }
        }
        Some(namespaces)
    }

    /// Whether Save is allowed: a target is set and no error stands.
    pub fn can_save(&self) -> bool {
        !self.target.trim().is_empty() && !has_errors(&self.diagnostics)
    }

    pub fn locale(&self) -> &Locale {
        &self.regs.locale
    }

    /// A hot reload swapped the registries: zone handles and colours may
    /// have moved.
    pub fn set_registries(&mut self, regs: Arc<Registries>) {
        self.regs = regs;
        self.rebuild_view();
    }

    /// Rebuilds the sim view (and through the hook, what is drawn) from
    /// the document.
    pub fn rebuild_view(&mut self) {
        self.doc.resolve_zones(&self.regs);
        match self.doc.to_loaded(&self.regs) {
            Ok(loaded) => {
                self.loaded = loaded;
                self.view.rebuilt(&self.loaded, &self.regs);
            }
            Err(e) => self.set_note(e.to_string(), true),
        }
        self.nav.mark();
        self.refresh_diagnostics();
        self.meta = MetaDraft::of(&self.doc);
        if self
            .selected
            .is_some_and(|f| self.feature_points(f).is_none())
        {
            self.selected = None;
        }
    }

    pub fn set_note(&mut self, text: String, error: bool) {
        self.note = Some(text);
        self.note_is_error = error;
    }

    /// Records the document before an edit; the caller then edits `doc`
    /// and calls [`edited`](Self::edited).
    pub fn begin_edit(&mut self) {
        self.history.push(self.doc.clone());
    }

    /// After an edit: marks the document dirty and rebuilds the view.
    pub fn edited(&mut self) {
        self.doc.dirty = true;
        self.view.touched();
        self.rebuild_view();
    }

    pub fn undo(&mut self) {
        if self.history.undo(&mut self.doc) {
            self.view.touched();
            self.rebuild_view();
        }
    }

    pub fn redo(&mut self) {
        if self.history.redo(&mut self.doc) {
            self.view.touched();
            self.rebuild_view();
        }
    }

    /// Saves into the target folder; the outcome lands in the note.
    pub fn save(&mut self) -> Option<Saved> {
        let l = self.regs.clone();
        let l = &l.locale;
        if self.target.trim().is_empty() {
            self.set_note(l.get("il.editor.no_target").to_string(), true);
            return None;
        }
        self.refresh_diagnostics();
        if has_errors(&self.diagnostics) {
            self.set_note(l.get("il.editor.save_blocked").to_string(), true);
            return None;
        }
        let root = PathBuf::from(self.target.trim());
        let painted = !self.doc.zone_raster.is_empty();
        let result = self.doc.save(&root);
        if painted {
            // The paint became polygons: resolve them and redraw.
            self.rebuild_view();
        }
        match result {
            Ok(saved) => {
                self.set_note(
                    l.fmt(
                        "il.editor.saved",
                        &[
                            ("json5", &display(&saved.json5)),
                            ("hgt", &display(&saved.hgt)),
                        ],
                    ),
                    false,
                );
                self.view.touched();
                Some(saved)
            }
            Err(e) => {
                self.set_note(
                    l.fmt("il.editor.save_failed", &[("error", &e.to_string())]),
                    true,
                );
                None
            }
        }
    }

    /// Whether a brush stroke is in progress.
    pub fn stroking(&self) -> bool {
        self.stroke.is_some()
    }

    /// Starts a brush stroke at `at`: one history step, Flatten's target.
    pub fn begin_stroke(&mut self, at: Vec2) {
        self.begin_edit();
        self.stroke = Some(Stroke {
            target: ground_height(&self.loaded, at),
        });
    }

    /// Ends the stroke: the map's mean height follows the new ground.
    pub fn end_stroke(&mut self) {
        if self.stroke.take().is_some() {
            self.loaded.refresh_mean_height();
            self.doc.dirty = true;
            self.view.touched();
            self.refresh_diagnostics();
        }
    }

    /// One dab of the active brush at `at` over `dt` seconds; patches the
    /// sim view (and through the hooks, the terrain) of the touched block
    /// only.
    pub fn dab(&mut self, at: Vec2, dt: f32) {
        let Some(stroke) = self.stroke else {
            return;
        };
        match self.tool {
            Tool::HeightBrush => {
                let (cols, rows) = self.doc.height_dims();
                let scale = self.doc.def.heightmap.scale.to_f32_render();
                let block = height_dab(
                    &mut self.doc.heights,
                    cols,
                    rows,
                    self.loaded.height_cell.to_f32_render(),
                    65_535.0 * scale,
                    &HeightDab {
                        op: self.brush.op,
                        falloff: self.brush.falloff,
                        centre: at,
                        radius: self.brush.radius,
                        strength: self.brush.strength,
                        dt,
                        target: stroke.target,
                    },
                );
                self.patch_heights(block);
            }
            Tool::ZoneBrush => {
                let (cols, rows) = (self.loaded.zone_cols, self.loaded.zone_rows);
                let cell = self.loaded.zone_cell.to_f32_render();
                self.doc.ensure_raster(cols, rows, cell);
                let known = self.doc.raster_zones.len();
                let Some(k) = self.doc.raster_value(&self.brush.zone) else {
                    let regs = self.regs.clone();
                    self.set_note(
                        regs.locale.get("il.editor.too_many_zones").to_string(),
                        true,
                    );
                    return;
                };
                if self.doc.raster_zones.len() > known {
                    let Some(h) = self.regs.zones.lookup(&self.brush.zone) else {
                        return;
                    };
                    self.loaded.zone_handles.push(h);
                    self.view.palette_grew(&self.loaded, &self.regs);
                }
                let block = zone_dab(
                    &mut self.doc.zone_raster,
                    cols,
                    rows,
                    cell,
                    at,
                    self.brush.zone_radius,
                    k,
                );
                self.patch_zones(block);
            }
            _ => {}
        }
    }

    /// Copies the quantised heights of `block` into the sim view.
    fn patch_heights(&mut self, block: Block) {
        if block.is_empty() {
            return;
        }
        let cols = self.loaded.height_cols;
        let scale = self.doc.def.heightmap.scale;
        let scale_f = scale.to_f32_render();
        for j in block.j0..block.j1 {
            for i in block.i0..block.i1 {
                let k = (j * cols + i) as usize;
                let raw = (self.doc.heights[k] / scale_f).round().clamp(0.0, 65_535.0) as u16;
                self.loaded.heights[k] = S::from_i32(i32::from(raw)) * scale;
            }
        }
        self.view.heights_patched(&self.loaded, block);
        self.nav.mark();
    }

    /// Copies the painted cells of `block` into the sim view.
    fn patch_zones(&mut self, block: Block) {
        if block.is_empty() {
            return;
        }
        let cols = self.loaded.zone_cols;
        for j in block.j0..block.j1 {
            for i in block.i0..block.i1 {
                let slot = (j * cols + i) as usize;
                let k = self.doc.zone_raster[slot];
                if k != 0 {
                    self.loaded.zones[slot] = self.doc.loaded_index(k);
                }
            }
        }
        self.view.zones_patched(&self.loaded, &self.regs, block);
        self.nav.mark();
    }

    /// ` — editor — rome:test_field*` for the window title.
    pub fn title_suffix(&self) -> String {
        format!(
            "{}{}",
            self.doc.def.id.as_str(),
            if self.doc.dirty { "*" } else { "" }
        )
    }
}

fn display(p: &std::path::Path) -> String {
    p.display().to_string().replace('\\', "/")
}
