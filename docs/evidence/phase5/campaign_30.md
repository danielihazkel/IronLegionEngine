# The turn's time with thirty powers (T5-029, REQ-PERF-009)

A campaign turn for 30 AI factions resolves in under 5 seconds: Phase 5's
first exit criterion. This is the run that holds it, on the target PC.

- **When and what:** 2026-12-16, commit `186a5c1` with T5-029's changes on
  it, `il_cli` built in release.
- **The machine:** Intel Core i9-7900X at 3.30 GHz, 32 GB, Windows 11.
- **The campaign:** `c30:generated` of `tests/mods/campaign_30` (T5-012):
  thirty powers and the rebels on ninety provinces, every faction the
  engine's, seed 1, a hundred turns.

```
cargo run --release -q -p il_cli -- campaign run c30:generated --mod tests/mods/campaign_30 --turns 100 --hash-every 100 --time --assert "turn_ms.max <= 5000"
```

```
100,3a24f3f6db6266ae
turn_ms: mean 10.714, p95 17.958, max 30.807 over 100 turns
assert turn_ms.max <= 5000: 30.81, holds
```

Exit code 0. The three longest turns were those that ended turn 58
(30.8 ms), turn 15 (23.4 ms) and turn 27 (22.5 ms). The run raised 99
declarations of war and 100 captures, and no command of an engine faction
was refused.

**What the number covers.** A turn here is everything `end_turn` does with
nobody playing: every faction's AiPhase (one decision a category and one
for each army), the diplomacy answered, every army moved, every battle
resolved by the formula, the economy, research, recruitment and the
turn's end. A battle a person fights or has simulated is no part of a
turn's time: the turn stops and waits for it.

**What it does not say.** The time is this machine's on this day; the PC
benches about twice as slow as its recorded battle baseline, and the turn
stays below the limit by a factor of more than a hundred all the same. The
nightly runs the same line without the threshold on the hosted runner,
whose time is no criterion.
