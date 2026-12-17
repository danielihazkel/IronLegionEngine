//! Device, frame targets and the per-frame pass: terrain, sprites, lines,
//! then egui (T1-050, T1-051, T1-053). The pass ends in a window's surface
//! or, since T4-030, in a texture that can be read back (TDD §10.1).

use std::path::Path;

use glam::Vec2;
use thiserror::Error;

use crate::atlas::{Atlas, AtlasError, AtlasId, MaskImage, Rgba8Image, atlas_path, mask_path};
use crate::camera::Camera;
use crate::egui_pass::{EguiPaint, EguiPass};
use crate::lines::{LinePipeline, LineScene};
use crate::offscreen::{AdapterDesc, AdapterRequest, OFFSCREEN_FORMAT, pick_adapter};
use crate::polygons::PolygonScene;
use crate::sprite::{SpritePipeline, SpriteScene};
use crate::terrain::{TerrainGlobals, TerrainGpu, TerrainMesh, TerrainPipeline};
use crate::thread::FrameJob;
use il_data::SpriteSet;

/// Depth attachment format shared by every pipeline.
pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// MSAA sample count; alpha-to-coverage needs multisampling.
pub(crate) const SAMPLES: u32 = 4;

/// Errors while bringing up the GPU or presenting.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("creating the window surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("no compatible GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("requesting the GPU device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the surface reports no supported texture format")]
    NoSurfaceFormat,
    #[error("the window surface was lost; the window must be recreated")]
    SurfaceLost,
    #[error("the surface configuration failed validation")]
    SurfaceConfig,
    #[error(transparent)]
    Atlas(#[from] AtlasError),
    #[error("the render thread could not be spawned")]
    ThreadStopped,
    /// The adapter asked for does not exist on this machine (exit code 3).
    #[error("this machine has no {0} adapter")]
    NoAdapter(&'static str),
    #[error("reading the frame back from the GPU: {0}")]
    ReadBack(String),
    #[error("only an offscreen renderer can be read back")]
    NotOffscreen,
}

/// Linear-space clear colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearColour {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl ClearColour {
    /// The ground tone outside the map (the terrain mesh covers the map).
    pub const FIELD: ClearColour = ClearColour {
        r: 0.16,
        g: 0.20,
        b: 0.11,
    };
}

/// MSAA colour and depth attachments, recreated on resize.
struct Targets {
    width: u32,
    height: u32,
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Targets {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, width: u32, height: u32) -> Self {
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let make = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        Self {
            width,
            height,
            msaa: make("msaa colour", format),
            depth: make("depth", DEPTH_FORMAT),
        }
    }
}

/// What one frame draws, in pass order: terrain (if loaded and a camera is
/// given), the fills, sprites, lines, the fills over them; egui is painted
/// afterwards.
pub struct FrameScene<'a> {
    pub clear: ClearColour,
    /// Camera for the terrain pass; `None` skips the terrain (sprite bench).
    pub camera: Option<Camera>,
    pub sprites: &'a SpriteScene,
    pub lines: &'a LineScene,
    /// Filled triangles under the sprites and the lines (T5-050: the
    /// campaign map's provinces); `None` draws none.
    pub fills: Option<&'a PolygonScene>,
    /// Filled triangles over the lines (the campaign map's markers).
    pub overlay: Option<&'a PolygonScene>,
    /// The weather's tint over the terrain and the sprites (T5-030);
    /// `FieldTint::NONE` outside a battle and in clear weather.
    pub tint: crate::colours::FieldTint,
}

/// Where a frame ends up.
enum Target {
    /// A window: the frame is acquired from the surface and presented.
    Surface {
        surface: wgpu::Surface<'static>,
        config: wgpu::SurfaceConfiguration,
    },
    /// A texture of `OFFSCREEN_FORMAT` the MSAA pass resolves into; nothing
    /// is presented and `read_back` copies it out.
    Offscreen {
        texture: wgpu::Texture,
        view: wgpu::TextureView,
        width: u32,
        height: u32,
    },
}

fn offscreen_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen colour"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

/// Owns the wgpu device, queue, frame target, pipelines and atlases.
pub struct Renderer {
    target: Target,
    /// The colour format every pipeline was built for.
    format: wgpu::TextureFormat,
    adapter: AdapterDesc,
    device: wgpu::Device,
    queue: wgpu::Queue,
    targets: Targets,
    terrain_pipe: TerrainPipeline,
    terrain: Option<TerrainGpu>,
    sprites: SpritePipeline,
    lines: LinePipeline,
    fills: LinePipeline,
    overlay: LinePipeline,
    egui: EguiPass,
    atlases: Vec<Atlas>,
}

impl Renderer {
    /// Creates the instance, adapter, device and a configured surface for
    /// `target` (an `Arc<winit::window::Window>` in the app). `width` and
    /// `height` are the current inner size in physical pixels.
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::new_async(target.into(), width, height))
    }

    async fn new_async(
        target: wgpu::SurfaceTarget<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        // No display handle: only Wayland/X11 need one and Windows is the
        // sole MVP platform (REQ-PLAT-001). Pass winit's OwnedDisplayHandle
        // here when Linux support arrives.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(target)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("il_render device"),
                ..Default::default()
            })
            .await?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .or_else(|| caps.formats.first().copied())
            .ok_or(RenderError::NoSurfaceFormat)?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let desc = AdapterDesc::of(&adapter);
        Ok(Self::assemble(
            Target::Surface { surface, config },
            format,
            desc,
            device,
            queue,
        ))
    }

    /// A renderer with no window (T4-030): frames are drawn into a texture
    /// of `width` by `height` pixels and copied out with
    /// [`read_back`](Self::read_back). `RenderError::NoAdapter` when the
    /// adapter asked for does not exist.
    pub fn offscreen(
        width: u32,
        height: u32,
        request: AdapterRequest,
    ) -> Result<Self, RenderError> {
        pollster::block_on(Self::offscreen_async(width, height, request))
    }

    async fn offscreen_async(
        width: u32,
        height: u32,
        request: AdapterRequest,
    ) -> Result<Self, RenderError> {
        // No display handle and no surface: nothing here needs a desktop.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pick_adapter(&instance, request).await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("il_render offscreen device"),
                ..Default::default()
            })
            .await?;
        let (width, height) = (width.max(1), height.max(1));
        let (texture, view) = offscreen_texture(&device, width, height);
        let desc = AdapterDesc::of(&adapter);
        Ok(Self::assemble(
            Target::Offscreen {
                texture,
                view,
                width,
                height,
            },
            OFFSCREEN_FORMAT,
            desc,
            device,
            queue,
        ))
    }

    /// The part both targets share: the MSAA and depth attachments and the
    /// pipelines, all built for `format`.
    fn assemble(
        target: Target,
        format: wgpu::TextureFormat,
        adapter: AdapterDesc,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Self {
        let (width, height) = match &target {
            Target::Surface { config, .. } => (config.width, config.height),
            Target::Offscreen { width, height, .. } => (*width, *height),
        };
        let targets = Targets::new(&device, format, width, height);
        let terrain_pipe = TerrainPipeline::new(&device, format, SAMPLES);
        let sprites = SpritePipeline::new(&device, format, SAMPLES);
        let lines = LinePipeline::new(&device, format, SAMPLES);
        let fills = LinePipeline::fills(&device, format, SAMPLES);
        let overlay = LinePipeline::fills(&device, format, SAMPLES);
        let egui = EguiPass::new(&device, format);
        Self {
            target,
            format,
            adapter,
            device,
            queue,
            targets,
            terrain_pipe,
            terrain: None,
            sprites,
            lines,
            fills,
            overlay,
            egui,
            atlases: Vec::new(),
        }
    }

    /// Reconfigures the surface after the window changed size, or replaces
    /// the offscreen texture. Zero sizes (minimised window) are clamped to
    /// one pixel so the target stays valid.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        match &mut self.target {
            Target::Surface { surface, config } => {
                config.width = w;
                config.height = h;
                surface.configure(&self.device, config);
            }
            Target::Offscreen {
                texture,
                view,
                width,
                height,
            } => {
                if (*width, *height) != (w, h) {
                    (*texture, *view) = offscreen_texture(&self.device, w, h);
                    (*width, *height) = (w, h);
                }
            }
        }
    }

    /// Vsync on (`AutoVsync`) or off (`AutoNoVsync`, used by the sprite bench).
    /// Nothing is presented offscreen, so there it does nothing.
    pub fn set_vsync(&mut self, on: bool) {
        if let Target::Surface { surface, config } = &mut self.target {
            config.present_mode = if on {
                wgpu::PresentMode::AutoVsync
            } else {
                wgpu::PresentMode::AutoNoVsync
            };
            surface.configure(&self.device, config);
        }
    }

    /// Current target size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        match &self.target {
            Target::Surface { config, .. } => (config.width, config.height),
            Target::Offscreen { width, height, .. } => (*width, *height),
        }
    }

    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The adapter this renderer runs on.
    pub fn adapter(&self) -> &AdapterDesc {
        &self.adapter
    }

    pub fn is_offscreen(&self) -> bool {
        matches!(self.target, Target::Offscreen { .. })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Loads a sprite set's PNG from `assets_root`, and its team mask when
    /// it names one, and uploads them. Returns the id batches refer to.
    pub fn load_atlas(
        &mut self,
        set: &SpriteSet,
        assets_root: &Path,
    ) -> Result<AtlasId, RenderError> {
        let path = atlas_path(set, assets_root);
        let image = Rgba8Image::load_png(&path)?;
        let mask = match mask_path(set, assets_root) {
            Some(path) => Some(MaskImage::load_png(&path)?),
            None => None,
        };
        self.upload_atlas_masked(set, &image, mask.as_ref())
    }

    /// Uploads an already decoded sheet (T3-030: the decode happens on the
    /// main thread, the upload where the device lives).
    pub fn upload_atlas(
        &mut self,
        set: &SpriteSet,
        image: &Rgba8Image,
    ) -> Result<AtlasId, RenderError> {
        self.upload_atlas_masked(set, image, None)
    }

    /// Uploads a sheet with its team mask (T4-044); without one the whole
    /// sheet takes the side's colour.
    pub fn upload_atlas_masked(
        &mut self,
        set: &SpriteSet,
        image: &Rgba8Image,
        mask: Option<&MaskImage>,
    ) -> Result<AtlasId, RenderError> {
        let atlas = Atlas::upload(
            &self.device,
            &self.queue,
            &self.sprites.atlas_layout,
            set,
            image,
            mask,
            Path::new(&set.atlas),
        )?;
        self.atlases.push(atlas);
        Ok(AtlasId(self.atlases.len() as u32 - 1))
    }

    pub fn atlas(&self, id: AtlasId) -> Option<&Atlas> {
        self.atlases.get(id.0 as usize)
    }

    /// Uploads the terrain of the current battle, replacing any previous one.
    pub fn set_terrain(&mut self, mesh: &TerrainMesh) {
        self.terrain = Some(self.terrain_pipe.upload(&self.device, &self.queue, mesh));
    }

    pub fn clear_terrain(&mut self) {
        self.terrain = None;
    }

    pub fn has_terrain(&self) -> bool {
        self.terrain.is_some()
    }

    /// Applies what a job carries (resize, vsync, terrain, sheets) and draws
    /// its frame (T3-030): the one path both the render thread and the
    /// single-thread mode take.
    pub fn render_job(&mut self, job: &mut FrameJob) -> Result<bool, RenderError> {
        if let Some((w, h)) = job.resize.take() {
            self.resize(w, h);
        }
        if let Some(on) = job.vsync.take() {
            self.set_vsync(on);
        }
        if job.clear_terrain {
            self.clear_terrain();
            job.clear_terrain = false;
        }
        if let Some(mesh) = job.terrain.take() {
            self.set_terrain(&mesh);
        }
        for upload in job.atlases.drain(..) {
            self.upload_atlas_masked(&upload.set, &upload.image, upload.mask.as_ref())?;
        }
        let scene = FrameScene {
            clear: job.clear,
            camera: job.camera,
            sprites: &job.sprites,
            lines: &job.lines,
            fills: Some(&job.fills),
            overlay: Some(&job.overlay),
            tint: job.tint,
        };
        let mut paint = job.ui.as_mut().map(EguiPaint::from);
        self.render(&scene, paint.as_mut())
    }

    /// Clears to `frame.clear`, draws the terrain, the sprite scene and the
    /// lines, paints `ui` over them and, in a window, presents. `Ok(true)`
    /// when the frame was drawn. In a window an outdated or suboptimal
    /// surface is reconfigured and the frame skipped (`Ok(false)`), a timeout
    /// or an occluded window skips the frame, and a lost surface is an error;
    /// an offscreen frame is always drawn.
    pub fn render(
        &mut self,
        frame_scene: &FrameScene<'_>,
        mut ui: Option<&mut EguiPaint<'_>>,
    ) -> Result<bool, RenderError> {
        let frame = match &self.target {
            Target::Offscreen { view, .. } => {
                let view = view.clone();
                self.draw(frame_scene, ui, &view);
                return Ok(true);
            }
            Target::Surface { surface, config } => match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
                wgpu::CurrentSurfaceTexture::Suboptimal(_)
                | wgpu::CurrentSurfaceTexture::Outdated => {
                    surface.configure(&self.device, config);
                    None
                }
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    None
                }
                wgpu::CurrentSurfaceTexture::Lost => return Err(RenderError::SurfaceLost),
                wgpu::CurrentSurfaceTexture::Validation => return Err(RenderError::SurfaceConfig),
            },
        };
        let Some(frame) = frame else {
            // Skipped frame: egui's texture updates must still be applied.
            if let Some(paint) = ui.as_deref_mut() {
                self.egui
                    .apply_textures(&self.device, &self.queue, paint.textures_delta);
            }
            return Ok(false);
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.draw(frame_scene, ui, &view);
        self.queue.present(frame);
        Ok(true)
    }

    /// Every draw call of a frame, resolved into `view` and submitted: the
    /// part the window and the offscreen target share.
    fn draw(
        &mut self,
        frame_scene: &FrameScene<'_>,
        ui: Option<&mut EguiPaint<'_>>,
        view: &wgpu::TextureView,
    ) {
        let colour = frame_scene.clear;
        let scene = frame_scene.sprites;
        let (width, height) = self.size();
        if self.targets.width != width || self.targets.height != height {
            self.targets = Targets::new(&self.device, self.format, width, height);
        }
        let screen = [width as f32, height as f32];
        let weather = frame_scene.tint.uniform();
        let instances = self
            .sprites
            .upload(&self.device, &self.queue, screen, weather, scene);
        let line_vertices = self
            .lines
            .upload(&self.device, &self.queue, screen, frame_scene.lines);
        let no_fills = PolygonScene::default();
        let fills = frame_scene.fills.unwrap_or(&no_fills);
        let overlay = frame_scene.overlay.unwrap_or(&no_fills);
        let fill_vertices =
            self.fills
                .upload_vertices(&self.device, &self.queue, screen, &fills.vertices);
        let overlay_vertices =
            self.overlay
                .upload_vertices(&self.device, &self.queue, screen, &overlay.vertices);
        let terrain = match (&self.terrain, frame_scene.camera) {
            (Some(t), Some(camera)) => {
                let mut globals =
                    TerrainGlobals::new(&camera, Vec2::from(screen), t.zone_cell, t.zone_dims);
                globals.weather = weather;
                self.queue
                    .write_buffer(&t.globals, 0, bytemuck::bytes_of(&globals));
                Some(t)
            }
            _ => None,
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("il_render frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terrain, fills, sprites, lines, overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.msaa,
                    depth_slice: None,
                    resolve_target: Some(view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: colour.r,
                            g: colour.g,
                            b: colour.b,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(t) = terrain {
                pass.set_pipeline(&self.terrain_pipe.pipeline);
                pass.set_bind_group(0, &t.bind_group, &[]);
                pass.set_vertex_buffer(0, t.vertices.slice(..));
                pass.set_index_buffer(t.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..t.index_count, 0, 0..1);
            }
            if !fills.vertices.is_empty() {
                pass.set_pipeline(&self.fills.pipeline);
                pass.set_bind_group(0, &self.fills.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, fill_vertices.slice(..));
                pass.draw(0..fills.vertices.len() as u32, 0..1);
            }
            pass.set_pipeline(&self.sprites.pipeline);
            pass.set_bind_group(0, &self.sprites.globals_bind_group, &[]);
            pass.set_vertex_buffer(0, instances.slice(..));
            for batch in &scene.batches {
                let Some(atlas) = self.atlases.get(batch.atlas.0 as usize) else {
                    continue;
                };
                pass.set_bind_group(1, &atlas.bind_group, &[]);
                pass.draw(0..6, batch.range.clone());
            }
            if !frame_scene.lines.vertices.is_empty() {
                pass.set_pipeline(&self.lines.pipeline);
                pass.set_bind_group(0, &self.lines.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, line_vertices.slice(..));
                pass.draw(0..frame_scene.lines.vertices.len() as u32, 0..1);
            }
            if !overlay.vertices.is_empty() {
                pass.set_pipeline(&self.overlay.pipeline);
                pass.set_bind_group(0, &self.overlay.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, overlay_vertices.slice(..));
                pass.draw(0..overlay.vertices.len() as u32, 0..1);
            }
        }
        let uploads = match ui {
            Some(paint) => self.egui.paint(
                &self.device,
                &self.queue,
                &mut encoder,
                view,
                [width, height],
                paint,
            ),
            None => Vec::new(),
        };
        self.queue
            .submit(uploads.into_iter().chain(std::iter::once(encoder.finish())));
    }

    /// Waits until the GPU has finished everything submitted so far. An
    /// offscreen frame is not presented, so without this its cost would not
    /// be in a measured frame time (T4-032).
    pub fn finish(&self) -> Result<(), RenderError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map(|_| ())
            .map_err(|e| RenderError::ReadBack(e.to_string()))
    }

    /// The last frame drawn into the offscreen texture, as RGBA rows from
    /// the top, alpha forced to opaque (the image is what a screen would
    /// show). `RenderError::NotOffscreen` for a window's renderer.
    pub fn read_back(&self) -> Result<Rgba8Image, RenderError> {
        let Target::Offscreen {
            texture,
            width,
            height,
            ..
        } = &self.target
        else {
            return Err(RenderError::NotOffscreen);
        };
        let (width, height) = (*width, *height);
        // A copy's rows start on multiples of 256 bytes; the padding is
        // dropped again below.
        let row = width * 4;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("read-back"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("il_render read-back"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));
        let (sent, mapped) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sent.send(result);
            });
        self.finish()?;
        mapped
            .recv()
            .map_err(|e| RenderError::ReadBack(e.to_string()))?
            .map_err(|e| RenderError::ReadBack(e.to_string()))?;
        let mut pixels = Vec::with_capacity((row * height) as usize);
        {
            let data = buffer
                .slice(..)
                .get_mapped_range()
                .map_err(|e| RenderError::ReadBack(e.to_string()))?;
            for line in data.chunks_exact(padded as usize) {
                pixels.extend_from_slice(&line[..row as usize]);
            }
        }
        buffer.unmap();
        for p in pixels.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
        Ok(Rgba8Image {
            width,
            height,
            pixels,
        })
    }
}
