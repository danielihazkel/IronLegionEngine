# Canaan: the conquest

A campaign for the game `games/canaan/`. Build it on a branch `game/canaan-campaign` (task T5-072: commit titles start `T5-072: `), by `docs/12-campaign-guide.md`. Its minimums are in `canaan-campaign.accept.json5` beside this page; the first brief's still hold. Nobody answers questions: where this page is silent, decide.

## The setting

The Book of Joshua, after the crossing of the Jordan. Israel is camped at Gilgal. West of the river every walled city has its own king, and in the north Jabin of Hazor leads a league of them.

## The land

One campaign map of twelve to sixteen provinces, from the Jordan to the sea and from the Negev to Hazor, each named for its place: Gilgal, Jericho, Ai, Gibeon, Jerusalem, Hebron, Lachish, Shechem, Megiddo, Hazor among them. The Jordan valley, the hill country, the coastal plain and the marsh by Merom are different ground: at least four terrains, with a battle map for each. A year has four seasons, and its weather tells in a battle. The engine has no walls: a walled city is one with a strong garrison.

## The powers

- **Israel** starts with Gilgal alone: one province, a camp with no garrison, little income, and a large army under Joshua. It must conquer to live.
- **Hazor's league**, the game's Canaan faction, starts with three or four rich walled provinces in the north. It is wealthy and slow to move.
- **The cities of the land** hold every other province. They are no power: nobody plays them and they sign nothing. They need a militia and a captain of their own, drawn like the rest.

Each power has six technologies, a building chain of three levels and a character of its own when the engine plays it: Israel bold, Hazor guarded.

## What the engine lacks

**A holy place.** No building of the engine touches a battle. Build one building effect in the engine, under its guard, named `battle_morale`: while a faction holds the province where such a building stands, every regiment of that faction starts its battles with more morale. It stands for whoever holds the province, as any captured building does. In the game it is the Tabernacle, which Israel has at Gilgal from the first turn. Hold the rule with an engine test, and show it with a band: the same fight, lost more often than not without the Tabernacle and won more often than not with it.

## What the campaign must hold

Campaign bands over 20 seeds, the engine playing every faction.

1. Israel has taken a province by turn 10, in at least 16 seeds of 20.
2. Neither power is destroyed before turn 20, in at least 18 seeds.
3. The two powers are at war by turn 40, in at least 15 seeds.
4. Nobody has won before turn 40, in at least 18 seeds.
5. No order the engine gives is refused, in any seed.

## What to hear

A music set with a piece for each of the six states, made from recipes.

## What to show

Four campaign captures: the first turn as Israel sees it, the first turn as Hazor sees it, the land at turn 20 and at turn 40. And a campaign started from the menu as Israel, the march on Jericho, its battle fought on the field to the result screen, and the next turn reached.

## Done

As the two guides say: full acceptance with both briefs' minimums, the guard, `game/canaan-campaign` green in CI and the nightly, and the build report true for the campaign too.
