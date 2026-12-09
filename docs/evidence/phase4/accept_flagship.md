<!-- T4-050 evidence: `il_cli accept game` in full on the target PC, 2026-12-08, release build,
     15 min 17 s (determinism 181 s, bands 677 s, result 48 s, captures 9 s on the hardware adapter).
     Below is the report.md the command wrote; accept_flagship.json is its report.json. The detail
     files the table names are written under target/ and are not committed. -->

# Acceptance of `rome`

Game folder `game`, manifest `game/accept.json5`, engine 0.1.0.

**Accepted.** Every check that ran passed.

| Check | Status | What it found | Evidence |
|---|---|---|---|
| `validate` | pass | 0 errors, 0 warnings | `target/accept/rome/validate.json` |
| `assets` | pass | 9 sprite sets, 18 samples: 0 errors, 0 warnings, 0 waived | `target/accept/rome/assets.json` |
| `scenarios` | pass | 8 scenarios, 11 band files: 0 unusable | `target/accept/rome/scenarios.json` |
| `determinism` | pass | 19 files, each twice at 1 thread, at 8 threads and through a restore: equal | `target/accept/rome/determinism.json` |
| `bands` | pass | 11 band files over 50 seeds: 16 assertions held, 0 did not, 0 inactive | `target/accept/rome/bands.json` |
| `result` | pass | 19 results reconciled with the setup (to the end or 3000 ticks) | `target/accept/rome/result.json` |
| `strings` | pass | 41 keys named by the content, 1 by the scenarios, 268 of the engine's UI: 0 missing | `target/accept/rome/strings.json` |
| `captures` | pass | 4 of 4 captures drawn on the gpu adapter, 0 checks failed | `target/accept/rome/shots` |
| `minimums` | pass | 6 minimums asked for, 0 unmet | `target/accept/rome/minimums.json` |
