//! The construction crate's save section: every blueprint and its job.
//!
//! Each blueprint is restored with `Replicated`, the way the build crate
//! spawns one, so it is indexed and sent to clients as usual. Its job, if
//! one was posted, is restored by the jobs section; this one keeps the id.

use ::save::content::{FLOORS, WALLS, counted};
use ::save::{SaveEntities, SavedContent, Section};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::build::{Blueprint, BlueprintWork, FloorId, WallId};
use protocol::defs::GameData;
use serde::{Deserialize, Serialize};

use crate::BlueprintJob;

#[derive(Serialize, Deserialize)]
struct SavedBlueprint {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    blueprint: Blueprint,
    job: Option<BlueprintJob>,
    #[serde(default)]
    order: protocol::build::BuildOrder,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ConstructionSection {
    /// In entity order.
    blueprints: Vec<SavedBlueprint>,
}

impl Section for ConstructionSection {
    const NAME: &'static str = "construction";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let blueprints: Vec<SavedBlueprint> = ::save::entities_with::<Blueprint>(world)
            .into_iter()
            .filter_map(|entity| {
                Some(SavedBlueprint {
                    entity,
                    order: world.get::<protocol::build::BuildOrder>(entity).copied().unwrap_or_default(),
                    blueprint: world.get::<Blueprint>(entity)?.clone(),
                    job: world.get::<BlueprintJob>(entity).copied(),
                })
            })
            .collect();
        entities.extend(blueprints.iter().map(|b| b.entity));
        Self { blueprints }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.blueprints {
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err("a blueprint's entity is missing".into());
            };
            entity.insert((saved.blueprint, saved.order, Replicated));
            if let Some(job) = saved.job {
                entity.insert(job);
            }
        }
        world.flush();
        Ok(())
    }

    /// Blueprints for objects no longer in `objects.ron`, or floors and
    /// walls no longer in theirs, are called off; floors and walls whose
    /// files were reordered follow their ids. Nothing is refunded: the
    /// thing they would have built is gone.
    fn reconcile(world: &mut World, saved: &SavedContent) -> Vec<String> {
        let floors = saved.moved_bytes(FLOORS);
        let walls = saved.moved_bytes(WALLS);
        let mut gone = Vec::new();
        let mut moved = Vec::new();
        {
            let data = world.resource::<GameData>();
            let mut query = world.try_query::<(Entity, &Blueprint)>();
            let Some(query) = query.as_mut() else {
                return Vec::new();
            };
            for (entity, blueprint) in query.iter(world) {
                match &blueprint.work {
                    BlueprintWork::MoveObject { object, .. } | BlueprintWork::Object { object, .. } | BlueprintWork::Demolish { object } => {
                        if data.object(&object.def).is_none() {
                            gone.push((entity, object.def.clone()));
                        }
                    }
                    BlueprintWork::Floor { tile, floor } => {
                        if let Some(table) = &floors {
                            match table[floor.0 as usize] {
                                Some(now) if now == floor.0 => {}
                                Some(now) => moved.push((
                                    entity,
                                    Blueprint {
                                        work: BlueprintWork::Floor {
                                            tile: *tile,
                                            floor: FloorId(now),
                                        },
                                        ..blueprint.clone()
                                    },
                                )),
                                None => gone.push((entity, format!("floor number {}", floor.0))),
                            }
                        }
                    }
                    BlueprintWork::MoveDoor { from, to, door, replacement } => {
                        if let Some(table) = &walls {
                            let original = (*door, *replacement);
                            match (table[door.0 as usize], table[replacement.0 as usize]) {
                                (Some(d), Some(r)) if original != (WallId(d), WallId(r)) => {
                                    moved.push((entity, Blueprint {
                                        work: BlueprintWork::MoveDoor {
                                            from: *from, to: *to, door: WallId(d), replacement: WallId(r),
                                        }, ..blueprint.clone()
                                    }));
                                }
                                (Some(_), Some(_)) => {}
                                _ => gone.push((entity, "doorway move".into())),
                            }
                        }
                    }
                    BlueprintWork::Wall { edge, wall } => {
                        if let Some(table) = &walls {
                            match table[wall.0 as usize] {
                                Some(now) if now == wall.0 => {}
                                Some(now) => moved.push((
                                    entity,
                                    Blueprint {
                                        work: BlueprintWork::Wall {
                                            edge: *edge,
                                            wall: WallId(now),
                                        },
                                        ..blueprint.clone()
                                    },
                                )),
                                None => gone.push((entity, format!("wall number {}", wall.0))),
                            }
                        }
                    }
                }
            }
        }
        for (entity, blueprint) in moved {
            world.entity_mut(entity).insert(blueprint);
        }
        if gone.is_empty() {
            return Vec::new();
        }
        for (entity, _) in &gone {
            world.despawn(*entity);
        }
        vec![format!(
            "called off blueprints for things no longer in the data: {}",
            counted(gone.iter().map(|(_, id)| id))
        )]
    }
}
