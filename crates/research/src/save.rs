//! Research's save section: the lab (funding, points, progress, queue,
//! completed projects, funding owed), what room quality it has sent, and
//! the published state, modifiers and unlocks the other crates read.

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section, replace};
use bevy::prelude::*;
use protocol::defs::GameData;
use protocol::profile::PortProfile;
use protocol::research::{Modifiers, ObjectUnlocks, PortCapabilities, ResearchState, RoomUnlocks};
use protocol::rooms::RoomId;
use serde::{Deserialize, Serialize};

use crate::{Lab, QualitySent};

#[derive(Serialize, Deserialize)]
pub(crate) struct ResearchSection {
    lab: Lab,
    quality_sent: Vec<(RoomId, i16)>,
    state: Option<ResearchState>,
    modifiers: Option<Modifiers>,
    capabilities: Option<PortCapabilities>,
    object_unlocks: Option<ObjectUnlocks>,
    room_unlocks: Option<RoomUnlocks>,
}

impl Section for ResearchSection {
    const NAME: &'static str = "research";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let lab = world.resource::<Lab>();
        let lab = Lab {
            funding: lab.funding,
            points: lab.points,
            progress: lab.progress.clone(),
            active: lab.active.clone(),
            queue: lab.queue.clone(),
            completed: lab.completed.clone(),
            owed: lab.owed,
            unpaid: lab.unpaid,
            bench_speeds: lab.bench_speeds.clone(),
            points_per_day: lab.points_per_day,
            dirty: lab.dirty,
            announce: lab.announce.clone(),
        };
        let mut quality_sent: Vec<(RoomId, i16)> = world
            .resource::<QualitySent>()
            .0
            .iter()
            .map(|(r, q)| (*r, *q))
            .collect();
        quality_sent.sort();
        Self {
            lab,
            quality_sent,
            state: world.get_resource::<ResearchState>().cloned(),
            modifiers: world.get_resource::<Modifiers>().cloned(),
            capabilities: world.get_resource::<PortCapabilities>().cloned(),
            object_unlocks: world.get_resource::<ObjectUnlocks>().cloned(),
            room_unlocks: world.get_resource::<RoomUnlocks>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        world.insert_resource(self.lab);
        world.insert_resource(QualitySent(self.quality_sent.into_iter().collect()));
        if let Some(v) = self.state {
            replace(world, v)?;
        }
        if let Some(v) = self.modifiers {
            replace(world, v)?;
        }
        if let Some(v) = self.capabilities {
            replace(world, v)?;
        }
        if let Some(v) = self.object_unlocks {
            replace(world, v)?;
        }
        if let Some(v) = self.room_unlocks {
            replace(world, v)?;
        }
        Ok(())
    }
    /// Projects no longer in `research.ron` are forgotten: the points put
    /// into them, their place in the queue, and what they granted once
    /// completed. Everything published is worked out again.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let Some(data) = world.get_resource::<GameData>() else {
            return Vec::new();
        };
        let known: std::collections::HashSet<String> = data
            .research
            .projects
            .iter()
            .map(|project| project.id.clone())
            .collect();
        let lab = world.resource::<Lab>();
        let mut forgotten: std::collections::BTreeSet<String> = lab
            .progress
            .keys()
            .chain(&lab.active)
            .chain(&lab.queue)
            .chain(&lab.completed)
            .chain(&lab.announce)
            .filter(|id| !known.contains(*id))
            .cloned()
            .collect();
        // A class reward can change without any project or room ID changing.
        // Refresh the room tool before a loaded (possibly paused) game is shown.
        let class = crate::current_class(world.get_resource::<PortProfile>());
        let rooms = crate::rules::room_unlocks(data, &lab.done_fn(), class);
        if let Some(mut current) = world.get_resource_mut::<RoomUnlocks>() {
            current.set_if_neq(rooms);
        }
        if forgotten.is_empty() {
            return Vec::new();
        }
        let mut lab = world.resource_mut::<Lab>();
        lab.progress.retain(|id, _| known.contains(id));
        lab.queue.retain(|id| known.contains(id));
        lab.completed.retain(|id| known.contains(id));
        lab.announce.retain(|id| known.contains(id));
        if lab.active.as_ref().is_some_and(|id| !known.contains(id)) {
            lab.active = None;
        }
        lab.dirty = true;
        vec![format!(
            "forgot research projects no longer in research.ron: {}",
            counted(std::mem::take(&mut forgotten))
        )]
    }
}
