//! The rooms crate's save section: every room's id, type, name, owner,
//! tiles and the inputs other crates last sent it, and the next id.
//!
//! A room comes back as designation makes one, with its own id and its
//! saved entity, marked for a status recompute; its objects, entrances,
//! status and statistics, the room map's chunk entities and the index of
//! working rooms are all worked out again by the ordinary systems in the
//! first frame.

use std::collections::BTreeSet;

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section};
use bevy::prelude::*;
use bevy_replicon::prelude::Replicated;
use protocol::coords::{Level, TilePos, TileRect};
use protocol::defs::GameData;
use protocol::players::PlayerId;
use protocol::rooms::{RoomEntrances, RoomId, RoomStats, RoomStatus};
use serde::{Deserialize, Serialize};

use crate::map::RoomMap;
use crate::registry::{RoomInputs, RoomRecord, Rooms};

#[derive(Serialize, Deserialize)]
struct SavedRoom {
    id: RoomId,
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    kind: String,
    name: String,
    owner: Option<PlayerId>,
    level: Level,
    tiles: Vec<TilePos>,
    staff: u8,
    cleanliness: i16,
    research: i16,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct RoomsSection {
    next_id: u32,
    recomputes: u64,
    rooms: Vec<SavedRoom>,
}

impl Section for RoomsSection {
    const NAME: &'static str = "rooms";

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let rooms = world.resource::<Rooms>();
        let saved: Vec<SavedRoom> = rooms
            .records
            .values()
            .map(|record| SavedRoom {
                id: record.id,
                entity: record.entity,
                kind: record.kind.clone(),
                name: record.name.clone(),
                owner: record.owner,
                level: record.level,
                tiles: record.tiles.iter().copied().collect(),
                staff: record.inputs.staff,
                cleanliness: record.inputs.cleanliness,
                research: record.inputs.research,
            })
            .collect();
        entities.extend(saved.iter().map(|room| room.entity));
        Self {
            next_id: rooms.next_id,
            recomputes: rooms.recomputes,
            rooms: saved,
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for saved in self.rooms {
            let Some(&first) = saved.tiles.first() else {
                continue;
            };
            let mut record = RoomRecord {
                id: saved.id,
                entity: saved.entity,
                kind: saved.kind,
                name: saved.name,
                owner: saved.owner,
                level: saved.level,
                tiles: saved.tiles.iter().copied().collect::<BTreeSet<_>>(),
                bounds: TileRect::single(first),
                objects: Vec::new(),
                by_tag: Default::default(),
                entrances: Vec::new(),
                status: RoomStatus::default(),
                stats: RoomStats::default(),
                inputs: RoomInputs {
                    staff: saved.staff,
                    cleanliness: saved.cleanliness,
                    research: saved.research,
                },
                serves: Vec::new(),
                reachable: true,
                kitchen: None,
                revision: 0,
            };
            record.recompute_bounds();
            let Ok(mut entity) = world.get_entity_mut(saved.entity) else {
                return Err(format!("room {} has no entity", saved.id.0));
            };
            entity.insert((
                Replicated,
                record.room(),
                record.shape(),
                RoomStatus::default(),
                RoomEntrances::default(),
                RoomStats::default(),
            ));
            let mut map = world.resource_mut::<RoomMap>();
            for &tile in &saved.tiles {
                map.set(tile, saved.id);
            }
            world.resource_mut::<Rooms>().insert(record);
        }
        let mut rooms = world.resource_mut::<Rooms>();
        rooms.next_id = self.next_id.max(rooms.next_id);
        rooms.recomputes = self.recomputes;
        world.flush();
        Ok(())
    }
    /// Rooms of a type no longer in `rooms.ron` are deleted, as a player
    /// deletes one: the floor, walls and objects stay.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        let Some(data) = world.get_resource::<GameData>() else {
            return Vec::new();
        };
        let unknown: Vec<(RoomId, String)> = world
            .resource::<Rooms>()
            .records
            .values()
            .filter(|record| data.room_type(&record.kind).is_none())
            .map(|record| (record.id, record.kind.clone()))
            .collect();
        if unknown.is_empty() {
            return Vec::new();
        }
        for (id, _) in &unknown {
            crate::commands::delete_room(world, *id);
        }
        vec![format!(
            "removed rooms of types no longer in rooms.ron: {}",
            counted(unknown.iter().map(|(_, kind)| kind))
        )]
    }
}
