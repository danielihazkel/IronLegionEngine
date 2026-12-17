//! The render thread (T3-030, REQ-RNDR-007; SAD §8, TDD §10.1 Threading).
//!
//! The main thread builds everything a frame draws (the sprite and line
//! scenes, the tessellated UI, the camera) and hands it over as one owned
//! [`FrameJob`]. The thread owns the `Renderer` (device, surface, buffers,
//! present) and never touches the sim. The hand-over is a one-slot mailbox:
//! a job still waiting when the next arrives is replaced and counted as a
//! dropped frame, so the accumulator never waits on the GPU. The main thread
//! paces itself by waiting until the job was picked up, at most one display
//! period (`RenderHost::wait_taken`). `RenderHost::Direct` runs the same
//! `render_job` inline for `--single-thread-render`, so toggling the flag
//! changes nothing but the profiler rows.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Instant;

use il_data::SpriteSet;

use crate::atlas::{AtlasError, MaskImage, Rgba8Image, atlas_path, mask_path};
use crate::camera::Camera;
use crate::egui_pass::EguiPaint;
use crate::lines::LineScene;
use crate::offscreen::AdapterDesc;
use crate::renderer::{ClearColour, RenderError, Renderer};
use crate::sprite::SpriteScene;
use crate::terrain::TerrainMesh;

/// One frame of tessellated egui output, owned so it can cross the thread
/// (the mirror of [`EguiPaint`], which borrows).
pub struct UiFrame {
    pub textures_delta: egui::TexturesDelta,
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub pixels_per_point: f32,
}

impl<'a> From<&'a mut UiFrame> for EguiPaint<'a> {
    fn from(ui: &'a mut UiFrame) -> Self {
        EguiPaint {
            textures_delta: &mut ui.textures_delta,
            primitives: &ui.primitives,
            pixels_per_point: ui.pixels_per_point,
        }
    }
}

/// A sprite sheet decoded on the main thread, uploaded where the device
/// lives. Ids are assigned in submission order.
pub struct AtlasUpload {
    pub set: SpriteSet,
    pub image: Rgba8Image,
    /// The sheet's team mask, when its set names one (T4-044).
    pub mask: Option<MaskImage>,
}

impl AtlasUpload {
    /// Decodes a sprite set's sheet, and its mask when it names one.
    pub fn load(set: &SpriteSet, assets_root: &std::path::Path) -> Result<Self, AtlasError> {
        let image = Rgba8Image::load_png(&atlas_path(set, assets_root))?;
        let mask = match mask_path(set, assets_root) {
            Some(path) => Some(MaskImage::load_png(&path)?),
            None => None,
        };
        Ok(Self {
            set: set.clone(),
            image,
            mask,
        })
    }
}

/// Everything one frame needs, owned. The render snapshot itself stays on
/// the main thread: the scene is built there, so the thread never reads it.
pub struct FrameJob {
    pub sprites: SpriteScene,
    pub lines: LineScene,
    /// Filled triangles under the sprites and the lines, and over the
    /// lines (T5-050: the campaign map and its markers); empty in a battle.
    pub fills: crate::polygons::PolygonScene,
    pub overlay: crate::polygons::PolygonScene,
    pub ui: Option<UiFrame>,
    /// Camera for the terrain pass; `None` skips the terrain.
    pub camera: Option<Camera>,
    pub clear: ClearColour,
    /// The window's new inner size, applied before the frame.
    pub resize: Option<(u32, u32)>,
    pub vsync: Option<bool>,
    /// A battle's terrain, uploaded once (set when a battle starts).
    pub terrain: Option<Arc<TerrainMesh>>,
    pub clear_terrain: bool,
    /// Sprite sheets to upload before the frame, in id order.
    pub atlases: Vec<AtlasUpload>,
    /// The caller's mark on this frame, handed back in its [`FrameSample`]
    /// (T4-032: the zoom step a measured frame belongs to; 0 otherwise).
    pub tag: u32,
    /// The weather's tint over the field (T5-030); none by default.
    pub tint: crate::colours::FieldTint,
}

impl Default for FrameJob {
    fn default() -> Self {
        Self {
            sprites: SpriteScene::default(),
            lines: LineScene::default(),
            fills: crate::polygons::PolygonScene::default(),
            overlay: crate::polygons::PolygonScene::default(),
            ui: None,
            camera: None,
            clear: ClearColour::FIELD,
            resize: None,
            vsync: None,
            terrain: None,
            clear_terrain: false,
            atlases: Vec::new(),
            tag: 0,
            tint: crate::colours::FieldTint::NONE,
        }
    }
}

impl Drop for UiFrame {
    /// A frame that is never painted (the last one in the mailbox when the
    /// window closes) gives its texture updates up on purpose.
    fn drop(&mut self) {
        self.textures_delta.clear();
    }
}

impl FrameJob {
    /// Takes over what a replaced job carried that is not a picture but a
    /// one-time change to the renderer (T4-032): the UI's texture updates,
    /// a resize, a vsync switch, the terrain and the sprite sheets. A frame
    /// may be dropped; a font atlas update or a battle's terrain may not.
    /// `older` was submitted first, so its changes apply first.
    pub fn inherit(&mut self, older: &mut FrameJob) {
        if let Some(mut old_ui) = older.ui.take() {
            let mut delta = std::mem::take(&mut old_ui.textures_delta);
            match self.ui.as_mut() {
                Some(ui) => {
                    delta.append(std::mem::take(&mut ui.textures_delta));
                    ui.textures_delta = delta;
                }
                // Nothing to paint, but the textures still change.
                None => {
                    self.ui = Some(UiFrame {
                        textures_delta: delta,
                        primitives: Vec::new(),
                        pixels_per_point: old_ui.pixels_per_point,
                    });
                }
            }
        }
        self.resize = self.resize.or(older.resize.take());
        self.vsync = self.vsync.or(older.vsync.take());
        // The newer job's clear comes after the older job's terrain.
        if !self.clear_terrain {
            self.clear_terrain = older.clear_terrain;
            self.terrain = self.terrain.take().or(older.terrain.take());
        }
        older.atlases.append(&mut self.atlases);
        std::mem::swap(&mut self.atlases, &mut older.atlases);
    }

    /// Empties the job for reuse, keeping the vectors' capacity.
    pub fn clear(&mut self) {
        self.sprites.clear();
        self.lines.clear();
        self.fills.clear();
        self.overlay.clear();
        self.ui = None;
        self.camera = None;
        self.resize = None;
        self.vsync = None;
        self.terrain = None;
        self.clear_terrain = false;
        self.atlases.clear();
        self.tag = 0;
    }
}

/// The renderer's account of one frame it was handed, kept while sampling
/// is on (T4-032, the performance report): the smoothed [`RenderStats`]
/// hold no samples, so nothing else can give a 95th percentile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSample {
    /// The job's `tag`.
    pub tag: u32,
    /// When the frame was done (after the present, in a window).
    pub at: Instant,
    /// Wall time of the `render_job`, milliseconds.
    pub render_ms: f32,
    /// False when the surface gave no frame to draw into (it was outdated,
    /// timed out, or the window is hidden) and nothing was presented.
    pub drawn: bool,
}

/// The samples since the last take; filled only while `on`.
#[derive(Default)]
struct SampleLog {
    on: bool,
    samples: Vec<FrameSample>,
}

type Samples = Arc<Mutex<SampleLog>>;

fn note_sample(samples: &Samples, sample: FrameSample) {
    let mut log = samples.lock().unwrap_or_else(|e| e.into_inner());
    if log.on {
        log.samples.push(sample);
    }
}

/// What the profiler shows for the render side.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderStats {
    /// Smoothed wall time of one `render_job` (acquire, upload, submit,
    /// present), milliseconds.
    pub render_ms: f32,
    pub last_ms: f32,
    /// Frames rendered since the start.
    pub presented: u64,
    /// Jobs replaced before they were rendered.
    pub dropped: u64,
    /// Smoothed presented frames per second.
    pub fps: f32,
    /// A fatal error on the render side; nothing renders after it.
    pub error: Option<String>,
}

impl RenderStats {
    fn record(&mut self, ms: f32, now: Instant, last: &mut Option<Instant>, dropped: u64) {
        self.last_ms = ms;
        self.render_ms = if self.presented == 0 {
            ms
        } else {
            self.render_ms * 0.9 + ms * 0.1
        };
        if let Some(prev) = *last {
            let dt = now.duration_since(prev).as_secs_f32();
            if dt > 0.0 {
                let fps = 1.0 / dt;
                self.fps = if self.presented <= 1 {
                    fps
                } else {
                    self.fps * 0.9 + fps * 0.1
                };
            }
        }
        *last = Some(now);
        self.presented += 1;
        self.dropped = dropped;
    }
}

struct SlotState<T> {
    pending: Option<T>,
    spent: Option<T>,
    quit: bool,
    dropped: u64,
}

/// The one-slot mailbox between the two threads.
struct JobSlot<T> {
    state: Mutex<SlotState<T>>,
    changed: Condvar,
}

impl<T> JobSlot<T> {
    fn new() -> Self {
        Self {
            state: Mutex::new(SlotState {
                pending: None,
                spent: None,
                quit: false,
                dropped: 0,
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SlotState<T>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts a job in the slot, replacing (and returning) one still waiting.
    /// `inherit(new, old)` runs under the lock, before the consumer can
    /// take the new job.
    fn put(&self, mut job: T, inherit: impl FnOnce(&mut T, &mut T)) -> Option<T> {
        let mut s = self.lock();
        let mut old = s.pending.take();
        if let Some(old) = old.as_mut() {
            inherit(&mut job, old);
            s.dropped += 1;
        }
        s.pending = Some(job);
        self.changed.notify_all();
        old
    }

    /// Waits for a job; `None` once `quit` was called.
    fn take_blocking(&self) -> Option<T> {
        let mut s = self.lock();
        loop {
            if s.quit {
                return None;
            }
            if let Some(job) = s.pending.take() {
                self.changed.notify_all();
                return Some(job);
            }
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Waits until the slot is empty (the consumer took the job) or the
    /// deadline passes; true when it was taken in time.
    fn wait_empty(&self, deadline: Instant) -> bool {
        let mut s = self.lock();
        loop {
            if s.pending.is_none() || s.quit {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            s = self
                .changed
                .wait_timeout(s, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn recycle_put(&self, job: T) {
        self.lock().spent = Some(job);
    }

    fn recycle_take(&self) -> Option<T> {
        self.lock().spent.take()
    }

    fn dropped(&self) -> u64 {
        self.lock().dropped
    }

    fn quit(&self) {
        self.lock().quit = true;
        self.changed.notify_all();
    }
}

/// The thread that owns the `Renderer`. The renderer is created on the
/// main thread (winit hands out the window handle nowhere else on Windows)
/// and moved here; the surface, device and buffers then live and die on
/// this thread.
pub struct RenderThread {
    slot: Arc<JobSlot<FrameJob>>,
    stats: Arc<Mutex<RenderStats>>,
    samples: Samples,
    adapter: AdapterDesc,
    handle: Option<JoinHandle<()>>,
}

impl RenderThread {
    /// Spawns the thread and moves the renderer onto it.
    pub fn spawn(mut renderer: Renderer) -> Result<Self, RenderError> {
        let slot = Arc::new(JobSlot::<FrameJob>::new());
        let stats = Arc::new(Mutex::new(RenderStats::default()));
        let samples = Samples::default();
        let adapter = renderer.adapter().clone();
        let worker_slot = slot.clone();
        let worker_stats = stats.clone();
        let worker_samples = samples.clone();
        let handle = std::thread::Builder::new()
            .name("il_render".to_string())
            .spawn(move || {
                let mut last_present = None;
                while let Some(mut job) = worker_slot.take_blocking() {
                    let tag = job.tag;
                    let start = Instant::now();
                    let result = renderer.render_job(&mut job);
                    let now = Instant::now();
                    let ms = now.duration_since(start).as_secs_f32() * 1000.0;
                    note_sample(
                        &worker_samples,
                        FrameSample {
                            tag,
                            at: now,
                            render_ms: ms,
                            drawn: matches!(result, Ok(true)),
                        },
                    );
                    {
                        let mut s = worker_stats.lock().unwrap_or_else(|e| e.into_inner());
                        // A frame the surface skipped was not presented.
                        if !matches!(result, Ok(false)) {
                            s.record(ms, now, &mut last_present, worker_slot.dropped());
                        }
                        if let Err(e) = result {
                            s.error = Some(e.to_string());
                            break;
                        }
                    }
                    job.clear();
                    worker_slot.recycle_put(job);
                }
            })
            .map_err(|_| RenderError::ThreadStopped)?;
        Ok(Self {
            slot,
            stats,
            samples,
            adapter,
            handle: Some(handle),
        })
    }

    pub fn submit(&self, job: FrameJob) {
        if let Some(mut replaced) = self.slot.put(job, FrameJob::inherit) {
            replaced.clear();
            self.slot.recycle_put(replaced);
        }
    }

    pub fn wait_taken(&self, deadline: Instant) -> bool {
        self.slot.wait_empty(deadline)
    }

    pub fn recycle(&self) -> Option<FrameJob> {
        self.slot.recycle_take()
    }

    pub fn stats(&self) -> RenderStats {
        let mut s = self.stats.lock().unwrap_or_else(|e| e.into_inner()).clone();
        s.dropped = self.slot.dropped();
        s
    }
}

impl Drop for RenderThread {
    fn drop(&mut self) {
        self.slot.quit();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// The single-thread mode's state: the renderer and the stats the thread
/// would otherwise keep.
pub struct DirectHost {
    renderer: Renderer,
    stats: RenderStats,
    samples: Samples,
    last_present: Option<Instant>,
    spare: Option<FrameJob>,
    /// A frame handed over by [`RenderHost::hold`] and not drawn: the next
    /// frame takes over its one-time changes.
    held: Option<FrameJob>,
}

/// Where the frames go: the render thread, or the renderer inline on the
/// calling thread (`--single-thread-render`).
pub enum RenderHost {
    Direct(Box<DirectHost>),
    Thread(RenderThread),
}

impl RenderHost {
    /// Creates the renderer on the calling (main) thread, then either keeps
    /// it here or moves it onto the render thread.
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
        single_thread: bool,
    ) -> Result<Self, RenderError> {
        let renderer = Renderer::new(target, width, height)?;
        if single_thread {
            Ok(Self::Direct(Box::new(DirectHost {
                renderer,
                stats: RenderStats::default(),
                samples: Samples::default(),
                last_present: None,
                spare: None,
                held: None,
            })))
        } else {
            Ok(Self::Thread(RenderThread::spawn(renderer)?))
        }
    }

    /// A host with no window (T4-031): the frames are drawn inline into
    /// the texture of an offscreen `renderer`, read with
    /// [`read_back`](Self::read_back).
    pub fn offscreen(renderer: Renderer) -> Self {
        Self::Direct(Box::new(DirectHost {
            renderer,
            stats: RenderStats::default(),
            samples: Samples::default(),
            last_present: None,
            spare: None,
            held: None,
        }))
    }

    /// The last frame of an offscreen host, finished and copied out.
    /// `RenderError::NotOffscreen` for a window's host.
    pub fn read_back(&self) -> Result<crate::Rgba8Image, RenderError> {
        match self {
            Self::Direct(d) => {
                d.renderer.finish()?;
                d.renderer.read_back()
            }
            Self::Thread(_) => Err(RenderError::NotOffscreen),
        }
    }

    pub fn is_threaded(&self) -> bool {
        matches!(self, Self::Thread(_))
    }

    /// Hands the frame over (or renders it now in the direct mode).
    pub fn submit(&mut self, mut job: FrameJob) {
        match self {
            Self::Direct(d) => {
                if d.stats.error.is_some() {
                    return;
                }
                if let Some(mut older) = d.held.take() {
                    job.inherit(&mut older);
                }
                let tag = job.tag;
                let start = Instant::now();
                let result = d.renderer.render_job(&mut job);
                let now = Instant::now();
                let ms = now.duration_since(start).as_secs_f32() * 1000.0;
                note_sample(
                    &d.samples,
                    FrameSample {
                        tag,
                        at: now,
                        render_ms: ms,
                        drawn: matches!(result, Ok(true)),
                    },
                );
                if !matches!(result, Ok(false)) {
                    d.stats.record(ms, now, &mut d.last_present, 0);
                }
                if let Err(e) = result {
                    d.stats.error = Some(e.to_string());
                }
                job.clear();
                d.spare = Some(job);
            }
            Self::Thread(t) => t.submit(job),
        }
    }

    /// Takes a frame nobody will look at (T4-031): the direct host does not
    /// draw it, and the next frame submitted takes over its one-time changes
    /// (texture updates, a resize, the terrain, the sheets) as it does from a
    /// frame the render thread dropped. A scripted run without a window
    /// draws only the frames it captures. The render thread draws it.
    pub fn hold(&mut self, mut job: FrameJob) {
        match self {
            Self::Direct(d) => {
                if let Some(mut older) = d.held.take() {
                    job.inherit(&mut older);
                }
                d.held = Some(job);
            }
            Self::Thread(t) => t.submit(job),
        }
    }

    /// Waits until the last job was picked up, at most until `deadline`;
    /// true when it was (always, in the direct mode).
    pub fn wait_taken(&self, deadline: Instant) -> bool {
        match self {
            Self::Direct(_) => true,
            Self::Thread(t) => t.wait_taken(deadline),
        }
    }

    /// A spent job whose buffers can be reused.
    pub fn recycle(&mut self) -> Option<FrameJob> {
        match self {
            Self::Direct(d) => d.spare.take(),
            Self::Thread(t) => t.recycle(),
        }
    }

    pub fn stats(&self) -> RenderStats {
        match self {
            Self::Direct(d) => d.stats.clone(),
            Self::Thread(t) => t.stats(),
        }
    }

    /// The adapter the renderer runs on.
    pub fn adapter(&self) -> &AdapterDesc {
        match self {
            Self::Direct(d) => d.renderer.adapter(),
            Self::Thread(t) => &t.adapter,
        }
    }

    fn samples(&self) -> &Samples {
        match self {
            Self::Direct(d) => &d.samples,
            Self::Thread(t) => &t.samples,
        }
    }

    /// Starts or stops keeping a [`FrameSample`] per frame (T4-032). Off
    /// by default: a window that is not being measured keeps nothing.
    pub fn set_sampling(&self, on: bool) {
        let mut log = self.samples().lock().unwrap_or_else(|e| e.into_inner());
        log.on = on;
        if !on {
            log.samples.clear();
        }
    }

    /// Moves the samples taken since the last call onto the end of `into`,
    /// in the order the frames were finished.
    pub fn take_samples(&self, into: &mut Vec<FrameSample>) {
        let mut log = self.samples().lock().unwrap_or_else(|e| e.into_inner());
        into.append(&mut log.samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn put_replaces_a_waiting_job_and_counts_it() {
        let slot = JobSlot::new();
        assert!(slot.put(1, |_, _| {}).is_none());
        // The newer job takes over what the replaced one carried.
        assert_eq!(slot.put(20, |new, old| *new += *old), Some(1));
        assert_eq!(slot.put(2, |new, old| *new += *old), Some(21));
        assert_eq!(slot.dropped(), 2);
        assert_eq!(slot.take_blocking(), Some(23));
        assert!(slot.wait_empty(Instant::now()), "nothing pending");
    }

    #[test]
    fn wait_empty_returns_when_taken_and_false_at_the_deadline() {
        let slot = Arc::new(JobSlot::new());
        slot.put(7, |_, _| {});
        let start = Instant::now();
        assert!(!slot.wait_empty(start + Duration::from_millis(20)));
        assert!(start.elapsed() >= Duration::from_millis(20));
        let consumer = {
            let slot = slot.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                slot.take_blocking()
            })
        };
        assert!(slot.wait_empty(Instant::now() + Duration::from_secs(5)));
        assert_eq!(consumer.join().unwrap(), Some(7));
    }

    #[test]
    fn quit_wakes_a_blocked_taker_and_recycle_returns_the_spent_job() {
        let slot = Arc::new(JobSlot::<u8>::new());
        let taker = {
            let slot = slot.clone();
            std::thread::spawn(move || slot.take_blocking())
        };
        std::thread::sleep(Duration::from_millis(20));
        slot.quit();
        assert_eq!(taker.join().unwrap(), None);
        assert!(slot.recycle_take().is_none());
        slot.recycle_put(9);
        assert_eq!(slot.recycle_take(), Some(9));
        assert!(slot.recycle_take().is_none());
    }

    #[test]
    fn stats_smooth_the_render_time_and_count_frames() {
        let mut s = RenderStats::default();
        let mut last = None;
        let t0 = Instant::now();
        s.record(4.0, t0, &mut last, 0);
        assert_eq!(s.render_ms, 4.0);
        assert_eq!(s.presented, 1);
        assert_eq!(s.fps, 0.0, "one frame gives no interval");
        s.record(8.0, t0 + Duration::from_millis(10), &mut last, 3);
        assert!((s.render_ms - 4.4).abs() < 1e-5);
        assert_eq!(s.presented, 2);
        assert_eq!(s.dropped, 3);
        assert!((s.fps - 100.0).abs() < 1.0);
        let mut job = FrameJob {
            clear_terrain: true,
            resize: Some((3, 4)),
            tag: 5,
            ..FrameJob::default()
        };
        job.clear();
        assert!(!job.clear_terrain && job.resize.is_none() && job.tag == 0);
    }

    /// A dropped frame loses its picture, never a change to the renderer.
    #[test]
    fn a_replaced_job_hands_its_one_time_changes_on() {
        let delta = |id: u64| {
            let mut d = egui::TexturesDelta::default();
            d.free(egui::TextureId::User(id));
            d
        };
        let ui = |id: u64| UiFrame {
            textures_delta: delta(id),
            primitives: Vec::new(),
            pixels_per_point: 2.0,
        };
        let mut older = FrameJob {
            ui: Some(ui(1)),
            resize: Some((3, 4)),
            vsync: Some(false),
            clear_terrain: true,
            tag: 1,
            ..FrameJob::default()
        };
        let mut newer = FrameJob {
            ui: Some(ui(2)),
            resize: Some((5, 6)),
            tag: 2,
            ..FrameJob::default()
        };
        newer.inherit(&mut older);
        assert!(older.ui.is_none(), "taken, so nothing is dropped unapplied");
        let freed = &newer.ui.as_ref().unwrap().textures_delta.free;
        assert_eq!(freed.len(), 2, "both frames' texture updates");
        assert_eq!(newer.resize, Some((5, 6)), "the newer size wins");
        assert_eq!(newer.vsync, Some(false));
        assert!(newer.clear_terrain);
        assert_eq!(newer.tag, 2, "the mark is the frame's own");

        // A job with no UI of its own still carries the updates.
        let mut older = FrameJob {
            ui: Some(ui(3)),
            ..FrameJob::default()
        };
        let mut bare = FrameJob::default();
        bare.inherit(&mut older);
        let carried = bare.ui.as_ref().unwrap();
        assert!(carried.primitives.is_empty() && carried.textures_delta.free.len() == 1);
        assert_eq!(carried.pixels_per_point, 2.0);
        // A never-painted frame drops without complaint.
        drop(bare);
        drop(ui(9));
    }

    #[test]
    fn samples_are_kept_only_while_sampling_is_on() {
        let samples = Samples::default();
        let sample = |tag| FrameSample {
            tag,
            at: Instant::now(),
            render_ms: 1.0,
            drawn: true,
        };
        note_sample(&samples, sample(1));
        assert!(samples.lock().unwrap().samples.is_empty(), "off by default");
        samples.lock().unwrap().on = true;
        note_sample(&samples, sample(2));
        note_sample(&samples, sample(3));
        let tags: Vec<u32> = samples
            .lock()
            .unwrap()
            .samples
            .iter()
            .map(|s| s.tag)
            .collect();
        assert_eq!(tags, [2, 3]);
    }
}
