//! Construction commands and the replicated placed-object component.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::{Level, Rotation, TilePos, TileRect, WallRun};
use crate::defs::{Footprint, ObjectLayer};
use crate::players::PlayerId;

/// A floor type: an index into `floors.ron`, starting at 1. 0 means no floor.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct FloorId(pub u8);

impl FloorId {
    pub const NONE: FloorId = FloorId(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// A wall type: an index into `walls.ron`, starting at 1. 0 means no wall.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct WallId(pub u8);

impl WallId {
    pub const NONE: WallId = WallId(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

/// A client's request to change the world. The server validates it and
/// applies it or answers with [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `build` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum BuildCommand {
    /// Lay `floor` on every tile of `rect`. Tiles that cannot take it are skipped.
    PlaceFloor { rect: TileRect, floor: FloorId },
    /// Remove the floor from every tile of `rect`. Tiles that must keep it are skipped.
    RemoveFloor { rect: TileRect },
    /// Build `wall` on every edge of `run`. Edges that cannot take it are skipped.
    PlaceWalls { run: WallRun, wall: WallId },
    /// Remove walls from every edge of `run`.
    RemoveWalls { run: WallRun },
    /// Place one object. `origin` is the minimum-corner tile of the rotated footprint.
    PlaceObject {
        def: String,
        origin: TilePos,
        rotation: Rotation,
    },
    /// Remove the object covering `tile`, preferring standing objects over ground ones.
    RemoveObject { tile: TilePos },
}

impl BuildCommand {
    /// The level the command acts on.
    pub fn level(&self) -> Level {
        match self {
            BuildCommand::PlaceFloor { rect, .. } | BuildCommand::RemoveFloor { rect } => {
                rect.level
            }
            BuildCommand::PlaceWalls { run, .. } | BuildCommand::RemoveWalls { run } => run.level(),
            BuildCommand::PlaceObject { origin, .. } => origin.level,
            BuildCommand::RemoveObject { tile } => tile.level,
        }
    }
}

/// An object standing on the grid. Spawned by the server with `Replicated`.
///
/// Immutable: to change an object, remove it and place a new one. Replicon
/// then always replicates it as an insertion, and observers on `Insert` and
/// `Remove` see every change.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq)]
#[component(immutable)]
pub struct PlacedObject {
    /// The object definition id in `objects.ron`.
    pub def: String,
    /// Minimum-corner tile of the rotated footprint.
    pub origin: TilePos,
    pub rotation: Rotation,
    /// Footprint after rotation: `w` along X, `d` along Z.
    pub size: Footprint,
    pub layer: ObjectLayer,
    /// Who placed it, if a player did.
    pub owner: Option<PlayerId>,
}

impl PlacedObject {
    /// Every tile under the object.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + use<> {
        footprint_rect(self.origin, self.size).tiles()
    }

    /// World position of the footprint centre on the object's floor. Models
    /// have their origin here.
    pub fn center(&self) -> Vec3 {
        footprint_center(self.origin, self.size)
    }

    pub fn covers(&self, tile: TilePos) -> bool {
        footprint_rect(self.origin, self.size).contains(tile)
    }
}

/// The tiles covered by a footprint whose minimum corner is `origin`.
pub fn footprint_rect(origin: TilePos, size: Footprint) -> TileRect {
    TileRect {
        level: origin.level,
        min_x: origin.x,
        min_z: origin.z,
        max_x: origin.x + size.w.max(1) as i32 - 1,
        max_z: origin.z + size.d.max(1) as i32 - 1,
    }
}

/// World centre of a footprint whose minimum corner is `origin`.
pub fn footprint_center(origin: TilePos, size: Footprint) -> Vec3 {
    Vec3::new(
        origin.x as f32 + size.w as f32 * 0.5,
        crate::coords::level_floor_y(origin.level),
        origin.z as f32 + size.d as f32 * 0.5,
    )
}

/// The origin that centres a footprint on `tile`, as the placement tool does.
pub fn origin_centered_on(tile: TilePos, size: Footprint) -> TilePos {
    tile.offset(-((size.w as i32 - 1) / 2), -((size.d as i32 - 1) / 2))
}
