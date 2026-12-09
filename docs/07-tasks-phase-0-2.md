# Iron Legion Engine — Task List, Phases 0 to 2

| | |
|---|---|
| **Version** | 0.1 |
| **Status** | Active |
| **Upstream** | [PRD §30 roadmap](01-prd.md#30-roadmap) · [SAD](02-sad.md) · [Simulation Spec](03-simulation-spec.md) · [TDD](04-tdd.md) |

## How to use this list

- Task IDs are `T<phase>-<nnn>`. Tick the box when the task's **Done when** holds, not when the code compiles.
- **Size** is a rough effort class for a solo developer: **S** under half a day, **M** one to three days, **L** a week or more. Not a schedule.
- **Refs** point at the requirement, rule, or TDD section the task implements. If the docs and the code disagree while you work, fix the docs in the same commit.
- **Depends** lists tasks that must be done first. Tasks with no unmet dependencies can be picked in any order; the suggested order inside each phase is top to bottom.
- Every phase ends with its exit-criteria checklist copied from the PRD. A phase is not done until every box in that checklist is ticked.

Workstreams used below: **WS** workspace and tooling · **CORE** `il_core` · **DATA** `il_data` · **SIM** `il_sim_battle` · **RNDR** `il_render` · **UI** `il_ui` · **APP** `il_app` · **CLI** `il_cli` · **AI** `il_ai` · **AUD** `il_audio` · **TEST** tests and benches · **CONTENT** `game/`.

---

## Phase 0 — Foundations

**Goal.** A headless, deterministic battle simulation that steps an empty-of-behaviour world by Commands, can snapshot and restore, hashes its state every tick, and is proven deterministic in CI. No rendering, no gameplay.

**Exit criteria (PRD).** A scenario of 1,000 idle soldiers steps 10,000 ticks twice with identical hashes; snapshot at tick 5,000 and continue yields identical hashes; the workspace builds with `cargo clippy -D warnings`.

### Dependency sketch

```mermaid
flowchart LR
    T0001[T0-001 workspace] --> T0002[T0-002 lints/CI skeleton]
    T0001 --> T0010[T0-010 ids/time]
    T0010 --> T0011[T0-011 Scalar + Vec2]
    T0011 --> T0012[T0-012 hash]
    T0011 --> T0013[T0-013 rng]
    T0010 --> T0014[T0-014 events]
    T0011 --> T0020[T0-020 JSON5 + minimal registry]
    T0012 --> T0030[T0-030 BattleWorld skeleton]
    T0013 --> T0030
    T0014 --> T0030
    T0020 --> T0030
    T0030 --> T0031[T0-031 Command queue]
    T0030 --> T0032[T0-032 spawn from BattleSetup]
    T0031 --> T0033[T0-033 hash system]
    T0032 --> T0033
    T0033 --> T0034[T0-034 snapshot/restore]
    T0034 --> T0040[T0-040 il_cli run]
    T0040 --> T0050[T0-050 determinism test]
    T0050 --> T0051[T0-051 CI]
```

### WS — Workspace and tooling

- [x] **T0-001 Create the Cargo workspace** · S · Refs TDD §1.1, SAD §5.1
  Create `Cargo.toml` with `members = ["crates/*", "game/rules", "tests", "benches"]`, resolver 2, `rust-version = "1.80"`, release profile `codegen-units = 1`, `lto = "thin"`. Create empty library crates `il_core`, `il_data`, `il_ai`, `il_sim_battle`, `il_sim_campaign`, `il_save`, and binary crates `il_cli` and `il_app` (the app can be a stub printing its version). Create `game/rules` as an empty library and `game/mod.json5` with `id: "rome"`, `namespaces: ["rome", "greece", "persia"]`.
  **Done when** `cargo build --workspace` succeeds and `cargo tree -p il_sim_battle` shows no `wgpu`, `winit`, `egui`.

- [x] **T0-002 Lints and dependency rules** · S · Refs TDD §1.1, §18, SAD §5.2
  Add `rust-toolchain.toml`, `rustfmt.toml`, `clippy.toml` with `disallowed-methods` for `std::time::Instant::now`, `std::time::SystemTime::now`, `std::fs::*` in sim crates, and `disallowed-types` for `std::collections::HashMap` iteration helpers where feasible. Add `deny.toml` (`cargo deny`) or a workspace test `tests/dep_rules.rs` that parses each `crates/il_*/Cargo.toml` and fails if a sim crate depends on a forbidden crate or on `game_rules`.
  **Done when** `cargo clippy --workspace -D warnings` passes and the dependency-rule test fails when you temporarily add `wgpu` to `il_sim_battle`.

- [x] **T0-003 Pin Phase 0 dependencies** · S · Refs TDD §1.2
  Add `bevy_ecs`, `serde`, `serde_json`, `json5`, `postcard`, `xxhash-rust`, `thiserror`, `tracing` at the versions in TDD §1.2 (adjust to the latest compatible and record the change in TDD §1.2).
  **Done when** `Cargo.lock` is committed and `cargo build` is warning-free.

### CORE — `il_core`

- [x] **T0-010 Ids, tick, turn** · S · Refs TDD §2.2 `ids.rs`, `time.rs`
  `SoldierId`, `RegimentId`, `ArmyId`, `FactionId`, `PlayerId`, `ProjectileId`, `ProvinceId` as newtypes deriving `Copy, Ord, Hash, Serialize, Deserialize`; `IdAllocator<T>` that never reuses ids and serialises its counter; `Tick`, `Turn`, `TICK_SECONDS`, `TICKS_PER_SECOND`.
  **Done when** unit tests cover allocator monotonicity and serde round trip.

- [x] **T0-011 `Scalar` trait, `f32` impl, `Vec2`, `Angle`** · M · Refs TDD §2.2 `scalar.rs`, `vec.rs`, REQ-TECH-009, REQ-TECH-010
  Implement the trait exactly as in the TDD, including `mul_add` as `a * b + self` (no `fma`), `from_f32_data`, `to_f32_render`. `Vec2<T>` with length, normalise-or-zero, clamp length, rotate, dot, perp. `Angle<T>` normalised to `(−π, π]` with `delta`, `turn_toward`, `to_facing8`. Add `#![deny(clippy::float_arithmetic)]` to every crate except inside `scalar.rs`.
  **Done when** tests cover `to_facing8` boundaries at every multiple of 45°, `turn_toward` never overshoots, and `Vec2::rotate` by `TAU` returns the input bit-exactly.

- [x] **T0-012 `StateHasher` and `Hashable`** · M · Refs TDD §2.2 `hash.rs`, SIM-DET-004
  `StateHasher` over xxh3-64; `Hashable` for all ints, `f32` by bit pattern, `Vec2`, `Angle`, `Option`, `Vec` (length-prefixed), tuples; a `#[derive(Hashable)]` proc macro in `il_core_derive` (or a manual impl helper if you want to avoid a proc-macro crate for now; record the choice in TDD §2).
  **Done when** golden test: hashing a fixed struct produces a hash constant checked into the test, so any hasher change is caught.

- [x] **T0-013 RNG streams and `hash_draw`** · S · Refs TDD §2.2 `rng.rs`, SIM-DET-001, SIM-DET-002
  PCG32 `RngStream::from_seed(seed, StreamId)`, `next_u32`, `unit<T>()`; `StreamId` enum with the nine streams; `hash_draw(seed, tick, entity, index) -> T` in `[0, 1)` via xxh3 of the tuple.
  **Done when** golden sequence test for each stream id and a chi-square test on 1e6 `hash_draw` values passes.

- [x] **T0-014 Event base types** · S · Refs TDD §2.2 `events.rs`, SAD §3 principle 2
  `Event` trait, `EventQueue<E>` with `push`, `drain`, deterministic insertion order.
  **Done when** used by T0-030.

### DATA — `il_data` (minimal)

- [x] **T0-020 JSON5 parsing and a minimal `Registry<UnitType>`** · M · Refs TDD §3.2, §3.3 steps 3–4, REQ-TECH-005
  Implement `ContentId`, `Handle<T>`, `Registry<T>`, `ContentKind`, and `Diagnostic`. Load `content/units/*.json5` from a single root (no manifests, no load order, no overrides yet) into `Registry<UnitType>` with only the fields Phase 0 needs: `id`, `name_key`, `category`, `soldier_radius`, `mass`, `hp`, `speed_walk`, `speed_run`, `speed_march`, `morale_base`, `los_radius`. Unknown fields are accepted and ignored in Phase 0 (schema validation arrives in T1-020).
  **Done when** a malformed file produces a `Diagnostic` with file, line, column, and loading `game/content/units/` gives handles that `Registry::get` resolves.

- [x] **T0-021 Phase 0 content: one unit type** · S · Refs Simulation Spec §15.2, CONTENT
  Add `game/content/units/hastati.json5` with the `rome:hastati` values from Simulation Spec §15.2 (all fields, even those not yet read).
  **Done when** T0-020 loads it.

### SIM — `il_sim_battle`

- [x] **T0-030 `BattleWorld` skeleton with the 18-stage schedule** · M · Refs TDD §4.2, §4.5, SAD §6.2
  `BattleWorld { world, schedule, tick, phase }`; 18 `SystemSet`s chained in SAD §6.2 order, each initially containing a no-op system named after the stage; `Clock`, `Phase`, `Rng`, `Ids`, `Events`, `Regs`, `Rules` resources (rules as an empty struct for now); `step(&[Command]) -> StepOutput`; `set_threads(n)` building the task pool.
  **Done when** `step` on an empty world advances the tick and returns a hash that changes with the tick.

- [x] **T0-031 Command types and Stage 0 application** · M · Refs TDD §4.2 `Command`, `CommandKind`, SIM-CMD-001, SIM-CMD-003, REQ-NET-001
  Define the full `CommandKind` enum from the TDD (all variants, including `TransferControl`), `Command`, `RejectReason`. Stage 0 sorts by `(player, seq)`, rejects commands whose `tick` is not the current tick, rejects commands touching regiments not owned by the player, and applies only `Pause`, `SetSpeed` (no-ops per SIM-DET-008), `Halt`, and `TransferControl` in Phase 0. Unhandled variants return `RejectReason::NotImplemented` so nothing silently disappears.
  **Done when** tests: out-of-order commands are applied in `(player, seq)` order; a stale command is rejected; ownership rejection works.

- [x] **T0-032 `BattleSetup` and soldier spawning** · M · Refs TDD §4.2 `interface`, §4.3 components, SIM-FLOW-019, SIM-CORE-004..006, REQ-PERF-004
  Define `BattleSetup`, `SideSetup`, `RegimentSetup`, `GeneralSetup`, `ReinforcementGroup`, `BattleResult` types. `BattleWorld::new` validates (cap 32,768, unit types exist, one general per side; map validation stubbed until T1-060) and spawns regiment entities with `Regiment`, `Anchor`, `Morale` (value only), `Order::Idle`, and soldier entities with `Soldier`, `Pos`, `PrevPos`, `Vel`, `Facing`, `PrevFacing`, `Body`, `Health`, `FatigueC`, `SlotRef(None)`, `Fsm::Idle`. Soldiers are placed in a plain grid around the anchor (real formations arrive in T1-040). Deployment zones are ignored in Phase 0 (anchor from `RegimentSetup` position field, add a temporary `position` field and remove it in Phase 2).
  **Done when** a setup with two sides of 500 soldiers each spawns 1,000 soldier entities with ascending ids and a setup of 40,000 soldiers is rejected with `SetupError::OverCap`.

- [x] **T0-033 Stage 17: state hash and interpolation buffer swap** · M · Refs SIM-DET-004, TDD §4.5, REQ-SIM-005
  Maintain a `Vec<Entity>` sorted by `SoldierId` and one by `RegimentId` in the `Ids` resource. Stage 17 copies `Pos → PrevPos`, `Facing → PrevFacing`, drains events into `StepOutput`, and hashes exactly the fields listed in SIM-DET-004 in that order.
  **Done when** the hash of a freshly spawned world is stable across process runs (golden test) and changes when any hashed field changes.

- [x] **T0-034 Snapshot and restore** · L · Refs TDD §4.6, SIM-DET-005, REQ-SIM-006
  `Snapshot` struct as in the TDD, postcard-encoded; `BattleWorld::snapshot()` and `BattleWorld::restore(&snapshot, &regs)`. Handles are written as `ContentId` strings and re-resolved on restore. Derived data is rebuilt (nothing derived exists yet, but leave the `rebuild_derived()` hook in place with a comment listing what Phase 1 adds: spatial grid, nav grid, flow fields, paths, ranks).
  **Done when** `hash(restore(snapshot(w))) == hash(w)` and stepping both 1,000 ticks produces identical hash sequences.

### CLI — `il_cli`

- [x] **T0-040 `il_cli run`** · M · Refs REQ-TOOL-001, TDD §17
  `il_cli run <scenario.json5> --ticks N [--hash-every K] [--threads T] [--snapshot-at T] [--restore-from file] [--hash-log file] [--content-root dir]`. The scenario file is a `BattleSetup` in JSON5. Prints `tick,hash` lines at the chosen cadence to stdout or the hash log; `--snapshot-at` writes `snapshot.bin` and continues.
  **Done when** `il_cli run tests/scenarios/idle_1000.json5 --ticks 10000 --hash-every 1000` prints ten hashes.

- [x] **T0-041 Phase 0 scenario file** · S
  `tests/scenarios/idle_1000.json5`: two sides, 500 `rome:hastati` each, seed 42, no map.
  **Done when** T0-040 runs it.

### TEST — tests and CI

- [x] **T0-050 Determinism integration test** · M · Refs REQ-TEST-002, TDD §17
  `tests/determinism.rs`: for every file in `tests/scenarios/`, run 10,000 ticks with 1 thread and with 8 threads and compare per-tick hash vectors; snapshot at tick 5,000, restore in a fresh `BattleWorld`, run to 10,000, and compare the tail. Report the first divergent tick on failure.
  **Done when** the test passes for `idle_1000` and fails if you deliberately hash a `HashMap` iteration order.

- [x] **T0-051 CI workflow** · S · Refs REQ-TEST-002, REQ-TEST-005
  GitHub Actions (or your host of choice): `cargo fmt --check`, `cargo clippy --workspace -D warnings`, `cargo test --workspace`, on Windows. Cache the target directory.
  **Done when** the badge is green on `main`.

- [x] **T0-052 Docs update** · S
  Record in TDD §2 the proc-macro decision from T0-012, in TDD §1.2 the actual pinned versions, and in SAD §12 any new debt. Add the `RegimentSetup.position` temporary field to the PRD open questions if it survives the phase.
  **Done when** the docs match the code.

### Phase 0 exit checklist

- [x] `il_cli run tests/scenarios/idle_1000.json5 --ticks 10000` twice gives identical hash logs.
- [x] Snapshot at tick 5,000 and continue gives the same hashes as the uninterrupted run (T0-050 passes).
- [x] `cargo clippy --workspace -D warnings` is clean and CI is green.
- [x] Every Phase 0 Must requirement is satisfied: REQ-VIS-020, REQ-PLAT-001, REQ-PLAT-003, REQ-TECH-001, 002, 008, 009, 010, REQ-SIM-001, 003..009, 021, REQ-NET-001..003, REQ-TOOL-001, REQ-TEST-002.

Phase 0 completed 2026-09-02: CI run 33666395967 on `main` (commit 2ff247b) is green; every box above is ticked.

---

## Phase 1 — Battlefield prototype

**Goal.** 2,000 soldiers in 10 regiments move, wheel, and reform on a rendered isometric battlefield at 60 FPS, driven by mouse and keyboard through Commands, with all content loaded through the full mod system.

**Exit criteria (PRD).** 2,000 soldiers in 10 regiments move and reform at 60 FPS with sim tick ≤ 10 ms; a mod folder overriding a unit's speed takes effect without code changes; determinism test passes with movement.

### Dependency sketch

```mermaid
flowchart LR
    subgraph DATA
        T1020[T1-020 manifests + load order] --> T1021[T1-021 schemas + validation]
        T1021 --> T1022[T1-022 override/merge/$from]
        T1022 --> T1023[T1-023 all registries + rules]
        T1023 --> T1024[T1-024 locale]
        T1023 --> T1025[T1-025 hot reload]
    end
    subgraph SIM
        T1023 --> T1030[T1-030 map loading]
        T1030 --> T1031[T1-031 spatial grid]
        T1030 --> T1032[T1-032 nav grid + A*]
        T1023 --> T1040[T1-040 formation layouts]
        T1040 --> T1041[T1-041 slot assignment]
        T1041 --> T1042[T1-042 regiment path following]
        T1032 --> T1042
        T1031 --> T1043[T1-043 soldier steering]
        T1042 --> T1043
        T1043 --> T1044[T1-044 collision]
        T1044 --> T1045[T1-045 integrity + wheel]
        T1045 --> T1046[T1-046 group formations]
        T1046 --> T1047[T1-047 movement commands]
    end
    subgraph RNDR
        T1050[T1-050 wgpu + window] --> T1051[T1-051 sprite instancing]
        T1051 --> T1052[T1-052 camera + interpolation]
        T1030 --> T1053[T1-053 terrain]
        T1052 --> T1054[T1-054 debug overlays]
    end
    subgraph UI
        T1052 --> T1060[T1-060 egui + profiler]
        T1060 --> T1061[T1-061 selection + bindings]
        T1061 --> T1062[T1-062 drag-formation gesture]
        T1047 --> T1062
    end
    T1062 --> T1070[T1-070 app loop]
    T1070 --> T1080[T1-080 benchmarks]
```

### DATA — full content framework

- [x] **T1-020 Mod discovery, manifests, load order** · M · Refs TDD §3.3 steps 1–2, Modding SDK §2, §3, REQ-MOD-004, 005
  `Manifest` struct matching `mod-manifest.schema.json`; `discover(roots)`; `resolve_load_order` with Kahn sort, dependency and `load_after`/`load_before` edges, id tie-break, cycle error naming the cycle; `namespaces` honoured only for `game/`.
  **Done when** tests cover diamond dependencies, a cycle, and a `load_before` that contradicts a dependency.

- [x] **T1-021 Schema validation with diagnostics** · M · Refs TDD §3.3 step 3, REQ-MOD-007, Modding SDK §3.6
  Embed `docs/schemas/*.json` with `include_str!`; validate each parsed file; collect every error as a `Diagnostic` in the `file:line:col field: message (expected ...)` format; never stop at the first error.
  **Done when** a file with three errors reports three diagnostics with correct lines.

- [x] **T1-022 Override, merge, list operations, `$from`, `$delete`** · L · Refs Modding SDK §3.3, §3.4, TDD §3.3 step 3
  Implement the accumulating `Value` map per content kind and the directive semantics exactly as the Modding SDK defines them: default deep merge, `$override: "replace"`, `$delete`, `$append`, `$remove`, `$replace` on lists, `$from` resolved before validation with depth ≤ 8 and cycle detection.
  **Done when** the Modding SDK §4 worked example (`mymod:thracian_peltast` from `rome:velites`) loads from a second mod folder and the result equals the expected merged object in a golden test.

- [x] **T1-023 All registries, `Rules`, handle resolution, content registry hash** · L · Refs TDD §3.2 `Registries`, §3.3 steps 4–6, Simulation Spec §15.1
  Typed structs for `UnitType` (all fields), `FormationTemplate`, `GroupFormationTemplate`, `Faction`, `ZoneType`, `MapDef` (metadata only; geometry in T1-030), `SpriteSet`, and the `Rules` sub-structs `MovementRules`, `FormationRules` (others added in Phase 2 with their systems). Two-pass `resolve` so file order does not matter. `content_registry_hash` and `mod_list_hash`. Missing Must-tier rule fields are diagnostics.
  **Done when** loading `game/` yields every registry populated and the hash is stable across file order and whitespace changes.

- [x] **T1-024 Localisation table** · S · Refs REQ-LOC-001, TDD §3.2 `Locale`, Modding SDK §7
  Load `locale/<lang>.json5`, flatten nested keys, fallback chain to `en`, `Locale::get` and `fmt` with `{name}` placeholders. A `--show-keys` debug flag returns the key instead of the string.
  **Done when** a missing key returns the key itself and logs once.

- [x] **T1-025 Hot reload (dev feature)** · M · Refs REQ-MOD-008, TDD §3.2 `HotReload`, SAD §9.4
  `notify` watcher over mod roots; on change, re-run parse, `$from`, validate, merge for that file's kind, and replace the registry item in place by ContentId keeping its index; emit `ReloadEvent`s. Structural changes (new ids) are queued for the next battle load.
  **Done when** editing `speed_walk` in `hastati.json5` while a battle runs changes regiment speed on the next tick.

- [x] **T1-026 Phase 1 content** · M · CONTENT · Refs Simulation Spec §15.2, Modding SDK §4
  `rome:hastati`, `rome:velites`, `greece:hoplite`, `persia:cavalry` unit files; formation templates `line`, `column`, `square`, `wedge`, `phalanx`, `loose`; group formations `battle_line`, `double_line`, `echelon_left`, `echelon_right`, `refused_left`, `refused_right`; zone types `open`, `road`, `forest`, `marsh`, `rock`, `ford`, `bridge`; `rules/movement.json5`, `rules/formation.json5` with the §15.1 defaults; factions `rome`, `greece`, `persia` (minimal); `locale/en.json5`.
  **Done when** `il_cli validate game/` is clean.

- [x] **T1-027 `il_cli validate`** · S · Refs REQ-TEST-005
  Loads the given mod roots and prints diagnostics, exit code 1 on any.
  **Done when** CI runs it over `game/`.

### SIM — map, spatial, pathfinding, formations, movement

- [x] **T1-030 Map loading: heightmap, zones, rivers, reserved fields** · M · Refs SIM-CORE-001, SIM-MOVE-031..033, REQ-SIM-045, Modding SDK §6.1, TDD §6.2
  `LoadedMap` from `MapDef`: 16-bit raw heightmap sidecar (read by the `il_data` pipeline into `HeightmapRef::samples`) to `Vec<S>`, bilinear `height_at`, zone polygons rasterised to a `u8` grid at `zone_cell` (scanline, even-odd, cell centres; later polygons win; `base_zone` fills the rest), rivers as polylines with width rasterised as capsules into a per-cell river flag (crossings are ford/bridge zone polygons whose type has `crossing: true`), deployment polygons, reinforcement edges, `structures` and `siege_points` parsed and stored inert. `BattleWorld::new` requires `map_id` and validates that the map exists, that every side's deployment zone has a polygon and that placement positions lie on the map; `SNAPSHOT_VERSION = 2`. `il_cli genmap` writes the deterministic 800 × 600 m `rome:test_field` (hill, rock, river with an 8 m bridge and a 30 m ford, forest, marsh, road) committed under `game/`; `idle_1000.json5` moved onto it. Hand-written `tests/maps/tiny/` exercises the samples.
  **Done when** a test map loads and `height_at` and `zone_at` match hand-computed samples.

- [x] **T1-031 Uniform spatial grid** · M · Refs TDD §5, REQ-PATH-009, ADR-013
  `SpatialGrid` with linked-cell buckets, `rebuild` from id-sorted entries, `query_circle` returning ascending ids, `for_each_pair` half-neighbourhood, plus the 16 m anchor grid. Stage 6 rebuild system.
  **Done when** brute-force equivalence tests pass and rebuild of 32k entries is under 0.5 ms in a benchmark.

- [x] **T1-032 Nav grid and A\*** · M · Refs SIM-MOVE-001, SIM-MOVE-002, SIM-MOVE-005, TDD §6.1, REQ-PATH-002
  `NavGrid::from_map` with impassable cells (rock, river outside crossings, walls, closed gates) and integer costs; `AStar` with integer octile heuristic, epoch-based closed set, node-index tie-break; `string_pull`; `Pathfinder` trait; `PathRequests` served `paths_per_tick` per tick in ascending regiment id at Stage 3.
  **Done when** A\* equals Dijkstra cost on random grids; string-pulled paths never cross impassable cells; the same request gives the same path across threads.

- [x] **T1-040 Formation templates and layout functions** · M · Refs SIM-FORM-001..011, TDD §7
  `Slot`, `LayoutFn`, `layout_for`, Line, Column, Square, Wedge, Phalanx, Loose, Custom exactly as the rules state (square per the Phase 1 geometry in SIM-FORM-005); role zones for mixed regiments (data only in Phase 1; mixed spawning is Phase 3). Golden tables live in `tests/golden/layouts.json` (bit-exact; regenerate with `IL_UPDATE_GOLDEN=1 cargo test -p il_tests --test layout_golden`).
  **Done when** golden slot tables for each layout at n ∈ {1, 7, 60, 160, 500} match, front rank centred, no duplicates.

- [x] **T1-041 Slot assignment and resize** · M · Refs SIM-FORM-020..023, TDD §7 `assign_slots`
  Keep-slot pass, greedy nearest via spatial grid, swap passes; resize on count change closing ranks from the rear; `needs_reform` flag and Stage 2 `formation_layout` system, parallel over regiments. Replace the Phase 0 grid placement in spawning with a real Line layout.
  **Done when** `assign_slots` at n = 500 is under 0.5 ms in a benchmark and no two soldiers share a slot.

- [x] **T1-042 Regiment path following and speeds** · M · Refs SIM-MOVE-010..013, SIM-MOVE-020 (regiment part), SIM-MOVE-030, TDD §6.2
  `Order`, `Path` components; anchor movement toward waypoints, wheel at `wheel_rate`, cohesion slowdown, arrival facing; `SpeedMode` (the order's mode); slope factor; corridor Column morph per SIM-MOVE-004 against each waypoint's stored corridor width.
  **Done when** a regiment ordered across a test map arrives within `waypoint_radius`, faces the ordered direction, and a regiment ordered through the 8 m bridge (the narrowest corridor a 4 m nav grid holds) morphs to Column and back.

- [x] **T1-043 Soldier steering** · L · Refs SIM-MOVE-020..025, SIM-CORE-010..011, TDD §6.2 `soldier_steer`
  Soldier FSM (`Idle`, `MoveToSlot` only in Phase 1); seek with arrive damping, separation from the previous tick's grid, obstacle avoidance by sampled rotations, `clamp_length`, facing tracking; Stage 4 `par_iter`; Stage 5 integrate with map clamp.
  **Done when** 2,000 soldiers reforming from Line to Column and back settle to integrity ≥ 0.95 within 15 seconds of sim time, and the determinism test passes at 1 and 8 threads.

- [x] **T1-044 Collision resolution** · M · Refs SIM-MOVE-040..042, TDD §5 `for_each_pair`, §6.2 `collision_resolve`, SAD §8 rule 2
  Pair enumeration per cell row in parallel into per-soldier push buffers, sorted `(i, j)` processing, id-order apply, `collision_iterations` passes, push out of impassable cells.
  **Done when** two regiments marched through each other end with no overlapping pairs after 2 s and the momentum-weighted centre test passes.

- [x] **T1-045 Formation integrity and facing changes** · S · Refs SIM-FORM-024, SIM-FORM-030, REQ-FORM-005, 006
  `formation_integrity` system every `integrity_period_ticks`; `SetFacing` wheel versus about-face rule.
  **Done when** integrity reads 1.0 for a settled regiment and drops during a wheel.

- [x] **T1-046 Group formations and drag width** · M · Refs SIM-FORM-040..042, TDD §7 `arrange_group`
  `arrange_group` for all six group kinds; rank selection to match a requested width within tolerance; lateral ordering to minimise crossing.
  **Done when** a battle line of 5 regiments at width 300 m lands within 10 % of 300 m and regiments do not cross.

- [x] **T1-047 Movement command application** · M · Refs SIM-CMD-002, TDD §4.5 Stage 0
  Stage 0 now applies `Move`, `AttackMove` (as `Move` until Phase 2), `Halt`, `SetFormation`, `SetFacing`, `SetSpeedMode`, `GroupFormation`, `Deploy` (position only). Events for rejections.
  **Done when** each command has a test that checks the resulting `Order`/`FormationState` and the determinism test includes a scripted command stream (T1-081).

- [x] **T1-048 Snapshot: derived data rebuild** · S · Refs SIM-DET-005, TDD §4.6
  `rebuild_derived` reconstructs the spatial and anchor grids, the nav grid, the formation slot tables and `Rank`, and the path request queue from `Path.requested`; paths themselves are stored (a re-requested path from the restored anchor would differ from the one in flight, SIM-DET-005 as amended in T1-047).
  **Done when** the snapshot half of the determinism test passes with movement.

### RNDR — renderer

- [x] **T1-050 Window, wgpu device, surface, frame loop skeleton** · M · Refs REQ-TECH-003, TDD §10
  `winit` window; `wgpu` instance, adapter, device, surface with resize; clear-colour frame; `Renderer` struct.
  **Done when** a window opens, resizes, and closes cleanly on Windows.

- [x] **T1-051 Sprite atlas and instanced sprite pipeline** · L · Refs REQ-RNDR-002, TDD §10.1 instancing, depth
  Atlas loader (PNG plus a JSON5 frame table per `SpriteSet`), 32-byte instance layout, ring of 3 instance buffers, one draw per atlas, depth from projected y, alpha-to-coverage. Placeholder art: one 8-facing sheet per unit category is enough for Phase 1.
  **Done when** 32,768 instances render at over 60 FPS on the target GPU in a synthetic test.

- [x] **T1-052 Isometric camera, snap rotation, interpolation, `RenderSnapshot`** · M · Refs REQ-RNDR-001, 003, 005, TDD §10.1 projection, `build_snapshot`
  Projection with fixed pitch and 4 snap rotations; facing index remap; `Camera` pan, zoom limits, edge scroll input hooks; `build_snapshot(view, alpha, ...)` with frustum culling; position lerp and facing snap.
  **Done when** a regiment walking a circle shows no visual stutter at 20 Hz sim / 60 FPS render and rotating the camera keeps sprite facings consistent.

- [x] **T1-053 Terrain rendering** · M · Refs REQ-RNDR-006, TDD §10.1 terrain
  Heightmap mesh, zone-index raster with a palette from the zone colours (rivers and roads come from the raster; open water where no crossing covers a river cell), slope shading and 2 m contour lines, deployment zone outlines through a new line pipeline; sprites sit on the terrain height; the starting camera frames the regiments.
  **Done when** the test map is recognisable and elevation reads correctly under the isometric projection.

- [x] **T1-054 Debug overlays** · S · Refs REQ-RNDR-008, TDD §10.1 debug
  Line pipeline (shared with the deployment outlines of T1-053); the `debug_*` bindings (F5..F9 by default) toggle nav grid (impassable and costly cells), slots, paths (with the waypoints whose corridor is narrower than the formation marked), anchors and facings, spatial grid cells; all built from `BattleView` by `il_render::build_debug_lines`.
  **Done when** each toggle draws from `BattleView` without touching the ECS mutably.

### UI — egui, input, gestures

- [x] **T1-060 egui integration and profiler overlay** · M · Refs REQ-TECH-004, REQ-TOOL-003, SAD §9.3
  `egui-wgpu` and `egui-winit`; `tracing` spans per stage collected into a ring buffer; overlay showing per-stage tick time, frame time, entity counts.
  **Done when** the overlay shows the 18 stages with live timings.

- [x] **T1-061 Input state, bindings file, selection model** · M · Refs REQ-INP-001, 002, 004, 005, TDD §11
  `InputState` from winit events; `content/input/bindings.json5` loaded through `il_data`; `Selection` with click, shift-click, box select, double-click by type, control groups; camera bindings.
  **Done when** the bindings file can rebind box-select to a different modifier without code changes.

- [x] **T1-062 Orders and the drag-formation gesture** · M · Refs REQ-INP-003, REQ-INP-006, SIM-FORM-042, TDD §11
  Right-click move; right-drag to facing and width producing `GroupFormation` or `Move` + `SetFormation`; formation template hotkeys; halt; run toggle; every intent becomes a `Command` stamped `tick + input_delay` with a per-player `seq`.
  **Done when** a gesture unit test maps drag vectors to facing and width and a manual test moves 10 regiments into a battle line facing the drag direction.
  *Command twin (T4-052, 2026-12-09; the tick stands):* the manual test is `cargo test -p il_app --test script drag_formation_passes_and_repeats`: `tests/app_scripts/drag_formation.json5` drags the line without a window, and the test reads the one `GroupFormation` command and the ten regiments' places from the quick save through the debug observation (docs/08 §1a, rows §4.1 to §4.5).

### APP — application shell

- [x] **T1-070 App state machine and fixed-step accumulator** · M · Refs SAD §6.1, TDD §15, REQ-SIM-031
  `AppState::{MainMenu, Battle}` (menu is a single "custom battle from scenario file" button in Phase 1); accumulator with `max_catchup_ticks`; pause and speed as Commands and as accumulator multipliers; event routing stub; `RenderSnapshot` built after stepping with `alpha`.
  **Done when** pausing records a `Pause` command in the replay-to-be command log and the sim never runs more than 4 ticks in one frame.

### TEST — benchmarks and scenarios

- [x] **T1-080 Benchmark suite** · M · Refs REQ-TOOL-002, REQ-PERF-005, TDD §17
  `il_cli bench --soldiers 2000|10000|20000 --ticks 600 [--json F] [--baseline benches/baseline.json [--strict]] [--record-baseline F]` times every schedule stage (mean, p95, max) through a `StageObserver` on a setup generated in code (regiments of 200 on `rome:test_field`, a scripted advance, column change, wheel, return march, reform, halt); criterion micro-benches in `benches/benches/` (grid rebuild, `assign_slots`, A\*, `layout_slots`, whole tick at 2k/10k/20k); `benches/baseline.json` recorded on the target machine (`docs/evidence/phase1/machine.md`); `--strict` fails at +20 %, CI runs the comparison warn-only.
  **Done when** `il_cli bench` produces per-stage numbers and the Phase 1 stages (2 to 7) sum to under 10 ms at 2k (measured 3.5 ms, whole tick 4.0 ms, release build, 8 threads).

- [x] **T1-081 Scripted command-stream scenarios** · S · Refs REQ-TEST-002
  Scenario files may include a `commands` list; `il_cli run` feeds them; add `move_reform_2000.json5` (10 regiments, moves, formation changes, wheels) to the determinism set.
  **Done when** the determinism test covers it at 1 and 8 threads.

- [x] **T1-082 Mod override acceptance test** · S · Refs REQ-MOD-001, Phase 1 exit criterion
  `tests/mods/speed_override/` with a manifest and a `units/hastati.json5` containing only `$override: "merge"` and `speed_walk`; a test loads `game/` plus this mod and asserts the registry value.
  **Done when** the test passes and the same mod folder changes speed in the running app.

- [x] **T1-083 Docs update** · S
  Update TDD §5 to §7, §10, §11 with any signature changes; resolve OQ-1 (4 snaps) and OQ-7 (json5 crate) in the PRD if confirmed; record measured stage costs in the TDD budget table.
  **Done when** every TDD, SAD, Simulation Spec, SDK and PRD statement about Phase 1 code matches the code (done 2026-09-03: TDD §1, §3, §4, §5, §6, §7, §10, §11, §15 and the budget table's measured 2k/10k/20k columns; SAD §5.2 graph and rules, §9.3, §12 T-9..T-13; Simulation Spec SIM-FORM-005, SIM-MOVE-001, SIM-MOVE-042 and the §15.1 tunables; SDK §2.1 layout and §4.12; PRD OQ-1, OQ-7, OQ-9).

### Phase 1 exit checklist

- [x] 2,000 soldiers in 10 regiments move, wheel, and reform at 60 FPS with the sim tick at or under 10 ms on the target machine (profiler overlay screenshot saved under `docs/evidence/phase1/`: `profiler_2000_moving.png`, 60 FPS, tick 6.07 ms mean over 60 ticks in the app; `il_cli bench --soldiers 2000` 4.0 ms; machine in `machine.md`).
- [x] A mod folder overriding `speed_walk` takes effect with no code change (T1-082; `tests/tests/mod_override.rs`, `--mod tests/mods/speed_override` in il_app).
- [x] Determinism test passes for `idle_1000` and `move_reform_2000` at 1 and 8 threads, including snapshot/restore (`tests/tests/determinism.rs`, 2026-09-03; CI repeats it with `il_cli run` in release).
- [x] `il_cli validate game/` is clean in CI (run 33835342644 on `main`, commit 3272fdc, 2026-09-04: 0 errors, 0 warnings; the same run repeated the determinism proof in release and the bench comparison).
- [x] Every Phase 1 Must requirement is satisfied: REQ-VIS-002, 003, 004, 021, 023, REQ-PERF-001, 004, REQ-TECH-003, 004, 005, REQ-SIM-020, 022..025, 041, 045, REQ-FORM-001..005, 010, REQ-PATH-002, 003, 005, 006, 009, REQ-AI-002, REQ-RNDR-001, 002, 003, 005, 006, 008, REQ-INP-001..004, 006, REQ-LOC-001, 003, REQ-MOD-001, 004..007, REQ-TOOL-002, 003, REQ-TEST-001, 005.
  Audited 2026-09-03 against the code. REQ-LOC-001 failed the audit (English literals in the egui panels and the window title) and was fixed in the close-out: every engine label is an `il.*` locale key and `tests/tests/locale_keys.rs` keeps it so. Requirements whose remaining clauses belong to later phases are met to the extent their systems exist: AI-002 (only Idle and MoveToSlot transitions run until combat), PATH-005 (fatigue does not scale speed until Phase 2), RNDR-008 (morale and LOS overlays arrive with their systems), INP-003 (attack-move, ability and withdraw bindings arrive with Phase 2: abilities in T2-050, attack-move and withdraw in T2-090), MOD-001 (technologies, buildings, abilities, AI and audio kinds arrive with their phases), TEST-001 (every Phase 1 formula has a test), VIS-021 (Lua is Phase 7), SIM-045 (`structures` and `siege_points` are reserved as untyped lists). Two deliberate deviations are recorded in the TDD: RNDR-003 interpolates positions but snaps facings (§10.1), RNDR-006 colours zones from a palette rather than tile textures (§10.1 terrain).

Phase 1 completed 2026-09-04: CI run 33835342644 on `main` (commit 3272fdc) is green; every box above is ticked. Still owed to the owner's eyes: the in-window drag-formation check (`docs/08-how-to-run.md` §4).

---

## Phase 2 — Combat systems

**Goal.** 10,000 soldiers fight a battle to a conclusion at 60 FPS: melee, ranged with simulated projectiles, morale and routing, fatigue, generals, fog of war, deployment and pursuit phases, a battle AI opponent, battle UI, and audio events.

**Exit criteria (PRD).** 10,000 soldiers fight to a conclusion at 60 FPS with sim tick ≤ 25 ms; the AI wins against a passive player; scenario tests pass; determinism test passes with all combat systems.

### Dependency sketch

```mermaid
flowchart LR
    T2010[T2-010 combat rules + content] --> T2020[T2-020 targeting]
    T2020 --> T2021[T2-021 melee attack]
    T2021 --> T2022[T2-022 death]
    T2010 --> T2030[T2-030 projectile pool + fire]
    T2030 --> T2031[T2-031 flight + landing]
    T2031 --> T2032[T2-032 cap fallback]
    T2022 --> T2040[T2-040 fatigue]
    T2022 --> T2041[T2-041 morale factors]
    T2041 --> T2042[T2-042 rout/rally/shatter + flow fields]
    T2042 --> T2043[T2-043 generals]
    T2010 --> T2050[T2-050 abilities buff/debuff]
    T2043 --> T2060[T2-060 visibility]
    T2060 --> T2070[T2-070 battle phases]
    T2070 --> T2071[T2-071 BattleResult + scenario launch]
    T2060 --> T2080[T2-080 il_ai framework]
    T2080 --> T2081[T2-081 regiment AI]
    T2081 --> T2082[T2-082 army AI]
    T2071 --> T2090[T2-090 battle UI]
    T2071 --> T2101[T2-101 replay recording]
    T2090 --> T2091[T2-091 menus + custom battle]
    T2071 --> T2100[T2-100 audio bus]
    T2082 --> T2110[T2-110 scenario tests]
    T2110 --> T2111[T2-111 10k perf]
```

### SIM — combat

- [x] **T2-010 Combat, morale, fatigue, general, visibility, battle-flow rules and content** · M · Refs Simulation Spec §15.1, TDD §8.1 `CombatRules`, §8.3 `MoraleRules`, `FatigueRules`, CONTENT
  Add `CombatRules`, `MoraleRules`, `FatigueRules`, `GeneralRules`, `VisibilityRules`, `BattleFlowRules` to `Rules`; write `rules/combat.json5`, `morale.json5`, `fatigue.json5`, `general.json5`, `visibility.json5`, `battle_flow.json5` with the defaults; extend unit content with every combat field from §15.2, including `ranged` blocks and `frontal_arc_deg`.
  **Done when** `il_cli validate game/` is clean and every rule field is read by at least one system by the end of the phase (grep check).
  Done 2026-09-04: eight rules structs in `il_data::rules` (every field required, `Rules::hash_content` covers all), six new `rules-*.schema.json`, `game/content/rules/{combat,morale,fatigue,general,visibility,battle_flow}.json5`; §15.1 rewritten as one table per file with the prose-only tunables added (*chosen* marks values no rule stated); zone types gained `defence_mult` and `ford`, units a top-level `armour_penetration`; regiments now spawn with `unit.ranged.ammo` (hash goldens re-baselined). The grep check became `tests/tests/rules_fields_read.rs` in T2-113: every schema property must be read by a system in `il_sim_battle` or `il_ai`, or sit on the test's allow-list with its reason (`corpse_ticks` render-only; `hpa_cluster`, `hpa_gate_split` Phase 3; `fled_return_fraction` Phase 5; the `state_mults.*` entries read through `StateMultsTable::for_state`).

- [x] **T2-020 Melee targeting and engagement** · M · Refs SIM-CMBT-001..004, TDD §8.1 `melee_target`
  `MeleeState`; staggered retargeting via the grid; `attackers` recount; `Fighting` FSM state; regiment `engaged` flag; `AttackRegiment` and real `AttackMove` orders with pursue re-path and charge distance switch to `run`.
  **Done when** two opposing lines marched into contact produce a stable front with each soldier holding at most `reach + slack` from its target.
  Done 2026-09-04: `crates/il_sim_battle/src/combat/{gate,target,pursue}.rs`; `MeleeState`, `Attackers`, `Combat`, `Order.target_regiment`, the morale casualty ring; hash layout and `SNAPSHOT_VERSION = 3`; `tests/melee_target.rs` (front, 1 vs 8 threads, mid-clash restore, `AttackRegiment` validation and pursuit, `AttackMove` acquisition and resumption).

- [x] **T2-021 Melee resolution** · L · Refs SIM-CMBT-010..018, TDD §8.1 `hit_probability`, `melee_damage`, `attack_arc`
  Attack cycles with staggered initial cooldown, hit roll via `hash_draw`, damage and armour, frontal arc classification, flank and rear multipliers, charge window and mass push (with T1-044's `charge_mass_mult`), anti-cavalry bracing, terrain defence and height, second-rank attack, experience multiplier, per-thread `AttackOutcome` buffers merged in attacker id order.
  **Done when** formula unit tests pass and the melee scenario bands in Simulation Spec §15.3 rows 1 to 4 hold over 50 seeds (using T2-110 harness).
  Done 2026-09-04: `combat/formulas.rs` (pure functions with unit tests) and `combat/attack.rs` (Stage 10 `melee_attack` + `apply_outcomes`); the charge window, `Charge` event and mass push live in `melee_recount`; `tests/melee.rs`. The band run needs deaths, so it is the closing check of T2-022 (recorded there).

- [x] **T2-022 Death, kill credit, casualty rings, reform trigger** · M · Refs SIM-CORE-008, TDD §8.1 `resolve_deaths`, SIM-FORM-021
  Stage 15: mark `Dead` in id order, remove from regiment soldier lists and grid, update `deaths_5s` ring buffers, credit kills, emit `SoldierDied`, set `needs_reform`; corpse timer is render-only.
  **Done when** regiment counts and the hash stay consistent after 5,000 deaths and the determinism test passes.
  Done 2026-09-04: `combat/death.rs` (Stage 15 `resolve_deaths`), corpses in `BattleSession` and the render snapshot; `tests/death.rs` (5,000 scripted deaths at 1 and 8 threads and across a restore, kill credit reconciled with enemy losses, an emptied regiment, front-rank gaps closing). Closing check of the melee slice: the T2-110 bands over 50 seeds in release on 2026-09-04: rows 1, 3 and 4 hold; row 2's melee clause is `≥ 70 %` (hoplites won 50/50; the 90 % ceiling needs morale) and row 3's "on the charge" is read at 60 s (20 % lost at 30 s, 30 % at 60 s in every seed); both recorded in Simulation Spec §15.3.

- [x] **T2-030 Projectile pool, ranged targeting, firing** · M · Refs SIM-PROJ-001..004, TDD §8.2, REQ-PERF-008
  `Projectile` records in a `Projectiles` list reserved once at `projectile_cap` (no entities: the position is closed-form from the launch data); `Fire` regiment component with `FireMode`; ranged retarget every `ranged_retarget_ticks`; per-soldier `RangedState` reload and ammo, volley synchronisation, aim prediction, scatter via `hash_draw`, direct-fire friendly block check.
  **Done when** 120 velites fire 8 synchronised volleys and ammo reaches 0.
  Done 2026-09-04: `combat/ranged.rs` (Stage 9 `ranged_target`, Stage 10 `ranged_fire` + `ranged_spawn`), the ranged formulas in `combat/formulas.rs`, `RangedState`/`Fire`/`Projectiles`/`PendingDamage` in the hash and snapshot (`SNAPSHOT_VERSION = 5`, goldens re-baselined), `FireMode` accepted at Stage 0 (`NotRanged`), `VolleyFired`/`FireBlocked` events, `persia:archer` (indirect), the `F` fire toggle in il_app, `Hold` scripted into the melee band files, `tests/ranged.rs` (eight volleys 80 ticks apart, ammo 0, hold/resume, target validation and fallback, friendly block, out of range, restore mid-flight, 1 vs 8 threads) and `tests/tests/ranged_mods.rs` (`volley: false`). Projectiles accumulate until T2-031 lands them.

- [x] **T2-031 Projectile flight and landing** · M · Refs SIM-PROJ-005..007, 009, TDD §8.2 `projectile_land`
  Precomputed `land_tick`, direct and indirect arcs evaluated in closed form (no advance system), Stage 11 landing query, nearest hit with shield and arc rules, `PendingDamage` applied in `(tick, target id)` order, friendly fire, projectiles drawn as segments in il_app.
  **Done when** flight-time golden tests pass and the volley scenario band (Simulation Spec §15.3 row 5) holds.
  Done 2026-09-04: Stage 11 `projectile_stage` in `combat/ranged.rs` (`projectile_land`, `apply_pending_damage`, landed projectiles dropped), `ProjectileLanded` event, kill credit through the shooter's regiment; `RenderSnapshot.projectiles` and the lifted line segments in il_app; `tests/ranged.rs` gained the landing tests (nearest victim, shields from the front only, friendly fire under arrows, one death for a melee-plus-javelin kill, a dead shooter's credit, restore with the damage queue, 1,800 archers at 1 vs 8 threads). Row 5 holds 50/50 after tuning `scatter_scale` from 0.15 to 0.17 (recorded in §15.1 and §15.3).

- [x] **T2-032 Statistical fallback above the cap** · M · Refs SIM-PROJ-008, REQ-CMBT-015, SAD T-3
  When the pool is exhausted, resolve volleys statistically with the same `hash_draw` slots and delayed damage.
  **Done when** the "statistical vs simulated" band (row 6) holds within 10 % over 50 seeds.
  Done 2026-09-04: `statistical_shot` in `combat/ranged.rs` (draw index 2, footprint density from the slot bounding box, nearest soldier of the target regiment, damage queued at the would-be landing tick), `footprint_area` / `stat_hit_probability` in `formulas.rs`; the harness gained per-file `bands.mods` and the cross-file `mean_loss_matches` clause; `tests/mods/projectile_cap_zero` and `projectile_cap_100`; `tests/scenarios/bands/volley_statistical.json5`; tests for the cap-zero path (queue, restore, 1 vs 8 threads) and the split volley at a cap of 100. Row 6 holds after tuning `stat_hit_base` from 0.6 to 0.36 (mean 27.1 lost against 27.1 simulated, 0.0 %; recorded in §15.1, §15.3 and SAD T-3).

- [x] **T2-040 Fatigue** · S · Refs SIM-FAT-001..005, TDD §8.3 `fatigue_mults`
  Stage 13 accumulation by activity and terrain, recovery, armour rate, continuous multipliers wired into speed, attack, defence, and interval; regiment mean every 10 ticks.
  **Done when** a regiment that runs for 3 minutes reaches Exhausted and its speed drops by the expected multiplier.
  Done 2026-09-05: `morale/fatigue.rs` (Stage 13 `fatigue_tick` + `regiment_fatigue_mean`, `RegimentFatigue`), fatigue and morale speed multipliers on the soldier `v_max` and the anchor speed (`movement::anchor_moves` is the shared "moving" predicate: standing soldiers churn at up to 1 m/s, so the regiment decides), `morale.outnumber_radius` tunable; the whole morale slice's state declared once (`rout_count`, `engaged_since`, `arc_hit`, `RegimentFatigue`, `Combat.fled`, `GeneralTag`, `MoraleShocks`, side escape edge and general fields; `SNAPSHOT_VERSION = 6`, goldens re-baselined); the regiment card shows morale and fatigue; `tests/fatigue.rs` (three-minute run, exhausted speed ratio, 100 s recovery, ten-tick mean, 1 vs 8 threads with a restore).

- [x] **T2-041 Morale value, factors, states** · L · Refs SIM-MOR-001..027, TDD §8.3 `morale_factors`, `morale_state`
  All fourteen factors with the anchor grid queries, one-time shocks via a `MoraleShocks` resource, hysteresis state machine, state multipliers wired into combat and movement.
  **Done when** factor unit tests and the hysteresis table test pass, and a regiment losing 30 % in 10 seconds passes through Broken into Routing.
  Done 2026-09-05: `morale/factors.rs` (pure factors, delta, shock amounts, hysteresis; unit tests) and `morale/tick.rs` (Stage 14 gather-then-apply, `MoraleChanged` event); shock producers at Stage 0, Stage 9 and Stage 10's arc stamps; regiments spawn in the state their morale falls into (hastati 60 → Unsettled); `F10` morale overlay; `tests/morale.rs` (recovery, the 30 % break, hysteresis, allies, charge and disengage shocks, 1 vs 8 threads with a restore). Factor values are activations with the sign in the weight (the spec had double-signed them). Routing regiments stop fighting (`melee_gate`) but do not flee until T2-042.

- [x] **T2-042 Routing, rally, shatter, escape flow fields, contagion, pursuit hits** · M · Refs SIM-MOR-030..034, SIM-FLOW-001..003, REQ-PATH-004
  Dijkstra escape fields per side at battle start; `Routing` FSM state following the field; command rejection for routing regiments; rally conditions; shatter conditions; rout shock to neighbours; pursuit hit multiplier; soldiers leaving the field counted as fled.
  **Done when** a broken regiment flees to its own edge along passable cells, rallies when safe, and shatters on the second rout.
  Done 2026-09-05: `flow.rs` (per-side escape field over the shared `NavGrid::for_each_neighbour` graph, `escape_edge` from the deployment polygon: South for zone 0 and North for zone 1 on `rome:test_field`), `morale/rout.rs` (`enter_routing` with the shatter test and `Rout` shocks, `try_rally`, `follow_centroid`), the `flee` steering branch, Stage 15 `resolve_fled` (`SoldierFled`, `Combat.fled`), the pursuit hit multiplier and cavalry running after routers, `F11` flow overlay; the band harness counts the fled apart from the dead; rows 1 and 4 rout clauses active, row 2 gains its 90 % ceiling; `tests/rout.rs` (flight to the edge, rally, second-rout shatter, contagion, pursuit, 1 vs 8 threads with a restore). Older fight tests pin morale at 100.

- [x] **T2-043 Generals and auras** · M · Refs SIM-GEN-001..005, REQ-CMBT-020..023
  `GeneralTag` soldier in the bodyguard regiment, hp multiplier, aura radius and combat bonus, death shock event, fate computation for `BattleResult`.
  **Done when** the general-death scenario band (row 7) holds.
  Done 2026-09-06: `GeneralSetup.bodyguard` (default the side's first regiment), the general spawned as that regiment's extra last soldier with its own unit (`rome:general`, `greece:general`, `persia:general`, category enforced), `hp × hp_mult` and `GeneralTag`; `MeleeGateRes.in_aura` at Stage 9 feeding `aura_attack_mult` and the `general_aura` factor; `GeneralDied` at Stage 15 with the side-wide shock; `BattleWorld::general_fate`; the aura circle on `F10`; every fixture switched to the general units; charge mass now per soldier unit (a general kept its regiment's mass after a charge and restores diverged). Harness `harness: [{ tick, kill_general }]` and `routs_first`; row 7 `general_death_hastati_vs_hoplites.json5` (mirrored hastati 100 m apart, kill at tick 600). `tests/general.rs`.

- [x] **T2-050 Abilities: buff and debuff, status effects, energy** · M · Refs SIM-ABIL-001..007, REQ-ABIL-001..003
  `Ability`, `Effect` (all variants parsed; only `Buff`, `Debuff` executable, others rejected at load with a diagnostic), `Statuses`, `Cooldowns`, `Energy`, stacking rules, `status_mults` wired into formulas, `UseAbility` validation. Content: `rome:testudo` (armour up, speed down), `greece:shield_wall`, `persia:war_cry` (enemy morale per second).
  **Done when** testudo reduces arrow casualties in a scenario and expires on time.
  Done 2026-09-06: `il_data::ability` (`Ability`, `Effect` tagged by `type`, `Targeting`, `Stat`, `Stacking`; non-executable kinds and zero durations rejected in `resolve`), `ability.schema.json`, `Registries.abilities`, `UnitType.abilities` resolved to handles plus `energy_max`/`energy_regen`; `il_sim_battle::abilities` (`use_ability` at Stage 0 with `RejectReason::Ability { why: AbilityFail }`, `status`, Stage 12 `ability_tick`), `Energy`/`Statuses`/`Cooldowns` components, `StatMults` cached per regiment and wired into melee, ranged, statistical shots, soldier and anchor speed, fatigue and the morale tick; the milestone's whole layout declared (`Combat.withdrawn`, side flags, `BattleFlow`, `Visibility`; `SNAPSHOT_VERSION = 7`, goldens re-baselined); `rome:testudo` (armour ×3.5 after tuning from ×2), `greece:shield_wall`, `persia:war_cry`; Z/X/C hotkeys and the card's ability and status lines; harness `mean_loss_below` and row 8 `volley_testudo.json5`; `tests/abilities.rs`.

- [x] **T2-060 Line of sight and fog of war** · M · Refs SIM-VIS-001..006, REQ-SIM-050..053, TDD §8.4
  `Visibility` resource, round-robin per-faction update, heightmap sampling along segments, forest concealment, memory for UI ghosts; targeting, abilities, and ranged obey visibility; `reveal_deployment` setting.
  **Done when** a regiment behind a hill is not targetable and becomes visible when the hill is crested.
  Done 2026-09-06: `visibility.rs` (per-side masks and memory, `los_radius`, `segment_clear`, `regiment_visible`, Stage 8 `visibility_update` staggered by side, `recompute_all` in `new`); `LoadedMap.mean_height`; `NotVisible` for `AttackRegiment` and `FireMode::Target`, hidden targets refused by `UseAbility`, ignored by fire-at-will and `AttackMove`; `BattleView::{visible, visible_regiments, seen, los_radius}`; the window hides what the local player's side cannot see and draws ghosts, `Ctrl+F5` overlay; `tests/visibility.rs` (the hill pair found by scanning the map, the forest, stagger and memory, `AttackMove`, 1 vs 8 threads with a mid-period restore) and a render fog test. Keyed by side, not faction (plan decision 12); melee and morale unfiltered (decision 14). The fatigue determinism fixture now attack-moves: on ground below the map's mean height a hastati regiment's radius is about 184 m, so its tick-1 `AttackRegiment` at 200 m was refused as `NotVisible`. Bands unchanged (13/13, the volley means as in T2-050).

- [x] **T2-070 Battle phases: deployment, battle, pursuit, ended** · M · Refs SIM-FLOW-010..017, REQ-SIM-030..034, 036
  `Phase` transitions at Stage 16; `Deploy`, `ConfirmDeployment` with zone checks and auto-placement; timer; defeat detection; `Withdraw` with `Withdrawing` FSM state; pursuit timer; reinforcement groups spawning in Column at edges; `Surrender`. Remove the Phase 0 temporary `RegimentSetup.position` field.
  **Done when** a scripted battle passes through all four phases and emits `PhaseChanged` events in order.
  Done 2026-09-06: `flow_battle.rs` (Stage 16 `battle_flow`: engine-AI confirmations, the deployment end and timeout, reinforcements in Column at their edge, defeat detection, Pursuit and Ended with the timeout verdict of plan decision 18), `Stage::runs_in` (Deployment runs stages 0/6/8/16/17, Ended 0/17), `result::compute` behind `Ended { result }`; `Deploy` zone check (`OutsideDeploymentZone`), `ConfirmDeployment`, `Surrender`, `Withdraw` (soldier-driven march at March, `Combat.withdrawn`, `SoldierWithdrew`); `ReinforcementGroup.edge: MapEdge` validated against the map; `RegimentSetup.position` kept as the pre-deploy override (OQ-9): fully placed setups start in Battle as before, others auto-place a battle line at the zone centre and start in Deployment. App: right-click/drag deploys, Enter confirms, phase line, result window, stepping stops at Ended; `il_cli run` prints `# ended`. `tests/phases.rs`, `tests/scenarios/phases_all_four.json5` in the determinism corpus, `tests/mods/timeout_most_soldiers`. The melee-target attack fixture moved to `close_sides` (a fog miss of T2-060). Restore no longer rederives `Combat.engaged` from the FSM (it is stored state read at Stage 9; Stage 14 may rout the soldiers later in the same tick), which a mid-pursuit restore exposed. A battle with fewer than two sides has no verdict, and a side whose every regiment routs is defeated at once even if it rallies later.

- [x] **T2-071 `BattleResult`, scenario files, `il_cli autoresolve`** · M · Refs SIM-FLOW-018, 019, REQ-SIM-061, 063, TDD §9 auto-resolve path
  Compute survivors, fled, killed, experience, ammo, general fate, loot; `BattleWorld::result()`; `il_cli autoresolve <setup.json5>` runs AI versus AI headless and prints the result as JSON.
  **Done when** result totals reconcile with initial counts for every scenario in the test set.
  Done 2026-09-06: `result::compute` completed (experience points per plan decision 19, ammo as the living soldiers' sum, the general's fate with `lost` = another side won, loot for the winner, `arrived` for pending groups) behind `BattleWorld::result()`, available at any tick with `winner` only once Ended (decision 23); `il_cli autoresolve` (`autoresolve.rs`, scripted commands until T2-082, exit 2 when the cap cuts the battle short); the band harness stops a seed at Ended; SDK §4.13 scenario-file table. `tests/tests/result.rs` reconciles every scenario and band file; `tests/result.rs` and `crates/il_cli/tests/autoresolve.rs`. `BattleFlow.ended_at` freezes `duration_ticks` at the end (a second hash field this milestone; goldens re-baselined, `SNAPSHOT_VERSION = 8`).

### AI — `il_ai` and battle AI

- [x] **T2-080 Utility-AI framework** · M · Refs SIM-AI-001..003, TDD §8.5 `il_ai`, REQ-AI-001, 005, 006
  `Consideration`, `Curve` (linear, quadratic, logistic, step), `ActionDef`, `AiActionSet` content kind, `InputProvider`, deterministic `select` with order tie-break, cadence helpers, `AiProfile` content kind. Content: `content/ai/regiment_default.json5`, `army_default.json5`, `profiles/default.json5`.
  **Done when** curve golden tests pass and selection is stable across threads.
  Done 2026-09-06: data kinds in `il_data::ai` (`AiActionSet` under `content/ai/actions/`, `AiProfile` under `content/ai/profiles/`, closed `InputId` and `ActionKind` vocabularies, `Consideration.scale`, load diagnostics for scope, names, abilities and the one-set-per-scope rule; `Faction.ai_profile_handle`), the two schemas, `il_ai` (`evaluate` with the algebraic logistic, `score` with lazy multiplicative noise, per-channel `select` with thresholds and list-order ties, `due`; golden and eight-thread tests), `il_sim_battle::ai` (`AiState { outbox, plans }` hashed and snapshotted, `AiEnabled`, `ArmyPlan`/`Role`/`Stance` declared, Stage 1 `ai_decide` stamping `tick + 1` / `PlayerId(255)`, `step` feeding the outbox, `StepOutput.ai_commands`, `set_ai_enabled`, Stage 1 in the Deployment stage set, `SideSetup.ai_profile`, `SNAPSHOT_VERSION = 9`, goldens re-baselined once for the milestone), `rome:default_ai` with `rome:army_default` and `rome:regiment_default`, `rome:square` on hastati and hoplites, §15.4. The Deployment and Battle arms are stubs until T2-081/082.

- [x] **T2-081 Regiment AI and deployment** · M · Refs SIM-AI-020..022, TDD §8.5 inputs
  `InputId` enum and `RegimentContext`; actions engage, hold, fall back, use ability, switch formation, fire mode; AI deployment in a battle line; commands emitted for `tick + 1` under the AI player id.
  **Done when** an AI regiment forms Square against approaching cavalry and Phalanx when engaged frontally in scripted tests.
  Done 2026-09-06: `ai/inputs.rs` (`SideSnapshot` of own and visible enemy rows per tick, `RegimentContext: InputProvider` for the SIM-AI-021 inputs, distances raw in metres), `ai/regiment.rs` (movement, formation, fire and per-slot ability channels with the applicability rules, command hygiene, `Flank`/`Committed` role overrides, the bodyguard's `follow_centroid`), `ai/deploy.rs` (SIM-AI-020 battle line with skirmishers ahead, cavalry on the flanks, the bodyguard behind; `Deploy`s plus `ConfirmDeployment`), Stage 16's engine-AI auto-confirm removed; `il_app --ai <player>`, `Ctrl+F6` `debug_ai` overlay and title stances, AI commands in the session log; `tests/ai.rs` (square at 40 m, phalanx within two periods of `Engaged`, deployment geometry, engage once, hold fire behind a friend, testudo under javelins, fall back, the bodyguard, zero rejections over a fight, 1 vs 8 threads with a restore, replay with the AI off). Movement bases retuned (engage 1.5, hold 0.25) so an even enemy inside about 25 m draws an attack.

- [x] **T2-082 Army AI** · L · Refs SIM-AI-010..014, REQ-AI-003 · Closed by T3-010 (2026-09-10, `ai_vs_passive` 36/50 and `ai_vs_charge` 41/50 in release; the criterion set to at least 70 % of 50 seeds by the owner, T3-011; the tuning finding below stands as history)
  Stance selection, battle line advance with skirmishers forward then behind, cavalry flank groups and charge trigger, defend on high ground, retreat with cavalry screen, reserves commitment.
  **Done when** the AI army beats a passive player army (Phase 2 exit criterion) in 100 % of 20 seeds and beats a "charge everything straight ahead" scripted opponent in over 60 %.
  Built 2026-09-06, **done-when not yet met**: `ai/army.rs` (`ArmyContext` inputs, `choose_stance` with the hysteresis margin, `build_plan`: roles, the line through `arrange_group` deepened to the enemy frontage and stepping toward the enemy's nearer wing while its laggards are within twice `line_tolerance`, the stand-off phase at `approach_distance` while the missile units shoot from beyond the enemy's reach and until the line is fresh, the charge from `charge_trigger_dist` at run, reserves with commitment, flank groups, counter-charges on defend, the fixed cavalry screen and `Withdraw`s on retreat, `highest_ground` for defend, every slot pulled to passable ground), the plan stored in `AiState` before the regiments decide; non-line roles never pick their own fights; a bodyguard with nobody left to guard fights as a line regiment; `il_cli autoresolve --ai all|none|<players>` (default all); `tests/scenarios/ai_skirmish_300.json5` in the determinism corpus; `tests/ai_army.rs` (nine tests) and the CLI test; profile tuned (`charge_trigger_dist` 60, `flank_offset` 40, `advance_step` 8), army set tuned (attack base 1.5, retreat 1.2 with its curves at 0.35), the `charging` input keeps the testudo off the run in. Bands (20 seeds, release, 2026-09-06): `ai_vs_charge` 16/20 (needs 12), `ai_vs_passive` 3/20 (needs 20). Finding for review (plan R1): against an equal, pre-placed army whose three hastati regiments keep their pila and whose velites and archers shoot at will, the assault meets a casualty-rate shock at contact (SIM-MOR-010) that breaks the attacker as often as the defender, whatever the approach; every AI-side tactic tried (matching the frontage, striking a wing, standing off with the archers, resting before the close, marching, running the last 60 m, holding the skirmishers out of reach, an early cavalry charge on the missile units) moved the band by a few seeds at most. The remaining levers are the morale and missile tunables (§15.1) or the band's army composition, both the owner's call.
  Tuning pass 2026-09-07 (plan decision 2, six iterations of 20 seeds on `ai_vs_passive`, each lever a mod folder on top of `game/`): the morale levers `w.casualty_rate` −4 with `casualty_rate_ref` 0.08 gave 9/20, `w.winning` +3 with `safe_radius` 80 gave 4/20, `charged_penalty` 12 gave 3/20; the profile levers `aggression` 0.8, `reserve_fraction` 0 and `charge_trigger_dist` 40 gave 5/20 alone and 6/20 with the first morale lever; resting closer (`approach_distance` 100, `skirmish_range_frac` 0.85, `charge_trigger_dist` 40, `advance_step` 12) with that lever gave 0/20, the line resting under the enemy archers. The fallback army of plan I15 (the passive side without its archers and with two hastati regiments, 441 against 621) gave 13/20 with the rules as they were and 16/20 with the first morale lever (alone or with the profile levers). Nothing kept: the best lever (`w.casualty_rate` −4 with `casualty_rate_ref` 0.08) lifted the passive band to 9/20 (15/50) and left rows 1 to 8 holding at 50 seeds (`ai_vs_charge` 43/50), but it breaks T2-041's done-when (a regiment losing 30 % in 10 seconds no longer passes through Broken into Routing: `tests/morale.rs`), an accepted rule, so it is recorded for the owner's decision and the rules stay as they were. What the timelines show (a throwaway per-200-tick dump of every regiment's count, morale state, order, position, fatigue and plan role): the army walks to `approach_distance` in about two minutes, then rests there for a further two to three minutes because its archers' stand-off slot lies 0.9 × range from the *nearest* enemy (the loose velites in front of the line), where twenty volleys kill two men; the line only closes once the archers are spent and joined to it; it charges at fatigue 0.4 from the run-in and reaches 1.0 inside a minute of melee (`rate_run` 0.020/s, `rate_fighting` 0.015/s) against a line that started at 0, so the whole assault routs even where it was winning locally. The fatigue rates and the stand-off rule were outside the agreed levers; the criterion stays open for the owner's decision (relax it, rework the stand-off and the fatigue rates, or carry it into Phase 3).

### UI — battle UI and menus

- [x] **T2-090 Battle UI** · L · Refs REQ-UI-001, 003, 006, TDD §11 panels
  Regiment cards with strength, morale state, fatigue state, ammo; command card with orders, formations, abilities, fire modes, withdraw; minimap with fog and regiment blocks; clock, speed, pause; casualties; deployment tray with confirm; scalable text at 1080p and 1440p; all strings through `Locale`.
  **Done when** a full battle can be fought with mouse only, and a `--show-keys` run shows no literal strings.
  Done 2026-09-06: `il_ui::{cards, command_card, casualties, minimap, pause_menu}` (the card column with strength bars over the new `RegimentRow.initial`, morale dots, fatigue, mean volleys left as the "ammo", engaged marks and control groups; the command card with every key order as a button and the group-formation presets, which re-lay the whole side in its zone during the deployment; the casualties line from the session's event tallies; the ≤ 256 px minimap fogged outside the observer side's `los_radius` discs because the sim keeps per-regiment visibility, not a fog grid; the pause menu with Surrender), `UiIntent::{AttackMove, AttackRegiment, Withdraw, GroupPreset}`, `pick_enemy_regiment`, the armed attack-move cursor (`T` or the button, then a left click), `order_withdraw` (`Shift+H`), `pause_menu` (Escape, replacing `quit_to_menu`), the deployment's Confirm button, the egui zoom factor from the window height (REQ-UI-006), `il_app::battle_ui`. Tests: `crates/il_ui/tests/{orders,pick,minimap,panels}.rs`, the session's tally test, `locale_keys.rs` over every il_ui module. REQ-INP-003's attack-move and withdraw (listed as Phase 1) are met here. The mouse-only battle is the docs/08 §4f checkpoint, owed to the owner's eyes.
  *Command twin (T4-052, 2026-12-09; the tick stands):* `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats` (a battle by the mouse alone, from the custom battle form to the result screen), `cargo test -p il_app --test walkthroughs the_battle_panels_check` (the cards, the minimap's two buttons, the command card's buttons, a right click on an enemy) and `cargo test -p il_app --test script show_keys_shows_only_keys` (23 trees under `--show-keys`, no word in any); docs/08 §1a, rows §4f.1 to §4f.8.

- [x] **T2-091 Main menu, custom battle setup, settings, result screen** · M · Refs REQ-UI-004, 007, REQ-INP-005
  Map picker from the registry, side and roster builder, seed, weather; settings for bindings, video, audio; battle result screen from `BattleResult`.
  **Done when** a custom battle can be set up and fought without editing files.
  Done 2026-09-06: the main menu's root (custom battle, scenario file, load battle, settings, exit) and screens (`il_app::state::MenuScreen`, `il_app::menus`); `il_ui::custom_battle` (map, weather from `weather_allowed`, seed, time limit, 2..4 sides with faction, controller You / Engine AI (player 255) / Idle, general, roster rows; `to_setup` with its errors; Start opens in Deployment, Save writes a scenario file); `il_ui::settings` and `il_app::settings` (`settings.json5` under the config dir found through the environment, `--settings`; Video, Audio, Bindings tabs with chord capture, Reset and conflict flags; Apply and Save; the same screen from the pause menu); `il_ui::load_screen` over `saves/*.ilsv` headers; `il_ui::result_screen` (per-regiment table named through the setup, the replay path, Rematch = `seed + 1`) replacing the T2-070 window; `Transition::StartSetup`. Tests: `crates/il_ui/tests/custom_battle.rs`, `crates/il_app/src/{settings,menus,state}.rs`. Checkpoint: docs/08 §4f step 8 (build in the menu, fight, result, rematch), §2a (rebind a key and see it survive a restart).
  *Command twin (T4-052, 2026-12-09; the tick stands):* `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats` sets the custom battle up by clicks and fights it to the result screen, and `cargo test -p il_app --test script rebind_passes_and_repeats` changes a binding on the settings screen and finds it in the file (docs/08 §1a, rows §2a, §4f.7, §4f.8).

### AUD — audio

- [x] **T2-100 Audio event bus and zoom mixing** · M · Refs REQ-AUD-001, 002, TDD §12
  `kira` engine, `SoundSet` content kind, `EventRouter` consuming `StepOutput.events` with voice rate limits, battle-roar loop gain from engaged count, placeholder samples.
  **Done when** the sim has no audio dependency (dependency-rule test) and a charge is audible at near zoom while far zoom plays only the roar.
  Done 2026-09-07: `il_data::sound_set` (`SoundSet` under `content/sounds/`, the closed `SoundEvent` list, `sound-set.schema.json`, `Faction.sound_set`), `crates/il_audio` (`EventRouter`: event → sound key, `(tick + id) mod n` variants, the camera listener with culling and panning, per-event intervals and voice caps and the global cap; `AudioEngine` over kira 0.12.4 with the main/effects/roar/music tracks; `NullSink`), `il_cli gensound` (eighteen synthesised WAVs under `game/assets/sounds/`, 536 KB, and `game/content/sounds/battle.json5`; the factions name `rome:battle`, `persia:cavalry` overrides its charge and death), `il_app::audio` (device or `audio disabled: …`, the frame's events routed after the render snapshot, the Audio tab live, `--mute`); `dep_rules.rs` lists `il_audio` as a presentation crate (wgpu, winit, egui forbidden) and the sim crates still forbid every audio crate. Tests: `crates/il_audio` (12), `gensound` (4), `dep_rules`. The near/far half of the done-when is the docs/08 §4h check for the owner's ears; the router test pins it (effects gain 0 at `zoom.far`).
  *Command twin (T4-052, 2026-12-09; the tick stands):* `cargo test -p il_app --test audio_log` holds the audible half on the sound log (T4-033): every charge a shout at near zoom, only the roar at the strategic zoom and following the engaged count, nothing from outside the listener's range, the rate limits (docs/08 §1a, row §4h).

### APP — integration

- [x] **T2-101 Replay recording** · S · Refs REQ-SAVE-005 (early), TDD §14 `Replay`
  Record `BattleSetup` plus the per-tick command stream and per-tick hashes to `replays/<timestamp>.ilrp` during every battle (Phase 3 adds checkpoints and the viewer). `il_cli replay --verify` re-simulates and compares hashes.
  **Done when** a replay of a full AI-versus-AI battle verifies.
  Done 2026-09-06: `il_save` (the ILSV container: JSON header with engine and schema versions, mods, content and mod-list hashes, a UTC timestamp and `compression: "none"`; postcard `Replay` and `BattleSave` bodies; `verify`), the session as recorder (fed commands and the engine AI's kept apart, plan I1, so playback and verification run with the AI on and match bit for bit; one hash per tick), `il_app` writes `replays/<stem>-<stamp>.ilrp` once per battle at Ended, Quit, a load over it and the window closing, `--replay` watch-only playback with the hash check in the title, quick save/load (`Ctrl+S`/`Ctrl+L`, `saves/quick.ilsv`; REQ-SAVE-006 on the Phase 2 list), `Transition::LoadSave`; `il_cli replay [--verify] [--force]` and `autoresolve --record-replay`; the nightly records `ai_skirmish_300` to its end and verifies it on eight threads. Tests: `il_save` unit tests, `crates/il_app/src/session.rs` (a recording verifies on 1 and 8 threads, a corrupted hash names its tick, save at 400 / load / hashes to 800 equal and the loaded replay verifies from 0, playback), `crates/il_cli/tests/replay.rs`. Casualties on the HUD now derive from the regiment rows so they survive a load. `ai_skirmish_300` to its end (release, 1 thread): see the nightly job's log.

### TEST — scenarios and performance

- [x] **T2-110 Scenario outcome harness** · M · Refs REQ-TEST-004, Simulation Spec §15.3, TDD §17
  `il_cli bands` (`crates/il_cli/src/bands.rs`) runs each scenario in `tests/scenarios/bands/` for 50 seeds headless, evaluates the band assertions written in the scenario file's `bands` block (winner fraction, casualty ranges, contact- and rout-timed clauses), and prints a table; `tests/tests/scenarios.rs` drives it (`#[ignore]`, nightly workflow).
  **Done when** the harness runs the §15.3 rows 1 to 4 (encoded here with their melee clauses active and their rout clauses inactive until T2-041); each later row is encoded by the task that makes it possible (T2-031, T2-032, T2-043) and a failing band is turned into a tuning entry with the default adjusted and recorded in Simulation Spec §15.
  Done 2026-09-04: harness, four band files, nightly workflow; the bands themselves fail until T2-021 lands melee resolution (AttackRegiment is rejected until T2-020), which is expected at this commit. Rows 5 and 6 were encoded by T2-031 and T2-032 (per-file `bands.mods` and the cross-file `mean_loss_matches` clause).

- [x] **T2-111 10k performance pass** · L · Refs REQ-PERF-002, TDD budget table
  Profile the full 10k battle scenario (`tests/scenarios/perf_10k.json5`); bring every stage within its budget so the tick is under 25 ms; typical fixes: parallelise targeting, reduce grid query allocations, batch morale queries on the anchor grid, cap projectile landing work per tick.
  **Done when** the benchmark baseline is updated and CI's +20 % gate is green at 10k.
  Done 2026-09-07: `tests/scenarios/perf_10k.json5` (5,000 a side in 25 regiments of 200 plus bodyguards; side 0 attack-moves into the engine AI's side 1 at tick 20, because two engine armies never closed: a 25-regiment battle line is wider than the 800 m map and the army AI's advance never settles, a Phase 3 item for the army AI); `il_cli bench --scenario <file>` (keyed by the file's stem, 1,200 ticks by default, stops at `Ended`); the fight measured 14.3 ms mean / 19.6 p95 before and 13.3 / 18.3 after the semantics-preserving fixes (the melee gate's extents from one table scan, anchor-grid queries with a caller scratch, the targeting pass writing only on change, the fatigue tick's regiment table, the morale tick's per-entry side table and parallel gather), with the `il_cli run` hash logs of `perf_10k`, `ai_skirmish_300` and `move_reform_2000` identical before and after; every combat stage inside its 20k budget at 10k (Targeting 1.5, Morale 0.6, Fatigue 0.4 ms); Collision and Steering stay Phase 3 (SAD T-10). Baseline re-recorded for every key in one sitting (3.52 / 14.45 / 30.50 ms at 2k / 10k / 20k, `perf_10k` 13.33 ms); `--strict` passes on the target machine by construction; CI runs the `perf_10k` comparison warn-only after the 2k line. `docs/evidence/phase2/{machine,bench_perf_10k}.md`; TDD budget table Phase 2 columns. Pulled forward from T2-112 so this commit's test suite stays short: `Scenario.determinism: { ticks, snapshot_at }` (default 10,000 / 5,000) and the determinism test reading it; `perf_10k.json5` runs 800 / 400 in the debug build.

- [x] **T2-112 Determinism coverage** · S · Refs REQ-TEST-002
  Add `full_combat_10k.json5` and the seven band scenarios to the determinism test set; run at 1 and 8 threads with snapshot/restore mid-battle.
  **Done when** they pass.
  Done 2026-09-07: `full_combat_10k` is `tests/scenarios/perf_10k.json5` (T2-111); the ten band files carry `determinism: { ticks: 1500, snapshot_at: 1000 }` and run through the band harness's `SeedDriver` (`il_cli::bands`, shared with `run_seed`: the general kills before a tick, the morale pins after it, the hash after the pins), so the corpus is what the nightly measures; the 10k fight runs 800 / 400 in the debug build and 1,500 ticks in CI's release double-run (`--hash-every 100`). `tests/tests/determinism.rs` holds three corpora as three tests (classic, bands, the 10k fight) so cargo runs them side by side; band and perf files, AI-driven with the documented one-tick race, assert identical rejection counts per tick across the compared runs instead of none (plan I13). The whole debug-build test file takes about 8 minutes on the target machine (docs/08 §8).

- [x] **T2-113 Docs update** · M
  Record tuned defaults in Simulation Spec §15, measured budgets in the TDD table, any new ADR in the SAD, and resolve OQ-6 (deployment fog) and OQ-8 (audio crate) in the PRD.
  Done 2026-09-07: Simulation Spec §15.1 and §15.3 carry every tuned default and the last measurement of every row (the T2-082 pass included); the TDD budget table holds the Phase 2 columns (T2-111); no new ADR (the milestone changed no architecture: SAD §12 T-5 gains the main-thread note, T-10 the fight numbers, T-11 and T-12 the audio crate); OQ-6 was resolved by T2-060 and OQ-8 by T2-100, both marked in the PRD, whose §30 records Phase 2's state; `tests/tests/rules_fields_read.rs` closes T2-010's grep check; `docs/evidence/phase2/` holds `machine.md`, `bench_perf_10k.md`, `bands.md` and the owner's `profiler_10k.png`; the Must-requirement audit sits under the exit checklist.

### Phase 2 exit checklist

- [x] 10,000 soldiers fight to a conclusion at 60 FPS with the sim tick at or under 25 ms (profiler screenshot under `docs/evidence/phase2/`). Headless: `perf_10k` at 13.3 ms mean / 18.3 p95 in the fight (T2-111, `bench_perf_10k.md`); `autoresolve --ai none` runs it to its end by the timeout verdict. The owner's `profiler_10k.png` (2026-09-14, `cargo run --release -p il_app -- tests/scenarios/perf_10k.json5 --threads 8 --single-thread-render`, the Phase 2 path with the renderer on the main thread since T3-030): frame 16.69 ms at 60 FPS, tick 13.55 ms last / 14.78 mean / 18.24 max over 60 ticks, main thread 4.58 ms build plus 11.69 ms render, 0 dropped, at tick 7,163 in the Pursuit phase with 5,301 alive (4,492 drawn).
- [x] The AI wins against a passive player (T2-082): `ai_vs_passive` 3/20 seeds on 2026-09-07 in release after the tuning pass (the fallback army of plan I15 13/20); see the T2-082 finding. Decided 2026-09-10 (T3-011): the criterion is at least 70 % of 50 seeds, the band file and Simulation Spec §15.3 row 9 carry it; T3-010 measured 36/50 (72 %) and the nightlies of 2026-09-11 to 2026-09-13 hold it.
- [x] Scenario band tests pass (T2-110): 2026-09-07 in release, `bands.md` (14 pass, 1 fail: the AI passive row). The nightly of 2026-09-07 to 2026-09-10 failed on the zero-rejection assert as well (T3-011 split it: scripted files none, AI-driven files the same rejections twice). Green since the scheduled nightly of 2026-09-11 (run 34575284955); the two consecutive nights T3-011 asked for were 2026-09-12 (34680907844) and 2026-09-13 (34746230209).
- [x] Determinism test passes with all combat systems at 1 and 8 threads, including snapshot/restore (T2-112): the classic corpus, the ten band files and the 10k fight, 2026-09-07.
- [x] A recorded replay verifies (T2-101): the in-process tests record and verify the AI skirmish on every push; the nightly records it to its end and verifies on eight threads (first run owed after the push).
- [x] Every Phase 2 Must requirement is satisfied: REQ-PERF-002, 008, REQ-SIM-030..032, 035, 040, 060, 061, 063, REQ-FORM-006, REQ-PATH-004, REQ-CMBT-001..005, 007, 010..013, 015, 020..022, REQ-ABIL-001, 002 (buff/debuff), REQ-MOR-001..006, REQ-FAT-001..004, REQ-AI-001, 003, 005, 006, REQ-UI-001, 003, 006, 007, REQ-AUD-001, REQ-NET-008, REQ-SAVE-006. Met by the UI milestone (2026-09-06): REQ-UI-001, 003, 006 (T2-090), REQ-UI-004, 007 and REQ-INP-005's settings UI (T2-091), REQ-SAVE-005's recording and playback and REQ-SAVE-006 (T2-101: the save/load hash-equality test).
  Audited 2026-09-07 against the code. REQ-PERF-002: the 10k fight's tick 13.3 ms mean (`bench_perf_10k.md`; the 60 FPS half waits for the owner's screenshot). REQ-PERF-008: `projectile_cap` 8,192 with the statistical fallback (T2-030/032, row 6). REQ-SIM-030..032, 035: the four phases, `Deploy`/`ConfirmDeployment`, the timer and its verdict, `Withdraw` (T2-070, `tests/phases.rs`). REQ-SIM-040: `BattleSetup.reveal_deployment` (T2-060, OQ-6). REQ-SIM-060, 061, 063: `BattleSetup` / `BattleResult` / scenario files (T2-071, `tests/tests/result.rs`). REQ-FORM-006: `SetFacing` wheel versus about-face (T1-045) and the AI's formation switches (T2-081). REQ-PATH-004: escape flow fields (T2-042). REQ-CMBT-001..005, 007, 010..013, 015, 020..022: melee, ranged, projectiles and the cap, generals and auras (T2-020..043, rows 1 to 7). REQ-ABIL-001, 002 (buff/debuff): T2-050, row 8. REQ-MOR-001..006: T2-041/042, rows 1 to 4. REQ-FAT-001..004: T2-040, `tests/fatigue.rs`. REQ-AI-001, 005, 006: T2-080/081 (`crates/il_ai/tests`, `tests/ai.rs`); REQ-AI-003 (the army AI beats a passive player) was open after T2-082 (`ai_vs_passive` 8/50, `ai_vs_charge` 36/50) and is **met** by T3-010 (36/50 and 41/50 on 2026-09-10 against the owner's criterion of at least 70 % of 50 seeds, T3-011; Simulation Spec §15.3 rows 9 and 10). REQ-UI-001, 003, 006, 007: T2-090/091. REQ-AUD-001: T2-100 (`dep_rules.rs` keeps audio out of the sim; the router tests). REQ-NET-008: `TransferControl` (T0-031, the `--ai` hand-over in T2-081). REQ-SAVE-006: T2-101's save/load hash equality. Deviations on record: REQ-AUD-002 (zoom mixing) is a Should of Phase 3 and is built (T2-100); the 60 FPS clause of the exit criterion was measured on 2026-09-14 with the renderer on the main thread (SAD T-5, closed by T3-030 the same week); REQ-AI-003 as above.

The three boxes above that were open at the Phase 2 docs audit were closed by the carry-over tasks T3-010 to T3-012 in [09](09-tasks-phase-3-5.md#carry-over-from-phase-2) (the army AI rework, the nightly assert, the owner's screenshot).

Phase 2 completed 2026-09-14: CI run 34783604596 on `main` (commit a9c7bf1) is green; every box above is ticked.

---

## After Phase 2

Phase 3 (scaling), Phase 4 (the agent interface, added 2026-12-07) and Phase 5 (campaign layer, MVP) have their own list, [09-tasks-phase-3-5.md](09-tasks-phase-3-5.md), written 2026-09-10; it opens with the carry-over tasks that close the three open boxes above.

## Agent-first review of Phases 0 to 2 (2026-12-07)

PRD v0.3 makes an AI agent the engine's main user and asks that every done-criterion be a command an agent can run and read (REQ-TEST-007). Nothing in this list is unticked by that: the work stands. What the review found is which boxes rested on the owner's eye or ear and so have no command an agent could re-run today; each gets its command twin in Phase 4 (T4-052), and a twin that fails is a bug, not an untick. The full reading of the built engine from the agent's side is the [Agent Interface Spec §3](10-agent-interface-spec.md#3-what-is-built-seen-from-the-agent-review-of-2026-12-07).

| Task or box | What rested on the owner | Command twin |
|---|---|---|
| T1-062 and the Phase 1 exit's drag-formation check (docs/08 §4, never signed off) | Eyes on the window | `cargo test -p il_app --test script drag_formation_passes_and_repeats` (T4-031; docs/08 §1a, rows §4.1 to §4.5) |
| T1-083 and the Phase 1 exit: 2,000 soldiers at 60 FPS (`profiler_2000_moving.png`) | A screenshot of the profiler | The first command of docs/08 §5b; its report `docs/evidence/phase3/perf_2k.json` holds `fps.mean >= 60` and `tick_ms.mean <= 10` on the target machine (T4-032) |
| T2-090, T2-091: the battle UI, the menus, the mouse-only battle (docs/08 §4f, §2a) | Eyes on the window | `cargo test -p il_app --test script mouse_only_battle_passes_and_repeats`, `cargo test -p il_app --test script rebind_passes_and_repeats`, `cargo test -p il_app --test script show_keys_shows_only_keys` (T4-031) and `cargo test -p il_app --test walkthroughs the_battle_panels_check` (T4-052); docs/08 §1a, rows §2a and §4f.1 to §4f.8 |
| T2-100: the audio check (docs/08 §4h) | Ears | `cargo test -p il_app --test audio_log` (T4-033; docs/08 §1a, row §4h) |
| T2-111 and the Phase 2 exit: 10,000 soldiers at 60 FPS (`profiler_10k.png`) | A screenshot of the profiler | The second command of docs/08 §5b; its report `docs/evidence/phase3/perf_10k.json` holds `fps.mean >= 60` and `tick_ms.mean <= 25` on the target machine (T4-032) |
| The melee, volley, rout, hill and AI walkthroughs (docs/08 §4a to §4e) | Optional eyes; unit tests and bands already gate these tasks | `cargo test -p il_app --test walkthroughs` (T4-052): `the_melee_check`, `the_volley_check`, `the_rout_check`, `the_hill_check`, `the_ai_check`, each an application script played without a window; and `the_save_load_and_replay_check` for §4g (docs/08 §1a) |

Everything else in Phases 0 to 2 was already gated by tests, hash logs, bands or CI, which is why an agent could build it. The third column was a plan until 2026-12-09; since T4-052 it names the commands, and `cargo test -p il_tests --test docs_rules every_check_names_its_command` fails when one of them names a test or a file that is not there.
