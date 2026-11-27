//! Replication of fields: low-rate, quantised chunk updates.
//!
//! Each stored chunk of each field is also a replicated entity on the
//! server, carrying [`FieldChunkKey`] and [`FieldChunkData`]: the values
//! clients were last sent. Server code changes [`Fields`] only. Every
//! [`FieldSync::interval`] of real time, [`sync_chunks`] compares the
//! chunks changed since the last pass with what was sent and sends the
//! tiles that moved far enough (see [`needs_send`]):
//!
//! - as a diff of `(index, value)` pairs through replicon's diff API,
//! - or as a whole chunk when that is smaller,
//! - a chunk that became empty is despawned, and the client drops it.
//!
//! Replicon sends a client that has not seen a chunk, such as one that just
//! joined, the whole chunk; [`FieldChunkData`] serialises it with zero runs
//! collapsed, so sparse chunks are small.

use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use protocol::coords::{CHUNK_AREA, ChunkKey};
use protocol::fields::FieldKind;
use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::storage::{FieldChunk, Fields};

/// Raised where the values live, on the server when they change and on a
/// client when replicated values arrive, so renderers can update only what
/// changed. On the server it is raised once per frame per changed chunk, in
/// `PostUpdate`; on a client in `PreUpdate`, after replication.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldChunkChanged {
    pub kind: FieldKind,
    pub chunk: ChunkKey,
}

/// How often changed chunks are sent to clients. Server only.
#[derive(Resource, Clone, Debug)]
pub struct FieldSync {
    /// At most one update per chunk this often, in real time.
    pub interval: Duration,
    last: Option<Duration>,
}

impl Default for FieldSync {
    fn default() -> Self {
        Self::every(crate::SYNC_INTERVAL)
    }
}

impl FieldSync {
    pub fn every(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
        }
    }
}

/// What replication of fields has cost so far. Server only. `bytes` counts
/// the payload as it is serialised (postcard), without replicon's per-entity
/// framing or the transport's headers, once per update; every connected
/// client receives each update once.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldSyncStats {
    /// Passes that found something to send.
    pub passes: u64,
    /// Chunks sent whole: new ones, and changes bigger as a diff.
    pub snapshots: u64,
    /// Chunks sent as diffs.
    pub diffs: u64,
    /// Chunks that became empty and were dropped.
    pub removals: u64,
    /// Tiles sent in diffs.
    pub tiles: u64,
    pub bytes: u64,
}

/// Which field chunk a replicated field entity carries.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[component(immutable)]
pub struct FieldChunkKey {
    pub kind: FieldKind,
    pub chunk: ChunkKey,
}

/// The values of one field chunk as clients were last sent them. Changed
/// on the server only by [`sync_chunks`].
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct FieldChunkData(pub Box<[u8; CHUNK_AREA]>);

/// One tile of a [`FieldChunkData`] diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTileChange {
    /// [`protocol::coords::TilePos::local_index`].
    pub index: u16,
    pub value: u8,
}

/// The tiles of one chunk sent in one update, in index order. On the wire
/// each is the gap from the previous index as a varint, then the value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldDiff(pub Vec<FieldTileChange>);

impl Serialize for FieldDiff {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&encode_diff(&self.0))
    }
}

impl<'de> Deserialize<'de> for FieldDiff {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = deserializer.deserialize_bytes(Bytes)?;
        decode_diff(&bytes)
            .map(FieldDiff)
            .ok_or_else(|| de::Error::custom("malformed field diff"))
    }
}

/// Encodes changes sorted by index: gap varint, value, repeated.
pub fn encode_diff(diff: &[FieldTileChange]) -> Vec<u8> {
    let mut out = Vec::with_capacity(diff.len() * 2);
    let mut next = 0u32;
    for change in diff {
        let index = change.index as u32;
        push_varint(&mut out, index.saturating_sub(next));
        out.push(change.value);
        next = index + 1;
    }
    out
}

/// The inverse of [`encode_diff`]. `None` if the bytes are malformed.
pub fn decode_diff(bytes: &[u8]) -> Option<Vec<FieldTileChange>> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut next = 0u32;
    while at < bytes.len() {
        let index = next.checked_add(read_varint(bytes, &mut at)?)?;
        if index as usize >= CHUNK_AREA {
            return None;
        }
        let value = *bytes.get(at)?;
        at += 1;
        out.push(FieldTileChange {
            index: index as u16,
            value,
        });
        next = index + 1;
    }
    Some(out)
}

impl Diffable for FieldChunkData {
    type Diff = FieldDiff;

    fn apply_diff(&mut self, diff: &Self::Diff) -> Result<()> {
        for change in &diff.0 {
            let slot = self
                .0
                .get_mut(change.index as usize)
                .ok_or("field tile index out of range")?;
            *slot = change.value;
        }
        Ok(())
    }
}

impl Serialize for FieldChunkData {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&encode_chunk(&self.0))
    }
}

impl<'de> Deserialize<'de> for FieldChunkData {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bytes = deserializer.deserialize_bytes(Bytes)?;
        decode_chunk(&bytes)
            .map(FieldChunkData)
            .ok_or_else(|| de::Error::custom("malformed field chunk"))
    }
}

/// Reads a byte string, from formats that write bytes or sequences.
struct Bytes;

impl<'de> Visitor<'de> for Bytes {
    type Value = Vec<u8>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("encoded field bytes")
    }
    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
        Ok(v.to_vec())
    }
    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
        Ok(v)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
        let mut out = Vec::new();
        while let Some(byte) = seq.next_element::<u8>()? {
            out.push(byte);
        }
        Ok(out)
    }
}

/// Encodes a chunk as runs: a varint count of zeros, a varint count of
/// literal bytes, the literals; repeated until all tiles are covered.
pub fn encode_chunk(values: &[u8; CHUNK_AREA]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < CHUNK_AREA {
        let zeros = values[i..].iter().take_while(|&&v| v == 0).count();
        i += zeros;
        let literals = values[i..].iter().take_while(|&&v| v != 0).count();
        push_varint(&mut out, zeros as u32);
        push_varint(&mut out, literals as u32);
        out.extend_from_slice(&values[i..i + literals]);
        i += literals;
    }
    out
}

/// The inverse of [`encode_chunk`]. `None` if the bytes are malformed.
pub fn decode_chunk(bytes: &[u8]) -> Option<Box<[u8; CHUNK_AREA]>> {
    let mut values = Box::new([0u8; CHUNK_AREA]);
    let mut i = 0;
    let mut at = 0;
    while i < CHUNK_AREA {
        let zeros = read_varint(bytes, &mut at)? as usize;
        let literals = read_varint(bytes, &mut at)? as usize;
        i = i.checked_add(zeros)?;
        let end = i.checked_add(literals)?;
        if end > CHUNK_AREA || at + literals > bytes.len() {
            return None;
        }
        values[i..end].copy_from_slice(&bytes[at..at + literals]);
        at += literals;
        i = end;
        if zeros == 0 && literals == 0 {
            return None;
        }
    }
    (i == CHUNK_AREA && at == bytes.len()).then_some(values)
}

fn push_varint(out: &mut Vec<u8>, mut n: u32) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

fn read_varint(bytes: &[u8], at: &mut usize) -> Option<u32> {
    let mut n = 0u32;
    for shift in (0..35).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        n |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            return Some(n);
        }
    }
    None
}

/// Bytes a varint takes, as postcard writes it.
pub(crate) fn varint_len(n: u32) -> usize {
    match n {
        0..=0x7f => 1,
        0x80..=0x3fff => 2,
        0x4000..=0x1f_ffff => 3,
        _ => 4,
    }
}

/// Bytes a whole chunk takes on the wire.
pub fn snapshot_len(values: &[u8; CHUNK_AREA]) -> usize {
    let encoded = encode_chunk(values).len();
    varint_len(encoded as u32) + encoded
}

/// Bytes a diff takes on the wire. `diff` is in index order.
pub fn diff_len(diff: &[FieldTileChange]) -> usize {
    let mut next = 0u32;
    let encoded: usize = diff
        .iter()
        .map(|change| {
            let index = change.index as u32;
            let len = varint_len(index.saturating_sub(next)) + 1;
            next = index + 1;
            len
        })
        .sum();
    varint_len(encoded as u32) + encoded
}

/// Whether a tile whose clients hold `sent` must be sent `value`.
///
/// Yes when it is cleared to zero, crosses one of the kind's breakpoints,
/// or has moved by the kind's quantum. So a client's value is within
/// `quantum - 1` of the server's, zero wherever the server's is, and on the
/// right side of every breakpoint. A tile that is not yet a quantum above
/// zero may still read zero on a client.
pub fn needs_send(kind: FieldKind, value: u8, sent: u8) -> bool {
    if value == sent {
        return false;
    }
    value == 0
        || value.abs_diff(sent) >= kind.quantum()
        || kind
            .breakpoints()
            .iter()
            .any(|&b| (value >= b) != (sent >= b))
}

/// The tiles of a chunk that must be sent.
pub fn chunk_diff(
    kind: FieldKind,
    values: &[u8; CHUNK_AREA],
    sent: &[u8; CHUNK_AREA],
) -> Vec<FieldTileChange> {
    values
        .iter()
        .zip(sent.iter())
        .enumerate()
        .filter(|(_, (value, sent))| needs_send(kind, **value, **sent))
        .map(|(index, (&value, _))| FieldTileChange {
            index: index as u16,
            value,
        })
        .collect()
}

/// Server: the replicated entity of each field chunk.
#[derive(Resource, Default, Debug)]
pub struct FieldChunkEntities(pub HashMap<(FieldKind, ChunkKey), Entity>);

/// Client: which replicated entity each mirrored chunk came from.
#[derive(Resource, Default, Debug)]
pub(crate) struct MirrorEntities(HashMap<(FieldKind, ChunkKey), Entity>);

/// Server: raises [`FieldChunkChanged`] for every chunk changed since the
/// last frame.
pub(crate) fn announce_changes(
    mut fields: ResMut<Fields>,
    mut changed: MessageWriter<FieldChunkChanged>,
) {
    for (kind, chunk) in fields.take_touched() {
        changed.write(FieldChunkChanged { kind, chunk });
    }
}

/// Server: sends the chunks changed since the last pass, at most once per
/// [`FieldSync::interval`].
pub fn sync_chunks(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut sync: ResMut<FieldSync>,
    mut fields: ResMut<Fields>,
    mut entities: ResMut<FieldChunkEntities>,
    mut sent: Query<&mut FieldChunkData>,
    mut stats: ResMut<FieldSyncStats>,
) {
    if !fields.has_unsent() {
        return;
    }
    let now = time.elapsed();
    if sync.last.is_some_and(|last| now < last + sync.interval) {
        return;
    }
    sync.last = Some(now);
    stats.passes += 1;
    for (kind, key) in fields.take_unsent() {
        let entity = entities.0.get(&(kind, key)).copied();
        match (fields.chunk(kind, key), entity) {
            (None, None) => {}
            (None, Some(entity)) => {
                commands.entity(entity).despawn();
                entities.0.remove(&(kind, key));
                stats.removals += 1;
            }
            (Some(chunk), None) => {
                let values = Box::new(*chunk.values());
                stats.snapshots += 1;
                stats.bytes += snapshot_len(&values) as u64;
                let entity = commands
                    .spawn((
                        Replicated,
                        FieldChunkKey { kind, chunk: key },
                        FieldChunkData(values),
                    ))
                    .id();
                entities.0.insert((kind, key), entity);
            }
            (Some(chunk), Some(entity)) => {
                let Ok(mut data) = sent.get_mut(entity) else {
                    continue;
                };
                let diff = chunk_diff(kind, chunk.values(), &data.0);
                if diff.is_empty() {
                    continue;
                }
                let as_diff = diff_len(&diff);
                let whole = snapshot_len(chunk.values());
                if whole < as_diff {
                    // Mutating outside the diff API makes replicon send the
                    // whole component.
                    *data.0 = *chunk.values();
                    stats.snapshots += 1;
                    stats.bytes += whole as u64;
                } else {
                    stats.diffs += 1;
                    stats.tiles += diff.len() as u64;
                    stats.bytes += as_diff as u64;
                    commands
                        .entity(entity)
                        .apply_diff::<FieldChunkData>(FieldDiff(diff));
                }
            }
        }
    }
}

/// Client: copies replicated chunks into the [`Fields`] mirror.
pub(crate) fn receive_chunks(
    chunks: Query<(Entity, &FieldChunkKey, &FieldChunkData), Changed<FieldChunkData>>,
    mut fields: ResMut<Fields>,
    mut mirror: ResMut<MirrorEntities>,
    mut changed: MessageWriter<FieldChunkChanged>,
) {
    for (entity, key, data) in &chunks {
        fields.insert_chunk(key.kind, key.chunk, FieldChunk::from_values(data.0.clone()));
        mirror.0.insert((key.kind, key.chunk), entity);
        changed.write(FieldChunkChanged {
            kind: key.kind,
            chunk: key.chunk,
        });
    }
}

/// Client: a chunk the server dropped is dropped from the mirror too.
pub(crate) fn forget_removed_chunk(
    remove: On<Remove<FieldChunkData>>,
    role: Option<Res<net::Role>>,
    keys: Query<&FieldChunkKey>,
    mut fields: ResMut<Fields>,
    mut mirror: ResMut<MirrorEntities>,
    mut changed: MessageWriter<FieldChunkChanged>,
) {
    if role.is_none_or(|role| *role != net::Role::Client) {
        return;
    }
    let Ok(key) = keys.get(remove.entity) else {
        return;
    };
    let slot = (key.kind, key.chunk);
    if mirror.0.get(&slot) == Some(&remove.entity) {
        mirror.0.remove(&slot);
        fields.remove_chunk(key.kind, key.chunk);
        changed.write(FieldChunkChanged {
            kind: key.kind,
            chunk: key.chunk,
        });
    }
}
