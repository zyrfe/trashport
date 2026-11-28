//! The profile's save section: the tracker (reputation, class, history,
//! the fading tallies, the grants not yet paid) and the published profile,
//! which ships and the guide read between its updates.

use ::save::{SaveEntities, Section, replace};
use bevy::prelude::*;
use protocol::profile::PortProfile;
use serde::{Deserialize, Serialize};

use crate::Tracker;

#[derive(Serialize, Deserialize)]
pub(crate) struct ProfileSection {
    tracker: Tracker,
    profile: Option<PortProfile>,
}

impl Section for ProfileSection {
    const NAME: &'static str = "profile";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let tracker = world.resource::<Tracker>();
        Self {
            tracker: Tracker {
                reputation: tracker.reputation,
                class: tracker.class,
                history: tracker.history.clone(),
                ships: tracker.ships,
                customers: tracker.customers,
                seen_traffic: tracker.seen_traffic.clone(),
                counted: tracker.counted.clone(),
                last_update: tracker.last_update,
                pending: tracker.pending.clone(),
                unpaid_grants: tracker.unpaid_grants.clone(),
            },
            profile: world.get_resource::<PortProfile>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        world.insert_resource(self.tracker);
        if let Some(profile) = self.profile {
            replace(world, profile)?;
        }
        Ok(())
    }
}
