//! What the offscreen target adds beside the window surface (T4-030, TDD
//! §10.1, Agent Interface Spec §7): which adapter draws, and what a
//! read-back image tells without anyone looking at it.

use crate::atlas::Rgba8Image;
use crate::renderer::{ClearColour, RenderError};

/// The colour format of the offscreen texture. Fixed, so a capture does not
/// depend on what a window surface happens to prefer.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Which adapter an offscreen renderer asks for (`--adapter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdapterChoice {
    /// A hardware adapter when the machine has one, else the software one.
    #[default]
    Auto,
    /// A hardware adapter or nothing.
    Gpu,
    /// The software adapter or nothing: WARP under DX12, lavapipe under Vulkan.
    Software,
}

/// Adapters treated as absent. A test hook: it is how a machine without a
/// graphics adapter is reproduced on one that has them. `il_render` reads no
/// environment; the application fills this in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HideAdapters {
    #[default]
    None,
    /// As if the machine had no hardware adapter.
    Gpu,
    /// As if the machine had no adapter at all.
    All,
}

/// What [`Renderer::offscreen`](crate::Renderer::offscreen) is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdapterRequest {
    pub choice: AdapterChoice,
    pub hide: HideAdapters,
}

impl AdapterRequest {
    pub fn new(choice: AdapterChoice) -> Self {
        Self {
            choice,
            hide: HideAdapters::None,
        }
    }
}

/// Hardware or software: frame rates mean nothing on the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    Gpu,
    Software,
}

impl AdapterKind {
    /// The word the sidecar and the performance report carry.
    pub fn label(self) -> &'static str {
        match self {
            Self::Gpu => "gpu",
            Self::Software => "software",
        }
    }
}

/// The adapter a renderer runs on, as outputs name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterDesc {
    /// The name the graphics library reports.
    pub name: String,
    /// `dx12`, `vulkan`, `metal`, `gl`.
    pub backend: &'static str,
    pub kind: AdapterKind,
}

impl AdapterDesc {
    pub(crate) fn of(adapter: &wgpu::Adapter) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            backend: info.backend.to_str(),
            kind: if info.device_type == wgpu::DeviceType::Cpu {
                AdapterKind::Software
            } else {
                AdapterKind::Gpu
            },
        }
    }
}

async fn hardware(instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
    // The request the window makes, without the surface: an offscreen frame
    // is drawn by the adapter a window on this machine would get.
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            ..Default::default()
        })
        .await
        .ok()?;
    // On a machine with no GPU the request above answers with the CPU
    // adapter; that one is `software`, never `gpu`.
    (adapter.get_info().device_type != wgpu::DeviceType::Cpu).then_some(adapter)
}

async fn software(instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
    instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: None,
            force_fallback_adapter: true,
            ..Default::default()
        })
        .await
        .ok()
}

/// The adapter for `request`, or `RenderError::NoAdapter` naming what was
/// asked for.
pub(crate) async fn pick_adapter(
    instance: &wgpu::Instance,
    request: AdapterRequest,
) -> Result<wgpu::Adapter, RenderError> {
    let gpu_hidden = request.hide != HideAdapters::None;
    let software_hidden = request.hide == HideAdapters::All;
    let mut found = None;
    if request.choice != AdapterChoice::Software && !gpu_hidden {
        found = hardware(instance).await;
    }
    if found.is_none() && request.choice != AdapterChoice::Gpu && !software_hidden {
        found = software(instance).await;
    }
    found.ok_or(RenderError::NoAdapter(match request.choice {
        AdapterChoice::Auto => "graphics",
        AdapterChoice::Gpu => "hardware graphics",
        AdapterChoice::Software => "software graphics",
    }))
}

/// One linear channel in `[0, 1]` as the 8-bit value an sRGB target stores.
pub fn srgb_encode(linear: f64) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

impl ClearColour {
    /// The clear colour as an offscreen image holds it.
    pub fn srgb8(self) -> [u8; 3] {
        [
            srgb_encode(self.r),
            srgb_encode(self.g),
            srgb_encode(self.b),
        ]
    }
}

/// Adapters round a channel differently by one; two is never a drawn pixel.
const CLEAR_TOLERANCE: u8 = 2;

/// The fraction of `image`'s pixels that are not the clear colour: 0 for a
/// frame nothing was drawn into.
pub fn coverage(image: &Rgba8Image, clear: ClearColour) -> f32 {
    let clear = clear.srgb8();
    let pixels = image.pixels.as_chunks::<4>().0;
    if pixels.is_empty() {
        return 0.0;
    }
    let drawn = pixels
        .iter()
        .filter(|p| (0..3).any(|c| p[c].abs_diff(clear[c]) > CLEAR_TOLERANCE))
        .count();
    drawn as f32 / pixels.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_encoding_matches_the_standard_curve() {
        assert_eq!(srgb_encode(0.0), 0);
        assert_eq!(srgb_encode(1.0), 255);
        assert_eq!(srgb_encode(2.0), 255);
        assert_eq!(srgb_encode(-1.0), 0);
        // 0.5 linear is 0.7354 encoded; 0.002 sits on the linear toe.
        assert_eq!(srgb_encode(0.5), 188);
        assert_eq!(srgb_encode(0.002), 7);
        assert_eq!(ClearColour::FIELD.srgb8(), [111, 124, 93]);
    }

    #[test]
    fn coverage_counts_pixels_that_are_not_the_clear_colour() {
        let [r, g, b] = ClearColour::FIELD.srgb8();
        let mut image = Rgba8Image {
            width: 4,
            height: 2,
            pixels: [r, g, b, 255].repeat(8),
        };
        assert_eq!(coverage(&image, ClearColour::FIELD), 0.0);
        // Rounding noise of one or two is still the clear colour.
        image.pixels[0] = r + 2;
        image.pixels[5] = g - 1;
        assert_eq!(coverage(&image, ClearColour::FIELD), 0.0);
        image.pixels[8] = r + 3;
        image.pixels[14] = b - 40;
        assert_eq!(coverage(&image, ClearColour::FIELD), 0.25);
        let empty = Rgba8Image {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        assert_eq!(coverage(&empty, ClearColour::FIELD), 0.0);
    }

    #[test]
    fn a_default_request_is_auto_with_nothing_hidden() {
        assert_eq!(
            AdapterRequest::default(),
            AdapterRequest::new(AdapterChoice::Auto)
        );
        assert_eq!(AdapterKind::Software.label(), "software");
        assert_eq!(AdapterKind::Gpu.label(), "gpu");
    }
}
