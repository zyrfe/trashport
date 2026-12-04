//! Peon tuning: every number a designer may want to change, in one place.
//! Per-species speeds and appetites live in `assets/data/species.ron`.
//!
//! Times are in simulation ticks, 10 per second of game time at 1x.

/// Seed of the peons' random source. Runs with the same seed repeat.
pub const SEED: u64 = 0x5045_4f4e_5300_0001;

/// Arrival needs vary this much either side of the species' typical value.
pub const NEED_SPREAD: u8 = 30;

/// A need at or above this sends a peon looking for something to fix it.
pub const NEED_THRESHOLD: u8 = 45;

/// How much buying one unit lowers its need. A customer who arrives
/// desperate (above `NEED_THRESHOLD + NEED_RELIEF`) buys a second.
pub const NEED_RELIEF: u8 = 50;

/// How many times a peon tries to satisfy one need before giving up on it.
pub const MAX_ATTEMPTS: u8 = 2;

/// How close to an object's `use` socket a peon joins its queue, in metres.
pub const QUEUE_DISTANCE: f32 = 1.6;

/// The longest a peon waits in a queue before giving up.
pub const QUEUE_PATIENCE_TICKS: u64 = 300;
/// Passengers on a layover have time to kill, and wait longer.
pub const PASSENGER_QUEUE_PATIENCE_TICKS: u64 = 450;

/// Time spent at an object paying.
pub const BUY_TICKS: u64 = 20;

/// Chance that a peon with time to spare rests on a bench or wanders.
pub const LEISURE_CHANCE: f64 = 0.6;

/// How long a rest on a bench lasts, at least and at most.
pub const REST_TICKS: (u64, u64) = (40, 90);

/// How far from where they stand a wandering peon strolls, in tiles.
pub const WANDER_RADIUS: i32 = 6;

/// How long a peon stands about after a stroll.
pub const LOITER_TICKS: (u64, u64) = (15, 40);

/// Pause after coming down the ramp before deciding what to do.
pub const ARRIVAL_PAUSE_TICKS: u64 = 5;

/// Time going up the ramp before a crew member is aboard.
pub const BOARD_TICKS: u64 = 10;

/// Recalled crew walk this much faster.
pub const HURRY_FACTOR: f32 = 1.4;

/// Thought bubbles last this long.
pub const THOUGHT_TICKS: u64 = 40;

/// The longest any one task may take before the peon thinks again. A
/// safety net so nobody is ever stuck.
pub const TASK_TIMEOUT_TICKS: u64 = 900;

/// How far to look for a walkable tile next to an unwalkable spot.
pub const NEAREST_WALKABLE_RADIUS: u32 = 3;

/// How far a peon standing somewhere unwalkable (under a ship that has just
/// docked over it) looks for a way out when nothing is within
/// [`NEAREST_WALKABLE_RADIUS`]. Large enough for any hull; the search stops
/// at the first ring holding a walkable tile, so it only costs this much
/// when someone is truly walled in.
pub const ESCAPE_RADIUS: u32 = 256;

/// Ground-layer objects (pads) raise the walking surface to their highest
/// socket, at most this much.
pub const MAX_SURFACE_HEIGHT: f32 = 0.5;

/// Given names for species that list none.
pub const FALLBACK_NAMES: &[&str] = &["Blorb", "Snib", "Quax", "Mumble", "Pib"];

/// Some peons get a title too, one in this many.
pub const EPITHET_ONE_IN: u32 = 3;

pub const EPITHETS: &[&str] = &[
    "the Damp",
    "the Unwashed",
    "of Sector 9",
    "the Lesser",
    "Junior",
    "the Sticky",
    "Who Smells",
    "the Third",
];

// ---------------------------------------------------------------------------
// Queues

/// Gap between peons standing in line, in metres.
pub const QUEUE_SPACING: f32 = 0.8;

/// Most places in a line. Anyone further back waits at the last one.
pub const QUEUE_SLOTS: usize = 10;

// ---------------------------------------------------------------------------
// Walking

/// Most walkers that may plan a new route in one tick after the map has
/// changed under them. The rest stand still for a tick or two.
pub const REPLANS_PER_TICK: u32 = 8;

// ---------------------------------------------------------------------------
// Surroundings

/// Grime at or above this on a tile a customer walks onto disgusts them.
/// [`protocol::grime::GRIME_GRIMY`] is 100, filthy is 170.
pub const DISGUST_GRIME: u8 = 120;

/// Litter at or above this on a tile disgusts too.
pub const DISGUST_LITTER: u8 = 3;

/// A pest nest within this many tiles disgusts customers walking by.
pub const NEST_DISGUST_RADIUS: i32 = 3;

/// Each time a customer is disgusted, the most they will pay falls by this
/// fraction of their tolerance...
pub const DISGUST_TOLERANCE_PENALTY: f64 = 0.08;

/// ...at most this many times.
pub const MAX_DISGUST: u8 = 3;

/// A disgusted customer is not disgusted again for this long.
pub const DISGUST_COOLDOWN_TICKS: u64 = 60;

/// Grime at or above this can make anyone slip.
pub const SLIP_GRIME: u8 = 170;

/// Chance of slipping on each such tile walked onto.
pub const SLIP_CHANCE: f64 = 0.08;

/// How long a slip stops someone.
pub const SLIP_TICKS: u64 = 15;

// ---------------------------------------------------------------------------
// Staff. Fees and wages are in `assets/data/staff.ron`.

/// Seed of the staff's random source, used for species and names.
pub const STAFF_SEED: u64 = 0x5354_4146_4600_0001;

/// How often an idle staff member asks the job board for work, if nothing
/// new has been posted meanwhile.
pub const LOOK_FOR_WORK_TICKS: u64 = 20;

/// Fatigue gained per tick of work, and per tick of walking on duty.
/// Fatigue runs 0 to 100.
pub const WORK_FATIGUE: f32 = 0.06;
pub const WALK_FATIGUE: f32 = 0.02;

/// At this fatigue staff finish the job in hand and take a break.
pub const BREAK_FATIGUE: f32 = 75.0;

/// A break lasts until fatigue is down to this.
pub const RESTED_FATIGUE: f32 = 10.0;

/// Fatigue lost per tick of break.
pub const BREAK_RECOVERY: f32 = 0.6;

/// Idle staff spread out this far apart in front of a locker, in metres.
pub const LOCKER_SPREAD: f32 = 0.7;

/// Idle staff closer than this to their waiting spot stay put.
pub const WAITING_SPOT_SLACK: f32 = 1.5;

/// Staff walk this many tiles in from the site edge when there is no locker.
pub const WALK_IN_TILES: i32 = 6;

// ---------------------------------------------------------------------------
// Needs. Per-species growth rates are in `assets/data/species.ron`.

/// Needs grow in steps every this many ticks, staggered across peons.
pub const NEED_GROWTH_INTERVAL: u64 = 30;

/// Ticks in a game hour, the unit of `NeedGrowth` rates.
pub const TICKS_PER_GAME_HOUR: f32 = 150.0;

/// Crew on a quick stop grow thirst, hunger and toilet at this fraction of
/// the species' rate, so they deal with what they arrived wanting and go...
pub const CREW_GROWTH: f32 = 0.25;
/// ...and their leisure needs (rest, fun, shopping) at this fraction.
pub const CREW_LEISURE_GROWTH: f32 = 0.1;

/// Crew arrive with toilet need up to this, and leisure needs up to
/// [`CREW_LEISURE_ARRIVAL`].
pub const CREW_TOILET_ARRIVAL: u8 = 30;
pub const CREW_LEISURE_ARRIVAL: u8 = 15;

/// A visitor due to start back for the ship within this long has no time
/// for a cooked meal (ordering, cooking, eating), and has a snack instead.
pub const MEAL_TIME_TICKS: u64 = 150;

/// Crew of a ship with a layover start back this long before it ends, as
/// its passengers do (`ships::tuning::PASSENGER_RETURN_TICKS`).
pub const CREW_RETURN_TICKS: u64 = 120;

/// Passengers have eaten and drunk aboard: they arrive this much less
/// thirsty and hungry than the species' typical crew member.
pub const PASSENGER_FED: u8 = 25;

/// Passengers arrive with each of these needs drawn from the range.
pub const PASSENGER_TOILET: (u8, u8) = (15, 70);
pub const PASSENGER_REST: (u8, u8) = (10, 60);
pub const PASSENGER_FUN: (u8, u8) = (20, 70);
pub const PASSENGER_SHOPPING: (u8, u8) = (30, 85);

/// Most peons that may plan a new task in one tick. The rest stand still a
/// tick or two, so a room closing on a crowd does not replan everyone at
/// once.
pub const THINKS_PER_TICK: u32 = 48;

/// Passengers step off the ramp one after another, this many ticks apart.
pub const PASSENGER_STEP_OFF_TICKS: u64 = 8;

/// A passenger with nothing it wants (every need below the threshold)
/// strolls about this many times in a row before heading back to the ship
/// early. One with a need it cannot see to strolls and tries again later.
pub const PASSENGER_IDLE_ROUNDS: u8 = 6;

/// Passengers on a long layover forget what they found wanting (sold out,
/// too dear, nobody serving) after this long, and try again.
pub const ATTEMPT_MEMORY_TICKS: u64 = 400;

/// A group member's choice of room is remembered this long, for the rest of
/// the group to follow.
pub const GROUP_MEMORY_TICKS: u64 = 300;

// ---------------------------------------------------------------------------
// Choosing a room

/// A room's score is its distance in metres, plus these. Lower is better.
/// Full: every place for the need is taken.
pub const FULL_ROOM_METRES: f32 = 25.0;
/// Busy: in proportion to the places taken.
pub const BUSY_ROOM_METRES: f32 = 10.0;
/// Quality: a room of quality 100 is this much "nearer" than one of 50, and
/// one of 0 this much farther.
pub const QUALITY_METRES: f32 = 8.0;
/// Where the group has just gone.
pub const GROUP_METRES: f32 = 12.0;
/// Customers do not join a counter's (or a restroom's) line this long; they
/// find something else to do and come back later.
pub const MAX_LINE: usize = 8;
/// Each customer already in line at a loose object counts as this far.
pub const LOOSE_LINE_METRES: f32 = 3.0;

// ---------------------------------------------------------------------------
// Visits

/// Looking over a shelf before buying.
pub const BROWSE_TICKS: (u64, u64) = (25, 50);
/// Taking an order at a counter, at work speed 1.
pub const ORDER_TICKS: f32 = 10.0;
/// A cook taking orders, with no clerk, takes this many times as long.
pub const COOK_ORDER_SLOWDOWN: f32 = 1.5;
/// Cooking one meal at the grill, at work speed 1. A cooker takes
/// [`MEALS_PER_BATCH`] meals at once, so a busy grill turns out that many
/// in this time.
pub const COOK_TICKS: f32 = 60.0;
/// Meals one cook at one cooker works on at once: patties side by side on
/// the grill.
pub const MEALS_PER_BATCH: usize = 4;
/// A diner turns hungry customers away while this many batches a cook on
/// duty are already on order: the pass is hopeless, and they find
/// something else rather than wait.
pub const KITCHEN_BACKLOG_BATCHES: usize = 3;
/// How long a customer at the counter waits for someone to serve them when
/// nobody is on duty in the room. With staff on duty but busy (a cook at
/// the grill), they wait [`QUEUE_PATIENCE_TICKS`].
pub const STAFF_PATIENCE_TICKS: u64 = 120;
/// How long a seated customer waits for a meal before giving up.
pub const MEAL_PATIENCE_TICKS: u64 = 600;
/// Eating a meal.
pub const EAT_TICKS: (u64, u64) = (80, 140);
/// How much a meal lowers hunger. More than a snack's [`NEED_RELIEF`].
pub const MEAL_RELIEF: u8 = 80;
/// Eating or drinking a snack bought at a counter, if there is a seat.
pub const SNACK_TICKS: (u64, u64) = (30, 60);
/// Resting on a lounge seat.
pub const LOUNGE_REST_TICKS: (u64, u64) = (100, 200);
/// Rest need lost per tick sat in a lounge.
pub const LOUNGE_REST_RELIEF: f32 = 0.8;
/// In a toilet stall.
pub const TOILET_TICKS: (u64, u64) = (40, 70);
/// At a sink.
pub const SINK_TICKS: (u64, u64) = (15, 25);
/// At an arcade cabinet or jukebox.
pub const PLAY_TICKS: (u64, u64) = (60, 120);
/// Fun need lost by a go on something fun.
pub const FUN_RELIEF: u8 = 70;
/// How long someone waits in line for a free toilet before giving up.
pub const TOILET_PATIENCE_TICKS: u64 = 400;
/// How long someone waits for a free sink before skipping it.
pub const SINK_PATIENCE_TICKS: u64 = 60;
/// A meal in a room at least this good is a great meal.
pub const GREAT_MEAL_QUALITY: u8 = 60;
/// Object tags the visit logic reads, as in `objects.ron`.
pub const TAG_COUNTER: &str = "counter";
pub const TAG_COOKER: &str = "cooker";
pub const TAG_SHELF: &str = "shelf";
pub const TAG_SEAT: &str = "seat";
pub const TAG_TOILET: &str = "toilet";
pub const TAG_SINK: &str = "sink";
pub const TAG_FUN: &str = "fun";

// ---------------------------------------------------------------------------
// Satisfaction. Visitors arrive at `SATISFACTION_START` of 100; each
// feeling moves it by its points, in `crate::needs::Feeling::points`.

pub const SATISFACTION_START: f32 = 60.0;
/// Served within this long of joining a line.
pub const QUICK_SERVICE_TICKS: u64 = 60;
/// A wait in line longer than this is a long wait.
pub const LONG_WAIT_TICKS: u64 = 180;
/// A room at least this good leaves a good impression; below
/// [`SHABBY_ROOM_QUALITY`] a bad one.
pub const NICE_ROOM_QUALITY: u8 = 65;
pub const SHABBY_ROOM_QUALITY: u8 = 35;

// ---------------------------------------------------------------------------
// Room staff

/// Room staff with no room look for one this often.
pub const ASSIGN_INTERVAL_TICKS: u64 = 10;
/// Fatigue per tick at a post while serving or cooking, and while waiting
/// there with nobody to serve.
pub const SERVE_FATIGUE: f32 = 0.05;
pub const IDLE_POST_FATIGUE: f32 = 0.015;
/// A cook who came to the counter goes back to the grill after this long
/// with nobody to serve.
pub const COOK_COUNTER_LINGER_TICKS: u64 = 30;
/// A cook with no clerk takes orders at the counter while fewer than this
/// many are waiting to be cooked, and cooks once this many are: a grill's
/// worth.
pub const COOK_MAX_PENDING: usize = MEALS_PER_BATCH;
/// Cooks in a back kitchen work faster the better it is: this much more
/// per point of quality above the base (rooms::status::QUALITY_BASE), and
/// slower below it. Fridges, prep counters and a dishwasher (rooms.ron), a
/// clean floor and research all count; a fully kitted, clean kitchen cooks
/// about half as fast again.
pub const KITCHEN_SPEED_PER_POINT: f32 = 0.01;
/// The slowest and fastest a back kitchen's quality makes its cooks.
pub const KITCHEN_SPEED_RANGE: (f32, f32) = (0.8, 1.6);

/// The furthest a tired staff member walks for a break, in metres, straight
/// line: to a staff room, a bench or their locker. Further than that they
/// take it where they are.
pub const BREAK_WALK_METRES: f32 = 40.0;

/// Breaks recover this many times faster on a staff room seat, and standing
/// in a staff room, than the [`BREAK_RECOVERY`] of a bench or locker.
pub const STAFF_ROOM_SEAT_RECOVERY: f32 = 3.0;
pub const STAFF_ROOM_RECOVERY: f32 = 2.0;
