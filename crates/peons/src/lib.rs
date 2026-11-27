//! Everything that walks: staff and patrons, needs, pathfinding and jobs.
//!
//! Reserved for the next stage. The plugin is already in `sim::SimPlugins`,
//! so filling it in needs no shared wiring. Put shared types (replicated
//! components, commands) in `protocol::peons` and register them here. Add
//! tick logic to `FixedUpdate` in `clock::SimSet::Main`; it runs on the
//! server only. Read the grid through `grid::Grid` and react to
//! `grid::ChunkChanged` to invalidate paths.

use bevy::prelude::*;

pub struct PeonsPlugin;

impl Plugin for PeonsPlugin {
    fn build(&self, _app: &mut App) {}
}
