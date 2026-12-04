//! Every room on the server, and the queries other crates call.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use protocol::coords::{Level, TilePos, TileRect};
use protocol::players::PlayerId;
use protocol::rooms::{
    Entrance, Room, RoomId, RoomNeed, RoomShape, RoomStats, RoomStatus, rect_distance,
};

use crate::map::RoomMap;

/// What other crates have told a room through `SetRoomStaff` and
/// `SetRoomQuality`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomInputs {
    pub staff: u8,
    pub cleanliness: i16,
    pub research: i16,
}

/// One room, as the server knows it. The replicated components on
/// [`RoomRecord::entity`] are copies of what is here.
#[derive(Clone, Debug)]
pub struct RoomRecord {
    pub(crate) id: RoomId,
    pub(crate) entity: Entity,
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) owner: Option<PlayerId>,
    pub(crate) level: Level,
    pub(crate) tiles: BTreeSet<TilePos>,
    pub(crate) bounds: TileRect,
    pub(crate) objects: Vec<Entity>,
    pub(crate) by_tag: BTreeMap<String, Vec<Entity>>,
    pub(crate) entrances: Vec<Entrance>,
    pub(crate) status: RoomStatus,
    pub(crate) stats: RoomStats,
    pub(crate) inputs: RoomInputs,
    pub(crate) serves: Vec<RoomNeed>,
    /// Whether an entrance could be reached from outdoors when it was last
    /// worked out.
    pub(crate) reachable: bool,
    /// The kitchen next door that cooks for it, if its type is served by
    /// kitchens and one shares an open edge with it.
    pub(crate) kitchen: Option<RoomId>,
    pub(crate) revision: u64,
}

impl RoomRecord {
    pub fn id(&self) -> RoomId {
        self.id
    }

    /// The room's replicated entity.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Room type id in `rooms.ron`.
    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn owner(&self) -> Option<PlayerId> {
        self.owner
    }

    pub fn level(&self) -> Level {
        self.level
    }

    /// Its tiles, in `TilePos` order.
    pub fn tiles(&self) -> impl Iterator<Item = TilePos> + '_ {
        self.tiles.iter().copied()
    }

    pub fn contains(&self, tile: TilePos) -> bool {
        self.tiles.contains(&tile)
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }

    pub fn bounds(&self) -> TileRect {
        self.bounds
    }

    /// Objects wholly inside it, in the order they stand (`build::ObjectKey`).
    pub fn objects(&self) -> &[Entity] {
        &self.objects
    }

    /// Objects inside it carrying `tag`, in the order they stand.
    pub fn objects_tagged(&self, tag: &str) -> &[Entity] {
        self.by_tag.get(tag).map_or(&[], Vec::as_slice)
    }

    pub fn entrances(&self) -> &[Entrance] {
        &self.entrances
    }

    pub fn status(&self) -> &RoomStatus {
        &self.status
    }

    pub fn is_working(&self) -> bool {
        self.status.working
    }

    pub fn stats(&self) -> &RoomStats {
        &self.stats
    }

    /// Needs its type serves when working.
    pub fn serves(&self, need: RoomNeed) -> bool {
        self.serves.contains(&need)
    }

    pub fn inputs(&self) -> RoomInputs {
        self.inputs
    }

    /// How many times its status has been worked out. For tests and
    /// profiling: a change elsewhere in the port leaves it alone.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Straight-line distance in metres from the centre of `tile` to the
    /// room's nearest entrance, levels counted at their height: the way a
    /// walker goes in, so an L-shaped room is as far as its doorway, not its
    /// bounding rectangle. Zero on a tile of the room. A room with no
    /// entrance is measured to its bounding rectangle.
    pub fn distance_from(&self, tile: TilePos) -> f32 {
        if self.entrances.is_empty() {
            return rect_distance(self.bounds, tile);
        }
        if rect_distance(self.bounds, tile) == 0.0 && self.contains(tile) {
            return 0.0;
        }
        self.entrances
            .iter()
            .map(|entrance| entrance.distance_from(tile))
            .fold(f32::INFINITY, f32::min)
    }

    /// Whether some entrance could be reached from outdoors when its status
    /// was last worked out.
    pub fn is_reachable(&self) -> bool {
        self.reachable
    }

    /// The kitchen next door that cooks for it, working or not (see
    /// `RoomTypeDef::kitchen_for`). [`Rooms::kitchen_for`] gives it only
    /// when it is working.
    pub fn kitchen(&self) -> Option<RoomId> {
        self.kitchen
    }

    /// The replicated identity component, as it should be.
    pub fn room(&self) -> Room {
        Room {
            id: self.id,
            kind: self.kind.clone(),
            name: self.name.clone(),
            owner: self.owner,
            level: self.level,
        }
    }

    pub fn shape(&self) -> RoomShape {
        RoomShape {
            tiles: self.tiles.len() as u32,
            bounds: self.bounds,
        }
    }

    pub(crate) fn recompute_bounds(&mut self) {
        let mut tiles = self.tiles.iter();
        let Some(first) = tiles.next() else {
            return;
        };
        let mut bounds = TileRect::single(*first);
        for tile in tiles {
            bounds.min_x = bounds.min_x.min(tile.x);
            bounds.max_x = bounds.max_x.max(tile.x);
            bounds.min_z = bounds.min_z.min(tile.z);
            bounds.max_z = bounds.max_z.max(tile.z);
        }
        self.bounds = bounds;
    }
}

/// The nearest room found by [`Rooms::nearest`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    pub room: RoomId,
    pub entity: Entity,
    /// Metres, straight line, to the room's nearest entrance (see
    /// [`RoomRecord::distance_from`]).
    pub distance: f32,
}

/// Server: every room, with its tiles, objects, entrances, status and
/// statistics, and an index of working rooms by need. On a client it stays
/// empty; read the replicated `Room*` components and [`RoomMap`] there.
#[derive(Resource, Debug)]
pub struct Rooms {
    pub(crate) records: BTreeMap<RoomId, RoomRecord>,
    pub(crate) next_id: u32,
    /// Working rooms per need, with their bounds, for nearest-room queries.
    serving: [BTreeMap<RoomId, (TileRect, Entity)>; RoomNeed::COUNT],
    object_rooms: HashMap<Entity, RoomId>,
    /// Per kitchen, the rooms next door it cooks for.
    supplied: BTreeMap<RoomId, BTreeSet<RoomId>>,
    pub(crate) dirty: BTreeSet<RoomId>,
    /// Status recomputes since the game started.
    pub(crate) recomputes: u64,
}

impl Default for Rooms {
    fn default() -> Self {
        Self {
            records: BTreeMap::new(),
            next_id: 1,
            serving: Default::default(),
            object_rooms: HashMap::new(),
            supplied: BTreeMap::new(),
            dirty: BTreeSet::new(),
            recomputes: 0,
        }
    }
}

impl Rooms {
    pub fn get(&self, id: RoomId) -> Option<&RoomRecord> {
        self.records.get(&id)
    }

    /// Every room, in id order.
    pub fn iter(&self) -> impl Iterator<Item = &RoomRecord> {
        self.records.values()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn entity(&self, id: RoomId) -> Option<Entity> {
        self.get(id).map(|record| record.entity)
    }

    /// The tiles of a room. Empty for an unknown room.
    pub fn tiles(&self, id: RoomId) -> impl Iterator<Item = TilePos> + '_ {
        self.get(id).into_iter().flat_map(|record| record.tiles())
    }

    /// Objects wholly inside a room.
    pub fn objects(&self, id: RoomId) -> &[Entity] {
        self.get(id).map_or(&[], |record| record.objects())
    }

    /// Objects inside a room carrying `tag`.
    pub fn objects_tagged(&self, id: RoomId, tag: &str) -> &[Entity] {
        self.get(id).map_or(&[], |record| record.objects_tagged(tag))
    }

    pub fn entrances(&self, id: RoomId) -> &[Entrance] {
        self.get(id).map_or(&[], |record| record.entrances())
    }

    pub fn status(&self, id: RoomId) -> Option<&RoomStatus> {
        self.get(id).map(|record| record.status())
    }

    pub fn stats(&self, id: RoomId) -> Option<&RoomStats> {
        self.get(id).map(|record| record.stats())
    }

    /// The room an object counts for: the one its whole footprint is in.
    pub fn room_of_object(&self, object: Entity) -> Option<RoomId> {
        self.object_rooms.get(&object).copied()
    }

    /// The rooms next door that kitchen `kitchen` cooks for, working or
    /// not, in id order.
    pub fn supplied_by(&self, kitchen: RoomId) -> impl Iterator<Item = RoomId> + '_ {
        self.supplied.get(&kitchen).into_iter().flatten().copied()
    }

    /// Every (kitchen, room it cooks for) pair, in id order.
    pub fn kitchen_links(&self) -> impl Iterator<Item = (RoomId, RoomId)> + '_ {
        self.supplied
            .iter()
            .flat_map(|(&kitchen, rooms)| rooms.iter().map(move |&room| (kitchen, room)))
    }

    /// The working kitchen that cooks for `room`, if it has one.
    pub fn kitchen_for(&self, room: RoomId) -> Option<&RoomRecord> {
        self.get(room)?
            .kitchen
            .and_then(|kitchen| self.get(kitchen))
            .filter(|kitchen| kitchen.is_working())
    }

    /// The room whose orders meals cooked in `room` go to: for a kitchen,
    /// the rooms it cooks for; for any other room, itself.
    pub fn order_rooms(&self, room: RoomId) -> Vec<RoomId> {
        match self.supplied.get(&room) {
            Some(rooms) => rooms.iter().copied().collect(),
            None => vec![room],
        }
    }

    /// The room whose books a sale made at `object` goes in: the room the
    /// object counts for, unless that is a kitchen, when it is the room it
    /// cooks for that `at` is in, or failing that the first one.
    pub fn books_for(&self, object: Entity, at: Option<TilePos>) -> Option<RoomId> {
        let room = self.room_of_object(object)?;
        let Some(supplied) = self.supplied.get(&room) else {
            return Some(room);
        };
        let inside = at.and_then(|at| {
            supplied
                .iter()
                .copied()
                .find(|id| self.get(*id).is_some_and(|record| record.contains(at)))
        });
        inside.or_else(|| supplied.first().copied()).or(Some(room))
    }

    /// Working rooms that serve `need`, in id order.
    pub fn working(&self, need: RoomNeed) -> impl Iterator<Item = &RoomRecord> + '_ {
        self.serving[need.index()]
            .keys()
            .filter_map(|id| self.records.get(id))
    }

    /// How many working rooms serve `need`.
    pub fn working_count(&self, need: RoomNeed) -> usize {
        self.serving[need.index()].len()
    }

    /// The working room serving `need` nearest to `from` in a straight
    /// line, to its nearest entrance, levels counted at their height (see
    /// [`RoomRecord::distance_from`]). Ties go to the lower id. A linear
    /// pass over the working rooms of that need only, measuring entrances
    /// only for rooms whose bounding rectangle is nearer than the best so
    /// far; no tiles are scanned.
    pub fn nearest(&self, need: RoomNeed, from: TilePos) -> Option<Nearest> {
        self.nearest_where(need, from, |_| true)
    }

    /// As [`Rooms::nearest`], among the rooms `accept` lets through, such
    /// as rooms on the walker's level or ones not already full.
    pub fn nearest_where(
        &self,
        need: RoomNeed,
        from: TilePos,
        mut accept: impl FnMut(&RoomRecord) -> bool,
    ) -> Option<Nearest> {
        let mut best: Option<Nearest> = None;
        for (&room, &(bounds, entity)) in &self.serving[need.index()] {
            // Every entrance is on the room's tiles' edges, so never nearer
            // than its bounding rectangle.
            if best.is_some_and(|best| rect_distance(bounds, from) >= best.distance) {
                continue;
            }
            let Some(record) = self.records.get(&room) else {
                continue;
            };
            let distance = record.distance_from(from);
            if best.is_some_and(|best| distance >= best.distance) {
                continue;
            }
            if accept(record) {
                best = Some(Nearest {
                    room,
                    entity,
                    distance,
                });
            }
        }
        best
    }

    /// Status recomputes since the game started, across every room.
    pub fn recomputes(&self) -> u64 {
        self.recomputes
    }

    /// Rooms waiting for their status to be worked out.
    pub fn pending(&self) -> usize {
        self.dirty.len()
    }

    // --- Mutation, for this crate only.

    pub(crate) fn allocate_id(&mut self) -> RoomId {
        let id = RoomId(self.next_id);
        self.next_id += 1;
        id
    }

    pub(crate) fn insert(&mut self, record: RoomRecord) {
        self.dirty.insert(record.id);
        self.records.insert(record.id, record);
    }

    pub(crate) fn get_mut(&mut self, id: RoomId) -> Option<&mut RoomRecord> {
        self.records.get_mut(&id)
    }

    pub(crate) fn remove(&mut self, id: RoomId) -> Option<RoomRecord> {
        let record = self.records.remove(&id)?;
        self.dirty.remove(&id);
        for serving in &mut self.serving {
            serving.remove(&id);
        }
        for object in &record.objects {
            if self.object_rooms.get(object) == Some(&id) {
                self.object_rooms.remove(object);
            }
        }
        self.relink(id, record.kitchen, None);
        // The rooms it cooked for have lost their kitchen.
        if let Some(supplied) = self.supplied.remove(&id) {
            for room in supplied {
                self.mark_dirty(room);
            }
        }
        Some(record)
    }

    /// Moves `room` from kitchen `old`'s list to kitchen `new`'s.
    pub(crate) fn relink(&mut self, room: RoomId, old: Option<RoomId>, new: Option<RoomId>) {
        if old == new {
            return;
        }
        if let Some(old) = old
            && let Some(supplied) = self.supplied.get_mut(&old)
        {
            supplied.remove(&room);
            if supplied.is_empty() {
                self.supplied.remove(&old);
            }
        }
        if let Some(new) = new {
            self.supplied.entry(new).or_default().insert(room);
        }
    }

    pub(crate) fn mark_dirty(&mut self, id: RoomId) {
        if self.records.contains_key(&id) {
            self.dirty.insert(id);
        }
    }

    pub(crate) fn take_dirty(&mut self) -> BTreeSet<RoomId> {
        std::mem::take(&mut self.dirty)
    }

    /// Replaces a room's objects in the object index.
    pub(crate) fn reindex_objects(&mut self, id: RoomId, old: &[Entity], new: &[Entity]) {
        for object in old {
            if self.object_rooms.get(object) == Some(&id) {
                self.object_rooms.remove(object);
            }
        }
        for object in new {
            self.object_rooms.insert(*object, id);
        }
    }

    /// Puts a room in or out of the per-need index of working rooms.
    pub(crate) fn reindex_serving(&mut self, id: RoomId) {
        for serving in &mut self.serving {
            serving.remove(&id);
        }
        let Some(record) = self.records.get(&id) else {
            return;
        };
        if !record.status.working {
            return;
        }
        for need in &record.serves {
            self.serving[need.index()].insert(id, (record.bounds, record.entity));
        }
    }

    pub(crate) fn count_recompute(&mut self) {
        self.recomputes += 1;
    }
}

/// The room of a tile and everything about it, in one system parameter.
/// Server only, like [`Rooms`].
#[derive(SystemParam)]
pub struct RoomLookup<'w> {
    pub map: Res<'w, RoomMap>,
    pub rooms: Res<'w, Rooms>,
}

impl RoomLookup<'_> {
    /// The room `tile` is in.
    pub fn at(&self, tile: TilePos) -> Option<&RoomRecord> {
        self.map.at(tile).and_then(|id| self.rooms.get(id))
    }

    pub fn get(&self, id: RoomId) -> Option<&RoomRecord> {
        self.rooms.get(id)
    }
}

/// Every room's entity by id, on server and client alike. Kept from the
/// replicated [`Room`] component.
#[derive(Resource, Default, Debug)]
pub struct RoomIndex(HashMap<RoomId, Entity>);

impl RoomIndex {
    pub fn get(&self, id: RoomId) -> Option<Entity> {
        self.0.get(&id).copied()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (RoomId, Entity)> + '_ {
        self.0.iter().map(|(id, entity)| (*id, *entity))
    }
}

pub(crate) fn index_room(insert: On<Insert<Room>>, rooms: Query<&Room>, mut index: ResMut<RoomIndex>) {
    if let Ok(room) = rooms.get(insert.entity) {
        index.0.insert(room.id, insert.entity);
    }
}

pub(crate) fn unindex_room(
    remove: On<Remove<Room>>,
    rooms: Query<&Room>,
    mut index: ResMut<RoomIndex>,
) {
    if let Ok(room) = rooms.get(remove.entity)
        && index.0.get(&room.id) == Some(&remove.entity)
    {
        index.0.remove(&room.id);
    }
}
