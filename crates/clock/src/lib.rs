//! The simulation clock and game speed.
//!
//! The simulation runs in Bevy's [`FixedUpdate`] at 10 ticks per second of
//! virtual time. Game speed scales virtual time on the server (`Time<Virtual>`),
//! so 2x runs 20 ticks per real second and pause runs none. Networking uses
//! real time and keeps running while paused.
//!
//! Add simulation systems to `FixedUpdate` in one of the [`SimSet`]s. The sets
//! only run on the server, so systems in them never run on a client:
//!
//! ```ignore
//! app.add_systems(FixedUpdate, move_peons.in_set(SimSet::Main));
//! ```

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::is_server;
use protocol::clock::{GameClock, GameSpeed, SetSpeed, SpeedRequest, TICKS_PER_SECOND};
use protocol::feedback::CommandRejected;
use protocol::players::Player;

/// Phases of one simulation tick, run in order in [`FixedUpdate`] on the
/// server only.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimSet {
    /// Advances [`GameClock`]. Nothing else should go here.
    Clock,
    /// Simulation logic: ships, peons, economy. Order area crates against
    /// each other with their own sets inside this one.
    Main,
    /// Bookkeeping after the tick: statistics, cleanup.
    Late,
}

pub struct ClockPlugin;

impl Plugin for ClockPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND))
            .configure_sets(
                FixedUpdate,
                (SimSet::Clock, SimSet::Main, SimSet::Late)
                    .chain()
                    .run_if(is_server),
            )
            .replicate_resource::<GameClock>()
            .replicate::<SpeedRequest>()
            .add_client_message::<SetSpeed>(Channel::Ordered)
            .add_observer(init_speed_request)
            .add_systems(Startup, spawn_clock.run_if(is_server))
            .add_systems(FixedUpdate, advance_clock.in_set(SimSet::Clock))
            .add_systems(
                Update,
                (receive_speed_requests, apply_speed)
                    .chain()
                    .run_if(is_server),
            );
    }
}

fn spawn_clock(mut commands: Commands) {
    commands.spawn((GameClock::default(), Replicated));
}

fn advance_clock(mut clock: ResMut<GameClock>) {
    clock.tick += 1;
}

/// New players ask for normal speed.
fn init_speed_request(add: On<Add<Player>>, mut commands: Commands, role: Option<Res<net::Role>>) {
    if role.is_some_and(|role| *role == net::Role::Server) {
        commands
            .entity(add.entity)
            .insert(SpeedRequest(GameSpeed::Normal));
    }
}

fn receive_speed_requests(
    mut requests: MessageReader<FromClient<SetSpeed>>,
    mut players: Query<&mut SpeedRequest, With<Player>>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
) {
    let player_count = players.iter().count();
    for request in requests.read() {
        let SetSpeed(speed) = request.message;
        if speed == GameSpeed::Paused && player_count > 1 {
            net::reject(
                &mut rejections,
                request.client_id,
                "Pause is only available with one player",
            );
            continue;
        }
        let Some(entity) = request.client_id.entity() else {
            continue;
        };
        if let Ok(mut current) = players.get_mut(entity) {
            current.set_if_neq(SpeedRequest(speed));
        }
    }
}

/// Resolves every player's request into the speed the game runs at, and
/// applies it to virtual time.
fn apply_speed(
    mut requests: Query<&mut SpeedRequest, With<Player>>,
    mut clock: ResMut<GameClock>,
    mut time: ResMut<Time<Virtual>>,
) {
    // With company, nobody stays paused. Otherwise the game would pause by
    // itself when the others leave.
    if requests.iter().count() > 1 {
        for mut request in &mut requests {
            if request.0 == GameSpeed::Paused {
                request.0 = GameSpeed::Normal;
            }
        }
    }
    let speed = resolve_speed(requests.iter().map(|request| request.0));
    if clock.speed != speed {
        info!("game speed: {}", speed.label());
        clock.speed = speed;
    }
    match speed {
        GameSpeed::Paused => {
            if !time.is_paused() {
                time.pause();
            }
        }
        _ => {
            if time.is_paused() {
                time.unpause();
            }
            let ratio = speed.multiplier() as f32;
            if time.relative_speed() != ratio {
                time.set_relative_speed(ratio);
            }
        }
    }
}

/// The speed the game runs at given each connected player's request.
///
/// No players: paused, so an empty dedicated server waits. One player: what
/// they asked for. More: the slowest request, and never paused.
pub fn resolve_speed(requests: impl IntoIterator<Item = GameSpeed>) -> GameSpeed {
    let requests: Vec<GameSpeed> = requests.into_iter().collect();
    match requests.as_slice() {
        [] => GameSpeed::Paused,
        [only] => *only,
        many => many
            .iter()
            .map(|speed| (*speed).max(GameSpeed::Normal))
            .min()
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GameSpeed::*;

    #[test]
    fn speed_resolution() {
        assert_eq!(resolve_speed([]), Paused);
        assert_eq!(resolve_speed([Paused]), Paused);
        assert_eq!(resolve_speed([Fastest]), Fastest);
        assert_eq!(resolve_speed([Fastest, Fast]), Fast);
        assert_eq!(resolve_speed([Fastest, Paused]), Normal);
        assert_eq!(resolve_speed([Fast, Fast, Fastest]), Fast);
    }

    #[test]
    fn ticks_follow_fixed_update() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, net::NetPlugin::default(), ClockPlugin));
        app.update();
        for _ in 0..5 {
            app.world_mut().run_schedule(FixedUpdate);
        }
        assert_eq!(app.world().resource::<GameClock>().tick, 5);
    }
}
