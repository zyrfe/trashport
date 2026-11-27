//! Timings with 300 rooms on a 512 x 512 site with four levels.
//!
//! Ignored by default. Run in release mode:
//!
//! ```text
//! cargo test -p rooms --release --test scale -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::ObjectIndex;
use content::ModelMetas;
use grid::Grid;
use protocol::build::{BuildCommand, FloorId, WallId};
use protocol::coords::{Rotation, TilePos, TileRect};
use protocol::defs::GameData;
use protocol::rooms::{RoomCommand, RoomId, RoomNeed, SetRoomStaff, Side, bay_walls};
use protocol::site::Site;
use rooms::{EvalContext, RoomContext, RoomMap, Rooms, RoomsPlugin, evaluate};

const SIZE: i32 = 512;
const LEVELS: u8 = 4;
const ROOMS: usize = 300;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        content::ContentPlugin::default(),
        net::NetPlugin::default(),
        grid::GridPlugin::default(),
        build::BuildPlugin,
        RoomsPlugin,
        nav::NavPlugin,
    ));
    app.finish();
    app.cleanup();
    app.update();
    {
        let mut site = app.world_mut().resource_mut::<Site>();
        site.size_x = SIZE;
        site.size_z = SIZE;
        site.levels = LEVELS;
    }
    // Floor the whole ground level and half of the first.
    {
        let mut grid = app.world_mut().resource_mut::<Grid>();
        for z in 0..SIZE {
            for x in 0..SIZE {
                grid.set_floor(TilePos::new(x, z, 0), FloorId(1));
                if x < SIZE / 2 {
                    grid.set_floor(TilePos::new(x, z, 1), FloorId(1));
                }
            }
        }
    }
    app.update();
    app
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
}

/// Times one frame.
fn frame(app: &mut App) -> Duration {
    let start = Instant::now();
    app.update();
    start.elapsed()
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u64) as i32
    }
}

/// 300 rooms in a 20 x 15 grid of 25 x 34 cells, on levels 0 and 1, of
/// varied sizes and types.
fn layout(rng: &mut Rng) -> Vec<(TileRect, &'static str)> {
    let kinds = ["snack_bar", "shop", "lounge", "restroom", "diner"];
    let mut rooms = Vec::new();
    for i in 0..ROOMS {
        let (cx, cz) = ((i % 20) as i32, (i / 20) as i32);
        let level = if i % 4 == 3 && cx < 10 { 1 } else { 0 };
        let w = 4 + rng.below(9);
        let d = 4 + rng.below(9);
        let (x, z) = (cx * 25 + 2, cz * 34 + 2);
        let rect = TileRect::from_corners(TilePos::new(x, z, level), TilePos::new(x + w - 1, z + d - 1, level));
        rooms.push((rect, kinds[i % kinds.len()]));
    }
    rooms
}

#[test]
#[ignore = "timing; run in release with --ignored --nocapture"]
fn three_hundred_rooms_on_the_largest_site() {
    let mut app = app();
    let mut rng = Rng(0x5eed_f007);
    let layout = layout(&mut rng);

    // Walls around every other room, with a door on the south side.
    for (i, (rect, _)) in layout.iter().enumerate() {
        if i % 2 == 0 {
            let door = protocol::rooms::Doorway {
                side: Side::South,
                offset: 1,
                width: 2,
            };
            for wall in bay_walls(*rect, WallId(1), &[], Some(door)) {
                send(&mut app, wall);
            }
        }
    }
    app.update();

    // Designate all 300 in one frame.
    for (rect, kind) in &layout {
        send(
            &mut app,
            RoomCommand::Designate {
                rect: *rect,
                kind: (*kind).into(),
                name: None,
            },
        );
    }
    let designate_all = frame(&mut app);
    let rooms = app.world().resource::<Rooms>();
    assert_eq!(rooms.len(), ROOMS);
    let tiles: usize = rooms.iter().map(|r| r.tile_count()).sum();
    let ids: Vec<RoomId> = rooms.iter().map(|r| r.id()).collect();

    // Furnish the snack bars and staff everything, in one frame.
    for (i, (rect, kind)) in layout.iter().enumerate() {
        if *kind == "snack_bar" {
            for (def, dx) in [("service_counter", 0), ("drink_cabinet", 2)] {
                send(
                    &mut app,
                    BuildCommand::PlaceObject {
                        def: def.into(),
                        origin: TilePos::new(rect.min_x + dx, rect.min_z, rect.level),
                        rotation: Rotation::default(),
                    },
                );
            }
        }
        app.world_mut().write_message(SetRoomStaff {
            room: ids[i],
            staff: 1,
        });
    }
    let furnish_all = frame(&mut app);
    let working = app
        .world()
        .resource::<Rooms>()
        .working_count(RoomNeed::Thirst);
    assert_eq!(working, ROOMS / 5, "every snack bar works");

    // One more room, timed alone, a few times.
    let mut one = Vec::new();
    for n in 0..20 {
        let x = 2 + n * 25;
        let rect = TileRect::from_corners(TilePos::new(x, 500, 0), TilePos::new(x + 9, 509, 0));
        send(
            &mut app,
            RoomCommand::Designate {
                rect,
                kind: "lounge".into(),
                name: None,
            },
        );
        one.push(frame(&mut app));
    }

    // The largest room one command can make.
    let big = TileRect::from_corners(TilePos::new(300, 300, 1), TilePos::new(363, 363, 1));
    {
        let mut grid = app.world_mut().resource_mut::<Grid>();
        for tile in big.tiles() {
            grid.set_floor(tile, FloorId(1));
        }
    }
    app.update();
    send(
        &mut app,
        RoomCommand::Designate {
            rect: big,
            kind: "lounge".into(),
            name: None,
        },
    );
    let designate_big = frame(&mut app);
    let big_id = app
        .world()
        .resource::<RoomMap>()
        .at(TilePos::new(310, 310, 1))
        .expect("big room");

    // A status recompute after one object is placed in one room: the frame,
    // and the evaluation alone.
    let target = layout[0].0;
    send(
        &mut app,
        BuildCommand::PlaceObject {
            def: "planter".into(),
            origin: TilePos::new(target.max_x, target.max_z - 1, target.level),
            rotation: Rotation::default(),
        },
    );
    let before = app.world().resource::<Rooms>().recomputes();
    let object_frame = frame(&mut app);
    assert_eq!(
        app.world().resource::<Rooms>().recomputes() - before,
        1,
        "only the room it stands in is recomputed"
    );
    let idle_frame = frame(&mut app);

    let world = app.world();
    let ctx = EvalContext {
        grid: world.resource::<Grid>(),
        site: world.get_resource::<Site>(),
        data: world.resource::<GameData>(),
        objects: world.resource::<ObjectIndex>(),
        map: world.resource::<RoomMap>(),
        metas: world.get_resource::<ModelMetas>(),
        nav: world.get_resource::<nav::NavGrid>(),
    };
    let rooms = world.resource::<Rooms>();
    let time_eval = |id: RoomId, runs: u32| {
        let record = rooms.get(id).unwrap();
        let start = Instant::now();
        for _ in 0..runs {
            std::hint::black_box(evaluate(&ctx, record, |_| false));
        }
        start.elapsed() / runs
    };
    let average_tiles = tiles / ROOMS;
    // Validating a designation alone, without applying it.
    let plan_ctx = RoomContext::from_world(world).unwrap();
    let free = TileRect::from_corners(TilePos::new(2, 494, 1), TilePos::new(11, 503, 1));
    let probe = RoomCommand::Designate {
        rect: free,
        kind: "lounge".into(),
        name: None,
    };
    let start = Instant::now();
    for _ in 0..200 {
        std::hint::black_box(rooms::plan(&plan_ctx, &probe).unwrap());
    }
    let plan_one = start.elapsed() / 200;
    let eval_typical = time_eval(ids[0], 200);
    let eval_big = time_eval(big_id, 20);
    let eval_all = {
        let start = Instant::now();
        for id in &ids {
            std::hint::black_box(evaluate(&ctx, rooms.get(*id).unwrap(), |_| false));
        }
        start.elapsed()
    };

    // Nearest working room by need from random tiles.
    let mut froms = Vec::new();
    for _ in 0..100_000 {
        froms.push(TilePos::new(
            rng.below(SIZE),
            rng.below(SIZE),
            rng.below(2) as u8,
        ));
    }
    let start = Instant::now();
    let mut found = 0;
    for from in &froms {
        if rooms.nearest(RoomNeed::Thirst, *from).is_some() {
            found += 1;
        }
    }
    let nearest = start.elapsed() / froms.len() as u32;
    assert_eq!(found, froms.len());
    // Brute force agrees.
    for from in froms.iter().take(500) {
        let fast = rooms.nearest(RoomNeed::Thirst, *from).unwrap().distance;
        let slow = rooms
            .working(RoomNeed::Thirst)
            .map(|r| r.distance_from(*from))
            .fold(f32::INFINITY, f32::min);
        assert_eq!(fast, slow);
    }
    let start = Instant::now();
    for from in &froms {
        std::hint::black_box(rooms.nearest(RoomNeed::Rest, *from));
    }
    let nearest_rest = start.elapsed() / froms.len() as u32;
    let map_tiles = world.resource::<RoomMap>().count();

    println!("rooms on a {SIZE} x {SIZE} site, {LEVELS} levels:");
    println!("  {ROOMS} rooms, {tiles} tiles ({average_tiles} a room), {map_tiles} tiles mapped");
    println!("  designate {ROOMS} rooms in one frame:        {designate_all:?}");
    println!("  furnish and staff them in one frame:       {furnish_all:?}");
    println!(
        "  designate one 10 x 10 room (frame):        {:?} median",
        median(&mut one)
    );
    println!("  validate one 10 x 10 designation:          {plan_one:?}");
    println!("  designate one 64 x 64 room (frame):        {designate_big:?}");
    println!("  place one object in a room (frame):        {object_frame:?}");
    println!("  a frame with nothing to do:                {idle_frame:?}");
    println!("  status recompute, typical room:            {eval_typical:?}");
    println!("  status recompute, 4096-tile room:          {eval_big:?}");
    println!("  status recompute, all {ROOMS} rooms:          {eval_all:?}");
    println!(
        "  nearest working room, {} candidates:       {nearest:?}",
        rooms.working_count(RoomNeed::Thirst)
    );
    println!(
        "  nearest working room, {} candidates:       {nearest_rest:?}",
        rooms.working_count(RoomNeed::Rest)
    );

    // Generous bounds, so a slow machine still passes in release mode.
    if !cfg!(debug_assertions) {
        assert!(designate_all < Duration::from_millis(500));
        assert!(eval_typical < Duration::from_millis(1));
        assert!(eval_big < Duration::from_millis(20));
        assert!(nearest < Duration::from_micros(20));
    }
}

fn median(times: &mut [Duration]) -> Duration {
    times.sort();
    times[times.len() / 2]
}
