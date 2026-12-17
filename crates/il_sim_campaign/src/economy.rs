//! Income, expenses, population and buildings (SIM-CAMP-020, 021, 022,
//! 024).
//!
//! Gold and people are whole numbers. A rate of the rules or of content is
//! taken to the nearest millionth and every product runs in integers, so a
//! `floor` never loses a coin to a float that sits a hair under a whole
//! number. Where several multipliers meet they are multiplied together to
//! the nearest millionth first.
//!
//! The same functions give the turn its figures and the view its forecast
//! ("as things stand now": what Resolution changes shows a turn later).

use std::collections::BTreeSet;

use il_core::{FactionId, ProvinceId, S, Scalar};
use il_data::{Building, BuildingEffectKind, FactionStat, Handle, Prerequisite, TechEffect};
use serde::{Deserialize, Serialize};

use crate::command::RejectReason;
use crate::world::{CampaignWorld, Relation};

/// One, in millionths.
pub(crate) const PARTS: i128 = 1_000_000;

/// A number of the rules or of content to the nearest millionth.
pub(crate) fn parts(value: S) -> i128 {
    i128::from((value * S::from_i32(1_000_000) + S::HALF).floor_i32())
}

/// Two factors in millionths multiplied to the nearest millionth.
pub(crate) fn times(a: i128, b: i128) -> i128 {
    (a * b + PARTS / 2).div_euclid(PARTS)
}

/// `floor(amount × factor)`, the factor in millionths.
pub(crate) fn scaled(amount: i128, factor: i128) -> i64 {
    i64::try_from((amount * factor).div_euclid(PARTS)).unwrap_or(i64::MAX)
}

/// A value in millionths to the nearest whole number.
pub(crate) fn whole(value: i128) -> i64 {
    i64::try_from((value + PARTS / 2).div_euclid(PARTS)).unwrap_or(i64::MAX)
}

/// What a province pays its owner a turn (SIM-CAMP-020).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvinceIncome {
    /// From its people, by the tax level.
    pub tax: i64,
    /// From its goods.
    pub goods: i64,
}

/// A faction's turn in gold (SIM-CAMP-020, 021).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budget {
    pub tax: i64,
    pub goods: i64,
    /// Each partner it trades with over an open route, ascending, and the
    /// gold that trade brings it.
    pub trading: Vec<(FactionId, i64)>,
    pub upkeep: i64,
    pub maintenance: i64,
}

impl Budget {
    /// Everything earned.
    pub fn income(&self) -> i64 {
        self.tax + self.goods + self.trading.iter().map(|(_, gold)| gold).sum::<i64>()
    }

    /// Everything paid.
    pub fn expenses(&self) -> i64 {
        self.upkeep + self.maintenance
    }

    /// What the treasury changes by at TurnEnd.
    pub fn net(&self) -> i64 {
        self.income() - self.expenses()
    }
}

impl CampaignWorld {
    fn is_rebels(&self, faction: FactionId) -> bool {
        self.factions[usize::from(faction.0)].rebels
    }

    /// A treasury below zero: no recruiting, building or replenishing, and
    /// lower morale in battle (SIM-CAMP-021).
    pub fn in_debt(&self, faction: FactionId) -> bool {
        self.factions[usize::from(faction.0)].treasury < 0
    }

    /// The product, in millionths, of a multiplying number of the
    /// faction's known technologies (SIM-CAMP-040).
    pub(crate) fn tech_mult(&self, faction: FactionId, stat: FactionStat) -> i128 {
        let mut product = PARTS;
        for &tech in &self.factions[usize::from(faction.0)].known {
            for effect in &self.regs.technologies.get(tech).effects {
                if let TechEffect::Modifier { stat: s, value } = effect
                    && *s == stat
                {
                    product = times(product, parts(*value));
                }
            }
        }
        product
    }

    /// The sum, in millionths, of an added number of the faction's known
    /// technologies.
    pub(crate) fn tech_sum(&self, faction: FactionId, stat: FactionStat) -> i128 {
        let mut sum = 0;
        for &tech in &self.factions[usize::from(faction.0)].known {
            for effect in &self.regs.technologies.get(tech).effects {
                if let TechEffect::Modifier { stat: s, value } = effect
                    && *s == stat
                {
                    sum += parts(*value);
                }
            }
        }
        sum
    }

    /// The product, in millionths, of one multiplying effect over the
    /// buildings standing in a province.
    fn building_mult(&self, province: ProvinceId, kind: BuildingEffectKind) -> i128 {
        let mut product = PARTS;
        for &b in &self.provinces[usize::from(province.0)].buildings {
            for effect in &self.regs.buildings.get(b).effects {
                if effect.kind == kind {
                    product = times(product, parts(effect.value));
                }
            }
        }
        product
    }

    /// The sum, in millionths, of one added effect over the buildings
    /// standing in a province.
    pub(crate) fn building_sum(&self, province: ProvinceId, kind: BuildingEffectKind) -> i128 {
        let mut sum = 0;
        for &b in &self.provinces[usize::from(province.0)].buildings {
            for effect in &self.regs.buildings.get(b).effects {
                if effect.kind == kind {
                    sum += parts(effect.value);
                }
            }
        }
        sum
    }

    /// SIM-CAMP-020: `floor(population × tax_rate × Π tax_mult)` and
    /// `floor(Σ goods × Π production)`. The rebels' provinces pay nobody.
    pub fn province_income(&self, province: ProvinceId) -> ProvinceIncome {
        let state = &self.provinces[usize::from(province.0)];
        if self.is_rebels(state.owner) {
            return ProvinceIncome::default();
        }
        let rules = self.rules();
        let level = usize::from(state.tax_level.min(2));
        let tax_factor = times(
            times(
                parts(rules.tax_rate[level]),
                self.building_mult(province, BuildingEffectKind::TaxMult),
            ),
            self.tech_mult(state.owner, FactionStat::TaxMult),
        );
        let production = times(
            self.building_mult(province, BuildingEffectKind::Production),
            self.tech_mult(state.owner, FactionStat::Production),
        );
        let goods: i128 = self.map().provinces[usize::from(province.0)]
            .resources
            .iter()
            .map(|r| i128::from(r.value))
            .sum();
        ProvinceIncome {
            tax: scaled(i128::from(state.population), tax_factor),
            goods: scaled(goods, production),
        }
    }

    /// Whether a route joins the two: a walk in the province graph, over
    /// edges of any kind, from a province of the one to a province of the
    /// other through provinces of no faction at war with either. The
    /// rebels' land is open (decision of 2026-12-16).
    pub fn trade_route(&self, a: FactionId, b: FactionId) -> bool {
        let open = |owner: FactionId| {
            owner == a
                || owner == b
                || self.is_rebels(owner)
                || (!self.relations.hostile(owner, a) && !self.relations.hostile(owner, b))
        };
        let map = self.map();
        let mut seen = vec![false; self.provinces.len()];
        let mut stack: Vec<usize> = Vec::new();
        for (i, p) in self.provinces.iter().enumerate() {
            if p.owner == a {
                seen[i] = true;
                stack.push(i);
            }
        }
        while let Some(i) = stack.pop() {
            for edge in &map.provinces[i].neighbours {
                let next = usize::from(edge.to);
                if seen[next] {
                    continue;
                }
                let owner = self.provinces[next].owner;
                if owner == b {
                    return true;
                }
                if open(owner) {
                    seen[next] = true;
                    stack.push(next);
                }
            }
        }
        false
    }

    /// SIM-CAMP-020: what trade brings a faction from each partner it is
    /// trading or allied with and joined to by a route:
    /// `floor(trade_rate × V)`, `V` the value of the partner's goods of a
    /// kind the faction has in none of its own provinces.
    pub fn trade_income(&self, faction: FactionId) -> Vec<(FactionId, i64)> {
        if self.is_rebels(faction) || self.factions[usize::from(faction.0)].destroyed {
            return Vec::new();
        }
        let map = self.map();
        let own: BTreeSet<&str> = self
            .provinces
            .iter()
            .filter(|p| p.owner == faction)
            .flat_map(|p| map.provinces[usize::from(p.id.0)].resources.iter())
            .map(|r| r.kind.as_str())
            .collect();
        let rate = parts(self.rules().trade_rate);
        let mut trade = Vec::new();
        for other in &self.factions {
            let partner = other.id;
            if partner == faction
                || other.rebels
                || other.destroyed
                || !matches!(
                    self.relations.state(faction, partner),
                    Relation::Trade | Relation::Alliance
                )
                || !self.trade_route(faction, partner)
            {
                continue;
            }
            let value: i128 = self
                .provinces
                .iter()
                .filter(|p| p.owner == partner)
                .flat_map(|p| map.provinces[usize::from(p.id.0)].resources.iter())
                .filter(|r| !own.contains(r.kind.as_str()))
                .map(|r| i128::from(r.value))
                .sum();
            trade.push((partner, scaled(value, rate)));
        }
        trade
    }

    /// SIM-CAMP-021: `Σ upkeep × (1 + upkeep_growth × max(0, regiments −
    /// free_upkeep))`, times the technologies' `upkeep`, rounded down as a
    /// whole.
    pub fn upkeep(&self, faction: FactionId) -> i64 {
        if self.is_rebels(faction) {
            return 0;
        }
        let rules = self.rules();
        let (mut sum, mut regiments): (i128, i128) = (0, 0);
        for army in self.armies.values().filter(|a| a.faction == faction) {
            for regiment in &army.regiments {
                sum += i128::from(self.regs.units.get(regiment.unit).upkeep);
                regiments += 1;
            }
        }
        let over = (regiments - i128::from(rules.free_upkeep)).max(0);
        let factor = times(
            PARTS + parts(rules.upkeep_growth) * over,
            self.tech_mult(faction, FactionStat::Upkeep),
        );
        scaled(sum, factor)
    }

    /// SIM-CAMP-021: the `maintenance` of every building standing in the
    /// faction's provinces.
    pub fn maintenance(&self, faction: FactionId) -> i64 {
        if self.is_rebels(faction) {
            return 0;
        }
        self.provinces
            .iter()
            .filter(|p| p.owner == faction)
            .flat_map(|p| p.buildings.iter())
            .map(|&b| i64::from(self.regs.buildings.get(b).maintenance))
            .sum()
    }

    /// A faction's turn in gold as things stand. The rebels have no
    /// economy: every figure of theirs is zero.
    pub fn budget(&self, faction: FactionId) -> Budget {
        if self.is_rebels(faction) || self.factions[usize::from(faction.0)].destroyed {
            return Budget::default();
        }
        let (mut tax, mut goods) = (0, 0);
        for province in self.provinces.iter().filter(|p| p.owner == faction) {
            let income = self.province_income(province.id);
            tax += income.tax;
            goods += income.goods;
        }
        Budget {
            tax,
            goods,
            trading: self.trade_income(faction),
            upkeep: self.upkeep(faction),
            maintenance: self.maintenance(faction),
        }
    }

    /// SIM-CAMP-024: what the province's population changes by at TurnEnd:
    /// `floor(population × (base_growth + Σ growth − tax_growth))`, the
    /// result kept between zero and the cap of the settlement's tier.
    pub fn growth(&self, province: ProvinceId) -> i64 {
        let state = &self.provinces[usize::from(province.0)];
        let rules = self.rules();
        let level = usize::from(state.tax_level.min(2));
        let tier = self.map().provinces[usize::from(province.0)]
            .settlement
            .tier;
        let cap = i64::from(rules.population_cap[usize::from(tier.clamp(1, 3)) - 1]);
        let rate = parts(rules.base_growth)
            + self.building_sum(province, BuildingEffectKind::Growth)
            + self.tech_sum(state.owner, FactionStat::Growth)
            - parts(rules.tax_growth[level]);
        let now = i64::from(state.population);
        let next = (now + scaled(i128::from(now), rate)).clamp(0, cap);
        next - now
    }

    /// The building of a chain that stands in a province.
    fn standing(&self, province: ProvinceId, chain: &str) -> Option<Handle<Building>> {
        self.provinces[usize::from(province.0)]
            .buildings
            .iter()
            .copied()
            .find(|&b| self.regs.buildings.get(b).chain == chain)
    }

    /// Whether a technology of the faction's tree that it does not know
    /// yet unlocks the building (SIM-CAMP-040).
    pub(crate) fn building_locked(&self, faction: FactionId, building: Handle<Building>) -> bool {
        let state = &self.factions[usize::from(faction.0)];
        let tree = &self.regs.factions.get(state.content).tech_tree;
        self.regs.technologies.iter().any(|(handle, tech)| {
            tech.tree == *tree
                && !state.known.contains(&handle)
                && tech.effects.iter().any(|e| {
                    matches!(e, TechEffect::UnlockBuilding { building: Some(b), .. } if *b == building)
                })
        })
    }

    /// SIM-CAMP-022: whether the province's owner may order the building
    /// there, gold and the building queue aside: the settlement's tier
    /// reaches its level, the level below stands (none of the chain for a
    /// first level), every prerequisite is met, its cultures allow the
    /// owner and no technology still locks it.
    pub fn can_build(&self, province: ProvinceId, building: Handle<Building>) -> bool {
        let state = &self.provinces[usize::from(province.0)];
        let owner = &self.factions[usize::from(state.owner.0)];
        let def = self.regs.buildings.get(building);
        let tier = self.map().provinces[usize::from(province.0)]
            .settlement
            .tier;
        if def.level == 0 || def.level > tier {
            return false;
        }
        let below = self
            .standing(province, &def.chain)
            .map(|b| self.regs.buildings.get(b).level);
        if below != (def.level > 1).then(|| def.level - 1) {
            return false;
        }
        // A prerequisite building counts when it, or a higher level of its
        // chain, stands.
        let met = def.prerequisites.iter().all(|p| match p {
            Prerequisite::Building(b) => {
                let wanted = self.regs.buildings.get(*b);
                self.standing(province, &wanted.chain)
                    .is_some_and(|s| self.regs.buildings.get(s).level >= wanted.level)
            }
            Prerequisite::Technology(t) => owner.known.contains(t),
        });
        let culture = &self.regs.factions.get(owner.content).culture;
        met && (def.cultures.is_empty() || def.cultures.contains(culture))
            && !self.building_locked(state.owner, building)
    }

    /// The buildings the province's owner may order there now, in the
    /// registry's order; none while something is being built.
    pub fn buildable(&self, province: ProvinceId) -> Vec<Handle<Building>> {
        if self.provinces[usize::from(province.0)]
            .construction
            .is_some()
        {
            return Vec::new();
        }
        self.regs
            .buildings
            .iter()
            .map(|(handle, _)| handle)
            .filter(|&b| self.can_build(province, b))
            .collect()
    }

    /// `Build`: the cost is paid now and the building stands after its
    /// `build_turns` TurnEnds (SIM-CAMP-022).
    pub(crate) fn build(
        &mut self,
        province: ProvinceId,
        building: Handle<Building>,
    ) -> Result<(), RejectReason> {
        let owner = self.provinces[usize::from(province.0)].owner;
        if self.in_debt(owner) {
            return Err(RejectReason::InDebt);
        }
        if self.provinces[usize::from(province.0)]
            .construction
            .is_some()
        {
            return Err(RejectReason::AlreadyBuilding);
        }
        if !self.can_build(province, building) {
            return Err(RejectReason::CannotBuild);
        }
        let def = self.regs.buildings.get(building);
        let (cost, turns) = (i64::from(def.cost), def.build_turns.max(1));
        let treasury = &mut self.factions[usize::from(owner.0)].treasury;
        if *treasury < cost {
            return Err(RejectReason::CannotAfford);
        }
        *treasury -= cost;
        self.provinces[usize::from(province.0)].construction = Some((building, turns));
        Ok(())
    }

    /// Whether the province's construction was ordered in this turn: no
    /// TurnEnd has passed over it, so it still has every turn of its
    /// `build_turns` to go. Every TurnEnd takes one, whatever the state of
    /// its owner, so nothing is kept to know it by.
    pub fn can_cancel_construction(&self, province: ProvinceId) -> bool {
        self.provinces[usize::from(province.0)]
            .construction
            .is_some_and(|(building, turns)| {
                turns == self.regs.buildings.get(building).build_turns.max(1)
            })
    }

    /// `CancelBuild`: the construction ordered this turn is called off and
    /// its cost comes back whole (SIM-CAMP-022; T5-033).
    pub(crate) fn cancel_build(&mut self, province: ProvinceId) -> Result<(), RejectReason> {
        let state = &self.provinces[usize::from(province.0)];
        let Some((building, _)) = state.construction else {
            return Err(RejectReason::NothingToCancel);
        };
        if !self.can_cancel_construction(province) {
            return Err(RejectReason::NotThisTurn);
        }
        let owner = state.owner;
        let cost = i64::from(self.regs.buildings.get(building).cost);
        self.factions[usize::from(owner.0)].treasury += cost;
        self.provinces[usize::from(province.0)].construction = None;
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use il_core::Turn;
    use il_data::{ContentId, Registries};

    use super::*;
    use crate::command::CampaignCommandKind;
    use crate::event::CampaignEvent;
    use crate::world::CampaignStart;

    pub(crate) const ROME: FactionId = FactionId(0);
    pub(crate) const GREECE: FactionId = FactionId(1);
    pub(crate) const PERSIA: FactionId = FactionId(2);
    pub(crate) const REBELS: FactionId = FactionId(3);

    pub(crate) fn id(text: &str) -> ContentId {
        ContentId::new(text).expect("a content id")
    }

    /// The flagship with the small campaign of `tests/mods/campaign_kinds`.
    pub(crate) fn regs() -> Arc<Registries> {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        Arc::clone(REGS.get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let roots = [root.join("game"), root.join("tests/mods/campaign_kinds")];
            Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test mod"))
        }))
    }

    pub(crate) fn world_of(map: &str, humans: &[&str]) -> CampaignWorld {
        let mut world = CampaignWorld::new(
            &CampaignStart {
                map: id(map),
                seed: 1,
                humans: humans.iter().map(|h| id(h)).collect(),
            },
            regs(),
        )
        .expect("the campaign starts");
        // The engine's factions give no orders here: one rule at a time.
        world.set_engine_idle(true);
        world
    }

    /// The flagship's campaign with Rome played.
    pub(crate) fn flagship() -> CampaignWorld {
        world_of("rome:mediterranean", &["rome:rome"])
    }

    pub(crate) fn province(w: &CampaignWorld, name: &str) -> ProvinceId {
        w.province_of(name).expect("a province of the map")
    }

    pub(crate) fn order(
        w: &mut CampaignWorld,
        kind: CampaignCommandKind,
    ) -> Result<Vec<CampaignEvent>, RejectReason> {
        let command = w.command(ROME, kind);
        w.apply(&command).map(|o| o.events).map_err(|r| r.reason)
    }

    pub(crate) fn end_turn(w: &mut CampaignWorld) -> Vec<CampaignEvent> {
        order(w, CampaignCommandKind::EndTurn).expect("the turn ends")
    }

    fn building(w: &CampaignWorld, name: &str) -> Handle<Building> {
        w.regs.buildings.lookup(&id(name)).expect("a building")
    }

    fn build(w: &mut CampaignWorld, at: &str, what: &str) -> Result<(), RejectReason> {
        let kind = CampaignCommandKind::Build {
            province: province(w, at),
            building: building(w, what),
        };
        order(w, kind).map(|_| ())
    }

    /// T5-033 (SIM-CAMP-022): a construction is called off in the turn it
    /// was ordered in, for all of its gold; after a TurnEnd it stands.
    #[test]
    fn a_construction_is_cancelled_in_its_own_turn_for_all_its_gold() {
        let mut w = flagship();
        let campania = province(&w, "campania");
        let at = usize::from(campania.0);
        let cancel = |w: &mut CampaignWorld, p| {
            order(w, CampaignCommandKind::CancelBuild { province: p }).map(|_| ())
        };
        w.factions[0].treasury = 2000;
        assert_eq!(cancel(&mut w, campania), Err(RejectReason::NothingToCancel));
        assert!(!w.can_cancel_construction(campania));
        assert_eq!(build(&mut w, "campania", "rome:farm_2"), Ok(()));
        assert_eq!(w.factions[0].treasury, 2000 - 700);
        assert!(w.can_cancel_construction(campania));
        // Not another faction's to call off.
        let foreign = w.command(
            GREECE,
            CampaignCommandKind::CancelBuild { province: campania },
        );
        assert!(w.apply(&foreign).is_err());
        assert_eq!(cancel(&mut w, campania), Ok(()));
        assert_eq!(w.factions[0].treasury, 2000);
        assert_eq!(w.provinces[at].construction, None);
        // The settlement is free for another order in the same turn.
        assert_eq!(build(&mut w, "campania", "rome:farm_2"), Ok(()));
        end_turn(&mut w);
        assert!(!w.can_cancel_construction(campania));
        assert_eq!(cancel(&mut w, campania), Err(RejectReason::NotThisTurn));
        assert_eq!(
            w.provinces[at].construction,
            Some((building(&w, "rome:farm_2"), 2))
        );
        // In debt nothing is built, yet what was ordered may be called off.
        let mut w = flagship();
        w.factions[0].treasury = 700;
        assert_eq!(build(&mut w, "campania", "rome:farm_2"), Ok(()));
        w.factions[0].treasury = -50;
        assert_eq!(cancel(&mut w, campania), Ok(()));
        assert_eq!(w.factions[0].treasury, 650);
    }

    #[test]
    fn a_rate_is_taken_to_the_millionth_and_a_product_is_floored_in_whole_numbers() {
        let s = S::from_f32_data;
        assert_eq!(parts(s(0.012)), 12_000);
        assert_eq!(parts(s(1.1)), 1_100_000);
        assert_eq!(parts(s(-0.005)), -5_000);
        assert_eq!(times(1_100_000, 1_200_000), 1_320_000);
        // 14000 × 0.012 is 168 exactly, and 34000 × 0.012 × 1.1 = 448.8.
        assert_eq!(scaled(14_000, parts(s(0.012))), 168);
        assert_eq!(scaled(34_000, times(12_000, 1_100_000)), 448);
        // A loss rounds down too: toward the greater loss.
        assert_eq!(scaled(1_001, -5_000), -6);
        assert_eq!(whole(2_500_000), 3);
        assert_eq!(whole(-400_000), 0);
    }

    /// T5-022's first criterion: the first turn of the flagship's start,
    /// summed by hand from its files. Every province is taxed at level 1
    /// (0.012 of its people); nobody trades (all are at peace); four
    /// regiments are within the ten whose upkeep does not grow.
    #[test]
    fn the_flagships_first_turn_pays_and_costs_what_the_hand_sums_say() {
        let mut w = flagship();
        // Rome. Tax: Latium 40000 → 480, Etruria 14000 → 168, Campania
        // 16000 → 192. Goods: wine 30, iron 40, grain 50. Upkeep: three
        // hastati at 60 and velites at 40. Maintenance: a barracks 20, a
        // farm 0.
        let rome = w.budget(ROME);
        assert_eq!((rome.tax, rome.goods), (840, 120));
        assert!(rome.trading.is_empty());
        assert_eq!((rome.upkeep, rome.maintenance), (220, 20));
        assert_eq!(rome.net(), 720);
        // Greece. Tax: Boeotia 12000 → 144, Attica 36000 → 432, the
        // Peloponnese 14000 → 168. Goods: 30, 40 + 40, 40. Upkeep: four
        // hoplites at 70. Maintenance: a barracks 20 and walls 20.
        let greece = w.budget(GREECE);
        assert_eq!((greece.tax, greece.goods), (744, 150));
        assert_eq!((greece.upkeep, greece.maintenance), (280, 40));
        assert_eq!(greece.net(), 574);
        // Persia. Tax: Lydia 34000 × 0.012 × 1.1 (its market) = 448.8 →
        // 448, Phrygia 12000 → 144, Cappadocia 11000 → 132. Goods: 50, 40,
        // 30 + 30. Upkeep: two cavalry at 120, two archers at 45.
        // Maintenance: a second barracks 40 and a market 10.
        let persia = w.budget(PERSIA);
        assert_eq!((persia.tax, persia.goods), (724, 150));
        assert_eq!((persia.upkeep, persia.maintenance), (330, 50));
        assert_eq!(persia.net(), 494);
        assert_eq!(w.budget(REBELS), Budget::default());

        let events = end_turn(&mut w);
        let gold: Vec<i64> = w.factions.iter().map(|f| f.treasury).collect();
        assert_eq!(gold, [2720, 2574, 2494, 0]);
        // People: 1 % a turn, 1.5 % with Campania's farm.
        let people = |name: &str| w.provinces[usize::from(province(&w, name).0)].population;
        assert_eq!(people("latium"), 40_400);
        assert_eq!(people("etruria"), 14_140);
        assert_eq!(people("campania"), 16_240);
        // Order: 20, less 10 for each regiment a tier-2 town lacks of its
        // two; Latium's four regiments cover its three; Attica has walls.
        let order = |name: &str| w.provinces[usize::from(province(&w, name).0)].public_order;
        assert_eq!(order("latium"), 20);
        assert_eq!(order("etruria"), 0);
        assert_eq!(order("attica"), 25);
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, CampaignEvent::RebellionSpawned { .. })),
            "nobody rebels at zero"
        );
    }

    /// T5-022's third criterion.
    #[test]
    fn a_faction_in_debt_recruits_and_builds_nothing() {
        let mut w = flagship();
        w.factions[0].treasury = -1;
        assert!(w.in_debt(ROME));
        assert_eq!(w.debt_morale_mod(ROME), -10);
        assert_eq!(
            build(&mut w, "etruria", "rome:farm_1"),
            Err(RejectReason::InDebt)
        );
        let recruit = CampaignCommandKind::Recruit {
            province: province(&w, "latium"),
            unit: w.regs.units.lookup(&id("rome:hastati")).unwrap(),
        };
        assert_eq!(order(&mut w, recruit), Err(RejectReason::InDebt));
        // At zero it is out of debt, and what it cannot pay for is refused
        // as that.
        w.factions[0].treasury = 0;
        assert_eq!(
            build(&mut w, "etruria", "rome:farm_1"),
            Err(RejectReason::CannotAfford)
        );
        assert_eq!(w.factions[0].treasury, 0);
    }

    #[test]
    fn a_building_is_paid_at_once_stands_after_its_turns_and_replaces_the_level_below() {
        let mut w = flagship();
        let campania = province(&w, "campania");
        let at = usize::from(campania.0);
        // Campania is a tier-2 town with the first farm: the second may be
        // built, the third not, and no first level of another chain twice.
        // (The test mod's own barracks, open to every culture, is left out.)
        let names = |w: &CampaignWorld| -> Vec<String> {
            w.buildable(campania)
                .iter()
                .map(|&b| w.regs.buildings.id_of(b).as_str().to_string())
                .filter(|name| name.starts_with("rome:"))
                .collect()
        };
        assert_eq!(
            names(&w),
            [
                "rome:barracks_1",
                "rome:farm_2",
                "rome:library_1",
                "rome:market_1",
                "rome:walls_1"
            ]
        );
        assert_eq!(
            build(&mut w, "campania", "rome:farm_3"),
            Err(RejectReason::CannotBuild)
        );
        assert_eq!(
            build(&mut w, "campania", "rome:farm_1"),
            Err(RejectReason::CannotBuild)
        );
        // Etruria has no farm: the second level waits for the first.
        assert_eq!(
            build(&mut w, "etruria", "rome:farm_2"),
            Err(RejectReason::CannotBuild)
        );
        assert_eq!(build(&mut w, "campania", "rome:farm_2"), Ok(()));
        assert_eq!(w.factions[0].treasury, 2000 - 700);
        assert_eq!(
            w.provinces[at].construction,
            Some((building(&w, "rome:farm_2"), 3))
        );
        assert!(names(&w).is_empty(), "one thing at a time");
        assert_eq!(
            build(&mut w, "campania", "rome:walls_1"),
            Err(RejectReason::AlreadyBuilding)
        );
        // Two TurnEnds pass with the first farm still working: no
        // maintenance yet (the first farm's is 0), growth 1.5 %.
        assert!(
            end_turn(&mut w)
                .iter()
                .all(|e| !matches!(e, CampaignEvent::BuildingCompleted { .. }))
        );
        assert_eq!(w.provinces[at].population, 16_240);
        end_turn(&mut w);
        assert_eq!(w.maintenance(ROME), 20);
        let done = end_turn(&mut w);
        assert!(done.contains(&CampaignEvent::BuildingCompleted {
            province: campania,
            building: id("rome:farm_2"),
        }));
        assert_eq!(
            w.provinces[at].buildings,
            [building(&w, "rome:farm_2")],
            "the second farm stands where the first stood"
        );
        assert_eq!(w.provinces[at].construction, None);
        // It costs its 10 from the next TurnEnd on.
        assert_eq!(w.maintenance(ROME), 30);
    }

    #[test]
    fn a_building_waits_for_its_technology_and_for_what_it_names() {
        let mut w = flagship();
        let latium = province(&w, "latium");
        let at = usize::from(latium.0);
        let walls = |n: u8| building(&w, &format!("rome:walls_{n}"));
        let (two, three) = (walls(2), walls(3));
        // The third walls are a technology's to unlock: with the second
        // standing in a tier-3 town they still wait for it.
        w.provinces[at].buildings.push(two);
        assert!(w.building_locked(ROME, three));
        assert!(!w.can_build(latium, three));
        let unlocks: Vec<_> = w
            .regs
            .technologies
            .iter()
            .filter(|(_, t)| {
                t.tree == w.regs.factions.get(w.factions[0].content).tech_tree
                    && t.effects.iter().any(|e| {
                        matches!(e, TechEffect::UnlockBuilding { building: Some(b), .. } if *b == three)
                    })
            })
            .map(|(h, _)| h)
            .collect();
        assert!(!unlocks.is_empty());
        w.factions[0].known.extend(unlocks);
        assert!(w.can_build(latium, three));
        // The test mod's second barracks names a technology outright.
        let mut small = world_of("ck:two_shores", &["rome:rome"]);
        let ostia = province(&small, "ostia");
        let second = building(&small, "ck:barracks_2");
        assert!(!small.can_build(ostia, second));
        let drill = small.regs.technologies.lookup(&id("ck:drill")).unwrap();
        small.factions[0].known.insert(drill);
        assert!(small.can_build(ostia, second));
    }

    #[test]
    fn a_captured_provinces_buildings_stand_and_work_for_the_new_owner() {
        let mut w = flagship();
        let lydia = province(&w, "lydia");
        let at = usize::from(lydia.0);
        let before = w.provinces[at].buildings.clone();
        w.provinces[at].construction = Some((building(&w, "rome:farm_1"), 2));
        w.provinces[at].unrest_turns = 2;
        let mut events = Vec::new();
        w.capture(lydia, ROME, &mut events);
        assert_eq!(w.provinces[at].buildings, before);
        assert_eq!(w.provinces[at].construction, None);
        assert_eq!(w.provinces[at].unrest_turns, 0);
        assert_eq!(w.provinces[at].captured_turn, Some(Turn(w.turn.0)));
        // Lydia's market now multiplies Rome's tax there, and its
        // buildings are Rome's to maintain.
        assert_eq!(w.province_income(lydia).tax, 448);
        assert_eq!(w.maintenance(ROME), 20 + 40 + 10);
        // The chain goes on where Rome could build the next level itself.
        assert!(w.can_build(lydia, building(&w, "rome:market_2")));
    }

    #[test]
    fn trade_pays_for_the_goods_the_other_has_and_one_lacks_while_a_route_is_open() {
        // The test mod: Rome (grain 40) and Greece (marble 60) trade
        // across the sea edge between Ostia and Delos.
        let w = world_of("ck:two_shores", &["rome:rome"]);
        assert_eq!(w.trade_income(ROME), [(GREECE, 15)]);
        assert_eq!(w.trade_income(GREECE), [(ROME, 10)]);

        // The flagship: every land road between Rome and Greece crosses
        // the rebels', which is open. Rome has wine, iron and grain;
        // Greece grain 30, marble 40, silver 40 and olive oil 40.
        let mut w = flagship();
        assert!(w.trade_income(ROME).is_empty(), "peace is no trade");
        w.relations.set_state(ROME, GREECE, Relation::Trade);
        assert!(w.trade_route(ROME, GREECE));
        assert_eq!(w.trade_income(ROME), [(GREECE, 30)]);
        assert_eq!(w.trade_income(GREECE), [(ROME, 17)]);
        assert_eq!(w.budget(ROME).net(), 720 + 30);
        // An alliance trades as well.
        w.relations.set_state(ROME, GREECE, Relation::Alliance);
        assert_eq!(w.trade_income(ROME), [(GREECE, 30)]);

        // The land between falls to Persia. At peace with both it is
        // open; at war with either partner it closes the route.
        for p in &mut w.provinces {
            if p.owner == REBELS {
                p.owner = PERSIA;
            }
        }
        assert!(w.trade_route(ROME, GREECE));
        w.relations.set_state(GREECE, PERSIA, Relation::War);
        assert!(!w.trade_route(ROME, GREECE));
        assert!(w.trade_income(ROME).is_empty());
        w.relations.set_state(GREECE, PERSIA, Relation::Peace);
        w.relations.set_state(ROME, PERSIA, Relation::War);
        assert!(!w.trade_route(GREECE, ROME));
    }

    #[test]
    fn upkeep_grows_with_every_regiment_above_the_free_count() {
        let mut w = flagship();
        // Twelve more hastati: sixteen regiments, six above the ten free.
        // (3 × 60 + 40 + 12 × 60) × (1 + 0.02 × 6) = 940 × 1.12 = 1052.8.
        let army = *w.armies.keys().next().unwrap();
        let unit = w.armies[&army].regiments[0].unit;
        for n in 0..12 {
            let regiment = crate::world::CampaignRegiment {
                id: 1000 + n,
                unit,
                count: 120,
                experience_points: 0,
            };
            w.armies.get_mut(&army).unwrap().regiments.push(regiment);
        }
        assert_eq!(w.upkeep(ROME), 1052);
        assert_eq!(w.upkeep(REBELS), 0, "the rebels pay for nothing");
    }

    #[test]
    fn people_grow_by_the_rate_of_their_tax_level_up_to_the_tiers_cap() {
        let mut w = flagship();
        let etruria = province(&w, "etruria");
        let at = usize::from(etruria.0);
        // 14000 at the low tax: 1 % + 0.5 %; at the high one: 1 % − 1 %.
        w.provinces[at].tax_level = 0;
        assert_eq!(w.growth(etruria), 210);
        w.provinces[at].tax_level = 2;
        assert_eq!(w.growth(etruria), 0);
        // A tier-2 town holds 50000.
        w.provinces[at].tax_level = 1;
        w.provinces[at].population = 49_900;
        assert_eq!(w.growth(etruria), 100);
        w.provinces[at].population = 60_000;
        assert_eq!(w.growth(etruria), -10_000);
    }
}
