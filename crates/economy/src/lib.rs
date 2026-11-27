//! Goods, stock, prices, wallets and the ledger.
//!
//! Reserved for the next stage. The plugin is already in `sim::SimPlugins`,
//! so filling it in needs no shared wiring. Put shared types in
//! `protocol::economy` and register them here.
//!
//! Building costs money through two observers on the `build` crate's events
//! (add `build` as a dependency):
//!
//! - `On<build::BuildRequest>`: refuse with `request.event_mut().refuse(..)`
//!   when the player cannot pay `request.cost()`.
//! - `On<build::BuildApplied>`: deduct `cost` and record the owner.

use bevy::prelude::*;

pub struct EconomyPlugin;

impl Plugin for EconomyPlugin {
    fn build(&self, _app: &mut App) {}
}
