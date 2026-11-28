//! The wear crate's save section: each object's condition, exact wear and
//! repair job, whether it is out of order and why, the day's report and
//! the random source.

use ::save::{SaveEntities, Section, get, put, replace, rng_from, rng_state};
use bevy::prelude::*;
use protocol::build::PlacedObject;
use protocol::wear::{Breakdown, Condition, OutOfOrder, WearReport};
use serde::{Deserialize, Serialize};

use crate::{Upkeep, WearRng};

#[derive(Serialize, Deserialize)]
struct SavedWear {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    condition: Option<Condition>,
    upkeep: Option<Upkeep>,
    out_of_order: bool,
    breakdown: Option<Breakdown>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct WearSection {
    objects: Vec<SavedWear>,
    report: Option<WearReport>,
    rng: u64,
}

impl Section for WearSection {
    const NAME: &'static str = "wear";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let objects = ::save::entities_with::<PlacedObject>(world)
            .into_iter()
            .map(|entity| SavedWear {
                entity,
                condition: get(world, entity),
                upkeep: get(world, entity),
                out_of_order: world.get::<OutOfOrder>(entity).is_some(),
                breakdown: get(world, entity),
            })
            .filter(|w| w.condition.is_some() || w.upkeep.is_some() || w.out_of_order)
            .collect();
        Self {
            objects,
            report: world.get_resource::<WearReport>().cloned(),
            rng: rng_state(&world.resource::<WearRng>().0),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.objects {
            put(world, saved.entity, saved.condition);
            put(world, saved.entity, saved.upkeep);
            put(world, saved.entity, saved.breakdown);
            put(
                world,
                saved.entity,
                saved.out_of_order.then_some(OutOfOrder),
            );
        }
        if let Some(report) = self.report {
            replace(world, report)?;
        }
        world.insert_resource(WearRng(rng_from(self.rng)));
        Ok(())
    }
}
