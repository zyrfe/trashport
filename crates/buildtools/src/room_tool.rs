//! The room tool: blocking out bays and designating rooms.
//!
//! - Drag a rectangle to designate a room of the chosen type. The preview
//!   tints the tiles in the type's colour and is judged with the same
//!   [`rooms::plan`] the server runs, on the client's mirrored grid and room
//!   map. Too small to work is allowed, with a warning.
//! - Drag from inside a room of the chosen type to extend it.
//! - Hold Ctrl, Alt or Cmd, or pick Shrink, to take tiles out of a room.
//! - Pick Place Door and click a wall or grid edge to fit a hatch.
//! - With the bay option on, one drag lays floor, puts up walls on every
//!   side but the open front (enclosed types get a doorway in the front
//!   instead, see [`protocol::rooms::bay_walls`]) and designates the room.
//!   The floor and walls go as ordinary build commands; the designation
//!   waits until the floor has arrived, so it is never judged before it.
//! - A click (no drag) on a room's floor selects the room.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use build::{Blueprints, BuildContext, BuildRejection, ObjectIndex, Target};
use camera::{CursorOnPlane, PointerOverUi};
use grid::Grid;
use protocol::build::{BuildCommand, FloorId, WallId};
use protocol::coords::{ChunkKey, Edge, TilePos, TileRect};
use protocol::defs::GameData;
use protocol::economy::{Money, Wallet};
use protocol::rooms::{
    Doorway, Enclosure, Room, RoomCommand, RoomId, RoomShape, RoomStats, RoomTypeDef, Side,
    bay_walls_with,
};
use protocol::site::Site;
use rooms::{RoomContext, RoomMap, Rooms};

use crate::{ActiveTool, Gesture, Selection, Tool, removing};

/// What a room drag does by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RoomMode {
    /// Designate a new room, or extend one of the chosen type.
    #[default]
    Designate,
    /// Take tiles out of a room.
    Shrink,
    /// Browsing door types before placing one.
    ChooseDoor,
    /// Fit doorways along wall edges.
    Door,
}

/// The room tool's settings.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct RoomTool {
    /// The room type to designate, by id in `rooms.ron`.
    pub kind: Option<String>,
    pub mode: RoomMode,
    pub door: WallId,
    /// Lay floor and walls with the room, in one drag.
    pub bay: bool,
    /// The bay's open front, or the side with the doorway for enclosed types.
    pub front: Side,
}

impl Default for RoomTool {
    fn default() -> Self {
        Self {
            kind: None,
            mode: RoomMode::Designate,
            door: WallId::DOORWAY,
            bay: false,
            front: Side::South,
        }
    }
}

/// What a room gesture does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomAction {
    Designate { kind: String },
    Extend { room: RoomId },
    Shrink { room: RoomId },
    /// Floor, walls and a new room of `kind`.
    Bay { kind: String },
}

/// How one tile of the preview is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TileMark {
    /// Joins the room.
    Valid,
    /// Cannot join it: the whole command would be refused.
    Invalid,
    /// Leaves the room.
    Remove,
    /// Already in it, or not part of it: nothing happens.
    Unchanged,
}

/// What the room tool's gesture would do, judged as the server would.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct RoomPreview {
    pub rect: Option<TileRect>,
    pub action: Option<RoomAction>,
    /// A drag is under way, rather than the cursor resting on a tile.
    pub dragging: bool,
    /// What the preview is about: "Greasy Spoon" or the room's name.
    pub label: String,
    /// The room type's tint.
    pub color: [u8; 3],
    pub tiles: Vec<(TilePos, TileMark)>,
    /// Walls a bay would put up, and whether each can stand.
    pub walls: Vec<(Edge, bool)>,
    /// The front edge that will contain an enclosed bay's entrance.
    pub door: Option<Edge>,
    /// Tiles that change, for the size line.
    pub changed: u32,
    /// Everything it costs together, in credits.
    pub cost: i64,
    /// The cost of each part, for the bay: floor, walls, room.
    pub parts: Vec<(&'static str, i64)>,
    /// Why the server would refuse it.
    pub error: Option<String>,
    /// Allowed, but worth knowing: too small to work, and so on.
    pub warnings: Vec<String>,
    /// Build commands to send on release, in order.
    pub build: Vec<BuildCommand>,
    /// The room command to send after them.
    pub room: Option<RoomCommand>,
}

impl RoomPreview {
    pub fn is_valid(&self) -> bool {
        self.error.is_none() && self.room.is_some()
    }
}

/// A designation sent once its floor has arrived, after a bay's floor
/// commands.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct PendingRooms(pub Vec<PendingRoom>);

#[derive(Clone, Debug, PartialEq)]
pub struct PendingRoom {
    pub command: RoomCommand,
    pub rect: TileRect,
    /// Real seconds when queued.
    pub queued_at: f32,
}

/// Send a waiting designation anyway after this long, so the server can
/// say what is wrong.
pub const PENDING_TIMEOUT: f32 = 3.0;

/// What the client knows of one room, from its replicated components.
#[derive(Clone, Debug, PartialEq)]
pub struct KnownRoom {
    pub entity: Entity,
    pub kind: String,
    pub name: String,
    pub bounds: TileRect,
    pub tiles: u32,
    pub widest: u8,
}

/// Every room this client can see, by id.
pub fn known_rooms<'a>(
    rooms: impl IntoIterator<Item = (Entity, &'a Room, &'a RoomShape, Option<&'a RoomStats>)>,
) -> HashMap<RoomId, KnownRoom> {
    rooms
        .into_iter()
        .map(|(entity, room, shape, stats)| {
            (
                room.id,
                KnownRoom {
                    entity,
                    kind: room.kind.clone(),
                    name: room.name.clone(),
                    bounds: shape.bounds,
                    tiles: shape.tiles,
                    widest: stats.map_or(0, |s| s.widest),
                },
            )
        })
        .collect()
}

/// Everything judging a room gesture reads.
pub struct RoomScene<'a> {
    pub grid: &'a Grid,
    /// Blueprints, so planned work counts as built, as on the server.
    pub plans: Option<&'a Blueprints>,
    pub site: &'a Site,
    pub data: &'a GameData,
    pub map: &'a RoomMap,
    /// The server's room records: empty on a client, which is fine for
    /// designating, the one command judged with [`rooms::plan`] here.
    pub rooms: &'a Rooms,
    pub objects: &'a ObjectIndex,
    pub metas: &'a content::ModelMetas,
    pub known: &'a HashMap<RoomId, KnownRoom>,
}

impl RoomScene<'_> {
    fn name(&self, room: RoomId) -> String {
        self.known
            .get(&room)
            .map_or_else(|| "another room".to_owned(), |r| r.name.clone())
    }

    /// The tiles of `room`, read from the room map within its bounds.
    pub fn tiles_of(&self, room: RoomId) -> BTreeSet<TilePos> {
        let Some(known) = self.known.get(&room) else {
            return BTreeSet::new();
        };
        known
            .bounds
            .tiles()
            .filter(|tile| self.map.is_in(*tile, room))
            .collect()
    }
}

/// What a drag from `start` over `rect` does with these settings.
pub fn choose_action(
    tool: &RoomTool,
    remove: bool,
    start: TilePos,
    rect: TileRect,
    scene: &RoomScene,
) -> Option<RoomAction> {
    if tool.mode == RoomMode::Shrink || remove {
        let room = scene.map.at(start).or_else(|| {
            // The room with the most tiles under the rectangle.
            let mut counts: HashMap<RoomId, usize> = HashMap::new();
            for tile in rect.tiles() {
                if let Some(id) = scene.map.at(tile) {
                    *counts.entry(id).or_default() += 1;
                }
            }
            counts
                .into_iter()
                .max_by_key(|(id, n)| (*n, std::cmp::Reverse(*id)))
                .map(|(id, _)| id)
        })?;
        return Some(RoomAction::Shrink { room });
    }
    let kind = tool.kind.clone()?;
    if tool.bay {
        return Some(RoomAction::Bay { kind });
    }
    if let Some(room) = scene.map.at(start)
        && scene.known.get(&room).is_some_and(|known| known.kind == kind)
    {
        return Some(RoomAction::Extend { room });
    }
    Some(RoomAction::Designate { kind })
}

/// Why a room would not work at this size, if it would not.
pub fn size_warnings(def: &RoomTypeDef, tiles: u32, widest: u8) -> Vec<String> {
    let mut warnings = Vec::new();
    if tiles < def.min_tiles {
        warnings.push(format!(
            "Too small to work: {tiles} tile{}, a {} needs {}",
            if tiles == 1 { "" } else { "s" },
            def.name,
            def.min_tiles
        ));
    } else if widest < def.min_width {
        warnings.push(format!(
            "Too narrow to work: a {} needs a {} by {} space",
            def.name, def.min_width, def.min_width
        ));
    }
    warnings
}

/// The doorway a bay of an enclosed type gets: one tile in the middle of
/// its front.
pub fn bay_doorway(rect: TileRect, front: Side) -> Doorway {
    let len = front.run_of(rect).len;
    Doorway {
        side: front,
        offset: len.saturating_sub(1) / 2,
        width: 1,
    }
}

/// The wall type that fills a bay's doorway: the first passable one.
pub fn doorway_wall(data: &GameData) -> Option<WallId> {
    data.wall_ids().find(|&id| data.wall_passable(id))
}

/// The build commands a bay lays before its room: floor, then walls on
/// every side but the open front (or with a doorway in it).
pub fn bay_commands(
    def: &RoomTypeDef,
    rect: TileRect,
    front: Side,
    floor: FloorId,
    wall: WallId,
    data: &GameData,
) -> Vec<BuildCommand> {
    let mut commands = vec![BuildCommand::PlaceFloor { rect, floor }];
    let solid = if data.wall_passable(wall) {
        data.wall_ids().find(|&id| !data.wall_passable(id))
    } else {
        Some(wall)
    };
    let (open, door) = match def.enclosure {
        Enclosure::Open => (std::slice::from_ref(&front), None),
        Enclosure::Enclosed => (&[][..], Some(bay_doorway(rect, front))),
    };
    if let Some(solid) = solid {
        commands.extend(bay_walls_with(rect, solid, doorway_wall(data), open, door));
    }
    commands
}

/// Judges a room gesture over `rect` as the server would, and lists what it
/// would send.
pub fn judge(
    scene: &RoomScene,
    action: &RoomAction,
    rect: TileRect,
    tool: &RoomTool,
    floor: FloorId,
    wall: WallId,
) -> RoomPreview {
    let mut preview = RoomPreview {
        rect: Some(rect),
        action: Some(action.clone()),
        ..default()
    };
    match action {
        RoomAction::Designate { kind } => {
            let Some(def) = scene.data.room_type(kind) else {
                preview.error = Some(format!("Unknown room type `{kind}`"));
                return preview;
            };
            preview.label = def.name.clone();
            preview.color = def.color_array();
            let command = RoomCommand::Designate {
                rect,
                kind: kind.clone(),
                name: None,
            };
            mark_tiles(scene, rect, None, &mut preview);
            let ctx = RoomContext {
                grid: scene.grid,
                plans: scene.plans,
                site: scene.site,
                data: scene.data,
                map: scene.map,
                rooms: scene.rooms,
            };
            match rooms::plan(&ctx, &command) {
                Ok(plan) => {
                    preview.cost = plan.cost;
                    preview.changed = plan.add.len() as u32;
                    preview.warnings = size_warnings(
                        def,
                        plan.add.len() as u32,
                        rect.width().min(rect.depth()) as u8,
                    );
                    if def.enclosure == Enclosure::Enclosed {
                        preview.warnings.push(
                            "Needs walls all round and a doorway: try the bay option".into(),
                        );
                    }
                    preview.room = Some(command);
                }
                Err(reason) => preview.error = Some(rejection_text(scene, rect, &reason)),
            }
        }
        RoomAction::Extend { room } => {
            let Some(known) = scene.known.get(room) else {
                preview.error = Some("That room is gone".into());
                return preview;
            };
            let def = scene.data.room_type(&known.kind);
            preview.label = known.name.clone();
            preview.color = def.map_or([200, 200, 200], |d| d.color_array());
            mark_tiles(scene, rect, Some(*room), &mut preview);
            let added: Vec<TilePos> = preview
                .tiles
                .iter()
                .filter(|(_, mark)| *mark == TileMark::Valid)
                .map(|(tile, _)| *tile)
                .collect();
            preview.changed = added.len() as u32;
            let bad = preview
                .tiles
                .iter()
                .find(|(_, mark)| *mark == TileMark::Invalid)
                .map(|(tile, _)| *tile);
            if rect.level != known.bounds.level {
                preview.error = Some("A room stays on one level".into());
            } else if let Some(tile) = bad {
                preview.error = Some(tile_reason(scene, tile, Some(*room)));
            } else if added.is_empty() {
                preview.error = Some("Nothing to add".into());
            } else if !touches(scene.map, rect, *room) {
                preview.error = Some("Must touch the room it adds to".into());
            } else {
                let per_tile = def.map_or(0, |d| d.cost_per_tile);
                preview.cost = per_tile * added.len() as i64;
                if let Some(def) = def {
                    let widest = known.widest.max(rect.width().min(rect.depth()) as u8);
                    preview.warnings =
                        size_warnings(def, known.tiles + added.len() as u32, widest);
                }
                preview.room = Some(RoomCommand::Extend { room: *room, rect });
            }
        }
        RoomAction::Shrink { room } => {
            let Some(known) = scene.known.get(room) else {
                preview.error = Some("That room is gone".into());
                return preview;
            };
            preview.label = known.name.clone();
            preview.color = scene
                .data
                .room_type(&known.kind)
                .map_or([200, 200, 200], |d| d.color_array());
            let mut left = scene.tiles_of(*room);
            let before = left.len();
            for tile in rect.tiles() {
                let mark = if left.remove(&tile) {
                    TileMark::Remove
                } else {
                    TileMark::Unchanged
                };
                preview.tiles.push((tile, mark));
            }
            let removed = before - left.len();
            preview.changed = removed as u32;
            if removed == 0 {
                preview.error = Some(format!("None of that is part of {}", known.name));
            } else if left.is_empty() {
                preview
                    .warnings
                    .push(format!("This takes all of {}: it will be deleted", known.name));
                preview.room = Some(RoomCommand::Shrink { room: *room, rect });
            } else if !rooms::shape::is_connected(&left) {
                preview.error = Some(format!("That would split {} in two", known.name));
            } else {
                preview.room = Some(RoomCommand::Shrink { room: *room, rect });
            }
        }
        RoomAction::Bay { kind } => {
            let Some(def) = scene.data.room_type(kind) else {
                preview.error = Some(format!("Unknown room type `{kind}`"));
                return preview;
            };
            preview.label = def.name.clone();
            preview.color = def.color_array();
            judge_bay(scene, def, rect, tool.front, floor, wall, &mut preview);
        }
    }
    preview
}

fn judge_bay(
    scene: &RoomScene,
    def: &RoomTypeDef,
    rect: TileRect,
    front: Side,
    floor: FloorId,
    wall: WallId,
    preview: &mut RoomPreview,
) {
    let ctx = BuildContext {
        grid: scene.grid,
        site: scene.site,
        data: scene.data,
        objects: scene.objects,
        plans: scene.plans,
        metas: scene.metas,
        moving: None,
    };
    let mut floor_cost = 0;
    let mut wall_cost = 0;
    // Tiles the floor cannot be laid on, with the reason.
    let mut unfloored: HashMap<TilePos, BuildRejection> = HashMap::new();
    let mut first_wall_problem = None;
    let mut door_problem = None;
    let mut upper_floor = None;
    for command in bay_commands(def, rect, front, floor, wall, scene.data) {
        let ctx = BuildContext {
            grid: upper_floor.as_ref().unwrap_or(scene.grid),
            ..ctx
        };
        let result = build::plan(&ctx, &command, None);
        if let BuildCommand::PlaceWalls { run, wall } = &command
            && scene.data.wall_passable(*wall)
        {
            preview.door = run.edges().next();
            if let Err(reason) = &result && *reason != BuildRejection::NothingToChange {
                door_problem = Some(format!("Cannot fit the door. {reason}"));
            }
        }
        match &command {
            BuildCommand::PlaceFloor { .. } => match result {
                Ok(plan) => {
                    floor_cost += plan.cost;
                    if rect.level > 0 {
                        upper_floor = Some(grid_after_bay_floor(scene.grid, rect, &plan));
                    }
                    for (target, reason) in &plan.skipped {
                        if let Target::Tile(tile) = target
                            && *reason != BuildRejection::NothingToChange
                        {
                            unfloored.insert(*tile, reason.clone());
                        }
                    }
                    preview.build.push(command);
                }
                Err(BuildRejection::NothingToChange) => {}
                Err(reason) => {
                    for tile in rect.tiles() {
                        if !scene.grid.has_floor(tile) {
                            unfloored.insert(tile, reason.clone());
                        }
                    }
                }
            },
            BuildCommand::PlaceWalls { run, .. } => match result {
                Ok(plan) => {
                    wall_cost += plan.cost - plan.blueprint_refund();
                    for edge in run.edges() {
                        let ok = !plan.is_skipped(Target::Edge(edge))
                            || plan.skipped.iter().any(|(t, r)| {
                                *t == Target::Edge(edge) && *r == BuildRejection::NothingToChange
                            });
                        if !ok && first_wall_problem.is_none() {
                            first_wall_problem = plan
                                .skipped
                                .iter()
                                .find(|(t, _)| *t == Target::Edge(edge))
                                .map(|(_, r)| r.to_string());
                        }
                        preview.walls.push((edge, ok));
                    }
                    preview.build.push(command);
                }
                Err(BuildRejection::NothingToChange) => {
                    preview.walls.extend(run.edges().map(|edge| (edge, true)));
                }
                Err(reason) => {
                    if first_wall_problem.is_none() {
                        first_wall_problem = Some(reason.to_string());
                    }
                    preview.walls.extend(run.edges().map(|edge| (edge, false)));
                }
            },
            _ => {}
        }
    }
    // The room itself: every tile in the site, in no other room, and floored
    // once the floor is down.
    let mut problem = None;
    for tile in rect.tiles() {
        let reason = if !scene.site.contains(tile) {
            Some("Outside the site".to_owned())
        } else if let Some(other) = scene.map.at(tile) {
            Some(format!("Overlaps {}", scene.name(other)))
        } else {
            unfloored.get(&tile).map(|reason| reason.to_string())
        };
        let mark = if reason.is_some() {
            TileMark::Invalid
        } else {
            TileMark::Valid
        };
        if problem.is_none() {
            problem = reason;
        }
        preview.tiles.push((tile, mark));
    }
    let room_cost = def.cost_per_tile * rect.area() as i64;
    preview.parts = vec![("Floor", floor_cost), ("Walls", wall_cost), ("Room", room_cost)];
    preview.cost = floor_cost + wall_cost + room_cost;
    preview.changed = rect.area() as u32;
    if rect.area() > rooms::MAX_RECT_AREA {
        problem = Some("Too large for one room".into());
    }
    match problem.or(door_problem) {
        Some(problem) => preview.error = Some(problem),
        None => {
            preview.warnings = size_warnings(
                def,
                rect.area() as u32,
                rect.width().min(rect.depth()) as u8,
            );
            if let Some(problem) = first_wall_problem {
                preview
                    .warnings
                    .push(format!("Some walls cannot go up: {problem}"));
            }
            preview.room = Some(RoomCommand::Designate {
                rect,
                kind: def.id.clone(),
                name: None,
            });
        }
    }
}

/// Walls are built after the floor. Preview their support and doorway access
/// using the accepted floor changes and the existing tiles on either side.
fn grid_after_bay_floor(grid: &Grid, rect: TileRect, plan: &build::BuildPlan) -> Grid {
    let mut projected = Grid::default();
    let min = TilePos::new(rect.min_x - 1, rect.min_z - 1, rect.level).chunk();
    let max = TilePos::new(rect.max_x + 1, rect.max_z + 1, rect.level).chunk();
    for cz in min.cz..=max.cz {
        for cx in min.cx..=max.cx {
            let key = ChunkKey::new(cx, cz, rect.level);
            if let Some(chunk) = grid.chunk(key) {
                projected.insert_chunk(key, chunk.clone());
            }
        }
    }
    for change in &plan.changes {
        if let build::BuildChange::Floor { tile, floor } = change {
            projected.set_floor(*tile, *floor);
        }
    }
    projected
}

/// Marks each tile of `rect` for joining `joining` (or a new room).
fn mark_tiles(scene: &RoomScene, rect: TileRect, joining: Option<RoomId>, preview: &mut RoomPreview) {
    for tile in rect.tiles() {
        let mark = if joining.is_some() && scene.map.at(tile) == joining {
            TileMark::Unchanged
        } else if rooms::check_tile(scene.grid, scene.plans, scene.site, scene.map, tile, joining).is_ok() {
            TileMark::Valid
        } else {
            TileMark::Invalid
        };
        preview.tiles.push((tile, mark));
    }
}

/// Why one tile cannot join, naming the room in the way.
fn tile_reason(scene: &RoomScene, tile: TilePos, joining: Option<RoomId>) -> String {
    match rooms::check_tile(scene.grid, scene.plans, scene.site, scene.map, tile, joining) {
        Ok(()) => String::new(),
        Err(rooms::RoomRejection::Overlaps(_)) => match scene.map.at(tile) {
            Some(other) => format!("Overlaps {}", scene.name(other)),
            None => "Overlaps another room".into(),
        },
        Err(reason) => reason.to_string(),
    }
}

/// The server's reason, with the overlapped room named from what this
/// client knows (its own room records are empty).
fn rejection_text(scene: &RoomScene, rect: TileRect, reason: &rooms::RoomRejection) -> String {
    match reason {
        rooms::RoomRejection::Overlaps(_) => rect
            .tiles()
            .find_map(|tile| scene.map.at(tile))
            .map_or_else(
                || reason.to_string(),
                |other| format!("Overlaps {}", scene.name(other)),
            ),
        _ => reason.to_string(),
    }
}

/// Whether `rect` overlaps or borders `room`.
fn touches(map: &RoomMap, rect: TileRect, room: RoomId) -> bool {
    rect.tiles().any(|tile| {
        map.is_in(tile, room)
            || Side::ALL
                .iter()
                .any(|side| map.is_in(side.neighbour(tile), room))
    })
}

/// The world a room gesture is judged against, as one system parameter.
#[derive(bevy::ecs::system::SystemParam)]
pub struct RoomWorld<'w, 's> {
    pub grid: Res<'w, Grid>,
    pub site: Option<Res<'w, Site>>,
    pub data: Res<'w, GameData>,
    pub map: Res<'w, RoomMap>,
    pub rooms: Res<'w, Rooms>,
    pub objects: Res<'w, ObjectIndex>,
    pub metas: Res<'w, content::ModelMetas>,
    pub plans: Res<'w, Blueprints>,
    pub known: Query<'w, 's, (Entity, &'static Room, &'static RoomShape, Option<&'static RoomStats>)>,
}

/// The room tool's gesture: previews while dragging, sends on release,
/// and selects a room clicked without a drag.
pub(crate) fn update_room_gesture(
    time: Res<Time<Real>>,
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    active: Res<ActiveTool>,
    tool: Res<RoomTool>,
    world: RoomWorld,
    mut gesture: ResMut<Gesture>,
    mut preview: ResMut<RoomPreview>,
    mut pending: ResMut<PendingRooms>,
    mut selection: ResMut<Selection>,
    mut send_build: MessageWriter<BuildCommand>,
    mut send_room: MessageWriter<RoomCommand>,
) {
    if active.tool != Tool::Rooms || matches!(tool.mode, RoomMode::ChooseDoor | RoomMode::Door) {
        if *preview != RoomPreview::default() {
            *preview = RoomPreview::default();
        }
        return;
    }
    let RoomWorld {
        grid,
        site,
        data,
        map,
        rooms: server_rooms,
        metas,
        objects,
        plans,
        known: rooms,
    } = world;
    let (Some(site), Some(point)) = (site, cursor.point) else {
        if preview.rect.is_some() {
            *preview = RoomPreview::default();
        }
        return;
    };
    let level = cursor.level;
    let tile = TilePos::from_world(point, level);
    let pressed = buttons.just_pressed(MouseButton::Left) && !over_ui.0;
    let released = buttons.just_released(MouseButton::Left);
    if pressed {
        *gesture = Gesture::Room { start: tile };
    }
    let (start, dragging) = match *gesture {
        Gesture::Room { start } => (start.with_level(level), true),
        _ => (tile, false),
    };
    let rect = TileRect::from_corners(start, tile);
    let known = known_rooms(rooms.iter());
    let scene = RoomScene {
        grid: &grid,
        plans: Some(&plans),
        site: &site,
        data: &data,
        map: &map,
        rooms: &server_rooms,
        metas: &metas,
        objects: &objects,
        known: &known,
    };
    let remove = removing(&keys);
    let next = match choose_action(&tool, remove, start, rect, &scene) {
        Some(action) => {
            let mut next = judge(&scene, &action, rect, &tool, active.floor, active.wall);
            next.dragging = dragging;
            next
        }
        None => RoomPreview {
            rect: Some(rect),
            dragging,
            ..default()
        },
    };
    if released && dragging {
        *gesture = Gesture::Idle;
        let click = start == tile;
        let clicked_room = map.at(tile).filter(|_| click && !remove && tool.mode == RoomMode::Designate);
        if let Some(room) = clicked_room {
            // A click on a room selects it, whatever the type.
            selection.set_if_neq(Selection {
                entity: known.get(&room).map(|known| known.entity),
            });
        } else if next.is_valid() {
            for command in &next.build {
                send_build.write(command.clone());
            }
            if let Some(command) = next.room.clone() {
                let waits = matches!(next.action, Some(RoomAction::Bay { .. }))
                    && next.build.iter().any(|c| matches!(c, BuildCommand::PlaceFloor { .. }));
                if waits {
                    pending.0.push(PendingRoom {
                        command,
                        rect,
                        queued_at: time.elapsed_secs(),
                    });
                } else {
                    send_room.write(command);
                }
            }
        }
    }
    if *preview != next {
        *preview = next;
    }
}

/// Sends waiting designations once their floor is down, or after
/// [`PENDING_TIMEOUT`].
pub(crate) fn send_pending_rooms(
    time: Res<Time<Real>>,
    grid: Res<Grid>,
    plans: Res<Blueprints>,
    mut pending: ResMut<PendingRooms>,
    mut send: MessageWriter<RoomCommand>,
) {
    if pending.0.is_empty() {
        return;
    }
    let now = time.elapsed_secs();
    pending.0.retain(|room| {
        // Planned floor will do: rooms can be designated on blueprints.
        let floored = room
            .rect
            .tiles()
            .all(|tile| rooms::floored(&grid, Some(&plans), tile));
        if floored || now - room.queued_at > PENDING_TIMEOUT {
            send.write(room.command.clone());
            false
        } else {
            true
        }
    });
}

/// The chosen room type defaults to the first one.
pub(crate) fn default_room_kind(data: Res<GameData>, mut tool: ResMut<RoomTool>) {
    if tool.kind.is_none()
        && let Some(first) = data.rooms.first()
    {
        tool.kind = Some(first.id.clone());
    }
}

/// Whether a wallet can pay `cost` credits.
pub fn affordable(wallet: Option<&Wallet>, cost: i64) -> bool {
    wallet.is_none_or(|wallet| wallet.balance >= Money::credits(cost))
}
