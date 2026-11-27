//! What peons notice about their surroundings as they walk: grime and
//! litter underfoot, and pest nests nearby.
//!
//! - Customers stepping onto a filthy or littered tile, or passing within
//!   [`tuning::NEST_DISGUST_RADIUS`] of a nest, are disgusted
//!   ([`Thought::Disgusted`]). Each time lowers what they will pay by
//!   [`tuning::DISGUST_TOLERANCE_PENALTY`] of their tolerance, and their
//!   satisfaction by `Feeling::Filth`, at most [`tuning::MAX_DISGUST`]
//!   times.
//! - Anyone stepping onto very grimy floor may slip ([`Thought::Slipped`]):
//!   they stop for [`tuning::SLIP_TICKS`], nothing worse.
//!
//! Only stepping onto a new tile is checked, so standing still costs nothing.

use protocol::fields::FieldKind;
use protocol::peons::{PeonMotion, PeonStatus, Thought};

use crate::{Brain, Surroundings, set_thought, tuning};

/// A customer's price tolerance after being disgusted `disgust` times.
pub fn disgusted_tolerance(tolerance: f64, disgust: u8) -> f64 {
    tolerance * (1.0 - tuning::DISGUST_TOLERANCE_PENALTY * disgust.min(tuning::MAX_DISGUST) as f64)
}

/// Whether a live nest is within the disgust radius of `tile`.
pub fn near_nest(world: &Surroundings, tile: protocol::coords::TilePos) -> bool {
    let r = tuning::NEST_DISGUST_RADIUS;
    world.nests.iter().any(|nest| {
        nest.tile.level == tile.level
            && (nest.tile.x - tile.x).abs() <= r
            && (nest.tile.z - tile.z).abs() <= r
    })
}

/// Checks the tile a walking peon has just stepped onto. `customer` peons
/// can be disgusted; anyone can slip.
pub fn notice(
    brain: &mut Brain,
    status: &mut PeonStatus,
    motion: &PeonMotion,
    customer: bool,
    world: &Surroundings,
    rng: &mut fastrand::Rng,
) {
    let tile = world.tile_at(motion.pos);
    if brain.last_tile == Some(tile) {
        return;
    }
    brain.last_tile = Some(tile);
    if !motion.moving {
        return;
    }
    let now = world.now;
    let (grime, litter) = world.fields.map_or((0, 0), |fields| {
        (
            fields.get(FieldKind::Grime, tile),
            fields.get(FieldKind::Litter, tile),
        )
    });
    if grime >= tuning::SLIP_GRIME && rng.f64() < tuning::SLIP_CHANCE {
        brain.stumble_until = now + tuning::SLIP_TICKS;
        set_thought(status, Thought::Slipped, now);
        return;
    }
    if !customer {
        return;
    }
    let cooled = brain
        .disgusted_at
        .is_none_or(|at| now.saturating_sub(at) >= tuning::DISGUST_COOLDOWN_TICKS);
    if !cooled {
        return;
    }
    let filthy = grime >= tuning::DISGUST_GRIME || litter >= tuning::DISGUST_LITTER;
    if filthy || near_nest(world, tile) {
        // Filth spoils a visit as far as it lowers what they will pay, and
        // no further: a walk across a grimy concourse is not a disaster.
        if brain.disgust < tuning::MAX_DISGUST {
            brain.mood.feel(crate::needs::Feeling::Filth);
        }
        brain.disgust = (brain.disgust + 1).min(tuning::MAX_DISGUST);
        brain.disgusted_at = Some(now);
        set_thought(status, Thought::Disgusted, now);
    }
}
