//! Profiler overlay (T1-060, REQ-TOOL-003, SAD §9.3): per-stage tick time,
//! frame time, the two threads' frame rows (T3-030), entity counts. The numbers come from the app, which owns the
//! clock; this module only draws them.

use std::fmt::Display;

use egui::RichText;
use il_data::Locale;

use crate::widgets;

/// One stage's timings in milliseconds over the recent window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageStat {
    pub name: &'static str,
    pub last_ms: f32,
    pub mean_ms: f32,
    pub max_ms: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilerStats {
    /// One entry per sim stage, in schedule order.
    pub stages: Vec<StageStat>,
    pub tick_last_ms: f32,
    pub tick_mean_ms: f32,
    pub tick_max_ms: f32,
    /// Ticks that contributed to the means.
    pub ticks_sampled: u32,
    pub frame_ms: f32,
    pub fps: f32,
    pub soldiers: u32,
    pub regiments: u32,
    pub visible_soldiers: u32,
    /// Ticks stepped in the last frame (0 while paused).
    pub ticks_last_frame: u32,
    /// Wall seconds the accumulator is behind, as a fraction of a tick.
    pub accumulator_alpha: f32,
    /// T3-030: the main thread's frame build (to the hand-over) and the
    /// render side's frame time, presented rate and dropped jobs.
    pub build_ms: f32,
    pub render_ms: f32,
    pub render_fps: f32,
    pub frames_dropped: u64,
    /// The renderer runs on its own thread (else inline on the main thread).
    pub render_thread: bool,
    /// T3-031: the level-of-detail tier this frame drew at (localised) and
    /// the regiment blocks it drew.
    pub tier: String,
    pub blocks: u32,
    /// T3-032: the sim steps on its own thread (else on the main thread),
    /// and how old the shown tick's frame is.
    pub sim_thread: bool,
    pub frame_age_ms: f32,
}

/// Draws the overlay window. Returns nothing; the caller decides visibility.
pub fn profiler_overlay(ctx: &egui::Context, locale: &Locale, stats: &ProfilerStats) {
    widgets::window(
        ctx,
        "profiler",
        Some(("il.profiler.title", locale.get("il.profiler.title"))),
        |w| {
            w.default_pos(egui::pos2(8.0, 8.0))
                .default_width(360.0)
                .resizable(false)
        },
        |ui| {
            widgets::label(
                ui,
                "frame",
                Some("il.profiler.frame"),
                locale.fmt(
                    "il.profiler.frame",
                    &[
                        ("ms", &format!("{:.2}", stats.frame_ms) as &dyn Display),
                        ("fps", &format!("{:.0}", stats.fps)),
                        ("last", &format!("{:.2}", stats.tick_last_ms)),
                        ("mean", &format!("{:.2}", stats.tick_mean_ms)),
                        ("max", &format!("{:.2}", stats.tick_max_ms)),
                        ("ticks", &stats.ticks_sampled),
                    ],
                ),
            );
            widgets::label(
                ui,
                "render",
                Some("il.profiler.render"),
                locale.fmt(
                    "il.profiler.render",
                    &[
                        ("build", &format!("{:.2}", stats.build_ms) as &dyn Display),
                        (
                            "where",
                            &locale.get(if stats.render_thread {
                                "il.profiler.render_thread"
                            } else {
                                "il.profiler.render_main"
                            }),
                        ),
                        ("render", &format!("{:.2}", stats.render_ms)),
                        ("fps", &format!("{:.0}", stats.render_fps)),
                        ("dropped", &stats.frames_dropped),
                    ],
                ),
            );
            widgets::label(
                ui,
                "sim",
                Some("il.profiler.sim"),
                locale.fmt(
                    "il.profiler.sim",
                    &[
                        (
                            "where",
                            &locale.get(if stats.sim_thread {
                                "il.profiler.sim_thread"
                            } else {
                                "il.profiler.sim_main"
                            }) as &dyn Display,
                        ),
                        ("age", &format!("{:.1}", stats.frame_age_ms)),
                    ],
                ),
            );
            widgets::label(
                ui,
                "counts",
                Some("il.profiler.counts"),
                locale.fmt(
                    "il.profiler.counts",
                    &[
                        ("soldiers", &stats.soldiers as &dyn Display),
                        ("drawn", &stats.visible_soldiers),
                        ("regiments", &stats.regiments),
                        ("ticks", &stats.ticks_last_frame),
                        ("alpha", &format!("{:.2}", stats.accumulator_alpha)),
                        ("tier", &stats.tier),
                        ("blocks", &stats.blocks),
                    ],
                ),
            );
            ui.separator();
            egui::Grid::new("stages")
                .num_columns(4)
                .striped(true)
                .min_col_width(60.0)
                .show(ui, |ui| {
                    for name in ["stage", "last", "mean", "max"] {
                        widgets::strong_key(
                            ui,
                            locale,
                            &format!("col.{name}"),
                            &format!("il.profiler.{name}"),
                        );
                    }
                    ui.end_row();
                    for (i, s) in stats.stages.iter().enumerate() {
                        widgets::group(ui, format!("stage.{i}"), |ui| {
                            for (id, text) in [
                                ("name", format!("{i:>2} {}", s.name)),
                                ("last", format!("{:.3}", s.last_ms)),
                                ("mean", format!("{:.3}", s.mean_ms)),
                                ("max", format!("{:.3}", s.max_ms)),
                            ] {
                                widgets::label(ui, id, None, RichText::new(text).monospace());
                            }
                        });
                        ui.end_row();
                    }
                });
        },
    );
}
