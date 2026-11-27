//! The demo truck stop, built from this client with ordinary commands.

use protocol::build::BuildCommand;
use protocol::jobs::StaffRole;
use protocol::peons::StaffCommand;
use protocol::coords::{Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::GameData;
use protocol::economy::Money;

/// Where the demo builds, in tiles. The pad's top-left corner.
pub const PAD_ORIGIN: (i32, i32) = (93, 74);
/// A good camera focus for the whole demo, in tiles.
pub const DEMO_FOCUS: (f32, f32) = (94.0, 79.0);

/// A small truck stop within the starting budget:
///
/// - A landing pad with lights on two corners. Its `fuel` socket is on its
///   east side (5.55, -2.4 from the centre), so the pump stands just east of
///   the pad beside it, facing the ship, with the tank behind the pump.
/// - West of the pad, where the crew come down the ramp, an open-fronted
///   shop: three walls and a concrete floor, the front open towards the pad,
///   a drink and a food cabinet against the back wall facing out, a bin.
/// - A bench and another bin outside the shop.
/// - For the mess: a staff locker against the shop's back wall, a pest trap
///   in its corner, a third bin by the pad, and a small room upstairs over
///   the shop (floor, corrugated walls with a gap where the stairs come up)
///   reached by stairs inside the shop that climb from its front towards
///   the back.
pub fn demo_commands(data: &GameData) -> Vec<BuildCommand> {
    let floor = |id: &str| data.floor_id(id).unwrap_or_default();
    let wall = |id: &str| data.wall_id(id).unwrap_or_default();
    let rect =
        |x0, z0, x1, z1| TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0));
    let run = |x0, z0, x1, z1| WallRun::between(Vertex::new(x0, z0, 0), Vertex::new(x1, z1, 0));
    let place = |def: &str, x, z, turns| BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation: Rotation::quarter_turns(turns),
    };
    let (px, pz) = PAD_ORIGIN;
    let mut commands = vec![
        // Fuel first, so the tank's first delivery is ordered while there is
        // money for it.
        place("landing_pad", px, pz, 0),
        // Pad fuel socket at about (px + 11.55, pz + 3.6): the pump is the
        // next tile east, facing west at the ship.
        place("fuel_pump", px + 12, pz + 3, 3),
        // The tank behind the pump, rotated to stand 2 wide and 3 deep.
        place("fuel_tank", px + 14, pz + 2, 1),
        place("pad_light", px, pz, 0),
        place("pad_light", px + 11, pz + 11, 0),
        // The shop: open to the east, facing the pad.
        BuildCommand::PlaceFloor {
            rect: rect(81, 76, 86, 81),
            floor: floor("concrete"),
        },
    ];
    let shop_wall = wall("corrugated");
    for r in [
        run(81, 76, 87, 76),
        run(81, 82, 87, 82),
        run(81, 76, 81, 82),
    ] {
        commands.push(BuildCommand::PlaceWalls {
            run: r,
            wall: shop_wall,
        });
    }
    commands.extend([
        // Against the back (west) wall, facing east.
        place("drink_cabinet", 81, 77, 1),
        place("food_cabinet", 81, 79, 1),
        place("trash_bin", 86, 81, 0),
        // Outside, between the shop and the pad.
        place("bench", 88, 83, 2),
        place("trash_bin", 90, 83, 2),
        // The mess wave: where staff wait, a trap, another bin.
        place("staff_locker", 83, 76, 0),
        place("pest_trap", 82, 81, 0),
        place("trash_bin", 91, 78, 0),
    ]);
    // Upstairs: a room over the back of the shop, the stairs climbing into it
    // from the shop floor. Stairs at x = 85, z = 77..=80 face +Z: walkers
    // step on at (85, 81) and off at (85, 76) upstairs.
    let rect1 =
        |x0, z0, x1, z1| TileRect::from_corners(TilePos::new(x0, z0, 1), TilePos::new(x1, z1, 1));
    let run1 = |x0, z0, x1, z1| WallRun::between(Vertex::new(x0, z0, 1), Vertex::new(x1, z1, 1));
    commands.push(BuildCommand::PlaceFloor {
        rect: rect1(82, 76, 86, 79),
        floor: floor("tiles"),
    });
    commands.push(place("stairs", 85, 77, 0));
    for r in [
        run1(82, 76, 87, 76),
        run1(87, 76, 87, 80),
        run1(82, 76, 82, 80),
        run1(82, 80, 85, 80),
        run1(86, 80, 87, 80),
    ] {
        commands.push(BuildCommand::PlaceWalls {
            run: r,
            wall: shop_wall,
        });
    }
    commands
}

/// The staff the demo hires once it is built: one of each.
pub fn demo_staff() -> Vec<StaffCommand> {
    vec![
        StaffCommand::Hire {
            role: StaffRole::Janitor,
        },
        StaffCommand::Hire {
            role: StaffRole::Technician,
        },
    ]
}

/// What the demo costs to build and staff, in credits.
pub fn demo_cost(data: &GameData) -> Money {
    let hiring: Money = demo_staff()
        .iter()
        .filter_map(|command| match command {
            StaffCommand::Hire { role } => data.staff(*role).map(|def| def.hire_fee),
            _ => None,
        })
        .fold(Money::ZERO, |a, b| a + b);
    demo_build_cost(data) + hiring
}

/// What the demo costs to build, in credits.
pub fn demo_build_cost(data: &GameData) -> Money {
    let mut total = 0;
    for command in demo_commands(data) {
        total += match command {
            BuildCommand::PlaceObject { def, .. } => data.object(&def).map_or(0, |d| d.cost),
            BuildCommand::PlaceFloor { rect, floor } => {
                data.floor(floor).map_or(0, |d| d.cost) * rect.tiles().count() as i64
            }
            BuildCommand::PlaceWalls { run, wall } => {
                data.wall(wall).map_or(0, |d| d.cost) * run.len as i64
            }
            _ => 0,
        };
    }
    Money::credits(total)
}
