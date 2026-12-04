//! What is going on in the port's rooms right now: who is serving at which
//! counter, which cooks are at the grill, how many customers each room has,
//! the meals on order, and the groups passengers came ashore in. Server only.
//!
//! The per-tick picture ([`RoomLife::counters`], [`RoomLife::occupancy`]
//! and the rest) is rebuilt at the start of every tick from what each peon
//! is doing, in one pass over the peons ([`RoomLife::begin_tick`] and
//! [`RoomLife::see`]). Kitchens, groups and statistics persist.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use bevy::prelude::*;
use protocol::jobs::StaffRole;
use protocol::peons::Need;
use protocol::rooms::RoomId;

use crate::Task;
use crate::visit::{SeatFor, Stage};

/// A staff member serving at a counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Server {
    #[serde(with = "protocol::entity_serde")]
    pub staff: Entity,
    pub role: StaffRole,
}

/// One meal on order in a kitchen.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Order {
    pub id: u64,
    #[serde(with = "protocol::entity_serde")]
    pub customer: Entity,
    /// Ticks of cooking still to do, at work speed 1.
    pub left: f32,
    pub ready: bool,
    /// Ticks of cooking it takes in all.
    pub work: f32,
    /// The tick a cook last worked on it, so two cooks take different
    /// batches.
    pub worked: Option<u64>,
    /// What the customer paid, to give back if they never get it.
    pub paid: Option<Paid>,
}

impl Order {
    /// Whether a cook has started on it.
    pub fn started(&self) -> bool {
        self.ready || self.left < self.work
    }
}

/// A meal's sale, kept with its order.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Paid {
    /// The cooker it came from, and the slot.
    #[serde(with = "protocol::entity_serde")]
    pub source: Entity,
    pub slot: usize,
    /// The good, by its place in `GameData::goods`.
    pub good: usize,
    pub sale: economy::Sale,
}

/// Staff on duty in one room this tick: at their post or on the way to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Duty {
    pub clerks: u8,
    pub cooks: u8,
    #[serde(default)]
    pub researchers: u8,
}

/// What a group of passengers last chose to do together.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct GroupChoice {
    pub need: Need,
    pub room: RoomId,
    pub at: u64,
}

/// Counts of what happened, per room type, for the UI, tests and tuning.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VisitCounts {
    /// Customers who set off for a room of this type.
    pub visits: u32,
    /// Customers who got what they came for.
    pub served: u32,
}

/// What has happened in rooms since the game started.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LifeStats {
    /// By room type id; loose objects outside rooms count under `""`.
    pub by_kind: BTreeMap<String, VisitCounts>,
    pub meals_ordered: u32,
    pub meals_cooked: u32,
    /// Handed to a customer waiting for them.
    pub meals_served: u32,
    /// Paid for and never eaten: the customer left first. Refunded, and
    /// wasted if cooking had started.
    pub meals_abandoned: u32,
    pub meals_wasted: u32,
    pub meals_eaten_seated: u32,
    pub meals_eaten_standing: u32,
    pub snacks_seated: u32,
    pub browses: u32,
    pub toilet_uses: u32,
    pub sink_uses: u32,
    pub seat_uses: u32,
    pub plays: u32,
    /// Visitors who went back aboard, and their satisfaction added up.
    pub boarded: u32,
    pub satisfaction_total: u64,
    /// Plans made (peons that thought), and the time spent making them, for
    /// profiling.
    pub plans: u64,
    pub plan_time: std::time::Duration,
    /// Time spent in the peons' main tick, for profiling.
    pub tick_time: std::time::Duration,
    /// Visits given up, by room type and the thought it left.
    pub gave_up: BTreeMap<(String, String), u32>,
    /// What boarded visitors felt over their visit, added up, indexed like
    /// `needs::Feeling::ALL`.
    pub felt: [u32; crate::needs::Feeling::COUNT],
}

impl LifeStats {
    pub fn kind(&self, kind: &str) -> VisitCounts {
        self.by_kind.get(kind).cloned().unwrap_or_default()
    }

    pub(crate) fn kind_mut(&mut self, kind: &str) -> &mut VisitCounts {
        self.by_kind.entry(kind.to_owned()).or_default()
    }

    /// Average satisfaction of the visitors who have boarded, if any.
    pub fn average_satisfaction(&self) -> Option<f32> {
        (self.boarded > 0).then(|| self.satisfaction_total as f32 / self.boarded as f32)
    }
}

/// What is going on in rooms. Server only.
#[derive(Resource, Default, Debug)]
pub struct RoomLife {
    /// Who is serving at each counter this tick, by the counter object.
    pub counters: HashMap<Entity, Server>,
    /// Cooks at a cooker this tick, by the cooker object.
    pub cookers: HashMap<Entity, Entity>,
    /// Staff working an `operated` object this tick, by the object.
    pub operated: HashMap<Entity, Entity>,
    /// Staff on duty this tick, per room.
    pub duty: HashMap<RoomId, Duty>,
    /// Restrooms reserved for the walk in, fixture use, and walk out.
    pub occupied_restrooms: HashSet<RoomId>,
    /// Customers in each room this tick, per need, indexed like `Need::ALL`.
    pub occupancy: HashMap<RoomId, [u16; Need::COUNT]>,
    /// The customer at the front of each counter this tick, waiting to order.
    pub waiting: HashMap<Entity, Entity>,
    /// Customers on their way to each counter this tick, not yet in its
    /// line: counted with the line, so a crowd that sets off at once does
    /// not all join a line that will be hopeless when they get there.
    pub heading: HashMap<Entity, u16>,
    /// Meals on order, per room, in the order taken.
    pub kitchens: BTreeMap<RoomId, VecDeque<Order>>,
    pub(crate) next_order: u64,
    /// The latest choice of each group of passengers.
    pub groups: HashMap<u32, GroupChoice>,
    pub(crate) next_group: u32,
    /// Staff counts last reported to the rooms crate.
    pub reported: BTreeMap<RoomId, u8>,
    pub stats: LifeStats,
}

impl RoomLife {
    /// Forgets last tick's picture.
    pub fn begin_tick(&mut self, now: u64) {
        self.counters.clear();
        self.cookers.clear();
        self.operated.clear();
        self.duty.clear();
        self.occupancy.clear();
        self.occupied_restrooms.clear();
        self.waiting.clear();
        self.heading.clear();
        self.groups
            .retain(|_, choice| now.saturating_sub(choice.at) <= crate::tuning::GROUP_MEMORY_TICKS);
    }

    /// Adds one peon's task to this tick's picture. `counter_cooker` says
    /// whether a cooker post is also a counter (a noodle counter), so the
    /// cook there serves at it too.
    pub fn see(
        &mut self,
        entity: Entity,
        task: &Task,
        role: Option<StaffRole>,
        counter_cooker: impl Fn(Entity) -> bool,
    ) {
        match *task {
            Task::Visit { room, need, stage } => {
                if !room.is_none() {
                    if need == Need::Toilet && !matches!(stage, Stage::Wait { line: Some(_), .. }) {
                        self.occupied_restrooms.insert(room);
                    }
                    self.occupancy.entry(room).or_default()[need.index()] += 1;
                }
                match stage {
                    Stage::Counter { counter, .. } => {
                        self.waiting.insert(counter, entity);
                    }
                    Stage::ToCounter { counter } => {
                        *self.heading.entry(counter).or_default() += 1;
                    }
                    _ => {}
                }
            }
            Task::GoPost {
                room,
                post,
                station,
            }
            | Task::Serve {
                room,
                post,
                station,
                ..
            } => {
                let role = role.unwrap_or(StaffRole::Clerk);
                let duty = self.duty.entry(room).or_default();
                match role {
                    StaffRole::Cook => duty.cooks += 1,
                    StaffRole::Researcher => duty.researchers += 1,
                    _ => duty.clerks += 1,
                }
                if let Task::Serve { .. } = task {
                    match station {
                        crate::Station::Counter => {
                            self.counters.insert(
                                post,
                                Server {
                                    staff: entity,
                                    role,
                                },
                            );
                        }
                        crate::Station::Kitchen => {
                            self.cookers.insert(post, entity);
                            if counter_cooker(post) {
                                self.counters.entry(post).or_insert(Server {
                                    staff: entity,
                                    role,
                                });
                            }
                        }
                        crate::Station::Bench => {
                            self.operated.insert(post, entity);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// How long the line at `counter` will be, for a customer deciding
    /// whether to join it: those in it, `in_line`, and half of those on
    /// their way, since some will be served before they get there.
    pub fn line_and_heading(&self, counter: Entity, in_line: usize) -> usize {
        in_line + self.heading.get(&counter).copied().unwrap_or(0) as usize / 2
    }

    /// Customers in `room` for `need` this tick.
    pub fn occupants(&self, room: RoomId, need: Need) -> u16 {
        self.occupancy
            .get(&room)
            .map_or(0, |counts| counts[need.index()])
    }

    /// Staff on duty in `room` this tick.
    pub fn duty(&self, room: RoomId) -> Duty {
        self.duty.get(&room).copied().unwrap_or_default()
    }

    /// A new group id for passengers who came ashore together.
    pub fn new_group(&mut self) -> u32 {
        self.next_group += 1;
        self.next_group
    }

    /// Puts a meal on order in `room`'s kitchen for `customer`.
    pub fn order(&mut self, room: RoomId, customer: Entity, work: f32) -> u64 {
        self.add_order(room, customer, work, None)
    }

    /// As [`RoomLife::order`], for a meal `paid` for: if the customer never
    /// gets it, [`RoomLife::prune_orders`] hands it back to be refunded.
    pub fn order_paid(&mut self, room: RoomId, customer: Entity, work: f32, paid: Paid) -> u64 {
        self.add_order(room, customer, work, Some(paid))
    }

    fn add_order(&mut self, room: RoomId, customer: Entity, work: f32, paid: Option<Paid>) -> u64 {
        self.next_order += 1;
        let id = self.next_order;
        self.kitchens.entry(room).or_default().push_back(Order {
            id,
            customer,
            left: work,
            ready: false,
            work,
            worked: None,
            paid,
        });
        self.stats.meals_ordered += 1;
        id
    }

    /// The order `id` in `room`, if it is still on.
    pub fn find_order(&self, room: RoomId, id: u64) -> Option<&Order> {
        self.kitchens.get(&room)?.iter().find(|o| o.id == id)
    }

    /// Takes a ready order off the pass.
    pub fn take_order(&mut self, room: RoomId, id: u64) -> bool {
        let Some(queue) = self.kitchens.get_mut(&room) else {
            return false;
        };
        let Some(i) = queue.iter().position(|o| o.id == id && o.ready) else {
            return false;
        };
        queue.remove(i);
        self.stats.meals_served += 1;
        true
    }

    /// Meals in `room`'s kitchen still to cook.
    pub fn pending(&self, room: RoomId) -> usize {
        self.kitchens
            .get(&room)
            .map_or(0, |queue| queue.iter().filter(|o| !o.ready).count())
    }

    /// Meals still to cook across the orders of `rooms`: for a cook in a
    /// back kitchen, every room it cooks for.
    pub fn pending_in(&self, rooms: &[RoomId]) -> usize {
        rooms.iter().map(|&room| self.pending(room)).sum()
    }

    /// Adds the cooks on duty in each back kitchen to the rooms it cooks
    /// for, `links` giving (kitchen, room) pairs: a hungry customer counts
    /// them as the room's own, since they cook its orders and come through
    /// to its counter.
    pub fn share_kitchen_duty(&mut self, links: impl IntoIterator<Item = (RoomId, RoomId)>) {
        let mut added: Vec<(RoomId, u8)> = Vec::new();
        for (kitchen, room) in links {
            let cooks = self.duty(kitchen).cooks;
            if cooks > 0 {
                added.push((room, cooks));
            }
        }
        for (room, cooks) in added {
            let duty = self.duty.entry(room).or_default();
            duty.cooks = duty.cooks.saturating_add(cooks);
        }
    }

    /// Whether `room`'s kitchen has something still to cook.
    pub fn has_cooking(&self, room: RoomId) -> bool {
        self.kitchens
            .get(&room)
            .is_some_and(|queue| queue.iter().any(|o| !o.ready))
    }

    /// One tick of cooking in `room` at work speed `speed`: the oldest
    /// [`crate::tuning::MEALS_PER_BATCH`] meals not yet ready get the work.
    /// Returns whether a meal got done. See [`RoomLife::cook_at`] for a
    /// kitchen with more than one cook.
    pub fn cook(&mut self, room: RoomId, speed: f32) -> bool {
        self.cook_batch(room, speed, None)
    }

    /// One tick of cooking in `room` at work speed `speed`, by one cook
    /// at tick `now`: a cooker takes [`crate::tuning::MEALS_PER_BATCH`]
    /// meals at once, the oldest not yet ready that no other cook worked
    /// on this tick, so two cooks at two grills cook two batches. Returns
    /// whether a meal got done.
    pub fn cook_at(&mut self, room: RoomId, speed: f32, now: u64) -> bool {
        self.cook_batch(room, speed, Some(now))
    }

    fn cook_batch(&mut self, room: RoomId, speed: f32, now: Option<u64>) -> bool {
        self.cook_batch_in(&[room], speed, now)
    }

    /// As [`RoomLife::cook_at`], across the orders of `rooms`, oldest
    /// first: a back kitchen's cook works through every room it cooks for.
    pub fn cook_in(&mut self, rooms: &[RoomId], speed: f32, now: u64) -> bool {
        self.cook_batch_in(rooms, speed, Some(now))
    }

    fn cook_batch_in(&mut self, rooms: &[RoomId], speed: f32, now: Option<u64>) -> bool {
        // The batch: the oldest orders not yet ready, across the rooms.
        let mut batch: Vec<(u64, RoomId)> = Vec::new();
        for &room in rooms {
            let Some(queue) = self.kitchens.get(&room) else {
                continue;
            };
            batch.extend(
                queue
                    .iter()
                    .filter(|o| !o.ready && (now.is_none() || o.worked != now))
                    .take(crate::tuning::MEALS_PER_BATCH)
                    .map(|o| (o.id, room)),
            );
        }
        batch.sort_unstable();
        batch.truncate(crate::tuning::MEALS_PER_BATCH);
        let mut done = false;
        for (id, room) in batch {
            let Some(order) = self
                .kitchens
                .get_mut(&room)
                .and_then(|queue| queue.iter_mut().find(|o| o.id == id))
            else {
                continue;
            };
            order.worked = now;
            order.left -= speed;
            if order.left <= 0.0 {
                order.ready = true;
                self.stats.meals_cooked += 1;
                done = true;
            }
        }
        done
    }

    /// Drops orders whose customer has gone or moved on: the customer's
    /// `still_waiting` says whether it still waits for that order. Returns
    /// the orders dropped, with their rooms, for refunds.
    pub fn prune_orders(
        &mut self,
        still_waiting: impl Fn(Entity, RoomId, u64) -> bool,
    ) -> Vec<(RoomId, Order)> {
        let mut dropped = Vec::new();
        for (&room, queue) in &mut self.kitchens {
            queue.retain(|order| {
                let keep = still_waiting(order.customer, room, order.id);
                if !keep {
                    dropped.push((room, *order));
                }
                keep
            });
        }
        self.kitchens.retain(|_, queue| !queue.is_empty());
        self.stats.meals_abandoned += dropped.len() as u32;
        dropped
    }
}

/// Whether a task waits for meal `id` in `room`.
pub fn waits_for_order(task: &Task, room: RoomId, id: u64) -> bool {
    match *task {
        Task::Visit {
            room: r,
            stage:
                Stage::ToSeat {
                    meal: SeatFor::Meal(order),
                    ..
                }
                | Stage::Seat {
                    meal: SeatFor::Meal(order),
                    ..
                }
                | Stage::Stand { order, .. },
            ..
        } => r == room && order == id,
        _ => false,
    }
}
