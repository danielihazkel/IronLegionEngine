# The campaign map's frame rate (T5-050, REQ-UI-002)

The campaign map is drawn at 60 frames a second and more on the target
machine, on the flagship's map and on the 90 provinces of the generated
test campaign. These are the runs that hold it.

- **When and what:** 2026-12-17, commit `7313883` with T5-050's changes on
  it, `il_app` built in release.
- **The machine:** Intel(R) Core(TM) i9-7900X CPU @ 3.30GHz, 20 logical cores,
  Windows 11 Pro (26300); NVIDIA GeForce GTX 1080 Ti (vulkan).
- **The run:** a campaign has no tick, so the plan is counted in frames
  (Agent Interface Spec §7.3): 600 frames, 200 at each of three zooms, 1280
  by 800, drawn into a texture with no window and the adapter waited for
  after each frame. Each frame is built as a window's is: the map's
  triangles projected again, the names laid out by the interface.

```
cargo run --release -q -p il_app -- --perf-report target/perf/campaign_mediterranean.json --campaign rome:mediterranean --turn 20 --frames 600 --zoom-sweep 0.7,2,8 --offscreen --assert "fps.low >= 60"
cargo run --release -q -p il_app -- --perf-report target/perf/campaign_30.json --campaign c30:generated --mod tests/mods/campaign_30 --turn 12 --frames 600 --zoom-sweep 0.9,2,8 --offscreen --assert "fps.low >= 60"
```

`rome:mediterranean` at turn 20: 20 provinces, 27 armies, every army drawn.

| Zoom (px a map unit) | Frames | FPS mean | FPS low (p95) | FPS min | Build ms | Render ms | Triangles | Names |
|---|---|---|---|---|---|---|---|---|
| 0.7 | 200 | 1602 | 677 | 301 | 0.26 | 0.36 | 835 | 20 |
| 2.0 | 200 | 2506 | 1053 | 968 | 0.11 | 0.29 | 911 | 8 |
| 8.0 | 200 | 3973 | 3271 | 924 | 0.03 | 0.23 | 1269 | 0 |

`c30:generated` at turn 12: 90 provinces, 112 armies, every army drawn.

| Zoom (px a map unit) | Frames | FPS mean | FPS low (p95) | FPS min | Build ms | Render ms | Triangles | Names |
|---|---|---|---|---|---|---|---|---|
| 0.9 | 200 | 954 | 441 | 138 | 0.67 | 0.37 | 3136 | 88 |
| 2.0 | 200 | 2116 | 1799 | 806 | 0.18 | 0.29 | 3136 | 19 |
| 8.0 | 200 | 2870 | 2025 | 898 | 0.08 | 0.27 | 3136 | 1 |

Both commands exit 0 with `assert fps.low >= 60: 677.19, holds` and
`assert fps.low >= 60: 440.82, holds`: the slowest step's 95th-percentile
frame is the value held.

**What the numbers cover and what they do not.** The frames are drawn with
no window: nothing is presented, and the campaign's panels (T5-051) are not
on screen, since the application has no campaign screen until T5-052. The
margin is two orders of magnitude over the 60 asked for, so the panels and
a display's presentation fit inside it; the run in a window is repeated
when the campaign screen exists. The whole map is redrawn from its
polygons every frame (no mesh is kept on the graphics adapter), which is
what these times are of. The numbers of this machine say nothing about a
software adapter, where the command does not evaluate a frame threshold
(exit code 3).

## In a window, with the panels (T5-052)

The runs above draw the map alone into a texture. With the campaign
screen built, the same two maps were timed in a window of 1920 by 1080
with every panel drawn (the top bar, the province and army panels, the
turn log, the end-turn panel, the names), on the same machine on
2026-12-17, `il_app` built in release with T5-052's changes on `12fb57d`.

A script that waits a number of frames ends the run; two runs of 300 and
of 1,500 frames differ by 1,200 frames of the campaign screen and by
nothing else, so the difference of their wall times is those frames:

```
il_app --campaign rome:mediterranean --faction rome:rome --script wait_300.json5  --size 1920x1080
il_app --campaign rome:mediterranean --faction rome:rome --script wait_1500.json5 --size 1920x1080
```

| Map | Vertical sync | 300 frames | 1,500 frames | 1,200 frames in | Frames a second |
|---|---|---|---|---|---|
| `rome:mediterranean`, turn 0, as Rome | on (the default) | 7.13 s | 27.14 s | 20.00 s | 60, the display's rate |
| `rome:mediterranean`, turn 0, as Rome | off (`--settings` with `vsync: false`) | 2.51 s | 3.58 s | 1.06 s | about 1,130 |
| `c30:generated`, turn 0, as `c30:f01` | off | 2.67 s | 4.40 s | 1.74 s | about 690 |

A first pair with vertical sync on gave 19.07 s for the 1,200 frames (63 a
second; the two starts differed by a second). The campaign screen holds
the display's rate with room to spare; what limits it in a window is the
display. No report file is written by these runs: the figures are the
wall times above.
