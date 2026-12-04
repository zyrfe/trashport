//! Draw ordered floor marks from the service point towards the tail.
use super::*;
use protocol::peons::{MAX_QUEUE_TILES, QueueLanes, QueuePaint};
use protocol::rooms::{Room, RoomEntrances, RoomNeed};

#[derive(Resource, Default)]
pub(super) struct Stroke(Vec<TilePos>);

impl Stroke {
    fn extend(&mut self, tile: TilePos) {
        let Some(mut last) = self.0.last().copied() else {
            self.0.push(tile);
            return;
        };
        if last.level != tile.level {
            return;
        }
        for _ in 0..MAX_QUEUE_TILES {
            if tile == last {
                break;
            }
            let dx = tile.x - last.x;
            let dz = tile.z - last.z;
            last = if dx.abs() >= dz.abs() {
                last.offset(dx.signum(), 0)
            } else {
                last.offset(0, dz.signum())
            };
            if let Some(index) = self.0.iter().position(|&mark| mark == last) {
                self.0.truncate(index + 1);
            } else if self.0.len() < MAX_QUEUE_TILES {
                self.0.push(last);
            } else {
                break;
            }
        }
    }
}

pub(super) fn paint(
    active: Res<ActiveTool>,
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut gesture: ResMut<Gesture>,
    mut stroke: ResMut<Stroke>,
    mut send: MessageWriter<QueuePaint>,
) {
    if *gesture != Gesture::Queue || active.tool != Tool::Queue {
        stroke.0.clear();
    }
    if active.tool != Tool::Queue {
        return;
    }
    let tile = cursor
        .point
        .filter(|_| !over_ui.0)
        .map(|p| TilePos::from_world(p, cursor.level));
    if let Some(tile) = tile
        && buttons.just_pressed(MouseButton::Left)
        && !buttons.pressed(MouseButton::Right)
    {
        if removing(&keys) {
            send.write(QueuePaint::Erase(tile));
            return;
        }
        *gesture = Gesture::Queue;
    }
    if *gesture != Gesture::Queue {
        return;
    }
    if tile.is_none() || stroke.0.first().is_some_and(|t| t.level != cursor.level) {
        stroke.0.clear();
        *gesture = Gesture::Idle;
        return;
    }
    if let Some(tile) = tile {
        stroke.extend(tile);
    }
    if buttons.just_released(MouseButton::Left) {
        send.write(QueuePaint::Paint(std::mem::take(&mut stroke.0)));
        *gesture = Gesture::Idle;
    }
}

pub(super) fn draw(
    active: Res<ActiveTool>,
    cursor: Res<CursorOnPlane>,
    stroke: Res<Stroke>,
    lanes: Option<Res<QueueLanes>>,
    grid: Res<Grid>,
    data: Res<GameData>,
    index: Res<ObjectIndex>,
    metas: Res<ModelMetas>,
    rooms: Query<(&Room, &RoomEntrances)>,
    map: Res<rooms::RoomMap>,
    room_index: Res<rooms::RoomIndex>,
    mut gizmos: Gizmos,
) {
    let ground = |tile: TilePos| {
        tile.center()
            + Vec3::Y
                * (0.025
                    + if grid.has_floor(tile) {
                        view::mesh::FLOOR_TOP
                    } else {
                        0.0
                    })
    };
    let editing = active.tool == Tool::Queue;
    let mut marks = |path: &[TilePos], color: Color| {
        let Some(&head) = path.first() else { return };
        if head.level != cursor.level {
            return;
        }
        for (i, &tile) in path.iter().enumerate() {
            let center = ground(tile);
            if i == 0 {
                gizmos.circle(
                    Isometry3d::new(center, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    0.24,
                    color,
                );
            } else {
                let forward = (path[i - 1].center() - tile.center()).normalize();
                let side = Vec3::new(-forward.z, 0.0, forward.x) * 0.22;
                let tip = center + forward * 0.17;
                let base = center - forward * 0.12;
                gizmos.line(base + side, tip, color);
                gizmos.line(tip, base - side, color);
            }
        }
    };
    if let Some(lanes) = lanes {
        for path in lanes.0.values() {
            marks(path, Color::srgb(0.35, 0.84, 0.77));
        }
    }
    if !editing {
        return;
    }
    marks(&stroke.0, Color::srgb(0.95, 1.0, 0.86));
    let mut marker = |tile: TilePos| {
        if tile.level != cursor.level {
            return;
        }
        let center = ground(tile);
        let color = Color::srgb(1.0, 0.72, 0.2);
        let x = Vec3::X * 0.38;
        let z = Vec3::Z * 0.38;
        gizmos.linestrip(
            [center + x, center + z, center - x, center - z, center + x],
            color,
        );
    };
    for (_, object) in index.iter() {
        if object.origin.level != cursor.level {
            continue;
        }
        let Some(def) = data.object(&object.def) else {
            continue;
        };
        let room = map
            .at(object.origin)
            .filter(|&id| object.tiles().all(|t| map.is_in(t, id)))
            .and_then(|id| room_index.get(id))
            .and_then(|entity| rooms.get(entity).ok())
            .and_then(|(room, _)| data.room_type(&room.kind));
        if room.is_some_and(|r| r.staff_only) {
            continue;
        }
        let counter = def.tags.iter().any(|tag| tag == "counter")
            && room.is_some_and(|r| {
                r.serves.iter().any(|need| {
                    matches!(
                        need,
                        RoomNeed::Hunger | RoomNeed::Thirst | RoomNeed::Shopping
                    )
                })
            });
        let loose_shop = def
            .stocks
            .iter()
            .filter_map(|slot| data.good(&slot.good))
            .any(|good| {
                use protocol::economy::GoodKind;
                let need = match good.kind {
                    GoodKind::Drink => RoomNeed::Thirst,
                    GoodKind::Food => RoomNeed::Hunger,
                    GoodKind::Retail => RoomNeed::Shopping,
                    _ => return false,
                };
                room.is_none_or(|r| !r.serves.contains(&need))
            });
        if counter || loose_shop {
            marker(TilePos::from_world(
                metas.use_spot(object).pos,
                cursor.level,
            ));
        }
    }
    for (room, entrances) in &rooms {
        if room.level == cursor.level
            && data
                .room_type(&room.kind)
                .is_some_and(|def| def.serves.contains(&RoomNeed::Toilet))
            && let Some(door) = entrances.0.first()
            && let Some(tile) = door.outside_tiles().nth(usize::from(door.width()) / 2)
        {
            marker(tile);
        }
    }
}
