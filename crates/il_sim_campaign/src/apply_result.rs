//! What a battle leaves on the campaign map (SIM-CAMP-012, 044; T5-025).
//!
//! One path for every result, whoever made it: the formula, a battle the
//! tools stepped for both sides, or a battle a person fought. The result
//! is first held against the battle that waits (`check_result`), so a
//! result of another battle, or one whose numbers do not add up, is
//! refused and nothing changes.

use std::collections::BTreeMap;

use il_core::{ArmyId, FactionId, ProvinceId, S, Scalar};
use il_sim_battle::{BattleResult, BattleSetup, GeneralFate, SideSetup};

use crate::battle::GARRISON_ID_BASE;
use crate::command::AutoResolveMode;
use crate::event::CampaignEvent;
use crate::world::{CampaignWorld, General, PendingBattle};

type Events = Vec<CampaignEvent>;

/// The regiment a side's general rides with.
fn bodyguard(side: &SideSetup) -> Option<u32> {
    side.general
        .bodyguard
        .or_else(|| side.regiments.first().map(|r| r.id))
}

/// Whether `result` is a result of the battle `setup` describes: two
/// sides, each with exactly the setup's regiments, every regiment with
/// the soldiers it went in with (the general counted into his
/// bodyguard's) and with survivors, fled and killed that add up to them.
pub fn result_fits(setup: &BattleSetup, result: &BattleResult) -> bool {
    if result.sides.len() != 2 || setup.sides.len() != 2 || result.winner.is_some_and(|w| w > 1) {
        return false;
    }
    setup.sides.iter().zip(&result.sides).all(|(side, got)| {
        let guard = bodyguard(side);
        let mut expected: BTreeMap<u32, u32> = side
            .regiments
            .iter()
            .chain(side.reinforcements.iter().flat_map(|g| g.regiments.iter()))
            .map(|r| (r.id, u32::from(r.total()) + u32::from(guard == Some(r.id))))
            .collect();
        got.regiments.iter().all(|r| {
            expected.remove(&r.id) == Some(u32::from(r.initial))
                && u32::from(r.survivors) + u32::from(r.fled) + u32::from(r.killed)
                    == u32::from(r.initial)
        }) && expected.is_empty()
    })
}

impl CampaignWorld {
    /// The battle that waits is over with `result`: counts, experience,
    /// loot, the generals, the province and the losers' retreat. The turn
    /// does not go on here; the caller says when (`resolve_on`).
    pub(crate) fn settle(
        &mut self,
        battle: &PendingBattle,
        result: &BattleResult,
        mode: Option<AutoResolveMode>,
        events: &mut Events,
    ) {
        let setup = self.battle_setup(battle);
        let regs = std::sync::Arc::clone(self.regs());
        let returning = regs.rules.battle_flow.fled_return_fraction;
        let ransom_per_rank = i64::from(self.rules().ransom_per_rank);
        let here = battle.province;
        let attacker_faction = self
            .army(battle.attacker)
            .map_or(battle.defender, |a| a.faction);
        // A battle that ends with no winner is the defender's.
        let attacker_won = result.winner == Some(0);
        let leaders = [attacker_faction, battle.defender];
        let lead_armies = [Some(battle.attacker), battle.defender_army];
        let mut armies: [Vec<ArmyId>; 2] = [vec![battle.attacker], Vec::new()];
        armies[0].extend(&battle.attackers);
        armies[1].extend(battle.defender_army);
        armies[1].extend(&battle.defenders);

        // Soldiers and experience. A regiment's soldiers are its survivors
        // and, of those who fled, all when its side won and a share when it
        // lost; the general's own figure, which the battle counted into his
        // bodyguard's, is taken out again while he lives.
        for (s, side) in result.sides.iter().enumerate() {
            let won = (s == 0) == attacker_won;
            let guard = bodyguard(&setup.sides[s]);
            let rides = side.general_fate != GeneralFate::Dead;
            let after: BTreeMap<u32, (u16, u16)> = side
                .regiments
                .iter()
                .filter(|r| r.id < GARRISON_ID_BASE)
                .map(|r| {
                    let back = if won {
                        r.fled
                    } else {
                        (returning * S::from_i32(i32::from(r.fled)))
                            .floor_i32()
                            .clamp(0, i32::from(r.fled)) as u16
                    };
                    let mut count = r.survivors.saturating_add(back);
                    if guard == Some(r.id) && rides {
                        count = count.saturating_sub(1);
                    }
                    (r.id, (count, r.experience_gain))
                })
                .collect();
            for id in &armies[s] {
                let Some(army) = self.armies.get_mut(id) else {
                    continue;
                };
                for regiment in &mut army.regiments {
                    if let Some((count, gain)) = after.get(&regiment.id) {
                        regiment.count = regiment.count.min(*count);
                        regiment.experience_points =
                            regiment.experience_points.saturating_add(u32::from(*gain));
                    }
                }
                army.regiments.retain(|r| r.count > 0);
                if army.regiments.is_empty() {
                    self.armies.remove(id);
                    events.push(CampaignEvent::ArmyDestroyed { army: *id });
                }
            }
        }

        // The winner's loot.
        let winner = usize::from(!attacker_won);
        let loser = 1 - winner;
        self.factions[usize::from(leaders[winner].0)].treasury += result.sides[winner].loot.max(0);

        // The generals of the two armies that led. A dead general's place
        // is taken by a captain at once. A captured one is ransomed when
        // his faction can pay and his army still stands: the gold goes from
        // the loser to the winner and he keeps his rank (decision of
        // 2026-12-15); otherwise he is lost like a dead one.
        for s in [0, 1] {
            let Some(id) = lead_armies[s] else {
                continue;
            };
            let faction = leaders[s];
            let captain = self.captain_unit(faction);
            let treasury = self.factions[usize::from(faction.0)].treasury;
            let wins_per_rank = self.rules().wins_per_rank.max(1);
            let max_rank = self.rules().general_max_rank;
            let Some(army) = self.armies.get_mut(&id) else {
                continue;
            };
            let gold = ransom_per_rank * i64::from(army.general.rank);
            let lost = match result.sides[s].general_fate {
                GeneralFate::Alive | GeneralFate::Wounded => false,
                GeneralFate::Dead => true,
                GeneralFate::Captured => army.general.rank == 0 || treasury < gold,
            };
            if lost {
                army.general = General {
                    unit: captain.unwrap_or(army.general.unit),
                    rank: 0,
                    wins: 0,
                    name_key: None,
                };
                events.push(CampaignEvent::GeneralDied { faction, army: id });
            } else {
                // A win is counted, and every `wins_per_rank`th raises
                // his rank, up to `general_max_rank` (SIM-CAMP-041).
                if s == winner {
                    army.general.wins = army.general.wins.saturating_add(1);
                    if army.general.wins % wins_per_rank == 0 && army.general.rank < max_rank {
                        army.general.rank += 1;
                    }
                }
                if result.sides[s].general_fate == GeneralFate::Captured {
                    let by = leaders[1 - s];
                    self.factions[usize::from(faction.0)].treasury -= gold;
                    self.factions[usize::from(by.0)].treasury += gold;
                    events.push(CampaignEvent::GeneralRansomed {
                        faction,
                        army: id,
                        by,
                        gold,
                    });
                }
            }
        }

        events.push(CampaignEvent::BattleResolved {
            id: battle.id,
            winner: Some(leaders[winner]),
            mode,
        });

        // The province falls to an attacker who beat its hostile owner.
        let owner = self.provinces[usize::from(here.0)].owner;
        if attacker_won && self.relations.hostile(owner, attacker_faction) {
            self.capture(here, attacker_faction, events);
        }

        // The losers leave. An attacker goes back where it came from while
        // that is still a friendly province with no enemy in it; every
        // other loser, and an attacker with no such way back, goes to the
        // nearest friendly province that is free of enemies, or is lost.
        for id in armies[loser].clone() {
            let Some(army) = self.armies.get(&id) else {
                continue;
            };
            let faction = army.faction;
            let back = (id == battle.attacker)
                .then_some(army.came_from)
                .flatten()
                .filter(|p| self.refuge(faction, *p));
            match back.or_else(|| self.nearest_refuge(faction, here)) {
                Some(to) => {
                    let army = self.armies.get_mut(&id).expect("read above");
                    army.province = to;
                    army.came_from = None;
                    army.path.clear();
                    army.movement_left = S::ZERO;
                    if to != here {
                        events.push(CampaignEvent::ArmyMoved {
                            army: id,
                            came_from: here,
                            province: to,
                        });
                    }
                }
                None => {
                    self.armies.remove(&id);
                    events.push(CampaignEvent::ArmyDestroyed { army: id });
                }
            }
        }
        // The attacker's move is over, won or lost.
        if let Some(army) = self.armies.get_mut(&battle.attacker) {
            army.path.clear();
            army.movement_left = S::ZERO;
        }
    }

    /// A province an army of `faction` can fall back to: friendly to it,
    /// with no army hostile to it standing there.
    pub(crate) fn refuge(&self, faction: FactionId, province: ProvinceId) -> bool {
        self.province_friendly_to(province, faction)
            && !self
                .armies
                .values()
                .any(|a| a.province == province && self.relations.hostile(a.faction, faction))
    }

    /// The refuge of least movement cost from `from` over the provinces
    /// the faction may enter, sea edges included; the lower province id
    /// of two as near.
    fn nearest_refuge(&self, faction: FactionId, from: ProvinceId) -> Option<ProvinceId> {
        let (cost, _) = self.costs_from(faction, from, None);
        let mut best: Option<(ProvinceId, S)> = None;
        for (i, c) in cost.iter().enumerate() {
            let Some(c) = c else { continue };
            let province = ProvinceId(i as u16);
            if self.refuge(faction, province) && best.is_none_or(|(_, least)| *c < least) {
                best = Some((province, *c));
            }
        }
        best.map(|(province, _)| province)
    }
}

/// The application table (T5-025): every fate of a general, the retreat,
/// destruction and capture, the formula and who may answer. The map is
/// `cm:marches` of `tests/mods/campaign_marches`: Rome's army 2 (regiments
/// 4 and 5, a general of rank 2) crosses from vadum into ripa, where the
/// Greek army 3 (regiments 6 and 7, rank 1) stands with the garrison and
/// army 4 (regiment 8) joins as reinforcements.
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use il_core::{ArmyId, BattleId, FactionId, ProvinceId, S, Scalar, Turn};
    use il_data::{ContentId, Registries};
    use il_sim_battle::interface::BattleSummary;
    use il_sim_battle::{
        BattleResult, BattleSetup, GeneralFate, RegimentResult, SideResult, UnitGroupResult,
    };

    use super::result_fits;
    use crate::battle::GARRISON_ID_BASE;
    use crate::command::{AutoResolveMode, CampaignCommandKind, RejectReason};
    use crate::event::CampaignEvent;
    use crate::phase::Waiting;
    use crate::world::{CampaignStart, CampaignWorld};

    const ROME: FactionId = FactionId(0);
    const GREECE: FactionId = FactionId(1);
    const PERSIA: FactionId = FactionId(2);
    const CAMPUS: ProvinceId = ProvinceId(2);
    const VADUM: ProvinceId = ProvinceId(3);
    const RIPA: ProvinceId = ProvinceId(4);
    const POLIS: ProvinceId = ProvinceId(5);
    const SATRAP: ProvinceId = ProvinceId(6);

    /// The flagship with the test maps. These tests read what a battle
    /// leaves of each regiment, so their rules replenish nothing at the
    /// turn's end (T5-023; `recruit::tests` holds replenishment).
    fn regs() -> Arc<Registries> {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        Arc::clone(REGS.get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let roots = [root.join("game"), root.join("tests/mods/campaign_marches")];
            let mut regs =
                il_data::load_roots(&roots).expect("the flagship loads with the test maps");
            regs.rules
                .campaign
                .as_mut()
                .expect("the flagship has campaign rules")
                .replenish_rate = S::ZERO;
            Arc::new(regs)
        }))
    }

    fn marches(humans: &[&str]) -> CampaignWorld {
        let id = |text: &str| ContentId::new(text).expect("a content id");
        let start = CampaignStart {
            map: id("cm:marches"),
            seed: 1,
            humans: humans.iter().map(|h| id(h)).collect(),
        };
        let mut world = CampaignWorld::new(&start, regs()).expect("the campaign starts");
        // The engine's factions give no orders here: one rule at a time.
        world.set_engine_idle(true);
        world
    }

    /// The world waiting at the battle of ripa, and its setup.
    fn assault(humans: &[&str]) -> (CampaignWorld, BattleSetup) {
        let mut w = marches(humans);
        w.armies.get_mut(&ArmyId(2)).expect("army 2").path = vec![RIPA];
        w.end_turn();
        let setup = w.pending_setup().expect("the turn waits at ripa");
        (w, setup)
    }

    /// A result of `setup` in which a regiment keeps `(survivors, fled)`
    /// of its soldiers as `of` says (all of them where it says nothing)
    /// and gains 2 points; a general who lives stands with his bodyguard.
    fn result(
        setup: &BattleSetup,
        winner: Option<u8>,
        fates: [GeneralFate; 2],
        of: &[(u32, u16, u16)],
    ) -> BattleResult {
        let mut total_killed = 0;
        let sides = setup
            .sides
            .iter()
            .zip(fates)
            .enumerate()
            .map(|(s, (side, fate))| {
                let guard = side.regiments[0].id;
                let regiments = side
                    .regiments
                    .iter()
                    .chain(side.reinforcements.iter().flat_map(|g| g.regiments.iter()))
                    .map(|r| {
                        let total = r.total();
                        let (mut survivors, fled) = of
                            .iter()
                            .find(|(id, _, _)| *id == r.id)
                            .map_or((total, 0), |(_, s, f)| (*s, *f));
                        let rides = u16::from(r.id == guard);
                        survivors += rides * u16::from(fate != GeneralFate::Dead);
                        let initial = total + rides;
                        let killed = initial - survivors - fled;
                        total_killed += u32::from(killed);
                        RegimentResult {
                            id: r.id,
                            initial,
                            survivors,
                            fled,
                            killed,
                            experience_gain: 2,
                            ammo_left: 0,
                            arrived: true,
                            units: Vec::<UnitGroupResult>::new(),
                        }
                    })
                    .collect();
                SideResult {
                    regiments,
                    general_fate: fate,
                    loot: if winner.map_or(1, usize::from) == s {
                        50
                    } else {
                        0
                    },
                }
            })
            .collect();
        BattleResult {
            winner,
            duration_ticks: 2400,
            sides,
            summary: BattleSummary {
                total_killed,
                total_fled: 0,
            },
        }
    }

    fn answer(w: &mut CampaignWorld, result: BattleResult) -> Vec<CampaignEvent> {
        let battle = w.pending().expect("a battle waits").id;
        let command = w.command(
            ROME,
            CampaignCommandKind::ApplyBattleResult {
                battle,
                result: Box::new(result),
            },
        );
        w.apply(&command).expect("the result is taken").events
    }

    fn counts(w: &CampaignWorld, army: u16) -> Vec<(u32, u16, u32)> {
        w.army(ArmyId(army)).map_or_else(Vec::new, |a| {
            a.regiments
                .iter()
                .map(|r| (r.id, r.count, r.experience_points))
                .collect()
        })
    }

    const ALIVE: [GeneralFate; 2] = [GeneralFate::Alive, GeneralFate::Alive];

    /// What the end of the battle's turn paid a faction (T5-022): its
    /// budget as the battle left things, with the people each province had
    /// before they grew at that same TurnEnd. The treasuries below are
    /// read after that TurnEnd, so each sum adds it.
    fn paid(w: &CampaignWorld, faction: FactionId) -> i64 {
        let mut then = w.clone();
        let people: Vec<u32> = w.map().provinces.iter().map(|p| p.population).collect();
        for (province, people) in then.provinces.iter_mut().zip(people) {
            province.population = people;
        }
        then.budget(faction).net()
    }

    #[test]
    fn the_attacker_wins_takes_the_province_and_ransoms_the_general() {
        let (mut w, setup) = assault(&["rome:rome"]);
        let fought = result(
            &setup,
            Some(0),
            [GeneralFate::Alive, GeneralFate::Captured],
            // Rome: regiment 4 keeps 100 and 10 fled, regiment 5 is wiped
            // out. Greece: 6 keeps 20 and 40 fled, 7 has one who fled, 8
            // (army 4) nobody; the garrison is cut down.
            &[
                (4, 100, 10),
                (5, 0, 0),
                (6, 20, 40),
                (7, 0, 1),
                (8, 0, 0),
                (GARRISON_ID_BASE, 0, 0),
            ],
        );
        assert!(result_fits(&setup, &fought));
        let events = answer(&mut w, fought);

        // The winner's fled all come back; the loser's by half, rounded
        // down; a regiment with nobody is gone, and so is an army.
        assert_eq!(counts(&w, 2), [(4, 110, 2)]);
        assert_eq!(counts(&w, 3), [(6, 40, 2)]);
        assert!(w.army(ArmyId(4)).is_none());
        // Loot and the ransom, 100 a rank, from the loser to the winner.
        assert_eq!(w.factions[0].treasury, 2000 + 50 + 100 + paid(&w, ROME));
        assert_eq!(w.factions[1].treasury, 2000 - 100 + paid(&w, GREECE));
        let (rome, greek) = (&w.armies[&ArmyId(2)], &w.armies[&ArmyId(3)]);
        assert_eq!((rome.general.rank, rome.general.wins), (2, 1));
        assert_eq!((greek.general.rank, greek.general.wins), (1, 0));
        // Ripa is Rome's; the Greeks fall back over the pass to polis.
        assert_eq!(w.provinces[usize::from(RIPA.0)].owner, ROME);
        assert_eq!((rome.province, greek.province), (RIPA, POLIS));
        assert!(rome.path.is_empty() && greek.came_from.is_none());

        let battle = BattleId::new(0, 0);
        let expected = [
            CampaignEvent::ArmyDestroyed { army: ArmyId(4) },
            CampaignEvent::GeneralRansomed {
                faction: GREECE,
                army: ArmyId(3),
                by: ROME,
                gold: 100,
            },
            CampaignEvent::BattleResolved {
                id: battle,
                winner: Some(ROME),
                mode: None,
            },
            CampaignEvent::ProvinceCaptured {
                province: RIPA,
                by: ROME,
                from: GREECE,
            },
            CampaignEvent::ArmyMoved {
                army: ArmyId(3),
                came_from: RIPA,
                province: POLIS,
            },
        ];
        assert_eq!(events[..expected.len()], expected);
        // The turn went on to its end.
        assert!(w.pending().is_none());
        assert_eq!(
            (w.turn(), w.waiting()),
            (Turn(1), Waiting::Orders(vec![ROME]))
        );
        assert!(matches!(
            events[events.len() - 2..],
            [
                CampaignEvent::TurnEnded { .. },
                CampaignEvent::TurnStarted { .. }
            ]
        ));
    }

    #[test]
    fn a_losing_attacker_goes_back_where_it_came_from() {
        // No winner is the defender's battle; Rome's general falls.
        let (mut w, setup) = assault(&["rome:rome"]);
        let fought = result(
            &setup,
            None,
            [GeneralFate::Dead, GeneralFate::Wounded],
            &[(4, 60, 20), (5, 30, 0)],
        );
        let events = answer(&mut w, fought);
        assert_eq!(counts(&w, 2), [(4, 70, 2), (5, 30, 2)]);
        let rome = &w.armies[&ArmyId(2)];
        assert_eq!((rome.province, rome.came_from), (VADUM, None));
        assert_eq!((rome.general.rank, rome.general.wins), (0, 0), "a captain");
        assert_eq!(w.provinces[usize::from(RIPA.0)].owner, GREECE);
        assert_eq!(w.armies[&ArmyId(3)].general.wins, 1, "wounded, and he won");
        assert_eq!(w.factions[1].treasury, 2050 + paid(&w, GREECE));
        assert_eq!(
            events[..3],
            [
                CampaignEvent::GeneralDied {
                    faction: ROME,
                    army: ArmyId(2),
                },
                CampaignEvent::BattleResolved {
                    id: BattleId::new(0, 0),
                    winner: Some(GREECE),
                    mode: None,
                },
                CampaignEvent::ArmyMoved {
                    army: ArmyId(2),
                    came_from: RIPA,
                    province: VADUM,
                },
            ]
        );

        // With an enemy where it came from it falls back to the nearest
        // friendly province that is free of them.
        let (mut w, setup) = assault(&["rome:rome"]);
        w.armies
            .get_mut(&ArmyId(5))
            .expect("Persia's army")
            .province = VADUM;
        answer(&mut w, result(&setup, Some(1), ALIVE, &[]));
        assert_eq!(w.armies[&ArmyId(2)].province, CAMPUS);

        // With no friendly province to reach it is lost.
        let (mut w, setup) = assault(&["rome:rome"]);
        for province in &mut w.provinces {
            if province.owner == ROME {
                province.owner = GREECE;
            }
        }
        let events = answer(&mut w, result(&setup, Some(1), ALIVE, &[]));
        assert!(w.army(ArmyId(2)).is_none());
        assert!(events.contains(&CampaignEvent::ArmyDestroyed { army: ArmyId(2) }));
    }

    /// SIM-CAMP-041: with `wins_per_rank` 2 the second, fourth, ... win
    /// each raise the rank, and none above `general_max_rank`, 5.
    #[test]
    fn every_second_win_raises_the_generals_rank_up_to_the_highest() {
        let (mut w, setup) = assault(&["rome:rome"]);
        w.armies.get_mut(&ArmyId(2)).expect("army 2").general.wins = 1;
        answer(&mut w, result(&setup, Some(0), ALIVE, &[]));
        let general = &w.armies[&ArmyId(2)].general;
        assert_eq!((general.rank, general.wins), (3, 2));
        // The loser's general keeps what he had.
        assert_eq!(w.armies[&ArmyId(3)].general.rank, 1);

        let (mut w, setup) = assault(&["rome:rome"]);
        let general = &mut w.armies.get_mut(&ArmyId(2)).expect("army 2").general;
        (general.rank, general.wins) = (5, 3);
        let setup = BattleSetup {
            sides: w.pending_setup().expect("it waits").sides,
            ..setup
        };
        answer(&mut w, result(&setup, Some(0), ALIVE, &[]));
        let general = &w.armies[&ArmyId(2)].general;
        assert_eq!((general.rank, general.wins), (5, 4));
    }

    #[test]
    fn a_captured_general_is_lost_when_his_faction_cannot_pay() {
        let captured = [GeneralFate::Captured, GeneralFate::Alive];
        // Rank 2 is 200 gold: with 199 he is lost and nobody is paid.
        let (mut w, setup) = assault(&["rome:rome"]);
        w.factions[0].treasury = 199;
        let events = answer(&mut w, result(&setup, Some(1), captured, &[]));
        assert_eq!(w.armies[&ArmyId(2)].general.rank, 0);
        assert_eq!(
            (w.factions[0].treasury, w.factions[1].treasury),
            (199 + paid(&w, ROME), 2050 + paid(&w, GREECE))
        );
        assert!(events.contains(&CampaignEvent::GeneralDied {
            faction: ROME,
            army: ArmyId(2),
        }));
        // With 200 he is ransomed and keeps his rank.
        let (mut w, setup) = assault(&["rome:rome"]);
        w.factions[0].treasury = 200;
        let events = answer(&mut w, result(&setup, Some(1), captured, &[]));
        assert_eq!(w.armies[&ArmyId(2)].general.rank, 2);
        assert_eq!(
            (w.factions[0].treasury, w.factions[1].treasury),
            (paid(&w, ROME), 2250 + paid(&w, GREECE))
        );
        assert!(events.contains(&CampaignEvent::GeneralRansomed {
            faction: ROME,
            army: ArmyId(2),
            by: GREECE,
            gold: 200,
        }));
        // A captured captain is simply replaced.
        let (mut w, setup) = assault(&["rome:rome"]);
        w.armies.get_mut(&ArmyId(2)).expect("army 2").general.rank = 0;
        let setup = BattleSetup {
            sides: w.pending_setup().expect("it waits").sides,
            ..setup
        };
        let events = answer(&mut w, result(&setup, Some(1), captured, &[]));
        assert_eq!(w.factions[0].treasury, 2000 + paid(&w, ROME));
        assert!(events.contains(&CampaignEvent::GeneralDied {
            faction: ROME,
            army: ArmyId(2),
        }));
    }

    #[test]
    fn a_losing_defender_falls_back_to_an_allys_land_or_is_destroyed() {
        // Persia's army stands with the Greeks, and Rome holds polis by
        // now: the nearest friendly province of all three is Persia's
        // satrap, an ally's land being friendly to the Greeks.
        let beaten = |lost: &[ProvinceId]| {
            let mut w = marches(&["rome:rome"]);
            w.armies
                .get_mut(&ArmyId(5))
                .expect("Persia's army")
                .province = RIPA;
            w.armies.get_mut(&ArmyId(2)).expect("army 2").path = vec![RIPA];
            w.end_turn();
            let setup = w.pending_setup().expect("the turn waits at ripa");
            for province in lost {
                w.provinces[usize::from(province.0)].owner = ROME;
            }
            let events = answer(&mut w, result(&setup, Some(0), ALIVE, &[]));
            (w, events)
        };
        let (w, _) = beaten(&[POLIS]);
        for army in [3, 4, 5] {
            assert_eq!(w.armies[&ArmyId(army)].province, SATRAP, "army {army}");
        }
        // The ally's regiments are its own still; the loot was the leader's.
        assert_eq!(counts(&w, 5).len(), 2);
        assert_eq!(
            w.factions[usize::from(PERSIA.0)].treasury,
            2000 + paid(&w, PERSIA)
        );
        assert_eq!(
            w.factions[usize::from(ROME.0)].treasury,
            2050 + paid(&w, ROME)
        );

        // With satrap gone too there is nowhere to go.
        let (w, events) = beaten(&[POLIS, SATRAP]);
        for army in [3, 4, 5] {
            assert!(w.army(ArmyId(army)).is_none(), "army {army}");
            assert!(events.contains(&CampaignEvent::ArmyDestroyed { army: ArmyId(army) }));
        }
        assert!(w.army(ArmyId(2)).is_some());
    }

    #[test]
    fn the_formula_gives_a_result_of_the_battle_and_the_same_one_each_time() {
        let (w, setup) = assault(&["rome:rome"]);
        let regs = regs();
        let rules = &regs.rules.campaign.as_ref().expect("the rules").autoresolve;
        let odds = crate::autoresolve::odds(&setup, &regs).expect("two sides");
        // A soldier counts by his unit's fighting numbers, a hastatus 100
        // hp x (35 + 30 + 8) / 1000, or by the `strength` his unit sets, a
        // hoplite 11.7.
        let s = S::from_f32_data;
        let of = |regiments: usize, men: f32, each: S| {
            (0..regiments).fold(S::ZERO, |sum, _| sum + s(men) * each)
        };
        let unit = |id: &str| {
            let id = ContentId::new(id).expect("a content id");
            regs.units.get(regs.units.lookup(&id).expect("the unit"))
        };
        let hastatus = s(100.0) * s(73.0) / s(1000.0);
        assert_eq!(unit("rome:hastati").strength, None);
        assert_eq!(unit("rome:hastati").soldier_strength(), hastatus);
        assert_eq!(unit("greece:hoplite").soldier_strength(), s(11.7));
        // Rome: two regiments of 120 hastati under a general of rank 2.
        assert_eq!(
            odds.attacker,
            of(2, 120.0, hastatus) * (S::ONE + rules.general_bonus * s(2.0))
        );
        // Greece: three regiments of 160 hoplites and the garrison's one,
        // a general of rank 1, the defender's bonus and the ground's.
        let map = regs
            .maps
            .get(regs.maps.lookup(&setup.map_id).expect("the map"));
        let river = map.campaign_terrain_tags.iter().any(|t| t == "river");
        let ground =
            S::ONE + rules.defender_bonus + if river { rules.river_bonus } else { S::ZERO };
        assert_eq!(
            odds.defender,
            of(4, 160.0, s(11.7)) * (S::ONE + rules.general_bonus) * ground
        );
        assert!(odds.attacker_chance > S::ZERO && odds.attacker_chance < s(0.25));
        let view = w.view(crate::view::Viewer::Faction(ROME));
        let shown = view.pending_battle.expect("Rome fights it");
        assert_eq!(
            (
                shown.strength_attacker,
                shown.strength_defender,
                shown.attacker_chance
            ),
            (odds.attacker, odds.defender, odds.attacker_chance)
        );

        // Over many battles the attacker wins about as often as its chance
        // says, and every result is one of this battle.
        let mut wins = 0;
        for index in 0..400u16 {
            let made = crate::autoresolve::statistical(&setup, &regs, 7, 3, index).expect("made");
            assert!(result_fits(&setup, &made), "battle {index}");
            assert_eq!(
                Some(&made),
                crate::autoresolve::statistical(&setup, &regs, 7, 3, index).as_ref()
            );
            let won = usize::from(made.winner.expect("the formula always decides"));
            wins += usize::from(won == 0);
            let (winner, loser) = (&made.sides[won], &made.sides[1 - won]);
            assert_eq!(winner.general_fate, GeneralFate::Alive);
            assert!(winner.regiments.iter().all(|r| r.fled == 0));
            assert!(winner.loot > 0 && loser.loot == 0);
            let lost = |side: &SideResult| -> (u32, u32) {
                side.regiments.iter().fold((0, 0), |(k, n), r| {
                    (k + u32::from(r.killed), n + u32::from(r.initial))
                })
            };
            let (wk, wn) = lost(winner);
            let (lk, ln) = lost(loser);
            assert!(lk * wn > wk * ln, "the loser loses the greater share");
            assert!(lk * 10 <= ln * 7 + 10, "at most loser_loss_max, 0.7");
        }
        let expected = (odds.attacker_chance * s(400.0)).floor_i32();
        assert!(
            (wins as i32 - expected).abs() < 40,
            "{wins} of 400, {expected} expected"
        );
    }

    #[test]
    fn an_answer_is_taken_from_a_leader_a_person_plays_and_from_no_one_else() {
        let (mut w, setup) = assault(&["rome:rome", "persia:persia"]);
        let battle = BattleId::new(0, 0);
        let before = w.hash();
        let refused = |w: &mut CampaignWorld, faction, kind| {
            let command = w.command(faction, kind);
            let reason = w.apply(&command).expect_err("refused").reason;
            assert_eq!(w.hash(), before, "a refused answer changes nothing");
            reason
        };
        let formula = |battle| CampaignCommandKind::AutoResolve {
            battle,
            mode: AutoResolveMode::Statistical,
        };
        assert_eq!(
            refused(&mut w, PERSIA, formula(battle)),
            RejectReason::NotYourBattle
        );
        assert_eq!(
            refused(&mut w, GREECE, formula(battle)),
            RejectReason::NotYourBattle
        );
        assert_eq!(
            refused(&mut w, ROME, formula(BattleId::new(0, 1))),
            RejectReason::NoBattlePending
        );
        assert_eq!(
            refused(
                &mut w,
                ROME,
                CampaignCommandKind::AutoResolve {
                    battle,
                    mode: AutoResolveMode::Simulated,
                }
            ),
            RejectReason::SimulatedElsewhere
        );
        // A result of another battle, or one whose numbers do not add up.
        let apply = |result: BattleResult| CampaignCommandKind::ApplyBattleResult {
            battle,
            result: Box::new(result),
        };
        let good = result(&setup, Some(0), ALIVE, &[]);
        let mut short = good.clone();
        short.sides[1].regiments.pop();
        let mut swollen = good.clone();
        swollen.sides[0].regiments[0].survivors += 5;
        let mut three = good.clone();
        three.sides.push(good.sides[0].clone());
        for bad in [short, swollen, three] {
            assert_eq!(refused(&mut w, ROME, apply(bad)), RejectReason::BadResult);
        }

        // Rome answers by the formula: the same result in a twin world.
        let mut twin = CampaignWorld::restore(&w.snapshot(), regs()).expect("it restores");
        let mut events = Vec::new();
        for world in [&mut w, &mut twin] {
            let command = world.command(ROME, formula(battle));
            events = world.apply(&command).expect("Rome leads the attack").events;
        }
        assert_eq!(w.hash(), twin.hash());
        assert!(events.iter().any(|e| matches!(
            e,
            CampaignEvent::BattleResolved {
                mode: Some(AutoResolveMode::Statistical),
                ..
            }
        )));
        assert!(w.pending().is_none());
        assert_eq!(
            w.factions[0].next_seq, 2,
            "the order to end the turn and the answer"
        );
    }

    #[test]
    fn the_turn_goes_on_from_the_army_after_the_attacker() {
        let mut w = marches(&["rome:rome", "persia:persia"]);
        let order = |w: &mut CampaignWorld, faction, kind| {
            let command = w.command(faction, kind);
            w.apply(&command).expect("taken");
        };
        let march = |army, to| CampaignCommandKind::MoveArmy {
            army: ArmyId(army),
            path: vec![to],
        };
        order(&mut w, ROME, march(2, RIPA));
        order(&mut w, PERSIA, march(5, POLIS));
        order(&mut w, ROME, CampaignCommandKind::EndTurn);
        order(&mut w, PERSIA, CampaignCommandKind::EndTurn);
        // Army 2 met the Greeks before army 5 had its turn to move.
        assert_eq!(w.armies[&ArmyId(5)].province, SATRAP);
        let setup = w.pending_setup().expect("the turn waits");
        answer(&mut w, result(&setup, Some(1), ALIVE, &[]));
        assert_eq!(w.armies[&ArmyId(5)].province, POLIS);
        assert_eq!(w.turn(), Turn(1));
    }

    #[test]
    fn a_battle_no_person_leads_is_resolved_on_the_spot() {
        let mut w = marches(&[]);
        w.armies.get_mut(&ArmyId(2)).expect("army 2").path = vec![RIPA];
        let out = w.end_turn();
        assert_eq!((w.turn(), out.waiting), (Turn(1), Waiting::Nothing));
        assert!(w.pending().is_none());
        let resolved: Vec<_> = out
            .events
            .iter()
            .filter(|e| matches!(e, CampaignEvent::BattleResolved { .. }))
            .collect();
        assert_eq!(resolved.len(), 1);
        assert!(matches!(
            resolved[0],
            CampaignEvent::BattleResolved {
                mode: Some(AutoResolveMode::Statistical),
                ..
            }
        ));
        assert!(
            !out.events
                .iter()
                .any(|e| matches!(e, CampaignEvent::BattleRequested { .. }))
        );
        // The same campaign plays the same battle.
        let mut twin = marches(&[]);
        twin.armies.get_mut(&ArmyId(2)).expect("army 2").path = vec![RIPA];
        twin.end_turn();
        assert_eq!(w.hash(), twin.hash());
    }
}
