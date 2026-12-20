# 20,000 soldiers, measured again for the MVP (T5-071, 2026-12-20)

PRD §31's criterion 3 is "20,000 individual soldiers are simulated at 30 FPS or better". Phase 3 proved it on 2026-12-07 (`../phase3/lod_20k_threaded.json`). Since the middle of December this PC's `il_cli bench` has read about twice its recorded baseline whatever the code, so the owner decided (2026-12-19) that the audit measures the criterion again, on today's code and the same day on the commit that closed Phase 3: equally slow means the machine changed; today's code slower means a regression, to be fixed before the audit closes.

**The result: the criterion holds, and today's code is no slower than Phase 3's.**

The command of `docs/08` §5b, in release, on the target machine (Intel Core i9-7900X, GeForce GTX 1080 Ti on Vulkan, 1920 by 1080, vsync off, 8 simulation threads, the render thread and the simulation thread on), `perf_20k` (20,042 soldiers) from tick 2,100 for 1,200 ticks over six zooms:

```
cargo run --release -p il_app -- tests/scenarios/large/perf_20k.json5 --threads 8 --size 1920x1080 --perf-report docs/evidence/phase5/lod_20k_mvp.json --from-tick 2100 --ticks 1200 --zoom-sweep 96,24,12,8,4,2 --stages --assert "fps.mean >= 30" --assert "fps.low >= 30" --assert "fps.mean@<=4 >= 60" --assert "tick_ms.mean <= 50"
```

| Run, in the order made | Code | Tick ms: mean | p95 | max | Frames a second, mean, the slowest and fastest zoom | Lowest "low" |
|---|---|---|---|---|---|---|
| 1 | today (`04048c5`) | 24.4 | 37.9 | 48.3 | 407 to 529 | 195 |
| 2 | Phase 3's close (`22d116d`), in a second worktree | 27.4 | 38.4 | 49.9 | 470 to 554 | 203 |
| 3 | today | 26.4 | 38.7 | 50.8 | 406 to 533 | 194 |
| 4 | today, with the four thresholds: `lod_20k_mvp.json` | 31.1 | 44.1 | 54.5 | 392 to 545 | 180 |
| for comparison: 2026-12-07 | Phase 3's evidence | 30.1 | 39.3 | 48.8 | 405 to 507 | 176 |

Run 4's four assertions hold: `fps.mean >= 30` at 391.5, `fps.low >= 30` at 180.4, `fps.mean@<=4 >= 60` at 427.5, `tick_ms.mean <= 50` at 31.1. Thirty frames a second needs a tick of 50 ms or less at the simulation's 20 ticks a second with the renderer on its own thread; every run is well inside it.

**What it says.** The four runs of the day spread from 24 to 31 ms with nothing changed between them, and Phase 3's commit falls inside that spread; December's recorded figure does too. Phase 5 put nothing on the battle's tick. The slower `il_cli bench` readings of this PC (a 20,000-soldier tick of 32 ms against a recorded 16 ms, in the bench's synthetic grid, on every run) are therefore the machine's and not the code's, and they stay an open item of the owner's (`exit_audit.md`); the application's own measurement, which is what the criterion names, has not moved.
