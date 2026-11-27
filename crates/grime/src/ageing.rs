//! Grime over time: light grime fades, heavy grime left alone encrusts.
//!
//! - **Fading.** Every [`tuning::DECAY_TICKS`] each tile with less grime
//!   than [`tuning::DECAY_BELOW`] (too little to show) loses
//!   [`tuning::DECAY_POINTS`]. A faint film on a tile nobody walks on goes
//!   by itself; a walkway still builds up, because feet add faster.
//! - **Crust.** Every [`tuning::CRUST_TICKS`] (a game hour) each tile with
//!   at least [`CRUST_GRIME`] gains one hour of crust. At
//!   `protocol::grime::ENCRUSTED` hours it is encrusted: mopping leaves it at
//!   `protocol::grime::ENCRUSTED_GRIME` and only a deep clean clears it.
//!   Mopping a tile before then clears its crust. A tile whose grime is all
//!   gone, by fading or being swept, loses its crust too.
//!
//! - **Weather.** Out in the open, on tiles with no floor laid (bare
//!   ground and landing pads), the wind does a little of a janitor's work:
//!   every [`tuning::WIND_TICKS`] each such tile loses
//!   [`tuning::WIND_GRIME`] grime and one piece of litter. A one-pump stop
//!   with nobody to clean gets scruffy, not buried; a concourse, with floor
//!   laid, gets nothing from the wind and needs its janitors.
//!
//! In a port with a janitor a grimy tile is mopped within hours, so crust
//! never gets near `ENCRUSTED`; it is what happens to a port left alone
//! for days.

use bevy::prelude::*;
use fields::Fields;
use grid::Grid;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::grime::{CRUST_GRIME, ENCRUSTED_GRIME, is_encrusted};

use crate::{CRUST, GRIME, LITTER, tuning};

/// Fades light grime, lets the weather at open ground and grows crust on
/// heavy grime, on their schedules.
pub(crate) fn age_grime(clock: Res<GameClock>, grid: Res<Grid>, mut fields: ResMut<Fields>) {
    let now = clock.tick;
    if now == 0 {
        return;
    }
    if now.is_multiple_of(tuning::DECAY_TICKS) {
        fade(&mut fields);
    }
    if now.is_multiple_of(tuning::WIND_TICKS) {
        weather(&grid, &mut fields);
    }
    if now.is_multiple_of(tuning::CRUST_TICKS) {
        grow_crust(&mut fields);
    }
}

/// One fading step: light grime loses [`tuning::DECAY_POINTS`].
pub fn fade(fields: &mut Fields) {
    fields.map_nonzero(GRIME, |_, grime| {
        if grime < tuning::DECAY_BELOW {
            grime.saturating_sub(tuning::DECAY_POINTS)
        } else {
            grime
        }
    });
}

/// One gust of wind: every tile with no floor laid loses
/// [`tuning::WIND_GRIME`] grime and one piece of litter.
pub fn weather(grid: &Grid, fields: &mut Fields) {
    fields.map_nonzero(GRIME, |tile, grime| {
        if grid.has_floor(tile) {
            grime
        } else {
            grime.saturating_sub(tuning::WIND_GRIME)
        }
    });
    fields.map_nonzero(LITTER, |tile, litter| {
        if grid.has_floor(tile) {
            litter
        } else {
            litter - 1
        }
    });
}

/// One hour of crust: every tile at [`CRUST_GRIME`] or worse gains an hour.
/// Crust on a tile with no grime left goes, and an encrusted tile never
/// reads cleaner than `ENCRUSTED_GRIME`.
pub fn grow_crust(fields: &mut Fields) {
    let crusting: Vec<TilePos> = fields
        .nonzero(GRIME)
        .filter(|&(_, grime)| grime >= CRUST_GRIME)
        .map(|(tile, _)| tile)
        .collect();
    for tile in crusting {
        let crust = fields.get(CRUST, tile);
        if crust < u8::MAX {
            fields.set(CRUST, tile, crust + 1);
        }
    }
    let crusts: Vec<(TilePos, u8)> = fields.nonzero(CRUST).collect();
    for (tile, crust) in crusts {
        let grime = fields.get(GRIME, tile);
        if grime == 0 {
            fields.clear(CRUST, tile);
        } else if is_encrusted(crust) && grime < ENCRUSTED_GRIME {
            fields.set(GRIME, tile, ENCRUSTED_GRIME);
        }
    }
}
