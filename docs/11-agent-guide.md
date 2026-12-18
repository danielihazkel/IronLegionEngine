# Iron Legion Engine: Agent Guide

**Version:** 1.0 · **Status:** As built (T4-060) · **Owner of:** the path from a brief to an accepted game

Building a game: start here. This guide is the path and its commands. The detail lives where it is owned: `docs/08-how-to-run.md` §5 for each tool, `docs/10-agent-interface-spec.md` for the contracts, `docs/06-modding-sdk-spec.md` for content, `docs/03-simulation-spec.md` for the rules of battle.

Run every command from the repository's root. In running text a line such as `il_cli explain --list` is short for `cargo run -q -p il_cli -- explain --list`, and `il_app` lines likewise. The examples build a game called `demo`; tests run them and parse every line (`cargo test -p il_cli --test guide`, `cargo test -p il_app --test guide`).

## 1. What done means

A game is a folder `games/<id>/`: a mod root with an `accept.json5`. It is done when all of this holds:

1. `il_cli accept games/demo` passes in full. A brief that ships minimums (`docs/briefs/<id>.accept.json5`) is passed with `--brief-manifest`.
2. `il_cli guard` passes: the engine is whole, and the guard accepts your game too.
3. Your branch `game/<id>` is pushed, its CI run is green in every job, and the nightly workflow dispatched on the branch is green (§10).
4. `BUILD_REPORT.md` in the game folder is true.

Nobody answers questions. Where the brief is silent, decide and write the decision in the build report. Do not stop before done. If a part cannot be done, the report says exactly which and why.

Nobody approves a command either. A run with nobody watching may edit files, run `cargo`, and use `git` on its own branch (`.claude/unattended.settings.json`); what needs an approval is refused, and a refused call is refused again if repeated. So change files with your editing tools, not the shell, and keep a shell call plain: no `cd` joined to a command that writes, no redirect into a file, no in-place `sed`, no inline script, no delete by wildcard. A pipe into another program, a `$?` and a `git` subcommand the list does not name can be refused too: read and search files with your reading and searching tools, and push with the branch named, as §10 shows (a bare `git push` is refused). A long command (the full acceptance, the guard) runs in the background; you are woken when it ends.

## 2. The loop

```sh
cargo run -q -p il_cli -- new game demo
cargo run -q -p il_cli -- validate games/demo --deny-warnings
```

The scaffold is a small complete game: it validates, fights, draws and passes acceptance as it is. Its `CLAUDE.md` maps the folder. Put the brief in `BRIEF.md`, raise `accept.json5` to what the brief asks, then grow the game a step and a commit at a time, with the quick acceptance (§7) green between steps.

The scaffold's two factions and its map are placeholders to replace; `new game demo --bare` starts without them. `assets gen` and `map apply` record what they made (`assets_src/made.json`, `maps_src/made.json`): when you remove or rename a recipe or a map script, run the tool with `--prune` and it deletes what the old one had made, and nothing else. A unit, a faction or a scenario you remove is a file you delete yourself.

**Content** is JSON5 under `content/` (SDK §4). Ask the engine instead of guessing:

```sh
cargo run -q -p il_cli -- describe kinds
cargo run -q -p il_cli -- describe registry --kind units --content-root games/demo
cargo run -q -p il_cli -- describe rules --content-root games/demo
cargo run -q -p il_cli -- schema unit-type
cargo run -q -p il_cli -- schema --list
```

What a new thing touches:

- **A unit type:** `content/units/`, a sprite recipe (below), its faction's `roster`, its name in `locale/en.json5`. A chariot or horseman is `category: "cavalry"`; `skirmisher` units stand ahead of the line under the engine AI, `ranged` ones behind it.
- **A general:** every side of a scenario names one (`general`), a unit type of `category: "general"`, as the scaffold's captains are; he rides in the regiment its `bodyguard` names (SIM-GEN-001).
- **An ability:** `content/abilities/`, the unit's `abilities` list, and a `use_ability` action in `content/ai/actions/regiment_default.json5`, or the engine AI never uses it.
- **Terrain:** the game's own `content/zones/terrain.json5` sets what marsh, forest or a ford do; a map script paints them.
- **Every string a player reads** is a key in `locale/en.json5`. The engine's own labels and keys are inherited; `cargo run -q -p il_cli -- describe interface` lists them, and the game names one only to change it.

**Assets** are made from recipes: `assets_src/` in, `assets/` and `content/sprites/` out (docs/08 §5i, docs/10 §8).

```sh
cargo run -q -p il_cli -- assets gen games/demo
cargo run -q -p il_cli -- assets lint games/demo
cargo run -q -p il_cli -- assets sheet games/demo --faction demo:north --out target/sheets/demo
```

Open the contact sheet: units must be told apart at a glance, and the lint says when they cannot.

**Maps** are made from a script of editor operations (docs/08 §5h, docs/10 §8.4):

```sh
cargo run -q -p il_cli -- map apply games/demo/maps_src/first_field.json5 --out games/demo --content-root games/demo
cargo run -q -p il_cli -- map check demo:first_field --content-root games/demo
cargo run -q -p il_cli -- map plot demo:first_field --content-root games/demo --out target/plot/demo_map.png
```

**Battles** are scenario files under `scenarios/` (`schema scenario`). Player 255 is the engine AI.

```sh
cargo run -q -p il_cli -- run games/demo/scenarios/first_battle.json5 --content-root games/demo --ticks 3000 --hash-every 500
cargo run -q -p il_cli -- autoresolve games/demo/scenarios/first_battle.json5 --content-root games/demo --record-replay target/demo.ilrp
cargo run -q -p il_cli -- replay target/demo.ilrp --content-root games/demo --verify
```

## 3. Reading a diagnostic

Every `il_cli` command takes `--json` and then prints one envelope: `ok`, `exit_code`, `command`, `data`, `diagnostics` (docs/10 §5.1). Exit 0 is success, 1 a fault in the game's files, 2 the invocation, 3 a missing capability such as no graphics adapter. A diagnostic carries a `code`, the `file`, `line` and `field`, what was `expected` and a `hint`.

```sh
cargo run -q -p il_cli -- validate games/demo --json
cargo run -q -p il_cli -- explain content.unknown_reference
cargo run -q -p il_cli -- explain --list
cargo run -q -p il_cli -- describe diagnostics
```

`validate` also reads the game's scenarios and warns, before anything runs, of a battle that will not be the one meant: a regiment tired by its walk, a line the AI rests within a missile's reach, a regiment two deaths break (docs/10 §5.5). Fix the numbers, or state the intent in the scenario's `lint_allow: [{ code, reason }]`.

## 4. Playtesting

`play` is a battle played by lines: a JSON request in, a response out (docs/10 §6, docs/08 §5c). The scaffold ships a worked session:

```sh
cargo run -q -p il_cli -- play --content-root games/demo --script games/demo/playtests/first_session.jsonl --out target/play/demo.jsonl
```

It loads the first battle with the south in the agent's hand, observes, orders an attack, steps until the spearmen are engaged and takes a `snapshot`. It plays to the end and reads the `result`, then `restore`s the snapshot, gives a different order and reads the other result. Two branches from one moment is how to answer "what if". Read `stopped` in every `step` answer: with `unmet` beside it, the condition never came. Observing as a player is the fair view, what that player may know; `"debug"` sees everything and marks the session unfair.

```sh
cargo run -q -p il_cli -- describe commands
cargo run -q -p il_cli -- describe ai-inputs
```

To look inside a battle without playing it (docs/08 §5d):

```sh
cargo run -q -p il_cli -- inspect games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 1200 --every 400 --summary --events --trace regiment 0 --out target/inspect/demo
cargo run -q -p il_cli -- plot games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 1200 --out target/plot/demo.png
```

`--summary` prints a row per regiment per observation: place, strength, morale, fatigue, order. A trace line's `morale` gives each factor's signed rate that tick, and an AI plan's `line` says whether it steps or holds, and for what.

## 5. Tuning

A band file under `scenarios/bands/` states an outcome that must hold over many seeds: who wins, who routs first, how many fall, each with a `min_fraction` and a `max_fraction` (the clause kinds are in Simulation Spec §15.3; `before` states an order, such as who bleeds first, with no clock). Write the bands the brief asks for first, as they should be. Then find the numbers with a sweep, which runs a scenario over seeds and combinations of overrides:

```sh
cargo run -q -p il_cli -- bands games/demo/scenarios/bands --content-root games/demo --seeds 10 --jobs 8
cargo run -q -p il_cli -- sweep games/demo/scenarios/first_battle.json5 --content-root games/demo --seeds 3 --jobs 8 --max-ticks 6000 --set demo:north_spearman.speed_walk=1.4,1.8 --set rules.combat.projectile_cap=0,100
```

`--set scenario.sides.0.regiments.1.count=40,80` sweeps a field of the scenario file itself. Ten seeds while tuning; acceptance runs the manifest's fifty. A value the sweep finds goes into the content file.

A band about a battle under `scenarios/` names it, `scenario: "../first_battle.json5"`, and writes only its `bands` block and the fields it changes. Under a file with rejected commands the table names each side's first, with its tick and reason: a scripted order refused is a band that tests another battle. And look before tuning: a regiment that routs with hardly a man dead was not beaten in the fight. Armour adds to every fatigue rate, so a heavy unit can arrive exhausted from a long walk; its trace (§4) shows which morale factor broke it. `morale_base` is only where morale starts: out of danger it climbs back to 100, so after a quiet approach every regiment meets the enemy steady. Friends near and a general steady a regiment by standing there, so two bands that differ by one thing keep the same regiments on the field.

A side with no script is the engine's AI, and its profile (`content/ai/profiles/`, SDK §4.8, SIM-AI-011) carries the flagship's distances: an attacking line forms at `approach_distance` (100 m) and may rest there up to `standoff_max_ticks`. A missile that outranges that distance, or an army walking a long field, changes the battle or keeps it from joining; `inspect` at a few ticks shows whether the lines met, and `tick_limit` follows from that. An order at a regiment its side cannot see is rejected: `play` gives each command its verdict.

## 6. Looking

Plots first: they need no GPU and say where every regiment is. Captures second: the real renderer, a PNG and a sidecar that says what was drawn. Contact sheets for art, the sound log for what is heard, the application script for the UI a player uses. Open the pictures and look at them.

```sh
cargo run -q -p il_app -- shot --list games/demo/shots.json5 --out target/shots/demo --adapter software
cargo run -q -p il_app -- shot games/demo/scenarios/first_battle.json5 --content-root games/demo --tick 2800 --ui --overlay morale --out target/shots/demo --adapter software --audio-log target/sound/demo.jsonl
cargo run -q -p il_app -- --content-root games/demo --script games/demo/app_scripts/first_battle.json5 --out target/app_script/demo --offscreen --adapter software
cargo run -q -p il_app -- games/demo/scenarios/first_battle.json5 --content-root games/demo --offscreen --adapter software --perf-report target/perf/demo.json --from-tick 300 --ticks 100 --zoom-sweep 24,2 --assert "tick_ms.p95 <= 50"
```

`--adapter software` draws on any machine; leave it out where there is a GPU. Details: docs/08 §5a, §5b, §5g, §5m.

## 7. Acceptance

```sh
cargo run -q -p il_cli -- accept games/demo --quick
cargo run -q -p il_cli -- accept games/demo
```

`--quick` is for between edits. The full run is the verdict: validation, the asset lints, every scenario's determinism, the bands over fifty seeds, results, strings, captures, application scripts, the minimums. The report is `target/accept/demo/report.md`; `--only <check>` runs one check again (docs/08 §5k).

## 8. Changing the engine

When the brief needs a mechanic the engine lacks (a diagnostic such as `content.unsupported_effect`, a rule that does not exist), build it in the engine. Do not fake it in content. In this order:

1. **The rule text first**: the rule in `docs/03-simulation-spec.md`, then the SDK and the schema where content changes. A new field on a content type is refused at load as unknown until `docs/schemas/<kind>.schema.json` names it.
2. **The code**, held to the nine checks of `docs/04-tdd.md` §18: no `HashMap` iteration, no clock, no float outside `Scalar`, new state in the hash and the snapshot, a parallel system writes only its own entity.
3. **A test** in the crate, and a band in your game that needs the rule.
4. **The guard.** A change under a simulation crate's `src/` needs a change under `docs/` in the same commit.

```sh engine
git switch -c game/demo
cargo test -p il_sim_battle
cargo run -q -p il_cli -- guard --quick
cargo run --release -q -p il_cli -- guard
cargo run --release -q -p il_cli -- guard --only hash_goldens --bless-hashes "why the flagship's results changed"
```

If `hash_goldens` fails and you meant to change the flagship's battles, bless once with the reason and put `Hash-bless: <reason>` in the commit message. If you did not mean to, the change is wrong: fix it. The full guard takes about half an hour, so run it in the background or with a long timeout; `--only <step>` runs one step again (docs/08 §5l, docs/10 §9). On Windows a running test of `il_cli` holds the program's file, so a debug run of the tool cannot rebuild it until the test ends: wait, or run the release build.

## 9. Do not

- Edit a made file by hand (`assets/`, `content/maps/`, `content/sprites/`): change the recipe or the script and run the tool. Deleting what a removed recipe left behind (§2) is not editing.
- Lower `accept.json5` or weaken a band to pass. A band changes only with the reason written in its file.
- Bless hashes without a reason, or to hide a change you did not intend.
- Commit to `main` or force a push.
- Leave out or stub what the brief asks for.

## 10. Finishing

Work on the branch `game/<id>`. One commit per coherent step, an engine change always in a commit of its own with its documents; a title starts with the task id the brief names, else with the game's id. List every engine commit in the build report.

```sh engine
git add -A
git commit -m "demo: the first accepted state"
git push -u origin game/demo
gh run list --branch game/demo --limit 1
gh run watch 1234567890
gh workflow run nightly.yml --ref game/demo
```

The push starts CI: the guard on Windows and on Linux. The nightly accepts every game in full on both. Read the runs to their end, and fix what is red.

## 11. Every command

`il_cli`, with where docs/08 describes it:

| Command | What it is for | §  |
|---|---|---|
| `il_cli new game demo` | a new game folder | 5j |
| `il_cli validate games/demo` | are the files right; more roots are more paths, there is no `--mod` | 5 |
| `il_cli explain cli.not_found`, `il_cli describe kinds`, `il_cli schema map-script` | what a code means; what the engine has; a JSON Schema | 5, 5f |
| `il_cli assets gen games/demo --only clash`, `il_cli assets lint games/demo`, `il_cli assets sheet games/demo --unit demo:north_archer --out target/sheets` | recipes to files; the lints; contact sheets | 5i |
| `il_cli assets import horn.wav --game games/demo --sound horn`, `il_cli assets pack games/demo` | files made elsewhere into `assets_src/`, then into sheets | 5i |
| `il_cli map apply games/demo/maps_src/first_field.json5 --out games/demo --content-root games/demo` | a map from its script; also `map check`, `map plot` | 5h |
| `il_cli campaign map apply games/demo/maps_src/campaign/land.json5 --out games/demo --content-root games/demo`, `il_cli campaign map check demo:land --content-root games/demo`, `il_cli campaign map plot demo:land --out target/plot/land.png --content-root games/demo` | a campaign map from a script of its land and a site a province; what is wrong with it; its picture | 5n |
| `il_cli campaign run demo:land --turns 4 --content-root games/demo` | a campaign's hashes, the engine playing every faction | 5o |
| `il_cli campaign bands --content-root games/demo` | what must hold over a campaign's seeds (`campaign_bands/*.json5`); `sweep` takes such a file | 5q |
| `il_cli run games/demo/scenarios/first_battle.json5 --content-root games/demo --ticks 100` | a battle's hashes | 5 |
| `il_cli autoresolve games/demo/scenarios/first_battle.json5 --content-root games/demo`, `il_cli replay target/demo.ilrp --verify` | a battle to its result; a replay checked | 5 |
| `il_cli play --content-root games/demo` | a battle by lines on standard input | 5c |
| `il_cli inspect games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 100`, `il_cli plot games/demo/scenarios/first_battle.json5 --content-root games/demo --at-tick 100 --strip 3 --fog 0 --out target/plot/strip.png` | state, events and traces; a picture without a GPU | 5d |
| `il_cli bands --content-root games/demo`, `il_cli sweep games/demo/scenarios/first_battle.json5 --content-root games/demo --seeds 2` | outcome bands; a change over seeds | 5, 5e |
| `il_cli bench --scenario games/demo/scenarios/first_battle.json5 --content-root games/demo --ticks 300` | stage timings | 5 |
| `il_cli accept games/demo --only strings`, `il_cli guard --only dep_rules` | is the game complete; is the engine whole | 5k, 5l |
| `il_cli genart --content-root games/demo`, `il_cli gensound --content-root games/demo`, `il_cli genmap --content-root games/demo --id demo:plain --preset plains` | the older generators; prefer recipes and map scripts | 5 |
| `il_cli gencampaign --out target/gen_campaign` | the engine's own test campaign, many powers on a generated map over the flagship; a game writes its map script | 5o |

`il_app` with no `shot` and no `--offscreen` opens the window a player uses. Its flags (docs/08 §2, §5a, §5b, §5g, §5m):

- **What to load:** `--content-root`, `--mod`, `--scenarios-dir`, `--replay`, `--replays-dir`, `--saves-dir`, `--settings`, `--ai` (players handed to the engine AI).
- **How to run:** `--threads`, `--single-thread-sim`, `--single-thread-render`, `--mute`, `--show-keys` (locale keys instead of text), `--bench-sprites`.
- **Without a window:** `--offscreen`, `--size`, `--adapter`, `--script` with `--out`, `--audio-log`, `--json`.
- **Measuring:** `--perf-report` with `--from-tick`, `--ticks`, `--zoom-sweep`, `--stages`, `--assert`; a campaign map with `--campaign`, `--turn`, `--faction`, `--seed`, `--frames`. Without `--perf-report`, `--campaign` with `--faction` plays it (`--debug-view`).
- **`shot`:** a scenario or `--replay`, or `--list`, or `--campaign` (a campaign map: `--turn`, `--faction`, `--hover`, `--select`); `--tick`, `--out`, `--name`, `--camera`, `--observer` (a side's fog), `--overlay`, `--ui`, `--size`, `--seed`, `--ai`, `--only` (names from the list), `--adapter`, `--content-root`, `--mod`, `--threads`, `--audio-log`, `--json`.
