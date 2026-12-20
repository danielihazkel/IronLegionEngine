# The friction pass of the campaign proof (T5-072)

Every point of friction the campaign proof recorded, with what was done about it: a change made in this pass, a change made before it, or an item carried to the next phase's list in `docs/09-tasks-phase-3-5.md` ("Carried from the campaign proof", CF-1 to CF-9) with its reason. The sources are the campaign half of the proof's build report (`games/canaan/BUILD_REPORT.md`, eleven items), the three calls the run was refused, what the launching session saw, and the rehearsal's page (`../rehearsal.md`), whose own findings were answered before the proof.

**Changed in this pass** (commit `T5-072: Friction pass`):

- **F1** the building schema and the technology schema say what a morale modifier of the campaign is: the morale a regiment starts with, recovered before lines that open far apart meet. The campaign guide's §6 says it in a line.
- **F2** `docs/08` §5m says which way a script's `ground` point runs (`y` north, up the screen), and that a `wait` for a state returns before the state's first frame, so a widget of the battle is waited for before a `tree` or an `assert`.
- **F3** the first guide's command table says that `bands` takes a folder or one file.

**Changed before it:** **P1** the map tools run beside a built campaign map gone stale (`f9bcd98`, from the rehearsal). **P2** the campaign guide's §6 says that an engine power keeps no army above its income, to read the attitudes' terms, and what the victory share does; §3 which way `y` runs on a campaign map (`f9bcd98`). **P3** a game takes a further brief up in its own manifest, and a brief can ask for a building effect (`cf7ea1d`). **P4** the engine's tests no longer take the proof game for a game without a campaign, or count its maps (the proof's own `79b991e`, `eb18bc4`).

## The proof's build report

| # | The item | Answer |
|---|---|---|
| 1 | `new campaign` refused the game: its one map had no reinforcement edges | none needed: the message said why, and the answer was the four maps the brief asked for |
| 2 | The engine's own tests named `games/canaan` as the game without a campaign; the game's first campaign file broke `cargo test` | P4. What still names the game holds it as a game (the lints of every held game) or copies it without its campaign |
| 3 | `bands` takes a folder, not a file | F3: it takes a folder or one file; the run gave it two. CF-9 |
| 4 | `morale_mod` is erased by recovery before contact; nothing in `describe`, the schema or the guide says so | F1; CF-1 for the rule itself |
| 5 | The engine power in debt disbands its dearest regiments, and the table of `campaign run` does not say why an army shrank | P2 for the rule; CF-3 for the table; CF-2 for the rule's question |
| 6 | The scaffold's placeholders are still removed by hand | CF-4 |
| 7 | App scripts: the field's `y` runs up the screen; a battle capture's sidecar has no row a regiment; `tree` after `wait state battle` showed the loading frame | F2; CF-5 |
| 8 | The report line uses the province's name, not the settlement's | none needed: the failed assert printed the text |
| 9 | Shell refusals: a `for` loop, `cd … &&` | none: the first guide's §1 says to keep a shell call plain, and each was done another way at once |
| 10 | `describe rules` prints everything | CF-6 |
| 11 | A campaign capture of a tall map covers 23% of the picture | CF-7 |

## The refused calls

| # | The call | Answer |
|---|---|---|
| 1 | a `for` loop over four map scripts | row 9 |
| 2 | `git status … && cd games/canaan && cat …` | row 9 |
| 3 | a bare `git push` | none: the first guide's §1 names it among what is refused, and the push with its branch followed |

## What the launching session saw

| # | The item | Answer |
|---|---|---|
| 1 | The holy place does what the brief asked and decides little in a campaign as it plays: the agent said so itself, and tuned no band around it | F1; CF-1, put to the owner |
| 2 | The nightly was dispatched on `eb18bc4`; the tip `73d5289` changes the build report alone | none: CI ran on the tip and is green |
| 3 | `validate` asks of a campaign's terrains a battle map with reinforcement edges for both sides, and the first proof's map had switched them off | none: the refusal named the map and what it lacked, and `docs/12` §3 says what such a map needs |

## The rehearsal

Its six findings and their commit are in `../rehearsal.md`. Two were carried: a river drawn on a campaign map (CF-8) and the war chest (CF-2).
