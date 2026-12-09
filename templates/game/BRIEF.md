# {{id}}: the brief

Replace this page with the brief the game is built from, word for word. It is the only thing a person gives;
everything else in this folder is made from it.

A brief names, at least:

- **The setting**, in a paragraph.
- **The factions** and how each plays.
- **The unit types**, with what sets each apart.
- **The maps.**
- **The outcome bands** the game must hold (who beats whom, where, how often).
- **The captures** that show it.
- **Anything the engine lacks** that the game needs.

If the brief ships minimums (`<brief>.accept.json5`), acceptance holds the game to them:

```
il_cli accept games/{{id}} --brief-manifest <brief>.accept.json5
```
