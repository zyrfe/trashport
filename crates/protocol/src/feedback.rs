//! Messages the server sends back about commands.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Sent to one client when the server refuses one of its commands. The
/// client shows `reason` in the HUD.
///
/// Registered as a replicon server message by the `net` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CommandRejected {
    pub reason: String,
}
