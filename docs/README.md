# Iron Legion Engine — Documentation

[![ci](https://github.com/danielihazkel/IronLegionEngine/actions/workflows/ci.yml/badge.svg)](https://github.com/danielihazkel/IronLegionEngine/actions/workflows/ci.yml)

Design documents for the Iron Legion Engine, a Rust 2D strategy engine for turn-based grand campaigns with real-time battles of tens of thousands of individually simulated soldiers. Since PRD v0.3 (2026-12-07) the engine's main user is an AI agent that builds a whole game from a written brief without human help; humans play the games.

## Document map

| # | Document | Owns | Status |
|---|---|---|---|
| 00 | [Glossary](00-glossary.md) | Every shared term. Other docs link here, never redefine. | v0.2 |
| 01 | [Product Requirements Document](01-prd.md) | *What* and *why*. All `REQ-*` IDs, priorities, phases, roadmap, risks, open questions. All numbers (tick rate, caps, performance ladder) are stated here once. | v0.3 |
| 02 | [Software Architecture Document](02-sad.md) | *Shape*. Crates, dependency rules, runtime loops, data flow, concurrency model, determinism rules, decision log. | v0.1 |
| 03 | [Simulation Design Spec](03-simulation-spec.md) | *Rules*. Every battle and campaign rule as a numbered `SIM-*` item with formulas and named tunables. | v0.1 |
| 04 | [Technical Design Document](04-tdd.md) | *How*. Rust types, traits, components, systems, schedule, schemas, budgets, tests, per subsystem. | v0.1 |
| 05 | [Networking Architecture Spec](05-networking-spec.md) | Future lockstep multiplayer and what the single-player code must already do for it. | v0.1 |
| 06 | [Modding SDK Spec](06-modding-sdk-spec.md) | Mod packages, manifests, override semantics, diagnostic codes, content reference, events and missions as game Rust, editors. | v0.1 |
| 07 | [Task List, Phases 0–2](07-tasks-phase-0-2.md) | Implementation tasks with done-criteria, sizes, dependencies, and per-phase exit checklists. | active |
| 08 | [How to run](08-how-to-run.md) | In two parts (T4-052): the commands an agent runs (the build, a table of every check with the command that proves it, the headless tools, mods, hot reload, tests), then running the app, its controls and the walkthroughs, optional for a person. | active |
| 09 | [Task List, Phases 3–5](09-tasks-phase-3-5.md) | Phase 3 (scaling), Phase 4 (agent interface) and Phase 5 (campaign layer, MVP) tasks with done-criteria, sizes, dependencies, the Phase 2 carry-over, and per-phase exit checklists. | active |
| 10 | [Agent Interface Spec](10-agent-interface-spec.md) | What an AI agent building a game touches: the decisions of the agent-first revision, the review of what is built, the game folder, the command surface and output contract, the play protocol, captures, the asset pipeline, the guard and acceptance commands, the proof game. | v0.1 draft |
| 11 | [Agent Guide](11-agent-guide.md) | The path from a brief to an accepted game, with the exact command at each step: the loop, reading a diagnostic, playtesting, tuning, looking, acceptance, changing the engine, finishing. It points into 08 and 10 for detail and is held to the command line by tests (T4-060). | v1.0 |
| 12 | [Campaign Guide](12-campaign-guide.md) | The path from a game that fights battles to a game with a campaign: `new campaign`, the map from its script, what a campaign needs of the content, playing it by lines, campaign bands, the five campaign checks of acceptance. It follows the Agent Guide and is held to the command line by the same tests (T5-074). | v1.0 |
| — | [schemas/](schemas/) | JSON Schema drafts for content files referenced by the TDD and Modding SDK. | draft |

The original LaTeX PRD (`../iron_legion_engine_prd.tex`) is v0.1 and is kept for history only.

## Reading order

0. Building a game: start here: the [Agent Guide](11-agent-guide.md), for a campaign the [Campaign Guide](12-campaign-guide.md) after it, then what they point at as the work needs it ([How to run](08-how-to-run.md) §5, [Agent Interface Spec](10-agent-interface-spec.md) §4 to §10, Modding SDK §2 to §4, the schemas).
1. New to the project: [How to run](08-how-to-run.md) → Glossary → PRD §1–3 → SAD §1–6.
2. Implementing a battle system: PRD section for the area → Simulation Spec section → TDD section.
3. Writing content or a mod: Modding SDK → schemas.
4. Preparing multiplayer: Networking Spec §9 checklist first.

## Ownership rules

- A fact lives in exactly one document. Others link to it.
- Requirement IDs (`REQ-<AREA>-nnn`) are defined only in the PRD. Simulation rule IDs (`SIM-<AREA>-nnn`) only in the Simulation Spec. Architecture decisions (`ADR-nnn`) only in the SAD.
- Data field names used in Simulation Spec formulas are the same identifiers used in TDD structs and Modding SDK schemas.
- Every SAD component, Simulation Spec section, and TDD section lists the REQ IDs it satisfies.

## Traceability matrix (PRD area → owning sections)

| PRD area | REQ prefix | SAD | Simulation Spec | TDD | Networking | Modding |
|---|---|---|---|---|---|---|
| Vision, boundary | VIS | §2, §5 | — | §1 | — | §1 |
| Platforms | PLAT | §9 | §2 | §1, §2 | §3 | — |
| Performance | PERF | §2, §10 | §1 | every section's budget | — | — |
| Technology | TECH | §5, §11 | — | §1 | — | — |
| Determinism, sim core | SIM 001–009 | §3, §8, §9 | §2 | §2, §4 | §5, §9 | — |
| World, battle flow, terrain, visibility, weather | SIM 020–053 | §6 | §1, §5, §11, §11a (SIM-WTH), §12, §15.1 (`weather.json5`) | §4, §6 | — | §4 (maps), §4.9 |
| Campaign ↔ battle | SIM 060–064 | §6.3, §6.4, §11 (ADR-016) | §12, §14.5 (SIM-CAMP-044, 045) | §4, §9 | §6 | — |
| Formations | FORM | §5 | §4 (mixed regiments: §4.1 SIM-FORM-011..015) | §4.2, §4.3, §7 | — | §4.2, §4.13 (`scenario.schema.json`) |
| Pathfinding, spatial | PATH | §5 | §5 | §5, §6 | — | — |
| Combat, commanders | CMBT | §5 | §6, §9 | §8 | — | §4 |
| Abilities | ABIL | §5 | §10 | §8 | — | §4 |
| Morale | MOR | §5 | §7 | §8 | — | §4 |
| Fatigue | FAT | §5 | §8 | §8 | — | §4 |
| Campaign | CAMP | §5, §6.3 | §14, §15.1 (`campaign.json5`, `diplomacy.json5`) | §9 | §6 | §4.3, §4.5, §4.6, §4.9, §4.15 (`campaign-map.schema.json`) |
| AI | AI | §5 | §13, §14 | §8, §9 | — | §4 |
| Rendering | RNDR | §5, §6.1 | — | §10 | — | — |
| UI | UI | §5 | — | §11 | — | §1.2 |
| Input | INP | §6.1 | §3 | §11 | — | — |
| Audio | AUD | §5 | — | §12 | — | §4.14, §4.16 (`music-set.schema.json`) |
| Localisation | LOC | §7 | — | §3 | — | §7 |
| Modding | MOD | §7 | — | §3, §13 | §4 | all |
| Saves | SAVE | §7 | §2 | §14 | §5 | §8 |
| Networking | NET | §6.1, §11 | §2, §3 | §4 | all | — |
| Tooling | TOOL | §5 | — | §16, §17 | §5 | §6 |
| Testing | TEST | §9 | §15 | §17 | §5 | §3 |
| Agent interface | AGT | §2, §4, §5.2 (game rules crates), §11 (ADR-017, ADR-018) | — | §3.5 (diagnostic codes and the output path), §10.1 (the offscreen target), §12 (the sound log), §13 (event and mission traits), §15 (the offscreen loop, the script engine, the widget record), §17 (the Linux job) | — | §3.6 (the code table), §5 (events and missions), §6 (headless first); the area is owned by the [Agent Interface Spec](10-agent-interface-spec.md), and each Phase 4 task adds the sections it writes |

## Status legend

`draft` = being written · `v0.x` = reviewable · `accepted` = implementation may start against it.
