//! Tile fields over the real transport: a server app and client apps in one
//! process, talking UDP on localhost as `cargo run -p game` does.
//!
//! The fields are painted by the tests, so the simulation is kept from
//! touching them: the game is paused while a single player is connected,
//! the painted area is floored (bare sand holds no grime and is swept), and
//! the clock is set just past the hour so no hourly fading or crusting runs
//! in the short while a second player keeps the game going. Replication
//! runs on real time and does not stop for a pause.

use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy_replicon::prelude::*;
use sim::SimPlugins;
use sim::fields::{FieldChunkChanged, FieldChunkData, FieldChunkKey, FieldSyncStats, Fields};
use sim::grid::Grid;
use sim::net::{ListenAddr, LocalPlayer, NetMode, NetPlugin};
use sim::protocol::build::FloorId;
use sim::protocol::clock::{GameClock, GameSpeed, SetSpeed};
use sim::protocol::coords::{ChunkKey, TilePos, TileRect};
use sim::protocol::fields::FieldKind;
use sim::protocol::grime::GrimeStage;
use sim::protocol::site::Site;

fn app(mode: NetMode) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, SimPlugins.set(NetPlugin { mode })));
    app.finish();
    app.cleanup();
    app
}

fn join(server: &App) -> App {
    let port = server.world().resource::<ListenAddr>().0.port();
    let mut client = app(NetMode::Join {
        addr: SocketAddr::new(Ipv4Addr::LOCALHOST.into(), port),
    });
    client.init_resource::<ClientReplicationStats>();
    client
}

fn connected(app: &mut App) -> bool {
    app.world().resource::<LocalPlayer>().entity.is_some()
        && app.world().get_resource::<Site>().is_some()
}

/// Updates every app until `done` holds for the last one, or panics.
fn run_until(apps: &mut [&mut App], what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for app in apps.iter_mut() {
            app.update();
        }
        if done(apps.last_mut().unwrap()) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Updates every app for `time` of real time.
fn run_for(apps: &mut [&mut App], time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        for app in apps.iter_mut() {
            app.update();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Pauses the game from the only client.
fn pause(server: &mut App, client: &mut App) {
    client
        .world_mut()
        .write_message(SetSpeed(GameSpeed::Paused));
    run_until(&mut [server, client], "the pause", |client| {
        client
            .world()
            .get_resource::<GameClock>()
            .is_some_and(|clock| clock.speed == GameSpeed::Paused)
    });
}

/// Pauses the game from the only client, floors `area` on the server on
/// levels 0 and 1, and sets the clock just past an hour.
fn quiet_port(server: &mut App, client: &mut App, area: TileRect) {
    pause(server, client);
    {
        let mut grid = server.world_mut().resource_mut::<Grid>();
        for level in 0..2 {
            for tile in (TileRect { level, ..area }).tiles() {
                grid.set_floor(tile, FloorId(1));
            }
        }
    }
    let tick = server.world().resource::<GameClock>().tick;
    let hour = sim::grime::tuning::HOUR_TICKS;
    server.world_mut().resource_mut::<GameClock>().tick = (tick / hour + 1) * hour + 1;
}

/// Every non-zero tile of `kind` in `a` and `b`, paired by tile.
fn pairs(a: &Fields, b: &Fields, kind: FieldKind) -> Vec<(TilePos, u8, u8)> {
    let mut tiles: Vec<TilePos> = a
        .nonzero(kind)
        .chain(b.nonzero(kind))
        .map(|(t, _)| t)
        .collect();
    tiles.sort();
    tiles.dedup();
    tiles
        .into_iter()
        .map(|t| (t, a.get(kind, t), b.get(kind, t)))
        .collect()
}

fn same(server: &App, client: &App, kind: FieldKind) -> bool {
    pairs(
        server.world().resource::<Fields>(),
        client.world().resource::<Fields>(),
        kind,
    )
    .iter()
    .all(|(_, a, b)| a == b)
}

/// The mirror's promise: close, zero wherever the server is zero, and in
/// the same visible stage.
fn assert_close(server: &App, client: &App, kind: FieldKind) {
    for (tile, ours, theirs) in pairs(
        server.world().resource::<Fields>(),
        client.world().resource::<Fields>(),
        kind,
    ) {
        assert!(
            ours.abs_diff(theirs) < kind.quantum(),
            "{tile:?}: server {ours}, client {theirs}"
        );
        assert!(ours != 0 || theirs == 0, "{tile:?}: cleared, but {theirs}");
        if kind == FieldKind::Grime {
            assert_eq!(GrimeStage::of(ours), GrimeStage::of(theirs), "{tile:?}");
        }
    }
}

/// A scatter of values over several chunks and two levels.
fn paint(fields: &mut Fields, seed: u32) {
    let mut rng = seed;
    for i in 0..600 {
        rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let x = (rng >> 8) as i32 % 150;
        let z = (rng >> 20) as i32 % 120;
        let level = (i % 2) as u8;
        // At least a quantum, so each is sent as soon as it is painted.
        let value = 10 + (rng % 240) as u8;
        fields.set(FieldKind::Grime, TilePos::new(x, z, level), value);
        if i % 7 == 0 {
            fields.set(
                FieldKind::Litter,
                TilePos::new(x, z, level),
                1 + (rng % 5) as u8,
            );
        }
    }
}

#[test]
fn mirrors_converge_and_late_joiners_get_everything() {
    let mut server = app(NetMode::Host { port: 0 });
    server.update();
    let mut client = join(&server);
    run_until(
        &mut [&mut server, &mut client],
        "the client to join",
        connected,
    );
    quiet_port(
        &mut server,
        &mut client,
        TileRect::from_corners(TilePos::new(0, 0, 0), TilePos::new(149, 119, 0)),
    );

    paint(&mut server.world_mut().resource_mut::<Fields>(), 7);
    let chunks = server
        .world()
        .resource::<Fields>()
        .chunk_count(FieldKind::Grime);
    assert!(chunks >= 20, "spread over {chunks} chunks");
    // Fresh values of a quantum or more arrive exactly.
    let painted = server.world().resource::<Fields>().count(FieldKind::Grime);
    run_until(
        &mut [&mut server, &mut client],
        "the mirror to converge",
        |client| client.world().resource::<Fields>().count(FieldKind::Grime) == painted,
    );
    run_for(&mut [&mut server, &mut client], Duration::from_millis(300));
    for kind in FieldKind::ALL {
        assert!(same(&server, &client, kind), "{kind:?} arrived exactly");
    }

    // Small drifts are held back; big moves, clears and stage changes are not.
    {
        let mut fields = server.world_mut().resource_mut::<Fields>();
        let tiles: Vec<(TilePos, u8)> = fields.nonzero(FieldKind::Grime).collect();
        for (i, (tile, value)) in tiles.into_iter().enumerate() {
            match i % 4 {
                0 => fields.set(FieldKind::Grime, tile, value.saturating_add(2)),
                1 => fields.set(FieldKind::Grime, tile, value / 3),
                2 => {
                    fields.clear(FieldKind::Grime, tile);
                }
                _ => {}
            }
        }
        fields.clear_rect(
            FieldKind::Litter,
            TileRect::from_corners(TilePos::new(0, 0, 0), TilePos::new(200, 200, 0)),
        );
    }
    run_for(&mut [&mut server, &mut client], Duration::from_millis(800));
    assert_close(&server, &client, FieldKind::Grime);
    assert!(same(&server, &client, FieldKind::Litter), "litter is exact");
    assert_eq!(
        client.world().resource::<Fields>().count(FieldKind::Litter),
        server.world().resource::<Fields>().count(FieldKind::Litter),
    );

    // A player who joins later gets every chunk, as the first client holds it.
    let held = client.world().resource::<Fields>().count(FieldKind::Grime);
    let mut late = join(&server);
    run_until(
        &mut [&mut server, &mut client, &mut late],
        "the late joiner to sync",
        |late| connected(late) && late.world().resource::<Fields>().count(FieldKind::Grime) == held,
    );
    run_for(
        &mut [&mut server, &mut client, &mut late],
        Duration::from_millis(400),
    );
    for kind in FieldKind::ALL {
        assert!(
            same(&client, &late, kind),
            "{kind:?} matches the first client"
        );
        assert_close(&server, &late, kind);
    }
}

/// Server time per frame in [`updates_are_rate_limited_and_cheap`].
const FRAME: Duration = Duration::from_millis(20);

/// Whether `client` holds exactly what the server last sent of every field
/// chunk, and nothing else.
fn caught_up(server: &mut App, client: &App) -> bool {
    let mut sent = server
        .world_mut()
        .query::<(&FieldChunkKey, &FieldChunkData)>();
    let fields = client.world().resource::<Fields>();
    let mut chunks = [0usize; FieldKind::COUNT];
    for (key, data) in sent.iter(server.world()) {
        chunks[key.kind.index()] += 1;
        if fields
            .chunk(key.kind, key.chunk)
            .is_none_or(|chunk| chunk.values() != &*data.0)
        {
            return false;
        }
    }
    FieldKind::ALL
        .into_iter()
        .all(|kind| fields.chunk_count(kind) == chunks[kind.index()])
}

/// One server frame, then client frames until the client holds everything
/// the server sent in it. Returns whether the server sent the watched
/// chunk in this frame, and how many times the client heard it changed.
fn lockstep(server: &mut App, client: &mut App, watched: (FieldKind, ChunkKey)) -> (bool, usize) {
    let before = watched_tick(server, watched);
    server.update();
    let sent = watched_tick(server, watched) != before;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        client.update();
        if caught_up(server, client) {
            break;
        }
        assert!(Instant::now() < deadline, "the client fell behind");
        std::thread::sleep(Duration::from_millis(1));
    }
    let heard = client
        .world_mut()
        .resource_mut::<Messages<FieldChunkChanged>>()
        .drain()
        .filter(|c| (c.kind, c.chunk) == watched)
        .count();
    (sent, heard)
}

/// When the server last changed what it sends of the watched chunk.
fn watched_tick(
    server: &App,
    watched: (FieldKind, ChunkKey),
) -> Option<bevy::ecs::change_detection::Tick> {
    let entity = server
        .world()
        .resource::<sim::fields::FieldChunkEntities>()
        .0
        .get(&watched)
        .copied()?;
    let data = server.world().entity(entity).get_ref::<FieldChunkData>()?;
    Some(data.last_changed())
}

/// A busy port, deterministically: server time is stepped [`FRAME`] at a
/// time, the footsteps are a fixed sequence laid every frame, and after
/// each server frame the client is updated until it holds exactly what was
/// sent. So the number of passes, what each carries and what the client
/// hears do not depend on how fast the machine is.
///
/// What it proves: every chunk is sent at most once per sync interval
/// however often it changes, every update the server sends reaches the
/// client as one change (none dropped, none merged), and what it costs.
#[test]
fn updates_are_rate_limited_and_cheap() {
    let mut server = app(NetMode::Host { port: 0 });
    server.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    server.update();
    let mut client = join(&server);
    run_until(
        &mut [&mut server, &mut client],
        "the client to join",
        connected,
    );
    // One player throughout, so the game stays paused.
    pause(&mut server, &mut client);
    let watched = (FieldKind::Grime, ChunkKey::new(0, 0, 0));
    let interval = server.world().resource::<sim::fields::FieldSync>().interval;

    // Let the join traffic settle, then measure the idle baseline over the
    // same number of frames as the busy run.
    let frames = 150u32;
    let seconds = (FRAME * frames).as_secs_f64();
    for _ in 0..25 {
        lockstep(&mut server, &mut client, watched);
    }
    let bytes = |client: &App| client.world().resource::<ClientReplicationStats>().bytes;
    let start = bytes(&client);
    for _ in 0..frames {
        lockstep(&mut server, &mut client, watched);
    }
    let idle = bytes(&client) - start;
    // Nothing has touched the fields yet, so the first busy frame is sent
    // at once and every pass after falls on the same frames every run.
    assert_eq!(server.world().resource::<FieldSyncStats>().passes, 0);

    // A busy port: 2,000 footsteps a second, one grime each, and some
    // litter. Half of them queue at a counter in the watched chunk; the
    // rest wander over 16 chunks.
    let mut rng = 99u32;
    let stats_before = server.world().resource::<FieldSyncStats>().clone();
    let start = bytes(&client);
    let (mut sends, mut heard, mut touched) = (0usize, 0usize, 0usize);
    let mut pass_times = Vec::new();
    for _ in 0..frames {
        {
            let mut fields = server.world_mut().resource_mut::<Fields>();
            let mut queue = false;
            for i in 0..40 {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let tile = if i % 2 == 0 {
                    queue = true;
                    TilePos::new(8 + (rng >> 9) as i32 % 8, 8 + (rng >> 19) as i32 % 4, 0)
                } else {
                    TilePos::new((rng >> 9) as i32 % 128, (rng >> 19) as i32 % 128, 0)
                };
                fields.add(FieldKind::Grime, tile, 1);
                if i % 40 == 0 {
                    fields.add(FieldKind::Litter, tile, 1);
                }
            }
            touched += queue as usize;
        }
        let passes = server.world().resource::<FieldSyncStats>().passes;
        let (sent, got) = lockstep(&mut server, &mut client, watched);
        if server.world().resource::<FieldSyncStats>().passes > passes {
            pass_times.push(server.world().resource::<Time<Real>>().elapsed());
        }
        sends += sent as usize;
        heard += got;
    }
    let busy = bytes(&client) - start;
    let stats = server.world().resource::<FieldSyncStats>().clone();
    let passes = stats.passes - stats_before.passes;
    let payload = (stats.bytes - stats_before.bytes) as f64 / seconds;
    let per_second = busy.saturating_sub(idle) as f64 / seconds;
    eprintln!(
        "busy fields: {} footsteps in {seconds:.1} s of server time; {} tiles sent in {} diffs \
         and {} whole chunks over {passes} passes; payload {payload:.0} B/s by the server's \
         count, {per_second:.0} B/s received above an idle {:.0} B/s; the watched chunk \
         changed in {touched} frames, was sent {sends} times and heard {heard} times",
        frames * 40,
        stats.tiles - stats_before.tiles,
        stats.diffs - stats_before.diffs,
        stats.snapshots - stats_before.snapshots,
        idle as f64 / seconds,
    );

    // At most one pass per interval, and so at most one update per chunk.
    let most = (seconds / interval.as_secs_f64()).floor() as u64 + 1;
    assert!(passes <= most, "{passes} passes in {seconds:.1} s");
    assert!(
        pass_times.windows(2).all(|w| w[1] - w[0] >= interval),
        "passes too close: {pass_times:?}"
    );
    assert!(
        passes >= most - 1,
        "a busy port is sent at every chance: {passes}"
    );
    // The watched chunk changed every frame but was sent once a pass.
    assert_eq!(touched, frames as usize);
    assert!(sends as u64 <= passes);
    assert!(
        sends as u64 >= passes - 1,
        "the queue moves it by a quantum every interval: {sends} of {passes}"
    );
    // Every update the server sent reached the client as one change.
    assert_eq!(heard, sends, "dropped or merged updates");
    assert!(payload < 1_500.0, "{payload:.0} B/s by the server's count");
    assert!(per_second < 4_000.0, "{per_second:.0} B/s is too much");
}
