---
name: engine-change
description: Change the Iron Legion Engine itself under its guard - a mechanic a game needs and the engine lacks, a rule, a simulation fix. Use before editing anything under crates/, and whenever a diagnostic says the engine does not execute what the content asks for.
---

# Changing the engine

The guide's §8 in `docs/11-agent-guide.md` owns this; the detail is docs/08 §5l and docs/10 §9, and the repository's own `CLAUDE.md` holds the rules clippy cannot.

A mechanic the brief asks for and the engine lacks is built in the engine. It is not faked in content and not left out. In this order:

1. **The rule text first**: the rule in `docs/03-simulation-spec.md`, then the SDK and the schema where content changes (a new field is refused at load until `docs/schemas/<kind>.schema.json` names it).
2. **The code**, held to the nine checks of `docs/04-tdd.md` §18.
3. **A test** in the crate, and a band in the game that needs the rule.
4. **The guard.** A change under a simulation crate's `src/` needs a change under `docs/` in the same commit.

```sh engine
cargo test -p il_sim_battle
cargo run -q -p il_cli -- guard --quick
cargo run --release -q -p il_cli -- guard
cargo run --release -q -p il_cli -- guard --only hash_goldens --bless-hashes "why the flagship's results changed"
```

If `hash_goldens` fails and the change was meant to move the flagship's battles, bless once with the reason and put `Hash-bless: <reason>` in the commit message. If it was not meant to, the change is wrong: fix it.

The full guard takes about half an hour: run it in the background or with a long timeout.

List every engine commit in the game's `BUILD_REPORT.md`: its hash, its title, the rule, the test and the band that hold it, and whether a golden moved.
