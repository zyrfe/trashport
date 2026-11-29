//! The build crate's save section: every placed object.
//!
//! Each object is restored with its `PlacedObject` and `Replicated`, the
//! way a build command spawns it, so the observers that index objects and
//! give them stock, bins and condition run as usual; the sections after
//! this one then overwrite those defaults with what was saved. The object
//! index follows from the component.

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::build::PlacedObject;
use serde::{Deserialize, Serialize};

use crate::ObjectKey;

#[derive(Serialize, Deserialize)]
struct SavedObject {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    object: PlacedObject,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct BuildSection {
    /// In [`ObjectKey`] order.
    objects: Vec<SavedObject>,
}

impl Section for BuildSection {
    const NAME: &'static str = "build";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let mut objects: Vec<SavedObject> = world
            .query::<(Entity, &PlacedObject)>()
            .iter(world)
            .map(|(entity, object)| SavedObject {
                entity,
                object: object.clone(),
            })
            .collect();
        objects.sort_by_key(|o| ObjectKey::of(&o.object));
        entities.extend(objects.iter().map(|o| o.entity));
        Self { objects }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.objects {
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err("an object's entity is missing".into());
            };
            entity.insert((saved.object, Replicated));
        }
        world.flush();
        Ok(())
    }
    /// Objects of a kind no longer in `objects.ron` go, as if bulldozed:
    /// what the other crates hang on them goes with them.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let unknown = ::save::naming_unknown::<PlacedObject>(
            world,
            |object| &object.def,
            |data, id| data.object(id).is_some(),
        );
        if unknown.is_empty() {
            return Vec::new();
        }
        for (entity, _) in &unknown {
            world.despawn(*entity);
        }
        vec![format!(
            "removed objects of kinds no longer in objects.ron: {}",
            counted(unknown.iter().map(|(_, id)| id))
        )]
    }
}
