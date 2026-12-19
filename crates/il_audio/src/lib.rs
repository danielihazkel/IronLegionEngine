//! Iron Legion audio (TDD §12, REQ-AUD-001, REQ-AUD-002; T2-100).
//!
//! The sim never calls audio: the app hands each frame's `BattleEvent`s to
//! the [`EventRouter`], which turns them into rate-limited, distance- and
//! zoom-weighted [`PlayRequest`]s for an [`AudioSink`]. The one real sink is
//! the kira-backed [`AudioEngine`]; the [`NullSink`] records what it was
//! asked and serves the tests and machines without a device.
//!
//! Music (T5-060) is a second, smaller machine beside the router: the
//! [`MusicDirector`] is told once a frame where the player is and asks the
//! sink for a track when that changes.
//!
//! The engine is built on Windows only (T4-030). Elsewhere [`AudioEngine`]
//! is a type with no value whose `try_new` fails, so callers are written
//! once and run into the null sink.

#[cfg(windows)]
pub mod engine;
#[cfg(not(windows))]
#[path = "no_engine.rs"]
pub mod engine;
pub mod music;
pub mod router;
pub mod sink;

pub use engine::AudioEngine;
pub use music::{MusicDirector, MusicInput, MusicLibrary, MusicScene, MusicState};
pub use router::{
    DropReason, EventRouter, FrameInput, MAX_PLAYS_PER_FRAME, NoLog, RegimentPos, RouteDecision,
    RouteLog, near_weight, roar_gain,
};
pub use sink::{AudioSink, MusicRequest, MusicTrack, NullSink, PlayRequest, SampleId, Volumes};
