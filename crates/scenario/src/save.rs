//! The scenario's save section: which scenario the game started from, and
//! that it was applied. A loaded world has its `ScenarioInfo` back before
//! the scenario would be applied, so it never is again.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::scenario::ScenarioInfo;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) struct ScenarioSection {
    info: Option<ScenarioInfo>,
}

impl Section for ScenarioSection {
    const NAME: &'static str = "scenario";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        Self {
            info: world.get_resource::<ScenarioInfo>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        // Saved before the set-up was applied (a game with no scenario): as
        // applied all the same, since the world is the save's.
        let info = self.info.map(|info| ScenarioInfo {
            applied: true,
            ..info
        });
        let info = info.unwrap_or_else(|| ScenarioInfo {
            id: protocol::scenario::EMPTY.to_owned(),
            name: String::new(),
            intro: String::new(),
            applied: true,
        });
        match world.get_resource_mut::<ScenarioInfo>() {
            Some(mut current) => *current = info,
            None => {
                world.spawn((info, Replicated));
            }
        }
        Ok(())
    }
}
