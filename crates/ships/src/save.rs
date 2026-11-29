//! The ships crate's save section: every ship with its visit, the traffic
//! counts and schedule, the ship circling for a pad, which pads are booked,
//! the serial counter and the random source. Pads blocked by docked ships
//! are worked out again by the nav crate.

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section, get, rng_from, rng_state};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::save::Ent;
use protocol::ships::{Ship, Traffic};
use serde::{Deserialize, Serialize};

use crate::{Circling, Holding, PadBookings, ShipRng, ShipSerials, Visit};

#[derive(Serialize, Deserialize)]
struct SavedShip {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    ship: Ship,
    visit: Option<Visit>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ShipsSection {
    ships: Vec<SavedShip>,
    traffic: Option<Traffic>,
    holding: Option<Circling>,
    bookings: Vec<(Ent, Ent)>,
    serials: u64,
    rng: u64,
}

impl Section for ShipsSection {
    const NAME: &'static str = "ships";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let ships: Vec<SavedShip> = ::save::entities_with::<Ship>(world)
            .into_iter()
            .filter_map(|entity| {
                Some(SavedShip {
                    entity,
                    ship: get(world, entity)?,
                    visit: get(world, entity),
                })
            })
            .collect();
        entities.extend(ships.iter().map(|s| s.entity));
        let mut bookings: Vec<(Ent, Ent)> = world
            .resource::<PadBookings>()
            .0
            .iter()
            .map(|(pad, ship)| (Ent(*pad), Ent(*ship)))
            .collect();
        bookings.sort();
        Self {
            ships,
            traffic: world.get_resource::<Traffic>().cloned(),
            holding: world.resource::<Holding>().0.clone(),
            bookings,
            serials: world.resource::<ShipSerials>().0,
            rng: rng_state(&world.resource::<ShipRng>().0),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.ships {
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err(format!("ship {} has no entity", saved.ship.callsign));
            };
            entity.insert((saved.ship, Replicated));
            ::save::put(world, saved.entity, saved.visit);
        }
        if let Some(traffic) = self.traffic {
            ::save::replace(world, traffic)?;
        }
        world.insert_resource(Holding(self.holding));
        world.insert_resource(PadBookings(
            self.bookings.into_iter().map(|(p, s)| (p.0, s.0)).collect(),
        ));
        world.insert_resource(ShipSerials(self.serials));
        world.insert_resource(ShipRng(rng_from(self.rng)));
        Ok(())
    }
    /// Ships of a class no longer in `ships.ron` are gone: the pad is free
    /// again, and anyone ashore from one leaves with it.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let unknown =
            ::save::naming_unknown::<Ship>(world, |ship| &ship.def, |data, id| {
                data.ship(id).is_some()
            });
        if unknown.is_empty() {
            return Vec::new();
        }
        for (entity, _) in &unknown {
            world
                .resource_mut::<PadBookings>()
                .0
                .retain(|_, booked| booked != entity);
            if let Some(mut blockers) = world.get_resource_mut::<nav::NavBlockers>() {
                blockers.clear(*entity);
            }
            world.despawn(*entity);
        }
        vec![format!(
            "removed ships of classes no longer in ships.ron: {}",
            counted(unknown.iter().map(|(_, id)| id))
        )]
    }
}
