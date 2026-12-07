# Phase 4: timing limits of the agent tools

The Done-whens that name a time (an observation under 50 ms, a plot under one second) are held on the target PC,
in release, by tests that are ignored at push time (owner's decision, 2026-12-07):

```
cargo test --release -p il_cli --test timing -- --ignored --nocapture
```

Each test writes its figures to `target/timing/`; the files beside this note are the recorded copies. The machine is
the one of `../phase3/machine.md` (Intel Core i9-7900X, 32 GB, GeForce GTX 1080 Ti, Windows 11 Pro, rustc 1.98.1,
eight sim threads).

## An observation of the 20k fight (T4-021), 2026-12-07

`observe_20k.json`. `tests/scenarios/large/perf_20k.json5` loaded over the play protocol with its script fed,
stepped until the first regiments engage (tick 1,792) and 1,500 ticks more (tick 3,292: 19,557 soldiers alive,
485 dead, 51 own regiments of which five are in melee at that tick, 48 enemy regiments in view). Forty requests of
each kind, each timed from the request line to the response line as a session prints it.

| Request | Mean | p95 | Max | Response |
|---|---|---|---|---|
| `observe { as: 0, detail: "regiments" }` | 3.26 ms | 3.50 ms | 3.52 ms | 32 kB |
| `observe { as: "debug", detail: "regiments" }` | 4.10 ms | 4.36 ms | 4.40 ms | 65 kB |
| `observe { as: 0, detail: "soldiers" }` (cap 2,000) | 8.92 ms | 9.31 ms | 9.43 ms | 196 kB |

The limit is 50 ms for the first two; the test fails over it. The third is recorded for the reader and has no
limit. A first sitting the same day, taken 300 ticks after first contact (one regiment engaged), gave 3.4 ms and
4.3 ms at most: the cost follows the number of regiments and soldiers, not the fighting.

## A plot of the 20k fight (T4-013), 2026-12-07

`plot_20k.json`. The same battle at the same moment (tick 3,292, the state hash of the observation timing's
session: 19,557 soldiers alive, 102 regiments with a living soldier), stepped in process by `il_cli::inspect::open`
on eight threads. Ten plots of each kind at the default 1,024 pixels (1,024 by 1,024 for this map), each timed from
the captured state to the PNG's bytes: the ground (every pixel's zone, river and height), every regiment, and the
encoding. Stepping to the tick is the simulation's time and is not in the figure.

| Plot | Mean | p95 | Max | PNG |
|---|---|---|---|---|
| `plot --at-tick 3292` | 115.6 ms | 137.7 ms | 137.7 ms | 162 kB |
| the same with `--fog` for side 0's player (99 of 102 regiments drawn) | 154.9 ms | 161.2 ms | 161.2 ms | 144 kB |

The limit is one second for both; the test fails over it. In the file, `response_bytes` is the PNG's size. The fog
costs a distance test per pixel against each of the viewer's regiments.
