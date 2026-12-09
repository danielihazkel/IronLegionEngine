//! An RGBA image with straight alpha, and what the packer, the lints and
//! the contact sheets ask of one (T4-040): a frame cut out of a sheet, a
//! frame laid into one, the box its opaque pixels fill, the tint the
//! renderer gives it, and how far two colours are apart.

use crate::raster::{Canvas, Rgb};

/// A pixel counts as opaque from this alpha on: what a person sees as part
/// of the figure rather than as its soft edge.
pub const OPAQUE: u8 = 128;

/// Rows from the top, four bytes a pixel, alpha not premultiplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The distance of two colours: the sum of the differences of their red,
/// green and blue (Agent Interface Spec §8.6).
pub fn distance(a: Rgb, b: Rgb) -> u32 {
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum()
}

/// A sheet's colour under a side's colour, as the sprite shader multiplies
/// them: `texel × tint / 255`, rounded.
pub fn tint(texel: Rgb, side: Rgb) -> Rgb {
    let mul = |t: u8, s: u8| ((u32::from(t) * u32::from(s) + 127) / 255) as u8;
    [
        mul(texel[0], side[0]),
        mul(texel[1], side[1]),
        mul(texel[2], side[2]),
    ]
}

/// A sheet's colour where its team mask gives `m` of 255 to the side's
/// colour (T4-044): `texel × ((255 − m) + side × m / 255) / 255`, rounded.
/// A mask of 255 is [`tint`]; a mask of 0 keeps the texel.
pub fn tint_masked(texel: Rgb, side: Rgb, m: u8) -> Rgb {
    let m = u32::from(m);
    let mul = |t: u8, s: u8| {
        let weight = (255 - m) * 255 + u32::from(s) * m;
        ((u32::from(t) * weight + 32_512) / 65_025) as u8
    };
    [
        mul(texel[0], side[0]),
        mul(texel[1], side[1]),
        mul(texel[2], side[2]),
    ]
}

impl Image {
    /// A transparent image.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        }
    }

    fn index(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    /// The pixel at `(x, y)`, which must be inside the image.
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = self.index(x, y);
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    pub fn put(&mut self, x: u32, y: u32, pixel: [u8; 4]) {
        let i = self.index(x, y);
        self.pixels[i..i + 4].copy_from_slice(&pixel);
    }

    /// True when the pixel is part of the figure.
    pub fn opaque(&self, x: u32, y: u32) -> bool {
        self.pixels[self.index(x, y) + 3] >= OPAQUE
    }

    /// The `width × height` part with its top-left corner at `(x, y)`; what
    /// lies outside the image is transparent.
    pub fn part(&self, x: u32, y: u32, width: u32, height: u32) -> Image {
        let mut out = Image::new(width, height);
        for row in 0..height {
            for col in 0..width {
                if x + col < self.width && y + row < self.height {
                    out.put(col, row, self.get(x + col, y + row));
                }
            }
        }
        out
    }

    /// Copies `other` over this image with its top-left corner at
    /// `(x, y)`, replacing what was there; what would fall outside is cut.
    pub fn place(&mut self, other: &Image, x: u32, y: u32) {
        for row in 0..other.height {
            for col in 0..other.width {
                if x + col < self.width && y + row < self.height {
                    self.put(x + col, y + row, other.get(col, row));
                }
            }
        }
    }

    /// How many pixels are opaque.
    pub fn opaque_count(&self) -> u32 {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] >= OPAQUE)
            .count() as u32
    }

    /// The box the opaque pixels fill: `[x0, y0, x1, y1]`, both ends in;
    /// `None` for a frame with none.
    pub fn opaque_box(&self) -> Option<[u32; 4]> {
        let mut found: Option<[u32; 4]> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.opaque(x, y) {
                    found = Some(match found {
                        None => [x, y, x, y],
                        Some(b) => [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)],
                    });
                }
            }
        }
        found
    }

    /// True when an opaque pixel lies on the outermost row or column: the
    /// figure is cut by the edge of its frame.
    pub fn touches_edge(&self) -> bool {
        !self.edges_touched().is_empty()
    }

    /// The sides of the image an opaque pixel lies on, of `left`, `top`,
    /// `right` and `bottom` in that order: where the figure is cut, which
    /// is what says what to shorten (a weapon reaches the top or a side,
    /// feet the bottom).
    pub fn edges_touched(&self) -> Vec<&'static str> {
        let Some(b) = self.opaque_box() else {
            return Vec::new();
        };
        [
            (b[0] == 0, "left"),
            (b[1] == 0, "top"),
            (b[2] + 1 == self.width, "right"),
            (b[3] + 1 == self.height, "bottom"),
        ]
        .into_iter()
        .filter_map(|(cut, side)| cut.then_some(side))
        .collect()
    }

    /// The image under a side's colour, as the renderer draws it: tinted
    /// where `mask` (one byte a pixel, the size of the image) says, all of
    /// it without a mask.
    pub fn tinted(&self, mask: Option<&[u8]>, side: Rgb) -> Self {
        let mask = mask.filter(|m| m.len() * 4 == self.pixels.len());
        let mut pixels = self.pixels.clone();
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let rgb = tint_masked([p[0], p[1], p[2]], side, mask.map_or(255, |m| m[i]));
            p[..3].copy_from_slice(&rgb);
        }
        Self {
            width: self.width,
            height: self.height,
            pixels,
        }
    }

    /// One byte a pixel from an image read as a mask: the red channel of a
    /// grey file, cut to nothing where the file is transparent.
    pub fn as_mask(&self) -> Vec<u8> {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| ((u32::from(p[0]) * u32::from(p[3]) + 127) / 255) as u8)
            .collect()
    }

    /// Draws the image on an opaque canvas at `scale` times its size with
    /// its top-left corner at `(x, y)`, each pixel multiplied by `side`
    /// (the renderer's tint) and laid over what is there by its alpha.
    pub fn draw(&self, canvas: &mut Canvas, x: i32, y: i32, scale: u32, side: Rgb) {
        let scale = scale.max(1) as i32;
        for row in 0..self.height {
            for col in 0..self.width {
                let p = self.get(col, row);
                if p[3] == 0 {
                    continue;
                }
                let colour = tint([p[0], p[1], p[2]], side);
                let (px, py) = (x + col as i32 * scale, y + row as i32 * scale);
                canvas.blend_rect(px, py, px + scale, py + scale, colour, p[3]);
            }
        }
    }
}

/// What two frames of one size share and do not (Agent Interface Spec
/// §8.6): a pixel differs when one is opaque and the other is not, or when
/// both are and their colours are `apart` or more from each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difference {
    /// Pixels that differ.
    pub differing: u32,
    /// Pixels either frame covers.
    pub covered: u32,
}

impl Difference {
    /// The differing pixels in per mille of the covered ones; 1000 when
    /// neither frame covers anything (two empty frames are not alike, they
    /// are empty, which another lint says).
    pub fn per_mille(self) -> u32 {
        (self.differing * 1000)
            .checked_div(self.covered)
            .unwrap_or(1000)
    }
}

/// Compares two frames; the smaller size of the two is compared and what
/// the larger has beyond it counts as covered and differing.
pub fn difference(a: &Image, b: &Image, apart: u32) -> Difference {
    let (w, h) = (a.width.max(b.width), a.height.max(b.height));
    let at = |image: &Image, x: u32, y: u32| -> Option<Rgb> {
        (x < image.width && y < image.height && image.opaque(x, y)).then(|| {
            let p = image.get(x, y);
            [p[0], p[1], p[2]]
        })
    };
    let mut out = Difference {
        differing: 0,
        covered: 0,
    };
    for y in 0..h {
        for x in 0..w {
            match (at(a, x, y), at(b, x, y)) {
                (None, None) => {}
                (Some(p), Some(q)) => {
                    out.covered += 1;
                    if distance(p, q) >= apart {
                        out.differing += 1;
                    }
                }
                _ => {
                    out.covered += 1;
                    out.differing += 1;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_gives_a_share_of_a_pixel_to_the_side() {
        let (cloth, side) = ([230, 230, 230], [0xb0, 0x3a, 0x2e]);
        // All of it: the whole tint, for every texel and colour.
        assert_eq!(tint_masked(cloth, side, 255), tint(cloth, side));
        for t in [0u8, 1, 77, 128, 254, 255] {
            for s in [0u8, 1, 58, 127, 200, 255] {
                assert_eq!(tint_masked([t; 3], [s; 3], 255), tint([t; 3], [s; 3]));
                assert_eq!(tint_masked([t; 3], [s; 3], 0), [t; 3], "none of it");
            }
        }
        // Half of it lies between.
        let half = tint_masked(cloth, side, 128);
        assert!(
            half[1] > tint(cloth, side)[1] && half[1] < cloth[1],
            "{half:?}"
        );

        // An image: the left pixel masked, the right its own.
        let image = Image {
            width: 2,
            height: 1,
            pixels: vec![230, 230, 230, 255, 176, 141, 87, 255],
        };
        let masked = image.tinted(Some(&[255, 0]), side);
        assert_eq!(&masked.pixels[..3], &tint(cloth, side));
        assert_eq!(&masked.pixels[4..7], &[176, 141, 87]);
        let whole = image.tinted(None, side);
        assert_eq!(&whole.pixels[4..7], &tint([176, 141, 87], side));
    }

    fn square(size: u32, from: u32, to: u32, colour: [u8; 4]) -> Image {
        let mut image = Image::new(size, size);
        for y in from..to {
            for x in from..to {
                image.put(x, y, colour);
            }
        }
        image
    }

    #[test]
    fn the_box_and_the_edge() {
        let image = square(8, 2, 5, [9, 9, 9, 255]);
        assert_eq!(image.opaque_box(), Some([2, 2, 4, 4]));
        assert_eq!(image.opaque_count(), 9);
        assert!(!image.touches_edge());
        assert!(square(8, 0, 3, [9, 9, 9, 255]).touches_edge());
        assert!(square(8, 5, 8, [9, 9, 9, 255]).touches_edge());
        assert_eq!(
            square(8, 0, 3, [9, 9, 9, 255]).edges_touched(),
            ["left", "top"]
        );
        assert_eq!(
            square(8, 5, 8, [9, 9, 9, 255]).edges_touched(),
            ["right", "bottom"]
        );
        assert!(image.edges_touched().is_empty());
        assert_eq!(Image::new(4, 4).opaque_box(), None);
        // A soft edge is not part of the figure.
        assert_eq!(square(8, 2, 5, [9, 9, 9, 100]).opaque_box(), None);
    }

    #[test]
    fn a_part_and_its_place() {
        let image = square(8, 2, 5, [1, 2, 3, 255]);
        let part = image.part(2, 2, 3, 3);
        assert_eq!(part.opaque_count(), 9);
        let mut sheet = Image::new(8, 8);
        sheet.place(&part, 2, 2);
        assert_eq!(sheet, image);
        assert_eq!(image.part(6, 6, 4, 4).opaque_count(), 0, "cut at the edge");
    }

    #[test]
    fn colours_and_tints() {
        assert_eq!(distance([10, 20, 30], [20, 10, 35]), 25);
        assert_eq!(tint([170, 170, 170], [255, 255, 255]), [170, 170, 170]);
        assert_eq!(tint([255, 255, 255], [160, 30, 30]), [160, 30, 30]);
        assert_eq!(tint([170, 170, 170], [0, 128, 255]), [0, 85, 170]);
    }

    #[test]
    fn frames_that_differ() {
        let a = square(8, 2, 6, [100, 100, 100, 255]);
        assert_eq!(difference(&a, &a, 48).per_mille(), 0);
        // One pixel over: a row and a column leave, a row and a column join.
        let mut moved = Image::new(8, 8);
        moved.place(&a.part(2, 2, 4, 4), 3, 3);
        let d = difference(&a, &moved, 48);
        assert_eq!((d.covered, d.differing), (23, 14));
        // A colour 47 away is the same; 48 away is not.
        let near = square(8, 2, 6, [116, 116, 115, 255]);
        assert_eq!(difference(&a, &near, 48).differing, 0);
        let far = square(8, 2, 6, [116, 116, 116, 255]);
        assert_eq!(difference(&a, &far, 48).differing, 16);
        assert_eq!(
            difference(&Image::new(4, 4), &Image::new(4, 4), 48).per_mille(),
            1000
        );
    }

    #[test]
    fn drawn_twice_the_size_over_a_ground() {
        let mut canvas = Canvas::new(8, 8, [0, 100, 0]);
        let mut image = Image::new(2, 2);
        image.put(0, 0, [200, 200, 200, 255]);
        image.put(1, 1, [200, 200, 200, 0]);
        image.draw(&mut canvas, 2, 2, 2, [255, 128, 0]);
        assert_eq!(canvas.get(2, 2), Some([200, 100, 0]));
        assert_eq!(canvas.get(3, 3), Some([200, 100, 0]));
        assert_eq!(canvas.get(4, 4), Some([0, 100, 0]), "transparent");
        assert_eq!(canvas.get(1, 1), Some([0, 100, 0]));
    }
}
