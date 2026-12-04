//! Customers and staff in rooms, on a headless server with the real content,
//! grid, build, rooms, nav, jobs and economy plugins.

use bevy::ecs::message::{MessageCursor, Messages};
use protocol::build::{BuildCommand, FloorId, WallId};
use protocol::coords::{Rotation, TileRect};
use protocol::economy::{Ledger, Money, Sold, Wallet};
use protocol::jobs::StaffRole;
use protocol::peons::StaffState;
use protocol::rooms::{Doorway, RoomCommand, RoomStatus, Side, bay_walls};
use rooms::RoomMap;

use super::*;

/// Where passengers come ashore in these tests: on the concourse.
const RAMP: Vec3 = Vec3::new(20.5, 0.0, 24.5);

struct Port {
    app: App,
    ship: Entity,
    used_cursor: MessageCursor<ObjectUsed>,
    sold_cursor: MessageCursor<Sold>,
    used: Vec<ObjectUsed>,
    sold: Vec<Sold>,
    ticks: u64,
}

fn rect(x0: i32, z0: i32, x1: i32, z1: i32) -> TileRect {
    TileRect::from_corners(TilePos::new(x0, z0, 0), TilePos::new(x1, z1, 0))
}

impl Port {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            content::ContentPlugin::default(),
            net::NetPlugin::default(),
            clock::ClockPlugin,
            grid::GridPlugin::default(),
            build::BuildPlugin,
            rooms::RoomsPlugin,
            nav::NavPlugin,
            jobs::JobsPlugin,
            economy::EconomyPlugin,
            PeonsPlugin,
        ));
        app.finish();
        app.cleanup();
        app.update();
        app.world_mut().resource_mut::<Wallet>().balance = Money::credits(1_000_000);
        let ship = app.world_mut().spawn_empty().id();
        let used_cursor = app.world().resource::<Messages<ObjectUsed>>().get_cursor();
        let sold_cursor = app.world().resource::<Messages<Sold>>().get_cursor();
        Self {
            app,
            ship,
            used_cursor,
            sold_cursor,
            used: Vec::new(),
            sold: Vec::new(),
            ticks: 0,
        }
    }

    fn world(&self) -> &World {
        self.app.world()
    }

    fn send<M: Message>(&mut self, message: M) {
        self.app.world_mut().write_message(FromClient {
            client_id: ClientId::Server,
            message,
        });
        self.app.update();
        self.read_messages();
    }

    fn read_messages(&mut self) {
        let used = self.app.world().resource::<Messages<ObjectUsed>>();
        self.used.extend(self.used_cursor.read(used).copied());
        let sold = self.app.world().resource::<Messages<Sold>>();
        self.sold.extend(self.sold_cursor.read(sold).cloned());
    }

    fn floor(&mut self, rect: TileRect) {
        self.send(BuildCommand::PlaceFloor {
            rect,
            floor: FloorId(1),
        });
    }

    /// Places `def` with its minimum corner at `(x, z)`, turned `turns`
    /// quarter turns, and returns it.
    fn place(&mut self, def: &str, x: i32, z: i32, turns: u8) -> Entity {
        self.send(BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::quarter_turns(turns),
        });
        self.world()
            .resource::<ObjectIndex>()
            .top_at(TilePos::new(x, z, 0))
            .unwrap_or_else(|| panic!("{def} placed at ({x}, {z})"))
    }

    fn remove(&mut self, x: i32, z: i32) {
        self.send(BuildCommand::RemoveObject {
            tile: TilePos::new(x, z, 0),
        });
    }

    /// Lays floor, walls it in leaving `open` sides and an optional door,
    /// and designates it.
    fn bay(&mut self, kind: &str, rect: TileRect, open: &[Side], door: Option<Doorway>) -> RoomId {
        self.floor(rect);
        for wall in bay_walls(rect, WallId(1), open, door) {
            self.send(wall);
        }
        self.send(RoomCommand::Designate {
            rect,
            kind: kind.into(),
            name: None,
        });
        self.world()
            .resource::<RoomMap>()
            .at(TilePos::new(rect.min_x, rect.min_z, 0))
            .unwrap_or_else(|| panic!("{kind} designated"))
    }

    fn status(&self, room: RoomId) -> RoomStatus {
        self.world()
            .resource::<Rooms>()
            .status(room)
            .cloned()
            .unwrap_or_default()
    }

    fn working(&self, room: RoomId) -> bool {
        self.status(room).working
    }

    /// Fills every shelf and stops automatic orders.
    fn stock_all(&mut self) {
        let mut stocks = self.app.world_mut().query::<&mut Stock>();
        for mut stock in stocks.iter_mut(self.app.world_mut()) {
            for slot in &mut stock.slots {
                slot.units = slot.capacity;
                slot.auto_restock = false;
            }
        }
    }

    fn empty_stock(&mut self, object: Entity) {
        if let Some(mut stock) = self.app.world_mut().get_mut::<Stock>(object) {
            for slot in &mut stock.slots {
                slot.units = 0;
                slot.auto_restock = false;
            }
        }
    }

    fn hire(&mut self, role: StaffRole) -> Entity {
        self.send(StaffCommand::Hire { role });
        self.app.world_mut().flush();
        let roster = staff::roster_of(self.app.world_mut());
        roster.last().map(|(entity, _)| *entity).expect("hired")
    }

    fn member(&self, staff: Entity) -> StaffMember {
        self.world()
            .get::<StaffMember>(staff)
            .cloned()
            .expect("staff")
    }

    /// One passenger with `needs`, coming ashore on the concourse.
    fn passenger(&mut self, needs: Needs) -> Entity {
        self.group(1, needs)[0]
    }

    /// A group of passengers with the same needs.
    fn group(&mut self, count: u8, needs: Needs) -> Vec<Entity> {
        let now = self.world().resource::<GameClock>().tick;
        let before: HashSet<Entity> = self.peons().into_iter().collect();
        self.app.world_mut().trigger(SpawnPassengers {
            ship: self.ship,
            ramp: Pose::new(RAMP, 0.0),
            count,
            until: now + 1_000_000,
        });
        self.app.world_mut().flush();
        let mut new: Vec<Entity> = self
            .peons()
            .into_iter()
            .filter(|p| !before.contains(p))
            .collect();
        new.sort_by_key(|e| e.to_bits());
        for &peon in &new {
            let world = self.app.world_mut();
            world.get_mut::<PeonStatus>(peon).unwrap().needs = needs;
            let mut brain = world.get_mut::<Brain>(peon).unwrap();
            brain.growth = [0.0; Need::COUNT];
            brain.tolerance = 1.3;
        }
        new
    }

    fn peons(&mut self) -> Vec<Entity> {
        let mut query = self.app.world_mut().query_filtered::<Entity, With<Peon>>();
        query.iter(self.app.world()).collect()
    }

    fn tick(&mut self) {
        self.app.world_mut().run_schedule(FixedUpdate);
        self.ticks += 1;
        self.read_messages();
        // Rooms take staff reports and object changes in the frame.
        if self.ticks.is_multiple_of(5) {
            self.app.update();
            self.read_messages();
        }
    }

    fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.tick();
        }
    }

    fn run_until(&mut self, limit: u64, what: &str, mut done: impl FnMut(&mut Port) -> bool) {
        for _ in 0..limit {
            self.tick();
            if done(self) {
                return;
            }
        }
        panic!("timed out waiting for {what}");
    }

    fn task(&self, peon: Entity) -> Option<Task> {
        self.world().get::<Brain>(peon).map(|b| b.task)
    }

    fn brain(&self, peon: Entity) -> Brain {
        self.world().get::<Brain>(peon).cloned().expect("a brain")
    }

    fn status_of(&self, peon: Entity) -> PeonStatus {
        *self.world().get::<PeonStatus>(peon).expect("a status")
    }

    fn gone(&self, peon: Entity) -> bool {
        self.world().get_entity(peon).is_err()
    }

    fn life(&self) -> &RoomLife {
        self.world().resource::<RoomLife>()
    }

    fn claims(&self) -> &Claims {
        self.world().resource::<Claims>()
    }

    /// Sends everyone back aboard and runs until they are.
    fn recall_all(&mut self, limit: u64) {
        let ship = self.ship;
        self.app.world_mut().trigger(RecallCrew { ship });
        let peons: Vec<Entity> = self
            .peons()
            .into_iter()
            .filter(|&p| {
                self.world()
                    .get::<Peon>(p)
                    .is_some_and(|peon| peon.role.is_customer())
            })
            .collect();
        self.run_until(limit, "everyone aboard", |port| {
            peons.iter().all(|&p| port.gone(p))
        });
    }

    /// Collects every thought `peon` has until `done`.
    fn thoughts_until(
        &mut self,
        peon: Entity,
        limit: u64,
        what: &str,
        mut done: impl FnMut(&mut Port) -> bool,
    ) -> Vec<Thought> {
        let mut thoughts = Vec::new();
        self.run_until(limit, what, |port| {
            if let Some(thought) = port.world().get::<PeonStatus>(peon).and_then(|s| s.thought)
                && thoughts.last() != Some(&thought)
            {
                thoughts.push(thought);
            }
            done(port)
        });
        thoughts
    }

    /// Lets a passenger's ship call it back.
    fn send_home(&mut self, peon: Entity) {
        if let Some(mut brain) = self.app.world_mut().get_mut::<Brain>(peon) {
            brain.leave_at = Some(0);
        }
    }
}

fn needs(f: impl FnOnce(&mut Needs)) -> Needs {
    let mut needs = Needs::default();
    f(&mut needs);
    needs
}

/// The concourse floor along z 20..=26, from x 0 to 60.
fn concourse(port: &mut Port) {
    port.floor(rect(0, 20, 60, 26));
}

/// A snack bar at x 10..=13, z 14..=19, open to the south: a drinks
/// cabinet and a food cabinet at the back, a counter in front of them and a
/// bar stool. Returns the room, counter and drinks cabinet.
fn snack_bar(port: &mut Port) -> (RoomId, Entity, Entity) {
    let room = port.bay("snack_bar", rect(10, 14, 13, 19), &[Side::South], None);
    let drinks = port.place("drink_cabinet", 10, 14, 0);
    port.place("food_cabinet", 12, 14, 0);
    let counter = port.place("service_counter", 11, 17, 0);
    port.place("bar_stool", 13, 19, 0);
    port.stock_all();
    (room, counter, drinks)
}

/// A diner at x 20..=26, z 12..=19, open to the south: a grill at the back,
/// a counter, two tables, a planter. Returns the room and the grill.
fn diner(port: &mut Port) -> (RoomId, Entity) {
    let room = port.bay("diner", rect(20, 12, 26, 19), &[Side::South], None);
    let grill = port.place("grill_unit", 20, 12, 0);
    port.place("service_counter", 20, 16, 0);
    port.place("table_set", 23, 13, 0);
    port.place("table_set", 23, 17, 0);
    port.place("planter", 26, 12, 0);
    port.stock_all();
    (room, grill)
}

/// A shop at x 30..=34, z 14..=19, open to the south: two shelves and a
/// rack, a counter. Returns the room and the counter.
fn shop(port: &mut Port) -> (RoomId, Entity) {
    let room = port.bay("shop", rect(30, 14, 34, 19), &[Side::South], None);
    port.place("shop_shelf", 30, 14, 0);
    port.place("shop_shelf", 33, 14, 0);
    port.place("display_rack", 30, 16, 0);
    let counter = port.place("service_counter", 32, 17, 0);
    port.stock_all();
    (room, counter)
}

/// A restroom at x 40..=43, z 16..=19, walled, with a door onto the
/// concourse: one toilet and one sink. Returns the room and the toilet.
fn restroom(port: &mut Port) -> (RoomId, Entity, Entity) {
    let door = Doorway {
        side: Side::South,
        offset: 1,
        width: 1,
    };
    let room = port.bay("restroom", rect(40, 16, 43, 19), &[], Some(door));
    let toilet = port.place("toilet_stall", 40, 16, 0);
    let sink = port.place("sink_unit", 43, 17, 3);
    (room, toilet, sink)
}

/// A lounge at x 46..=50, z 14..=19, open to the south: a sofa, an arcade
/// cabinet and a planter. Returns the room, sofa and arcade.
fn lounge(port: &mut Port) -> (RoomId, Entity, Entity) {
    let room = port.bay("lounge", rect(46, 14, 50, 19), &[Side::South], None);
    let sofa = port.place("sofa", 46, 14, 0);
    port.place("bench", 49, 14, 0);
    let arcade = port.place("arcade_cabinet", 50, 17, 3);
    port.place("planter", 46, 18, 0);
    (room, sofa, arcade)
}

/// Hires a clerk and runs until they are behind `counter`.
fn clerk_at(port: &mut Port, counter: Entity) -> Entity {
    let clerk = port.hire(StaffRole::Clerk);
    port.run_until(
        600,
        "the clerk at the counter",
        |port| matches!(port.task(clerk), Some(Task::Serve { post, .. }) if post == counter),
    );
    clerk
}

/// Hires a clerk, puts them in `room`, and runs until they are behind
/// `counter`.
fn clerk_in(port: &mut Port, room: RoomId, counter: Entity) -> Entity {
    let clerk = port.hire(StaffRole::Clerk);
    let id = port.member(clerk).id;
    port.send(StaffCommand::Assign { staff: id, room });
    port.run_until(
        600,
        "the clerk at the counter",
        |port| matches!(port.task(clerk), Some(Task::Serve { post, .. }) if post == counter),
    );
    clerk
}

/// Hires a cook and runs until they are at `grill`.
fn cook_at(port: &mut Port, grill: Entity) -> Entity {
    let cook = port.hire(StaffRole::Cook);
    port.run_until(600, "the cook at the grill", |port| {
        matches!(port.task(cook), Some(Task::Serve { post, station: Station::Kitchen, .. }) if post == grill)
    });
    port.run(5);
    cook
}

#[test]
fn a_snack_bar_customer_queues_buys_over_the_counter_and_sits() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, counter, drinks) = snack_bar(&mut port);
    assert!(!port.working(room), "no clerk yet");
    let clerk = clerk_at(&mut port, counter);
    assert_eq!(
        port.member(clerk).room,
        Some(room),
        "assigned automatically"
    );
    port.run(10);
    assert!(port.working(room), "{:?}", port.status(room));
    let status = port.status_of(clerk);
    assert_eq!(status.activity, Activity::Serving);
    // The clerk stands at the counter's staff socket.
    let socket = {
        let world = port.world();
        let placed = world
            .resource::<ObjectIndex>()
            .get(counter)
            .unwrap()
            .clone();
        world
            .resource::<ModelMetas>()
            .object_socket(&placed, "staff")
            .unwrap()
    };
    let at = port.world().get::<PeonMotion>(clerk).unwrap().pos;
    assert!(Vec2::new(at.x - socket.pos.x, at.z - socket.pos.z).length() < 0.05);
    let occupying = port
        .world()
        .get::<Occupying>(clerk)
        .cloned()
        .expect("on a post");
    assert_eq!(
        (occupying.object, occupying.socket.as_str()),
        (counter, "staff")
    );

    let customer = port.passenger(needs(|n| n.thirst = 90));
    let mut bought = false;
    let mut sat = false;
    port.run_until(1500, "the drink drunk", |port| {
        let status = port.status_of(customer);
        bought |= status.activity == Activity::Buying;
        if let Some(Task::Visit {
            stage: visit::Stage::Seat { .. },
            ..
        }) = port.task(customer)
        {
            sat = true;
            let on = port.world().get::<Occupying>(customer);
            assert!(
                on.is_some_and(|o| o.sitting && o.socket.starts_with("seat")),
                "{on:?}"
            );
        }
        sat && !matches!(port.task(customer), Some(Task::Visit { .. }))
    });
    assert!(bought);
    assert_eq!(port.sold.len(), 1);
    assert_eq!(
        port.sold[0].object, drinks,
        "sold from the cabinet, over the counter"
    );
    assert_eq!(port.sold[0].buyer, Some(customer));
    let status = port.status_of(customer);
    assert!(status.needs.thirst < 45);
    assert!(
        status.satisfaction > tuning::SATISFACTION_START as u8,
        "{}",
        status.satisfaction
    );
    assert_eq!(port.life().stats.kind("snack_bar").served, 1);
    assert_eq!(port.life().stats.snacks_seated, 1);
    assert!(
        port.used.iter().any(|u| u.by == customer),
        "the stool was used"
    );
    port.recall_all(600);
    assert!(port.claims().seats.is_empty() && port.claims().queues.is_empty());
}

#[test]
fn a_shopper_browses_then_buys_at_the_counter() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, counter) = shop(&mut port);
    clerk_at(&mut port, counter);
    port.run(10);
    assert!(port.working(room));
    let shopper = port.passenger(needs(|n| n.shopping = 90));
    let mut browsed = false;
    port.run_until(1500, "a purchase", |port| {
        browsed |= port.status_of(shopper).activity == Activity::Browsing;
        !port.sold.is_empty()
    });
    assert!(browsed, "looked first");
    let good = &port.sold[0].good;
    let kind = port.world().resource::<GameData>().good(good).unwrap().kind;
    assert_eq!(kind, GoodKind::Retail);
    assert_eq!(port.life().stats.browses, 1);
    port.run(5);
    assert!(port.status_of(shopper).needs.shopping < 45);
}

#[test]
fn a_diner_cooks_serves_and_seats_its_customers_in_turn() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, grill) = diner(&mut port);
    let cook = port.hire(StaffRole::Cook);
    port.run_until(600, "the cook at the grill", |port| {
        matches!(port.task(cook), Some(Task::Serve { post, station: Station::Kitchen, .. }) if post == grill)
    });
    port.run(10);
    assert!(port.working(room), "{:?}", port.status(room));
    // No clerk: the cook takes the orders too.
    let hungry: Vec<Entity> = (0..3)
        .map(|_| port.passenger(needs(|n| n.hunger = 90)))
        .collect();
    let mut cook_served = false;
    let mut cooking = 0usize;
    let mut served_at: HashMap<Entity, u64> = HashMap::new();
    port.run_until(4000, "all three fed", |port| {
        let life = port.life();
        cook_served |= life
            .counters
            .values()
            .any(|s| s.staff == cook && s.role == StaffRole::Cook);
        if let Some(queue) = life.kitchens.get(&room) {
            cooking = cooking.max(queue.len());
        }
        // Who has their meal in front of them, in the order they got it.
        for &peon in &hungry {
            let eating = matches!(
                port.task(peon),
                Some(Task::Visit {
                    stage: visit::Stage::Seat {
                        meal: visit::SeatFor::Meal(_),
                        until: Some(_),
                        ..
                    },
                    ..
                })
            );
            if eating {
                served_at.entry(peon).or_insert(port.ticks);
            }
        }
        port.life().stats.meals_eaten_seated == 3
    });
    assert!(cook_served, "the cook came to the counter");
    let stats = port.life().stats.clone();
    assert_eq!(
        (stats.meals_ordered, stats.meals_cooked, stats.meals_served),
        (3, 3, 3)
    );
    assert_eq!(stats.meals_eaten_standing, 0);
    // Meals come in the order they were ordered, a grill's batch at a time.
    let sold_order: Vec<Entity> = port.sold.iter().filter_map(|s| s.buyer).collect();
    let served: Vec<u64> = sold_order.iter().map(|p| served_at[p]).collect();
    assert!(served.is_sorted(), "{sold_order:?} served at {served:?}");
    for sale in &port.sold {
        let good = port
            .world()
            .resource::<GameData>()
            .good(&sale.good)
            .unwrap();
        assert_eq!(good.kind, GoodKind::Meal);
        assert_eq!(sale.object, grill, "meals come off the grill");
    }
    for &peon in &hungry {
        assert!(port.status_of(peon).needs.hunger < 45);
    }
    port.recall_all(800);
    assert!(port.life().kitchens.is_empty());
    assert!(port.claims().seats.is_empty());
}

#[test]
fn restroom_queues_outside_until_the_previous_patron_has_washed_and_left() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, toilet, sink) = restroom(&mut port);
    let extra = port.place("toilet_stall", 42, 16, 0);
    port.app.update();
    assert!(port.working(room), "{:?}", port.status(room));
    let first = port.passenger(needs(|n| n.toilet = 95));
    let second = port.passenger(needs(|n| n.toilet = 90));
    let mut queued = false;
    port.run_until(3000, "both relieved", |port| {
        let inside = [first, second].into_iter().filter(|&p| {
            let pos = port.world().get::<PeonMotion>(p).unwrap().pos;
            rect(40, 16, 43, 19).contains(TilePos::from_world(pos, 0))
        }).count();
        assert!(inside <= 1, "only one patron inside the whole restroom");
        let room_entity = port.world().resource::<Rooms>().get(room).unwrap().entity();
        if inside == 1 {
            assert!(port.world().get::<protocol::rooms::RestroomOccupied>(room_entity).is_some());
        }
        queued |= [first, second]
            .iter()
            .any(|&p| port.status_of(p).activity == Activity::Queuing);
        port.life().stats.sink_uses == 2
    });
    assert!(queued, "the second waited in line");
    let toilet_uses = port.used.iter().filter(|u| u.object == toilet || u.object == extra).count();
    let sink_uses = port.used.iter().filter(|u| u.object == sink).count();
    assert_eq!((toilet_uses, sink_uses), (2, 2));
    for p in [first, second] {
        assert_eq!(port.status_of(p).needs.toilet, 0);
    }
    let room_entity = port.world().resource::<Rooms>().get(room).unwrap().entity();
    port.run_until(500, "restroom sign reads Empty after the last guest exits", |port| {
        port.world().get::<protocol::rooms::RestroomOccupied>(room_entity).is_none()
    });
    assert!(port.claims().uses.is_empty());
}

#[test]
fn a_lounge_seats_the_tired_and_amuses_the_bored() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, sofa, arcade) = lounge(&mut port);
    port.app.update();
    assert!(port.working(room), "{:?}", port.status(room));
    let tired = port.passenger(needs(|n| n.rest = 90));
    let bored = port.passenger(needs(|n| n.fun = 90));
    let mut sat = false;
    let mut played = false;
    port.run_until(2000, "rested and amused", |port| {
        sat |= port.status_of(tired).activity == Activity::Sitting;
        played |= port.status_of(bored).activity == Activity::Playing;
        [tired, bored]
            .iter()
            .all(|&p| !matches!(port.task(p), Some(Task::Visit { .. } | Task::Think)))
            && port.status_of(tired).needs.rest < 45
            && port.status_of(bored).needs.fun < 45
    });
    assert!(sat && played);
    port.run(5);
    assert!(
        port.used
            .iter()
            .any(|u| u.object == arcade && u.by == bored)
    );
    let seats = [sofa];
    assert!(
        port.used
            .iter()
            .any(|u| u.by == tired && seats.contains(&u.object))
            || port.life().stats.seat_uses > 0
    );
}

#[test]
fn loose_objects_still_work_and_room_stock_goes_over_the_counter() {
    let mut port = Port::new();
    concourse(&mut port);
    let (_, _, inside) = snack_bar(&mut port);
    // No clerk: the snack bar does not work. A cabinet on the apron does.
    let apron = port.place("drink_cabinet", 30, 27, 2);
    port.stock_all();
    let customer = port.passenger(needs(|n| n.thirst = 90));
    port.run_until(800, "a drink", |port| !port.sold.is_empty());
    assert_eq!(port.sold[0].object, apron);
    assert_ne!(
        port.sold[0].object, inside,
        "the snack bar's cabinet is not loose"
    );
    assert_eq!(port.sold[0].buyer, Some(customer));
}

#[test]
fn seats_and_posts_are_never_shared_and_always_given_back() {
    let mut port = Port::new();
    concourse(&mut port);
    let (_, grill) = diner(&mut port);
    cook_at(&mut port, grill);
    let customers: Vec<Entity> = (0..10)
        .map(|i| {
            port.passenger(needs(|n| {
                n.hunger = 90;
                n.thirst = (i * 7) as u8;
            }))
        })
        .collect();
    port.run_until(6000, "everyone fed", |port| {
        let mut seats = HashSet::new();
        for &peon in &customers {
            if let Some(seat) = port.task(peon).and_then(|t| t.seat()) {
                assert!(seats.insert(seat), "{seat:?} taken twice");
            }
        }
        customers.iter().all(|&p| {
            port.gone(p)
                || port.status_of(p).needs.hunger < 45
                || port.brain(p).attempts[Need::Hunger.index()] >= tuning::MAX_ATTEMPTS
        })
    });
    let stats = port.life().stats.clone();
    assert!(stats.meals_eaten_seated >= 8, "{stats:?}");
    assert_eq!(
        stats.meals_eaten_seated + stats.meals_eaten_standing,
        stats.meals_served
    );
    port.recall_all(1000);
    port.run(2);
    let claims = port.claims();
    assert!(claims.seats.is_empty() && claims.uses.is_empty() && claims.queues.is_empty());
    assert_eq!(claims.posts.len(), 1, "only the cook's post");
}

#[test]
fn with_every_seat_taken_a_diner_customer_eats_standing() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, grill) = diner(&mut port);
    cook_at(&mut port, grill);
    // Somebody holds every seat.
    let tables: Vec<Entity> = port
        .world()
        .resource::<Rooms>()
        .objects_tagged(room, "table")
        .to_vec();
    for table in tables {
        for seat in 0..4 {
            let holder = port
                .app
                .world_mut()
                .spawn(Brain::new(
                    Task::Rest {
                        object: table,
                        seat,
                        until: u64::MAX,
                    },
                    0,
                    Pose::default(),
                    1.0,
                    1.0,
                ))
                .id();
            port.app
                .world_mut()
                .resource_mut::<Claims>()
                .seats
                .insert((table, seat), holder);
        }
    }
    let customer = port.passenger(needs(|n| n.hunger = 90));
    let start = port.status_of(customer).satisfaction;
    let thoughts = port.thoughts_until(customer, 3000, "a meal", |port| {
        port.life().stats.meals_eaten_standing == 1
    });
    assert!(thoughts.contains(&Thought::NowhereToSit), "{thoughts:?}");
    assert_eq!(port.life().stats.meals_eaten_seated, 0);
    assert_eq!(
        port.brain(customer).mood.felt(needs::Feeling::NowhereToSit),
        1
    );
    assert!(port.status_of(customer).needs.hunger < 45);
    let _ = start;
}

#[test]
fn nobody_serving_sends_customers_away_unhappy() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, counter, _) = snack_bar(&mut port);
    let clerk = clerk_at(&mut port, counter);
    // A staff room nearby for the clerk's break.
    let staff_room = port.bay("staff_room", rect(10, 4, 13, 7), &[Side::South], None);
    port.floor(rect(10, 8, 13, 13));
    port.place("staff_locker", 10, 4, 0);
    let sofa = port.place("sofa", 12, 4, 0);
    port.app.update();
    assert!(port.working(staff_room), "{:?}", port.status(staff_room));
    // A customer waits at the counter while the clerk walks off for a break.
    let customer = port.passenger(needs(|n| n.thirst = 90));
    port.run_until(800, "at the counter", |port| {
        matches!(
            port.task(customer),
            Some(Task::Visit {
                stage: visit::Stage::Line { .. } | visit::Stage::Counter { .. },
                ..
            })
        )
    });
    port.app
        .world_mut()
        .get_mut::<Staff>(clerk)
        .unwrap()
        .fatigue = 95.0;
    let thoughts = port.thoughts_until(customer, 1500, "giving up", |port| {
        !matches!(port.task(customer), Some(Task::Visit { .. }))
            && port.brain(customer).mood.felt(needs::Feeling::NoStaff) > 0
    });
    assert!(thoughts.contains(&Thought::NoStaff), "{thoughts:?}");
    assert!(port.status_of(customer).satisfaction < tuning::SATISFACTION_START as u8);
    assert!(port.working(room), "still staffed, just not served");
    // The clerk rests on the staff room's sofa, faster than at a bench.
    port.run_until(
        600,
        "the clerk on the sofa",
        |port| matches!(port.task(clerk), Some(Task::Rest { object, .. }) if object == sofa),
    );
    assert_eq!(
        port.world().get::<Staff>(clerk).unwrap().break_rate,
        tuning::STAFF_ROOM_SEAT_RECOVERY
    );
    assert_eq!(port.member(clerk).state, StaffState::OnBreak);
    // Rested, they go back to the counter.
    port.run_until(
        800,
        "back at the counter",
        |port| matches!(port.task(clerk), Some(Task::Serve { post, .. }) if post == counter),
    );
    assert!(
        port.member(clerk).fatigue < 30,
        "rested: {}",
        port.member(clerk).fatigue
    );
}

#[test]
fn sold_out_and_too_expensive_rooms_turn_customers_away() {
    // Sold out: nothing in the cabinets.
    let mut port = Port::new();
    concourse(&mut port);
    let (_, counter, drinks) = snack_bar(&mut port);
    clerk_at(&mut port, counter);
    let cabinets: Vec<Entity> = port
        .world()
        .resource::<ObjectIndex>()
        .iter()
        .filter(|(_, o)| o.def.ends_with("_cabinet"))
        .map(|(e, _)| e)
        .collect();
    for cabinet in cabinets {
        port.empty_stock(cabinet);
    }
    let customer = port.passenger(needs(|n| n.thirst = 90));
    let thoughts = port.thoughts_until(customer, 400, "a decision", |port| {
        port.brain(customer).attempts[Need::Thirst.index()] >= tuning::MAX_ATTEMPTS
    });
    assert!(thoughts.contains(&Thought::OutOfStock), "{thoughts:?}");
    assert!(port.sold.is_empty());

    // Too expensive: on the shelf at ten times the price.
    let mut port = Port::new();
    concourse(&mut port);
    let (_, counter, _) = snack_bar(&mut port);
    clerk_at(&mut port, counter);
    let mut stocks = port.app.world_mut().query::<&mut Stock>();
    for mut stock in stocks.iter_mut(port.app.world_mut()) {
        for slot in &mut stock.slots {
            slot.price = Money::credits(300);
        }
    }
    let customer = port.passenger(needs(|n| n.thirst = 90));
    let thoughts = port.thoughts_until(customer, 1500, "a refusal", |port| {
        port.brain(customer).mood.felt(needs::Feeling::TooExpensive) > 0
    });
    assert!(thoughts.contains(&Thought::TooExpensive), "{thoughts:?}");
    assert!(port.sold.is_empty());
    let refused: u32 = port
        .world()
        .resource::<protocol::economy::Ledger>()
        .all_time
        .goods
        .iter()
        .map(|g| g.refused)
        .sum();
    assert_eq!(refused, 1);
    let _ = drinks;
}

#[test]
fn a_room_closing_mid_visit_and_a_walled_up_entrance_end_well() {
    // The counter is bulldozed while a diner customer waits for a meal.
    let mut port = Port::new();
    concourse(&mut port);
    let (room, grill) = diner(&mut port);
    cook_at(&mut port, grill);
    let customer = port.passenger(needs(|n| n.hunger = 90));
    port.run_until(2000, "seated, waiting", |port| {
        matches!(
            port.task(customer),
            Some(Task::Visit {
                stage: visit::Stage::Seat { until: None, .. },
                ..
            })
        )
    });
    port.remove(20, 16);
    assert!(!port.working(room));
    port.run_until(50, "giving up", |port| {
        !matches!(port.task(customer), Some(Task::Visit { .. }))
    });
    port.run(2);
    assert!(port.claims().seats.is_empty(), "the seat is free again");
    assert!(port.life().kitchens.is_empty(), "the order went with them");

    // The snack bar's front is walled up while a customer walks over.
    let mut port = Port::new();
    concourse(&mut port);
    let (room, counter, _) = snack_bar(&mut port);
    clerk_at(&mut port, counter);
    let customer = port.passenger(needs(|n| n.thirst = 90));
    port.run_until(300, "on the way", |port| {
        matches!(port.task(customer), Some(Task::Visit { .. }))
            && port
                .world()
                .get::<PeonMotion>(customer)
                .is_some_and(|m| m.moving)
    });
    port.send(BuildCommand::PlaceWalls {
        run: Side::South.run_of(rect(10, 14, 13, 19)),
        wall: WallId(1),
    });
    assert!(!port.working(room));
    port.run_until(100, "turned back", |port| {
        !matches!(port.task(customer), Some(Task::Visit { .. }))
    });
    assert!(port.sold.is_empty());
    port.recall_all(600);
}

#[test]
fn recalled_or_bulldozed_mid_use_lets_go_of_everything() {
    let mut port = Port::new();
    concourse(&mut port);
    let (_, toilet, _) = restroom(&mut port);
    port.app.update();
    let customer = port.passenger(needs(|n| n.toilet = 95));
    port.run_until(1500, "in the stall", |port| {
        matches!(
            port.task(customer),
            Some(Task::Visit {
                stage: visit::Stage::Use { .. },
                ..
            })
        )
    });
    assert_eq!(port.claims().uses.get(&toilet), Some(&customer));
    assert!(port.world().get::<Occupying>(customer).is_some());
    port.remove(40, 16);
    port.run(3);
    assert!(port.claims().uses.is_empty());
    assert!(port.world().get::<Occupying>(customer).is_none());
    assert!(!matches!(
        port.task(customer),
        Some(Task::Visit {
            stage: visit::Stage::Use { .. },
            ..
        })
    ));

    // Called back to the ship halfway through a lounge rest.
    let mut port = Port::new();
    concourse(&mut port);
    lounge(&mut port);
    port.app.update();
    let customer = port.passenger(needs(|n| n.rest = 95));
    port.run_until(1500, "sitting", |port| {
        port.status_of(customer).activity == Activity::Sitting
    });
    assert_eq!(port.claims().seats.len(), 1);
    port.recall_all(600);
    port.run(2);
    assert!(port.claims().seats.is_empty());
}

/// Two snack bars, the first a little nearer the ramp, each with a clerk.
fn two_snack_bars(port: &mut Port) -> (RoomId, RoomId) {
    concourse(port);
    let (near, near_counter, _) = snack_bar(port);
    let far = port.bay("snack_bar", rect(28, 14, 31, 19), &[Side::South], None);
    port.place("drink_cabinet", 28, 14, 0);
    port.place("food_cabinet", 30, 14, 0);
    let far_counter = port.place("service_counter", 29, 17, 0);
    port.stock_all();
    clerk_in(port, near, near_counter);
    clerk_in(port, far, far_counter);
    port.run(10);
    assert!(port.working(near) && port.working(far));
    (near, far)
}

fn rooms_chosen(port: &mut Port, peons: &[Entity]) -> Vec<RoomId> {
    let mut chosen: Vec<Option<RoomId>> = vec![None; peons.len()];
    port.run_until(400, "everyone choosing", |port| {
        for (i, &peon) in peons.iter().enumerate() {
            if chosen[i].is_none()
                && let Some(Task::Visit { room, .. }) = port.task(peon)
            {
                chosen[i] = Some(room);
            }
        }
        chosen.iter().all(Option::is_some)
    });
    chosen.into_iter().flatten().collect()
}

#[test]
fn a_group_keeps_together_where_singles_spread_out() {
    let mut port = Port::new();
    let (near, far) = two_snack_bars(&mut port);
    let group = port.group(3, needs(|n| n.thirst = 90));
    let chosen = rooms_chosen(&mut port, &group);
    assert_eq!(chosen, [near, near, near], "the group keeps together");

    let mut port = Port::new();
    let (near, far_too) = two_snack_bars(&mut port);
    let first = port.passenger(needs(|n| n.thirst = 90));
    port.run(tuning::PASSENGER_STEP_OFF_TICKS);
    let second = port.passenger(needs(|n| n.thirst = 90));
    let chosen = rooms_chosen(&mut port, &[first, second]);
    assert_eq!(chosen, [near, far_too], "a stranger avoids the busier one");
    let _ = far;
}

#[test]
fn clerks_are_assigned_automatically_and_can_be_moved() {
    let mut port = Port::new();
    concourse(&mut port);
    let (shop_a, _) = shop(&mut port);
    let (snacks, _, _) = snack_bar(&mut port);
    restroom(&mut port);
    let first = port.hire(StaffRole::Clerk);
    let second = port.hire(StaffRole::Clerk);
    port.run(30);
    let rooms: HashSet<Option<RoomId>> = [first, second].map(|s| port.member(s).room).into();
    assert_eq!(rooms, HashSet::from([Some(shop_a), Some(snacks)]));
    assert!(port.working(shop_a) && port.working(snacks));
    let roster = port.world().resource::<StaffRoster>().clone();
    assert!(
        roster.staff.iter().all(|entry| entry.room.is_some()),
        "{roster:?}"
    );
    // A third has nowhere to go and waits.
    let third = port.hire(StaffRole::Clerk);
    port.run(30);
    assert_eq!(port.member(third).room, None);

    // Move the shop's clerk to the snack bar: the shop stops working.
    let (shop_clerk, id) = {
        let s = if port.member(first).room == Some(shop_a) {
            first
        } else {
            second
        };
        (s, port.member(s).id)
    };
    port.send(StaffCommand::Assign {
        staff: id,
        room: snacks,
    });
    port.run(10);
    assert_eq!(port.member(shop_clerk).room, Some(snacks));
    // The waiting clerk is assigned to the shop that now needs one.
    port.run(30);
    assert_eq!(port.member(third).room, Some(shop_a));
    assert!(port.working(shop_a));
    // Taken off: they stay off.
    let third_id = port.member(third).id;
    port.send(StaffCommand::Unassign { staff: third_id });
    port.run(40);
    assert_eq!(port.member(third).room, None);
    assert!(!port.working(shop_a), "{:?}", port.status(shop_a));

    // Refused: a janitor to a room, a clerk to a restroom, no such room.
    port.app
        .world_mut()
        .resource_mut::<Messages<protocol::feedback::CommandRejected>>()
        .clear();
    let janitor = port.hire(StaffRole::Janitor);
    let janitor_id = port.member(janitor).id;
    let loo = port
        .world()
        .resource::<Rooms>()
        .iter()
        .find(|r| r.kind() == "restroom")
        .unwrap()
        .id();
    port.send(StaffCommand::Assign {
        staff: janitor_id,
        room: snacks,
    });
    port.send(StaffCommand::Assign {
        staff: third_id,
        room: loo,
    });
    port.send(StaffCommand::Assign {
        staff: third_id,
        room: RoomId(999),
    });
    let rejected = port
        .app
        .world_mut()
        .resource_mut::<Messages<protocol::feedback::CommandRejected>>()
        .drain()
        .count();
    assert_eq!(rejected, 3);
    // Fired: the room's count drops.
    port.send(StaffCommand::Fire { staff: id });
    port.run(10);
    assert_eq!(port.member(shop_clerk).room, None);
}

#[test]
fn janitors_take_breaks_in_a_staff_room_too() {
    let mut port = Port::new();
    concourse(&mut port);
    let staff_room = port.bay("staff_room", rect(10, 10, 13, 13), &[Side::South], None);
    port.place("staff_locker", 10, 10, 0);
    port.place("sofa", 12, 10, 0);
    port.place("bench", 30, 30, 0);
    port.app.update();
    assert!(port.working(staff_room));
    let janitor = port.hire(StaffRole::Janitor);
    port.run(50);
    port.app
        .world_mut()
        .get_mut::<Staff>(janitor)
        .unwrap()
        .fatigue = 90.0;
    port.app
        .world_mut()
        .resource_mut::<JobBoard>()
        .post(protocol::jobs::JobSpec {
            kind: protocol::jobs::JobKind::CleanTile,
            tile: TilePos::new(35, 35, 0),
            object: None,
            work: 10,
            priority: 1,
        });
    port.run_until(800, "a sit in the staff room", |port| {
        matches!(port.task(janitor), Some(Task::Rest { .. }))
    });
    let Some(Task::Rest { object, .. }) = port.task(janitor) else {
        unreachable!()
    };
    assert_eq!(
        port.world().resource::<Rooms>().room_of_object(object),
        Some(staff_room)
    );
    let start = port.world().get::<Staff>(janitor).unwrap().fatigue;
    port.run(10);
    let after = port.world().get::<Staff>(janitor).unwrap().fatigue;
    let per_tick = (start - after) / 10.0;
    assert!(
        (per_tick - tuning::BREAK_RECOVERY * tuning::STAFF_ROOM_SEAT_RECOVERY).abs() < 0.01,
        "{per_tick}"
    );
}

#[test]
fn a_peon_under_a_wide_hull_finds_its_way_out() {
    let mut port = Port::new();
    let cabinet = port.place("drink_cabinet", 70, 50, 0);
    port.stock_all();
    let customer = port.passenger(needs(|n| n.thirst = 90));
    // A hull 31 tiles across docks over where they stand.
    port.app
        .world_mut()
        .get_mut::<PeonMotion>(customer)
        .unwrap()
        .pos = Vec3::new(40.5, 0.0, 40.5);
    let tiles: Vec<TilePos> = (25..=55)
        .flat_map(|z| (25..=55).map(move |x| TilePos::new(x, z, 0)))
        .collect();
    let hull = port.app.world_mut().spawn_empty().id();
    port.app
        .world_mut()
        .resource_mut::<nav::NavBlockers>()
        .set(hull, tiles);
    port.app.update();
    assert!(
        !port
            .world()
            .resource::<NavGrid>()
            .is_walkable(TilePos::new(40, 40, 0))
    );
    port.run_until(1500, "a drink", |port| !port.sold.is_empty());
    assert_eq!(port.sold[0].object, cabinet);
}

#[test]
fn research_speeds_staff_walking_and_work() {
    let walk = |factor: f32| {
        let mut port = Port::new();
        port.app.world_mut().insert_resource(Modifiers {
            factors: [
                (Factor::StaffWalkSpeed, factor),
                (Factor::StaffWorkSpeed, factor),
            ]
            .into(),
            ..default()
        });
        let janitor = port.hire(StaffRole::Janitor);
        let job = port
            .app
            .world_mut()
            .resource_mut::<JobBoard>()
            .post(protocol::jobs::JobSpec {
                kind: protocol::jobs::JobKind::CleanTile,
                tile: TilePos::new(60, 60, 0),
                object: None,
                work: 40,
                priority: 1,
            });
        let mut speed = 0.0f32;
        port.run_until(3000, "walking", |port| {
            let motion = *port.world().get::<PeonMotion>(janitor).unwrap();
            if motion.moving {
                speed = motion.speed;
            }
            matches!(port.task(janitor), Some(Task::Work { .. }))
        });
        let mut worked = 0;
        port.run_until(200, "the job done", |port| {
            worked += 1;
            port.world().resource::<JobBoard>().state(job) == Some(protocol::jobs::JobState::Done)
        });
        let base = port.brain(janitor).speed;
        (speed / base, worked)
    };
    let (plain_speed, plain_work) = walk(1.0);
    let (fast_speed, fast_work) = walk(2.0);
    assert!((plain_speed - 1.0).abs() < 1e-4, "{plain_speed}");
    assert!((fast_speed - 2.0).abs() < 1e-4, "{fast_speed}");
    assert!((39..=41).contains(&plain_work), "{plain_work}");
    assert!((19..=21).contains(&fast_work), "{fast_work}");
    // Half speed: whole ticks of work every other tick.
    let (_, slow_work) = walk(0.5);
    assert!((79..=81).contains(&slow_work), "{slow_work}");
}

#[test]
fn passengers_needs_grow_ashore_and_they_go_home_when_called() {
    let mut port = Port::new();
    concourse(&mut port);
    let passenger = port.passenger(Needs::default());
    port.app
        .world_mut()
        .get_mut::<Brain>(passenger)
        .unwrap()
        .growth = needs::growth_per_tick(
        &protocol::peons::NeedGrowth {
            thirst: 30.0,
            hunger: 30.0,
            toilet: 30.0,
            rest: 30.0,
            fun: 30.0,
            shopping: 30.0,
        },
        needs::Visitor::Passenger,
    );
    port.run(300);
    let grown = port.status_of(passenger).needs;
    for need in Need::ALL {
        assert!((50..=70).contains(&grown.get(need)), "{need:?}: {grown:?}");
    }
    // The ship calls and they board, with a word to the ship.
    #[derive(Resource, Default)]
    struct Aboard(Vec<(Entity, Entity)>);
    port.app.init_resource::<Aboard>();
    port.app
        .add_observer(|b: On<PassengerBoarded>, mut aboard: ResMut<Aboard>| {
            aboard.0.push((b.ship, b.peon));
        });
    port.send_home(passenger);
    port.run_until(800, "aboard", |port| port.gone(passenger));
    assert_eq!(
        port.world().resource::<Aboard>().0,
        [(port.ship, passenger)]
    );
    assert_eq!(port.life().stats.boarded, 1);
}

#[test]
fn with_a_clerk_the_diners_cook_stays_at_the_grill() {
    let mut port = Port::new();
    concourse(&mut port);
    let (room, grill) = diner(&mut port);
    let cook = cook_at(&mut port, grill);
    let counter = port
        .world()
        .resource::<Rooms>()
        .objects_tagged(room, "counter")[0];
    let clerk = clerk_in(&mut port, room, counter);
    let customers: Vec<Entity> = (0..3)
        .map(|_| port.passenger(needs(|n| n.hunger = 90)))
        .collect();
    port.run_until(3000, "three meals", |port| {
        assert!(
            !matches!(
                port.task(cook),
                Some(
                    Task::GoPost {
                        station: Station::Counter,
                        ..
                    } | Task::Serve {
                        station: Station::Counter,
                        ..
                    }
                )
            ),
            "the cook keeps to the grill"
        );
        if let Some(server) = port.life().counters.get(&counter) {
            assert_eq!(server.staff, clerk);
        }
        port.life().stats.meals_eaten_seated == 3
    });
    for peon in customers {
        assert!(port.status_of(peon).needs.hunger < 45);
    }
}

/// The shelf or rack each shopper browsed last, by buyer.
fn browsed_by(port: &Port, peons: &[Entity], seen: &mut HashMap<Entity, Entity>) {
    for &peon in peons {
        if let Some(Task::Visit {
            stage: visit::Stage::Browse { shelf, .. },
            ..
        }) = port.task(peon)
        {
            seen.insert(peon, shelf);
        }
    }
}

/// Every shelf and rack in a shop sells, and a shopper buys from the one
/// they looked over. (A shop used to sell only from whichever of its
/// shelves came first, and the rest never sold.)
#[test]
fn every_shelf_and_rack_in_a_shop_sells() {
    let mut port = Port::new();
    concourse(&mut port);
    let (_, counter) = shop(&mut port);
    clerk_at(&mut port, counter);
    port.run(10);
    let index = port.world().resource::<ObjectIndex>();
    let shelves: Vec<Entity> = [(30, 14), (33, 14), (30, 16)]
        .iter()
        .map(|&(x, z)| index.top_at(TilePos::new(x, z, 0)).unwrap())
        .collect();
    let mut shoppers = Vec::new();
    let mut seen = HashMap::new();
    for _ in 0..4 {
        // One purchase each sees to it.
        shoppers.extend(port.group(3, needs(|n| n.shopping = 80)));
        for _ in 0..300 {
            port.tick();
            browsed_by(&port, &shoppers, &mut seen);
        }
    }
    port.run_until(4000, "every shopper served", |port| {
        browsed_by(port, &shoppers, &mut seen);
        port.sold.len() >= shoppers.len()
            || shoppers
                .iter()
                .all(|&p| port.gone(p) || port.status_of(p).needs.shopping < 45)
    });
    for &shelf in &shelves {
        let sales = port.sold.iter().filter(|s| s.object == shelf).count();
        assert!(sales > 0, "{shelf:?} sold nothing: {:?}", port.sold);
    }
    for sale in &port.sold {
        let buyer = sale.buyer.expect("a shopper");
        assert_eq!(
            seen.get(&buyer),
            Some(&sale.object),
            "bought from the shelf they looked over"
        );
    }
}

/// One room of `kind` at x 10..=16, z 12..=19, open to the south, holding
/// `objects` (def, x, z) and anything else the type requires that sells
/// nothing (a counter, tables), staffed, and stocked.
fn room_with(port: &mut Port, kind: &str, objects: &[(&str, i32, i32)]) -> RoomId {
    let room = port.bay(kind, rect(10, 12, 16, 19), &[Side::South], None);
    for &(def, x, z) in objects {
        port.place(def, x, z, 0);
    }
    let has = |tag: &str| {
        objects.iter().any(|(def, ..)| {
            port.world()
                .resource::<GameData>()
                .object(def)
                .is_some_and(|d| d.has_tag(tag))
        })
    };
    if !has(tuning::TAG_COUNTER) {
        port.place("service_counter", 13, 16, 0);
    }
    if kind == "diner" {
        port.place("table_set", 15, 12, 0);
        port.place("table_set", 15, 16, 0);
    }
    port.stock_all();
    let role = if kind == "diner" {
        StaffRole::Cook
    } else {
        StaffRole::Clerk
    };
    port.hire(role);
    port.run_until(800, "the room working", |port| port.working(room));
    port.run(20);
    room
}

/// Every object that stocks goods for customers sells when it is the only
/// one of its kind in a room it suits; cabinets, shelves and racks sell
/// loose on the apron too. Cookers sell only in a diner, and fuel only
/// through a pump.
#[test]
fn every_stocked_object_sells_on_its_own() {
    let data = Port::new().world().resource::<GameData>().clone();
    let need_for = |object: &str| -> Option<(Need, &'static str)> {
        let def = data.object(object)?;
        let kind = data.good(&def.stocks.first()?.good)?.kind;
        match kind {
            GoodKind::Drink => Some((Need::Thirst, "snack_bar")),
            GoodKind::Food => Some((Need::Hunger, "snack_bar")),
            GoodKind::Meal => Some((Need::Hunger, "diner")),
            GoodKind::Retail => Some((Need::Shopping, "shop")),
            GoodKind::Fuel => None,
        }
    };
    let stocked: Vec<String> = data
        .objects
        .iter()
        .filter(|def| !def.stocks.is_empty())
        .map(|def| def.id.clone())
        .collect();
    assert!(stocked.len() >= 6, "{stocked:?}");
    for object in &stocked {
        let Some((need, kind)) = need_for(object) else {
            continue;
        };
        // In a room: two of it in a shop, which wants two shelves.
        let mut port = Port::new();
        concourse(&mut port);
        let objects: Vec<(&str, i32, i32)> = if kind == "shop" {
            vec![(object, 10, 12), (object, 10, 14)]
        } else {
            vec![(object, 10, 13)]
        };
        room_with(&mut port, kind, &objects);
        let mut wanting = Needs::default();
        wanting.set(need, 95);
        port.group(2, wanting);
        port.run_until(2500, "a sale", |port| !port.sold.is_empty());
        let placed = port
            .world()
            .resource::<ObjectIndex>()
            .get(port.sold[0].object)
            .unwrap()
            .def
            .clone();
        assert_eq!(&placed, object, "{object} sold in a {kind}");

        // Loose on the apron: everything but a cooker.
        if data
            .good(&data.object(object).unwrap().stocks[0].good)
            .unwrap()
            .kind
            == GoodKind::Meal
        {
            continue;
        }
        let mut port = Port::new();
        concourse(&mut port);
        let loose = port.place(object, 30, 27, 2);
        port.stock_all();
        port.group(2, wanting);
        port.run_until(1500, "a loose sale", |port| !port.sold.is_empty());
        assert_eq!(port.sold[0].object, loose, "{object} sold loose");
    }
}

/// The stock of `object`'s first slot holding `good`.
fn units_of(port: &Port, object: Entity, good: &str) -> u32 {
    port.world()
        .get::<Stock>(object)
        .and_then(|stock| stock.slot(good).map(|slot| slot.units))
        .unwrap_or(0)
}

/// A customer who paid for a meal and left before it reached them gets
/// their money back. A meal the cook had not started goes back on the
/// grill's stock; one already cooking is wasted, and booked as spoilage.
#[test]
fn a_meal_paid_for_and_never_eaten_is_refunded() {
    for started in [false, true] {
        let mut port = Port::new();
        concourse(&mut port);
        let (room, grill) = diner(&mut port);
        cook_at(&mut port, grill);
        let wallet = port.world().resource::<Wallet>().balance;
        let customer = port.passenger(needs(|n| n.hunger = 90));
        port.run_until(1500, "a meal ordered", |port| !port.sold.is_empty());
        let good = port.sold[0].good.clone();
        let paid = port.world().resource::<Wallet>().balance - wallet;
        assert!(paid > Money::ZERO);
        let left = units_of(&port, grill, &good);
        if started {
            port.run_until(600, "the cook at work on it", |port| {
                port.life()
                    .kitchens
                    .values()
                    .flatten()
                    .any(|order| order.started())
            });
        } else {
            assert!(
                port.life()
                    .kitchens
                    .values()
                    .flatten()
                    .all(|order| !order.started()),
                "not yet started"
            );
        }
        // Called back to the ship before it comes.
        port.send_home(customer);
        let ship = port.ship;
        port.app.world_mut().trigger(RecallCrew { ship });
        port.run(3);
        let stats = port.life().stats.clone();
        assert_eq!(stats.meals_abandoned, 1, "started {started}");
        assert_eq!(
            port.world().resource::<Wallet>().balance,
            wallet,
            "refunded in full"
        );
        let ledger = port.world().resource::<Ledger>().clone();
        let totals = ledger.all_time.good(&good).unwrap().clone();
        assert_eq!((totals.units_sold, totals.refunded), (0, 1));
        assert_eq!(totals.revenue, Money::ZERO);
        assert_eq!(totals.cost, Money::ZERO);
        if started {
            assert_eq!(stats.meals_wasted, 1);
            assert_eq!(totals.spoiled, 1);
            assert!(totals.spoilage > Money::ZERO, "the food was wasted");
            assert_eq!(units_of(&port, grill, &good), left, "not back on the grill");
        } else {
            assert_eq!(stats.meals_wasted, 0);
            assert_eq!(totals.spoilage, Money::ZERO);
            assert_eq!(units_of(&port, grill, &good), left + 1, "back on the grill");
        }
        assert!(port.life().kitchens.is_empty());
        // The diner's own books take it back too, after the tick's books.
        port.run(2);
        let entity = port.world().resource::<Rooms>().entity(room).unwrap();
        let books = port
            .world()
            .get::<protocol::economy::RoomLedger>(entity)
            .unwrap()
            .all_time
            .clone();
        assert_eq!((books.revenue, books.units_sold), (Money::ZERO, 0));
        assert_eq!(books.spoilage > Money::ZERO, started);
    }
}

// ---------------------------------------------------------------------------
// Back kitchens

/// A diner at x 20..=26, z 12..=19, open to the south and north, with a
/// counter and two tables but no cooker; behind it, a back kitchen at x
/// 20..=24, z 8..=11, open to the diner: a deep fryer, a prep counter and a
/// cold store. Returns the diner, the kitchen, the fryer and the counter.
fn diner_with_kitchen(port: &mut Port) -> (RoomId, RoomId, Entity, Entity) {
    let diner = port.bay(
        "diner",
        rect(20, 12, 26, 19),
        &[Side::South, Side::North],
        None,
    );
    let counter = port.place("service_counter", 20, 16, 0);
    port.place("table_set", 23, 13, 0);
    port.place("table_set", 23, 17, 0);
    let kitchen = port.bay("kitchen", rect(20, 8, 24, 11), &[Side::South], None);
    // In the middle of the floor, so the cook can reach it from either side.
    let fryer = port.place("deep_fryer", 21, 9, 0);
    port.place("prep_counter", 23, 9, 0);
    port.place("cold_store", 23, 11, 0);
    port.stock_all();
    (diner, kitchen, fryer, counter)
}

fn ledger_of(port: &Port, room: RoomId) -> protocol::economy::RoomPeriod {
    let entity = port.world().resource::<Rooms>().entity(room).unwrap();
    port.world()
        .get::<protocol::economy::RoomLedger>(entity)
        .unwrap()
        .all_time
        .clone()
}

#[test]
fn a_back_kitchen_cooks_for_the_diner_next_door() {
    let mut port = Port::new();
    concourse(&mut port);
    let (diner, kitchen, fryer, counter) = diner_with_kitchen(&mut port);
    assert!(!port.working(diner), "the kitchen has no cook yet");
    // The new cook goes to the kitchen, not the diner.
    let cook = cook_at(&mut port, fryer);
    assert_eq!(port.member(cook).room, Some(kitchen));
    port.run(10);
    assert!(port.working(kitchen), "{:?}", port.status(kitchen));
    assert!(port.working(diner), "{:?}", port.status(diner));

    // No clerk: the kitchen's cook comes through to take orders.
    let hungry: Vec<Entity> = (0..3)
        .map(|_| port.passenger(needs(|n| n.hunger = 90)))
        .collect();
    let mut cook_served = false;
    port.run_until(4000, "all three fed", |port| {
        cook_served |= port
            .life()
            .counters
            .get(&counter)
            .is_some_and(|s| s.staff == cook && s.role == StaffRole::Cook);
        port.life().stats.meals_eaten_seated == 3
    });
    assert!(cook_served, "the cook came through to the diner's counter");
    let stats = port.life().stats.clone();
    assert_eq!(
        (stats.meals_ordered, stats.meals_cooked, stats.meals_served),
        (3, 3, 3)
    );
    for sale in &port.sold {
        assert_eq!(sale.object, fryer, "meals come out of the kitchen");
    }
    for &peon in &hungry {
        assert!(port.status_of(peon).needs.hunger < 45);
    }
    // The diner takes the money; the kitchen sold nothing itself.
    port.run(2);
    let books = ledger_of(&port, diner);
    assert_eq!(books.units_sold, 3);
    assert!(books.revenue > Money::ZERO);
    assert_eq!(ledger_of(&port, kitchen).units_sold, 0);
    port.recall_all(800);
    assert!(port.life().kitchens.is_empty());
}

#[test]
fn with_a_clerk_in_the_diner_the_kitchens_cook_stays_at_the_fryer() {
    let mut port = Port::new();
    concourse(&mut port);
    let (diner, _, fryer, counter) = diner_with_kitchen(&mut port);
    let cook = cook_at(&mut port, fryer);
    let clerk = clerk_in(&mut port, diner, counter);
    let customers: Vec<Entity> = (0..3)
        .map(|_| port.passenger(needs(|n| n.hunger = 90)))
        .collect();
    port.run_until(3000, "three meals", |port| {
        assert!(
            matches!(
                port.task(cook),
                Some(Task::GoPost {
                    station: Station::Kitchen,
                    ..
                } | Task::Serve {
                    station: Station::Kitchen,
                    ..
                } | Task::Think)
            ),
            "the cook keeps to the kitchen: {:?}",
            port.task(cook)
        );
        if let Some(server) = port.life().counters.get(&counter) {
            assert_eq!(server.staff, clerk);
        }
        port.life().stats.meals_eaten_seated == 3
    });
    for peon in customers {
        assert!(port.status_of(peon).needs.hunger < 45);
    }
}

#[test]
fn a_kitchen_without_a_cook_turns_the_diners_customers_away() {
    let mut port = Port::new();
    concourse(&mut port);
    let (diner, kitchen, _, _) = diner_with_kitchen(&mut port);
    port.run(20);
    assert_eq!(
        port.status(diner).problems,
        [protocol::rooms::RoomProblem::KitchenNotWorking]
    );
    assert!(!port.working(kitchen));
    let peon = port.passenger(needs(|n| n.hunger = 90));
    port.run(300);
    assert_eq!(port.life().stats.meals_ordered, 0);
    assert_ne!(
        port.task(peon).and_then(|t| match t {
            Task::Visit { room, .. } => Some(room),
            _ => None,
        }),
        Some(diner),
        "a diner that is not working takes nobody"
    );
}

#[test]
fn waiting_shoppers_can_change_to_a_newly_opened_cabinet() {
    let mut port = Port::new();
    concourse(&mut port);
    let original = port.place("drink_cabinet", 36, 20, 0);
    port.stock_all();
    for _ in 0..12 { port.passenger(needs(|n| n.thirst = 95)); }
    port.run_until(700, "long line at the only cabinet", |p| p.claims().line_len(original) >= 6);
    let queued = port.claims().queues[&original].clone();
    let other = port.place("drink_cabinet", 38, 20, 0);
    port.stock_all();
    port.run_until(400, "waiting patron switched cabinets", |p| queued.iter().any(|e|
        p.claims().place(other, *e).is_some() && p.claims().place(original, *e).is_none()
    ));
}

#[test]
fn patrons_already_waiting_outside_can_switch_to_a_second_restroom() {
    let mut port = Port::new();
    concourse(&mut port);
    let (first, _, _) = restroom(&mut port);
    let first_line = port.world().resource::<Rooms>().get(first).unwrap().entity();
    for _ in 0..8 { port.passenger(needs(|n| n.toilet = 95)); }
    port.run_until(700, "a restroom queue", |p| p.claims().line_len(first_line) >= 6);
    let waiting = port.claims().queues[&first_line].clone();
    let door = Doorway { side: Side::South, offset: 1, width: 1 };
    let second = port.bay("restroom", rect(44, 16, 47, 19), &[], Some(door));
    port.place("toilet_stall", 44, 16, 0);
    port.place("sink_unit", 47, 17, 3);
    port.run_until(700, "a waiting patron changes restroom", |p|
        waiting.iter().any(|&e| matches!(p.task(e), Some(Task::Visit {room, ..}) if room == second)
            && p.claims().place(first_line, e).is_none()));
}

/// A tinker shed at x 40..=44, z 14..=18, open to the south, with two
/// Tinkering Benches along the back wall. Returns the room and the benches.
fn tinker_shed(port: &mut Port) -> (RoomId, Entity, Entity) {
    let room = port.bay("workshop", rect(40, 14, 44, 19), &[Side::South], None);
    let first = port.place("research_bench", 40, 14, 0);
    let second = port.place("research_bench", 43, 14, 0);
    (room, first, second)
}

/// The bench `researcher` is working, if any.
fn bench_of(port: &Port, researcher: Entity) -> Option<Entity> {
    match port.task(researcher) {
        Some(Task::Serve {
            post,
            station: Station::Bench,
            ..
        }) => Some(post),
        _ => None,
    }
}

#[test]
fn a_tinker_shed_needs_a_researcher_at_each_bench() {
    use protocol::rooms::{Operated, RoomProblem};

    let mut port = Port::new();
    concourse(&mut port);
    let (room, first, second) = tinker_shed(&mut port);
    port.run(10);
    assert_eq!(
        port.status(room).problems,
        [RoomProblem::NoStaff {
            role: "researcher".into(),
            have: 0,
            need: 2
        }],
        "one researcher per bench"
    );

    let one = port.hire(StaffRole::Researcher);
    port.run_until(600, "the researcher at a bench", |port| {
        bench_of(port, one).is_some()
    });
    port.run(10);
    assert_eq!(port.member(one).room, Some(room), "assigned automatically");
    assert_eq!(port.status_of(one).activity, Activity::Working);
    let worked = bench_of(&port, one).unwrap();
    let idle = if worked == first { second } else { first };
    assert!(port.world().get::<Operated>(worked).is_some());
    assert!(port.world().get::<Operated>(idle).is_none());
    assert_eq!(
        port.status(room).problems,
        [RoomProblem::NoStaff {
            role: "researcher".into(),
            have: 1,
            need: 2
        }]
    );

    let two = port.hire(StaffRole::Researcher);
    port.run_until(600, "the second researcher at the other bench", |port| {
        bench_of(port, two) == Some(idle)
    });
    port.run(10);
    assert_eq!(bench_of(&port, one), Some(worked), "the first stays put");
    assert!(port.world().get::<Operated>(idle).is_some());
    assert!(port.working(room), "{:?}", port.status(room));
}
