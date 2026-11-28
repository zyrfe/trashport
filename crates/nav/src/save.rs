//! The nav crate's save section: the tiles kept clear by docked ships'
//! hulls (set when a ship docks, so not something the map can work out),
//! and the map's revision counters. The map itself is built again from the
//! loaded grid, objects and blockers; once it is, it
//! takes up the saved counters, so that routes, parked jobs and rooms that
//! remember the revision they were checked on see the same map, as they
//! would have in the game that was saved.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use protocol::coords::TilePos;
use protocol::save::Ent;

use crate::map::Connectivity;
use crate::{NavBlockers, NavGrid};

#[derive(Serialize, Deserialize, Resource, Clone, Debug)]
pub(crate) struct NavSection {
    revision: u64,
    connectivity: Connectivity,
    blockers: Vec<(Ent, Vec<TilePos>)>,
}

impl Section for NavSection {
    const NAME: &'static str = "nav";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let blockers = world.resource::<NavBlockers>();
        let mut keys: Vec<Entity> = blockers.keys().collect();
        keys.sort();
        let blockers = keys
            .into_iter()
            .map(|key| (Ent(key), blockers.get(key).unwrap_or_default().to_vec()))
            .collect();
        // Loaded and not yet built again: the counters it will take up.
        if let Some(pending) = world.get_resource::<NavSection>() {
            return Self {
                blockers,
                ..pending.clone()
            };
        }
        let nav = world.resource::<NavGrid>();
        Self {
            revision: nav.revision,
            connectivity: nav.connectivity,
            blockers,
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        let mut blockers = world.resource_mut::<NavBlockers>();
        for (key, tiles) in &self.blockers {
            blockers.set(key.0, tiles.clone());
        }
        // Taken up once the loaded map is built, in the first frame.
        world.insert_resource(self);
        Ok(())
    }
}

/// After the first build of a loaded game's map: the saved counters.
pub(crate) fn take_saved_counters(
    saved: Option<Res<NavSection>>,
    mut nav: ResMut<NavGrid>,
    mut commands: Commands,
) {
    let Some(saved) = saved else {
        return;
    };
    if !nav.is_ready() {
        return;
    }
    nav.take_counters(saved.revision, saved.connectivity);
    commands.remove_resource::<NavSection>();
}
