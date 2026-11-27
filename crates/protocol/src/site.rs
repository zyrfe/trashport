//! The landing site being played on.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::{Edge, Level, TilePos};
use crate::defs::MapDef;

/// The site chosen when the game was created. A replicated resource owned
/// by the server, so clients know the bounds before they validate a ghost.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Site {
    /// The map definition id.
    pub map: String,
    /// Buildable tiles along X.
    pub size_x: i32,
    /// Buildable tiles along Z.
    pub size_z: i32,
    /// Number of building levels, including the ground.
    pub levels: Level,
    /// Where cameras look first, in tiles.
    pub start_focus: (f32, f32),
}

impl Site {
    pub fn from_map(map: &MapDef) -> Self {
        Self {
            map: map.id.clone(),
            size_x: map.size.0 as i32,
            size_z: map.size.1 as i32,
            levels: map.levels.max(1),
            start_focus: map.start_focus,
        }
    }

    pub fn max_level(&self) -> Level {
        self.levels.saturating_sub(1)
    }

    /// Whether the site has this level.
    pub fn has_level(&self, level: Level) -> bool {
        level < self.levels
    }

    pub fn contains(&self, tile: TilePos) -> bool {
        tile.level < self.levels
            && (0..self.size_x).contains(&tile.x)
            && (0..self.size_z).contains(&tile.z)
    }

    /// Whether a wall can stand on this edge: both sides inside the site.
    pub fn contains_edge(&self, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        self.contains(a) && self.contains(b)
    }
}
