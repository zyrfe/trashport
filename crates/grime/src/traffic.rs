//! Grime from feet, from using things, and from ship exhaust.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use build::ObjectIndex;
use fields::Fields;
use grid::Grid;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::peons::{ObjectUsed, Peon, PeonMotion, PeonRole};
use protocol::research::Modifiers;
use protocol::ships::{Ship, ShipPhase};

use crate::{GRIME, RoomFinder, Surface, buildup, surface, tile_under, tuning};

/// What the grime crate remembers about each walker. Server only.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Feet {
    /// The tile they were last on.
    tile: TilePos,
    /// Grime owed, below one unit.
    carry: f32,
    /// Dusty steps left after crossing sand.
    dust: u8,
    /// The tick they were last seen.
    seen: u64,
}

#[derive(Resource, Default, Debug)]
pub(crate) struct Walkers(pub(crate) HashMap<Entity, Feet>);

/// Grime owed from using objects, below one unit, across all uses.
#[derive(Resource, Default, Debug)]
pub(crate) struct UseCarry(pub(crate) f32);

/// How messy a peon is per step.
pub fn mess_factor(peon: &Peon) -> f32 {
    let species = tuning::SPECIES_MESS
        .iter()
        .find(|(id, _)| *id == peon.species)
        .map_or(tuning::DEFAULT_SPECIES_MESS, |(_, factor)| *factor);
    match peon.role {
        PeonRole::Staff { .. } => species * tuning::STAFF_MESS,
        _ => species,
    }
}

/// Lays grime where walking peons step onto a new tile.
pub(crate) fn foot_traffic(
    clock: Res<GameClock>,
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    rooms: RoomFinder,
    modifiers: Option<Res<Modifiers>>,
    peons: Query<(Entity, &Peon, &PeonMotion)>,
    mut walkers: ResMut<Walkers>,
    mut fields: ResMut<Fields>,
) {
    let now = clock.tick;
    let buildup = buildup(modifiers.as_deref());
    for (entity, peon, motion) in &peons {
        let tile = tile_under(motion.pos);
        let feet = walkers
            .0
            .entry(entity)
            .or_insert(Feet { tile, ..default() });
        feet.seen = now;
        if feet.tile == tile {
            continue;
        }
        // A step onto a new tile. The last step of a walk arrives with
        // `moving` already false, so it is not checked.
        feet.tile = tile;
        match surface(&grid, &index, tile) {
            Surface::Sand => feet.dust = tuning::DUST_STEPS,
            Surface::Void => {}
            Surface::Hard => {
                let mut amount = tuning::STEP_GRIME;
                if feet.dust > 0 {
                    feet.dust -= 1;
                    amount += tuning::DUST_GRIME;
                }
                feet.carry += amount * mess_factor(peon) * rooms.mess_at(tile) * buildup;
                let whole = feet.carry.floor();
                if whole >= 1.0 {
                    feet.carry -= whole;
                    fields.add(GRIME, tile, whole.min(255.0) as i16);
                }
            }
        }
    }
    walkers.0.retain(|_, feet| feet.seen == now);
}

/// Lays grime where peons used an object without buying anything: the
/// splashes round a toilet or a sink, crumbs on a seat.
pub(crate) fn use_mess(
    mut used: MessageReader<ObjectUsed>,
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    rooms: RoomFinder,
    modifiers: Option<Res<Modifiers>>,
    mut carry: ResMut<UseCarry>,
    mut fields: ResMut<Fields>,
) {
    let buildup = buildup(modifiers.as_deref());
    for use_ in used.read() {
        let tile = use_.at;
        if surface(&grid, &index, tile) != Surface::Hard {
            continue;
        }
        carry.0 += tuning::USE_GRIME * rooms.mess_at(tile) * buildup;
        let whole = carry.0.floor();
        if whole >= 1.0 {
            carry.0 -= whole;
            fields.add(GRIME, tile, whole.min(255.0) as i16);
        }
    }
}

/// The phase each ship was last seen in. Server only.
#[derive(Resource, Default, Debug)]
pub(crate) struct ShipPhases(pub(crate) HashMap<Entity, ShipPhase>);

/// Blasts grime around the berth when a ship touches down and lifts off.
pub(crate) fn ship_exhaust(
    grid: Res<Grid>,
    index: Res<ObjectIndex>,
    modifiers: Option<Res<Modifiers>>,
    ships: Query<(Entity, &Ship)>,
    mut phases: ResMut<ShipPhases>,
    mut fields: ResMut<Fields>,
) {
    let buildup = buildup(modifiers.as_deref());
    for (entity, ship) in &ships {
        let before = phases.0.insert(entity, ship.phase);
        if before == Some(ship.phase) {
            continue;
        }
        if matches!(ship.phase, ShipPhase::Docked | ShipPhase::Departing) {
            blast(&grid, &index, &mut fields, ship.berth, buildup);
        }
    }
    phases.0.retain(|entity, _| ships.contains(*entity));
}

/// Grime from one blast of exhaust centred on `at`, scaled by `scale`
/// (research's grime build-up).
pub fn blast(grid: &Grid, index: &ObjectIndex, fields: &mut Fields, at: Vec3, scale: f32) {
    let centre = tile_under(at);
    let reach = tuning::EXHAUST_RADIUS.ceil() as i32;
    for dz in -reach..=reach {
        for dx in -reach..=reach {
            let tile = centre.offset(dx, dz);
            let middle = tile.center();
            let distance = Vec2::new(middle.x - at.x, middle.z - at.z).length();
            if distance >= tuning::EXHAUST_RADIUS {
                continue;
            }
            let amount =
                (tuning::EXHAUST_GRIME * (1.0 - distance / tuning::EXHAUST_RADIUS) * scale).round();
            if amount >= 1.0 && surface(grid, index, tile) == Surface::Hard {
                fields.add(GRIME, tile, amount.min(255.0) as i16);
            }
        }
    }
}
