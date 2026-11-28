//! The fields crate's save section: every chunk of every field.
//!
//! On load each chunk is stored and marked changed, so it is sent to
//! clients and raises `FieldChunkChanged` like any other change; the field
//! entities that replicate it are made again by the ordinary sync.

use ::save::{SaveEntities, Section};
use bevy::prelude::*;
use protocol::coords::{CHUNK_AREA, ChunkKey};
use protocol::fields::FieldKind;
use serde::{Deserialize, Serialize};

use crate::storage::{FieldChunk, Fields};

#[derive(Serialize, Deserialize)]
struct SavedChunk {
    kind: FieldKind,
    key: ChunkKey,
    #[serde(with = "protocol::save::bytes")]
    values: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct FieldsSection {
    chunks: Vec<SavedChunk>,
}

impl Section for FieldsSection {
    const NAME: &'static str = "fields";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let fields = world.resource::<Fields>();
        let mut chunks = Vec::new();
        for kind in FieldKind::ALL {
            let mut keys: Vec<(ChunkKey, &FieldChunk)> = fields
                .chunks(kind)
                .filter(|(_, chunk)| !chunk.is_empty())
                .collect();
            keys.sort_by_key(|(key, _)| *key);
            chunks.extend(keys.into_iter().map(|(key, chunk)| SavedChunk {
                kind,
                key,
                values: chunk.values().to_vec(),
            }));
        }
        Self { chunks }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        let mut fields = world.resource_mut::<Fields>();
        for saved in self.chunks {
            let values: Box<[u8; CHUNK_AREA]> = saved
                .values
                .into_boxed_slice()
                .try_into()
                .map_err(|_| format!("a {:?} chunk has the wrong size", saved.kind))?;
            fields.load_chunk(saved.kind, saved.key, FieldChunk::from_values(values));
        }
        Ok(())
    }
}
