# canaan: build report

Two briefs, two parts: the battles (`docs/briefs/canaan.md`, below) and, after them, **the campaign**
(`docs/briefs/canaan-campaign.md`, the second half of this page).

Canaan: the Waters of Merom, built from `docs/briefs/canaan.md` (copied word for word into `BRIEF.md`) on
the branch `game/canaan`, 2026-12-10 and 11, by an agent with nobody answering questions.

## What was built

Against the brief, item by item.

- **Two factions.** `canaan:israel` (blue) and `canaan:canaan` (red and magenta). Canaan has its own AI
  profile (`canaan:hazor_ai`); Israel uses the default one.
- **Unit types: ten.** Israel: tribal spearmen, slingers, priests, Joshua's guard, Joshua (the general).
  Canaan: city spearmen with javelins, archers, chariots, the king of Hazor's guard, Jabin (the general).
  Every one has a sprite recipe under `assets_src/sprites/`; sheets, team masks, card icons and sprite sets
  are generated. The brief asks for eight; the two generals are the extra two.
- **Ability: the shofar blast** (`canaan:shofar_blast`): an area of 70 m around the priests, the `fear`
  effect for 10 s, a 45 s cooldown. The engine's AI blows it (the `shofar_blast` action of
  `content/ai/actions/regiment_default.json5`).
- **Map: the Waters of Merom** (`maps_src/waters_of_merom.json5`), 900 by 700 m: the plain, the stream
  down the east side with one ford, the marsh along its west bank, the ridge along the south with the road
  coming down it.
- **Scenarios: two.** `scenarios/waters_of_merom.json5`, the whole battle, the AI on both sides;
  `scenarios/stand_in_the_marsh.json5`, a battle for a player commanding Israel in the marsh.
- **Outcome bands: the brief's five, in six files** (outcome 4 is two files), 50 seeds each, all holding
  (last full run 2026-12-11):
  1. `chariots_break_spearmen_in_the_open`: the chariots win 50 of 50 (asked: at least 4 in 5).
  2. `chariots_fail_in_the_marsh`: the same fight in the marsh, the chariots win 0 of 50 (asked: at most
     1 in 5).
  3. `slingers_outrange_javelins`: by the time 100 city spearmen walking at 80 slingers are still outside
     a javelin's 28 m they have lost a third of their men (at least 8% in 50 of 50) and no slinger has
     fallen (50 of 50).
  4. `spearmen_alone_lose`: 120 tribal spearmen with Joshua against 100 city spearmen with Jabin, the AI
     on both sides: Israel wins 0 of 50. `spearmen_win_with_the_shofar`: the same with 20 priests behind
     the line: Israel wins 39 of 50.
  5. `the_battle_is_a_contest`: the whole battle, AI against AI: Israel wins 27 of 50, Canaan 22, one
     with no winner.
- **Captures: six** in `shots.json5`; the brief's four are the first four: `drawn_up`, `chariots_charge`,
  `spearmen_hold_in_the_marsh`, `after_the_shofar` (with the morale overlay). I looked at each.
- **The battle through the menus:** `app_scripts/waters_of_merom.json5`, from the main menu to the result
  screen and back.
- **A play session:** `playtests/joshua_commands.jsonl`, the player's battle over the play protocol with a
  snapshot at first contact and two continuations.

Different from what one might expect, and why:

- `drawn_up` is drawn at the aggregation tier (a block a regiment): some 1,360 soldiers on a field 400 m wide
  do not fit a 1280 pixel picture as figures. The other three of the brief's four show the figures.
- In `stand_in_the_marsh` a player who gives no order loses, and so does the one continuation the play
  session tries (everything charges out at first contact, the shofar blown). I did not find, and did not
  have time to search for, the line of play that wins it; it is a hard battle, not a tuned one.
- The morale overlay in `after_the_shofar` is thin rings on the regiments; it is there, it is not loud.

## Decisions the brief left open

- Chariots are category `cavalry`, one soldier a chariot with its team (radius 0.9 m, 240 hit points). The
  engine has no vehicle category and cavalry is what a charge and its negation are written for.
- Priests are category `ranged` with no missile: the AI stands that category behind the line, which is
  where a horn belongs. They fight badly and are 20 to a regiment.
- "Unsupported" in outcomes 1 and 2 means no other regiment and no general near. A side must have a
  general, so each stands 250 m off with 20 guards and takes no part.
- The marsh takes the whole charge bonus (`charge_mult: 0`) and gives no defence bonus: the brief says the
  ground hinders the charge, not that it shelters the defender.
- A chariot charge lasts 10 s (`charge_window_ticks: 200`, the flagship's is 60) and a chariot strikes
  every second; outside its charge a chariot is feeble. With the flagship's 3 s window 24 chariots killed
  seven men and broke.
- Chariots form two ranks deep in their own formation (`canaan:chariot_line`). In a `line` of four ranks
  eighteen of twenty-four struck nothing.
- `casualty_rate_ref` is 0.12 (the flagship's 0.05): of a corps of 24, five per cent is one chariot, and
  two sling stones routed it.
- Israel leans on Joshua: his rank is 4 against Jabin's 1, `aura_per_rank` 15, `w.general_aura` 1.5.
- Fear weighs -2.5 morale points a second (`w.fear`): 10 s of it is 25 points, less than two states.
- Slings reach 120 m, bows 90, javelins 28. A sling stone does 56: four from the front fell a city
  spearman.
- Canaan's AI does not stand off (`standoff_max_ticks: 200` against 2400): the default profile rests its
  line 100 m from the enemy, inside sling range, and was stoned to pieces there. Both profiles dress their
  line more loosely (`line_tolerance: 30`, `charge_trigger_dist: 60`): with the flagship's numbers the two
  lines wheeled about each other and never closed.
- The whole battle is 700 of Israel against 658 of Canaan. My first armies (920 against 568) gave Israel
  every battle; the numbers were changed until both sides win.
- The control fight of outcome 4 has 120 tribal spearmen, not a full regiment of 160: with 160 Israel won
  six in ten without the priests, which is not "a fight they lose more often than not".
- The faction of Canaan has the id `canaan:canaan` (the namespace is the game's id).
- The map's reinforcement edges are turned off: no scenario brings reinforcements, and `map check` warned
  that the deployment zones were far from them.

## State

The last run of each, with its date and its result:

- `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5`: 2026-12-11, accepted: all
  eleven checks pass (bands: 6 files over 50 seeds, 8 assertions held; captures: 6 of 6; brief: 8 minimums,
  0 not reached). Run on commit `97f4629`; only this report changed after it.
- `il_cli guard` (`cargo run --release -q -p il_cli -- guard`): 2026-12-11, passed, 9 steps in 1,773 s,
  the hash goldens among them unchanged. Its bench step passed with seven "slower than the baseline"
  warnings (the guard says timings mean something only on the machine the baseline was recorded on); the
  largest is the `Ai` stage of `perf_10k`, 0.51 ms against 0.16 ms, while the whole tick was 29% faster
  than the baseline. The fear commit adds a scan of visible enemies when the AI weighs an area ability
  that only harms; I did not measure whether that is part of the `Ai` figure.
- CI on the branch `game/canaan`: run 48742890143, 2026-12-11, on commit `3be1506`: success in every job
  (guard headless on Linux, guard graphics on Linux with the software adapter, guard on Windows, the
  comparison of the Windows and Linux hash logs).
- The nightly workflow dispatched on the branch: run 48742894113, 2026-12-11, on commit `3be1506`: success
  in every job (scenario bands on Windows, acceptance on Windows and on Linux).

The commit after `3be1506` changes only these two lines of this report; its push starts one more CI run,
whose id this file cannot hold.

Not done here: the box of T4-071 in `docs/09-tasks-phase-3-5.md` is not ticked. Its Done when also asks
for the exported session under `docs/evidence/phase4/canaan/`, which is the owner's to export.

## Engine changes made for this game

- `31687de` **T4-071: the fear effect is executed (SIM-MOR-018)**. The ability effect `fear` was parsed
  and refused at load; it is now executed: a regiment under a hostile fear status has the morale factor
  `fear` at 1 (weight `w.fear` of `rules/morale.json5`), it is never laid on the user's own side, and the
  engine's AI offers an area ability that only harms only with a visible enemy inside its radius
  (SIM-ABIL-002, 003, 005, SIM-AI-021). Test: `crates/il_sim_battle/tests/fear.rs` (four tests) and
  `il_data`'s `fear_is_executable_and_needs_a_duration`, on the test mod `tests/mods/fear_and_mire/`.
  Band: `spearmen_alone_lose` with `spearmen_win_with_the_shofar`. No flagship content uses fear: no
  golden and no flagship band moved.
- `a8860d6` **T4-071: ground that hinders a charge (SIM-CMBT-019)**. A zone type has `charge_mult`
  (default 1, schema `zone-type.schema.json`): the charge bonus of a blow is scaled by the lesser of the
  attacker's and the defender's ground (SIM-CMBT-015, SIM-MOVE-031). Test:
  `crates/il_sim_battle/tests/mire.rs` (three tests). Band: `chariots_break_spearmen_in_the_open` with
  `chariots_fail_in_the_marsh`. The default is 1 and no flagship zone sets it: no golden and no flagship
  band moved.

## Friction

- **No approval surface, and the refusals are not predictable from the guide.** Shell lines with `$?`, a
  pipe into `grep`, and any `python -c` were refused. Without a scripting tool the JSON Lines that
  `inspect` and `play` write (one 10 KB line an observation) can only be read by regular expression. A
  `il_cli inspect --summary` (a row per regiment per observation: place, strength, morale, order) or a
  `jq`-like `--select` would have saved most of an hour.
- **`inspect` does not say what the AI is waiting for.** The plan has `stance`, `charging`, `formed`; it
  does not have `standoff_since`, the line's lag, or the reason the line does not step. I read
  `crates/il_sim_battle/src/ai/army.rs` to learn that a line that is not dressed never advances and that
  `approach_distance` is inside my slings' range. The guide is silent on tuning an AI profile.
- **The default AI profile assumes the flagship's ranges and regiment widths.** A missile that outranges
  `approach_distance`, or four wide regiments folding onto a narrower enemy, and the battle never joins.
  A lint could say so (`ranged.range > approach_distance` of the enemy's profile).
- **`casualty_rate_ref` is a fraction, so a small regiment routs from one or two deaths.** Nothing warns
  that a regiment of 24 with the flagship's 0.05 breaks on its second casualty.
- **A `line` of a regiment of 24 is four ranks deep** and nothing in the scenario can ask for fewer ranks:
  I had to add a formation template to get two.
- **`AttackRegiment` on a target 190 m away is rejected (`NotVisible`)** for a unit whose `los_radius` is
  200; the rejection appears only as "10 rejected commands" in the band table. `bands` should name the
  first rejection and its reason.
- **`morale_base` is only where a regiment starts**: every regiment observed had recovered to 100 within
  seconds of the start, whatever its base. I tuned it as a unit's standing morale and it did little; the
  unit schema's description should say so.
- **A new field on a content type needs its JSON Schema too**, and the only thing that says so is a test
  failing with "unknown field" at load. The engine-change skill should list `docs/schemas/`.
- **`il_cli validate` has no `--mod`**: several roots are positional. I guessed wrong once.
- **`assets lint` reports the first failing colour pair only**, so contrast was fixed a pair a run; and a
  tall plume overflows the default frame with a message that does not name the frame size to try.
- **The scaffold's placeholders are removed by hand**, file by file (units, recipes, generated sheets,
  masks, icons, sprite sets, the map and its height file, the scenario, band, session, script). A
  `new game --bare`, or the prune of made files the rehearsal already asked for, would do it.
- **`bands` over 50 seeds of a whole battle takes about ten minutes**, and there is no way to sweep a
  scenario's own fields (a regiment's `count`): balancing the armies was edit, run, wait.
- **The first `accept --quick` spent 414 s in `captures`** for one capture; the full run later drew six
  in 3.5 s. I believe the seven minutes were `il_app` being built, counted as the check's time and not
  said.
- **The play protocol's `step until Engaged regiment N`** ran to `max_ticks` when that
  regiment did not engage; I could tell that the condition was not met only from the tick.

---

# The campaign

Canaan: the conquest, built from `docs/briefs/canaan-campaign.md` on the branch `game/canaan-campaign`,
2026-12-20, by an agent with nobody answering questions. Everything above stays true of the battles, with
the changes to them listed under "What the campaign changed in the battles".

## What was built

Against the brief, item by item.

- **One campaign map, fifteen provinces** (`canaan:land`, script `maps_src/campaign/land.json5`, 640 by
  1000, 28 borders): Gilgal, Jericho, Ai, Gibeon, Jerusalem, Hebron, Lachish, Shechem, Megiddo, Hazor (the
  brief's ten) and Beth-shean, Gezer, Achshaph, Kinnereth, Merom. Roads up the coast and through the
  north, mountain passes Jericho–Ai, Gilgal–Jerusalem and Gezer–Gibeon.
- **Four terrains, a battle map each**, all new and all with reinforcement edges for both sides: `valley`
  (`jordan_valley`), `hills` (`hill_country`), `plain` (`coastal_plain`), `marsh` (`merom_marsh`). The
  first brief's `waters_of_merom` is untouched and no province fights on it (its edges are off).
- **Four seasons whose weather tells in battle**: `weather_by_season` of `rules/campaign.json5` (a dry
  summer with no rain, a wet winter: rain 5 in 10, fog 2), with the weather rules of
  `rules/weather.json5`, the flagship's (rain: sight 0.8, a missile's error 1.3, fatigue 1.2; fog: sight
  0.5, error 1.15).
- **No walls**: a walled city is a garrison. The chain `walls_1..3` gives 2, 4 and 6 garrison regiments
  over the tier's own (0, 2, 4), so Hazor, Megiddo and Jerusalem (tier 3, `walls_3`) stand with ten
  regiments, Jericho (tier 2, `walls_2`) with six, a hill town with none or two.
- **Three powers.**
  - *Israel*: Gilgal alone, a camp of tier 1 with no garrison, a treasury of 400, and the host under
    Joshua (rank 4): his guard, four bodies of tribal spearmen, two of slingers, the priests.
  - *Hazor's league* (the game's `canaan:canaan`): Hazor, Merom, Kinnereth and Achshaph, a treasury of
    4000, a small field army under Jabin; rich (a market at Hazor, roads, trade goods) and slow.
  - *The cities of the land* (`canaan:cities`, the campaign's rebels; nobody plays them): every other
    province. Their own units, drawn from recipes like the rest: the city militia and the city captain.
- **Six technologies a power** (`content/technologies/israel.json5`, `hazor.json5`): twelve, a tree each.
- **Building chains of three levels**: Israel's `muster_1..3` (culture hebrew), Hazor's and the cities'
  `walls_1..3` (culture canaanite); and for anybody `granary_1..2` and `market_1..2`. Eleven buildings
  with the Tabernacle.
- **An AI character each**: Israel bold (`israel_campaign_ai`: an army 1.5 times its enemy is enough, no
  garrison kept back; diplomacy: aggression 0.8, expansionism 0.95), Hazor guarded
  (`canaan_campaign_ai`: wants 3 to 1, keeps a garrison; aggression 0.35, greed 0.8).
- **The Tabernacle** (`canaan:tabernacle`, at Gilgal from the first turn): `battle_morale` 20 and public
  order 10. See "The engine change" and its honest limit below.
- **Music: six pieces from recipes**, one for each state the score names (`assets_src/music/`:
  `the_land`, `the_camp`, `before_the_host`, `the_shout`, `song_of_victory`, `lament`;
  `content/music/score.json5`).
- **Campaign bands** (`campaign_bands/the_conquest.json5`): the brief's five statements with the brief's
  shares, twenty seeds of forty turns. The numbers are under "State".
- **The Tabernacle's band**: `scenarios/bands/without_the_tabernacle.json5` and
  `with_the_tabernacle.json5`, the same fight (160 tribal spearmen against 175 city militia in two
  bodies in the hills, joined at 50 m), fifty seeds: Israel wins 2 of 50 without, 47 of 50 with the
  20 points the Tabernacle gives.
- **Captures: the four asked for**, in `shots.json5` after the first brief's six:
  `the_land_as_israel_sees_it`, `the_land_as_hazor_sees_it`, `the_land_at_turn_20`,
  `the_land_at_turn_40`. I looked at each: at turn 40 of the capture's seed the south is Israel's, the
  north Hazor's, with Megiddo and Shechem taken by Hazor.
- **The campaign through the application**: `app_scripts/march_on_jericho.json5`: the menu, the form with
  Israel chosen, the host marched on Jericho, the battle fought on the field by the script's own orders
  (cards chosen, an attack-move by its button and a click on the ground; no `--ai`), the result screen,
  the next turn and its report ("Israel took The valley of Jericho from The cities of the land").
- **A play session**: `playtests/first_campaign.jsonl`: Israel marches on Jericho, a snapshot at the
  battle, resolved by the formula, restored, resolved by the simulation: Israel wins both ways.

## Decisions the brief left open

- **Fifteen provinces**, of the 12 to 16 allowed: the five beyond the brief's ten give Hazor its three
  neighbours and the coast a road.
- **Province names are regions** ("The valley of Jericho"), settlements the towns ("Jericho"); Gilgal's
  province is "The plains of Jericho", as the book calls it.
- **Hazor holds four provinces**, of the 3 to 4 allowed.
- **Israel can reach two cities at the start**: Jericho (a pass away from Ai) and Jerusalem; the border
  with Hebron is closed (`none`): the wilderness of Judah.
- **Tiers and walls** were set until the bands held. With every city at tier 1 or 2 and the scaffold's
  garrisons Israel took ten cities in ten turns; Jerusalem and Megiddo became tier 3 and the walls' chain
  got its 2, 4, 6.
- **Loot is 2 gold an enemy killed** (`loot_per_enemy_killed`, the scaffold's 10): with 10 Israel's
  treasury was 20,000 by turn 10 and its "little income" meant nothing.
- **Upkeep** of Israel's units was lowered (tribal spearmen 14, slingers 10, priests 10, the guard 25):
  the engine as a power in debt raises its taxes and then disbands its dearest regiments, and Gilgal's
  income alone does not keep the host at the first brief's prices.
- **Victory is four provinces in five** (`victory_province_share` 0.8), twelve of the fifteen: the
  brief wants nobody to have won before turn 40, and a conquest of the land should mean nearly all of it.
- **The Tabernacle cannot be built**: its `cultures` is `["none"]`, which no faction has. It is placed
  by the map script at Gilgal and stands for whoever holds Gilgal, as the brief says.
- **The Tabernacle gives 20 points.** Swept at 0, 10, 15, 20: Israel wins the band's fight 0.04, 0.64,
  0.88, 0.94 of the time.
- **The cities have no AI profile of their own**: they are the campaign's rebels; their garrisons are
  raised from their cheapest unit, the city militia.
- **The cities' colours are yellow and bone** (`#f0c828`, `#f3ecd8`): the lint asked for contrast with
  the militia's wicker shield.

## What the campaign changed in the battles

- Units got campaign fields (cost, upkeep, recruit tier). No battle number of an old unit changed, and
  the first brief's six band files hold as before (see "State").
- `battle_flow.json5`: `loot_per_enemy_killed` only.
- The factions got their campaign AI profile, diplomacy personality and buildings' culture.
- The manifest `accept.json5` asks for more, never less: 3 factions, 12 units, 5 maps, 8 band files,
  10 shots, 15 provinces, 12 technologies, 11 buildings, 6 music tracks, 1 campaign band file,
  `battle_morale`.

## The engine change

- `3df6c38` **T5-072: A holy place: the building effect battle_morale (SIM-CAMP-022)**. A building
  effect `battle_morale`: while a faction holds the province, every regiment of that faction starts its
  battles with that many more morale points, whoever built it
  (`CampaignWorld::building_morale_mod`, summed into `morale_mod` with debt and technology; the campaign
  AI counts it in `building_worth`). Docs: `docs/03-simulation-spec.md` (SIM-CAMP-022, SIM-MOR-001),
  `docs/06-modding-sdk-spec.md` §4.6, `docs/schemas/building.schema.json`. Tests: `il_sim_campaign`'s
  `a_holy_place_gives_morale_to_the_regiments_of_whoever_holds_its_province` and `il_data`'s parse test,
  on `tests/mods/campaign_kinds` (`ck:shrine`). Band: `without_the_tabernacle` with
  `with_the_tabernacle`. No flagship content uses it: no golden moved.
- `79b991e` **T5-072: The engine's tests no longer take Canaan for a game without a campaign**. Three
  tests used `games/canaan` as "a game with no campaign"; they now use the SDK example or a copy with
  the campaign files left out.

**The honest limit of `battle_morale`.** The effect does what the brief asks: the regiments start with
more morale. But a regiment's starting morale is all `morale_mod` moves (SIM-MOR-001), and a regiment
with no enemy within 60 m recovers 3 points a second (SIM-MOR-024). Campaign battles deploy some 340 m
apart, so by the time the lines meet every regiment on both sides is back at its ceiling and the
Tabernacle's 20 points are gone; the formula that resolves battles nobody watches (SIM-CAMP-045) counts
no morale at all. The band shows the effect in a fight joined at 50 m, where it decides the fight; in
the campaign as it plays today it decides little. The same is true of the morale lost to debt and won
by technology, which were there before. To make a holy place tell in every battle the engine would
have to carry the modifier as a morale ceiling or a standing factor, a change to SIM-MOR that moves
flagship goldens; I did not make it under this brief and say so here rather than tune a band around it.

- `eb18bc4` **T5-072: The engine's tests count the proof game's five maps**. A records test expected
  one scripted map in `games/canaan`; the first guard run found it, and a clippy lint in the test
  changed by `79b991e`.

## State (the campaign)

The last run of each, all on 2026-12-20:

- `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5`: accepted, all seventeen
  checks pass, on the tree committed as `182ec89`. Bands: 8 files over 50 seeds, 10 assertions held
  (the first brief's six files among them, and the Tabernacle's two); captures 10 of 10; app scripts 2
  of 2 (67 steps); the campaign's battle resolved three ways; campaign bands 5 held; brief: 18 minimums
  in 2 briefs, 0 not reached.
- `il_cli campaign bands --jobs 8 --content-root games/canaan` (release), twenty seeds of forty turns:
  Israel takes a province by turn 10 in 19 of 20 (asked 16); neither power destroyed before turn 20 in
  20 (asked 18); the powers at war by turn 40 in 19 (asked 15); nobody has won before turn 40 in 19
  (asked 18); no order refused in 20 of 20. A seed averages 11.3 captures; at turn 40 Israel holds 8.3
  provinces, Hazor 6.7, the cities none; one seed of twenty is won by turn 40.
- `il_cli guard` (`cargo run --release -q -p il_cli -- guard`): the first run failed two steps (clippy,
  tests: the two things `eb18bc4` mends); the second, on `eb18bc4`, passed: 9 steps in 3,289 s, the hash
  goldens unchanged. Its bench step passed with 39 "slower than the baseline" warnings, the whole tick
  75 to 100% slower: the machine was also running other work, and the guard says timings mean something
  only on the machine the baseline was recorded on. No commit of this branch touches `il_sim_battle`.
- CI on the branch `game/canaan-campaign`: run 50600763714 on `eb18bc4`: success in every job (guard
  headless on Linux, guard graphics on Linux with the software adapter, guard on Windows, the comparison
  of the Windows and Linux hash logs).
- The nightly workflow dispatched on the branch: run 50600767343 on `eb18bc4`: success in every job
  (scenario bands on Windows, acceptance on Windows and on Linux).

The commit after `eb18bc4` changes only this report; its push starts one more CI run, whose id this file
cannot hold.

Not done here: the box of T5-072 in `docs/09-tasks-phase-3-5.md` is not ticked: its Done when also asks
for what is the owner's to make (the exported session). And the limit of `battle_morale` written above
stands: in the campaign as it plays, the Tabernacle's morale is mostly spent before the lines meet.

## Friction (the campaign)

- **`new campaign` refused the game** because its only map had no reinforcement edges; the message
  said so, and the answer was four new maps, which the brief wanted anyway.
- **The engine's own tests named `games/canaan` as the game without a campaign**, so the game's first
  campaign file broke `cargo test`. A proof game should not be a test fixture.
- **`bands` takes a folder, not a file**: one band file is run with `sweep`. The guide's playtest
  section could say so.
- **`morale_mod` is erased by recovery before contact** (above). Nothing in `describe`, the schema or
  the guide says a starting-morale effect needs a fight that starts close.
- **The engine power in debt disbands its dearest regiments**, and the table of `campaign run` does not
  say why an army shrank; the rule is in `ai.rs`.
- **The scaffold's placeholders are still removed by hand**: a faction, two units, their recipes and
  made files, two buildings, technologies, a music piece, a band, an app script.
- **App scripts: the field's y runs up the screen**, the opposite of the screen's. My first attack-move
  went to my own deployment zone and the script waited 12,000 ticks for `Engaged`. The sidecar of a
  battle capture has no row a regiment (the `plot` sidecar has); `tree` after `wait state battle` still
  showed the loading frame, and a `wait` for `cards.0` was needed.
- **The report line uses the province's name, not the settlement's**; I learnt it from the failed
  assert, which printed the text, and that was enough.
- **Shell refusals** as before: a `for` loop and `cd … &&` were refused; one plain command a call works.
- **`describe rules` prints everything**; a `--file campaign` would be kinder to a context window.
- **A campaign capture of a tall map covers 23% of a 1280 by 800 picture** with `fit: "map"`; a shot's
  own `size` would let a tall land fill its picture.
