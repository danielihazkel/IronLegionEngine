//! Iron Legion asset pipeline (Agent Interface Spec §8, REQ-AGT-030, 031).
//!
//! What a game is seen and heard through is made, packed and checked here,
//! on the CPU and in integer arithmetic, so that the bytes written are the
//! same on Windows and on Linux. The crate grows with its tasks:
//!
//! - [`wav`]: reading and writing the sample format the audio crate loads,
//!   and converting what an outside tool wrote (T4-033, T4-040).
//! - [`measure`]: what a sample measures (peak, loudness, length, silence,
//!   DC offset, loop seam) and the bounds the sample lints hold it to
//!   (T4-033).
//! - [`raster`]: the integer rasteriser `il_cli plot` draws with, and the
//!   contact sheets (T4-013; here since T4-040).
//! - [`png_io`], [`rgba`]: PNG files in and out, and an image with alpha.
//! - [`recipe`]: the recipes of `assets_src/` as the packer and the lints
//!   read them; [`import`] brings frames and samples in, [`pack`] lays
//!   frames into sheets and writes their sprite sets, [`lint`] holds every
//!   sheet and sample to what a person would see or hear, and [`sheet`]
//!   draws the contact sheets (T4-040).
//! - [`codes`]: the diagnostic codes of the area `asset`.
//!
//! - [`synth`], [`generate`]: the sound generator and `assets gen`
//!   (T4-042): a sound recipe rendered in fixed point.
//! - [`music`]: the music generator (T5-060): a recipe of notes rendered
//!   to a loop with the sound generator's layers.
//!
//! The sprite generator arrives with T4-041.

pub mod codes;
pub mod figure;
pub mod generate;
pub mod import;
pub mod lint;
pub mod look;
pub mod measure;
pub mod music;
pub mod pack;
pub mod paint;
pub mod png_io;
pub mod raster;
pub mod recipe;
pub mod rgba;
pub mod sheet;
pub mod synth;
pub mod wav;
