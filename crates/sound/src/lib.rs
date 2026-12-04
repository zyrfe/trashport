//! Client soundscape driven by replicated activity and live shop receipts.
//! Bounded voices, camera-focus attenuation, real-time pitch, and soft loop fades.
mod synth;

use bevy::{audio::Volume, prelude::*};
use camera::{OrbitCamera, ViewLevel};
use net::ConnectionStatus;
use protocol::{
    build::PlacedObject,
    clock::GameClock,
    coords::level_floor_y,
    economy::ShopSale,
    peons::PeonMotion,
    ships::{Ship, ShipMood, ShipPhase},
    wear::OutOfOrder,
};
use std::collections::HashMap;

pub struct SoundPlugin;
impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SoundSettings>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (mix, trade_sounds).chain().after(camera::CameraSystems),
            );
    }
}

/// Local preferences, retained when returning to the menu or changing saves.
#[derive(Resource)]
pub struct SoundSettings {
    pub master: f32,
    pub effects: f32,
    pub ambience: f32,
    pub muted: bool,
}
impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            master: 0.65,
            effects: 0.8,
            ambience: 0.5,
            muted: false,
        }
    }
}

#[derive(Resource)]
struct Bank {
    clips: Vec<Handle<AudioSource>>,
    machines: HashMap<String, usize>,
}
#[derive(Component)]
struct Voice {
    key: (Entity, usize),
    gain: f32,
    remaining: Option<f32>,
}
struct Desired {
    key: (Entity, usize),
    gain: f32,
}
const MAX_LOOPS: usize = 20;
const MAX_STEPS: usize = 8;

fn setup(
    mut commands: Commands,
    mut sources: ResMut<Assets<AudioSource>>,
    root: Res<content::AssetsRoot>,
) {
    let machines = std::fs::read_to_string(root.join("data/sounds.ron"))
        .map_err(|e| e.to_string())
        .and_then(|text| ron::from_str::<HashMap<String, String>>(&text).map_err(|e| e.to_string()))
        .map(|map| {
            map.into_iter()
                .filter_map(|(id, family)| {
                    let kind = match family.as_str() {
                        "pump" => 2,
                        "compressor" => 3,
                        "cooking" => 4,
                        "motor" => 5,
                        "arcade" => 6,
                        _ => {
                            warn!("unknown sound family: {family}");
                            return None;
                        }
                    };
                    Some((id, kind))
                })
                .collect()
        })
        .unwrap_or_else(|e| {
            warn!("machine sounds unavailable: {e}");
            HashMap::new()
        });
    commands.insert_resource(Bank {
        clips: (0..synth::CLIP_COUNT)
            .map(|k| sources.add(synth::source(k)))
            .collect(),
        machines,
    });
}

/// Listen near the orbit focus, not high above the station at the camera itself.
fn attenuation(pos: Vec3, focus: Vec3, zoom: f32, ceiling: f32) -> f32 {
    if pos.y > ceiling + 1.0 {
        return 0.0;
    }
    let distance = pos.distance(focus);
    let range = (1.0 - distance / 45.0).clamp(0.0, 1.0);
    range * range * (35.0 / zoom.max(35.0)).sqrt()
}

fn mix(
    mut commands: Commands,
    time: Res<Time<Real>>,
    settings: Res<SoundSettings>,
    bank: Res<Bank>,
    status: Option<Res<ConnectionStatus>>,
    clock: Option<Res<GameClock>>,
    camera: Query<&OrbitCamera>,
    level: Res<ViewLevel>,
    ships: Query<(Entity, &Ship)>,
    machines: Query<(Entity, &PlacedObject), Without<OutOfOrder>>,
    peons: Query<(Entity, &PeonMotion)>,
    mut voices: Query<(
        Entity,
        &mut Voice,
        &mut PlaybackSettings,
        Option<&mut AudioSink>,
    )>,
) {
    let connected = status.as_deref() == Some(&ConnectionStatus::Connected);
    let running = connected && clock.as_ref().is_some_and(|c| c.speed.multiplier() > 0);
    let master = if settings.muted {
        0.0
    } else {
        settings.master.clamp(0.0, 1.0)
    };
    let effects = master * settings.effects.clamp(0.0, 1.0);
    let dt = time.delta_secs().min(0.1);
    let mut desired = Vec::new();
    let orbit = camera.iter().next().map(|c| c.current);
    if connected && master > 0.0 {
        desired.push(Desired {
            key: (Entity::PLACEHOLDER, 0),
            gain: master * settings.ambience.clamp(0.0, 1.0) * 0.55,
        });
    }
    if running
        && effects > 0.0
        && let Some(orbit) = orbit
    {
        let hear = |pos| {
            attenuation(
                pos,
                orbit.focus,
                orbit.distance,
                level_floor_y(level.current),
            )
        };
        for (entity, ship) in &ships {
            let (kind, power) = match ship.phase {
                ShipPhase::Inbound => (
                    1,
                    0.18 * ship.phase_progress(clock.as_ref().unwrap().tick as f64),
                ),
                ShipPhase::Landing => (1, 0.9),
                ShipPhase::Departing => (
                    1,
                    1.0 - 0.8 * ship.phase_progress(clock.as_ref().unwrap().tick as f64),
                ),
                ShipPhase::Docked if ship.mood == ShipMood::Fuelling => (2, 0.4),
                ShipPhase::Docked => (1, 0.08),
            };
            desired.push(Desired {
                key: (entity, kind),
                gain: effects * hear(ship.berth) * power,
            });
        }
        for (entity, object) in &machines {
            if let Some(&kind) = bank.machines.get(&object.def) {
                desired.push(Desired {
                    key: (entity, kind),
                    gain: effects * hear(object.center()) * 0.22,
                });
            }
        }
    }
    desired.retain(|d| d.gain > 0.002);
    desired.sort_by(|a, b| b.gain.total_cmp(&a.gain).then_with(|| a.key.cmp(&b.key)));
    desired.truncate(MAX_LOOPS);
    // Normalize dense scenes so twenty machines cannot swamp a shuttle.
    let total: f32 = desired
        .iter()
        .filter(|d| d.key.1 != 0)
        .map(|d| d.gain)
        .sum();
    for d in &mut desired {
        if d.key.1 != 0 {
            d.gain /= (total / 1.5).max(1.0);
        }
    }
    let mut existing = Vec::new();
    let mut steps = 0;
    let mut loop_count = 0;
    for (entity, mut voice, mut playback, sink) in &mut voices {
        if let Some(remaining) = &mut voice.remaining {
            *remaining -= dt;
            if *remaining <= 0.0 || !running || effects == 0.0 {
                commands.entity(entity).despawn();
            } else {
                steps += usize::from(matches!(voice.key.1, 7..=9));
                // Include live volume changes even for short one-shots.
                let gain = voice.gain * effects;
                playback.volume = Volume::Linear(gain);
                if let Some(mut sink) = sink {
                    sink.set_volume(Volume::Linear(gain));
                }
            }
            continue;
        }
        let target = desired
            .iter()
            .find(|d| d.key == voice.key)
            .map_or(0.0, |d| d.gain);
        voice.gain += (target - voice.gain) * (1.0 - (-dt * 9.0).exp());
        if !connected || (target == 0.0 && voice.gain < 0.001) {
            commands.entity(entity).despawn();
            continue;
        }
        loop_count += 1;
        existing.push(voice.key);
        // Mute immediately; fades are for sources entering/leaving the mix.
        let gain = if master == 0.0 { 0.0 } else { voice.gain };
        playback.volume = Volume::Linear(gain);
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(gain));
        }
    }
    for d in desired {
        if loop_count >= MAX_LOOPS {
            break;
        }
        if !existing.contains(&d.key) {
            commands.spawn((
                AudioPlayer::new(bank.clips[d.key.1].clone()),
                PlaybackSettings::LOOP
                    .with_volume(Volume::Linear(0.0))
                    .with_speed(if d.key.1 == 0 {
                        1.0
                    } else {
                        0.95 + (d.key.0.to_bits() % 101) as f32 * 0.001
                    }),
                Voice {
                    key: d.key,
                    gain: 0.0,
                    remaining: None,
                },
            ));
            loop_count += 1;
        }
    }
    if !running || effects == 0.0 {
        return;
    }
    let Some(orbit) = orbit else {
        return;
    };
    let now = time.elapsed_secs_f64();
    let mut walkers: Vec<_> = peons
        .iter()
        .filter(|(_, p)| p.moving && p.speed > 0.0)
        .map(|(e, p)| {
            (
                e,
                p,
                attenuation(
                    p.pos,
                    orbit.focus,
                    orbit.distance,
                    level_floor_y(level.current),
                ),
            )
        })
        .filter(|(_, _, gain)| *gain > 0.03)
        .collect();
    walkers.sort_by(|a, b| b.2.total_cmp(&a.2));
    for (entity, motion, gain) in walkers {
        if steps >= MAX_STEPS {
            break;
        }
        let phase = (entity.to_bits() % 997) as f64 / 997.0;
        let cadence = (motion.speed as f64 / 0.7).clamp(1.2, 3.2)
            * clock.as_ref().unwrap().speed.multiplier() as f64;
        let beat = (now * cadence + phase).floor();
        if beat == ((now - dt as f64) * cadence + phase).floor() {
            continue;
        }
        let kind = 7 + (entity.to_bits().wrapping_add(beat as u64) % 3) as usize;
        commands.spawn((
            AudioPlayer::new(bank.clips[kind].clone()),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(gain * effects * 0.18))
                .with_speed(0.92 + phase as f32 * 0.16),
            Voice {
                key: (entity, kind),
                gain: gain * 0.18,
                remaining: Some(0.3),
            },
        ));
        steps += 1;
    }
}

/// Meter readings are baselined on first sight so joining a game is silent.
#[derive(Default)]
struct TradeSounds {
    loaded: HashMap<Entity, u32>,
    next_register: f64,
    next_bell: f64,
}

fn trade_sounds(
    mut commands: Commands,
    mut sales: MessageReader<ShopSale>,
    ships: Query<(Entity, &Ship)>,
    mut state: Local<TradeSounds>,
    time: Res<Time<Real>>,
    settings: Res<SoundSettings>,
    bank: Res<Bank>,
    status: Option<Res<ConnectionStatus>>,
    clock: Option<Res<GameClock>>,
    camera: Query<&OrbitCamera>,
    level: Res<ViewLevel>,
) {
    if status.as_deref() != Some(&ConnectionStatus::Connected) {
        sales.clear();
        *state = TradeSounds::default();
        return;
    }
    let orbit = camera.iter().next().map(|camera| camera.current);
    let hear = |pos| {
        orbit.map_or(0.0, |pose| {
            attenuation(pos, pose.focus, pose.distance, level_floor_y(level.current))
        })
    };
    // Coalesce simultaneous sales or transfers to the nearest audible one.
    // Consume both inputs while muted or paused so they never play back later.
    let register_gain = sales
        .read()
        .map(|sale| hear(sale.at.center()))
        .fold(0.0, f32::max);
    let mut bell_gain = 0.0_f32;
    state.loaded.retain(|entity, _| ships.contains(*entity));
    for (entity, ship) in &ships {
        let before = state.loaded.insert(entity, ship.fuel_loaded);
        if ship.phase == ShipPhase::Docked && before.is_some_and(|litres| ship.fuel_loaded > litres)
        {
            bell_gain = bell_gain.max(hear(ship.berth));
        }
    }
    let effects = settings.master.clamp(0.0, 1.0) * settings.effects.clamp(0.0, 1.0);
    if settings.muted || effects == 0.0 || !clock.is_some_and(|c| c.speed.multiplier() > 0) {
        return;
    }

    let now = time.elapsed_secs_f64();
    let mut strike = |kind: usize, gain: f32, next: &mut f64, interval: f64| {
        if now < *next || gain * effects <= 0.002 {
            return;
        }
        *next = now + interval;
        commands.spawn((
            AudioPlayer::new(bank.clips[kind].clone()),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gain * effects)),
            Voice {
                key: (Entity::PLACEHOLDER, kind),
                gain,
                remaining: Some(synth::duration(kind)),
            },
        ));
    };
    strike(
        synth::CASH_REGISTER,
        register_gain * 0.80,
        &mut state.next_register,
        0.35,
    );
    strike(
        synth::PUMP_BELL,
        bell_gain * 0.60,
        &mut state.next_bell,
        0.55,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distance_zoom_and_hidden_floors_reduce_sound() {
        assert_eq!(attenuation(Vec3::ZERO, Vec3::ZERO, 35.0, 0.0), 1.0);
        assert_eq!(attenuation(Vec3::X * 46.0, Vec3::ZERO, 35.0, 0.0), 0.0);
        assert_eq!(attenuation(Vec3::Y * 4.0, Vec3::ZERO, 35.0, 0.0), 0.0);
        assert!(
            attenuation(Vec3::X * 10.0, Vec3::ZERO, 100.0, 0.0)
                < attenuation(Vec3::X * 10.0, Vec3::ZERO, 35.0, 0.0)
        );
    }
    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_millis(50),
            ))
            .init_resource::<SoundSettings>()
            .init_resource::<ViewLevel>()
            .insert_resource(ConnectionStatus::Connected)
            .insert_resource(GameClock::default())
            .insert_resource(Bank {
                clips: vec![Handle::default(); synth::CLIP_COUNT],
                machines: HashMap::from([("cold_store".into(), 3)]),
            })
            .add_message::<ShopSale>()
            .add_systems(Update, (mix, trade_sounds).chain());
        app.world_mut().spawn(OrbitCamera::default());
        app
    }

    fn voices_of(app: &mut App, kind: usize) -> Vec<Entity> {
        app.world_mut()
            .query::<(Entity, &Voice)>()
            .iter(app.world())
            .filter_map(|(entity, voice)| (voice.key.1 == kind).then_some(entity))
            .collect()
    }

    #[test]
    fn register_rings_for_live_audible_sales_and_coalesces_a_rush() {
        use protocol::coords::TilePos;
        let mut app = test_app();
        let sale = ShopSale {
            at: TilePos::new(0, 0, 0),
        };
        app.world_mut().write_message(ShopSale {
            at: TilePos::new(0, 0, 1),
        });
        app.update();
        assert!(voices_of(&mut app, synth::CASH_REGISTER).is_empty());
        for _ in 0..10 {
            app.world_mut().write_message(sale);
        }
        app.update();
        assert_eq!(voices_of(&mut app, synth::CASH_REGISTER).len(), 1);
        app.world_mut().resource_mut::<SoundSettings>().muted = true;
        app.world_mut().write_message(sale);
        app.update();
        app.world_mut().resource_mut::<SoundSettings>().muted = false;
        for _ in 0..20 {
            app.update();
        }
        assert!(voices_of(&mut app, synth::CASH_REGISTER).is_empty());
    }

    #[test]
    fn pump_bell_follows_fresh_litres_at_a_bounded_real_time_cadence() {
        let mut app = test_app();
        let entity = app
            .world_mut()
            .spawn(Ship {
                def: "shuttle".into(),
                callsign: "TEST".into(),
                phase: ShipPhase::Docked,
                phase_started: 0,
                phase_ends: 1000,
                pad: Entity::PLACEHOLDER,
                berth: Vec3::ZERO,
                yaw: 0.0,
                fuel_wanted: 500,
                fuel_loaded: 20,
                crew_total: 0,
                crew_ashore: 0,
                passengers_total: 0,
                passengers_ashore: 0,
                mood: ShipMood::Fuelling,
                recalled: false,
                fee_paid: protocol::economy::Money::ZERO,
            })
            .id();
        app.update();
        assert!(
            voices_of(&mut app, synth::PUMP_BELL).is_empty(),
            "no bell on joining"
        );
        let mut strikes = std::collections::HashSet::new();
        for _ in 0..40 {
            app.world_mut().get_mut::<Ship>(entity).unwrap().fuel_loaded += 4;
            app.update();
            strikes.extend(voices_of(&mut app, synth::PUMP_BELL));
        }
        assert_eq!(strikes.len(), 4, "four meter strikes across two seconds");
        for _ in 0..20 {
            app.update();
        }
        assert!(
            voices_of(&mut app, synth::PUMP_BELL).is_empty(),
            "a stalled pump is silent"
        );
        assert!(voices_of(&mut app, synth::CASH_REGISTER).is_empty());
    }

    #[test]
    fn busy_port_is_bounded_and_disconnect_cleans_up_without_audio_device() {
        use protocol::{
            coords::{Rotation, TilePos},
            defs::{Footprint, ObjectLayer},
        };
        let mut app = test_app();
        for _ in 0..100 {
            app.world_mut().spawn(PlacedObject {
                def: "cold_store".into(),
                origin: TilePos {
                    x: 0,
                    z: 0,
                    level: 0,
                },
                rotation: Rotation::default(),
                size: Footprint::new(1, 1),
                layer: ObjectLayer::Standard,
                owner: None,
            });
        }
        for _ in 0..5 {
            app.update();
        }
        let count = app.world_mut().query::<&Voice>().iter(app.world()).count();
        assert_eq!(count, MAX_LOOPS);
        let machines: Vec<_> = app
            .world_mut()
            .query_filtered::<Entity, With<PlacedObject>>()
            .iter(app.world())
            .collect();
        for entity in machines {
            app.world_mut().entity_mut(entity).insert(OutOfOrder);
        }
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(
            app.world_mut().query::<&Voice>().iter(app.world()).count(),
            1
        );
        app.world_mut().insert_resource(ConnectionStatus::Idle);
        app.update();
        assert_eq!(
            app.world_mut().query::<&Voice>().iter(app.world()).count(),
            0
        );
    }

    #[test]
    fn pause_stops_footsteps_and_machines_but_keeps_ambience() {
        let mut app = test_app();
        for _ in 0..30 {
            app.world_mut().spawn(PeonMotion {
                moving: true,
                speed: 2.0,
                ..default()
            });
        }
        for _ in 0..20 {
            app.update();
            assert!(
                app.world_mut()
                    .query::<&Voice>()
                    .iter(app.world())
                    .filter(|v| v.remaining.is_some())
                    .count()
                    <= MAX_STEPS
            );
        }
        app.world_mut().resource_mut::<GameClock>().speed = protocol::clock::GameSpeed::Paused;
        for _ in 0..30 {
            app.update();
        }
        let voices: Vec<_> = app
            .world_mut()
            .query::<&Voice>()
            .iter(app.world())
            .collect();
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].key.1, 0);
        app.world_mut().resource_mut::<SoundSettings>().muted = true;
        app.update();
        assert!(
            app.world_mut()
                .query::<&PlaybackSettings>()
                .iter(app.world())
                .all(|s| s.volume == Volume::Linear(0.0))
        );
    }
}
