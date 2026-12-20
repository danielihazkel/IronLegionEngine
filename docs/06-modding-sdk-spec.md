# Iron Legion Engine — Modding SDK Specification

| | |
|---|---|
| **Version** | 0.1 |
| **Status** | Draft for review |
| **Upstream** | [PRD v0.3](01-prd.md) · [SAD](02-sad.md) · [Glossary](00-glossary.md) |
| **Siblings** | [Simulation Spec](03-simulation-spec.md) · [TDD](04-tdd.md) · [Networking Spec](05-networking-spec.md) |
| **Schemas** | [schemas/](schemas/) |

This document is the contract between the engine and anyone, agent or person, who creates Content for it, including the flagship game itself. Terms in **bold** on first use are defined in the [Glossary](00-glossary.md) and are not redefined here.

---

> **Agent-first revision (2026-12-07, PRD v0.3).** The first reader of this document is an AI agent building a game ([Agent Interface Spec](10-agent-interface-spec.md)). Tier 2 as Lua is retired: events and missions are game Rust (REQ-MOD-012), and since T4-005 §5 says so in place of the scripting API, with §2, §9, §10 and §11 following. GUI editors other than the built map editor are Could, and every editing capability is a headless command or script first (REQ-AGT-032, §6). T4-004 adds §4.17 (asset sources and recipes) and §6.3 (map scripts).

## 1. Goals, tiers, personas

### 1.1 Goals

| Goal | Requirement |
|---|---|
| Everything in **Content** is definable and overridable in JSON5 without code. | REQ-MOD-001 |
| Campaign events, missions, quests, triggers, and scenario logic are game Rust in the game's rules crate behind engine traits. (Lua, REQ-MOD-002, is retired.) | REQ-MOD-012 |
| Battle behaviour is data plus Rust. | REQ-VIS-022, REQ-VIS-025 |
| Every **Mod** has a **Manifest**; **Load order** is resolved from dependencies; later mods override earlier ones by **Content ID** with explicit semantics. | REQ-MOD-004, REQ-MOD-005, REQ-MOD-006 |
| Content is validated against schemas with actionable diagnostics. | REQ-MOD-007 |
| Dev builds **Hot reload** JSON5. | REQ-MOD-008 |
| Every editing capability is a headless command or script first; the GUI map editor writes the same mod files. | REQ-AGT-032, REQ-MOD-009, REQ-TOOL-004 |
| Mods distribute as folder or zip. Workshop and mod.io are out of scope. | REQ-MOD-010 |
| A content mod, or a whole game, can be produced by an AI agent from a written brief with the documents and the tools alone. The flagship **Game** and the proof game are the reference examples. | REQ-MOD-011, REQ-AGT-051 |
| The flagship Game is itself a Mod loaded through this same path. | REQ-VIS-021 |

### 1.2 Tiers

| Tier | What it can change | Tooling | Phase |
|---|---|---|---|
| **Tier 1** | Units, factions, formations, abilities, technologies, buildings, maps, AI weights (REQ-AI-007), audio references (REQ-AUD-005), UI layout data (REQ-UI-005), strings (REQ-LOC-002), engine rule tunables | Text files; `il_cli` (validate, describe, assets, map scripts); the map editor | 1 (data), 3 (map editor), 4 (the headless tools, recipes, map scripts), 7 (GUI unit and formation editors, Could) |
| **Tier 2** | Campaign events, missions, quests, triggers, scenario logic | Game Rust in the game's rules crate behind engine traits (REQ-MOD-012) | 7 |

There is no Tier 3. Battle behaviour is data plus engine Rust; a mod that needs new battle mechanics needs an engine change. Since PRD v0.3 a game-making agent may make that change itself, under the guard (REQ-VIS-025, Agent Interface Spec §4 and §9).

### 1.3 Personas

| Persona | Wants to | Needs from the SDK |
|---|---|---|
| **Game-making agent** | Build a whole game from a brief: content, assets, maps, tests, balance | `il_cli describe` and `explain`, schemas with a description per field, the asset pipeline and map scripts, the play protocol, acceptance, the agent guide (Agent Interface Spec) |
| **Tweaker** (no code) | Rebalance a unit, recolour a faction, translate strings | A folder, a manifest, one JSON5 file per change, clear error messages |
| **Content author** (no code) | Add factions, units, formations, maps | Full Tier 1 reference (§4), editors (§6), a worked example to copy |
| **Rules author** | Give a game campaign events and missions | §5; the traits of TDD §13 (Phase 7) and a rules crate in the game folder |
| **Flagship developer** | Ship the antiquity game as a mod | Everything above plus schema versioning and migration policy (§11) |

---

## 2. Mod package layout and manifest

### 2.1 Folder layout

A Mod is a folder (or a zip containing exactly one top-level folder, §10) with a `mod.json5` at its root.

```
mymod/
  mod.json5                     manifest (required)
  content/                      content_root (default)
    units/*.json5
    factions/*.json5
    formations/*.json5
    group_formations/*.json5    multi-regiment arrangements (GroupFormationTemplate)
    zones/*.json5               terrain zone types (ZoneType)
    maps/*.json5                map definitions (MapDef); the heightmap sidecar lives under assets/maps/
    sprites/*.json5             sprite sheet frame tables (SpriteSet)
    sounds/*.json5              battle sound sets (SoundSet, Phase 2)
    input/bindings.json5        key bindings a game changes (optional; the engine's defaults are inherited)
    rules/                      engine tunables, one merged object per file
      movement.json5
      formation.json5
      combat.json5
      morale.json5
      fatigue.json5
      general.json5
      visibility.json5
      battle_flow.json5
      campaign.json5            required only of a game with a campaign map (§4.9; Phase 5, T5-010)
      diplomacy.json5           likewise
      weather.json5             required of a game with a campaign map, or whose battles name rain or fog
    abilities/*.json5           (T2-050)
    ai/actions/*.json5          AI action sets (AiActionSet, T2-080)
    ai/profiles/*.json5         AI profiles (AiProfile, T2-080)
    technologies/*.json5        technologies (Technology, §4.5; Phase 5, T5-010)
    buildings/*.json5           buildings (Building, §4.6; Phase 5, T5-010)
    music/*.json5               music sets (MusicSet, §4.16; Phase 5, T5-010)
    campaign/*.json5            campaign maps (CampaignMap, §4.15; Phase 5, T5-010)
  locale/
    en.json5
    de.json5
  assets/                       assets_root (default)
    sprites/                    PNG sheets referenced by content/sprites/*.json5
    maps/*.hgt                  16-bit heightmaps referenced by content/maps/*.json5
    sounds/                     WAV samples referenced by content/sounds/*.json5 and unit `sounds` (Phase 2)
    music/                      WAV tracks referenced by content/music/*.json5 (Phase 5, T5-060)
```

Folders marked with a phase are reserved for that phase; since T2-010 the loader reads `units`, `factions`, `formations`, `group_formations`, `zones`, `maps`, `sprites`, `sounds` (T2-100), `abilities` (T2-050), `ai/actions` and `ai/profiles` (T2-080), `input`, the eight `rules/*.json5` files every game has (`movement`, `formation`, `combat`, `morale`, `fatigue`, `general`, `visibility`, `battle_flow`), the three a game needs only when it uses them (`campaign`, `diplomacy`, `weather`; §4.9, T5-010), `technologies`, `buildings`, `campaign` and `music` (T5-010) and `locale/`, and the flagship game at `game/` ships exactly those (with `assets/sprites/*.png`, `assets/sounds/*.wav` and `assets/maps/test_field.hgt`). Schemas for every folder read are in `docs/schemas/` (`unit-type`, `faction`, `formation-template`, `group-formation`, `zone-type`, `map-def`, `sprite-set`, `sound-set`, `ability`, `ai-action-set`, `ai-profile`, `input-bindings`, `rules-movement`, `rules-formation`, `rules-combat`, `rules-morale`, `rules-fatigue`, `rules-general`, `rules-visibility`, `rules-battle_flow`, `mod-manifest`).

Rules:

- File names inside `content/<kind>/` are free. The engine reads every `*.json5` under each kind folder recursively. A file contains either one content object or a JSON5 array of content objects of that kind.
- The kind of an object is determined by the folder it sits in, never by a field. A unit placed under `formations/` is a validation error.
- `content/rules/` files are objects keyed by tunable name, not arrays. The exact keys per file are owned by the Simulation Spec; the schemas under `schemas/` mirror them.
- Every path in the manifest is relative to the mod root and uses forward slashes.

### 2.2 Manifest fields

| Field | Type | Required | Default | Meaning |
|---|---|---|---|---|
| `id` | string, `^[a-z0-9_]+$` | yes | — | The mod's namespace. Every Content ID this mod defines is `<id>:<item_id>`. Never changes across versions. |
| `name_key` | string | yes | — | Localisation key of the display name, resolved through this mod's own `locale/`. |
| `version` | semver string | yes | — | `MAJOR.MINOR.PATCH`. Recorded in saves (§8). |
| `engine_version` | semver range | yes | — | Engine versions this mod is written for, e.g. `">=0.4.0 <0.6.0"`. Loading outside the range warns; a range the engine cannot parse refuses. Range grammar (also for `dependencies[].version`): comparators separated by spaces, `*`, or one comparator; no space between an operator and its version (`>= 1.0.0` is an error). |
| `dependencies` | `[{id, version}]` | no | `[]` | Mods that must be present and loaded before this one. `version` is a semver range. |
| `load_after` | `[id]` | no | `[]` | Soft ordering: if these mods are present, load after them. Missing entries are ignored. |
| `load_before` | `[id]` | no | `[]` | Soft ordering: if these mods are present, load before them. |
| `content_root` | string | no | `"content"` | Folder holding the kind folders. |
| `assets_root` | string | no | `"assets"` | Folder that asset references resolve against. |
| `locales` | `[string]` | no | `[]` | Language codes this mod provides files for under `locale/`. Informational; the loader also scans the folder. |
| `namespaces` | `[string]` | no | `[]` | Extra Content ID namespaces. Honoured only for the game, the content root that loads first: the flagship at `game/`, or a game under `games/<id>/` (§3.5; T4-012); on any other mod the field is ignored (`mod.namespaces_ignored`). |

No other field is accepted: the manifest schema is closed, so a misspelt or outdated field is the error `schema.unknown_field` with the nearest known name as its hint. `scripts_root`, the folder of the retired Lua scripts, was removed in T4-005 and is refused the same way.

The flagship game's manifest at `game/mod.json5` has `id: "rome"` (the culture namespaces `rome`, `greece`, `persia` are item id prefixes inside it, not separate mods; see §3.5). Its `engine_version` is always the exact engine version in the workspace.

### 2.3 Worked manifest

```json5
// mymod/mod.json5
{
  id: "mymod",
  name_key: "mymod.mod.name",
  version: "1.2.0",
  engine_version: ">=0.4.0 <0.6.0",

  // Hard requirement: we derive units from the flagship game's content.
  dependencies: [
    { id: "rome", version: ">=1.0.0" },
  ],

  // If "better_ai" is installed, our AI weights should win over theirs.
  load_after: ["better_ai"],

  // Defaults shown explicitly for clarity; these lines may be omitted.
  content_root: "content",
  assets_root: "assets",
  locales: ["en", "de"],
}
```

---

## 3. Load order and override semantics

### 3.1 Discovery

The engine scans the mod directories in this order and collects every folder or zip containing `mod.json5`:

1. `game/` (the flagship game, always present, always enabled).
2. `<install>/mods/` (bundled extras).
3. `<user data>/IronLegion/mods/` (user mods).

The user enables and disables mods in the launcher UI. Enabled state and the resolved load order are stored in `<user data>/IronLegion/modlist.json5` and copied into every **Save** header (§8).

Two enabled mods with the same `id` is an error: `modlist: duplicate mod id "mymod" at <pathA> and <pathB>`.

### 3.2 Dependency resolution algorithm

Input: the set of enabled manifests. Output: a total order, or a list of errors.

1. **Validate ranges.** For every `dependencies[i]`, the dependency must be enabled and its `version` must satisfy the range. Otherwise error `mymod: missing dependency "rome" (>=1.0.0)` or `mymod: dependency "rome" is 0.9.0, requires >=1.0.0`. Resolution stops here if any hard dependency fails.
2. **Build the graph.** Nodes are mods. Add a directed edge `A → B` (A loads before B) for: each `B.dependencies` entry naming A; each `B.load_after` entry naming A if A is enabled; each `A.load_before` entry naming B if B is enabled. `game` (`id: "rome"`) gets an implicit edge to every other mod.
3. **Detect cycles.** Run Tarjan's strongly connected components. Any component larger than one node is an error listing the cycle: `load order cycle: mymod -> better_ai -> mymod (via mymod.load_after, better_ai.load_before)`. Soft edges (`load_after`, `load_before`) that participate in a cycle are dropped one at a time, in manifest order, and the check repeats; if the cycle persists with only hard edges, resolution fails.
4. **Topological sort with a stable tie-break.** Kahn's algorithm; when several nodes are ready, pick the one whose `id` sorts first. This makes the order reproducible regardless of filesystem order.
5. **Record.** The resolved order is written to `modlist.json5` and logged at startup.

### 3.3 Application order

Content is applied mod by mod in load order. Within one mod, files are read in sorted path order and objects within a file in array order. Within a mod, defining the same Content ID twice is an error (`mymod/content/units/a.json5:12:3 id: duplicate "mymod:thracian_peltast" (first defined in content/units/b.json5:4:3)`). Across mods, the later mod's object is an **Override** of the earlier one.

### 3.4 Override directives

Any content object may carry these directive properties. They are stripped before schema validation of the merged result.

| Directive | Where | Meaning |
|---|---|---|
| `"$override": "merge"` | object root | Default. Deep-merge this object into the existing item with the same Content ID (§3.4.1). If no such item exists, the object is a new definition and must be complete. |
| `"$override": "replace"` | object root | Discard the existing item entirely and use this object as the complete definition. |
| `"$delete": true` | object root | Remove the item with this Content ID from the registry. No other fields are allowed alongside except `id`. Content that references the deleted ID later fails validation, naming the deleting mod. |
| `{"$append": [...]}` | any list field | Append these elements to the existing list (duplicates preserved). |
| `{"$remove": [...]}` | any list field | Remove every element equal to any listed element. Elements are compared by value; for lists of objects with an `id` field, by `id`. |
| `{"$replace": [...]}` | any list field | Replace the whole list. Same as writing the list directly. |

#### 3.4.1 Deep-merge rules

Given existing item `E` and override object `O` with `$override: merge`:

1. For each field in `O`:
   - If the value is a list-operation object (`$append`, `$remove`, `$replace`), apply it to `E`'s list. Missing list in `E` is treated as empty. Operations are applied in the order `$replace`, `$remove`, `$append` if several appear in one object.
   - Else if both `E[field]` and `O[field]` are objects, recurse.
   - Else `E[field] = O[field]`. A plain list in `O` replaces the list in `E` (lists are values, not merged element-wise, unless a list operation is used).
2. Fields absent from `O` are untouched.
3. `null` in `O` resets the field to its schema default (or removes it if optional with no default).
4. The merged result is validated against the kind's schema. Errors name the mod that performed the last write to the offending field.

#### 3.4.2 Examples

Rebalance one number (Tweaker):

```json5
// mymod/content/units/velites_tweak.json5
{
  id: "rome:velites",          // same ContentId as the flagship unit
  // $override defaults to "merge"
  ranged: { accuracy: 0.55 },  // only this field changes
}
```

Add an ability to an existing unit without knowing its current list:

```json5
{
  id: "rome:hastati",
  abilities: { $append: ["mymod:war_cry"] },
}
```

Remove a formation from a unit and forbid another mod's ability:

```json5
{
  id: "greece:hoplite",
  formations: { $remove: ["rome:loose"] },
  abilities: { $remove: ["better_ai:auto_charge"] },
}
```

Replace a unit wholesale:

```json5
{
  $override: "replace",
  id: "persia:immortal",
  name_key: "mymod.unit.immortal.name",
  category: "infantry",
  // ... every required field must be present
}
```

Delete content:

```json5
{ id: "rome:testudo", $delete: true }
```

### 3.5 Content ID namespacing

- A Content ID is `modid:item_id`, both `^[a-z0-9_]+$`. The `modid` part must equal the defining mod's `id` when the object is a *new* definition. An `id` with another mod's namespace is only legal as an override of an item that mod actually defines; otherwise: `mymod/content/units/x.json5:3:7 id: "rome:legionary_v2" is not defined by mod "rome"; new content must use the "mymod:" namespace`.
- The flagship game (`id: "rome"`) is the one exception: it may define ids under the namespaces `rome`, `greece`, and `persia`, declared in its manifest via `namespaces: ["rome", "greece", "persia"]`. This optional manifest field is only honoured for the content root, the first root loaded: `game/` by default, or the folder `--content-root` names, so that a game scaffolded by `il_cli new game <id> --namespace N` (Agent Interface Spec §4) keeps its content under `N` while its mod id is `<id>`.
- References (`abilities: [...]`, `units: [...]`, `formations: [...]`) are always full Content IDs. There is no implicit current-mod prefix, so a file copied between mods keeps meaning the same thing.
- Content IDs are case-sensitive and stable forever. Renaming an item is a delete plus a new definition, and breaks saves (§8).

### 3.6 Validation and diagnostics

JSON5 files are parsed to plain JSON values first, then the merged result per Content ID is validated against the kind's JSON Schema (draft 2020-12) in `schemas/`. Line and column information is preserved from the JSON5 parse so errors point at the source, not the merged object. Validation collects every error across all mods before failing (SAD §9.2).

Error format, one per line:

```
<mod-relative file>:<line>:<col> <field path>: <message> (expected <constraint>)
```

Examples:

```
mymod/content/units/peltast.json5:14:5 ranged.accuracy: value 1.4 out of range (expected 0.0..=1.0)
mymod/content/units/peltast.json5:3:3 id: unknown reference in abilities[1] "mymod:war_cri" (expected an existing ability ContentId; nearest: "mymod:war_cry")
mymod/content/formations/deep.json5:9:3 role_zones[0].ranks_to: 12 exceeds max_ranks 8 (expected <= max_ranks)
mymod/content/factions/thrace.json5:1:1 <root>: missing required field "colour_primary" (expected #rrggbb string)
rome/content/units/hastati.json5:2:3 armour: after merge by "mymod" (content/units/tweak.json5:5:3): value -2 out of range (expected 0..=100)
```

The last form appears when a merge produces an invalid result; both the original location and the overriding mod's location are named.

Warnings (do not stop loading):

- Unknown field under an object: `... unknown field "amour" (did you mean "armour"?)`. Unknown fields are rejected by `additionalProperties: false`, so this is an error, not a warning, except for fields the schema marks deprecated (§11).
- Manifest `engine_version` range does not include the running engine.
- A mod overrides an item that no enabled mod defines (the override is ignored).

#### Diagnostic codes (T4-010)

Every diagnostic carries a stable code of the form `area.problem` (Agent Interface Spec §5.1). The text form above does not print it. `il_cli <command> --json` prints it with every diagnostic, beside a fix hint and a `file` that opens from the working directory, and `il_cli explain <code>` prints the paragraph behind it. A code is never renamed and never reused; one that is no longer raised stays in this table, marked retired. The table is compared with `il_cli explain --list` by `crates/il_cli/tests/json_contract.rs`, and `tests/mods/broken/<code>/` holds the smallest mod that raises each code a file can reach (`tests/tests/broken_mods.rs`).

The areas: `schema` (one file's own text and shape), `content` (what the files say together), `merge` (override directives), `mod` (manifests and load order), `locale`, `map` (the map editor's checks), `campaign` (a campaign map, its graph, its start and the rules files it needs, T5-010; and what `il_cli campaign map` finds in a campaign map script or in a map's outlines, T5-013), `setup` (a battle the simulation refuses or adjusts), `command` (a Command it rejects), `order` (a command a campaign refuses, T5-028; Agent Interface Spec §6.9), `app` (a script of the scripted application that is not one, or a step of it that failed; `il_app --script`, T4-031, Agent Interface Spec §7.2), `capture` (a capture that cannot be drawn as asked; `il_app shot`, T4-030), `check` (a check that ran and did not hold), `cli` (the invocation and the environment), `guard` (a step of `il_cli guard` that did not hold, a fault of the engine's own tree; T4-051, Agent Interface Spec §9), `scenario` (a scenario that loads and will not fight the battle its author meant: warnings of `il_cli validate`, T5-084, Agent Interface Spec §5.5) and `play` (a request of a play session that was not carried out; it is the `error` of that request's response and never an exit code: `il_cli play`, T4-020, Agent Interface Spec §6.7).

<!-- codes:begin -->
| Code | Problem |
|---|---|
| `app.assert_failed` | An assertion of an application script that does not hold |
| `app.point_out_of_view` | A ground point the camera does not show |
| `app.script_invalid` | An application script that its schema refuses |
| `app.step_failed` | A step of an application script that could not be done |
| `app.timeout` | A wait that gave up |
| `app.widget_disabled` | A widget that takes no input |
| `app.widget_missing` | A widget that is not in the frame |
| `asset.anim_missing` | A state that is absent or does not fit |
| `asset.facing_count` | A unit's sprite set that does not have eight facings |
| `asset.facings_alike` | Two facings that look the same |
| `asset.frame_empty` | A frame with nothing in it |
| `asset.frame_overflow` | A figure cut by the edge of its frame |
| `asset.loop_click` | A loop that clicks each time it wraps |
| `asset.low_contrast` | A soldier that is hard to see on a ground he can stand on |
| `asset.recipe_invalid` | A recipe the schema refuses |
| `asset.sample_clipped` | A sample flattened against the rail |
| `asset.sample_dc` | A wave that does not rest on zero |
| `asset.sample_format` | A sample that is not in the engine's format |
| `asset.sample_length` | A sample too short to hear or too long to hold a voice |
| `asset.sample_loudness` | A sample much quieter or louder than the others |
| `asset.sample_missing` | A sample that content names and that is not there |
| `asset.sample_quiet` | A sample lost beside the others |
| `asset.sample_silence` | A sample that starts late or ends in nothing |
| `asset.sample_unused` | A sample nothing plays |
| `asset.sheet_missing` | A sprite set whose sheet is not there |
| `asset.sheet_size` | A sheet whose size does not fit its sprite set |
| `asset.silhouette_small` | A soldier too small to make out |
| `asset.units_alike` | Two units of one faction that look the same |
| `asset.waiver_refused` | A waiver of something that cannot be waived |
| `asset.waiver_unused` | A waiver nothing needed |
| `campaign.bad_geometry` | An outline or a settlement outside its place |
| `campaign.bad_graph` | A province graph that does not hold together |
| `campaign.bad_start` | A start block that contradicts the map or the content |
| `campaign.missing_rules` | A campaign map in a game without the campaign's rules files |
| `campaign.no_ai` | A faction of a campaign that the engine could not play |
| `campaign.no_battle_map` | A province whose terrain no battle map can stand for |
| `campaign.no_land` | A province with no land |
| `campaign.overlap` | Two province outlines that overlap |
| `campaign.script_edge` | An edge of a campaign map script that the geometry does not allow |
| `campaign.script_geometry` | Land a campaign map script cannot be cut into provinces |
| `campaign.script_invalid` | A campaign map script the schema refuses |
| `campaign.site_off_land` | A province's site in the sea |
| `campaign.unreached_land` | Land no province reaches |
| `capture.bad_camera` | A camera that frames nothing |
| `capture.bad_list` | A capture list or a shot that the schema refuses |
| `capture.duplicate_name` | Two captures with one name |
| `capture.tick_out_of_reach` | A tick the battle never reaches |
| `capture.ui_unsupported` | A capture that asks for the battle UI |
| `capture.unknown_campaign` | A campaign shot that names what the content has not |
| `check.band_not_held` | An outcome band that did not hold |
| `check.bench_regression` | A stage slower than the baseline allows |
| `check.brief_unmet` | A game's manifest that asks for less than its brief |
| `check.campaign_battle_unresolved` | A campaign battle that one way of resolving did not carry through |
| `check.campaign_map_stale` | A campaign map that is not what its script makes |
| `check.campaign_no_battle` | A campaign in which no power can reach a battle |
| `check.campaign_not_deterministic` | A campaign that does not reproduce itself |
| `check.campaign_order_refused` | An order of the engine's own that the campaign refused |
| `check.capture_blank` | A capture with nothing in it |
| `check.capture_campaign_counts` | A campaign capture that drew other armies or names than the view holds |
| `check.capture_counts` | A capture that drew a different number of soldiers than the battle holds |
| `check.capture_no_blocks` | A far capture without a single regiment block |
| `check.capture_province_tint` | A campaign capture with a province in the wrong colour |
| `check.command_rejected` | A scripted command the battle refused |
| `check.minimum_unmet` | Less in the game than its manifest asks for |
| `check.missing_string` | A text the game never wrote |
| `check.not_deterministic` | A scenario that does not reproduce itself |
| `check.perf_threshold` | A performance threshold that did not hold |
| `check.replay_diverged` | A replay that no longer reproduces |
| `check.result_mismatch` | A battle result that does not add up |
| `check.warnings_denied` | Warnings, with warnings denied |
| `cli.bad_argument` | A flag value the command refuses |
| `cli.capability_missing` | This machine cannot do that |
| `cli.content_differs` | A replay or a save written with other content |
| `cli.failed` | The command stopped |
| `cli.not_a_replay` | A file that is not a replay this build reads |
| `cli.not_a_save` | A file that is not a battle save this build reads |
| `cli.not_found` | A path that does not exist |
| `cli.target_exists` | A folder the command would have to overwrite |
| `cli.tick_cap_reached` | The battle did not end within the tick cap |
| `cli.unknown_code` | A diagnostic code that does not exist |
| `cli.unknown_override` | An override of a field or an item that does not exist |
| `cli.unreadable` | A file that cannot be read or written |
| `cli.usage` | A command line that does not parse |
| `command.ability_bad_target` | A target the ability does not take |
| `command.ability_engaged` | An ability that cannot be used in melee |
| `command.ability_moving` | An ability that cannot be used on the move |
| `command.ability_no_energy` | Not enough energy for the ability |
| `command.ability_not_owned` | An ability the regiment does not have |
| `command.ability_on_cooldown` | An ability that is still cooling down |
| `command.ability_out_of_range` | A target beyond the ability's range |
| `command.formation_not_allowed` | A formation the regiment's unit does not have |
| `command.invalid_target` | A target that cannot be attacked |
| `command.not_implemented` | A command kind the simulation does not handle |
| `command.not_owner` | A command for another player's regiment |
| `command.not_ranged` | A fire order for a unit that cannot shoot |
| `command.not_visible` | A target the commander cannot see |
| `command.outside_deployment_zone` | A deployment outside the side's zone |
| `command.routing` | A command for a regiment that is routing |
| `command.stale_tick` | A command stamped with the wrong tick |
| `command.unknown_content` | A command that names content that is not loaded |
| `command.unknown_regiment` | A command for a regiment that does not exist |
| `command.wrong_phase` | A command the battle phase does not allow |
| `content.bad_heightmap` | A heightmap sidecar that is missing or of the wrong size |
| `content.duplicate_id` | Two items of one kind with the same id in one mod |
| `content.inconsistent` | Fields of one item that contradict each other |
| `content.missing_file` | A required single file that no mod ships |
| `content.unknown_reference` | A content id that no loaded mod defines |
| `content.unsupported_effect` | An ability effect the engine does not execute yet |
| `content.wrong_namespace` | New content outside the mod's own namespace |
| `guard.accept` | A game no longer passes its quick acceptance |
| `guard.bands` | A band file whose scripted commands were rejected |
| `guard.bench_slower` | A stage slower than the bench baseline |
| `guard.bless_reason` | Hash goldens that moved without a reason |
| `guard.clippy` | A clippy finding, with warnings denied |
| `guard.dep_rule` | A dependency the architecture forbids |
| `guard.docs_rule` | A simulation change without a docs change |
| `guard.fmt` | Code the formatter would rewrite |
| `guard.golden_other_maths` | A machine whose trigonometry is not the engine's |
| `guard.hash_golden` | A battle whose hashes left their golden |
| `guard.tests` | A failing test |
| `locale.wrong_value` | A locale entry that is not text |
| `map.deployment_far_from_edge` | A deployment zone far from its reinforcement edge |
| `map.high_ground_on_edge` | The ground a defending army takes lies on the map's edge |
| `map.invalid_zones` | Zone polygons the map cannot hold |
| `map.no_deployment_zone` | A side with a reinforcement edge and no deployment polygon |
| `map.river_without_crossing` | A river with no ford and no bridge |
| `map.script_invalid` | A map script the schema refuses |
| `map.script_op` | An operation of a map script that cannot be applied |
| `merge.bad_directive` | A merge directive that is malformed or not allowed here |
| `merge.bad_list_op` | A list operation that is malformed or applied to a non-list |
| `merge.from_cycle` | Items that derive from each other in a circle |
| `merge.from_existing` | `$from` on an id that already exists |
| `merge.from_too_deep` | A chain of `$from` that is too long |
| `merge.from_unknown` | `$from` names an item that does not exist |
| `merge.target_missing` | An override or a delete whose target does not exist |
| `mod.bad_version` | A version or version range that does not parse |
| `mod.dependency_version` | A dependency of the wrong version |
| `mod.duplicate_id` | Two enabled mods with the same id |
| `mod.engine_version_outside_range` | A mod that targets another engine version |
| `mod.load_order_cycle` | Mods that must each load before the other |
| `mod.missing_dependency` | A dependency that is not loaded |
| `mod.namespaces_ignored` | `namespaces` on a mod that is not the game |
| `mod.soft_edge_dropped` | A load-order preference that was dropped |
| `mod.unknown_enabled` | An enabled mod that was not found |
| `order.already_building` | A second building ordered in one settlement |
| `order.bad_diplomacy` | A diplomacy action the relation of the two does not allow |
| `order.bad_gold` | Gold on a diplomacy action that carries none |
| `order.bad_result` | A result that is not of the battle that waits |
| `order.bad_target` | A diplomacy action with no one to receive it |
| `order.bad_tax_level` | A tax level that does not exist |
| `order.battle_pending` | A command while a battle waits for its result |
| `order.cannot_afford` | Recruiting or building that the treasury does not cover |
| `order.cannot_build` | A building the settlement may not have now |
| `order.cannot_research` | A technology the faction may not research now |
| `order.faction_destroyed` | A command of a destroyed faction |
| `order.in_debt` | Recruiting or building with a treasury below zero |
| `order.last_regiment` | A split that takes none or all of an army's regiments |
| `order.no_battle_pending` | An answer to a battle that does not wait |
| `order.no_offer` | An answer to an offer that is not open |
| `order.no_recruit_slot` | A recruitment with every slot of the settlement in use |
| `order.not_built` | A command whose rule is not built yet |
| `order.not_in_pool` | A unit type the settlement cannot recruit |
| `order.not_same_province` | A merge of armies that do not stand together |
| `order.not_this_turn` | A cancel of an order given in an earlier turn |
| `order.not_your_army` | A command for another faction's army |
| `order.not_your_battle` | An answer to a battle the faction does not lead |
| `order.not_your_phase` | A command given outside its faction's phase |
| `order.not_your_province` | A command for another faction's province |
| `order.nothing_to_cancel` | A cancel where nothing is under way |
| `order.nothing_to_withdraw` | A withdrawal with no diplomatic order waiting |
| `order.out_of_sequence` | A command with the wrong sequence number |
| `order.path_closed` | A path through a province the army may not enter |
| `order.path_not_connected` | A path whose steps are not neighbours |
| `order.simulated_elsewhere` | A simulated auto-resolve asked of the campaign itself |
| `order.too_many_regiments` | A merge into an army that would be too large |
| `order.unknown_army` | A command for an army that does not exist |
| `order.unknown_faction` | A command of a faction the campaign has not |
| `order.unknown_province` | A command that names a province the map has not |
| `order.unknown_regiment` | A command for a regiment the army has not |
| `play.bad_field` | A request with a field it cannot take |
| `play.bad_request` | A line that is not a request |
| `play.battle_ended` | A command after the battle ended |
| `play.battle_open` | A campaign's request while its battle is being fought |
| `play.no_result` | A result asked for before the battle ended |
| `play.no_session` | A request before any battle is loaded |
| `play.not_a_battle` | A battle's request in a campaign session |
| `play.not_a_campaign` | A campaign's request in a battle session |
| `play.not_your_faction` | A faction the engine plays |
| `play.not_your_player` | A player the engine AI holds |
| `play.unknown_faction` | A faction the campaign does not have |
| `play.unknown_player` | A player the battle does not have |
| `play.unknown_request` | A request the protocol does not have |
| `play.unknown_snapshot` | A snapshot this session never took |
| `scenario.charge_window_short` | A charge that is over before the regiment has struck |
| `scenario.limit_before_contact` | A tick limit that ends before the AI can arrive |
| `scenario.missile_outranges_approach` | A missile that reaches the place the AI's line rests |
| `scenario.tired_on_arrival` | A regiment that reaches the enemy already tired |
| `scenario.two_deaths_break` | A regiment so small that two deaths are a rout's worth |
| `scenario.waiver_unused` | A `lint_allow` entry that allows nothing |
| `schema.bad_format` | A string of the wrong form |
| `schema.invalid_value` | A value the schema refuses |
| `schema.loader_mismatch` | The schema accepted what the loader cannot read |
| `schema.missing_field` | A required field is absent |
| `schema.not_allowed` | A value that is not one of the allowed ones |
| `schema.out_of_range` | A number outside its allowed range |
| `schema.syntax` | Text that is not JSON5 |
| `schema.unknown_field` | A field the schema does not know |
| `schema.unreadable` | A file or folder that cannot be read |
| `schema.wrong_count` | A list with too few or too many items |
| `schema.wrong_shape` | A file whose top level has the wrong shape |
| `schema.wrong_type` | A value of the wrong JSON type |
| `setup.bad_general` | A side whose general cannot be placed |
| `setup.bad_map` | A map the simulation cannot install |
| `setup.both_unit_forms` | A regiment written in both of its forms |
| `setup.empty_regiment` | A regiment or unit group with no soldiers |
| `setup.missing_zone` | The map lacks a zone or an edge the setup uses |
| `setup.no_shared_formation` | A mixed regiment whose groups share no formation |
| `setup.no_sides` | A battle without a side |
| `setup.no_weather_rules` | Rain or fog in a game without weather rules |
| `setup.out_of_map` | A regiment placed outside the map |
| `setup.over_cap` | More soldiers than the engine simulates |
| `setup.too_many_sides` | More sides than a battle can hold |
| `setup.unknown_content` | The setup names content that is not loaded |
<!-- codes:end -->

---

## 4. Tier 1 content reference

Every content kind below lists its fields. Types: `id` (Content ID string), `key` (localisation key), `f` (number, decimal), `i` (integer), `b` (boolean), `[T]` (list). Units: world units (wu) are the battle coordinate unit; the flagship game uses 1 wu = 1 metre. Ticks are 50 ms. Field names are the same identifiers used in Simulation Spec formulas and TDD structs.

### 4.1 Unit types — `content/units/`

Schema: [`schemas/unit-type.schema.json`](schemas/unit-type.schema.json). Satisfies REQ-CMBT-002, REQ-CMBT-011, REQ-CAMP-041.

| Field | Type | Unit | Default | Meaning |
|---|---|---|---|---|
| `id` | id | | required | Content ID |
| `name_key` | key | | required | Display name key |
| `category` | enum | | required | `infantry`, `cavalry`, `ranged`, `skirmisher`, `general`, `siege`. Drives role zones, anti-cavalry, AI considerations. |
| `soldier_radius` | f | wu | 0.4 | Collision circle radius |
| `mass` | f | | 1.0 | Push weight in collision and charge resolution |
| `hp` | i | | required | Hit points per soldier |
| `speed_walk` | f | wu/s | required | Formation walking speed |
| `speed_run` | f | wu/s | required | Charge and rout speed |
| `speed_march` | f | wu/s | `speed_walk` | Column/march speed on roads |
| `attack` | f | | required | Melee attack skill |
| `defence` | f | | required | Melee defence skill |
| `armour` | f | | 0 | Flat damage reduction |
| `damage` | f | | required | Melee damage before armour |
| `attack_interval_ticks` | i | ticks | 20 | Attack cycle length |
| `reach` | f | wu | 1.0 | Melee reach from circle edge |
| `charge_bonus` | f | fraction | 0 | Attack multiplier bonus on first contact after a charge (0.3 = +30 %) |
| `anti_cavalry_bonus` | f | fraction | 0 | Attack and defence multiplier bonus versus `cavalry` when braced (0.5 = +50 %) |
| `second_rank_attack` | b | | false | Second rank may attack (spears, pikes) |
| `shield` | b | | false | Carries a shield: a frontal projectile hit does `combat.shield_mult` of its damage (SIM-PROJ-006); part of the anti-cavalry brace |
| `frontal_arc_deg` | f | degrees | 120 | Arc inside which attacks are frontal |
| `ranged` | object | | none | Present only for units that shoot; see below |
| `ranged.range` | f | wu | required | Maximum range |
| `ranged.min_range` | f | wu | 0 | Minimum range (indirect fire) |
| `ranged.accuracy` | f | 0..1 | required | Base probability of landing on the aimed point's soldier |
| `ranged.projectile_speed` | f | wu/s | required | Launch speed |
| `ranged.reload_ticks` | i | ticks | required | Ticks between volleys |
| `ranged.ammo` | i | | required | Volleys per soldier per battle |
| `ranged.damage` | f | | required | Projectile damage before armour |
| `ranged.armour_penetration` | f | fraction | 0 | Fraction of the target's armour ignored (0.5 = half) |
| `ranged.arc` | enum | | `direct` | `direct` (flat, blocked by friends) or `indirect` (lobbed, fires over friends) |
| `morale_base` | f | 0..100 | 60 | Where a regiment's morale starts (SIM-MOR-001); out of danger it recovers toward 100 whatever this is (SIM-MOR-024) |
| `fatigue_rate_mult` | f | | 1.0 | Multiplier on fatigue accumulation |
| `los_radius` | f | wu | 80 | Line-of-sight radius on flat open ground |
| `abilities` | [id] | | `[]` | Ability Content IDs (`content/abilities/`, §4.4); each must exist |
| `energy_max` | f | ≥ 0 | 0 | Energy capacity for abilities with an `energy_cost` (Phase 6; 0 for antiquity) |
| `energy_regen` | f | ≥ 0 | 0 | Energy regenerated per second |
| `formations` | [id] | | required | Formation templates this unit may use; first is default |
| `sprite_set` | id | | required | Sprite set Content ID (`content/sprites/`, schema `sprite-set.schema.json`): atlas path, frame size, facings, animations |
| `sounds` | object | | `{}` | `select`, `move`, `attack`, `charge`, `die` → WAV paths under `assets_root`; since T2-100 `charge` and `die` override the sound set's samples for this unit's `Charge` and `SoldierDied` (§4.14), the other three wait for Phase 7 |
| `cost` | i | gold | required | Recruitment cost |
| `upkeep` | i | gold/turn | required | Per-turn upkeep |
| `recruit_turns` | i | turns | 1 | Turns to recruit |
| `regiment_size` | i | | 120 | Default soldiers per regiment when recruited or auto-generated |
| `tier` | i | 1..5 | 1 | Recruitment tier: a settlement recruits the faction's units whose tier is at most its recruit tier, which buildings raise (§4.6, SIM-CAMP-041) |
| `experience_tiers` | [object] | | `[]` | `{xp, attack, defence, morale}` per tier; additive bonuses. `xp` is the experience level (0..9) from which the tier applies; the entry with the greatest `xp` not above the regiment's level counts (SIM-CAMP-042; read by the battle since T5-030: `attack` and `defence` add to the unit's own before every multiplier, `morale` to its `morale_base`, SIM-CMBT-017, SIM-MOR-001) |
| `campaign_speed_mult` | f | > 0 | 1.0 | An army moves on the campaign map at the pace of its slowest unit: its movement points are multiplied by the least of these (SIM-CAMP-011; from T5-010) |
| `strength` | f | > 0 | none | What one soldier counts for when a campaign battle is resolved by the formula (SIM-CAMP-045; from T5-025). Left out, he counts by his fighting numbers, `hp × (attack + defence + armour) / 1000` (7.3 for 100 hp with 35, 30 and 8). Set it for a unit whose battles are won by what those numbers do not hold: a second rank that fights, a charge, missiles. The band kind `autoresolve_matches` says when it is off (Simulation Spec §15.3). Price is never counted |

Worked example: a Thracian peltast derived from the flagship Velites by merge.

```json5
// mymod/content/units/thracian_peltast.json5
{
  // New definition in our namespace...
  id: "mymod:thracian_peltast",
  // ...but we do not want to retype 30 fields, so we inherit from rome:velites.
  // "$from" copies the referenced item as the base, then merges the rest.
  $from: "rome:velites",

  name_key: "mymod.unit.thracian_peltast.name",
  category: "skirmisher",

  // Thracians: faster, harder-hitting javelins, weaker armour.
  speed_run: 5.2,
  armour: 0,
  ranged: {
    accuracy: 0.5,
    damage: 14,
    ammo: 8,
  },

  abilities: { $append: ["mymod:rhomphaia_frenzy"] },
  formations: { $replace: ["rome:loose", "rome:line"] },

  sprite_set: "mymod:sprites_thracian_peltast",
  sounds: { select: "sounds/voice/thracian_select.ogg" },

  cost: 380,
  upkeep: 45,
  tier: 1,
}
```

Merged result (what the engine validates and loads; `tests/mods/sdk_example/` holds this exact fixture and `tests/tests/sdk_example.rs` checks it):

```json5
{
  id: "mymod:thracian_peltast",
  name_key: "mymod.unit.thracian_peltast.name",
  category: "skirmisher",
  soldier_radius: 0.4, mass: 70, hp: 80,                // inherited from rome:velites
  speed_walk: 1.8, speed_run: 5.2, speed_march: 1.8,    // speed_run overridden
  attack: 25, defence: 20, armour: 0, damage: 25,       // armour overridden
  attack_interval_ticks: 32, reach: 0.5, charge_bonus: 0.1, anti_cavalry_bonus: 0,
  second_rank_attack: false, shield: false, frontal_arc_deg: 120,
  ranged: { range: 40, min_range: 5, accuracy: 0.5, projectile_speed: 20, reload_ticks: 80,
            ammo: 8, damage: 14, armour_penetration: 0.3, arc: "direct" },   // nested merge: only damage changed
  morale_base: 50, fatigue_rate_mult: 1.0, los_radius: 250,
  abilities: ["mymod:rhomphaia_frenzy"],                // $append onto the inherited empty list
  formations: ["rome:loose", "rome:line"],              // $replace dropped rome:column
  sprite_set: "mymod:sprites_thracian_peltast",
  sounds: { select: "sounds/voice/thracian_select.ogg", move: "sounds/voice/velites_move.ogg" },  // sibling key kept
  cost: 380, upkeep: 45, recruit_turns: 1, tier: 1, experience_tiers: [],
}
```

`$from` is the fourth directive: `"$from": "<ContentId>"` copies an existing item of the same kind (after all earlier mods have applied) as the base for a *new* Content ID, then applies the rest of the object with merge rules. It is resolved before schema validation. A `$from` chain deeper than 8 or a cycle is an error.

### 4.2 Formation templates — `content/formations/`

Schema: [`schemas/formation-template.schema.json`](schemas/formation-template.schema.json). Satisfies REQ-FORM-001, REQ-FORM-002, REQ-FORM-007, REQ-FORM-008.

| Field | Type | Unit | Default | Meaning |
|---|---|---|---|---|
| `id` | id | | required | |
| `name_key` | key | | required | |
| `layout` | enum | | required | `line`, `column`, `square`, `wedge`, `phalanx`, `loose`, `custom`. Names the engine **Layout Function**. |
| `default_ranks` | i | | required | Ranks when the player has not adjusted depth |
| `min_ranks` | i | | 1 | |
| `max_ranks` | i | | 16 | |
| `spacing_file` | f | soldier diameters | 1.0 | Distance between adjacent soldiers in a rank, as a multiple of `2 × soldier_radius` (`sf`, SIM-FORM-002) |
| `spacing_rank` | f | soldier diameters | 1.2 | Distance between ranks, as a multiple of `2 × soldier_radius` (`sr`) |
| `min_files` | i | | 2 | On casualties ranks are kept while files stay at or above this (SIM-FORM-021) |
| `loose_mult` | f | | 2.0 | Spacing multiplier of the `loose` layout (SIM-FORM-008) |
| `default_files_column` | i | | 4 | Files of the `column` layout (SIM-FORM-004) |
| `role_zones` | [object] | | `[]` | `{unit_category, ranks_from, ranks_to}` (inclusive, 1-based from the front). Only meaningful in mixed regiments. |
| `morph_ticks` | i | ticks | 60 | Transition time when morphing into this template |
| `integrity_bonus_attack` | f | | 0 | Attack bonus at integrity 1.0, scaled linearly |
| `integrity_bonus_defence` | f | | 0 | Defence bonus at integrity 1.0 |
| `speed_mult` | f | | 1.0 | Movement speed multiplier in this template |
| `custom_slots` | [object] | soldier diameters | required if `layout == custom` | `{x, y}` offsets from the **Anchor** in units of `2 × soldier_radius`; x along the front (right positive), y forward (rear ranks at negative y), matching SIM-FORM-001/009. Soldiers beyond the slot count form a Line behind. |

Worked example:

```json5
// mymod/content/formations/deep_phalanx.json5
{
  id: "mymod:deep_phalanx",
  name_key: "mymod.formation.deep_phalanx.name",
  layout: "phalanx",
  default_ranks: 16,
  min_ranks: 8,
  max_ranks: 32,
  spacing_file: 0.9,
  spacing_rank: 1.0,
  morph_ticks: 100,
  integrity_bonus_attack: 2,
  integrity_bonus_defence: 6,
  speed_mult: 0.7,
}
```

### 4.3 Factions — `content/factions/`

Schema: [`schemas/faction.schema.json`](schemas/faction.schema.json). Satisfies REQ-CAMP-010, REQ-CAMP-032, REQ-AI-004.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | id | required | |
| `name_key` | key | required | |
| `culture` | string | required | Free tag grouping factions (`hellenic`, `latin`, `thracian`); used by buildings and technologies as a filter |
| `colour_primary` | `#rrggbb` | required | Map and sprite tint |
| `colour_secondary` | `#rrggbb` | required | |
| `units` | [id] | required | Unit types this faction may recruit (subject to buildings and tier) |
| `starting_provinces` | [string] | `[]` | Province ids on the campaign map owned at start. Read only when the map's `start` block leaves the faction out: that block is authoritative (§4.15) |
| `ai_profile` | id | required | Content ID of an AI profile under `content/ai/profiles/` (§4.8); resolved at load, the engine AI decides with it (T2-080) |
| `diplomacy_personality` | object | see schema | `aggression`, `loyalty`, `greed`, `expansionism` in 0..1 (0.5 each when absent): read by the attitude rule (SIM-CAMP-031) and, as inputs, by the campaign AI (SIM-CAMP-050) |
| `tech_tree` | id | required | The name of the faction's technology tree: a tag that technologies carry in `tree` (§4.5). It has the form of a Content ID and names no file; a faction whose tree no technology carries has nothing to research |
| `sound_set` | id | none | Battle sound set (`content/sounds/`, §4.14) this faction's player hears; without it the app takes the registry's first set (T2-100) |
| `music_set` | id | none | Music set (`content/music/`, §4.16) this faction's player hears; without it the first set by Content ID, and silence in a game with none (from T5-010) |

Worked example:

```json5
// mymod/content/factions/thrace.json5
{
  id: "mymod:thrace",
  name_key: "mymod.faction.thrace.name",
  culture: "thracian",
  colour_primary: "#7a1f1f",
  colour_secondary: "#e0c060",
  units: [
    "mymod:thracian_peltast",
    "mymod:rhomphaia_warrior",
    "greece:hoplite",        // reuse flagship content
    "rome:light_cavalry",
  ],
  starting_provinces: ["thracia_interior", "thracia_coast"],
  ai_profile: "mymod:tribal_raider",
  diplomacy_personality: { aggression: 0.8, loyalty: 0.3, greed: 0.6, expansionism: 0.5 },
  tech_tree: "greece:hellenic_tree",
  sound_set: "rome:battle",
}
```

### 4.4 Abilities — `content/abilities/`

Satisfies REQ-ABIL-001..003 (Simulation Spec §10, T2-050; schema `ability.schema.json`). The effect types the engine executes are `buff`, `debuff` and `fear` (T4-071); the others parse and validate but the loader rejects an ability that uses one with a diagnostic naming the kind (`effects[1]: effect kind "summon" is not executable before Phase 6 (expected buff, debuff or fear)`) until Phase 6.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id`, `name_key` | | required | |
| `description_key` | key | | Tooltip (render only) |
| `icon` | string | | Path under `assets_root` (render only) |
| `targeting` | enum | required | `self` (the user), `regiment_ally` / `regiment_enemy` (one regiment within `range`; an enemy must be visible), `point` (a point within `range`; regiments whose anchor lies within `radius` of it), `area` (regiments within `radius` of the user's anchor) |
| `range` | f | 0 | Metres from the user's anchor to the target anchor or point; 0 = unlimited |
| `radius` | f | 0 | Metres, for `point` and `area` |
| `cooldown_ticks` | i | required | |
| `duration_ticks` | i | 0 | Status duration; a buff, a debuff or a fear needs at least 1 |
| `energy_cost` | f | 0 | Phase 6 resource; 0 for antiquity |
| `effects` | [object] | required | Each `{ type, ... }`: `buff` / `debuff { stat, mult (1), add (0) }` with `stat` ∈ attack, defence, armour, damage, speed, attack_interval, morale_per_s, fatigue_rate, los_radius, accuracy; `fear` (no fields: while the status lasts the target's morale drains at the rules' `morale.w.fear` per second, Simulation Spec SIM-MOR-018; to frighten every enemy near the user give the ability `targeting: "area"` and a `radius`); and, from Phase 6, `damage { amount, armour_penetration, per_tick }`, `heal { amount, per_tick }`, `summon { unit_type, count, formation }`, `area { effects, radius, duration_ticks }`, `teleport { max_distance }`. Multipliers multiply; `add` joins the multiplier as `+ add`, except armour (points added to the armour value) and `morale_per_s` (morale per second). A friendly target takes every buff and debuff and never the fear; an enemy target takes the debuffs and the fear only. The engine's AI uses an ability only through a `use_ability` action of the regiment action set (§4.9), and an area that only harms only with an enemy inside it. |
| `stacking` | enum | `refresh` | How a second application combines with an active status of the same ability: `refresh` (reset the duration), `stack` (count up to `max_stacks`, additive parts scale with the count), `highest` (keep the longer duration and the higher count) |
| `max_stacks` | i | 1 | Cap for `stack` |
| `requires_not_engaged` | bool | false | Refused while the regiment is in melee |
| `requires_not_moving` | bool | false | Refused while the regiment's anchor follows a path |

A unit lists the abilities it may use in `abilities`; a general unit's abilities are usable by its bodyguard regiment while the general lives. The flagship ships `rome:testudo`, `greece:shield_wall` and `persia:war_cry` (Simulation Spec §15.2).

### 4.5 Technologies — `content/technologies/`

Schema: [`schemas/technology.schema.json`](schemas/technology.schema.json). Satisfies REQ-CAMP-040 (Simulation Spec SIM-CAMP-040; loaded since T5-010, read by the campaign from T5-023).

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id`, `name_key`, `description_key` | id, key, key | required | |
| `tree` | id | required | The tree the technology belongs to: a tag. A faction researches the technologies whose `tree` is its `tech_tree` (§4.3) |
| `category` | string | required | Data-defined (`military`, `economic`, `political`; `magic` in Phase 6); the campaign AI weighs research by it |
| `prerequisites` | [id] | `[]` | Technologies of the same tree that must be known first; no cycles |
| `cost_turns` | i | required | Research points it takes; a faction earns `campaign.research_base` a turn plus its buildings' `research` |
| `effects` | [object] | `[]` | See below |
| `cultures` | [string] | `[]` | Cultures that may research it; empty = all |

An effect is one of `{ kind: "unlock_unit", target: <unit id> }`, `{ kind: "unlock_building", target: <building id> }` and `{ kind: "modifier", stat, value }`. A unit type or building that some technology of a faction's tree unlocks cannot be recruited or built by that faction until one that unlocks it is known; what no technology names is available from the start. A modifier's `stat` is `tax_mult`, `production`, `movement` or `upkeep` (multiplied in), or `growth`, `public_order`, `research`, `morale` or `recruit_experience` (added), and holds for the whole faction.

### 4.6 Buildings — `content/buildings/`

Schema: [`schemas/building.schema.json`](schemas/building.schema.json). Satisfies REQ-CAMP-022 (Simulation Spec SIM-CAMP-022; loaded since T5-010, read by the campaign from T5-022). The loader refuses two buildings that are the same level of one chain.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id`, `name_key`, `description_key` | id, key, key | required | |
| `chain` | string | required | The chain the building belongs to (`barracks`, `market`): a settlement holds one building of a chain |
| `level` | i | 1 | Its place in the chain, 1 to 3. Level `n` needs a settlement of tier at least `n` and replaces the chain's level `n − 1`, which must stand there |
| `cost`, `build_turns`, `maintenance` | i | required | Gold when ordered, turns to build, gold a turn while it stands |
| `prerequisites` | [id] | `[]` | Buildings that must stand in the settlement and technologies the faction must know |
| `effects` | [object] | `[]` | `{ kind, value }`: `recruit_tier` (units of `tier` up to the value may be recruited here; the greatest counts), `recruit_slots` (more recruitments at once), `tax_mult`, `production` (multiplied into the province's tax and goods), `growth`, `public_order`, `garrison` (regiments), `research` (points a turn), `battle_morale` (morale points every regiment of the faction that holds the province starts its battles with; a captured one works for its new holder) |
| `cultures` | [string] | `[]` | Cultures that may build it; empty = all |

### 4.7 Maps — `content/maps/`

Battle maps are large; the schema is summarised in §6.1 because the map editor is their normal author. Reserved siege fields exist from Phase 1 (REQ-SIM-045).

### 4.8 AI profiles and action sets — `content/ai/profiles/`, `content/ai/actions/`

Satisfies REQ-AI-007 (delivered in T2-080). Schemas: [`schemas/ai-profile.schema.json`](schemas/ai-profile.schema.json), [`schemas/ai-action-set.schema.json`](schemas/ai-action-set.schema.json). The Simulation Spec owns the semantics (§13, §15.4); this section fixes the file shapes.

An **AI profile** is the personality a faction names in `ai_profile` (a scenario may override it per side, §4.13): `aggression`, `general_aggression`, `reserve_fraction`, `stance_margin`, the cadences `army_period_ticks` / `regiment_period_ticks`, the distances `approach_distance`, `advance_step`, `line_tolerance`, `skirmish_range_frac`, `flank_offset`, `charge_trigger_dist`, `standoff_max_ticks` and `charge_max_fatigue` (T3-010), `defend_search_radius`, `counter_charge_dist`, `screen_offset`, `screen_gap`, `reserve_offset`, `commit_morale`, and `action_sets` naming exactly one army set and one regiment set, and for a faction that plays a campaign a third set of scope `campaign`. Every numeric field is required (no engine defaults, like `content/rules/`). The optional `campaign` object is the faction's character on the campaign map (T5-026; Simulation Spec SIM-CAMP-050, 051, §15.4): `army_strength_target`, `composition`, `min_garrison`. A faction a campaign map's start names needs both the object and the third set (`campaign.no_ai`); the usual way is a profile made by `$from` over the battle profile, as the flagship's `content/ai/profiles/rome.json5` is. Mind what `$from` is: a copy made when the file is loaded. An edit of the base's own file reaches the copy; an override of the base by a later mod, or by `sweep --set <base>.<field>=…`, does not, so to move the battle numbers of a faction that has its own profile, override that profile (`tests/mods/quick_standoff` does it for the flagship's four).

An **AI action set** lists the candidate actions of one `scope` (`regiment`, `army` or `campaign`). Each action is `{ name, kind, base, threshold, noise, considerations }`; `kind` is one of the closed behaviours (`engage_nearest`, `hold_position`, `fall_back`, `follow_centroid`, `use_ability` with `ability`, `switch_formation` with `layout`, `fire_at_will`, `hold_fire`; `attack`, `defend`, `hold`, `retreat`; and for a campaign set `attack_province`, `defend_province`, `merge_armies`, `recruit`, `disband`, `build`, `set_tax` with `step` (1 or -1), `research_category` with an optional `category`, `declare_war`, `propose_trade`, `propose_alliance`, `propose_peace`, `break_treaty` with `treaty`; Simulation Spec SIM-CAMP-053 says what each is scored for), and each consideration is `{ input, scale, curve }` with `input` from the closed vocabulary of the Simulation Spec §13 tables (§14.6.1 for a campaign set), `scale` the raw value that maps to 1, and `curve` one of `{ type: "linear", m, b }`, `{ type: "quadratic", k }`, `{ type: "logistic", k, mid }`, `{ type: "step", threshold }`. Unknown kinds and inputs are schema errors; an input of the other scope, a duplicate `name`, a `use_ability` naming a missing ability and a profile without one set of each scope are load diagnostics (§3.6). Action lists take the §3.4 list operations, so a mod may `$append` an action or `$replace` a set's list. The flagship regiment set (`rome:regiment_default`, T2-081): movement `engage_nearest` (base 1.5; distance to the nearest enemy over 80 m falling, strength ratio logistic, engaged 0.5..1), `hold_position` (0.25), `fall_back` (1.2; own morale logistic falling at 0.35, not engaged), `follow_centroid` (0.8); formation `square` (1.5, threshold 0.5; cavalry within 60 m, no infantry within 60 m), `phalanx` (1.2, threshold 0.5; engaged frontally), `line` (0.6, threshold 0.5); fire `fire_at_will` (0.8), `hold_fire` (1.0; a friend in the line of fire); abilities `testudo` (enemy ranged in range, not engaged), `shield_wall` (enemy ranged in range, or engaged frontally), `war_cry` (an enemy within 60 m), each threshold 0.5. The flagship army set (`rome:army_default`, T2-082): `attack` (1.5; strength ratio logistic at 0.45, aggression, morale mean), `defend` (0.8; terrain advantage, enemy visible), `hold` (0.4), `retreat` (1.2; strength ratio falling at 0.35, casualties rising at 0.35).

```json5
// mymod/content/ai/actions/cautious.json5 — a regiment set that falls back earlier than the flagship's
{
  id: "mymod:cautious_regiment",
  $from: "rome:regiment_default",
  actions: { $append: [
    { name: "fall_back_early", kind: "fall_back", base: 1.4,
      considerations: [ { input: "own_morale", curve: { type: "logistic", k: -12, mid: 0.5 } } ] },
  ] },
}
// mymod/content/ai/profiles/raider.json5
{ id: "mymod:tribal_raider", $from: "rome:default_ai", aggression: 0.9, reserve_fraction: 0.05,
  action_sets: ["rome:army_default", "mymod:cautious_regiment"] }
```

### 4.9 Engine rule tunables — `content/rules/`

Each file is one object of named tunables for one system. The Simulation Spec owns the names and defaults (§15.1); this SDK only fixes the mechanism: a later mod's `rules/morale.json5` merges over earlier ones field by field. `il_cli describe rules` lists every tunable with the value in force, its unit (the schema's `x-unit`) and the rules that read it (T4-011). Example:

```json5
// mymod/content/rules/morale.json5
{
  // Routing allies frighten neighbours more strongly in our mod.
  rout_shock: 6.0,
  rout_shock_radius: 45.0,
}
```

**Files a game needs only when it uses them** (decisions of 2026-12-13; T5-010). Eight files are required of every game: `movement`, `formation`, `combat`, `morale`, `fatigue`, `general`, `visibility`, `battle_flow`. Three more are required by what the game contains, so that a game of battles carries no campaign numbers and there is still no value the engine supplies in silence:

- `campaign.json5` and `diplomacy.json5` are required exactly when the loaded content has a campaign map (§4.15).
- `weather.json5` is required when the loaded content has a campaign map (the campaign draws each battle's weather by season). A game without the file fights in clear weather, and a battle setup that names `rain` or `fog` in it is refused, with a message that names the file to add. A battle map's `weather_allowed` asks for nothing.

A file that is present is checked in full whether or not anything requires it, and is part of the content hash; one that is absent is not, so adding the campaign kinds to the engine moved no existing game's hash.

### 4.10 Locale — `locale/<lang>.json5`

See §7.

### 4.11 Input bindings — `content/input/bindings.json5`

One merged object `{ bindings: [ { action, keys } ] }` (schema `input-bindings.schema.json`); a later mod's entry for an action replaces the earlier one's key list, so a mod rebinds one action by listing only that action. The file is optional (T5-055, the owner's decision of 2026-12-17): the engine ships the default bindings of every action (`crates/il_data/engine/input/bindings.json5`, compiled in; `il_cli describe interface` prints them) and loads them before any game's file, so a game has this file only to change keys, and an action the engine gains later works in every game made before it. An entry with no keys (`keys: []`) leaves an action unbound. Unknown actions and unparsable chords are reported at load and skipped; the rest of the file still applies.

Chord syntax: `[Ctrl+][Shift+][Alt+]Key`. Modifiers match exactly (`W` does not fire while Shift is held, so `W` and `Shift+W` are distinct). `Key` is one of:

- a letter `A`..`Z` or digit `0`..`9` (physical keys: `W` is the key at W on a QWERTY layout);
- a winit `KeyCode` name: `ArrowUp/Down/Left/Right`, `Equal`, `Minus`, `Space`, `Escape`, `Enter`, `Tab`, `Backspace`, `Delete`, `Insert`, `Home`, `End`, `PageUp`, `PageDown`, `F1`..`F12`, `Numpad0`..`Numpad9`, `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply`, `NumpadDivide`, `NumpadDecimal`, `NumpadEnter`, `Backquote`, `Comma`, `Period`, `Slash`, `Backslash`, `BracketLeft`, `BracketRight`, `Semicolon`, `Quote`, `CapsLock`;
- a mouse token: `LeftClick`, `RightClick`, `MiddleClick`, `DoubleLeftClick`, `DoubleRightClick`, `DoubleMiddleClick`, `LeftDrag`, `RightDrag`, `MiddleDrag`, `MouseWheelUp`, `MouseWheelDown`;
- nothing: a chord of modifiers only (`Alt`) is active while they are held (used by `order_flip_facing`).

Actions: `camera_pan_up/down/left/right`, `camera_rotate_left/right`, `camera_zoom_in/out`, `camera_drag`, `select`, `select_add`, `box_select`, `box_select_add`, `select_type`, `select_all`, `group_set_0`..`group_set_9`, `group_recall_0`..`group_recall_9`, `order_move` (a right click on the ground moves, on a visible enemy regiment attacks it, T2-090), `order_drag_formation`, `order_flip_facing`, `order_halt`, `order_attack_move` (arms the cursor: the next `select` click on the ground attack-moves; Escape or a right click cancels), `order_withdraw`, `toggle_run`, `toggle_fire` (T2-030), `formation_1`..`formation_9` (the unit type's n-th formation template), `ability_1`..`ability_9` (the selection's ability slots, T2-050), `confirm_deployment` (T2-070), `pause`, `speed_up`, `speed_down`, `pause_menu` (opens the pause menu: resume, surrender, settings, quit, and in a campaign save and load; it replaced `quit_to_menu` in T2-090), `quick_save`, `quick_load` (the quick save and its load: a battle's, T2-101; on the campaign map and in a battle of a campaign the campaign's, T5-041), on the campaign map `end_turn` and `next_army` (T5-051; the pointer there is `select` and `order_move`, the camera the battle's) and `campaign_diplomacy`, `campaign_research`, `campaign_overview` (T5-053: each opens its screen and closes it again; F1, F2, F3 by default, which the battle's `formation_1`..`3` also use), the map editor's `editor_paint`, `editor_alt`, `editor_undo`, `editor_redo`, `editor_brush_grow`, `editor_brush_shrink` (T3-060), and in developer builds `toggle_profiler`, `debug_nav_grid`, `debug_slots`, `debug_paths`, `debug_anchors`, `debug_spatial`, `debug_morale`, `debug_flow`, `debug_los`, `debug_ai`.

---

### 4.12 Group formations, zone types and sprite sets — `content/group_formations/`, `content/zones/`, `content/sprites/`

Three Phase 1 kinds without a section of their own; their schemas are the reference.

- **Group formations** (`group-formation.schema.json`, Simulation Spec SIM-FORM-040..042): `id`, `name_key`, `kind` (`battle_line`, `double_line`, `echelon_left`, `echelon_right`, `refused_left`, `refused_right`; `custom` is reserved), optional `gap` (m between regiments, else `formation.group_gap`), `skirmishers_forward`, `cavalry_flanks`, `lines`. The game ships `rome:battle_line` and the other five in `game/content/group_formations/standard.json5`; the UI's multi-regiment drag uses the first `battle_line` template in the registry.
- **Zone types** (`zone-type.schema.json`, Simulation Spec §5.4): `id`, `name_key`, `move_mult`, `move_cost` (≥ 1.0), `colour` (terrain palette) required; optional `passable` (default true), `crossing` (a river cell under a crossing zone is passable: fords and bridges are zone polygons over the river), `los_mult`, `conceal`, `fatigue_mult`, `defence_mult` (melee defence of a soldier standing in the zone) and `ford` (Simulation Spec SIM-CMBT-016), `charge_mult` (ground that hinders a charge, T4-071: the charge bonus of an attack made from the zone or into it is multiplied by the lesser `charge_mult` of the attacker's zone and its target's; default 1, and 0 makes a mire in which cavalry and chariots strike with their bare stats, SIM-CMBT-019), `formation_integrity_mult` (reserved: loaded and hashed, read by no rule yet, so it changes no battle; SAD T-23). Maps reference zone types by Content ID in `base_zone` and `zones[].type`; the game ships `rome:open|road|forest|marsh|rock|ford|bridge`.
- **Sprite sets** (`sprite-set.schema.json`, TDD §10): `id`, `atlas` (PNG path under `assets_root`), `frame_w`, `frame_h`, `facings` (rows, 8), `columns`, `origin` (ground point in frame pixels), `anims` (name → columns and rate). Optional since T4-044: `mask` (the team mask, an 8-bit grey PNG the size of the sheet: white pixels take the side's colour in full, black ones keep the sheet's own colours; without it the whole sheet is multiplied by the side's colour), `icon` (a PNG the battle UI shows on the cards of regiments of a unit with this set; without it a card is text) and `icon_mask` (the icon's own mask). The states the engine plays are `idle` and `walk` always, `attack` for a soldier in melee when the set has it, and the last frame of `die` for the fallen when the set has it; a set without them plays `idle` and dims the fallen. A side's colour is its faction's `colour_primary` (§4.3); when two sides would be hard to tell apart (two armies of one faction) the later takes its `colour_secondary`, then a colour of a fixed palette. Units reference them through `sprite_set`; `il_cli assets gen` draws a sheet, its mask, its icon and this file from a sprite recipe (§4.17), and the flagship has one per unit (T4-041). The block sheet (T3-031): a sprite set whose id item is `sprites_blocks` (any namespace; the flagship's is `rome:sprites_blocks`, one 64 × 64 frame) is the one the renderer stretches over each regiment's rank block at the far zoom tier, its top rows landing on the block's front edge; `genart` writes the placeholder. Content without one draws every soldier at far zoom instead.

### 4.13 Scenario files — a `BattleSetup` on disk

A scenario file (`tests/scenarios/*.json5`, `il_cli run`, `il_cli autoresolve`, the main menu's scenario list; REQ-SIM-063, Simulation Spec SIM-FLOW-019) is a `BattleSetup` object with an optional `commands` list; band files add a `bands` block (§15.3 of the Simulation Spec), and a band file may name the scenario it is about (`scenario: "<file>"`, relative to itself, T5-081) in place of repeating it: the named file's fields are taken but its `bands` block, and a field the band file writes replaces the named one whole. Regiment ids are the 0-based spawn order across sides (side 0's regiments first), not the file's `id` fields. The main menu's custom battle builder (T2-091) writes such a file into the scenario folder on Save: the setup it built (no positions, so the battle opens in Deployment; engine sides as player 255) with an empty `commands` list, as pretty-printed JSON, which is valid JSON5.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `map_id` | id | required | Map Content ID |
| `seed` | i | required | RNG seed |
| `weather`, `time_of_day` | enum, i | `clear`, 12 | `weather` (`clear`, `rain`, `fog`) sets the battle's sight, ranged scatter and fatigue from `rules/weather.json5` (SIM-WTH-001..003, T5-030); a campaign battle takes its season's. `time_of_day` is carried and read by nothing yet |
| `time_limit_ticks` | i | 48000 | Battle timer (SIM-FLOW-012) |
| `reveal_deployment` | bool | false | Full visibility during the deployment (SIM-VIS-006) |
| `victory.timeout_winner` | i | | The side that wins on the timer; without it the rules policy decides (SIM-FLOW-013) |
| `sides[].faction`, `player` | id, i | required | Owner player id; 255 is the engine AI, which decides for the side at Stage 1 (T2-080) |
| `sides[].ai_profile` | id | the faction's | The AI profile the engine decides with for this side (§4.8, T2-080) |
| `sides[].deployment_zone` | i | 0 | Index of the map's deployment polygon |
| `sides[].general` | object | required | `{ unit_type, rank (1; 0 is a captain, as a campaign's garrison has), name_key, bodyguard (the first regiment's id) }` |
| `sides[].regiments[]` | object | required | `{ id, unit_type, count, experience (0), fatigue (0), formation (the unit's first), position, facing_deg, ranks (the template's `default_ranks`), morale_mod (0) }`; `morale_mod` is added to the regiment's starting morale before its experience counts (T5-030, SIM-MOR-001: the campaign's debt, SIM-CAMP-021); `ranks` is the depth the regiment spawns in (T5-086: 24 soldiers with `ranks: 2` in a line stand twelve files wide), clamped to the template's `min_ranks` and `max_ranks` as an order's is, so a scenario needs no formation template of its own to start wide or deep; a `position` pre-deploys the regiment (a fully placed side starts confirmed, a fully placed battle starts in the Battle phase), otherwise it is auto-placed at the zone centre and awaits `Deploy`. **Mixed regiments** (T3-002, SIM-FORM-012): `units: [{ unit_type, count, experience (0) }]` lists the unit groups in order (front to back without role zones; a unit type may repeat) and replaces `unit_type`, `count` and `experience`; a regiment gives one form or the other, never both. The composition is laid out by the template's `role_zones` (SIM-FORM-013) and reported per group in `RegimentResult.units` (SIM-FORM-015). Built in T3-040: the flagship's `rome:cohort` template (skirmishers in rank 1, infantry in ranks 2 to 8) is in the hastati's and velites' `formations`, and `tests/scenarios/mixed_cohort.json5` shows the form; a composition whose groups share no formation takes the first group's list with a warning `il_cli run` prints and the app lists in its event panel. |
| *campaign bands* | | | A campaign band file is a file of its own, not a scenario: `<game>/campaign_bands/*.json5` names a `campaign` map and carries a `bands` block of `seeds`, `seed_base`, `turns`, optional `mods` and `assertions` over the campaign the engine plays alone (`alive_at`, `value_at`, `happens_by`, `not_before`, `no_rejected_commands`; Simulation Spec §15.3.1). `docs/schemas/campaign-bands.schema.json` describes it, `il_cli campaign bands` runs it and `il_cli sweep` takes it in a scenario's place (T5-031). |
| *schema* | | | `docs/schemas/scenario.schema.json` describes the whole file, band block included; `tests/tests/content.rs` validates every file under `tests/scenarios/` against it on every push (T3-002) |
| `sides[].reinforcements[]` | object | `[]` | `{ arrival_tick (since the Battle phase began), edge ("north" … as the map lists for the zone), regiments }` (SIM-FLOW-016) |
| `lint_allow` | [object] | `[]` | `{ code, reason }`: a scenario warning of `il_cli validate` (`scenario.*`, Agent Interface Spec §5.5) this file means to raise, with the reason in writing; the findings of that code become one note. Never read by the simulation (T5-084) |
| `determinism` | object | none | `{ ticks, snapshot_at }`: how far `tests/tests/determinism.rs` runs the file and where it restores (default 10,000 / 5,000; `perf_10k.json5` uses 800 / 400; T2-111) |
| `commands[]` | object | `[]` | `{ tick, player, seq, kind }`, `kind` an externally tagged `CommandKind` (`{ Move: {...} }`, `"ConfirmDeployment"`), applied at Stage 0 of `tick`; `il_cli autoresolve` drops the commands of players it hands to the engine (default all, `--ai`) |

### 4.14 Sound sets — `content/sounds/`

Schema: [`schemas/sound-set.schema.json`](schemas/sound-set.schema.json). Satisfies REQ-AUD-001, REQ-AUD-002 (TDD §12, T2-100). Audio only: never read by the simulation, so it is not part of the content hash and a mod that only changes sounds keeps replays and saves compatible.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | id | required | |
| `events` | object | required | One entry per event the router voices; a missing key is silent. Keys: `charge`, `cavalry_charge`, `clash`, `volley`, `arrow_hit`, `death`, `cavalry_death`, `rout`, `rally`, `shatter`, `general_died`, `ability`, `phase`, `victory`, `defeat` |
| `events.*.samples` | [path] | required | WAV files under `assets_root`; the variant played is `(tick + id) mod n` |
| `events.*.min_interval_ms` | i | 100 | A second play of the same event closer than this (or in the same frame) is dropped |
| `events.*.max_voices` | i | 4 | Concurrent plays of the event |
| `events.*.gain` | f | 1.0 | Linear gain of every play |
| `roar.sample` | path | required | A seamless loop: the battle roar heard from afar |
| `roar.ref_engaged` | i | required | Engaged soldiers at which the roar is at full gain |
| `zoom.far` / `zoom.near` | f | required | Camera pixels per metre: at or below `far` only the roar plays, at or above `near` the individual effects are at full gain (`far` < `near`; the default camera zoom is 12, the limits 2 and 96) |
| `max_voices` | i | 24 | Concurrent plays over every event |
| `cull_pad_m` | f | 40 | A placed event this far outside the visible field still plays |

The flagship ships `rome:battle` (`game/content/sounds/battle.json5`) with eighteen samples under `game/assets/sounds/`, which `il_cli assets gen game` renders from the sound recipes under `game/assets_src/sounds/` (§4.17, T4-042); every faction names it through `sound_set`. Units override `charge` and `death` for themselves through their `sounds` field (§4.1): `persia:cavalry` points at the hoof and horse samples. Missing files are warnings at battle start, not load errors.

### 4.15 Campaign maps — `content/campaign/`

Schema: [`schemas/campaign-map.schema.json`](schemas/campaign-map.schema.json). Satisfies REQ-CAMP-010 (Simulation Spec SIM-CAMP-010, 011, 013; TDD §9 `CampaignStart`; specified in T5-001, loaded from T5-010). A campaign map is the board a campaign is played on and the state it starts from: the provinces with their outlines, settlements and goods, the edges of the province graph, and a `start` block. `il_cli campaign map apply` writes this file from a campaign map script (Agent Interface Spec §8, T5-013), and it may be written by hand; this section describes the file.

Coordinates are **map units**, nominally kilometres, from the map's south-west corner: x east, y north, as a battle map's metres run. What no province's outline covers is sea.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id`, `name_key` | id, key | required | |
| `size` | `{ w, h }` | required | The extent in map units; every outline lies inside it |
| `goods[]` | object | `[]` | `{ kind, name_key }`: the goods this map's provinces may hold, each named once (`grain`, `iron`). Goods are names with a value, not a content kind |
| `provinces[]` | object | required | 2 to 500, in the order that numbers them in the simulation |
| `provinces[].id` | string | required | Lower-case letters, digits and `_`; unique within the map. Commands, edges and the start block name a province by it |
| `provinces[].name_key` | key | required | |
| `provinces[].polygon` | [[x, y]] | required | One closed outline; outlines of two provinces do not overlap |
| `provinces[].terrain` | tag | required | A terrain tag (`plains`, `hills`, `forest`, `river`…): a battle here is fought on a battle map whose `campaign_terrain_tags` holds it (SIM-CAMP-013) |
| `provinces[].resources[]` | object | `[]` | `{ kind, value }`: a good of the map's `goods` and the gold a turn it is worth (SIM-CAMP-020) |
| `provinces[].settlement` | object | required | `{ tier (1..3), name_key, at: [x, y], buildings ([]) }`: the province's one settlement. `tier` caps how far a building chain goes here (§4.6) and sizes its garrison (SIM-CAMP-015); `at` is where it stands and where its armies are drawn; `buildings` stand at the start |
| `provinces[].population` | i | required | People at the start |
| `provinces[].neighbours[]` | object | required | `{ province, cost, kind, road (false) }`: an edge of the province graph. `kind` is `land`, `river_crossing`, `mountain_pass` or `sea`; `cost` is the movement points the edge takes on a road, before the multipliers of its kind and of having no road (SIM-CAMP-011): for a land edge the distance between the two settlements |
| `start.turn`, `start.year` | i | 0, required | Turn 0 is the first season of `year` (negative before the common era) |
| `start.rebels` | id | required | The faction that owns every province no entry of `start.factions` lists, and that rebellions fight for: at war with all, no treaties, never the winner |
| `start.factions[]` | object | required | `{ faction, provinces, treasury, armies ([]) }`, in the order that numbers the factions in the simulation |
| `start.factions[].armies[]` | object | `[]` | `{ province, general, general_rank (1), general_name_key, regiments: [{ unit_type, count (the unit's `regiment_size`), experience (0) }] }`; the general rides with the first regiment |
| `start.relations[]` | object | `[]` | `{ a, b, state: war \| trade \| alliance }`: what is not peace at turn 0 |

**A sea edge is an edge.** Two coastal provinces that share no border may be joined by an edge of kind `sea`, with the cost its author writes. An army crosses it as it crosses any edge, and lands into a field battle if a hostile army or the garrison is there; there are no fleets (decision of 2026-12-13). Trade routes run over the same edges (SIM-CAMP-020). Two provinces are *next to* each other, for what a faction sees (SIM-CAMP-004) as for movement, when an edge of any kind joins them.

**Made from a script** (T5-013, Agent Interface Spec §8.8). The file need not be written by hand: `il_cli campaign map apply <script> --out <game dir>` makes it from a campaign map script, `maps_src/campaign/<name>.json5`, which names the land and a site for each province and leaves the outlines, the neighbours and the edge costs to the tool. `docs/schemas/examples/campaign-map-script.island.json5` is a worked script and `campaign-map.island.json5` the map it makes; `il_cli campaign map check` and `campaign map plot` take a script or the Content ID of a map of the content.

**What the loader checks** (as built, T5-010), each a diagnostic with its position: `campaign.bad_graph` for the first group below, `campaign.bad_geometry` for the second, `campaign.no_battle_map` for the terrain tags, `campaign.bad_start` for the start block, `campaign.missing_rules` for the rules files and `campaign.no_ai` for a faction of the start whose AI profile lacks the `campaign` block or a campaign action set (§4.8; T5-026); a good the map does not name is `content.inconsistent` and an unknown faction, unit type or building `content.unknown_reference`. Whether two outlines overlap is not checked at load: `il_cli campaign map check` does (`campaign.overlap`, a warning).

- Province ids are unique; every edge names a province of the map, never its own; an edge is written on both of its provinces with the same `cost`, `kind` and `road`; a `sea` edge has no road. Every province can be reached from every other.
- A settlement's `at` lies inside its province's outline; outlines lie inside `size`.
- Every `resources[].kind` is one of the map's `goods`, each named once.
- Every `terrain` tag is carried by at least one loaded battle map that has no `settlement_tier_*` tag and lists a reinforcement edge for both sides (SIM-CAMP-013, SIM-FLOW-016). No map with a `settlement_tier_*` tag is asked for in Phase 5: an assault is a field battle until sieges (Phase 6).
- In `start`: every faction, unit type and building exists; a faction is listed once and is not the rebels; every province named exists and is owned by one faction; an army stands in a province of its own faction; its `general` is of category `general` and its regiments' unit types are among the faction's `units`; a settlement's starting buildings hold at most one of a chain and none above the settlement's tier.
- The game ships `content/rules/campaign.json5`, `diplomacy.json5` and `weather.json5` (§4.9): a campaign map is what makes them required.

**The start block is authoritative.** A faction's own `starting_provinces` (§4.3) is read only for a faction the block leaves out, which then joins after the listed ones with those provinces, no army and the treasury of the rules' `default_treasury`. A mod that adds a faction to an existing map therefore need not override the map.

Worked example (`docs/schemas/examples/campaign-map.two_shores.json5`, which `tests/tests/content.rs` holds to the schema): two shores of two provinces each, a river between the western pair, a sea edge between the southern ports. Rome holds the west and Greece one province of the east; `naxos`, which no faction lists, begins with the rebels.

```json5
{
  id: "rome:two_shores",
  name_key: "rome.campaign.two_shores.name",
  size: { w: 400, h: 300 },
  goods: [
    { kind: "grain", name_key: "rome.goods.grain" },
    { kind: "marble", name_key: "rome.goods.marble" },
  ],
  provinces: [
    {
      id: "ostia",
      name_key: "rome.provinces.ostia.name",
      polygon: [[20, 20], [160, 20], [160, 150], [20, 150]],
      terrain: "plains",
      resources: [{ kind: "grain", value: 40 }],
      settlement: { tier: 2, name_key: "rome.settlements.ostia.name", at: [90, 80], buildings: ["rome:barracks_1"] },
      population: 12000,
      neighbours: [
        { province: "veii", cost: 140, kind: "river_crossing", road: true },
        { province: "delos", cost: 400, kind: "sea" },
      ],
    },
    {
      id: "veii",
      name_key: "rome.provinces.veii.name",
      polygon: [[20, 150], [160, 150], [160, 280], [20, 280]],
      terrain: "hills",
      settlement: { tier: 1, name_key: "rome.settlements.veii.name", at: [90, 220] },
      population: 5000,
      neighbours: [
        { province: "ostia", cost: 140, kind: "river_crossing", road: true },
      ],
    },
    {
      id: "delos",
      name_key: "rome.provinces.delos.name",
      polygon: [[260, 20], [380, 20], [380, 150], [260, 150]],
      terrain: "plains",
      resources: [{ kind: "marble", value: 60 }],
      settlement: { tier: 2, name_key: "rome.settlements.delos.name", at: [320, 80] },
      population: 9000,
      neighbours: [
        { province: "naxos", cost: 140, kind: "land" },
        { province: "ostia", cost: 400, kind: "sea" },
      ],
    },
    {
      id: "naxos",
      name_key: "rome.provinces.naxos.name",
      polygon: [[260, 150], [380, 150], [380, 280], [260, 280]],
      terrain: "forest",
      settlement: { tier: 1, name_key: "rome.settlements.naxos.name", at: [320, 220] },
      population: 4000,
      neighbours: [
        { province: "delos", cost: 140, kind: "land" },
      ],
    },
  ],
  start: {
    year: -280,
    rebels: "rome:rebels",
    factions: [
      {
        faction: "rome:rome",
        provinces: ["ostia", "veii"],
        treasury: 2000,
        armies: [
          {
            province: "ostia",
            general: "rome:general",
            regiments: [
              { unit_type: "rome:hastati" },
              { unit_type: "rome:hastati", experience: 1 },
              { unit_type: "rome:velites", count: 80 },
            ],
          },
        ],
      },
      {
        faction: "greece:greece",
        provinces: ["delos"],
        treasury: 1500,
        armies: [
          { province: "delos", general: "greece:general", regiments: [{ unit_type: "greece:hoplite" }] },
        ],
      },
    ],
    relations: [
      { a: "rome:rome", b: "greece:greece", state: "trade" },
    ],
  },
}
```

### 4.16 Music sets — `content/music/`

Schema: [`schemas/music-set.schema.json`](schemas/music-set.schema.json). Satisfies REQ-AUD-004 (TDD §12 `MusicState`; specified in T5-002, loaded from T5-010, played from T5-060). Audio only, like a sound set: never read by the simulation, not part of the content hash.

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | id | required | |
| `states` | object | required | A list of tracks for each of `menu`, `campaign`, `battle_calm`, `battle_fight`, `victory`, `defeat`: WAV paths under `assets_root` (by convention `music/`). A state left out is silence |
| `crossfade_ms` | i | 2000 | The fade between two states' tracks |
| `fight_on` / `fight_off` | i | 200 / 50 | Engaged soldiers at which a battle's music turns to `battle_fight`, and at or below which it may turn back |
| `calm_hold_ms` | i | 8000 | How long the count must stay at or below `fight_off` before it does |
| `gain` | f | 1.0 | Linear gain of the set |

A state's tracks play in the order written and then again from the first; nothing is drawn at random, so a scripted run's sound log is the same every time. A faction names its set through `music_set` (§4.3); the player hears their own faction's, or the first set by Content ID when the faction names none, and a game with no music set is silent. A state with one track loops it; with several, each plays its length and the next fades in, and a state counts the tracks it has started, so coming back to the campaign map takes the list's next. Tracks are rendered from music recipes by `il_cli assets gen` (§4.17, T5-060) or brought in as WAV files (`il_cli assets import <wav> --game <dir> --music <name>`, then `assets pack`). A missing file is not a load error: it is one `audio:` warning when the application starts and silence where it would have played, and `il_cli assets lint` reports it as `asset.sample_missing`. The flagship's set is `rome:score` (`game/content/music/default.json5`): six tracks, one for each state, shared by every power.

```json5
{
  id: "rome:score",
  states: {
    campaign: ["music/campaign_1.wav", "music/campaign_2.wav"],
    battle_calm: ["music/battle_calm.wav"],
    battle_fight: ["music/battle_fight.wav"],
    victory: ["music/victory.wav"],
    defeat: ["music/defeat.wav"],
  },
  crossfade_ms: 2500,
  fight_on: 200,
  fight_off: 50,
  calm_hold_ms: 8000,
}
```

### 4.17 Asset sources and recipes — `assets_src/`

Not content: nothing here is loaded by the engine or counted in the content hash. `assets_src/` holds what the files under `assets/` and the sprite sets under `content/sprites/` are *made from* (Agent Interface Spec §8, REQ-AGT-030, 031; specified in T4-004, built in T4-040..042). A mod may ship its sprites and sounds without sources, as files made in any tool; it ships sources when it wants them remade by a command, checked by the lints, and the same bytes on every machine.

| Source | Schema | Makes | Command |
|---|---|---|---|
| `assets_src/sprites/<name>.json5`, a sprite recipe | [`schemas/sprite-recipe.schema.json`](schemas/sprite-recipe.schema.json) | `content/sprites/<name>.json5` (§4.12), the sheet at `atlas` (default `assets/sprites/<name>.png`), `<name>.mask.png` beside it, `assets/sprites/icons/<name>.png` | `il_cli assets gen` (drawn kinds), `il_cli assets pack` (kind `frames`) |
| `assets_src/sprites/<name>/`, the frames of a `frames` recipe | the recipe's `frames` | the same | `il_cli assets pack` |
| `assets_src/sounds/<name>.json5`, a sound recipe | [`schemas/sound-recipe.schema.json`](schemas/sound-recipe.schema.json) | `assets/sounds/<name>.wav`, or `<name>_1.wav` … with `variations` | `il_cli assets gen` |
| `assets_src/sounds/<name>.wav`, a sample from outside | the engine's sample format | `assets/sounds/<name>.wav` | `il_cli assets pack` |
| `assets_src/music/<name>.json5`, a music recipe (T5-060) | [`schemas/music-recipe.schema.json`](schemas/music-recipe.schema.json) | `assets/music/<name>.wav`, a loop | `il_cli assets gen` |
| `assets_src/music/<name>.wav`, music from outside | the engine's sample format | `assets/music/<name>.wav` | `il_cli assets pack` |

Every number in a recipe is an integer (pixels, centimetres, milliseconds, hertz, per cent, per mille), and the generators compute in integers, so the same recipe gives the same bytes everywhere.

**Sprite recipe.**

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | id | required | The sprite set made |
| `kind` | enum | required | `figure` (a soldier on foot), `mounted` (a rider on a mount), `vehicle` (a chariot with its team and crew), `blocks` (the far tier's block), `emblem` (a faction's device), `frames` (frames from outside) |
| `comment` | [string] | one line naming the recipe | `//` lines at the top of the sprite set file |
| `atlas` | path | `sprites/<name>.png` | Where the sheet is written, under `assets/` |
| `frame`, `origin` | [i, i] | by kind: figure 96 x 96 and [48, 78], mounted 128 x 128 and [64, 104], vehicle 160 x 144 and [80, 104], blocks and emblem 64 x 64 and [0, 0] | Frame size in pixels and the pixel that sits on the ground position; required for `frames` |
| `palette` | object | `{}` | Named colours, `#rrggbb`. `team` is reserved: the side's colour |
| `outline` | colour or `false` | `#1a1410` | The dark line around a drawn figure |
| `figure` | object | | Kind `figure`: `height_cm` (170), `build` (`slim`, `medium`, `heavy`), `body { skin, hair }`, `clothing { tunic, legs }`, `armour { kind: linen \| mail \| scale \| plate, colour, greaves }`, `helmet { shape: cap \| conical \| crested \| plumed \| hood, colour, crest }`, `shield { shape: round \| oval \| scutum \| crescent \| kite, colour, rim, boss }`, `weapon { kind: sword \| spear \| pike \| javelin \| axe \| club \| bow \| sling \| lance, length_cm, colour, shaft }`, `cloak { colour }`. Only `body` is required |
| `mount`, `rider` | object | | Kind `mounted`: `mount { kind: horse, coat, mane, trappings }` and a figure as `rider` |
| `vehicle` | object | | Kind `vehicle`: `{ kind: chariot, body, trim, wheels, team: { count, mount }, crew: [figure] }` |
| `blocks` | object | greys | Kind `blocks`: `{ body, band, edge }` |
| `emblem` | object | | Kind `emblem`: `{ field: { shape, colour, rim }, charges: [{ device, colour, size_pct }] }` |
| `frames` | object | | Kind `frames`: `{ layout: files \| grid, facings: 8 \| 1 }` (Agent Interface Spec §8.5) |
| `anims` | object | required | State → `{ frames, fps }`. Drawn kinds: `idle`, `walk`, `attack`, `die`. Columns of the sheet in that order |
| `icon` | object | none | `{ size }` (48): also write a card icon |
| `lint_allow` | [object] | `[]` | `{ code, reason }`: a perceptual lint this recipe may fail, with the reason in writing |

A colour is a palette name or `#rrggbb`. Give `team` to something large (the tunic, the shield's face): those pixels are drawn pale and marked in the mask sheet, and the renderer tints them with the side's colour, the faction's `colour_primary` (§4.3) unless both sides would look alike. The eight rows of a sheet are the facings counter-clockwise from east: `e`, `ne`, `n`, `nw`, `w`, `sw`, `s`, `se`.

```json5
// assets_src/sprites/hastati.json5
{
  id: "rome:sprites_hastati",
  kind: "figure",
  palette: { skin: "#c99a6b", linen: "#d9d2bd", bronze: "#b08d3e", iron: "#9aa0a8", wood: "#6b4a2b" },
  figure: {
    body: { skin: "skin", hair: "#3a2a1c" },
    clothing: { tunic: "team" },
    armour: { kind: "mail", colour: "iron", greaves: "bronze" },
    helmet: { shape: "plumed", colour: "bronze", crest: "team" },
    shield: { shape: "scutum", colour: "team", rim: "linen", boss: "bronze" },
    weapon: { kind: "sword", length_cm: 65, colour: "iron", shaft: "wood" },
  },
  anims: { idle: { frames: 1, fps: 1 }, walk: { frames: 4, fps: 8 }, attack: { frames: 3, fps: 10 }, die: { frames: 3, fps: 8 } },
  icon: { size: 48 },
}
```

**Sound recipe.**

| Field | Type | Default | Meaning |
|---|---|---|---|
| `name` | string | required | The file's stem under `assets/sounds/` |
| `variations` | i | 1 | Samples rendered, `<name>_1.wav` …; each has its own noise and its own draw of every layer's `vary` |
| `seed` | i | 0 | Seed of the noise and the variation |
| `length_ms` | i | required | Length of the sample |
| `loop`, `loop_fade_ms` | bool, i | false, 200 | A sample that wraps: its tail is crossfaded into its head |
| `peak` | i | 800 | The peak the summed layers are scaled to, per mille of full scale |
| `layers[].wave` | enum | required | `sine`, `triangle`, `saw`, `square`, `noise` |
| `layers[].freq_hz` | envelope | required for a tone | Pitch over time |
| `layers[].level` | envelope | required | Loudness over time, per mille |
| `layers[].filter` | object | none | `{ kind: lowpass \| highpass, cutoff_hz: envelope }` |
| `layers[].offset_ms` | i | 0 | When the layer starts |
| `layers[].vary` | object | none | `{ pitch_pct, level_pct, offset_ms }`: how far a variation may stray |
| `lint_allow` | [object] | `[]` | As for sprites |

An envelope is one integer, or breakpoints `[[ms, value], …]` joined by straight lines. A sound set (§4.14) names the files a recipe makes; the set itself is written by hand, since its intervals, voices and gains follow from nothing in the samples.

**Music recipe** (T5-060; Agent Interface Spec §8.9).

| Field | Type | Default | Meaning |
|---|---|---|---|
| `name` | string | required | The file's stem under `assets/music/`; the recipe file's own name |
| `seed` | i | 0 | Seed of the noise in the instruments |
| `bpm` | i | required | The tempo, 30 to 240 beats a minute |
| `steps_per_beat` | i | 4 | Steps a beat is cut into; a note starts on a step and lasts whole steps |
| `root` | i | required | The pitch of degree 0, as a MIDI note number (57 is 220 Hz, 60 middle C) |
| `scale` | [i] | required | Semitones above the root, rising, the first 0: `[0, 2, 3, 5, 7, 9, 10]` is the Dorian mode |
| `peak` | i | 700 | The peak the piece is scaled to, per mille of full scale |
| `instruments.<name>.layers[]` | object | required | One to four layers: `wave`, `level` and `filter` as in a sound recipe, over the note's time, and either `ratio_pct` (100: a tone that follows the note, as a percentage of its pitch) or `freq_hz` (a tone of its own, a drum) |
| `instruments.<name>.gain` | i | 1000 | The instrument's level in the mix, per mille |
| `instruments.<name>.release_ms` | i | 60 | After a note's length its level falls to nothing over this long |
| `patterns.<name>.beats` | i | required | How long the pattern is |
| `patterns.<name>.notes.<instrument>` | [[i]] | none | Notes, each `[step, degree, steps]` or `[step, degree, steps, level]`: where it starts, the degree of the scale (0 the root; in a scale of seven, 7 an octave up and -1 the degree under the root), how long it is held, its loudness per mille |
| `order` | [string] | required | The patterns in the order played; the piece lasts their beats together, 1 to 120 seconds |
| `lint_allow` | [object] | `[]` | As for sprites |

A piece is a loop: a note that rings past the end sounds on at the start, so the file wraps onto itself with no seam. A music set (§4.16) names the files; the set is written by hand, like a sound set.

**Lints.** `il_cli assets lint <game dir>` holds every sheet, every sample and every track of music the content names to the rules of Agent Interface Spec §8.6. Structural rules (a sheet that is there and of the size its sprite set says, eight facings, `idle` and `walk` present, no empty frame, the sample format, a named sample that is missing, a recipe the schema reads) cannot be waived. Perceptual rules (a soldier's contrast against every ground under every colour his side can take, his size at the zooms he is drawn at, facings that differ, units that differ, a figure cut by its frame, a sample's peak, loudness, length, silence, offset, a loop's seam) are errors that the recipe of the file may waive one by one in `lint_allow` with a written reason; a waived rule is reported with the severity `note` and its reason. A sample brought in from outside has no recipe and so no waiver: it is fixed in the tool that made it. The codes are the `asset.*` rows of §3.6 (T4-040).

## 5. Events and missions (Tier 2)

Satisfies REQ-MOD-012. Phase 7: **nothing in this section is built.**

Campaign events, missions, quests, triggers and scenario logic are game Rust. They live in the game's rules crate (`game/rules`, `games/<id>/rules`; Agent Interface Spec §4) and implement traits the engine defines in `il_sim_campaign`; the sketch of those traits is TDD §13. No scripting language is embedded (SAD ADR-018). Until T4-005 this section was the reference of a Lua API; that API is retired, was never built, and its text is in the repository's history.

What follows from that for whoever makes a game or a mod:

- **A mod is data.** A mod that is not a game carries no code and cannot add an event handler. What it can change about events and missions is the content the game's rules read: mission texts through locale keys (§7), rewards and thresholds wherever the game exposes them as content.
- **A game may carry code.** Its rules crate reacts to campaign events (turn start and end, a battle requested and resolved, a province captured, a faction destroyed, a treaty signed, a war declared, a technology researched, a building completed, an army created, a general's death), reads the campaign through a read-only view, and changes it only by issuing campaign Commands, so replays and the state hash cover everything it does. It offers, completes and fails missions and sends localised notices. Its own state is written into the campaign save (§8, TDD §14 `rules_state`).
- **Rules code is simulation code.** It is deterministic by the same checklist as the engine's (TDD §18): no clock, no file access, no unseeded randomness, no order taken from a hash map. It never runs inside the battle tick; battle behaviour is data plus engine Rust, and a game that needs a new battle mechanic changes the engine under the guard (§1.2).
- **Today.** No trait exists yet, `game/rules` is an empty crate, and `il_cli new game` scaffolds data-only games (T4-012). The task that adds the first trait also adds the registry that hands a rules crate to `il_cli` and `il_app`, the manifest field that names the crate, and the scaffold's `--rules` (Agent Interface Spec §4).

---

## 6. Editors

**Headless first (REQ-AGT-032, PRD v0.3).** Everything an editor does is done first by a file or a command, because the engine's primary user has no window. A unit or a formation is its JSON5 file (§4) checked by `il_cli validate`. A map is a map script that `il_cli map apply` turns, without a window, into the files the map editor's Save writes: every tool of §6.1 is one of its operations (§6.3, arriving with T4-004 and T4-043; until then `il_cli genmap` writes the generated maps).

The editors below are the second way in, for a person. They are engine features (`il_editor`, SAD §5) that read the loaded registries and write JSON5 into a target mod folder chosen by the user, never into `game/` unless the user explicitly selects it. The map editor (§6.1) is built and kept working; the unit and formation editors (§6.2) are Could, since their headless form is the content file itself.

### 6.1 Map editor (Phase 3, REQ-TOOL-004)

Tools:

| Tool | Writes |
|---|---|
| Terrain zone brush | `zones` polygons with a `type` from `open`, `forest`, `marsh`, `rock`, `road` or any mod zone type (REQ-SIM-041); a painted patch is saved as one polygon following the 2 m raster's cell edges exactly, a hole cut in by a zero-width slit, appended after the map's existing polygons |
| Height brush (raise, lower, smooth, flatten) | `heightmap` |
| River tool (polyline with width) plus ford and bridge polygons | `rivers[]`, `zones[]` of a `crossing: true` type such as `ford` or `bridge` (REQ-SIM-042) |
| Road tool | zones of type `road`: the polyline widened to the road's width (flat ends, mitred joins), placed before the first crossing polygon so a bridge or a ford stays on top |
| Settlement pieces (Phase 6 content, placeable but inert before then) | `structures[]`: `{ kind: "wall", polyline, hp, faction_side }` or `{ kind: "gate" \| "tower", at, hp, faction_side }` (the editor writes `hp: 1000`) |
| Siege points (inert before Phase 6) | `siege_points[]`: `{ kind: "ladder" \| "ram" \| "tower", at, facing }`, facing in degrees |
| Select | moves, inserts and deletes the vertices of every polygon, river, structure and siege point |
| Deployment zones (one polygon per side, plus reinforcement edges) | `deployment[]`, `reinforcement_edges[]` |
| Metadata panel | `id`, `name_key`, `size`, `campaign_terrain_tags`, `weather_allowed`, `base_zone` (a new size keeps the height cell and the samples that fit) |

The editor checks the map as it is edited (T3-063) and refuses to save while an error stands: a schema error (a polygon under three vertices, no deployment polygon, a bad id), a zone type or base zone that no loaded mod defines, or more than 254 zone polygons; Save also needs a target folder. It warns, and still saves, when a reinforcement edge's side has no deployment polygon or that polygon stays more than 40 m from the edge, when a new id's namespace is not one the target mod may define content in (its `id`; for the game also its declared `namespaces`, §3.5), and when a river has no ford or bridge over it. The `F5` nav preview shows impassable and costly cells and rings corridors narrower than 12 m.

The editor saves through the same writer `il_cli genmap` uses (`il_data::map_def::write_map`, T3-060): `content/maps/<item>.json5` plus `assets/maps/<item>.hgt` in the chosen mod folder, the source file's leading `//` comment lines kept, so a map opened and saved unchanged is byte-identical. A folder without `mod.json5` is refused.

Map JSON5 summary (full schema in TDD §6):

```json5
{
  id: "mymod:thracian_hills",
  name_key: "mymod.map.thracian_hills.name",
  size: { w: 2000, h: 1600 },                    // world units
  campaign_terrain_tags: ["hills", "forest"],    // campaign picks maps by tag
  weather_allowed: ["clear", "rain", "fog"],
  heightmap: { cell: 4, path: "maps/thracian_hills.hgt", scale: 0.01 }, // 16-bit little-endian raw under assets_root,
                                                                       // ceil(w/cell)+1 by ceil(h/cell)+1 samples row-major from y = 0, metres = raw * scale
  base_zone: "rome:open",                        // zone type of the ground outside every polygon
  zones: [                                       // later polygons override earlier ones
    { type: "rome:forest", polygon: [[100,100],[400,120],[380,300]] },
    // Fords and bridges are polygons of a zone type with `crossing: true` laid over a river.
    { type: "rome:ford", polygon: [[885,730],[915,730],[915,790],[885,790]] },
    { type: "rome:bridge", polygon: [[1496,830],[1504,830],[1504,870],[1496,870]] },
  ],
  rivers: [ { width: 12, points: [[0,800],[900,760],[2000,900]] } ],
  deployment: [ { side: 0, polygon: [...] }, { side: 1, polygon: [...] } ],
  reinforcement_edges: [ { side: 0, edge: "west" } ],

  // Reserved from Phase 1 (REQ-SIM-045). Optional, default empty; the editor and `genmap` always write them.
  structures: [],       // { kind: "wall" | "gate" | "tower", polyline | at, hp, faction_side }
  siege_points: [],     // { kind: "ladder" | "ram" | "tower", at, facing }
}
```

### 6.2 Unit editor and formation editor (Phase 7, REQ-TOOL-005)

- egui panels over the `UnitType` and `FormationTemplate` registries. Fields are edited with the same ranges the schemas enforce, so the editor cannot produce an invalid file.
- Saving writes a single content object per file to `<target mod>/content/units/<item_id>.json5` or `.../formations/<item_id>.json5`, with `$override: "merge"` and only the changed fields when editing another mod's item, or a complete object when creating a new id.
- The formation editor previews slot layout for a chosen soldier count and lets the user drag `custom_slots`.
- Both editors hot-reload their output (§9) so a change is visible in a running custom battle after the next tick.

---

### 6.3 Map scripts — `maps_src/` (T4-043)

A map script is a map as the list of editor operations that make it (Agent Interface Spec §8.4, REQ-AGT-032; [`schemas/map-script.schema.json`](schemas/map-script.schema.json)). It is how a map is made without a window: `il_cli map apply <script> --out <mod dir>` runs the operations through the code the editor's tools call and saves as the editor's Save does. The script is the source and the map file is made from it; change the script and apply it again.

```json5
// maps_src/river_valley.json5
{
  map: { new: { id: "mymod:river_valley", size: [1200, 900], height_cell: 4, base_zone: "rome:open" } },
  header: ["Made by `il_cli map apply maps_src/river_valley.json5`."],
  ops: [
    { op: "ridge", points: [[60, 620], [480, 640]], radius: 160, height: 18 },
    { op: "zone_paint", zone: "rome:forest", radius: 40, from: [80, 605], to: [460, 640], steps: 40 },
    { op: "river", width: 12, points: [[0, 430], [300, 470], [600, 450], [900, 420], [1200, 450]] },
    { op: "polygon", zone: "rome:bridge", points: [[596, 432], [604, 432], [604, 468], [596, 468]] },
    { op: "road", zone: "rome:road", width: 8, points: [[600, 0], [600, 900]] },
    { op: "deployment", side: 0, points: [[60, 30], [1140, 30], [1140, 180], [60, 180]] },
    { op: "deployment", side: 1, points: [[60, 720], [1140, 720], [1140, 870], [60, 870]] },
    { op: "meta", tags: ["river", "hills", "forest"] },
  ],
}
```

`map` is `{ new: { id, size, height_cell (4), base_zone } }`, the editor's New map form (a flat map with a deployment band and a reinforcement edge per side, side 0 south and side 1 north), or `{ open: "<map id>" }` to edit a map of the loaded content. `header` is the comment at the top of the map file. Coordinates are metres, x east and y north, from the south-west corner.

| `op` | Does what §6.1's tool does | Fields |
|---|---|---|
| `height` | Height brush | `mode` (`raise`, `lower`, `smooth`, `flatten`), `radius`, `strength`, `from`, `to` (left out: one dab on `from`, a click), `steps` (1), `dt` (0.1), `falloff` (`smooth`; `linear`, `constant`) |
| `zone_paint` | Zone brush | `zone`, `radius`, `from`, `to`, `steps`, `dt` |
| `river` | River | `width`, `points` (2 or more) |
| `road` | Road | `zone`, `width`, `points` (2 or more) |
| `polygon` | Polygon; a ford or a bridge over a river | `zone`, `points` (3 or more) |
| `deployment` | Deployment: replaces the side's zone | `side`, `points` (3 or more) |
| `edge` | A side's reinforcement edge | `side`, `edge` (`north`, `south`, `east`, `west`), `on` |
| `structure` | Settlement pieces (inert before Phase 6) | `kind` (`wall` with `points`; `gate`, `tower` with `at`), `side` |
| `siege_point` | Siege points (inert before Phase 6) | `kind` (`ladder`, `ram`, `tower`), `at`, `facing` (degrees) |
| `meta` | The metadata panel | any of `id`, `name_key`, `size`, `tags`, `weather`, `base_zone` |
| `move_vertex`, `insert_vertex`, `delete_vertex`, `delete` | Select | `feature: { kind: zone \| river \| deployment \| structure \| siege_point, index }`, `vertex`, `at` |
| `hill` | no tool: a round hill or hollow | `at`, `radius`, `height` (negative digs), `falloff` |
| `ridge` | no tool: a ridge or valley along a line | `points`, `radius`, `height`, `falloff` |
| `noise` | no tool: seeded rolling ground | `seed`, `amplitude`, `scale`, `octaves` (3), `area` (the whole map) |

A brush stroke is `steps` equal steps from `from` to `to` with a dab at each end and at every step between; a dab changes the ground by `strength` x `dt` at its centre. The same strokes made by hand in the editor give the same file, byte for byte. A point of a line, a polygon or a single place that lies outside the map is moved to its edge, as a click there is. The ground of a map is never below 0 m and a new map lies at 0, so a hollow, a valley or the downward half of `noise` needs the map raised first (a `hill` with `falloff: "constant"` and a radius larger than the map raises all of it).

`il_cli map check <map id or script>` prints the diagnostics of §6.1 (the `map.*` codes of §3.6) without saving, and exits 1 on an error, which is also what blocks `map apply` from writing, as it blocks the editor's Save; `--deny-warnings` makes a warning fail too, and `--target <mod dir>` adds the check of the map's namespace against the mod it would be saved into. A script that is not one (`map.script_invalid`: the schema refuses it) or an operation that cannot be applied (`map.script_op`: a zone type the content does not have, a feature index past the end of its list) exits 1 with the operation's number, name and line, and nothing is saved. `il_cli map plot <map id or script> --out <png>` draws the map with its zones, deployment zones, reinforcement edges and the nav preview (impassable cells, costly cells, corridors under 12 m) and writes a sidecar ([`schemas/map-plot.schema.json`](schemas/map-plot.schema.json)) that says where each feature is in the picture.

The flagship's `rome:valley_crossing` is made by `game/maps_src/valley_crossing.json5`, which is also the worked example `schemas/examples/map-script.valley_crossing.json5` (`tests/tests/map_script.rs` holds the two equal and the committed map to the script, byte for byte).

## 7. Localisation in mods

Satisfies REQ-LOC-001..004.

- Every user-visible string is a key (REQ-LOC-001). Keys are `modid.kind.item.field`, for example `mymod.unit.thracian_peltast.name`, `mymod.mission.unite_thrace.title`, `mymod.event.coastal_trade`. Engine keys use the `il.` prefix (`il.battle.deploy.confirm`).
- `locale/<lang>.json5` is a flat object of key → string. Nested objects are flattened with `.`:

```json5
// mymod/locale/en.json5
{
  mymod: {
    mod: { name: "Thracian Tribes" },
    unit: { thracian_peltast: { name: "Thracian Peltast" } },
    formation: { deep_phalanx: { name: "Deep Phalanx" } },
    faction: { thrace: { name: "Thrace" } },
    event: { coastal_trade: "Coastal trade brings {amount} gold." },
  },
}
```

- Placeholders are `{name}` and are substituted from the `params` table. Plural rules and gender are out of scope; write neutral strings.
- Fallback chain for a key in locale `L`: last-loaded mod's `L` → earlier mods' `L` → same chain for `en` → the key itself, rendered literally and logged once as a warning. `il_app --show-keys` renders every key instead of its string, to find literal UI text (REQ-LOC-001).
- **The engine's own strings are inherited (T5-055, the owner's decision of 2026-12-17).** The labels of the menus, the battle and campaign screens and the editor (`il.*`) are the engine's (`crates/il_data/engine/locale/en.json5`, compiled in) and are loaded before every game's files, in English, the fallback language. A game's locale file holds the game's own text; it names an `il.*` key only to change it: another title (`il: { app: { title: "Canaan" } }`), a renamed button, a translation in `locale/<lang>.json5`. `il_cli describe interface` lists every key with its English text. A game made before this (`games/canaan`) that carries a full copy of the block keeps working: its copy overrides key by key, and what the engine has gained since falls through to the engine's.
- Mods may override any key, including engine `il.*` keys, by providing it in their `locale/` (REQ-LOC-002).
- A mod adds a language by shipping `locale/<lang>.json5`; the language appears in settings once at least one enabled mod provides it. MVP fonts cover Latin, Cyrillic, and Greek (REQ-LOC-004).

---

## 8. Save compatibility

Satisfies REQ-SAVE-004.

The **Save** header records (as built, TDD §14: a mod is the pair of its id and version):

```json5
{
  engine_version: "0.5.2",
  schema_version: 1,
  kind: "campaign",
  mods: [
    ["rome",  "1.0.0"],
    ["mymod", "1.2.0"],
  ],
  // load order is the array order
  content_registry_hash: 4532519274681063294,   // over every content field of every mod
  turn: 12,
}
```

On load the engine compares the header to the enabled set:

| Situation | Behaviour |
|---|---|
| Identical ids, versions, order | Load silently. |
| Same ids, a mod's version differs | Warn (`mymod 1.2.0 → 1.3.0`), load. |
| Extra enabled mod not in the save | Warn, load. New content simply exists; new starting provinces are ignored on an existing campaign. |
| Mod in the save is missing and was not a hard dependency of another present mod | Warn, load. Content IDs the save references that no longer exist are handled per kind: units become the engine placeholder unit `il:missing_unit` and are flagged in the UI; buildings and technologies are dropped; missing factions abort the load. |
| Mod in the save is missing and is a dependency of a present mod | Refuse: `cannot load: save requires "mymod" 1.2.0 (dependency of "mymod_addon")`. |
| Same ids and versions, another load order | Warn, load. |
| Same ids, versions and order, and files that have changed (another content hash) | Warn (`the game's files have changed since the save was written`), load. |
| The save's schema is newer than the engine reads | Refuse. An older one is migrated (TDD §14). |

As built (T5-040, `il_save::compat::check` and `il_save::load_campaign`; a test a row). Under any content that is not what wrote the save (another content hash) the campaign is restored leniently:

- **A regiment whose unit is gone** is of `il:missing_unit`: a copy of the game's cheapest unit that is no general, under that id and the engine's name for it (`il.units.missing_unit.name`), appended to the registries of that campaign only. It fights and is paid like the unit it copies, no roster names it, and it can be disbanded.
- **A general whose unit is gone** is replaced by his faction's captain; **a recruitment** of a unit that is gone is dropped with its gold.
- **A building** that is gone is dropped where it stands or is being built; **a technology** where it is known or being researched.
- **A faction or the campaign map** that is gone, or a map whose provinces are not the save's, refuses the load.
- **A battle that was being fought** when the save was written is not continued: it could not go on truly under other rules. The campaign waits at that battle's choice.

Under the content that wrote it a save loads exactly, the battle inside it included. Each warning and each thing replaced or dropped is told to the person (the load screen, T5-041; `warnings` of `il_cli play`'s `restore`).
| Different load order | Warn, load with the current order. Merged values may differ; this is the modder's responsibility. |
| `schema_version` newer than the engine | Refuse (REQ-SAVE-003). |

Handles in snapshots are stored as Content IDs, not indices, so registry reordering between mod sets does not corrupt a save (SAD §7).

Expectations for modders:

- Never rename or delete a Content ID in a released mod version if you want saves to survive. Deprecate instead: keep the old id, mark it with `deprecated: "use mymod:new_id"` (a schema-level field every kind accepts), and hide it from recruitment.
- Changing numeric fields is always save-safe.
- Changing a `formations` list may leave saved regiments in a template they can no longer use; the engine reverts them to the first allowed template at battle load and logs it.

---

## 9. Hot reload

Dev builds only (REQ-MOD-008; SAD §9.4).

- The loader watches every enabled mod folder. On a change to a `content/**/*.json5` or `locale/*.json5` file it re-parses that file, recomputes the affected Content IDs through the full merge chain, re-validates, and swaps the **Registry** entries in place. **Handles** stay valid.
- Numeric and enum changes apply from the next tick. Structural changes (new Content IDs, changed `formations` lists, new sprite sets) apply at the next battle or campaign load; the log says which.
- A validation error during hot reload keeps the previous value, shows the diagnostic in the in-game console, and does not stop the game.
- Event and mission code (§5) is compiled Rust and is never hot-reloaded: a change to a game's rules crate needs a rebuild and a restart.
- Hot reload never applies to `mod.json5`; manifest changes require a restart.
- Release builds ignore file changes entirely.

---

## 10. Distribution and packaging

Satisfies REQ-MOD-010.

- A mod ships as a folder or as a zip. A zip must contain exactly one top-level folder whose name is the mod `id`, with `mod.json5` directly inside it:

```
mymod-1.2.0.zip
  mymod/
    mod.json5
    content/...
    locale/...
    assets/...
```

- Zips are read in place (no extraction). Hot reload does not work for zipped mods.
- The recommended zip file name is `<id>-<version>.zip`. The engine ignores the file name and reads the manifest.
- Assets are referenced by path relative to `assets_root`; absolute paths and `..` segments are rejected at load.
- Maximum sizes: a single JSON5 file 16 MiB; a mod 4 GiB; anything larger fails with a clear message.
- Steam Workshop and mod.io are out of scope. A future distribution layer would only add mod folders to the scan list in §3.1 and must not change anything in this document.

---

## 11. SDK versioning and deprecation policy

- **Schema version.** Every schema under `schemas/` carries `"x-schema-version": N` and the engine's `schema_version` (also written to saves, §8) increments whenever any content or save struct changes shape. Content files do not declare a schema version; the engine's version applies.
- **Descriptions.** Every property of every schema has a `description` that says what the field is, with its unit, and every tunable of a rules schema states its unit in `x-unit`; `tests/tests/content.rs` fails on one that does not (T4-011, Agent Interface Spec §5.4). `il_cli schema <name>` prints a schema and `il_cli describe` the tables built on them.
- **Compatibility.** Within one engine MINOR series (e.g. `0.5.x`), content that validated once keeps validating. Fields are only added, never removed or retyped.
- **Deprecation.** A field to be removed is first marked `"deprecated": "<message>"` in the schema. Using it produces a warning at load naming the file, line, and replacement, for at least two engine MINOR versions. After that it becomes an error. The flagship game's content is kept warning-free so it serves as the reference.
- **Renames of Content IDs** in the flagship game follow the same rule with a `deprecated` alias item kept for two MINOR versions.
- **Event and mission traits** (§5). They are compiled Rust, so a change to them shows as a compile error in a game's rules crate and not as a warning at load. Their change policy is written when they are built (Phase 7).
- **Engine version ranges.** Mods should declare `engine_version` as `>=X.Y.0 <X.(Y+2).0` to match the guarantee above.
- **Changelog.** Every engine release ships `docs/modding-changelog.md` listing added fields, deprecations, and removals by schema version.
