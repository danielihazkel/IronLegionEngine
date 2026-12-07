//! Per-stage tick timings (T1-060, REQ-TOOL-003). Implements the sim's
//! `StageObserver` with the wall clock, which only the app may read. Since
//! T3-032 the observer lives with the session on the sim thread and ships
//! its numbers in each frame; the main thread's frame time is `FrameTimer`.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use il_sim_battle::{Stage, StageObserver};
use il_ui::{ProfilerStats, StageStat};

/// Ticks kept for the means and maxima.
const WINDOW_TICKS: usize = 60;

/// One tick's wall time, whole and by schedule stage, in milliseconds
/// (T4-032): what the performance report takes its percentiles from. The
/// window above keeps only sixty ticks and is smoothed for the eye.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TickSample {
    pub tick: u32,
    pub total_ms: f32,
    pub stages: [f32; Stage::COUNT],
}

pub struct Profiler {
    stage_start: Option<Instant>,
    tick_start: Option<Instant>,
    /// Stage durations of the tick in progress.
    current: [Duration; Stage::COUNT],
    /// Per-tick stage durations, newest last.
    ring: VecDeque<[f32; Stage::COUNT]>,
    tick_totals: VecDeque<f32>,
    /// A measured run keeps every tick (T4-032).
    recording: bool,
    recorded: Vec<(f32, [f32; Stage::COUNT])>,
}

impl Default for Profiler {
    fn default() -> Self {
        Self {
            stage_start: None,
            tick_start: None,
            current: [Duration::ZERO; Stage::COUNT],
            ring: VecDeque::with_capacity(WINDOW_TICKS),
            tick_totals: VecDeque::with_capacity(WINDOW_TICKS),
            recording: false,
            recorded: Vec::new(),
        }
    }
}

/// The main thread's smoothed frame time and the ticks its last frame
/// brought (T3-032: split from the stage observer).
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTimer {
    frame_ms: f32,
    ticks_last_frame: u32,
}

impl FrameTimer {
    /// Call once per frame with the frame's wall time.
    pub fn frame(&mut self, frame_seconds: f64, ticks: u32) {
        let ms = frame_seconds as f32 * 1000.0;
        self.frame_ms = if self.frame_ms == 0.0 {
            ms
        } else {
            self.frame_ms * 0.9 + ms * 0.1
        };
        self.ticks_last_frame = ticks;
    }

    /// Writes the frame rows into the sim's stats.
    pub fn fill(&self, stats: &mut ProfilerStats) {
        stats.frame_ms = self.frame_ms;
        stats.fps = if self.frame_ms > 0.0 {
            1000.0 / self.frame_ms
        } else {
            0.0
        };
        stats.ticks_last_frame = self.ticks_last_frame;
    }
}

impl Profiler {
    /// From now on every tick's timing is kept until it is drained.
    pub fn record_every_tick(&mut self) {
        self.recording = true;
    }

    /// Moves the ticks timed since the last call into `into`; they are the
    /// ticks that ended at `last_tick`, in order.
    pub fn drain_recorded(&mut self, last_tick: u32, into: &mut Vec<TickSample>) {
        let n = self.recorded.len() as u32;
        for (k, (total_ms, stages)) in self.recorded.drain(..).enumerate() {
            into.push(TickSample {
                tick: (last_tick + 1 + k as u32).saturating_sub(n),
                total_ms,
                stages,
            });
        }
    }

    /// The stage rows and tick totals over the window.
    pub fn stats(&self) -> ProfilerStats {
        let n = self.ring.len().max(1) as f32;
        let stages = Stage::ALL
            .iter()
            .map(|stage| {
                let i = stage.index();
                let last = self.ring.back().map_or(0.0, |t| t[i]);
                let mean = self.ring.iter().map(|t| t[i]).sum::<f32>() / n;
                let max = self.ring.iter().map(|t| t[i]).fold(0.0, f32::max);
                StageStat {
                    name: stage.name(),
                    last_ms: last,
                    mean_ms: mean,
                    max_ms: max,
                }
            })
            .collect();
        ProfilerStats {
            stages,
            tick_last_ms: self.tick_totals.back().copied().unwrap_or(0.0),
            tick_mean_ms: self.tick_totals.iter().sum::<f32>() / n,
            tick_max_ms: self.tick_totals.iter().copied().fold(0.0, f32::max),
            ticks_sampled: self.ring.len() as u32,
            ..ProfilerStats::default()
        }
    }
}

impl StageObserver for Profiler {
    fn begin(&mut self, stage: Stage) {
        let now = Instant::now();
        if stage == Stage::ALL[0] {
            self.tick_start = Some(now);
            self.current = [Duration::ZERO; Stage::COUNT];
        }
        self.stage_start = Some(now);
    }

    fn end(&mut self, stage: Stage) {
        let now = Instant::now();
        if let Some(start) = self.stage_start.take() {
            self.current[stage.index()] = now.duration_since(start);
        }
        if stage == Stage::ALL[Stage::COUNT - 1] {
            let ms = self.current.map(|d| d.as_secs_f32() * 1000.0);
            if self.ring.len() == WINDOW_TICKS {
                self.ring.pop_front();
                self.tick_totals.pop_front();
            }
            self.ring.push_back(ms);
            let total = self
                .tick_start
                .take()
                .map_or(0.0, |s| now.duration_since(s).as_secs_f32() * 1000.0);
            self.tick_totals.push_back(total);
            if self.recording {
                self.recorded.push((total, ms));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observer_accumulates_a_tick_and_keeps_a_window() {
        let mut p = Profiler::default();
        for _ in 0..(WINDOW_TICKS + 5) {
            for stage in Stage::ALL {
                p.begin(stage);
                p.end(stage);
            }
        }
        let stats = p.stats();
        assert_eq!(stats.ticks_sampled, WINDOW_TICKS as u32);
        assert_eq!(stats.stages.len(), Stage::COUNT);
        assert_eq!(stats.stages[0].name, "ApplyCommands");
        assert_eq!(stats.stages[17].name, "EventsAndHash");
        assert!(stats.tick_mean_ms >= 0.0);
        let mut t = FrameTimer::default();
        t.frame(0.016, 1);
        let mut s = p.stats();
        t.fill(&mut s);
        assert!((s.frame_ms - 16.0).abs() < 0.01);
        assert_eq!(s.ticks_last_frame, 1);
        // T3-030: the render rows are the app's to fill from the host.
        assert!(!s.render_thread && s.build_ms == 0.0 && s.frames_dropped == 0);
    }

    #[test]
    fn a_measured_run_keeps_every_tick_with_its_number() {
        let mut p = Profiler::default();
        let tick = |p: &mut Profiler| {
            for stage in Stage::ALL {
                p.begin(stage);
                p.end(stage);
            }
        };
        tick(&mut p);
        let mut out = Vec::new();
        p.drain_recorded(1, &mut out);
        assert!(out.is_empty(), "nothing is kept until asked");
        p.record_every_tick();
        for _ in 0..(WINDOW_TICKS + 3) {
            tick(&mut p);
        }
        // The world stands at tick 64 after those 63 ticks and the first.
        p.drain_recorded(64, &mut out);
        assert_eq!(out.len(), WINDOW_TICKS + 3, "more than the window holds");
        assert_eq!((out[0].tick, out[out.len() - 1].tick), (2, 64));
        assert!(out.iter().all(|s| s.total_ms >= s.stages[0]));
        tick(&mut p);
        p.drain_recorded(65, &mut out);
        assert_eq!(out.last().unwrap().tick, 65);
        assert_eq!(out.len(), WINDOW_TICKS + 4);
    }
}
