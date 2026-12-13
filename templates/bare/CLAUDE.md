# {{id}}

A game for the Iron Legion Engine, scaffolded bare by `new game --bare`: the rules, the terrain, the
formations, the sounds and the manifest, and no faction, unit, map or battle yet. **How to build it is
`docs/11-agent-guide.md`: read that first.** This page is the map of the folder and the game's own lines.
Run every command from the repository's root.

## The folder

- `mod.json5` the manifest; every content id starts with the namespace `{{ns}}`
- `content/` JSON5 content: factions, units, formations, rules, zones, maps, sprite and sound sets, AI
- `assets_src/` what you write: sprite and sound recipes; `maps_src/` map scripts
- `assets/`, `content/maps/`, `content/sprites/` what the tools make from them: never edit these by hand
- `locale/en.json5` every string a player reads
- `scenarios/` battles; `scenarios/bands/` the outcome bands
- `playtests/` play sessions: requests for `play --script`, a line each
- `shots.json5` the capture list; `app_scripts/` the game played through its own UI with no window
- `accept.json5` what acceptance holds the game to
- `BRIEF.md` the brief; `BUILD_REPORT.md` what was built and what got in the way

## The game's own lines

The names in angle brackets are files this game does not have yet.

```sh
cargo run -q -p il_cli -- validate games/{{id}} --deny-warnings
cargo run -q -p il_cli -- assets gen games/{{id}}
cargo run -q -p il_cli -- assets lint games/{{id}}
cargo run -q -p il_cli -- map apply games/{{id}}/maps_src/<map>.json5 --out games/{{id}} --content-root games/{{id}}
cargo run -q -p il_cli -- run games/{{id}}/scenarios/<battle>.json5 --content-root games/{{id}} --ticks 3000 --hash-every 500
cargo run -q -p il_cli -- play --content-root games/{{id}} --script games/{{id}}/playtests/<session>.jsonl --out target/play/{{id}}.jsonl
cargo run -q -p il_cli -- plot games/{{id}}/scenarios/<battle>.json5 --content-root games/{{id}} --at-tick 1200 --out target/plot/{{id}}.png
cargo run -q -p il_cli -- bands games/{{id}}/scenarios/bands --content-root games/{{id}} --seeds 10 --jobs 8
cargo run -q -p il_app -- shot --list games/{{id}}/shots.json5 --out target/shots/{{id}}
cargo run -q -p il_app -- --content-root games/{{id}} --script games/{{id}}/app_scripts/<script>.json5 --out target/app_script/{{id}} --offscreen
cargo run -q -p il_cli -- accept games/{{id}} --quick
cargo run -q -p il_cli -- accept games/{{id}}
```

## Done

The game is done when all four hold (the guide's §1): `il_cli accept games/{{id}}` passes in full, with the
brief's minimums where the brief shipped them; `il_cli guard` passes; the branch `game/{{id}}` is pushed and
green in CI, the nightly dispatched on it too; `BUILD_REPORT.md` is true. Do not stop before that.

## Rules

- Do not lower `accept.json5` to pass. A brief's minimums may ask for more, never for less.
- A band that fails is a fact about the game: change the game or, with a reason written in the band file,
  the band.
- Change a recipe or a map script and run its tool again; a generated file edited by hand is overwritten.
  Remove or rename one and run its tool with `--prune`: it deletes what the old one had made. The tools'
  records are `assets_src/made.json` and `maps_src/made.json`; commit them and leave them alone.
- A mechanic the engine lacks is built in the engine (the guide's §8), under the repository's own
  `CLAUDE.md`, and listed in `BUILD_REPORT.md`.
