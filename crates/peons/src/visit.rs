//! Customers in rooms: a visit to one room for one need, as a series of
//! stages ([`Stage`]), each a walk or a wait.
//!
//! - **Snack bar and shop.** Walk in to a counter, queue at its customer
//!   side, and buy once a clerk (or a cook) is serving at its `staff` socket.
//!   The goods come from the stocked objects in the room (cabinets, shelves,
//!   racks), sold with the buyer at the counter. A shopper browses a free
//!   shelf or rack for a moment first, and buys from it if it has something
//!   they will pay for; otherwise, and for everyone else, the goods come from
//!   any of the room's objects that has something, picked at random, so
//!   every shelf and cabinet sells ([`buy_in_room`]). A snack bar customer
//!   with a free seat sits down to eat or drink.
//! - **Diner.** Order and pay at the counter as above; a meal comes from a
//!   cooker (the grill, a noodle counter, or the cookers of a working back
//!   kitchen next door, see [`menu`]) and goes on the diner's order list
//!   ([`RoomLife::order_paid`]), which the kitchen's cooks work through too. The customer takes a free seat and
//!   waits while a cook at the grill works through the orders in turn, a
//!   grill's batch at a time ([`tuning::MEALS_PER_BATCH`]), then eats. No
//!   free seat: they wait and eat standing, with [`Thought::NowhereToSit`].
//!   A kitchen far behind turns new customers away ([`kitchen_backlog`]). A
//!   customer who leaves before their meal reaches them (recalled, the room
//!   closed, tired of waiting) gets their money back: a meal not yet started
//!   goes back on the cooker's stock, one already cooking is wasted and
//!   booked as spoilage (`prune_claims` in the crate root).
//!
//! Customers on their way to a counter count towards its line, half each,
//! so a crowd that sets off at once does not all join one that will be
//! hopeless by the time they get there ([`offers`]).
//! - **Restroom.** A free toilet, then a free sink. With every toilet taken
//!   they queue in the room's line at its entrance ([`room_line_slot`]).
//! - **Lounge.** A free seat to rest on; for fun, a free arcade cabinet or
//!   jukebox (objects tagged `fun`).
//!
//! Loose objects outside rooms work the same way with no room: a toilet on
//! the apron, a jukebox by the pad.
//!
//! Seats, single-use objects and places in line are claimed in [`Claims`]
//! when a stage starts and kept only while the task names them, so every way
//! out of a visit releases them: finishing, giving up, being recalled to the
//! ship, the room stopping working, the object being bulldozed.

use bevy::prelude::*;
use content::Pose;
use economy::{Choice, SaleAt, Till, choose_for_species, has_kind_in_stock, sells_kind};
use protocol::coords::TilePos;
use protocol::economy::{GoodKind, Stock};
use protocol::peons::{Activity, Need, ObjectUsed, PeonMotion, PeonStatus, Thought};
use protocol::rooms::{RoomId, RoomProblem};
use rooms::RoomRecord;

use crate::life::RoomLife;
use crate::needs::Feeling;
use crate::{
    Brain, Claims, Commons, Step, Surroundings, Task, Walker, queue, set_thought,
    start_walk, tuning, walk,
};

/// What a seat is taken for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SeatFor {
    /// A rest in a lounge.
    Rest,
    /// Eating or drinking something bought at a counter.
    Snack,
    /// Waiting for meal order `id`, then eating it.
    Meal(u64),
}

/// A single-use object and what it is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UseKind {
    Toilet,
    Sink,
    /// An arcade cabinet or jukebox.
    Play,
}

impl UseKind {
    pub fn tag(self) -> &'static str {
        match self {
            UseKind::Toilet => tuning::TAG_TOILET,
            UseKind::Sink => tuning::TAG_SINK,
            UseKind::Play => tuning::TAG_FUN,
        }
    }

    fn activity(self) -> Activity {
        match self {
            UseKind::Toilet => Activity::UsingToilet,
            UseKind::Sink => Activity::Washing,
            UseKind::Play => Activity::Playing,
        }
    }

    fn ticks(self) -> (u64, u64) {
        match self {
            UseKind::Toilet => tuning::TOILET_TICKS,
            UseKind::Sink => tuning::SINK_TICKS,
            UseKind::Play => tuning::PLAY_TICKS,
        }
    }
}

/// One step of a visit.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Stage {
    /// Walking to a shelf or rack to look before buying.
    ToShelf {
        #[serde(with = "protocol::entity_serde")]
        shelf: Entity,
    },
    Browse {
        #[serde(with = "protocol::entity_serde")]
        shelf: Entity,
        until: u64,
    },
    /// Walking to the counter; joins its line on the way if there is one.
    ToCounter {
        #[serde(with = "protocol::entity_serde")]
        counter: Entity,
    },
    /// In line for the counter.
    Line {
        #[serde(with = "protocol::entity_serde")]
        counter: Entity,
        since: u64,
    },
    /// At the counter, waiting to be served (`done` is `None`) or being
    /// served until `done`.
    Counter {
        #[serde(with = "protocol::entity_serde")]
        counter: Entity,
        since: u64,
        done: Option<u64>,
    },
    /// Walking to seat `seat` of `object`.
    ToSeat {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        seat: usize,
        meal: SeatFor,
    },
    /// On the seat since `since`, until `until` (waiting for a meal while
    /// `None`).
    Seat {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        seat: usize,
        meal: SeatFor,
        since: u64,
        until: Option<u64>,
    },
    /// No seat: standing where they are, waiting for meal `order`, then
    /// eating until `until`.
    Stand {
        order: u64,
        since: u64,
        until: Option<u64>,
    },
    /// Walking to a single-use object.
    ToUse {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        kind: UseKind,
    },
    Use {
        #[serde(with = "protocol::entity_serde")]
        object: Entity,
        kind: UseKind,
        until: u64,
    },
    /// Waiting for a free object of `kind`: in the room's line (`line` is
    /// the room's entity) or where they stand (`None`).
    Wait {
        #[serde(with = "protocol::save::entity_opt")]
        line: Option<Entity>,
        kind: UseKind,
        since: u64,
    },
    LeaveRestroom,
}

impl Stage {
    /// The line the stage stands in: a counter's or a room's.
    pub fn line(&self) -> Option<Entity> {
        match *self {
            Stage::ToCounter { counter }
            | Stage::Line { counter, .. }
            | Stage::Counter { counter, .. } => Some(counter),
            Stage::Wait { line, .. } => line,
            _ => None,
        }
    }

    pub fn seat(&self) -> Option<(Entity, usize)> {
        match *self {
            Stage::ToSeat { object, seat, .. } | Stage::Seat { object, seat, .. } => {
                Some((object, seat))
            }
            _ => None,
        }
    }

    /// The single-use object the stage holds: a shelf, toilet, sink, arcade.
    pub fn used(&self) -> Option<Entity> {
        match *self {
            Stage::ToShelf { shelf } | Stage::Browse { shelf, .. } => Some(shelf),
            Stage::ToUse { object, .. } | Stage::Use { object, .. } => Some(object),
            _ => None,
        }
    }

    pub fn activity(&self, moving: bool) -> Activity {
        match *self {
            Stage::Browse { .. } => Activity::Browsing,
            Stage::Line { .. } | Stage::Wait { .. } if !moving => Activity::Queuing,
            Stage::Counter { .. } => Activity::Buying,
            Stage::Seat {
                meal: SeatFor::Snack,
                ..
            } => Activity::Eating,
            Stage::Seat {
                meal: SeatFor::Meal(_),
                until: Some(_),
                ..
            } => Activity::Eating,
            Stage::Seat { .. } => Activity::Sitting,
            Stage::Stand { until: Some(_), .. } => Activity::Eating,
            Stage::Use { kind, .. } => kind.activity(),
            _ if moving => Activity::Walking,
            _ => Activity::Idle,
        }
    }

    /// Whether the customer is in the middle of eating what they paid for,
    /// which they finish even if the room stops working.
    fn finishing(&self) -> bool {
        matches!(
            self,
            Stage::Seat {
                meal: SeatFor::Snack,
                ..
            } | Stage::Seat {
                meal: SeatFor::Meal(_),
                until: Some(_),
                ..
            } | Stage::Stand { until: Some(_), .. }
                | Stage::Use { .. }
        )
    }
}

// ---------------------------------------------------------------------------
// Looking at rooms and objects

/// Whether `object` carries `tag` in `objects.ron`.
pub fn has_tag(world: &Surroundings, object: Entity, tag: &str) -> bool {
    world
        .index
        .get(object)
        .and_then(|placed| world.data.object(&placed.def))
        .is_some_and(|def| def.has_tag(tag))
}

/// The places to sit on an object: its `seat_N` sockets, or its `use`
/// socket if it has none. With the socket's name.
pub fn seat_poses(world: &Surroundings, object: Entity) -> Vec<(String, Pose)> {
    let Some(placed) = world.index.get(object) else {
        return Vec::new();
    };
    let seats = world.metas.object_sockets(placed, "seat");
    if seats.is_empty() {
        vec![("use".to_owned(), world.use_spot(placed))]
    } else {
        seats
    }
}

/// The nearest free seat on any of `objects` to `from`.
pub fn free_seat(
    world: &Surroundings,
    claims: &Claims,
    objects: &[Entity],
    from: Vec3,
) -> Option<(Entity, usize, Pose)> {
    let mut best: Option<(f32, Option<build::ObjectKey>, usize, Entity, Pose)> = None;
    for &object in objects {
        if world.is_broken(object) {
            continue;
        }
        let key = world.index.key(object);
        for (index, (_, pose)) in seat_poses(world, object).into_iter().enumerate() {
            if claims.seats.contains_key(&(object, index)) {
                continue;
            }
            let distance = pose.pos.distance(from);
            if best.is_none_or(|(d, k, i, ..)| (distance, key, index) < (d, k, i)) {
                best = Some((distance, key, index, object, pose));
            }
        }
    }
    best.map(|(_, _, seat, object, pose)| (object, seat, pose))
}

/// The nearest free, working object among `objects` that carries `tag`.
pub fn free_object(
    world: &Surroundings,
    claims: &Claims,
    objects: &[Entity],
    from: Vec3,
    tag: &str,
) -> Option<(Entity, Pose)> {
    objects
        .iter()
        .copied()
        .filter(|&object| {
            !world.is_broken(object)
                && !claims.uses.contains_key(&object)
                && has_tag(world, object, tag)
        })
        .filter_map(|object| {
            let placed = world.index.get(object)?;
            Some((object, world.use_spot(placed)))
        })
        .min_by(|a, b| {
            a.1.pos
                .distance(from)
                .total_cmp(&b.1.pos.distance(from))
                .then(world.index.key(a.0).cmp(&world.index.key(b.0)))
        })
}

/// The kinds of goods that satisfy `need`, best first.
pub fn kinds_for(need: Need) -> &'static [GoodKind] {
    match need {
        Need::Thirst => &[GoodKind::Drink],
        Need::Hunger => &[GoodKind::Meal, GoodKind::Food],
        Need::Shopping => &[GoodKind::Retail],
        _ => &[],
    }
}

/// The kinds of goods a visitor buys for `need`, best first. One with no
/// time for a cooked meal (`hurried`: crew on a quick refuelling stop, or
/// anyone due back aboard soon, see `Brain::hurried`) makes do with a
/// snack from a cabinet.
pub fn kinds_for_visitor(need: Need, hurried: bool) -> &'static [GoodKind] {
    match need {
        Need::Hunger if hurried => &[GoodKind::Food],
        _ => kinds_for(need),
    }
}

/// Whether customers buy for `need` at a counter.
pub fn at_counter(need: Need) -> bool {
    !kinds_for(need).is_empty()
}

/// The objects whose stock a room sells: its own, then the cookers of the
/// working back kitchen next door that cooks for it, if any.
pub fn menu(world: &Surroundings, record: &RoomRecord) -> Vec<Entity> {
    let mut objects = record.objects().to_vec();
    if let Some(kitchen) = world.rooms.and_then(|rooms| rooms.kitchen_for(record.id())) {
        objects.extend_from_slice(kitchen.objects_tagged(tuning::TAG_COOKER));
    }
    objects
}

/// The cookers a room's meals come from: its own, and those of the working
/// back kitchen next door.
fn has_cookers(world: &Surroundings, record: &RoomRecord) -> bool {
    !record.objects_tagged(tuning::TAG_COOKER).is_empty()
        || world
            .rooms
            .and_then(|rooms| rooms.kitchen_for(record.id()))
            .is_some_and(|kitchen| !kitchen.objects_tagged(tuning::TAG_COOKER).is_empty())
}

/// The stocked objects that sell goods for `need` to a visitor in a room
/// (see [`kinds_for_visitor`]), in the order of its [`menu`], skipping
/// broken ones.
fn sources(
    world: &Surroundings,
    record: &RoomRecord,
    need: Need,
    quick: bool,
    stocks: &Query<&mut Stock>,
) -> Vec<Entity> {
    menu(world, record)
        .into_iter()
        .filter(|&object| !world.is_broken(object))
        .filter(|&object| {
            stocks.get(object).is_ok_and(|stock| {
                kinds_for_visitor(need, quick)
                    .iter()
                    .any(|&kind| sells_kind(stock, world.data, kind))
            })
        })
        .collect()
}

/// Why a room cannot take a customer for a need right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It sells nothing for the need, or holds nothing for it.
    NotOffered,
    /// It sells it but has none left.
    SoldOut,
    /// Its clerk or cook is not on duty.
    NoStaff,
    /// Everything for the need is out of order.
    Broken,
    /// The line is already [`tuning::MAX_LINE`] long.
    LineFull,
}

/// Whether `record` can serve a customer with `need` now.
pub fn offers(
    world: &Surroundings,
    commons: &Commons,
    record: &RoomRecord,
    need: Need,
    stocks: &Query<&mut Stock>,
) -> Result<(), Refusal> {
    offers_to(world, commons, record, need, false, stocks)
}

/// As [`offers`], for a visitor who may be `hurried` (no time for a cooked
/// meal): they buy only what [`kinds_for_visitor`] gives them.
pub fn offers_to(
    world: &Surroundings,
    commons: &Commons,
    record: &RoomRecord,
    need: Need,
    hurried: bool,
    stocks: &Query<&mut Stock>,
) -> Result<(), Refusal> {
    let quick = hurried;
    let objects = record.objects();
    let any_working = |tag: &str| {
        let tagged: Vec<Entity> = record.objects_tagged(tag).to_vec();
        if tagged.is_empty() {
            return Err(Refusal::NotOffered);
        }
        if tagged.iter().all(|&o| world.is_broken(o)) {
            return Err(Refusal::Broken);
        }
        Ok(())
    };
    match need {
        Need::Thirst | Need::Hunger | Need::Shopping => {
            any_working(tuning::TAG_COUNTER)?;
            let sources = sources(world, record, need, quick, stocks);
            if sources.is_empty() {
                return Err(Refusal::NotOffered);
            }
            let in_stock = sources.iter().any(|&object| {
                stocks.get(object).is_ok_and(|stock| {
                    kinds_for_visitor(need, quick)
                        .iter()
                        .any(|&kind| has_kind_in_stock(stock, world.data, kind))
                })
            });
            if !in_stock {
                return Err(Refusal::SoldOut);
            }
            if choose_counter(world, commons, record).is_none() {
                return Err(Refusal::LineFull);
            }
            let duty = commons.life.duty(record.id());
            let staffed = world
                .data
                .room_type(record.kind())
                .is_none_or(|def| def.staff.is_none());
            if !staffed && duty.clerks == 0 && duty.cooks == 0 {
                return Err(Refusal::NoStaff);
            }
            // A kitchen far behind: a hungry customer sees the crowd at
            // the pass and does not join it.
            let cooking = need == Need::Hunger && !quick && has_cookers(world, record);
            if cooking && commons.life.pending(record.id()) >= kitchen_backlog(duty.cooks) {
                return Err(Refusal::LineFull);
            }
            Ok(())
        }
        Need::Toilet => {
            any_working(tuning::TAG_TOILET)?;
            let waiting = commons.claims.line_len(record.entity());
            let limit = restroom_head(record)
                .and_then(|(head, _)| queue::painted_path(world, head))
                .map_or(tuning::MAX_LINE, <[_]>::len);
            if waiting >= limit {
                return Err(Refusal::LineFull);
            }
            Ok(())
        }
        Need::Fun => any_working(tuning::TAG_FUN),
        Need::Rest => {
            let seats = record.objects_tagged(tuning::TAG_SEAT);
            if seats.is_empty() || objects.is_empty() {
                return Err(Refusal::NotOffered);
            }
            if seats.iter().all(|&o| world.is_broken(o)) {
                return Err(Refusal::Broken);
            }
            Ok(())
        }
    }
}

/// Meals on order at which a kitchen with `cooks` on duty turns new
/// customers away: [`tuning::KITCHEN_BACKLOG_BATCHES`] batches a cook.
pub fn kitchen_backlog(cooks: u8) -> usize {
    cooks.max(1) as usize * tuning::MEALS_PER_BATCH * tuning::KITCHEN_BACKLOG_BATCHES
}

/// Places a room offers for `need`: its published capacity, or for fun the
/// fun objects in it.
pub fn capacity(record: &RoomRecord, need: Need) -> u16 {
    match need {
        Need::Fun => record.objects_tagged(tuning::TAG_FUN).len() as u16,
        _ => record.stats().capacity(need.room_need()),
    }
}

/// Whether a walker on `start` can get into the room: through one of its
/// entrances, or to any of its tiles.
pub fn room_reachable(world: &Surroundings, record: &RoomRecord, start: TilePos) -> bool {
    record
        .entrances()
        .iter()
        .flat_map(|entrance| entrance.inside_tiles())
        .any(|tile| world.nav.reachable(start, tile))
}

fn restroom_head(record: &RoomRecord) -> Option<(TilePos, IVec2)> {
    let entrance = record.entrances().first()?;
    let head = entrance.outside_tiles().nth(usize::from(entrance.width()) / 2)?;
    Some((head, entrance.side.step()))
}

/// Place `place` of the line for a room's toilets: from the middle of its
/// first entrance, starting on the outside tile.
pub fn room_line_slot(world: &Surroundings, record: &RoomRecord, place: usize) -> Option<Pose> {
    let (mut tile, outward) = restroom_head(record)?;
    if !world.nav.is_walkable(tile) { return None; }
    let head = Pose::new(tile.center(), content::yaw_towards(Vec3::new(-outward.x as f32, 0.0, -outward.y as f32)));
    if let Some(slots) = queue::painted_slots(world, tile, head) {
        return slots.get(place).copied();
    }
    let sideways = IVec2::new(-outward.y, outward.x);
    let mut used = vec![tile];
    let mut facing = outward;
    for _ in 0..place {
        // Bend along the wall when the straight line runs out of apron.
        let (direction, next) = [outward, sideways, -sideways, -outward].into_iter()
            .map(|dir| (dir, tile.offset(dir.x, dir.y)))
            .find(|(_, next)| !used.contains(next)
                && !record.contains(*next)
                && world.nav.can_step(tile, *next))?;
        used.push(next);
        tile = next;
        facing = direction;
    }
    Some(Pose::new(tile.center(), content::yaw_towards(Vec3::new(-facing.x as f32, 0.0, -facing.y as f32))))
}

/// The counter a customer should head for: one with somebody serving if
/// any, else the one with the shortest line.
pub fn choose_counter(
    world: &Surroundings,
    commons: &Commons,
    record: &RoomRecord,
) -> Option<Entity> {
    record
        .objects_tagged(tuning::TAG_COUNTER)
        .iter()
        .copied()
        .filter(|&counter| {
            if world.is_broken(counter) { return false; }
            let count = commons.life.line_and_heading(counter, commons.claims.line_len(counter));
            world.index.get(counter).is_some_and(|object| {
                let head = TilePos::from_world(world.use_spot(object).pos, object.origin.level);
                count < queue::painted_path(world, head).map_or(tuning::MAX_LINE, <[_]>::len)
            })
        })
        .min_by_key(|&counter| {
            (
                !commons.life.counters.contains_key(&counter),
                commons
                    .life
                    .line_and_heading(counter, commons.claims.line_len(counter)),
                world.index.key(counter),
            )
        })
}

// ---------------------------------------------------------------------------
// Starting a visit

/// Why a visit could not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure {
    pub thought: Option<Thought>,
    pub feeling: Option<Feeling>,
}

impl Failure {
    pub const fn new(thought: Thought, feeling: Feeling) -> Self {
        Self {
            thought: Some(thought),
            feeling: Some(feeling),
        }
    }
}

const NO_ROUTE: Failure = Failure::new(Thought::CannotReach, Feeling::CannotReach);

/// Starts walking to `spot`; false if there is no route.
fn head_for(
    walker: &mut Walker,
    motion: &PeonMotion,
    spot: Pose,
    seated: bool,
    world: &Surroundings,
) -> bool {
    start_walk(walker, motion.pos, spot, seated, world)
}

/// The first stage of a visit to `record` for `need`, with the walk to it
/// started and anything it holds claimed for `entity`.
pub fn begin(
    entity: Entity,
    record: &RoomRecord,
    need: Need,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    commons: &mut Commons,
) -> Result<Task, Failure> {
    let room = record.id();
    let task = |stage| Task::Visit { room, need, stage };
    match need {
        Need::Toilet => {
            let toilets = record.objects_tagged(tuning::TAG_TOILET).to_vec();
            if !commons.life.occupied_restrooms.contains(&room)
                && commons.claims.line_len(record.entity()) == 0
                && let Some((object, pose)) = free_object(
                world,
                commons.claims,
                &toilets,
                motion.pos,
                tuning::TAG_TOILET,
            ) {
                if !head_for(walker, motion, pose, false, world) {
                    return Err(NO_ROUTE);
                }
                commons.claims.uses.insert(object, entity);
                commons.life.occupied_restrooms.insert(room);
                return Ok(task(Stage::ToUse {
                    object,
                    kind: UseKind::Toilet,
                }));
            }
            // All taken: join the room's line.
            let line = record.entity();
            let place = commons.claims.line_len(line);
            let Some(slot) = room_line_slot(world, record, place) else {
                return Err(NO_ROUTE);
            };
            if !head_for(walker, motion, slot, false, world) {
                return Err(NO_ROUTE);
            }
            commons.claims.join(line, entity);
            Ok(task(Stage::Wait {
                line: Some(line),
                kind: UseKind::Toilet,
                since: world.now,
            }))
        }
        Need::Fun => {
            let fun = record.objects_tagged(tuning::TAG_FUN).to_vec();
            let Some((object, pose)) =
                free_object(world, commons.claims, &fun, motion.pos, tuning::TAG_FUN)
            else {
                return Err(Failure {
                    thought: Some(Thought::Bored),
                    feeling: None,
                });
            };
            if !head_for(walker, motion, pose, false, world) {
                return Err(NO_ROUTE);
            }
            commons.claims.uses.insert(object, entity);
            Ok(task(Stage::ToUse {
                object,
                kind: UseKind::Play,
            }))
        }
        Need::Rest => {
            let seats = record.objects_tagged(tuning::TAG_SEAT).to_vec();
            let Some((object, seat, pose)) = free_seat(world, commons.claims, &seats, motion.pos)
            else {
                return Err(Failure::new(Thought::NowhereToSit, Feeling::NowhereToSit));
            };
            if !head_for(walker, motion, pose, true, world) {
                return Err(NO_ROUTE);
            }
            commons.claims.seats.insert((object, seat), entity);
            Ok(task(Stage::ToSeat {
                object,
                seat,
                meal: SeatFor::Rest,
            }))
        }
        Need::Thirst | Need::Hunger | Need::Shopping => {
            if need == Need::Shopping {
                let shelves = record.objects_tagged(tuning::TAG_SHELF).to_vec();
                if let Some((shelf, pose)) = free_object(
                    world,
                    commons.claims,
                    &shelves,
                    motion.pos,
                    tuning::TAG_SHELF,
                ) && head_for(walker, motion, pose, false, world)
                {
                    commons.claims.uses.insert(shelf, entity);
                    return Ok(task(Stage::ToShelf { shelf }));
                }
            }
            to_counter(record, need, walker, motion, world, commons)
        }
    }
}

/// Heads for the room's counter.
fn to_counter(
    record: &RoomRecord,
    need: Need,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    commons: &mut Commons,
) -> Result<Task, Failure> {
    let Some(counter) = choose_counter(world, commons, record) else {
        return Err(Failure::new(Thought::QueueTooLong, Feeling::LongWait));
    };
    let Some(placed) = world.index.get(counter) else {
        return Err(Failure::new(Thought::Broken, Feeling::Broken));
    };
    let socket = world.use_spot(placed);
    if !head_for(walker, motion, socket, false, world) {
        return Err(NO_ROUTE);
    }
    *commons.life.heading.entry(counter).or_default() += 1;
    Ok(Task::Visit {
        room: record.id(),
        need,
        stage: Stage::ToCounter { counter },
    })
}

/// A visit to a loose object outside any room: a toilet or something fun.
pub fn begin_loose(
    entity: Entity,
    object: Entity,
    pose: Pose,
    need: Need,
    walker: &mut Walker,
    motion: &PeonMotion,
    world: &Surroundings,
    commons: &mut Commons,
) -> Result<Task, Failure> {
    let kind = match need {
        Need::Toilet => UseKind::Toilet,
        _ => UseKind::Play,
    };
    if !head_for(walker, motion, pose, false, world) {
        return Err(NO_ROUTE);
    }
    commons.claims.uses.insert(object, entity);
    Ok(Task::Visit {
        room: RoomId::NONE,
        need,
        stage: Stage::ToUse { object, kind },
    })
}

// ---------------------------------------------------------------------------
// Buying

/// What a purchase at a counter got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bought {
    /// The stocked object it came from.
    pub source: Entity,
    /// It is a meal from a cooker, still to be cooked.
    pub cooked: bool,
    /// The slot of `source` it came from, the good by its place in
    /// `GameData::goods`, and what it took and cost.
    pub slot: usize,
    pub good: usize,
    pub sale: economy::Sale,
}

/// Buys one unit for `need` from the room's stocked objects, with the buyer
/// standing at `at` by the counter. Kinds are tried best first (a meal
/// before cabinet food). Within a kind, a shopper buys from the shelf they
/// have just looked over if it has something they will pay for; otherwise
/// from any of the room's objects that has, picked at random, so every
/// shelf and cabinet in a room sells, not only the first.
pub fn buy_in_room(
    buyer: Entity,
    species: &str,
    record: &RoomRecord,
    need: Need,
    at: TilePos,
    brain: &mut Brain,
    stocks: &mut Query<&mut Stock>,
    till: &mut Till,
    world: &Surroundings,
    rng: &mut fastrand::Rng,
) -> Result<Bought, Failure> {
    // Whether there was time for a meal was settled when they chose the
    // room; at the counter, only crew on a refuelling stop skip one.
    let hurried = brain.quick;
    let sources = sources(world, record, need, hurried, stocks);
    let browsed = brain.browsed.take();
    let mut refused: Option<String> = None;
    for &kind in kinds_for_visitor(need, hurried) {
        let mut offers: Vec<(Entity, usize)> = Vec::new();
        for &object in &sources {
            let Ok(stock) = stocks.get(object) else {
                continue;
            };
            if !sells_kind(stock, world.data, kind) {
                continue;
            }
            match choose_for_species(
                stock,
                &till.data,
                kind,
                brain.effective_tolerance(),
                rng.f64(),
                species,
            ) {
                Choice::Buy(slot) => offers.push((object, slot)),
                Choice::TooExpensive(slot) => {
                    if refused.is_none() {
                        refused = Some(stock.slots[slot].good.clone());
                    }
                }
                Choice::OutOfStock | Choice::NotSold => {}
            }
        }
        if offers.is_empty() {
            continue;
        }
        let pick = offers
            .iter()
            .position(|&(object, _)| Some(object) == browsed)
            .unwrap_or_else(|| rng.usize(..offers.len()));
        let (object, slot) = offers[pick];
        let Ok(mut stock) = stocks.get_mut(object) else {
            continue;
        };
        let sale_at = SaleAt {
            buyer: Some(buyer),
            object,
            at,
        };
        let good = world
            .data
            .goods
            .iter()
            .position(|good| good.id == stock.slots[slot].good)
            .unwrap_or(usize::MAX);
        if let Some(sale) = till.sell(&mut stock.slots[slot], 1, sale_at) {
            let cooked = kind == GoodKind::Meal && has_tag(world, object, tuning::TAG_COOKER);
            return Ok(Bought {
                source: object,
                cooked,
                slot,
                good,
                sale,
            });
        }
    }
    match refused {
        Some(good) => {
            till.record_refusal(&good);
            Err(Failure::new(Thought::TooExpensive, Feeling::TooExpensive))
        }
        None => Err(Failure::new(Thought::OutOfStock, Feeling::SoldOut)),
    }
}

// ---------------------------------------------------------------------------
// Stepping a visit

/// Ends a visit that did not work out: the need counts one more try, the
/// room or object is not tried again for a while, and the thought and
/// feeling are had.
pub fn give_up(
    brain: &mut Brain,
    status: &mut PeonStatus,
    need: Need,
    tried: Option<Entity>,
    failure: Failure,
    now: u64,
    kind: &str,
    life: &mut RoomLife,
) {
    let reason = failure.thought.map_or("none", |t| t.label());
    *life
        .stats
        .gave_up
        .entry((kind.to_owned(), reason.to_owned()))
        .or_default() += 1;
    brain.attempts[need.index()] = brain.attempts[need.index()].saturating_add(1);
    if let Some(tried) = tried
        && !brain.tried.contains(&tried)
    {
        brain.tried.push(tried);
    }
    if let Some(thought) = failure.thought {
        set_thought(status, thought, now);
    }
    if let Some(feeling) = failure.feeling {
        brain.mood.feel(feeling);
    }
    brain.queued_at = None;
    brain.browsed = None;
    brain.set_task(Task::Think, now);
}

/// Ends a visit that worked: the need is tried afresh next time, and the
/// room leaves its impression.
fn done(
    brain: &mut Brain,
    status: &mut PeonStatus,
    need: Need,
    record: Option<&RoomRecord>,
    thought: Option<Thought>,
    commons: &mut Commons,
    now: u64,
) {
    brain.attempts[need.index()] = 0;
    brain.queued_at = None;
    brain.browsed = None;
    brain.idle_rounds = 0;
    if let Some(thought) = thought {
        set_thought(status, thought, now);
    }
    let room_kind = record.map_or("", |r| r.kind());
    commons.life.stats.kind_mut(room_kind).served += 1;
    if let Some(record) = record {
        brain.tried.retain(|&t| t != record.entity());
        let quality = record.stats().quality.total;
        if quality >= tuning::NICE_ROOM_QUALITY {
            brain.mood.feel(Feeling::NiceRoom);
        } else if quality < tuning::SHABBY_ROOM_QUALITY {
            brain.mood.feel(Feeling::ShabbyRoom);
        }
    }
    brain.set_task(Task::Think, now);
}

/// Lowers `need` by `by`.
fn relieve(status: &mut PeonStatus, need: Need, by: u8) {
    let level = status.needs.get(need);
    status.needs.set(need, level.saturating_sub(by));
}

/// What made the room stop working, as a thought.
fn closed(record: Option<&RoomRecord>) -> Failure {
    let staff = record.is_some_and(|r| {
        r.status()
            .problems
            .iter()
            .any(|p| matches!(p, RoomProblem::NoStaff { .. }))
    });
    if staff {
        Failure::new(Thought::NoStaff, Feeling::NoStaff)
    } else {
        Failure::new(Thought::Broken, Feeling::Broken)
    }
}

/// Records that `entity` finished using `object`.
fn used(
    commons: &mut Commons,
    object: Entity,
    entity: Entity,
    motion: &PeonMotion,
    world: &Surroundings,
) {
    commons.used.push(ObjectUsed {
        object,
        by: entity,
        at: world.tile_at(motion.pos),
    });
}

fn draw(rng: &mut fastrand::Rng, (low, high): (u64, u64)) -> u64 {
    rng.u64(low..=high.max(low))
}

/// One tick of a visit. `speed` is the walking speed this tick.
pub fn step(
    entity: Entity,
    species: &str,
    room: RoomId,
    need: Need,
    stage: Stage,
    brain: &mut Brain,
    status: &mut PeonStatus,
    walker: &mut Walker,
    motion: &mut PeonMotion,
    speed: f32,
    world: &Surroundings,
    stocks: &mut Query<&mut Stock>,
    till: &mut Till,
    commons: &mut Commons,
) {
    let now = world.now;
    let record = (!room.is_none())
        .then(|| world.rooms.and_then(|rooms| rooms.get(room)))
        .flatten();
    let tried = record.map(|r| r.entity());
    let room_kind = record.map_or("", |r| r.kind());
    let set = |brain: &mut Brain, stage: Stage| {
        brain.set_task(Task::Visit { room, need, stage }, now);
    };
    // The room closing ends the visit, unless they are finishing what they
    // paid for.
    if !room.is_none() && !record.is_some_and(|r| r.is_working()) && !stage.finishing() {
        motion.moving = false;
        give_up(
            brain,
            status,
            need,
            tried,
            closed(record),
            now,
            room_kind,
            commons.life,
        );
        return;
    }
    // What the stage is at was bulldozed.
    let held = stage
        .used()
        .or(stage.seat().map(|(object, _)| object))
        .or(match stage {
            Stage::ToCounter { counter }
            | Stage::Line { counter, .. }
            | Stage::Counter { counter, .. } => Some(counter),
            _ => None,
        });
    if let Some(object) = held {
        if world.index.get(object).is_none() {
            motion.moving = false;
            give_up(
                brain,
                status,
                need,
                tried,
                Failure::new(Thought::Broken, Feeling::Broken),
                now,
                room_kind,
                commons.life,
            );
            return;
        }
        let eating = matches!(stage, Stage::Seat { .. });
        if world.is_broken(object) && !eating {
            motion.moving = false;
            give_up(
                brain,
                status,
                need,
                tried.or(Some(object)),
                Failure::new(Thought::Broken, Feeling::Broken),
                now,
                room_kind,
                commons.life,
            );
            return;
        }
    }
    match stage {
        Stage::ToShelf { shelf } => match walk(walker, motion, speed, world) {
            Step::Walking => {}
            Step::Arrived => {
                let until = now + draw(commons.rng, tuning::BROWSE_TICKS);
                set(brain, Stage::Browse { shelf, until });
            }
            Step::NoRoute => give_up(
                brain,
                status,
                need,
                tried,
                NO_ROUTE,
                now,
                room_kind,
                commons.life,
            ),
        },
        Stage::Browse { .. } => {
            motion.moving = false;
            if let Stage::Browse { until, shelf } = stage
                && now >= until
            {
                commons.life.stats.browses += 1;
                brain.browsed = Some(shelf);
                let Some(record) = record else {
                    give_up(
                        brain,
                        status,
                        need,
                        tried,
                        closed(None),
                        now,
                        room_kind,
                        commons.life,
                    );
                    return;
                };
                match to_counter(record, need, walker, motion, world, commons) {
                    Ok(task) => brain.set_task(task, now),
                    Err(failure) => give_up(
                        brain,
                        status,
                        need,
                        tried,
                        failure,
                        now,
                        room_kind,
                        commons.life,
                    ),
                }
            }
        }
        Stage::ToCounter { counter } => {
            let joined = commons.claims.place(counter, entity).is_some();
            if !joined && commons.lines.slot(world, counter, commons.claims.line_len(counter)).is_none() {
                walker.stop();
                motion.moving = false;
                give_up(brain, status, need, tried, Failure::new(Thought::QueueTooLong, Feeling::LongWait), now, room_kind, commons.life);
                return;
            }
            if !joined
                && queue::should_join(
                    world,
                    commons.lines,
                    commons.claims,
                    counter,
                    entity,
                    motion.pos,
                )
                && !commons.claims.join(counter, entity)
            {
                walker.stop();
                brain.queued_at.get_or_insert(now);
                set(
                    brain,
                    Stage::Line {
                        counter,
                        since: now,
                    },
                );
                return;
            }
            match walk(walker, motion, speed, world) {
                Step::Walking => {}
                Step::Arrived => {
                    brain.queued_at.get_or_insert(now);
                    if commons.claims.join(counter, entity) {
                        set(
                            brain,
                            Stage::Counter {
                                counter,
                                since: now,
                                done: None,
                            },
                        );
                    } else {
                        set(
                            brain,
                            Stage::Line {
                                counter,
                                since: now,
                            },
                        );
                    }
                }
                Step::NoRoute => give_up(
                    brain,
                    status,
                    need,
                    tried,
                    NO_ROUTE,
                    now,
                    room_kind,
                    commons.life,
                ),
            }
        }
        Stage::Line { counter, since } => {
            let slot = commons.claims.place(counter, entity)
                .and_then(|place| commons.lines.slot(world, counter, place));
            if commons.claims.is_first(counter, entity) {
                motion.moving = false;
                let socket = world
                    .index
                    .get(counter)
                    .map(|placed| world.use_spot(placed))
                    .unwrap_or(Pose::new(motion.pos, motion.heading));
                let there = Vec2::new(motion.pos.x - socket.pos.x, motion.pos.z - socket.pos.z)
                    .length()
                    < 0.05;
                if there {
                    motion.heading = socket.yaw;
                    set(
                        brain,
                        Stage::Counter {
                            counter,
                            since: now,
                            done: None,
                        },
                    );
                } else if start_walk(walker, motion.pos, socket, false, world) {
                    set(brain, Stage::ToCounter { counter });
                } else {
                    commons.claims.leave(counter, entity);
                    give_up(brain, status, need, tried, NO_ROUTE, now, room_kind, commons.life);
                }
            } else if now.saturating_sub(since) > brain.patience() || slot.is_none() {
                motion.moving = false;
                commons.claims.leave(counter, entity);
                give_up(
                    brain,
                    status,
                    need,
                    tried,
                    Failure::new(Thought::QueueTooLong, Feeling::LongWait),
                    now,
                    room_kind,
                    commons.life,
                );
            } else if let Some(slot) = slot {
                queue::move_to_slot(walker, motion, slot, speed, world);
            }
        }
        Stage::Counter {
            counter,
            since,
            done: until,
        } => {
            motion.moving = false;
            let Some(record) = record else {
                give_up(
                    brain,
                    status,
                    need,
                    tried,
                    closed(None),
                    now,
                    room_kind,
                    commons.life,
                );
                return;
            };
            let server = commons.life.counters.get(&counter).copied();
            let Some(server) = server else {
                // Nobody serving: wait a while for someone to come back.
                if until.is_some() {
                    set(
                        brain,
                        Stage::Counter {
                            counter,
                            since,
                            done: None,
                        },
                    );
                } else if now.saturating_sub(since) > {
                    let duty = commons.life.duty(room);
                    if duty.clerks + duty.cooks > 0 {
                        brain.patience()
                    } else {
                        tuning::STAFF_PATIENCE_TICKS
                    }
                } {
                    commons.claims.leave(counter, entity);
                    give_up(
                        brain,
                        status,
                        need,
                        tried,
                        Failure::new(Thought::NoStaff, Feeling::NoStaff),
                        now,
                        room_kind,
                        commons.life,
                    );
                }
                return;
            };
            let Some(until) = until else {
                let slow = if server.role == protocol::jobs::StaffRole::Cook {
                    tuning::COOK_ORDER_SLOWDOWN
                } else {
                    1.0
                };
                let ticks = (tuning::ORDER_TICKS * slow / world.staff_work())
                    .ceil()
                    .max(1.0) as u64;
                set(
                    brain,
                    Stage::Counter {
                        counter,
                        since,
                        done: Some(now + ticks),
                    },
                );
                return;
            };
            if now < until {
                return;
            }
            // Served.
            commons.claims.leave(counter, entity);
            if let Some(queued) = brain.queued_at.take() {
                let waited = now.saturating_sub(queued);
                if waited <= tuning::QUICK_SERVICE_TICKS {
                    brain.mood.feel(Feeling::ServedQuickly);
                } else if waited > tuning::LONG_WAIT_TICKS {
                    brain.mood.feel(Feeling::LongWait);
                }
            }
            let at = world.tile_at(motion.pos);
            let bought = match buy_in_room(
                entity,
                species,
                record,
                need,
                at,
                brain,
                stocks,
                till,
                world,
                commons.rng,
            ) {
                Ok(bought) => bought,
                Err(failure) => {
                    give_up(
                        brain,
                        status,
                        need,
                        tried,
                        failure,
                        now,
                        room_kind,
                        commons.life,
                    );
                    return;
                }
            };
            brain.mood.feel(Feeling::Bought);
            let seats = record.objects_tagged(tuning::TAG_SEAT).to_vec();
            if bought.cooked {
                // A meal: on order, then a seat to wait on.
                let work = tuning::COOK_TICKS;
                let order = commons.life.order_paid(
                    room,
                    entity,
                    work,
                    crate::life::Paid {
                        source: bought.source,
                        slot: bought.slot,
                        good: bought.good,
                        sale: bought.sale,
                    },
                );
                if let Some((object, seat, pose)) =
                    free_seat(world, commons.claims, &seats, motion.pos)
                    && start_walk(walker, motion.pos, pose, true, world)
                {
                    commons.claims.seats.insert((object, seat), entity);
                    set(
                        brain,
                        Stage::ToSeat {
                            object,
                            seat,
                            meal: SeatFor::Meal(order),
                        },
                    );
                } else {
                    set_thought(status, Thought::NowhereToSit, now);
                    brain.mood.feel(Feeling::NowhereToSit);
                    set(
                        brain,
                        Stage::Stand {
                            order,
                            since: now,
                            until: None,
                        },
                    );
                }
                return;
            }
            relieve(status, need, tuning::NEED_RELIEF);
            if need != Need::Shopping
                && let Some((object, seat, pose)) =
                    free_seat(world, commons.claims, &seats, motion.pos)
                && start_walk(walker, motion.pos, pose, true, world)
            {
                commons.claims.seats.insert((object, seat), entity);
                set(
                    brain,
                    Stage::ToSeat {
                        object,
                        seat,
                        meal: SeatFor::Snack,
                    },
                );
                return;
            }
            done(
                brain,
                status,
                need,
                Some(record),
                Some(Thought::Satisfied),
                commons,
                now,
            );
        }
        Stage::ToSeat { object, seat, meal } => match walk(walker, motion, speed, world) {
            Step::Walking => {}
            Step::Arrived => {
                if let Some((_, pose)) = seat_poses(world, object).get(seat) {
                    motion.pos = pose.pos;
                    motion.heading = pose.yaw;
                }
                let until = match meal {
                    SeatFor::Rest => Some(now + draw(commons.rng, tuning::LOUNGE_REST_TICKS)),
                    SeatFor::Snack => Some(now + draw(commons.rng, tuning::SNACK_TICKS)),
                    SeatFor::Meal(_) => None,
                };
                set(
                    brain,
                    Stage::Seat {
                        object,
                        seat,
                        meal,
                        since: now,
                        until,
                    },
                );
            }
            Step::NoRoute => {
                if let SeatFor::Meal(order) = meal {
                    // Paid already: wait for the meal where they are.
                    set(
                        brain,
                        Stage::Stand {
                            order,
                            since: now,
                            until: None,
                        },
                    );
                } else {
                    give_up(
                        brain,
                        status,
                        need,
                        tried,
                        NO_ROUTE,
                        now,
                        room_kind,
                        commons.life,
                    );
                }
            }
        },
        Stage::Seat {
            object,
            seat,
            meal,
            since,
            until,
        } => {
            motion.moving = false;
            if let Some((_, pose)) = seat_poses(world, object).get(seat) {
                motion.pos = pose.pos;
                motion.heading = pose.yaw;
            }
            match (meal, until) {
                (SeatFor::Meal(order), None) => {
                    if commons.life.take_order(room, order) {
                        let until = now + draw(commons.rng, tuning::EAT_TICKS);
                        set(
                            brain,
                            Stage::Seat {
                                object,
                                seat,
                                meal,
                                since,
                                until: Some(until),
                            },
                        );
                    } else if commons.life.find_order(room, order).is_none()
                        || now.saturating_sub(since) > tuning::MEAL_PATIENCE_TICKS
                    {
                        used(commons, object, entity, motion, world);
                        give_up(
                            brain,
                            status,
                            need,
                            tried,
                            Failure::new(Thought::NoStaff, Feeling::NoStaff),
                            now,
                            room_kind,
                            commons.life,
                        );
                    }
                }
                (SeatFor::Rest, Some(until)) => {
                    let level = status.needs.rest as f32 - tuning::LOUNGE_REST_RELIEF;
                    status.needs.rest = level.max(0.0) as u8;
                    if now >= until {
                        used(commons, object, entity, motion, world);
                        commons.life.stats.seat_uses += 1;
                        brain.mood.feel(Feeling::Relieved);
                        status.needs.rest = status.needs.rest.min(10);
                        done(
                            brain,
                            status,
                            need,
                            record,
                            Some(Thought::Satisfied),
                            commons,
                            now,
                        );
                    }
                }
                (_, Some(until)) => {
                    if now >= until {
                        used(commons, object, entity, motion, world);
                        commons.life.stats.seat_uses += 1;
                        let thought = if let SeatFor::Meal(_) = meal {
                            relieve(status, need, tuning::MEAL_RELIEF);
                            commons.life.stats.meals_eaten_seated += 1;
                            let great = record.is_some_and(|r| {
                                r.stats().quality.total >= tuning::GREAT_MEAL_QUALITY
                            });
                            if great {
                                brain.mood.feel(Feeling::GreatMeal);
                                Thought::GreatMeal
                            } else {
                                Thought::Satisfied
                            }
                        } else {
                            commons.life.stats.snacks_seated += 1;
                            Thought::Satisfied
                        };
                        done(brain, status, need, record, Some(thought), commons, now);
                    }
                }
                (SeatFor::Rest | SeatFor::Snack, None) => {
                    done(brain, status, need, record, None, commons, now);
                }
            }
        }
        Stage::Stand {
            order,
            since,
            until,
        } => {
            motion.moving = false;
            match until {
                None => {
                    if commons.life.take_order(room, order) {
                        let until = now + draw(commons.rng, tuning::EAT_TICKS);
                        set(
                            brain,
                            Stage::Stand {
                                order,
                                since,
                                until: Some(until),
                            },
                        );
                    } else if commons.life.find_order(room, order).is_none()
                        || now.saturating_sub(since) > tuning::MEAL_PATIENCE_TICKS
                    {
                        give_up(
                            brain,
                            status,
                            need,
                            tried,
                            Failure::new(Thought::NoStaff, Feeling::NoStaff),
                            now,
                            room_kind,
                            commons.life,
                        );
                    }
                }
                Some(until) if now >= until => {
                    relieve(status, need, tuning::MEAL_RELIEF);
                    commons.life.stats.meals_eaten_standing += 1;
                    done(
                        brain,
                        status,
                        need,
                        record,
                        Some(Thought::Satisfied),
                        commons,
                        now,
                    );
                }
                Some(_) => {}
            }
        }
        Stage::ToUse { object, kind } => match walk(walker, motion, speed, world) {
            Step::Walking => {}
            Step::Arrived => {
                let until = now + draw(commons.rng, kind.ticks());
                set(
                    brain,
                    Stage::Use {
                        object,
                        kind,
                        until,
                    },
                );
            }
            Step::NoRoute => give_up(
                brain,
                status,
                need,
                tried.or(Some(object)),
                NO_ROUTE,
                now,
                room_kind,
                commons.life,
            ),
        },
        Stage::Use {
            object,
            kind,
            until,
        } => {
            motion.moving = false;
            if now < until {
                return;
            }
            used(commons, object, entity, motion, world);
            match kind {
                UseKind::Toilet => {
                    commons.life.stats.toilet_uses += 1;
                    status.needs.toilet = 0;
                    brain.mood.feel(Feeling::Relieved);
                    // Then wash: a sink in the room, or a loose one nearby.
                    let sinks: Vec<Entity> = match record {
                        Some(record) => record.objects_tagged(tuning::TAG_SINK).to_vec(),
                        None => Vec::new(),
                    };
                    if sinks.is_empty() {
                        done(
                            brain,
                            status,
                            need,
                            record,
                            Some(Thought::Satisfied),
                            commons,
                            now,
                        );
                        return;
                    }
                    match free_object(world, commons.claims, &sinks, motion.pos, tuning::TAG_SINK) {
                        Some((sink, pose))
                            if start_walk(walker, motion.pos, pose, false, world) =>
                        {
                            commons.claims.uses.insert(sink, entity);
                            set(
                                brain,
                                Stage::ToUse {
                                    object: sink,
                                    kind: UseKind::Sink,
                                },
                            );
                        }
                        _ => set(
                            brain,
                            Stage::Wait {
                                line: None,
                                kind: UseKind::Sink,
                                since: now,
                            },
                        ),
                    }
                }
                UseKind::Sink => {
                    commons.life.stats.sink_uses += 1;
                    if let Some(exit) = record.and_then(|r| room_line_slot(world, r, 0))
                        && start_walk(walker, motion.pos, exit, false, world)
                    {
                        set(brain, Stage::LeaveRestroom);
                        return;
                    }
                    done(
                        brain,
                        status,
                        need,
                        record,
                        Some(Thought::Satisfied),
                        commons,
                        now,
                    );
                }
                UseKind::Play => {
                    commons.life.stats.plays += 1;
                    relieve(status, need, tuning::FUN_RELIEF);
                    brain.mood.feel(Feeling::Relieved);
                    done(
                        brain,
                        status,
                        need,
                        record,
                        Some(Thought::Satisfied),
                        commons,
                        now,
                    );
                }
            }
        }
        Stage::LeaveRestroom => {
            if walk(walker, motion, speed, world) != Step::Walking {
                done(brain, status, need, record, Some(Thought::Satisfied), commons, now);
            }
        }
        Stage::Wait { line, kind, since } => {
            let patience = match kind {
                UseKind::Toilet => tuning::TOILET_PATIENCE_TICKS,
                _ => tuning::SINK_PATIENCE_TICKS,
            };
            let front = line.is_none_or(|line| commons.claims.is_first(line, entity));
            if front && (kind != UseKind::Toilet || !commons.life.occupied_restrooms.contains(&room))
                && let Some(record) = record {
                let objects = record.objects_tagged(kind.tag()).to_vec();
                if let Some((object, pose)) =
                    free_object(world, commons.claims, &objects, motion.pos, kind.tag())
                    && start_walk(walker, motion.pos, pose, false, world)
                {
                    if let Some(line) = line {
                        commons.claims.leave(line, entity);
                        commons.life.occupied_restrooms.insert(room);
                    }
                    commons.claims.uses.insert(object, entity);
                    set(brain, Stage::ToUse { object, kind });
                    return;
                }
            }
            if now.saturating_sub(since) > patience {
                motion.moving = false;
                if let Some(line) = line {
                    commons.claims.leave(line, entity);
                }
                match kind {
                    // Gave up on a sink: they went, at least.
                    UseKind::Sink => done(
                        brain,
                        status,
                        need,
                        record,
                        Some(Thought::Satisfied),
                        commons,
                        now,
                    ),
                    UseKind::Toilet => give_up(
                        brain,
                        status,
                        need,
                        tried,
                        Failure::new(Thought::NeedsToilet, Feeling::NoToilet),
                        now,
                        room_kind,
                        commons.life,
                    ),
                    UseKind::Play => give_up(
                        brain,
                        status,
                        need,
                        tried,
                        Failure::new(Thought::Bored, Feeling::LongWait),
                        now,
                        room_kind,
                        commons.life,
                    ),
                }
                return;
            }
            // Shuffle up the line, or walk to the spot to wait at.
            let slot = match (line, record) {
                (Some(line), Some(record)) => commons
                    .claims
                    .place(line, entity)
                    .and_then(|place| room_line_slot(world, record, place)),
                _ => None,
            };
            if let Some(slot) = slot {
                queue::move_to_slot(walker, motion, slot, speed, world);
            } else if let Some(line) = line {
                walker.stop();
                motion.moving = false;
                commons.claims.leave(line, entity);
                give_up(brain, status, need, tried, NO_ROUTE, now, room_kind, commons.life);
            } else if walker.goal.is_some() {
                walk(walker, motion, speed, world);
            } else {
                motion.moving = false;
            }
        }
    }
}

/// What a peon on `task` is occupying, for the replicated `Occupying`: the
/// object, the socket's name and whether they sit on it.
pub fn occupying(task: &Task, world: &Surroundings) -> Option<(Entity, String, bool)> {
    let seat = |object: Entity, seat: usize| {
        seat_poses(world, object)
            .into_iter()
            .nth(seat)
            .map(|(name, _)| (object, name, true))
    };
    match *task {
        Task::Rest {
            object, seat: s, ..
        } => seat(object, s),
        Task::Visit { stage, .. } => match stage {
            Stage::Seat {
                object, seat: s, ..
            } => seat(object, s),
            Stage::Use { object, .. } | Stage::Browse { shelf: object, .. } => {
                Some((object, "use".to_owned(), false))
            }
            _ => None,
        },
        Task::Serve { post, .. } => Some((post, "staff".to_owned(), false)),
        _ => None,
    }
}
