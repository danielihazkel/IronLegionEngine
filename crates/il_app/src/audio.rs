//! The app's audio wiring (T2-100, TDD §12, §15): the kira engine when a
//! device exists, the event router, and the frame's inputs from the camera
//! and the view. Without a device (or with `--mute`'s master at 0) the
//! router still runs, into a null sink, so the code path is the same.
//!
//! Music (T5-060): the director is told every frame, in every state, where
//! the player is, and asks the same sink for its tracks.

use std::path::Path;

use glam::Vec2;
use il_audio::{
    AudioEngine, AudioSink, EventRouter, FrameInput, MusicDirector, MusicInput, MusicLibrary,
    NoLog, NullSink, RegimentPos, Volumes,
};
use il_core::Scalar;
use il_data::{ContentId, Registries, SoundSet};
use il_render::Camera;
use il_sim_battle::{BattleEvent, BattleFrame};

use crate::audio_log::{Header, LogWriter, sample_lengths};
use crate::settings::Volume;

/// The sound set a battle is heard through (plan I1): the observer's
/// faction's, else the registry's first; `None` in a game with no set.
pub(crate) fn sound_set<'a>(
    regs: &'a Registries,
    faction: Option<&ContentId>,
) -> Option<&'a SoundSet> {
    let from_faction = faction
        .and_then(|id| regs.factions.lookup(id))
        .and_then(|h| regs.factions.get(h).sound_set_handle);
    match from_faction {
        Some(h) => Some(regs.sound_sets.get(h)),
        None => regs.sound_sets.iter().next().map(|(_, set)| set),
    }
}

/// The faction of the side that listens, for [`sound_set`].
pub(crate) fn observer_faction(view: &BattleFrame, observer_side: Option<u8>) -> Option<ContentId> {
    observer_side
        .and_then(|s| view.sides().get(usize::from(s)))
        .map(|s| s.faction.clone())
}

/// What the router is told of a frame: the camera as the listener, the
/// engaged soldiers and every regiment's anchor.
pub(crate) fn listen(
    view: &BattleFrame,
    camera: &Camera,
    screen: Vec2,
    now_ms: u64,
    observer_side: Option<u8>,
) -> (FrameInput, Vec<RegimentPos>) {
    let (min, max) = camera.visible_bounds(screen, 0.0);
    let mut engaged = 0u32;
    let regiments: Vec<RegimentPos> = view
        .regiments()
        .map(|r| {
            if r.engaged {
                engaged += r.soldier_count;
            }
            RegimentPos {
                id: r.id,
                side: r.side,
                pos: [
                    r.anchor_pos.x.to_f32_render(),
                    r.anchor_pos.y.to_f32_render(),
                ],
                unit: r.unit,
            }
        })
        .collect();
    let input = FrameInput {
        camera_center: [camera.center.x, camera.center.y],
        zoom: camera.zoom,
        bounds: ([min.x, min.y], [max.x, max.y]),
        engaged,
        now_ms,
        observer_side,
        tick: view.tick(),
    };
    (input, regiments)
}

/// The soldiers of the regiments that are fighting: what the roar and
/// the music follow.
pub(crate) fn engaged(view: &BattleFrame) -> u32 {
    view.regiments()
        .filter(|r| r.engaged)
        .map(|r| r.soldier_count)
        .sum()
}

/// The sound log of an application (`--audio-log`, T4-033): every line's
/// `frame` counts the application's frames since it started. In a window
/// the frames are the window's own, so two runs differ; on the fixed clock
/// they are counted, and two runs write the same log (T5-060).
struct WindowLog {
    out: LogWriter,
    /// The application's own header, the log's first line, is written.
    opened: bool,
    /// The router's sample paths, to name a play's sample.
    samples: Vec<String>,
}

pub struct AppAudio {
    engine: Option<AudioEngine>,
    null: NullSink,
    router: Option<EventRouter>,
    muted: bool,
    /// The events of every tick stepped this frame.
    events: Vec<BattleEvent>,
    log: Option<WindowLog>,
    /// What music plays (T5-060).
    director: MusicDirector,
    /// The library's track paths and set ids, to name them in the log.
    music_tracks: Vec<String>,
    music_sets: Vec<String>,
    /// The application's frames since it started.
    frame: u64,
    /// The frames are counted, not timed (no window): no device plays, and
    /// the lengths of samples and tracks come from their files.
    fixed: bool,
    /// The side the player came to the battle with. A player whose side
    /// the engine commands (`--ai`) owns no side while it does, and the
    /// battle's end is theirs to hear all the same.
    battle_side: Option<u8>,
}

impl AppAudio {
    /// Opens the device; a failure is one line on stderr and silence
    /// (plan decision 8).
    pub fn new(mute: bool, volumes: &Volume) -> Self {
        let engine = match AudioEngine::try_new() {
            Ok(e) => Some(e),
            Err(reason) => {
                eprintln!("audio disabled: {reason}");
                None
            }
        };
        let mut a = Self {
            engine,
            null: NullSink::default(),
            router: None,
            muted: mute,
            events: Vec::new(),
            log: None,
            director: MusicDirector::default(),
            music_tracks: Vec::new(),
            music_sets: Vec::new(),
            frame: 0,
            fixed: false,
            battle_side: None,
        };
        a.set_volumes(volumes);
        a
    }

    /// The application runs with no window, on counted frames: nothing is
    /// played on a device, so that what the sound log says does not depend
    /// on the machine having one.
    pub fn fixed_frames(&mut self) {
        self.fixed = true;
        self.engine = None;
    }

    /// Reads the game's music sets (T5-060): every track they name is
    /// loaded once, here, and the music starts over from the next frame. A
    /// file that is missing or is not a WAV is one warning, and silence
    /// where it would have played.
    pub fn load_music(&mut self, regs: &Registries, assets_root: &Path) {
        let mut library = MusicLibrary::new(regs);
        let (lengths, mut warnings) = sample_lengths(library.paths(), assets_root);
        library.set_lengths(&lengths);
        if let Some(engine) = self.engine.as_mut() {
            // What the device's decoder refuses and the header did not.
            for w in engine.load_music(library.paths(), assets_root) {
                let file = w.split(':').next().unwrap_or("");
                if !warnings.iter().any(|known| known.starts_with(file)) {
                    warnings.push(w);
                }
            }
        }
        for w in warnings {
            eprintln!("audio: {w}");
        }
        self.music_tracks = library.paths().to_vec();
        self.music_sets = library.set_ids();
        self.director = MusicDirector::new(library);
    }

    /// The log's first line: the application's own header, before any
    /// battle's.
    fn open_log(&mut self) {
        if let Some(log) = self.log.as_mut().filter(|log| !log.opened) {
            log.opened = true;
            log.out.header(&Header {
                scenario: None,
                seed: None,
                sound_set: None,
                device_open: self.engine.is_some(),
                fixed_frames: self.fixed,
                observer: None,
            });
        }
    }

    /// The frame's music: where the player is goes to the director, whose
    /// changes go to the sink and to the log. Called once a frame, last,
    /// in every state of the application.
    pub fn music(&mut self, input: &MusicInput<'_>) {
        self.open_log();
        let sink: &mut dyn AudioSink = match self.engine.as_mut() {
            Some(e) => e,
            None => &mut self.null,
        };
        match self.log.as_mut() {
            Some(log) => {
                let mut lines = log
                    .out
                    .music(self.frame, &self.music_tracks, &self.music_sets);
                self.director.update(input, sink, &mut lines);
            }
            None => self.director.update(input, sink, &mut NoLog),
        }
        self.frame += 1;
        // The null sink only records; keep it from growing forever.
        self.null.music.clear();
    }

    /// Every decision of the router goes to `out` from here on, a header
    /// first at the start of each battle (`--audio-log`).
    pub fn set_log(&mut self, out: LogWriter) {
        self.log = Some(WindowLog {
            out,
            opened: false,
            samples: Vec::new(),
        });
    }

    fn sink(&mut self) -> &mut dyn AudioSink {
        match self.engine.as_mut() {
            Some(e) => e,
            None => &mut self.null,
        }
    }

    /// The settings' sliders; `--mute` keeps the master at 0.
    pub fn set_volumes(&mut self, v: &Volume) {
        let volumes = Volumes {
            master: if self.muted { 0.0 } else { v.master },
            effects: v.effects,
            music: v.music,
        };
        self.sink().set_volumes(volumes);
    }

    pub fn has_battle(&self) -> bool {
        self.router.is_some()
    }

    /// Keeps the events of the frame's new ticks for [`Self::frame`].
    pub fn collect(&mut self, events: &[BattleEvent]) {
        self.events.extend(events.iter().cloned());
    }

    /// Picks the observer's faction's sound set (plan I1), loads its
    /// samples and starts the roar loop silent. `seed` and
    /// `observer_side` go into the sound log's header.
    pub fn start_battle(
        &mut self,
        regs: &Registries,
        faction: Option<&ContentId>,
        assets_root: &Path,
        seed: Option<u64>,
        observer_side: Option<u8>,
    ) {
        self.stop_battle();
        self.battle_side = observer_side;
        let Some(set) = sound_set(regs, faction) else {
            return;
        };
        self.open_log();
        let mut router = EventRouter::new(set, &regs.units);
        if let Some(log) = self.log.as_mut() {
            log.samples = router.sample_paths().to_vec();
            log.out.header(&Header {
                scenario: None,
                seed,
                sound_set: Some(set.id.as_str()),
                device_open: self.engine.is_some(),
                fixed_frames: self.fixed,
                observer: observer_side,
            });
        }
        let (durations, warnings) = match self.engine.as_mut() {
            Some(engine) => engine.load(router.sample_paths(), &set.roar.sample, assets_root),
            // No device: the lengths the voices are held for come from the
            // files, as in a battle heard with no window.
            None if self.fixed => sample_lengths(router.sample_paths(), assets_root),
            None => (Vec::new(), Vec::new()),
        };
        for w in warnings {
            eprintln!("audio: {w}");
        }
        router.set_durations(&durations);
        self.router = Some(router);
    }

    /// The side whose victory or defeat is heard: the one the player owns
    /// now, else the one they came to the battle with.
    pub fn listening_side(&self, observer_side: Option<u8>) -> Option<u8> {
        observer_side.or(self.battle_side)
    }

    /// Stops the roar and forgets the rate limits.
    pub fn stop_battle(&mut self) {
        self.battle_side = None;
        if let Some(mut router) = self.router.take() {
            let sink: &mut dyn AudioSink = match self.engine.as_mut() {
                Some(e) => e,
                None => &mut self.null,
            };
            router.reset(sink);
        }
        self.events.clear();
        if let Some(log) = self.log.as_mut()
            && let Err(e) = log.out.flush()
        {
            eprintln!("audio log: {e}");
            self.log = None;
        }
    }

    /// Routes the frame's events with the camera as the listener.
    pub fn frame(
        &mut self,
        view: &BattleFrame,
        camera: &Camera,
        screen: Vec2,
        now_ms: u64,
        observer_side: Option<u8>,
    ) {
        let Some(router) = self.router.as_mut() else {
            self.events.clear();
            return;
        };
        let observer_side = observer_side.or(self.battle_side);
        let (input, regiments) = listen(view, camera, screen, now_ms, observer_side);
        let sink: &mut dyn AudioSink = match self.engine.as_mut() {
            Some(e) => e,
            None => &mut self.null,
        };
        match self.log.as_mut() {
            Some(log) => {
                let mut lines = log.out.frame(self.frame, &log.samples);
                router.route_logged(&input, &self.events, &regiments, sink, &mut lines);
            }
            None => router.route(&input, &self.events, &regiments, sink),
        }
        self.events.clear();
        // The null sink only records; keep it from growing forever.
        self.null.plays.clear();
    }
}
