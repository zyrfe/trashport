//! Shared vocabulary for every Trashport crate: coordinates, ids, commands,
//! replicated components and data definitions.
//!
//! This crate holds types only. Behaviour lives in the area crates, which also
//! register these types with replicon. Each area has its own module here so
//! agents working on different areas edit different files.

pub mod build;
pub mod clock;
pub mod coords;
pub mod defs;
pub mod feedback;
pub mod model;
pub mod players;
pub mod site;

// Reserved for the next stage. Put the area's shared types in its module.
pub mod economy;
pub mod peons;
pub mod ships;

pub mod prelude {
    pub use crate::build::{BuildCommand, FloorId, PlacedObject, WallId};
    pub use crate::clock::{GameClock, GameSpeed, SetSpeed, SpeedRequest};
    pub use crate::coords::{
        CHUNK_AREA, CHUNK_SIZE, ChunkKey, Edge, EdgeAxis, LEVEL_HEIGHT, Level, Rotation, TilePos,
        TileRect, Vertex, WALL_HEIGHT, WALL_THICKNESS, WallRun, level_floor_y,
    };
    pub use crate::defs::{
        AssetCategory, FloorDef, Footprint, GameData, MapDef, ObjectDef, ObjectLayer, WallDef,
    };
    pub use crate::feedback::CommandRejected;
    pub use crate::model::{ModelBounds, ModelMeta, ModelSocket};
    pub use crate::players::{MAX_PLAYERS, Player, PlayerId};
    pub use crate::site::Site;
}
