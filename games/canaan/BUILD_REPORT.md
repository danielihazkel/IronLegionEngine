# canaan: build report

Canaan: the Waters of Merom, built from `BRIEF.md` (the brief of `docs/briefs/canaan.md`) on the branch
`game/canaan`, 2026-12-09 and 2026-12-10, by an agent with nobody answering questions.

## What was built

Against the brief, item by item.

- **Factions (2).** `canaan:israel` and `canaan:canaan`.
- **Unit types (10; the brief asks 8).**
  Israel: `tribal_spearman` (160 to a regiment, no armour, no drill against wheels), `slinger` (150 m reach),
  `priest` (forty men who carry the shofar and do not fight well), `joshua_guard`, and the general `joshua`.
  Canaan: `city_spearman` (armour, two javelins at 35 m, braced against a charge), `canaanite_archer` (115 m),
  `chariot` (thirty to a squadron, charge bonus 2.0), `hazor_guard`, and the general `jabin`.
- **Ability (1).** `canaan:shofar_blast`: an area of 70 m round the priests, the `fear` effect for 160 ticks on
  every enemy regiment in it, a minute's cooldown, blown standing and out of the melee. The engine's AI blows it
  (the action `shofar_blast` in `content/ai/actions/regiment_default.json5`); in `scenarios/merom.json5` at seed
  1 it does so at tick 7087 on four regiments and again at tick 8447.
- **Map (1).** `canaan:waters_of_merom`, 900 x 600 m, from `maps_src/waters_of_merom.json5`: the plain in the
  east, the marsh along the water in the west, a stream with one ford, the ridge in the north and its road.
- **Engine changes (2).** The `fear` effect and ground that hinders a charge: see below.
- **Scenarios (4).** `merom` (the whole battle, both armies the engine's), `chariots_on_the_plain`,
  `spearmen_in_the_marsh`, `shofar`.
- **Outcome bands (6 files for the brief's 5 outcomes), over 50 seeds, last full run 2026-12-10:**

  | The brief's outcome | Band file | Held |
  |---|---|---|
  | 1. Chariots beat unsupported tribal spearmen in the open, at least 4 in 5 | `chariots_break_spearmen_in_the_open` | 50/50 |
  | 2. The same chariots win at most 1 in 5 against the same spearmen in the marsh | `chariots_fail_in_the_marsh` | chariots win 5/50 |
  | 3. Slingers hurt advancing city spearmen before a javelin can answer | `slingers_outrange_javelins` | hurt 50/50, no slinger lost 50/50 |
  | 4. A fight Israel's spearmen lose more often than not… | `spearmen_lose_without_the_shofar` | Israel wins 1/50 |
  | …is won more often than not with priests blowing | `shofar_turns_the_fight` | Israel wins 50/50 |
  | 5. AI against AI, each side wins at least 1 in 5 | `merom_is_a_contest` | Israel 25/50, Canaan 25/50 |

- **Captures (6; the brief asks 4).** `field` (both armies drawn up), `chariots_charge` (chariots charging on
  the plain), `marsh_stand` (spearmen holding in the marsh), `after_the_shofar` (the moment after a blast, the
  morale overlay on), and `battle_joined`, `battle_panels` besides.
- **The battle through the menus.** `app_scripts/merom.json5`: main menu, scenario list, the battle, first
  contact, the result screen and back, with no window.
- **A play session.** `playtests/merom_session.jsonl`: Israel in the agent's hands against the engine's Canaan,
  a snapshot at contact, the shofar blown (four regiments struck), the battle to its end, then the snapshot
  restored and the battle to its end without the blast: a different result.

Nothing the brief asked for is missing.

## Decisions the brief left open

- **Numbers.** Every statistic is mine; the brief gives none. The tribes are many, unarmoured and cheap; the
  cities fewer, armoured and drilled.
- **The generals ride with one regiment in the small scenarios.** Every side needs a general; in the two-regiment
  bands Joshua stands among the spearmen and Jabin with his side's regiment rather than as a bodyguard of their own,
  so the fight stays the one the band is about.
- **The priests are of category `ranged` with no missile.** The engine's AI stands that category behind the line,
  which is where priests belong; as `infantry` it would put them in the line.
- **Band 3 is a clock, not "first blood".** The clause kinds have no "who drew blood first". The band stops the
  battle at tick 2500, before the spearmen are within a javelin's 35 m, and asserts that by then at least 3 in
  100 spearmen are down in nine battles of ten and not one slinger in any.
- **Band 4 is two files that differ by one command.** The priests stand 45 m behind the spearmen in both; in one
  they blow. A first version had no priests in the losing fight, and their mere presence (allies near) won 6 of 8
  for Israel without a blast: that would have measured the wrong thing.
- **The marsh does not weaken those who stand in it** (the flagship's marsh takes a tenth off defence). It
  slows, tires and takes the whole weight of a charge (`charge_mult` 0); the ford and the forest take half.
- **`fear` is strong.** `morale.w.fear` is −8 a second: eight seconds of the horn take 64 points from a
  regiment. At −6 the blast turned 8 of the band's first 10 fights; at −8, all 10.
- **Morale breaks slower than in the flagship.** `casualty_rate_ref` 0.15 for the flagship's 0.05: with 0.05 a
  line of tribesmen broke within fifteen seconds of contact whatever its numbers, and no blast could come in time.
- **A walk tires a quarter as fast as in the flagship** (`fatigue.rate_walk` 0.001, march 0.0005, armour's
  share a quarter). On this field an army walks 250 m to its enemy; at the flagship's rates it arrived
  exhausted, its morale drained on the way and the battle of band 5 never joined.
- **The chariots' charge lasts 160 ticks** (`combat.charge_window_ticks`) and they stand two deep
  (`canaan:chariot_line`): in the scaffold's line of four ranks with the flagship's window, only eight of thirty
  struck and none with the charge's bonus.
- **Israel holds the ridge.** The engine's army AI chooses `defend` for Israel on high ground and `attack` for
  Canaan; I left the choice to it. The brief's story has Israel coming down on the camp; a player who commands
  Israel can.
- **Both engine changes are one commit.** They touch the same function of the combat formulas, were asked for
  by one brief and have one test file.

## State

The last run of each, with its date and its result:

- `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5`: 2026-12-10, on the commit
  `c23586f`, Windows, the GPU adapter: **accepted**. All eleven checks pass: validate, assets, scenarios,
  determinism (10 files), bands (6 files over 50 seeds, 8 assertions held), result, strings, captures (6 of 6),
  app_scripts (12 steps), minimums, brief.
- `cargo run --release -q -p il_cli -- guard`: 2026-12-10, same commit, Windows: **9 steps passed** in 2394 s.
  The hash goldens stand unblessed. The bench step passed with its warning that six stages were slower than
  the baseline (the Ai stage the most, +96 % on `perf_20k`); the whole tick was 47 % faster than the baseline,
  the baseline was recorded on another machine, and no commit of this run touches `il_ai` or the stages named.
- CI on the branch `game/canaan` (the run's id): **not run.** The push of 2026-12-10 started no
  CI run: `ci.yml` runs on a push to `main`, on a pull request and on a dispatch, and this session may neither
  open a pull request nor dispatch `ci.yml` (the dispatch was refused; `gh pr` is denied by
  `.claude/unattended.settings.json`). The guard, which is all a CI job runs, passed here on Windows (above); it
  has not run on Linux for this branch. A pull request from `game/canaan`, or `gh workflow run ci.yml --ref
  game/canaan`, by the owner closes this.
- The nightly workflow on the branch (the run's id): `48597875426`, 2026-12-10, on `game/canaan` at the
  build-report commit after `c23586f`: **green in its three jobs**, acceptance (windows-latest), acceptance
  (ubuntu-latest), scenario bands (windows). The acceptance jobs accept every game under `games/` in full with
  the brief's minimums, on the software adapter. The bands job shows one annotation "Process completed with exit
  code 1" on a step the job does not fail on; I did not read that step's log.

The box of T4-071 in `docs/09-tasks-phase-3-5.md` is not ticked by this run: its Done-when also asks for the
exported session under `docs/evidence/phase4/canaan/`, which is made from outside the session.

## Engine changes made for this game

- `6775b18` **T4-071: the fear effect and ground that hinders a charge.**
  - *The `fear` effect is executed* (Simulation Spec SIM-MOR-018, SIM-ABIL-002/003/005): a hostile status with
    a duration that sets the morale factor `fear` (weight `morale.w.fear`) on every enemy regiment in the
    ability's area. An ability whose only effect is `fear` is now executable (`il_data`).
  - *A zone type takes `charge_mult`*, 0 to 1, default 1 (SIM-CMBT-019, SIM-MOVE-031): the charge bonus of a
    blow that lands on a defender standing in the zone is multiplied by it.
  - Tests: `crates/il_sim_battle/tests/fear_and_mire.rs` (five tests on the test mod
    `tests/mods/mire_and_dread/`), a unit test in `il_data/src/ability.rs`, the charge formula's unit test.
  - Bands that hold them: `shofar_turns_the_fight` against `spearmen_lose_without_the_shofar` (fear);
    `chariots_fail_in_the_marsh` against `chariots_break_spearmen_in_the_open` (charge_mult).
  - No flagship hash golden and no flagship band moved: every shipped zone keeps `charge_mult` 1 and no shipped
    ability has `fear`. The goldens were not blessed.

## Friction

1. **Fatigue from walking drains morale to nothing before the fight, silently.** With the scaffold's rules a
   regiment that walks 140 m is Tired and one that walks 400 m is spent, and the `fatigue` morale factor then
   takes it to 0 with no enemy near. The full battle ran 14,000 ticks without a blow and the band only said
   "Israel wins 10/10". It took `inspect` every 2000 ticks to see it. (The rehearsal's carried item "a warning
   for a unit that tires before it reaches the fight" is this.)
2. **The engine's AI crosses the field at under half walking pace** and then rests up to two minutes at
   `approach_distance`, under 150 m slings. Nothing says how long an AI battle on a map of a given size will
   take; `tick_limit` had to be found by trial.
3. **`defend` puts the line on the highest sample within 200 m, which was the map's edge.** The first ridge
   rose to the north edge and Israel's line stood at y = 598 of 600. I moved the crest inward. `map check` could
   warn when the highest ground of a deployment zone's surroundings is the border.
4. **Line of sight shrinks on low ground and an order at an unseen target is rejected.** A unit with
   `los_radius` 300 on the plain saw 217 m; the scripted `AttackRegiment` of a band was rejected at tick 1 and
   the band only counted "1 rejected commands". The rejection's reason is not in the band's output.
5. **The charge window against staggered first blows.** A regiment's first attacks are staggered over the
   attack interval, so with the scaffold's `charge_window_ticks` the chariots' charge bonus was spent before most
   of them struck. Nothing in `describe rules` ties the two numbers together.
6. **No factor breakdown of morale.** `inspect --trace regiment` gives morale each tick but not which factors
   moved it. Finding that `casualty_rate` broke the tribes (and that `morale_base` hardly matters, since morale
   recovers to 100 before contact) took four sweeps and reading the rules file.
7. **`morale_base` is close to meaningless in a battle that starts more than 60 m apart**: every regiment
   recovers to 100 on the approach. The field's name suggests it sets how steady a unit is.
8. **Band clauses.** No "first blood" or "before X happens" clause (band 3 is a clock instead); a band file
   cannot name a scenario file, so four scenarios are copied into bands and kept alike by hand; `sweep` cannot
   vary a regiment's `count` or position (both carried from the rehearsal).
9. **A band's presence effects.** Nothing warns that adding a silent regiment changes a fight; I only found
   that the priests' presence, not their horn, was winning by sweeping `w.fear=0`.
10. **Refused shell calls.** In this unattended session a pipe into `grep -v`, `sed -i`, a `for` loop over
    scenario names, and a one-line `python -c` to read a trace were refused; each was replaced by the editor
    tools or by several plain calls. A `il_cli inspect --fields morale,strength` that prints a table would have
    made the python unnecessary.
11. **`il_cli.exe` is locked on Windows while `cargo test -p il_cli` runs**, so `cargo run -p il_cli` fails
    meanwhile; I used the release build beside it.
12. **Asset lints report only the worst pairing.** `low_contrast` named one pair of colours a run; fixing a
    sprite took a run per pair.
13. **`new game` leaves its placeholders to be removed by hand**: units, factions, recipes, generated sheets,
    icons, the map and its height file, the scenario, the band, the session and the app script, some thirty
    files, and `assets gen` and `map apply` do not prune what they made before (carried from the rehearsal).
14. **`map check` warns `deployment_far_from_edge` at 70 m but not at 40 m**; the limit is not in the
    diagnostic's text.
15. **The road draws as blocks several times its width at close zoom** (see `after_the_shofar.png`): a road 8 m
    wide is drawn some 15 m wide in squares.
17. **The guide says "the push starts CI" and it does not.** `ci.yml` has no trigger for a push to `game/*`,
    and the two ways to start it (a pull request, a dispatch of `ci.yml`) are outside what an unattended session
    may do. Part three of "done" cannot be reached by the agent as the guide and the settings stand: add
    `game/**` to the push branches of `ci.yml`, or allow `gh workflow run ci.yml --ref game/*`.
16. **The AI's own commands are rejected and counted** ("26 rejected commands" over 50 seeds of band 5) with no
    way to see which from the band's output.
