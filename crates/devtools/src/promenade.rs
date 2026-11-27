//! `--demo-promenade`: a small promenade, built from this client through
//! the real commands, to show the rooms pass working end to end.
//!
//! Two landing pads with pumps and tanks frame an open apron; north of it a
//! tiled concourse runs east to west, and along its north side a row of
//! bays opens onto it: a diner, a snack bar, a shop and a lounge with open
//! fronts, then a walled restroom and staff room with doorways. Every bay
//! is furnished to meet its checklist, with signs at the front, planters,
//! benches and bins on the concourse, and a neon sign at the entrance.
//! A janitor, a technician, two clerks and a cook are hired, and any clerk
//! or cook left without a room is assigned to one that needs them.
//!
//! The bays are laid the way the room tool's bay option lays them
//! ([`buildtools::room_tool::bay_commands`]): floor, walls, then the
//! designation once the floor has arrived. The server side
//! ([`crate::mess::DemoServerPlugin`]) lifts the research locks and grants
//! the money, through its dev-only path, and says so in the log.

use buildtools::room_tool::{bay_commands, bay_doorway};
use protocol::build::BuildCommand;
use protocol::coords::{Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::GameData;
use protocol::economy::Money;
use protocol::jobs::StaffRole;
use protocol::peons::StaffCommand;
use protocol::rooms::{RoomCommand, Side, bay_walls};

/// A good camera focus for the promenade, in tiles.
pub const PROMENADE_FOCUS: (f32, f32) = (71.0, 69.0);

/// One bay: its type, rectangle, floor and furniture as `(object, x, z,
/// quarter turns)`. Turn 0 faces south, onto the concourse.
pub struct Bay {
    pub kind: &'static str,
    pub name: &'static str,
    pub rect: TileRect,
    pub floor: &'static str,
    /// Walled all round with a doorway in the front, whatever the type.
    pub closed: bool,
    pub furniture: Vec<(&'static str, i32, i32, u8)>,
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

/// The concourse the bays open onto.
pub fn concourse() -> TileRect {
    rect(56, 70, 101, 75)
}

/// The bays, west to east, along the north side of the concourse. Their
/// fronts are on the line z = 70.
pub fn bays() -> Vec<Bay> {
    vec![
        Bay {
            kind: "diner",
            name: "Crater Grill",
            rect: rect(56, 64, 63, 69),
            floor: "linoleum",
            closed: false,
            furniture: vec![
                ("grill_unit", 56, 64, 0),
                ("service_counter", 56, 68, 0),
                ("table_set", 59, 64, 0),
                ("table_set", 62, 64, 0),
                ("table_set", 59, 67, 0),
                ("table_set", 62, 67, 0),
                ("planter", 61, 64, 0),
                ("trash_bin", 58, 66, 0),
                ("sign_food", 63, 69, 0),
            ],
        },
        Bay {
            kind: "snack_bar",
            name: "Fizz & Chips",
            rect: rect(64, 64, 67, 69),
            floor: "tiles",
            closed: false,
            furniture: vec![
                ("food_cabinet", 64, 64, 0),
                ("drink_cabinet", 66, 64, 0),
                ("drink_cabinet", 67, 64, 0),
                ("service_counter", 65, 67, 0),
                ("trash_bin", 64, 69, 0),
                ("sign_food", 67, 69, 0),
            ],
        },
        Bay {
            kind: "shop",
            name: "Souvenirs of Dubious Origin",
            rect: rect(68, 64, 73, 69),
            floor: "metal",
            closed: false,
            furniture: vec![
                ("shop_shelf", 68, 64, 0),
                ("shop_shelf", 70, 64, 0),
                ("shop_shelf", 72, 64, 0),
                ("display_rack", 68, 66, 1),
                ("display_rack", 68, 67, 1),
                ("service_counter", 71, 67, 0),
                ("planter", 73, 66, 0),
                ("sign_shop", 73, 69, 0),
            ],
        },
        Bay {
            kind: "lounge",
            name: "The Waiting Place",
            rect: rect(74, 64, 79, 69),
            floor: "linoleum",
            closed: false,
            furniture: vec![
                ("sofa", 74, 64, 0),
                ("sofa", 76, 64, 0),
                ("sofa", 79, 66, 3),
                ("planter", 78, 64, 0),
                ("planter", 74, 67, 0),
                ("trash_bin", 74, 69, 0),
            ],
        },
        Bay {
            kind: "restroom",
            name: "The Throne Room",
            rect: rect(80, 64, 83, 69),
            floor: "tiles",
            closed: true,
            furniture: vec![
                ("toilet_stall", 80, 64, 0),
                ("toilet_stall", 81, 64, 0),
                ("toilet_stall", 82, 64, 0),
                ("sink_unit", 83, 66, 3),
                ("sink_unit", 83, 67, 3),
                ("trash_bin", 80, 68, 0),
            ],
        },
        Bay {
            kind: "staff_room",
            name: "Break Bunker",
            rect: rect(84, 64, 87, 69),
            floor: "concrete",
            closed: true,
            furniture: vec![
                ("staff_locker", 86, 64, 0),
                ("staff_locker", 87, 64, 0),
                ("sofa", 84, 66, 1),
                ("drink_cabinet", 87, 67, 3),
            ],
        },
        // Left unfinished on purpose: no workbench yet, so its checklist
        // has an unticked line and its label a warning.
        Bay {
            kind: "workshop",
            name: "Spanner Works",
            rect: rect(88, 64, 91, 69),
            floor: "concrete",
            closed: false,
            furniture: vec![("trash_bin", 88, 64, 0)],
        },
    ]
}

/// Bays left unfinished on purpose, whose checklists are not met.
pub const UNFINISHED: [&str; 1] = ["workshop"];

/// Pads, fuel, the concourse, the bays' floors and walls, their furniture
/// and the dressing, as build commands in the order to send them.
pub fn promenade_build(data: &GameData) -> Vec<BuildCommand> {
    let floor = |id: &str| data.floor_id(id).unwrap_or_default();
    let wall = data.wall_id("corrugated").unwrap_or_default();
    let place = |def: &str, x, z, turns| BuildCommand::PlaceObject {
        def: def.into(),
        origin: TilePos::new(x, z, 0),
        rotation: Rotation::quarter_turns(turns),
    };
    let mut commands = Vec::new();
    // Two pads south of the concourse, at its ends, each with a pump on
    // its east side by the pad's fuel socket and a tank behind the pump.
    for (px, pz) in [(56, 77), (90, 77)] {
        commands.extend([
            place("landing_pad", px, pz, 0),
            place("fuel_pump", px + 12, pz + 3, 3),
            place("fuel_tank", px + 14, pz + 2, 1),
            place("pad_light", px, pz, 0),
            place("pad_light", px + 11, pz + 11, 0),
        ]);
    }
    commands.push(BuildCommand::PlaceFloor {
        rect: concourse(),
        floor: floor("tiles"),
    });
    // Each bay as the room tool's bay option lays it: floor, then walls on
    // every side but the open front (closed bays get a doorway in it
    // instead). A bay's west wall is its western neighbour's east wall,
    // already up, so it is left out.
    let mut previous: Option<TileRect> = None;
    for bay in bays() {
        let Some(def) = data.room_type(bay.kind) else {
            continue;
        };
        let shares_west = previous.is_some_and(|p| p.max_x + 1 == bay.rect.min_x);
        previous = Some(bay.rect);
        if bay.closed || shares_west {
            commands.push(BuildCommand::PlaceFloor {
                rect: bay.rect,
                floor: floor(bay.floor),
            });
            let mut open = Vec::new();
            if shares_west {
                open.push(Side::West);
            }
            let door = bay.closed.then(|| bay_doorway(bay.rect, Side::South));
            if !bay.closed {
                open.push(Side::South);
            }
            commands.extend(bay_walls(bay.rect, wall, &open, door));
            if let (Some(door), Some(doorway)) = (door, buildtools::room_tool::doorway_wall(data)) {
                commands.push(BuildCommand::PlaceWalls {
                    run: WallRun {
                        start: Vertex::new(bay.rect.min_x + door.offset as i32, bay.rect.max_z + 1, 0),
                        axis: protocol::coords::EdgeAxis::X,
                        len: door.width,
                    },
                    wall: doorway,
                });
            }
        } else {
            commands.extend(bay_commands(
                def,
                bay.rect,
                Side::South,
                floor(bay.floor),
                wall,
                data,
            ));
        }
    }
    for bay in bays() {
        for (def, x, z, turns) in bay.furniture {
            commands.push(place(def, x, z, turns));
        }
    }
    // The concourse: the neon sign at the entrance between the pads, the
    // restroom's sign by its door, benches facing the bays, planters, bins.
    commands.extend([
        place("neon_sign", 77, 75, 0),
        place("neon_sign", 88, 71, 0),
        place("sign_restroom", 82, 70, 0),
        place("bench", 61, 73, 2),
        place("bench", 70, 73, 2),
        place("bench", 85, 73, 2),
        place("planter", 56, 75, 0),
        place("planter", 66, 75, 0),
        place("planter", 72, 75, 0),
        place("planter", 82, 75, 0),
        place("planter", 92, 71, 0),
        place("planter", 98, 71, 0),
        place("trash_bin", 68, 75, 0),
        place("trash_bin", 87, 75, 0),
        // A research bench out on the concourse: loose objects still work.
        place("research_bench", 95, 71, 0),
    ]);
    commands
}

/// The rooms, designated once their floor is down.
pub fn promenade_rooms() -> Vec<RoomCommand> {
    bays()
        .into_iter()
        .map(|bay| RoomCommand::Designate {
            rect: bay.rect,
            kind: bay.kind.into(),
            name: Some(bay.name.into()),
        })
        .collect()
}

/// The staff the promenade hires: a janitor, a technician, a clerk each
/// for the shop and snack bar, and a cook for the diner.
pub fn promenade_staff() -> Vec<StaffCommand> {
    [
        StaffRole::Janitor,
        StaffRole::Technician,
        StaffRole::Clerk,
        StaffRole::Clerk,
        StaffRole::Cook,
    ]
    .into_iter()
    .map(|role| StaffCommand::Hire { role })
    .collect()
}

/// What the promenade costs: building, rooms and hiring.
pub fn promenade_cost(data: &GameData) -> Money {
    let mut total = 0;
    for command in promenade_build(data) {
        total += match command {
            BuildCommand::PlaceObject { def, .. } => data.object(&def).map_or(0, |d| d.cost),
            BuildCommand::PlaceFloor { rect, floor } => {
                data.floor(floor).map_or(0, |d| d.cost) * rect.area() as i64
            }
            BuildCommand::PlaceWalls { run, wall } => {
                data.wall(wall).map_or(0, |d| d.cost) * run.len as i64
            }
            _ => 0,
        };
    }
    for bay in bays() {
        total += data
            .room_type(bay.kind)
            .map_or(0, |d| d.cost_per_tile * bay.rect.area() as i64);
    }
    let hiring: Money = promenade_staff()
        .iter()
        .filter_map(|command| match command {
            StaffCommand::Hire { role } => data.staff(*role).map(|def| def.hire_fee),
            _ => None,
        })
        .sum();
    Money::credits(total) + hiring
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_promenade_is_made_of_real_things() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        for command in promenade_build(&data) {
            if let BuildCommand::PlaceObject { def, .. } = command {
                assert!(data.object(&def).is_some(), "unknown object {def}");
            }
        }
        // Every furnishing stands wholly inside its bay, so it counts.
        for bay in bays() {
            assert!(data.room_type(bay.kind).is_some(), "{}", bay.kind);
            let def = data.room_type(bay.kind).unwrap();
            assert!(bay.rect.area() as u32 >= def.min_tiles, "{} too small", bay.kind);
            for (object, x, z, turns) in &bay.furniture {
                let size = data
                    .object(object)
                    .unwrap()
                    .footprint()
                    .rotated(Rotation::quarter_turns(*turns));
                let footprint =
                    protocol::build::footprint_rect(TilePos::new(*x, *z, 0), size);
                for tile in footprint.tiles() {
                    assert!(bay.rect.contains(tile), "{object} sticks out of {}", bay.kind);
                }
            }
            // Each required tag is met, but in the bays left unfinished.
            if UNFINISHED.contains(&bay.kind) {
                continue;
            }
            for need in &def.required {
                let have = bay
                    .furniture
                    .iter()
                    .filter(|(o, ..)| data.object(o).unwrap().has_tag(&need.tag))
                    .count();
                assert!(have >= need.count as usize, "{} lacks {}", bay.kind, need.tag);
            }
        }
        assert!(promenade_cost(&data) < crate::mess::PROMENADE_GRANT);
    }
}
