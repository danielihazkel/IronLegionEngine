//! A battle on the campaign map: who meets whom, and the `BattleSetup`
//! the battle is fought from (SIM-CAMP-012, 013, 015, 044; T5-021).
//!
//! Nothing here is stored. A pending battle keeps the armies that fight
//! (`PendingBattle`), and the setup is made from them and the world each
//! time it is asked for: while a battle waits the campaign takes no other
//! command, so the same setup comes out every time.

use il_core::{
    ArmyId, BattleId, FactionId, PlayerId, ProvinceId, S, Scalar, Tick, V2, hash_draw_bits,
};
use il_data::{BuildingEffectKind, ContentId, Handle, MapDef, MapEdge, UnitCategory, UnitType};
use il_sim_battle::{
    BattleSetup, GeneralSetup, RegimentSetup, ReinforcementGroup, SOLDIER_CAP, SideSetup,
    VictoryRules, Weather,
};

use crate::world::{Army, CampaignRegiment, CampaignWorld, PendingBattle};

/// The first `RegimentSetup.id` of a garrison's regiments: above every id
/// a campaign regiment can have before the counter is spent, so a result
/// tells the two apart by the number alone.
pub const GARRISON_ID_BASE: u32 = 0xF000_0000;

/// The draws of one battle, each with a slot of its own in
/// `hash_draw_bits(campaign_seed, turn, battle_index, slot)`.
pub mod slot {
    /// The battle's own seed.
    pub const SEED: u32 = 0;
    pub const WEATHER: u32 = 1;
    pub const MAP: u32 = 2;
    /// The statistical resolver's roll (SIM-CAMP-045).
    pub const ROLL: u32 = 3;
    /// The statistical resolver's draw for the loser's general.
    pub const GENERAL: u32 = 4;
}

/// What an army finds in the province it stands in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Meeting {
    /// The faction that leads the defence.
    pub defender: FactionId,
    /// Its army, when one defends; the garrison alone otherwise.
    pub defender_army: Option<ArmyId>,
    /// The settlement's garrison fights.
    pub garrison: bool,
    /// Armies that join the attacker, in id order.
    pub attackers: Vec<ArmyId>,
    /// Armies that join the defender, in id order.
    pub defenders: Vec<ArmyId>,
}

impl Meeting {
    /// Nobody defends: a hostile province with no army and no garrison.
    pub fn undefended(&self) -> bool {
        self.defender_army.is_none() && !self.garrison
    }
}

fn soldiers(army: &Army) -> u32 {
    army.regiments.iter().map(|r| u32::from(r.count)).sum()
}

fn edge_direction(edge: MapEdge) -> V2 {
    match edge {
        MapEdge::North => V2::new(S::ZERO, S::ONE),
        MapEdge::South => V2::new(S::ZERO, -S::ONE),
        MapEdge::East => V2::new(S::ONE, S::ZERO),
        MapEdge::West => V2::new(-S::ONE, S::ZERO),
    }
}

impl CampaignWorld {
    /// The regiments of the garrison of a province: by its settlement's
    /// tier, plus the `garrison` effects of its buildings (SIM-CAMP-015).
    pub fn garrison_regiments(&self, province: ProvinceId) -> u16 {
        let state = &self.provinces()[usize::from(province.0)];
        let tier = self.map().provinces[usize::from(province.0)]
            .settlement
            .tier;
        let by_tier = usize::from(tier.clamp(1, 3)) - 1;
        let walls: S = state
            .buildings
            .iter()
            .filter_map(|b| {
                self.regs()
                    .buildings
                    .get(*b)
                    .effect(BuildingEffectKind::Garrison)
            })
            .fold(S::ZERO, |sum, v| sum + v);
        let walls = u16::try_from(walls.floor_i32().max(0)).unwrap_or(u16::MAX);
        u16::from(self.rules().garrison_per_tier[by_tier]).saturating_add(walls)
    }

    /// A faction's militia: the cheapest of its units that is no general,
    /// the lower Content ID on a tie.
    pub fn militia_unit(&self, faction: FactionId) -> Option<Handle<UnitType>> {
        let regs = self.regs();
        let content = self.factions()[usize::from(faction.0)].content;
        regs.factions
            .get(content)
            .units
            .iter()
            .copied()
            .filter(|u| regs.units.get(*u).category != UnitCategory::General)
            .min_by(|a, b| {
                let (ua, ub) = (regs.units.get(*a), regs.units.get(*b));
                ua.cost
                    .cmp(&ub.cost)
                    .then_with(|| regs.units.id_of(*a).cmp(regs.units.id_of(*b)))
            })
    }

    /// The unit a faction's captains ride as: the first of its units of
    /// category `general`.
    pub fn captain_unit(&self, faction: FactionId) -> Option<Handle<UnitType>> {
        let regs = self.regs();
        let content = self.factions()[usize::from(faction.0)].content;
        regs.factions
            .get(content)
            .units
            .iter()
            .copied()
            .find(|u| regs.units.get(*u).category == UnitCategory::General)
    }

    /// Whether the settlement of a province has a garrison to fight with:
    /// regiments by its tier and walls, and a militia unit to fill them.
    fn has_garrison(&self, province: ProvinceId) -> bool {
        let owner = self.provinces()[usize::from(province.0)].owner;
        self.garrison_regiments(province) > 0
            && self.militia_unit(owner).is_some()
            && self.captain_unit(owner).is_some()
    }

    /// SIM-CAMP-012: whom `army` meets where it stands. (a) an army hostile
    /// to it stands there, or (b) the province's owner is hostile to it.
    /// `None` when neither holds.
    pub(crate) fn meeting(&self, army: &Army) -> Option<Meeting> {
        let me = army.faction;
        let here = army.province;
        let owner = self.provinces()[usize::from(here.0)].owner;
        let relations = self.relations();
        let others: Vec<&Army> = self
            .armies()
            .filter(|a| a.province == here && a.id != army.id)
            .collect();
        let owner_hostile = relations.hostile(owner, me);
        let lead = if owner_hostile {
            // (b): the owner's side defends, an army of it or its allies
            // first.
            others
                .iter()
                .find(|a| relations.hostile(a.faction, me) && relations.friendly(a.faction, owner))
        } else {
            // (a) alone: whoever is hostile and stands there.
            others.iter().find(|a| relations.hostile(a.faction, me))
        };
        let defender = match lead {
            Some(lead) => lead.faction,
            None if owner_hostile => owner,
            None => return None,
        };
        let garrison =
            owner_hostile && relations.friendly(owner, defender) && self.has_garrison(here);

        // The battle's size: the two that meet, the garrison and a general
        // a side; then whoever joins, in id order, while the cap holds.
        let militia = if garrison {
            let size = self
                .militia_unit(owner)
                .map_or(0, |u| self.regs().units.get(u).regiment_size);
            u32::from(self.garrison_regiments(here)) * u32::from(size)
        } else {
            0
        };
        let mut total = soldiers(army) + lead.map_or(0, |a| soldiers(a)) + militia + 2;
        let (mut attackers, mut defenders) = (Vec::new(), Vec::new());
        for other in &others {
            if lead.is_some_and(|l| l.id == other.id) {
                continue;
            }
            let with_attacker =
                relations.friendly(other.faction, me) && relations.hostile(other.faction, defender);
            let with_defender =
                relations.hostile(other.faction, me) && relations.friendly(other.faction, defender);
            if !(with_attacker || with_defender) || total + soldiers(other) > SOLDIER_CAP {
                continue;
            }
            total += soldiers(other);
            if with_attacker {
                attackers.push(other.id);
            } else {
                defenders.push(other.id);
            }
        }
        Some(Meeting {
            defender,
            defender_army: lead.map(|a| a.id),
            garrison,
            attackers,
            defenders,
        })
    }

    /// The battle maps a province's battle may be fought on, by Content ID
    /// (SIM-CAMP-013): those tagged with its terrain that are no siege map
    /// and list a reinforcement edge for both zones.
    pub fn battle_map_candidates(&self, province: ProvinceId) -> Vec<Handle<MapDef>> {
        let regs = self.regs();
        let terrain = &self.map().provinces[usize::from(province.0)].terrain;
        let mut maps: Vec<Handle<MapDef>> = regs
            .maps
            .iter()
            .filter(|(_, m)| {
                m.campaign_terrain_tags.iter().any(|t| t == terrain)
                    && !m
                        .campaign_terrain_tags
                        .iter()
                        .any(|t| t.starts_with("settlement_tier_"))
                    && [0u8, 1]
                        .iter()
                        .all(|z| m.reinforcement_edges.iter().any(|e| e.side == *z))
            })
            .map(|(h, _)| h)
            .collect();
        maps.sort_by(|a, b| regs.maps.id_of(*a).cmp(regs.maps.id_of(*b)));
        maps
    }

    fn draw(&self, battle_index: u16, slot: u32) -> u32 {
        hash_draw_bits(
            self.seed(),
            Tick(self.turn().0),
            u32::from(battle_index),
            slot,
        )
    }

    /// The direction from the settlement of `here` to that of `from`.
    fn direction(&self, here: ProvinceId, from: Option<ProvinceId>) -> Option<V2> {
        let from = from?;
        let at = |p: ProvinceId| self.map().provinces[usize::from(p.0)].settlement.at;
        let d = (at(from) - at(here)).normalized_or_zero();
        (d != V2::ZERO).then_some(d)
    }

    /// SIM-CAMP-042: the level of a regiment with these experience points,
    /// `min(9, floor(points / exp_per_level))`.
    pub fn level(&self, experience_points: u32) -> u8 {
        (experience_points / self.rules().exp_per_level.max(1)).min(9) as u8
    }

    fn regiment_setup(&self, regiment: &CampaignRegiment, faction: FactionId) -> RegimentSetup {
        RegimentSetup {
            experience: Some(self.level(regiment.experience_points)),
            morale_mod: self.morale_mod(faction),
            ..RegimentSetup::single(
                regiment.id,
                self.regs().units.id_of(regiment.unit).clone(),
                regiment.count,
            )
        }
    }

    /// SIM-CAMP-021: the regiments of a faction in debt start a battle
    /// lower by `campaign.debt_morale`.
    pub fn debt_morale_mod(&self, faction: FactionId) -> i16 {
        if self.factions()[usize::from(faction.0)].treasury < 0 {
            -self.rules().debt_morale
        } else {
            0
        }
    }

    /// SIM-CAMP-022: the `battle_morale` of the buildings standing in the
    /// provinces a faction holds, summed and rounded to the nearest whole. A
    /// captured building works for its new holder.
    pub fn building_morale_mod(&self, faction: FactionId) -> i16 {
        let sum: i128 = self
            .provinces()
            .iter()
            .filter(|p| p.owner == faction)
            .map(|p| self.building_sum(p.id, BuildingEffectKind::BattleMorale))
            .sum();
        crate::economy::whole(sum).clamp(-1000, 1000) as i16
    }

    /// What a faction's regiments carry into a battle on top of their
    /// own morale: the debt's cost, its technologies' `morale` and its
    /// buildings' `battle_morale` (SIM-CAMP-021, 040, 022).
    pub fn morale_mod(&self, faction: FactionId) -> i16 {
        let learnt = crate::economy::whole(self.tech_sum(faction, il_data::FactionStat::Morale));
        self.debt_morale_mod(faction)
            .saturating_add(learnt.clamp(-1000, 1000) as i16)
            .saturating_add(self.building_morale_mod(faction))
    }

    fn army_regiments(&self, army: &Army) -> Vec<RegimentSetup> {
        army.regiments
            .iter()
            .map(|r| self.regiment_setup(r, army.faction))
            .collect()
    }

    /// The garrison's regiments, numbered from [`GARRISON_ID_BASE`].
    fn garrison_setup(&self, province: ProvinceId) -> Vec<RegimentSetup> {
        let owner = self.provinces()[usize::from(province.0)].owner;
        let Some(militia) = self.militia_unit(owner) else {
            return Vec::new();
        };
        let unit = self.regs().units.get(militia);
        (0..self.garrison_regiments(province))
            .map(|i| RegimentSetup {
                experience: Some(0),
                morale_mod: self.morale_mod(owner),
                ..RegimentSetup::single(
                    GARRISON_ID_BASE + u32::from(i),
                    self.regs().units.id_of(militia).clone(),
                    unit.regiment_size,
                )
            })
            .collect()
    }

    /// SIM-CAMP-044: the weather of a battle on `map`, from the season's
    /// weights with the kinds the map does not allow left out; clear when
    /// nothing is left.
    fn battle_weather(&self, map: &MapDef, battle_index: u16) -> Weather {
        let (season, _) = self.season_and_year();
        let Some(weights) = self
            .rules()
            .weather_by_season
            .get(usize::from(season))
            .or_else(|| self.rules().weather_by_season.last())
        else {
            return Weather::Clear;
        };
        let allowed = |name: &str| map.weather_allowed.iter().any(|w| w == name);
        let kinds = [
            (Weather::Clear, "clear", weights.clear),
            (Weather::Rain, "rain", weights.rain),
            (Weather::Fog, "fog", weights.fog),
        ];
        let weight = |name: &str, w: u16| if allowed(name) { u32::from(w) } else { 0 };
        let total: u32 = kinds.iter().map(|(_, name, w)| weight(name, *w)).sum();
        if total == 0 {
            return Weather::Clear;
        }
        let mut left = self.draw(battle_index, slot::WEATHER) % total;
        for (kind, name, w) in kinds {
            let w = weight(name, w);
            if left < w {
                return kind;
            }
            left -= w;
        }
        Weather::Clear
    }

    /// The `BattleSetup` of a battle the turn waits for (SIM-CAMP-044).
    /// Side 0 is the attacker and side 1 the defender; the player of side
    /// `i` is `PlayerId(i)`, and [`CampaignWorld::battle_players`] says
    /// which of the two a person or an agent plays.
    pub fn battle_setup(&self, battle: &PendingBattle) -> BattleSetup {
        let regs = self.regs();
        let rules = self.rules();
        let here = battle.province;
        let index = battle.id.index();
        let attacker = self.army(battle.attacker).expect("the attacker waits");

        let candidates = self.battle_map_candidates(here);
        let pick = self.draw(index, slot::MAP) as usize % candidates.len().max(1);
        let map_handle = *candidates
            .get(pick)
            .expect("a campaign map is loaded only with a battle map for every terrain");
        let map = regs.maps.get(map_handle);

        // Zones: the attacker in the one that lies the way it came.
        let centre = V2::new(map.size.w * S::HALF, map.size.h * S::HALF);
        let zone_direction = |zone: u8| {
            map.deployment
                .iter()
                .find(|d| d.side == zone)
                .map(|d| {
                    let n = S::from_i32(d.polygon.len().max(1) as i32);
                    let sum = d.polygon.iter().fold(V2::ZERO, |a, p| a + *p);
                    (V2::new(sum.x / n, sum.y / n) - centre).normalized_or_zero()
                })
                .unwrap_or(V2::ZERO)
        };
        let came = self.direction(here, attacker.came_from);
        let attacker_zone = match came {
            Some(d) if zone_direction(1).dot(d) > zone_direction(0).dot(d) => 1u8,
            _ => 0u8,
        };
        let defender_zone = 1 - attacker_zone;
        // An army that joins enters by its zone's edge nearest the way it
        // came; the first listed when it has stood there since it was made.
        let entry = |zone: u8, army: &Army| {
            let listed = map.reinforcement_edges.iter().filter(|e| e.side == zone);
            let first = listed.clone().next().map(|e| e.edge);
            let Some(d) = self.direction(here, army.came_from) else {
                return first;
            };
            let mut best: Option<(MapEdge, S)> = None;
            for e in listed {
                let along = edge_direction(e.edge).dot(d);
                if best.is_none_or(|(_, b)| along > b) {
                    best = Some((e.edge, along));
                }
            }
            best.map(|(e, _)| e).or(first)
        };
        let groups = |zone: u8, armies: &[ArmyId]| -> Vec<ReinforcementGroup> {
            armies
                .iter()
                .filter_map(|id| self.army(*id))
                .filter_map(|army| {
                    Some(ReinforcementGroup {
                        arrival_tick: rules.reinforce_delay_ticks,
                        edge: entry(zone, army)?,
                        regiments: self.army_regiments(army),
                    })
                })
                .collect()
        };
        let general_of = |army: &Army| GeneralSetup {
            unit_type: regs.units.id_of(army.general.unit).clone(),
            rank: army.general.rank,
            name_key: army.general.name_key.clone().unwrap_or_default(),
            bodyguard: None,
        };
        let faction_id = |f: FactionId| -> ContentId { self.faction_content(f).clone() };

        let attacker_side = SideSetup {
            faction: faction_id(attacker.faction),
            player: PlayerId(0),
            deployment_zone: attacker_zone,
            general: general_of(attacker),
            regiments: self.army_regiments(attacker),
            reinforcements: groups(attacker_zone, &battle.attackers),
            ai_profile: None,
        };

        let lead = battle.defender_army.and_then(|id| self.army(id));
        let mut regiments = lead.map_or_else(Vec::new, |a| self.army_regiments(a));
        if battle.garrison {
            regiments.extend(self.garrison_setup(here));
        }
        let owner = self.provinces()[usize::from(here.0)].owner;
        let general = match lead {
            Some(army) => general_of(army),
            // SIM-CAMP-015: the garrison alone, under a captain.
            None => GeneralSetup {
                unit_type: self
                    .captain_unit(owner)
                    .map(|u| regs.units.id_of(u).clone())
                    .expect("a garrison fights only with a captain's unit"),
                rank: 0,
                name_key: String::new(),
                bodyguard: None,
            },
        };
        let defender_side = SideSetup {
            faction: faction_id(battle.defender),
            player: PlayerId(1),
            deployment_zone: defender_zone,
            general,
            regiments,
            reinforcements: groups(defender_zone, &battle.defenders),
            ai_profile: None,
        };

        BattleSetup {
            map_id: regs.maps.id_of(map_handle).clone(),
            seed: u64::from(self.draw(index, slot::SEED)),
            weather: self.battle_weather(map, index),
            time_of_day: 12,
            time_limit_ticks: rules.battle_time_limit,
            reveal_deployment: false,
            sides: vec![attacker_side, defender_side],
            victory: VictoryRules {
                timeout_winner: Some(1),
            },
        }
    }

    /// The setup of the battle the turn waits for, if one waits.
    pub fn pending_setup(&self) -> Option<BattleSetup> {
        self.pending().map(|battle| self.battle_setup(battle))
    }

    /// The battle `army` would fight if it marched into `province` from
    /// where it stands and were at war with whoever holds it (T5-032): the
    /// setup the turn would stop with, as battle 0 of this turn. `None`
    /// when the army or the province does not exist, the province is its
    /// own faction's or an ally's, or nothing would defend it. The world
    /// is not changed; the tools and the tests ask this.
    pub fn battle_at(&self, army: ArmyId, province: ProvinceId) -> Option<BattleSetup> {
        let me = self.army(army)?.faction;
        let owner = self.provinces().get(usize::from(province.0))?.owner;
        if self.relations().friendly(owner, me) {
            return None;
        }
        let mut world = self.clone();
        world.relations.set_state(me, owner, crate::Relation::War);
        let moved = world.armies.get_mut(&army)?;
        if moved.province != province {
            moved.came_from = Some(moved.province);
            moved.province = province;
        }
        let moved = moved.clone();
        let meeting = world.meeting(&moved)?;
        if meeting.undefended() {
            return None;
        }
        let battle = PendingBattle {
            id: BattleId::new(world.turn().0, 0),
            attacker: army,
            province,
            defender: meeting.defender,
            defender_army: meeting.defender_army,
            garrison: meeting.garrison,
            attackers: meeting.attackers,
            defenders: meeting.defenders,
        };
        Some(world.battle_setup(&battle))
    }

    /// Whether a person or an agent plays the attacker's and the
    /// defender's leading faction: the players 0 and 1 of the setup.
    pub fn battle_players(&self, battle: &PendingBattle) -> [bool; 2] {
        let human = |f: FactionId| self.factions()[usize::from(f.0)].human;
        let attacker = self.army(battle.attacker).is_some_and(|a| human(a.faction));
        [attacker, human(battle.defender)]
    }
}

/// The cases that need a state no order reaches yet: relations are set by
/// hand, which only the crate can do until diplomacy is built (T5-024).
/// The map is `cm:marches` of `tests/mods/campaign_marches` (see
/// `tests/movement.rs`).
#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use il_core::{ArmyId, FactionId, ProvinceId, S, Scalar};
    use il_data::{ContentId, Registries};
    use il_sim_battle::BattleWorld;

    use super::GARRISON_ID_BASE;
    use crate::command::{CampaignCommandKind, RejectReason};
    use crate::event::CampaignEvent;
    use crate::phase::Waiting;
    use crate::world::{CampaignStart, CampaignWorld, Relation};

    const ROME: FactionId = FactionId(0);
    const GREECE: FactionId = FactionId(1);
    const PERSIA: FactionId = FactionId(2);
    const REBELS: FactionId = FactionId(3);
    const VIA: ProvinceId = ProvinceId(1);
    const CAMPUS: ProvinceId = ProvinceId(2);
    const RIPA: ProvinceId = ProvinceId(4);
    const POLIS: ProvinceId = ProvinceId(5);
    const SATRAP: ProvinceId = ProvinceId(6);

    fn regs() -> Arc<Registries> {
        static REGS: OnceLock<Arc<Registries>> = OnceLock::new();
        Arc::clone(REGS.get_or_init(|| {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
            let roots = [root.join("game"), root.join("tests/mods/campaign_marches")];
            Arc::new(il_data::load_roots(&roots).expect("the flagship loads with the test maps"))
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

    fn place(w: &mut CampaignWorld, army: u16, province: ProvinceId) {
        w.armies.get_mut(&ArmyId(army)).expect("the army").province = province;
    }

    fn walk(w: &mut CampaignWorld, army: u16, path: &[ProvinceId]) {
        w.armies.get_mut(&ArmyId(army)).expect("the army").path = path.to_vec();
    }

    #[test]
    fn an_army_met_in_a_friendly_province_is_fought_without_the_garrison() {
        // A Greek army stands in Rome's campus beside Rome's army 1; army 0
        // marches in from roma.
        let mut w = marches(&["rome:rome"]);
        place(&mut w, 3, CAMPUS);
        place(&mut w, 1, CAMPUS);
        walk(&mut w, 0, &[VIA, CAMPUS]);
        let out = w.end_turn();
        let pending = w.pending().expect("army 0 met the Greeks").clone();
        assert_eq!(out.waiting, Waiting::Battle(pending.id));
        assert_eq!(
            (pending.attacker, pending.defender, pending.defender_army),
            (ArmyId(0), GREECE, Some(ArmyId(3)))
        );
        assert!(!pending.garrison, "Rome's own town does not fight Rome");
        assert_eq!(pending.attackers, [ArmyId(1)]);
        assert!(pending.defenders.is_empty());
        let setup = w.battle_setup(&pending);
        assert_eq!(setup.sides[0].reinforcements.len(), 1);
        assert!(
            setup.sides[1]
                .regiments
                .iter()
                .all(|r| r.id < GARRISON_ID_BASE)
        );
        BattleWorld::new(&setup, regs()).expect("the setup is a battle");
    }

    #[test]
    fn an_army_that_is_not_at_war_with_the_attacker_or_not_with_the_defender_stands_aside() {
        // Persia's army stands in ripa with the Greeks. At war with Rome and
        // allied to Greece it joins the defence.
        let assault = |prepare: &dyn Fn(&mut CampaignWorld)| {
            let mut w = marches(&["rome:rome"]);
            place(&mut w, 5, RIPA);
            prepare(&mut w);
            walk(&mut w, 2, &[RIPA]);
            w.end_turn();
            w.pending()
                .expect("army 2 met the Greeks")
                .defenders
                .clone()
        };
        assert_eq!(assault(&|_| {}), [ArmyId(4), ArmyId(5)]);
        // At peace with Rome it does not fight Rome.
        assert_eq!(
            assault(&|w| w.relations.set_state(ROME, PERSIA, Relation::Peace)),
            [ArmyId(4)]
        );
        // At war with both sides it is nobody's friend.
        assert_eq!(
            assault(&|w| w.relations.set_state(GREECE, PERSIA, Relation::War)),
            [ArmyId(4)]
        );
    }

    #[test]
    fn a_province_of_a_faction_at_peace_is_closed() {
        let mut w = marches(&["rome:rome"]);
        w.relations.set_state(ROME, PERSIA, Relation::Peace);
        assert!(w.may_enter(ROME, POLIS) && !w.may_enter(ROME, SATRAP));
        assert_eq!(w.route(ArmyId(0), SATRAP), None, "no way leads into it");
        let command = w.command(
            ROME,
            CampaignCommandKind::MoveArmy {
                army: ArmyId(0),
                path: vec![POLIS, SATRAP],
            },
        );
        assert_eq!(
            w.apply(&command).expect_err("closed").reason,
            RejectReason::PathClosed
        );

        // A path that a treaty closes after it was ordered ends before the
        // closed province.
        let mut w = marches(&[]);
        walk(&mut w, 5, &[POLIS, RIPA]);
        w.relations.set_state(GREECE, PERSIA, Relation::Peace);
        w.end_turn();
        let persian = w.army(ArmyId(5)).expect("the army");
        assert_eq!((persian.province, persian.path.len()), (SATRAP, 0));
    }

    #[test]
    fn a_rebel_army_attacks_the_province_it_stands_in() {
        let mut w = marches(&["persia:persia"]);
        w.armies.get_mut(&ArmyId(5)).expect("the army").faction = REBELS;
        let out = w.end_turn();
        let pending = w.pending().expect("the rebels assault satrap").clone();
        assert_eq!(out.waiting, Waiting::Battle(pending.id));
        assert_eq!(
            (pending.attacker, pending.province, pending.defender),
            (ArmyId(5), SATRAP, PERSIA)
        );
        assert!(pending.garrison && pending.defender_army.is_none());
        // The garrison alone, under a captain of Persia's.
        let setup = w.battle_setup(&pending);
        let town = &setup.sides[1];
        assert_eq!(town.general.unit_type.as_str(), "persia:general");
        assert_eq!(town.general.rank, 0);
        assert_eq!(town.regiments.len(), 1);
        assert_eq!(town.regiments[0].id, GARRISON_ID_BASE);
        BattleWorld::new(&setup, regs()).expect("the setup is a battle");
    }

    #[test]
    fn a_regiment_carries_its_level_and_its_factions_debt_into_the_battle() {
        let mut w = marches(&["rome:rome"]);
        w.factions[usize::from(ROME.0)].treasury = -1;
        let per_level = w.rules().exp_per_level;
        w.armies.get_mut(&ArmyId(2)).expect("the army").regiments[1].experience_points =
            2 * per_level + 1;
        walk(&mut w, 2, &[RIPA]);
        w.end_turn();
        let setup = w.pending_setup().expect("a battle waits");
        let debt = -w.rules().debt_morale;
        assert_eq!(debt, -10);
        let own: Vec<(Option<u8>, i16)> = setup.sides[0]
            .regiments
            .iter()
            .map(|r| (r.experience, r.morale_mod))
            .collect();
        assert_eq!(own, [(Some(0), debt), (Some(2), debt)]);
        assert!(setup.sides[1].regiments.iter().all(|r| r.morale_mod == 0));
    }

    /// T5-072 (SIM-CAMP-022): a holy place. The `battle_morale` of a
    /// building rides into battle with every regiment of the faction that
    /// holds its province, an army's and a garrison's, beside the debt's
    /// term; when the province falls it is the new holder's.
    #[test]
    fn a_holy_place_gives_morale_to_the_regiments_of_whoever_holds_its_province() {
        use crate::economy::tests::{flagship, id, province};
        let mut w = flagship();
        let (rome, greece) = (FactionId(0), FactionId(1));
        let latium = province(&w, "latium");
        assert_eq!(w.provinces[usize::from(latium.0)].owner, rome);
        assert_eq!((w.morale_mod(rome), w.morale_mod(greece)), (0, 0));

        let shrine = w
            .regs
            .buildings
            .lookup(&id("ck:shrine"))
            .expect("the shrine");
        w.provinces[usize::from(latium.0)].buildings.push(shrine);
        assert_eq!(w.building_morale_mod(rome), 8);
        assert_eq!((w.morale_mod(rome), w.morale_mod(greece)), (8, 0));

        // Every regiment of the holder: each of its armies, wherever it
        // stands, and the garrison of each of its towns.
        let armies: Vec<crate::Army> = w.armies().filter(|a| a.faction == rome).cloned().collect();
        assert!(!armies.is_empty());
        for army in &armies {
            let regiments = w.army_regiments(army);
            assert!(!regiments.is_empty() && regiments.iter().all(|r| r.morale_mod == 8));
        }
        let garrison = w.garrison_setup(latium);
        assert!(!garrison.is_empty() && garrison.iter().all(|r| r.morale_mod == 8));
        let other = w
            .armies()
            .find(|a| a.faction == greece)
            .expect("a Greek army")
            .clone();
        assert!(w.army_regiments(&other).iter().all(|r| r.morale_mod == 0));

        // Beside the debt (SIM-CAMP-021), not in its place.
        w.factions[usize::from(rome.0)].treasury = -1;
        assert_eq!(w.morale_mod(rome), 8 - w.rules().debt_morale);
        w.factions[usize::from(rome.0)].treasury = 0;

        // Two of them add up.
        w.provinces[usize::from(latium.0)].buildings.push(shrine);
        assert_eq!(w.morale_mod(rome), 16);
        w.provinces[usize::from(latium.0)].buildings.pop();

        // The province falls: the building stands for its new holder.
        let mut events = Vec::new();
        w.capture(latium, greece, &mut events);
        assert_eq!((w.morale_mod(rome), w.morale_mod(greece)), (0, 8));
        assert!(w.garrison_setup(latium).iter().all(|r| r.morale_mod == 8));
        assert!(w.army_regiments(&other).iter().all(|r| r.morale_mod == 8));
    }

    #[test]
    fn a_captured_province_changes_hands_and_drops_what_was_under_way() {
        let mut w = marches(&[]);
        let unit = w.armies[&ArmyId(3)].regiments[0].unit;
        let town = &mut w.provinces[usize::from(RIPA.0)];
        town.tax_level = 2;
        town.recruiting.push((unit, 2));
        let mut events = Vec::new();
        w.capture(RIPA, ROME, &mut events);
        let town = &w.provinces[usize::from(RIPA.0)];
        assert_eq!(
            (town.owner, town.tax_level),
            (ROME, w.rules().tax_default_level)
        );
        assert!(town.recruiting.is_empty() && town.construction.is_none());
        assert_eq!(town.captured_turn, Some(w.turn));
        assert_eq!(
            events,
            [CampaignEvent::ProvinceCaptured {
                province: RIPA,
                by: ROME,
                from: GREECE,
            }]
        );
        let _ = S::ZERO;
    }
}
