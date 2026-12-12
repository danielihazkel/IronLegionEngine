# Canaan: the Waters of Merom

A battle-only game for the Iron Legion Engine. Build it as `games/canaan/` (task T4-071: commit titles start `T4-071: `). Its minimums are in `canaan.accept.json5` beside this page. Nobody answers questions: where this page is silent, decide.

## The setting

The late Bronze Age, as the Book of Joshua tells it (Joshua 11). Jabin king of Hazor gathers the Canaanite kings, "with horses and chariots very many", by the Waters of Merom. Joshua and the tribes of Israel come on them suddenly.

## The two factions

**Israel** is numerous, light and stubborn. It has no horses and no chariots. Its men hold while Joshua is near and alive, and waver sooner than Canaan's when he is far or fallen.

- **Tribal spearmen**: the mass of the army. Spear and shield, no armour, many.
- **Slingers**: loose order, the longest reach on the field, helpless in a melee.
- **Priests**: a small unarmoured band with rams' horns, no use in a fight. They carry the shofar blast.
- **Joshua's guard**: the general's regiment.

**Canaan** is fewer and better armed: bronze armour, bronze weapons, drilled city troops.

- **City spearmen**: armoured infantry who throw javelins before they close.
- **Archers**: bowmen who stand behind the line.
- **Chariots**: fast, heavy in the charge, poor at standing and fighting.
- **The king of Hazor's guard**: the general's regiment.

Six unit types and a general's guard a side, each told from the others at a glance.

## The map

One map, the Waters of Merom: a spring-fed plain wide enough for chariots to run, a marsh along the water, a stream that can be forded, and a ridge road by which Israel comes down. Marsh and open plain must both be places a battle is decided.

## What the engine lacks

Two things, both to be built in the engine under its guard.

**The shofar blast**, an ability of the priests with the `fear` effect, which the engine does not execute yet. When the priests blow, enemy regiments near them lose heart for a while; Israel's own do not. A shaken regiment may break from it, a steady one should not. The engine's AI must use it when commanding Israel.

**Ground that hinders a charge.** The engine has no rule by which terrain weakens a charge made into it. The marsh needs one: chariots that sweep the plain founder in the mire.

## The outcomes the game must hold

Each is an outcome band over 50 seeds.

1. Chariots break unsupported tribal spearmen in the open: charging them on the plain, the chariots win at least four battles in five.
2. The same chariots fail against the same spearmen standing in the marsh: they win at most one in five.
3. Slingers outrange javelins: slingers shooting at advancing city spearmen hurt them before a javelin can answer.
4. The shofar blast matters: a fight Israel's spearmen lose more often than not, they win more often than not with the priests blowing beside them.
5. The whole battle is a contest: with the engine's AI on both sides, each side wins at least one battle in five.

## What to show

At least four captures: the field with both armies drawn up; the chariots charging on the plain; the spearmen holding in the marsh; the moment after a shofar blast, morale overlay on. And the battle played through the game's menus to its result screen.

## Done

As the agent guide says: full acceptance with these minimums, the guard, `game/canaan` green in CI and the nightly, a true build report.
