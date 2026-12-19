---
name: campaign
description: Give an Iron Legion Engine game a campaign - scaffold one with `new campaign`, shape its map from a campaign map script, play it by lines, tune its campaign bands and pass the five campaign checks of acceptance. Use when a brief asks for a campaign, a campaign check fails, or a campaign needs tuning.
---

# A campaign

`docs/12-campaign-guide.md` owns this: the guide's §2 (start), §3 (the map), §5 (playing), §6 (tuning) and §8 (acceptance). The game itself stays `docs/11-agent-guide.md`'s. The examples use the id `demo`: put the game's own id in its place.

**Start from a campaign that passes.** `new campaign` adds one to a game that has none, between two of its factions; every file is a placeholder, and a `todo:` line says what it could not change.

```sh
cargo run -q -p il_cli -- new campaign games/demo
cargo run -q -p il_cli -- validate games/demo --deny-warnings
```

**The map is its script.** Change `maps_src/campaign/*.json5`, never the built map; look at the picture after every change.

```sh
cargo run -q -p il_cli -- campaign map apply games/demo/maps_src/campaign/land.json5 --out games/demo --content-root games/demo
cargo run -q -p il_cli -- campaign map plot demo:land --out target/plot/land.png --content-root games/demo
```

A province's terrain is a tag of a battle map with a reinforcement edge for both sides.

**Play it before tuning it.** A session by lines: `load` a campaign as a faction, `observe`, `command`, `end_turn`, `resolve` the battle the turn stops at.

```sh
cargo run -q -p il_cli -- play --content-root games/demo --script games/demo/playtests/first_campaign.jsonl --out target/play/campaign.jsonl
```

**Tune by bands.** Write what the brief says must hold over the seeds, then read the table and sweep the rules until it does.

```sh
cargo run -q -p il_cli -- campaign run demo:land --turns 20 --table target/campaign/land.jsonl --content-root games/demo
cargo run -q -p il_cli -- campaign bands --content-root games/demo
```

**Acceptance** runs five campaign checks once `accept.json5` names `campaigns`:

```sh
cargo run -q -p il_cli -- accept games/demo --only campaign_map --only campaign_bands
```

Do not lower a band or a minimum to pass (the guide's §9).
