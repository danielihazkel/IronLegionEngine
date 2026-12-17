# Hash golden blessings

Every time the golden set in this folder was rewritten (`il_cli guard --bless-hashes "<reason>"`, T4-051): when, on which system, with which fingerprint of the simulation's trigonometry (one on every machine since T4-053), and why the simulation's results changed. The commit that carries the new set repeats the reason in a `Hash-bless:` line.

| When (UTC) | System | Maths | Scenarios | Reason |
|---|---|---|---|---|
| 2026-12-08 | windows | 913dc878102212ec | 5 | T4-051: the goldens are recorded for the first time; no result changed |
| 2026-12-08 | linux | 09353a71254cb505 | 5 | T4-051: the goldens are recorded for the first time; no result changed |
| 2026-12-09 | windows | 1076cd804de2fc58 | 5 | T4-053: sin, cos and atan2 are the engine's own; the set is one for every system from here on (Ubuntu 24.04 recorded the same bytes) |
| 2026-12-14 | windows | 1076cd804de2fc58 | 6 | T5-027: the campaign's first golden, twenty turns of the flagship's campaign played by the engine alone; no battle's hashes moved |
| 2026-12-15 | windows | 1076cd804de2fc58 | 6 | T5-021: an army rests with its movement points, which the campaign's hash covers |
| 2026-12-16 | windows | 1076cd804de2fc58 | 6 | T5-022: the economy, population, public order and construction act at every turn's end, so the campaign's treasuries, populations and public order change each turn |
| 2026-12-16 | windows | 1076cd804de2fc58 | 6 | T5-024: attitudes start from the relation of two factions and move at each turn's end |
| 2026-12-16 | windows | 1076cd804de2fc58 | 6 | T5-026: the engine's factions give orders in a campaign, and the campaign's hash covers their choices and the war tables |
| 2026-12-17 | windows | 1076cd804de2fc58 | 6 | T5-031: the flagship's war decision and peace threshold tuned for its campaign bands |
