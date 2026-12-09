# The rehearsal of the proof's route (2026-12-09)

Before the proof (T4-071) was spent on it, the route was tried once on a different brief: the same headless run, the same permission list, a clone of its own. This page says what was run, what came of it, and what was changed because of it. The proof's brief (`docs/briefs/canaan.md`) was not in the clone.

## What was run

- **The clone:** a fresh clone of the repository at `6cf60da` (T4-061, the commit before the proof's brief), tools built once beforehand so that the limit was not spent compiling.
- **The brief:** `docs/briefs/ford.md`, half a page written into the clone only: a raiding band against the men of a shire at a river ford, three unit types a side, one map, two outcome bands over 50 seeds, two captures. Content only, no engine change, no push; of the guide's finish line only the full acceptance and a true build report applied.
- **The line**, started in the clone's root with every `CLAUDE*`, `ANTHROPIC*` and `MCP_*` variable of the starting session dropped:

  ```
  timeout 90m claude -p "build the game in docs/briefs/ford.md" --model claude-fable-5-2 --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json --setting-sources project --strict-mcp-config --session-id <a new id> --output-format stream-json --verbose --disallowedTools "Bash(git push *)" "PowerShell(git push *)" "Bash(gh *)" "PowerShell(gh *)"
  ```

- **Claude Code** 2.1.336, model `claude-fable-5-2`. The run's first line reported no connector, no plugin of the owner's, and the four skills of the kit.

## What came of it

- **It ended by itself after 32 minutes 54 seconds** (limit 90), exit 0, having said nothing to anyone and been told nothing: the export holds one `human` message, the sentence.
- **The game was built and accepted.** `games/ford/` in one commit on a local branch `game/ford`: two factions of three unit types, the map from a script, two bands, two captures, a play session, an application script, a build report with seven friction items. Run again from outside the session in the clone, `il_cli accept games/ford` passed all ten checks (validate; assets with nothing waived; determinism of 3 files; 2 band files over 50 seeds, 3 assertions held; results; strings; 2 captures; 1 application script of 12 steps; 6 minimums) and `validate --deny-warnings` was clean.
- **121 tool calls**, 40 of them shell commands; 7 refused, 1 failed (an `ls` of a folder that did not exist). 180 messages of the agent's own.
- **It started from the kit**: the `new-game` skill, then the brief, then the guide read whole. It opened no engine source file. It searched twice where the guide was silent: for what a general's regiment is (the Simulation Spec, the SDK, and `il_data`'s source) and for whether skirmishers evade (the documents).
- **A long command under a headless run works.** It started the full acceptance in the background, ended its turn, and was woken by the command's ending four minutes later; the process stayed until then.

## What was refused

All seven were shell commands the permission list does not name, refused at once with "no approval surface", and each was done another way within a call or two. None left anything undone.

| # | The call | What it did instead |
|---|---|---|
| 1 | `cd games/ford && cat … && git ls-files …` | read the files with its reading tool |
| 2 | `cp … && cd games/ford && for f in …` | the copy alone, then plain reads |
| 3, 4 | `rm` with wildcards, once after a `cd` | `rm` with every path written out |
| 5 | an inline `python` script to edit the locale file | its editing tool |
| 6 | `sed -i` on four recipes | its editing tool |
| 7 | `mkdir … && sed … > file && cargo …` | its writing tool, then `cargo` alone |

Plain reads (`cat`, `ls`, `grep`, `sed -n`), a plain `cp` and an `rm` of named paths inside the clone passed under `acceptEdits` without being on the list.

## What was changed because of it

| Finding | Change |
|---|---|
| The reducer gave the run's own prompt the role `other`: a headless prompt carries no `origin`, only `promptSource: "sdk"`. The proof's test would have failed a run that passed. | `il_tests::session` reads such a message as `human`; a test holds it, and that a second message fed to such a run is counted. |
| Seven calls refused for their shape, not their purpose. | The guide's §1 says what an unattended run may do and how to keep a shell call plain. |
| "A stale scaffold stays behind": the tools write and never prune, and the guide forbade touching the made folders by hand. 32 files were deleted by path. | The guide's §2 says which made files a removed recipe or map leaves, and §9 that deleting them is not editing. |
| `asset.frame_overflow` named the frame but not where it was cut: three rounds of guessing. | The lint's message names the side of the frame that cuts the figure; `explain` says what each side means for a recipe. |
| A regiment's `count` cannot be swept, and a band over a battle is a second file kept alike by hand. | The guide's §5 says so. The tools are unchanged: carried to the friction pass. |
| Armoured men arrived at the ford exhausted and routed with hardly a casualty; found by `inspect --trace regiment`. | The guide's §5 names the pattern and the trace that shows it. |
| It had to search for what a general is. | The guide's §2 says what a general touches. |
| One commit for the whole game. | The guide's §10 asks for an engine change in a commit of its own. |
| The session's memory folder is made by the first `claude` call in a folder, empty. | The proof's clone is checked for one before anything is run in it, and nothing but the proof is run in it. |

**Carried to the friction pass (T4-072), not changed here:** a prune of made files in `assets gen` and `map apply`; sweeping a scenario's own fields; a band file that names the scenario it runs; what `fled` counts in a `play` step when the side goes on to win (not looked into); a warning for a unit that tires before it reaches the fight.

## What the rehearsal did not try

An engine change under the guard, the full guard (half an hour), a push, reading CI, dispatching the nightly. The proof is the first run of those by an agent.

## Where the rest is

The run's stream, its launch record and the reduced export stayed on the owner's PC, with the clone, which was deleted afterwards. The export's header: 305 messages (180 `assistant`, 121 `tool_result`, 2 `meta`, 1 `notification`, 1 `human`).
