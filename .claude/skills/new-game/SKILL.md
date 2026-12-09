---
name: new-game
description: Start a game for the Iron Legion Engine from a written brief - scaffold games/<id>/, take the brief in, and reach the first accepted state. Use when asked to build, start or scaffold a game from a brief.
---

# A new game from a brief

The whole path is `docs/11-agent-guide.md`. Read it once, whole, before the first command; this page is only its first steps (the guide's §1, §2, §7 and §10). The examples use the id `demo`: put the game's own id in its place.

1. Read the brief, and its minimums file beside it where it ships one (`docs/briefs/<id>.accept.json5`).
2. Work on the branch `game/<id>`, never on `main`:

   ```sh engine
   git switch -c game/demo
   ```

3. Scaffold the game and see that it is whole as it stands:

   ```sh
   cargo run -q -p il_cli -- new game demo
   cargo run -q -p il_cli -- validate games/demo --deny-warnings
   cargo run -q -p il_cli -- accept games/demo --quick
   ```

4. Read the game's own `CLAUDE.md`: the map of its folder and its command lines.
5. Put the brief into the game's `BRIEF.md`, word for word, and raise the game's `accept.json5` to at least what the brief's minimums ask.
6. Commit. That is the first accepted state.

Then grow the game a step and a commit at a time, as the guide's §2 says: content, assets, maps, battles, bands, captures, with the quick acceptance green between steps. Keep `BUILD_REPORT.md` as the work goes.

Done is the guide's §1, all four parts of it. Nobody answers questions: where the brief is silent, decide, and write the decision in the build report.
