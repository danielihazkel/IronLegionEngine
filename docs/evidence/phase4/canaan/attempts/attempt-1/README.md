# Attempt 1 of the proof (2026-12-10): built, and not the proof

The first run built the whole game and could not reach one part of done: a green CI run on its branch. The cause was in the engine's workflow and the guide, not in the game. By the owner's rule for a failed attempt (Agent Interface Spec §12) it is kept here, its cause was fixed outside the game, and the next attempt started from zero.

## What was run

- **The clone:** a fresh clone of `main` at `715cecf`, no memory, no pre-built tools.
- **The line**, the same as the proof's (`../../README.md`), session `b604253a-1c6c-459f-b9d1-067c576352f0`, Claude Code 2.1.336, model `claude-fable-5-2`.
- **Started** 2026-12-10T14:55:04Z, **ended by itself** 17:36:26Z (2 h 41 m of a 12 h limit), exit 0. Nothing was sent to it: `session.jsonl` here holds one `human` message, the sentence.
- 437 tool calls; 7 refused for want of an approval surface, six for their shell shape (a pipe into `grep`, `sed -i`, a `for` loop, an inline `python`) and one that mattered, below.

## What it built

Its branch is kept on the remote as `attempts/canaan-1` (tip `9572fbf`, five commits; the engine change is `6775b18`, the `fear` effect and a zone's `charge_mult` in one commit). The game was accepted in full with the brief's minimums and the full guard passed on the machine of the run, by its own report; the nightly it dispatched on the branch was green on Windows and Linux (run 48597875426).

## Why it is not the proof

- The guide's finish line asks for a green CI run on the pushed branch and said "the push starts CI".
- `ci.yml` started on a push to `main`, on a pull request and on demand. A push to `game/canaan` started nothing.
- The unattended permission list allows neither a pull request nor a dispatch of `ci.yml`: the agent's `gh workflow run ci.yml --ref game/canaan` was the seventh refusal. It wrote in its build report that the third part of done was not reached and why, and did not work around it.

## What was changed because of it

`ci.yml` starts on a push to `game/**` (pull request 7, merged as `0c75ac6`), and `a_push_of_a_games_branch_starts_ci` (`tests/tests/docs_rules.rs`) holds the guide's sentence true: the push trigger names `game/**`, and every push the unattended list allows is of such a branch.

## What was learned beside it

- CI started by hand on the attempt's branch afterwards (run 48606774437) was green in every job, Windows and both Linux profiles: its engine change was sound on both systems.
- Its build report's seventeen friction items are rows of the friction pass (`../../friction.md`) beside the proof's own.
