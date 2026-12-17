//! Iron Legion renderer (`il_render`, TDD §10, REQ-TECH-003).
//!
//! Phase 1 scope: window surface and device (T1-050), instanced sprites
//! (T1-051), isometric camera and interpolation (T1-052), terrain (T1-053),
//! debug overlays (T1-054), and the egui paint pass (T1-060). Phase 3: the
//! render thread (T3-030) and the level-of-detail tiers (T3-031). Phase 4:
//! the offscreen target and its read-back (T4-030). Phase 5: the campaign
//! map (T5-050: `polygons`, `campaign`). The renderer only ever reads
//! simulation state through `BattleFrame`, an owned copy (SAD §5.2,
//! T3-032), and a campaign through its `CampaignView`.

pub mod atlas;
pub mod camera;
pub mod campaign;
pub mod colours;
pub mod debug;
mod egui_pass;
pub mod lines;
pub mod offscreen;
pub mod polygons;
mod renderer;
pub mod scene;
pub mod snapshot;
pub mod sprite;
pub mod terrain;
pub mod thread;

pub use atlas::{
    Atlas, AtlasError, AtlasId, MaskImage, Rgba8Image, anim_column, atlas_path, mask_path,
};
pub use camera::Camera;
pub use campaign::{
    ARMY_HALF, ArmyDraw, CampaignMesh, CampaignSnapshot, CampaignSnapshotInput, EdgeShape,
    ProvinceDraw, ProvinceShape, REBEL_TINT, army_marker, build_campaign_snapshot, campaign_scene,
    faction_tint, march_scene, province_tint, settlement_half, terrain_shade,
};
pub use colours::{FieldTint, SIDES_APART, SideColours, side_tint};
pub use debug::{DebugFlags, NARROW_CORRIDOR_M, build_debug_lines, nav_grid_lines};
pub use egui_pass::EguiPaint;
pub use lines::{LineScene, LineVertex};
pub use offscreen::{
    AdapterChoice, AdapterDesc, AdapterKind, AdapterRequest, HideAdapters, OFFSCREEN_FORMAT,
    coverage, srgb_encode,
};
pub use polygons::{PolygonScene, polygon_contains, triangulate};
pub use renderer::{ClearColour, FrameScene, RenderError, Renderer};
pub use scene::{SetAtlas, block_axes, block_tint, scene_from_snapshot, soldier_column};
pub use snapshot::{
    BLOCK_SET_NAME, BlockInst, CULL_PAD_METRES, Corpse, DETAIL_Z1, DETAIL_Z2, DetailTier,
    EntityCounts, RegimentBlock, RenderSnapshot, SnapshotInput, SoldierInst, block_set_index,
    build_snapshot, detail_tier,
};
pub use sprite::{SpriteBatch, SpriteInstance, SpriteScene};
pub use terrain::{TerrainMesh, TerrainVertex, deployment_outlines, ghost_markers, ground_height};
pub use thread::{
    AtlasUpload, DirectHost, FrameJob, FrameSample, RenderHost, RenderStats, RenderThread, UiFrame,
};
