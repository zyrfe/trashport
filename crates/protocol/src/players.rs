//! Connected players.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Most players in one game.
pub const MAX_PLAYERS: usize = 8;

/// A player's number, 1 to [`MAX_PLAYERS`]. Freed when the player leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PlayerId(pub u8);

impl PlayerId {
    /// The player's colour as sRGB bytes.
    pub fn color(self) -> [u8; 3] {
        PLAYER_COLORS[(self.0.saturating_sub(1) as usize) % MAX_PLAYERS]
    }
}

/// One distinct colour per player slot.
pub const PLAYER_COLORS: [[u8; 3]; MAX_PLAYERS] = [
    [230, 90, 60],   // rust red
    [60, 160, 220],  // sky blue
    [240, 190, 50],  // hazard yellow
    [90, 190, 110],  // cactus green
    [180, 100, 210], // goo purple
    [240, 140, 40],  // tang orange
    [60, 200, 190],  // teal
    [230, 110, 160], // axolotl pink
];

/// A connected player. On the server it sits on replicon's client entity, so
/// `FromClient::client_id` leads straight to it. Replicated to every client.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub color: [u8; 3],
    /// The transport's id for this client. A client finds its own player by it.
    pub net_id: u64,
}
