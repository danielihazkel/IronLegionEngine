# Iron Legion Engine: Campaign Guide

**Version:** 1.0 · **Status:** As built (T5-074) · **Owner of:** the path from a game that fights battles to a game with a campaign

A game with a campaign: start here, after `docs/11-agent-guide.md`, which is the path of the game itself and stays in force (what done means, the loop, the diagnostics, changing the engine, finishing). This guide adds the campaign's path and its commands. The detail lives where it is owned: `docs/03-simulation-spec.md` §14 for the campaign's rules (the `SIM-CAMP` numbers), `docs/06-modding-sdk-spec.md` §4 for its content, `docs/10-agent-interface-spec.md` for the tools' contracts, `docs/08-how-to-run.md` §5n to §5r for each tool.

Run every command from the repository's root. In running text a line such as `il_cli explain --list` is short for `cargo run -q -p il_cli -- explain --list`. The examples build on the game `demo` of the first guide; tests run them in order and parse every line.

## 1. What a campaign adds to done

The game's `accept.json5` names its campaign maps under `campaigns`. Where the campaign has a brief of its own with minimums (`docs/briefs/<game>-<name>.accept.json5`), name that file there too, `briefs: ["../../docs/briefs/<game>-<name>.accept.json5"]`, and raise the game's minimums to it: from then on every acceptance, CI's among them, holds the game to that brief. Acceptance then runs five more checks (§8), and the game is done as the first guide says: accepted in full, the guard green, the branch's CI and nightly green, the build report true. A brief for a campaign ships its own minimums beside the game's first (`docs/briefs/<id>-campaign.accept.json5`); the guard and the nightly hold the game to both, and by hand `--brief-manifest` is given once for each.

A campaign is turn-based: provinces with settlements, armies that march between them, a treasury, research, buildings, diplomacy, and battles fought on the game's battle maps with the game's units. The engine plays every faction a person does not, by the same rules.

## 2. Start

```sh
cargo run -q -p il_cli -- new game demo
cargo run -q -p il_cli -- new campaign games/demo
cargo run -q -p il_cli -- validate games/demo --deny-warnings
```

`new campaign` adds a small complete campaign to a game that has none, between two of its factions (`--factions a,b` when the game has more than two). It passes acceptance as it stands. It writes new files and overwrites none:

| It writes | What it is |
|---|---|
| `content/rules/campaign.json5`, `diplomacy.json5`, `weather.json5` | the campaign's numbers, the flagship's to start from; `il_cli describe rules` says what each does |
| `content/factions/free_towns.json5`, two units, two sprite recipes | the faction that holds every province no power starts with and that rebellions fight for; nobody plays it |
| `content/ai/profiles/<faction>_campaign.json5`, `content/ai/actions/campaign_default.json5` | how the engine plays each power: its `campaign` block and the campaign action set |
| `content/technologies/<faction>.json5`, `content/buildings/*.json5` | two technologies a power, two building chains of two levels |
| `maps_src/campaign/land.json5` and, made from it, `content/campaign/land.json5` | the map: six provinces, the two powers at its ends |
| `assets_src/music/theme.json5`, `content/music/score.json5` | a piece of music and the set that says when it plays |
| `campaign_bands/first_years.json5` | what must hold when the engine plays every faction (§6) |
| `playtests/first_campaign.jsonl`, `app_scripts/first_campaign.json5` | a campaign session by lines (§5) and one through the application (§7) |

It changes four kinds of file the game had: each power's `ai_profile`, `locale/en.json5` (the campaign's strings), `accept.json5` (`campaigns` and the campaign's minimums) and `shots.json5` (a campaign capture). Where a file has another shape than a scaffold's, the command leaves it, prints a `todo:` line with what to write by hand, and goes on; with the content not yet loading it exits 1 and names the command to run after.

Everything written is a placeholder. Replace the land, the towns and the names with the brief's; keep the shape until the checks pass with yours.

## 3. The map

A campaign map is made from a **campaign map script**: the land's outline and a site for each province, in map units with `x` east and `y` north (a larger `y` is further up the picture). Each province is the land nearest its site, and two provinces that share a border are neighbours. Never edit `content/campaign/*.json5`: change the script and apply it again, or acceptance refuses the map as stale.

```sh
cargo run -q -p il_cli -- campaign map check games/demo/maps_src/campaign/land.json5 --content-root games/demo
cargo run -q -p il_cli -- campaign map apply games/demo/maps_src/campaign/land.json5 --out games/demo --content-root games/demo
cargo run -q -p il_cli -- campaign map plot demo:land --out target/plot/land.png --content-root games/demo
cargo run -q -p il_cli -- schema campaign-map-script
```

- **Look at it.** `plot` draws the provinces, the roads and the settlements; read the picture, and its sidecar `land.json` for each province's neighbours and size. A province cut in two, or two towns that are not neighbours when the story needs them to be, shows here first.
- **`check`** prints what is wrong (the `campaign_map.*` codes; `il_cli explain <code>`). Acceptance allows no diagnostic, a warning included.
- **A province's `terrain`** is a tag of one of the game's battle maps (`{ op: "meta", tags: […] }` in its map script), and that map needs a reinforcement edge for both sides (a new map has them; `{ op: "edge", … }` switches one). The province's battles are fought there. A terrain no such map carries is `campaign.no_battle_map`: write the map (first guide, §2) or use a tag you have. Take a tag off a battle map and the built campaign map that names it stops loading: `map apply` and `campaign map apply` still run, say which built map is stale, and applying its script makes it anew.
- **`edges`** change a border: `road: true` (cheaper to march), `kind: "river_crossing"` or `"mountain_pass"` (dearer), `"sea"` with a `cost` between provinces that do not touch, `"none"` to shut one. A river is only that: crossings and shut borders; no water is drawn.
- **`start`** names the year, the `rebels` faction and, for each power, its provinces, treasury and armies (a `general` of category general, regiments of the faction's own units). Every province no power is given is the rebels'.
- A removed or renamed script leaves its map behind: `campaign map apply … --prune` deletes it.

## 4. What a campaign needs of the content

`il_cli validate` says which of these is missing, by code:

- **The three rules files** (`campaign.missing_rules`).
- **A rebel faction** that the map's `start.rebels` names, with a general among its units. Its garrisons are its cheapest unit: how strong that unit is decides how hard the first conquests are.
- **For each power, an AI profile with a `campaign` block and a campaign action set** (`campaign.no_ai`). `army_strength_target` and `composition` shape its armies; the faction's `diplomacy_personality` (aggression, loyalty, greed, expansionism) shapes its wars and treaties.
- **Technologies** carry the faction's `tech_tree` in `tree`; **buildings** form chains by `chain` and `level`, a level needing a settlement of that tier. Their effects are fixed kinds: ask the engine.
- **Strings** for every name: provinces, settlements, goods, technologies, buildings.
- **Units with `cost`, `upkeep`, `recruit_turns` and `tier`**: a campaign recruits them.

```sh
cargo run -q -p il_cli -- describe registry --kind technologies --content-root games/demo
cargo run -q -p il_cli -- describe registry --kind buildings --content-root games/demo
cargo run -q -p il_cli -- describe rules --content-root games/demo
cargo run -q -p il_cli -- describe commands
cargo run -q -p il_cli -- describe ai-inputs
```

An effect or a rule the engine does not have is an engine change (first guide, §8): the campaign is `crates/il_sim_campaign`, its content types are in `crates/il_data`, and a change there is held by `il_cli guard`, the flagship's campaign bands and its hash golden included.

**Music** is a recipe under `assets_src/music/` rendered to a loop, and a music set that names the tracks of six states: `menu`, `campaign`, `battle_calm`, `battle_fight`, `victory`, `defeat`. A state left out is silent.

```sh
cargo run -q -p il_cli -- assets gen games/demo --only theme
cargo run -q -p il_cli -- assets lint games/demo
```

## 5. Playing it

`il_cli play` plays a campaign by lines, as it plays a battle (Agent Interface Spec §6.9): `load` with a `campaign` and the `faction` you play, `command`, `end_turn`, `observe`, and `resolve` for a battle the turn stops at.

```sh
cargo run -q -p il_cli -- play --content-root games/demo --script games/demo/playtests/first_campaign.jsonl --out target/play/campaign.jsonl
```

- **`observe { as: <your faction> }`** is what that faction may know: its provinces with income and public order, its armies and where they can march, the other powers and their attitude, the battle that waits with its odds. Read it before every decision.
- **A `command`** is checked and carried out when it is given: `MoveArmy`, `Recruit`, `Build`, `Research`, `SetTax`, `Diplomacy` and the rest (`describe commands`). A refusal is `ok: false` with an `order.*` code and changes nothing.
- **`end_turn`** runs the turn on: the engine's factions decide, armies march, the turn ends. It stops early at a battle of yours: `waiting: { for: "battle" }`.
- **`resolve { mode }`** answers it: `"Statistical"` takes the formula's result, `"Simulated"` has the engine fight it, `"Play"` opens the battle in the same session for you to command (`step`, `command`, then `result` takes it home).
- **`snapshot` and `restore`** try two courses from one moment, as in a battle.

Play your campaign as each power for twenty turns before you tune anything: a start that cannot pay its army, a province nobody can reach, a battle on the wrong ground show in the first session.

## 6. Running and tuning

```sh
cargo run -q -p il_cli -- campaign run demo:land --turns 20 --table target/campaign/land.jsonl --content-root games/demo
cargo run -q -p il_cli -- campaign bands --content-root games/demo
cargo run -q -p il_cli -- sweep games/demo/campaign_bands/first_years.json5 --seeds 4 --jobs 4 --set rules.campaign.base_growth=0.01,0.02 --content-root games/demo
```

- **`campaign run`** is the engine as every faction: a `turn,hash` line a turn, the same on every system. `--table` writes a row a faction a turn (treasury, income, provinces, regiments, wars): read it to see why a power starves or never moves. `--seed` plays another campaign.
- **A campaign band file** (`campaign_bands/*.json5`, schema `campaign-bands`) says what must hold over many seeds, each statement in a share of them: `alive_at` (a faction lives at a turn), `value_at` (a column of the table within bounds), `happens_by` and `not_before` (an event: `province_captured`, `war_between_powers`, `victory`, …, for one faction or any), `no_rejected_commands`. `campaign bands` prints how often each held and a line of averages.
- **Write the bands from the brief first,** then tune until they hold. They describe the story's shape: who grows, who survives, when the powers meet, that nobody wins too soon.
- **`sweep`** takes a band file in a scenario's place and plays it over combinations of overrides: `rules.campaign.<field>`, `rules.diplomacy.<field>`, or `<unit id>.<field>`. One row a combination; tune by reading rows, not by guessing.
- What moves a campaign most: the powers' starting treasuries and armies, the rebel garrison's strength, `tax_rate` and upkeep, `army_strength_target`, and `diplomacy.json5`'s thresholds for war and peace.
- **An engine power keeps no army above its income.** While its upkeep exceeds its income it raises taxes, then disbands a regiment a turn, whatever its treasury holds. A start of one poor province and a large army loses that army before it marches: lower the units' upkeep or raise the province's income until the table's `regiments` column holds.
- **When no war comes, read the attitudes before changing a weight.** `observe` lists, for each relation of your faction, the attitude and the terms that move it this turn (`terms_ab`, `terms_ba`). The rebels are no power: a war with them is nobody's common enemy and moves no attitude.
- **Morale from debt, a technology or a building is starting morale only**: regiments recover it before lines that open far apart meet.
- **`victory_province_share`** decides how soon somebody wins: on a small map, half the provinces is a few turns' work.

## 7. Looking

```sh
cargo run -q -p il_app -- shot --campaign demo:land --turn 0 --faction demo:north --content-root games/demo --out target/shots/land --adapter software
cargo run -q -p il_app -- --content-root games/demo --script games/demo/app_scripts/first_campaign.json5 --out target/app_script/campaign --offscreen --adapter software
```

A campaign shot draws the map as a faction sees it after `--turn` turns the engine played; its sidecar has a row a province with the colour it shows. A capture list entry takes `campaign`, `turn`, `faction`, `camera`, `hover`, `select`. An application script plays the campaign as a player would: a step names a `province` or an `army` where a battle's names a widget, `wait` takes a `turn`, and the battle choice, the turn report and every panel are widgets with ids (`<name>.tree.json` lists them). Acceptance draws every capture and plays every script.

## 8. Acceptance

```sh
cargo run -q -p il_cli -- accept games/demo --quick
cargo run -q -p il_cli -- accept games/demo --only campaign_map --only campaign_bands
cargo run -q -p il_cli -- accept games/demo
```

| Check | What must hold | When it fails |
|---|---|---|
| `campaign_map` | every script under `maps_src/campaign/` builds with no diagnostic, and the committed map is what it makes | fix the script; `campaign map apply` (`check.campaign_map_stale`) |
| `campaign_determinism` | the engine alone, twice and through a restore, to equal hashes | an engine fault: the content cannot cause it |
| `campaign_ai` | in `campaign_turns` turns no order of the engine's is refused | an engine fault, or a rule you changed there |
| `campaign_battle` | a power's army next to a defended province marches in; the battle is resolved by the formula, simulated, and fought, each with a turn after | `check.campaign_no_battle`: at the start no army of a power can march into a defended province that is not its own (the rebels' is always open; another power's only in war) |
| `campaign_bands` | every campaign band file holds | tune (§6), or the statement is wrong |

`minimums` counts `provinces`, `technologies`, `buildings`, `music_tracks` and `campaign_bands` beside the game's own. `--quick` plays six turns, the formula alone and one seed with nothing judged: it says the campaign still stands, not that it is done.

## 9. Do not

- Do not edit a built map, a rendered loop or a generated sheet: change its source and run its tool.
- Do not make the rebels a power: a faction the start names as `rebels` is played by nobody.
- Do not tune by one run. A campaign differs by seed; the bands are the judgement.
- Do not lower a band or a minimum to pass. Where the brief's statement cannot hold, the build report says which and why.
- Do not leave a state of the music set, a province or a technology without its string: `accept --only strings` lists every key.
