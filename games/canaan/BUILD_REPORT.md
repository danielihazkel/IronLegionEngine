# canaan: build report

Written by whoever builds the game, as the work goes, not at the end. Keep it true rather than long.

## What was built

What the game holds against its brief, item by item: factions, unit types, abilities, maps, scenarios, outcome
bands, captures. Name anything the brief asked for that is missing or different, and why.

## Decisions the brief left open

One line each: what was decided, and the reason.

## State

The last run of each, with its date and its result:

- `il_cli accept games/canaan` (with `--brief-manifest` where the brief shipped minimums):
- `il_cli guard`:
- CI on the branch `game/canaan` (the run's id):
- The nightly workflow on the branch (the run's id):

## Engine changes made for this game

One line per commit: its hash, its title, the rule it added or changed, the test and the band that hold it,
and whether a flagship hash golden or an outcome band moved (Agent Interface Spec §4).

## Friction

What was slow, unclear, wrong or missing in the engine, its tools or its documents while building this game:
a command you had to guess, a diagnostic without a useful hint, a lint that was wrong, a step done by hand
that a tool should do, a place where you read source because the documents were silent, a command that was
refused. Each entry becomes a fix or a task. If there was none, say so and say why you believe it.
