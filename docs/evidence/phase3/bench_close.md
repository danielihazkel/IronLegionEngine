# Phase 3 close: the bench keys on the finished code (T3-080, 2026-12-07)

`il_cli bench` in a release build on the target machine (`machine.md`; Windows 11 Pro 10.0.26300 now, rustc 1.98.1,
Balanced power plan), 8 threads, at commit dfa8a83 plus the T3-080 tree (no sim change). Two sittings a few minutes
apart; the first also ran the 32,768 cap file. Milliseconds per tick.

| Key | Ticks | Recorded baseline (2026-09-10/11) tick mean | Sitting 1 mean / p95 / max | Sitting 2 mean / p95 / max |
|---|---|---|---|---|
| 2000 | 600 | 4.74 | 2.89 / 4.01 / 6.48 | 3.01 / 4.07 / 6.49 |
| 10000 | 600 | 14.04 | 12.87 / 19.89 / 31.24 | 12.83 / 19.96 / 30.85 |
| 20000 | 600 | 27.62 | 22.97 / 36.29 / 47.42 | 26.87 / 35.29 / 47.51 |
| perf_10k | 1200 | 13.43 | 15.90 / 21.19 / 27.75 | 14.46 / 20.15 / 25.10 |
| perf_20k | 6000 | 43.48 | 39.57 / 52.69 / 70.43 | 39.68 / 53.66 / 69.25 |
| cap_32768 (not a baseline key) | 3000 | 25.9 in `memory_32k.md` | 50.72 / 60.01 / 84.81, peak working set 53 MB | not run |

Stage means of the first sitting (the TDD budget table's Phase 3 columns), with the 20k fight's second sitting and
the recorded baseline beside it:

| Stage | Budget at 20k | 20k generated | 20k fight | 20k fight, sitting 2 | 20k fight, baseline `perf_20k` | 32k cap |
|---|---|---|---|---|---|---|
| 0 ApplyCommands | 0.2 | 0.01 | 0.01 | 0.01 | 0.01 | 0.01 |
| 1 Ai | 2.0 | 0.00 | 1.97 | 2.01 | 0.86 | 4.86 |
| 2 Formation | 2.0 | 0.99 | 0.95 | 0.93 | 1.07 | 1.35 |
| 3 RegimentMovement | 1.0 | 0.58 | 0.90 | 0.89 | 1.13 | 1.75 |
| 4 SoldierSteering | 8.0 | 6.68 | 8.04 | 7.98 | 8.83 | 13.42 |
| 5 Integrate | 0.5 | 0.38 | 0.48 | 0.47 | 0.60 | 0.60 |
| 6 SpatialGrid | 2.0 | 1.83 | 2.32 | 2.32 | 2.50 | 3.93 |
| 7 Collision | 8.0 | 5.02 | 7.12 | 7.05 | 7.74 | 10.02 |
| 8 Visibility | 1.0 | 0.03 | 0.10 | 0.10 | 0.11 | 0.14 |
| 9 Targeting | 4.0 | 1.44 | 3.42 | 3.41 | 3.79 | 2.23 |
| 10 Combat | 4.0 | 0.42 | 5.68 | 5.85 | 7.60 | 1.10 |
| 11 Projectiles | 3.0 | 0.01 | 0.03 | 0.03 | 0.04 | 0.02 |
| 12 Abilities | 0.5 | 0.02 | 0.02 | 0.02 | 0.02 | 0.03 |
| 13 Fatigue | 0.5 | 0.81 | 1.09 | 1.08 | 1.25 | 1.58 |
| 14 Morale | 1.0 | 1.82 | 2.74 | 2.84 | 2.93 | 3.69 |
| 15 Death | 1.0 | 0.43 | 1.38 | 1.39 | 1.49 | 0.92 |
| 16 BattleFlow | 0.3 | 0.00 | 0.04 | 0.04 | 0.04 | 0.06 |
| 17 EventsAndHash | 3.0 | 2.50 | 3.27 | 3.23 | 3.48 | 5.01 |
| **tick** | **50 (P3)** | **22.97** | **39.57** | **39.68** | **43.48** | **50.72** |

## What the sittings say

- **The 20k fight's tick holds on its mean** (39.6 and 39.7 ms over the whole battle against 50) and not on its
  p95 (52.7 and 53.7 ms; 70 ms max): the ticks of the late melee run over the period. The two sittings agree to
  0.3 %.
- **The clock.** `% Processor Performance` read 101, 108, 92 idle before the first sitting, 70, 113, 82 under the 20k
  generated run and 98, 111, 110 after it, far from the 47 % of the throttled afternoon of 2026-09-11 (`machine.md`).
  Even so, the stages no task touched since the baseline (Morale, Fatigue, Death, Events + Hash) read 1.6 to 2 times
  their recorded means on the 10000, 20000 and `perf_10k` keys and the same as recorded on 2000 and on `perf_20k`
  (whose baseline was taken on that throttled afternoon). The generated 20k run swung from 23.0 to 26.9 ms between
  the two sittings. So this evening's headless numbers on the large keys sit with the slow sittings of September,
  not with the morning ones (17.0 ms at 20k after T3-022), and they are not a recording to gate on.
- **The application reads a faster clock than the bench for the same fight.** With the sim on its own thread
  beside a window drawing several hundred frames a second, the tick over ticks 3,301 to 5,700 is 30.4 ms mean,
  39.7 p95, 54.0 max (`lod_20k_threaded_late.json`) and 30.1 / 39.3 / 48.8 over ticks 2,101 to 3,300
  (`lod_20k_threaded.json`), where the bench's whole-battle mean is 39.6. The likeliest reading is the power plan
  holding the cores at speed while a window keeps the machine busy; it was not tested (that would mean changing the
  owner's power settings).
- **`benches/baseline.json` was not re-recorded.** Its generated keys and `perf_10k` are the recording made after
  T3-021 on 2026-09-10 (Collision 11.5 ms at 20k; the file's last change is T3-024's `perf_20k` key), although
  `machine.md` reads as if a re-record after T3-022 had been made. Recording it this evening would have written
  slow-clock means for half the stages, which is what the September note refused to do. It is SAD §12 T-21: record
  every key in one sitting when the 20k generated run reads near 17 ms again.
- **The cap run** fills the cap with no crash at a 53 MB peak (52 MB on 2026-09-11). Its tick is 50.7 ms mean where
  that run read 25.9 ms (Steering 13.4 against 5.8, Collision 10.0 against 5.5, Stage 1 4.9 ms). The 20k fight does
  not show such a change between the two dates, so it is not the clock alone; it was not traced. The cap has no tick
  requirement (REQ-PERF-004, REQ-PERF-007).

## The late melee in the window

`il_app tests/scenarios/large/perf_20k.json5 --threads 8 --size 1920x1080 --perf-report … --from-tick 3300 --ticks 2400
--zoom-sweep 96,24,12,8,4,2 --stages` with T3-032's four assertions, all holding (exit 0): `lod_20k_threaded_late.json`.

| Zoom (px/m) | Tier | FPS mean | FPS low | FPS min | Drawn in the last frame |
|---|---|---|---|---|---|
| 96 | Detailed | 532 | 211 | 89 | 41 soldiers |
| 24 | Detailed | 484 | 194 | 91 | 1,264 soldiers |
| 12 | Reduced | 457 | 196 | 96 | 3,366 soldiers |
| 8 | Reduced | 407 | 197 | 89 | 8,043 soldiers |
| 4 | Aggregation | 402 | 190 | 88 | 4,492 soldiers, 57 blocks |
| 2 | Aggregation | 387 | 186 | 89 | 5,909 soldiers, 57 blocks |

Tick over those 2,400 ticks: 30.4 ms mean, 39.7 p95, 54.0 max.
