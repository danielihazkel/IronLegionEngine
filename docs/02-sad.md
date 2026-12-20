# Iron Legion Engine — Software Architecture Document

| | |
|---|---|
| **Version** | 0.1 |
| **Status** | Draft for review |
| **Upstream** | [PRD v0.3](01-prd.md) · [Glossary](00-glossary.md) |
| **Downstream** | [Simulation Spec](03-simulation-spec.md) · [TDD](04-tdd.md) · [Networking Spec](05-networking-spec.md) · [Modding SDK](06-modding-sdk-spec.md) |

> **Agent-first revision (2026-12-07, PRD v0.3).** The engine's primary user is now an AI agent that builds a game from a brief (ADR-017), and Lua is retired (ADR-018, which supersedes ADR-010). §2, §4, §5, §6.3, §9.1, §11 and §12 carry the change: T4-005 took the never-built scripting crate out of the crate view and put the game's event and mission traits in its place. The crates Phase 4 adds (`il_assets`, `il_mapedit`, the games registry) and `games/` enter §5 with their tasks. The agent-facing design is owned by the [Agent Interface Spec](10-agent-interface-spec.md).

## 1. Purpose and scope

This document describes the shape of the Iron Legion Engine: its crates, their allowed dependencies, the runtime loops, how data flows, how concurrency is handled, and the rules every subsystem must obey for determinism. It does not describe gameplay rules (Simulation Spec) or Rust-level types (TDD).

Readers: the engine author, a future contributor who needs to know where code goes and what it may touch.

The engine and the flagship game share one repository (REQ-VIS-020..023). This document treats them as one system with an internal boundary.

## 2. Architectural drivers

The requirements that most constrain the architecture, in priority order:

| Driver | Source | Architectural consequence |
|---|---|---|
| The primary user is an AI agent building a game without human help (v0.3) | REQ-VIS-007, REQ-VIS-030, REQ-AGT-* | Every creator capability is headless first: commands with machine-readable output, a play protocol on the Command and Event boundary, captures drawn through the same snapshot path the window uses, one guard command equal to CI. The window and the GUI editors are consumers, never the only way in. |
| Bit-exact determinism from Commands and seed | REQ-SIM-001..009 | Simulation is a pure function `(state, commands) → state`; isolated headless crates; no wall-clock, no unordered iteration, no unseeded RNG, Scalar abstraction. |
| 20,000 to 32,768 individually simulated soldiers at 20 Hz | REQ-PERF-001..005 | Structure-of-arrays ECS storage, uniform spatial grid, hierarchy so that expensive decisions happen per Regiment not per Soldier, parallelism under determinism rules, per-system budgets. |
| Everything is data | REQ-VIS-004, REQ-MOD-001..007 | Content registry with typed handles; the flagship game is a mod; schema validation on load. |
| Future lockstep multiplayer with no rewrite | REQ-NET-001..003 | Command queue is the only sim input, tagged by player and tick; input delay is a first-class parameter; state hash and snapshot are Phase 0 features. |
| Solo developer | A-1 | Few crates with clear boundaries; prefer boring, well-maintained dependencies; testability over cleverness. |
| Simulation first | REQ-VIS-006 | Renderer and UI are consumers of read-only simulation state; they never gate the tick. |

## 3. Architectural principles

These make the PRD principles concrete. Every code review checks them.

1. **The sim is headless and pure.** `il_sim_battle` and `il_sim_campaign` depend only on `il_core`, `il_data`, and `il_ai`. They compile and run with no window, GPU, audio, or filesystem access. They are stepped by calling a function with a slice of Commands.
2. **Commands in, events out.** Nothing outside the sim mutates sim state. The sim emits an ordered list of Events per tick (soldier died, volley fired, regiment routed) that the renderer, audio, UI, and campaign consume. Events are derived from state; they are never an input.
3. **No wall-clock in the sim.** Time is ticks and turns. The app shell owns the accumulator and decides how many ticks to run.
4. **Ordered where it matters.** Any computation whose result depends on iteration order iterates in stable entity id order. Parallel work gathers results and applies them in that order.
5. **One RNG stream per system.** Systems draw from their own seeded stream. Adding or removing a random draw in one system never changes another system's results.
6. **All arithmetic through Scalar.** Sim code uses `S: Scalar` types, never bare `f32`. Today `S = f32`; later fixed-point (REQ-TECH-009, REQ-PLAT-004).
7. **Content through registries.** Sim code holds `Handle<UnitType>`, never strings or file paths. Registries are built once at load from the resolved mod set.
8. **Engine never depends on game.** `crates/il_*` never import `game/`. Game-specific Rust (rare, logged as open questions) implements engine traits.
9. **Budgets are requirements.** Every system declares a per-tick budget at 20k soldiers; the benchmark suite enforces them.
10. **Fail loudly at load, never at tick.** Content validation happens when mods load. Once a battle starts, missing data is a bug, not a runtime branch.

## 4. Context view

```mermaid
flowchart LR
    Player((Player)) -->|mouse, keyboard| App
    Agent((AI agent)) -->|JSON5, assets, game Rust, engine commits| Mods[(Game and mod folders)]
    Agent <-->|il_cli: validate, play protocol, captures, accept, guard| App
    Modder((Human creator)) -->|the same files and commands; the map editor| Mods
    Peer((Future peer)) <-->|Commands, hashes| App
    Mods --> App
    App -->|frames, audio| Player
    App -->|saves, replays| Disk[(Disk)]
    Disk --> App
```

The system is a single desktop process. External actors are the agent that builds games (through files and the headless tools; it may also commit to the engine under the guard, REQ-VIS-025), the player, human creators (through the same files), the disk (saves, replays, content), and, in Phase 8, other peers.

## 5. Crate view

### 5.1 Workspace layout

```
IronLegionEngine/
  Cargo.toml                 workspace, MSRV, shared lints, profile settings (no fast-math)
  crates/
    il_core/                 ids, Scalar trait, Vec2/Angle, RNG streams, StateHash, Tick, Turn, Events base
    il_data/                 JSON5 loading, schema validation, mod manifest, load order, override/merge, registries, handles, localisation table
    il_sim_battle/           headless battle simulation: ECS world, components, systems, Commands, BattleSetup/BattleResult, snapshot, hash
    il_sim_campaign/         headless campaign simulation: turn engine, province graph, economy, diplomacy, research, recruitment, campaign Commands
    il_ai/                   utility-AI framework (considerations, scorers, action selection), soldier FSM types, deterministic
    il_render/               wgpu device, instanced sprite pipeline, terrain pipeline, isometric camera, LOD, interpolation, debug overlays
    il_ui/                   egui panels (battle, campaign, deployment, menus), input mapping -> Commands, selection model
    il_audio/                audio engine wrapper, event -> sound mapping, zoom-based mixing
    il_save/                 snapshot container format, JSON header, schema versions, migrations, replay files
    il_net/                  lockstep session, transport trait, hash exchange, resync (Phase 8)
    il_editor/               map editor (Phase 3, T3-060): the camera, panels and gestures over il_mapedit; unit and formation editors (Phase 7); a presentation crate that may write files
    il_mapedit/              the map editor without a renderer or a UI (T4-043): the document, the tools' edits, the diagnostics, map scripts; float maths, no GPU
    il_assets/               asset pipeline on the CPU, integers only: WAV reading and sample measurements (T4-033); import, pack, lint and contact sheets (T4-040); the sound generator (T4-042); the sprite generator (T4-041)
    il_app/                  library and binary: winit event loop, state machine, accumulator, wiring of all crates; the agent's capture and offscreen commands (T4-030)
    il_cli/                  binary: headless scenario runner, hash printer, benchmark driver, desync report tool
  game/
    mod.json5                the flagship game as a mod
    content/                 units, factions, formations, technologies, buildings, abilities, maps, locale, ai
    assets/                  sprites, atlases, sounds, music
    rules/                   Rust crate `game_rules` for game-specific rule implementations behind engine traits: campaign events and missions from Phase 7 (ADR-018); empty today
  games/
    <id>/                    agent-made games, each the same shape as game/, scaffolded by `il_cli new game` (Agent Interface Spec §4; T4-012)
  templates/
    game/                    what a new game starts from: the files `il_cli new game` fills in and writes (compiled into il_cli)
  docs/
  tests/                     workspace integration tests: determinism, scenario outcomes, content validation
  benches/                   criterion benchmarks per system at 2k/10k/20k
```

### 5.2 Dependency rules

```mermaid
flowchart TD
    %% Solid edges are Cargo dependencies at the end of Phase 5 (T5-071). Dotted: `il_net`, a crate of Phase 8; `game/rules`, a placeholder until Phase 7 (T-12); a game's content, loaded at runtime.
    core[il_core]
    data[il_data] --> core
    simb[il_sim_battle] --> core
    simb --> data
    render[il_render] --> core
    render --> data
    render -->|read-only BattleView| simb
    ui[il_ui] --> core
    ui --> data
    ui -->|read-only BattleView, emits Commands| simb
    app[il_app] --> render
    app --> ui
    app --> simb
    app --> data
    app -->|scenario loading| cli
    cli[il_cli] --> simb
    cli --> data
    assets[il_assets] --> data
    cli --> assets
    mapedit[il_mapedit] --> simb
    mapedit --> data
    cli --> mapedit
    app --> assets
    benches[benches/] --> simb
    benches -->|bench setups| cli
    tests[tests/] --> cli
    tests --> simb
    tests --> data
    game[game/] -.->|content loaded at runtime| data
    ai[il_ai] --> core
    ai --> data
    simb --> ai
    simc[il_sim_campaign] --> core
    simc --> data
    simc --> ai
    simc -->|BattleSetup / BattleResult types| simb
    save[il_save] --> core
    save --> data
    save --> simb
    save --> simc
    audio[il_audio] --> core
    audio --> data
    audio -->|Events| simb
    net[il_net] -.-> simb
    editor[il_editor] --> ui
    editor --> render
    editor --> core
    editor --> data
    editor -->|NavGrid, LoadedMap| simb
    app --> save
    app --> audio
    app -.-> net
    app --> editor
    app --> simc
    cli --> simc
    cli --> save
    render -->|read-only CampaignView| simc
    ui -->|read-only CampaignView, emits Commands| simc
    game_rules[game/rules] -.-> simb
    game_rules -.-> simc
```

Hard rules, whose tables are `il_cli::deprules` since T4-051: `il_cli guard` checks them in its `dep_rules` step without building anything, and `tests/tests/dep_rules.rs` holds each with a test (eight over every `Cargo.toml`, all three dependency tables; cargo-deny is not used, T0-002):

- Sim crates (`il_core`, `il_data`, `il_ai`, `il_sim_battle`, `il_sim_campaign`) must not depend on `wgpu`, `winit`, `egui`, `egui-wgpu`, `egui-winit`, any audio crate (`kira`, `rodio`, `cpal`), `rand`, `glam`, `game_rules`, or any non-sim workspace crate (`il_render`, `il_ui`, `il_audio`, `il_app`, `il_cli`, `il_save`, `il_net`, `il_editor`). Clock and filesystem use are not manifest facts, so clippy carries them: `disallowed_methods` bans `Instant::now` and `SystemTime::now` in the sim crates and in `il_cli` (its bench `StageTimer` is the one marked exception, §9.3), and `il_sim_battle`'s clippy bans `std::fs` (the loader in `il_data` runs only at load).
- Presentation crates `il_render`, `il_ui` and `il_audio` (T2-100) may depend on `il_core`, `il_data` and `il_sim_battle` and on nothing else in the workspace, and `il_render` and `il_ui` on `il_sim_campaign` too since T5-050: they read a campaign through `CampaignWorld::view() -> CampaignView`, as they read a battle through its frame; `il_render` never depends on `winit`, `il_ui` never on `wgpu`, `il_audio` on neither nor on `egui`. They read the sim only through `BattleWorld::view() -> BattleView` and never hold `&mut`.
- `il_editor` (T3-003 rule, the crate arrives in T3-060) is a presentation crate that may depend on `il_core`, `il_data`, `il_sim_battle` (for `NavGrid` and `LoadedMap` only), `il_mapedit` (its own core, T4-043), `il_render` and `il_ui`, and never on `il_app` or on any other workspace crate; unlike the other presentation crates it may write files (it saves maps into a mod folder), so its own `clippy.toml` re-allows `std::fs` the way il_data's does. `dep_rules.rs` lists it with that allowed set; the crate arrived with T3-060 and `ARRIVES_LATER` is empty. `il_app` depends on it (the `Editor` state, TDD §15).
- `il_assets` (T4-033, Agent Interface Spec §8) is a tool crate, neither simulation nor presentation: it makes and checks what is seen and heard without drawing or playing it. Of the workspace it may depend on `il_core` and `il_data` only, and it never pulls in a GPU, window, UI or audio crate, `rand` or `glam` (`tool_crates_stay_on_the_cpu`). It keeps the workspace lints, the ban on float arithmetic included, so that what it writes is the same bytes on Windows and on Linux; it reads and writes files, so it carries the local `clippy.toml` that `il_cli` does. `il_cli` and `il_app` depend on it; no simulation crate does.
- `il_mapedit` (T4-043, Agent Interface Spec §8.4) is the second tool crate: everything of the map editor that changes a map (the document and its history, the brushes, the vector tools, the diagnostics, the nav preview, the save) and the map scripts that call it, with nothing that draws. Of the workspace it may depend on `il_core`, `il_data` and `il_sim_battle`; it keeps `glam` and the editor's float maths (its own lint table, as `il_editor` has) and never pulls in a GPU, window, UI or audio crate. `il_editor` and `il_cli` depend on it. `il_cli` itself is in the same table of `dep_rules.rs` since T4-043: every workspace crate it calls is a simulation crate (`il_sim_campaign` among them since T5-027), `il_save`, `il_assets` or `il_mapedit`, so no path from the headless tool reaches `wgpu`, `winit` or `egui`.
- No `il_*` crate depends on `game/` or on `game_rules`.
- A game's rules crate (`game/rules` today, `games/<id>/rules` once one exists; T4-001) implements traits that the sim crates define and runs inside the simulation. Of the workspace it may depend on the sim crates only, and it obeys their bans on GPU, window, UI and audio crates, `rand` and `glam` (`game_rules_crates_depend_only_on_sim_crates`). The crate that will hand rules crates to the binaries, `games_registry`, is **not built** until a first trait exists (Agent Interface Spec §4, PRD OQ-10): it sits outside the `il_` prefix, depends on every rules crate, and only `il_cli` and `il_app` depend on it.
- `il_sim_campaign` depends on `il_sim_battle` only for the shared `BattleSetup` and `BattleResult` types (they live in `il_sim_battle::interface`); as built in T5-020 its edges are `il_core`, `il_data` and `il_sim_battle`.
- Every sim crate manifest must exist, so a renamed crate fails the test instead of escaping it.
- No manifest of the workspace names `il_script` or `mlua`, and no `crates/il_script` exists: the scripting host is retired (ADR-018), so the crate is forbidden where it used to be listed as one that arrives later (T4-005).

### 5.3 Crate responsibilities and requirement coverage

| Crate | Responsibilities | Satisfies |
|---|---|---|
| `il_core` | Stable ids, `Scalar`, deterministic math, RNG streams, `StateHash`, `Tick`, `Turn`, event base types, tracing spans | REQ-TECH-009, REQ-TECH-010, REQ-SIM-004, REQ-SIM-005 |
| `il_data` | JSON5 parse, schema validation with diagnostics, manifest, load order, override/merge (including `$from` inheritance), `Registry<T>`, `Handle<T>`, `ContentId`, localisation strings, mod list hash and content registry hash (used by saves and multiplayer handshake), hot reload (dev) | REQ-VIS-004, REQ-MOD-001, 004..008, REQ-LOC-001, REQ-SAVE-002, REQ-TEST-005 |
| `il_sim_battle` | Battle ECS world; formation, movement, collision, combat, projectile, morale, fatigue, ability, visibility, battle-flow systems; Command application; Events; snapshot; hash; `BattleSetup`/`BattleResult` | REQ-SIM-*, REQ-FORM-*, REQ-PATH-001..007, 009, REQ-CMBT-*, REQ-ABIL-*, REQ-MOR-*, REQ-FAT-*, REQ-NET-001..003 |
| `il_sim_campaign` | Turn engine, provinces, armies, economy, diplomacy, research, recruitment, experience, battle trigger, `BattleResult` application, campaign Commands and Events, snapshot, hash; from Phase 7 the event and mission traits a game's rules crate implements (TDD §13) | REQ-CAMP-*, REQ-PATH-008, REQ-SIM-002, REQ-SIM-062, REQ-SIM-064, REQ-MOD-012 |
| `il_ai` | Utility-AI core (response curves, scoring, per-channel selection with deterministic tie-break, decision cadence helpers) over the `il_data::ai` content kinds; the soldier FSM stayed in `il_sim_battle` | REQ-AI-001, 005, 006, 007 |
| `il_render` | wgpu setup, atlases, instance buffers, isometric projection, camera, interpolation, LOD tiers, terrain, projectiles, debug overlays, profiler overlay; the campaign map (T5-050: filled polygons, the flat camera, provinces, borders, roads, markers) | REQ-RNDR-*, REQ-TOOL-003 |
| `il_ui` | egui panels, selection, input mapping, drag-formation gesture, Command emission, minimap, cards | REQ-UI-*, REQ-INP-* |
| `il_audio` | Event-driven sound playback (the event router with rate limits and a camera listener), zoom mixing between the roar loop and the individual effects, the kira engine (built on Windows only since T4-030; elsewhere the router runs into the null sink); every decision of the router readable through `RouteLog` (T4-033); the music director beside the router (T5-060): told each frame where the player is, it asks the sink for the track of the state, crossfaded, from the player's faction's music set | REQ-AUD-001, 002, 004, REQ-AGT-023 |
| `il_save` | Save container, header, versioning, migrations, replay format; the campaign's save body, its mod compatibility check and its load (T5-040, on `il_sim_campaign`) | REQ-SAVE-*, REQ-TECH-006 |
| `il_net` | Lockstep session, transport trait, input delay, hash exchange, resync | REQ-NET-004..007 |
| `il_editor` | Map editor (the view, the panels and the gestures over `il_mapedit`), unit editor, formation editor | REQ-TOOL-004, 005, REQ-MOD-009 |
| `il_mapedit` | The map editor's core without a renderer or a UI: the document, every edit a tool makes, the diagnostics, the nav preview, the save; map scripts and the terrain operations only scripts have (T4-043) | REQ-AGT-032, REQ-TOOL-004, REQ-MOD-009 |
| `il_app` | Window, event loop, app state machine, accumulator, wiring; the battle frame builder shared with the capture command (`il_app::scene`, T4-030) | REQ-SIM-021, REQ-RNDR-003, REQ-AGT-020 |
| `il_cli` | Headless runner, hash printing, benchmarks, desync report | REQ-TOOL-001, 002, 007, REQ-TEST-002 |
| `il_assets` | The asset pipeline on the CPU, in integer arithmetic: WAV reading and writing, what a sample measures and the bounds the sample lints hold it to (T4-033); PNG files in and out, the integer rasteriser, frames and samples brought in and packed into sheets and sprite sets, the lints and their codes, the contact sheets (T4-040); sound recipes rendered to samples by fixed-point synthesis (T4-042); sprite recipes drawn into sheets, team masks, card icons and sprite sets by an integer painter (T4-041) | REQ-AGT-023, 030, 031 |
| `game/rules`, `games/<id>/rules` | A game's own Rust behind engine traits, inside the simulation: campaign events, missions, triggers and scenario logic (Phase 7; empty until then) | REQ-VIS-020, REQ-MOD-012 |

## 6. Runtime view

### 6.1 App states and frame loop

```mermaid
stateDiagram-v2
    [*] --> MainMenu
    MainMenu --> Campaign : new / load
    MainMenu --> CustomBattle : custom battle
    MainMenu --> Editor : editor
    CustomBattle --> Battle : BattleSetup
    Campaign --> Battle : interception -> BattleSetup
    Battle --> Campaign : BattleResult
    Battle --> MainMenu : quit
    Campaign --> MainMenu : quit
    Editor --> MainMenu
```

Per frame in the Battle state:

```mermaid
sequenceDiagram
    participant W as winit
    participant A as il_app (main)
    participant U as il_ui
    participant T as sim thread
    participant S as il_sim_battle
    participant R as il_render
    participant Au as il_audio

    W->>A: events (input, resize)
    A->>U: events (and the newest BattleFrame)
    U->>U: update selection, gestures
    U-->>A: command kinds
    A->>T: SimRequest::Queue (stamped there: sim tick + 1 + input_delay)
    loop on the sim thread, at its own pace
        T->>T: accumulator += wall dt * speed
        T->>S: step(commands for this tick) while accumulator >= TICK
        S-->>T: Events, StateHash
        T->>T: capture BattleFrame, publish SimFrame (one-slot mailbox)
    end
    A->>A: take the newest SimFrame (events, lines, result)
    A->>R: render(&frame, alpha from the frame's clock)
    A->>U: draw egui (&frame)
    A->>Au: dispatch the frame's Events
```

Rules:

- `TICK` is exactly 50 ms of sim time. Speed multipliers scale the accumulator, not the tick length (REQ-SIM-031). Pause sets the multiplier to 0 but is also recorded as a Command so replays and peers see it.
- Commands are stamped with the tick at which they execute. In single-player, `input_delay` is 0 or 1; in lockstep it is tuned (REQ-NET-002). A replay stores the commands with their stamped ticks, so the delay is implicit in the recording (T2-101).
- If the sim falls behind (accumulator grows beyond N ticks), the app caps catch-up ticks per frame and lets the sim speed drop rather than spiralling. This is visible in the profiler.
- The renderer reads the last two tick states (double-buffered position and facing components, copied into the frame) and interpolates by `alpha`.
- Since T3-032 the battle steps on its own thread (§8): the main thread never waits for a tick. A published frame carries the accumulator left after its tick and the instant it was published; `alpha = (acc + (now − published) × speed) / TICK`, held below 1, so the soldiers keep moving between published ticks and each tick's motion plays over one tick period. Commands are stamped on the sim thread at its own tick (the sim rejects any other tick, SIM-CMD-001); speed, pause, quick save and the replay are requests to it. `--single-thread-sim` steps the same session inline on the main thread once per frame and reads the same frames.

### 6.2 Simulation step

`step(commands)` runs a fixed schedule of stages. Ordering between stages is total; within a stage, systems may run in parallel only if they do not write the same components and are order-independent (see §8).

```
Stage 0  ApplyCommands        commands sorted by (tick, player id, sequence); mutate orders/regiment state
Stage 1  AI                   regiment and army utility AI for the engine's sides (staggered cadence; T2-080) -> Commands for the next tick, held in the hashed outbox
Stage 2  Formation            recompute slot layouts for regiments whose count/template/facing changed; reform assignment
Stage 3  RegimentMovement     path following, anchor movement, wheeling
Stage 4  SoldierSteering      seek slot / flow field, separation, obstacle avoidance -> desired velocity
Stage 5  Integrate            position += velocity * dt; clamp to map
Stage 6  SpatialGrid          rebuild buckets from positions
Stage 7  Collision            circle-circle push resolution (deterministic pairs order)
Stage 8  Visibility           regiment LOS, fog of war per side (T2-060)
Stage 9  Targeting            melee target selection, ranged target selection
Stage 10 Combat               attack cycles, hit rolls, damage, projectile spawn
Stage 11 Projectiles          landing checks, delayed damage (arcs are closed-form from the launch data)
Stage 12 Abilities            cooldowns, effect application, status expiry
Stage 13 Fatigue              accumulate/recover
Stage 14 Morale               factors, thresholds, rout/rally/shatter transitions
Stage 15 Death                remove dead soldiers, update regiment counts, mark reform needed
Stage 16 BattleFlow           phase transitions, victory check, pursuit, timers
Stage 17 Events + Hash        flush ordered Events; compute StateHash; swap interpolation buffers
```

The exact system list per stage is owned by the TDD; this ordering is architectural and changing it is an ADR.

### 6.3 Campaign turn

```
TurnStart          movement points, the turn's events
PlayerPhase        each played faction issues campaign Commands (move, recruit, build, tax, diplomacy, research), then EndTurn
AiPhase            for each engine faction in ascending id: utility AI -> the same Commands
Resolution         diplomacy actions, then movement along the province graph in army id order; an interception
                   or an assault -> a battle (its BattleResult applied before the next army moves)
TurnEnd            economy, population, public order, construction, research, recruitment, replenishment, winter,
                   attitudes, destruction and victory, events (the game's event and mission traits, Phase 7; TDD §13),
                   advance the turn counter, hash, autosave
```

Orders are given during a faction's phase and armies move when the turn ends (Simulation Spec SIM-CAMP-001, decision of 2026-12-13). The campaign simulation steps no battle. A battle in which a played faction fights is handed out as a `BattleRequested(BattleSetup)` event: the app (or the play session) either fights it, switching to the Battle state and feeding the `BattleResult` back as a Command (`ApplyBattleResult`), or asks for it to be auto-resolved. In the app the campaign waits beside the battle it is fought for (TDD §15, T5-052): the result screen's Continue is the one way back into it, and leaving the battle for the main menu leaves the campaign. The autosave of `TurnEnd` is the application's, not the simulation's (TDD §14, T5-041): it is taken when a turn has been played on, and so also when the turn stops at a battle of the player's, before its choice. Auto-resolve is statistical by default (ADR-016): a pure function of the two armies inside the campaign simulation, which is also how every battle between engine factions is decided, within the same end of turn. The simulated resolver, the battle stepped headless with the engine's AI on both sides, is the other choice of the same command and is run by the caller. Both produce the one `BattleResult`, so the campaign stays headless and does not know which it was given.

### 6.4 Campaign ↔ battle contract

- `BattleSetup` and `BattleResult` are plain serialisable structs in `il_sim_battle::interface` (REQ-SIM-060, 061).
- `BattleSetup` is self-contained: it includes the seed and every Content ID needed. Given the same mod set it fully determines the battle.
- The campaign never reads battle internals; it only receives `BattleResult` (REQ-SIM-062).
- Custom battles and scenario tests construct `BattleSetup` from a JSON5 file (REQ-SIM-063).

## 7. Data view

```mermaid
flowchart LR
    ModDirs[(mod folders)] --> Manifest[manifest parse]
    Manifest --> Order[load order resolve]
    Order --> Parse[JSON5 parse + schema validate]
    Parse --> Merge[override / merge by ContentId]
    Merge --> Reg[Registries: UnitType, Faction, FormationTemplate, Ability, Technology, Building, Map, Locale, AiProfile]
    Reg -->|Handle<T>| Sim[il_sim_battle / il_sim_campaign]
    Reg -->|atlas refs| Render[il_render]
    Reg -->|strings| UI[il_ui]
```

- **Registries** are immutable after load in release builds. In dev builds hot reload swaps a registry's contents in place; handles stay valid because they index by ContentId-assigned slot (REQ-MOD-008).
- **Handles** are `u32` indices plus a type marker. The ECS stores handles, never strings.
- **Saves** store snapshots of ECS worlds plus the list of mods and versions that produced the registries. On load, registries are rebuilt from the mod set, then the snapshot is restored; handles are re-resolved by ContentId during restore so a mod that reorders content does not corrupt a save (REQ-SAVE-004).
- **Replays** are `BattleSetup` plus the per-tick Command log plus optional snapshots every N ticks for seeking (REQ-SAVE-005).
- **Localisation** is a registry keyed by string id with per-locale tables; UI code calls `loc("battle.deploy.confirm")` (REQ-LOC-001).

## 8. Concurrency model

Three threads by default since Phase 3 (main, sim, render), more inside the sim step; the map editor adds a short-lived worker that rebuilds its nav preview (`il_editor::preview`, TDD §16):

| Thread | Owns | Notes |
|---|---|---|
| Main | winit loop, `il_app` state machine, input, the frame build from the newest `BattleFrame`, egui, audio routing | Never steps the sim since T3-032 (with `--single-thread-sim` it does, inline, as before). Reads only owned frames: a `BattleFrame` from the sim thread, and hands an owned `FrameJob` to the render thread. |
| Sim (Phase 3, T3-032) | the `BattleSession`: accumulator, pending queue, the world and its schedule, logs, hashes, replay check, event ring, corpses, the stage profiler | Sleeps until a request or the next tick is due (the last 2 ms yielding, against timer overshoot), applies the requests (`Queue`, speed, pause, notes, hot-reloaded registries, the overlays' `FrameDetail`, calls for the quick save and the replay), steps what is due, then captures a `BattleFrame` (TDD §4.2) into a `SimFrame` and puts it in a one-slot mailbox; a frame the main thread never read hands its events and lines to the next. The map, nav grid and escape fields are shared by `Arc`, not copied. |
| Render (Phase 3, REQ-RNDR-007; T3-003 spec, T3-030 build) | wgpu device, surface, instance buffer upload, present | Receives one owned `FrameJob` (sprite and line scenes, tessellated UI, camera, resize and vsync changes, terrain and sheet uploads; TDD §10.1) per frame through a one-slot mailbox that replaces a job still waiting rather than blocking (counted as a dropped frame); the main thread waits for the pick-up at most one display period, so its accumulator never waits on the GPU beyond that. Never touches the ECS. `--single-thread-render` keeps the renderer on the main thread through the same code path. |
| Sim worker pool | `bevy_ecs` schedule parallelism inside a stage | As many workers as `--threads` or the settings file's `threads` asks for (default 1, the single-threaded executor; the benches, CI's hash logs and the performance runs use 8). Nothing counts cores; the pool is process-global (§12 T-8). |

Determinism rules for parallelism inside the sim (REQ-SIM-007, 008):

1. Systems in the same stage may run in parallel only if `bevy_ecs`'s access analysis shows no write conflict *and* the system's own output does not depend on cross-entity read order.
2. Any system that produces per-entity results from neighbour queries (collision push, targeting) computes results into a per-entity buffer in parallel, then applies them in stable id order in a single-threaded apply step.
3. Reductions (sum casualties per regiment) use fixed-order sequential folds, or parallel folds over stable-id-sorted chunks with a fixed combination tree.
4. `par_iter` is allowed for embarrassingly parallel per-entity updates that read only their own components and immutable resources (integrate positions, fatigue accumulation).
5. Floating-point reductions across threads are forbidden unless the combination order is fixed.
6. The determinism CI test runs with 1 thread and with N threads and compares hashes.

## 9. Cross-cutting concerns

### 9.1 Determinism rules (summary; the TDD carries the checklist)

- No `Instant::now()`, `SystemTime`, `HashMap` iteration, `thread_rng`, or pointer-address-dependent ordering in sim crates. `HashMap` is allowed for lookup only; iteration uses `BTreeMap` or sorted `Vec`.
- Entity ids used for ordering are the sim's own stable `SoldierId`/`RegimentId` (monotonic, never reused within a battle), not `bevy_ecs::Entity`.
- All trig and sqrt go through `Scalar` methods so a fixed-point implementation can substitute table-driven versions.
- A game's rules crate is simulation code (ADR-018): its event and mission logic runs inside the campaign turn, changes state only through campaign Commands, draws from its own seeded RNG stream, keeps its state in the campaign snapshot and hash, and is reviewed against the same checklist. There is no sandbox and no instruction budget to fall back on; the dependency test of §5.2 and the lints are what hold it.
- Compiler: `-C target-cpu` is never set for sim crates in release profiles; no `fast-math` style flags; SIMD only via explicit, deterministic code paths (none planned).

### 9.2 Error handling

- Content errors are collected, not short-circuited: the loader reports all diagnostics (file, line, column, field, expected) then fails (REQ-MOD-007).
- The sim uses `Result` only at boundaries (`BattleSetup` validation, snapshot restore). Inside the tick, invariants are `debug_assert!`; a violated invariant in release is logged once and the sim continues, because a crash mid-battle is worse than a glitch.
- App-level errors (device lost, file IO) surface as UI dialogs, never panics.

### 9.3 Logging, tracing, profiling

- Per-stage timings come from `BattleWorld::step_observed(&mut self, commands: &[Command], observer: &mut dyn StageObserver) -> StepOutput`: the sim calls `begin(stage)` / `end(stage)` around each of its 18 per-stage schedules and never reads a clock (plain `step` passes a `NoopObserver`). Two observers exist: `il_app::profiler::Profiler` (`Instant` around every stage, a 60-tick window, `frame(frame_seconds, ticks_stepped)` and `stats() -> il_ui::ProfilerStats` for the overlay; REQ-TOOL-003, T1-060) and `il_cli::bench::StageTimer` (every sample kept, mean/p95/max per stage in the bench report; the one clippy-allowed clock read in il_cli, T1-080). No `tracing` layer: a per-system layer over bevy_ecs's `trace` feature was considered and rejected (a global subscriber and a mutex per span exit for detail the stage observer already gives). `tracing` itself is only used for the missing-locale-key warning.
- Log levels: sim emits `debug` only in dev builds; Events are the sanctioned way to observe the sim.
- Benchmarks (REQ-TOOL-002, T1-080): `il_cli bench --soldiers 2000|10000|20000` on a generated move/reform setup, compared against `benches/baseline.json` (`--strict` fails at +20 % on the target machine, CI warns), plus criterion micro-benches `spatial`, `formation`, `nav`, `layout`, `tick` under `benches/benches/`. Measured Phase 1 stage costs are in the TDD budget table.

### 9.4 Hot reload (dev only)

- `il_data` watches mod folders; on change it re-runs the whole load pipeline (under one second for the flagship) laid out like the running registries, so every old id keeps its index, deleted ids stay as removed slots and new ids append; the app swaps the new `Arc<Registries>` into the sim between ticks (T1-025). Registries themselves stay immutable. Sim reads registries by handle each tick, so new numbers apply next tick. Structural changes (new unit types) take effect at next battle load; a failing edit keeps the previous registries and reports the diagnostics.

### 9.5 Localisation and assets

- Strings through `il_data` locale registry. Sprites and audio referenced by ContentId in unit type definitions; `il_render` and `il_audio` load them via asset paths resolved by `il_data` against the mod's `assets/` root.

## 10. Quality scenarios

| Attribute | Scenario | Response measure |
|---|---|---|
| Performance | 20,000 soldiers, 200 regiments, all systems active, mid-battle melee along a 2 km front | Sim tick ≤ 50 ms on target CPU; render ≥ 30 FPS |
| Determinism | Same scenario run on two Windows machines, same build | Identical hash per tick for 20,000 ticks |
| Determinism | Snapshot at tick 5,000, restore in a fresh process, run to 10,000 | Hash at 10,000 identical to uninterrupted run |
| Modifiability | Add a new morale factor | Change in one system plus one data field; no other crate touched |
| Modifiability | Replace `f32` with fixed-point | Only `il_core::scalar` and its tests change; gameplay code recompiles |
| Testability | Verify a hit-roll formula | Unit test in `il_sim_battle` with no window or GPU |
| Moddability | Override a unit's armour from a mod | Drop a JSON5 file with the same ContentId and a `merge` directive; no restart in dev |
| Availability | GPU device lost during battle | Renderer recreates device; sim unaffected; battle continues |

## 11. Decision log

| ADR | Decision | Context and consequences |
|---|---|---|
| ADR-001 | Use `bevy_ecs` standalone, not the Bevy app | Full control of the fixed-step loop and renderer; we own scheduling determinism. Consequence: we write our own asset, input, and render layers. |
| ADR-002 | Custom wgpu renderer | Instanced sprite rendering at 20k+ is simpler to control directly than through Bevy's 2D renderer. Consequence: more code, no Bevy render features. |
| ADR-003 | `f32` behind a `Scalar` trait | Fast to build, deterministic on one platform; fixed-point swap path preserved. Consequence: discipline in sim code (no bare floats). Since T4-053 the trigonometry behind the trait is the engine's own and the platform's maths functions are banned from the simulation crates, so one build gives one result on Windows and on Linux too (PRD OQ-12, TDD §2.2). |
| ADR-004 | Fixed 20 Hz tick, render interpolation | Standard lockstep rate; halves cost versus 60 Hz sim. Consequence: melee timing is quantised to 50 ms. |
| ADR-005 | Commands are the only sim input; Events the only output | Enables replays, lockstep, and headless tests. Consequence: UI and AI must express everything as Commands. |
| ADR-006 | Regiments path, soldiers steer | Pathfinding cost scales with regiments (~200), not soldiers (20k). Consequence: detached soldiers use flow fields, never A*. |
| ADR-007 | Regiment-level morale | Cheap and predictable; matches the "intelligence above soldiers" principle. Consequence: no partial routs. |
| ADR-008 | Simulated projectiles with cap and statistical fallback | Preserves flight time and friendly fire; cap bounds worst case. Consequence: two code paths that must produce equivalent expected casualties. |
| ADR-009 | JSON5 content, binary snapshots | Modder-friendly content with comments; compact fast saves. Consequence: two serialisation formats to maintain. |
| ADR-010 | *Superseded by ADR-018 (2026-12-07).* Lua 5.4 via mlua, never inside the battle tick (MVP) | Keeps battle determinism a Rust-only problem. Consequence: battle-behaviour mods are data-only. |
| ADR-011 | Flagship game packaged as a mod | One content path, forces the loader to be complete. Consequence: engine ships with no built-in content. |
| ADR-012 | Peer-to-peer lockstep with host tiebreaker | No servers to run for a hobby project. Consequence: NAT traversal and host-authoritative resync. |
| ADR-013 | Uniform spatial grid over quadtree | Predictable cost, trivially deterministic, cache-friendly for uniform soldier density. Consequence: memory proportional to map area. |
| ADR-014 | Utility AI with data-defined considerations | Deterministic, cheap, moddable through weights. Consequence: emergent but sometimes opaque behaviour; needs debug visualisation. |
| ADR-015 | Isometric fixed-pitch with snap rotation | Sprite art with 8 facings is tractable; free rotation is not. Consequence: PRD "smooth rotation" removed. |
| ADR-016 | Statistical auto-resolve as the campaign default (2026-12-13, T5-002; closes PRD OQ-3) | A campaign turn with thirty factions must end in under 5 s (REQ-PERF-009), and a turn may hold a dozen battles nobody watches; stepping each as a real battle costs seconds apiece and makes `il_sim_campaign` drive a `BattleWorld`. A closed formula over strength, experience, the general and the ground costs nothing, is exact on every system (integers, `Scalar` and one square root; no logarithm) and keeps the campaign a pure function of its commands. The simulated resolver stays as the player's other choice for a battle of their own (`AutoResolve { mode: simulated }`), run by the tools. Consequence: a second balance surface, the `autoresolve` block of `campaign.json5`, held to the real battle by one band (T5-025) and not by construction.
| ADR-017 | The primary user is an AI agent; every creator capability is headless first (2026-12-07) | A coding agent can write files and run commands but cannot judge a window by eye, and the project has one human. Consequence: tools print one JSON envelope with stable codes; battles and campaigns are playable through a protocol; frames, UI flows, frame rates and sound are checkable by command; done-criteria never wait for the owner (REQ-TEST-007); agent-made games live in `games/` and the agent may change the engine under one guard command that CI also runs. Tools made only for humans are Could. Crate level (T4-001): `il_cli` is the one front door, and `il_app` is used only where a real frame or a UI flow is under test; the diagnostic code tables sit with the crate that raises the problem (`il_data::codes`, `il_sim_battle::codes`, `il_cli::codes`, TDD §3.5), so the sim crates gain no dependency; game Rust reaches the binaries only through `games_registry`, built with the first hook. |
| ADR-018 | No embedded scripting language: campaign events and missions are game Rust behind engine traits (2026-12-07, supersedes ADR-010) | Lua existed for modders who could not write Rust; the primary user can. Consequence: one language, compile-time checks, event code under the determinism checklist with its state in the campaign snapshot; no sandbox and no hot reload for event logic; `il_script` and `mlua` are never added. |

## 12. Risks and technical debt register

| # | Item | Type | Owner | Plan |
|---|---|---|---|---|
| T-1 | `bevy_ecs` API churn between minor versions | Risk | il_sim_battle | Pin version per phase; upgrade only at phase boundaries. |
| T-2 | Double-buffered interpolation components double position memory | Debt | il_render | Acceptable at 32k entities (a few MB); revisit if memory budget (REQ-PERF-007) is threatened. |
| T-3 | Statistical projectile fallback must match simulated expected value | Risk | Simulation Spec §6 | Scenario tests compare casualty distributions between the two paths: §15.3 row 6 holds the means within 10 % (0.0 % measured in T2-032 with `stat_hit_base` 0.36); the per-seed spread is not compared. |
| T-4 | Hash cost per tick at 32k entities | Risk | il_core | Hash only components in the documented set; measure; allow hashing every N ticks in release with full hash in tests. |
| T-5 | Sim on main thread until Phase 3 | Closed (T3-030) | il_app | `RenderSnapshot` (owned data, built after stepping) existed since T1-052, so the render thread was plumbing: `il_render::thread` (a one-slot mailbox, the pick-up wait bounded by one display period, `RenderHost` for both modes; TDD §10.1). At T3-030 the sim still stepped on the main thread (T-16; it has its own since T3-032), which builds the frame while the render thread uploads and presents the previous one; the 10k fight's frame rate with the thread is the owner's `docs/evidence/phase3/profiler_10k_threaded.png` (2026-09-14: 60 FPS, the render thread at 2.20 ms per frame in the melee with 9,884 alive). |
| T-6 | Game-specific Rust in `game/rules` | Debt | game | Each addition logged as an open question in the PRD for generalisation. |
| T-7 | `RegimentSetup.position` and `facing_deg` place regiments directly because deployment zones do not exist yet (Phase 0) | Closed (T2-070) | il_sim_battle | Kept as the pre-deploy override (PRD OQ-9): a placed regiment starts deployed and a fully placed side starts confirmed, so every headless scenario and fixture keeps working; unplaced regiments go through the deployment phase. |
| T-8 | `ComputeTaskPool` is process-global, so the first `set_threads(n > 1)` fixes the worker count for the process | Debt | il_sim_battle | Acceptable for the app (one pool) and the tests (single N); revisit if a tool needs two pool sizes in one process. |
| T-9 | Placeholder stages ran an empty system so the profiler showed every row (Stages 9, 10 and 15 got their systems in T2-020..022, Stage 11 in T2-031, Stages 13 and 14 in T2-040/041, Stages 8, 12 and 16 in T2-050..070, Stage 1 in T2-080) | Closed (T2-080) | il_sim_battle | Every stage holds real systems. |
| T-10 | At 20k soldiers `Collision` (12.1 ms) and `SoldierSteering` (7.8 ms) sat over their Phase 3 budgets of 8 ms, and `Targeting` (3.0 ms at 20k with no enemy in sight) pays its per-soldier pass whether or not anyone fights (TDD budget table; T1-083, re-measured in T2-111) | Closed (T3-022, T3-023) | il_sim_battle | T3-022 brought Collision to 3.0 to 3.5 ms and SoldierSteering to 4.7 to 5.8 ms at 20k with every hash log unchanged (scratch buffers and a body table reused across ticks, a squared pre-check before the square root, an idle-pass exit, and the pair set narrowed to `2 r_max + 1 m` under a displacement guard that widens it when it cannot prove completeness; TDD §6.2). T3-023 made `melee_recount` walk the gated regiments' lists only and zero only the soldiers counted last tick (TDD §8.1); Stage 9 at 20k with no enemy in sight fell from 3.3 ms to the figure in the note under the TDD budget table. |
| T-11 | Lint opt-outs: `il_render` (`unsafe_code = "deny"` for the wgpu surface, `float_arithmetic = "allow"`), `il_ui`, `il_audio`, `il_editor` (which also re-allows the filesystem in its own `clippy.toml`: it writes maps) and `il_app` (`float_arithmetic = "allow"`), `il_cli::genmap` (`float_arithmetic` allowed inside the module: terrain generation; `il_cli::gensound`'s opt-out went with its float DSP in T4-042 and `il_cli::genart`'s with its float rasteriser in T4-041, the sounds and the sprites being made by `il_assets` in integers); `il_cli::bench::StageTimer` allows `Instant::now`; `il_cli` carries its own `[lints]` table (`unsafe_code = "deny"`) for the one `#[allow(unsafe_code)]` Win32 call of `bench --memory` (T3-025) | Debt | presentation crates | Each carries its reason in the manifest or attribute; the render-side float allowance is by design (no sim arithmetic there). The unused `tracing` declaration in `il_sim_battle` was dropped in T3-001. |
| T-12 | `game/rules` is an empty placeholder crate, so its two §5.2 edges cannot be enforced yet. Closed for every other crate the row once named: `il_sim_campaign` is whole since Phase 5 (T5-020 to T5-031) with its `il_core` / `il_data` / `il_ai` / `il_sim_battle` edges, `il_save` holds the campaign save beside the replay and the battle save (T2-101, T5-040), `il_ai` has its code since T2-080 and `il_audio` since T2-100; §5.2 draws them solid since T5-071 | Debt | workspace | `game/rules` is filled in Phase 7 with the event and mission traits (REQ-MOD-012); `dep_rules.rs` already lists it, so the rules apply the moment it gains a dependency. |
| T-13 | Hot reload reads manifests at startup only (`ReloadEvent::ManifestIgnored`) and debounces by poll count (`QUIET_POLLS` = 6) rather than time | Debt | il_data | Acceptable for a dev feature; a manifest change needs a restart. |
| T-14 | `TransferControl` from a player who does not own `from` is rejected as `WrongPhase` rather than a dedicated reason (noted in T2-050) | Debt | il_sim_battle | Give it a `NotOwner`-style reason when the multiplayer drop-to-AI path (Phase 8) needs to tell the two apart. |
| T-15 | Two engine armies of 50 regiments never meet on the 1,600 m `rome:wide_field` (T3-024): each plan strikes the enemy line's edge away from the enemy cavalry (SIM-AI-011, T3-010), so with the cavalry on opposite wings the two lines slide to opposite ends of the field; with both cavalry wings on the same end the lines converge but never dress, because the plan's line width (`0.6 ×` the enemy frontage, about 300 m) gives 16 regiments of 200 no room to stand in their own formations and the forward lag never falls under `2 × line_tolerance`. On the 800 m test field the room caps the width and the double line folds it, which hid both. | Debt | il_sim_battle (`ai::army`) | The 20k fight bench uses a scripted attacker against the engine (the perf_10k shape). Candidates for a later AI task: size the line from the own regiments' formation widths (or set their ranks to fit the slots) and take the strike side from the enemy centroid when the lines are narrower than the field; both are rule changes to SIM-AI-011 and go through the bands. |
| T-16 | The sim stepped on the main thread, so the frame rate at 20k was bounded by the tick, not by rendering (T3-024/T3-031, 2026-09-14): with the render thread at 1.2 ms per frame the 20k fight presented 26 to 38 frames per second at far zoom in the melee, the 41 ms tick (51.7 max) leaving nine milliseconds of every fifty to the frame and a tick over 50 ms making the accumulator step two in one frame. | Closed (T3-032, 2026-12-07) | il_app | The owner chose the sim thread (2026-10-01) over sim LOD: the session steps on its own thread and hands the main thread an owned `BattleFrame` per published tick (§6.1, §8), the main thread interpolating between them. Closed by the performance report of T4-032 on the target machine (`docs/evidence/phase3/lod_20k_threaded.json`, 2026-12-07): over ticks 2,101 to 3,300 of the 20k fight the frame rate is 406 to 507 FPS mean and 176 to 203 FPS low across the six zooms with vsync off (449 mean at zoom 2, where the old sweep read 38), and the tick 30.1 ms mean, 48.8 ms max. Closing it found that the thread never started when the application was given a scenario on the command line (its clock began only with its first request); fixed with a test. |
| T-17 | Documents downstream of PRD v0.3 described the retired Lua host and human-first editors under banners (this document's §5 and §6.3, TDD §13, Modding SDK §1, §5, §6, §9) | Closed (T4-005) | docs | Rewritten: the scripting crate is out of §5, TDD §13 sketches the event and mission traits, Modding SDK §5 is "Events and missions"; `tests/tests/docs_rules.rs` fails on a mention of the retired design that is not marked as such. |
| T-18 | Checks that rested on the owner's eye or ear (Agent Interface Spec §3, last row) had no command twin. Paid by T4-052 (2026-12-09): docs/08 §1a names the command of every check, the twins run in CI, and a lint test holds the table and keeps a person's gate out of every open done-criterion. The second half was paid earlier (T4-051): the guard compares five battles with committed hash goldens, so a deterministic but changed result no longer passes; since T4-053 the set is one, and every system is held to it (PRD OQ-12) | Paid | tests | — |
| T-19 | `il_editor`'s document and tools link the renderer and the UI, so no headless tool can make a map except through a Rust test | Closed (T4-043) | il_editor, il_mapedit | `il_mapedit` holds the document and every edit a tool makes; `il_cli map` makes, checks and draws a map from a script. |
| T-20 | In the 20k melee several stages run over the per-stage budgets written before there was a melee to measure, while the tick's mean holds (Phase 3 audit, T3-080; the bench of 2026-12-07, TDD budget table): Combat 5.7 ms against 4 (`melee_attack`'s per-attack work and `apply_outcomes`'s sort), Morale 2.7 against 1, Death 1.4 against 1, Fatigue 1.1 against 0.5, SpatialGrid 2.3 against 2, Events + Hash 3.3 against 3. The whole fight's tick is 39.6 ms mean but 52.7 ms p95 and 70 ms max, so one tick in twenty of the melee overruns the 50 ms period. The 32,768 cap run's tick reads 50.7 ms where it read 25.9 ms on 2026-09-11, untraced. | Debt | il_sim_battle | None scheduled: REQ-PERF-003 is read on the mean (T3-024) and holds, and the frame no longer waits for the tick (T-16). First in line if a larger tier or a p95 bound is asked for: Combat's outcome sort, then PRD OQ-4 (sim LOD). The cap run's change wants a bisect before either. |
| T-21 | `benches/baseline.json` was the recording made after T3-021 (2026-09-10), before the collision pass, with `perf_20k` recorded on a throttled clock; and the guard timed short windows (100 and 300 ticks) against the whole runs' means, so its bench step warned on every run whatever the code did | Closed (2026-12-13) | benches, il_cli | Every key re-recorded in one sitting on the target machine (`il_cli bench --record-baseline`) with the clock healthy, the generated 20k run reading 15.7 ms: tick means 2.9 ms at 2,000, 8.9 at 10,000, 15.7 at 20,000, 9.4 on `perf_10k`, and 30.2 (62.2 p95, 76.2 max) over the whole of `perf_20k`. The guard's bench step now steps each run for the ticks its key was recorded over (the generated 2k and 20k for 600, the 10k fight for 1,200), so a stage is compared with itself over the same battle. It stays a warning: the headless bench still swings with this machine's clock by some 15 % between sittings. |
| T-22 | The window, the event loop and the audio device exist on Windows only (the renderer passes no display handle; `kira` sits behind `cfg(windows)`), so on Linux the application is its offscreen commands (T4-030, T4-032). A sim thread the OS refuses to start is a panic (`il_sim`'s spawn is an `expect`; the render thread's is a `RenderError`), not an error screen | Debt | il_app, il_render | Linux and macOS windows are Phase 8 (REQ-PLAT); the sim spawn becomes an `anyhow` error with the next change to `BattleHandle::new`. |
| T-23 | The zone field `formation_integrity_mult` is loaded, validated and hashed (`il_data::zone`) and read by no system: marsh's 0.8 has never changed a battle, though the schema once said it was applied. Found 2026-12-09 while preparing the proof game's brief | Debt | il_data, il_sim_battle | Either a rule is written for it (formation integrity inside a zone, Simulation Spec §4) and the flagship's goldens are blessed, or the field is retired with a schema migration. Decide with the first game that needs terrain to break a formation. |
| T-24 | The Claude Code kit rests on two things that are not the engine's: the format of a session transcript (read by `il_tests::session` at Claude Code 2.1.336; internal, and it may change) and the way a permission list is matched against a shell line. The proof's runs were refused calls the list seems to allow (a pipe after a listed command, `$?`), so the guide describes what is refused by example and not by rule. | Debt | il_tests, `.claude/` | The export records the version it read and files an entry it does not know as `other`, which `tests/tests/proof.rs` refuses, so a change of format fails loudly; re-run the rehearsal's route (`docs/evidence/phase4/rehearsal.md`) after a Claude Code update before trusting an unattended run again. |
