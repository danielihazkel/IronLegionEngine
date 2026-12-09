# {{id}}

A game for the Iron Legion Engine, scaffolded by `il_cli new game`. The folder is a mod root (Modding SDK §2)
with an acceptance manifest; `docs/10-agent-interface-spec.md` §4 says what each part is. Run every command
from the repository's root.

## The folder

- `mod.json5` the manifest; every content id starts with the namespace `{{ns}}`
- `content/` JSON5 content: factions, units, formations, rules, zones, maps, sprite and sound sets
- `assets_src/` what you write: sprite and sound recipes; `maps_src/` map scripts
- `assets/`, `content/maps/`, `content/sprites/` what the tools make from them: never edit these by hand
- `locale/en.json5` every string a player reads
- `scenarios/` battles; `scenarios/bands/` the outcome bands
- `shots.json5` the capture list; `app_scripts/` the game played through its own UI with no window;
  `accept.json5` what acceptance holds the game to
- `BRIEF.md` the brief; `BUILD_REPORT.md` what was built and what got in the way

## The loop

```
cargo run -q -p il_cli -- validate games/{{id}} --deny-warnings
cargo run -q -p il_cli -- assets gen games/{{id}}
cargo run -q -p il_cli -- assets lint games/{{id}}
cargo run -q -p il_cli -- map apply games/{{id}}/maps_src/first_field.json5 --out games/{{id}} --content-root games/{{id}}
cargo run -q -p il_cli -- run games/{{id}}/scenarios/first_battle.json5 --content-root games/{{id}} --ticks 3000 --hash-every 500
cargo run -q -p il_cli -- plot games/{{id}}/scenarios/first_battle.json5 --content-root games/{{id}} --at-tick 1200 --out target/plot/{{id}}.png
cargo run -q -p il_cli -- bands games/{{id}}/scenarios/bands --content-root games/{{id}} --jobs 8
cargo run -q -p il_app -- shot --list games/{{id}}/shots.json5 --out target/shots/{{id}}
cargo run -q -p il_app -- --content-root games/{{id}} --script games/{{id}}/app_scripts/first_battle.json5 --out target/app_script/{{id}} --offscreen
cargo run -q -p il_cli -- accept games/{{id}}
```

`il_cli explain <code>` says what a diagnostic means and how to fix it. `il_cli describe kinds` lists what
content exists; `il_cli describe registry --kind units --content-root games/{{id}}` shows this game's units as
the engine reads them.

## Rules

- The game is done when `il_cli accept games/{{id}}` passes. Do not lower `accept.json5` to get there.
- A band that fails is a fact about the game: change the game or, with a reason written in the band file,
  the band.
- Change a recipe or a map script and run its tool again; a generated file edited by hand is overwritten.
- A change to the engine follows the repository's own `CLAUDE.md` and is listed in `BUILD_REPORT.md`.
