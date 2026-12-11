# canaan

A game for the Iron Legion Engine, scaffolded by `new game`. **How to build it is
`docs/11-agent-guide.md`: read that first.** This page is the map of the folder and the game's own lines.
Run every command from the repository's root.

## The folder

- `mod.json5` the manifest; every content id starts with the namespace `canaan`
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

```sh
cargo run -q -p il_cli -- validate games/canaan --deny-warnings
cargo run -q -p il_cli -- assets gen games/canaan
cargo run -q -p il_cli -- assets lint games/canaan
cargo run -q -p il_cli -- map apply games/canaan/maps_src/waters_of_merom.json5 --out games/canaan --content-root games/canaan
cargo run -q -p il_cli -- run games/canaan/scenarios/waters_of_merom.json5 --content-root games/canaan --ticks 3000 --hash-every 500
cargo run -q -p il_cli -- play --content-root games/canaan --script games/canaan/playtests/joshua_commands.jsonl --out target/play/canaan.jsonl
cargo run -q -p il_cli -- plot games/canaan/scenarios/waters_of_merom.json5 --content-root games/canaan --at-tick 1200 --out target/plot/canaan.png
cargo run -q -p il_cli -- bands games/canaan/scenarios/bands --content-root games/canaan --seeds 10 --jobs 8
cargo run -q -p il_app -- shot --list games/canaan/shots.json5 --out target/shots/canaan
cargo run -q -p il_app -- --content-root games/canaan --script games/canaan/app_scripts/waters_of_merom.json5 --out target/app_script/canaan --offscreen
cargo run -q -p il_cli -- accept games/canaan --quick
cargo run -q -p il_cli -- accept games/canaan
```

## Done

The game is done when all four hold (the guide's §1): `il_cli accept games/canaan` passes in full, with the
brief's minimums where the brief shipped them; `il_cli guard` passes; the branch `game/canaan` is pushed and
green in CI, the nightly dispatched on it too; `BUILD_REPORT.md` is true. Do not stop before that.

## Rules

- Do not lower `accept.json5` to pass. A brief's minimums may ask for more, never for less.
- A band that fails is a fact about the game: change the game or, with a reason written in the band file,
  the band.
- Change a recipe or a map script and run its tool again; a generated file edited by hand is overwritten.
- A mechanic the engine lacks is built in the engine (the guide's §8), under the repository's own
  `CLAUDE.md`, and listed in `BUILD_REPORT.md`.
