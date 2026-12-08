//! Iron Legion asset pipeline (Agent Interface Spec §8, REQ-AGT-030, 031).
//!
//! What a game is seen and heard through is made, packed and checked here,
//! on the CPU and in integer arithmetic, so that the bytes written are the
//! same on Windows and on Linux. The crate grows with its tasks:
//!
//! - [`wav`]: reading and writing the sample format the audio crate loads
//!   (T4-033).
//! - [`measure`]: what a sample measures (peak, loudness, length, silence,
//!   DC offset, loop seam) and the bounds the sample lints hold it to
//!   (T4-033; `il_cli assets lint` reports them from T4-040).

pub mod measure;
pub mod wav;
