//! The app's audio wiring (T2-100, TDD §12, §15): the kira engine when a
//! device exists, the event router, and the frame's inputs from the camera
//! and the view. Without a device (or with `--mute`'s master at 0) the
//! router still runs, into a null sink, so the code path is the same.

use std::path::Path;

use glam::Vec2;
use il_audio::{AudioEngine, AudioSink, EventRouter, FrameInput, NullSink, RegimentPos, Volumes};
use il_core::Scalar;
use il_data::{ContentId, Registries, SoundSet};
use il_render::Camera;
use il_sim_battle::{BattleEvent, BattleFrame};

use crate::audio_log::{Header, LogWriter};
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

/// The sound log of a window (`--audio-log`, T4-033): the frames are the
/// window's own, so two runs differ.
struct WindowLog {
    out: LogWriter,
    /// Frames routed since the battle's header.
    frame: u64,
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
        };
        a.set_volumes(volumes);
        a
    }

    /// Every decision of the router goes to `out` from here on, a header
    /// first at the start of each battle (`--audio-log`).
    pub fn set_log(&mut self, out: LogWriter) {
        self.log = Some(WindowLog {
            out,
            frame: 0,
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
        let Some(set) = sound_set(regs, faction) else {
            return;
        };
        let mut router = EventRouter::new(set, &regs.units);
        if let Some(log) = self.log.as_mut() {
            log.frame = 0;
            log.samples = router.sample_paths().to_vec();
            log.out.header(&Header {
                scenario: None,
                seed,
                sound_set: set.id.as_str(),
                device_open: self.engine.is_some(),
                fixed_frames: false,
                observer: observer_side,
            });
        }
        if let Some(engine) = self.engine.as_mut() {
            let (durations, warnings) =
                engine.load(router.sample_paths(), &set.roar.sample, assets_root);
            for w in warnings {
                eprintln!("audio: {w}");
            }
            router.set_durations(&durations);
        }
        self.router = Some(router);
    }

    /// Stops the roar and forgets the rate limits.
    pub fn stop_battle(&mut self) {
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
        let (input, regiments) = listen(view, camera, screen, now_ms, observer_side);
        let sink: &mut dyn AudioSink = match self.engine.as_mut() {
            Some(e) => e,
            None => &mut self.null,
        };
        match self.log.as_mut() {
            Some(log) => {
                let mut lines = log.out.frame(log.frame, &log.samples);
                router.route_logged(&input, &self.events, &regiments, sink, &mut lines);
                log.frame += 1;
            }
            None => router.route(&input, &self.events, &regiments, sink),
        }
        self.events.clear();
        // The null sink only records; keep it from growing forever.
        self.null.plays.clear();
    }
}
