//! `--demo-puppets`: fake traffic on the server, so drawing code can be
//! exercised without the simulation. A ship cycles through its phases over a
//! landing pad and a few crew of different species walk a loop near it,
//! stopping at the corners, with changing thoughts and needs. Everything uses
//! the real replicated components; nothing here runs on a client.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use content::ModelMetas;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::defs::{GameData, ObjectKind};
use protocol::peons::{Activity, Needs, Peon, PeonMotion, PeonRole, PeonStatus, Thought};
use protocol::ships::{Ship, ShipMood, ShipPhase};
use protocol::site::Site;
use server::ServerOptions;

/// Ticks spent in each ship phase: inbound, landing, docked, departing.
pub const SHIP_CYCLE: [u64; 4] = [30, 120, 260, 100];
const WALKERS: usize = 5;
/// Ticks a walker waits at each corner.
const PAUSE_TICKS: u64 = 25;
/// Ticks between a walker's thoughts.
const THOUGHT_TICKS: u64 = 70;

pub struct PuppetsPlugin;

impl Plugin for PuppetsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PuppetState>()
            .add_systems(FixedUpdate, run_puppets.run_if(net::is_server));
    }
}

/// Marks entities the puppeteer owns.
#[derive(Component)]
pub struct Puppet;

#[derive(Component)]
struct Walker {
    loop_points: Vec<Vec3>,
    /// Index of the corner it is heading to.
    next: usize,
    speed: f32,
    paused_until: u64,
    thought_index: usize,
    next_thought: u64,
}

#[derive(Resource, Default)]
struct PuppetState {
    ship: Option<Entity>,
    cycle: u32,
    started: bool,
}

const THOUGHTS: [Thought; 6] = [
    Thought::Thirsty,
    Thought::Hungry,
    Thought::TooExpensive,
    Thought::OutOfStock,
    Thought::Satisfied,
    Thought::CannotReach,
];

fn run_puppets(
    mut commands: Commands,
    clock: Option<Res<GameClock>>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    site: Option<Res<Site>>,
    pads: Query<(Entity, &PlacedObject)>,
    mut state: ResMut<PuppetState>,
    mut ships: Query<&mut Ship, With<Puppet>>,
    mut walkers: Query<(&mut Walker, &mut PeonMotion, &mut PeonStatus), With<Puppet>>,
) {
    let Some(clock) = clock else { return };
    let tick = clock.tick;
    // Wait for a pad, or fall back to the site's focus after a while.
    let pad = pads
        .iter()
        .find(|(_, object)| {
            data.object(&object.def)
                .is_some_and(|def| def.kind == ObjectKind::LandingPad)
        })
        .map(|(entity, object)| {
            let socket = metas
                .get(&object.def)
                .and_then(|meta| meta.socket("ship"))
                .map_or(Vec3::ZERO, |s| s.translation());
            let yaw = object.rotation.yaw();
            (
                entity,
                object.center() + Quat::from_rotation_y(yaw) * socket,
                yaw,
            )
        });
    if !state.started {
        if pad.is_none() && tick < 100 {
            return;
        }
        let (pad_entity, berth, yaw) = pad.unwrap_or_else(|| {
            let focus = site.as_ref().map_or(Vec2::splat(40.0), |s| {
                Vec2::new(s.start_focus.0, s.start_focus.1)
            });
            (Entity::PLACEHOLDER, Vec3::new(focus.x, 0.0, focus.y), 0.0)
        });
        state.started = true;
        let ship_def = data
            .ships
            .first()
            .map_or("shuttle_small".into(), |d| d.id.clone());
        let ship = commands
            .spawn((
                Puppet,
                Replicated,
                Ship {
                    def: ship_def,
                    callsign: "PUPPET-1".into(),
                    phase: ShipPhase::Inbound,
                    phase_started: tick,
                    phase_ends: tick + SHIP_CYCLE[0],
                    pad: pad_entity,
                    berth,
                    yaw,
                    fuel_wanted: 300,
                    fuel_loaded: 0,
                    crew_total: WALKERS as u8,
                    crew_ashore: 0,
                    mood: ShipMood::Arriving,
                    recalled: false,
                    fee_paid: protocol::economy::Money::ZERO,
                    passengers_total: 0,
                    passengers_ashore: 0,
                },
            ))
            .id();
        state.ship = Some(ship);
        // A loop south-west of the berth, between the pad and the shop.
        // Clear of the demo's shop walls, bench and bins.
        let center = berth + Vec3::new(-8.0, 0.0, 7.0);
        let half = Vec2::new(3.5, 2.5);
        let corners = vec![
            center + Vec3::new(-half.x, 0.0, -half.y),
            center + Vec3::new(half.x, 0.0, -half.y),
            center + Vec3::new(half.x, 0.0, half.y),
            center + Vec3::new(-half.x, 0.0, half.y),
        ];
        for i in 0..WALKERS {
            let species = &data.species[i % data.species.len().max(1)];
            let start = i % corners.len();
            let pos = corners[start].lerp(corners[(start + 1) % corners.len()], 0.5);
            commands.spawn((
                Puppet,
                Replicated,
                Peon {
                    species: species.id.clone(),
                    name: species
                        .names
                        .get(i % species.names.len().max(1))
                        .cloned()
                        .unwrap_or_else(|| format!("Puppet {i}")),
                    role: PeonRole::Crew { ship },
                },
                PeonMotion {
                    pos,
                    heading: 0.0,
                    moving: true,
                    speed: species.walk_speed,
                },
                PeonStatus {
                    activity: Activity::Walking,
                    needs: Needs {
                        thirst: 40,
                        hunger: 60,
                        ..default()
                    },
                    thought: None,
                    thought_started: tick,
                    satisfaction: 60,
                },
                Walker {
                    loop_points: corners.clone(),
                    next: (start + 1) % corners.len(),
                    speed: species.walk_speed,
                    paused_until: 0,
                    thought_index: i,
                    next_thought: tick + 10 + i as u64 * 13,
                },
            ));
        }
        info!("puppets: a ship over the pad and {WALKERS} walkers");
        return;
    }

    // The ship's cycle.
    if let Some(entity) = state.ship
        && let Ok(mut ship) = ships.get_mut(entity)
    {
        if tick >= ship.phase_ends {
            let next = match ship.phase {
                ShipPhase::Inbound => ShipPhase::Landing,
                ShipPhase::Landing => ShipPhase::Docked,
                ShipPhase::Docked => ShipPhase::Departing,
                ShipPhase::Departing => ShipPhase::Inbound,
            };
            let index = match next {
                ShipPhase::Inbound => 0,
                ShipPhase::Landing => 1,
                ShipPhase::Docked => 2,
                ShipPhase::Departing => 3,
            };
            if next == ShipPhase::Inbound {
                state.cycle += 1;
                ship.callsign = format!("PUPPET-{}", state.cycle + 1);
                ship.fuel_loaded = 0;
                ship.mood = ShipMood::Arriving;
            }
            ship.phase = next;
            ship.phase_started = tick;
            ship.phase_ends = tick + SHIP_CYCLE[index];
            ship.crew_ashore = if next == ShipPhase::Docked {
                WALKERS as u8
            } else {
                0
            };
            if next == ShipPhase::Docked {
                ship.mood = ShipMood::Fuelling;
            }
        }
        if ship.phase == ShipPhase::Docked && ship.fuel_loaded < ship.fuel_wanted && tick % 2 == 0 {
            ship.fuel_loaded = (ship.fuel_loaded + 3).min(ship.fuel_wanted);
            if ship.fuel_loaded == ship.fuel_wanted {
                ship.mood = ShipMood::Served;
            }
        }
    }

    // Walkers go round their loop, pausing at corners.
    let dt = 0.1;
    for (mut walker, mut motion, mut status) in &mut walkers {
        if tick >= walker.next_thought {
            let thought = THOUGHTS[walker.thought_index % THOUGHTS.len()];
            walker.thought_index += 1;
            walker.next_thought = tick + THOUGHT_TICKS;
            status.thought = Some(thought);
            status.thought_started = tick;
            let wave = |offset: f32| (50.0 + 45.0 * ((tick as f32 * 0.01) + offset).sin()) as u8;
            status.needs = Needs {
                thirst: wave(walker.thought_index as f32),
                hunger: wave(walker.thought_index as f32 + 2.0),
                toilet: wave(walker.thought_index as f32 + 4.0),
                ..default()
            };
        }
        if tick < walker.paused_until {
            continue;
        }
        let target = walker.loop_points[walker.next];
        let to = target - motion.pos;
        let step = walker.speed * dt;
        if to.length() <= step {
            motion.pos = target;
            walker.next = (walker.next + 1) % walker.loop_points.len();
            walker.paused_until = tick + PAUSE_TICKS;
            let ahead = walker.loop_points[walker.next] - target;
            motion.heading = ahead.x.atan2(ahead.z);
            motion.moving = false;
            status.activity = Activity::Idle;
        } else {
            let dir = to / to.length();
            motion.pos += dir * step;
            motion.heading = dir.x.atan2(dir.z);
            if !motion.moving {
                motion.moving = true;
                status.activity = Activity::Walking;
            }
        }
    }
}

/// Which dev plugins a [`DevServer`] adds to its server app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevServerModes {
    /// `--demo-puppets`: [`PuppetsPlugin`].
    pub puppets: bool,
    /// `--demo`: [`crate::mess::DemoServerPlugin`].
    pub demo: bool,
    /// `--demo-mess`: [`crate::mess::MessPlugin`].
    pub mess: bool,
    /// `--demo-promenade`: [`crate::mess::DemoServerPlugin`] with the
    /// promenade's grant, and [`crate::mess::PromenadeServerPlugin`].
    pub promenade: bool,
    /// `--demo-crowd <n>`: [`CrowdPlugin`] with this many walkers.
    pub crowd: u32,
    /// `--instant-build`: build at once, without technicians, as the demos
    /// always do.
    pub instant_build: bool,
}

impl DevServerModes {
    pub fn any(&self) -> bool {
        self.puppets || self.demo || self.mess || self.promenade || self.crowd > 0
    }
}

/// `--demo-crowd <n>`: `n` puppet passengers walking little loops in a
/// block round the site's focus, for measuring what drawing many peons
/// costs. Needs [`PuppetsPlugin`], which walks them.
pub struct CrowdPlugin {
    pub count: u32,
}

#[derive(Resource)]
struct CrowdSize(u32);

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(CrowdSize(self.count))
            .add_systems(FixedUpdate, spawn_crowd.run_if(net::is_server));
    }
}

fn spawn_crowd(
    mut commands: Commands,
    clock: Option<Res<GameClock>>,
    data: Res<GameData>,
    site: Option<Res<Site>>,
    size: Res<CrowdSize>,
    mut done: Local<bool>,
) {
    let (Some(clock), Some(site)) = (clock, site) else {
        return;
    };
    if *done || clock.tick < 30 || data.species.is_empty() {
        return;
    }
    *done = true;
    let tick = clock.tick;
    let center = Vec2::new(site.start_focus.0, site.start_focus.1);
    let side = (size.0 as f32).sqrt().ceil() as u32;
    for i in 0..size.0 {
        let species = &data.species[i as usize % data.species.len()];
        let (gx, gz) = ((i % side) as f32, (i / side) as f32);
        let home = Vec3::new(
            center.x + (gx - side as f32 * 0.5) * 2.2,
            0.0,
            center.y + (gz - side as f32 * 0.5) * 2.2,
        );
        let corners = vec![
            home,
            home + Vec3::new(1.4, 0.0, 0.0),
            home + Vec3::new(1.4, 0.0, 1.4),
            home + Vec3::new(0.0, 0.0, 1.4),
        ];
        commands.spawn((
            Puppet,
            Replicated,
            Peon {
                species: species.id.clone(),
                name: format!("Crowd {i}"),
                role: PeonRole::Passenger {
                    ship: Entity::PLACEHOLDER,
                },
            },
            PeonMotion {
                pos: home,
                heading: 0.0,
                moving: true,
                speed: species.walk_speed,
            },
            PeonStatus {
                activity: Activity::Walking,
                satisfaction: 60,
                ..default()
            },
            Walker {
                loop_points: corners,
                next: 1,
                speed: species.walk_speed,
                paused_until: 0,
                thought_index: i as usize,
                next_thought: tick + 50 + i as u64 * 7,
            },
        ));
    }
    info!("crowd: {} puppet passengers walking round ({}, {})", size.0, center.x, center.y);
}

/// A server thread like `server::ServerHandle`, with extra plugins: used
/// for `--demo`, `--demo-puppets` and `--demo-mess`.
pub struct DevServer {
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DevServer {
    /// Starts a server thread with the puppets and waits until it listens.
    pub fn spawn_with_puppets(options: ServerOptions) -> Result<Self, String> {
        Self::spawn(
            options,
            DevServerModes {
                puppets: true,
                ..Default::default()
            },
        )
    }

    /// Starts a server thread with the chosen dev plugins and waits until
    /// it listens. The game starts on the empty lot, with no guide.
    pub fn spawn(options: ServerOptions, modes: DevServerModes) -> Result<Self, String> {
        Self::spawn_scenario(options, modes, sim::scenario::StartingScenario::default())
    }

    /// Starts a server thread whose new game begins with `scenario`, with
    /// the chosen dev plugins, and waits until it listens.
    pub fn spawn_scenario(
        options: ServerOptions,
        modes: DevServerModes,
        scenario: sim::scenario::StartingScenario,
    ) -> Result<Self, String> {
        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let flag = shutdown.clone();
        let thread = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || {
                let mut app = server::server_app(&options);
                info!(
                    "server: starting scenario {}{}",
                    scenario.id,
                    if scenario.guide { " with the guide" } else { "" }
                );
                app.insert_resource(scenario);
                // The demos build their port in an instant; any other
                // scenario run is built by technicians, as a game is.
                let scripted = modes.demo
                    || modes.promenade
                    || modes.puppets
                    || modes.crowd > 0
                    || modes.instant_build;
                if !scripted {
                    app.insert_resource(sim::build::Construction::Staffed);
                }
                if modes.puppets || modes.crowd > 0 {
                    app.add_plugins(PuppetsPlugin);
                }
                if modes.crowd > 0 {
                    app.add_plugins(CrowdPlugin { count: modes.crowd });
                }
                if modes.promenade {
                    app.add_plugins((
                        crate::mess::DemoServerPlugin {
                            grant: crate::mess::PROMENADE_GRANT,
                        },
                        crate::mess::PromenadeServerPlugin,
                    ));
                } else if modes.demo {
                    app.add_plugins(crate::mess::DemoServerPlugin::default());
                }
                if modes.mess {
                    app.add_plugins(crate::mess::MessPlugin);
                }
                server::run(app, &flag, options.exit_after, |result| {
                    let _ = ready_tx.send(result);
                });
            })
            .map_err(|err| format!("cannot start the server thread: {err}"))?;
        let addr = ready_rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "the server did not start in time".to_owned())??;
        Ok(Self {
            addr,
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for DevServer {
    fn drop(&mut self) {
        self.stop();
    }
}
