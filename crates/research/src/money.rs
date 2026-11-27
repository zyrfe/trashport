//! Asking for money from outside the `economy` crate.
//!
//! Research funding and class grants move money through
//! [`MoneyRequest`]: [`request`] triggers it, and the economy, which owns
//! the wallet and the ledger, moves the money, books it and answers.

use bevy::prelude::*;
use protocol::research::{MoneyOutcome, MoneyRequest};

/// Asks for money to move and answers what happened. Server only.
///
/// `Unhandled` comes back when nothing in the app owns the wallet (no
/// economy, as in some tests and tools). Nothing has moved then: callers
/// decide what that means. Research carries on unpaid-for; a class grant is
/// held and offered again later.
pub fn request(world: &mut World, mut request: MoneyRequest) -> MoneyOutcome {
    world.trigger_ref(&mut request);
    request.outcome()
}
