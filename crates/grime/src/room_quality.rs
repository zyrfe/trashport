//! How clean each room is, fed to the rooms crate as the `Cleanliness` term
//! of the room's quality.
//!
//! Every [`tuning::ROOM_TICKS`] each room is looked at. Its tiles are
//! counted again only when something on them may have changed: a field
//! chunk under the room changed since the last count
//! ([`Fields::changed_since`]), or the room itself did (its tiles or
//! objects, which moves its revision). Full bins and discovered nests are
//! checked every time, which is cheap: a room holds few objects, and the
//! port few nests. A `SetRoomQuality` goes out only when a room's points
//! change.
//!
//! Points ([`room_points`]): [`tuning::ROOM_CLEAN_BONUS`] for a spotless
//! room, less losses for grime and crust (by stage, as a share of the
//! room), litter, full bins and pest nests. Nests are folded in here
//! because rooms take one cleanliness term; a nest someone has seen makes a
//! room as unwelcoming as filth does.

use std::collections::BTreeMap;

use bevy::prelude::*;
use fields::Fields;
use protocol::clock::GameClock;
use protocol::grime::{Bin, GrimeStage, is_encrusted};
use protocol::pests::Nest;
use protocol::rooms::{QualitySource, RoomId, SetRoomQuality};
use rooms::{RoomMap, RoomRecord, Rooms};

use crate::{CRUST, GRIME, LITTER, summary, tuning};

/// What lies in one room, as last counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomCounts {
    pub tiles: u32,
    /// Tiles at dusty or worse, grimy or worse, and filthy, as in
    /// `Cleanliness`.
    pub dusty: u32,
    pub dirty: u32,
    pub filthy: u32,
    pub encrusted: u32,
    /// Pieces of litter on its floor.
    pub litter: u32,
    /// Full bins standing in it.
    pub full_bins: u32,
    /// Discovered pest nests on its tiles, and the critters in them.
    pub nests: u32,
    pub critters: u32,
}

/// The room's cleanliness in points of room quality, from its counts.
pub fn room_points(counts: &RoomCounts) -> i16 {
    let area = counts.tiles.max(1) as f32;
    let bad = summary::badness(counts.dusty, counts.dirty, counts.filthy, counts.encrusted);
    let grime = (tuning::ROOM_GRIME_SCALE * bad / area).min(tuning::ROOM_GRIME_MAX);
    let litter = (tuning::ROOM_LITTER_POINTS * counts.litter as f32).min(tuning::ROOM_LITTER_MAX);
    let bins =
        (tuning::ROOM_FULL_BIN_POINTS * counts.full_bins as f32).min(tuning::ROOM_FULL_BIN_MAX);
    let nests = (tuning::ROOM_NEST_POINTS * counts.nests as f32
        + counts.critters as f32 / tuning::ROOM_CRITTERS_PER_POINT)
        .min(tuning::ROOM_NEST_MAX);
    (tuning::ROOM_CLEAN_BONUS - grime - litter - bins - nests).round() as i16
}

/// The grime, crust and litter on a room's tiles.
pub fn count_tiles(fields: &Fields, room: &RoomRecord) -> RoomCounts {
    let mut counts = RoomCounts::default();
    for tile in room.tiles() {
        counts.tiles += 1;
        let stage = GrimeStage::of(fields.get(GRIME, tile));
        counts.dusty += (stage >= GrimeStage::Dusty) as u32;
        counts.dirty += (stage >= GrimeStage::Grimy) as u32;
        counts.filthy += (stage >= GrimeStage::Filthy) as u32;
        counts.encrusted += is_encrusted(fields.get(CRUST, tile)) as u32;
        counts.litter += fields.get(LITTER, tile) as u32;
    }
    counts
}

#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    /// The fields' generation at the last count.
    generation: u64,
    /// The room's revision at the last count.
    revision: u64,
    counts: RoomCounts,
    /// The points last sent; `None` before the first.
    points: Option<i16>,
}

/// Each room's cleanliness, as last worked out and sent. Server only.
#[derive(Resource, Default, Debug)]
pub struct RoomCleanliness {
    rooms: BTreeMap<RoomId, Seen>,
    counted: u64,
}

impl RoomCleanliness {
    /// The points last sent for `room`.
    pub fn points(&self, room: RoomId) -> Option<i16> {
        self.rooms.get(&room).and_then(|seen| seen.points)
    }

    /// What `room` held when last looked at.
    pub fn counts(&self, room: RoomId) -> Option<RoomCounts> {
        self.rooms.get(&room).map(|seen| seen.counts)
    }

    /// How many times a room's tiles have been counted. For tests and
    /// profiling: a room where nothing changed is not counted again.
    pub fn counted(&self) -> u64 {
        self.counted
    }
}

/// Every [`tuning::ROOM_TICKS`]: works out the cleanliness of rooms where
/// something changed, and sends the rooms crate what moved.
pub(crate) fn refresh_rooms(
    clock: Res<GameClock>,
    fields: Res<Fields>,
    rooms: Option<Res<Rooms>>,
    map: Option<Res<RoomMap>>,
    bins: Query<&Bin>,
    nests: Query<&Nest>,
    mut state: ResMut<RoomCleanliness>,
    mut quality: MessageWriter<SetRoomQuality>,
) {
    if !clock.tick.is_multiple_of(tuning::ROOM_TICKS) {
        return;
    }
    let (Some(rooms), Some(map)) = (rooms, map) else {
        return;
    };
    let mut infested: BTreeMap<RoomId, (u32, u32)> = BTreeMap::new();
    for nest in nests.iter().filter(|nest| nest.discovered) {
        if let Some(room) = map.at(nest.tile) {
            let entry = infested.entry(room).or_default();
            entry.0 += 1;
            entry.1 += nest.population as u32;
        }
    }
    let state = &mut *state;
    state.rooms.retain(|id, _| rooms.get(*id).is_some());
    for room in rooms.iter() {
        let seen = state.rooms.entry(room.id()).or_default();
        let bounds = room.bounds();
        let stale = seen.points.is_none()
            || seen.revision != room.revision()
            || [GRIME, LITTER, CRUST]
                .into_iter()
                .any(|kind| fields.changed_since(kind, bounds, seen.generation));
        if stale {
            let counts = count_tiles(&fields, room);
            seen.counts = RoomCounts {
                full_bins: seen.counts.full_bins,
                nests: seen.counts.nests,
                critters: seen.counts.critters,
                ..counts
            };
            seen.generation = fields.generation();
            seen.revision = room.revision();
            state.counted += 1;
        }
        seen.counts.full_bins = room
            .objects()
            .iter()
            .filter(|&&object| bins.get(object).is_ok_and(Bin::is_full))
            .count() as u32;
        (seen.counts.nests, seen.counts.critters) =
            infested.get(&room.id()).copied().unwrap_or_default();
        let points = room_points(&seen.counts);
        if seen.points != Some(points) {
            seen.points = Some(points);
            quality.write(SetRoomQuality {
                room: room.id(),
                source: QualitySource::Cleanliness,
                points,
            });
        }
    }
}
