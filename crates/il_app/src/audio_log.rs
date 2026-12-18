//! The sound log (`--audio-log`, T4-033, Agent Interface Spec §7.4,
//! REQ-AGT-023): every decision of the sound router as a JSON line, so that
//! what a player would hear is read instead of listened to.
//!
//! The lines are `docs/schemas/audio-log.schema.json`'s: a `header`, then a
//! `play`, a `drop` with its reason or a `mix` for every decision of the
//! router, and a `music` for every change of the music
//! (`il_audio::RouteDecision`), in the order taken.
//!
//! In a window the frames are the window's own and two runs differ. A
//! battle heard with no application around it (`il_app shot`, `--offscreen
//! --perf-report`) hangs its log on the simulation's ticks ([`AudioTap`]):
//! each tick is heard as one frame of a fixed sixty a second, three to a
//! tick, with no device and the samples' lengths read from their files, so
//! the log is the same on every run and a test can assert on it. A drawn
//! frame's wall-clock time decides nothing. The scripted application
//! (`--script --offscreen`) counts its own frames on its fixed clock, a
//! sixtieth of a second each, and its log is the same on every run too
//! (T5-060).

use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use glam::Vec2;
use il_assets::wav::Wav;
use il_audio::{EventRouter, NullSink, RouteDecision, RouteLog};
use il_cli::output::{bad_argument, display_path};
use il_core::{PlayerId, Tick};
use il_data::Registries;
use il_render::Camera;
use il_sim_battle::{BattleEvent, BattleFrame, BattleWorld, FrameDetail, FrameStatics};
use serde::Serialize;

use crate::app::start_battle;
use crate::audio;

/// Version of the records' shape (`log_version`).
pub const LOG_VERSION: u32 = 2;
/// Frames a tick lasts where the frames are counted and not drawn: a tick
/// is a twentieth of a second, a frame a sixtieth.
pub const FRAMES_PER_TICK: u64 = 3;
/// Milliseconds a tick lasts.
pub const TICK_MS: u64 = 50;

/// The length of a counted frame, as the header's `frame_ms` gives it.
pub fn fixed_frame_ms() -> f64 {
    1000.0 / 60.0
}

/// A number as a line prints it: three decimals are finer than an ear, and
/// an `f32` widened to `f64` would print its noise.
fn rounded(x: f32) -> f64 {
    (f64::from(x) * 1000.0).round() / 1000.0
}

#[derive(Serialize)]
struct PosOut {
    x: f64,
    y: f64,
}

fn pos_out(pos: Option<[f32; 2]>) -> Option<PosOut> {
    pos.map(|p| PosOut {
        x: rounded(p[0]),
        y: rounded(p[1]),
    })
}

/// One line. The fields are written in this order, `record` first.
#[derive(Serialize)]
#[serde(tag = "record", rename_all = "snake_case")]
enum Record<'a> {
    Header {
        log_version: u32,
        engine_version: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        scenario: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        seed: Option<u64>,
        sound_set: Option<&'a str>,
        device: &'a str,
        frame_ms: Option<f64>,
        observer: Option<u8>,
    },
    Play {
        frame: u64,
        tick: u32,
        event: &'a str,
        source: &'a str,
        regiment: Option<u32>,
        pos: Option<PosOut>,
        sample: &'a str,
        variant: u32,
        gain: f64,
        pan: f64,
        length_ms: u32,
    },
    Drop {
        frame: u64,
        tick: u32,
        event: &'a str,
        source: &'a str,
        regiment: Option<u32>,
        pos: Option<PosOut>,
        reason: &'a str,
    },
    Mix {
        frame: u64,
        tick: u32,
        zoom: f64,
        near: f64,
        engaged: u32,
        effects_gain: f64,
        roar_gain: f64,
    },
    Music {
        frame: u64,
        state: &'a str,
        set: &'a str,
        track: Option<&'a str>,
        index: u32,
        crossfade_ms: u32,
        gain: f64,
        cause: &'a str,
    },
}

/// What a log's first line says of the battle and of the run.
pub struct Header<'a> {
    /// The scenario the run started from, when it started from one.
    pub scenario: Option<&'a Path>,
    pub seed: Option<u64>,
    /// Content id of the sound set in use; `None` in the header an
    /// application writes when it starts, outside any battle.
    pub sound_set: Option<&'a str>,
    /// True when the system's output device played what the log says.
    pub device_open: bool,
    /// True where the frames are counted ([`fixed_frame_ms`]); false in a
    /// window.
    pub fixed_frames: bool,
    /// The side whose victory or defeat is heard.
    pub observer: Option<u8>,
}

/// Where the lines go. A write that fails is kept and the lines after it
/// are not written; [`finish`](Self::finish) reports it.
pub struct LogWriter {
    out: Box<dyn Write + Send>,
    records: u64,
    error: Option<io::Error>,
}

impl LogWriter {
    /// A log file at `path`, its folder made when missing.
    pub fn create(path: &Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let file = std::fs::File::create(path)
            .with_context(|| format!("creating the sound log {}", path.display()))?;
        Ok(Self::to(BufWriter::new(file)))
    }

    /// A log into any writer.
    pub fn to(out: impl Write + Send + 'static) -> Self {
        Self {
            out: Box::new(out),
            records: 0,
            error: None,
        }
    }

    fn write(&mut self, record: &Record<'_>) {
        if self.error.is_some() {
            return;
        }
        let written = serde_json::to_writer(&mut self.out, record)
            .map_err(io::Error::from)
            .and_then(|()| self.out.write_all(b"\n"));
        match written {
            Ok(()) => self.records += 1,
            Err(e) => self.error = Some(e),
        }
    }

    /// Writes a `header` record: the first line of a battle's log.
    pub fn header(&mut self, h: &Header<'_>) {
        self.write(&Record::Header {
            log_version: LOG_VERSION,
            engine_version: env!("CARGO_PKG_VERSION"),
            scenario: h.scenario.map(display_path),
            seed: h.seed,
            sound_set: h.sound_set,
            device: if h.device_open { "default" } else { "none" },
            frame_ms: h.fixed_frames.then(fixed_frame_ms),
            observer: h.observer,
        });
    }

    /// The router's log for one frame: its decisions become lines that
    /// carry `frame`, and a play's sample is named from `samples` (the
    /// router's `sample_paths`).
    pub(crate) fn frame<'a>(&'a mut self, frame: u64, samples: &'a [String]) -> FrameLog<'a> {
        FrameLog {
            out: self,
            frame,
            samples,
        }
    }

    /// The music director's log for one frame: a change of the music
    /// becomes a `music` line that carries `frame`, its track named from
    /// `tracks` and its set from `sets` (the music library's).
    pub(crate) fn music<'a>(
        &'a mut self,
        frame: u64,
        tracks: &'a [String],
        sets: &'a [String],
    ) -> MusicLog<'a> {
        MusicLog {
            out: self,
            frame,
            tracks,
            sets,
        }
    }

    /// Hands what was written to the file; the kept error if a write
    /// failed.
    pub fn flush(&mut self) -> io::Result<()> {
        match &self.error {
            Some(e) => Err(io::Error::new(e.kind(), e.to_string())),
            None => self.out.flush(),
        }
    }

    /// Ends the log; the number of records written.
    pub fn finish(mut self) -> io::Result<u64> {
        self.flush()?;
        Ok(self.records)
    }
}

/// A [`LogWriter`] for the decisions of one frame.
pub(crate) struct FrameLog<'a> {
    out: &'a mut LogWriter,
    frame: u64,
    samples: &'a [String],
}

impl RouteLog for FrameLog<'_> {
    fn record(&mut self, decision: &RouteDecision) {
        let frame = self.frame;
        let record = match *decision {
            RouteDecision::Play {
                tick,
                event,
                source,
                regiment,
                pos,
                sample,
                variant,
                gain,
                pan,
                length_ms,
            } => Record::Play {
                frame,
                tick: tick.0,
                event: event.key(),
                source,
                regiment: regiment.map(|r| r.0),
                pos: pos_out(pos),
                sample: self
                    .samples
                    .get(usize::from(sample.0))
                    .map_or("?", String::as_str),
                variant,
                gain: rounded(gain),
                pan: rounded(pan),
                length_ms,
            },
            RouteDecision::Drop {
                tick,
                event,
                source,
                regiment,
                pos,
                reason,
            } => Record::Drop {
                frame,
                tick: tick.0,
                event: event.key(),
                source,
                regiment: regiment.map(|r| r.0),
                pos: pos_out(pos),
                reason: reason.name(),
            },
            RouteDecision::Mix {
                tick,
                zoom,
                near,
                engaged,
                effects_gain,
                roar_gain,
            } => Record::Mix {
                frame,
                tick: tick.0,
                zoom: rounded(zoom),
                near: rounded(near),
                engaged,
                effects_gain: rounded(effects_gain),
                roar_gain: rounded(roar_gain),
            },
            // The director's, never the router's.
            RouteDecision::Music { .. } => return,
        };
        self.out.write(&record);
    }
}

/// A [`LogWriter`] for the music's changes of one frame.
pub(crate) struct MusicLog<'a> {
    out: &'a mut LogWriter,
    frame: u64,
    tracks: &'a [String],
    sets: &'a [String],
}

impl RouteLog for MusicLog<'_> {
    fn record(&mut self, decision: &RouteDecision) {
        let RouteDecision::Music {
            state,
            set,
            track,
            index,
            crossfade_ms,
            gain,
            next,
        } = *decision
        else {
            return;
        };
        let record = Record::Music {
            frame: self.frame,
            state: state.name(),
            set: self.sets.get(usize::from(set)).map_or("?", String::as_str),
            track: track.map(|t| {
                self.tracks
                    .get(usize::from(t.0))
                    .map_or("?", String::as_str)
            }),
            index,
            crossfade_ms,
            gain: rounded(gain),
            cause: if next { "next" } else { "state" },
        };
        self.out.write(&record);
    }
}

/// The lengths in milliseconds of the samples at `paths` under
/// `assets_root`, read from the files (no device is asked), and one warning
/// per file that is not a readable WAV; such a file's length is 0, which
/// the router takes as "did not load".
pub fn sample_lengths(paths: &[String], assets_root: &Path) -> (Vec<u32>, Vec<String>) {
    let mut warnings = Vec::new();
    let lengths = paths
        .iter()
        .map(|rel| match Wav::read(&assets_root.join(rel)) {
            Ok(wav) => wav.length_ms(),
            Err(e) => {
                warnings.push(format!("{rel}: {e}"));
                0
            }
        })
        .collect();
    (lengths, warnings)
}

/// Where the listener of a tick is: the camera a frame of that tick would
/// be drawn with, or `None` for a tick nobody hears (it writes no record).
pub type Listener = Box<dyn FnMut(&BattleFrame) -> Option<Camera> + Send>;

/// A listener that never moves.
pub fn fixed(camera: Camera) -> Listener {
    Box::new(move |_| Some(camera))
}

/// What an [`AudioTap`] is made from.
pub struct TapSetup<'a> {
    /// The mod's `assets` folder, which the sample paths are under.
    pub assets_root: &'a Path,
    /// The scenario of the battle, for the header.
    pub scenario: Option<&'a Path>,
    /// The side that listens: its faction's sound set is heard, and its
    /// victory or defeat at the end.
    pub observer: Option<u8>,
    /// The size of the picture the listener's camera frames, in pixels.
    pub screen: (u32, u32),
    pub listener: Listener,
}

/// The sound of a battle with no window, tick by tick: a router with no
/// device, fed each tick's events as the session steps it
/// (`BattleSession::set_audio_tap`), writing the log.
pub struct AudioTap {
    router: EventRouter,
    samples: Vec<String>,
    sink: NullSink,
    listener: Listener,
    screen: Vec2,
    observer: Option<u8>,
    statics: Arc<FrameStatics>,
    frame: BattleFrame,
    log: LogWriter,
}

impl AudioTap {
    /// Picks the sound set as the window does, reads the samples' lengths
    /// and writes the header. An error when the game has no sound set.
    pub fn new(
        world: &BattleWorld,
        setup: TapSetup<'_>,
        mut log: LogWriter,
    ) -> anyhow::Result<Self> {
        let regs = world.registries().clone();
        let statics = Arc::new(FrameStatics::of(world));
        let mut frame = BattleFrame::new(regs.clone(), statics.clone());
        frame.capture_into(&world.view(), &statics, FrameDetail::default());
        let faction = audio::observer_faction(&frame, setup.observer);
        let Some(set) = audio::sound_set(&regs, faction.as_ref()) else {
            return Err(bad_argument(
                "--audio-log: the game has no sound set, so a battle makes no sound to log",
            ));
        };
        let mut router = EventRouter::new(set, &regs.units);
        let samples = router.sample_paths().to_vec();
        let (lengths, warnings) = sample_lengths(&samples, setup.assets_root);
        for w in warnings {
            eprintln!("audio: {w}");
        }
        router.set_durations(&lengths);
        log.header(&Header {
            scenario: setup.scenario,
            seed: world.setup().map(|s| s.seed),
            sound_set: Some(set.id.as_str()),
            device_open: false,
            fixed_frames: true,
            observer: setup.observer,
        });
        Ok(Self {
            router,
            samples,
            sink: NullSink::default(),
            listener: setup.listener,
            screen: Vec2::new(setup.screen.0 as f32, setup.screen.1 as f32),
            observer: setup.observer,
            statics,
            frame,
            log,
        })
    }

    /// Hears the tick the world has just stepped: `events` are that
    /// tick's.
    pub(crate) fn tick(&mut self, world: &BattleWorld, events: &[BattleEvent]) {
        self.frame
            .capture_into(&world.view(), &self.statics, FrameDetail::default());
        let Some(camera) = (self.listener)(&self.frame) else {
            return;
        };
        let tick = u64::from(self.frame.tick().0);
        let (input, regiments) = audio::listen(
            &self.frame,
            &camera,
            self.screen,
            tick * TICK_MS,
            self.observer,
        );
        let mut lines = self.log.frame(tick * FRAMES_PER_TICK, &self.samples);
        self.router
            .route_logged(&input, events, &regiments, &mut self.sink, &mut lines);
        // The null sink only records; keep it from growing forever.
        self.sink.plays.clear();
    }

    /// Ends the log; the number of records written.
    pub fn finish(self) -> io::Result<u64> {
        self.log.finish()
    }
}

/// The lines of a log that is kept in memory.
#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("the log's buffer is poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A battle to hear with no window and no renderer.
pub struct LogRun<'a> {
    pub scenario: &'a Path,
    /// The mod root: the samples are under its `assets` folder.
    pub content_root: &'a Path,
    pub regs: Arc<Registries>,
    /// Players handed to the engine AI at tick 1.
    pub ai: Vec<PlayerId>,
    pub threads: usize,
    /// The battle is stepped from tick 0 to this tick, or to its end.
    pub ticks: u32,
    pub observer: Option<u8>,
    pub screen: (u32, u32),
    pub listener: Listener,
}

/// Steps a scenario tick by tick under a listener and returns the sound
/// log's bytes: what `--audio-log` writes for the same battle and the same
/// listener. Nothing is drawn, so it needs no graphics adapter.
pub fn log_scenario(run: LogRun<'_>) -> anyhow::Result<Vec<u8>> {
    let mut session = start_battle(run.scenario, run.regs, run.threads, run.ai)?;
    let buffer = SharedBuf::default();
    let assets_root = run.content_root.join("assets");
    let tap = AudioTap::new(
        &session.world,
        TapSetup {
            assets_root: &assets_root,
            scenario: Some(run.scenario),
            observer: run.observer,
            screen: run.screen,
            listener: run.listener,
        },
        LogWriter::to(buffer.clone()),
    )?;
    session.set_audio_tap(tap);
    session.step_headless_to(Tick(run.ticks));
    if let Some(tap) = session.take_audio_tap() {
        tap.finish().context("writing the sound log")?;
    }
    let bytes = buffer
        .0
        .lock()
        .map_err(|_| anyhow::anyhow!("the log's buffer is poisoned"))?
        .clone();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use il_audio::{DropReason, SampleId};
    use il_core::RegimentId;
    use il_data::SoundEvent;

    const SCHEMA: &str = include_str!("../../../docs/schemas/audio-log.schema.json");

    fn lines(buffer: &SharedBuf) -> Vec<serde_json::Value> {
        let bytes = buffer.0.lock().unwrap().clone();
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}")))
            .collect()
    }

    #[test]
    fn every_kind_of_record_is_a_line_its_schema_accepts() {
        let buffer = SharedBuf::default();
        let mut log = LogWriter::to(buffer.clone());
        log.header(&Header {
            scenario: Some(Path::new("tests\\scenarios\\x.json5")),
            seed: Some(7),
            sound_set: Some("rome:battle"),
            device_open: false,
            fixed_frames: true,
            observer: Some(0),
        });
        log.header(&Header {
            scenario: None,
            seed: None,
            sound_set: Some("rome:battle"),
            device_open: true,
            fixed_frames: false,
            observer: None,
        });
        // What an application writes when it starts: no battle yet.
        log.header(&Header {
            scenario: None,
            seed: None,
            sound_set: None,
            device_open: false,
            fixed_frames: true,
            observer: None,
        });
        let tracks = vec!["music/campaign.wav".to_string()];
        let sets = vec!["rome:score".to_string()];
        let mut music = log.music(120, &tracks, &sets);
        music.record(&RouteDecision::Music {
            state: il_audio::MusicState::Campaign,
            set: 0,
            track: Some(il_audio::MusicTrack(0)),
            index: 0,
            crossfade_ms: 2500,
            gain: 0.8,
            next: false,
        });
        music.record(&RouteDecision::Music {
            state: il_audio::MusicState::Victory,
            set: 0,
            track: None,
            index: 0,
            crossfade_ms: 2500,
            gain: 0.8,
            next: true,
        });
        let samples = vec!["sounds/charge.wav".to_string()];
        let mut frame = log.frame(36, &samples);
        frame.record(&RouteDecision::Mix {
            tick: Tick(12),
            zoom: 12.0,
            near: 0.666_666_7,
            engaged: 480,
            effects_gain: 0.666_666_7,
            roar_gain: 0.16,
        });
        frame.record(&RouteDecision::Play {
            tick: Tick(12),
            event: SoundEvent::Charge,
            source: "Charge",
            regiment: Some(RegimentId(3)),
            pos: Some([241.5, 262.0]),
            sample: SampleId(0),
            variant: 0,
            gain: 0.712_345,
            pan: -0.18,
            length_ms: 600,
        });
        for reason in DropReason::ALL {
            frame.record(&RouteDecision::Drop {
                tick: Tick(12),
                event: SoundEvent::GeneralDied,
                source: "GeneralDied",
                regiment: None,
                pos: None,
                reason,
            });
        }
        assert_eq!(log.finish().unwrap(), 3 + 2 + 2 + 7);

        let lines = lines(&buffer);
        for line in &lines {
            let problems = il_data::schema::validate_free(SCHEMA, line);
            assert!(problems.is_empty(), "{line}: {problems:?}");
        }
        assert_eq!(lines[0]["record"], "header");
        assert_eq!(lines[0]["scenario"], "tests/scenarios/x.json5");
        assert_eq!(lines[0]["device"], "none");
        assert_eq!(lines[0]["frame_ms"], 1000.0 / 60.0);
        assert_eq!(lines[1]["device"], "default");
        assert!(lines[1]["frame_ms"].is_null() && lines[1]["observer"].is_null());
        assert!(lines[1].get("scenario").is_none() && lines[1].get("seed").is_none());
        assert!(lines[2]["sound_set"].is_null());
        assert_eq!(lines[0]["log_version"], 2);
        assert_eq!(
            lines[3],
            serde_json::json!({
                "record": "music", "frame": 120, "state": "campaign", "set": "rome:score",
                "track": "music/campaign.wav", "index": 0, "crossfade_ms": 2500, "gain": 0.8,
                "cause": "state",
            })
        );
        assert!(lines[4]["track"].is_null());
        assert_eq!(lines[4]["cause"], "next");
        let lines = &lines[3..];
        assert_eq!(lines[2]["near"], 0.667);
        assert_eq!(lines[3]["frame"], 36);
        assert_eq!(lines[3]["sample"], "sounds/charge.wav");
        assert_eq!(lines[3]["gain"], 0.712);
        assert_eq!(lines[3]["pos"]["x"], 241.5);
        let reasons: Vec<&str> = lines[4..]
            .iter()
            .map(|l| l["reason"].as_str().unwrap())
            .collect();
        assert_eq!(
            reasons,
            [
                "no_sample",
                "culled",
                "zoom",
                "interval",
                "event_voices",
                "set_voices",
                "frame_cap"
            ]
        );
    }

    #[test]
    fn the_record_field_comes_first_on_a_line() {
        let buffer = SharedBuf::default();
        let mut log = LogWriter::to(buffer.clone());
        log.frame(0, &[]).record(&RouteDecision::Mix {
            tick: Tick(0),
            zoom: 2.0,
            near: 0.0,
            engaged: 0,
            effects_gain: 0.0,
            roar_gain: 0.0,
        });
        let text = String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap();
        assert_eq!(
            text,
            "{\"record\":\"mix\",\"frame\":0,\"tick\":0,\"zoom\":2.0,\"near\":0.0,\"engaged\":0,\
             \"effects_gain\":0.0,\"roar_gain\":0.0}\n"
        );
    }

    /// A writer that fails after its first line.
    struct Full(u32);

    impl Write for Full {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::Error::other("disk full"));
            }
            if buf == b"\n" {
                self.0 -= 1;
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_write_that_fails_is_reported_at_the_end() {
        let mut log = LogWriter::to(Full(1));
        let mix = RouteDecision::Mix {
            tick: Tick(0),
            zoom: 2.0,
            near: 0.0,
            engaged: 0,
            effects_gain: 0.0,
            roar_gain: 0.0,
        };
        for _ in 0..3 {
            log.frame(0, &[]).record(&mix);
        }
        assert!(log.flush().is_err());
        let e = log.finish().expect_err("the error is kept");
        assert_eq!(e.to_string(), "disk full");
    }

    #[test]
    fn a_file_that_is_not_a_wav_has_length_zero_and_a_warning() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../game/assets");
        let (lengths, warnings) = sample_lengths(
            &[
                "sounds/charge.wav".to_string(),
                "sounds/no_such.wav".to_string(),
                "sprites/hastati.png".to_string(),
            ],
            &assets,
        );
        assert_eq!(lengths[0], 600);
        assert_eq!(&lengths[1..], [0, 0]);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[1].contains("not a RIFF/WAVE file"), "{warnings:?}");
    }
}
