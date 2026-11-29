//! The pests crate's save section: every nest (keyed by its tile, with its
//! colony and whether it has been found), the breeding clock, the report
//! and the random source. A nest nobody has found is hidden from clients
//! again as it is restored.

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section, get, put, replace, rng_from, rng_state};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::pests::{Nest, PestReport};
use serde::{Deserialize, Serialize};

use crate::{Breeding, Colony, PestRng};

#[derive(Serialize, Deserialize)]
struct SavedNest {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    nest: Nest,
    colony: Option<Colony>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct PestsSection {
    /// By tile.
    nests: Vec<SavedNest>,
    breeding: Vec<((String, TilePos), u32)>,
    report: Option<PestReport>,
    rng: u64,
}

impl Section for PestsSection {
    const NAME: &'static str = "pests";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let mut nests: Vec<SavedNest> = ::save::entities_with::<Nest>(world)
            .into_iter()
            .filter_map(|entity| {
                Some(SavedNest {
                    entity,
                    nest: get(world, entity)?,
                    colony: get(world, entity),
                })
            })
            .collect();
        nests.sort_by(|a, b| (a.nest.tile, &a.nest.pest).cmp(&(b.nest.tile, &b.nest.pest)));
        entities.extend(nests.iter().map(|n| n.entity));
        let mut breeding: Vec<((String, TilePos), u32)> = world
            .resource::<Breeding>()
            .hours
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        breeding.sort();
        Self {
            nests,
            breeding,
            report: world.get_resource::<PestReport>().cloned(),
            rng: rng_state(&world.resource::<PestRng>().0),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.nests {
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err(format!("the nest at {:?} has no entity", saved.nest.tile));
            };
            entity.insert((saved.nest, Replicated));
            put(world, saved.entity, saved.colony);
        }
        world.flush();
        world.insert_resource(Breeding {
            hours: self.breeding.into_iter().collect(),
        });
        if let Some(report) = self.report {
            replace(world, report)?;
        }
        world.insert_resource(PestRng(rng_from(self.rng)));
        Ok(())
    }
    /// Nests of a pest no longer in `pests.ron` are gone, with their
    /// breeding clocks.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let unknown =
            ::save::naming_unknown::<Nest>(world, |nest| &nest.pest, |data, id| {
                data.pest(id).is_some()
            });
        for (entity, _) in &unknown {
            world.despawn(*entity);
        }
        if let Some(data) = world.get_resource::<GameData>() {
            let known: std::collections::HashSet<String> =
                data.pests.iter().map(|pest| pest.id.clone()).collect();
            world
                .resource_mut::<Breeding>()
                .hours
                .retain(|(pest, _), _| known.contains(pest));
        }
        if unknown.is_empty() {
            return Vec::new();
        }
        vec![format!(
            "removed nests of pests no longer in pests.ron: {}",
            counted(unknown.iter().map(|(_, id)| id))
        )]
    }
}
