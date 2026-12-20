# Iron Legion Engine — Product Requirements Document

| | |
|---|---|
| **Version** | 0.3 |
| **Status** | Draft for review |
| **Author** | Daniel Yehezkel |
| **Supersedes** | `iron_legion_engine_prd.tex` (v0.1, archived) |
| **Glossary** | [00-glossary.md](00-glossary.md) |
| **Downstream** | [SAD](02-sad.md) · [Simulation Spec](03-simulation-spec.md) · [TDD](04-tdd.md) · [Networking Spec](05-networking-spec.md) · [Modding SDK](06-modding-sdk-spec.md) · [Agent Interface Spec](10-agent-interface-spec.md) |

## Change log vs v0.2 (2026-12-07, the agent-first revision)

- **The primary user of the engine is now an AI agent** that builds a whole game from a written brief without human help: content, maps, art, sound, tests, balance, and engine changes when its game needs them (§1, §4). Humans still play the games (REQ-VIS-033).
- New requirement area **REQ-AGT** (§4.1): discoverability, machine-readable tools, the headless play protocol, captures, the asset pipeline, the guard and acceptance commands, the agent guide, the proof game. The detail is owned by the new [Agent Interface Spec](10-agent-interface-spec.md).
- **New Phase 4, "Agent interface"**, between scaling and the campaign. The campaign is now Phase 5 (and still completes the MVP), fantasy and siege Phase 6, modding and tooling Phase 7, multiplayer and platforms Phase 8. Every phase tag here and every "Phase N" in the other documents, the schemas and the code comments moved with it, and the campaign tasks `T4-nnn` became `T5-nnn`; text written before this date, task notes included, now reads in the new numbering. (The v0.1 change log below keeps the numbers it was written with.)
- **Lua is retired** (REQ-TECH-007, REQ-MOD-002, REQ-MOD-003): campaign events and missions are game Rust behind engine traits (REQ-MOD-012).
- **Tools made only for human creators are Could** (REQ-VIS-031, REQ-MOD-009, REQ-TOOL-005); every editing capability exists first as a headless command or script (REQ-AGT-032). REQ-MOD-011 no longer asks for "no programming knowledge" but for "an agent can do it from a brief".
- Games other than the flagship live in `games/<id>/` in this repository, and a game-making agent may change engine crates under the guard (REQ-VIS-024, REQ-VIS-025, REQ-AGT-040).
- The headless tools also run on Linux (REQ-PLAT-006).
- Every done-criterion is machine-checkable (REQ-TEST-007); checks by the owner's eye or ear are optional spot checks.
- New success criterion 8, assumptions A-7 and A-8, risks R-9 to R-12, open questions OQ-10 to OQ-12.

## Change log vs v0.1

- Converted to Markdown; every requirement now has an ID, a MoSCoW priority, and a phase tag.
- Resolved the contradictory performance tiers into one ladder (§6) and separated simulation tick rate from render frame rate.
- Stated the campaign time model: turn-based (§9).
- Stated the presentation model: isometric fixed-angle 2.5D; "smooth rotation" replaced by snap rotation (§14).
- Defined the engine versus flagship game boundary (§3).
- Clarified the technology stack: `bevy_ecs` crate only, custom wgpu renderer, JSON5 content, Lua 5.4 via mlua (§7).
- Added sections: platforms, battle flow, terrain, visibility, commanders, campaign↔battle interface, UI, input, audio, localisation, tooling, testing, assumptions, risks, open questions.
- Roadmap rewritten with Phase 0 (foundations) and measurable exit criteria; data framework moved from Phase 6 to Phase 1.

## How to read this document

Requirements are written as tables:

| Column | Meaning |
|---|---|
| **ID** | `REQ-<AREA>-nnn`. Stable forever; retired IDs are marked *retired*, never reused. |
| **Priority** | **M**ust (MVP cannot ship without it), **S**hould (planned, MVP degrades without it), **C**ould (desirable, first to cut), **W**on't (explicitly out of scope for now). |
| **Phase** | Roadmap phase in which the requirement is first satisfied (§30). `—` for Won't. |

Downstream documents cite these IDs. The traceability matrix lives in [README.md](README.md).

---

## 1. Vision

Iron Legion Engine is a specialised 2D strategy game engine for one family of games: turn-based grand campaign plus real-time tactical battles with massive armies of individually simulated soldiers, in historical or fantasy settings, built to be modded.

> **Design goal.** Enable battles of tens of thousands of individual soldiers while keeping strategic depth, moddability, and a deterministic simulation that future lockstep multiplayer can be built on.

> **Design goal (v0.3).** An AI agent, given a written brief, builds a complete game on this engine (rules data, maps, art, sound, tests), plays it, looks at it and proves that it works, with no human help. Humans play the result.

The engine is not, and will not become, a general-purpose engine.

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-VIS-001 | The engine shall support games consisting of a turn-based campaign layer and a real-time battle layer exchanging data through a defined interface. | M | 5 |
| REQ-VIS-002 | Every soldier in a battle shall be an individually simulated entity with its own position, health, and fatigue. | M | 1 |
| REQ-VIS-003 | Decision-making shall live at Army and Regiment level; soldiers execute orders and hold formation. | M | 1 |
| REQ-VIS-004 | All game content shall be defined in external data, loadable without engine code changes. | M | 1 |
| REQ-VIS-005 | The battle and campaign simulations shall be deterministic (see §8). | M | 0 |
| REQ-VIS-006 | Gameplay quality and simulation scale take priority over graphical fidelity when they conflict. | M | — |
| REQ-VIS-007 | The engine's primary user is an AI agent building a game from a written brief (§4). Everything a game creator needs shall be reachable without a window, a mouse, or a human judgement. | M | 4 |

## 2. Non-goals

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-VIS-010 | The engine will not support first-person or third-person character gameplay. | W | — |
| REQ-VIS-011 | The engine will not support 3D environments; the world is 2D with an isometric presentation and a heightmap. | W | — |
| REQ-VIS-012 | The engine will not provide a physics sandbox (rigid bodies, ragdolls, destructible physics). | W | — |
| REQ-VIS-013 | The engine will not target general-purpose game development or genres outside strategy. | W | — |
| REQ-VIS-014 | The engine will not provide character-centric RPG systems (inventories, dialogue trees, character progression beyond regiment experience). | W | — |
| REQ-VIS-015 | The engine will not provide a real-time (continuous clock) campaign layer. | W | — |

## 3. Engine and flagship game boundary

The engine, the flagship game and every agent-made game share one repository and one build. The flagship lives in `game/`; every other game lives in `games/<id>/` with the same shape (manifest, content, assets, locale, an optional rules crate, its own scenarios and its acceptance manifest; [Agent Interface Spec](10-agent-interface-spec.md) §4). The boundary is enforced by folder and dependency rule so that a later extraction is mechanical.

| Belongs to the **Engine** (`crates/il_*`) | Belongs to the **Game** (`game/`) |
|---|---|
| Formation, movement, combat, morale, fatigue, ability *systems* and their tunable parameters as data fields | The antiquity factions, unit types, formation templates, technologies, buildings, and the numbers that fill those fields |
| Campaign turn engine, province graph, economy, diplomacy, research, recruitment *mechanics* | The antiquity campaign map, provinces, starting positions, diplomatic personalities |
| Utility-AI framework, considerations vocabulary | Consideration weights and AI personalities |
| Data loader, mod system, editors, the agent tools (§4.1), the event and mission traits | Campaign events and missions as game Rust behind those traits (REQ-MOD-012) |
| Renderer, UI framework, audio engine | Sprites, sounds, music, UI skin |
| Generic effect layer for abilities (buff, debuff, damage, heal, summon, fear, area, teleport) | Which factions get which abilities; the fantasy layer when it arrives |

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-VIS-020 | Engine crates shall not depend on anything under `game/`. | M | 0 |
| REQ-VIS-021 | The flagship game shall be packaged as a mod (manifest, JSON5 content) loaded through the same path as third-party mods. | M | 1 |
| REQ-VIS-022 | Game-specific *rules* that cannot be expressed as data shall live in `game/` Rust code behind engine-defined traits, and each such case shall be logged as an open question for later generalisation. | S | 1 |
| REQ-VIS-023 | The flagship setting is historical antiquity (Rome, Greece, Persia). Engine documentation and default content use this setting for examples. | M | 1 |
| REQ-VIS-024 | Every game other than the flagship shall live in `games/<id>/` in this repository, packaged as the flagship is and loaded by the same loader. | M | 4 |
| REQ-VIS-025 | A game-making agent may change engine crates when its game needs a mechanic the engine lacks. Such a change is an ordinary engine commit: it keeps the whole engine suite green (REQ-AGT-040), follows the determinism checklist, and updates the owning documents in the same commit. | M | 4 |

## 4. Target users

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-VIS-030 | Primary user: an AI agent (a coding agent such as Claude Code) that builds a game with the engine from a written brief, from start to finish, without human help: content, maps, art, sound, music, tests, balance, and engine changes when needed. *(v0.2: the engine author building the flagship game.)* | M | 4 |
| REQ-VIS-031 | Human creators (the engine author, indie strategy developers, modders) are served by the same files, commands and documents the agent uses. Tools made only for humans, such as GUI editors, are Could. *(v0.2: mod creators without programming knowledge, Should.)* | C | 7 |
| REQ-VIS-032 | Documentation shall be sufficient for an agent in a fresh session, or a competent Rust developer, to work on any subsystem without asking the author. | M | 0 |
| REQ-VIS-033 | The players of the games are humans. Agents play through the headless interface to test and balance; the battle and campaign UI requirements keep their priority. | M | 4 |

### 4.1 Agent interface

What the engine owes its primary user. The commands, formats and protocols are owned by the [Agent Interface Spec](10-agent-interface-spec.md); the Phase 4 tasks are in the [task list](09-tasks-phase-3-5.md).

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-AGT-001 | Discoverability: every content kind, rule tunable, Command, AI input and diagnostic code shall be listable and describable from the command line, and every field of every JSON Schema shall carry a description. | M | 4 |
| REQ-AGT-002 | Every headless tool shall offer machine-readable output (`--json`) in one documented envelope, with stable exit codes and stable diagnostic codes that carry file, line, field and a fix hint. | M | 4 |
| REQ-AGT-003 | A new game shall start from one scaffold command and be valid and playable before its first edit. | M | 4 |
| REQ-AGT-010 | Headless play: a session protocol over standard input and output shall let an agent load a battle, step it, observe it (a fair fog-respecting view per player and an all-seeing debug view), issue any Command a player can, snapshot and restore, and read the result. A session is deterministic and recordable as a replay. | M | 4 |
| REQ-AGT-011 | The same protocol shall cover the campaign: turns, campaign commands, campaign views, and the battles launched from it. | M | 5 |
| REQ-AGT-012 | State inspection: the state of any tick of any scenario (regiments, morale, fatigue, orders, events) shall be exportable as JSON and as a schematic top-down picture that needs no GPU. | M | 4 |
| REQ-AGT-013 | Experiments: a tool shall run a scenario over seeds and content overrides and report outcome statistics, for balance work. | S | 4 |
| REQ-AGT-020 | Sight: any tick of a battle and any UI screen shall be renderable to a PNG without a window, on a GPU or on a software adapter, with a sidecar file describing what was drawn. | M | 4 |
| REQ-AGT-021 | The application shall be drivable by a script (actions, clicks on named widgets, waits, captures) and shall expose its widget tree, so that UI flows are testable without a human. | S | 4 |
| REQ-AGT-022 | Performance capture: frame rate and tick time over a scripted run, a zoom sweep included, shall be written to a report with thresholds that can fail the command. | M | 4 |
| REQ-AGT-023 | Sound shall be checkable without ears: a log of every sound decision and measurements of every sample. | S | 4 |
| REQ-AGT-030 | Asset pipeline: sprites, sounds and music shall enter a game through one pipeline that imports from any source, packs, validates (sizes, facings, legibility, loudness) and writes previews. | M | 4 |
| REQ-AGT-031 | Procedural generators (soldier sprites from layered recipes, block sheets, icons, synthesised sounds; music loops from recipes since T5-060) shall let a game be complete with no outside service, deterministically. | M | 4 |
| REQ-AGT-032 | Every editing capability shall exist as a headless command or script before, or instead of, a GUI; the map editor's tools as a map script first of all. | M | 4 |
| REQ-AGT-040 | Guard: one command shall run everything that protects the engine (format, lints, dependency rules, tests, the determinism corpus, the flagship outcome bands, the hash goldens), and CI shall run that same command. | M | 4 |
| REQ-AGT-041 | Acceptance: one command shall decide whether a game folder is complete and working (validation, assets, determinism, outcome bands, results, strings, captures) and write a report. | M | 4 |
| REQ-AGT-050 | An agent guide shall describe the whole loop from brief to accepted game and stay in step with the commands by test. A thin kit for Claude Code (a game-folder `CLAUDE.md` template and skills) sits on top; nothing in the engine requires a particular agent. | M | 4 |
| REQ-AGT-051 | Proof: an agent in a fresh session, given only a one-page brief, shall build a second game in another setting, one engine change included, and pass acceptance with no human message after the brief. | M | 4 |

## 5. Platforms

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-PLAT-001 | Windows 10/11 x86-64 is the only supported platform for the windowed application for MVP. | M | 0 |
| REQ-PLAT-002 | Linux x86-64 and macOS (Apple silicon) shall be supported after MVP (the headless half on Linux arrives in Phase 4, REQ-PLAT-006). Code shall not introduce Windows-only dependencies without a documented abstraction. | S | 8 |
| REQ-PLAT-003 | Determinism (§8) shall hold across all machines running the same build on the same OS for MVP. | M | 0 |
| REQ-PLAT-004 | Determinism across operating systems and CPU vendors shall be achievable by swapping the scalar implementation to fixed-point without touching gameplay code. | S | 8 |
| REQ-PLAT-005 | Steam Deck and controller-first input are out of scope. | W | — |
| REQ-PLAT-006 | The headless tools (the simulation crates, `il_cli`, the play protocol, the asset pipeline, and captures on a software adapter) shall build and pass their tests on Linux x86-64 in CI, so that agents can work in cloud sandboxes. Whether Windows and Linux produce equal hashes is recorded, not required (REQ-PLAT-004); since T4-053 they do, and the guard's one golden set holds both to it (OQ-12). | M | 4 |

## 6. Performance

Simulation tick rate and render frame rate are independent. The simulation runs at a fixed 20 Hz (50 ms per tick). Frame rate targets below are for the renderer with interpolation and assume the sim tick fits its budget.

### 6.1 Performance ladder

| Tier | Soldiers on field | Render FPS | Sim tick budget | Phase |
|---|---|---|---|---|
| P1 | 2,000 | 60 | ≤ 10 ms | 1 |
| P2 | 10,000 | 60 | ≤ 25 ms | 2 |
| P3 | 20,000 | 30 minimum, 60 target | ≤ 50 ms (one full tick period) | 3 |
| Cap | 32,768 | best effort, no crash | — | 3 |

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-PERF-001 | The engine shall meet tier P1 on the target hardware (§6.2) with all Phase 1 systems active. | M | 1 |
| REQ-PERF-002 | The engine shall meet tier P2 with melee, ranged, morale, fatigue, and routing active. | M | 2 |
| REQ-PERF-003 | The engine shall meet tier P3 with all battle systems active. | S | 3 |
| REQ-PERF-004 | The engine shall enforce a hard cap of 32,768 soldier entities per battle and degrade gracefully (refuse reinforcements, log) rather than crash beyond it. | M | 1 |
| REQ-PERF-005 | Each simulation system shall have a documented per-tick time budget at 20,000 soldiers (owned by the TDD), and the benchmark suite shall track them. | S | 2 |
| REQ-PERF-006 | Battle load time from campaign to deployment phase shall be under 10 seconds at P2 scale. | S | 5 |
| REQ-PERF-007 | Peak battle memory shall stay under 4 GB at P3 scale. | S | 3 |
| REQ-PERF-008 | Live projectile count shall be capped (default 8,192) with a documented pooling and culling policy. | M | 2 |
| REQ-PERF-009 | The campaign turn for 30 AI factions shall resolve in under 5 seconds. | S | 5 |

### 6.2 Target hardware

| Component | Target |
|---|---|
| CPU | Modern 8-core desktop processor (2020 or newer) |
| RAM | 16 GB minimum, 32 GB recommended |
| GPU | Mid-range discrete GPU with Vulkan or DirectX 12 support |
| Storage | SSD |

## 7. Technology stack

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-TECH-001 | The engine shall be written in Rust (stable toolchain, MSRV pinned in the workspace). | M | 0 |
| REQ-TECH-002 | The ECS shall be the `bevy_ecs` crate used standalone. The Bevy app, renderer, asset, and input crates shall not be used. | M | 0 |
| REQ-TECH-003 | Rendering shall use `wgpu` directly with a custom renderer. Windowing and input events via `winit`. | M | 1 |
| REQ-TECH-004 | UI shall use `egui` rendered through `egui-wgpu`. | M | 1 |
| REQ-TECH-005 | Content shall be JSON5 (comments, trailing commas, unquoted keys) parsed via Serde. | M | 1 |
| REQ-TECH-006 | Saves shall use a compact binary Serde format (postcard or bincode, decided in the TDD) with a JSON header. | M | 5 |
| REQ-TECH-007 | *Retired (v0.3).* Scripting was to be Lua 5.4 via `mlua`; campaign events and missions are game Rust behind engine traits instead (REQ-MOD-012). | W | — |
| REQ-TECH-008 | Simulation crates shall have no dependency on rendering, windowing, UI, audio, or wall-clock APIs. | M | 0 |
| REQ-TECH-009 | All simulation arithmetic shall go through a `Scalar` trait abstraction; `f32` is the MVP implementation. | M | 0 |
| REQ-TECH-010 | The sim crates shall be compiled without fast-math and without target-specific intrinsics that could alter floating-point results. | M | 0 |
| REQ-TECH-011 | RON is not used. | W | — |

## 8. Determinism

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-001 | Given identical BattleSetup, command stream, and seed, the battle simulation shall produce identical state hashes at every tick. | M | 0 |
| REQ-SIM-002 | Given identical campaign start state, command stream, and seed, the campaign simulation shall produce identical state hashes at every turn. | M | 5 |
| REQ-SIM-003 | The simulation shall be driven only by Commands; no external code may mutate simulation state directly. | M | 0 |
| REQ-SIM-004 | Randomness shall come only from seeded RNG streams owned by the simulation, one stream per system. | M | 0 |
| REQ-SIM-005 | The simulation shall compute a 64-bit state hash at the end of every tick over a documented, ordered set of components. | M | 0 |
| REQ-SIM-006 | The simulation shall serialise and restore a full snapshot such that resuming from a snapshot yields the same hashes as the uninterrupted run. | M | 0 |
| REQ-SIM-007 | Iteration order over entities in any system whose output depends on order shall be defined (sorted by stable entity id), never by ECS storage order. | M | 0 |
| REQ-SIM-008 | Parallel execution inside the simulation is permitted only where the result is provably order-independent, or where results are gathered and applied in stable id order. | M | 0 |
| REQ-SIM-009 | The battle simulation shall run headless (no window, no GPU) for tests, benchmarks, and future servers. | M | 0 |

## 9. Campaign time model

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CAMP-001 | The campaign shall be turn-based. Each turn, factions act in a fixed order; the human player's faction acts first. | M | 5 |
| REQ-CAMP-002 | A turn shall have phases: start-of-turn events, player actions, AI actions, end-of-turn resolution (economy, research, recruitment, movement, battles). | M | 5 |
| REQ-CAMP-003 | Battles triggered during a turn shall pause the campaign, run to a BattleResult, and resume the turn. | M | 5 |
| REQ-CAMP-004 | A turn represents one season; four turns per year. Configurable in data. | S | 5 |

## 10. Battle simulation

### 10.1 World model

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-020 | Battlefields shall use a continuous 2D coordinate system in world units, with a heightmap for elevation. | M | 1 |
| REQ-SIM-021 | The simulation tick shall be fixed at 20 Hz. | M | 0 |
| REQ-SIM-022 | The entity hierarchy shall be Faction → Army → Regiment → Soldier, plus Projectiles. | M | 1 |
| REQ-SIM-023 | Regiment sizes, army sizes, and battle sizes shall be defined by data, bounded only by the entity cap (REQ-PERF-004). | M | 1 |
| REQ-SIM-024 | Every soldier shall have a collision circle and shall be pushed apart from overlapping soldiers deterministically. | M | 1 |
| REQ-SIM-025 | Soldiers shall never run pathfinding individually; they steer toward assigned slots or follow flow fields (§13). | M | 1 |

### 10.2 Battle flow

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-030 | A battle shall begin with a deployment phase in which each side places regiments inside its deployment zone; the phase ends when all human players confirm and AI has deployed. | M | 2 |
| REQ-SIM-031 | The battle phase shall support pause and speed multipliers (0.5×, 1×, 2×, 4×) as Commands in the command stream. | M | 1 |
| REQ-SIM-032 | A battle shall end when one side has no non-routing regiments on the field, when one side has fully withdrawn, or when the battle timer (data-defined, default 40 minutes of sim time) expires. | M | 2 |
| REQ-SIM-033 | A player shall be able to order a withdraw; withdrawing regiments move to their own map edge and leave the field without routing penalties. | S | 2 |
| REQ-SIM-034 | After one side has fully routed or withdrawn, a pursuit phase shall run in which pursuers inflict casualties on routing regiments until they exit the map or the pursuit timer expires. | S | 2 |
| REQ-SIM-035 | The battle shall produce a BattleResult (§11) at the end of every battle, including aborted ones. | M | 2 |
| REQ-SIM-036 | Reinforcement groups defined in BattleSetup shall enter from specified map edges at specified ticks. | C | 2 (built in T2-070) |

### 10.3 Terrain

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-040 | Elevation shall modify movement speed (uphill slower), ranged range and accuracy (height advantage), and morale (holding high ground). | M | 2 |
| REQ-SIM-041 | Terrain zones shall have data-defined types (open, forest, marsh, rock, road) with movement, visibility, and formation modifiers. Rock is impassable. | M | 1 |
| REQ-SIM-042 | Rivers shall be impassable except at fords (slow, exposed) and bridges (narrow passages). | S | 3 |
| REQ-SIM-043 | Settlements with walls, gates, and towers shall be supported; walls block movement and line of sight; gates open, close, and can be destroyed. | C | 6 |
| REQ-SIM-044 | Siege equipment (ladders, rams, towers) shall be supported as special regiments with interaction rules. | C | 6 |
| REQ-SIM-045 | The battle map format shall reserve fields for walls, gates, and siege attachment points from Phase 1 so siege maps do not require a format migration. | M | 1 |
| REQ-SIM-046 | Weather (clear, rain, fog) shall modify visibility, ranged accuracy, and fatigue accumulation. | C | 5 |

### 10.4 Visibility

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-050 | Each regiment shall have a line-of-sight radius modified by elevation, terrain, and weather. | S | 2 |
| REQ-SIM-051 | Fog of war shall hide enemy regiments outside all allied regiments' line of sight; hidden regiments are not selectable or targetable. | S | 2 |
| REQ-SIM-052 | Forests shall conceal regiments inside them until an enemy is within a data-defined short range. | S | 2 |
| REQ-SIM-053 | Battle AI shall obey the same fog of war rules as the player. | S | 2 |

## 11. Campaign ↔ battle interface

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SIM-060 | A battle shall be fully specified by a serialisable BattleSetup: map id, seed, weather, time of day, per-side rosters (regiment type, count, experience, general), deployment zones, reinforcement groups, victory conditions. | M | 2 |
| REQ-SIM-061 | A battle shall return a serialisable BattleResult: winner, per-regiment survivors and experience gained, general fate (alive, wounded, dead, captured), loot, duration, and a summary for the UI. | M | 2 |
| REQ-SIM-062 | The campaign shall apply BattleResult to its state without any other data path from the battle. | M | 5 |
| REQ-SIM-063 | Battles shall be launchable from a standalone scenario file (a BattleSetup on disk) without a campaign, for testing and custom battles. | M | 2 |
| REQ-SIM-064 | Auto-resolve shall exist for the campaign. Its model is statistical by default, with the simulated battle as the player's other choice (OQ-3, resolved by T5-002; SAD ADR-016). | S | 5 |

## 12. Formations

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-FORM-001 | A formation shall be a set of slots generated by a layout function from a data-defined template (ranks, files, spacing, facing). | M | 1 |
| REQ-FORM-002 | Built-in templates: Line, Column, Square, Wedge, Phalanx, Loose. Custom templates shall be definable in data by parameterising built-in layout functions. | M | 1 |
| REQ-FORM-003 | Formations shall resize when soldiers die, closing ranks from the rear to preserve frontage. | M | 1 |
| REQ-FORM-004 | Reform shall assign soldiers to slots minimising travel cost with a bounded algorithm suitable for 500 soldiers per tick budget. | M | 1 |
| REQ-FORM-005 | Regiments shall rotate (wheel) and change facing while holding formation. | M | 1 |
| REQ-FORM-006 | Formation integrity shall be measured continuously and shall modify combat effectiveness and morale. | M | 2 |
| REQ-FORM-007 | Formation morphing between templates shall be supported as an order, with a transition period during which integrity is reduced. | S | 2 |
| REQ-FORM-008 | Mixed regiments (multiple unit types with role zones) shall be supported. | S | 3 |
| REQ-FORM-009 | Army-level group formations (battle line, echelon, refused flank) shall arrange multiple regiments and shall be usable by the player via drag-formation and by the AI. | S | 3 |
| REQ-FORM-010 | Formation depth and width shall be adjustable by the player with a drag gesture (§15). | M | 1 |

## 13. Movement and pathfinding

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-PATH-001 | Regiments shall path on a coarse nav grid using hierarchical A* (clusters and gates). | M | 3 |
| REQ-PATH-002 | Until Phase 3, regiments may path with plain A* on the nav grid, behind the same interface. | M | 1 |
| REQ-PATH-003 | Soldiers shall steer toward slots with seek, separation, and obstacle avoidance behaviours. | M | 1 |
| REQ-PATH-004 | Routing soldiers shall follow a precomputed escape flow field toward their own map edge. | M | 2 |
| REQ-PATH-005 | Regiments shall have walk, run (charge), and march speeds, modified by terrain, slope, fatigue, and formation type. | M | 1 |
| REQ-PATH-006 | Regiments shall follow paths as formations (front rank leads, wheeling at waypoints), not as blobs. | M | 1 |
| REQ-PATH-007 | The nav grid shall update when gates open or close or walls are destroyed, and the hierarchical graph shall repair locally. | C | 6 |
| REQ-PATH-008 | Campaign pathfinding shall run on the province graph with per-edge costs (terrain, roads, rivers) and movement points per turn. | M | 5 |
| REQ-PATH-009 | A uniform spatial grid shall serve all neighbour queries (targeting, collision, visibility). A quadtree is a possible future replacement behind the same interface. | M | 1 |

## 14. Combat

### 14.1 Melee

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CMBT-001 | Soldiers shall have hit points; melee attacks shall resolve as a timed attack cycle, a hit roll of attack skill against defence, and armour subtracting from damage. | M | 2 |
| REQ-CMBT-002 | Melee attributes per unit type: attack, defence, armour, damage, attack interval, reach, charge bonus, mass. | M | 2 |
| REQ-CMBT-003 | Only soldiers in contact fight; rear ranks push forward into vacated slots. Spear and pike units shall be able to attack from the second rank (data flag). | M | 2 |
| REQ-CMBT-004 | Flank and rear attacks shall multiply damage and morale damage. | M | 2 |
| REQ-CMBT-005 | Charges shall grant a temporary attack bonus and shall push defenders based on mass difference. | M | 2 |
| REQ-CMBT-006 | Anti-cavalry units shall have a data-defined bonus versus cavalry, negating charge bonus when braced in formation. | S | 2 |
| REQ-CMBT-007 | Fatigue and morale state shall modify attack, defence, and attack interval. | M | 2 |

### 14.2 Ranged

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CMBT-010 | Every projectile shall be a simulated entity with a ballistic arc and a hit check against soldier collision circles at its landing point. | M | 2 |
| REQ-CMBT-011 | Ranged attributes: range, minimum range, accuracy, projectile speed, reload ticks, ammunition, damage, armour penetration, arc type (direct, indirect). | M | 2 |
| REQ-CMBT-012 | Friendly fire shall occur when projectiles land on allies. | M | 2 |
| REQ-CMBT-013 | Ranged regiments shall support fire-at-will, hold fire, and target-regiment orders; indirect-fire units may fire over friendly regiments. | M | 2 |
| REQ-CMBT-014 | Elevation shall extend range downhill and reduce it uphill. | S | 2 |
| REQ-CMBT-015 | Live projectiles shall be pooled and capped (REQ-PERF-008). When capped, further volleys are resolved statistically without visible projectiles, deterministically. | M | 2 |

### 14.3 Abilities

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-ABIL-001 | Abilities shall be data-defined with cooldown, duration, energy cost, targeting (self, regiment, area, point), and a list of effects. | M | 2 |
| REQ-ABIL-002 | Effect types: buff, debuff, damage, heal, summon, fear, area, teleport. Buff and debuff are required for MVP (e.g. shield wall, testudo, war cry); fear was brought forward for the proof game (T4-071); the rest are Phase 6. | M / C | 2 / 6 |
| REQ-ABIL-003 | Status effects shall stack according to data-defined rules (refresh, stack count, highest wins). | S | 2 |
| REQ-ABIL-004 | A magic and energy resource system shall be a Phase 6 layer on top of abilities, defined entirely in data. | C | 6 |

## 15. Morale

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-MOR-001 | Morale shall be a regiment-level value in [0, 100]. | M | 2 |
| REQ-MOR-002 | Morale states: Steady, Unsettled, Shaken, Broken, Routing, with hysteresis thresholds defined in data. | M | 2 |
| REQ-MOR-003 | Morale factors, each with a data-defined weight: casualties (rate and total), fatigue, general aura and general death, nearby allies and nearby routing allies, terrain (high ground), fear effects, being flanked or surrounded, being outnumbered, formation integrity, engagement duration. | M | 2 |
| REQ-MOR-004 | A Routing regiment shall ignore orders and flee via the escape flow field; it may rally when morale recovers and no enemy is within a data-defined distance. | M | 2 |
| REQ-MOR-005 | A regiment that routs a data-defined number of times, or is reduced below a data-defined strength, becomes Shattered and leaves the battle. | M | 2 |
| REQ-MOR-006 | Routing shall spread: a routing regiment applies a morale penalty to allies within a data-defined radius. | M | 2 |

## 16. Fatigue

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-FAT-001 | Fatigue shall be a soldier-level value accumulated per tick by activity (idle, walk, run, fight) and terrain, and recovered when idle. | M | 2 |
| REQ-FAT-002 | Fatigue states: Fresh, Active, Tired, Exhausted, mapped from the value by data-defined thresholds. | M | 2 |
| REQ-FAT-003 | Fatigue state shall modify movement speed, attack interval, attack, defence, and morale. | M | 2 |
| REQ-FAT-004 | Regiment fatigue displayed in UI shall be the mean of its soldiers. | M | 2 |

## 17. Commanders

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CMBT-020 | Each army shall have one general, a special soldier in a bodyguard regiment. | M | 2 |
| REQ-CMBT-021 | The general shall project a leadership aura (radius and bonuses in data) affecting allied regiments' morale and combat. | M | 2 |
| REQ-CMBT-022 | General death shall apply an immediate army-wide morale shock and remove the aura. | M | 2 |
| REQ-CMBT-023 | General fate (alive, wounded, dead, captured) shall be reported in BattleResult and applied in the campaign. | M | 5 |
| REQ-CMBT-024 | Named heroes with abilities are a Phase 6 extension of the general mechanism. | C | 6 |

## 18. Campaign layer

### 18.1 World

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CAMP-010 | The campaign map shall consist of provinces defined as polygons with an adjacency graph, each with one owner, terrain type, resources, and one settlement. | M | 5 |
| REQ-CAMP-011 | Armies shall occupy provinces and move along the province graph using movement points. | M | 5 |
| REQ-CAMP-012 | Moving into a province containing a hostile army shall trigger a battle (interception). | M | 5 |
| REQ-CAMP-013 | Sieging a settlement shall be a multi-turn state that triggers a siege battle on assault (Phase 6 battle support). | C | 6 |
| REQ-CAMP-014 | Agents (diplomats, spies) are post-MVP. | C | 6 |

### 18.2 Economy

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CAMP-020 | Each faction shall have a treasury; income from taxation and resource production, expenses from army upkeep and building maintenance, resolved each turn. | M | 5 |
| REQ-CAMP-021 | Trade shall generate income along trade routes between friendly factions. | S | 5 |
| REQ-CAMP-022 | Buildings shall be data-defined with cost, build time, prerequisites, and effects on province and recruitment. | M | 5 |

### 18.3 Diplomacy

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CAMP-030 | Diplomatic actions: declare war, peace treaty, trade agreement, alliance. | M | 5 |
| REQ-CAMP-031 | Additional actions: vassalage, coalition against a dominant faction. | C | 6 |
| REQ-CAMP-032 | Each faction pair shall have an attitude value driven by data-defined factors (borders, wars, treaties, strength, personality). | M | 5 |

### 18.4 Research and recruitment

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-CAMP-040 | Technologies shall be data-defined with prerequisites, a cost in research points (`cost_turns`: the turns it takes at one point a turn), and effects (unit unlocks, modifiers). Categories are data (military, economic, political for antiquity; magic for Phase 6). | M | 5 |
| REQ-CAMP-041 | Recruitment shall depend on settlement buildings and faction; unit types have recruitment cost, upkeep, turns to recruit, and tier. | M | 5 |
| REQ-CAMP-042 | Regiments shall carry experience gained in battle across the campaign, modifying stats via data-defined tiers. | S | 5 |
| REQ-CAMP-043 | Regiments shall replenish losses over turns in provinces their own faction owns (not an ally's: decision of 2026-12-16), at a cost in gold. | S | 5 |

## 19. Artificial intelligence

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-AI-001 | Battle and campaign AI shall use a utility-AI framework: actions scored from data-defined considerations and weights. | M | 2 |
| REQ-AI-002 | Soldier behaviour shall be a small finite state machine (idle, move to slot, fight, rout, dead). | M | 1 |
| REQ-AI-003 | Battle AI shall deploy, form a battle line, engage, flank, use abilities, and retreat, respecting fog of war. | M | 2 |
| REQ-AI-004 | Campaign AI shall manage expansion, diplomacy, economy, research, recruitment, and army movement with a data-defined personality. | M | 5 |
| REQ-AI-005 | AI decisions shall be issued as Commands and shall be deterministic. | M | 2 |
| REQ-AI-006 | AI shall run within the sim tick budget by decision cadence (regiment AI every N ticks, staggered). | M | 2 |
| REQ-AI-007 | Consideration weights and AI personalities shall be moddable in JSON5. | S | 7 (delivered early in T2-080: `content/ai/actions/`, `content/ai/profiles/`) |

## 20. Rendering

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-RNDR-001 | The presentation shall be isometric 2.5D at a fixed pitch. Camera rotation shall snap to 4 directions (8 as Could). | M | 1 |
| REQ-RNDR-002 | Soldiers shall be rendered as instanced sprites from texture atlases with 8 facing directions per animation. | M | 1 |
| REQ-RNDR-003 | Rendering shall interpolate positions and facings between the last two simulation ticks. | M | 1 |
| REQ-RNDR-004 | Level of detail by zoom: Detailed Soldier, Reduced Soldier, Sprite Aggregation (one sprite per block of soldiers). | M | 3 |
| REQ-RNDR-005 | Camera: strategic zoom (whole battlefield), tactical zoom (individual soldiers), smooth pan and zoom, edge scrolling. | M | 1 |
| REQ-RNDR-006 | Terrain shall be rendered from the heightmap and zone data with tile textures and elevation shading. | M | 1 |
| REQ-RNDR-007 | The renderer shall run on its own thread or otherwise not block the simulation step. | S | 3 |
| REQ-RNDR-008 | Debug overlays: nav grid, formation slots, paths, morale, spatial grid, LOS. Toggleable at runtime in dev builds. | M | 1 |
| REQ-RNDR-009 | Projectiles, blood, and death animations shall be rendered with instancing and culled aggressively at far zoom. | S | 2 |

## 21. User interface

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-UI-001 | Battle UI: regiment cards for the player's army, command card for selected regiments, minimap with fog of war, battle clock and speed controls, morale and fatigue indicators, casualties summary. | M | 2 |
| REQ-UI-002 | Campaign UI: province panel, settlement and buildings panel, army and recruitment panel, diplomacy screen, research tree, faction overview, end-turn button and turn log. | M | 5 |
| REQ-UI-003 | Deployment UI: drag regiments into the deployment zone, group formation presets, start battle. | M | 2 |
| REQ-UI-004 | Battle result screen and the campaign's turn report: one window at the start of a turn that names what the turn before brought the player's faction and takes the answers to the proposals made to it (decision of 2026-12-18, in place of a popup an event). | M | 5 |
| REQ-UI-005 | All UI shall be data-driven enough that layout tweaks and string changes do not require engine changes. | S | 7 |
| REQ-UI-006 | The UI shall be usable at 1080p and 1440p with scalable text. | M | 2 |
| REQ-UI-007 | Main menu, custom battle setup (choose map, sides, rosters), settings, load/save screens. | M | 2 |

## 22. Input

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-INP-001 | Mouse and keyboard are the primary input devices. | M | 1 |
| REQ-INP-002 | Selection: click, shift-click, drag-select box, double-click selects unit type, control groups (Ctrl+1..9). | M | 1 |
| REQ-INP-003 | Orders: right-click move, right-drag to set formation width and facing (drag-formation), attack-move, halt, run toggle, formation template hotkeys, ability hotkeys, withdraw. | M | 1 |
| REQ-INP-004 | Camera: WASD/arrow pan, edge scroll, wheel zoom, Q/E snap rotate, middle-drag pan. | M | 1 |
| REQ-INP-005 | All bindings shall be rebindable via a data file and settings UI. | S | 2 |
| REQ-INP-006 | Every input shall be translated into a Command before reaching the simulation; the UI layer never mutates sim state. | M | 1 |

## 23. Audio

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-AUD-001 | Audio shall be driven by simulation events (impacts, volleys, charges, routs) through an event bus; the sim never calls audio directly. | M | 2 |
| REQ-AUD-002 | Battle ambience shall mix by zoom level (crowd roar at far zoom, individual clashes at near zoom) and by battle intensity. | S | 3 |
| REQ-AUD-003 | Unit response voice lines on selection and orders, data-defined per faction. | C | 7 |
| REQ-AUD-004 | Music with campaign and battle playlists and state-based transitions. | S | 5 |
| REQ-AUD-005 | Audio assets shall be moddable through the same content system. | S | 7 |

## 24. Localisation

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-LOC-001 | All user-visible strings shall be referenced by key and resolved from locale files; no literal UI strings in code. | M | 1 |
| REQ-LOC-002 | Mods shall be able to add or override strings and add new languages. | S | 7 |
| REQ-LOC-003 | English is the only shipped language for MVP. | M | 1 |
| REQ-LOC-004 | Text rendering shall support Latin, Cyrillic, and Greek scripts; right-to-left and CJK are out of scope for MVP. | S | 7 |

## 25. Modding

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-MOD-001 | Tier 1: everything in Content (units, factions, formations, technologies, buildings, abilities, maps, strings, AI weights, audio references) shall be definable and overridable in JSON5 without code. | M | 1 |
| REQ-MOD-002 | *Retired (v0.3), replaced by REQ-MOD-012.* Tier 2 was Lua 5.4 scripting of campaign events, missions, quests, triggers and scenario logic. | W | — |
| REQ-MOD-003 | *Retired with REQ-MOD-002.* Battle behaviour remains data plus Rust. | W | — |
| REQ-MOD-004 | Each mod shall have a manifest with id, version, dependencies, engine version range, and load order hints. | M | 1 |
| REQ-MOD-005 | Load order shall be resolved from dependencies; later mods override earlier by Content ID with explicit replace, merge, and list-operation semantics. | M | 1 |
| REQ-MOD-006 | Content IDs shall be namespaced by mod id (`modid:item_id`). | M | 1 |
| REQ-MOD-007 | Content shall be validated against schemas on load with actionable diagnostics (file, line, field, expected). | M | 1 |
| REQ-MOD-008 | Dev builds shall hot-reload JSON5 while the game runs. | S | 1 |
| REQ-MOD-009 | Editors: every editing capability exists first as a headless command or script (REQ-AGT-032). The GUI map editor (Phase 3) is kept working; GUI unit and formation editors are Could. | S / C | 3 / 7 |
| REQ-MOD-010 | Mods shall be distributable as a folder or zip; Workshop or mod.io integration is out of scope. | M / W | 7 / — |
| REQ-MOD-011 | A content mod, or a whole game, shall be producible by an AI agent from a written brief using only the documentation and the tools; the flagship game's content and the proof game are the reference examples. *(v0.2: possible without programming knowledge.)* | M | 4 |
| REQ-MOD-012 | Campaign events, missions, quests, triggers and scenario logic shall be written as game Rust in the game's rules crate behind engine-defined traits, deterministic, with their state in the campaign snapshot. No scripting language is embedded. | M | 7 |

## 26. Save system

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-SAVE-001 | Campaign saves, battle saves (mid-battle), autosaves (end of each turn, start of each battle), and quick save shall be supported. | M | 5 |
| REQ-SAVE-002 | A save shall be a binary snapshot with a JSON header (engine version, schema version, active mods and versions, content registry hash, timestamp, thumbnail summary). | M | 5 |
| REQ-SAVE-003 | Saves shall carry a schema version; loading an older version runs migration functions forward; loading a newer version fails with a clear message. | M | 5 |
| REQ-SAVE-004 | Loading a save whose mod list differs from the active set shall warn and, if a required mod is missing, refuse. | M | 5 |
| REQ-SAVE-005 | Battle replays (BattleSetup plus command stream) shall be recordable and playable. | S | 3 |
| REQ-SAVE-006 | Save and load of a battle shall not change its state hash sequence (REQ-SIM-006). | M | 2 |

## 27. Multiplayer readiness

Multiplayer is not part of MVP. The following are architectural requirements that must hold from Phase 0 so that Phase 8 does not require a rewrite.

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-NET-001 | The simulation shall accept Commands from multiple sources tagged by player id and shall execute them in a defined order per tick. | M | 0 |
| REQ-NET-002 | The simulation shall support a configurable input delay (Commands issued at tick T execute at T + d). | M | 0 |
| REQ-NET-003 | The state hash, snapshot, and headless step shall be sufficient for a peer to verify and resynchronise (REQ-SIM-005, REQ-SIM-006). | M | 0 |
| REQ-NET-004 | Target model: peer-to-peer lockstep with one host as relay and tiebreaker; 2 to 4 players per battle. | S | 8 |
| REQ-NET-005 | Head-to-head campaign for 2 players. | C | 8 |
| REQ-NET-006 | Desync handling: per-tick hash exchange; on mismatch the host snapshot is authoritative and is resent. | S | 8 |
| REQ-NET-007 | Transport shall be abstracted behind a trait; a specific transport (UDP, Steam relay) is a Phase 8 decision. | S | 8 |
| REQ-NET-008 | The simulation shall support transferring control of a player's regiments to another player or to the engine AI through a Command, so that a dropped peer's side keeps fighting. | M | 2 |

## 28. Tooling

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-TOOL-001 | A headless CLI shall run a scenario file for N ticks and print the state hash, for determinism tests and benchmarks. | M | 0 |
| REQ-TOOL-002 | A benchmark suite shall measure per-system tick cost at 2k, 10k, 20k soldiers. | M | 1 |
| REQ-TOOL-003 | In-game profiler overlay showing per-system tick time and frame time. | M | 1 |
| REQ-TOOL-004 | Map editor: paint terrain zones and heights, place rivers, roads, settlement pieces, deployment zones; save to map JSON5. | S | 3 |
| REQ-TOOL-005 | Unit and formation editors as egui panels editing registry entries and writing mod files. Their headless equivalents are the content files themselves and `il_cli` (REQ-AGT-001, REQ-AGT-032). | C | 7 |
| REQ-TOOL-006 | Replay viewer with seek via periodic snapshots. *Deferred at the Phase 3 audit (T3-080, 2026-12-07), no phase set: a recording plays from its start in the application (`il_app --replay`, REQ-SAVE-005), verifies by re-simulation (`il_cli replay --verify`) and can be drawn at any tick (`il_app shot --replay <file> --tick N`), which is what an agent needs of it; seeking in a viewer needs snapshots inside the file (`Replay.checkpoints`, an empty field today) and waits for a player-facing use.* | C | deferred (was 3) |
| REQ-TOOL-007 | Desync report tool: given two replays or hash logs, report the first divergent tick and component. | S | 8 |

## 29. Testing and quality

| ID | Requirement | Priority | Phase |
|---|---|---|---|
| REQ-TEST-001 | The sim crates shall have unit tests for every formula in the Simulation Spec. | M | 1 |
| REQ-TEST-002 | CI shall run a determinism test: the same scenario twice, hashes compared every tick, plus a snapshot-restore-continue variant. | M | 0 |
| REQ-TEST-003 | CI shall run the benchmark suite and fail if any system exceeds its budget by more than 20 %. | S | 2 |
| REQ-TEST-004 | Scenario tests shall assert battle outcomes within tolerance bands (e.g. 100 hoplites beat 100 peltasts in melee in 80–95 % of seeds). | S | 2 |
| REQ-TEST-005 | Content validation shall run in CI over the flagship game data. | M | 1 |
| REQ-TEST-006 | Cross-machine determinism check (two Windows machines, compare hash logs) before Phase 8. | S | 8 |
| REQ-TEST-007 | Every task's done-criterion and every phase exit criterion shall be checkable by a command an agent can run and read. A check by a human eye or ear is an optional spot check and never gates a task. | M | 4 |

---

## 30. Roadmap

Phases have exit criteria, not dates. A phase is complete when every exit criterion is met and every Must requirement tagged with the phase is satisfied.

### Phase 0 — Foundations

**Deliverables:** Cargo workspace with crate skeleton and dependency rules; `il_core` (ids, Scalar, RNG streams, state hash, tick); `il_sim_battle` headless crate stepping an empty world by Commands; snapshot and restore; headless CLI; CI with determinism test.

**Exit criteria:** A scenario of 1,000 idle soldiers steps 10,000 ticks twice with identical hashes; snapshot at tick 5,000 and continue yields identical hashes; the workspace builds with `cargo clippy -D warnings`.

### Phase 1 — Battlefield prototype

**Deliverables:** JSON5 loader, schemas, mod manifest, override rules, registries; unit type and formation template content for 3 antiquity units; wgpu instanced renderer with isometric camera and interpolation; terrain rendering from heightmap and zones; formation system (templates, slots, reform, resize, wheel); regiment A* on nav grid; soldier steering and collision; input to Command pipeline with drag-formation; egui debug overlays and profiler; localisation keys; benchmark suite.

**Exit criteria:** 2,000 soldiers in 10 regiments move and reform at 60 FPS with sim tick ≤ 10 ms; a mod folder overriding a unit's speed takes effect without code changes; determinism test passes with movement.

### Phase 2 — Combat systems

**Deliverables:** Melee, ranged with simulated projectiles and pooling, abilities (buff/debuff), morale, fatigue, routing with escape flow fields, generals and auras, fog of war, deployment and battle phases, withdraw and pursuit, BattleSetup/BattleResult, scenario files, battle UI, main menu and custom battle, utility battle AI, audio event bus, scenario tests.

**Exit criteria:** 10,000 soldiers fight to a conclusion at 60 FPS with sim tick ≤ 25 ms; the AI wins against a passive player; scenario tests pass; determinism test passes with all combat systems.

*State on 2026-09-07 (T2-113):* every deliverable is built and every task but T2-082's done-when is ticked; the tick is 13.3 ms at 10k, the bands and the determinism corpus pass, and the AI-against-a-passive-player criterion stands at 8/50 seeds after the tuning pass recorded in the task list, with the decision on it (relax, rework, or carry into Phase 3) open.

### Phase 3 — Scaling

**Deliverables:** HPA*; LOD rendering tiers; render thread separation; parallel sim systems under determinism rules; mixed regiments and group formations; rivers, fords, bridges; map editor; replays; per-system budgets enforced in CI.

**Exit criteria:** 20,000 soldiers at ≥ 30 FPS with sim tick ≤ 50 ms; 32,768 soldiers run without crash; a handcrafted map made in the editor loads in a custom battle; a replay reproduces a recorded battle's final hash.

*State on 2026-12-07 (T3-080): complete.* Every deliverable is built and every task is ticked. On the target machine (i9-7900X, GTX 1080 Ti, 1920×1080) the 20k fight draws at 387 FPS mean or better at every zoom with vsync off (176 FPS or better over its slowest twentieth of frames) through the first clash and the late melee, with the tick at 30 ms mean there (`docs/evidence/phase3/lod_20k_threaded.json`, `lod_20k_threaded_late.json`); the headless bench of the whole fight reads 39.6 ms mean, 52.7 ms p95, so the mean holds the 50 ms period and the slowest twentieth of ticks does not (SAD §12 T-20); 32,768 soldiers run 3,000 ticks headless at a 53 MB peak and the application ran them without a crash; Valley Crossing, made through the editor's session API, is fought to a winner and captured with both armies and its bridge; the nightly records the 20k fight to its end, verifies the replay on eight threads and reproduces its final hash in a fresh run. Not built: simulation LOD (OQ-4, not needed at this scale) and the replay viewer with seek (REQ-TOOL-006, deferred). The frame-rate and map criteria waited on the owner's eye until the agent-first revision; they were closed by commands, the performance report and the offscreen capture of Phase 4 (REQ-TEST-007), so the phase closed inside Phase 4.

### Phase 4 — Agent interface

**Deliverables:** The Agent Interface Spec; machine-readable output and diagnostic codes on every headless tool; content and rule introspection; the game scaffold and the `games/<id>/` layout; state inspection and GPU-free schematic plots; the experiment (sweep) tool; the headless play protocol for battles; offscreen capture of battles and UI screens on a GPU or a software adapter; the scripted application and its widget tree; performance capture; the sound log; the asset pipeline with procedural sprite and sound generators; the map script; the guard and acceptance commands; the headless tools on Linux in CI; the agent guide and the Claude Code kit; the proof game built by an agent from a brief; every remaining done-criterion made machine-checkable (which also closes Phase 3's open boxes).

**Exit criteria:** An agent in a fresh session, given only the one-page brief `docs/briefs/canaan.md` (Joshua and Israel's conquest of Canaan), builds the battle-only game `games/canaan/` with its own units, map, art, sounds, outcome bands and captures, including one engine change made under the guard, with no human message after the brief; `il_cli accept games/canaan` and the guard pass in CI on Windows and on Linux; no open task in the task list has a done-criterion that needs a human.

*State on 2026-12-11 (T4-080): complete.* Every deliverable is built and every task is ticked. A headless agent given the one sentence "build the game in docs/briefs/canaan.md" in a fresh clone built `games/canaan/` in 2 hours 52 minutes with no message after it: two factions, ten unit types, the map, the art and the sounds from recipes, six outcome band files over 50 seeds, six captures, and two engine changes made under the guard in commits of their own (the `fear` effect, and a zone type's `charge_mult`; the brief named two after a check showed that content could not hold its marsh band), with no hash golden moved. CI started by its own pushes and the nightly it dispatched were green on Windows and on Linux, and acceptance and the guard were green again when run in its clone afterwards (`docs/evidence/phase4/canaan/`). It was the second attempt: the first built the game as well and could not start CI on its branch, a fault of the workflow that was fixed outside the game. What the two runs found hard is answered item by item in `docs/evidence/phase4/canaan/friction.md`; eleven tool tasks from it are filed in Phase 5 (T5-080 to T5-090). Success criterion 8 is half met: the battles; the campaign is Phase 5's proof.

### Phase 5 — Campaign layer

**Deliverables:** Province map and graph, turn engine, economy, diplomacy (war, peace, trade, alliance), research, recruitment, experience and replenishment, campaign AI, campaign UI, campaign↔battle transitions, auto-resolve (per OQ-3), saves with migration, autosaves, weather. The campaign in the play protocol (REQ-AGT-011), campaign captures, and a procedural music generator. Added when the phase was planned for the agent tools (2026-12-13): campaign map scripts with a check and a picture that needs no GPU, campaign bands and sweeps, the campaign in acceptance, a campaign guide and a `new campaign` scaffold.

**Exit criteria:** A 30-faction campaign runs 100 turns with AI only in under 5 s per turn; a player campaign can be saved mid-battle, loaded, and continued with identical hashes; battles launched from the campaign apply results correctly; an agent plays campaign turns and a campaign battle through the play protocol; an agent extends the proof game with a campaign that passes acceptance. **This completes MVP.**

*State on 2026-12-20 (T5-071): complete, and the MVP with it.* Every deliverable is built and every task is ticked. A campaign of thirty engine powers plays a hundred turns with its longest turn at 39 ms; a campaign saved inside a battle goes on to the same hashes; a battle is fought on the field, simulated or settled by the formula and applied by one path. The flagship has a campaign of twenty provinces for Rome, Greece and Persia, played in the window and through the play protocol, with music. A headless agent given the one sentence "build the campaign in docs/briefs/canaan-campaign.md" in a fresh clone gave the proof game a campaign in 3 hours 19 minutes with no message after it, on its first attempt: fifteen provinces, a rebel faction, four new battle maps, technologies, buildings, music, campaign bands that hold over 20 seeds, and one engine change under the guard in a commit of its own (a building effect that gives morale), with no hash golden moved (`docs/evidence/phase5/canaan-campaign/`). The audit is `docs/evidence/phase5/exit_audit.md`; what the proof left for a later phase is in the task list under "After Phase 5".

### Phase 6 — Fantasy and siege

**Deliverables:** Remaining ability effects (damage, heal, summon, fear, area, teleport), energy resource, heroes, walls and gates, siege equipment, siege campaign state, agents, vassalage and coalitions.

**Exit criteria:** A fantasy faction defined purely in a mod plays a full campaign; a siege battle with wall assault completes.

### Phase 7 — Modding and tooling

**Deliverables:** Event and mission traits for game Rust (REQ-MOD-012), mod and game packaging, creator documentation, localisation for mods, audio modding, UI data-driving; GUI unit and formation editors (Could).

**Exit criteria:** An agent in a fresh session adds a new faction with two units and a scripted campaign event to an existing game using only the documentation and the tools, and packages the game as a distributable folder; acceptance passes.

### Phase 8 — Multiplayer and platforms

**Deliverables:** Lockstep networking (2–4 players), lobby, desync detection and recovery, desync report tool, Linux and macOS builds, fixed-point scalar if cross-platform hashes diverge, head-to-head campaign (Could).

**Exit criteria:** Two machines complete a 10,000-soldier battle with identical hash logs; a forced desync recovers via host snapshot.

## 31. Success criteria

The project is successful when all of the following hold:

| # | Criterion | Requirements |
|---|---|---|
| 1 | A campaign with multiple AI factions runs end to end. | REQ-CAMP-*, REQ-AI-004 |
| 2 | Campaign battles transition to real-time battles and back with no manual steps. | REQ-SIM-060..062 |
| 3 | 20,000 individual soldiers are simulated at 30 FPS or better. | REQ-PERF-003 |
| 4 | Historical and fantasy factions coexist in one game. | REQ-ABIL-*, REQ-VIS-023 |
| 5 | New units and factions can be created entirely through mods. | REQ-MOD-001, REQ-MOD-011 |
| 6 | The simulation is deterministic and the lockstep seams exist. | REQ-SIM-001..009, REQ-NET-001..003 |
| 7 | No game content lives in engine code. | REQ-VIS-004, REQ-VIS-020 |
| 8 | An AI agent builds a complete game, battles and campaign, from a written brief with no human help. | REQ-VIS-030, REQ-AGT-011, REQ-AGT-051 |

*Audited on 2026-12-20 (T5-071), row by row; the commands and their results are in `docs/evidence/phase5/exit_audit.md`.*

| # | State | Held by |
|---|---|---|
| 1 | Holds | T5-020 to T5-026 and T5-031: the flagship's three powers and the rebels, and a test campaign of thirty powers, play to the end with the engine as every faction (`il_cli campaign run`, `il_cli campaign bands`; T5-027, T5-029). |
| 2 | Holds | T5-025, T5-052, T5-054: a march into a defended province stops the turn, the battle is built from the campaign, fought, and its result applied, by clicks alone (`tests/app_scripts/campaign_battle.json5`) and by requests alone (`il_cli play`, T5-028). |
| 3 | Holds | T3-026 and T4-032 (Phase 3). Measured again on 2026-12-20: 20,042 soldiers at a mean tick of 31 ms and 392 frames a second, and the commit that closed Phase 3 measured the same day is no faster (`docs/evidence/phase5/lod_20k_mvp.md`). |
| 4 | Phase 6 | The `fear` effect came early with the proof game (T4-071); the remaining ability effects, energy and heroes are Phase 6. |
| 5 | Phase 7 | An agent already makes factions and units as content alone (T4-071, T5-072); packaging and the game-Rust traits of REQ-MOD-012 are Phase 7. |
| 6 | Holds | Phases 0 to 2 and T4-053 for battles, on Windows and Linux on every push (T4-014); T5-020 and T5-027 for the campaign. The lockstep seams (commands in, events out, a hash a tick, snapshots) are REQ-NET-001..003, built in Phases 0 to 2; networking itself is Phase 8. |
| 7 | Holds | T2-112, T4-012: the flagship is a mod, and two games made by agents (`games/canaan`, the scaffold) run on the same engine; the campaign's kinds are content (T5-001, T5-010). |
| 8 | Holds | T4-071 (the game) and T5-072 (its campaign): one sentence each, no message after it. |

## 32. Assumptions

| # | Assumption |
|---|---|
| A-1 | One developer owns the project at hobby pace and AI agents do most of the building; scope is cut by dropping Could requirements before Should. |
| A-2 | `bevy_ecs` remains usable standalone with a stable enough API across its releases. |
| A-3 | `f32` determinism holds across Windows x86-64 machines when the same binary is used, fast-math is off, and no target-feature-dependent code paths exist in the sim crates. |
| A-4 | 20,000 full-agent soldiers with collision can fit in 50 ms per tick on 8 cores with a uniform grid and parallel systems. |
| A-5 | Handcrafted maps are feasible for the campaign map size (one map per province terrain type and settlement tier, not one per province). |
| A-6 | Antiquity content does not need magic, so the fantasy effect layer can be deferred to Phase 6 without redesign. |
| A-7 | A software graphics adapter (WARP on Windows, lavapipe on Linux) draws the engine's pipelines well enough for captures to be inspected; frame rates are measured only on a real GPU. |
| A-8 | Procedural sprites and synthesised sound are enough for a legible, playable game; a game that wants better art feeds the same pipeline from outside tools. |

## 33. Risks

| # | Risk | Impact | Mitigation |
|---|---|---|---|
| R-1 | 20k full-agent soldiers at 20 Hz exceed the tick budget. | P3 missed | Per-system budgets from Phase 1; LOD in the simulation (far-from-combat regiments update steering every other tick) as a reserved fallback; hard cap enforced. |
| R-2 | Per-projectile simulation is too expensive for 3,000 archers. | P2 tick budget | Projectile cap with deterministic statistical fallback (REQ-CMBT-015); pooling. |
| R-3 | `f32` results diverge across machines. | Multiplayer blocked | Scalar trait from day one; cross-machine hash check before Phase 8; fixed-point implementation ready. |
| R-4 | Editors and siege exceed solo capacity. | Phase 3, 6, 7 slip | Both are Should or Could; the map editor is minimal (paint and place) and built; the remaining GUI editors are Could since v0.3. |
| R-5 | `bevy_ecs` schedule introduces nondeterminism through parallel system ordering. | Determinism bugs | Explicit system ordering; parallel systems only where output is order-independent; determinism test in CI. |
| R-6 | *Retired with Lua (v0.3).* Lua is later wanted inside the battle tick. | — | Event and mission code is game Rust under the determinism checklist (REQ-MOD-012). |
| R-7 | Content schema churn breaks mods and saves. | Modder friction | Schema versioning and migration from Phase 1; deprecation policy in the Modding SDK. |
| R-8 | Handcrafted map count is unmanageable. | Phase 5 content | Assumption A-5; procedural stitching of handcrafted chunks is the fallback. |
| R-9 | Agent edits to engine crates erode determinism or the engine and game boundary. | Hashes diverge, the flagship breaks | The guard command is what CI runs (REQ-AGT-040): dependency rules, the determinism corpus, flagship bands and hash goldens; the determinism checklist; documents updated in the same commit. |
| R-10 | No usable graphics adapter in the agent's sandbox. | Captures unavailable | A software adapter in CI on both systems (A-7); GPU-free schematic plots as the floor (REQ-AGT-012); a capture command without an adapter exits with its own code rather than faking a picture. |
| R-11 | Procedural art is too poor to judge a game by, or the agent misjudges its own pictures. | A game that passes but looks wrong | Legibility lints (contrast against terrain, silhouette size, difference between facings and between units), contact sheets, and the import path for outside art (REQ-AGT-030). |
| R-12 | Machine-checkable gates miss what only a human would notice (feel, pacing, fun). | A game that passes but plays badly | Outcome bands and play-protocol playtests cover behaviour; the owner's spot checks stay in docs/08 and every finding becomes a test. |

## 34. Open questions

| # | Question | Owner doc | Needed by |
|---|---|---|---|
| OQ-1 | Camera rotation: 4 snap directions (4 sprite facing sets suffice at cost of diagonal facings) or 8 (8 facing sets, more art)? **Resolved (Phase 1, T1-052): 4 camera snaps with 8 sprite facings. `Camera.rotation` is a quarter turn 0..=3 and the drawn facing is `(facing8 − 2·rotation) mod 8`, so one 8-row sheet serves every snap and diagonal facings are kept; 8 snaps stay a Could.** | TDD §10 | Phase 1 |
| OQ-2 | postcard or bincode for snapshots? **Resolved (Phase 0, T0-034): postcard 1.1.** | TDD save section | Phase 0 |
| OQ-3 | Auto-resolve: headless simulation at accelerated speed (consistent, slow for big battles) or a statistical model (fast, second balance surface)? **Resolved (T5-002, 2026-12-13; SAD ADR-016): the statistical model is the campaign's default and decides every battle between engine factions (Simulation Spec SIM-CAMP-045); the simulated battle remains as `AutoResolve { mode: simulated }` for a battle of the player's own, and one band holds the two to each other (T5-025).** | Simulation Spec §14 | Phase 5 |
| OQ-4 | Should far-from-combat regiments update at reduced tick rate (simulation LOD) if R-1 materialises? Phase 3 decision (T3-003): not built unless T3-024 misses the 20k tick budget; T3-080 records the outcome. **Resolved (T3-080, 2026-12-07): not built, because it was not needed.** Every regiment updates every tick and the 20k fight's tick holds the 50 ms period on its mean: 39.6 ms over the whole fight in the headless bench, 30.1 and 30.4 ms in the application over the first and the late melee (`docs/evidence/phase3/bench_close.md`, `lod_20k_threaded.json`). It does not hold on every tick: the bench's p95 is 52.7 ms (SAD §12 T-20), which is where sim LOD would be weighed again. The frame rate that fell short at far zoom then was the sim step sharing the main thread, cured by the sim thread (T3-032), not by a reduced tick rate. The question reopens if a larger tier or a bound on the slowest ticks is asked for. | Simulation Spec | Phase 3 |
| OQ-5 | Reinforcement arrival: timed groups only, or also driven by campaign distance? **Resolved (T5-002, 2026-12-13): timed groups only. Armies that join a battle are in its province already, so there is no distance to count; each arrives at `campaign.reinforce_delay_ticks` (SIM-CAMP-012).** | Simulation Spec §12 | Phase 5 |
| OQ-6 | Does fog of war apply in the deployment phase (blind deployment) or is the enemy deployment visible? **Resolved (T2-060):** a data switch, `BattleSetup.reveal_deployment` (default false, blind), per SIM-VIS-006. | Simulation Spec §11 | Phase 2 |
| OQ-7 | Which JSON5 crate: `json5` (serde, mature) or `serde_json5`? **Resolved (Phase 0, T0-020): `json5` 1.3. Amended (Phase 1, T1-020): content and scenarios are parsed by `il_data::json5`, an own span-carrying parser, because diagnostics and merge provenance need a position per field; the `json5` crate remains only as a dev-dependency for test fixtures.** | TDD §3 | Phase 1 |
| OQ-8 | Audio crate: `kira` (game-oriented) or `rodio`? **Resolved (T2-100, 2026-09-07): `kira` 0.12.4 in `il_audio`, sound sets as content (`content/sounds/`, Modding SDK §4.14), placeholder samples written by `il_cli gensound`; the sim has no audio dependency (`dep_rules.rs`).** | TDD §12 | Phase 2 |
| OQ-9 | `RegimentSetup.position` / `facing_deg` were added in Phase 0 to place regiments without deployment zones (SAD T-7). Remove them in T2-070, or keep them as an optional scenario-file override that skips deployment for tests? *Phase 1 note (T1-083): every scenario in `tests/scenarios/`, the determinism test and the `il_cli bench` generator place regiments this way, and T1-030 validates the positions against the map; The decision stays with T2-070, which must keep those tests placing regiments somehow.* **Resolved (T2-070):** kept as an optional pre-deploy override; a fully pre-placed setup starts in Battle, anything else goes through the deployment phase (SIM-FLOW-011). | TDD §4.2 | Phase 2 |
| OQ-10 | How does a game's Rust rules crate reach the binaries: one thin launcher per game, or a compiled-in registry of games chosen by a flag? **Resolved (T4-001, 2026-12-07): a compiled-in registry. A crate outside the `il_` prefix, `games_registry`, lists every game's rules crate by manifest id and both binaries ask it; the traits live in the sim crate that calls them. Nothing is built until a first trait exists (the event and mission traits of Phase 7, REQ-MOD-012); until then games are data-only and `il_cli new game` scaffolds no `rules/`.** | Agent Interface Spec §4 | Phase 4 (T4-001) |
| OQ-11 | Where does offscreen capture live: in `il_app` (which already links the renderer and the UI) or in `il_cli` (one tool for agents, but it would link the GPU crates)? **Resolved (T4-003, 2026-12-07): in `il_app`, in an offscreen mode that opens neither a window nor an audio device. `il_cli` links no GPU crate and keeps building anywhere; `il_app` must therefore compile on Linux in that mode, for the software-adapter job.** | Agent Interface Spec §7 | Phase 4 (T4-003) |
| OQ-12 | Do Windows and Linux print equal hash logs for the flagship corpus on `f32`? Recorded when the Linux job first runs; it informs Phase 8. **Answered (T4-014): No. On the first green run of both jobs (2026-12-07, commit `0ff2803`; `windows-2025` against `ubuntu-26.04` with glibc 2.43, rustc 1.98.1 on both) the one-thread hash logs of `move_reform_2000`, `perf_10k` and `large/perf_20k` differ from their first logged tick, and `idle_1000` is equal. On Ubuntu 24.04 (glibc 2.39, WSL) `idle_1000` differs as well, from its first logged tick, so two Linux C libraries do not agree with each other either. Each platform is deterministic against itself at one and at eight threads. The difference is the platform's maths library (the trigonometry and `exp` behind `il_core::scalar`), not the simulation's order of work. Cross-platform lockstep therefore needs maths that does not come from the C library (REQ-TECH-009's fixed-point `Scalar`, or one software implementation of the functions) before Phase 8; nothing in Phases 4 to 7 depends on it (REQ-PLAT-004). Measured again with the guard and acceptance (T4-050, T4-051; 2026-12-08): the target PC and the hosted Windows runner print equal logs; the hosted Linux runner (glibc 2.43) and Ubuntu 24.04 (glibc 2.39) agree with neither and not with each other, so the hash goldens are a set a system that names the maths library it was recorded with, and a machine with another only warns (Agent Interface Spec §9). The difference reaches outcomes, not only hashes: the flagship band `ai_vs_passive` (the AI must win 70 % of 50 seeds) holds in 36 seeds on Windows, in 14 on the hosted Linux runner and in none on Ubuntu 24.04, so the nightly's full acceptance of the flagship passes on Windows and fails on Linux. A game tuned on one platform is therefore not known to hold on another, which Phase 4's agent meets as soon as it works on Linux for players on Windows: whether the maths is made the engine's own before Phase 8 was open with the owner, who decided on 2026-12-09 that it is. **Resolved (T4-053, 2026-12-09): yes, they print equal logs, since the simulation's `sin`, `cos` and `atan2` are the engine's own (`il_core::scalar`, TDD §2.2: `f64` arithmetic that IEEE 754 fixes to the last bit, and no call into a C library; a clippy rule keeps the platform's functions out of the simulation crates). With them the target PC and Ubuntu 24.04 print the five golden battles to the same bytes and the same fingerprint `1076cd804de2fc58`, `ai_vs_passive` holds in 39 of 50 seeds on both, and the hash goldens are one set that the guard holds every system to (Agent Interface Spec §9). What is measured is x86-64 on Windows and on Linux; another processor family follows the same standard and has not been run. Fixed point (REQ-PLAT-004) is therefore no longer what equal results across systems wait for; whether Phase 8 still wants it is that phase's question.** | TDD §17 | Phase 4 (T4-014) |
