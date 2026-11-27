//! Ship traffic: schedules, landing, docking, fuelling and departure.
//!
//! Reserved for the next stage. The plugin is already in `sim::SimPlugins`,
//! so filling it in needs no shared wiring. Put shared types in
//! `protocol::ships` and register them here. Add tick logic to
//! `FixedUpdate` in `clock::SimSet::Main`; it runs on the server only.
//! Landing pads are `protocol::build::PlacedObject`s with `def ==
//! "landing_pad"`; their sockets come from `content::ModelMetas`.

use bevy::prelude::*;

pub struct ShipsPlugin;

impl Plugin for ShipsPlugin {
    fn build(&self, _app: &mut App) {}
}
