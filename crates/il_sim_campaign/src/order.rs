//! Public order and rebellions (SIM-CAMP-023).

use il_core::{ArmyId, ProvinceId, S, Scalar};
use il_data::{BuildingEffectKind, FactionStat};
use serde::{Deserialize, Serialize};

use crate::economy::{PARTS, parts, whole};
use crate::event::CampaignEvent;
use crate::world::{Army, CampaignRegiment, CampaignWorld, General};

/// A province's public order, term by term, as the next TurnEnd would set
/// it. Each term is signed as it enters the sum.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderTerms {
    /// `campaign.order_base`.
    pub base: i32,
    /// The `public_order` effects of its buildings and of the owner's
    /// technologies.
    pub effects: i32,
    /// Minus `campaign.tax_unrest` of its tax level.
    pub tax: i32,
    /// Minus `campaign.garrison_unrest` for each regiment the garrison
    /// lacks of what the settlement's tier wants.
    pub garrison: i32,
    /// Minus `campaign.capture_unrest` while the capture is recent.
    pub capture: i32,
    /// The sum, kept within `[−100, 100]`.
    pub total: i32,
    /// The regiments that count as its garrison: of friendly armies
    /// standing there, plus its `garrison` effects (SIM-CAMP-015).
    pub garrison_regiments: u16,
    /// The regiments the settlement's tier wants.
    pub garrison_wanted: u16,
}

impl CampaignWorld {
    /// The garrison public order counts: the regiments of armies friendly
    /// to the owner that stand in the province, plus the `garrison`
    /// effects of its buildings (SIM-CAMP-015).
    pub fn order_garrison(&self, province: ProvinceId) -> u16 {
        let owner = self.provinces[usize::from(province.0)].owner;
        let standing: usize = self
            .armies
            .values()
            .filter(|a| a.province == province && self.relations.friendly(a.faction, owner))
            .map(|a| a.regiments.len())
            .sum();
        let walls = whole(self.building_sum(province, BuildingEffectKind::Garrison)).max(0);
        u16::try_from(standing as i64 + walls).unwrap_or(u16::MAX)
    }

    /// SIM-CAMP-023, as the TurnEnd of the turn being played would set it.
    pub fn order_terms(&self, province: ProvinceId) -> OrderTerms {
        let state = &self.provinces[usize::from(province.0)];
        let rules = self.rules();
        let level = usize::from(state.tax_level.min(2));
        let tier = usize::from(
            self.map().provinces[usize::from(province.0)]
                .settlement
                .tier
                .clamp(1, 3),
        ) - 1;
        let effects = whole(
            self.building_sum(province, BuildingEffectKind::PublicOrder)
                + self.tech_sum(state.owner, FactionStat::PublicOrder),
        ) as i32;
        let garrison_regiments = self.order_garrison(province);
        let garrison_wanted = u16::from(rules.garrison_wanted[tier]);
        let lacking = i32::from(garrison_wanted.saturating_sub(garrison_regiments));
        let recent = state.captured_turn.is_some_and(|t| {
            self.turn.0.saturating_sub(t.0) < u32::from(rules.capture_unrest_turns)
        });
        let mut terms = OrderTerms {
            base: i32::from(rules.order_base),
            effects,
            tax: -i32::from(rules.tax_unrest[level]),
            garrison: -i32::from(rules.garrison_unrest) * lacking,
            capture: if recent {
                -i32::from(rules.capture_unrest)
            } else {
                0
            },
            total: 0,
            garrison_regiments,
            garrison_wanted,
        };
        terms.total = (terms.base + terms.effects + terms.tax + terms.garrison + terms.capture)
            .clamp(-100, 100);
        terms
    }

    /// The regiments of a rebel army that rises in a province:
    /// `clamp(ceil(population × rebel_size_per_pop / regiment_size), 1,
    /// rebel_max_regiments)`, the size that of the rebels' militia unit.
    pub fn rebel_regiments(&self, province: ProvinceId, regiment_size: u16) -> u16 {
        let rules = self.rules();
        let people = i128::from(self.provinces[usize::from(province.0)].population);
        let per = PARTS * i128::from(regiment_size.max(1));
        let wanted = (people * parts(rules.rebel_size_per_pop) + per - 1).div_euclid(per);
        wanted.clamp(1, i128::from(rules.rebel_max_regiments.max(1))) as u16
    }

    /// A rebel army appears in the province: full regiments of the rebels'
    /// militia under a rank-0 captain. It attacks the province at its turn
    /// of the next Resolution (SIM-CAMP-012). Nothing happens in a game
    /// whose rebels have no unit to field.
    pub(crate) fn rebellion(&mut self, province: ProvinceId, events: &mut Vec<CampaignEvent>) {
        let Some(rebels) = self.factions.iter().find(|f| f.rebels).map(|f| f.id) else {
            return;
        };
        let (Some(militia), Some(captain)) = (self.militia_unit(rebels), self.captain_unit(rebels))
        else {
            return;
        };
        let size = self.regs.units.get(militia).regiment_size;
        let regiments = (0..self.rebel_regiments(province, size))
            .map(|_| {
                let id = self.next_regiment;
                self.next_regiment += 1;
                CampaignRegiment {
                    id,
                    unit: militia,
                    count: size,
                    experience_points: 0,
                }
            })
            .collect();
        let id = ArmyId(self.next_army);
        self.next_army += 1;
        self.armies.insert(
            id,
            Army {
                id,
                faction: rebels,
                province,
                general: General {
                    unit: captain,
                    rank: 0,
                    wins: 0,
                    name_key: None,
                },
                regiments,
                movement_left: S::ZERO,
                path: Vec::new(),
                came_from: None,
            },
        );
        events.push(CampaignEvent::RebellionSpawned { province, army: id });
    }
}

#[cfg(test)]
mod tests {
    use il_core::FactionId;

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::economy::tests::{REBELS, ROME, end_turn, flagship, order, province};
    use crate::phase::Waiting;
    use crate::world::Relation;

    #[test]
    fn order_is_the_base_less_what_tax_garrison_and_a_capture_cost() {
        let mut w = flagship();
        let (latium, etruria, attica) = (
            province(&w, "latium"),
            province(&w, "etruria"),
            province(&w, "attica"),
        );
        // Latium, tier 3, wants three regiments and has Rome's four.
        let terms = w.order_terms(latium);
        assert_eq!((terms.garrison_regiments, terms.garrison_wanted), (4, 3));
        assert_eq!((terms.base, terms.garrison, terms.total), (20, 0, 20));
        // Etruria, tier 2, wants two and has none.
        let terms = w.order_terms(etruria);
        assert_eq!((terms.garrison_regiments, terms.garrison_wanted), (0, 2));
        assert_eq!((terms.garrison, terms.total), (-20, 0));
        // Attica's first walls count as a regiment and add 5; with the
        // army of four the town wants no more.
        let terms = w.order_terms(attica);
        assert_eq!(
            (terms.garrison_regiments, terms.effects, terms.total),
            (5, 5, 25)
        );
        // The tax level: low calms by 10, high costs 15.
        w.provinces[usize::from(etruria.0)].tax_level = 0;
        assert_eq!(w.order_terms(etruria).total, 10);
        w.provinces[usize::from(etruria.0)].tax_level = 2;
        assert_eq!(
            (w.order_terms(etruria).tax, w.order_terms(etruria).total),
            (-15, -15)
        );
        // An ally's army keeps order too; another's does not.
        w.provinces[usize::from(etruria.0)].tax_level = 1;
        let greek = *w
            .armies
            .iter()
            .find(|(_, a)| a.faction == FactionId(1))
            .unwrap()
            .0;
        w.armies.get_mut(&greek).unwrap().province = etruria;
        assert_eq!(w.order_terms(etruria).garrison_regiments, 0);
        w.relations
            .set_state(ROME, FactionId(1), Relation::Alliance);
        assert_eq!(w.order_terms(etruria).total, 20);
    }

    #[test]
    fn a_capture_unsettles_a_province_for_its_turns_and_the_first_is_the_captures_own() {
        let mut w = flagship();
        let samnium = province(&w, "samnium");
        let at = usize::from(samnium.0);
        // Rome's whole army stands in Samnium (tier 1) and takes it.
        let army = *w.armies.keys().next().unwrap();
        w.armies.get_mut(&army).unwrap().province = samnium;
        let mut events = Vec::new();
        w.capture(samnium, ROME, &mut events);
        // (Latium, left without its army, is kept quiet by a low tax.)
        let latium = province(&w, "latium");
        w.provinces[usize::from(latium.0)].tax_level = 0;
        // 20 − 30 at the default tax, for four TurnEnds.
        for _ in 0..3 {
            assert_eq!(w.order_terms(samnium).capture, -30);
            assert_eq!(w.order_terms(samnium).total, -10);
            // At the low tax it holds at zero: nothing to count.
            w.provinces[at].tax_level = 0;
            end_turn(&mut w);
            assert_eq!(w.provinces[at].public_order, 0);
            assert_eq!(w.provinces[at].unrest_turns, 0);
            w.provinces[at].tax_level = 1;
        }
        assert_eq!(w.order_terms(samnium).capture, -30, "the fourth TurnEnd");
        w.provinces[at].tax_level = 0;
        end_turn(&mut w);
        w.provinces[at].tax_level = 1;
        assert_eq!(w.order_terms(samnium).capture, 0);
        assert_eq!(w.order_terms(samnium).total, 20);
    }

    /// T5-022's second criterion: Etruria at the top tax level with no
    /// garrison is at 20 − 15 − 20 = −15, and at the third TurnEnd below
    /// zero the rebels rise there.
    #[test]
    fn a_province_at_the_top_tax_with_no_garrison_rebels_after_rebel_turns() {
        let mut w = flagship();
        let etruria = province(&w, "etruria");
        let at = usize::from(etruria.0);
        order(
            &mut w,
            CampaignCommandKind::SetTax {
                province: etruria,
                level: 2,
            },
        )
        .unwrap();
        let rose = |events: &[CampaignEvent]| {
            events.iter().find_map(|e| match e {
                CampaignEvent::RebellionSpawned { province, army } if *province == etruria => {
                    Some(*army)
                }
                _ => None,
            })
        };
        for turn in 1..=2 {
            assert_eq!(rose(&end_turn(&mut w)), None);
            assert_eq!(w.provinces[at].public_order, -15);
            assert_eq!(w.provinces[at].unrest_turns, turn);
        }
        let army = rose(&end_turn(&mut w)).expect("the third TurnEnd below zero");
        assert_eq!(w.provinces[at].unrest_turns, 0, "the count starts again");
        // 14000 people (no growth at the top tax) × 0.02 / 120 = 2.33:
        // three full regiments of the rebels' cheapest unit, the velites,
        // under a captain of rank 0.
        let rebels = &w.armies[&army];
        assert_eq!(rebels.faction, REBELS);
        assert_eq!(rebels.province, etruria);
        assert_eq!(rebels.general.rank, 0);
        assert_eq!(rebels.regiments.len(), 3);
        let velites = w
            .regs
            .units
            .lookup(&il_data::ContentId::new("rome:velites").unwrap());
        assert!(
            rebels
                .regiments
                .iter()
                .all(|r| Some(r.unit) == velites && r.count == 120 && r.experience_points == 0)
        );
        // It attacks where it stands at its turn of the next Resolution:
        // the turn stops at a battle for Etruria, which its garrison holds.
        let events = end_turn(&mut w);
        let Waiting::Battle(battle) = w.waiting() else {
            panic!("the rebels attack: {events:?}");
        };
        let pending = w.pending().expect("a battle waits");
        assert_eq!(pending.id, battle);
        assert_eq!((pending.attacker, pending.province), (army, etruria));
        assert_eq!(pending.defender, ROME);
    }

    #[test]
    fn the_rebel_army_is_sized_by_the_people_within_its_limits() {
        let mut w = flagship();
        let latium = province(&w, "latium");
        // 40000 × 0.02 / 120 = 6.67 → 7, held to the six allowed.
        assert_eq!(w.rebel_regiments(latium, 120), 6);
        w.provinces[usize::from(latium.0)].population = 100;
        assert_eq!(w.rebel_regiments(latium, 120), 1);
        w.provinces[usize::from(latium.0)].population = 12_000;
        assert_eq!(w.rebel_regiments(latium, 120), 2);
        w.provinces[usize::from(latium.0)].population = 12_001;
        assert_eq!(w.rebel_regiments(latium, 120), 3);
    }

    #[test]
    fn the_rebels_own_provinces_are_not_counted() {
        let mut w = flagship();
        let samnium = province(&w, "samnium");
        let at = usize::from(samnium.0);
        assert_eq!(w.provinces[at].owner, REBELS);
        w.provinces[at].tax_level = 2;
        for _ in 0..4 {
            let events = end_turn(&mut w);
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, CampaignEvent::RebellionSpawned { .. }))
            );
        }
        assert_eq!(
            (w.provinces[at].public_order, w.provinces[at].unrest_turns),
            (0, 0)
        );
    }
}
