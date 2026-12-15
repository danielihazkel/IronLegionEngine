# Iron Legion Engine — Agent Interface Spec

| | |
|---|---|
| **Version** | 1.0 (2026-12-11: as built; Phase 4 closed with the proof, §12) |
| **Status** | As built. Every section describes what the code does: §4 and §5.1 (T4-001), §5.2 to §5.4 (T4-011, T4-013, T4-023), §5.5 (T5-084), §6 (T4-002, T4-020..022), §7 (T4-003, T4-030..033), §8 (T4-004, T4-040..044), §9 (T4-051), §10 (T4-050), §11 (T4-060, T4-061) and §12, the proof and its result (T4-070..072). The campaign's half of the play protocol (§6, T5-028) and music (§8, T5-060) are Phase 5. |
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
| D-15 | Does the proof include an engine change? | Yes, one small one, made under the guard. *As run: two. The owner added a second to the brief on 2026-12-09, when a check showed that no content could hold the marsh band (§12).* |
| D-16 | The proof game's setting? | Joshua and Israel's conquest of Canaan (`games/canaan/`, brief in `docs/briefs/canaan.md`). |

## 3. What is built, seen from the agent (review of 2026-12-07)

Phases 0 to 3 are complete. When this table was written Phase 3 was built except for its exit audit (24 of 27 task boxes ticked; the three open ones waited on checks only the owner could make); it closed on 2026-12-07 through the performance report and the offscreen capture (D-7; T3-032, T3-064, T3-080). The table reads that work as an agent would meet it today.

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
| Battle UI, menus, custom battle builder, settings (T2-090, T2-091) | yes | No: mouse and keyboard only. Panels do draw headless in `crates/il_ui/tests/` | Closed (T4-031): `il_app --script` drives the application through its own input path without a window, every widget is recorded and written as a tree (§7.2) | built |
| Audio router and zoom mixing (T2-100) | yes | Router unit tests only; the check is a listening walkthrough | No log of what played; no measurement of samples | T4-033 |
| Maps: `genmap` presets, the GUI editor and its session API (T3-060..064) | yes | Partly: `rome:valley_crossing` was built by an agent through the Rust session API inside a test | The tools are reachable only from Rust or the GUI; `il_editor` links the renderer and the UI | T4-043 (built: `il_cli map`, §8.4) |
| Art: `genart` (T1-051, T3-031) | flat placeholder sheets for the flagship's units | Regenerate only | No way to describe a new unit's look, import outside art, or check a sheet | T4-004, T4-040, T4-041 (built: sprite recipes, §8.2) |
| Sound: `gensound` (T2-100) | placeholder samples for the flagship's sound set | Regenerate only | The same gap for sound; music has no generator at all | T4-042 (built: sound recipes, §8.3), T5-060 |
| Saves and replays (T2-101, T3-070) | yes | `replay --verify` yes; the quick save is a key press | Covered by the play protocol's snapshot | T4-022 |
| Game-specific Rust (`game/rules`) | an empty crate | Unproven: nothing shows how a second game's crate reaches the binaries (PRD OQ-10) | | T4-001, T4-071 |
| Lua host (`il_script`) | never built | — | Retired (D-12); SDK §5 and TDD §13 now describe the event and mission traits | done (T4-005) |
| Tests and CI (T0-051, nightly) | Windows runners | `cargo test --workspace` (about 8 minutes), clippy, fmt | No single command equal to what CI runs; no Linux | T4-014, T4-051 (built: `il_cli guard`, §9) |
| Documents | the source of truth, kept in step with the code | Yes, for engine work | docs/08 was a set of walkthroughs for a person at a window; since T4-052 it is in two parts, the commands an agent runs (with a table, §1a, of every check and its command) and the walkthroughs as optional spot checks. Nothing describes the loop from a brief to an accepted game yet | T4-052 (built), T4-060 |
| Done-criteria that needed the owner | T1-062 (the M4 check, never signed off), T2-090, T2-091, T2-100, T3-024, T3-025, T3-030, T3-031 ticked on the owner's observation; T3-032 and T3-064 still open | — | Each has its command twin, named beside its tick in docs/07 and docs/09 and, check by check, in docs/08 §1a; the ticks stand | T4-052 (built); T3-032 by T4-032, T3-064 by T4-030 |

*State on 2026-12-11.* Every gap in the table is closed by the task its last column names, and each of those is built. The row of game-specific Rust is closed in the other sense: OQ-10 is decided (§4), and the proof's two engine changes were rules driven by data, so no trait and no registry was needed; they stay unbuilt until the first trait exists. What the proof's agents still had to guess, read source for or do by hand is in `docs/evidence/phase4/canaan/friction.md`, each item with its change or its task (T5-080 to T5-090).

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
  app_scripts/     application scripts: UI flows run without a window (§7.2)
  shots.json5      the capture list (§7.1)
  accept.json5     the acceptance manifest (§10)
  BRIEF.md         the brief the game was built from
  BUILD_REPORT.md  what was built, the engine commits made for it, the friction met
  CLAUDE.md        from the template (§11)
```

**What makes a folder a game** (T4-001, decided 2026-12-07). A game is a mod root (Modding SDK §2) that also carries `accept.json5`. The manifest gains no field for it: `docs/schemas/mod-manifest.schema.json` is unchanged and stays closed to unknown fields, because a second place that says "this is a game" could only disagree with the files that are there.

- **Selecting a game.** `--content-root games/<id>` on `il_cli` and `il_app`, where `game` is the default; `--mod <dir>` adds roots after it. Every `il_cli` subcommand that loads content takes the flag or the game's folder as an argument of its own (`validate <roots>`, `assets <what> <game>`), `genart`, `gensound` and `genmap` take it beside their older `--mod-root`, and a test walks the command line and fails on a subcommand that loads content from a place the caller cannot name (T4-012). Two defaults follow the content root: `il_cli bands` without a folder reads `<root>/scenarios/bands` when the root has one, and `il_app` lists the scenarios of `<root>/scenarios`; for the flagship, which keeps its scenarios under `tests/`, both stay `tests/scenarios`. A game that builds on another root's content names it under `dependencies` in its manifest and lists that root in `accept.json5` `mods`.
- **`accept.json5`** (`docs/schemas/accept.schema.json`) is what acceptance checks (§10): `scenarios` and `bands`, folders or single files (defaults `scenarios` and `scenarios/bands`); `band_seeds` (50); `shots` (`shots.json5`); `app_scripts` (the folder `app_scripts`); extra `mods`; and `minimums`, the least the game must contain: counts of `factions`, `units`, `formations`, `abilities`, `maps`, `scenarios`, `bands` and `shots`, and `ability_effects`, the effect kinds that one of the game's abilities must use and one of its unit types must carry. Counts are of what the game folder itself defines, not of what it inherits. Every field is optional and `{}` accepts every default. Paths are relative to the game folder, use forward slashes and may climb out of it with `..`.
- **A brief's minimums.** A brief ships a file of the same shape holding only `minimums` (`docs/briefs/<game>.accept.json5`). `il_cli accept --brief-manifest <file>` requires each of the game's own minimums to be at least the brief's, so a game cannot pass by lowering its own bar. The guard and the nightly pass that file themselves for every game that has one (§9), found by the game's id.
- **`shots.json5`** (`docs/schemas/shots.schema.json`) is the capture list (§7.1): a default `size` and, per shot, a `name` (the file stem), a `scenario`, a `tick`, a `camera`, and optionally `seed`, `ai` (the players handed to the engine AI, or `"all"`), `observer` (the side whose fog of war applies), `overlays`, `ui` and `size`. A camera is a placement (`center` in metres, `zoom` in pixels per metre from 2 to 96, `rotation` in quarter turns) or a fit: `map`, `armies`, `army` with a `side`, or `regiment` with a `side` and a `regiment`, each with `margin_m` and `max_zoom`. Overlays carry the names of their bindings without the `debug_` prefix (docs/08 §3). The capture sidecar and the application script (§7) repeat this camera, overlay and size vocabulary, and a test holds the copies equal to this schema's.
- **The flagship.** `game/accept.json5` names `../tests/scenarios` and `../tests/scenarios/bands`, and `game/shots.json5` lists its standard captures. T4-030 wrote the capture list (four shots: the skirmish from far out and close up in its melee, Valley Crossing with the bridge between the two armies and later at the river under side 0's fog); `docs/schemas/examples/shots.flagship.json5` is a copy that a test holds equal to it. `game/accept.json5` (T4-012) is `docs/schemas/examples/accept.flagship.json5`; a test holds the two equal.

**A new game** (T4-012, as built: `il_cli::newgame`). `il_cli new game <id> [--namespace N] [--out DIR] [--bare]` writes `games/<id>/` (or `DIR`) and nothing else. The id and the namespace are lower-case letters, digits and underscores with a letter first, at most 32 characters, and not `il`, the engine's own namespace (`cli.bad_argument` otherwise); the namespace is the id when left out. A folder that exists is never written into (`cli.target_exists`, exit 2). What is written comes from three places:

- **The templates**, `templates/game/` in the repository, compiled into `il_cli` with the id and the namespace filled in: the manifest; two factions, `<ns>:north` and `<ns>:south`, each with a spearman, an archer and a captain (a battle needs a general on every side, so a scaffold has six unit types, the two sides' equal in their numbers); a sprite recipe for each of the six (§8.2); the regiment action set of the engine's AI without the flagship's abilities; the map script `maps_src/first_field.json5` (§8.4: rolling ground, a hill, a wood, a road); `scenarios/first_battle.json5`, fought by the engine on both sides; the band `scenarios/bands/spearmen_break_archers.json5`; `shots.json5` with two captures; `accept.json5` with the scaffold's own minimums (2 factions, 6 units, 1 map, 1 scenario, 1 band, 2 shots); the strings of all of it; the worked play session `playtests/first_session.jsonl` (T4-060: the first battle with the south in the agent's hand, a snapshot at first contact and two branches from it, each played to its result; requests for `il_cli play --script`, §6); and the three documents: `BRIEF.md`, a place for the brief; `BUILD_REPORT.md`, the report's headings (what was built, the decisions the brief left open, the state of acceptance, the guard and CI, the engine changes, the friction); and `CLAUDE.md`, the map of the folder, the game's own command lines and what done means, which sends its reader to the agent guide (§11).
- **The flagship**, as its files stand when `il_cli` is built, with the namespace changed and a first line that says where the file came from: the eight rules files, the zones, the formations and group formations, the key bindings, the army action set and the AI profile, the sound set with its sixteen sound recipes, the recipe of the block sheet, and the engine's own UI strings (the `il` block of `game/locale/en.json5`). These are what every battle needs and no game has to invent; because they are taken at build time, a tunable the engine gains is in the next scaffold without anyone copying it. A rules file has no engine default to inherit from (every field is required), which is why they are copies and not `$from`.
- **The pipeline**, run on the new folder before the command returns: `assets gen` makes the sheets, team masks, card icons, sprite sets and samples from the recipes, and the map script is applied into `content/maps/first_field.json5` and its heightmap. No generated byte is stored as a template, so a scaffold shows an agent every kind of source file once, beside what the tools made of it.

**A bare scaffold** (T5-083). `--bare` leaves out the two placeholder factions and everything that names them: their units and sprite recipes, the map script and its map, the scenario, the band, the play session and the application script. What is left is what every game is built on: the manifest, `accept.json5` with the same minimums (so acceptance says what the game still lacks), an empty `shots.json5`, the eight rules files, the key bindings, the terrain, the formations, the AI's action sets and default profile, the sound set with its recipes and samples, the block sprite, the engine's strings, and the three documents, `CLAUDE.md` naming the files to come in angle brackets. It is 62 files, validates with warnings denied and passes the asset lints; `templates/bare/` holds the three files that differ and `il_cli::newgame::BARE` lists them (a test holds the two equal).

A scaffold is 114 files (the two records of §8.1 among them), written with line feeds on every system. With no edit it validates with warnings denied, passes every asset lint with nothing waived (its worst pairing of a side colour and a ground leaves 523 per mille of a figure standing apart), fights `first_battle` to the same hashes at one thread and at eight, holds its band (50 of 50 seeds when it was written), draws both captures with their structural checks passing, and plays `app_scripts/first_battle.json5` to its last step (from the main menu into the battle, a picture and a widget tree at first contact, the result screen, back to the menu); `crates/il_cli/tests/newgame.rs` and `crates/il_app/tests/shot.rs` hold all of that, and that a second scaffold is the same bytes. The command prints a `wrote` line per file and, as `data`, `{ game, id, namespace, bare, written }`. A game's namespace need not be its id: the manifest's `namespaces` is honoured for the content root, whichever folder that is (Modding SDK §2.2).

Worked examples for this section and for §5.1 are the files under `docs/schemas/examples/`, named `<schema>.<case>.json` or `.json5`. `tests/tests/content.rs` validates each against `docs/schemas/<schema>.schema.json` (`schema_examples_match_their_schemas`) and checks what the schemas must refuse.

**The game rules crate** (PRD OQ-10, resolved 2026-12-07: the mechanism is decided, and it is built with the first hook). Game-specific Rust (REQ-VIS-020, REQ-MOD-012) lives in `games/<id>/rules/`, the flagship's in `game/rules/` (crate `game_rules`, empty today). It reaches the binaries through one compiled-in registry:

- The traits a game implements are defined in the sim crate that calls them: campaign events and missions in `il_sim_campaign`, a battle hook in `il_sim_battle` if one is ever needed. A rules crate therefore depends on sim crates and on nothing presentation-side, and its code is under the determinism checklist (TDD §18). `dep_rules.rs` checks `game/rules` today and every `games/<id>/rules` from the moment it exists (SAD §5.2).
- One crate outside the `il_` prefix, `games_registry`, depends on every rules crate and holds a list, kept by hand, of manifest id and constructor. `il_cli` and `il_app` ask it for the rules of the content root's manifest `id`; a game without an entry gets the engine's defaults. No `il_*` manifest names a rules crate, so REQ-VIS-020 holds exactly as `dep_rules.rs` checks it; the registry is the one place where the engine's binaries and a game's code meet.
- The manifest gains `rules_crate` (the crate's name) at the same time, so that acceptance fails a game whose manifest names a crate the registry does not hold.
- Rejected: one launcher binary per game (it multiplies what the guard builds and gives each game its own `il_cli`), and a build script that scans `games/` (the build would depend on which folders exist, and a scaffold command can edit a list).
- **Nothing of this is built yet.** No trait for a game to implement exists, so a registry would hold nothing. `il_cli new game` scaffolds data-only games (T4-012 has no `--rules`), and the proof game's engine changes, the `fear` effect and ground that hinders a charge, are engine rules driven by data, not hooks: the proof needed no rules crate. The task that adds the first trait (the event and mission traits of Phase 7, REQ-MOD-012) adds `games_registry`, the manifest field, the `--rules` scaffold and the `games/*/rules` workspace members.

**Engine changes made for a game** (REQ-VIS-025) follow the repository's rules without exception: the rule text first in the Simulation Spec or TDD, the code, the determinism checklist (TDD §18), tests, documents in the same commit, the guard green (§9). The game's `BUILD_REPORT.md` lists each such commit. A change that moves a flagship hash golden or an outcome band is a rule change and says so in its commit.

## 5. The command surface

`il_cli` is the agent's tool. `il_app` is the human player's window, and the agent's only when a real frame or a UI flow is the thing under test.

| Command | Purpose | State |
|---|---|---|
| `il_cli validate <roots…>` | Load and check content; diagnostics with file, line, column; warnings for a scenario that will not fight the battle meant (§5.5) | built (T1-027; the scenario warnings T5-084) |
| `il_cli run <scenario>` | Step a battle, print tick hashes, snapshot and restore | built (T0-040) |
| `il_cli autoresolve <scenario>` | Fight to the end with the engine AI; `BattleResult` as JSON; record a replay | built (T2-071, T2-101) |
| `il_cli bands <dir>` | Outcome bands over seeds; a report file with `--report` (§5.1) | built (T2-110) |
| `il_cli replay <file> --verify` | Re-simulate a recording | built (T2-101) |
| `il_cli bench` | Per-stage tick cost, baseline comparison, peak memory | built (T1-080, T3-025) |
| `il_cli genmap`, `genart`, `gensound` | Placeholder map, sheets and samples for the flagship | built; `gensound` renders the flagship's sound recipes (T4-042) and `genart` draws the flagship's sprite recipes (T4-041); `genmap`'s presets stay generators, their maps being test fixtures whose bytes must not move |
| `--json` on every subcommand; `il_cli explain <code>`, `explain --list` | The output contract of §5.1 | built (T4-010) |
| `il_cli describe <what>`, `il_cli schema <name>` | What the engine has: content kinds, loaded items, rule tunables, Commands, AI inputs, diagnostics; the JSON Schemas (§5.4) | built (T4-011) |
| `il_cli new game <id>` | Scaffold `games/<id>/`, valid and playable at once (§4) | built (T4-012) |
| `il_cli inspect <scenario>`, `il_cli plot <scenario>` | State and events at a tick as JSON; a schematic PNG without a GPU (§5.2) | built (T4-013) |
| `il_cli sweep <scenario>` | A scenario over seeds and over combinations of content and rules overrides; outcome statistics per combination (§5.3) | built (T4-023) |
| `il_cli play` | The play protocol of §6 | built (T4-020..022): `load`, `step`, `command`, `observe`, `snapshot`, `restore`, `result`, `record`, `quit`; `--script` and `--out` run a session from a file |
| `il_app shot`, `il_app --script`, `--perf-report`, `--audio-log`; `--offscreen` | Captures, the scripted application and its widget tree, the performance report, the sound log (§7) | built: `shot` (T4-030), `--perf-report` and `--offscreen` with it (T4-032), `--audio-log` (T4-033), `--script` and the widget tree (T4-031) |
| `il_cli assets gen / import / pack / lint / sheet` | The asset pipeline of §8: recipes to sheets and samples, outside files brought in, the lints, the contact sheets | `import`, `pack`, `lint`, `sheet` built (T4-040); `gen` built for sound recipes (T4-042) and for sprite recipes (T4-041) |
| `il_cli map apply / check / plot` | Map scripts (§8.4): a map made from a list of the editor's operations, its diagnostics, its picture | built (T4-043) |
| `il_cli campaign map apply / check / plot` | Campaign map scripts (§8.8): a campaign map made from its land and a site for each province, its diagnostics, its picture | built (T5-013) |
| `il_cli campaign run <map id> --turns N` | A campaign played by the engine alone: a hash a turn, snapshot and restore, a table of what each faction has (§5.6) | built (T5-027) |
| `il_cli accept <game dir>` | Is this game complete and working? A report with one row a check (§10) | built (T4-050) |
| `il_cli guard` | Is the engine still whole? What CI runs (§9) | built (T4-051) |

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
| `command` | The subcommand as typed (a nested one with its parent, `describe rules`); `il_cli` when the command line could not be parsed. |
| `engine_version` | The workspace package version. |
| `exit_code` | The process exit code, repeated so that a saved document explains itself. |
| `data` | The command's result, shaped per command in the schema (`run`, `validate`, `bench`, `bands`, `autoresolve`, `replay`, the generators, `explain`, `play`, `inspect`, `plot`, `sweep`, the six of `describe`, `schema`; each later command adds its shape with its task). `null` when the command stopped before it had a result. |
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
| `map` | a map document: the map editor's checks and a map script's faults (`il_cli map check` prints them) | `il_mapedit`, from `il_data`'s table |
| `campaign` | a campaign map: its province graph, its geometry, its start block, the battle maps its terrain needs and the rules files a campaign needs (T5-010, Modding SDK §4.15); a campaign map script's faults and outlines that overlap (T5-013, §8.8) | `il_data`; `il_mapedit` and `il_cli`, from `il_data`'s table |
| `setup` | a battle the simulation refuses or adjusts (`SetupError`, `SetupWarning`) | `il_sim_battle` |
| `command` | a Command the simulation rejects (`RejectReason`, `AbilityFail`) | `il_sim_battle` |
| `order` | a command a campaign refuses (`il_sim_campaign::RejectReason`; T5-028, §6.9) | `il_sim_campaign` |
| `app` | an application script that is not one, and a step of it that could not be done or did not hold (§7.2, T4-031) | `il_app`, from `il_cli`'s table |
| `asset` | a sheet, a frame, a sample or a recipe: the lints of §8.6 and the faults of `assets import` and `assets pack` (T4-040) | `il_assets` |
| `check` | a check that ran and did not hold: a band, a replay, a bench comparison, denied warnings | `il_cli` |
| `cli` | the invocation and the environment: usage, paths, caps, capabilities | `il_cli` |
| `guard` | a step of `il_cli guard` that did not hold (§9): a fault of the engine's tree, where `check` is a fault of a game | `il_cli` |

`app` shipped with T4-031 (§7.2); `guard` shipped with T4-051 (§9); `accept` was reserved too and stays empty, because what acceptance finds (T4-050, §10) are checks that did not hold, so its six codes joined `check`; `capture` shipped with T4-030 (§7.1), `play` with T4-020 (§6) and `asset` with T4-040 (§8.6). The codes live in a table beside the code that raises them (`il_data::codes`, `il_sim_battle::codes`, `il_assets::codes`, `il_cli::codes`; TDD §3.5), each entry with a title, a paragraph and a fix hint, made by a macro so that a code cannot exist without its entry. `il_cli explain <code>` prints one entry and `il_cli explain --list` all of them. The list of shipped codes (84 at T4-010, 92 at T4-030, 93 at T4-032, 129 at T4-040 with the 23 of the area `asset`, 130 at T4-012, 136 at T4-050, 147 at T4-051 with the 11 of the area `guard`, 154 at T4-031 with the 7 of the area `app`) is a table in Modding SDK §3.6 that a test compares with `explain --list`: removing or renaming a code fails the test until the document changes too, and this section forbids that change.

### 5.2 Looking inside a battle: `inspect` and `plot` (T4-013)

Both step a scenario file as `il_cli run` steps it (its own commands fed; `--ai all` or `--ai 1,2` hands players to the engine AI at tick 1, as `autoresolve --ai` does; the default is `none`) and stop at `--at-tick N`. A battle that ends before N is looked at where it ended, and the envelope says `ended: true`. Neither links a GPU crate, and both run in the Linux headless job.

`il_cli inspect <scenario> --at-tick N [--every K] [--detail summary|regiments|soldiers] [--max-soldiers M] [--events] [--trace regiment R]… [--summary] [--out DIR]` writes into `DIR` (default `target/inspect/<scenario stem>/`):

- `observations.jsonl`: the debug observation of §6.3 ([`schemas/observation.schema.json`](schemas/observation.schema.json), `view: "debug"`), one line per tick observed: every multiple of K up to N with `--every`, and always the last tick.
- `events.jsonl`, with `--events`: every event of every tick as `{ "tick", "event" }`, the event as the play protocol prints it in the debug view (§6.5).
- `trace_regiment_<R>.jsonl`, with `--trace regiment R` (repeatable): one line per tick, `{ "tick", "hash", "regiment", "morale" }`. `regiment` is the regiment's row of the debug view (position, facing, strength, morale and its state, fatigue, order, engaged, path). It answers when a regiment's morale fell, or where it stopped and why. `morale` (T5-080) is what that tick did to its morale: `before` and `after`; `factors`, the fourteen of SIM-MOR-010..024 by name, each its signed morale per second (its weight times its activation); `status`, the per second of status effects (SIM-MOR-027); `shocks`, the morale taken at once (SIM-MOR-014, 025, 026, 033); and `clamped`, whether the sum left 0 to 100 and was cut. `after = before − shocks + (Σ factors + status) / 20` unless `clamped`. It is null where the sim has no note of the tick: an empty regiment, or tick 0.
- `summary.jsonl`, with `--summary` (T5-080): one row per regiment per observation, `{ tick, id, side, unit, pos, strength, initial, morale, morale_state, fatigue, fatigue_state, order, engaged }`, every value the observation's own (`order` is the order's kind). The same rows are printed as a table under the list of observations, a block per tick, so that reading where a battle stands needs no script. The rows are made at detail `regiments` whatever `--detail` says.

**A plan that explains itself** (T5-080). Each plan of the debug view carries, in `line`, what an attacking line did at its side's last army decision: `advance` (`stepping`, `holding`, `arrived`, `charging`), `holding_for` (`not_dressed`: its regiments lag their slots by more than `lag_limit`; `waiting_for_missiles`: its missile units stand ahead with ammunition left; `resting`: its mean fatigue is over the profile's `charge_max_fatigue`), and the numbers behind them (`to_strike`, `goal`, `lag`, `lag_limit`, `fatigue`); and in `standoff` since when the line has stood at its approach distance, for how many ticks, and the `max_ticks` after which it closes whatever its reason. These come from a note the AI leaves beside its plan when it decides. The note and the morale notes above are not state: they are never hashed or snapshotted and no system reads them, so they are null in a battle restored from a snapshot until its next decision or tick (TDD §18).

The text output is `tick,hash` per observation (the hashes `il_cli run --hash-every` prints for those ticks), the summary's table with `--summary`, and a `wrote` line per file; `--json` carries the same as `data`. The observation counts a soldier that withdrew among those who left the field, as the casualties line of the HUD does, and `autoresolve`'s `BattleResult` among the survivors; everything else is the same count (`tests/tests/inspect.rs` reconciles the two for every scenario of the test set).

`il_cli plot <scenario> --at-tick N --out F.png [--width 1024] [--strip K] [--path R]… [--fog PLAYER]` draws the battle from above, north up, on the CPU, and writes a sidecar `F.json` ([`schemas/plot.schema.json`](schemas/plot.schema.json)) beside the picture:

- **The ground.** Each zone in its `colour`, the rivers in blue, and the height as shading: lighter above the map's mean height, darker below.
- **The regiments.** Each one that stands in formation is the rectangle of its formation (files by ranks at the formation's spacing; the anchor is the middle of the front rank) in its side's colour, with a tick ahead of its front and its id on a small plate behind it. The colours are a fixed palette by side index (blue, red, gold, purple, …), so two sides of one faction still differ. A routing regiment is drawn as its soldiers, one dot each; a soldier that runs from a regiment still in formation is a darker dot; each side's general is a ringed disc. The tick stands in the top-left corner.
- **`--strip K`** lays K frames side by side at the ticks N/K, 2N/K, …, N: a battle's course in one picture.
- **`--path R`** (repeatable) draws what is left of regiment R's path; under a fog, only while the viewer sees that regiment.
- **`--fog PLAYER`** draws the battle as the sides that player has in the setup know it: their own regiments, the enemy regiments they see now, a grey diamond where they last saw one they have lost, and nothing of the rest. The ground beyond the sight radius of every one of their regiments is shaded. The shading is a guide (a radius, not the line of sight over hills); which regiments are drawn is exact.
- **The sidecar** has, per frame, the tick, the state hash, the phase and the frame's place in the picture, and per regiment its id, side, position, facing and strength exactly as `inspect` prints them, how it was drawn (`rect`, `dots`, `mark`, `none`), its colour, the rectangle's corners and its pixel bounds. A world point `[x, y]` falls in the pixel `[origin.x + floor(x / map.size[0] × frame_size[0]), floor((map.size[1] - y) / map.size[1] × frame_size[1])]`. This is what a test, or an agent that cannot look at a PNG, reads.

A frame is 64 to 4,096 pixels wide (its height follows the map's shape) and a strip has 16 frames at most. The picture is made with integer arithmetic only: a position is taken to the millimetre and an angle to 1/1024 of a turn through a committed sine table, so one state gives the same bytes on every platform, and the sidecar's `checksum` (FNV-1a of the PNG's bytes) names them. The check both CI jobs make is of the tick-0 plot of the Valley Crossing skirmish against one committed checksum; a plot of a later tick is checked against the same run's `inspect` output. (The choice of tick 0 dates from when the simulation's results differed between Windows and Linux, which ended with T4-053, PRD OQ-12.)

### 5.3 Trying a change over many seeds: `sweep` (T4-023)

`il_cli sweep <scenario> [--seeds N] [--seed-base B] [--set <field>=<v1,v2,…>]… [--jobs J] [--max-ticks T] [--keep DIR]` runs one scenario for every seed and for every combination of the `--set` values, and prints one row per combination. It is how an agent answers "what does this number do to this fight" before it edits a file.

- **The scenario** is a scenario file or a band file. A band file brings its seeds, its first seed, its tick limit, its `bands.mods` and its harness; its assertions are not evaluated (`il_cli bands` does that). A plain scenario runs `--seeds` seeds (10 unless given) from its own `seed`, each to the limit `autoresolve` would give it. A seed stops at the tick limit, or as soon as a side has no soldier left, as in the band harness. The scenario's own commands are fed; a side of player 255 is played by the engine AI.
- **`--set`** names a field and the values to try. `rome:hastati.speed_walk=1.4,1.6,1.8` is a field of a content item, found by its Content ID (prefix the kind's folder, `units/rome:hastati.…`, if two kinds have an item of that id); `rules.combat.projectile_cap=0,100` is a field of a rules file (the owner's amendment of 2026-12-07: most balance work is in the rules). A nested field is written with dots (`rules.morale.thresholds.shaken=…`). `scenario.sides.0.regiments.1.count=40,80` is a field of the scenario file itself (T5-082): the path is the file's own fields, an element of a list by its position from 0, so a regiment's `count`, its `position`, a side's `ai_profile` or the `seed` are swept beside content and rules. A value is a number, `true` or `false`, text, or a list in square brackets, which is one value (`scenario.sides.0.regiments.0.position=[400,150],[400,300]` is two positions). Several `--set` multiply: every combination is a row, the first `--set` varying slowest, 256 combinations at most.
- **A combination** is a generated overlay mod loaded after the game and the `--mod` folders, exactly as a hand-written mod is: an override file (`$override: "merge"`) per item, a rules file per rules file. `--keep DIR` keeps the mods, so a combination that works can be copied into the game; without it they are removed. A scenario field is no content and makes no mod: the file is read once, the field is set in a copy of what was read, and the copy is run, so a row is what the file edited by hand gives, seed for seed, and its content hash is the game's own. The limits of a combination are read from its copy (a longer `time_limit_ticks` runs longer); the `bands` block of a band file is the harness's and is not swept.
- **A row** has the combination, the content hash it ran with (two rows with one hash ran the same content), and over its seeds: the fraction each side won and the fraction drawn (the rule of the band files' `winner` assertion), per side the mean and the spread of the dead and of the fled and the mean number of regiments that routed, the mean tick of first contact, the mean tick the seeds stopped at, and the commands the sim rejected (more than none, on a scripted scenario, means its orders were not carried out). `--json` gives the rows as `data` with every seed's outcome as the band report writes it.
- **What is checked first.** The item exists in the loaded content, the rules file exists, and the field is one the kind's schema has: otherwise `cli.unknown_override` (exit code 2) names it and nothing runs. A value the schema refuses is found when the overlay is loaded and is reported as any content error is (exit code 1), with the generated file. For a scenario field everything but the field itself must be in the file (a field the file leaves out, like `ai_profile`, may be set); a path that is not there, or a field no scenario has, is `cli.unknown_override`, and a value the scenario schema refuses (a `count` of 0) is `cli.bad_argument`, both with exit code 2. A value that reads and names nothing (a unit type that does not exist, a position off the map) is the edited file's fault, exit code 1; every value is set up once to find it before the first seed runs.

The seeds are run by the band harness's own runner, so the row of a sweep without `--set` is, seed for seed, what `il_cli bands` runs for that file.

### 5.4 Asking the engine what it has: `describe` and `schema` (T4-011)

An agent that builds a game must not have to read the engine's source to learn what a unit file may hold or which Commands exist. `describe` answers from the engine's own tables, so the answer cannot be out of date; with `--json` each answer is the envelope's `data` (the `command` is the subcommand with its parent, `describe rules`).

| Command | What it lists |
|---|---|
| `il_cli describe kinds` | Every content kind: its name in these tools (the folder of a kind with many items, `units`; `rules/<file>`; `manifest`; `input/bindings`), where a mod keeps its files, its schema, its section of the Modding SDK Spec, and whether it is a registry |
| `il_cli describe registry --kind K [--id ID] [--content-root R] [--mod M]…` | The loaded items of a kind, each as one object after every mod's overrides, `$from` copies and list operations: the flagship's hastati as the engine holds them, written as an author would write them (Content IDs, not handles). Content that does not validate fails as it does everywhere (exit code 1) |
| `il_cli describe rules [--content-root R] [--mod M]…` | Every tunable of the eleven rules files (the eight every game has and the three a game needs only when it uses them, `campaign`, `diplomacy` and `weather`, whose values read `(not set)` in a game that ships none; T5-010): its name as `sweep --set` takes it (`rules.combat.projectile_cap`), the value in force, the game's own value before any `--mod` (`default`), its unit, the rules of the Simulation Spec its description names, the description, and the schema's type and bounds |
| `il_cli describe commands` | Every Command kind: what it does, its fields (how each is written, whether it may be left out), the battle phases that take it, the codes the simulation rejects it with, and an example in the shape a scenario file and the play protocol's `command` request take. Under `campaign_commands` the same for every campaign command, in the written form of a campaign session and a campaign recording (§6.9), each with `built`: whether its rule is carried out yet; `campaign_common_rejections` is what every one of them can be refused for (T5-028) |
| `il_cli describe ai-inputs` | Every input a consideration of an AI action set can read: its scope, what it yields before the consideration's `scale`, and what it measures |
| `il_cli describe diagnostics` | Every diagnostic code with its title, paragraph and fix: `explain --list` in full |
| `il_cli schema <name>`, `il_cli schema --list` | A JSON Schema of `docs/schemas/` as its file is written; the name is the file's without `.schema.json` (`unit-type`, `scenario`, `cli-output`), or the kind's (`units`, `rules/combat`). With `--json`, `data.schema` is the schema |

Two rules of the schemas make these answers complete, and tests hold both:

- **Every property is described.** Each entry of a `properties` object in every file under `docs/schemas/` has a `description` that says what the field is, with its unit. (An entry written `true` or `false`, and an entry under `if`, `then`, `else`, `not` or `contains`, restates a property and is described where it is declared.)
- **Every tunable states its unit.** Each field of a rules schema has `x-unit`, one of: `ticks` (20 a second), `m`, `m/s2`, `deg`, `deg/s`, `fraction` (a share where 1 is the whole: 0.15 is 15 %), `multiplier` (a factor on another value), `morale` (points of the 0 to 100 scale), `morale/s`, `fatigue` (the 0 to 1 scale), `fatigue/s`, `hp`, `count`, `number` (no dimension), `flag`, `choice`, `table` (an object of several values).

A field an item leaves out is not in `describe registry`'s value; it takes the default its schema states.

### 5.5 Warnings for a battle that will not be the one meant (T5-084)

The proof's agent lost hours to battles that ran, hashed and held nothing: spearmen who routed with one man dead because the walk had tired them, a line shot to pieces where the AI rested it, chariots that broke at the second death. Each was already in the numbers. `il_cli validate` therefore reads the scenarios of every root it is given, with the content and rules it has just loaded, and warns of five things by arithmetic alone. No tick is stepped.

**Which files.** Those the root's `accept.json5` names under `scenarios` and `bands`, else `scenarios/` and `scenarios/bands/` (the same list `accept` runs, §10); a band file that names its scenario is read with it. A file that does not read is left to `accept`, whose `scenarios` check reports it. The envelope's `data.scenarios` is the number read.

| Code | What it finds | The arithmetic |
|---|---|---|
| `scenario.tired_on_arrival` | A regiment a scripted order sends at the enemy (`Move`, `AttackMove`, `AttackRegiment`) arrives Tired or worse | its starting `fatigue` plus (`rate_walk` + `armour_rate` × armour) × `fatigue_rate_mult` × the distance to its nearest enemy ÷ `speed_walk`, against the second of `fatigue.thresholds`; the worst of a mixed regiment's groups. A side the AI leads is not judged: its line rests at its approach distance |
| `scenario.missile_outranges_approach` | A missile unit reaches the place an AI-led enemy rests its line | its `range` is more than the profile's `approach_distance` plus how far it stands behind its own side's front, and `standoff_max_ticks` ÷ its `reload_ticks` is at least its `ammo`. Only the missiles of a side the AI does not lead are judged: two AI-led sides skirmish as their profiles say |
| `scenario.two_deaths_break` | A regiment whose second death is a rout's worth | its count × `morale.casualty_rate_ref` is under 2 |
| `scenario.charge_window_short` | A charge that is over before the regiment has struck | a unit with a `charge_bonus` whose `attack_interval_ticks` is more than `combat.charge_window_ticks` (each soldier's first blow comes up to one interval after he starts to fight) |
| `scenario.limit_before_contact` | A limit that ends before the AI can arrive | for each AI-led side, the distance from the middle of its regiments to its nearest enemy (half of it when that enemy is AI-led too) ÷ the `speed_march` of its slowest unit that is not a missile unit, in ticks, against the band's `tick_limit` or the scenario's `time_limit_ticks` |

`validate --verbose` prints that last figure for every scenario with an AI-led side, whether or not it warns: `<file>: side 1, led by the AI, needs at least 1599 ticks to reach its enemy (240 m) and may stand up to 2400 more; the limit is 12000`.

**A scenario that means it says so.** A test of a blind charge is meant to arrive tired. The scenario's own `lint_allow: [{ code, reason }]` turns every finding of that code in the file into one **note**: the first finding's message, how many more there were, and the reason. A note is not a warning: it is not counted (`data.notes` counts them), `--deny-warnings` does not refuse it, the text form prints it only with `--verbose`, and the envelope carries it with the severity `note`. An entry that names a code the scenario does not raise is a warning itself, `scenario.waiver_unused`, so an allowance does not outlive what it excused. The flagship's test scenarios and the proof game's band carry fourteen such entries between them; with them both games validate with no warning.

Since `accept` runs `validate` with warnings denied, a game is not accepted while a scenario of its raises one of these unexplained.

### 5.6 A campaign played by the engine: `campaign run` (T5-027)

`il_cli campaign run <campaign map id> --turns N [--seed S] [--hash-every K] [--hash-log F] [--snapshot-at T [--snapshot-out F]] [--restore-from F] [--table F] [--commands F] [--content-root DIR] [--mod DIR]...` builds the campaign world of the map's start block with no faction played by anyone and ends turns until the world stands at turn `N`. It is to a campaign what `run` is to a battle, and built before the campaign's systems so that each of them is tested by it as it lands.

- **Lines.** After each turn, `turn,hash`: the turn reached and `CampaignWorld::hash()` there, as sixteen hex digits. They go to standard output, to `--hash-log`, or with `--json` to standard error as every command's text does.
- **`data`** of the envelope: `map`, `seed`, `from_turn`, `turn`, `hashes: [{ turn, hash }]`, `winner: { turn, faction } | null`, `destroyed: [{ turn, faction }]` (the turn that ended with it), `snapshot`, `table` (the files written, or null) and `rows` (the table's).
- **Snapshot and restore.** `--snapshot-at T` writes the world's snapshot when it stands at turn `T`, the start included, to `--snapshot-out` or `target/campaign/snapshot.bin`. `--restore-from F` starts from one: the seed is the snapshot's (`--seed` beside it does not parse), the map on the line must be the snapshot's, and the lines are those of the unbroken run from that turn.
- **The table.** `--table F`: JSON Lines, a row a faction in id order for the start and again after every turn, with `turn`, `season`, `year`, `faction` (its Content ID), `rebels`, `destroyed`, `provinces`, `treasury`, `armies`, `regiments`, `soldiers` and `wars`, the count of living powers it is at war with (the rebels apart). Columns are added as the systems that fill them are built (income and expenses with T5-022); none is renamed. Campaign bands (T5-031) are statements over these rows.
- **A recording.** `--commands F` (T5-028) plays a campaign recording, what a campaign session's `record` wrote (§6.9): the recording's seed and played factions, and each command given in the turn it was given in; where the recording says no more of a turn, the engine ends it, so the run may go on past the recording's end. The lines are the session's hashes turn for turn. `--seed` and `--restore-from` beside it do not parse, and the map on the line must be the recording's. A recording whose command is refused, or names what the content has not, is a fault of the file: exit code 1 with the command's number, its turn and the refusal's code.
- **Stops (exit code 2):** a map id the content has not (`cli.bad_argument`, with the ids it has, or that it has no campaign map), a snapshot that is not one or is of another map, a folder that is not there.
- **Determinism** is the point of it: two runs agree line for line, another seed gives other lines, and a restore at the midpoint goes on to the same hashes (`tests/tests/campaign_determinism.rs`). The flagship's first twenty turns are a hash golden of the guard (§9), so a change to what a turn does is seen on the next push and blessed if it was meant.

## 6. The play protocol (T4-002; built by T4-020..022; campaign in T5-028)

`il_cli play` holds one battle and lets an agent play it: give orders, advance time, and see what a player would see. Since T5-028 it holds a campaign in the same way, a turn at a time; §6.1 to §6.8 describe a battle's session and §6.9 what a campaign's has instead. Schemas: [`schemas/play.schema.json`](schemas/play.schema.json) (one line of a session) and [`schemas/observation.schema.json`](schemas/observation.schema.json) (the state at a tick). TDD §19 has the code's shape.

### 6.1 A session

A session is JSON Lines on standard input and output: one request per line in, one response per line out, in order. `il_cli play [--content-root game] [--mod DIR]…` loads the content once and then waits for lines. `--script requests.jsonl` reads the requests from a file instead, and `--out responses.jsonl` (with `--script` only) writes the responses to one: the same session, with nothing to pipe (T4-022).

- A request is `{ "id"?, "request": "<name>", … }`. `id` is anything the agent likes and comes back in the response.
- A response is `{ "v": 1, "id", "ok", "request", "tick", "hash", "phase", "fair", … }`: the protocol version, whether the request was carried out, and where the battle stands (ticks completed, the state hash of that tick as `il_cli run` prints it, the phase). `tick`, `hash` and `phase` are null before a `load`.
- A request that cannot be carried out answers `ok: false` with `error: { code, message, hint }` and changes nothing: the session goes on. The codes are in §6.7; `il_cli explain <code>` says more. A line that is not JSON, not an object, or longer than 1 MiB is `play.bad_request`.
- The end of the input, or `quit`, ends the session with exit code 0. Nothing a line contains can make the process exit otherwise or hang: every `step` is bounded.
- There is no wall clock. The battle advances only when a `step` asks, so an agent may think for as long as it likes between requests, and a session is as deterministic as a scenario file.
- `--json` (the envelope of §5.1) is accepted only with `--script`; without it standard output is the session itself, and the line is refused before any input is read (`cli.bad_argument`, exit code 2). With `--script --json` the envelope's `data` holds the number of requests answered and of those refused; a refused line is the session's business and does not change the exit code, which is 0 for a session that ran. Give `--out` as well: without it the responses go to standard error, where `--json` sends every command's text.

**As built (T4-020..022).** Every request of §6.2, and `--script` with `--out`. The tests are `crates/il_cli/tests/play.rs`, `observe.rs` and `play_record.rs`.

### 6.2 Requests

| Request | Fields | The response adds |
|---|---|---|
| `load` | `scenario` (a path) or `setup` (a scenario file's content inline); `seed?` (replaces the setup's); `threads?` (default 1); `ai?`: `"none"` (default), `"all"` or a list of players handed to the engine AI at tick 1, as `autoresolve --ai`; `script?` (default false): feed the file's own `commands` for the players the agent keeps | `players: [{ player, sides, controller: "agent" \| "engine" }]`, `warnings` |
| `step` | `ticks: n`, or `until: { tick }`, `{ phase }` or `{ event, regiment?, side? }` with `max_ticks?` (default 12,000, at most 200,000); `events?`: `"default"`, `"all"`, `"none"`; `as?`: whose fog filters the events (default the agent's lowest player; `"debug"` for all) | `stepped`, `stopped` (`ticks`, `tick`, `phase`, `event`, `ended`, `max_ticks`), `unmet` (the condition, when it never came), `events`, `counts`, `fed`, `rejected` |
| `command` | `player`, `kind` | `queued: { tick, seq }` |
| `observe` | `as`: a player the agent holds, or `"debug"`; `detail?`: `summary`, `regiments` (default), `soldiers`; `max_soldiers?` (default 2,000) | `observation` |
| `snapshot` | `name` (lower-case letters, digits and underscores, 64 at most; a name already used is replaced; a session keeps 16 at most); `path?` to also write a battle save (`.ilsv`) the application can load | `snapshot_tick`, `written` |
| `restore` | `name` of a snapshot this session took, or `path` of a battle save with `threads?` (default the session's, or 1); a save needs no `load` before it | `snapshot_tick`; with `path` also `players`, as `load` |
| `result` | | `result`: the `BattleResult`, as `autoresolve` prints it; `play.no_result` before the battle has ended |
| `record` | `replay?` and/or `scenario?` (paths; their folders are made) | `written` |
| `quit` | | |

`load` replaces any session already loaded and leaves the battle at tick 0, in the Deployment phase when a regiment has no position and in Battle otherwise; the deployment is played with the same requests (`Deploy`, `ConfirmDeployment` as Commands). A player is the agent's unless it is 255 (the engine AI) or named in `ai`.

`step` stops early when the battle ends (`stopped: "ended"`); a `step` after the end steps nothing. `until: { tick: N }` with N not after the session's tick steps nothing. `until: { event }` stops after the tick in which an event of that kind happens as the `as` view may know it (§6.5), so stepping cannot reveal what the view hides. The condition asked for is looked at first: a `step` until the phase `Ended`, or until the event `Ended`, that reaches it stopped for the `phase` or the `event`, and `stopped: "ended"` says that the battle ended before what was asked for came. A step with `until` that stopped for `ended` or for `max_ticks` also carries `unmet`, the condition as it was asked (`{ "event": "Engaged", "regiment": 3 }`): it never came, and the tick the session stands at is not the moment that was waited for (T5-089; a step that ran to `max_ticks` read like a result before). With `ticks`, a `max_ticks` given as well is a second bound. A `step` without `as` reports for the agent's lowest player; when the engine holds every player (`ai: "all"`) it reports what every player knows, the first row of §6.5's table.

A `load` that fails leaves the session as it was: a battle already loaded stays loaded. Fields are checked before anything is done, in every request: a field the request does not have, a missing one, a wrong type or a value out of range is `play.bad_field`, with the field named in the message, and nothing changes.

### 6.3 Observations

`observe` returns the state at the session's tick and does not advance it. Positions are `[x, y]` in metres from the map's south-west corner; angles are radians counter-clockwise from +x; both are what a Command takes, so a value read can be sent back.

- **The fair view** (`as: n`) is what the UI may show player `n`: its own regiments as their cards show them, the enemy regiments its side sees at this tick, and a last-known mark for each regiment it saw earlier and no longer sees. Fog is per side (SIM-VIS-001..006), so two players of one side see alike.
- **The debug view** (`as: "debug"`) is every regiment of every side with exact morale and fatigue, formation integrity, sight radius, who sees it, the waypoints ahead of it, and the army plan of every side the engine AI decides for (what the debug overlay draws).

| Detail | Holds |
|---|---|
| `summary` | the header (`tick`, `phase`, `hash`, `view`, `as`, `map`) and `sides`: per side its player, faction and the alive, killed and fled totals the HUD's casualties line shows every player |
| `regiments` | plus `regiments` (own in the fair view, all in the debug view), and in the fair view `enemies` and `marks` |
| `soldiers` | plus `soldiers`: living soldiers in ascending id order, every k-th when there are more than `max_soldiers` (`sampled_every: k`); in the fair view those of own regiments and of enemies in view |

An own regiment: `id` (the RegimentId a Command names), `side`, `unit`, `groups` (the unit groups of a mixed regiment with their living counts), `pos`, `facing`, `strength`, `initial`, `morale` (the whole number the selection card shows) and `morale_state`, `fatigue_state`, `order` (`kind`, `target`, `target_regiment`, `speed`), `engaged`, `formation`, `ranks`, `files`, `fire`, `volleys`, `abilities` (with cooldowns), `statuses`. An enemy in view: `id`, `side`, `unit`, `pos`, `facing`, `strength`, `routing`, `withdrawing`, and nothing else (owner's decision, 2026-12-07: what its sprites show a player today). A mark: `id`, `side`, `pos`, `facing`, `strength`, `seen_tick`.

**As built (T4-021, `il_cli::observe`).** An observation is read from one captured `BattleFrame` and written field by field: the fair view lists what may be shown and is never the debug view with fields taken away. For a fair view the frame is captured without paths and plans, so they are not even asked of the sim.

- `morale` is the whole number in the fair view and the value to four decimals in the debug view, as are `fatigue`, `integrity`, `energy` and a soldier's `hp` there.
- `order.target` is the point of a `Move` or an `AttackMove` and null otherwise; `order.target_regiment` is the regiment of an `AttackRegiment` order and null otherwise.
- An enemy's `routing` is true while its morale state is Routing or Shattered (its soldiers are seen running); `withdrawing` while its order is Withdraw.
- A mark is the freshest memory among the player's sides; a regiment is in `enemies` or in `marks`, never in both, and in neither once the memory has faded (SIM-VIS-005).
- `soldiers` lists living soldiers of the regiments the view lists whole or sees. A debug soldier's `ammo` is present only for a soldier that carries missiles.
- `plans` has one entry per side the engine AI decides for; a battle with no engine side has an empty list.
- `as` must be a player the agent holds, or `"debug"`: a player of no side is `play.unknown_player`, one the engine holds `play.not_your_player`.

Measured on the target PC (`docs/evidence/phase4/observe_20k.json`, 2026-12-07): on the 20k fight, 1,500 ticks after first contact, an observation at `regiments` detail returns in 3.5 ms at most in the fair view (51 own regiments, 48 enemies in view, 32 kB) and 4.4 ms in the debug view (every regiment with its path, the plan; 65 kB), against a limit of 50 ms; the `soldiers` detail with its default cap of 2,000 takes 9.4 ms.

### 6.4 What the fair view never contains

The list the test of T4-021 walks. The schema enforces the same list, so an observation that leaks is not a valid observation.

1. A regiment that the player's side neither sees at this tick nor remembers: absent from `regiments`, `enemies`, `marks` and `soldiers`.
2. A remembered regiment: nothing but the mark's six keys, with the values of the tick it was last seen.
3. An enemy in view: nothing but the eight keys above. Never `morale`, `morale_state`, `fatigue_state`, `order`, `engaged`, `initial`, `groups`, `formation`, `ranks`, `files`, `fire`, `volleys`, `abilities`, `statuses`.
4. An own regiment: never `fatigue`, `integrity`, `energy`, `rout_count`, `los_radius`, `seen_by`, `path`; `morale` only as the whole number.
5. A soldier: never `hp`, `fatigue`, `target`, `ammo`; no soldier of a regiment covered by 1 or 2.
6. The observation: never `plans`.
7. `sides[].own` is true only for the sides of the player in `as`.

The totals in `sides` are for every side, hidden regiments included: the HUD shows them to every player.

### 6.5 Events

Each `step` response carries the events of the ticks it stepped, each as `{ tick, event }` with the event externally tagged (`{ "Engaged": { "regiment": 3 } }`). Per-soldier events are many (every death, every man who left the field, every missile that came down), so by default they come as `counts`: per regiment the soldiers who `died`, `fled` and `withdrew`, and `projectiles_hit`. `events: "all"` lists them too; `events: "none"` returns the counts alone. **What `fled` counts** (T5-089), here, in the observation's side totals and in the `result`: the soldiers who left the field while routing. A man has fled when he reached a cell of his side's escape edge (SIM-FLOW-002) or was still routing when the pursuit ended (SIM-FLOW-015). Routing alone is not fleeing: a regiment that routs and rallies (SIM-MOR-031) loses to `fled` only the men who had left by then, and those who came back are `alive` in the observation and `survivors` in the result. The rule is the same for every side, the one that goes on to win included, so per regiment `initial = survivors + fled + killed` (REQ-SIM-061). A man who left under a `Withdraw` order is `withdrew` in the counts; the observation's side totals count him with the fled, as the casualties line does, and the result counts him among the survivors. A position inside an event or a rejection is written `[x, y]`, as everywhere in the protocol.

In a fair view an event is known when the table says so, judged with the visibility of the tick it happened in:

| Event | Known to the player when |
|---|---|
| `PhaseChanged`, `ControlTransferred`, `Surrendered`, `Ended` | always |
| `CommandRejected` | the command was this player's |
| `DeploymentConfirmed`, `ReinforcementsArrived`, `ReinforcementsDropped`, `GeneralDied` | the side is the player's |
| `PathNotFound`, `FireBlocked`, `AbilityUsed`, `StatusExpired` | the regiment is the player's |
| `Engaged`, `Charge`, `VolleyFired`, `Rallied`, `Shattered`, `Withdrawing` | the regiment is the player's, or an enemy in view |
| `MoraleChanged` | the regiment is the player's; or an enemy in view that starts routing (`to: "Routing"`) |
| `SoldierDied`, `SoldierFled`, `SoldierWithdrew` (per soldier) | the regiment is the player's, or an enemy in view; `killer` is always null |
| `ProjectileLanded` (per soldier) | it hit a soldier of an own regiment or of an enemy in view |

In the debug view (`as: "debug"`) every event is listed as the sim emitted it.

### 6.6 Commands, stamping and the fair mark

`command`'s `kind` is a `CommandKind` in the scenario file's shape (Modding SDK §4.13; `il_cli describe commands` lists every kind with its fields): `{ "Move": { "regiments": [0], "target": [520, 150], "speed": "Run" } }`, or the bare name of a kind without fields, `"ConfirmDeployment"`.

A command is stamped exactly as the application stamps a player's: for the next tick (the session's tick plus one) with the player's next sequence number, both returned in `queued`. Several commands given before a `step` are applied together at the start of that tick, in player and sequence order (SIM-CMD-001..005). The sim checks a command when its tick is stepped, not when it is queued, so `command` answers `queued` after the protocol's own checks (the line, the player) and the sim's verdict is in the response of the `step` that runs that tick: a command listed in `rejected` (with its `command.*` code and the sim's reason) was refused, and one not listed was accepted. (Owner's decision, 2026-12-07; the sim has no way to judge a command ahead of its tick.)

Every response carries `fair`. It is true from `load` until the session first asks for a debug observation, debug events, or a `restore`, and false from then on; a recording carries the mark it had when written (in the replay header's summary and in the first line of the scenario file). So a playtest can claim to have been played under fog only when its recording says so. (Owner's decision, 2026-12-07: nothing is refused, everything is marked.)

`snapshot` and `restore` let an agent try two orders from one moment: a restore puts back the world, the queued commands, the numbering of commands and the recording as they were at the snapshot, so a session recorded after a restore holds only the branch that was kept. Snapshots are kept by name in the session that took them, sixteen at most; a `load`, or a `restore` of a file, starts without any.

With `path` a snapshot is also written as a battle save, the application's `.ilsv`. It holds the recording so far and, as its script, everything the session would still have fed: the rest of the scenario's script, the commands queued and not yet stepped and, at tick 0, the hand-overs to the engine AI. So it stands on its own: `restore { path }` continues it in any session, one that has loaded nothing included, to the hashes the session that wrote it went on to, and the application loads it as it loads its quick save (the seat it gives the person is the agent's lowest player). A file that is no battle save of this build is `cli.not_a_save`; one written with other content is `cli.content_differs`; one that is not there is `cli.not_found`.

`record` writes the session so far as a replay that `il_cli replay --verify` re-simulates, and as a scenario file whose `commands` are every command the session fed (the tick-1 hand-overs included), which `il_cli run` steps to the same hashes: a playtest becomes a regression test by copying one file. The scenario file's first line is the comment `// il_cli play: <stem>, fair: <mark>, <ticks> ticks, final hash <hash>`, and the replay header's summary ends `il_cli play, fair: <mark>`. A command queued and not yet stepped is in neither file: record after the `step` that runs it.

### 6.7 Errors

| Code | When |
|---|---|
| `play.bad_request` | the line is not a JSON object, or is longer than 1 MiB |
| `play.unknown_request` | `request` is missing or names no request |
| `play.bad_field` | a field is missing, unknown, of the wrong type or out of range; a `kind` that is no `CommandKind` |
| `play.no_session` | anything but `load` and `quit` before a `load` |
| `play.unknown_player` | a player no side of the setup has |
| `play.not_your_player` | a command or a fair view for a player the engine AI holds: player 255 in every battle, or one handed over with `ai` |
| `play.unknown_snapshot` | `restore` of a name this session never took |
| `play.no_result` | `result` before the battle has ended |
| `play.battle_ended` | `command` after the battle has ended |

A `load` that fails answers with the code of the fault it met, the same code `il_cli run` would exit with (`setup.*`, a content code, `cli.not_found`); a `restore` of a file answers likewise (`cli.not_a_save`, `cli.content_differs`, `cli.not_found`), and a `snapshot` or `record` that cannot write its file `cli.unreadable`. A command the sim refuses is not an error of the request: it is a row of `rejected`.

### 6.8 A worked session

[`schemas/examples/play.session.jsonl`](schemas/examples/play.session.jsonl), validated line by line on every push: an inline setup (hastati and velites for player 0 against the engine's hoplites and archers), a fair observation at tick 0, two commands of which the sim refuses one, a step until the hastati are engaged, a snapshot, a debug observation (the `fair` mark drops), an order to withdraw that ends the battle two ticks later and is taken back by a restore, a recording, and two refused requests. The two observations are also [`observation.fair.json`](schemas/examples/observation.fair.json) and [`observation.debug.json`](schemas/examples/observation.debug.json). The file is the transcript of a real session (since T4-022): `crates/il_cli/tests/play_record.rs::the_worked_session_is_what_the_binary_answers` sends its requests to the binary in batch mode and compares every response with the file's, equal on every system (since T4-053; before it only on Windows, where the file was recorded, PRD OQ-12).

### 6.9 A campaign session (T5-028)

`load` with a `campaign` starts a campaign in place of a battle: the same lines, the same process, one session at a time. A campaign has a turn where a battle has a tick, so its responses carry `turn` and `campaign_phase` (`PlayerPhase` while a played faction has orders to give, `Resolution` while a battle waits; SIM-CAMP-001), with `tick` and `phase` null; `hash` is the campaign's as `il_cli campaign run` prints it. A battle's responses have neither `turn` nor `campaign_phase` and are byte for byte what they were. Everything is named as the files name it: content and factions by Content ID, a province by its id in the campaign map file, an army and a regiment by the number the observation gives.

| Request | Fields | The response adds |
|---|---|---|
| `load` | `campaign` (a campaign map's Content ID); `faction` or `factions` (the factions the agent plays; neither: the engine plays all, as `campaign run` does); `seed` (1) | `factions: [{ faction, controller: "agent" \| "engine", rebels }]`, `waiting` |
| `command` | `faction`, `kind` | `applied: { turn, seq }`, `events`, `waiting` |
| `end_turn` | `faction` (that one faction ends its turn) or `turns` (1; that many whole turns, 1,000 at most) | `ended` (turns ended by this request), `events`, `waiting` |
| `observe` | `as`: a faction the agent plays, or `"debug"` | `observation` ([`schemas/campaign-observation.schema.json`](schemas/campaign-observation.schema.json)) |
| `snapshot` | `name`, `path`? | `snapshot_turn`, `written` |
| `restore` | `name`, or `path` of a campaign snapshot file (no `load` needed before it) | `snapshot_turn`, `waiting`; with a file also `factions` |
| `record` | `campaign` (the file to write) | `written` |
| `quit` | | |

- **Commands are checked and carried out when they are given** (SIM-CAMP-001), so the verdict is in the `command`'s own response and there is no `rejected` list: `applied`, or `ok: false` with the refusal's code, `order.*` (below). A refused command changes nothing and takes no sequence number. `kind` is externally tagged as a battle's is: `{ "SetTax": { "province": "latium", "level": 2 } }`, or the bare name `"EndTurn"`; a field it has not is `play.bad_field`. `il_cli describe commands` lists the twelve campaign commands under `campaign_commands`, each with its fields, the phase that takes it, its refusals, an example and `built`: whether its rule is carried out yet. Today `SetTax` and `EndTurn` are; the others are read, checked for whose army or province they name, and refused with `order.not_built` until their task (T5-021 to T5-025).
- **`end_turn`** gives `EndTurn` for every played faction that has not ended, and the campaign runs on: the engine's factions decide, the turn is resolved and ended, and the next `PlayerPhase` opens. With `faction` only that faction ends, and the turn runs on once all played factions have. It stops early at a battle that waits for its answer, and `waiting` says which: `{ for: "orders", factions }`, `{ for: "battle", battle }` or `{ for: "nothing" }`. The battle's answer and the nested battle session arrive with T5-025.
- **`events`** are those of the request, in order, each `{ turn, event }` with the event externally tagged (`{ "TurnEnded": { "turn": 0, "hash": "…" } }`; the `hash` of `TurnEnded` is taken at the turn's end, before the next turn starts, and is not the header's). The agent is sent what its factions may know: what everyone knows (a turn's start and end, a province captured, a treaty, a war, a battle's outcome, a faction destroyed, the campaign won) and what is their own (their armies, generals, research, buildings, recruits, rebellions in their provinces, proposals they made or received).
- **The fair mark** is a battle's: true until a debug observation or a restore.
- **Snapshot, restore, record.** A named snapshot holds the world and the recording as they were; with `path` the world is also written as a campaign snapshot file, which `restore { path }` and `il_cli campaign run --restore-from` read. A session restored from a file has no recording (`record` then answers `cli.failed`). `record { campaign }` writes a **campaign recording**, a JSON5 file: `{ campaign, seed, factions: [the played ones], commands: [{ turn, faction, kind }] }`, every command the campaign took in the order it took them, `EndTurn`s included, under a first comment line with the fair mark, the turn and the hash. `il_cli campaign run <map> --turns N --commands <file>` plays it to the session's hashes (§5.6), which makes a played campaign a test.

**The two views.** `observe { as: <faction> }` is what that faction may know (SIM-CAMP-004); `as: "debug"` is everything. The observation has `turn`, `season`, `year`, `phase`, `hash`, `view`, `as`, `map`, `waiting`, `winner`, and five lists: `factions`, `provinces`, `armies`, `relations`, `proposals`, and `pending_battle`. A row holds what everyone who sees it knows, and an `own` object with what only its owner knows; in the fair view a row that is not the observing faction's has no `own`. The fair view is built from the world's own `CampaignView` of that faction and is never the debug view with fields removed.

**What the fair campaign view never contains** (`crates/il_cli/tests/play_campaign.rs` holds a fair view to this table, with the debug view of the same moment as the witness that there was something to hide):

| Of | Everyone knows | Only its owner knows (`own`) | Never in a fair view |
|---|---|---|---|
| a faction | `faction`, `controller`, `rebels`, `destroyed`, `provinces` (how many it owns) | `treasury`, `research`, `technologies`, `next_seq`, `ended` | another faction's `own` |
| a province | `province`, `owner` (the settlement and the terrain are in the map file) | `population`, `tax_level`, `public_order`, `buildings`, `construction`, `recruiting`, `unrest_turns`, `captured_turn` | the `own` of a province another faction owns |
| an army | `army`, `faction`, `province`, `general: { unit, rank }`, `regiments: [{ id, unit, count, experience_points }]`, to those who see it | `general_wins`, `general_name_key`, `movement_left`, `path`, `came_from` | an army that stands outside the faction's own provinces, its allies' and the provinces next to those; the `own` of another faction's army |
| a pair of factions | `a`, `b`, `state` (`War`, `Peace`, `Trade`, `Alliance`) | `attitude_ab`, `attitude_ba`, in the pairs the faction is part of | the attitudes between two other factions |
| a proposal | | `from`, `to`, `action`, `gold`, `turn`, to the two it is between | a proposal between two other factions |
| a waiting battle | | `battle`, `province`, `attacker`, `defender`, to the two it is between | a battle between two other factions |

The debug view has every row in full. What each engine faction chose and why joins it with the campaign AI (T5-026); each system task adds its fields to both views, its rows to this table and a committed session that uses them.

**Errors of a campaign session.**

| Code | When |
|---|---|
| `play.not_a_battle` | `step` or `result` in a campaign session |
| `play.not_a_campaign` | `end_turn` in a battle session |
| `play.unknown_faction` | a faction the campaign has not |
| `play.not_your_faction` | a command, an `end_turn` or a fair view for a faction the engine plays |
| `play.bad_field` | a campaign map the content has not (the message lists those it has); a played faction that is not the campaign's, is its rebels or is named twice; a `kind` that is no campaign command, or names a unit type, a building or a technology that is not loaded |
| `order.unknown_province`, `order.not_your_province`, `order.unknown_army`, `order.not_your_army`, `order.unknown_regiment` | what the command names is not there, or is another faction's |
| `order.bad_tax_level`, `order.bad_target` | a tax level other than 0, 1, 2; a diplomacy action aimed at the faction itself, at the rebels or at no faction of the campaign |
| `order.battle_pending`, `order.no_battle_pending` | an order while a battle waits; an answer to a battle that does not |
| `order.not_your_phase`, `order.out_of_sequence`, `order.unknown_faction`, `order.faction_destroyed` | the world's own guards, which the protocol's numbering and its `play.*` checks meet first; a recording played by `campaign run` can meet them |
| `order.not_built` | a command whose rule a later task builds |

**A worked campaign session:** [`schemas/examples/play.campaign.jsonl`](schemas/examples/play.campaign.jsonl), validated line by line on every push and replayed by the binary (`the_worked_campaign_session_is_what_the_binary_answers`): the flagship's campaign loaded as Rome, a fair observation at turn 0, a tax order that is taken, one for a Greek province and a march, both refused, a snapshot, a turn ended and then three at once, a restore to the snapshot (the fair mark drops), Rome's own `EndTurn`, a recording, and the debug observation. [`schemas/examples/campaign-observation.fair.json`](schemas/examples/campaign-observation.fair.json) is its first observation.

**As built (T5-028).** `crates/il_cli/src/play_campaign.rs` (the session, the observation, the recording) beside `play.rs`; the written form of a command and the recording's replay in `il_sim_campaign::wire`; the refusal codes in `il_sim_campaign::codes`. The tests are `crates/il_cli/tests/play_campaign.rs`: ten turns through the protocol with tax orders in three of them give, turn for turn, the hashes of `campaign run --commands` on the session's own recording; a restore in the middle (by name, from the file in a new session, and in `campaign run --restore-from`) continues to the same hashes; the never-contains table; the refusals; the worked session.

## 7. Seeing and measuring (T4-003; built by T4-030..033)

The play protocol (§6) tells an agent what the simulation holds. This section is about what a player would see and hear, and how fast: a picture of any tick, the application driven like a player's hands would drive it, frame rates, and sound. Four decisions shape it (owner, 2026-12-07, T4-003):

| | Question | Decision |
|---|---|---|
| 1 | Where does offscreen capture live (PRD OQ-11)? | In `il_app`, in an offscreen mode that opens no window and no audio device. `il_cli` stays free of GPU crates and builds anywhere; the price is that `il_app` must compile on Linux for the software-adapter job. |
| 2 | What does a frame-rate assertion do on a software adapter? | It is not evaluated and the command exits 3. Tick-time assertions are evaluated on any machine. Frame rates are closed on a report made on the target machine and committed as evidence. |
| 3 | How does a script name a widget? | By an explicit id or by the locale key of its label, both recorded by thin `il_ui` wrappers every frame. Not by the visible text and not through the accessibility tree. |
| 4 | Which clock? | Simulation ticks and frame indexes only, in scripts, sidecars, widget trees and the sound log. Offscreen frames have a fixed length, so a run is repeatable. Wall-clock time appears only as measured values in the performance report. |

**The offscreen application.** `il_app --offscreen` runs the application's own frame loop (the same states, the same `il_ui` panels, the same snapshot and scene builders, the same sound router) without a window and without an audio device, drawing into a texture of `--size WxH` (default 1280x800). Every frame lasts exactly one sixtieth of a second of application time and the simulation steps inline on that clock, three frames to a tick at normal speed, so the same inputs give the same ticks, frames, widget trees and sound log on every run and every machine. Images are equal from run to run on one adapter and one build; they are never compared across adapters. The machine's `settings.json5` is not read (the defaults apply, unless `--settings <file>` names one), so a result does not depend on who ran it. Offscreen builds and runs on Linux; the windowed application stays Windows-only until Phase 8 (D-9).

**The adapter.** `--adapter auto|gpu|software`, default `auto`: a hardware adapter when the machine has one, else the software adapter (WARP on Windows, lavapipe on Linux; PRD A-7). `gpu` and `software` insist. When the adapter asked for does not exist the command exits 3 with `cli.capability_missing` and draws nothing (PRD R-10). Every output names the adapter that drew it, with `kind` `gpu` or `software`. CI passes `--adapter software` on both runners. The environment variable `IL_HIDE_ADAPTERS` (`gpu` or `all`) makes a command behave as on a machine without those adapters; it exists so that a test can reach exit code 3, and nothing else reads it.

**Output.** The commands of this section take `--json` and then print the envelope of §5.1 like every `il_cli` command (`il_app` reuses `il_cli::output`); their exit codes are §5.1's: 0, 1 for a check that did not hold or a fault in the game's files, 2 for the invocation, 3 for a missing capability. Their diagnostic codes ship with the tasks that build them, in the areas `capture` (shipped with T4-030), `app` (shipped with T4-031) and `check`. A line that does not parse is `cli.usage` in an envelope whose `command` is `il_app`.

### 7.1 Captures

A capture is a PNG of a battle at a tick, or of the application's frame, with a sidecar JSON beside it that says what was drawn (`docs/schemas/capture.schema.json`). An agent reads the sidecar first and the pixels when it wants to look.

```
il_app shot <scenario> --tick N --out <dir> [--name S] [--camera '<json5>'] [--observer SIDE] [--overlay NAME]... [--ui] [--size WxH] [--seed N] [--ai P,...|all|none]
il_app shot --replay <file.ilrp> --tick N --out <dir> ...
il_app shot --list <shots.json5> --out <dir> [--only NAME]...
    every form: [--adapter auto|gpu|software] [--content-root DIR] [--mod DIR]... [--threads N] [--json]
```

Built by T4-030 (`crates/il_app/src/shot.rs`); the battle UI in a capture by T4-031.

- **Reaching the tick.** The battle is stepped headless from the scenario with its scripted commands, exactly as `il_cli run` steps it, so the sidecar's `state_hash` is the hash `il_cli run --hash-every` prints for that tick, which is how a picture is tied to a state. With `--ai` (a shot's `ai`) the named players go to the engine at tick 1 and their scripted commands are dropped, exactly as `il_cli autoresolve --ai` does it (one function feeds both, `il_cli::autoresolve::engine_feed`; `il_cli run` has no `--ai`), and the hash is then the one `il_cli autoresolve --ai … --record-replay` records for that tick. A replay is re-simulated to the tick with its recorded hashes checked on the way (`check.replay_diverged`). A tick the battle or the recording never reaches is `capture.tick_out_of_reach`. `--threads` changes no hash. A snapshot of a play session (§6) is accepted in place of a scenario once T4-022 writes them.
- **Drawing.** The frame is built the way the application builds it: `build_snapshot` with interpolation at the tick itself (nothing is blended toward the next tick), the animation time `tick × 50 ms`, the detail tier chosen from the zoom with the engine's default thresholds, the terrain, sprites, blocks, corpses, projectiles and deployment outlines, then the overlays asked for. `--observer` applies that side's fog of war; without it everything is drawn. With `--ui` (a shot's `ui: true`) the battle's panels are drawn over the world (T4-031): the application itself is started without a window around the battle as it stands at the tick, paused there, and its frame is the picture, so the casualties line, the cards, the HUD and the minimap are the ones a player has, the HUD saying that the battle is paused. The state hash and the counts of the world are those of the plain capture of that tick (a test holds them equal); the sidecar has `ui: true` and `widgets`, the number of widgets drawn. The panels are the local player's (player 0), and so is the fog: `observer` is left out or names that player's side, and a shot that asks for the UI as another side sees it is refused before anything is drawn (`capture.ui_unsupported`, exit 2). A screen that is not a battle at a tick (a menu, the result, the editor) is a `shot` step of an application script (§7.2).
- **The camera** is `shots.schema.json`'s `camera`, given as JSON5 text: a placement (`{center: {x, y}, zoom, rotation}`) or a fit (`map`, `armies`, `army` with a `side`, `regiment` with a `side` and a `regiment`; `margin_m`, `max_zoom`). The default is `{fit: "armies"}`; a fit's margin defaults to 60 m and its zoom is capped at 96 and never goes below 2 pixels per metre, so `fit: "map"` shows the middle of a map too large for the image at that zoom. A fit that names a side or a regiment the battle does not have, or an army with no living soldier, is `capture.bad_camera`. Overlays are named as in `shots.json5`. The capture schema repeats that vocabulary and a test holds the copies equal.
- **A list.** `--list` runs a game's `shots.json5` (§4): every entry becomes `<name>.png` and `<name>.json` under `--out`; paths inside the list are relative to the list's folder, and the content root is that folder when it holds a `mod.json5` (a game's own list), else `game`, unless `--content-root` names one. The whole list is checked against `shots.schema.json` before anything is loaded (`capture.bad_list`, `capture.duplicate_name`); a fault in a list is the game's (exit 1, naming the file), the same fault in flags is the line's (exit 2). `--only` draws the named entries. `--out` is created when the first capture is written: a refused command leaves nothing behind. Acceptance (§10) runs the list.
- **The sidecar** carries the image's path and size, the adapter, the frame index, `coverage` (the fraction of pixels that differ from the clear colour), where the picture came from (file, seed, content hash) and, for a battle, the tick and state hash, the camera as asked for and as placed, `bounds` (the world rectangle that holds everything in the image, so a reader can tell whether a place is in the picture), the tier, `weather` (`clear`, `rain` or `fog`, from the battle's setup, T5-030: rain and fog are drawn with the tint the game's `weather.json5` gives them), the observer, `side_colours` (the colour each side is drawn in, by side index, T4-044), the overlays, `drawn` (soldiers, blocks, corpses, projectiles, ghosts, regiments, lines after culling, and `by_side`, the soldiers and blocks again per side, which says whether both armies are in the picture) and `world` (the simulation's own counts: living soldiers, regiments, the living soldiers the observer may see inside the camera's culling bounds, and how many of those stand in formation). `world` is counted by a pass of its own over the simulation's frame (`il_app::shot::world_counts`), not read from the renderer. The sidecar is checked against its schema before anything is written.
- **Structural checks** (a capture with the UI fails `check.capture_blank` too when no widget was drawn), made by the command on every capture after its files are written, each an error diagnostic that names the sidecar, and exit 1: the image is not blank (`coverage` above 0; `check.capture_blank`); `drawn.soldiers` is what the simulation has to draw (`check.capture_counts`), which is `world.in_view_soldiers` at the detailed and reduced tiers and `world.in_view_soldiers` less `world.in_view_in_formation` at the aggregation tier, where the soldiers in formation are their regiment's block; at the aggregation tier at least one block is drawn when `world.in_view_in_formation` is above 0 (`check.capture_no_blocks`). A game with no block sheet draws every soldier as a sprite at every tier, and the first count applies to it. They catch a renderer that draws nothing or the wrong things, on any adapter. What they do not catch (a wrong colour, a sprite facing backwards) an agent sees by opening the image.

- **Output.** One line a shot (`shot <name>: WxH, tick N, <tier> tier, S soldiers, B blocks, coverage C -> <image>`), `  FAILED <code>: <message>` under a shot whose check failed, and a closing line with the adapter. With `--json` those lines go to standard error and the envelope's `data` is `{ adapter, out, shots }`, `shots` being the sidecars in the order drawn.
- **Across adapters.** The same capture on a machine's hardware adapter and on its software adapter gives the same sidecar except `adapter`, `coverage` (edges are rasterised differently, so the fraction differs in its last digits) and `image` (the path); a test compares the flagship's four where there is a hardware adapter. The comparison is made on one machine; across operating systems the state hash is the same since T4-053 (PRD OQ-12), and the adapters' own differences are as above.

Worked examples: `docs/schemas/examples/capture.battle.json` and `capture.menu.json`.

### 7.2 The scripted application and the widget tree

`il_app [scenario] --script <file> [--out <dir>] [--offscreen] [--adapter K] [--json]` (T4-031) runs an application script (`docs/schemas/app-script.schema.json`): a list of steps performed in order, each through the input path a player's mouse and keys use, so that a script proves a flow works for a player and not merely that the code behind a button works. With a scenario the run starts in that battle, with `--replay` in a playback, otherwise at the main menu. `--out` defaults to `target/app_script/<the script's stem>`.

| Step | What it does |
|---|---|
| `open` | Goes to a menu screen: `main_menu`, `scenarios`, `custom_battle`, `settings`, `load`, `editor`. From a battle or the editor `main_menu` leaves for the menu. |
| `click` | Presses and releases a mouse button on a widget, or on a ground point given in world metres (`button`, `modifiers`, `double`). |
| `drag` | Presses at one ground point and releases at another over some frames: a box selection, a formation drag, a brush stroke in the editor. |
| `set` | Gives a widget a value: a checkbox, a slider, a text field, a choice. |
| `key` | Triggers a bound action by its name in the input bindings (`pause`, `confirm_deployment`, `formation_2`), for one frame or held for several. |
| `wait` | Lets the application run until one condition holds: `ticks`, `until_tick`, `frames`, an `event` of the battle, a `phase`, an application `state`, a `widget` existing. |
| `shot` | Writes the current frame as a capture (§7.1) with its sidecar, optionally moving the camera first, with debug overlays for that frame, with or without the panels (`ui`, on by default). |
| `tree` | Writes the current frame's widget tree. |
| `assert` | Fails the run unless every condition given holds: a widget `exists`, is `enabled`, has a `value` or a `text`; the application `state`; the battle's `phase`; the `winner`. |
| `quit` | Ends the run with success. A script that runs out of steps ends the same way. |

- **Naming a widget.** `{id: "menu.custom_battle"}` or `{key: "il.menu.custom_battle"}`, with `nth` when several widgets show the same key. Ids are dotted paths: the panel, the widget, then a row index or a content id where a list repeats it (`cards.3`, `custom.side.0.row.1.group.0.unit`, `scenarios.file.first_battle`, `editor.picker.map.rome:test_field`, `settings.binding.pause.key.0`). Neither changes with the language, the UI scale or the layout. Where a control and its caption carry the same key, the key means the control. A widget that is not in the frame, is disabled, or is covered by another fails the step, as it would stop a player; one scrolled out of sight in a list is scrolled to first, as a wheel would bring it.
- **Where ids come from.** Every widget the UI draws goes through a thin wrapper of `il_ui::widgets` that takes its id and locale key, draws it, and records its kind, text, rectangle, enabled state, value and parent for the frame. The battle's panels, the menus and the map editor's panels are all on the wrappers, and `tests/tests/widget_wrappers.rs` fails on a source of `il_ui`, `il_editor` or `il_app` that calls the UI library's widgets directly, the way `locale_keys.rs` fails on a literal label. No file is exempt but the wrappers' own.
- **The widget tree** (`docs/schemas/widget-tree.schema.json`) is that record for one frame, written as `<name>.tree.json`: the frame index, the tick, the application's state and screen, the size, the UI scale, the locale, and a flat list of widgets in draw order with `parent` giving the nesting. Rectangles are in pixels of the frame. A widget drawn inside a list but scrolled out of sight is listed: the tree says what the UI holds. Screens: for the menu `root`, `scenarios`, `custom_battle`, `settings`, `load`, `editor`; for a battle `hud`, `pause_menu`, `settings`, `result`; for the editor `map`.
- **How a click is made.** The pointer moves to the centre of the widget's recorded rectangle, the button goes down in the next frame and up in the one after; the application sees a mouse, the UI library and the game's own input both. A step that names a widget waits up to 12 frames for it to be drawn and to hold still for a frame (a panel that has just opened is measured in one frame and shown in the next); after a click, a `set` or a `key` the next step sees the frame that followed. `set` leaves the value for the widget's wrapper, which takes it in the next frame and reports itself changed, and the step fails if the widget then holds another value (a slider clamps). A choice takes the content id or the locale key of the option.
- **Ground points** are projected through the current camera, so a script does not depend on the image size; a point outside the view fails the step (`app.point_out_of_view`, with the bounds in view). A click meant for the ground that lands on a panel fails too, and so does one meant for a widget that the ground takes.
- **Time.** A `wait` counts ticks or frames, never milliseconds. A wait on an event, a phase or a tick gives up after `timeout_ticks` (12,000 by default, ten minutes of battle), one on a state or a widget after `timeout_frames` (600), and a wait that gives up fails the run. `event` takes the names of §6.5.
- **Without a window** (`--offscreen`, every system; `--adapter` as for `shot`) frames have a fixed length of a sixtieth of a second, the battle steps inside the frame on one thread, and nothing reads the machine's clock: the same script on the same build writes the same trees, reaches the same tick and ends on the same state hash, which `crates/il_app/tests/script.rs` holds for every script it runs. Only the frames a `shot` captures are drawn; the others are built in full and handed to the renderer undrawn, so a thousand ticks of a two-thousand-soldier battle take seconds. In a window (Windows only) the script runs in real time, which is for watching it: a `shot` there is skipped and listed under `skipped_shots`.
- **A double click rests first.** `click` with `double: true` waits two thirds of a second before its first press: the UI library counts a third click within 0.6 s of the first as a triple, wherever the first one landed, so a double click right after another step's click would do nothing (found by T4-052).
- **A scripted run does not depend on who runs it.** The settings are the defaults unless `--settings` names a file; the settings file a script saves, its replays (named after the run's own time counted from 1970, not the day's) and its saves go under `--out`; the developer panels are closed until the script opens them (`toggle_profiler`); the custom battle form opens on seed 1 and its Random button counts up; the content is not hot reloaded (a file watcher answers when the system gets to it); sound is off, and `--audio-log` hears the run all the same (§7.4).
- **Failure.** The first step that fails ends the run with exit 1 and a diagnostic naming the step's index (from 0), its `op` and why; what the steps before it wrote is kept. A script file that does not match the schema, names a capture or a tree twice, or asks for a locale the game is not shown in is exit 1 before a frame is made (`app.script_invalid`). The codes are the area `app`: `script_invalid`, `widget_missing`, `widget_disabled`, `point_out_of_view`, `timeout`, `assert_failed`, and `step_failed` for a step that cannot be done where the application is (a `phase` asked of the menu, a click a panel swallowed).
- **Output.** A line a step on standard output, or on standard error under `--json`, whose `data` holds `script`, `name`, `steps`, `steps_run`, `failed` (`index`, `op`, `code`, `message`, or null), `captures`, `trees`, `skipped_shots`, and the final `state`, `screen`, `tick`, `state_hash` and `frames` (`cli-output.schema.json`, the command `script`). A capture's sidecar is `capture.schema.json` with `kind: "ui"`, `source.from: "script"` and the step's index, the count of widgets drawn, and the battle block of §7.1 when a battle is on screen.
- **Where scripts live.** The flagship's under `tests/app_scripts/`: `drag_formation`, `mouse_only_battle`, `rebind`, `editor_map` and `show_keys`, the walkthroughs of docs/08 that needed a person's hands, and since T4-052 the ones that needed a person's eyes (`melee_check`, `volley_check`, `rout_check`, `hill_check`, `ai_check`, `battle_panels`, `save_load`, `replay_playback`; docs/08 §1a maps each check to its command). A game's under `games/<id>/app_scripts/` (§4), each starting at the main menu, where the scenario list names a row by its file's stem; acceptance plays every one (§10, the row `app_scripts`), and a scaffold has `first_battle.json5`.
- **Captures with the UI.** Any frame of the application with its panels over it is a `shot` step of a script. For a battle at a tick, `il_app shot --ui` (or `ui: true` in a capture list) does it in one line (§7.1).

Worked examples: `docs/schemas/examples/app-script.custom_battle.json5`, and `widget-tree.main_menu.json`, which is the tree that script's first step writes (a test holds them equal).

### 7.3 Performance capture

`il_app <scenario> --perf-report <file> [--from-tick T] [--ticks N] [--zoom-sweep z1,z2,...] [--stages] [--assert "<expr>"]...` steps the battle to `--from-tick`, then measures `--ticks` ticks and writes a report (`docs/schemas/perf-report.schema.json`): the machine and the adapter, the scenario and its size, the threads in use, tick time (mean, 95th percentile, maximum), and for each zoom step the detail tier, the frames drawn and skipped, the frame rate (`mean`, `low` from the 95th-percentile frame time, `min` from the longest), frame time, main-thread build time, render time, and what a frame of that step drew. With a sweep the measured ticks are shared equally among the zoom steps, in the order given (a count the steps do not divide is exit 2); without one there is one step at the camera's zoom. `--ticks` defaults to 600. `--stages` adds the tick broken down by schedule stage. Built by T4-032 (`crates/il_app/src/perf.rs`).

- **The run.** The battle is stepped headless to `--from-tick` and held there, paused, until the first frame is about to be drawn, so the first zoom step loses no tick to a window that is still opening. A zoom step is the frames that show its share of the ticks. When a step begins the camera is aimed, once, at the anchor of the living regiment nearest the centre of mass of all living soldiers (`il_app::scene::battle_focus`), which in a fight is a regiment in the melee, and it stays there for the step: a close zoom aimed at the middle of the armies would as often measure the empty ground between them, and `drawn` says what each step held. A measured run forces vsync off, mutes, hides the profiler, takes no key or mouse input, and reads no settings file unless `--settings` names one, so a report does not depend on who ran it. `--size WxH` sets the window's inner size (the report carries the size the window really got); `--threads` as for the window. A battle that ends inside the measured ticks, or a `--from-tick` it never reaches, is exit 2; so is a run that stands still for ten times its length. A zoom step in which fewer than two frames were drawn (a hidden or minimised window, a locked screen) is an error and no report is written: a run that measured nothing never passes.
- **The numbers.** `tick_ms` is every measured tick's wall time on the thread that steps it. A frame is a `FrameJob` the renderer drew; `frame_ms` is the time from one drawn frame to the next within a step, `fps.mean` 1000 divided by its mean, `fps.low` by its 95th percentile, `fps.min` by its maximum. `skipped` counts frames that were built and not drawn: replaced in the mailbox by a newer one, or refused by the surface. `build_ms` is the main thread's time from the simulation's frame to the hand-over (snapshot, scene and, in a window, the UI; offscreen no UI is built); `render_ms` the renderer's time for the frame, the present included. `drawn` is what the step's last frame held.

- **What is measured where.** In a window the run uses the real threads and presents with vsync off; that is the measurement of the game. With `--offscreen` frames are drawn into the texture and not presented, one after another on the calling thread with the GPU waited for after each, and this mode alone runs on the wall clock rather than on fixed frames: it measures drawing without a display. It takes `--adapter` and runs on Linux; in a window `--adapter` is refused, the window taking the system's adapter. Until T4-031 `--offscreen` runs only with `--perf-report`. On a software adapter the frame numbers are written but say nothing about the game, and the report's `adapter.kind` says so.
- **Assertions.** `<metric>[@[<=|>=]<zoom>] <op> <number>`, with `op` one of `<`, `<=`, `>`, `>=`. Metrics: `tick_ms.mean`, `tick_ms.p95`, `tick_ms.max`; `fps.mean`, `fps.low`, `fps.min`; `frame_ms.mean`, `frame_ms.p95`, `frame_ms.max`. A frame metric holds when it holds at every zoom step, or at the steps the filter names: `@4` the step at zoom 4, `@<=4` every step at or below it, `@>=24` every step at or above it. Examples: `tick_ms.p95 <= 50`, `fps.min >= 30`, `fps.mean@<=4 >= 60`. An expression that does not parse, or a filter that matches no step, is exit 2.
- **Outcome.** Each assertion is written into the report with the value measured and `passed`. A failed assertion is an error diagnostic (`check.perf_threshold`, naming the report) and exit 1. On a software adapter an assertion on `fps` or `frame_ms` is not evaluated (`passed: null`) and the command exits 3, unless a tick-time assertion failed, which is exit 1; tick-time assertions are evaluated everywhere. The report is written in every one of these cases. With `--json` the envelope's `command` is `perf` and its `data` the report; the run's text (one line for the run, one for the tick, one a zoom step, one an assertion) goes to standard error.
- **What closes a frame-rate criterion.** A report made by this command on the target machine, in a window, committed under `docs/evidence/` (T4-032 reproduces the Phase 3 zoom sweep that way and closes T3-032 on it). CI, which has only software adapters, asserts tick times and checks the report's shape.

This reverses a decision. T3-031 chose not to have a frame test without a window, the owner's zoom sweep being the evidence for frames. Since D-3 and D-6 an agent must be able to see a frame and a done-criterion must be a command: frames are now drawn and checked structurally in CI on a software adapter (§7.1, §7.2), and frame rates are measured by a command on a GPU instead of by the owner's eye. What stays of the old decision is its reason: a software adapter's frame rate is not asserted.

Worked examples: `docs/schemas/examples/perf-report.gpu.json` and `perf-report.software.json`.

### 7.4 Sound

`--audio-log <file>` on any `il_app` run (a window, `--offscreen`, a script, a capture, a performance run) writes the sound log: JSON Lines, a `header` record and then one record for every decision of the sound router, in the order taken (`docs/schemas/audio-log.schema.json` describes one line). Built (T4-033) for the window, for one `il_app shot` (a `--list` is many battles and is refused) and for `--offscreen --perf-report`; the scripted application takes the flag with T4-031.

- **`play`**: a sound was started: the frame, the tick, the sound event (`charge`, `clash`, `death`, ...), the battle event that caused it, the regiment and the world position when the event has them, the sample, its variant index, the gain, the pan and the sample's length.
- **`drop`**: an event asked for a sound that was not started, with the reason. The router asks in this order and gives the first that holds: `no_sample` (the set has no sample for the event and the unit names none, or the file did not load), `culled` (outside the camera's view plus the set's pad, or the event's regiment is not on the field any more), `zoom` (at or beyond the far zoom only the roar plays), `interval` (inside the event's minimum interval, or a second one in the same frame), `event_voices`, `set_voices` (the voice caps), `frame_cap` (the frame's eight plays). Every event that asks for a sound is exactly one `play` or one `drop`; an event that is silent by design (a move order, an arrow that missed) writes nothing.
- **`mix`**: the zoom mix: the camera's zoom, the zoom curve's weight, the engaged soldiers, and the target gains of the effects track and of the roar; written in a battle's first frame and whenever a gain has moved by more than 0.01.
- **`header`**: the sound set, whether a device was open (`none` offscreen: the log records what would have been heard), the observer's side, and `frame_ms`, the fixed frame length the router's intervals and voice lengths were counted on (null in a window, where two runs differ).

Records carry the frame index and the tick and no wall-clock value. With no window, the router counts time as `frame × frame_ms` and takes each sample's length from its WAV header, so the log is identical on every run and a test can assert on it: a charge shout for every charge, no individual effect at far zoom, the roar rising with the engaged count, the limits respected, nothing heard from out of range (`crates/il_app/tests/audio_log.rs`, written in place of docs/08's listening check).

**Which frames, and who listens (as built, T4-033).** With no window the log hangs on the simulation's ticks: each tick is heard as one frame, `frame = tick × 3` (a counted frame is a sixtieth of a second and a tick a twentieth, so `frame × frame_ms` is the tick's time), and all the tick's events are decided in it, so the frame's eight plays are a tick's eight. No device is opened and no clock is read; the log is the same bytes on every run of one build on one system, with any `--threads`. (Across Windows and Linux the battle is the same since T4-053, PRD OQ-12; the log is still not held to equal bytes there, because the mix's `near_weight` takes the platform's logarithm.) The listener is a camera that is a function of the tick alone:

- **`il_app shot <scenario> --tick T --audio-log F`** hears ticks 1 to T. The listener of a tick is the shot's `--camera` placed on the battle as it stands at that tick: a `center` and `zoom` stand still, a `fit` follows what it frames. Where a fit cannot be placed (the army it frames is gone) the listener stays where it last stood. `--observer` is the side that listens (its faction's sound set, its victory or defeat). This is the quick way to hear a whole battle: it is stepped as fast as the machine goes and drawn once.
- **`il_app <scenario> --offscreen --perf-report R --from-tick A --ticks N --audio-log F`** hears the measured ticks, A + 1 to A + N, each under its zoom step's zoom, looking at the battle's focus as it was on the step's first tick. The frames that run draws are paced by the wall clock and decide nothing in the log.
- **In a window** the log follows the frames as they are drawn: `frame` counts the frames routed since the battle's header, `frame_ms` is null, `device` says whether the system's output was open, and a window that plays several battles writes a header at the start of each. Two such runs differ.

A sample whose file is missing or is not a WAV is one `audio:` warning on standard error, and every play of it is a `no_sample` drop.

**The samples themselves** are measured by `il_assets::measure` (T4-033), in integers from the 16-bit samples, and `il_cli assets lint` reports what is outside the bounds (§8.6, T4-040): the peak (at least 8,192, a quarter of full scale); clipping (no run of three or more samples at the rail); the loudness, the root mean square over the 20 ms windows that are not silent (1,000 to 16,384 of 32,768); the length (30 ms to 4 s, a loop up to 20 s); for a sound played once, the silence it starts with (at most 20 ms) and ends with (at most 250 ms), silence being 1 % of full scale; the DC offset (at most 328); and for a loop the seam, the jump from its last sample back to its first (at most eight times the mean jump between neighbouring samples, plus 64). The flagship's 18 samples are inside all of them (`crates/il_assets/tests/flagship_samples.rs` prints the table with `--nocapture`).

Worked examples: `docs/schemas/examples/audio-log.header.json`, `audio-log.play.json`, `audio-log.drop.json`, `audio-log.drop-unplaced.json` and `audio-log.mix.json`.

## 8. The asset pipeline (T4-004 specifies, T4-040..043 build)

What a game is seen and heard through is made by commands, from sources an agent can write: recipes for the procedural generators, frames and samples brought in from any outside tool, and scripts for maps. Nothing in this section needs a window, a GPU or an audio device, and none of it is read by the simulation: sprites, sounds and the files they are made from are outside the content hash, so remaking them moves no replay and no hash log (a map is content, and its script makes exactly the file the editor's Save would).

**Integers only.** The generators and the packer compute in integer arithmetic (fixed point where a fraction is needed) and a recipe holds integers only: pixels, centimetres, milliseconds, hertz, per cent and per mille. The bytes they write are therefore the same on Windows and on Linux, on every machine, and a test holds one committed checksum per generated file on both CI runners. The code is the crate `il_assets` (SAD §5.2: no GPU, window, UI or audio crate, the workspace's ban on float arithmetic kept). Map scripts are the one exception, stated in §8.4.

| Command | What it does | Built by |
|---|---|---|
| `il_cli assets gen <game dir> [--only <name>]…` | Runs the recipes that describe what to draw or synthesise: writes sheets, masks, icons, sprite sets and samples. `--only` takes a recipe's file name without `.json5`; a name no recipe has is exit 2 | T4-042 (sounds, built), T4-041 (sprites, built) |
| `il_cli assets import <png, folder or wav> --game <dir> (--sprites <set id> --frame WxH --origin X,Y --anims <states> \| --sound <name>)` | Brings frames or a sample from outside into `assets_src/` in the layout of §8.5, converting what it can and refusing the rest | T4-040 (built) |
| `il_cli assets pack <game dir>` | Packs the `frames` recipes into sheets and sprite sets and copies the imported samples into `assets/` | T4-040 (built) |
| `il_cli assets lint <game dir> [--deny-warnings]` | Checks every sheet and sample the game's content names: each finding is a diagnostic (§8.6); exit 1 when one is an error | T4-040 (built) |
| `il_cli assets sheet <game dir> (--unit <id> \| --faction <id>)… --out <dir> [--ground <zone id>]` | Writes contact sheets as PNG with a sidecar (§8.7), for the agent to look at | T4-040 (built) |
| `il_cli map apply <script> --out <mod dir>`, `map check <map id or script>`, `map plot <map id or script> --out <png>` | Makes a map from a script, prints the editor's diagnostics for a map, draws a map and its nav grid (§8.4) | T4-043 (built) |
| `il_cli campaign map apply <script> --out <game dir>`, `campaign map check <map id or script>`, `campaign map plot <map id or script> --out <png>` | Makes a campaign map from a script of its land and its provinces' sites, prints what the geometry and the loader find in it, draws it (§8.8) | T5-013 (built) |

Every command takes `--json` and answers with the one envelope of §5.1; `gen`, `pack`, `import`, `sheet`, `map apply` and `map plot` print one `wrote <path> (<n> bytes)` line per file they write. The `<game dir>` of an `assets` command is the game's folder: its content is loaded as the content root, its `assets/` is what is checked and drawn, and `--mod` adds the content of mods after it (the engine itself loads sheets and samples from the content root's `assets/` only). The `map` commands take `--content-root` and `--mod` as every other command does.

### 8.1 Sources and what is made from them

```
<game>/
  assets_src/                       sources: written by a person or an agent, or brought in
    sprites/
      hastati.json5                 a sprite recipe (§8.2): what to draw, or which frames to pack
      velites/                      the frames of the recipe velites.json5 when its kind is `frames` (§8.5)
    sounds/
      clash.json5                   a sound recipe (§8.3)
      horn.wav                      a sample from outside, already in the engine's format (§8.5)
  maps_src/
    valley_crossing.json5           a map script (§8.4)
  assets/                           made: what the engine loads
    sprites/hastati.png             the sheet; hastati.mask.png its team mask; icons/hastati.png the card icon
    sounds/clash_1.wav, clash_2.wav
    maps/valley_crossing.hgt
  content/
    sprites/hastati.json5           made: the sprite set (Modding SDK §4.12), named after the recipe file
    maps/valley_crossing.json5      made: the map (Modding SDK §4.7)
    sounds/battle.json5             written, not made: the sound set (Modding SDK §4.14)
```

- A made file is never edited by hand: change its source and run the command again. Each made text file starts with a comment that names its source. The made files are committed with their sources, so a game runs from a fresh checkout without running the pipeline, and a test holds the two together (the committed sheet is what the recipe makes).
- **The sprite set is made; the sound set is written.** A sprite set is geometry that follows from the sheet (frame size, columns, which columns are which state), so the packer writes it. A sound set is tuning that follows from nothing (which event plays which samples, how often, how loud; the roar's reference; the zoom curve), so it stays content that its author writes, and `assets lint` holds it and the files together: a sample a sound set or a unit names that is not under `assets/` is `asset.sample_missing`, and a file under `assets/sounds/` that nothing names is `asset.sample_unused`.
- `assets gen` and `assets pack` write only under `assets/` and `content/sprites/`; `assets import` writes only under `assets_src/`; `map apply` writes only `content/maps/<item>.json5` and `assets/maps/<item>.hgt`. `gen` and `pack` do not rewrite a file that would not change, and say how many they left, so that a pack that changes nothing touches nothing.
- **The record of what was made, and `--prune`** (T5-083, `il_cli::made`). `assets gen` and `map apply` each keep a record in the game folder, `assets_src/made.json` and `maps_src/made.json`: `{ by, files }`, where `files` maps every file the command made to the recipe or the script it came from, both as paths under the game folder. The record is written only when it changes, with its own `wrote` line, and is committed with the game. A recorded file is **stale** when its source is no longer a file, or when the command read that source to the end and it did not make the file again (a recipe that no longer asks for an icon; a script whose map has another id). A source the run did not read keeps its files: another recipe under `--only`, a recipe with a fault. Without `--prune` the command prints one line naming the stale files and leaves them, still recorded; with it each is deleted with a `pruned <path> (made from <source>)` line and leaves the record. `data` carries `record`, `stale` (`[{ path, source }]`) and `pruned`. Nothing that is not on the record is ever deleted, and an entry outside the folders the command writes (`assets/` and `content/sprites/` for `gen`; `content/maps/` and `assets/maps/` for `map apply`) is dropped unread, so a record edited by hand cannot point the command at another file. `map apply` records only a script inside the folder it saves into, and prunes when it is run for any script of that folder. A file made before the record existed is not on it: the first run records what the sources make today. `assets pack` keeps no record.

### 8.2 Sprite recipes

`assets_src/sprites/<name>.json5`, `docs/schemas/sprite-recipe.schema.json`. One recipe makes one sprite set: `content/sprites/<name>.json5`, the sheet at `atlas` (default `sprites/<name>.png`), its team mask beside it (`<name>.mask.png`) when any layer takes the side's colour, and, when `icon` is given, a card icon at `sprites/icons/<name>.png` with its own mask.

**The sheet.** Rows are the eight facings in the engine's order, counter-clockwise from east: `e`, `ne`, `n`, `nw`, `w`, `sw`, `s`, `se` (row 0 looks east, toward +x; a `blocks` or `emblem` sheet has one row). Columns are frames, the states one after another in the order `idle`, `walk`, `attack`, `die`, then any other by name. A sheet is drawn at 30 pixels a metre (`il_render::SHEET_PIXELS_PER_METRE`), so a 170 cm figure is 51 pixels tall; `origin` is the pixel of a frame that sits on the soldier's ground position.

**Colours and the side.** A recipe's `palette` names real colours (`#rrggbb`); a layer's colour is a palette name or a hex value. The reserved name `team` is the side's colour: the generator draws that layer in a pale neutral (so that the renderer's tint shows true) and marks its pixels in the mask sheet, white where the side's colour applies in full. The renderer multiplies the side's colour into the masked pixels only (T4-044); a sprite set with no mask is tinted whole, as every set was before. Give `team` to something large that shows at every zoom, the tunic or the shield's face: it is how a player tells the sides apart.

**The outline.** Every drawn figure gets a dark line around it (`outline`, default `#1a1410`), which keeps a soldier legible on ground of his own colour; it is what the contrast lint leans on.

**Kinds.**

- **`figure`**, a soldier on foot (`figure`): the body (`skin`, `hair`), `clothing` (`tunic`, `legs`), `armour` (`linen`, `mail`, `scale` or `plate`, with optional `greaves`), a `helmet` by shape (`cap`, `conical`, `crested`, `plumed`, `hood`), a `shield` by shape (`round`, `oval`, `scutum`, `crescent`, `kite`) with optional rim and boss, a `weapon` by kind and length (`sword`, `spear`, `pike`, `javelin`, `axe`, `club`, `bow`, `sling`, `lance`), a `cloak`; `height_cm` and `build`. Every layer but the body may be left out. Default frame 96 x 96, which holds a raised sword and a levelled spear; a pike needs a larger `frame`.
- **`mounted`**, a rider on a mount: `mount` (`horse`: coat, mane, trappings) and `rider`, a figure drawn seated. Default frame 128 x 128.
- **`vehicle`**: `vehicle` (`chariot`: body, trim, wheels), its `team` (a count of mounts abreast) and its `crew` (one to three figures, the driver first). Default frame 160 x 144.
- **`blocks`**, the one frame the renderer stretches over a regiment at the far tier (TDD §10.1): an outline, a flat body and a lighter band along the edge that is mapped to the regiment's front. A game has one, in the sprite set whose item is `sprites_blocks`.
- **`emblem`**, a flat device for a faction: a field (`disc`, `shield`, `banner`, `square`) with up to three charges (`disc`, `ring`, `star`, `cross`, `chevron`, `bars`, `crescent`, `wreath`, `sun`, `tower`). Written as a one-frame sheet; nothing in the battle reads it, the campaign's screens will (Phase 5).
- **`frames`**: frames made in any outside tool, packed as they are (§8.5).

**States.** `anims` names the states and gives each its frame count and rate. The generator draws four: `idle` (standing, the weapon at rest), `walk` (the legs alternate and the body bobs), `attack` (by the weapon's kind: a swing, a thrust, a throw, a draw and loose) and `die` (the figure falls; its last frame lies on the ground, and a weapon longer than the figure is let go). The engine plays `idle` and `walk` always, `attack` for a soldier who is fighting when the set has it, and shows the last frame of `die` for the fallen (T4-044); a set without `attack` or `die` plays `idle` and dims the fallen, as before.

**As the engine draws it (T4-044, built; TDD §10.1).** A sprite set names its mask (`mask`), its icon and the icon's mask (`icon`, `icon_mask`); `assets pack` writes `mask` into the set when it makes one. The colour of a masked pixel on screen is its texel multiplied by the side's colour, channel by channel, so a white masked pixel is exactly the side's colour and the pale neutral the generator draws `team` layers in shows it a little darker; an unmasked pixel is the sheet's own colour under every side. A side's colour is its faction's `colour_primary`; when that is within 100 (the sum of the three channel differences) of an earlier side's colour, as for two armies of one faction, the side takes its faction's `colour_secondary`, and failing that a colour of the fixed palette. A capture's sidecar lists them (`battle.side_colours`, §7.4), and `assets lint` and the contact sheets tint through the mask as the renderer does. The fallen are drawn at half brightness, in the last frame of `die` when the set has it. A regiment's card in the battle UI shows the icon of its first unit in its side's colour.

**What the generator guarantees.** The same recipe gives the same bytes on every machine: shapes are rasterised with integer coverage at four sub-samples a pixel a side, colours are mixed in integers, and the PNG is written with one fixed filter and compression setting. A layer that would leave the frame is cut at its edge and reported (`asset.frame_overflow`).

**What a recipe may not say** (each `asset.recipe_invalid`, and the recipe makes no file): `team` as a name of the `palette`; a colour that is neither `team`, a hex value nor a name of the palette; `outline: true` (leave it out for the default line, give a colour, or `false`); for a drawn kind, a state other than `idle`, `walk`, `attack` and `die`, or no `idle`; for `blocks` and `emblem`, anything but `idle` with one frame.

As built (T4-041; `il_assets::figure` on `il_assets::paint`, the recipe's types in `il_assets::look`). A figure is a small model of joints in millimetres in its own frame (to its right, forward, up). A frame turns the model to the row's facing, projects it as the game's camera does (the ground's depth at half its length, 30 pixels a metre) and paints its parts back to front: a limb is a thick line between two joints, a head a ball, a shield, a wheel and a car's panel flat plates, and each part carries a darker rim of its own colour, which is what keeps an arm apart from the chest it crosses. Mail is speckled, scale is banded and a linen skirt is striped, by a pattern in the paint. `walk` takes the legs and arms through one stride over its frames (a horse's legs in diagonal pairs); `attack` is by the weapon (a sword, an axe and a club come down; a spear, a pike and a lance are thrust; a javelin is thrown; a bow is drawn and loosed on the last frame; a sling whirls); `die` tips a figure backward over its frames, a rider and a vehicle onto their side, until the last lies flat around the ground position. The outline pass keeps every pixel that is at least half covered or lies beside one and makes it opaque, so a sheet has hard edges at every zoom, and a shaft or a bowstring is never drawn thinner than a pixel and a half. The icon is the idle figure looking south-east, scaled into its square, with its own mask. `il_cli assets gen game` makes sixty files: the eighteen samples, and from the nine recipes under `game/assets_src/sprites/` (`hastati`, `velites`, `general_rome`, `hoplite`, `general_greece`, `archer`, `cavalry`, `general_persia`, each a sheet, a mask, an icon, its mask and a sprite set; and `blocks`) forty-two more. Every flagship unit has a sprite set of its own; the six sheets by category and their sets are gone. The kinds no flagship unit uses are drawn from fixtures, `tests/assets/recipes/chariot.json5` and `emblem.json5`. `il_cli genart` runs the same recipes and holds no drawing of its own.

Worked example, validated by `tests/tests/content.rs`: `docs/schemas/examples/sprite-recipe.hastati.json5`, the flagship's hastati (a mail shirt, a plumed bronze helmet, a tall shield and a tunic in the side's colour, a short sword; four states; a 48-pixel card icon).

### 8.3 Sound recipes

`assets_src/sounds/<name>.json5`, `docs/schemas/sound-recipe.schema.json`. One recipe makes one sample, `assets/sounds/<name>.wav`, or with `variations: n` the samples `<name>_1.wav` to `<name>_n.wav`, in the format the engine loads: 16-bit PCM, one channel, 22,050 Hz.

- **Layers** are summed: each is a `wave` (`sine`, `triangle`, `saw`, `square` at `freq_hz`, or `noise`), a `level` over time, an optional one-pole `filter` (`lowpass` or `highpass` with a `cutoff_hz`), and an `offset_ms` at which it starts.
- **Envelopes.** `freq_hz`, `level` and `cutoff_hz` are each one integer, or breakpoints `[[ms, value], …]` joined by straight lines. Levels are per mille (0 silent, 1000 full). A sound that is played once should end at level 0, or it stops with a click.
- **The peak.** The summed layers are scaled so that the largest sample is `peak` per mille of full scale (default 800), which keeps every sample of a game at one loudness before the sound set's gains.
- **Variations.** `seed` seeds the noise; each variation after the first draws its own noise and moves each layer inside its `vary` (pitch and level by a percentage, the start by milliseconds), so that three clashes are three blows and not one sample three times. A sound set lists the variations under one event.
- **Loops.** `loop: true` crossfades the tail into the head over `loop_fade_ms`, so the sample wraps without a click; the sound set's `roar` is one.
- **What the generator guarantees.** Fixed-point synthesis: a phase accumulator over a committed sine table, an integer noise generator, integer envelopes and filters. The same recipe and seed give the same bytes on every machine.
- **What a recipe may not say** (each `asset.recipe_invalid`, and the recipe makes no file): a `name` other than its file's; breakpoints whose times do not rise; a tone without `freq_hz`; a frequency or a cutoff outside 20 to 10,000 Hz (the sample rate carries no more); a level over 1000; a `loop_fade_ms` over half the length. An envelope holds sixteen breakpoints at most and a recipe eight layers, so a long pattern (six hoofbeats) is two layers, the second started by its `offset_ms`.

As built (T4-042, `il_assets::synth` and `il_assets::generate`). `il_cli assets gen <game>` renders every sound recipe, writes the samples that changed with a `wrote <path> (<n> bytes)` line each and ends with `<game>: 18 files generated, 0 written, 18 unchanged, 0 errors`; its data lists every file with `changed` and its `source`. The first variation is the recipe as written; a later one draws its own noise and strays inside each layer's `vary`. A loop is rendered `loop_fade_ms` longer than its length and that overrun is crossfaded into its head, so the sample wraps onto itself. The flagship's eighteen samples are made by sixteen recipes under `game/assets_src/sounds/` (`clash` and `death` have two variations each); a test holds the committed samples equal to what the recipes make, on Windows and on Linux, and every one passes the sample lints of §8.6.

Worked examples, validated by `tests/tests/content.rs`: `docs/schemas/examples/sound-recipe.clash.json5` (a burst of bright noise and two falling tones, two variations) and `sound-recipe.roar_loop.json5` (a loop).

### 8.4 Map scripts

`maps_src/<name>.json5`, `docs/schemas/map-script.schema.json`. A map script is a battle map as the list of editor operations that make it: `map` (a new blank map, or a map of the loaded content to edit), optional `header` lines for the top of the map file, and `ops`, applied in order. `il_cli map apply <script> --out <mod dir>` runs the operations through the same session code the GUI editor's tools call, one undo step each, and saves exactly as the editor's Save does: `content/maps/<item>.json5` and `assets/maps/<item>.hgt` (Modding SDK §6.1). A map made by a script and the same map made by hand in the editor with the same strokes are the same bytes.

| Operation | The editor's tool | Fields |
|---|---|---|
| `height` | Height brush | `mode` (`raise`, `lower`, `smooth`, `flatten`), `radius`, `strength`, `from`, `to`, `steps`, `dt`, `falloff` |
| `zone_paint` | Zone brush | `zone`, `radius`, `from`, `to`, `steps`, `dt` |
| `river` | River | `width`, `points` |
| `road` | Road | `zone`, `width`, `points` |
| `polygon` | Polygon (zones; a bridge or a ford over a river) | `zone`, `points` |
| `deployment` | Deployment | `side`, `points` |
| `edge` | The reinforcement edge switches | `side`, `edge`, `on` |
| `structure` | Structure (inert until Phase 6) | `kind`, `side`, `points` or `at` |
| `siege_point` | Siege point (inert until Phase 6) | `kind`, `at`, `facing` |
| `meta` | The metadata panel | any of `id`, `name_key`, `size`, `tags`, `weather`, `base_zone` |
| `move_vertex`, `insert_vertex`, `delete_vertex`, `delete` | Select | `feature` (`kind` and `index`), `vertex`, `at` |
| `hill`, `ridge`, `noise` | none: scripts only | a hill or hollow at a point; a ridge or valley along a line; seeded rolling ground |

- Coordinates are metres, x east and y north, from the south-west corner. A point of a line, a polygon or a single place that lies outside the map is moved to its edge, as a click there is; a brush, a hill or a ridge may be centred outside it.
- A brush stroke is `steps` equal steps from `from` to `to`, with a dab at each end and at every step between; `dt` is the time each dab counts for (a raise of `strength` 7 with `dt` 0.1 lifts the centre by 0.7 m a dab). This is what a person's drag does, written down. Without `to` the stroke is one dab on `from`: a click.
- `edge` says what should hold (`on: true` or `false`) and changes nothing when it already does; every other operation does what its tool does.
- `hill`, `ridge` and `noise` have no tool in the editor. They are the three things an agent wants that a brush makes laborious, and they live in the same core, so the editor can grow tools for them. `noise` is seeded value noise computed in integers. The ground of a map is never below 0 m (a heightmap holds 0 to 655.35 m) and a new map lies at 0: a hollow, a valley or the downward half of `noise` on untouched ground is cut off flat, so raise the map first (`{ op: "hill", at: [0, 0], radius: 16000, height: 10, falloff: "constant" }` raises all of it by 10 m).
- **Faults.** A file the schema refuses is `map.script_invalid`. An operation that cannot be applied to the map as it stands at that point (a zone type or a map the content does not have, a feature index past the end of its list, a wall without points, an id or a size the editor would refuse) is `map.script_op`, with the operation's number, its name, the reason and its line in the script. Either is exit code 1 and nothing is saved.
- **`il_cli map check <map id or script>`** prints the editor's diagnostics (`map.*` and the content codes, Modding SDK §3.6) for a map of the content or for the map a script makes, without saving: zone polygons the map cannot hold, a zone type that does not exist, a side with a reinforcement edge and no deployment zone, a deployment zone far from its edge, a river nothing crosses, high ground a defending army would take at the map's edge (T5-085, below), an id outside the target mod's namespaces (with `--target <mod dir>`). An error is exit code 1, as the editor's Save is blocked by it; `--deny-warnings` makes a warning one too. **The ground the AI will choose** (T5-085, `map.high_ground_on_edge`): an army the engine plays forms its defending line on the highest heightmap sample within its profile's `defend_search_radius` of where it stands (SIM-AI-012), wherever that is. The check asks the simulation's own search (`il_sim_battle::ai::army::highest_ground`) from the centre of each side's deployment zone, for each radius a loaded AI profile has (200 m when the content has none), smallest first, and warns once per side when the place found is higher than the zone's centre and within 40 m of the map's edge: the line would stand with its back to the edge. The message gives the place, its height, the edge and the radius. Flat ground gives no warning (nothing is higher than where the army stands), and a crest 40 m or more inside the map gives none.
- **`il_cli map plot <map id or script> --out <png>`** draws the map on the CPU, north up: the terrain as `il_cli plot` draws it (§5.2), then the nav preview (cells no soldier can enter darkened, cells that cost more than open ground tinted yellow, a magenta dot in every cell of a corridor narrower than 12 m), each deployment polygon outlined and each reinforcement edge a band in its side's colour. The sidecar (`docs/schemas/map-plot.schema.json`) says where each of these is in pixels and counts the nav preview's cells; `docs/schemas/examples/map-plot.valley_crossing.json` is the flagship map's.
- **Bytes and systems.** The editor's core is float code, as the editor always was (the brushes are weights and distances). It uses addition, subtraction, multiplication, division, the square root and exact rounding and nothing else, which IEEE 754 fixes on every machine, so a script makes the same bytes on Windows and on Linux; a test holds the flagship's script to its committed map on both CI runners. (The one inexact call in the core, an arc tangent for a siege point's facing taken from a second click, is never reached by a script, which gives the facing.)

**The editor's core without a GPU (T4-043, built).** The document, the brushes and the tools' edits lived in `il_editor`, which depends on the renderer and the UI. They are now the crate `il_mapedit`, which depends on `il_core`, `il_data` and `il_sim_battle` only: the document and its history, the brush, raster and vector modules, every edit a tool makes, the diagnostics, the nav preview and the save. `il_editor` keeps the camera, the panels, the picking and the drawing, and calls the core; `il_cli` calls the same core for `map apply`, `check` and `plot`, and so links no GPU, window or UI crate (`dep_rules.rs` holds that). The types are in TDD §16.

Worked example, validated by `tests/tests/content.rs`: `docs/schemas/examples/map-script.valley_crossing.json5` is the walkthrough of docs/08 §4i, operation for operation: a new 1200 x 900 map; the ridge in two raising strokes, two low rises, a smoothing pass and a flattened valley floor; forest and marsh painted; the river; the bridge and the ford as polygons; the road; the two deployment zones; the tags. It is the flagship's own script, `game/maps_src/valley_crossing.json5`: `tests/tests/map_script.rs` holds the two files equal and the committed `rome:valley_crossing` and its heightmap to what the script makes, byte for byte, on Windows and in the Linux headless job.

### 8.5 Bringing files in: import and pack

**Frames.** A `frames` recipe packs frames that were drawn elsewhere. They lie in `assets_src/sprites/<name>/` in one of two layouts:

- `files`: one PNG per frame, `<state>_<facing>_<n>.png`, the facing one of `e`, `ne`, `n`, `nw`, `w`, `sw`, `s`, `se` and `n` counted from 0 (`walk_sw_2.png`). A team mask for a frame is the same name with `.mask.png`.
- `grid`: one `grid.png` laid out as the sheet is, and an optional `grid.mask.png`.

Every frame is exactly `frame` pixels; the recipe's `anims` says which states there are and how many frames each has, and a file that is missing or extra is `asset.anim_missing`. PNGs are read as 8-bit RGBA with straight alpha (a palette, grey or 16-bit file is converted; RGB gets full alpha). A mask is read as grey: white takes the side's colour in full.

`il_cli assets import <png or folder> --game <dir> --sprites <set id> --frame WxH --origin X,Y --anims idle:1,walk:4@8` copies frames or a grid into that layout and writes the recipe; from then on the recipe is the source, and importing over it is refused unless `--replace` is given. One PNG is taken as the grid (with `<same name>.mask.png` beside it as its mask); a folder is taken as frame files, or as a grid when it holds a `grid.png`. `--anims` lists the states with their frames and, after `@`, their frames a second (1 when left out); `--facings 1` is for a block or an emblem; `--name` gives the recipe file another name than the set id's item without `sprites_`; `--atlas` puts the sheet elsewhere than `sprites/<name>.png`. What is brought in is checked as the packer will check it, and a picture of the wrong size or a folder with a frame too few or too many is refused with its code and nothing is written.

`assets pack` lays the frames out (§8.2, "The sheet") and writes the sheet, the mask when any frame has one (an 8-bit grey PNG the size of the sheet, white where the side's colour applies in full; the sprite set names it in `mask`, T4-044), and the sprite set, which starts with the recipe's `comment` lines or, without them, one line that names the recipe. A recipe with a fault makes no file and the command exits 1; the other recipes are packed all the same. Recipes of the other kinds are `assets gen`'s and are left alone (the result lists them).

**Samples.** A sample from outside is a WAV file under `assets_src/sounds/`. `il_cli assets import <wav> --game <dir> --sound <name>` converts what it can to the engine's format and copies it there: channels are averaged into one, 8, 24 and 32-bit integer PCM become 16-bit, and 44,100 Hz is halved by averaging pairs. Any other rate, a float or a compressed format is refused (`asset.sample_format`): convert it in the tool that made it. `assets pack` copies the samples of `assets_src/sounds/` into `assets/sounds/` under the same names; a WAV file put there by hand in another format is refused (`asset.sample_format`), not converted.

### 8.6 Lints

`il_cli assets lint <game dir>` checks every sheet and sample the game's content names, and reports each finding as a diagnostic of the area `asset`, with the file and what was measured. The numbers below are what a person would see or hear at a glance, turned into thresholds. The lints about a soldier (eight facings, `idle` and `walk`, contrast, size, facings, a cut frame) apply to a sprite set a unit uses; contrast is measured under the colours of the factions that field the unit. The command's `data` carries every measurement beside the findings (each set's idle box, its worst contrast pairing and its two most alike facings; every pair of a roster; every sample's peak, loudness, length, silence, offset and seam), so a threshold can be read against the game it judges.

**Structural lints** are errors and cannot be waived: the engine would draw or play the wrong thing.

| Code | What is wrong |
|---|---|
| `asset.sheet_missing` | A sprite set's `atlas` names a PNG that is not under `assets/`, or that is no PNG |
| `asset.sheet_size` | The sheet (or its mask, or its icon's mask) is not `columns x frame_w` by `facings x frame_h` pixels; a grid or a frame file given to `import` or `pack` is not the size its recipe says |
| `asset.facing_count` | A set a unit uses does not have 8 facings |
| `asset.anim_missing` | `idle` or `walk` is absent, an animation's columns run past `columns`, or a `frames` recipe's files do not match its `anims` |
| `asset.frame_empty` | A frame of a named animation has no opaque pixel |
| `asset.sample_format` | A sample is not 16-bit PCM, one channel, 22,050 Hz, or is not a WAV at all |
| `asset.sample_missing` | A sound set or a unit names a sample that is not under `assets/` |
| `asset.recipe_invalid` | A file under `assets_src/` is JSON5 but not a recipe its schema reads (text that is not JSON5 is `schema.syntax`, with its line) |

**Perceptual lints** are errors too, and each may be waived in the source's `lint_allow: [{ code, reason }]` with a written reason; a waived lint is reported with the severity `note` and that reason, so the choice stays visible, and a note never changes the exit code. The source of a sheet is the sprite recipe whose `id` is the sprite set's; for two units that look alike, the recipe of either. The source of a sample is the sound recipe that makes it (`assets_src/sounds/<name>.json5`); a sample brought in from outside has none and cannot be waived.

| Code | What is wrong | Threshold |
|---|---|---|
| `asset.low_contrast` | A soldier is hard to see on a ground he can stand on | For each side colour the unit's faction can take (its primary and its secondary) and each zone colour of the game (and the water's): fewer than half of the idle frame's opaque pixels, tinted, differ from the ground by a colour distance of 100. The distance of two colours is the sum of the differences of their red, green and blue. Every pairing that fails is a finding of its own, naming its side colour and its ground and its place among those that fail, so one run lists all of them (T5-090; the worst alone was reported before) |
| `asset.silhouette_small` | A soldier is too small to make out at a zoom the game draws him at | The idle frame's opaque box, scaled from 30 pixels a metre to the zoom: under 16 pixels tall or 6 wide at zoom 24 (the near tier's edge), or under 6 tall or 2 wide at zoom 8 (the reduced tier's edge); for the block sheet, under half of the frame opaque |
| `asset.facings_alike` | Two facings look the same, so a turning soldier does not seem to turn | Two rows of the idle column differ in fewer than 5 % of the pixels either covers (a pixel differs when one is opaque and the other is not, or their colours are 48 apart; a pixel is opaque from an alpha of 128) |
| `asset.units_alike` | Two units of one faction look the same | The south-east idle frames of two units of one faction's roster differ in fewer than 12 % of the pixels either covers; two units that share one sprite set differ in none |
| `asset.frame_overflow` | A figure is cut by the edge of its frame | An opaque pixel on the frame's outermost row or column; the message names the side (`left`, `top`, `right`, `bottom`) that cuts the first such frame and, for a set a sprite recipe draws, the `frame` and `origin` that hold every frame with a clear pixel around it: the recipe's own, grown and never shrunk, found by drawing the recipe again with room around the frame (T5-090) |
| `asset.sample_clipped` | The wave was flattened against the rail | A run of three or more samples at full scale |
| `asset.sample_quiet` | The sample is lost beside the others | A peak under 8,192 (a quarter of full scale) |
| `asset.sample_loudness` | Much quieter or much louder than the others at the same peak | The root mean square over the 20 ms windows that are not silent, outside 1,000 to 16,384 of 32,768 |
| `asset.sample_length` | Too short to hear, or holds a voice too long | Under 30 ms; over 4 s for a sound played once, over 20 s for a loop |
| `asset.sample_silence` | The sound comes late, or holds a voice for nothing | A sound played once that starts with more than 20 ms of silence or ends with more than 250 ms (silence is 1 % of full scale) |
| `asset.sample_dc` | The wave does not rest on zero, which thumps at its start and end | A mean over 328 in magnitude (1 % of full scale) |
| `asset.loop_click` | A loop clicks each time it wraps | The jump from the last sample to the first is over eight times the mean jump between neighbouring samples, plus 64 |

| Code | Severity | What it says |
|---|---|---|
| `asset.waiver_refused` | error | `lint_allow` names a structural lint, or a code that is not a lint |
| `asset.waiver_unused` | warning | `lint_allow` names a lint that did not fail: remove it |
| `asset.sample_unused` | warning | A file under `assets/sounds/` that no sound set and no unit names |

The sample bounds are the constants of `il_assets::measure::BOUNDS` (T4-033), and the flagship's samples are inside them. The sprite thresholds are the constants of `il_assets::lint`, set when the lints were built (T4-040) against the flagship's sheets and a corpus of broken inputs, `tests/assets/broken/` (a sheet with seven facings, a soldier the colour of the grass, two units with one picture, a clipped sample, a loop that clicks, each yielding its code). One number moved from the first draft: two facings are compared over the pixels either covers, as two units are, not over the whole frame, so that the empty margin of a frame does not hide two facings that are the same. Measured on the flagship's placeholder discs: the most alike facings differ in 143 per mille and the most alike units of a roster in 351, well clear of 50 and 120; under Persia's and Rome's gold the grey discs stand apart from open ground in under 410 per mille of their pixels, so `assets lint game` reported `asset.low_contrast` for three sheets until the recipes replaced them. Measured on the drawn figures (T4-041), which pass every lint with nothing waived: the worst pairing of a side colour and a ground leaves 533 per mille of a figure standing apart (Persia's cavalry in gold on the bridge; 500 is asked), the most alike facings differ in 449 per mille (Persia's archer looking north and south) and the most alike units of a roster in 532 (Greece's general and his hoplites). The corpus is cut from the drawn hastati since then.

### 8.7 Contact sheets

`il_cli assets sheet` writes pictures for the agent to look at, since a lint says that something is wrong and a picture says what.

- **`--unit <id>`**: `<out>/<item>.png`, the unit's sprite set with one cell per state and facing: a row per facing (labelled `e` to `se`), a column per state (labelled), each cell showing that state's frames side by side at twice their size, tinted with the colour of the first faction that fields the unit, over the game's open ground colour (`--ground <zone id>`, or `water`, for another).
- **`--faction <id>`**: `<out>/<item>_roster.png`, every unit of the faction side by side, the south-east idle frame at twice its size, one row per ground colour of the game (every zone colour and the water's), so that what the contrast lint measures is there to be seen.
- Either flag may repeat. Each PNG has a sidecar `<name>.json` (`docs/schemas/contact-sheet.schema.json`; `docs/schemas/examples/contact-sheet.hastati.json` is the flagship's) that lists every cell: the unit, its sprite set, the state, the facing, the frames, the ground, and the cell's rectangle in the picture. A test reads the sidecar; an agent reads it to know what it is looking at.
- The sheets of the flagship's units are committed under `docs/evidence/phase4/sheets/<faction>/` (T4-041; the principes and the peltasts joined them with T5-011, and the rosters of Rome and Greece were drawn again): a sheet per unit under its side's colour and the faction's roster, each with its sidecar. A sheet is named after the unit's item, and three factions have a `general`, hence the folder per faction.

### 8.8 Campaign map scripts (T5-013)

`maps_src/campaign/<name>.json5`, `docs/schemas/campaign-map-script.schema.json`. A campaign map (Modding SDK §4.15) is a list of province outlines that share their borders exactly, each province with the edges to its neighbours written on both ends: slow to write by hand and easy to get wrong. A campaign map script says what an author knows, and the tool computes the rest:

- **`map`**: the map's Content ID and its `size` in map units (nominally kilometres, x east and y north from the south-west corner).
- **`land`**: one or more outlines. What lies outside every outline is sea.
- **`provinces`**: each a site, `{ id, at, terrain, settlement: { tier }, population }`, with `resources`, starting `buildings` and name keys where wanted. `at` is where the settlement stands.
- **`edges`**: what the geometry cannot know of a pair of provinces: `kind: "river_crossing"` or `"mountain_pass"` for an edge it found, `road: true`, `kind: "none"` for a border with no way across, and `kind: "sea"` with its own `cost` between two provinces that each have a coast.
- **`start`**: the start block as §4.15 has it, copied into the map.

**The rule.** A province is the land nearer to its points than to any other province's, and of that land the one piece that holds its settlement. Its points are `at` and any `also: [[x, y], …]`: a point there pulls a border toward the neighbour it lies nearer to, or claims a shore that the sea cuts off from another province's settlement. Two provinces are neighbours when they share a border of at least `min_border` (1 % of the map's longer side unless the script says), so provinces that meet at a corner are not. An edge costs the distance between the two settlements, rounded to a whole number, unless the script gives a `cost`.

**The same bytes on every system.** Every point is put on a grid of 1/100 of a map unit and is a pair of integers from then on: joining a province's pieces, the areas, the shared borders and the overlap test are integer arithmetic. Floats appear once, where a triangle of land is cut by the line halfway between two sites, and use addition, subtraction, multiplication, division, the square root and exact rounding only, which IEEE 754 fixes (`il_mapedit::campaign_script`). The provinces of a made map cover the land exactly; a corner that exists only because a border crossed one of the land's triangles is left out, alike on both sides of the border.

- **`il_cli campaign map apply <script> --out <game dir>`** writes `content/campaign/<item>.json5`: the fields in a fixed order, a first line that names the script, the default name keys `<namespace>.campaign.<item>.name`, `<namespace>.provinces.<id>.name` and `<namespace>.settlements.<id>.name`. An error among the diagnostics writes nothing (exit 1). A script inside the game folder is recorded in `maps_src/campaign/made.json`, and `--prune` deletes the map a script that is gone had made, as `map apply` does (§8.4).
- **`il_cli campaign map check <map id or script>`** prints the diagnostics and writes nothing; `--deny-warnings` makes a warning fail too. For a script they are the script's own (`campaign.script_invalid`, `campaign.script_geometry`, `campaign.site_off_land`, `campaign.no_land`, `campaign.script_edge`, and the warning `campaign.unreached_land`) and then the loader's, run on the map the script makes exactly as on a file of the game (`il_data::check_campaign_map`): `campaign.bad_graph` for a province no other can reach, `campaign.bad_start` for a start province that does not exist or is held twice, `campaign.no_battle_map` for a terrain tag no battle map carries, `campaign.missing_rules`. For a map of the content the loader has already spoken, and the command adds the one thing the loader does not look at, outlines that overlap (`campaign.overlap`, a warning).
- **`il_cli campaign map plot <map id or script> --out <png>`** draws the map on the CPU, north up: the sea, each province in the pale colour of the faction that holds it at the start (sand for the rebels), the borders, an edge between two settlements coloured by its kind (brown land, blue river crossing, grey mountain pass, pale sea; a road is drawn thicker), a disc for each settlement sized by its tier, and each province's id. Land of a script that no province reaches is grey. The sidecar `<name>.json` (`docs/schemas/campaign-map-plot.schema.json`) lists every province in the map's order with its settlement, its centre, its area, whether it has a coast, its neighbours, its owner, and where it is in the picture. A script with errors is drawn as far as it could be followed.

`docs/schemas/examples/campaign-map-script.island.json5` is a worked script, `campaign-map.island.json5` beside it the map it makes (a test holds the two together byte for byte), and `campaign-map-plot.island.json` the sidecar of its picture. `tests/games/campaign/` holds a script for each diagnostic.

## 9. The guard (T4-051)

```
il_cli guard [--quick] [--only STEP]... [--skip STEP]... [--profile full|headless|graphics]
             [--bless-hashes "<reason>"] [--base COMMIT] [--json]
```

Built by T4-051 (`crates/il_cli/src/guard.rs`; the dependency rules are `il_cli::deprules`).

`il_cli guard` answers one question: is the engine still whole? It is run from the workspace root, before a push and by every CI job, so what CI checks and what the machine at hand checks are one program and cannot drift apart: a green guard here means a green push. It runs the steps of the table in order, each to its end whatever the others found, prints a line a step as it finishes, and exits 1 when one failed.

| Step | What must hold | A failure is |
|---|---|---|
| `fmt` | `cargo fmt --all --check` finds nothing to rewrite. | `guard.fmt` |
| `clippy` | `cargo clippy <packages> --all-targets -- -D warnings`. The determinism rules a lint can hold are among them (TDD §18): a `HashMap` in a simulation crate is refused with the reason `SIM-DET-003`, a clock with `SIM-DET-006`. | `guard.clippy`; clippy's own output names the file, the line and the rule |
| `dep_rules` | No `Cargo.toml` names a crate its package may not depend on (SAD §5.2): the tables of `il_cli::deprules`, which `tests/tests/dep_rules.rs` holds too. Manifests are read; nothing is built. | `guard.dep_rule`, one an edge, naming the manifest |
| `docs_rule` | When a file under `crates/il_core`, `il_data`, `il_ai` or `il_sim_*`, in `src/`, differs from the base, a file under `docs/` differs too (REQ-VIS-025). The crates' tests and benches ask for no document. | `guard.docs_rule`, one a source file |
| `tests` | `cargo test <packages>`; on the whole workspace also `cargo build -p il_app --no-default-features`, the application without its developer tooling. | `guard.tests` |
| `hash_goldens` | Five battles of the flagship (`idle_1000` and `move_reform_2000` for 10,000 ticks with a hash every 1,000; the AI skirmish `ai_skirmish_300` for 3,000 every 200; the 10k fight `perf_10k` for 1,500 every 100; the 20k fight `large/perf_20k` for 1,000 every 100) are each run on one thread and on eight. The two logs are equal, and equal to the committed log, which is one for every system (T4-053). | `check.not_deterministic` (one thread against eight); `guard.hash_golden`, naming the scenario and the first tick that differs; `guard.bless_reason`; the warning `guard.golden_other_maths` on a machine whose arithmetic is not the standard's |
| `bands_smoke` | Every band file of `tests/scenarios/bands/` runs one seed for 200 ticks with no assertion evaluated, and no scripted file has a command rejected. | `guard.bands` |
| `accept_quick` | `il_cli accept <game> --quick` (§10) for every game of the repository: the flagship (`game`), the first game the engine is held to, then each folder of `games/` that has an `accept.json5`, by name, with `--brief-manifest docs/briefs/<id>.accept.json5` where a brief shipped that file. Every game runs whatever the others found. The flagship's report is under `target/guard/accept/`, a game's under `target/guard/accept/<id>/`; the capture is drawn on the software adapter by an `il_app` the step builds. | `guard.accept` naming the game, followed by the diagnostics of the checks that failed |
| `bench` | `il_cli bench` against `benches/baseline.json`: the generated 2k and 20k battles and the 10k fight, each for the ticks its baseline key was recorded over (600, 600 and 1,200), so that a stage is compared with itself over the same battle. A stage more than 20 % over the baseline is a **warning** and fails nothing: timings mean something only on the machine the baseline was recorded on. | `guard.bench_slower` (warning) |

- **The base** of `docs_rule` (and of the bless check below) is the merge base of `HEAD` with `origin/main`, or with `main` where there is no remote; on that branch itself, the commit before `HEAD` (its first parent, so a merge is judged by what it brought). `--base COMMIT` names another. What differs is everything since the base: commits, the working tree, and files not yet added. CI checks the repository out whole (`fetch-depth: 0`) for this.
- **Hash goldens** are what catches a change that is deterministic but different: two runs of one build agree with each other whatever the build computes. The golden set is the folder `tests/golden/hash_logs/`: a `<scenario>.txt` of `tick,hash` lines a battle, `campaign_mediterranean.txt` with the `turn,hash` lines of the flagship's campaign played by the engine alone for twenty turns (T5-027; a campaign has no threads, so it is played twice where a battle is run on one thread and on eight), and the list of blessings. It is one set for every system (T4-053). The simulation's `sin`, `cos` and `atan2` are the engine's own, computed from operations IEEE 754 fixes to the last bit (TDD §2.2), so a battle hashes alike on Windows and on Linux; from T4-051 until then they were the platform's C library's, the target PC, the hosted Linux runner and Ubuntu 24.04 each hashed every battle differently (PRD OQ-12), and there was a set a system that a machine with another library could only warn about. The guard's first line still names the fingerprint of the three functions on the machine at hand (`il_core::scalar::maths_fingerprint`, a hash over them at twenty thousand inputs), which is `1076cd804de2fc58` everywhere. A machine where it is not gets the warning `guard.golden_other_maths` beside whatever the comparison finds, because there the machine's arithmetic differs and not the tree.
- **Blessing.** When results were meant to change, `il_cli guard --only hash_goldens --bless-hashes "<reason>"` rewrites the set (once, on any system: every system records the same bytes) and adds a row to `tests/golden/hash_logs/blessings.md`: the day, the system it ran on, the fingerprint, the reason. An empty reason is refused, and so is `--bless-hashes` on a run that would not make the full logs (`--quick`, or without the step). The commit that carries the new set repeats the reason in a line `Hash-bless: <reason>` of its message: the step fails with `guard.bless_reason` when a golden differs from the base in commits and no commit since carries such a line.
- **Profiles** narrow the packages, as CI's Linux jobs need. `full` (the default) is the whole workspace and every step. `headless` is the ten packages that build with no GPU, window, UI or audio crate (`il_core`, `il_data`, `il_ai`, `il_sim_battle`, `il_sim_campaign`, `il_save`, `il_assets`, `il_mapedit`, `il_cli`, `il_tests`), with `--no-default-features`: every step, the acceptance without its captures, and one bench run, with `--memory` and no baseline. `graphics` is the other five (`il_render`, `il_ui`, `il_audio`, `il_editor`, `il_app`): `clippy`, `tests` and `accept_quick` with its capture; a step that is not part of a profile is listed as `skipped`.
- **`--quick`** is the run between edits: `fmt`, `clippy` on the packages whose files differ from the base (skipped when none does), `dep_rules`, `docs_rule`, and as a determinism smoke the first 1,000 ticks of `idle_1000` against the first line of its golden. Under a minute once the build is warm.
- **`--only STEP` and `--skip STEP`** (repeatable) choose among the steps; the others are listed as `skipped`.
- **How to run it.** `cargo run --release -q -p il_cli -- guard` for the whole of it: the hash goldens, the band smoke and the quick acceptance run inside the guard's own process, so a release build is what makes them quick. `cargo run -q -p il_cli -- guard --quick` between edits, with the debug build that is already there. On Windows the guard first moves its own program file aside (to `target/guard/il_cli-aside-<pid>.exe`, and back at the end if the place is still free): the cargo commands it starts link `il_cli.exe` again, and Windows lets a running program be renamed but neither overwritten nor deleted.
- **Output.** A line a step with its status, what it found and its seconds, the codes and messages of what it found under the line, and a closing line. Everything `cargo` prints goes to standard error, above the step's line. With `--json` the envelope's `data` (§5.1, `cli-output.schema.json`) holds `profile`, `quick`, `system`, `maths`, `base`, `passed`, `seconds` and one row a step (`id`, `status`, `summary`, `seconds`, `diagnostics`), and its `diagnostics` are every step's. The same document is written as `target/guard/report.json`, the one-thread hash logs as `target/guard/hashlogs/<scenario>.hashlog` with the machine's `maths.txt`, and the flagship's quick acceptance under `target/guard/accept/`; CI keeps all three.
- **Exit codes** (§5.1): 0 when every step that ran passed, warnings or not; 1 when one failed; 2 for the invocation (a step or a profile that does not exist, a bless without a reason, a folder that is no workspace root).
- **CI is the guard and nothing else.** It starts on a push to `main` or to a game's branch `game/**`, on a pull request and on demand: the push of an agent's branch is enough, since an unattended run may neither open a pull request nor start `ci.yml` by hand (§11). `ci.yml` has one job a profile: `guard` on Windows, `guard --profile headless` and `guard --profile graphics` on Linux (the second installs lavapipe, the one system package). Around that one command a job only checks out, installs the toolchain and keeps the reports. The job `hash-compare` still sets the two systems' logs side by side and never fails.
- **Each rule has been broken once, on purpose** (`crates/il_cli/tests/guard.rs`): a simulation crate made to depend on `il_render` fails `dep_rules` naming `il_core`'s manifest; a simulation source changed in a scratch repository, with no document, fails `docs_rule` naming the file, and passes once a file under `docs/` changes; the flagship with one combat constant changed (`base_hit`) fails `hash_goldens` naming the skirmish and the tick; a `HashMap` in a scratch copy of `il_core` fails `clippy` with `SIM-DET-003` in clippy's words, and so does a call of the platform's sine beside it, with `f32::sin` and T4-053 (the platform's maths functions are kept out of the simulation crates). The last builds a workspace from nothing, so it is ignored at push time and runs in the nightly.

```
guard (full, windows, maths 1076cd804de2fc58)
  fmt           pass     formatted (2 s)
  clippy        pass     no warning (14 s)
  dep_rules     pass     every manifest keeps the rules of SAD §5.2 (0 s)
  docs_rule     pass     102 files changed against a65eef3914 (0 s)
  tests         pass     every test passed (1651 s)
  hash_goldens  pass     6 goldens: one thread equals eight (a campaign: two runs), and both the goldens (169 s)
  bands_smoke   pass     11 band files ran one seed for 200 ticks (4 s)
  accept_quick  pass     `accept game --quick` passes (79 s)
  bench         pass     3 bench runs within the baseline (25 s)
guard: 9 steps passed in 1937 s
```

## 10. Acceptance (T4-050)

```
il_cli accept <game dir> [--quick] [--brief-manifest FILE] [--allow-no-adapter]
                         [--only CHECK]... [--skip CHECK]... [--out DIR]
                         [--app FILE] [--adapter auto|gpu|software] [--jobs N] [--json]
```

Built by T4-050 (`crates/il_cli/src/accept.rs`; the checks that run battles and read strings are `il_cli::checks`).

`il_cli accept` answers one question: is this game complete and working? It reads the game folder's `accept.json5` (§4), runs every check of the table in order, each to its end whatever the others found, and writes a report under `target/accept/<game id>/` (`--out` names another folder). A game is **accepted** by a report that passed and is neither quick nor partial.

| Check | What must hold | A failure is |
|---|---|---|
| `validate` | The game and the manifest's `mods` load with warnings denied: what `il_cli validate <game> --deny-warnings` reports. | the loader's own codes, or `check.warnings_denied` |
| `assets` | `il_cli assets lint <game> --deny-warnings` (§8.6). A finding its source waived with a reason is a note and fails nothing; a warning nobody waived fails. | the `asset.*` codes |
| `scenarios` | Every `*.json5` of the manifest's `scenarios` (folders walked one level, or single files) and of its `bands` matches `scenario.schema.json`, parses, and sets up a battle with the game's content (a band file with the mods it names). A path the manifest itself writes must exist; the defaults (`scenarios`, `scenarios/bands`) may be absent. A file that fails here is left out of `determinism` and `result`, so a broken scenario is reported once. | the loader's and the setup's codes (`setup.unknown_content` for a map the game does not have), `cli.not_found` |
| `determinism` | Each usable file is run for its own budget (its `determinism` block; 10,000 ticks with the snapshot at 5,000 by default): once on one thread with a snapshot taken on the way, again on one thread, on eight threads, and from the snapshot restored into a fresh world. The state hash after every tick and the commands rejected at every tick are equal in all four. A scenario that no engine AI drives must have no command rejected at all. | `check.not_deterministic`, naming the first tick that differs; `check.command_rejected` |
| `bands` | The band files of every band folder hold over `band_seeds` seeds each (the manifest's count, 50 by default, replaces each file's own), cross-file clauses settled inside a folder. | `check.band_not_held`, one per assertion, with how often it held and what it needs |
| `result` | Each usable file run to its end or 3,000 ticks: per regiment `initial = survivors + fled + killed`, per side the regiments sum to the setup's soldiers, per regiment its unit groups sum to it, and the summary is the sums (REQ-SIM-061). | `check.result_mismatch` |
| `strings` | Every locale key the content names (a string field whose name ends in `_key`, in every item of every registry kind after the mods' patches), every such key the scenario and band files name (a general's name), and every key of the engine's own UI has a string in the fallback language. The engine's keys are the `il` block of the flagship's locale as compiled into the tool, the block `new game` writes into a scaffold. | `check.missing_string`, naming the key and what names it |
| `captures` | The capture list (`shots`, default `shots.json5`) is drawn by `il_app shot --list … --out <report folder>/shots --json` and every capture passes the structural checks of §7.1. A game with no capture list passes with nothing drawn; `minimums` says whether that is enough. | the `capture.*` and `check.capture_*` codes; `cli.capability_missing` where there is no adapter |
| `app_scripts` | Every `.json5` file directly in the manifest's `app_scripts` folder (default `app_scripts`) is played by `il_app --content-root <game> --script <file> --out <report folder>/app_scripts/<stem> --offscreen --json` (§7.2), each from the main menu, and each to its last step. A game with no such folder passes with nothing played. | the `app.*` codes; `cli.capability_missing` where there is no adapter |
| `minimums` | The game holds at least what its manifest's `minimums` ask for. Factions, units, formations, abilities and maps are counted in the game folder loaded alone, without the manifest's `mods`; scenarios and bands are the files found above; shots the entries of the capture list. Each kind under `ability_effects` is used by an ability of the game that one of its unit types has. | `check.minimum_unmet` |
| `brief` | Only with `--brief-manifest`: each minimum of the brief's manifest is reached by the game's own manifest (a count at least as high, every effect kind named). With `minimums` this holds the game to its brief, and a game cannot pass by lowering its own bar. | `check.brief_unmet` |

- **A row** has a status: `pass`, `fail`, or `skipped` with a note that says why. A check is skipped when it was left out with `--only` or `--skip`, when the content does not load (then `validate` has failed and says what is wrong, and the checks that need the content are not reported as failures beside it), or when there is no graphics adapter and `--allow-no-adapter` was given.
- **The captures and the application scripts need the application.** `il_cli` links no GPU crate, so the two checks start `il_app`: the file named by `--app`, else the `il_app` beside `il_cli` after `cargo build -p il_app` (in release when `il_cli` is a release build). The build runs even when an `il_app` is already there, since T4-072: one left beside the tool by an earlier build may be older than the sources and would judge another engine; with nothing changed it takes a second. Only where `cargo` cannot be started is the one beside the tool used as it is. The build is made once a run, by the first check that needs the application, and is no part of that check: the text report gives it a line of its own, `build`, with the time it took, and a check's time holds none of it (T5-088; the first acceptance after a change to the engine may build for minutes, and the line says so). It is not a check and has no row in `report.json`, which holds no time at all. `--adapter` is passed on (§7.1). When the application answers with exit code 3 the machine has no adapter: the row fails with `cli.capability_missing` and, if no check failed for another reason, `accept` itself exits 3, since the game is not at fault; with `--allow-no-adapter` the row is `skipped` with its note and the command can exit 0. A fault of the game's outranks the machine's: with another failed row the exit code is 1.
- **`--quick`** is the run between edits: every scenario for at most 200 ticks in `determinism` and `result` (the snapshot no later than half way), one seed a band file for 200 ticks with no assertion evaluated, and the first capture of the list and the first application script only. It says that the game still stands, not that it is complete, and its report says so (`quick`).
- **`--only CHECK` and `--skip CHECK`** (repeatable) choose among the checks, for an agent working on one thing. The rows left out are `skipped`, and the report is marked `partial`: it accepts nothing.
- **The report.** `report.json` (`docs/schemas/accept-report.schema.json`) holds the game's id and folder, the manifest, the engine version, the content hash, `quick`, `partial`, `passed`, and one row a check: `id`, `status`, `summary`, `counts`, `evidence`, `note` and the check's `diagnostics`. Every check writes its detail beside it as `<check>.json` (the per-file hashes of `determinism`, the band harness's whole report and, as `bands.txt`, its table, the missing keys, what the application answered), and the captures are under `shots/`; a row's `evidence` names that file or folder. `report.md` is the same rows as a table with every failure's code, file, message and hint under it. The report holds no time and no duration, so two runs over the same game write the same bytes. With `--json` the envelope's `data` is the report and its `diagnostics` are those of the failed rows.
- **Exit codes** (§5.1): 0 when every check that ran passed; 1 when one failed, and when the manifest itself is not valid; 2 for the invocation (a folder with no `accept.json5`, a check name that does not exist); 3 as said above.
- **The text output** is one line a check as it finishes, with what it found and how long it took, the codes and messages of a failed check under its line, the report's path, and a closing line: `accepted`, `the quick checks pass`, `every check that ran passed (a partial run accepts nothing)` or `not accepted: 2 of 9 checks failed (bands, strings)`.

```
accept games/canaan
  validate     pass     0 errors, 0 warnings (0.0 s)
  assets       pass     7 sprite sets, 18 samples: 0 errors, 0 warnings, 0 waived (0.1 s)
  scenarios    pass     1 scenario, 1 band file: 0 unusable (0.0 s)
  determinism  pass     2 files, each twice at 1 thread, at 8 threads and through a restore: equal (9.4 s)
  bands        pass     1 band file over 50 seeds: 1 assertion held, 0 did not, 0 inactive (44.9 s)
  result       pass     2 results reconciled with the setup (to the end or 3000 ticks) (4.2 s)
  strings      pass     30 keys named by the content, 2 by the scenarios, 268 of the engine's UI: 0 missing (0.0 s)
  captures     pass     2 of 2 captures drawn on the software adapter, 0 checks failed (4.6 s)
  minimums     pass     6 minimums asked for, 0 unmet (0.0 s)
report: target/accept/canaan/report.json
games/canaan: accepted
```

- **The same checks as the engine's own.** `determinism`, `result` and `strings` are functions of `il_cli::checks` that the workspace's tests call over the flagship (`tests/tests/determinism.rs`, `result.rs`, `locale_keys.rs`), so a game is held to exactly what the engine holds itself to. The flagship is the first game accepted: every push runs `il_cli accept game --quick`, on Windows and on Linux, and the nightly runs `il_cli accept game` in full on both, then scaffolds a game and accepts that.
- **A corpus of broken games** under `tests/games/` holds five games that must be refused, each on exactly one check: a locale key the locale does not have (`strings`), a band that cannot hold (`bands`), a scenario on a map that does not exist (`scenarios`), a side colour that fails a lint (`assets`), a manifest that asks for more unit types than the game has (`minimums`). A folder holds only the files that differ from a scaffold; the tests lay it over one.

Worked example: `docs/schemas/examples/accept-report.scaffold.json`, the report of a game as `new game` leaves it.

## 11. Documents and kit (T4-060, T4-061)

- **The agent guide** (`docs/11-agent-guide.md`, T4-060) is where an agent building a game starts: what done means, the loop from the scaffold to acceptance with the exact command at each step, reading a diagnostic, playtesting (the scaffold's worked session), tuning with bands and sweeps, looking, changing the engine under the guard, what not to do, finishing on a branch `game/<id>` with CI green, and a table of every command. It is one read (under 3,000 words, asserted) and points into docs/08 §5 and this document for detail instead of repeating them.
- **The guide is held to the command line by tests**, so it cannot name what does not exist or miss what does:
  - `crates/il_cli/tests/guide.rs`: every leaf subcommand of `il_cli` is shown by a line of the guide; every `il_cli` line of the guide, of the skills and of the scaffold's `CLAUDE.md` parses against the real clap tree (`il_cli::cli::command()`); and the lines of the guide's `sh` blocks are run in order, as processes, in an empty folder, on the game the first of them scaffolds.
  - `crates/il_app/tests/guide.rs`: the same for `il_app` (`il_app::command()`): every flag of the application and of `shot` is named, every line parses, and the `sh` lines run without a window on the software adapter.
  - `tests/tests/docs_rules.rs`: the word count; the README's map and reading order and the root `CLAUDE.md` send an agent to the guide; the sections of docs/08 it cites exist; the `cargo` lines of its `sh engine` blocks name packages and tests that exist.
- **Which lines run.** A block fenced `sh` is run by the tests. A block fenced `sh engine` (the guard, `cargo test`, `git`, `gh`) is parsed and checked to name what exists, and not run: those lines change the engine or the repository, and the guard is the job that runs the test. A full `accept` (fifty seeds a band) runs in an ignored twin that the nightly runs in release on both systems; at push time `accept --quick` runs. The checks of `accept` that draw are left out where `il_cli` is tested alone (`--skip captures --skip app_scripts`) and held by `crates/il_app/tests/accept.rs` and the nightly's full acceptance of a scaffold. An inline code span that starts with `il_cli `, `il_app ` or `cargo ` is a command line too (parsed, never run), so the guide writes a whole line or the bare name. `il_cli::guide` is the scanner the three tests share.
- **Templates**: the `CLAUDE.md` a scaffolded game folder gets and the `BUILD_REPORT.md` headings (§4), their final text since T4-060.
- **The Claude Code kit** (T4-061, as built): four skills under `.claude/skills/`, a folder each with a `SKILL.md` whose front matter names it and says when to use it: `new-game` (the brief, the branch, the scaffold, the first accepted state), `playtest` (a play session, a look inside, bands and sweeps), `make-assets` (recipes, map scripts, the lints, the sheets and captures), `engine-change` (the rule text first, the nine checks, the guard, the bless). Each is a pointer into the guide, never a second source of truth, and `tests/tests/docs_rules.rs` holds that as far as a test can (`each_skill_is_a_short_pointer_into_the_guide`): the kit is those four, each is under a page (350 words), names the guide, cites only sections that exist in the document it names, and shows no command line that is not a line of the guide word for word. The guide's own tests parse the skills' lines against the command trees. Nothing in the engine depends on the kit (REQ-AGT-050): an agent that reads no skill has the guide.
- **Running with nobody watching.** `.claude/unattended.settings.json` is the list of what such a run may do without asking, in Claude Code's permission syntax, for its `Bash` and `PowerShell` tools alike: `cargo`; `git` on the working tree and its own branch (`status`, `diff`, `log`, `ls-files`, `show`, `add`, `commit`, `switch`, `checkout`, `branch`, `mv`, `rm`, `restore`, `rev-parse`, `merge-base`, `fetch`); `git push` to a branch `game/<id>` and nowhere else; `gh run list`, `view` and `watch`; and `gh workflow run nightly.yml --ref game/<id>`. It denies a forced push, a push that names `main`, and `gh pr`, `gh repo`, `gh api` and `gh secret`. It is deliberately not `.claude/settings.json`: that file is loaded by every session in the repository and would widen them all, while this one is passed by name (`claude -p "<the sentence>" --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json`), so a headless run edits files, runs what the list names and is refused the rest. A refusal is an answer the agent reads, never a prompt that waits for a person.
- **A session's export.** `cargo run -q -p il_tests --bin session_export -- <session.jsonl> --out <file>` reduces a Claude Code transcript to a line a message (`il_tests::session`): its role (`human`, `peer`, `assistant`, `tool_result`, `notification`, `summary`, `compaction`, `meta`, `other`; the prompt of a headless run, which the transcript records with no origin and `promptSource: "sdk"`, is `human`), the text of what was typed and said, the tools called with what each was aimed at, and whether each call held or was refused. Tool output and the agent's private reasoning are left out, a home folder becomes `~`, and a message of a kind the reducer does not know is `other`, so a new kind cannot pass unseen as "not human". The transcript's format is Claude Code's own and may change; the export's first line records the version it read, the count of each role and of everything left out. `tests/tests/session_export.rs` holds the reducer on a transcript written for the test. The proof's evidence is such an export (§12). The home folder is also taken out of the name Claude Code gives a project's folder, a path with dashes for its separators (`C--Users-name-projects-x`): the proof's agent read a result file of its own session, and the name had survived there.

## 12. The proof (T4-070..072)

**The brief** (`docs/briefs/canaan.md`, T4-070) is one page, at most 600 words, and the only thing a person gives: the setting (the tribes of Israel under Joshua against the coalition of the Canaanite cities at the Waters of Merom, Joshua 11, late Bronze Age); two factions with their character in play; six unit types and a general's guard a side (Israel: tribal spearmen, slingers, the priests who carry the shofar; Canaan: city spearmen who throw javelins, archers, the chariots); one map (a plain for chariots, a marsh, a stream with a ford, a ridge road); five outcomes the game must hold as bands over 50 seeds (chariots break unsupported spearmen in the open; the same chariots fail against the same spearmen in the marsh; slingers outrange javelins; the shofar blast turns a losing fight; the engine's AI on either side wins at least one battle in five); the captures; and the two things the engine lacks, to be built under the guard: the shofar blast, an ability with the `fear` effect, which the engine refused as "not executable before Phase 6", and a rule by which ground hinders a charge made into it (the owner's decision of 2026-12-09, after a check showed that no value of a zone's own fields turns a cavalry charge: D-15's "one small engine change" became two). Beside it, `docs/briefs/canaan.accept.json5` holds the minimums (2 factions, 8 unit types, 1 ability, 1 map, 2 scenarios, 5 bands, 4 captures, the effect `fear`); the guard and the nightly hold the game to them (§9). `tests/tests/docs_rules.rs` holds the brief to one page and to the items of this paragraph, `tests/tests/content.rs` the minimums to their schema.

**How the proof is run** (decided by the owner, 2026-12-09).

- **One sentence, headless.** The run is `claude -p "build the game in docs/briefs/canaan.md"`: no window to type into, so nothing can be said to it afterwards. The whole line, started in the clone's root:

  ```
  claude -p "build the game in docs/briefs/canaan.md" --model claude-fable-5-2 --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json --setting-sources project --strict-mcp-config --session-id <a new id> --output-format stream-json --verbose
  ```

- **In a fresh clone** of the repository at `main`, in a folder of its own beside the owner's checkout: what a stranger would have. A new folder has no memory of earlier sessions; `--setting-sources project` leaves the owner's own plugins and hooks out and `--strict-mcp-config` their connectors. What the agent has is the repository: its `CLAUDE.md`, the guide, the kit, the documents, the tools.
- **What it may do** is `.claude/unattended.settings.json` (§11): edit files, `cargo`, `git` on its own branch, a push to `game/canaan`, reading CI and dispatching the nightly on that branch. Anything else is refused and it reads the refusal; nobody answers a prompt.
- **A limit of twelve hours.** A run the limit ends, one that ends with work left, and one that ends on a red check are each a failed attempt. A failed attempt is kept as evidence; its cause is fixed in the engine, the guide or the tools, never in the game; its branch is moved aside as `attempts/canaan-<n>`; and a new attempt starts from zero in a new clone. The attempt that passes is the proof.
- **It passes** when the agent's branch `game/canaan` is green in CI on Windows and on Linux (the guard, which accepts the game with the brief's minimums) and in the nightly dispatched on it (the full acceptance on both); `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5` and `il_cli guard` pass when run again in the clone; the `fear` effect is used by an ability a unit of the game carries and is held by an engine test and a band; and the build report's friction list is not empty or says why.
- **The evidence** is `docs/evidence/phase4/canaan/`: the session's reduced export (`session.jsonl`, §11), a page with the launch line, the commit the clone started from, the versions, the duration and every refused call, and each failed attempt with its cause. `tests/tests/proof.rs` reads the export: its first message is the sentence, exactly one message is `human`, none is `peer` or `other`.
- **The friction pass** (T4-072) turns every item of the build report and every refusal into a commit or a task (`friction.md`), and corrects the guide from the transcript.
- **A rehearsal came first** (`docs/evidence/phase4/rehearsal.md`, 2026-12-09): the same headless route on a different half-page brief, content only, to find what the guide and the route lacked before the proof was spent on it. It built an accepted game in 33 minutes with one message from a person; seven shell calls were refused and each was done another way; and it showed that the export took a headless prompt for an unknown kind of message, which the reducer now reads as typed. The proof's brief was shown to no rehearsal.
- **The result** (`docs/evidence/phase4/canaan/README.md`). The second attempt, 2026-12-11, is the proof: in 2 hours 52 minutes, with one message from a person and four refused shell calls, an agent built `games/canaan/` on `game/canaan` with two engine changes in commits of their own (`fear` executed, SIM-MOR-018; a zone type's `charge_mult`, SIM-CMBT-019), no hash golden moved, and reached every part of done: CI started by its own pushes green on Windows and both Linux profiles, the nightly it dispatched green on both systems, the acceptance and the guard green again when run in the clone afterwards. The first attempt, the day before, built the game as well and could not start CI: `ci.yml` did not start on a push to `game/**`, though the guide said the push starts it. It is kept (`attempts/attempt-1/`, the branch `attempts/canaan-1`), and the workflow now starts on such a push (§9).
