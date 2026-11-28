//! The grid's save section, after the design note it was built from.
//!
//! Design note: saving, loading, and the join snapshot. Written before the
//! `save` crate existed, as input for the pass that built it.
//!
//! The scope makes the save file and the join snapshot one format. Replicon
//! already sends joiners what is replicated; the save adds the server's own
//! state, including what clients never see, in one versioned file.
//!
//! # What must be captured, by crate
//!
//! - **clock**: `GameClock` (tick, speed). Every deadline elsewhere is an
//!   absolute tick, so the tick is saved first and never reset.
//! - **net**: who owned each player slot (`PlayerId`), since rooms and
//!   objects store an owner slot. Session entities are not saved.
//! - **grid**: `Site` (map id) and every chunk of `Grid` (floor and wall
//!   bytes). `FloorId` and `WallId` are positions in `floors.ron` and
//!   `walls.ron`, which only grow, so the bytes stay valid.
//! - **build**: every `PlacedObject` entity, with the components other crates
//!   hang on it (below).
//! - **rooms**: `Rooms::next_id`, each record's id, kind, name, owner, tiles
//!   and `RoomInputs`. The room map follows from the tiles.
//! - **fields**: the grime, litter and crust layers of `Fields`.
//! - **jobs**: the `JobBoard` (next id, every job with state, worker,
//!   progress, parked and shunned flags, the finished memory, `done`), and
//!   each worker's claim.
//! - **peons**: every peon (`Peon`, `PeonMotion`, `PeonStatus`, `Occupying`,
//!   `Brain` with its task and deadlines), staff (`Staff`, `Payroll` with the
//!   next `StaffId`), and `RoomLife`'s order queues, groups and counters.
//! - **ships**: each `Ship` with its `Visit`; `Traffic` (with the
//!   schedule); `Holding`.
//! - **economy**: `Wallet`, `Ledger`, `PortSettings`, each object's `Stock`
//!   with its pending deliveries (`StockSlot::incoming` and `due`), and each
//!   room's `RoomLedger` and served-today records.
//! - **grime**: each `Bin`, the litter waiting to be dropped
//!   (`PendingLitter`), the fractional carries, footfall, the ship phases
//!   last seen (or exhaust fires again for every docked ship), and the
//!   cleaning jobs posted.
//! - **wear**: `Condition`, `Upkeep`, `OutOfOrder`, `Breakdown`, `WearReport`.
//! - **pests**: each nest (`Nest`, `Colony`, `Undiscovered`), the breeding
//!   clock, `PestReport`.
//! - **profile**: the `Tracker` (reputation, class, history, decaying
//!   tallies, unpaid grants).
//! - **research**: the `Lab` (funding, points, progress, queue, completed).
//! - **Random number state**: the `fastrand` resources (`PeonRng`,
//!   `StaffRng`, `ShipRng`, `WearRng`, `PestRng`), saved by state rather than
//!   re-seeded, so a loaded game goes on as it would have.
//! - **Sender memories**: the values last sent through `SetRoomStaff` and
//!   `SetRoomQuality`, and state in `Local`s (economy's wages owed, research's
//!   quality sent). These should move into resources first.
//!
//! # What is recomputed on load
//!
//! `ObjectIndex`, `NavGrid` (with its links, regions and pads), `NavBlockers`
//! (from docked ships), flow fields, `RoomMap` and every room's status,
//! entrances and statistics, `RoomIndex`, chunk entities, the summaries
//! (`JobSummary`, `Cleanliness`, `StaffRoster`, `ResearchState`, `Modifiers`,
//! unlocks, `PortProfile`) and `PadBookings`. Loading rebuilds them by
//! running the ordinary systems once, as it already does for a new game.
//!
//! # Entities and versions
//!
//! Entity ids are not stable across a load, and state holds many of them
//! (job workers, ship pads, peon targets, claims). Give every saved entity a
//! save id, write references as save ids, and remap them on load. Behaviour
//! that reads `Entity::to_bits()` for tie-breaks and need timing must first
//! move to a stable key such as the save id, or loaded games will diverge.
//!
//! The file starts with a format version and the content it was saved
//! against (the ids of walls, floors, objects, rooms by position). Each crate
//! writes its own section, tagged by name, with serde defaults on every new
//! field, so a section can grow without a version bump. A version bump comes
//! with a migration function from the one before.
//!
//! # Recommended order of work
//!
//! 1. Stable save ids for entities; move `to_bits` tie-breaks and `Local`
//!    state onto them.
//! 2. A `save` crate: header, section trait, entity map. Grid, build and
//!    rooms first (a port that loads and looks right), then economy,
//!    research, profile and clock (keeps score), then ships, peons, jobs,
//!    grime, wear and pests (loads mid-shift).
//! 3. Join from a save: host a loaded game and let replicon send the rest.
//!
//! Headline: save only authoritative state, keyed by stable save ids rather
//! than entity bits, in per-crate sections under one versioned header, and
//! rebuild every index, map and summary by running the ordinary systems.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use protocol::coords::ChunkKey;
use protocol::site::Site;
use serde::{Deserialize, Serialize};

use crate::{Chunk, Grid, Layer};

/// One stored chunk: its key and each layer's bytes.
#[derive(Serialize, Deserialize)]
struct SavedChunk {
    key: ChunkKey,
    #[serde(with = "protocol::save::bytes")]
    floor: Vec<u8>,
    #[serde(with = "protocol::save::bytes")]
    wall_north: Vec<u8>,
    #[serde(with = "protocol::save::bytes")]
    wall_west: Vec<u8>,
}

/// The site and every chunk of the grid. Chunk entities are not saved: the
/// grid's own flush spawns them again in the first frame.
#[derive(Serialize, Deserialize)]
pub(crate) struct GridSection {
    site: Option<Site>,
    chunks: Vec<SavedChunk>,
}

impl Section for GridSection {
    const NAME: &'static str = "grid";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let grid = world.resource::<Grid>();
        let mut chunks: Vec<SavedChunk> = grid
            .chunks
            .iter()
            .filter(|(_, chunk)| !chunk.is_empty())
            .map(|(key, chunk)| SavedChunk {
                key: *key,
                floor: chunk.layer(Layer::Floor).to_vec(),
                wall_north: chunk.layer(Layer::WallNorth).to_vec(),
                wall_west: chunk.layer(Layer::WallWest).to_vec(),
            })
            .collect();
        chunks.sort_by_key(|c| c.key);
        Self {
            site: world.get_resource::<Site>().cloned(),
            chunks,
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        if let Some(saved) = self.site {
            match world.get_resource_mut::<Site>() {
                Some(mut site) => {
                    if site.map != saved.map {
                        warn!(
                            "the server was started on map `{}` and the save is on `{}`",
                            site.map, saved.map
                        );
                    }
                    *site = saved;
                }
                None => return Err("the world has no site".into()),
            }
        }
        let mut grid = world.resource_mut::<Grid>();
        for saved in self.chunks {
            let layers = vec![saved.floor, saved.wall_north, saved.wall_west];
            if layers
                .iter()
                .any(|l| l.len() != protocol::coords::CHUNK_AREA)
            {
                return Err(format!("chunk {:?} has the wrong size", saved.key));
            }
            grid.chunks.insert(saved.key, Chunk { layers });
            // Flushed like a change: the chunk's entity is spawned and
            // everything that follows the grid hears of it.
            grid.pending.entry(saved.key).or_default();
        }
        Ok(())
    }
}
