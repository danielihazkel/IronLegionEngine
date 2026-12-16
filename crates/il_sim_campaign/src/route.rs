//! Where an army may walk and what it costs (SIM-CAMP-011, T5-021).
//!
//! The campaign map is a graph of provinces, at most a few hundred, so a
//! path is found by a plain scan with no heap: the settled node is the one
//! of least cost, the lower province id on a tie, and a neighbour is
//! relaxed only by a strictly lower cost. The same map, army and relations
//! give the same path on every system.

use il_core::{ArmyId, FactionId, ProvinceId, S, Scalar};
use il_data::{CampaignEdge, CampaignEdgeKind};

use crate::command::RejectReason;
use crate::world::{Army, CampaignWorld};

/// A path as the tools show it: how many of its steps the army's points
/// cover in the turn at hand, and the turns the whole of it takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct March {
    /// Steps crossed when this turn is resolved, if nothing stops it.
    pub reach: u16,
    /// 1 when it arrives as this turn is resolved; 0 for no path.
    pub turns: u16,
}

impl CampaignWorld {
    /// The points an army has at the start of a turn: `base_movement`
    /// times the least `campaign_speed_mult` among its regiments' units,
    /// times the `movement` of its faction's technologies (SIM-CAMP-040).
    pub fn movement_points(&self, army: &Army) -> S {
        let slowest = army
            .regiments
            .iter()
            .map(|r| self.regs().units.get(r.unit).campaign_speed_mult)
            .fold(None, |least: Option<S>, m| match least {
                Some(l) if l <= m => Some(l),
                _ => Some(m),
            })
            .unwrap_or(S::ONE);
        let mut points = self.rules().base_movement * slowest;
        for &tech in &self.factions()[usize::from(army.faction.0)].known {
            for effect in &self.regs().technologies.get(tech).effects {
                if let il_data::TechEffect::Modifier {
                    stat: il_data::FactionStat::Movement,
                    value,
                } = effect
                {
                    points = points * *value;
                }
            }
        }
        points
    }

    /// The edge from `from` to `to`, if the two are neighbours.
    pub fn edge(&self, from: ProvinceId, to: ProvinceId) -> Option<&CampaignEdge> {
        self.map()
            .provinces
            .get(usize::from(from.0))?
            .neighbours
            .iter()
            .find(|e| e.to == to.0)
    }

    /// What crossing an edge costs: its `cost` times the multiplier of its
    /// kind and, on land without a road, `no_road_mult`. A sea edge costs
    /// what the map says and no more (decision of 2026-12-15).
    pub fn edge_cost(&self, edge: &CampaignEdge) -> S {
        let rules = self.rules();
        let road = if edge.road {
            S::ONE
        } else {
            rules.no_road_mult
        };
        match edge.kind {
            CampaignEdgeKind::Sea => edge.cost,
            CampaignEdgeKind::Land => edge.cost * road,
            CampaignEdgeKind::RiverCrossing => edge.cost * rules.river_crossing_mult * road,
            CampaignEdgeKind::MountainPass => edge.cost * rules.mountain_pass_mult * road,
        }
    }

    /// An army of `faction` may enter a province that is friendly to it
    /// (its own or an ally's) or whose owner it is at war with, and no
    /// other.
    pub fn may_enter(&self, faction: FactionId, province: ProvinceId) -> bool {
        let owner = self.provinces()[usize::from(province.0)].owner;
        self.relations().friendly(owner, faction) || self.relations().hostile(owner, faction)
    }

    /// `MoveArmy`'s own check: every step is a province of the map next to
    /// the one before, the first next to the army's own, and each may be
    /// entered. An empty path is a halt and always passes.
    pub(crate) fn check_path(&self, army: &Army, path: &[ProvinceId]) -> Result<(), RejectReason> {
        let mut at = army.province;
        for step in path {
            if usize::from(step.0) >= self.provinces().len() {
                return Err(RejectReason::UnknownProvince);
            }
            if self.edge(at, *step).is_none() {
                return Err(RejectReason::PathNotConnected);
            }
            if !self.may_enter(army.faction, *step) {
                return Err(RejectReason::PathClosed);
            }
            at = *step;
        }
        Ok(())
    }

    /// The cheapest path of an army to a province over what it may enter
    /// today, its own province left out; empty when it stands there, and
    /// `None` when there is no way. A hostile province on the way is where
    /// the walk will stop for a battle, so the path may run through one.
    pub fn route(&self, army: ArmyId, to: ProvinceId) -> Option<Vec<ProvinceId>> {
        let army = self.army(army)?;
        if usize::from(to.0) >= self.provinces().len() {
            return None;
        }
        let start = usize::from(army.province.0);
        let (cost, before) = self.costs_from(army.faction, army.province, Some(to));
        cost[usize::from(to.0)]?;
        let mut path = Vec::new();
        let mut at = to.0;
        while usize::from(at) != start {
            path.push(ProvinceId(at));
            at = before[usize::from(at)]?;
        }
        path.reverse();
        Some(path)
    }

    /// The least cost from `from` to every province an army of `faction`
    /// can reach over what it may enter, and for each the province before
    /// it on that way. With `until` the scan ends once that province is
    /// settled. The unsettled province of least cost is settled next, the
    /// lower id of two as near, and a neighbour is taken only by a
    /// strictly lower cost.
    pub(crate) fn costs_from(
        &self,
        faction: FactionId,
        from: ProvinceId,
        until: Option<ProvinceId>,
    ) -> (Vec<Option<S>>, Vec<Option<u16>>) {
        let n = self.provinces().len();
        let mut cost: Vec<Option<S>> = vec![None; n];
        let mut before: Vec<Option<u16>> = vec![None; n];
        let mut settled = vec![false; n];
        if let Some(start) = cost.get_mut(usize::from(from.0)) {
            *start = Some(S::ZERO);
        }
        loop {
            let mut next: Option<(usize, S)> = None;
            for (i, c) in cost.iter().enumerate() {
                let Some(c) = c else { continue };
                if !settled[i] && next.is_none_or(|(_, least)| *c < least) {
                    next = Some((i, *c));
                }
            }
            let Some((at, so_far)) = next else { break };
            if until.is_some_and(|u| usize::from(u.0) == at) {
                break;
            }
            settled[at] = true;
            for edge in &self.map().provinces[at].neighbours {
                let other = usize::from(edge.to);
                if settled[other] || !self.may_enter(faction, ProvinceId(edge.to)) {
                    continue;
                }
                let through = so_far + self.edge_cost(edge);
                if cost[other].is_none_or(|known| through < known) {
                    cost[other] = Some(through);
                    before[other] = Some(at as u16);
                }
            }
        }
        (cost, before)
    }

    /// How far `path` takes the army in the turn at hand and how many
    /// turns all of it takes, by the points alone: an edge is crossed when
    /// the points cover it or none were spent this turn (SIM-CAMP-011). A
    /// battle on the way, which ends a move, is not foreseen here.
    pub fn march(&self, army: &Army, path: &[ProvinceId]) -> March {
        let full = self.movement_points(army);
        let mut left = army.movement_left;
        let mut fresh = true;
        let mut at = army.province;
        let (mut reach, mut turns) = (0u16, 0u16);
        for (i, step) in path.iter().enumerate() {
            let Some(edge) = self.edge(at, *step) else {
                break;
            };
            let cost = self.edge_cost(edge);
            if turns == 0 {
                turns = 1;
            }
            if !(left >= cost || fresh) {
                turns += 1;
                left = full;
            }
            left = if left > cost { left - cost } else { S::ZERO };
            fresh = false;
            if turns == 1 {
                reach = (i + 1) as u16;
            }
            at = *step;
        }
        March { reach, turns }
    }
}
