# Iron Legion Engine

Rust 2D strategy engine: turn-based campaign, real-time battles of tens of thousands of individually simulated soldiers. Solo hobby project. Since 2026-12-07 the engine's main user is an AI agent that builds a whole game from a brief without human help (PRD v0.3); humans play the games.

## Read first
- **Building a game from a brief: `docs/11-agent-guide.md` is the whole path with its commands; start there.** A game lives in `games/<id>/` and has its own `CLAUDE.md`.
- `docs/README.md` is the map. The docs are the source of truth; if code and docs disagree, fix the docs in the same commit.
- `docs/08-how-to-run.md` is how the engine is run and operated: part one the commands (§1a maps every check a person once made to the command that holds it), part two the application for a person. Keep it current when commands or keys change; a new walkthrough item needs its row in §1a (`tests/tests/docs_rules.rs`).
- `docs/09-tasks-phase-3-5.md` is the active task list (Phase 3, closed 2026-12-07; Phase 4, the agent interface, closed 2026-12-11 with the proof game `games/canaan/`; Phase 5 the campaign and the agent-tool tasks the proof filed; `docs/07-tasks-phase-0-2.md` holds Phases 0–2). Tick a box only when its **Done when** holds, and a Done when is a command you can run and read, never a check by the owner's eye (REQ-TEST-007).
- `docs/10-agent-interface-spec.md` is the agent-first plan: the locked decisions, what is built as an agent meets it, the game folder, the command surface, the proof game.
- `docs/04-tdd.md` §18 is the determinism checklist; every sim change is reviewed against it.

## Commands
```
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p il_cli -- run tests/scenarios/idle_1000.json5 --ticks 10000 --hash-every 1000
cargo run -p il_cli -- validate game/ --json        # any subcommand: one JSON envelope; exit 0 ok, 1 game files, 2 invocation, 3 capability
cargo run -p il_cli -- explain <code>               # what a diagnostic code means and how to fix it
cargo run -q -p il_cli -- play                      # a battle or a campaign played by lines: a JSON request per line in, a response per line out (docs/10 §6; a campaign: `load { campaign, faction }`, `command`, `end_turn`, `observe`, and `resolve { mode }` for a battle the turn stops at, §6.9); --script F --out G plays a file of requests
cargo run -q -p il_cli -- inspect <scenario> --at-tick 2000 --every 500 --events   # the debug observation at ticks, the events, a regiment's trace, as JSON Lines under target/inspect/; `--summary` prints a row per regiment per observation
cargo run -q -p il_cli -- plot <scenario> --at-tick 2000 --out target/plot/x.png     # a schematic picture without a GPU, with a sidecar that says where each regiment is; --strip K, --fog PLAYER
cargo run -q -p il_cli -- map apply game/maps_src/valley_crossing.json5 --out game   # a map from a script of editor operations, saved as the editor saves (`--prune` deletes what a removed script of that game had made); `map check <id or script>` prints the editor's diagnostics, `map plot <id or script> --out x.png` draws the map and its nav preview
cargo run -q -p il_cli -- campaign map apply <game>/maps_src/campaign/<name>.json5 --out <game>   # a campaign map from a script of its land and a site for each province: provinces cut by the nearest site, neighbours from shared borders, the same bytes on every system; `campaign map check <id or script>` prints the diagnostics, `campaign map plot <id or script> --out x.png` draws it with a sidecar that lists each province
cargo run -q -p il_cli -- campaign run rome:mediterranean --turns 20   # a campaign played by the engine alone: a `turn,hash` line a turn, the same on every system; `--snapshot-at T`, `--restore-from F`, `--table F` (a row a faction a turn, JSON Lines), `--seed S`, `--commands F` (a recording of a campaign session of `play`), `--time` and `--assert "turn_ms.max <= 5000"` (each turn's milliseconds, held to a threshold)
cargo run --release -q -p il_cli -- campaign bands --jobs 8   # what must hold over a campaign's seeds, the engine as every faction: the game's `campaign_bands/*.json5` (`alive_at`, `value_at`, `happens_by`, `not_before`, `no_rejected_commands`), the table `bands` prints; `--seeds N`, `--turns T` (a cut run skips what it did not reach); `sweep` takes such a file in a scenario's place
cargo run -q -p il_cli -- assets lint game   # sheets and samples: `assets import <png, folder or wav> --game G (--sprites ID --frame WxH --origin X,Y --anims idle:1,walk:4@8 | --sound NAME)` brings files into assets_src/, `assets pack G` makes sheets and sprite sets, `assets gen G [--only NAME] [--prune]` renders the recipes (sounds into samples; drawn sprites into sheets, team masks, card icons and sprite sets), `assets sheet G --unit U --faction F --out DIR` draws contact sheets
cargo run -q -p il_cli -- new game <id>   # scaffolds games/<id>/: a game that validates, fights and draws at once (two factions, recipes, a map script, a scenario, a band, shots, accept.json5; `--bare` leaves the placeholders out); then --content-root games/<id> on any command
cargo run -q -p il_cli -- accept games/<id>   # is the game complete? validate, asset lints, every scenario's determinism, the bands, results, strings, captures (drawn by il_app) and the manifest's minimums; a report under target/accept/<id>/; --quick between edits, --only <check> for one
cargo run --release -q -p il_cli -- guard   # is the engine still whole? what every CI job runs: fmt, clippy, the dependency and docs rules, the tests, the hash goldens, a band smoke, `accept game --quick`, the bench comparison; `--quick` between edits; `--only <step>`; `--profile headless|graphics`; `--only hash_goldens --bless-hashes "<reason>"` when results were meant to change (then `Hash-bless: <reason>` in the commit message)
cargo run -q -p il_cli -- sweep <scenario> --seeds 10 --jobs 8 --set rome:hastati.speed_walk=1.4,1.6   # a scenario over seeds and combinations of content or rules overrides (rules.<file>.<field>=…); a row of outcomes each
cargo run -q -p il_cli -- describe rules --json    # what the engine has: describe kinds | registry --kind K | rules | commands | ai-inputs | diagnostics | interface (the strings and keys every game inherits); `schema <name>` prints a JSON Schema
cargo run --release -p il_cli -- bench --soldiers 2000 --baseline benches/baseline.json
cargo run -p il_app -- shot --list game/shots.json5 --out target/shots --json   # pictures of battles with no window: a PNG and a sidecar per shot; --adapter software needs no GPU; `shot <scenario> --tick N --ui` draws the battle's panels too; `shot --campaign <map> --turn N --faction F` draws a campaign map, its sidecar a row a province with the colour it shows
cargo run -q -p il_app -- [scenario] --script tests/app_scripts/mouse_only_battle.json5 --out target/app_script/x --offscreen --adapter software   # the application driven by a script, no window: steps open, click, drag, set, key, wait, shot, tree, assert; a line a step, exit 1 naming the step that failed; `<name>.tree.json` lists every widget's id; `--campaign <map> --faction <id>` in the scenario's place starts in a campaign (`tests/app_scripts/campaign_turn.json5`: click a `province` or an `army`, wait for a `turn`); `tests/app_scripts/campaign_battle.json5` starts one from the main menu and fights its battle (`--ai 0`: the engine commands your attack), `campaign_saves.json5` saves and loads one (the files under `<out>/saves`), `campaign_affairs.json5` works its diplomacy, research and overview screens, `campaign_report.json5` answers a proposal in the turn report
cargo run --release -p il_app -- <scenario> --perf-report target/perf.json --from-tick 300 --ticks 600 --zoom-sweep 24,8,2 --assert "tick_ms.p95 <= 50"   # tick time and frame rates; add --offscreen where there is no window; `--perf-report F --campaign <map> --frames N --offscreen` measures a campaign map's frames; with `--script`, `--perf-report F --assert "load_ms <= 10000"` writes how long the battles the script opened took to load
cargo run -q -p il_app -- shot <scenario> --tick 3000 --out target/shots --audio-log target/sound.jsonl   # the sound log: every play, drop (with its reason) and mix of the sound router as a JSON line, no audio device needed; also on a window and on --offscreen --perf-report
cargo test -p il_core -p il_data -p il_ai -p il_sim_battle -p il_sim_campaign -p il_save -p il_assets -p il_mapedit -p il_cli -p il_tests --no-default-features   # the headless half, what the Linux CI job runs
cargo test --release -p il_cli --test timing -- --ignored --nocapture   # the agent tools' timing limits; the target PC only, never at push time
```

## Crate map
- `crates/il_core` ids, `Scalar`, `Vec2`/`Angle`, state hash, RNG streams, tick, events
- `crates/il_data` JSON5 loading, registries, handles, diagnostics (only crate that touches the filesystem at load); `crates/il_data/engine/` is the engine's own layer, compiled in: the interface's strings (`il.*`) and the default key bindings, which every game inherits and names only to change
- `crates/il_sim_battle` headless battle ECS: 18-stage schedule, Commands in, Events out, snapshot, hash
- `crates/il_sim_campaign` headless campaign: plain structs in id order, no ECS (`CampaignWorld`: commands in, events out, `end_turn`, hash, snapshot, `view`); the skeleton since T5-020, each step of a turn filled by its task
- `crates/il_ai` the utility-AI framework (scores and selects; the data is in `il_data::ai`); `crates/il_save` the save container with the replay, battle-save and campaign-save bodies (`campaign`: migrations and the load; `compat`: may this save load with these mods)
- `crates/il_cli` headless runner; `crates/il_app` application shell (its frame loop also runs with no window: `--offscreen`, `--script`); `crates/il_ui` panels, input and `widgets`, the wrappers every widget is drawn through (a direct egui widget call fails `tests/tests/widget_wrappers.rs`)
- `crates/il_mapedit` the map editor without a renderer or a UI: the document, the tools' edits, the diagnostics, map scripts (`il_editor` puts the camera and the panels on it; `il_cli map` calls it), and campaign map scripts (`campaign_script`, on an integer grid; `il_cli campaign map` calls it). Float maths like the editor's, no GPU
- `crates/il_assets` the asset pipeline on the CPU, integer arithmetic only: WAV and PNG in and out, the integer rasteriser, import, pack, the lints (codes `asset.*`), the contact sheets, and the generators (`synth`: sound recipes under `assets_src/sounds/` to samples, fixed point; `figure` on `paint`: sprite recipes under `assets_src/sprites/` to sheets, team masks, card icons and sprite sets)
- `game/` the flagship game as a mod (`mod.json5`, `content/`); `game/rules` game-specific Rust behind engine traits
- `games/<id>/` agent-made games, the same shape as `game/`, scaffolded by `il_cli new game <id>` from `templates/game/` and the flagship's rules (the proof game is `games/canaan/`)
- `.claude/skills/` the Claude Code kit: four short pointers into the agent guide (`new-game`, `playtest`, `make-assets`, `engine-change`); `.claude/unattended.settings.json` what a headless run may do without asking (passed with `--settings`, loaded by no ordinary session)
- `tests/` integration tests package (`il_tests`): tests in `tests/tests/`, scenarios in `tests/scenarios/`, the campaign band files of the test campaigns in `tests/campaign_bands/`, the broken games `il_cli accept` must refuse in `tests/games/`, the application scripts in `tests/app_scripts/` (run by `crates/il_app/tests/script.rs` and `walkthroughs.rs`)
- `benches/` benchmark package (`il_benches`)

## Rules that clippy cannot fully enforce
- Sim crates (`il_core`, `il_data`, `il_ai`, `il_sim_*`) never depend on wgpu, winit, egui, audio crates, `rand`, or `game_rules` (`tests/tests/dep_rules.rs`).
- No `HashMap` iteration, no `Instant`, no float literals outside `il_core::scalar`; all arithmetic through `Scalar`, whose `sin`, `cos` and `atan2` are the engine's own (T4-053): the platform's maths functions (`f32::sin`, `powf`, `exp`…) differ between systems and are clippy disallowed methods in sim crates.
- A change under `crates/{il_core,il_data,il_ai,il_sim_*}/src` changes a file under `docs/` in the same commit (`il_cli guard`'s docs rule), and a change to a battle's results is blessed: the goldens under `tests/golden/hash_logs/` re-recorded (`--bless-hashes`, once: the set is one for every system), with a `Hash-bless: <reason>` line in the commit message.
- Parallel systems write only their own entity or a per-entity buffer applied in ascending stable id order.

## Commits
One commit per task, titled `T<phase>-<nnn>: <task title>`, ticking the task's checkbox in the task list that holds it (`docs/09-tasks-phase-3-5.md` today) in the same commit.
