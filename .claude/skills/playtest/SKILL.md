---
name: playtest
description: Playtest and tune an Iron Legion Engine game - play a battle over the play protocol against the engine AI, look inside it, and tune outcome bands with sweeps. Use when a battle must be tried, a band fails, or balance needs a number.
---

# Playtest and tune

The guide's §4 (playtesting) and §5 (tuning) in `docs/11-agent-guide.md` own this; the detail is docs/08 §5c, §5d and §5e. The examples use the id `demo`: put the game's own id in its place.

**Play a battle by lines.** Start from the scaffold's worked session and change it: a `load`, orders, a `snapshot` at the moment that matters, then two branches from it, each played to its `result`.

```sh
cargo run -q -p il_cli -- play --content-root games/demo --script games/demo/playtests/first_session.jsonl --out target/play/demo.jsonl
cargo run -q -p il_cli -- describe commands
cargo run -q -p il_cli -- describe ai-inputs
```

Read the responses file: each line answers the request with the same `id`.

**Look inside without playing.** The state at ticks, the events, a regiment's trace, and a picture that needs no GPU:

```sh
cargo run -q -p il_cli -- inspect games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 1200 --every 400 --summary --events --trace regiment 0 --out target/inspect/demo
cargo run -q -p il_cli -- plot games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 1200 --out target/plot/demo.png
```

**Tune.** Write the band the brief asks for first, as it should be. Then find the number with a sweep, and put the value it finds into the content file.

```sh
cargo run -q -p il_cli -- bands games/demo/scenarios/bands --content-root games/demo --seeds 10 --jobs 8
cargo run -q -p il_cli -- sweep games/demo/scenarios/first_battle.json5 --content-root games/demo --seeds 3 --jobs 8 --max-ticks 6000 --set demo:north_spearman.speed_walk=1.4,1.8 --set rules.combat.projectile_cap=0,100
```

Do not weaken a band to pass: a band changes only with the reason written in its file (the guide's §9).
