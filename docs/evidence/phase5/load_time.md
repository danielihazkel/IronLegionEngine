# The load of a campaign's battle (T5-054, REQ-PERF-006)

A battle of the campaign stands in Deployment well inside the ten seconds
the requirement allows at 10,000 soldiers. This is the run that holds it.

- **When and what:** 2026-12-18, commit `e777f49` with T5-054's changes on
  it, `il_app` built in release.
- **The machine:** Intel(R) Core(TM) i9-7900X CPU @ 3.30GHz, 20 logical cores,
  Windows 11 Pro (26300); NVIDIA GeForce GTX 1080 Ti (vulkan).
- **The battle:** the test campaign `cl:two_hosts` of
  `tests/mods/campaign_load`, the flagship with an army of 25 regiments and
  regiments of 250. Rome's army marches into the province where Greece's
  stands; when Deployment begins the battle has 12,002 soldiers in 48
  regiments on the flagship's test field: Rome's 6,251 and Greece's 5,751
  (a second Greek army arrives during the battle and is not counted).
- **What is timed:** from the click on **Fight the battle** to the first
  frame of the battle: the two frames of the loading screen, the battle
  built (map, navigation grid, every soldier), its first scene built and
  drawn. The application script `tests/app_scripts/campaign_load.json5`
  gives the clicks, with no window, 1280 by 800, the frames of the load
  drawn on the adapter.

```
cargo run --release -q -p il_app -- --mod tests/mods/campaign_load --campaign cl:two_hosts --faction rome:rome --script tests/app_scripts/campaign_load.json5 --offscreen --perf-report docs/evidence/phase5/load_time.json --assert "load_ms <= 10000"
```

| Run | Adapter | Soldiers | Regiments | Load (ms) | `load_ms <= 10000` |
|---|---|---|---|---|---|
| 1 | GTX 1080 Ti (vulkan) | 12,002 | 48 | 54 | holds |
| 2 | GTX 1080 Ti (vulkan) | 12,002 | 48 | 53 | holds |
| 3 | GTX 1080 Ti (vulkan) | 12,002 | 48 | 53 | holds |
| 4 | software (`--adapter software`) | 12,002 | 48 | 84 | holds |

`load_time.json` is the report of run 3 (`docs/schemas/load-report.schema.json`).
A debug build on the software adapter, as the test
`campaign_load_is_timed_and_held_to_its_threshold` runs it, took 146 ms.

What this does not measure: the load in a window, where the first frame is
drawn by the render thread after the frame's work has been handed to it
(the report of such a run says `offscreen: false`), and a battle on a
larger map than the test field, whose navigation grid takes longer to
build. The budget has about two hundred times what this run used.
