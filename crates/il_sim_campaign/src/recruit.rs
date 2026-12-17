//! Recruitment, replenishment and winter (SIM-CAMP-003, 041, 043).

use il_core::{ArmyId, FactionId, ProvinceId, S, Scalar};
use il_data::{BuildingEffectKind, FactionStat, Handle, UnitCategory, UnitType};

use crate::command::RejectReason;
use crate::economy::{PARTS, parts, whole};
use crate::event::CampaignEvent;
use crate::world::{Army, CampaignRegiment, CampaignWorld, General};

impl CampaignWorld {
    /// SIM-CAMP-041: `recruit_tier_base` or the greatest `recruit_tier`
    /// of the settlement's buildings, whichever is more.
    pub fn recruit_tier(&self, province: ProvinceId) -> u8 {
        let greatest = self.provinces[usize::from(province.0)]
            .buildings
            .iter()
            .flat_map(|&b| self.regs.buildings.get(b).effects.iter())
            .filter(|e| e.kind == BuildingEffectKind::RecruitTier)
            .map(|e| whole(parts(e.value)))
            .max()
            .unwrap_or(0);
        u8::try_from(greatest.max(i64::from(self.rules().recruit_tier_base))).unwrap_or(u8::MAX)
    }

    /// The recruitments a settlement may have under way at once:
    /// `recruit_slots_base` plus its buildings' `recruit_slots`.
    pub fn recruit_slots(&self, province: ProvinceId) -> u16 {
        let added = whole(self.building_sum(province, BuildingEffectKind::RecruitSlots));
        u16::try_from(i64::from(self.rules().recruit_slots_base) + added).unwrap_or(0)
    }

    /// The unit types the province's owner may recruit there: its
    /// faction's units of a `tier` within the settlement's, that are no
    /// general and that no technology still locks, in the faction's order.
    pub fn recruit_pool(&self, province: ProvinceId) -> Vec<Handle<UnitType>> {
        let owner = self.provinces[usize::from(province.0)].owner;
        let tier = self.recruit_tier(province);
        let content = self.factions[usize::from(owner.0)].content;
        self.regs
            .factions
            .get(content)
            .units
            .iter()
            .copied()
            .filter(|&u| {
                let unit = self.regs.units.get(u);
                unit.tier <= tier
                    && unit.category != UnitCategory::General
                    && !self.unit_locked(owner, u)
            })
            .collect()
    }

    /// The level a faction's new regiment starts at: its technologies'
    /// `recruit_experience`, 9 at most.
    pub fn recruit_level(&self, faction: FactionId) -> u8 {
        whole(self.tech_sum(faction, FactionStat::RecruitExperience)).clamp(0, 9) as u8
    }

    /// `Recruit`: the cost is paid now and the regiment appears after its
    /// unit's `recruit_turns` TurnEnds.
    pub(crate) fn recruit(
        &mut self,
        province: ProvinceId,
        unit: Handle<UnitType>,
    ) -> Result<(), RejectReason> {
        let owner = self.provinces[usize::from(province.0)].owner;
        if self.in_debt(owner) {
            return Err(RejectReason::InDebt);
        }
        if !self.recruit_pool(province).contains(&unit) {
            return Err(RejectReason::NotInPool);
        }
        let under_way = self.provinces[usize::from(province.0)].recruiting.len();
        if under_way >= usize::from(self.recruit_slots(province)) {
            return Err(RejectReason::NoRecruitSlot);
        }
        let def = self.regs.units.get(unit);
        let (cost, turns) = (i64::from(def.cost), def.recruit_turns.max(1));
        let treasury = &mut self.factions[usize::from(owner.0)].treasury;
        if *treasury < cost {
            return Err(RejectReason::CannotAfford);
        }
        *treasury -= cost;
        self.provinces[usize::from(province.0)]
            .recruiting
            .push((unit, turns));
        Ok(())
    }

    /// Which of the province's recruitments were ordered in this turn, in
    /// the order of its `recruiting`: no TurnEnd has passed over them, so
    /// each still has every turn of its unit's `recruit_turns` to go.
    pub fn can_cancel_recruiting(&self, province: ProvinceId) -> Vec<bool> {
        self.provinces[usize::from(province.0)]
            .recruiting
            .iter()
            .map(|&(unit, turns)| turns == self.regs.units.get(unit).recruit_turns.max(1))
            .collect()
    }

    /// `CancelRecruit`: a recruitment ordered this turn is called off, its
    /// cost comes back whole and its slot is free (SIM-CAMP-041; T5-033).
    pub(crate) fn cancel_recruit(
        &mut self,
        province: ProvinceId,
        index: u16,
    ) -> Result<(), RejectReason> {
        let state = &self.provinces[usize::from(province.0)];
        let Some(&(unit, _)) = state.recruiting.get(usize::from(index)) else {
            return Err(RejectReason::NothingToCancel);
        };
        if !self.can_cancel_recruiting(province)[usize::from(index)] {
            return Err(RejectReason::NotThisTurn);
        }
        let owner = state.owner;
        let cost = i64::from(self.regs.units.get(unit).cost);
        self.factions[usize::from(owner.0)].treasury += cost;
        self.provinces[usize::from(province.0)]
            .recruiting
            .remove(usize::from(index));
        Ok(())
    }

    /// A regiment whose turns have passed appears: in the owner's army of
    /// the lowest id standing in the province that has room, else in a new
    /// army there under a captain.
    fn muster(
        &mut self,
        province: ProvinceId,
        unit: Handle<UnitType>,
        events: &mut Vec<CampaignEvent>,
    ) {
        let owner = self.provinces[usize::from(province.0)].owner;
        let room = usize::from(self.rules().max_regiments_per_army);
        let regiment = CampaignRegiment {
            id: self.next_regiment,
            unit,
            count: self.regs.units.get(unit).regiment_size,
            experience_points: u32::from(self.recruit_level(owner)) * self.rules().exp_per_level,
        };
        self.next_regiment += 1;
        let joined = self
            .armies
            .values()
            .find(|a| a.faction == owner && a.province == province && a.regiments.len() < room)
            .map(|a| a.id);
        let army = match joined {
            Some(id) => {
                self.armies
                    .get_mut(&id)
                    .expect("found above")
                    .regiments
                    .push(regiment);
                id
            }
            None => {
                let id = ArmyId(self.next_army);
                self.next_army += 1;
                let captain = self.captain_unit(owner).unwrap_or(unit);
                self.armies.insert(
                    id,
                    Army {
                        id,
                        faction: owner,
                        province,
                        general: General {
                            unit: captain,
                            rank: 0,
                            wins: 0,
                            name_key: None,
                        },
                        regiments: vec![regiment],
                        movement_left: S::ZERO,
                        path: Vec::new(),
                        came_from: None,
                    },
                );
                events.push(CampaignEvent::ArmyCreated { army: id });
                id
            }
        };
        events.push(CampaignEvent::RegimentRecruited {
            army,
            unit: self.regs.units.id_of(unit).clone(),
        });
    }

    /// The `recruitment` step: every recruitment is a TurnEnd nearer, and
    /// those at their last appear, province by province in the order they
    /// were ordered.
    pub(crate) fn recruitment_step(&mut self, events: &mut Vec<CampaignEvent>) {
        for i in 0..self.provinces.len() {
            let queue = core::mem::take(&mut self.provinces[i].recruiting);
            let mut waiting = Vec::with_capacity(queue.len());
            for (unit, turns) in queue {
                if turns > 1 {
                    waiting.push((unit, turns - 1));
                } else {
                    self.muster(ProvinceId(i as u16), unit, events);
                }
            }
            self.provinces[i].recruiting = waiting;
        }
    }

    /// SIM-CAMP-043: a regiment below its size, in an army standing in a
    /// province of its own faction, regains `ceil(replenish_rate × size)`
    /// soldiers up to full for `floor(cost × regained / size)` gold, in
    /// ascending army and regiment id. A faction in debt replenishes
    /// nothing, and one stops at the first regiment it cannot pay for.
    pub(crate) fn replenish_step(&mut self) {
        let rate = parts(self.rules().replenish_rate);
        let mut stopped = vec![false; self.factions.len()];
        let ids: Vec<ArmyId> = self.armies.keys().copied().collect();
        for id in ids {
            let army = &self.armies[&id];
            let faction = usize::from(army.faction.0);
            if self.factions[faction].rebels
                || self.provinces[usize::from(army.province.0)].owner != army.faction
            {
                continue;
            }
            let mut order: Vec<usize> = (0..army.regiments.len()).collect();
            order.sort_by_key(|&at| army.regiments[at].id);
            for at in order {
                if stopped[faction] || self.factions[faction].treasury < 0 {
                    break;
                }
                let regiment = &self.armies[&id].regiments[at];
                let unit = self.regs.units.get(regiment.unit);
                let size = i128::from(unit.regiment_size);
                let missing = size - i128::from(regiment.count);
                if missing <= 0 {
                    continue;
                }
                let step = (size * rate + PARTS - 1).div_euclid(PARTS);
                let regained = step.min(missing);
                let cost = i64::try_from((i128::from(unit.cost) * regained).div_euclid(size))
                    .unwrap_or(i64::MAX);
                if self.factions[faction].treasury < cost {
                    stopped[faction] = true;
                    break;
                }
                self.factions[faction].treasury -= cost;
                self.armies.get_mut(&id).expect("listed above").regiments[at].count +=
                    regained as u16;
            }
        }
    }

    /// SIM-CAMP-003: at the TurnEnd of a winter turn every regiment of an
    /// army standing in a province not friendly to it loses
    /// `ceil(count × winter_attrition)`; a regiment left with none is
    /// removed, and an army left with no regiment is gone.
    pub(crate) fn winter_step(&mut self, events: &mut Vec<CampaignEvent>) {
        let per_year = self.rules().turns_per_year.max(1);
        if self.season_and_year().0 + 1 != per_year {
            return;
        }
        let rate = parts(self.rules().winter_attrition);
        let abroad: Vec<ArmyId> = self
            .armies
            .values()
            .filter(|a| {
                let owner = self.provinces[usize::from(a.province.0)].owner;
                !self.relations.friendly(owner, a.faction)
            })
            .map(|a| a.id)
            .collect();
        for id in abroad {
            let army = self.armies.get_mut(&id).expect("listed above");
            for regiment in &mut army.regiments {
                let lost = (i128::from(regiment.count) * rate + PARTS - 1).div_euclid(PARTS);
                regiment.count = regiment.count.saturating_sub(lost.clamp(0, 65_535) as u16);
            }
            army.regiments.retain(|r| r.count > 0);
            if army.regiments.is_empty() {
                self.armies.remove(&id);
                events.push(CampaignEvent::ArmyDestroyed { army: id });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use il_core::Turn;

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::economy::tests::{GREECE, ROME, end_turn, flagship, id, order, province};
    use crate::world::Relation;

    fn unit(w: &CampaignWorld, name: &str) -> Handle<UnitType> {
        w.regs.units.lookup(&id(name)).expect("a unit type")
    }

    fn recruit(w: &mut CampaignWorld, at: &str, what: &str) -> Result<(), RejectReason> {
        let kind = CampaignCommandKind::Recruit {
            province: province(w, at),
            unit: unit(w, what),
        };
        order(w, kind).map(|_| ())
    }

    fn building(w: &CampaignWorld, name: &str) -> Handle<il_data::Building> {
        w.regs.buildings.lookup(&id(name)).expect("a building")
    }

    /// T5-033 (SIM-CAMP-041): a recruitment is called off in the turn it
    /// was ordered in, for all of its gold, and its slot is free again;
    /// after a TurnEnd it stands.
    #[test]
    fn a_recruitment_is_cancelled_in_its_own_turn_for_all_its_gold() {
        let mut w = flagship();
        let latium = province(&w, "latium");
        let at = usize::from(latium.0);
        let cancel = |w: &mut CampaignWorld, index| {
            let kind = CampaignCommandKind::CancelRecruit {
                province: latium,
                index,
            };
            order(w, kind).map(|_| ())
        };
        w.factions[0].treasury = 5000;
        w.provinces[at].buildings = vec![building(&w, "rome:barracks_3")];
        assert_eq!(cancel(&mut w, 0), Err(RejectReason::NothingToCancel));
        // The principes take two turns, the hastati one.
        assert_eq!(recruit(&mut w, "latium", "rome:principes"), Ok(()));
        assert_eq!(recruit(&mut w, "latium", "rome:hastati"), Ok(()));
        let paid = 5000 - w.factions[0].treasury;
        assert_eq!(w.can_cancel_recruiting(latium), [true, true]);
        assert_eq!(cancel(&mut w, 2), Err(RejectReason::NothingToCancel));
        // The second goes: its 400 come back and its slot is free.
        assert_eq!(cancel(&mut w, 1), Ok(()));
        assert_eq!(w.factions[0].treasury, 5000 - paid + 400);
        assert_eq!(
            w.provinces[at].recruiting,
            [(unit(&w, "rome:principes"), 2)]
        );
        assert_eq!(recruit(&mut w, "latium", "rome:hastati"), Ok(()));
        // A TurnEnd on, the hastati have appeared and the principes stand.
        end_turn(&mut w);
        assert_eq!(
            w.provinces[at].recruiting,
            [(unit(&w, "rome:principes"), 1)]
        );
        assert_eq!(w.can_cancel_recruiting(latium), [false]);
        assert_eq!(cancel(&mut w, 0), Err(RejectReason::NotThisTurn));
        // A new order beside the old one is the only one to call off.
        assert_eq!(recruit(&mut w, "latium", "rome:hastati"), Ok(()));
        assert_eq!(w.can_cancel_recruiting(latium), [false, true]);
        let before = w.factions[0].treasury;
        assert_eq!(cancel(&mut w, 1), Ok(()));
        assert_eq!(w.factions[0].treasury, before + 400);
    }

    /// T5-023's second criterion.
    #[test]
    fn a_recruit_is_paid_at_once_appears_after_its_turns_and_takes_a_slot() {
        let mut w = flagship();
        let (latium, etruria) = (province(&w, "latium"), province(&w, "etruria"));
        // Outside the pool: a tier above the settlement's, and a general.
        assert_eq!(
            recruit(&mut w, "latium", "rome:principes"),
            Err(RejectReason::NotInPool)
        );
        assert_eq!(
            recruit(&mut w, "latium", "rome:general"),
            Err(RejectReason::NotInPool)
        );
        assert_eq!(
            recruit(&mut w, "latium", "greece:hoplite"),
            Err(RejectReason::NotInPool)
        );
        // Hastati: 400 gold, one turn, and Latium's one slot.
        assert_eq!((w.recruit_tier(latium), w.recruit_slots(latium)), (1, 1));
        assert_eq!(recruit(&mut w, "latium", "rome:hastati"), Ok(()));
        assert_eq!(w.factions[0].treasury, 1600);
        assert_eq!(
            recruit(&mut w, "latium", "rome:hastati"),
            Err(RejectReason::NoRecruitSlot)
        );
        // Etruria has no barracks: the base tier, and no army to join.
        assert_eq!(recruit(&mut w, "etruria", "rome:hastati"), Ok(()));
        assert_eq!(w.factions[0].treasury, 1200);
        assert_eq!(
            recruit(&mut w, "campania", "rome:hastati"),
            Ok(()),
            "exactly what is left"
        );
        let campania = province(&w, "campania");
        w.provinces[usize::from(campania.0)].recruiting.clear();
        w.factions[0].treasury = 399;
        assert_eq!(
            recruit(&mut w, "campania", "rome:hastati"),
            Err(RejectReason::CannotAfford)
        );

        let events = end_turn(&mut w);
        // In Latium the regiment joins the army that stands there, full
        // and green; in Etruria it forms an army under a captain.
        let home = w.armies.values().find(|a| a.province == latium).unwrap();
        assert_eq!(home.regiments.len(), 5);
        let new = home.regiments.last().unwrap();
        assert_eq!(
            (new.unit, new.count, new.experience_points),
            (unit(&w, "rome:hastati"), 120, 0)
        );
        let raised = w.armies.values().find(|a| a.province == etruria).unwrap();
        assert_eq!((raised.faction, raised.general.rank), (ROME, 0));
        assert_eq!(raised.general.unit, unit(&w, "rome:general"));
        assert_eq!(raised.regiments.len(), 1);
        assert!(events.contains(&CampaignEvent::ArmyCreated { army: raised.id }));
        assert!(events.contains(&CampaignEvent::RegimentRecruited {
            army: home.id,
            unit: id("rome:hastati"),
        }));
        assert!(w.provinces[usize::from(latium.0)].recruiting.is_empty());

        // A third barracks: tier 3 and a second slot. The principes take
        // two turns.
        w.factions[0].treasury = 5000;
        w.provinces[usize::from(latium.0)].buildings = vec![building(&w, "rome:barracks_3")];
        assert_eq!((w.recruit_tier(latium), w.recruit_slots(latium)), (3, 2));
        assert_eq!(recruit(&mut w, "latium", "rome:principes"), Ok(()));
        assert_eq!(recruit(&mut w, "latium", "rome:hastati"), Ok(()));
        assert_eq!(
            recruit(&mut w, "latium", "rome:hastati"),
            Err(RejectReason::NoRecruitSlot)
        );
        end_turn(&mut w);
        assert_eq!(
            w.provinces[usize::from(latium.0)].recruiting,
            [(unit(&w, "rome:principes"), 1)]
        );
        end_turn(&mut w);
        let home = w.armies.values().find(|a| a.province == latium).unwrap();
        assert_eq!(home.regiments.len(), 7);
        assert_eq!(home.regiments[6].unit, unit(&w, "rome:principes"));
    }

    #[test]
    fn a_recruit_starts_at_its_factions_level_and_a_full_army_is_not_joined() {
        let mut w = flagship();
        let latium = province(&w, "latium");
        let veterans = w
            .regs
            .technologies
            .lookup(&id("rome:veteran_colonies"))
            .unwrap();
        w.factions[0].known.insert(veterans);
        assert_eq!(w.recruit_level(ROME), 1);
        // The army in Latium is filled to the twenty an army holds.
        let army = w.armies.values().find(|a| a.province == latium).unwrap().id;
        let hastati = unit(&w, "rome:hastati");
        for n in 0..16 {
            w.armies
                .get_mut(&army)
                .unwrap()
                .regiments
                .push(CampaignRegiment {
                    id: 500 + n,
                    unit: hastati,
                    count: 120,
                    experience_points: 0,
                });
        }
        w.factions[0].treasury = 100_000;
        recruit(&mut w, "latium", "rome:hastati").unwrap();
        end_turn(&mut w);
        assert_eq!(w.armies[&army].regiments.len(), 20);
        let second = w
            .armies
            .values()
            .find(|a| a.province == latium && a.id != army)
            .expect("a second army");
        // One level: `exp_per_level` points.
        assert_eq!(second.regiments[0].experience_points, 3);
        assert_eq!(w.level(second.regiments[0].experience_points), 1);
    }

    /// T5-023's fourth criterion (SIM-CAMP-042).
    #[test]
    fn a_regiment_reaches_level_nine_and_stays_there() {
        let w = flagship();
        assert_eq!(w.level(0), 0);
        assert_eq!(w.level(2), 0);
        assert_eq!(w.level(3), 1);
        assert_eq!(w.level(26), 8);
        assert_eq!(w.level(27), 9);
        assert_eq!(w.level(28), 9);
        assert_eq!(w.level(u32::MAX), 9);
    }

    /// T5-023's third criterion: hastati are 120 at 400 gold, so a
    /// TurnEnd brings back ceil(0.1 × 120) = 12 for floor(400 × 12 / 120)
    /// = 40.
    #[test]
    fn a_regiment_at_home_is_replenished_to_full_and_the_treasury_pays() {
        let mut w = flagship();
        let army = *w.armies.keys().next().unwrap();
        w.armies.get_mut(&army).unwrap().regiments[0].count = 65;
        let mut counts = Vec::new();
        for _ in 0..6 {
            let (before, net) = (w.factions[0].treasury, w.budget(ROME).net());
            let had = w.armies[&army].regiments[0].count;
            end_turn(&mut w);
            let has = w.armies[&army].regiments[0].count;
            counts.push(has);
            // The gold is the share of the regiment's price.
            let paid = i64::from(400 * u32::from(has - had) / 120);
            assert_eq!(w.factions[0].treasury, before + net - paid);
        }
        // 65 + 12 × 4 = 113, then the last 7 (23 gold), then nothing.
        assert_eq!(counts, [77, 89, 101, 113, 120, 120]);
        assert_eq!(w.armies[&army].regiments[0].experience_points, 0);
    }

    #[test]
    fn replenishment_wants_an_own_province_and_gold_and_stops_where_the_gold_ends() {
        let mut w = flagship();
        let army = *w.armies.keys().next().unwrap();
        let thin = |w: &mut CampaignWorld| {
            for regiment in &mut w.armies.get_mut(&army).unwrap().regiments {
                regiment.count = 60;
            }
        };
        let counts = |w: &CampaignWorld| -> Vec<u16> {
            w.armies[&army].regiments.iter().map(|r| r.count).collect()
        };
        // Three hastati at 40 gold a step and velites (250 gold) at 25.
        thin(&mut w);
        w.factions[0].treasury = 79;
        w.replenish_step();
        assert_eq!(
            counts(&w),
            [72, 60, 60, 60],
            "the second cannot be paid: it stops"
        );
        assert_eq!(w.factions[0].treasury, 39);
        // In debt: nothing.
        thin(&mut w);
        w.factions[0].treasury = -1;
        w.replenish_step();
        assert_eq!(counts(&w), [60; 4]);
        // In an ally's province: nothing (decision of 2026-12-16).
        w.factions[0].treasury = 1000;
        w.relations.set_state(ROME, GREECE, Relation::Alliance);
        w.armies.get_mut(&army).unwrap().province = province(&w, "attica");
        w.replenish_step();
        assert_eq!(counts(&w), [60; 4]);
        assert_eq!(w.factions[0].treasury, 1000);
    }

    /// T5-023's fifth criterion: four turns make a year and the last is
    /// winter. Rome's army stands in the rebels' Samnium, Greece's at
    /// home, Persia's in its ally's land.
    #[test]
    fn winter_wears_down_exactly_the_armies_abroad() {
        let mut w = flagship();
        let armies: Vec<ArmyId> = w.armies.keys().copied().collect();
        let (rome, greece, persia) = (armies[0], armies[1], armies[2]);
        w.armies.get_mut(&rome).unwrap().province = province(&w, "samnium");
        w.relations
            .set_state(crate::economy::tests::PERSIA, GREECE, Relation::Alliance);
        w.armies.get_mut(&persia).unwrap().province = province(&w, "attica");
        let counts = |w: &CampaignWorld, id: ArmyId| -> Vec<u16> {
            w.armies[&id].regiments.iter().map(|r| r.count).collect()
        };
        let mut events = Vec::new();
        for turn in 0..3 {
            w.turn = Turn(turn);
            w.winter_step(&mut events);
            assert_eq!(counts(&w, rome), [120; 4], "turn {turn} is no winter");
        }
        w.turn = Turn(3);
        assert_eq!(w.season_and_year().0, 3);
        // One regiment is down to a single man: he is lost and it is gone.
        w.armies.get_mut(&rome).unwrap().regiments[3].count = 1;
        w.winter_step(&mut events);
        // ceil(120 × 0.05) = 6.
        assert_eq!(counts(&w, rome), [114; 3]);
        assert_eq!(counts(&w, greece), [160; 4]);
        assert_eq!(counts(&w, persia), [60, 60, 120, 120]);
        assert!(events.is_empty());
        // An army whose last regiment goes is gone with it.
        let army = w.armies.get_mut(&rome).unwrap();
        army.regiments.truncate(1);
        army.regiments[0].count = 1;
        w.turn = Turn(7);
        w.winter_step(&mut events);
        assert!(!w.armies.contains_key(&rome));
        assert_eq!(events, [CampaignEvent::ArmyDestroyed { army: rome }]);
    }
}
