//! Litter from sales, and the bins that catch it.

use bevy::prelude::*;
use fields::Fields;
use net::Role;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::Sold;
use protocol::grime::Bin;
use protocol::peons::PeonMotion;
use protocol::research::Modifiers;

use crate::{LITTER, RoomFinder, buildup, level_at, tile_under, tuning};

/// Gives every placed bin a [`Bin`]. Runs on the server.
pub(crate) fn fit_bin(
    add: On<Add<PlacedObject>>,
    role: Option<Res<Role>>,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
    mut commands: Commands,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    let Ok(object) = objects.get(add.entity) else {
        return;
    };
    if data
        .object(&object.def)
        .is_some_and(|def| def.kind == ObjectKind::Bin)
    {
        commands
            .entity(add.entity)
            .insert(Bin::new(tuning::BIN_CAPACITY));
    }
}

/// Rubbish someone is still holding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Rubbish {
    /// Who has it. `None` drops it at `at`.
    #[serde(with = "protocol::save::entity_opt")]
    pub buyer: Option<Entity>,
    /// Where it was bought.
    pub at: TilePos,
    pub pieces: u32,
    /// The tick they are done with it.
    pub due: u64,
}

/// Rubbish bought and not yet thrown away, in order of sale. Server only.
#[derive(Resource, Default, Debug)]
pub struct PendingLitter(pub Vec<Rubbish>);

/// Pieces of rubbish owed from sales, below one piece, across all sales.
/// Server only.
#[derive(Resource, Default, Debug)]
pub struct LitterCarry(pub f32);

/// Every sale but fuel becomes rubbish a little later: more for a meal than
/// a can, and more again for a sale in a diner or snack bar with no bin.
pub(crate) fn collect_sales(
    clock: Res<GameClock>,
    data: Res<GameData>,
    rooms: RoomFinder,
    modifiers: Option<Res<Modifiers>>,
    bins: Query<(), With<Bin>>,
    mut sold: MessageReader<Sold>,
    mut pending: ResMut<PendingLitter>,
    mut carry: ResMut<LitterCarry>,
) {
    let buildup = buildup(modifiers.as_deref());
    for sale in sold.read() {
        let Some(good) = data.good(&sale.good) else {
            continue;
        };
        let per_unit = tuning::litter_per_unit(good.kind);
        if per_unit <= 0.0 || sale.units == 0 {
            continue;
        }
        let room = rooms.of_object(sale.object).or_else(|| rooms.at(sale.at));
        let room_factor = room
            .filter(|room| !room.objects().iter().any(|&object| bins.contains(object)))
            .map_or(1.0, |room| tuning::room_litter(room.kind()));
        carry.0 += sale.units as f32 * per_unit * room_factor * buildup;
        let pieces = carry.0.floor();
        carry.0 -= pieces;
        if pieces < 1.0 {
            continue;
        }
        pending.0.push(Rubbish {
            buyer: sale.buyer,
            at: sale.at,
            pieces: pieces as u32,
            due: clock.tick + tuning::LITTER_DELAY_TICKS,
        });
    }
}

/// Throws away rubbish that is due: into a bin with room in the room the
/// buyer stands in, or the nearest bin with room in reach, or onto the
/// buyer's tile.
pub(crate) fn drop_litter(
    clock: Res<GameClock>,
    rooms: RoomFinder,
    mut pending: ResMut<PendingLitter>,
    peons: Query<&PeonMotion>,
    mut bins: Query<(Entity, &PlacedObject, &mut Bin)>,
    mut fields: ResMut<Fields>,
) {
    let now = clock.tick;
    if pending.0.iter().all(|rubbish| rubbish.due > now) {
        return;
    }
    let (due, waiting): (Vec<Rubbish>, Vec<Rubbish>) =
        pending.0.drain(..).partition(|rubbish| rubbish.due <= now);
    pending.0 = waiting;
    for rubbish in due {
        let (pos, tile) = match rubbish.buyer {
            Some(buyer) => match peons.get(buyer) {
                Ok(motion) => (motion.pos, tile_under(motion.pos)),
                // Gone aboard, and took it with them.
                Err(_) => continue,
            },
            None => (rubbish.at.center(), rubbish.at),
        };
        let in_room: &[Entity] = rooms.at(tile).map_or(&[], |room| room.objects());
        let mut left = rubbish.pieces;
        while left > 0 {
            let Some(mut bin) = nearest_bin(&mut bins, pos, in_room) else {
                break;
            };
            let taken = left.min(bin.room() as u32);
            bin.fill += taken as u8;
            left -= taken;
        }
        if left > 0 {
            fields.add(LITTER, tile, left.min(i16::MAX as u32) as i16);
        }
    }
}

/// The bin with room for rubbish held at `pos`: the nearest of those among
/// `in_room` (the objects of the room the holder stands in), or else the
/// nearest within reach on the same level.
fn nearest_bin<'a>(
    bins: &'a mut Query<(Entity, &PlacedObject, &mut Bin)>,
    pos: Vec3,
    in_room: &[Entity],
) -> Option<Mut<'a, Bin>> {
    let level = level_at(pos);
    let distance = |object: &PlacedObject| {
        let centre = object.center();
        Vec2::new(centre.x - pos.x, centre.z - pos.z).length()
    };
    // Between bins as near, the first by where it stands.
    let nearest = |candidates: Vec<(Entity, f32, build::ObjectKey)>| {
        candidates
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)))
    };
    let open: Vec<(Entity, f32, bool, build::ObjectKey)> = bins
        .iter()
        .filter(|(_, object, bin)| object.origin.level == level && !bin.is_full())
        .map(|(entity, object, _)| {
            let key = build::ObjectKey::of(object);
            (entity, distance(object), in_room.contains(&entity), key)
        })
        .collect();
    let best = nearest(
        open.iter()
            .filter(|(_, _, mine, _)| *mine)
            .map(|&(entity, d, _, key)| (entity, d, key))
            .collect(),
    )
    .or_else(|| {
        nearest(
            open.iter()
                .filter(|(_, d, ..)| *d <= tuning::BIN_REACH)
                .map(|&(entity, d, _, key)| (entity, d, key))
                .collect(),
        )
    })?;
    bins.get_mut(best.0).ok().map(|(_, _, bin)| bin)
}
