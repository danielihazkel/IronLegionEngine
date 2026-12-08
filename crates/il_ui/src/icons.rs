//! Card icons (T4-044, TDD §11): a sprite set's `icon`, tinted with the
//! side's colour on the CPU and kept as an egui texture.
//!
//! The app decodes the PNG and its mask (this crate has no image reader
//! and never sees the renderer) and hands the pixels in; the cache keeps
//! one texture per sprite set and colour, so a regiment's card costs one
//! lookup a frame.

use std::collections::BTreeMap;

/// An icon's pixels: RGBA8 with straight alpha, rows from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl IconImage {
    /// The icon under a side's colour, as the sprite shader tints a sheet:
    /// the colour is multiplied into the share of each pixel its mask
    /// marks (255 in full, 0 not at all), into all of it without a mask.
    /// A mask of another size than the icon is ignored.
    pub fn tinted(&self, mask: Option<&[u8]>, side: [u8; 3]) -> Self {
        let pixels = self.width as usize * self.height as usize;
        let mask = mask.filter(|m| m.len() == pixels);
        let mut rgba = self.rgba.clone();
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let m = u32::from(mask.map_or(255, |m| m[i]));
            for c in 0..3 {
                // texel × ((255 − m) + side × m / 255) / 255, rounded.
                let weight = (255 - m) * 255 + u32::from(side[c]) * m;
                px[c] = ((u32::from(px[c]) * weight + 32_512) / 65_025) as u8;
            }
        }
        Self {
            width: self.width,
            height: self.height,
            rgba,
        }
    }
}

/// An icon ready to draw: its egui texture and its size in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardIcon {
    pub texture: egui::TextureId,
    pub size: [f32; 2],
}

/// The egui textures of the card icons, by sprite set (its registry
/// index) and side colour. A set without an icon is remembered as such.
#[derive(Default)]
pub struct IconCache {
    textures: BTreeMap<(u16, [u8; 3]), Option<egui::TextureHandle>>,
}

impl IconCache {
    /// The icon of `set` under `side`; `make` is called the first time
    /// only, and returns the tinted pixels or `None` for a set without an
    /// icon (or one whose file does not read).
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        set: u16,
        side: [u8; 3],
        make: impl FnOnce() -> Option<IconImage>,
    ) -> Option<CardIcon> {
        let entry = self.textures.entry((set, side)).or_insert_with(|| {
            let image = make()?;
            let size = [image.width as usize, image.height as usize];
            if image.rgba.len() != size[0] * size[1] * 4 || image.rgba.is_empty() {
                return None;
            }
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba);
            Some(ctx.load_texture(
                format!(
                    "il_icon_{set}_{:02x}{:02x}{:02x}",
                    side[0], side[1], side[2]
                ),
                pixels,
                egui::TextureOptions::LINEAR,
            ))
        });
        entry.as_ref().map(|handle| {
            let size = handle.size();
            CardIcon {
                texture: handle.id(),
                size: [size[0] as f32, size[1] as f32],
            }
        })
    }

    /// How many icons (and known absences) are held.
    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    /// Forgets every icon (the content was reloaded).
    pub fn clear(&mut self) {
        self.textures.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_keeps_the_side_colour_to_its_pixels() {
        // Two pixels: pale cloth and bronze, the second transparent-ish.
        let icon = IconImage {
            width: 2,
            height: 1,
            rgba: vec![230, 230, 230, 255, 176, 141, 87, 128],
        };
        let side = [0xb0, 0x3a, 0x2e];
        let masked = icon.tinted(Some(&[255, 0]), side);
        assert_eq!(&masked.rgba[..4], &[159, 52, 41, 255], "cloth x side / 255");
        assert_eq!(
            &masked.rgba[4..],
            &[176, 141, 87, 128],
            "the bronze is its own"
        );
        // Without a mask, and with one of the wrong size, all of it is tinted.
        for whole in [icon.tinted(None, side), icon.tinted(Some(&[0]), side)] {
            assert_eq!(&whole.rgba[..4], &[159, 52, 41, 255]);
            assert_eq!(&whole.rgba[4..], &[121, 32, 16, 128]);
        }
        // A half mask is half way.
        let half = icon.tinted(Some(&[128, 128]), [0, 0, 0]);
        assert_eq!(half.rgba[0], 115);
        // White keeps every colour.
        assert_eq!(icon.tinted(None, [255, 255, 255]), icon);
    }

    #[test]
    fn the_cache_makes_each_icon_once_and_remembers_an_absence() {
        let ctx = egui::Context::default();
        let mut cache = IconCache::default();
        let mut made = 0;
        let red = [200, 30, 30];
        for _ in 0..3 {
            let icon = cache
                .get(&ctx, 4, red, || {
                    made += 1;
                    Some(IconImage {
                        width: 8,
                        height: 6,
                        rgba: vec![255; 8 * 6 * 4],
                    })
                })
                .expect("an icon");
            assert_eq!(icon.size, [8.0, 6.0]);
        }
        assert_eq!(made, 1);
        // Another colour is another texture; a set without an icon is none,
        // and is not asked for twice.
        let other = cache.get(&ctx, 4, [30, 30, 200], || {
            Some(IconImage {
                width: 8,
                height: 6,
                rgba: vec![255; 8 * 6 * 4],
            })
        });
        assert_ne!(other, cache.get(&ctx, 4, red, || None));
        let mut asked = 0;
        for _ in 0..2 {
            assert!(
                cache
                    .get(&ctx, 5, red, || {
                        asked += 1;
                        None
                    })
                    .is_none()
            );
        }
        assert_eq!(asked, 1);
        assert_eq!(cache.len(), 3);
        cache.clear();
        assert!(cache.is_empty());
    }
}
