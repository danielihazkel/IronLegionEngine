//! Iron Legion map editing without a renderer (`il_mapedit`, T4-043, TDD
//! §16, SAD §5.2, REQ-AGT-032, REQ-TOOL-004).
//!
//! Everything that changes a map and nothing that draws it: a
//! [`MapDocument`] over an `il_data::MapDef` and its heightmap, an undo
//! [`History`], the [`MapSession`] whose methods are the editor's tools
//! (brush strokes, rivers, roads, polygons, deployment zones, edges, the
//! metadata), the document's diagnostics, the nav preview, and the save
//! that writes `content/maps/<id>.json5` and `assets/maps/<id>.hgt` into a
//! mod folder (`il_data::write_map`). The GUI editor (`il_editor`) puts a
//! camera, panels and gestures on a session; a map script
//! ([`script`], Agent Interface Spec §8.4) calls the same session from
//! `il_cli map`, where there is no window and no GPU.
//!
//! The arithmetic is `f32`, as the editor's always was. It uses addition,
//! subtraction, multiplication, division, the square root and exact
//! rounding only, which IEEE 754 fixes, so one script makes one map on
//! every machine.

pub mod brush;
pub mod campaign_script;
pub mod diagnostics;
pub mod document;
pub mod preview;
pub mod raster;
pub mod script;
pub mod session;
pub mod terrain_ops;
pub mod tools;
pub mod vector;

pub use document::{BlankMap, EditorError, History, MapDocument, Saved};
pub use session::{BrushSettings, MapSession, MapView, MetaDraft, Tool, VectorSettings};
