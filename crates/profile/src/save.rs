//! The profile's save section: the tracker (reputation, class, history,
//! the fading tallies, the grants not yet paid) and the published profile,
//! which ships and the guide read between its updates.

use ::save::content::PORT_CLASSES;
use ::save::{SaveEntities, SavedContent, Section, replace};
use bevy::prelude::*;
use protocol::profile::{ClassRank, PortProfile};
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
    /// Port classes are stored by position in `port_classes.ron`. When that
    /// has been reordered, each follows its id to where it is now. A port
    /// whose class is gone holds the nearest class below it that is still
    /// there; records and grants of classes that are gone are dropped.
    fn reconcile(world: &mut World, saved: &SavedContent) -> Vec<String> {
        let Some(moved) = saved.moved(PORT_CLASSES) else {
            return Vec::new();
        };
        let exact = |rank: ClassRank| -> Option<ClassRank> {
            match moved.get(rank.index()) {
                Some(now) => now.and_then(|i| u8::try_from(i).ok()).map(ClassRank),
                // A class the save's data never listed: left where it is.
                None => Some(rank),
            }
        };
        let mut tracker = world.resource_mut::<Tracker>();
        let was = tracker.class;
        let class = (0..=was.0)
            .rev()
            .find_map(|rank| exact(ClassRank(rank)))
            .unwrap_or(ClassRank::FIRST);
        tracker.class = class;
        tracker.history = std::mem::take(&mut tracker.history)
            .into_iter()
            .filter_map(|mut record| {
                record.class = exact(record.class)?;
                Some(record)
            })
            .collect();
        tracker.pending = std::mem::take(&mut tracker.pending)
            .into_iter()
            .filter_map(exact)
            .collect();
        tracker.unpaid_grants = std::mem::take(&mut tracker.unpaid_grants)
            .into_iter()
            .filter_map(|(rank, grant)| Some((exact(rank)?, grant)))
            .collect();
        if let Some(mut profile) = world.get_resource_mut::<PortProfile>() {
            profile.class = class;
        }
        if exact(was).is_some() {
            return Vec::new();
        }
        let name = |ids: &[String], rank: ClassRank| {
            ids.get(rank.index())
                .cloned()
                .unwrap_or_else(|| format!("number {}", rank.0 + 1))
        };
        vec![format!(
            "the port's class `{}` is no longer in port_classes.ron; it is now `{}`",
            name(saved.saved(PORT_CLASSES), was),
            name(saved.now(PORT_CLASSES), class),
        )]
    }
}
