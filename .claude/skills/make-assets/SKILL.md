---
name: make-assets
description: Make what an Iron Legion Engine game is seen and heard through - sprites and sounds from recipes, maps from map scripts, then lint them and look at them. Use when adding or changing a unit's look, a sound, a map, or the captures.
---

# Sprites, sounds, maps and captures

The guide's §2 (assets and maps) and §6 (looking) in `docs/11-agent-guide.md` own this; the detail is docs/08 §5a, §5h and §5i and docs/10 §8. The examples use the id `demo`: put the game's own id in its place.

**Recipes in, files out.** A sprite or a sound is a recipe under `assets_src/`; the tool makes the sheet, the team mask, the card icon, the sprite set and the samples. Never edit a made file by hand.

```sh
cargo run -q -p il_cli -- assets gen games/demo
cargo run -q -p il_cli -- assets lint games/demo
cargo run -q -p il_cli -- assets sheet games/demo --faction demo:north --out target/sheets/demo
```

Open the contact sheet. Units must be told apart at a glance, and the lint says when they cannot.

**A map is a script** of editor operations under `maps_src/`:

```sh
cargo run -q -p il_cli -- map apply games/demo/maps_src/first_field.json5 --out games/demo --content-root games/demo
cargo run -q -p il_cli -- map check demo:first_field --content-root games/demo
cargo run -q -p il_cli -- map plot demo:first_field --content-root games/demo --out target/plot/demo_map.png
```

**Captures** are the game drawn by the real renderer with no window: a PNG and a sidecar that says what was drawn. The list is the game's `shots.json5`.

```sh
cargo run -q -p il_app -- shot --list games/demo/shots.json5 --out target/shots/demo --adapter software
```

Open the pictures and look at them. Then the quick acceptance:

```sh
cargo run -q -p il_cli -- accept games/demo --quick
```
