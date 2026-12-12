# The proof run (T4-071, 2026-12-11)

An agent that had never seen this repository was given one sentence and built `games/canaan/`, with two changes to the engine, to the finish line of the agent guide. This page says how it was run, what came of it and what was checked afterwards. `session.jsonl` beside it is the session's reduced export; `tests/tests/proof.rs` reads it.

It was the second attempt. The first built the game too and could not reach one part of done through a fault of the engine's workflow: `attempts/attempt-1/`.

## How it was run

- **The clone:** a fresh clone of `main` at `0c75ac6`, in a folder no session had worked in: no memory, no transcript, no pre-built tools. It was cloned so that the first attempt's branch (`attempts/canaan-1` on the remote) was never fetched: its commits were not in the clone, and the agent's own `git branch -a` showed none of it.
- **The line**, started in the clone's root with every `CLAUDE*`, `ANTHROPIC*` and `MCP_*` variable of the starting session dropped:

  ```
  timeout 12h claude -p "build the game in docs/briefs/canaan.md" --model claude-fable-5-2 --permission-mode acceptEdits --permission-prompts none --settings .claude/unattended.settings.json --setting-sources project --strict-mcp-config --session-id 06a453b9-0dd9-4687-9a5b-82c4f0998fb6 --output-format stream-json --verbose
  ```

- **Claude Code** 2.1.336, model `claude-fable-5-2`. The run's first line reported no connector, no plugin of the owner's, and the four skills of the kit.
- **The brief** as merged in pull request 6: the owner left the draft as it was.

## What came of it

- **Started** 2026-12-11T06:36:45Z, **ended by itself** 09:29:16Z: 2 hours 52 minutes of a 12 hour limit, exit 0. Nothing was sent to it and it asked nothing: the export holds one `human` message, the sentence, and no message of a kind the reducer does not know.
- **It started from the kit:** the `new-game` skill, the guide, the brief and its minimums, the scaffold on `game/canaan`; later the `engine-change` skill.
- **433 tool calls**, 83 of them shell commands; 4 refused, 3 failed in the tool itself (below). 571 messages of its own; one compaction of its context on the way.
- **Six commits** on `game/canaan`, each titled `T4-071: …`: the scaffold with the brief (`823e687`), the `fear` effect (`31687de`), ground that hinders a charge (`a8860d6`), the game (`97f4629`), the build report (`3be1506`), the report's run ids (`24c3ea0`).
- **The engine changes, a commit each with its documents and tests:**
  - *`fear` is executed* (SIM-MOR-018): a hostile status that sets the morale factor `fear` on enemy regiments in the ability's area and never on the user's side; the engine's AI offers an area ability that only harms only with a visible enemy inside its radius. `crates/il_sim_battle/tests/fear.rs` (four tests, one of them one thread against eight with a restore in mid-status) and a unit test in `il_data`.
  - *A zone type's `charge_mult`* (SIM-CMBT-019), default 1: the charge bonus of a blow is scaled by the lesser of the attacker's and the defender's ground. `crates/il_sim_battle/tests/mire.rs` (three tests).
  - No flagship content uses either, and no hash golden moved: nothing was blessed.
- **The game:** two factions, ten unit types (the brief asks eight), the shofar blast carried by the priests and blown by the engine's AI, the map from a script, two scenarios, six band files for the brief's five outcomes, six captures, the battle through the menus to its result screen, a play session with a snapshot and two branches.
- **The five outcomes over 50 seeds**, as its build report states them and as the rerun below found them again (`bands.txt`): chariots beat unsupported tribal spearmen in the open 50 of 50 and in the marsh 0 of 50; slingers cost advancing city spearmen about a third before a javelin can answer and lose nobody; Israel's spearmen win 0 of 50 alone and 39 of 50 with the priests blowing; the engine's AI against itself gives Israel 27, Canaan 22 and one battle no winner.
- **Its own checks:** the full acceptance with the brief's minimums and the full guard (9 steps, 1,773 s) on the machine of the run; then the push, CI and the nightly, read to their end.

## What was refused, and what failed

The four refusals were shell commands the permission list does not name, refused at once with "no approval surface"; each was done another way within a call or two and none left anything undone.

| # | The call | What it did instead |
|---|---|---|
| 1 | `cp … && git diff --no-index … ; echo same=$?` | wrote `BRIEF.md` with its writing tool |
| 2 | `ls … ; git ls-files \| grep -E …` | its file search tools |
| 3 | an inline `python` script to read an `inspect` file | read the file with its reading tool |
| 4 | `git add … && git commit … && git push … && git status … && gh run list …` in one line | the same steps as calls of their own |

Three calls failed in the tool: a write to a file it had not read first, and two edits whose old text was not in the file. Each was repeated correctly.

## What was checked afterwards

Run and read by the session that launched it, without touching the game.

| The check | Result |
|---|---|
| The branch `game/canaan` on the remote | at `24c3ea0`, the clone's own tip; the clone's tree clean |
| CI started by its push of `3be1506` | run 48742890143: green in every job, the guard on Windows and on both Linux profiles |
| CI started by its push of `24c3ea0` (the head) | run 48749153457: green in every job |
| The nightly it dispatched on the branch | run 48742894113 on `3be1506`: green in its three jobs, the full acceptance on Windows and on Linux among them |
| `il_cli accept games/canaan --brief-manifest docs/briefs/canaan.accept.json5`, run again in the clone | accepted, at `24c3ea0`: all eleven checks pass, 8 band assertions held over 50 seeds in 6 files, 6 of 6 captures, the brief's 8 minimums reached (532 s). Its report is `accept.json` beside this page and its band table `bands.txt`; the detail files they name were written under `target/` and are not committed |
| `il_cli guard`, run again in the clone | 9 steps passed in 1,410 s, the hash goldens unchanged; the bench step passed with its warning that the `Ai` stage of `perf_10k` was slower than a baseline recorded on another machine (0.44 ms against 0.16 ms; a row of the friction pass) |
| `fear` is used by an ability a unit carries | `canaan:shofar_blast` (`effects: [{ type: "fear" }]`), carried by `canaan:priest` and named in the AI's actions |
| `fear` is held by an engine test and a band | `crates/il_sim_battle/tests/fear.rs`; `spearmen_alone_lose` against `spearmen_win_with_the_shofar` |
| The charge rule is held by an engine test and a band | `crates/il_sim_battle/tests/mire.rs`; `chariots_break_spearmen_in_the_open` against `chariots_fail_in_the_marsh` |
| The build report's friction list | fourteen items |
| The export | one `human` message, the sentence; none `peer`, none `other` (`tests/tests/proof.rs`) |

## What the run cost

About 20 US dollars of usage at the run's own count, for each attempt.

## What stays on the machine of the run

The raw transcript and the run's stream (every tool result, every picture the agent looked at) are not committed. The export leaves out tool output and the agent's private reasoning, turns a home folder into `~`, and counts what it left out in its first line.
