//! Server-side dev modes for the mess wave. Nothing here runs on a client.
//!
//! - [`DemoServerPlugin`] (with `--demo`): the demo builds things that start
//!   locked and costs more than the starting money once staff are hired, so
//!   the demo's server turns the research build lock off and adds
//!   [`DEMO_GRANT`] to the wallet once, straight into the balance and not
//!   through the ledger. Both are dev-only and logged.
//! - [`MessPlugin`] (`--demo-mess`): fast-forwards the mess for screenshots.
//!   Once the demo's shop stands, it seeds grime in rings round the shop's
//!   open front (every stage, with soft edges), an encrusted patch beside
//!   them, and grime on the upstairs floor,
//!   scatters litter, fills a bin, wears a cabinet out so the wear rules
//!   break it, and plants one discovered nest. Everything goes through the
//!   real resources and components, so the normal rules take it from there:
//!   janitors clean, technicians repair, the nest grows or is cleared.
//!   It also adds two puppet visitors (real `Peon` components, moved here,
//!   not by the peons crate): one climbing up and down the demo's stairs
//!   with changing thoughts, one loitering in the room upstairs, so stairs
//!   and levels can be captured without waiting for staff to go up.

use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::{TilePos, level_floor_y};
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{Money, Stock, Wallet};
use protocol::fields::FieldKind;
use protocol::grime::Bin;
use sim::fields::Fields;
use sim::research::ResearchRules;
use sim::wear::Upkeep;

/// What the demo's server adds to the wallet, once.
pub const DEMO_GRANT: Money = Money::credits(9_000);
/// What the promenade demo's server adds to the wallet, once: enough for
/// the whole build, its staff and the first deliveries.
pub const PROMENADE_GRANT: Money = Money::credits(75_000);

/// The demo's server-side help: no research locks, and a grant.
pub struct DemoServerPlugin {
    pub grant: Money,
}

impl Default for DemoServerPlugin {
    fn default() -> Self {
        Self { grant: DEMO_GRANT }
    }
}

#[derive(Resource)]
struct DemoGrant(Money);

impl Plugin for DemoServerPlugin {
    fn build(&self, app: &mut App) {
        // Every frame from the start, before any command can arrive.
        app.insert_resource(DemoGrant(self.grant)).add_systems(
            PreUpdate,
            (unlock_for_demo, grant_for_demo).run_if(sim::net::is_server),
        );
    }
}

/// `--demo-promenade` on the server: passenger ships may come from the
/// start, and the first one is asked for early. Both are dev-only changes
/// to this server's own data and schedule, and are logged.
pub struct PromenadeServerPlugin;

impl Plugin for PromenadeServerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            (allow_passenger_ships, hurry_first_ship).run_if(sim::net::is_server),
        );
    }
}

/// Lets passenger ships come at the first traffic tier, and favours them.
fn allow_passenger_ships(data: Option<ResMut<GameData>>, mut done: Local<bool>) {
    if *done {
        return;
    }
    let Some(mut data) = data else { return };
    *done = true;
    let mut changed = Vec::new();
    for ship in &mut data.ships {
        if ship.passengers.1 > 0 {
            ship.min_tier = 1;
            ship.frequency = ship.frequency.max(1.0) * 10.0;
            changed.push(ship.id.clone());
        }
    }
    info!(
        "demo-promenade: passenger ships {changed:?} may come at tier 1 and are favoured (dev only)"
    );
}

/// Once both pads stand, brings the next arrival forward to a few seconds.
fn hurry_first_ship(
    data: Res<GameData>,
    clock: Option<Res<GameClock>>,
    traffic: Option<ResMut<protocol::ships::Traffic>>,
    pads: Query<&PlacedObject>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let (Some(clock), Some(mut traffic)) = (clock, traffic) else {
        return;
    };
    let count = pads
        .iter()
        .filter(|object| {
            data.object(&object.def)
                .is_some_and(|def| def.kind == ObjectKind::LandingPad)
        })
        .count();
    if count < 2 {
        return;
    }
    *done = true;
    let soon = clock.tick + 40;
    if traffic.next_arrival.is_none_or(|due| due > soon) {
        traffic.next_arrival = Some(soon);
    }
    info!("demo-promenade: first ship asked for at tick {soon} (dev only)");
}

fn unlock_for_demo(rules: Option<ResMut<ResearchRules>>, mut said: Local<bool>) {
    let Some(mut rules) = rules else { return };
    if rules.enforce_locks {
        rules.enforce_locks = false;
        if !*said {
            *said = true;
            info!("demo: research build locks off on this server (dev only)");
        }
    }
}

fn grant_for_demo(wallet: Option<ResMut<Wallet>>, grant: Res<DemoGrant>, mut done: Local<bool>) {
    if *done {
        return;
    }
    let Some(mut wallet) = wallet else { return };
    *done = true;
    wallet.balance += grant.0;
    info!(
        "demo: granted {} straight into the wallet (dev only, not in the ledger); balance {}",
        grant.0, wallet.balance
    );
}

/// `--demo-mess`: seeds the mess once the demo's shop stands.
pub struct MessPlugin;

impl Plugin for MessPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            FixedUpdate,
            (seed_mess, add_stair_puppets, walk_stairs)
                .chain()
                .run_if(sim::net::is_server),
        );
    }
}

/// A puppet walking the demo's stairs: up, a pause, down, a pause.
#[derive(Component)]
pub struct StairPuppet {
    layout: protocol::build::StairsLayout,
    /// Ticks per leg up or down, and pause at each end.
    leg: u64,
    pause: u64,
    started: u64,
    thought: usize,
}

/// Seconds a stair puppet takes per leg.
const STAIR_LEG_TICKS: u64 = 60;
const STAIR_PAUSE_TICKS: u64 = 30;

/// Where a stair walker is `t` ticks into its cycle: along the line from
/// the entry up to the landing, and whether it is moving up, down or not.
pub fn stair_cycle(t: u64, leg: u64, pause: u64) -> (f32, f32) {
    let cycle = 2 * (leg + pause);
    let t = t % cycle;
    if t < leg {
        (t as f32 / leg as f32, 1.0)
    } else if t < leg + pause {
        (1.0, 0.0)
    } else if t < 2 * leg + pause {
        (1.0 - (t - leg - pause) as f32 / leg as f32, -1.0)
    } else {
        (0.0, 0.0)
    }
}

fn walk_stairs(
    clock: Option<Res<GameClock>>,
    mut puppets: Query<(
        &mut StairPuppet,
        &mut protocol::peons::PeonMotion,
        &mut protocol::peons::PeonStatus,
    )>,
) {
    let Some(clock) = clock else { return };
    for (mut puppet, mut motion, mut status) in &mut puppets {
        let t = clock.tick.saturating_sub(puppet.started);
        let (along, going) = stair_cycle(t, puppet.leg, puppet.pause);
        let start = puppet.layout.start();
        let end = puppet.layout.end();
        let mut pos = start.lerp(end, along);
        pos.y = puppet.layout.height_at(pos);
        motion.pos = pos;
        motion.moving = going != 0.0;
        let dir = if going >= 0.0 { end - start } else { start - end };
        motion.heading = dir.x.atan2(dir.z);
        status.activity = if motion.moving {
            protocol::peons::Activity::Walking
        } else {
            protocol::peons::Activity::Idle
        };
        if t % 70 == 0 {
            const THOUGHTS: [protocol::peons::Thought; 3] = [
                protocol::peons::Thought::Disgusted,
                protocol::peons::Thought::Slipped,
                protocol::peons::Thought::Thirsty,
            ];
            status.thought = Some(THOUGHTS[puppet.thought % THOUGHTS.len()]);
            status.thought_started = clock.tick;
            puppet.thought += 1;
        }
    }
}

/// Adds the stair puppets once the demo's stairs stand.
fn add_stair_puppets(
    mut commands: Commands,
    clock: Option<Res<GameClock>>,
    data: Res<GameData>,
    objects: Query<&PlacedObject>,
    mut done: Local<bool>,
) {
    if *done {
        return;
    }
    let Some(clock) = clock else { return };
    let Some(stairs) = objects.iter().find(|object| {
        data.object(&object.def)
            .is_some_and(|def| def.kind == ObjectKind::Stairs)
    }) else {
        return;
    };
    *done = true;
    info!("demo-mess: two puppets on the stairs at {:?}", stairs.origin);
    spawn_stair_puppets(&mut commands, &data, stairs, clock.tick);
}

/// Spawns the stair puppets.
fn spawn_stair_puppets(
    commands: &mut Commands,
    data: &GameData,
    stairs: &PlacedObject,
    tick: u64,
) {
    let layout = protocol::build::StairsLayout::of(stairs);
    let species = |i: usize| {
        data.species
            .get(i % data.species.len().max(1))
            .map(|s| (s.id.clone(), s.walk_speed))
            .unwrap_or(("axolotl".into(), 1.2))
    };
    let (climber, speed) = species(1);
    commands.spawn((
        Replicated,
        protocol::peons::Peon {
            species: climber,
            name: "Stair Puppet".into(),
            role: protocol::peons::PeonRole::Crew {
                ship: Entity::PLACEHOLDER,
            },
        },
        protocol::peons::PeonMotion {
            pos: layout.start(),
            heading: 0.0,
            moving: true,
            speed,
        },
        protocol::peons::PeonStatus::default(),
        StairPuppet {
            layout,
            leg: STAIR_LEG_TICKS,
            pause: STAIR_PAUSE_TICKS,
            started: tick,
            thought: 0,
        },
    ));
    // Someone already upstairs, near the landing.
    let (loiterer, _) = species(3);
    let up = layout.landing.center() + Vec3::new(-1.6, 0.0, 0.4);
    commands.spawn((
        Replicated,
        protocol::peons::Peon {
            species: loiterer,
            name: "Upstairs Puppet".into(),
            role: protocol::peons::PeonRole::Crew {
                ship: Entity::PLACEHOLDER,
            },
        },
        protocol::peons::PeonMotion {
            pos: up,
            heading: std::f32::consts::FRAC_PI_2,
            moving: false,
            speed: 0.0,
        },
        protocol::peons::PeonStatus {
            thought: Some(protocol::peons::Thought::Satisfied),
            thought_started: tick,
            ..default()
        },
    ));
}

/// Where the mess centres: the shop's open front, in tiles.
pub const MESS_CENTRE: (f32, f32) = (86.5, 79.5);
/// The nest's tile: in the lee of the shop's south wall.
pub const NEST_TILE: TilePos = TilePos::new(84, 84, 0);

/// Grime for a tile at `distance` tiles from the mess centre: filthy in the
/// middle, then grimy, dusty and clean in rings.
pub fn grime_at_distance(distance: f32) -> u8 {
    (235.0 - distance * 19.0).clamp(0.0, 255.0) as u8
}

#[derive(Default)]
struct MessState {
    done: bool,
    waited: u32,
}

fn seed_mess(
    mut commands: Commands,
    clock: Option<Res<GameClock>>,
    data: Res<GameData>,
    mut fields: ResMut<Fields>,
    grid: Res<sim::grid::Grid>,
    objects: Query<(Entity, &PlacedObject, Option<&Stock>)>,
    mut bins: Query<&mut Bin>,
    mut upkeep: Query<&mut Upkeep>,
    mut state: Local<MessState>,
) {
    if state.done {
        return;
    }
    let Some(clock) = clock else { return };
    let mut sorted: Vec<_> = objects.iter().collect();
    sorted.sort_by_key(|(_, object, _)| object.origin);
    let kind_of = |object: &PlacedObject| data.object(&object.def).map(|def| def.kind);
    // The bin furthest east: out in the open, by the pad.
    let bin = sorted
        .iter()
        .rev()
        .find(|(entity, object, _)| kind_of(object) == Some(ObjectKind::Bin) && bins.contains(*entity))
        .map(|(entity, ..)| *entity);
    let cabinet = sorted
        .iter()
        .find(|(entity, object, stock)| {
            object.def == "drink_cabinet" && stock.is_some() && upkeep.contains(*entity)
        })
        .map(|(entity, ..)| *entity);
    // Wait for the demo to stand, but not for ever.
    state.waited += 1;
    if (bin.is_none() || cabinet.is_none()) && state.waited < 600 {
        return;
    }
    state.done = true;
    let (cx, cz) = MESS_CENTRE;
    let mut grimy = 0;
    for z in (cz as i32 - 13)..=(cz as i32 + 13) {
        for x in (cx as i32 - 13)..=(cx as i32 + 13) {
            let tile = TilePos::new(x, z, 0);
            let d = Vec2::new(x as f32 + 0.5 - cx, z as f32 + 0.5 - cz).length();
            // A little unevenness, so the rings are not perfect circles.
            let wobble = ((x * 7 + z * 13) % 5) as f32 - 2.0;
            let value = grime_at_distance(d + wobble * 0.25);
            if value > 0 {
                fields.set(FieldKind::Grime, tile, value);
                grimy += 1;
            }
        }
    }
    // An old, encrusted patch on the floor west of the middle, left grimy
    // for days: ordinary mopping will not shift it. Only floor holds grime.
    let mut crusted = 0;
    for z in (cz as i32 - 13)..=(cz as i32 + 13) {
        for x in (cx as i32 - 13)..=(cx as i32) {
            let tile = TilePos::new(x, z, 0);
            let d = Vec2::new(x as f32 + 0.5 - cx, z as f32 + 0.5 - cz).length();
            let ragged = ((x * 5 + z * 3) % 7) == 0;
            if !grid.has_floor(tile) || !(2.5..6.5).contains(&d) || ragged {
                continue;
            }
            fields.set(FieldKind::Crust, tile, protocol::grime::ENCRUSTED + 4);
            let grime = fields.get(FieldKind::Grime, tile).max(protocol::grime::ENCRUSTED_GRIME + 20);
            fields.set(FieldKind::Grime, tile, grime);
            crusted += 1;
        }
    }
    info!("demo-mess: {crusted} tiles encrusted (dev only)");
    // Exhaust grime on the landing pad, heaviest under the berth.
    for (_, object, _) in &sorted {
        if kind_of(object) != Some(ObjectKind::LandingPad) {
            continue;
        }
        let rect = protocol::build::footprint_rect(object.origin, object.size);
        let centre = object.center();
        for tile in rect.tiles() {
            let d = Vec2::new(tile.x as f32 + 0.5 - centre.x, tile.z as f32 + 0.5 - centre.z)
                .length();
            let value = (200.0 - d * 22.0).clamp(0.0, 255.0) as u8;
            if value > 0 {
                fields.set(FieldKind::Grime, tile, value);
            }
        }
    }
    // Upstairs gets dusty too, where there is floor.
    for z in 74..84 {
        for x in 80..90 {
            let tile = TilePos::new(x, z, 1);
            if grid.has_floor(tile) {
                fields.set(FieldKind::Grime, tile, 60 + ((x + z) % 4) as u8 * 30);
            }
        }
    }
    // Litter: a scatter by the entrance and the bench, more near the middle.
    let mut littered = 0;
    for z in (cz as i32 - 6)..=(cz as i32 + 6) {
        for x in (cx as i32 - 5)..=(cx as i32 + 7) {
            let h = (x.wrapping_mul(73_856_093) ^ z.wrapping_mul(19_349_663)).unsigned_abs();
            if h % 3 != 0 {
                continue;
            }
            let d = Vec2::new(x as f32 + 0.5 - cx, z as f32 + 0.5 - cz).length();
            let pieces = (5.0 - d * 0.6).max(1.0) as u8 + (h % 2) as u8;
            fields.set(FieldKind::Litter, TilePos::new(x, z, 0), pieces);
            littered += 1;
        }
    }
    if let Some(bin) = bin
        && let Ok(mut state) = bins.get_mut(bin)
    {
        state.fill = state.capacity;
    }
    if let Some(cabinet) = cabinet
        && let Ok(mut upkeep) = upkeep.get_mut(cabinet)
    {
        // Worn right out: the wear rules break it at their next update.
        upkeep.wear = protocol::wear::MAX_WEAR as f32;
    }
    let nest = data.pests.first().map(|def| {
        let (mut nest, colony) = sim::pests::new_nest(def, NEST_TILE, 18.0, clock.tick);
        nest.discovered = true;
        commands.spawn((nest, colony, Replicated));
        def.id.clone()
    });
    info!(
        "demo-mess: grime on {grimy} tiles round ({cx}, {cz}), litter on {littered}, bin {:?} filled, cabinet {:?} worn out, nest {:?} at {:?} (floor y {})",
        bin,
        cabinet,
        nest,
        NEST_TILE,
        level_floor_y(0),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::grime::{GRIME_DUSTY, GRIME_FILTHY, GRIME_GRIMY, GrimeStage};

    #[test]
    fn stair_walkers_go_up_wait_and_come_down() {
        assert_eq!(stair_cycle(0, 60, 30), (0.0, 1.0));
        assert_eq!(stair_cycle(30, 60, 30), (0.5, 1.0));
        assert_eq!(stair_cycle(70, 60, 30), (1.0, 0.0));
        assert_eq!(stair_cycle(120, 60, 30), (0.5, -1.0));
        assert_eq!(stair_cycle(170, 60, 30), (0.0, 0.0));
        assert_eq!(stair_cycle(180, 60, 30), (0.0, 1.0));
    }

    #[test]
    fn the_rings_cover_every_stage() {
        let stages: Vec<GrimeStage> = (0..16)
            .map(|d| GrimeStage::of(grime_at_distance(d as f32)))
            .collect();
        for stage in GrimeStage::ALL {
            assert!(stages.contains(&stage), "no {stage:?}");
        }
        assert!(grime_at_distance(0.0) >= GRIME_FILTHY);
        assert!(grime_at_distance(14.0) < GRIME_DUSTY);
        let _ = GRIME_GRIMY;
    }
}
