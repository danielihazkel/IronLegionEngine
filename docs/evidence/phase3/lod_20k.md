# The 20k fight at every zoom tier (T3-031)

Owner's sweep on 2026-09-14, the target machine of `machine.md`, `cargo run --release -p il_app --
tests/scenarios/large/perf_20k.json5 --threads 8` (the render thread of T3-030 on, the Video tab's
thresholds at their defaults `z1` 24 / `z2` 8), during the melee. The frame rate is the profiler's
presented FPS; `profiler_20k.png` is the screenshot at zoom 2.0 (tick 2,116, 19,938 alive).

| Zoom (px/m) | Tier | FPS |
|---|---|---|
| 96 | Detailed | 60 |
| 24 | Detailed | 60 |
| 12 | Reduced | 60 |
| 8 | Reduced | 60 |
| 4 | Aggregation | 45 |
| 2 | Aggregation | 38 |

The screenshot at zoom 2.0 reads 26 frames presented per second at that moment, with the main thread's
frame at 60.3 ms holding two sim ticks, the sim tick 41.1 ms per tick (40.5 mean, 51.7 max over 60 ticks)
and the render thread at 1.2 ms per frame (94 blocks, 318 soldiers drawn). The render side is no longer
the limit: the sim tick runs on the main thread, and at 41 ms of every 50 ms it leaves the frame nine
milliseconds, and whenever a tick runs over 50 ms the accumulator steps two ticks in one frame. The
Done when's "at least 30 FPS at every zoom and at least 60 at strategic zoom" is therefore not met at the
two far zooms; the owner ticked the task on 2026-09-14 with the shortfall recorded here and in SAD §12
T-16, the sim thread being the next lever.

## With the sim thread (T3-032, 2026-12-07)

The same sweep made by a command, `il_app --perf-report` (T4-032, docs/08 §5b), on the same machine:
`lod_20k_threaded.json` beside this file. Ticks 2,101 to 3,300, 200 ticks a zoom, 1920x1080, vsync off (so the
rates are not capped at the display's 60), the camera aimed at the melee when each zoom begins.

| Zoom (px/m) | Tier | FPS mean | FPS low (slowest twentieth) | FPS min | Drawn in the last frame |
|---|---|---|---|---|---|
| 96 | Detailed | 507 | 199 | 91 | 61 soldiers |
| 24 | Detailed | 472 | 176 | 99 | 593 soldiers |
| 12 | Reduced | 459 | 202 | 92 | 3,015 soldiers |
| 8 | Reduced | 406 | 192 | 91 | 7,095 soldiers |
| 4 | Aggregation | 453 | 196 | 92 | 666 soldiers, 88 blocks |
| 2 | Aggregation | 449 | 203 | 93 | 1,278 soldiers, 91 blocks |

The tick over those 1,200 ticks: 30.1 ms mean, 39.3 ms p95, 48.8 ms max. The four assertions of T3-032 hold
(`fps.mean >= 30`, `fps.low >= 30`, `fps.mean@<=4 >= 60`, `tick_ms.mean <= 50`): the frame no longer waits
for the tick.

The late melee, measured at the Phase 3 audit (T3-080) because the whole-fight bench shows its ticks are the heavy
ones: `lod_20k_threaded_late.json`, ticks 3,301 to 5,700, 400 ticks a zoom, the same four assertions holding.
387 to 532 FPS mean and 186 to 211 FPS low across the six zooms; the tick 30.4 ms mean, 39.7 p95, 54.0 max
(`bench_close.md` has the table).
