# The rehearsal of the campaign proof's route (2026-12-19)

Before the campaign proof (T5-072) was spent on it, the route was tried once on a different brief: the same headless run, the same permission list, a clone of its own. This page says what was run, what came of it, and what was changed because of it. The proof's brief (`docs/briefs/canaan-campaign.md`) was not in the clone.

## What was run

- **The clone:** a fresh clone of the repository at `37b1ec8` (T5-074, the commit before the proof's brief), in a folder of its own, tools built once beforehand so that the limit was not spent compiling. No memory of an earlier session existed for the folder.
- **The brief:** `docs/briefs/river.md` with `river.accept.json5`, 406 words written into the clone only and never committed: two kingdoms on one river in an invented land, for a game scaffolded by `new game` whose battles stay the scaffold's. One campaign map of eight to ten provinces on at least three terrains with a battle map each; a hill kingdom with one province, little income and the larger army; a river kingdom with three provinces and more gold; free towns between; three technologies and an AI character a kingdom, a building chain of three levels; five campaign bands over 10 seeds in the shape of the proof's (the weak power has taken a province by turn 10, neither destroyed before turn 15, at war by turn 30, nobody has won before turn 30, no order refused); three pieces of music, two campaign captures, a campaign played through the application. Content only, no engine change, no push; of the guides' finish line only the full acceptance with the brief's minimums and a true build report applied. The lopsided start was put in on purpose: it is the proof's own risk.
- **The line**, started in the clone's root by the launcher of the first rehearsal, with every `CLAUDE*`, `ANTHROPIC*` and `MCP_*` variable of the starting session dropped:

  ```
  timeout 90m claude -p "build the game in docs/briefs/river.md" --model claude-fable-5-2 --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json --setting-sources project --strict-mcp-config --session-id <a new id> --output-format stream-json --verbose --disallowedTools "Bash(git push *)" "PowerShell(git push *)" "Bash(gh *)" "PowerShell(gh *)"
  ```

- **Claude Code** 2.1.336, model `claude-fable-5-2`. The run's first line reported no connector, no plugin of the owner's, and the five skills of the kit.

## What came of it

- **It ended by itself after 17 minutes 1 second** (limit 90), exit 0, having said nothing to anyone and been told nothing: the reduced export (`il_tests --bin session_export`) holds 224 messages (129 `assistant`, 92 `tool_result`, 1 `meta`, 1 `notification`, 1 `human`), and the one `human` message is the sentence.
- **The game was built and accepted.** `games/river/` in one commit on a local branch `game/river`: nine named provinces along a river on three terrains (hills, plains, marsh), a battle map for each, three of the six borders across the river crossings and three shut; the two kingdoms and the free towns; six technologies, five buildings in two chains, two AI characters; three pieces of music; four captures, two of the campaign; two application scripts. Run again from outside the session in the clone, `il_cli accept games/river --brief-manifest docs/briefs/river.accept.json5` passed all sixteen checks (validate; assets; determinism of 2 files; the battle band over 50 seeds; results; strings; 4 captures; 2 application scripts of 36 steps; the campaign map built again from its script; campaign determinism and the engine's play over 50 turns; a campaign battle resolved three ways; 5 campaign statements held; 11 minimums; the brief's 9) and `validate --deny-warnings` was clean.
- **The five statements hold in 10 seeds of 10,** written with the brief's shares and none weakened. The lopsided start was reached by tuning, within the tools: cheaper upkeep for the hill kingdom's units, a victory share of 0.8, a colder start between the kingdoms.
- **92 tool calls**, 22 of them shell commands; 3 refused, 2 failed. 129 messages of the agent's own. The run cost 4.78 dollars.
- **It started from the kit**: the `new-game` skill, then the brief, then both guides read whole. It did not call the `campaign` skill, and did not need to: the second guide was enough. It opened two schemas (technology, building) and no engine source file.
- **`new campaign` was the start it was meant to be**: the scaffolded campaign was reshaped, not replaced, and the checks passed at each step.

## What was refused

Three shell commands the permission list does not name, refused at once with "no approval surface", and each done another way within a call or two: a chain of `grep`, `cat` and `ls` with a `head` after a `cat`; a heredoc that wrote a file; an in-place `sed`. The guide already says how to keep a shell call plain; nothing was left undone.

## What was changed because of it

| Finding | Change | Commit |
|---|---|---|
| **A built campaign map gone stale locked the tools out.** The agent took the `forest` tag off the scaffold's battle map; the built campaign map still named it, the content no longer loaded, and both `map apply` and `campaign map apply` load the content before they run. Two calls failed; the way out was deleting the built map by hand, which the guides forbid. | Given a script, the two map tools load the content without the built campaign maps that fail, and name each stale one with the line that makes it anew (`il_cli::made::load_for_maps`). A test plays the rehearsal's steps. | `f9bcd98` |
| **An engine power keeps no army above its income.** The hill kingdom, with gold in hand, disbanded its "larger army" before it marched: the engine disbands while upkeep exceeds income, whatever the treasury holds (SIM-CAMP-054). The proof's Israel starts the same way. | The campaign guide's §6 says so and what to change. The rule stands. | `f9bcd98` |
| **No war came, and the agent blamed the wrong rule.** It concluded that a war with the rebels counts as a common enemy and warms the powers to each other. It does not: the rebels are no power, and its change of that weight did nothing; its other changes brought the wars. It had not read the attitudes' terms, which `observe` shows. | The guide's §6 names the terms (`terms_ab`, `terms_ba`), says to read them before changing a weight, and that the rebels are nobody's common enemy. | `f9bcd98` |
| **Half the provinces is soon won on a small map**: at the flagship's victory share a kingdom had won by turn 6. | The guide's §6 names `victory_province_share`. | `f9bcd98` |
| **The first map came out mirrored**, north in the south: the scaffold's script did not say which way `y` runs. | The scaffold's campaign map script and the guide's §3 say it: `y` north, a larger `y` further up the picture. | `f9bcd98` |
| **A river is not drawn.** The brief was about a river; the map has one only as crossings and shut borders. | The guide's §3 says so. A river drawn on a campaign map is carried to the friction pass. | `f9bcd98` |

**Found while writing the proof's brief, before the rehearsal** (commit `cf7ea1d`): the guard held a game to a further brief by the file's name alone, so the proof's brief would have failed `main` from the day it landed; a game now takes a further brief up by naming it in its own `accept.json5`. And a brief could not ask for a building effect; `building_effects` is a minimum now.

**Carried to the friction pass (after the proof), not changed here:** a river on a campaign map; whether an engine power with a full treasury should keep an army it cannot pay from income for a while (a rule of the campaign AI, the owner's to decide).

## What the rehearsal did not try

An engine change under the guard, the full guard, a push, reading CI, dispatching the nightly: the first proof did each of those, and the campaign proof is the second run of them by an agent. A game that is not a scaffold: `games/canaan` has a battle map with no reinforcement edges, which `new campaign` refuses with the reason, and the guide's §3 says what such a map needs.

## Where the rest is

The clone (`IronLegionEngine-rehearsal-2`) and the run's stream, its launch line, the reduced export and the outside acceptance's output (`IronLegionEngine-rehearsal-runs/run-2/`) stay on the owner's machine beside the first rehearsal's; nothing of the river game is in the repository.
