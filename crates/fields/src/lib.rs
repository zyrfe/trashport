//! Per-tile byte fields: grime, litter, crust, later wear and contamination.
//! Chunked sparse storage, low-rate replication, and the client's mirror.
//!
//! Tiles are not entities. [`Fields`] stores, per [`FieldKind`], 32x32
//! chunks of bytes, and only chunks with something in them. Every app has a
//! `Fields`: the server's is authoritative, a client's mirrors it, so code
//! reads values the same way on both.
//!
//! # Replication
//!
//! Fields change every tick, so they are not sent every tick. See [`sync`]:
//! changed chunks go out at most every [`SYNC_INTERVAL`] of real time
//! (4 a second), as diffs of the tiles that moved by at least the kind's
//! [`FieldKind::quantum`], crossed one of its [`FieldKind::breakpoints`]
//! or were cleared to zero, or whole when that is smaller. A client that
//! joins gets every chunk whole, with zero runs collapsed. A client's value
//! is within `quantum - 1` of the server's, zero wherever the server's is,
//! and in the same visible stage. Grime has a quantum of 6, litter of 1
//! (exact), crust of 12 with whether a tile is encrusted exact.
//!
//! Both sides raise [`FieldChunkChanged`] when a chunk changes, for
//! renderers and caches. Systems that summarise an area at a low rate can
//! instead remember [`Fields::generation`] and ask
//! [`Fields::changed_since`], which also works inside a fixed tick.
//!
//! # Sweeping
//!
//! Systems that sweep a field should visit only what is stored:
//! [`Fields::nonzero`], [`Fields::nonzero_in`], [`Fields::nonzero_in_chunk`]
//! and [`Fields::map_nonzero`] skip empty chunks and zero tiles.

mod save;
mod storage;
pub mod sync;

use std::time::Duration;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::{is_client, is_server};

pub use storage::{FieldChunk, Fields, chunks_overlapping};
pub use sync::{
    FieldChunkChanged, FieldChunkData, FieldChunkEntities, FieldChunkKey, FieldSync, FieldSyncStats,
};

/// The most often one chunk is sent to clients, in real time.
pub const SYNC_INTERVAL: Duration = Duration::from_millis(250);

pub struct FieldsPlugin;

/// The fields' replication pass, in `PostUpdate` on the server, before
/// replicon sends. Systems that change fields outside the fixed tick and
/// want the change in this frame's update run before it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldsSync;

impl Plugin for FieldsPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::FieldsSection>(app);
        app.init_resource::<Fields>()
            .init_resource::<FieldSync>()
            .init_resource::<FieldSyncStats>()
            .init_resource::<FieldChunkEntities>()
            .init_resource::<sync::MirrorEntities>()
            .add_message::<FieldChunkChanged>()
            .replicate::<FieldChunkKey>()
            .replicate_diff::<FieldChunkData>()
            .add_observer(sync::forget_removed_chunk)
            .configure_sets(
                PostUpdate,
                FieldsSync.before(ServerSystems::Send).run_if(is_server),
            )
            .add_systems(
                PostUpdate,
                (sync::announce_changes, sync::sync_chunks)
                    .chain()
                    .in_set(FieldsSync),
            )
            .add_systems(
                PreUpdate,
                sync::receive_chunks
                    .after(ClientSystems::Receive)
                    .run_if(is_client),
            );
    }
}

#[cfg(test)]
mod tests;
