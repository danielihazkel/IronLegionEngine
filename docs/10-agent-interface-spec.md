# Iron Legion Engine — Agent Interface Spec

| | |
|---|---|
| **Version** | 0.1 |
| **Status** | Draft. §1 to §5.1 and §12 are decided (T4-001 completed §4 and §5.1 on 2026-12-07); §6 to §11 state the shape and are completed by the spec-first tasks T4-002 to T4-004 before their implementing tasks start. |
| **Upstream** | [PRD](01-prd.md) §1, §3, §4, §4.1 (REQ-VIS-007, 024, 025, 030..033, REQ-AGT-*), §5 (REQ-PLAT-006), §29 (REQ-TEST-007) |
| **Tasks** | [Task list, Phase 4](09-tasks-phase-3-5.md#phase-4--agent-interface) |
| **Glossary** | [00-glossary.md](00-glossary.md) |

## 1. Purpose

Since PRD v0.3 the engine's primary user is an AI agent that builds a game from a written brief without human help. This document owns what that agent touches: the layout of a game folder, the command surface, the output contract, the play protocol, captures, the asset pipeline, the guard and acceptance commands, and the documents and kit an agent starts from. It does not restate simulation rules ([Simulation Spec](03-simulation-spec.md)), content fields ([Modding SDK](06-modding-sdk-spec.md)) or Rust types ([TDD](04-tdd.md)); it links to them.

"Agent" here means a coding agent with a shell and a file system, such as Claude Code. Nothing in the engine depends on which one (REQ-AGT-050).

## 2. Decisions locked (owner, 2026-12-07)

| # | Question | Decision |
|---|---|---|
| D-1 | How far may a game-making agent reach? | Anything, engine crates included (REQ-VIS-025). |
| D-2 | How are art, sound and music made? | One source-agnostic asset pipeline plus procedural generators as the built-in offline path (REQ-AGT-030, 031). |
| D-3 | How does an agent see and drive a running game? | A headless play protocol plus offscreen captures first; the scripted application after (REQ-AGT-010, 020, 021). |
| D-4 | Where does this work sit in the roadmap? | A new phase before the campaign, so the campaign is built agent-first. |
| D-5 | Where does an agent-made game live, and what protects the engine? | In this repository under `games/<id>/`; engine changes are ordinary commits that keep the full suite green and update the documents (REQ-VIS-024, REQ-AGT-040). |
| D-6 | What is a done-criterion? | A command an agent can run and read. Checks by the owner's eye or ear are optional spot checks in docs/08 (REQ-TEST-007). |
| D-7 | How does Phase 3 close? | Its two owner-gated boxes (T3-032, T3-064) are rewritten as automated checks and close when Phase 4 delivers the performance capture and the offscreen capture; T3-080 follows. |
| D-8 | What proves the interface? | An agent in a fresh session builds a second, battle-only game from a one-page brief with no human help (REQ-AGT-051). |
| D-9 | Where do agents run? | On Windows as today, and the headless tools also on Linux in CI; the windowed application stays Windows-only until Phase 8 (REQ-PLAT-006). |
| D-10 | Built for which agent? | An agent-neutral core (commands, JSON, Markdown) with a thin Claude Code kit on top. No MCP server unless a later need shows. |
| D-11 | What happens to tools made for human creators? | Could. The built map editor is kept working; each editing capability exists first as a headless command (REQ-AGT-032). |
| D-12 | Lua? | Dropped. Campaign events and missions are game Rust behind engine traits (REQ-MOD-012). |
| D-13 | Phase numbers? | Agent interface is Phase 4; campaign 5 (MVP); fantasy and siege 6; modding and tooling 7; multiplayer and platforms 8. |
| D-14 | Who plays the games? | Humans. Agents play through the protocol to test and balance, with a fair view and a debug view (REQ-VIS-033). |
| D-15 | Does the proof include an engine change? | Yes, one small one, made under the guard. |
| D-16 | The proof game's setting? | Joshua and Israel's conquest of Canaan (`games/canaan/`, brief in `docs/briefs/canaan.md`). |

## 3. What is built, seen from the agent (review of 2026-12-07)

Phases 0 to 2 are complete and Phase 3 is built except for its exit audit (24 of 27 task boxes ticked; the three open ones wait on checks only the owner could make). The table reads that work as an agent would meet it today.

| Area | Built | Usable by an agent today | Gap | Closed by |
|---|---|---|---|---|
| Content as JSON5 with schemas, registries, overrides, mods (T1-020..027) | yes | Yes: files in, `il_cli validate` out with file, line, column | Text output only, no stable diagnostic codes or fix hints; nothing lists the kinds, fields or tunables; schema fields are not all described | T4-010, T4-011 |
| Headless battle: `run`, hashes, snapshot and restore, determinism corpus (T0-040, T0-050, T2-112, T3-026) | yes | Yes | The corpora are wired to the flagship's `tests/scenarios/`; a second game has no place to put its own | T4-012, T4-050 |
| Outcome bands and `autoresolve` with a JSON result (T2-071, T2-110) | yes | Yes: the best tools an agent has for balance today | No sweep over content overrides; a band file per question is the only way to ask | T4-023 |
| Scripted command streams in scenario files (T1-081) | yes | Yes, but blind: the script is written before the battle runs | No way to look, decide and order during a battle | T4-002, T4-020..022 |
| State of a battle at a tick | hash, result, events in the app's panel | No: only the hash and the final result reach a file | No state export, no event log, no picture without a GPU | T4-013 |
| Battle AI (T2-080..082, T3-010) | yes | Yes, as the opponent in every playtest | Its plan is visible only in the `Ctrl+F6` overlay | T4-021 (plan in the debug view) |
| Renderer, LOD tiers, render and sim threads (T1-050..054, T3-030..032) | yes | No: it draws only into a window | No offscreen target; the decision of T3-031 against a software-adapter frame test is reversed by D-3 | T4-003, T4-030 |
| Frame rate and tick time (T2-111, T3-024, T3-031, T3-032) | `bench` headless; FPS by the owner's `F12` screenshots | Half: tick time yes, frame rate no | T3-032's box has waited on the owner's sweep since 2026-10-02 | T4-032 |
| Battle UI, menus, custom battle builder, settings (T2-090, T2-091) | yes | No: mouse and keyboard only. Panels do draw headless in `crates/il_ui/tests/` | No script drives the application; the widget tree is not exposed | T4-031 |
| Audio router and zoom mixing (T2-100) | yes | Router unit tests only; the check is a listening walkthrough | No log of what played; no measurement of samples | T4-033 |
| Maps: `genmap` presets, the GUI editor and its session API (T3-060..064) | yes | Partly: `rome:valley_crossing` was built by an agent through the Rust session API inside a test | The tools are reachable only from Rust or the GUI; `il_editor` links the renderer and the UI | T4-043 |
| Art: `genart` (T1-051, T3-031) | flat placeholder sheets for the flagship's units | Regenerate only | No way to describe a new unit's look, import outside art, or check a sheet | T4-004, T4-040, T4-041 |
| Sound: `gensound` (T2-100) | placeholder samples for the flagship's sound set | Regenerate only | The same gap for sound; music has no generator at all | T4-042, T5-060 |
| Saves and replays (T2-101, T3-070) | yes | `replay --verify` yes; the quick save is a key press | Covered by the play protocol's snapshot | T4-022 |
| Game-specific Rust (`game/rules`) | an empty crate | Unproven: nothing shows how a second game's crate reaches the binaries (PRD OQ-10) | | T4-001, T4-071 |
| Lua host (`il_script`) | never built | — | Retired (D-12); SDK §5 and TDD §13 now describe the event and mission traits | done (T4-005) |
| Tests and CI (T0-051, nightly) | Windows runners | `cargo test --workspace` (about 8 minutes), clippy, fmt | No single command equal to what CI runs; no Linux | T4-014, T4-051 |
| Documents | the source of truth, kept in step with the code | Yes, for engine work | docs/08 is a set of walkthroughs for a person at a window; nothing describes the loop from a brief to an accepted game | T4-052, T4-060 |
| Done-criteria that needed the owner | T1-062 (the M4 check, never signed off), T2-090, T2-091, T2-100, T3-024, T3-025, T3-030, T3-031 ticked on the owner's observation; T3-032 and T3-064 still open | — | Each gets a command twin; the ticks stand | T4-052; T3-032 by T4-032, T3-064 by T4-030 |

What needs no change: the determinism rules and the Command and Event boundary (ADR-005) are exactly what an agent needs, since every battle is reproducible from a file and a seed; the flagship-as-a-mod rule (ADR-011) is what makes a second game possible at all.

## 4. A game folder

The flagship stays in `game/`. Every other game is a folder beside it (REQ-VIS-024):

```
games/<id>/
  mod.json5        manifest: id, namespaces, engine version (Modding SDK §2)
  content/         JSON5 content, the same kinds as game/content/
  assets/          what the engine loads: sheets, samples, heightmaps (pipeline output, committed)
  assets_src/      what the pipeline reads: recipes and imported sources (§8)
  maps_src/        map scripts (§8.4)
  locale/          strings
  rules/           optional Rust crate: game rules behind engine traits (not before the first hook, see below)
  scenarios/       scenario files; scenarios/bands/ holds the outcome bands
  shots.json5      the capture list (§7.1)
  accept.json5     the acceptance manifest (§10)
  BRIEF.md         the brief the game was built from
  BUILD_REPORT.md  what was built, the engine commits made for it, the friction met
  CLAUDE.md        from the template (§11)
```

**What makes a folder a game** (T4-001, decided 2026-12-07). A game is a mod root (Modding SDK §2) that also carries `accept.json5`. The manifest gains no field for it: `docs/schemas/mod-manifest.schema.json` is unchanged and stays closed to unknown fields, because a second place that says "this is a game" could only disagree with the files that are there.

- **Selecting a game.** `--content-root games/<id>` on `il_cli` and `il_app`, where `game` is the default today; `--mod <dir>` adds roots after it. A game that builds on another root's content names it under `dependencies` in its manifest and lists that root in `accept.json5` `mods`.
- **`accept.json5`** (`docs/schemas/accept.schema.json`) is what acceptance checks (§10): `scenarios` and `bands`, folders or single files (defaults `scenarios` and `scenarios/bands`); `band_seeds` (50); `shots` (`shots.json5`); extra `mods`; and `minimums`, the least the game must contain: counts of `factions`, `units`, `formations`, `abilities`, `maps`, `scenarios`, `bands` and `shots`, and `ability_effects`, the effect kinds that one of the game's abilities must use and one of its unit types must carry. Counts are of what the game folder itself defines, not of what it inherits. Every field is optional and `{}` accepts every default. Paths are relative to the game folder, use forward slashes and may climb out of it with `..`.
- **A brief's minimums.** A brief ships a file of the same shape holding only `minimums` (`docs/briefs/<game>.accept.json5`). `il_cli accept --brief-manifest <file>` requires each of the game's own minimums to be at least the brief's, so a game cannot pass by lowering its own bar.
- **`shots.json5`** (`docs/schemas/shots.schema.json`) is the capture list (§7.1): a default `size` and, per shot, a `name` (the file stem), a `scenario`, a `tick`, a `camera`, and optionally `seed`, `ai` (the players handed to the engine AI, or `"all"`), `observer` (the side whose fog of war applies), `overlays`, `ui` and `size`. A camera is a placement (`center` in metres, `zoom` in pixels per metre from 2 to 96, `rotation` in quarter turns) or a fit: `map`, `armies`, `army` with a `side`, or `regiment` with a `side` and a `regiment`, each with `margin_m` and `max_zoom`. Overlays carry the names of their bindings without the `debug_` prefix (docs/08 §3). T4-003's capture schema reuses this camera and overlay vocabulary and defines none of its own.
- **The flagship.** `game/accept.json5` names `../tests/scenarios` and `../tests/scenarios/bands`, and `game/shots.json5` lists its standard captures; T4-012 writes both. Their intended content is `docs/schemas/examples/accept.flagship.json5` and `shots.flagship.json5`.

Worked examples for this section and for §5.1 are the files under `docs/schemas/examples/`, named `<schema>.<case>.json` or `.json5`. `tests/tests/content.rs` validates each against `docs/schemas/<schema>.schema.json` (`schema_examples_match_their_schemas`) and checks what the schemas must refuse.

**The game rules crate** (PRD OQ-10, resolved 2026-12-07: the mechanism is decided, and it is built with the first hook). Game-specific Rust (REQ-VIS-020, REQ-MOD-012) lives in `games/<id>/rules/`, the flagship's in `game/rules/` (crate `game_rules`, empty today). It reaches the binaries through one compiled-in registry:

- The traits a game implements are defined in the sim crate that calls them: campaign events and missions in `il_sim_campaign`, a battle hook in `il_sim_battle` if one is ever needed. A rules crate therefore depends on sim crates and on nothing presentation-side, and its code is under the determinism checklist (TDD §18). `dep_rules.rs` checks `game/rules` today and every `games/<id>/rules` from the moment it exists (SAD §5.2).
- One crate outside the `il_` prefix, `games_registry`, depends on every rules crate and holds a list, kept by hand, of manifest id and constructor. `il_cli` and `il_app` ask it for the rules of the content root's manifest `id`; a game without an entry gets the engine's defaults. No `il_*` manifest names a rules crate, so REQ-VIS-020 holds exactly as `dep_rules.rs` checks it; the registry is the one place where the engine's binaries and a game's code meet.
- The manifest gains `rules_crate` (the crate's name) at the same time, so that acceptance fails a game whose manifest names a crate the registry does not hold.
- Rejected: one launcher binary per game (it multiplies what the guard builds and gives each game its own `il_cli`), and a build script that scans `games/` (the build would depend on which folders exist, and a scaffold command can edit a list).
- **Nothing of this is built yet.** No trait for a game to implement exists, so a registry would hold nothing. `il_cli new game` scaffolds data-only games (T4-012 has no `--rules`), and the proof game's engine change, the `fear` effect, is an engine rule driven by data, not a hook. The task that adds the first trait (the event and mission traits of Phase 7, REQ-MOD-012) adds `games_registry`, the manifest field, the `--rules` scaffold and the `games/*/rules` workspace members.

**Engine changes made for a game** (REQ-VIS-025) follow the repository's rules without exception: the rule text first in the Simulation Spec or TDD, the code, the determinism checklist (TDD §18), tests, documents in the same commit, the guard green (§9). The game's `BUILD_REPORT.md` lists each such commit. A change that moves a flagship hash golden or an outcome band is a rule change and says so in its commit.

## 5. The command surface

`il_cli` is the agent's tool. `il_app` is the human player's window, and the agent's only when a real frame or a UI flow is the thing under test.

| Command | Purpose | State |
|---|---|---|
| `il_cli validate <roots…>` | Load and check content; diagnostics with file, line, column | built (T1-027) |
| `il_cli run <scenario>` | Step a battle, print tick hashes, snapshot and restore | built (T0-040) |
| `il_cli autoresolve <scenario>` | Fight to the end with the engine AI; `BattleResult` as JSON; record a replay | built (T2-071, T2-101) |
| `il_cli bands <dir>` | Outcome bands over seeds; a report file with `--report` (§5.1) | built (T2-110) |
| `il_cli replay <file> --verify` | Re-simulate a recording | built (T2-101) |
| `il_cli bench` | Per-stage tick cost, baseline comparison, peak memory | built (T1-080, T3-025) |
| `il_cli genmap`, `genart`, `gensound` | Placeholder map, sheets and samples for the flagship | built; become recipes of `map` and `assets` (T4-041..043) and stay as aliases while the flagship's files reproduce byte for byte |
| `--json` on every subcommand; `il_cli explain <code>`, `explain --list` | The output contract of §5.1 | built (T4-010) |
| `il_cli describe …`, `il_cli schema <kind>` | List and describe kinds, fields, tunables, Commands, AI inputs, registries | T4-011 |
| `il_cli new game <id>` | Scaffold `games/<id>/`, valid and playable at once | T4-012 |
| `il_cli inspect <scenario>`, `il_cli plot` | State and events at a tick as JSON; a schematic PNG without a GPU | T4-013 |
| `il_cli sweep` | A scenario over seeds and content overrides; outcome statistics | T4-023 |
| `il_cli play` | The play protocol of §6 | T4-020..022 |
| capture (`shot`), the scripted application, the widget tree, the performance report, the sound log | §7 | T4-030..033 |
| `il_cli assets import / pack / lint / sheet / gen` | The asset pipeline of §8 | T4-040..042 |
| `il_cli map apply / check / plot` | Map scripts (§8.4) | T4-043 |
| `il_cli accept <game dir>` | Is this game complete and working? (§10) | T4-050 |
| `il_cli guard` | Is the engine still whole? What CI runs (§9) | T4-051 |

### 5.1 Output contract (T4-001; built in T4-010)

**The switch.** Every subcommand takes `--json`. With it the command prints exactly one JSON document on standard output, the envelope below, and everything written for a person (progress, tables, the hash lines of `run`) goes to standard error. Without it the output is what it was before Phase 4, byte for byte: CI and the tests read it. Raw report files are written by `--report <PATH>` on `bands`, `bench` and `autoresolve`. Before T4-010 that flag was spelled `--json <PATH>`; it was renamed so that `--json` means one thing everywhere (decision, owner, 2026-12-07). The files keep their shape.

**The envelope** (`docs/schemas/cli-output.schema.json`; whole examples in `docs/schemas/examples/cli-output.*.json`):

```json
{
  "ok": false,
  "command": "validate",
  "engine_version": "0.1.0",
  "exit_code": 1,
  "data": { "roots": ["game", "games/canaan"], "mods": ["rome", "canaan"], "errors": 1, "warnings": 0,
            "content_hash": null, "mod_list_hash": null },
  "diagnostics": [
    { "code": "content.unknown_reference", "severity": "error",
      "file": "games/canaan/content/factions/israel.json5", "line": 12, "column": 5, "field": "units[2]",
      "message": "unknown reference canaan:shofar_bearer (unit type)",
      "expected": null, "hint": "nearest: canaan:shofar_bearers" }
  ]
}
```

| Field | Meaning |
|---|---|
| `ok` | `true` exactly when `exit_code` is 0. |
| `command` | The subcommand as typed (a nested one as `assets lint`); `il_cli` when the command line could not be parsed. |
| `engine_version` | The workspace package version. |
| `exit_code` | The process exit code, repeated so that a saved document explains itself. |
| `data` | The command's result, shaped per command in the schema (`run`, `validate`, `bench`, `bands`, `autoresolve`, `replay`, the generators, `explain`; each later command adds its shape with its task). `null` when the command stopped before it had a result. |
| `diagnostics` | Every problem found, in the order met. When `ok` is false at least one entry has severity `error`: the reason for a failure is always here, even when `data` holds the detail (a band that did not hold, a replay that diverged, warnings that were denied). |

A diagnostic always has `code`, `severity` (`error` or `warning`) and `message`, and has `file`, `line`, `column` (both 1-based), `field` (the path of the offending field inside the file), `expected` and `hint` when they are known. `message` is the sentence the text output prints; `hint` is the code's standing fix hint or a more specific one (a nearest match).

Rules that hold for every command:

- **Paths.** `file`, and every path in `data`, can be opened from the directory the command ran in: relative to it when the file lies under it, absolute otherwise, always with forward slashes. (The text output keeps its mod-relative form, `badmod/content/units/broken.json5:4:3`.)
- **Numbers.** A hash is a string of sixteen lowercase hexadecimal digits, as the text output prints it, so that no reader rounds it; ticks, counts, ids and seeds are JSON numbers, as scenario files write them.
- **Determinism.** The same input gives the same bytes: keys in a fixed order, lists in a defined order, and no timestamp, duration or absolute path in `data` unless the command is about them (the timings of `bench`, the time written in a replay header).
- **Warnings** never change the exit code unless the command was asked to deny them (`validate --deny-warnings`).
- **A command line that does not parse** still prints an envelope under `--json`: `command` is `il_cli`, `data` is `null`, there is one `cli.usage` diagnostic and the exit code is 2. `--help` and `--version` print text and exit 0 either way.
- **Compatibility.** Within a schema version (`x-schema-version`) fields are only added; a removal or a rename raises the version.

**Exit codes** are the same for every subcommand, so that an agent can tell "my game is wrong" from "I called it wrong" from "this machine cannot do that":

| Code | Meaning | What the agent does |
|---|---|---|
| 0 | The command did its job and found nothing wrong | goes on |
| 1 | A fault in the game's files: what was checked is wrong | fixes the files the diagnostics name |
| 2 | Anything else that stopped the command | fixes the invocation or the environment, or raises a cap |
| 3 | A capability is missing on this machine (no graphics adapter, no audio device) | runs it elsewhere; the game is not at fault |

A command that ran to its end with an error diagnostic exits 1; one that was stopped exits with the code of what stopped it. The failures the tool has today, by kind (the second column is the exit code before T4-010):

| Failure | Before | Contract | Diagnostic area |
|---|---|---|---|
| Content does not load: a diagnostic of severity error from the data pipeline, in `validate` or in any command that loads registries | 1 | 1 | `schema`, `content`, `merge`, `mod`, `locale` |
| `validate --deny-warnings` with a warning | 1 | 1 | `check`, beside the warnings |
| A scenario or band file that does not parse, lacks a block or holds a bad value | 1 | 1 | `schema` |
| A battle the simulation refuses to set up (`SetupError`) | 1 | 1 | `setup` |
| `bands`: an assertion did not hold | 1 | 1 | `check` |
| `replay --verify`: a hash diverged | 1 | 1 | `check` |
| `bench --strict`: a stage slower than the baseline allows | 1 | 1 | `check` |
| **A path given on the command line does not exist, or cannot be read or written** | 1 | **2** | `cli` |
| **A flag value the command refuses** (`bench --soldiers`, `genmap --size`, `--ai`, an unknown preset) | 1 | **2** | `cli` |
| **`replay`: the file is not a replay, is of another schema version, or was recorded with other content** (without `--force`) | 1 | **2** | `cli` |
| A command line that does not parse | 2 | 2 | `cli` |
| `autoresolve`: the tick cap was reached before the battle ended | 2 | 2 | `cli` |

The three rows in bold changed their exit code in T4-010. They are the failures of a wrong invocation, and neither CI nor a test read their old value. A folder named on the command line (`--content-root`, `--mod`, the roots of `validate`) that does not exist is one of them: before, the loader skipped it and reported the content as missing.

**Diagnostic codes.** A code is `area.problem` in lower case with underscores (`content.unknown_reference`, `setup.over_cap`): a name, not a number, so that a transcript reads without a lookup (decision, owner, 2026-12-07). There is one code per kind of problem whose fix differs. A code is never renamed and never reused once shipped; one that is no longer raised stays in the list, marked retired.

| Area | Problems in | Raised by |
|---|---|---|
| `schema` | one file's own text and shape: syntax, type, range, an unknown or a missing field | `il_data` |
| `content` | what the files say together: ids, references, duplicates, cross-field rules | `il_data` |
| `merge` | override directives (`$from`, `$override`, `$delete`, the list directives) | `il_data` |
| `mod` | manifests, dependencies, load order | `il_data` |
| `locale` | string tables | `il_data` |
| `map` | a map document: the map editor's checks (`il_cli map check` prints them from T4-043 on) | `il_editor`, from `il_data`'s table |
| `setup` | a battle the simulation refuses or adjusts (`SetupError`, `SetupWarning`) | `il_sim_battle` |
| `command` | a Command the simulation rejects (`RejectReason`, `AbilityFail`) | `il_sim_battle` |
| `check` | a check that ran and did not hold: a band, a replay, a bench comparison, denied warnings | `il_cli` |
| `cli` | the invocation and the environment: usage, paths, caps, capabilities | `il_cli` |

`asset`, `capture`, `play`, `accept` and `guard` are reserved for the tasks that build those commands. The codes live in a table beside the code that raises them (`il_data::codes`, `il_sim_battle::codes`, `il_cli::codes`; TDD §3.5), each entry with a title, a paragraph and a fix hint, made by a macro so that a code cannot exist without its entry. `il_cli explain <code>` prints one entry and `il_cli explain --list` all of them. The list of shipped codes (84 at T4-010) is a table in Modding SDK §3.6 that a test compares with `explain --list`: removing or renaming a code fails the test until the document changes too, and this section forbids that change.

## 6. The play protocol (T4-002 completes, T4-020..022 build; campaign in T5-028)

`il_cli play` holds one session and speaks JSON Lines on standard input and output: one request per line, one response per line, each carrying the protocol version.

| Request | Effect |
|---|---|
| `load { scenario \| setup, seed?, threads?, ai: [players] }` | Build the world; the named players are the engine AI's, the rest the agent's |
| `step { ticks \| until: { event \| phase \| tick } }` | Advance; the response carries the tick, the hash and the events since the last response |
| `observe { as: player n \| "debug", detail }` | The state: a fair view under that player's fog, or everything including the AI's plans |
| `command { player, kind, … }` | Any Command a player may issue, in the scenario file's command shape; the response says accepted or rejected with the reason |
| `snapshot { name }`, `restore { name }` | Branch a battle to try two orders from one moment |
| `result` | The `BattleResult` once the battle has ended |
| `record { replay?, scenario? }` | Write the session as a replay and as a scenario file with its commands scripted |
| `quit` | End the session |

Rules: a session is as deterministic as a scenario file (commands are stamped at the session's own tick, and a recorded session replays to the same hashes); the fair view never contains what that player's fog hides; observations validate against `docs/schemas/observation.schema.json`; a batch mode reads the requests from a file. The protocol holds no wall clock: the agent may think for as long as it likes between steps.

## 7. Seeing and measuring (T4-003 completes, T4-030..033 build)

### 7.1 Captures

A capture renders a battle at a tick, or a UI screen, into a PNG without a window, with a sidecar JSON saying what was drawn (tier, soldiers and blocks drawn, the camera, the adapter used). The camera is given as a centre, zoom and rotation, or as a fit (`map`, `army n`, `regiment r`). A game's `shots.json5` lists its standard captures: scenario, tick, camera, overlays. Adapter choice is explicit: a GPU when there is one, else the software adapter (PRD A-7); with neither, exit code 3. Captures are for inspection and for structural checks (not blank, the sidecar's counts equal the snapshot's); pixels are never compared across adapters. PRD OQ-11 (whether capture lives in `il_app` or `il_cli`) is T4-003's to settle; the proposed answer is `il_app`, which already links the renderer and the UI, so that `il_cli` stays free of GPU crates and builds anywhere.

### 7.2 The scripted application and the widget tree

`il_app --script <file>` runs a list of steps (open a screen, click a widget named by its locale key or id, press a bound action, wait for ticks or for an event, capture, dump the widget tree), in a window or offscreen. The widget tree is JSON: id, rectangle, locale key, enabled, value. It is how an agent tests that a battle can be set up, fought and ended through the UI a human player will use.

### 7.3 Performance capture

`--perf-report <file>` runs a scenario for a number of ticks and writes frame rate, frame time and tick time (mean, p95, max), per zoom step when a sweep is asked for; `--assert` thresholds fail the command. On a software adapter the report is marked as not measuring the GPU.

### 7.4 Sound

`--audio-log <file>` writes every decision of the sound router (time, sound, gain, pan, why) with or without an audio device; `il_cli assets lint` measures every sample (peak, loudness, length, silence, DC offset, loop seam). Assertions on the log replace the listening check.

## 8. The asset pipeline (T4-004 completes, T4-040..043 build)

1. **Sources** live in `assets_src/`: recipes (JSON5) for the procedural generators, and imported files (PNG frames or grids, WAV) from any outside tool.
2. **`assets gen`** runs the recipes. A soldier recipe describes layers (body, clothing, armour, helmet, shield, weapon, mount or vehicle), a palette, and the states and frames; the generator draws the eight facings. A sound recipe describes a small synthesis graph (oscillators, noise, envelopes, filters, layers). Generation is integer arithmetic and prints the same bytes on every machine.
3. **`assets import`** and **`assets pack`** turn frames into the sheets and the `sprite-set` / `sound-set` content the engine loads (Modding SDK §4.12, §4.14).
4. **`assets lint`** checks what a human would see or hear at a glance: sheet sizes and facing counts against the sprite set, a soldier's contrast against every zone colour it can stand on, silhouette size at the three detail tiers, that facings differ from each other and units from each other, sample peaks and lengths. Each failure is a diagnostic code.
5. **`assets sheet`** writes contact sheets (every state and facing of a unit; every unit of a faction side by side) for the agent to look at.

### 8.4 Map scripts

A map script is a JSON5 list of the editor's operations (new map, height dabs, zone paint, river, road, polygon, deployment zone, edges, metadata). `il_cli map apply` runs it through the same session code the GUI editor calls and writes the map exactly as the editor's Save does; `map check` prints the editor's diagnostics; `map plot` draws the map and its nav grid without a GPU. To make this possible the document, brush, raster, vector, tools and diagnostics modules of `il_editor` move into a crate with no renderer or UI dependency that both `il_editor` and `il_cli` use (T4-043; the SAD §5.2 rule and `dep_rules.rs` row come with it).

## 9. The guard (T4-051)

`il_cli guard` is the one command that answers "is the engine still whole?": format, clippy with warnings denied, the workspace tests (dependency rules and the determinism corpus among them), the flagship's hash goldens, a smoke run of the flagship outcome bands, and the bench comparison as a warning. CI calls the same command, so a green guard on the agent's machine means a green push. `--quick` runs the subset that fits in a minute for use between edits. The guard also fails when a simulation crate changed and no file under `docs/` did.

## 10. Acceptance (T4-050)

`il_cli accept <game dir>` reads the game's `accept.json5` and writes `target/accept/<id>/report.json` and a Markdown summary. It runs, and each must pass: validation with warnings denied; the asset lints; every scenario twice with equal hashes at one and eight threads and through a restore; the game's outcome bands; the result reconciliation; the string check (no missing locale key); the capture list, with the structural checks; and the manifest's own minimums (so many factions, units, maps, bands). A brief may ship a manifest of minimums that the game's own must contain, which is how a proof is held to its brief.

## 11. Documents and kit (T4-060, T4-061)

- **The agent guide** (`docs/11-agent-guide.md`, written by T4-060): the loop from brief to accepted game (read the brief; scaffold; write content; make assets; make maps; validate; play and inspect; tune with bands and sweeps; capture and look; accept; report), the pitfalls, and how to change the engine safely. A test keeps its command list equal to `il_cli`'s.
- **Templates**: the `CLAUDE.md` a scaffolded game folder gets, and the `BUILD_REPORT.md` skeleton.
- **The Claude Code kit**: skills under `.claude/skills/` for the four recurring jobs (new game, playtest, make assets, engine change). Each is a short pointer into the guide and the commands, never a second source of truth.

## 12. The proof (T4-070..072)

The brief `docs/briefs/canaan.md` is one page: the setting (the Israelite tribes under Joshua against the Canaanite city-state coalition, late Bronze Age), two factions, four to six unit types (among them tribal spearmen, slingers, and the Canaanite chariots), one map (the Waters of Merom, where Joshua 11 sets the battle against the chariot coalition), the outcome bands the game must hold, the capture list, and one mechanic the engine lacks: the shofar blast, an ability with the `fear` effect (an area morale shock), which the engine today refuses as "not executable before Phase 6". The agent brings that one effect forward under the guard.

The proof is run in a fresh session that is given the repository and the brief's path and nothing else. It passes when `il_cli accept games/canaan` and `il_cli guard` are green in CI on Windows and Linux, the session's transcript shows no human message after the brief, and the friction log has been turned into fixes or tasks (T4-072).
