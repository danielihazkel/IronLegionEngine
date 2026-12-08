//! The card icons of the battle UI (T4-044, TDD §11): a sprite set's
//! `icon` and `icon_mask` decoded here, tinted with the side's colour on
//! the CPU and kept as egui textures by `il_ui::IconCache`. `il_ui` reads
//! no file and never sees the renderer; this is the glue.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use il_data::SpriteSet;
use il_render::{MaskImage, Rgba8Image};
use il_ui::{CardIcon, IconCache, IconImage, egui};

/// A decoded icon and its team mask.
struct Source {
    image: IconImage,
    mask: Option<Vec<u8>>,
}

/// The icon of a sprite set as its files hold it: `None` for a set that
/// names none. A file that does not read is the error.
fn load(set: &SpriteSet, assets_root: &Path) -> Result<Option<Source>, il_render::AtlasError> {
    let Some(icon) = &set.icon else {
        return Ok(None);
    };
    let image = Rgba8Image::load_png(&assets_root.join(icon))?;
    let mask = match &set.icon_mask {
        Some(mask) => Some(MaskImage::load_png(&assets_root.join(mask))?.pixels),
        None => None,
    };
    Ok(Some(Source {
        image: IconImage {
            width: image.width,
            height: image.height,
            rgba: image.pixels,
        },
        mask,
    }))
}

/// Every card icon the UI has asked for: the decoded files by sprite set,
/// the tinted textures by sprite set and colour.
pub(crate) struct CardIcons {
    assets_root: PathBuf,
    sources: BTreeMap<u16, Option<Source>>,
    cache: IconCache,
}

impl CardIcons {
    pub(crate) fn new(assets_root: PathBuf) -> Self {
        Self {
            assets_root,
            sources: BTreeMap::new(),
            cache: IconCache::default(),
        }
    }

    /// The icon of the sprite set at registry index `index` in the colour
    /// `side`; `None` when the set has no icon. A file that does not read
    /// is said once on standard error, and the card stays text.
    pub(crate) fn get(
        &mut self,
        ctx: &egui::Context,
        index: u16,
        set: &SpriteSet,
        side: [u8; 4],
    ) -> Option<CardIcon> {
        let (sources, assets_root) = (&mut self.sources, &self.assets_root);
        let side = [side[0], side[1], side[2]];
        self.cache.get(ctx, index, side, || {
            let source = sources.entry(index).or_insert_with(|| {
                load(set, assets_root).unwrap_or_else(|e| {
                    eprintln!("card icon of {}: {e}", set.id.as_str());
                    None
                })
            });
            source
                .as_ref()
                .map(|s| s.image.tinted(s.mask.as_deref(), side))
        })
    }

    /// Forgets everything (the content was reloaded).
    pub(crate) fn clear(&mut self) {
        self.sources.clear();
        self.cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn set(icon: Option<&str>, mask: Option<&str>) -> SpriteSet {
        SpriteSet {
            id: il_data::ContentId::new("test:sprites_spearmen").unwrap(),
            atlas: "sprites/spearmen.png".to_string(),
            frame_w: 64,
            frame_h: 64,
            facings: 8,
            columns: 1,
            origin: [32.0, 52.0],
            anims: BTreeMap::new(),
            mask: None,
            icon: icon.map(str::to_string),
            icon_mask: mask.map(str::to_string),
            deprecated: None,
        }
    }

    /// An icon and its mask on disk become one texture per side colour,
    /// tinted where the mask says; a set without an icon has none.
    #[test]
    fn an_icon_is_read_tinted_and_cached() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/il_app_test/card_icons");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sprites/icons")).unwrap();
        // 4 x 2: pale everywhere; the mask gives the left half to the side.
        let rgba: Vec<u8> = [230u8, 230, 230, 255].repeat(8);
        let mask: Vec<u8> = [255u8, 255, 0, 0].repeat(2);
        std::fs::write(
            root.join("sprites/icons/spearmen.png"),
            il_assets::png_io::encode_png(&rgba, 4, 2).unwrap(),
        )
        .unwrap();
        std::fs::write(
            root.join("sprites/icons/spearmen.mask.png"),
            il_assets::png_io::encode_grey(&mask, 4, 2).unwrap(),
        )
        .unwrap();

        let with = set(
            Some("sprites/icons/spearmen.png"),
            Some("sprites/icons/spearmen.mask.png"),
        );
        let source = load(&with, &root).unwrap().expect("the set names an icon");
        assert_eq!((source.image.width, source.image.height), (4, 2));
        let red = source.image.tinted(source.mask.as_deref(), [200, 0, 0]);
        assert_eq!(&red.rgba[..4], &[180, 0, 0, 255], "masked: the side's red");
        assert_eq!(&red.rgba[8..12], &[230, 230, 230, 255], "unmasked: its own");
        assert!(load(&set(None, None), &root).unwrap().is_none());
        assert!(load(&set(Some("sprites/icons/none.png"), None), &root).is_err());

        let ctx = egui::Context::default();
        let mut icons = CardIcons::new(root);
        let a = icons
            .get(&ctx, 3, &with, [200, 0, 0, 255])
            .expect("an icon");
        assert_eq!(a.size, [4.0, 2.0]);
        assert_eq!(icons.get(&ctx, 3, &with, [200, 0, 0, 255]), Some(a));
        let b = icons
            .get(&ctx, 3, &with, [0, 0, 200, 255])
            .expect("an icon");
        assert_ne!(a.texture, b.texture, "another side, another texture");
        assert!(
            icons
                .get(&ctx, 4, &set(None, None), [200, 0, 0, 255])
                .is_none()
        );
        icons.clear();
    }
}
