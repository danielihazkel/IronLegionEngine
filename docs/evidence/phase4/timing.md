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
