//! `AudioEngine` where no device backend is built (every platform but
//! Windows, T4-030): a type with no value. `try_new` always fails, so the
//! application takes its no-device path, the router running into the
//! [`NullSink`](crate::NullSink), exactly as on a Windows machine without a
//! sound card.

use std::path::Path;

use crate::sink::{AudioSink, MusicRequest, PlayRequest, Volumes};

/// Never constructed off Windows.
pub enum AudioEngine {}

impl AudioEngine {
    /// Always an error: this build has no audio device backend.
    pub fn try_new() -> Result<Self, String> {
        Err("this build has no audio device backend (sound plays on Windows only)".to_string())
    }

    /// The Windows engine's signature; unreachable, there is no engine.
    pub fn load(
        &mut self,
        _sample_paths: &[String],
        _roar_path: &str,
        _assets_dir: &Path,
    ) -> (Vec<u32>, Vec<String>) {
        match *self {}
    }

    /// The Windows engine's signature; unreachable, there is no engine.
    pub fn load_music(&mut self, _paths: &[String], _assets_dir: &Path) -> Vec<String> {
        match *self {}
    }
}

impl AudioSink for AudioEngine {
    fn play(&mut self, _req: &PlayRequest) {
        match *self {}
    }

    fn set_mix(&mut self, _effects: f32, _roar: f32) {
        match *self {}
    }

    fn set_volumes(&mut self, _v: Volumes) {
        match *self {}
    }

    fn stop_all(&mut self) {
        match *self {}
    }

    fn play_music(&mut self, _req: &MusicRequest) {
        match *self {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_no_engine_off_windows() {
        let reason = AudioEngine::try_new().err().expect("no engine");
        assert!(reason.contains("no audio device backend"));
    }
}
