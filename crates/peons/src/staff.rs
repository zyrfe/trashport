//! Hired staff: hiring and firing, wages, and how staff decide what to do.
//!
//! # Hiring and pay
//!
//! A [`StaffCommand::Hire`] pays the role's `hire_fee` from `staff.ron` and
//! brings a new staff member in at a staff locker if there is one, or else
//! at the edge of the site nearest the first building, from where they walk
//! in. A [`StaffCommand::HireAt`] pays the same fee and sets them down on the
//! tile the player dropped them on, facing the default camera; the tile must
//! be on the site, walkable and joined to the outdoors ([`drop_spot`]).
//! [`StaffCommand::Move`] picks a staff member up and sets them down on such
//! a tile: they drop their job back on the board and decide afresh. Wages are worked out at every day rollover, pro rata for the part of
//! the day they were employed, and paid from the wallet in hiring order
//! before the ledger turns its page, so they land on the day worked.
//! Whoever the wallet cannot cover is unpaid: they drop their job and stand
//! about ([`Task::Strike`]) until the wallet can pay what they are owed,
//! which is tried every tick. [`StaffCommand::Fire`] pays what they have
//! earned that day if the wallet can (otherwise it is forfeit), releases
//! their job and sends them walking off the site.
//!
//! # Deciding
//!
//! [`plan_staff`] goes: leave if fired; strike if unpaid; take a break if
//! tired; then for janitors and technicians the best job for the role from
//! the [`JobBoard`], and for clerks and cooks their post in their room
//! ([`crate::roomstaff`]); otherwise wait by a locker. Fatigue rises slowly
//! while working and walking on duty and a break brings it back down; it is
//! the staff's only need.
//!
//! # Breaks
//!
//! A tired staff member goes to the nearest working staff room (a room
//! serving `staff_break`) they can reach: a free seat there recovers
//! [`tuning::STAFF_ROOM_SEAT_RECOVERY`] times as fast as a bench or a
//! locker, and standing in it [`tuning::STAFF_ROOM_RECOVERY`] times. With no
//! staff room, a bench, else a locker, else where they stand.
//!
//! # Research
//!
//! Staff walk at `Factor::StaffWalkSpeed` times their species' speed, and do
//! `Factor::StaffWorkSpeed` ticks of work on a job each tick, fractions
//! carried over; cooking and taking orders go faster by the same factor.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{ObjectIndex, ObjectKey};
use content::{ModelMetas, Pose, yaw_towards};
use economy::Till;
use jobs::{Claim, JobBoard, Work, Worker};
use nav::NavGrid;
use protocol::build::PlacedObject;
use protocol::clock::{GameClock, TICKS_PER_DAY};
use protocol::coords::TilePos;
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::economy::Money;
use protocol::feedback::CommandRejected;
use protocol::jobs::{JobState, StaffRole};
use protocol::peons::{
    Activity, Needs, Peon, PeonMotion, PeonRole, PeonStatus, RosterEntry, StaffCommand, StaffId,
    StaffMember, StaffRoster, StaffState, Thought,
};
use protocol::site::Site;

use protocol::rooms::{RoomId, RoomNeed};
use rooms::Rooms;

use crate::{
    Brain, Commons, Step, Surroundings, Task, Walker, find_seat, peon_name, roomstaff, set_thought,
    start_straight_walk, start_walk, tuning, visit, walk,
};

/// Paying staff, in [`clock::SimSet::Main`] before the economy turns its
/// ledger page.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StaffSystems;

/// A staff member's employment and state of mind. Server only; the UI sees
/// [`StaffMember`] and [`StaffRoster`].
#[derive(Component, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Staff {
    pub id: StaffId,
    pub role: StaffRole,
    pub wage: Money,
    pub hired_at: u64,
    pub hired_day: u64,
    /// Wages earned and not yet paid. Above zero means unpaid.
    pub owed: Money,
    /// The tick wages have been worked out up to.
    pub accrued_to: u64,
    /// 0 (fresh) to 100 (exhausted).
    pub fatigue: f32,
    /// Let go; walking off.
    pub fired: bool,
    /// The job in hand.
    pub job: Option<Claim>,
    /// The board's version when they last looked for work.
    pub looked_at: u64,
    /// Where they wait for work.
    pub waiting_spot: Option<Pose>,
    /// Where to walk in to after being hired at the site edge.
    pub arrival: Option<Pose>,
    /// Clerks and cooks: the room they work in.
    pub room: Option<RoomId>,
    /// Clerks and cooks: taken off their room by the player, so not
    /// assigned automatically until given one again.
    pub hold: bool,
    /// How many times faster than a bench or locker the break in hand
    /// recovers: higher in a staff room.
    pub break_rate: f32,
    /// Work done this tick and not yet counted, from `Factor::StaffWorkSpeed`.
    pub work_carry: f32,
}

impl Staff {
    /// Wages earned between `accrued_to` and `now`, pro rata.
    pub fn earned(&self, now: u64) -> Money {
        let ticks = now.saturating_sub(self.accrued_to) as i64;
        Money(self.wage.0 * ticks / TICKS_PER_DAY as i64)
    }

    pub fn is_unpaid(&self) -> bool {
        self.owed > Money::ZERO
    }
}

/// The payroll: the day wages were last worked out for, and staff numbers.
#[derive(Resource, Default, Debug)]
pub struct Payroll {
    pub day: u64,
    pub next_id: u32,
}

/// The staff's random source, for species and names. Seeded, so runs repeat.
#[derive(Resource)]
pub struct StaffRng(pub fastrand::Rng);

impl Default for StaffRng {
    fn default() -> Self {
        Self(fastrand::Rng::with_seed(tuning::STAFF_SEED))
    }
}

impl StaffRng {
    /// The source seeded with `seed` mixed into the usual one, for runs of
    /// the same game with different luck.
    pub fn with_seed(seed: u64) -> Self {
        Self(fastrand::Rng::with_seed(tuning::STAFF_SEED ^ seed))
    }
}

pub(crate) fn open_roster(mut commands: Commands) {
    commands.spawn((StaffRoster::default(), Replicated));
}

// ---------------------------------------------------------------------------
// Places

/// The staff locker staff gather at: the first by where it stands
/// (`build::ObjectKey`).
pub fn locker<'a>(world: &Surroundings<'a>) -> Option<(Entity, &'a PlacedObject)> {
    world
        .index
        .iter()
        .filter(|(_, object)| {
            world.data.object(&object.def).map(|d| d.kind) == Some(ObjectKind::StaffLocker)
        })
        .min_by_key(|(_, object)| ObjectKey::of(object))
}

/// The building new hires walk in towards: standing objects before ground
/// ones, then the first by where it stands.
fn first_building(index: &ObjectIndex) -> Option<&PlacedObject> {
    index
        .iter()
        .min_by_key(|(_, object)| (object.layer != ObjectLayer::Standard, ObjectKey::of(object)))
        .map(|(_, object)| object)
}

/// Where staff member `id` waits for work in front of `locker`: spread
/// out sideways so they do not stand in one another.
fn locker_spot(world: &Surroundings, locker: &PlacedObject, id: StaffId) -> Pose {
    let socket = world.use_spot(locker);
    let forward = socket.forward();
    let side = Vec3::new(forward.z, 0.0, -forward.x);
    let slot = (id.0 % 5) as f32;
    let offset = if slot == 0.0 {
        0.0
    } else {
        ((slot + 1.0) / 2.0).floor() * if slot as u32 % 2 == 1 { 1.0 } else { -1.0 }
    };
    // A step back from the socket, so the locker itself stays reachable.
    let pos = socket.pos - forward * 0.6 + side * offset * tuning::LOCKER_SPREAD;
    Pose::new(pos, socket.yaw)
}

/// The walkable tile on the site edge nearest `toward`.
fn edge_tile(world: &Surroundings, site: &Site, toward: TilePos) -> Option<TilePos> {
    let (w, d) = (site.size_x, site.size_z);
    let x = toward.x.clamp(0, w - 1);
    let z = toward.z.clamp(0, d - 1);
    let mut edges = [
        (x, TilePos::new(0, z, 0)),
        (w - 1 - x, TilePos::new(w - 1, z, 0)),
        (z, TilePos::new(x, 0, 0)),
        (d - 1 - z, TilePos::new(x, d - 1, 0)),
    ];
    edges.sort_by_key(|(distance, tile)| (*distance, *tile));
    edges.iter().find_map(|(_, tile)| {
        world
            .nav
            .nearest_walkable(*tile, tuning::NEAREST_WALKABLE_RADIUS)
    })
}

/// Where a new hire appears and, if not at a locker, where they walk in to.
fn arrival(world: &Surroundings, id: StaffId) -> (Pose, Option<Pose>) {
    if let Some((_, locker)) = locker(world) {
        return (locker_spot(world, locker, id), None);
    }
    let target = first_building(world.index).map(|object| world.use_spot(object));
    let Some(site) = world.site else {
        let at = target.unwrap_or_default();
        return (at, None);
    };
    let focus = target.map_or(TilePos::new(site.size_x / 2, site.size_z / 2, 0), |pose| {
        TilePos::from_world(pose.pos, 0)
    });
    let Some(edge) = edge_tile(world, site, focus) else {
        return (Pose::new(focus.center(), 0.0), None);
    };
    let inward = (focus.center() - edge.center()).normalize_or_zero();
    let start = Pose::new(edge.center(), yaw_towards(inward));
    let walk_in = target.unwrap_or_else(|| {
        let tile = edge.offset(
            (inward.x * tuning::WALK_IN_TILES as f32).round() as i32,
            (inward.z * tuning::WALK_IN_TILES as f32).round() as i32,
        );
        Pose::new(tile.center(), yaw_towards(inward))
    });
    (start, Some(walk_in))
}

/// Where a fired staff member walks off to: the nearest site edge.
fn exit_spot(world: &Surroundings, from: Vec3) -> Option<Pose> {
    let site = world.site?;
    let here = world.tile_at(from);
    let edge = edge_tile(world, site, here)?;
    Some(Pose::new(
        edge.center(),
        yaw_towards(edge.center() - here.center()),
    ))
}

// ---------------------------------------------------------------------------
// Commands

/// Which way a staff member set down by the player faces: towards where the
/// camera starts, so they look out of the screen.
pub const DROP_YAW: f32 = std::f32::consts::FRAC_PI_4;

/// Where a staff member set down on `tile` by the player stands, or why
/// they cannot: the tile must be on the site, walkable, and joined to the
/// outdoors, so nobody is dropped inside a wall, an object or a room with
/// no way out.
pub fn drop_spot(world: &Surroundings, tile: TilePos) -> Result<Pose, String> {
    if world.site.is_some_and(|site| !site.contains(tile)) {
        return Err("That spot is off the site".to_owned());
    }
    if !world.nav.is_walkable(tile) {
        return Err("Staff can't stand there".to_owned());
    }
    if !world.nav.reaches_outdoors(tile) {
        return Err("That spot is shut off from the rest of the port".to_owned());
    }
    let centre = tile.center();
    Ok(Pose::new(
        Vec3::new(centre.x, world.surface_y(tile), centre.z),
        DROP_YAW,
    ))
}

pub(crate) fn receive_staff_commands(
    mut received: MessageReader<FromClient<StaffCommand>>,
    clock: Res<GameClock>,
    nav: Res<NavGrid>,
    index: Res<ObjectIndex>,
    metas: Res<ModelMetas>,
    site: Option<Res<Site>>,
    data: Res<GameData>,
    (mut till, mut board): (Till, ResMut<JobBoard>),
    mut payroll: ResMut<Payroll>,
    mut rng: ResMut<StaffRng>,
    mut serials: ResMut<crate::PeonSerials>,
    rooms: Option<Res<Rooms>>,
    mut staff: Query<(
        Entity,
        &Peon,
        &mut Staff,
        &mut Brain,
        &mut Walker,
        &mut PeonMotion,
        &mut Worker,
    )>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
    mut commands: Commands,
) {
    let now = clock.tick;
    let messages: Vec<_> = received
        .read()
        .map(|m| (m.client_id, m.message.clone()))
        .collect();
    let broken = std::collections::HashSet::new();
    let mut world = Surroundings::new(now, &nav, &index, &metas, &data, &broken);
    world.site = site.as_deref();
    for (client_id, message) in messages {
        let result = match message {
            StaffCommand::Hire { role } => hire(
                role,
                None,
                now,
                clock.day(),
                &world,
                &mut till,
                &mut payroll,
                &mut rng.0,
                serials.take_next(),
                &mut commands,
            ),
            StaffCommand::HireAt { role, tile } => drop_spot(&world, tile).and_then(|at| {
                hire(
                    role,
                    Some(at),
                    now,
                    clock.day(),
                    &world,
                    &mut till,
                    &mut payroll,
                    &mut rng.0,
                    serials.take_next(),
                    &mut commands,
                )
            }),
            StaffCommand::Move { staff: id, tile } => {
                match staff.iter_mut().find(|(_, _, staff, ..)| staff.id == id) {
                    None => Err("No such staff member".to_owned()),
                    Some((_, peon, member, ..)) if member.fired => {
                        Err(format!("{} has been let go and is leaving", peon.name))
                    }
                    Some((entity, _, mut member, mut brain, mut walker, mut motion, mut worker)) => {
                        drop_spot(&world, tile).map(|at| {
                            drop_job(entity, &mut member, &mut worker, &mut board);
                            member.arrival = None;
                            member.work_carry = 0.0;
                            walker.stop();
                            motion.pos = at.pos;
                            motion.heading = at.yaw;
                            motion.moving = false;
                            brain.stumble_until = 0;
                            brain.last_tile = None;
                            brain.set_task(Task::Think, now);
                            worker.tile = tile;
                        })
                    }
                }
            }
            StaffCommand::Fire { staff: id } => {
                match staff
                    .iter_mut()
                    .find(|(_, _, staff, ..)| staff.id == id && !staff.fired)
                {
                    Some((_, _, mut member, mut brain, ..)) => {
                        let earned = member.earned(now);
                        member.owed += earned;
                        member.accrued_to = now;
                        if till.pay_wages(member.owed) {
                            member.owed = Money::ZERO;
                        }
                        member.fired = true;
                        member.room = None;
                        if !matches!(brain.task, Task::Leave) {
                            brain.set_task(Task::Think, now);
                        }
                        Ok(())
                    }
                    None => Err("No such staff member".to_owned()),
                }
            }
            StaffCommand::Assign { staff: id, room } => {
                match staff
                    .iter_mut()
                    .find(|(_, _, staff, ..)| staff.id == id && !staff.fired)
                {
                    Some((_, _, mut member, mut brain, ..)) => {
                        let record = rooms.as_deref().and_then(|rooms| rooms.get(room));
                        match record {
                            _ if !member.role.works_in_rooms() => Err(format!(
                                "A {} works the job board, not a room",
                                member.role.label().to_lowercase()
                            )),
                            None => Err("No such room".to_owned()),
                            Some(record) if !roomstaff::can_staff(member.role, record, &data) => {
                                Err(format!(
                                    "{} has no use for a {}",
                                    record.name(),
                                    member.role.label().to_lowercase()
                                ))
                            }
                            Some(_) => {
                                if member.room != Some(room) || member.hold {
                                    member.room = Some(room);
                                    member.hold = false;
                                    if !matches!(brain.task, Task::Leave) {
                                        brain.set_task(Task::Think, now);
                                    }
                                }
                                Ok(())
                            }
                        }
                    }
                    None => Err("No such staff member".to_owned()),
                }
            }
            StaffCommand::Unassign { staff: id } => {
                match staff
                    .iter_mut()
                    .find(|(_, _, staff, ..)| staff.id == id && !staff.fired)
                {
                    Some((_, _, mut member, mut brain, ..)) => {
                        if !member.role.works_in_rooms() {
                            Err(format!(
                                "A {} has no room to leave",
                                member.role.label().to_lowercase()
                            ))
                        } else {
                            if member.room.is_some() || !member.hold {
                                member.room = None;
                                member.hold = true;
                                brain.set_task(Task::Think, now);
                            }
                            Ok(())
                        }
                    }
                    None => Err("No such staff member".to_owned()),
                }
            }
        };
        if let Err(reason) = result {
            debug!("rejected staff command: {reason}");
            net::reject(&mut rejections, client_id, reason);
        }
    }
}

/// Hires one staff member of `role`: charges the fee and spawns them,
/// standing at `placed` if the player set them down, else arriving at a
/// locker or the site edge ([`arrival`]).
fn hire(
    role: StaffRole,
    placed: Option<Pose>,
    now: u64,
    day: u64,
    world: &Surroundings,
    till: &mut Till,
    payroll: &mut Payroll,
    rng: &mut fastrand::Rng,
    serial: u64,
    commands: &mut Commands,
) -> Result<(), String> {
    let def = world
        .data
        .staff(role)
        .ok_or_else(|| format!("Nobody to hire as {}", role.label()))?
        .clone();
    if !till.charge_hiring_fee(def.hire_fee) {
        return Err(format!(
            "Not enough money: hiring a {} costs {}",
            def.name.to_lowercase(),
            def.hire_fee.whole()
        ));
    }
    payroll.next_id += 1;
    let id = StaffId(payroll.next_id);
    let species = rng.choice(world.data.species.iter());
    let speed = species.map_or(1.2, |s| s.walk_speed);
    let species_id = species.map_or_else(|| "unknown".to_owned(), |s| s.id.clone());
    let name = peon_name(rng, species);
    let (start, walk_in) = match placed {
        Some(at) => (at, None),
        None => arrival(world, id),
    };
    let tile = world
        .walkable_near(start.pos)
        .unwrap_or_else(|| world.tile_at(start.pos));
    let waiting_spot = locker(world).map(|(_, locker)| locker_spot(world, locker, id));
    let staff = Staff {
        id,
        role,
        wage: def.wage,
        hired_at: now,
        hired_day: day,
        owed: Money::ZERO,
        accrued_to: now,
        fatigue: 0.0,
        fired: false,
        job: None,
        looked_at: 0,
        waiting_spot,
        arrival: walk_in,
        room: None,
        hold: false,
        break_rate: 1.0,
        work_carry: 0.0,
    };
    // Set down by the player, they are already where they are going.
    let state = if placed.is_some() {
        StaffState::Idle
    } else {
        StaffState::Arriving
    };
    let member = member_of(&staff, state);
    info!("hired {} {name} ({})", role.label(), id.0);
    commands.spawn((
        Peon {
            species: species_id,
            name,
            role: PeonRole::Staff { role },
        },
        PeonMotion {
            pos: start.pos,
            heading: start.yaw,
            moving: false,
            speed,
        },
        PeonStatus {
            activity: Activity::Idle,
            needs: Needs::default(),
            thought: None,
            thought_started: now,
            satisfaction: 0,
        },
        Brain {
            serial,
            ..Brain::new(Task::Think, now, start, 1.0, speed)
        },
        Walker::default(),
        staff,
        Worker::new(role, tile),
        member,
        Replicated,
    ));
    Ok(())
}

// ---------------------------------------------------------------------------
// Pay

/// Works out wages at the day rollover and pays whatever is owed that the
/// wallet can cover, in hiring order.
pub(crate) fn run_payroll(
    clock: Res<GameClock>,
    mut payroll: ResMut<Payroll>,
    mut till: Till,
    mut staff: Query<&mut Staff>,
) {
    let now = clock.tick;
    let day = clock.day();
    if payroll.day == 0 {
        payroll.day = day;
    }
    let rollover = day != payroll.day;
    payroll.day = day;
    let mut members: Vec<Mut<Staff>> = staff.iter_mut().filter(|s| !s.fired).collect();
    members.sort_by_key(|s| s.id);
    for member in &mut members {
        if rollover {
            let earned = member.earned(now);
            member.owed += earned;
            member.accrued_to = now;
        }
        if member.owed > Money::ZERO && till.pay_wages(member.owed) {
            member.owed = Money::ZERO;
        }
    }
}

// ---------------------------------------------------------------------------
// Deciding

/// Fatigue lost per tick of the break in hand.
fn recovery(staff: &Staff) -> f32 {
    tuning::BREAK_RECOVERY * staff.break_rate.max(0.1)
}

/// Ticks of break needed to get back to [`tuning::RESTED_FATIGUE`].
pub fn break_ticks(staff: &Staff) -> u64 {
    let excess = (staff.fatigue - tuning::RESTED_FATIGUE).max(0.0);
    ((excess / recovery(staff)).ceil() as u64).max(20)
}

/// One tick of break.
pub fn recover(staff: &mut Staff) {
    staff.fatigue = (staff.fatigue - recovery(staff)).max(0.0);
}

/// A break for a tired staff member: in the nearest staff room they can
/// reach within [`tuning::BREAK_WALK_METRES`], on a free seat if there is
/// one; else on a bench; else at their locker, if that is as near; else
/// where they stand. Sets how fast it recovers. Nobody walks the length of
/// a promenade for a sit down while their counter goes unserved.
fn take_break(
    walker: &mut Walker,
    motion: &PeonMotion,
    staff: &mut Staff,
    world: &Surroundings,
    commons: &mut Commons,
) -> Task {
    staff.break_rate = 1.0;
    if let Some(rooms) = world.rooms
        && let Some(start) = world.walkable_near(motion.pos)
        && let Some(near) =
            rooms.nearest_where(RoomNeed::StaffBreak, world.tile_at(motion.pos), |r| {
                visit::room_reachable(world, r, start)
            })
        && near.distance <= tuning::BREAK_WALK_METRES
        && let Some(record) = rooms.get(near.room)
    {
        let seats = record.objects_tagged(tuning::TAG_SEAT).to_vec();
        if let Some((object, seat, pose)) =
            visit::free_seat(world, commons.claims, &seats, motion.pos)
            && start_walk(walker, motion.pos, pose, true, world)
        {
            staff.break_rate = tuning::STAFF_ROOM_SEAT_RECOVERY;
            return Task::GoRest { object, seat };
        }
        // No free seat: stand about in the room.
        let mut tiles: Vec<TilePos> = record
            .tiles()
            .filter(|&tile| world.nav.is_walkable(tile) && world.nav.reachable(start, tile))
            .collect();
        let centre = record.bounds();
        let (cx, cz) = (
            (centre.min_x + centre.max_x) as f32 * 0.5,
            (centre.min_z + centre.max_z) as f32 * 0.5,
        );
        tiles.sort_by(|a, b| {
            let d = |t: &TilePos| (t.x as f32 - cx).powi(2) + (t.z as f32 - cz).powi(2);
            d(a).total_cmp(&d(b)).then(a.cmp(b))
        });
        let slot = (staff.id.0 as usize) % tiles.len().max(1);
        if let Some(&tile) = tiles.get(slot)
            && start_walk(
                walker,
                motion.pos,
                Pose::new(tile.center(), motion.heading),
                false,
                world,
            )
        {
            staff.break_rate = tuning::STAFF_ROOM_RECOVERY;
            return Task::GoLocker { rest: true };
        }
    }
    if let Some((object, seat, pose)) = find_seat(world, commons.claims, motion.pos, false)
        && pose.pos.distance(motion.pos) <= tuning::BREAK_WALK_METRES
        && start_walk(walker, motion.pos, pose, true, world)
    {
        return Task::GoRest { object, seat };
    }
    if let Some(spot) = staff.waiting_spot
        && spot.pos.distance(motion.pos) > tuning::WAITING_SPOT_SLACK
        && spot.pos.distance(motion.pos) <= tuning::BREAK_WALK_METRES
        && start_walk(walker, motion.pos, spot, false, world)
    {
        return Task::GoLocker { rest: true };
    }
    Task::Break
}

/// Waiting for work: by the locker if there is one.
fn wait_for_work(
    walker: &mut Walker,
    motion: &PeonMotion,
    staff: &mut Staff,
    world: &Surroundings,
) -> Task {
    // Locker spots are worked out when hired; a locker built since gets used.
    if staff.waiting_spot.is_none()
        && let Some((_, locker)) = locker(world)
    {
        staff.waiting_spot = Some(locker_spot(world, locker, staff.id));
    }
    if let Some(spot) = staff.waiting_spot
        && spot.pos.distance(motion.pos) > tuning::WAITING_SPOT_SLACK
        && start_walk(walker, motion.pos, spot, false, world)
    {
        return Task::GoLocker { rest: false };
    }
    Task::WaitForWork {
        until: world.now + tuning::LOOK_FOR_WORK_TICKS,
    }
}

fn drop_job(entity: Entity, staff: &mut Staff, worker: &mut Worker, board: &mut JobBoard) {
    if let Some(claim) = staff.job.take() {
        board.release(claim.id, entity);
    }
    worker.job = None;
}

/// Whether `entity` still holds the job in `board`.
fn holds(board: &JobBoard, entity: Entity, claim: &Claim) -> bool {
    board
        .job(claim.id)
        .is_some_and(|job| job.state == JobState::Claimed && job.worker == Some(entity))
}

/// The staff planner: picks a staff member's next task.
pub fn plan_staff(
    entity: Entity,
    brain: &mut Brain,
    status: &mut PeonStatus,
    walker: &mut Walker,
    motion: &PeonMotion,
    staff: &mut Staff,
    worker: &mut Worker,
    world: &Surroundings,
    board: &mut JobBoard,
    commons: &mut Commons,
) -> Task {
    let now = world.now;
    drop_job(entity, staff, worker, board);
    staff.break_rate = 1.0;
    if staff.fired {
        return match exit_spot(world, motion.pos) {
            Some(spot) => {
                if !start_walk(walker, motion.pos, spot, false, world) {
                    start_straight_walk(walker, motion.pos, spot, world);
                }
                Task::Leave
            }
            None => Task::Leave,
        };
    }
    if let Some(target) = staff.arrival.take()
        && start_walk(walker, motion.pos, target, false, world)
    {
        brain.home = target;
        return Task::Arrive;
    }
    if staff.is_unpaid() {
        set_thought(status, Thought::Unpaid, now);
        return Task::Strike;
    }
    if staff.fatigue >= tuning::BREAK_FATIGUE {
        set_thought(status, Thought::Tired, now);
        return take_break(walker, motion, staff, world, commons);
    }
    if staff.role.works_in_rooms() {
        if let Some(task) = roomstaff::plan(entity, walker, motion, staff, world, commons) {
            return task;
        }
        return wait_for_work(walker, motion, staff, world);
    }
    staff.looked_at = board.version();
    if let Some(claim) = board.claim(entity, staff.role, worker.tile, world.nav) {
        let face = claim.spec.tile.center() - claim.stand.center();
        let yaw = if face.length_squared() > 1e-4 {
            yaw_towards(face)
        } else {
            motion.heading
        };
        let spot = Pose::new(claim.stand.center(), yaw);
        if start_walk(walker, motion.pos, spot, false, world) {
            worker.job = Some(claim.id);
            staff.job = Some(claim);
            return Task::GoWork { job: claim.id };
        }
        board.give_up_stand(claim, entity, worker.tile, world.nav);
    }
    wait_for_work(walker, motion, staff, world)
}

/// One tick of a staff task. Returns true when the staff member has left
/// the site and should be despawned.
pub fn step_staff(
    entity: Entity,
    brain: &mut Brain,
    status: &mut PeonStatus,
    walker: &mut Walker,
    motion: &mut PeonMotion,
    speed: f32,
    staff: &mut Staff,
    worker: &mut Worker,
    world: &Surroundings,
    board: &mut JobBoard,
    commons: &mut Commons,
) -> bool {
    let now = world.now;
    let interrupted = staff.fired || staff.is_unpaid();
    match brain.task {
        Task::Arrive => match walk(walker, motion, speed, world) {
            Step::Walking => {}
            Step::Arrived | Step::NoRoute => brain.set_task(Task::Think, now),
        },
        Task::ExitRoom { to } => {
            if walker.goal.is_none() {
                // Finished work is applied in upkeep; navigation sees it on the following tick.
                if !world.nav.can_step(worker.tile, to) {
                    if now.saturating_sub(brain.task_started) > 2 {
                        brain.set_task(Task::Think, now);
                    }
                    return false;
                }
                let spot = Pose::new(to.center(), yaw_towards(to.center() - motion.pos));
                if !start_walk(walker, motion.pos, spot, false, world) {
                    brain.set_task(Task::Think, now);
                    return false;
                }
            }
            if walk(walker, motion, speed, world) != Step::Walking {
                brain.set_task(Task::Think, now);
            }
        }
        Task::GoWork { .. } => {
            let held = staff.job.filter(|claim| holds(board, entity, claim));
            match held {
                _ if interrupted => brain.set_task(Task::Think, now),
                None => {
                    staff.job = None;
                    worker.job = None;
                    motion.moving = false;
                    brain.set_task(Task::Think, now);
                }
                Some(claim) => match walk(walker, motion, speed, world) {
                    Step::Walking => {}
                    Step::Arrived => brain.set_task(Task::Work { job: claim.id }, now),
                    Step::NoRoute => {
                        board.give_up_stand(claim, entity, worker.tile, world.nav);
                        staff.job = None;
                        worker.job = None;
                        brain.set_task(Task::Think, now);
                    }
                },
            }
        }
        Task::Work { job } => {
            motion.moving = false;
            if interrupted {
                brain.set_task(Task::Think, now);
            } else {
                // Research makes staff quicker: whole ticks of work now,
                // the fraction carried to the next tick.
                staff.work_carry += world.staff_work();
                let ticks = staff.work_carry.floor().max(0.0) as u32;
                staff.work_carry -= ticks as f32;
                let exit = board.exit_through(job, worker.tile, world.nav);
                let progress = if ticks == 0 {
                    // Slower than one tick of work a tick: nothing counted yet.
                    match board.job(job) {
                        Some(found) if found.worker == Some(entity) => Work::Progress {
                            done: found.progress,
                            total: found.spec.work,
                        },
                        _ => Work::Lost,
                    }
                } else {
                    board.work(job, entity, ticks)
                };
                match progress {
                    Work::Progress { .. } => {
                        staff.fatigue = (staff.fatigue + tuning::WORK_FATIGUE).min(100.0);
                    }
                    Work::Finished | Work::Lost => {
                        staff.job = None;
                        worker.job = None;
                        staff.work_carry = 0.0;
                        let next = match (progress, exit) {
                            (Work::Finished, Some(to)) => Task::ExitRoom { to },
                            _ => Task::Think,
                        };
                        brain.set_task(next, now);
                    }
                }
            }
        }
        Task::GoLocker { rest } => {
            if interrupted && !rest {
                brain.set_task(Task::Think, now);
            } else {
                match walk(walker, motion, speed, world) {
                    Step::Walking => {
                        if !rest && board.version() != staff.looked_at {
                            // New work came up on the way.
                            brain.set_task(Task::Think, now);
                        }
                    }
                    Step::Arrived | Step::NoRoute => {
                        let next = if rest {
                            Task::Break
                        } else {
                            Task::WaitForWork {
                                until: now + tuning::LOOK_FOR_WORK_TICKS,
                            }
                        };
                        brain.set_task(next, now);
                    }
                }
            }
        }
        Task::WaitForWork { until } => {
            motion.moving = false;
            if interrupted || now >= until || board.version() != staff.looked_at {
                brain.set_task(Task::Think, now);
            }
        }
        Task::Break => {
            motion.moving = false;
            recover(staff);
            if staff.fired || staff.fatigue <= tuning::RESTED_FATIGUE {
                brain.set_task(Task::Think, now);
            }
        }
        Task::Strike => {
            motion.moving = false;
            if !staff.is_unpaid() || staff.fired {
                status.thought = None;
                brain.set_task(Task::Think, now);
            } else if status.thought != Some(Thought::Unpaid)
                && now.saturating_sub(status.thought_started) >= tuning::THOUGHT_TICKS * 3
            {
                set_thought(status, Thought::Unpaid, now);
            }
        }
        Task::Leave => match walk(walker, motion, speed, world) {
            Step::Walking => {}
            Step::Arrived | Step::NoRoute => return true,
        },
        Task::GoPost { .. } | Task::Serve { .. } => {
            roomstaff::step(
                entity, brain, status, walker, motion, speed, staff, world, commons,
            );
        }
        _ => brain.set_task(Task::Think, now),
    }
    false
}

/// Keeps the staff member's [`Worker`] and fatigue current after a tick.
pub fn upkeep(
    staff: &mut Staff,
    worker: &mut Worker,
    brain: &Brain,
    motion: &PeonMotion,
    world: &Surroundings,
) {
    if let Some(tile) = world.walkable_near(motion.pos)
        && worker.tile != tile
    {
        worker.tile = tile;
    }
    let job = staff.job.map(|claim| claim.id);
    if worker.job != job {
        worker.job = job;
    }
    let on_duty = matches!(
        brain.task,
        Task::GoWork { .. } | Task::Arrive | Task::GoLocker { rest: false } | Task::GoPost { .. }
    );
    if motion.moving && on_duty {
        staff.fatigue = (staff.fatigue + tuning::WALK_FATIGUE).min(100.0);
    }
}

// ---------------------------------------------------------------------------
// Roster

/// What the roster says a staff member is doing.
pub fn state_of(staff: &Staff, task: &Task) -> StaffState {
    if staff.fired {
        return StaffState::Leaving;
    }
    match task {
        Task::Arrive => StaffState::Arriving,
        Task::ExitRoom { .. } | Task::GoWork { .. } | Task::GoPost { .. } => StaffState::Travelling,
        Task::Work { .. } | Task::Serve { .. } => StaffState::Working,
        Task::GoRest { .. } | Task::Rest { .. } | Task::Break | Task::GoLocker { rest: true } => {
            StaffState::OnBreak
        }
        Task::Strike => StaffState::Unpaid,
        Task::Leave => StaffState::Leaving,
        _ if staff.is_unpaid() => StaffState::Unpaid,
        _ => StaffState::Idle,
    }
}

fn member_of(staff: &Staff, state: StaffState) -> StaffMember {
    StaffMember {
        id: staff.id,
        role: staff.role,
        state,
        job: staff.job.map(|claim| claim.spec.kind),
        wage: staff.wage,
        fatigue: staff.fatigue.round().clamp(0.0, 100.0) as u8,
        hired_day: staff.hired_day,
        room: staff.room,
    }
}

/// Mirrors each staff member into their replicated [`StaffMember`] and the
/// [`StaffRoster`].
pub(crate) fn update_roster(
    roster: Option<ResMut<StaffRoster>>,
    mut staff: Query<(&Peon, &Staff, &Brain, &mut StaffMember)>,
) {
    let mut entries = Vec::new();
    for (peon, member, brain, mut shown) in &mut staff {
        let next = member_of(member, state_of(member, &brain.task));
        entries.push(RosterEntry {
            id: next.id,
            name: peon.name.clone(),
            species: peon.species.clone(),
            role: next.role,
            state: next.state,
            job: next.job,
            wage: next.wage,
            fatigue: next.fatigue,
            room: next.room,
        });
        shown.set_if_neq(next);
    }
    entries.sort_by_key(|entry| entry.id);
    let Some(mut roster) = roster else {
        return;
    };
    let unpaid = staff.iter().any(|(_, s, ..)| s.is_unpaid() && !s.fired);
    let wages_due = staff
        .iter()
        .filter(|(_, s, ..)| !s.fired)
        .map(|(_, s, ..)| s.wage)
        .sum();
    roster.set_if_neq(StaffRoster {
        staff: entries,
        wages_due,
        unpaid,
    });
}

/// Every staff member's [`StaffMember`], for tests and tools.
pub fn roster_of(world: &mut World) -> Vec<(Entity, StaffMember)> {
    let mut query = world.query::<(Entity, &StaffMember)>();
    let mut out: Vec<(Entity, StaffMember)> = query
        .iter(world)
        .map(|(entity, member)| (entity, member.clone()))
        .collect();
    out.sort_by_key(|(_, member)| member.id);
    out
}

/// The data the staff are hired with, for the UI's hiring buttons.
pub fn hire_terms(data: &GameData, role: StaffRole) -> Option<(Money, Money)> {
    data.staff(role).map(|def| (def.hire_fee, def.wage))
}
