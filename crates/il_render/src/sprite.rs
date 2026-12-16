//! Instanced sprite pipeline: 32-byte instances, a ring of three instance
//! buffers, one draw per atlas (T1-051, TDD §10.1). T3-031: a block quad
//! (flag bit 2) reuses the frame and reserved words for its two screen axes.

use std::ops::Range;

use glam::Vec2;

use crate::atlas::AtlasId;

/// One sprite. 32 bytes, `Pod`, written straight into the instance buffer.
///
/// `frame_facing` packs the atlas column in bits 0..16 and the facing row in
/// bits 16..24. `depth` is the depth-buffer value in `[0, 1]` (smaller wins).
/// `flags` bit 0 = selected, bit 1 = hovered, bit 2 = a block quad (T3-031):
/// then `pos` is the quad's centre, `frame_facing` its x axis and
/// `_reserved` its y axis, each two `i16` quarter-pixels (`pack_axis`), the
/// sheet's frame 0 stretched over the parallelogram they span. Bit 3 = a
/// corpse (T4-044), drawn at half brightness. `tint` is the side's colour
/// as sRGB bytes; the shader multiplies it into the share of a pixel the
/// sheet's team mask marks, into all of it for a sheet without a mask.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpriteInstance {
    pub pos: [f32; 2],
    pub depth: f32,
    pub frame_facing: u32,
    pub tint: [u8; 4],
    pub scale: f32,
    pub flags: u32,
    pub _reserved: u32,
}

impl SpriteInstance {
    pub const SIZE: u64 = 32;
    pub const FLAG_SELECTED: u32 = 1;
    pub const FLAG_HOVERED: u32 = 2;
    /// A block quad (T3-031).
    pub const FLAG_BLOCK: u32 = 4;
    /// A corpse (T4-044): dimmed by the shader, whatever the mask.
    pub const FLAG_CORPSE: u32 = 8;
    /// The largest axis component `pack_axis` keeps, pixels.
    pub const AXIS_MAX_PX: f32 = 32767.0 / 4.0;

    pub fn pack_frame_facing(frame: u32, facing: u8) -> u32 {
        (frame & 0xffff) | (u32::from(facing) << 16)
    }

    /// A screen-space axis as two `i16` quarter-pixels (`x` low, `y` high),
    /// what the shader's `unpack2x16snorm` reads back; components clamp to
    /// `±AXIS_MAX_PX`.
    pub fn pack_axis(v: Vec2) -> u32 {
        let q = |x: f32| ((x * 4.0).round().clamp(-32767.0, 32767.0) as i16) as u16 as u32;
        q(v.x) | (q(v.y) << 16)
    }

    /// The inverse of `pack_axis` (tests and tools).
    pub fn unpack_axis(bits: u32) -> Vec2 {
        let c = |h: u32| f32::from((h & 0xffff) as u16 as i16) / 4.0;
        Vec2::new(c(bits), c(bits >> 16))
    }

    /// A block quad centred on `pos` spanning `ax` by `ay` pixels (T3-031).
    pub fn block(pos: Vec2, depth: f32, ax: Vec2, ay: Vec2, tint: [u8; 4], selected: bool) -> Self {
        Self {
            pos: pos.to_array(),
            depth,
            frame_facing: Self::pack_axis(ax),
            tint,
            scale: 0.0,
            flags: Self::FLAG_BLOCK | u32::from(selected),
            _reserved: Self::pack_axis(ay),
        }
    }
}

/// A run of consecutive instances drawn with one atlas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteBatch {
    pub atlas: AtlasId,
    pub range: Range<u32>,
}

/// Everything the sprite pass draws in one frame.
#[derive(Clone, Debug, Default)]
pub struct SpriteScene {
    pub instances: Vec<SpriteInstance>,
    pub batches: Vec<SpriteBatch>,
}

impl SpriteScene {
    pub fn clear(&mut self) {
        self.instances.clear();
        self.batches.clear();
    }

    /// Appends `instances` as one batch for `atlas`.
    pub fn push_batch(
        &mut self,
        atlas: AtlasId,
        instances: impl IntoIterator<Item = SpriteInstance>,
    ) {
        let start = self.instances.len() as u32;
        self.instances.extend(instances);
        let end = self.instances.len() as u32;
        if end > start {
            self.batches.push(SpriteBatch {
                atlas,
                range: start..end,
            });
        }
    }
}

/// Screen size and the weather's tint (32 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Globals {
    pub screen: [f32; 2],
    pub _pad: [f32; 2],
    /// `FieldTint::uniform` (T5-030): linear rgb and the strength.
    pub weather: [f32; 4],
}

const RING: usize = 3;
const INITIAL_CAPACITY: u64 = 4096;

pub(crate) struct SpritePipeline {
    pub pipeline: wgpu::RenderPipeline,
    pub atlas_layout: wgpu::BindGroupLayout,
    pub globals_buffer: wgpu::Buffer,
    pub globals_bind_group: wgpu::BindGroup,
    ring: [wgpu::Buffer; RING],
    capacity: u64,
    frame: usize,
}

impl SpritePipeline {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, samples: u32) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sprite.wgsl").into()),
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                // The fragment stage reads the weather's tint (T5-030).
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let atlas_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // The team mask (T4-044), read through the sheet's sampler.
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite"),
            bind_group_layouts: &[Some(&globals_layout), Some(&atlas_layout)],
            immediate_size: 0,
        });
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: SpriteInstance::SIZE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Uint32,
                    offset: 12,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Unorm8x4,
                    offset: 16,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 20,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Uint32,
                    offset: 24,
                    shader_location: 5,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Uint32,
                    offset: 28,
                    shader_location: 6,
                },
            ],
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(instance_layout)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::renderer::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                mask: !0,
                alpha_to_coverage_enabled: true,
            },
            multiview_mask: None,
            cache: None,
        });
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });
        let ring = std::array::from_fn(|i| Self::instance_buffer(device, INITIAL_CAPACITY, i));
        Self {
            pipeline,
            atlas_layout,
            globals_buffer,
            globals_bind_group,
            ring,
            capacity: INITIAL_CAPACITY,
            frame: 0,
        }
    }

    fn instance_buffer(device: &wgpu::Device, capacity: u64, i: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("sprite instances {i}")),
            size: capacity * SpriteInstance::SIZE,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Uploads the scene's instances into the next ring buffer and returns it
    /// (a `wgpu::Buffer` is a cheap handle clone).
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: [f32; 2],
        weather: [f32; 4],
        scene: &SpriteScene,
    ) -> wgpu::Buffer {
        let needed = scene.instances.len() as u64;
        if needed > self.capacity {
            let mut cap = self.capacity;
            while cap < needed {
                cap = cap * 3 / 2;
            }
            self.ring = std::array::from_fn(|i| Self::instance_buffer(device, cap, i));
            self.capacity = cap;
        }
        queue.write_buffer(
            &self.globals_buffer,
            0,
            bytemuck::bytes_of(&Globals {
                screen,
                _pad: [0.0; 2],
                weather,
            }),
        );
        self.frame = (self.frame + 1) % RING;
        let buffer = self.ring[self.frame].clone();
        if !scene.instances.is_empty() {
            queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&scene.instances));
        }
        buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn instance_is_32_bytes_and_packs_frame_and_facing() {
        assert_eq!(std::mem::size_of::<SpriteInstance>(), 32);
        assert_eq!(SpriteInstance::SIZE, 32);
        let packed = SpriteInstance::pack_frame_facing(3, 7);
        assert_eq!(packed & 0xffff, 3);
        assert_eq!((packed >> 16) & 0xff, 7);
    }

    #[test]
    fn axes_pack_to_quarter_pixels_and_clamp() {
        for v in [
            Vec2::new(0.0, 0.0),
            Vec2::new(40.0, -16.0),
            Vec2::new(1234.25, -0.75),
            Vec2::new(-8000.0, 8000.0),
        ] {
            assert_eq!(SpriteInstance::unpack_axis(SpriteInstance::pack_axis(v)), v);
        }
        let rounded = SpriteInstance::unpack_axis(SpriteInstance::pack_axis(Vec2::new(0.1, 0.4)));
        assert_eq!(rounded, Vec2::new(0.0, 0.5));
        let clamped = SpriteInstance::unpack_axis(SpriteInstance::pack_axis(Vec2::new(1e6, -1e6)));
        assert!((clamped.x - SpriteInstance::AXIS_MAX_PX).abs() < 0.01);
        assert!((clamped.y + SpriteInstance::AXIS_MAX_PX).abs() < 0.01);
        let b = SpriteInstance::block(
            Vec2::new(1.0, 2.0),
            0.5,
            Vec2::new(40.0, 0.0),
            Vec2::new(0.0, 16.0),
            [1, 2, 3, 255],
            true,
        );
        assert_eq!(
            b.flags,
            SpriteInstance::FLAG_BLOCK | SpriteInstance::FLAG_SELECTED
        );
        assert_eq!(
            SpriteInstance::unpack_axis(b.frame_facing),
            Vec2::new(40.0, 0.0)
        );
        assert_eq!(
            SpriteInstance::unpack_axis(b._reserved),
            Vec2::new(0.0, 16.0)
        );
    }

    #[test]
    fn push_batch_records_ranges_and_skips_empty_batches() {
        let mut scene = SpriteScene::default();
        let inst = SpriteInstance::zeroed();
        scene.push_batch(AtlasId(0), [inst, inst]);
        scene.push_batch(AtlasId(1), []);
        scene.push_batch(AtlasId(2), [inst]);
        assert_eq!(scene.instances.len(), 3);
        assert_eq!(scene.batches.len(), 2);
        assert_eq!(scene.batches[1].range, 2..3);
        scene.clear();
        assert!(scene.instances.is_empty() && scene.batches.is_empty());
    }
}
