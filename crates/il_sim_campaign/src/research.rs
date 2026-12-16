//! Research and what a faction's technologies open (SIM-CAMP-040).

use il_core::FactionId;
use il_data::{BuildingEffectKind, FactionStat, Handle, TechEffect, Technology, UnitType};

use crate::command::RejectReason;
use crate::economy::whole;
use crate::world::CampaignWorld;

impl CampaignWorld {
    /// Whether the faction may set its research to the technology: it is
    /// of the faction's tree, its `cultures` allow the faction, every
    /// prerequisite is known and it is not.
    pub fn can_research(&self, faction: FactionId, tech: Handle<Technology>) -> bool {
        let state = &self.factions[usize::from(faction.0)];
        let content = self.regs.factions.get(state.content);
        let def = self.regs.technologies.get(tech);
        def.tree == content.tech_tree
            && (def.cultures.is_empty() || def.cultures.contains(&content.culture))
            && !state.known.contains(&tech)
            && def.prerequisites.iter().all(|p| state.known.contains(p))
    }

    /// The technologies the faction may research now, in the registry's
    /// order.
    pub fn researchable(&self, faction: FactionId) -> Vec<Handle<Technology>> {
        self.regs
            .technologies
            .iter()
            .map(|(handle, _)| handle)
            .filter(|&t| self.can_research(faction, t))
            .collect()
    }

    /// The points a turn's end adds to the faction's research:
    /// `research_base`, the `research` of the buildings standing in its
    /// provinces and of its technologies.
    pub fn research_points(&self, faction: FactionId) -> u16 {
        let buildings: i128 = self
            .provinces
            .iter()
            .filter(|p| p.owner == faction)
            .map(|p| self.building_sum(p.id, BuildingEffectKind::Research))
            .sum();
        let added = whole(buildings + self.tech_sum(faction, FactionStat::Research));
        u16::try_from(i64::from(self.rules().research_base) + added).unwrap_or(0)
    }

    /// Whether a technology of the faction's tree that it does not know
    /// yet unlocks the unit type.
    pub fn unit_locked(&self, faction: FactionId, unit: Handle<UnitType>) -> bool {
        let state = &self.factions[usize::from(faction.0)];
        let tree = &self.regs.factions.get(state.content).tech_tree;
        self.regs.technologies.iter().any(|(handle, tech)| {
            tech.tree == *tree
                && !state.known.contains(&handle)
                && tech.effects.iter().any(
                    |e| matches!(e, TechEffect::UnlockUnit { unit: Some(u), .. } if *u == unit),
                )
        })
    }

    /// `Research`: the faction's points go to the technology from now on.
    /// One under way is dropped with its points; ordering the one under
    /// way again changes nothing.
    pub(crate) fn set_research(
        &mut self,
        faction: FactionId,
        tech: Handle<Technology>,
    ) -> Result<(), RejectReason> {
        if !self.can_research(faction, tech) {
            return Err(RejectReason::CannotResearch);
        }
        let state = &mut self.factions[usize::from(faction.0)];
        if state.research.is_none_or(|(now, _)| now != tech) {
            state.research = Some((tech, 0));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use il_core::{S, Scalar};
    use il_data::ContentId;

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::economy::tests::{ROME, end_turn, flagship, id, order, province};
    use crate::event::CampaignEvent;

    fn tech(w: &CampaignWorld, name: &str) -> Handle<Technology> {
        w.regs.technologies.lookup(&id(name)).expect("a technology")
    }

    fn research(w: &mut CampaignWorld, name: &str) -> Result<(), RejectReason> {
        let kind = CampaignCommandKind::Research {
            tech: tech(w, name),
        };
        order(w, kind).map(|_| ())
    }

    fn pool(w: &CampaignWorld, at: &str) -> Vec<String> {
        w.recruit_pool(province(w, at))
            .iter()
            .map(|&u| w.regs.units.id_of(u).as_str().to_string())
            .collect()
    }

    /// T5-023's first criterion. The test mod gives Rome's tree `ck:drill`
    /// (4 points), which unlocks the velites and the mod's second
    /// barracks, and `ck:roads`, which needs it.
    #[test]
    fn a_research_chain_unlocks_a_unit_that_then_appears_in_a_pool() {
        let mut w = flagship();
        // Latium's first barracks recruits tier 1: the hastati. The
        // velites wait for their technology; the principes are tier 2.
        assert_eq!(pool(&w, "latium"), ["rome:hastati"]);
        assert!(w.unit_locked(ROME, w.regs.units.lookup(&id("rome:velites")).unwrap()));
        let names = |w: &CampaignWorld| -> Vec<ContentId> {
            w.researchable(ROME)
                .iter()
                .map(|&t| w.regs.technologies.id_of(t).clone())
                .collect()
        };
        assert!(names(&w).contains(&id("ck:drill")));
        assert!(!names(&w).contains(&id("ck:roads")), "its prerequisite");
        assert!(
            !names(&w).contains(&id("greece:phalanx_drill")),
            "another tree"
        );
        assert_eq!(
            research(&mut w, "ck:roads"),
            Err(RejectReason::CannotResearch)
        );
        assert_eq!(research(&mut w, "ck:drill"), Ok(()));
        assert_eq!(w.research_points(ROME), 1);
        // One point a TurnEnd: known at the fourth.
        for points in 1..=3 {
            let events = end_turn(&mut w);
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, CampaignEvent::TechResearched { .. }))
            );
            assert_eq!(w.factions[0].research, Some((tech(&w, "ck:drill"), points)));
        }
        let events = end_turn(&mut w);
        assert!(events.contains(&CampaignEvent::TechResearched {
            faction: ROME,
            tech: id("ck:drill"),
        }));
        assert_eq!(w.factions[0].research, None);
        assert_eq!(pool(&w, "latium"), ["rome:hastati", "rome:velites"]);
        // What it opens and changes: the chain goes on, it is researched
        // once, and its morale rides into battle.
        assert!(names(&w).contains(&id("ck:roads")));
        assert_eq!(
            research(&mut w, "ck:drill"),
            Err(RejectReason::CannotResearch)
        );
        assert_eq!(w.morale_mod(ROME), 3);
        w.factions[0].treasury = -1;
        assert_eq!(w.morale_mod(ROME), 3 - 10);
    }

    #[test]
    fn research_gathers_what_its_buildings_add_and_a_new_order_starts_from_nothing() {
        let mut w = flagship();
        let latium = province(&w, "latium");
        let library = w.regs.buildings.lookup(&id("rome:library_2")).unwrap();
        w.provinces[usize::from(latium.0)].buildings.push(library);
        assert_eq!(w.research_points(ROME), 1 + 2);
        // Nothing gathers while nothing is researched.
        end_turn(&mut w);
        assert_eq!(w.factions[0].research, None);
        research(&mut w, "rome:roads").unwrap();
        end_turn(&mut w);
        assert_eq!(w.factions[0].research, Some((tech(&w, "rome:roads"), 3)));
        // The same order again keeps the points; another loses them.
        research(&mut w, "rome:roads").unwrap();
        assert_eq!(w.factions[0].research, Some((tech(&w, "rome:roads"), 3)));
        research(&mut w, "rome:citizenship").unwrap();
        assert_eq!(
            w.factions[0].research,
            Some((tech(&w, "rome:citizenship"), 0))
        );
        // Eight points at three a TurnEnd: known at the third, the ninth
        // point lost.
        end_turn(&mut w);
        end_turn(&mut w);
        assert!(w.factions[0].known.is_empty());
        end_turn(&mut w);
        assert!(w.factions[0].known.contains(&tech(&w, "rome:citizenship")));
        assert_eq!(w.factions[0].research, None);
    }

    #[test]
    fn a_technologys_numbers_reach_the_march_the_order_and_the_taxes() {
        let mut w = flagship();
        let army = w.armies.values().next().unwrap().clone();
        assert_eq!(w.movement_points(&army), S::from_i32(300));
        let latium = province(&w, "latium");
        let (order, tax) = (w.order_terms(latium).total, w.province_income(latium).tax);
        for name in ["rome:camp_discipline", "rome:citizenship", "rome:roads"] {
            let known = tech(&w, name);
            w.factions[0].known.insert(known);
        }
        // Camp discipline: 300 × 1.15. Citizenship: order +5. Roads: tax
        // × 1.1, 480 → 528.
        assert_eq!(
            w.movement_points(&army),
            S::from_i32(300) * S::from_f32_data(1.15)
        );
        assert_eq!(w.order_terms(latium).total, order + 5);
        assert_eq!((tax, w.province_income(latium).tax), (480, 528));
    }
}
