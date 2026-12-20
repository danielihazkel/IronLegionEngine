# The campaign proof run (T5-072, 2026-12-20)

An agent that had never seen this repository was given one sentence and gave the proof game `games/canaan/` a campaign, with one change to the engine, to the finish line of the two guides. This page says how it was run, what came of it and what was checked afterwards. `session.jsonl` beside it is the session's reduced export; `tests/tests/proof.rs` reads it.

It was the first attempt, and there was no other.

## How it was run

- **The clone:** a fresh clone of `main` alone at `92ae7cc` (the merge of the pull request that brought the brief), in a folder no session had worked in: no memory, no transcript, no pre-built tools. The first proof's attempt branch was never fetched.
- **The line**, started in the clone's root with every `CLAUDE*`, `ANTHROPIC*` and `MCP_*` variable of the starting session dropped:

  ```
  timeout 12h claude -p "build the campaign in docs/briefs/canaan-campaign.md" --model claude-fable-5-2 --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json --setting-sources project --strict-mcp-config --session-id 1941f429-66de-49fc-8d62-c21e5872276f --output-format stream-json --verbose
  ```

- **Claude Code** 2.1.336, model `claude-fable-5-2`. The run's first line reported no connector, no plugin of the owner's, and the five skills of the kit.
- **The brief** as merged in pull request 20: the owner left it as it was.
- **A rehearsal came first**, on another brief in another clone (`../rehearsal.md`).

## What came of it

- **Started** 2026-12-20T05:59:34Z, **ended by itself** 09:18:49Z: 3 hours 19 minutes of a 12 hour limit, exit 0. Nothing was sent to it and it asked nothing: the export holds one `human` message, the sentence, and no message of a kind the reducer does not know.
- **It started from the kit:** the `campaign` skill, the brief and its minimums, both guides, then `new campaign`, which refused the game because its one battle map had no reinforcement edges and said so; the agent wrote the four maps the brief wanted and ran it again.
- **308 tool calls**, 134 of them shell commands; 3 refused, 7 failed (below). 436 messages of its own; one compaction of its context on the way.
- **Five commits** on `game/canaan-campaign`, each titled `T5-072: …`: three engine tests that took Canaan for a game without a campaign (`79b991e`), the holy place (`3df6c38`), the campaign (`182ec89`), a test that counted the game's maps (`eb18bc4`), the build report's state (`73d5289`).
- **The engine change, in a commit of its own with its documents, its schema and its tests:** the building effect `battle_morale` (SIM-CAMP-022). While a faction holds the province where such a building stands, every regiment of that faction, an army's and a garrison's, starts its battles with that many more morale points; the effects of several add up; it stands beside the debt's term and the technologies'; a captured building works for its new holder. The campaign AI counts it in `building_worth`. `il_sim_campaign`'s `a_holy_place_gives_morale_to_the_regiments_of_whoever_holds_its_province` and a parse test in `il_data`, on a test mod's shrine. No flagship content uses it, and no hash golden moved: nothing was blessed.
- **The campaign:** `canaan:land`, fifteen named provinces from the Negev to Hazor on four terrains, a new battle map for each (the Jordan valley, the hill country, the coastal plain, the marsh by Merom), four seasons of weather. Israel at Gilgal alone with the Tabernacle and Joshua's host; Hazor's league in four provinces of the north; the cities of the land, a rebel faction with a militia and a captain of its own, in the other ten. Twelve technologies, eleven buildings (a muster chain and a walls chain of three levels each, the walls as garrisons; granaries and markets; and the Tabernacle, which nobody can build), an AI character a power, six pieces of music from recipes, four campaign captures, and a campaign played from the menu as Israel: the march on Jericho, the battle fought on the field by the script's own orders, the next turn.
- **The five statements over 20 seeds**, as the rerun below found them (`campaign_bands.txt`): Israel has taken a province by turn 10 in 19 of 20 (asked 16); neither power is destroyed before turn 20 in 20 (asked 18); the powers are at war by turn 40 in 19 (asked 15); nobody has won before turn 40 in 19 (asked 18); no order of the engine's is refused in 20. Over the 40 turns Israel holds 8.3 provinces on average and Hazor 6.7.
- **The Tabernacle's band** (`bands.txt`): the same fight over 50 seeds, Israel wins 2 without it and 47 with it.
- **Its own checks:** the full acceptance with both briefs' minimums and the full guard on the machine of the run (the first guard run failed on a test of the engine's that counted the game's maps; `eb18bc4` answers it); then the push, CI and the nightly, read to their end.

## What it said about its own work

The build report says plainly what the holy place does not do. `battle_morale` moves only the morale a regiment starts with, and a regiment with no enemy near recovers to its ceiling: campaign battles deploy some 340 m apart, so the Tabernacle's points are gone before the lines meet, and the formula that settles a battle nobody watches counts no morale at all. The band shows the effect in a fight joined at 50 m, where it decides the fight. The same is true of the morale lost to debt and won by technology, which were in the engine before. Making such an effect tell in every battle is a change to the morale rules that moves the flagship's goldens; the agent did not make it under this brief and said so. It is the first row of the friction pass and a question for the owner.

## What was refused, and what failed

The three refusals were shell commands the permission list does not name, refused at once with "no approval surface"; each was done another way within a call or two and none left anything undone.

| # | The call | What it did instead |
|---|---|---|
| 1 | a `for` loop over four map scripts | a call a map |
| 2 | `git status … && cd games/canaan && cat …` | its reading tool |
| 3 | a bare `git push` | `git push origin game/canaan-campaign` |

Seven calls failed in the tool, each read and answered: a compile error in its own new test; a `cat` that named a file that does not exist; a campaign asked of a mod that has none; two asset lints (a contrast it then fixed); `bands` given two files where it takes a folder or one; and the first quick acceptance of the campaign.

## What was checked afterwards

Run and read by the session that launched it, without touching the game.

| The check | Result |
|---|---|
| The branch `game/canaan-campaign` on the remote | at `73d5289`, the clone's own tip; the clone's tree clean |
| CI started by its push of `eb18bc4` | run 50600763714: green in every job, the guard on Windows and on both Linux profiles |
| CI started by its push of `73d5289` (the head, the build report alone) | run 50606700869: green |
| The nightly it dispatched on the branch | run 50600767343 on `eb18bc4`: green in its three jobs, the full acceptance on Windows and on Linux among them |
| `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5`, run again in the clone | accepted, at `73d5289`: all sixteen checks pass. 10 band assertions held over 50 seeds in 8 files, 10 of 10 captures, 2 application scripts of 67 steps, the campaign map built again from its script, the campaign equal twice over 50 turns and through a restore, no order refused, a campaign battle resolved three ways, 5 campaign statements held, 14 minimums, and the 18 minimums of the two briefs reached. Its report is `accept.json` beside this page, with `bands.txt` and `campaign_bands.txt`; the detail files they name were written under `target/` and are not committed |
| The second brief is held by the game itself | `games/canaan/accept.json5` names `../../docs/briefs/canaan-campaign.accept.json5` under `briefs`; the report lists both briefs |
| `il_cli guard`, run again in the clone | 9 steps passed in 3,116 s, the hash goldens unchanged; the bench step passed with its warning that this machine is slower than the baseline's |
| `battle_morale` is an effect of a building of the game | `canaan:tabernacle` (`{ kind: "battle_morale", value: 20 }` among its effects), placed at Gilgal by the map script |
| `battle_morale` is held by an engine test and a band | `il_sim_campaign` `a_holy_place_gives_morale_to_the_regiments_of_whoever_holds_its_province`; `without_the_tabernacle` against `with_the_tabernacle` |
| The build report's friction list | eleven items for the campaign |
| The export | one `human` message, the sentence; none `peer`, none `other` (`tests/tests/proof.rs`) |

## What the run cost

17.90 US dollars of usage at the run's own count. The rehearsal cost 4.78.

## What stays on the machine of the run

The raw transcript and the run's stream (every tool result, every picture the agent looked at) are not committed. The export leaves out tool output and the agent's private reasoning, turns a home folder into `~`, and counts what it left out in its first line.
