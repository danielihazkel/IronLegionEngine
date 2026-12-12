# canaan: build report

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
