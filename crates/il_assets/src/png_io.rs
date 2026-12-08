//! PNG files in and out (T4-040, Agent Interface Spec §8.5).
//!
//! Everything the pipeline reads becomes 8-bit RGBA with straight alpha: a
//! palette, grey or 16-bit file is converted and an RGB one gets full
//! alpha. Everything it writes goes through one encoder with one setting,
//! so the same pixels are the same bytes on every machine.

use std::fmt;
use std::io::Cursor;
use std::path::Path;

use crate::rgba::Image;

/// Why a PNG could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PngError(pub String);

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PngError {}

/// Encodes RGBA8 rows as a PNG: the encoder `il_cli plot`, `il_app shot`
/// and the sheets have always been written with.
pub fn encode_png(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, PngError> {
    encode(rgba, width, height, png::ColorType::Rgba)
}

/// Encodes one byte a pixel as a grey PNG: a team mask, white where the
/// side's colour applies in full.
pub fn encode_grey(grey: &[u8], width: u32, height: u32) -> Result<Vec<u8>, PngError> {
    encode(grey, width, height, png::ColorType::Grayscale)
}

fn encode(
    data: &[u8],
    width: u32,
    height: u32,
    colour: png::ColorType,
) -> Result<Vec<u8>, PngError> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PngError(format!("writing the PNG header: {e}")))?;
        writer
            .write_image_data(data)
            .map_err(|e| PngError(format!("writing the PNG image data: {e}")))?;
    }
    Ok(bytes)
}

/// Decodes a PNG into 8-bit RGBA with straight alpha.
pub fn decode_rgba(bytes: &[u8]) -> Result<Image, PngError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    // Palette and low bit depths expanded, 16 bits cut to 8: what is left
    // is grey, grey with alpha, RGB or RGBA at 8 bits.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| PngError(format!("not a PNG this reader takes: {e}")))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| PngError("the image is too large".into()))?;
    let mut buf = vec![0u8; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| PngError(format!("reading the PNG image data: {e}")))?;
    let pixels = info.width as usize * info.height as usize;
    let data = &buf[..info.buffer_size()];
    let mut out = Vec::with_capacity(pixels * 4);
    match info.color_type {
        png::ColorType::Rgba => out.extend_from_slice(data),
        png::ColorType::Rgb => {
            for p in data.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for g in data {
                out.extend_from_slice(&[*g, *g, *g, 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in data.as_chunks::<2>().0 {
                out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Indexed => {
            return Err(PngError("a palette the decoder did not expand".into()));
        }
    }
    if out.len() != pixels * 4 {
        return Err(PngError(
            "the image data is shorter than its header says".into(),
        ));
    }
    Ok(Image {
        width: info.width,
        height: info.height,
        pixels: out,
    })
}

/// Reads and decodes a PNG file.
pub fn read_rgba(path: &Path) -> Result<Image, PngError> {
    let bytes = std::fs::read(path).map_err(|e| PngError(e.to_string()))?;
    decode_rgba(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_survives_the_round_trip_byte_for_byte() {
        let mut image = Image::new(5, 3);
        for (i, p) in image.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let i = i as u8;
            *p = [
                i * 16,
                255 - i * 9,
                i,
                if i.is_multiple_of(4) { 0 } else { 200 + i },
            ];
        }
        let png = encode_png(&image.pixels, 5, 3).unwrap();
        let back = decode_rgba(&png).unwrap();
        assert_eq!(back, image);
        assert_eq!(encode_png(&back.pixels, 5, 3).unwrap(), png);
    }

    #[test]
    fn grey_and_rgb_files_become_rgba() {
        let grey = encode_grey(&[0, 128, 255, 7], 2, 2).unwrap();
        let image = decode_rgba(&grey).unwrap();
        assert_eq!(image.get(1, 0), [128, 128, 128, 255]);
        assert_eq!(image.get(1, 1), [7, 7, 7, 255]);
        let rgb = encode(&[10, 20, 30, 40, 50, 60], 2, 1, png::ColorType::Rgb).unwrap();
        assert_eq!(decode_rgba(&rgb).unwrap().get(1, 0), [40, 50, 60, 255]);
    }

    #[test]
    fn what_is_no_png_is_refused() {
        assert!(decode_rgba(b"RIFF....WAVE").is_err());
    }
}
