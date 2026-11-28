//! The guide's save section: whether the game has a guide, every step's
//! state, progress and forfeit, whether it was dismissed, the rewards not
//! yet booked, and the published state. A loaded game neither opens a new
//! guide nor pays a reward twice.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::guide::GuideState;
use serde::{Deserialize, Serialize};

use crate::Guide;

#[derive(Serialize, Deserialize)]
pub(crate) struct GuideSection {
    guide: Guide,
    state: Option<GuideState>,
}

impl Section for GuideSection {
    const NAME: &'static str = "guide";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let guide = world.resource::<Guide>();
        Self {
            guide: Guide {
                enabled: guide.enabled,
                scenario: guide.scenario.clone(),
                steps: guide.steps.clone(),
                dismissed: guide.dismissed,
                last_update: guide.last_update,
                unpaid: guide.unpaid.clone(),
                announce: guide.announce.clone(),
            },
            state: world.get_resource::<GuideState>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        world.insert_resource(self.guide);
        if let Some(state) = self.state {
            match world.get_resource_mut::<GuideState>() {
                Some(mut current) => *current = state,
                None => {
                    world.spawn((state, Replicated));
                }
            }
        }
        Ok(())
    }
}
