# The friction pass (T4-072)

Every point of friction the proof recorded, with what was done about it: a change made in this pass, a change made before it, or a task filed in `docs/09-tasks-phase-3-5.md` with its reason. The sources are the build report of the proof (`games/canaan/BUILD_REPORT.md`, fourteen items), the build report of the first attempt (seventeen items; on the branch `attempts/canaan-1`), the calls each run was refused, the five items the rehearsal carried here (`../rehearsal.md`), and what the launching session found on the way.

**Changed in this pass** (commit `T4-072: Friction pass`):

- **F1** the unattended list allows `git ls-files` (a read; two runs were refused it).
- **F2** the guide §1 says what else a run with nobody watching is refused (a pipe into another program, `$?`, a `git` subcommand off the list, a bare `git push`) and to read and search with the reading tools.
- **F3** the guide §5 says what `morale_base` is, that a control band keeps the same regiments on the field, how the engine's AI approaches (`approach_distance`, the stand-off) and what that does to a missile that outranges it and to `tick_limit`, and that an order at an unseen regiment is rejected while `bands` only counts it.
- **F4** the guide §8 and the `engine-change` skill say that a new field on a content type needs `docs/schemas/<kind>.schema.json`; the guide says that on Windows the tool cannot be rebuilt while its own tests run.
- **F5** the guide's command table says `validate` takes more roots as more paths.
- **F6** `morale_base` is described as what it is in `unit-type.schema.json` and the SDK §4.1 table.
- **F7** `map.deployment_far_from_edge` names its limit in the message.
- **F8** `il_cli accept` builds `il_app` before it uses it, so an application older than the sources never judges a game.

**Changed before it:** **P1** `ci.yml` starts on a push to `game/**` (pull request 7, `0c75ac6`), with `a_push_of_a_games_branch_starts_ci`. **P2** the session reducer takes the home folder out of a project folder's dashed name (`T4-071: the proof's evidence`).

## The proof's build report

| # | The item | Answer |
|---|---|---|
| 1 | No approval surface; refusals not predictable from the guide (`$?`, a pipe into `grep`, `python -c`); the JSON Lines of `inspect` and `play` can only be read by regular expression | F2; T5-080 (`inspect --summary`) |
| 2 | `inspect` does not say what the AI is waiting for; the guide is silent on tuning an AI profile | F3; T5-080 (the plan's reason) |
| 3 | The default AI profile assumes the flagship's ranges and widths; a lint could say so | F3; T5-084 |
| 4 | `casualty_rate_ref` is a fraction: a regiment of 24 routs from its second death, and nothing warns | T5-084 |
| 5 | A `line` of 24 is four ranks deep and a scenario cannot ask for fewer | T5-086 |
| 6 | `AttackRegiment` at an unseen target is rejected and `bands` shows only a count | F3; T5-081 |
| 7 | `morale_base` is only where a regiment starts | F3, F6 |
| 8 | A new field on a content type needs its JSON Schema, and only a failing test says so | F4 |
| 9 | `il_cli validate` has no `--mod`; several roots are positional | F5 |
| 10 | `assets lint` reports the first failing colour pair only; `frame_overflow` does not name a size to try | T5-090 |
| 11 | The scaffold's placeholders are removed by hand, file by file | T5-083 |
| 12 | `bands` over 50 seeds of a whole battle takes ten minutes, and a scenario's own fields cannot be swept | T5-082 |
| 13 | The first `accept --quick` spent 414 s in `captures`, most of it building `il_app`, unsaid | T5-088 |
| 14 | `step until Engaged regiment N` ran to `max_ticks` without saying the condition was not met | T5-089 |

## The first attempt's build report

| # | The item | Answer |
|---|---|---|
| 1 | Fatigue from walking drains morale to nothing before the fight, silently | T5-084 (the rehearsal's item too) |
| 2 | The AI crosses the field at under half walking pace and rests at `approach_distance`; `tick_limit` found by trial | F3; T5-084 (the ticks to contact) |
| 3 | `defend` put the line on the highest sample, which was the map's edge | T5-085 |
| 4 | Line of sight shrinks on low ground; an order at an unseen target is rejected without its reason in the band's output | F3; T5-081 |
| 5 | The charge window against staggered first blows | T5-084 |
| 6 | No factor breakdown of morale in a trace | T5-080 |
| 7 | `morale_base` is close to meaningless when the battle starts far apart | F3, F6 |
| 8 | No "first blood" clause; a band cannot name a scenario; `sweep` cannot vary `count` | T5-081; T5-082 |
| 9 | A silent regiment's presence changes a fight and nothing says so | F3 (a control band keeps the same regiments) |
| 10 | Refused shell calls; a table from `inspect` would have made the script unnecessary | F2; T5-080 |
| 11 | `il_cli.exe` is locked on Windows while `cargo test -p il_cli` runs | F4 |
| 12 | Asset lints report only the worst pairing | T5-090 |
| 13 | `new game` leaves its placeholders to be removed by hand | T5-083 |
| 14 | `map check` warns `deployment_far_from_edge` at 70 m but not at 40 m; the limit is not in the text | F7 |
| 15 | The road draws as blocks several times its width at close zoom | T5-087 |
| 16 | The AI's own rejected commands are counted with no way to see which | T5-081 |
| 17 | The guide says "the push starts CI" and it does not | P1 |

## The refused calls

| Run | The call | Answer |
|---|---|---|
| proof | `cp … && git diff --no-index …; echo same=$?` | F2 |
| proof | `ls …; git ls-files \| grep -E …` | F1, F2 |
| proof | an inline `python` to read an `inspect` file | T5-080 |
| proof | `git add … && git commit … && git push && git status … && gh run list …` | F2 (the bare `git push`) |
| attempt 1 | `git ls-files --others … \| grep -v …` | F1, F2 |
| attempt 1 | `cd games/canaan && cat … \| grep -v …` | F2 (the guide already named `cd` joined to a command) |
| attempt 1 | `sed -i` on three files | none needed: the guide names it, and the agent said so |
| attempt 1 | `grep -o … \| cut …` on a schema | F2 |
| attempt 1 | an inline `python` to read a regiment's trace | T5-080 |
| attempt 1 | `cp …; for s in …; do cargo run … inspect …; done` | F2; T5-081 (a band that names its scenario needs no copy) |
| attempt 1 | `gh workflow run ci.yml --ref game/canaan` | P1 |

## Carried from the rehearsal

| The item | Answer |
|---|---|
| A prune of made files in `assets gen` and `map apply` | T5-083 |
| Sweeping a scenario's own fields | T5-082 |
| A band file that names the scenario it runs | T5-081 |
| What `fled` counts in a `play` step on the side that goes on to win | T5-089 |
| A warning for a unit that tires before it reaches the fight | T5-084 |

## Found by the launching session

| The item | Answer |
|---|---|
| The Windows account name survived once in the export, inside a project folder's dashed name | P2 |
| The guard's bench step warns that the `Ai` stage is slower than the baseline (+184 % on `perf_10k` in the proof's clone) | not the proof's doing: the same warning stood at +297 % on `main` before it (`../guard_full.json`); the baseline was recorded on another machine (SAD T-21) |
| `il_cli accept` used an `il_app` two days older than the sources because it stood beside the tool, and refused an accepted game on its captures and its application script (`capture.ui_unsupported`, an unknown `--script`) | changed in this pass: acceptance runs `cargo build -p il_app` first unless `--app` names one (`find_app`, Agent Interface Spec §10); found when the launching session ran the full acceptance in its own checkout, where a release `il_app` from 2026-12-09 lay. The proofs' clones were fresh and never met it |
| A negative fetch refspec given to `git clone -c` does not keep a branch out of the clone | no change to the engine: the proof's page says how the clone was made |
| A standing word for merging fix pull requests was not accepted by the app's own check | no change to the engine: the owner is asked for each merge |

## The engine changes, read against TDD §18

Both commits were read by the launching session after the run.

- **`fear`** (`31687de`): the flag lives in `StatMults`, the cache of a regiment's statuses, which is rebuilt from the status list whenever it changes and on restore, so nothing new enters the snapshot or the hash that the list did not already carry; the morale stage reads it through the row it already builds; the AI's new test for an area that only harms reads the side's own fogged snapshot. No clock, no map iteration, no float outside `Scalar`. Its test runs one thread against eight with a restore in mid-status.
- **`charge_mult`** (`a8860d6`): a content field, in the content hash; read by the melee only for a blow inside a charge window that no brace negates, through the map's zone lookup the terrain defence already uses. Default 1: every shipped zone, band and golden is as it was, and no golden was blessed.
- Nothing to fix was found. The guard, the flagship's goldens and the cross-system hash comparison were green on the agent's own pushes.
