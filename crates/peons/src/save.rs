//! The peons crate's save section: everyone who walks, with their minds,
//! routes and employment; the claims on lines, seats, uses and posts; what
//! is going on in rooms (meals on order, groups, the day's counts); the
//! payroll, the serial counter and both random sources.
//!
//! The published roster is kept too: the economy reads it between ticks.

use std::collections::{BTreeMap, HashMap, VecDeque};

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section, get, put, rng_from, rng_state};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::peons::{Occupying, Peon, PeonMotion, PeonStatus, StaffMember, StaffRoster};
use protocol::rooms::RoomId;
use protocol::save::Ent;
use serde::{Deserialize, Serialize};

use crate::life::{GroupChoice, LifeStats, Order, RoomLife, Server};
use crate::staff::{Payroll, Staff, StaffRng};
use crate::{Brain, Claims, PeonRng, PeonSerials, Walker};

#[derive(Serialize, Deserialize)]
struct SavedPeon {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    peon: Peon,
    motion: PeonMotion,
    status: PeonStatus,
    brain: Option<Brain>,
    walker: Option<Walker>,
    occupying: Option<Occupying>,
    staff: Option<Staff>,
    member: Option<StaffMember>,
}

/// [`Claims`] with its entity keys written out.
#[derive(Serialize, Deserialize, Default)]
struct SavedClaims {
    queues: Vec<(Ent, Vec<Ent>)>,
    seats: Vec<(Ent, usize, Ent)>,
    uses: Vec<(Ent, Ent)>,
    posts: Vec<(Ent, Ent)>,
}

/// [`RoomLife`] with its entity keys written out. The per-tick picture is
/// kept too: it is rebuilt at the start of each tick, but read in between.
#[derive(Serialize, Deserialize, Default)]
struct SavedLife {
    counters: Vec<(Ent, Server)>,
    cookers: Vec<(Ent, Ent)>,
    #[serde(default)]
    operated: Vec<(Ent, Ent)>,
    duty: Vec<(RoomId, crate::life::Duty)>,
    occupancy: Vec<(RoomId, [u16; protocol::peons::Need::COUNT])>,
    waiting: Vec<(Ent, Ent)>,
    heading: Vec<(Ent, u16)>,
    kitchens: BTreeMap<RoomId, VecDeque<Order>>,
    next_order: u64,
    groups: Vec<(u32, GroupChoice)>,
    next_group: u32,
    reported: BTreeMap<RoomId, u8>,
    stats: LifeStats,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PeonsSection {
    peons: Vec<SavedPeon>,
    claims: SavedClaims,
    life: SavedLife,
    serials: u64,
    rng: u64,
    staff_rng: u64,
    payroll_day: u64,
    payroll_next_id: u32,
    /// Published each tick, and read by the economy in between.
    roster: Option<StaffRoster>,
    #[serde(default)]
    lanes: protocol::peons::QueueLanes,
}

fn sorted<K: Ord, V>(mut list: Vec<(K, V)>) -> Vec<(K, V)> {
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

fn pairs<V: Copy>(map: &HashMap<Entity, V>) -> Vec<(Ent, V)> {
    sorted(map.iter().map(|(k, v)| (Ent(*k), *v)).collect())
}

fn entity_pairs(map: &HashMap<Entity, Entity>) -> Vec<(Ent, Ent)> {
    sorted(map.iter().map(|(k, v)| (Ent(*k), Ent(*v))).collect())
}

impl Section for PeonsSection {
    const NAME: &'static str = "peons";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let peons: Vec<SavedPeon> = ::save::entities_with::<Peon>(world)
            .into_iter()
            .filter_map(|entity| {
                Some(SavedPeon {
                    entity,
                    peon: get(world, entity)?,
                    motion: get(world, entity)?,
                    status: get(world, entity)?,
                    brain: get(world, entity),
                    walker: get(world, entity),
                    occupying: get(world, entity),
                    staff: get(world, entity),
                    member: get(world, entity),
                })
            })
            .collect();
        entities.extend(peons.iter().map(|p| p.entity));
        let claims = world.resource::<Claims>();
        let claims = SavedClaims {
            queues: sorted(
                claims
                    .queues
                    .iter()
                    .map(|(k, line)| (Ent(*k), line.iter().map(|e| Ent(*e)).collect()))
                    .collect(),
            ),
            seats: {
                let mut seats: Vec<(Ent, usize, Ent)> = claims
                    .seats
                    .iter()
                    .map(|((object, seat), peon)| (Ent(*object), *seat, Ent(*peon)))
                    .collect();
                seats.sort();
                seats
            },
            uses: entity_pairs(&claims.uses),
            posts: entity_pairs(&claims.posts),
        };
        let life = world.resource::<RoomLife>();
        let life = SavedLife {
            counters: pairs(&life.counters),
            cookers: entity_pairs(&life.cookers),
            operated: entity_pairs(&life.operated),
            duty: sorted(life.duty.iter().map(|(k, v)| (*k, *v)).collect()),
            occupancy: sorted(life.occupancy.iter().map(|(k, v)| (*k, *v)).collect()),
            waiting: entity_pairs(&life.waiting),
            heading: pairs(&life.heading),
            kitchens: life.kitchens.clone(),
            next_order: life.next_order,
            groups: sorted(life.groups.iter().map(|(k, v)| (*k, *v)).collect()),
            next_group: life.next_group,
            reported: life.reported.clone(),
            stats: life.stats.clone(),
        };
        let payroll = world.resource::<Payroll>();
        Self {
            peons,
            claims,
            life,
            serials: world.resource::<PeonSerials>().0,
            rng: rng_state(&world.resource::<PeonRng>().0),
            staff_rng: rng_state(&world.resource::<StaffRng>().0),
            payroll_day: payroll.day,
            payroll_next_id: payroll.next_id,
            lanes: world.get_resource::<protocol::peons::QueueLanes>().cloned().unwrap_or_default(),
            roster: world.get_resource::<StaffRoster>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.peons {
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err(format!("peon {} has no entity", saved.peon.name));
            };
            entity.insert((saved.peon, saved.motion, saved.status, Replicated));
            put(world, saved.entity, saved.brain);
            put(world, saved.entity, saved.walker);
            put(world, saved.entity, saved.occupying);
            put(world, saved.entity, saved.staff);
            put(world, saved.entity, saved.member);
        }
        let c = self.claims;
        world.insert_resource(Claims {
            queues: c
                .queues
                .into_iter()
                .map(|(k, line)| (k.0, line.into_iter().map(|e| e.0).collect()))
                .collect(),
            seats: c
                .seats
                .into_iter()
                .map(|(object, seat, peon)| ((object.0, seat), peon.0))
                .collect(),
            uses: c.uses.into_iter().map(|(k, v)| (k.0, v.0)).collect(),
            posts: c.posts.into_iter().map(|(k, v)| (k.0, v.0)).collect(),
        });
        let l = self.life;
        world.insert_resource(RoomLife {
            counters: l.counters.into_iter().map(|(k, v)| (k.0, v)).collect(),
            operated: l.operated.into_iter().map(|(k, v)| (k.0, v.0)).collect(),
            cookers: l.cookers.into_iter().map(|(k, v)| (k.0, v.0)).collect(),
            duty: l.duty.into_iter().collect(),
            occupied_restrooms: Default::default(),
            occupancy: l.occupancy.into_iter().collect(),
            waiting: l.waiting.into_iter().map(|(k, v)| (k.0, v.0)).collect(),
            heading: l.heading.into_iter().map(|(k, v)| (k.0, v)).collect(),
            kitchens: l.kitchens,
            next_order: l.next_order,
            groups: l.groups.into_iter().collect(),
            next_group: l.next_group,
            reported: l.reported,
            stats: l.stats,
        });
        world.insert_resource(PeonSerials(self.serials));
        world.insert_resource(PeonRng(rng_from(self.rng)));
        world.insert_resource(StaffRng(rng_from(self.staff_rng)));
        world.insert_resource(Payroll {
            day: self.payroll_day,
            next_id: self.payroll_next_id,
        });
        ::save::replace(world, self.lanes)?;
        if let Some(roster) = self.roster {
            ::save::replace(world, roster)?;
        }
        Ok(())
    }
    /// Anyone of a species no longer in `species.ron` is gone, staff
    /// included. What they held (a place in a line, a seat, a job) is let
    /// go by the ordinary systems, as for anyone who leaves.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let unknown = ::save::naming_unknown::<Peon>(
            world,
            |peon| &peon.species,
            |data, id| data.species(id).is_some(),
        );
        if unknown.is_empty() {
            return Vec::new();
        }
        for (entity, _) in &unknown {
            world.despawn(*entity);
        }
        vec![format!(
            "removed people of species no longer in species.ron: {}",
            counted(unknown.iter().map(|(_, id)| id))
        )]
    }
}
