//! The campaign hash (SIM-CAMP-052): everything the simulation keeps, in
//! ascending id. The map is content and is covered by the content hash.
//!
//! Content is hashed by handle, which is its place in a registry; the
//! registries of one content hash are in one order on every system.

use il_core::{Hashable, StateHash, StateHasher};

use crate::world::CampaignWorld;

fn write_len(h: &mut StateHasher, len: usize) {
    h.write_u32(len as u32);
}

fn write_option<T: Hashable>(h: &mut StateHasher, value: &Option<T>) {
    match value {
        None => h.write_u8(0),
        Some(v) => {
            h.write_u8(1);
            h.write(v);
        }
    }
}

impl CampaignWorld {
    /// The state hash. Taken at every `TurnEnd` and whenever asked.
    pub fn hash(&self) -> StateHash {
        let mut h = StateHasher::new();
        h.write_u64(self.seed);
        h.write(&self.turn);
        h.write(&self.phase);
        write_option(&mut h, &self.winner);

        write_len(&mut h, self.factions.len());
        for f in &self.factions {
            h.write(&f.content);
            h.write_u8(u8::from(f.human));
            h.write_u8(u8::from(f.rebels));
            h.write_i64(f.treasury);
            match &f.research {
                None => h.write_u8(0),
                Some((tech, points)) => {
                    h.write_u8(1);
                    h.write(tech);
                    h.write_u16(*points);
                }
            }
            write_len(&mut h, f.known.len());
            for tech in &f.known {
                h.write(tech);
            }
            h.write_u8(u8::from(f.destroyed));
            h.write_u32(f.next_seq);
            h.write_u8(u8::from(f.ended));
        }

        let r = &self.relations;
        for state in &r.state {
            h.write(state);
        }
        for attitude in &r.attitude {
            h.write(attitude);
        }
        for last in &r.last_war {
            write_option(&mut h, last);
        }
        for since in &r.war_since {
            write_option(&mut h, since);
        }
        for taken in &r.war_taken {
            h.write_u16(*taken);
        }
        write_len(&mut h, r.offers.len());
        for offer in &r.offers {
            h.write(&offer.from);
            h.write(&offer.to);
            h.write(&offer.action);
            h.write_i64(offer.gold);
            h.write(&offer.turn);
        }

        write_len(&mut h, self.provinces.len());
        for p in &self.provinces {
            h.write(&p.owner);
            h.write_u32(p.population);
            h.write_u8(p.tax_level);
            h.write_i32(i32::from(p.public_order));
            write_len(&mut h, p.buildings.len());
            for building in &p.buildings {
                h.write(building);
            }
            match &p.construction {
                None => h.write_u8(0),
                Some((building, turns)) => {
                    h.write_u8(1);
                    h.write(building);
                    h.write_u16(*turns);
                }
            }
            write_len(&mut h, p.recruiting.len());
            for (unit, turns) in &p.recruiting {
                h.write(unit);
                h.write_u16(*turns);
            }
            h.write_u8(p.unrest_turns);
            write_option(&mut h, &p.captured_turn);
        }

        write_len(&mut h, self.armies.len());
        for (id, army) in &self.armies {
            h.write(id);
            h.write(&army.faction);
            h.write(&army.province);
            write_len(&mut h, army.path.len());
            for step in &army.path {
                h.write(step);
            }
            write_option(&mut h, &army.came_from);
            h.write(&army.movement_left);
            h.write(&army.general.unit);
            h.write_u8(army.general.rank);
            h.write_u16(army.general.wins);
            write_len(&mut h, army.regiments.len());
            for regiment in &army.regiments {
                h.write_u32(regiment.id);
                h.write(&regiment.unit);
                h.write_u16(regiment.count);
                h.write_u32(regiment.experience_points);
            }
        }

        match &self.pending {
            None => h.write_u8(0),
            Some(battle) => {
                h.write_u8(1);
                h.write(&battle.id);
                h.write(&battle.attacker);
                h.write(&battle.province);
                h.write(&battle.defender);
                write_option(&mut h, &battle.defender_army);
                h.write_u8(u8::from(battle.garrison));
                for joined in [&battle.attackers, &battle.defenders] {
                    write_len(&mut h, joined.len());
                    for army in joined {
                        h.write(army);
                    }
                }
            }
        }
        h.write_u16(self.battles_this_turn);

        write_len(&mut h, self.diplomacy_queue.len());
        for order in &self.diplomacy_queue {
            h.write(&order.faction);
            h.write_u32(order.seq);
            h.write(&order.target);
            h.write(&order.action);
            h.write_i64(order.gold);
        }

        h.write_u8(u8::from(self.engine_idle));
        // What each faction chose at its last AiPhase.
        write_len(&mut h, self.ai_choices.len());
        for choices in &self.ai_choices {
            write_len(&mut h, choices.len());
            for c in choices {
                h.write(&c.channel);
                h.write_u16(c.action);
                h.write(&c.score);
                match c.subject {
                    crate::ai::AiSubject::None => h.write_u8(0),
                    crate::ai::AiSubject::Province(p) => {
                        h.write_u8(1);
                        h.write(&p);
                    }
                    crate::ai::AiSubject::Faction(f) => {
                        h.write_u8(2);
                        h.write(&f);
                    }
                    crate::ai::AiSubject::Army(a) => {
                        h.write_u8(3);
                        h.write(&a);
                    }
                }
            }
        }

        h.write_u16(self.next_army);
        h.write_u32(self.next_regiment);
        h.write(&self.rng.ai);
        h.write(&self.rng.events);
        h.finish()
    }
}
