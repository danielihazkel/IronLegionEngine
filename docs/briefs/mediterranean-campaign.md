# The flagship campaign: its design, as read and built

This is the design of the flagship game's campaign (T5-011), drafted on 2026-12-13, read by the owner the same day and built as it stands here: the map is `game/maps_src/campaign/mediterranean.json5` (a campaign map script, Agent Interface Spec §8.8) and the file it makes, the rest is under `game/content/`. The read settled three things, listed at the end. The rules it leans on are Simulation Spec §14 and Modding SDK §4.5, §4.6 and §4.15.

## The map: `rome:mediterranean`

Twenty provinces on three shores, about 1,600 by 1,000 km. Rome, Greece and Persia start with three provinces each; the other eleven begin with the rebels (`rome:rebels`), each defended by its garrison. A faction wins by holding ten. The script draws one land with the Adriatic and the Aegean cut into it and a site for each province; the outlines, the thirty edges and their costs are the tool's.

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

**Edges.** Land edges between provinces that share a border, a road on the spine of each shore (Etruria, Latium, Campania, Apulia; Macedon, Thessaly, Boeotia, Attica; Troad, Lydia, Phrygia, Cappadocia). Two river crossings: the Po (Etruria to Cisalpina) and the Hellespont (Thrace to Troad). Two mountain passes: Illyria to Epirus and Phrygia to Cappadocia. Two borders the script closes: Samnium to Cisalpina (the Apennines) and Epirus to the Peloponnese (the Gulf of Corinth). Two sea edges, each a full turn (cost 300, the rules' `base_movement`): Apulia to Epirus and Attica to Ionia. So Italy reaches Greece by the long road round the Adriatic or by one sea crossing, and Greece reaches Asia the same two ways.

**Battle maps.** A battle in a province is fought on a battle map that carries the province's terrain tag (SIM-CAMP-013), and each of the four tags has two: `plains` on `rome:test_field` and `rome:wide_field`, `river` on `rome:test_field` and `rome:valley_crossing`, `hills` and `forest` on `rome:valley_crossing` and `rome:wooded_hills`, the last made for the campaign by the map script `game/maps_src/wooded_hills.json5`.

**Why this shape.** Each power has an easy first conquest beside it (Samnium, Thessaly, Ionia or Caria) and a contested one between two of them (Epirus and Apulia for Rome and Greece; Ionia and Troad for Greece and Persia). The goods differ by shore, so trade between two shores pays and trade within one hardly does.

## The start

| Faction | Treasury | Army, in its capital | Buildings |
|---|---|---|---|
| Rome | 2,000 | a general, three hastati, one velites | barracks I in Rome, farm I in Capua |
| Greece | 2,000 | a general, four hoplites | barracks I and walls I in Athens |
| Persia | 2,000 | a general, two cavalry, two archers | barracks II in Sardis, market I in Sardis |

Everyone is at peace with everyone but the rebels. Turn 0 is spring of 280 BC.

## Buildings: five chains of three levels

A level needs a settlement of at least that tier and the level below it.

- **Barracks** I, II, III: recruit units of tier 1, 2, 3; level III also trains two regiments at once.
- **Market** I, II, III: tax ×1.10, ×1.20, ×1.30; levels II and III also goods ×1.25 and ×1.50.
- **Farm** I, II, III: population growth +0.5 %, +1 %, +1.5 % a turn, on a base of 1 %.
- **Walls** I, II, III: garrison +1, +2, +3 regiments and public order +5, +10, +15. Level III needs a technology.
- **Library** I, II, III: research +1, +2, +3 points a turn beside the one every faction has.

The fifteen buildings are `rome:barracks_1` to `rome:library_3` (`game/content/buildings/`), open to every culture. A level costs 300 to 600 gold at I, about twice that at II and twice again at III, takes two to five turns, and costs 0 to 80 a turn to keep.

## Technologies: seven a tree

Each faction has its own tree with the same shape: three military, two economic, two political, in a chain of three and two pairs. Costs run from 6 to 16 research points: a faction earns one a turn and up to three more from a library, so the dearest takes sixteen turns bare and four behind a great library.

- **Rome.** Manipular drill (morale +3), then Camp discipline (movement ×1.15), then Veteran colonies (recruits start at level 1). Roads (tax ×1.10), then Aqueducts (growth +0.5 %). Citizenship (public order +5), then Siege engineering (unlocks walls III).
- **Greece.** Phalanx drill (morale +4), then Citizen levy (upkeep ×0.90), then Mercenary captains (recruits start at level 1). Coinage (tax ×1.10), then Sea trade (goods ×1.25). Leagues (public order +5), then Long walls (unlocks walls III).
- **Persia.** Royal road (movement ×1.20), then Horse breeding (upkeep ×0.90), then Immortals (morale +3). Satrapies (tax ×1.15), then Royal treasury (goods ×1.25). King's peace (public order +5), then Fortress cities (unlocks walls III).

## Units of the second tier

Barracks II opens units of tier 2, and each power has one (`game/content/units/`; Simulation Spec §15.2 has the numbers):

- **Rome: principes** (`rome:principes`), the hastati's arms on steadier men: more attack, defence, armour and morale, 600 gold against 400.
- **Greece: peltasts** (`greece:peltast`), javelin men behind a crescent shield: the velites' javelins with a longer reach, a shield and better nerve, 450 gold.
- **Persia: cavalry** (`persia:cavalry`), which was tier 2 already.

Nothing is of tier 3 but the generals, who are not recruited, so barracks III gives its second recruitment slot and waits for a later unit.

## What the read settled (2026-12-13)

1. **Rome and Greece each get a tier-2 unit**: the principes and the peltasts above, each a variant of an existing unit with a sprite recipe of its own.
2. **There is a research building**: the library chain. With it the technologies cost more than first drafted (6 to 16 points, not 4 to 10).
3. **The rebels field Rome's units**: `rome:rebels` lists the hastati, the velites and Rome's general, so its garrisons are velites, the cheapest it has (SIM-CAMP-015). It has a tree of its own with no technology in it, flies a bone-white banner, and is in no start entry: it holds what nobody else does.
