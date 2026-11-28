//! Research's save section: the lab (funding, points, progress, queue,
//! completed projects, funding owed), what room quality it has sent, and
//! the published state, modifiers and unlocks the other crates read.

use ::save::{SaveEntities, Section, replace};
use bevy::prelude::*;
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
}
