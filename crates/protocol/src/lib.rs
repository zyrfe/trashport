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
pub mod economy;
pub mod entity_serde;
pub mod feedback;
pub mod fields;
pub mod grime;
pub mod jobs;
pub mod model;
pub mod peons;
pub mod pests;
pub mod players;
pub mod profile;
pub mod research;
pub mod rooms;
pub mod save;
pub mod scenario;
pub mod guide;
pub mod ships;
pub mod site;
pub mod wear;

pub mod prelude {
    pub use crate::build::{BuildCommand, FloorId, PlacedObject, StairsLayout, StairsSide, WallId};
    pub use crate::clock::{GameClock, GameSpeed, SetSpeed, SpeedRequest};
    pub use crate::coords::{
        CHUNK_AREA, CHUNK_SIZE, ChunkKey, Edge, EdgeAxis, LEVEL_HEIGHT, Level, Rotation, TilePos,
        TileRect, Vertex, WALL_HEIGHT, WALL_THICKNESS, WallRun, level_floor_y,
    };
    pub use crate::defs::{
        AssetCategory, FloorDef, Footprint, GameData, MapDef, ObjectDef, ObjectKind, ObjectLayer,
        WallDef,
    };
    pub use crate::economy::{
        EconomyCommand, GoodDef, GoodKind, Ledger, LedgerPeriod, Money, PortSettings, RoomLedger,
        RoomPeriod, Sold, Stock, StockDef, StockSlot, Wallet,
    };
    pub use crate::jobs::{
        JobFinished, JobId, JobKind, JobKindSummary, JobSpec, JobState, JobSummary, StaffRole,
    };
    pub use crate::feedback::CommandRejected;
    pub use crate::fields::FieldKind;
    pub use crate::grime::{Bin, Cleanliness, GrimeStage, JobPriority};
    pub use crate::model::{ModelBounds, ModelMeta, ModelSocket};
    pub use crate::peons::{
        Activity, Need, NeedGrowth, Needs, ObjectUsed, Occupying, Peon, PeonMotion, PeonRole,
        PeonStatus, RosterEntry, SpeciesDef, StaffCommand, StaffDef, StaffId, StaffMember,
        StaffRoster, StaffState, Thought,
    };
    pub use crate::players::{MAX_PLAYERS, Player, PlayerId};
    pub use crate::ships::{Ship, ShipDef, ShipMood, ShipPhase, Traffic};
    pub use crate::site::Site;
    pub use crate::pests::{Nest, PestDef, PestReport};
    pub use crate::wear::{Breakdown, Condition, OutOfOrder, WearReport};
    pub use crate::profile::{
        ClassRank, ClassReached, Objective, PortProfile, ProfileDefs, ReputationSignal,
    };
    pub use crate::research::{
        Bonus, Branch, Capability, Effect, Factor, Funding, Modifiers, MoneyRequest,
        ObjectUnlocks, PortCapabilities, ProjectDef, ProjectStatus, ResearchCommand, RoomUnlocks,
        ResearchCompleted, ResearchDefs, ResearchState,
    };
    pub use crate::rooms::{
        Doorway, Enclosure, Entrance, EntranceKind, Room, RoomChange, RoomChanged, RoomCommand,
        RoomEntrances, RoomId, RoomNeed, RoomProblem, RoomShape, RoomStats, RoomStatus,
        RoomTypeDef, SetRoomQuality, SetRoomStaff, Side, bay_walls, bay_walls_with,
    };
    pub use crate::scenario::{ScenarioDef, ScenarioInfo};
    pub use crate::guide::{
        BuildTool, GuideCommand, GuideCondition, GuidePointer, GuideState, GuideStep,
        GuideStepCompleted, HudPanel, InspectorControl, StepProgress, StepState,
    };
}
