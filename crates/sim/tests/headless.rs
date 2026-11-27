//! The simulation runs with no window and no network.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::grid::{Grid, Layer};
use sim::protocol::build::{BuildCommand, WallId};
use sim::protocol::clock::{GameClock, GameSpeed};
use sim::protocol::coords::{Vertex, WallRun};

#[test]
fn simulation_runs_headless() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins));
    app.finish();
    app.cleanup();
    app.update();

    for _ in 0..100 {
        app.world_mut().run_schedule(FixedUpdate);
    }
    let clock = app.world().resource::<GameClock>();
    assert_eq!(clock.tick, 100);
    assert_eq!(clock.speed, GameSpeed::Paused, "nobody is connected");

    // Commands from the server itself go through the same validation.
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message: BuildCommand::PlaceWalls {
            run: WallRun::between(Vertex::new(4, 4, 0), Vertex::new(4, 9, 0)),
            wall: WallId(1),
        },
    });
    app.update();
    assert_eq!(app.world().resource::<Grid>().count(Layer::WallWest), 5);
}
