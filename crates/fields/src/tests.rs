use protocol::coords::{CHUNK_AREA, ChunkKey, TilePos, TileRect};
use protocol::fields::FieldKind;

use super::sync::{
    FieldTileChange, chunk_diff, decode_chunk, decode_diff, diff_len, encode_chunk, encode_diff,
    needs_send, snapshot_len,
};
use super::*;

const G: FieldKind = FieldKind::Grime;
const L: FieldKind = FieldKind::Litter;

fn rect(a: (i32, i32), b: (i32, i32), level: u8) -> TileRect {
    TileRect::from_corners(TilePos::new(a.0, a.1, level), TilePos::new(b.0, b.1, level))
}

#[test]
fn get_set_and_saturating_add() {
    let mut fields = Fields::default();
    let tile = TilePos::new(3, 4, 0);
    assert_eq!(fields.get(G, tile), 0);
    fields.set(G, tile, 10);
    assert_eq!(fields.get(G, tile), 10);
    assert_eq!(fields.get(L, tile), 0, "kinds are separate");
    assert_eq!(fields.add(G, tile, 5), 15);
    assert_eq!(fields.add(G, tile, -100), 0, "saturates at zero");
    assert_eq!(fields.add(G, tile, 300), 255, "saturates at 255");
    assert_eq!(fields.add(G, tile, i16::MAX), 255);
    assert_eq!(fields.add(G, tile, i16::MIN), 0);
    assert_eq!(fields.replace(G, tile, 7), 0);
    assert_eq!(fields.clear(G, tile), 7);
}

#[test]
fn empty_chunks_cost_nothing() {
    let mut fields = Fields::default();
    // Reading, clearing and subtracting from nothing allocate nothing.
    assert_eq!(fields.get(G, TilePos::new(400, 400, 2)), 0);
    fields.set(G, TilePos::new(400, 400, 2), 0);
    assert_eq!(fields.add(G, TilePos::new(-50, 9, 1), -3), 0);
    fields.clear_rect(G, rect((0, 0), (511, 511), 0));
    assert_eq!(fields.chunk_count(G), 0);
    assert!(!fields.has_unsent(), "no change was recorded");

    let a = TilePos::new(5, 5, 0);
    let b = TilePos::new(6, 5, 0);
    fields.set(G, a, 1);
    fields.set(G, b, 2);
    assert_eq!(fields.chunk_count(G), 1);
    assert_eq!(fields.chunk_count(L), 0);
    fields.set(G, a, 0);
    assert_eq!(fields.chunk_count(G), 1);
    fields.add(G, b, -2);
    assert_eq!(fields.chunk_count(G), 0, "a chunk that empties is dropped");
    assert_eq!(fields.count(G), 0);
}

#[test]
fn sums_and_maxima_cross_chunks_and_levels() {
    let mut fields = Fields::default();
    // Four tiles meeting at the corner of four chunks, plus one on another level.
    let corner = [
        (TilePos::new(31, 31, 0), 10),
        (TilePos::new(32, 31, 0), 20),
        (TilePos::new(31, 32, 0), 30),
        (TilePos::new(32, 32, 0), 40),
        (TilePos::new(-1, -1, 0), 5),
    ];
    for (tile, value) in corner {
        fields.set(G, tile, value);
    }
    fields.set(G, TilePos::new(32, 32, 1), 200);
    assert_eq!(fields.chunk_count(G), 6);

    let around = rect((30, 30), (33, 33), 0);
    assert_eq!(fields.sum_in(G, around), 100);
    assert_eq!(fields.max_in(G, around), 40);
    assert_eq!(fields.count_in(G, around), 4);
    let upstairs = rect((30, 30), (33, 33), 1);
    assert_eq!(fields.sum_in(G, upstairs), 200);
    assert_eq!(fields.max_in(G, upstairs), 200);
    // Negative coordinates and whole chunks.
    let big = rect((-64, -64), (95, 95), 0);
    assert_eq!(fields.sum_in(G, big), 105);
    assert_eq!(fields.max_in(G, big), 40);
    let left = rect((-1, -1), (31, 40), 0);
    assert_eq!(fields.sum_in(G, left), 45);
    assert_eq!(fields.max_in(G, rect((100, 100), (120, 120), 0)), 0);
    assert_eq!(fields.total(G), 305);
    assert_eq!(fields.count(G), 6);
}

#[test]
fn iteration_visits_only_what_is_stored() {
    let mut fields = Fields::default();
    let tiles = [
        TilePos::new(2, 3, 0),
        TilePos::new(40, 1, 0),
        TilePos::new(-3, 7, 0),
        TilePos::new(1, 1, 2),
    ];
    for (i, tile) in tiles.iter().enumerate() {
        fields.set(L, *tile, i as u8 + 1);
    }
    let all: Vec<(TilePos, u8)> = fields.nonzero(L).collect();
    assert_eq!(all.len(), 4);
    for (i, tile) in tiles.iter().enumerate() {
        assert!(all.contains(&(*tile, i as u8 + 1)));
    }
    // A fixed order: by chunk key, then tile index.
    let again: Vec<(TilePos, u8)> = fields.nonzero(L).collect();
    assert_eq!(all, again);

    let in_chunk: Vec<_> = fields.nonzero_in_chunk(L, ChunkKey::new(0, 0, 0)).collect();
    assert_eq!(in_chunk, vec![(TilePos::new(2, 3, 0), 1)]);
    assert_eq!(
        fields.nonzero_in_chunk(L, ChunkKey::new(9, 9, 0)).count(),
        0
    );
    let near: Vec<_> = fields.nonzero_in(L, rect((-5, 0), (5, 8), 0)).collect();
    assert_eq!(near.len(), 2);

    // Sweeping halves everything and drops what reaches zero.
    fields.map_nonzero(L, |_, v| v / 2);
    assert_eq!(fields.count(L), 3);
    assert_eq!(fields.get(L, tiles[3]), 2);
    assert_eq!(fields.get(L, tiles[0]), 0);
}

#[test]
fn chunk_counts_follow_changes() {
    let mut chunk = FieldChunk::default();
    assert!(chunk.is_empty());
    chunk.replace(5, 9);
    chunk.replace(6, 1);
    chunk.replace(5, 3);
    assert_eq!((chunk.nonzero(), chunk.sum(), chunk.max()), (2, 4, 3));
    assert_eq!(chunk.iter_nonzero().collect::<Vec<_>>(), [(5, 3), (6, 1)]);
    chunk.replace(5, 0);
    assert_eq!((chunk.nonzero(), chunk.sum()), (1, 1));
    let rebuilt = FieldChunk::from_values(Box::new(*chunk.values()));
    assert_eq!(rebuilt, chunk);
}

#[test]
fn changes_are_recorded_once_per_chunk() {
    let mut fields = Fields::default();
    fields.set(G, TilePos::new(1, 1, 0), 3);
    fields.set(G, TilePos::new(2, 1, 0), 3);
    fields.set(L, TilePos::new(2, 1, 0), 1);
    fields.set(G, TilePos::new(40, 1, 0), 3);
    fields.set(G, TilePos::new(40, 1, 0), 3);
    let touched = fields.take_touched();
    assert_eq!(touched.len(), 3);
    assert!(fields.take_touched().is_empty());
    assert_eq!(fields.take_unsent().len(), 3);
    assert!(!fields.has_unsent());
}

#[test]
fn generations_say_where_something_changed() {
    let mut fields = Fields::default();
    assert_eq!(fields.generation(), 0);
    let room = rect((2, 2), (6, 6), 0);
    let far = rect((100, 100), (104, 104), 0);
    fields.set(G, TilePos::new(3, 3, 0), 9);
    let seen = fields.generation();
    assert!(seen > 0);
    assert!(fields.changed_since(G, room, 0));
    assert!(!fields.changed_since(G, room, seen), "nothing new");
    // A change elsewhere moves the generation on but not the room's chunks.
    fields.set(G, TilePos::new(101, 101, 0), 9);
    assert!(fields.generation() > seen);
    assert!(!fields.changed_since(G, room, seen));
    assert!(fields.changed_since(G, far, seen));
    // Nor does another kind, or setting a value it already has.
    fields.set(L, TilePos::new(3, 3, 0), 1);
    fields.set(G, TilePos::new(3, 3, 0), 9);
    assert!(!fields.changed_since(G, room, seen));
    assert!(fields.changed_since(L, room, seen));
    // Emptying the chunk is a change too.
    fields.clear(G, TilePos::new(3, 3, 0));
    assert!(fields.changed_since(G, room, seen));
    assert_eq!(
        fields.chunk(G, ChunkKey::new(0, 0, 0)).map(|c| c.nonzero()),
        None
    );
    let crust = FieldKind::Crust;
    assert_eq!(crust.breakpoints(), [protocol::grime::ENCRUSTED]);
    assert!(needs_send(
        crust,
        protocol::grime::ENCRUSTED,
        protocol::grime::ENCRUSTED - 1
    ));
}

#[test]
fn chunks_encode_compactly_and_round_trip() {
    let mut values = Box::new([0u8; CHUNK_AREA]);
    assert_eq!(encode_chunk(&values), [0x80, 0x08, 0x00], "1024 zeros");
    assert_eq!(decode_chunk(&encode_chunk(&values)).unwrap(), values);
    values[0] = 7;
    values[500] = 255;
    values[501] = 1;
    values[1023] = 9;
    let encoded = encode_chunk(&values);
    assert!(encoded.len() < 16, "sparse chunks are small: {encoded:?}");
    assert_eq!(decode_chunk(&encoded).unwrap(), values);
    let full = Box::new([200u8; CHUNK_AREA]);
    assert_eq!(decode_chunk(&encode_chunk(&full)).unwrap(), full);
    assert!(snapshot_len(&full) <= CHUNK_AREA + 6);
    // Truncated and padded input is refused.
    assert!(decode_chunk(&encoded[..encoded.len() - 1]).is_none());
    let mut padded = encoded.clone();
    padded.push(0);
    assert!(decode_chunk(&padded).is_none());
    assert!(decode_chunk(&[]).is_none());
}

#[test]
fn quantised_sends_keep_the_mirror_close() {
    // Clearing is always sent; a faint new value waits for the quantum.
    assert!(needs_send(G, 0, 3));
    assert!(!needs_send(G, 1, 0));
    assert!(needs_send(G, G.quantum(), 0));
    assert!(needs_send(L, 1, 0));
    // Small drifts are not, until they reach the quantum.
    assert!(!needs_send(G, 12, 10));
    assert!(needs_send(G, 10 + G.quantum(), 10));
    // Litter sends every change.
    assert!(needs_send(L, 3, 2));
    // Crossing a stage threshold is always sent.
    let dusty = protocol::grime::GRIME_DUSTY;
    assert!(needs_send(G, dusty, dusty - 1));
    assert!(needs_send(G, dusty - 1, dusty));

    // Following any sequence of values, the mirror stays within bounds.
    let mut sent = 0u8;
    let mut value = 0u8;
    let mut rng = 0x1234_5678u32;
    for _ in 0..20_000 {
        rng = rng.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        let step = ((rng >> 16) % 7) as i16 - 3;
        value = (value as i16 + step).clamp(0, 255) as u8;
        if needs_send(G, value, sent) {
            sent = value;
        }
        assert!(value.abs_diff(sent) < G.quantum());
        assert!(value != 0 || sent == 0, "zero wherever the server is zero");
        assert_eq!(
            protocol::grime::GrimeStage::of(value),
            protocol::grime::GrimeStage::of(sent)
        );
    }
}

#[test]
fn diffs_carry_only_what_moved() {
    let sent = Box::new([10u8; CHUNK_AREA]);
    let mut values = sent.clone();
    values[3] = 11;
    values[4] = 30;
    values[1000] = 0;
    let diff = chunk_diff(G, &values, &sent);
    assert_eq!(
        diff,
        [
            FieldTileChange {
                index: 4,
                value: 30
            },
            FieldTileChange {
                index: 1000,
                value: 0
            },
        ]
    );
    // Gaps of 4 and 995: one byte and two, a value byte each, and a length.
    assert_eq!(diff_len(&diff), 1 + 2 + 3);
    let encoded = encode_diff(&diff);
    assert_eq!(encoded.len() + 1, diff_len(&diff));
    assert_eq!(decode_diff(&encoded).unwrap(), diff);
    // Neighbouring tiles cost two bytes each.
    let run: Vec<FieldTileChange> = (100..110)
        .map(|index| FieldTileChange { index, value: 9 })
        .collect();
    assert_eq!(diff_len(&run), 1 + 2 + 9 * 2);
    assert!(
        decode_diff(&[0x88, 0x08, 1]).is_none(),
        "index out of range"
    );
    assert!(decode_diff(&[3]).is_none(), "truncated");
}

mod replication {
    //! Server and client apps joined by replicon's test transport. The real
    //! UDP transport is tested in `crates/sim/tests/mess_fields.rs`.

    use std::time::Duration;

    use bevy::prelude::*;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use bevy_replicon::prelude::*;
    use bevy_replicon::test_app::ServerTestAppExt;
    use net::Role;
    use protocol::coords::TilePos;
    use protocol::fields::FieldKind;

    use crate::{FieldChunkChanged, Fields, FieldsPlugin};

    const FRAME: Duration = Duration::from_millis(50);

    fn app(role: Role) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            RepliconPlugins.set(ServerPlugin::new(PostUpdate)),
            FieldsPlugin,
        ))
        .insert_resource(role)
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app.finish();
        app
    }

    fn pair() -> (App, App) {
        let mut server = app(Role::Server);
        let mut client = app(Role::Client);
        server.connect_client(&mut client);
        (server, client)
    }

    fn frame(server: &mut App, client: &mut App) {
        server.update();
        server.exchange_with_client(client);
        client.update();
        server.exchange_with_client(client);
    }

    fn changes(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<FieldChunkChanged>>()
            .drain()
            .count()
    }

    #[test]
    fn mirror_follows_at_a_low_rate() {
        let (mut server, mut client) = pair();
        let tile = TilePos::new(10, 10, 0);
        // A value that changes every frame is sent at most every interval.
        let mut client_updates = 0;
        let mut last = 0;
        for i in 1..=40u8 {
            server
                .world_mut()
                .resource_mut::<Fields>()
                .set(FieldKind::Litter, tile, i);
            frame(&mut server, &mut client);
            let now = client
                .world()
                .resource::<Fields>()
                .get(FieldKind::Litter, tile);
            if now != last {
                client_updates += 1;
                last = now;
            }
            changes(&mut client);
        }
        // 40 frames of 50 ms is 2 s: about 8 sends at 4 a second.
        assert!(
            (6..=10).contains(&client_updates),
            "{client_updates} updates in 2 s"
        );
        for _ in 0..6 {
            frame(&mut server, &mut client);
        }
        assert_eq!(
            client
                .world()
                .resource::<Fields>()
                .get(FieldKind::Litter, tile),
            40,
            "and it settles on the latest value"
        );
        // Clearing the chunk drops it on the client.
        server
            .world_mut()
            .resource_mut::<Fields>()
            .clear(FieldKind::Litter, tile);
        let mut heard = 0;
        for _ in 0..6 {
            frame(&mut server, &mut client);
            heard += changes(&mut client);
        }
        let fields = client.world().resource::<Fields>();
        assert_eq!(fields.get(FieldKind::Litter, tile), 0);
        assert_eq!(fields.chunk_count(FieldKind::Litter), 0);
        assert_eq!(heard, 1, "the client heard of it once");
    }
}
