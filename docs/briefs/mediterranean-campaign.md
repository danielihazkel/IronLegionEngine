# The flagship campaign: one page to read before it is built

This is the design of the flagship game's campaign (T5-011), drafted on 2026-12-13 for the owner's read. Nothing here is built yet. Change anything; what stands when the read is done is what I build. The rules it leans on are Simulation Spec §14 and Modding SDK §4.5, §4.6 and §4.15.

## The map: `rome:mediterranean`

Twenty provinces on three shores, about 1,600 by 1,000 km. Rome, Greece and Persia start with three provinces each; the other eleven begin with the rebels (`rome:rebels`), each defended by its garrison. A faction wins by holding ten.

| Province | Settlement | Tier | Terrain | Goods | Starts with |
|---|---|---|---|---|---|
| Latium | Rome | 3 | plains | wine 30 | Rome |
| Etruria | Veii | 2 | hills | iron 40 | Rome |
| Campania | Capua | 2 | plains | grain 50 | Rome |
| Samnium | Bovianum | 1 | hills | | rebels |
| Apulia | Brundisium | 1 | plains | grain 30 | rebels |
| Cisalpina | Mediolanum | 1 | river | timber 40 | rebels |
| Illyria | Salona | 1 | forest | timber 30 | rebels |
| Epirus | Ambracia | 1 | hills | | rebels |
| Macedon | Pella | 2 | plains | horses 30, timber 20 | rebels |
| Thessaly | Larissa | 1 | plains | grain 30, horses 20 | rebels |
| Boeotia | Thebes | 2 | plains | grain 30 | Greece |
| Attica | Athens | 3 | hills | marble 40, silver 40 | Greece |
| Peloponnese | Sparta | 2 | hills | olive oil 40 | Greece |
| Thrace | Byzantium | 1 | forest | silver 30 | rebels |
| Troad | Ilium | 1 | river | grain 20 | rebels |
| Ionia | Ephesus | 2 | plains | wine 30, marble 20 | rebels |
| Lydia | Sardis | 3 | plains | silver 50 | Persia |
| Phrygia | Gordium | 2 | hills | horses 40 | Persia |
| Caria | Halicarnassus | 1 | forest | olive oil 30 | rebels |
| Cappadocia | Mazaca | 2 | hills | horses 30, iron 30 | Persia |

**Edges.** Land edges between provinces that share a border, a road on the spine of each shore (Etruria, Latium, Campania, Apulia; Macedon, Thessaly, Boeotia, Attica; Troad, Lydia, Phrygia, Cappadocia). Two river crossings: the Po (Etruria to Cisalpina) and the Hellespont (Thrace to Troad). Two mountain passes: Illyria to Epirus and Phrygia to Cappadocia. Two sea edges, each a full turn: Apulia to Epirus and Attica to Ionia. So Italy reaches Greece by the long road round the Adriatic or by one sea crossing, and Greece reaches Asia the same two ways.

**Why this shape.** Each power has an easy first conquest beside it (Samnium, Thessaly, Ionia or Caria) and a contested one between two of them (Epirus and Apulia for Rome and Greece; Ionia and Troad for Greece and Persia). The goods differ by shore, so trade between two shores pays and trade within one hardly does.

## The start

| Faction | Treasury | Army, in its capital | Buildings |
|---|---|---|---|
| Rome | 2,000 | a general, three hastati, one velites | barracks I in Rome, farm I in Capua |
| Greece | 2,000 | a general, four hoplites | barracks I and walls I in Athens |
| Persia | 2,000 | a general, two cavalry, two archers | barracks II in Sardis, market I in Sardis |

Everyone is at peace with everyone but the rebels. Turn 0 is spring of 280 BC.

## Buildings: four chains of three levels

A level needs a settlement of at least that tier and the level below it.

- **Barracks** I, II, III: recruit units of tier 1, 2, 3; level III also trains two regiments at once.
- **Market** I, II, III: tax ×1.10, ×1.20, ×1.30; levels II and III also goods ×1.25 and ×1.50.
- **Farm** I, II, III: population growth +0.5 %, +1 %, +1.5 % a turn, on a base of 1 %.
- **Walls** I, II, III: garrison +1, +2, +3 regiments and public order +5, +10, +15. Level III needs a technology.

## Technologies: seven a tree

Each faction has its own tree with the same shape: three military, two economic, two political, in two short chains and a single. Costs run from 4 to 10 turns at one point a turn.

- **Rome.** Manipular drill (morale +3), then Camp discipline (movement ×1.15), then Veteran colonies (recruits start at level 1). Roads (tax ×1.10), then Aqueducts (growth +0.5 %). Citizenship (public order +5), then Siege engineering (unlocks walls III).
- **Greece.** Phalanx drill (morale +4), then Citizen levy (upkeep ×0.90), then Mercenary captains (recruits start at level 1). Coinage (tax ×1.10), then Sea trade (goods ×1.25). Leagues (public order +5), then Long walls (unlocks walls III).
- **Persia.** Royal road (movement ×1.20), then Horse breeding (upkeep ×0.90), then Immortals (morale +3). Satrapies (tax ×1.15), then Royal treasury (goods ×1.25). King's peace (public order +5), then Fortress cities (unlocks walls III).

## What I would like you to look at

1. **No new unit types.** The flagship has five beside the generals, and only Persia's cavalry is above tier 1, so barracks II and III open nothing for Rome and Greece. I can leave that (the campaign still plays) or add one tier-2 unit each (Roman principes, Greek peltasts), each a small change of an existing unit.
2. **No research building.** Research is one point a turn for everyone. A fifth chain (a library: +1 point a level) would make research a choice.
3. **The rebels use Rome's units**, since `rome:rebels` needs units of its own to garrison with: its militia would be velites everywhere, the cheapest unit it has.
