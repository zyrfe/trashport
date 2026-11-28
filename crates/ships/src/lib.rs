//! Ship traffic: arrivals, landing, docking, fuelling and departure.
//!
//! Shared types live in `protocol::ships`; this crate registers them and
//! owns the rules. Everything here runs on the server only, in
//! [`ShipsSystems`] on the fixed tick.
//!
//! # A visit
//!
//! 1. **Arrival.** While at least one landing pad exists and the sign says
//!    open (`PortSettings::open`), a ship wants to land every
//!    [`arrival_interval`] ticks (the first [`tuning::FIRST_ARRIVAL_TICKS`]
//!    after a pad appears or the port opens): random around
//!    [`tuning::BASE_ARRIVAL_TICKS`], stretched by the [`landing_fee_factor`]
//!    and divided by the port's `protocol::profile::PortProfile::traffic_multiplier`
//!    (class, appeal, reputation and research, worked out by the profile
//!    crate; cleanliness reaches traffic through reputation there, and only
//!    there). The class is picked by `frequency` among the classes whose
//!    `min_tier` the port's `traffic_tier` reaches. With no profile the port
//!    counts as tier 1 at multiplier 1.
//!
//!    It takes the first free pad. If every pad is taken it **circles**
//!    ([`Holding`], [`Traffic::circling`]) for up to
//!    [`tuning::HOLD_TICKS`] and lands on the first pad to come free
//!    ([`Traffic::held`]); no other ship is due while it circles, so a busy
//!    port holds the next arrival back instead of turning ships away. Only a
//!    ship that circles the whole time gives up and goes elsewhere
//!    ([`Traffic::turned_away`]), a sign the port is over capacity.
//! 2. **Inbound**, then **Landing**: a few seconds each. The pad is reserved
//!    in [`PadBookings`] from now until the ship has left, and cannot be
//!    bulldozed meanwhile.
//! 3. **Docked**: the landing fee is charged, the tiles under the hull are
//!    closed to walkers ([`hull_tiles`], through `nav::NavBlockers`), the
//!    crew come down the ramp one after another (as peons, through
//!    `peons::SpawnCrew`), then the passengers in groups of up to
//!    [`tuning::PASSENGER_GROUP_MAX`] (`peons::SpawnPassengers`), told to
//!    start back [`tuning::PASSENGER_RETURN_TICKS`] before the layover ends,
//!    and fuelling starts if a working pump reaches the pad's `fuel` socket
//!    ([`tuning::PUMP_REACH`]) and a tank has fuel at a price within the
//!    captain's limit. Fuel flows at [`tuning::FUEL_LITRES_PER_TICK`] times
//!    research's `FuelFlowRate` from the cheapest tank with fuel, and every
//!    tick of it raises `protocol::economy::Sold` against the pump. A pump
//!    carrying `protocol::wear::OutOfOrder` pumps nothing; a ship whose only
//!    pumps are broken waits [`tuning::BROKEN_PUMP_PATIENCE_TICKS`] for a
//!    repair before giving up on fuel.
//! 4. The ship leaves when fuelling has finished or cannot happen, its
//!    layover (if it has one) is over, and all crew and passengers are
//!    aboard. It calls everyone back at the end of its layover; with none,
//!    [`tuning::FUELLED_RECALL_TICKS`] after fuelling ends ([`fuelled`]),
//!    and never later than [`tuning::MAX_STAY_TICKS`] after docking. Pad
//!    turnover is income. [`tuning::RECALL_GRACE_TICKS`] after the recall it
//!    leaves regardless; anyone still ashore is left behind and removed. See
//!    [`dock_action`].
//!
//! Ships are handled in the order they came ([`Visit::serial`]), never by
//! entity id, and passenger classes come more often to an appealing port
//! ([`passenger_draw`]).
//! 5. **Departing**: the hull tiles open again, the ship lifts off for a few
//!    seconds, then it is despawned and the pad is free.
//!
//! Tuning values are in [`tuning`].

mod save;
pub mod tuning;

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{BuildChange, BuildRequest, ObjectIndex, ObjectKey};
use content::{ModelMetas, Pose};
use economy::{EconomySystems, SaleAt, Till};
use nav::NavBlockers;
use net::is_server;
use peons::{
    CrewBoarded, PassengerBoarded, PeonsSystems, RecallCrew, ShipLeaving, SpawnCrew,
    SpawnPassengers,
};
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::{LEVEL_HEIGHT, Level, TilePos};
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{GoodKind, Money, PortSettings, Stock};
use protocol::model::ModelBounds;
use protocol::profile::PortProfile;
use protocol::research::{Factor, Modifiers};
use protocol::ships::{Ship, ShipDef, ShipMood, ShipPhase, Traffic};
use protocol::wear::OutOfOrder;

pub struct ShipsPlugin;

/// The ships' systems in [`clock::SimSet::Main`]: after the economy, before peons.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShipsSystems;

impl Plugin for ShipsPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::ShipsSection>(app);
        app.replicate::<Ship>()
            .replicate_resource::<Traffic>()
            .init_resource::<ShipRng>()
            .init_resource::<PadBookings>()
            .init_resource::<Holding>()
            .init_resource::<ShipSerials>()
            .add_observer(protect_busy_pads)
            .add_observer(crew_boarded)
            .add_observer(passenger_boarded)
            .add_systems(Startup, start_traffic.run_if(is_server))
            .configure_sets(
                FixedUpdate,
                ShipsSystems
                    .in_set(clock::SimStep::Trade)
                    .after(EconomySystems)
                    .before(PeonsSystems),
            )
            .add_systems(
                FixedUpdate,
                (schedule_arrivals, fuel_ships, advance_ships)
                    .chain()
                    .in_set(ShipsSystems),
            );
    }
}

fn start_traffic(mut commands: Commands) {
    commands.spawn((Traffic::default(), Replicated));
}

/// The ships' random source. Seeded, so runs repeat.
#[derive(Resource)]
pub struct ShipRng(pub fastrand::Rng);

impl Default for ShipRng {
    fn default() -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED))
    }
}

impl ShipRng {
    /// The source seeded with `seed` mixed into the usual one, for runs of
    /// the same game with different luck.
    pub fn with_seed(seed: u64) -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED ^ seed))
    }
}

/// Which ship holds each landing pad, from inbound until it has left.
/// Server only.
#[derive(Resource, Default, Debug)]
pub struct PadBookings(pub HashMap<Entity, Entity>);

impl PadBookings {
    pub fn is_booked(&self, pad: Entity) -> bool {
        self.0.contains_key(&pad)
    }
}

/// A ship that found every pad taken and is circling. Server only.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Circling {
    /// Its class, by id in `ships.ron`.
    pub def: String,
    /// The tick it started circling.
    pub since: u64,
}

/// The ship circling the port, if one is. While it circles no other ship
/// is due. Server only.
#[derive(Resource, Default, Debug)]
pub struct Holding(pub Option<Circling>);

/// What decides how many ships come and which: the port's traffic tier and
/// multiplier from the profile, and research's landing-fee tolerance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrafficRates {
    /// `PortProfile::traffic_tier`: classes with a higher `min_tier` stay
    /// away.
    pub tier: u8,
    /// `PortProfile::traffic_multiplier`: above 1, ships come more often.
    pub multiplier: f64,
    /// Research's `Factor::LandingFeeTolerance`: above 1, the same fee
    /// scares fewer ships away.
    pub fee_tolerance: f64,
    /// `PortProfile::appeal`: passenger ships favour an appealing port.
    pub appeal: f64,
}

impl Default for TrafficRates {
    fn default() -> Self {
        Self {
            tier: 1,
            multiplier: 1.0,
            fee_tolerance: 1.0,
            appeal: 0.0,
        }
    }
}

impl TrafficRates {
    /// The rates for a port with this profile and research. A missing
    /// profile is tier 1 at multiplier 1.
    pub fn of(profile: Option<&PortProfile>, modifiers: Option<&Modifiers>) -> Self {
        let multiplier = profile.map_or(1.0, |p| p.traffic_multiplier as f64);
        Self {
            tier: profile.map_or(1, |p| p.traffic_tier.max(1)),
            multiplier: if multiplier.is_finite() && multiplier > 0.0 {
                multiplier
            } else {
                1.0
            },
            fee_tolerance: modifiers.map_or(1.0, |m| m.get(Factor::LandingFeeTolerance) as f64),
            appeal: profile.map_or(0.0, |p| p.appeal.max(0.0) as f64),
        }
    }
}

/// The server's side of a visit. Not replicated.
#[derive(Component, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Visit {
    /// The most the captain pays per litre.
    pub fuel_limit: Money,
    /// Crew still aboard who have yet to come ashore.
    pub crew_aboard: u8,
    /// Tick the next crew member comes down the ramp.
    pub next_crew: u64,
    /// Passengers still aboard who have yet to come ashore.
    pub passengers_aboard: u8,
    /// Tick the next group of passengers comes down the ramp.
    pub next_passengers: u64,
    pub docked_at: u64,
    /// Tick the captain recalls the crew.
    pub recall_at: u64,
    /// Tick the ship leaves regardless.
    pub leave_by: u64,
    /// Fuel is flowing, or about to.
    pub fuelling: bool,
    /// Where the crew come ashore and board.
    pub ramp: Pose,
    /// Since when every pump in reach has been out of order, if it is.
    pub pump_broken_since: Option<u64>,
    /// How long it plans to stay docked: [`ShipDef::layover_ticks`]. 0 for a
    /// refuelling stop.
    pub layover: u64,
    /// The tick the layover ends; the ship does not leave before.
    pub layover_until: u64,
    /// Fractions of a litre pumped and not yet sold, carried from tick to
    /// tick so research's flow rate works out on average.
    pub fuel_carry: f32,
    /// The tick fuelling ended, or that the ship found it wanted none.
    pub fuelled_at: Option<u64>,
    /// The ship's place in the order ships came in, from [`ShipSerials`].
    /// Ships are handled in this order each tick, not by entity, so runs
    /// repeat whatever else was spawned.
    pub serial: u64,
}

/// Counts the ships sent in, to number each [`Visit::serial`]. Server only.
#[derive(Resource, Default, Debug)]
pub struct ShipSerials(pub u64);

// ---------------------------------------------------------------------------
// Rules

/// How much the landing fee stretches the gap between ships:
/// `exp(fee / (LANDING_FEE_SCALE * fee_tolerance))`. 1 when landing is
/// free. `fee_tolerance` is research's `Factor::LandingFeeTolerance`.
pub fn landing_fee_factor(fee: Money, fee_tolerance: f64) -> f64 {
    let scale = tuning::LANDING_FEE_SCALE * fee_tolerance.max(1e-3);
    (fee.max(Money::ZERO).as_credits_f64() / scale).exp()
}

/// Mean ticks between ships wanting to land at a given landing fee and
/// traffic rates.
pub fn mean_arrival_ticks(fee: Money, rates: &TrafficRates) -> f64 {
    tuning::BASE_ARRIVAL_TICKS * landing_fee_factor(fee, rates.fee_tolerance)
        / rates.multiplier.max(1e-3)
}

/// Ticks until the next ship wants to land: the mean at this fee and these
/// rates, varied by [`tuning::ARRIVAL_SPREAD`] either way.
pub fn arrival_interval(fee: Money, rates: &TrafficRates, rng: &mut fastrand::Rng) -> u64 {
    let factor = 1.0 + tuning::ARRIVAL_SPREAD * (rng.f64() * 2.0 - 1.0);
    (mean_arrival_ticks(fee, rates) * factor).round().max(1.0) as u64
}

/// Picks a ship class that comes at traffic tier `tier`, weighted by
/// `frequency`. `None` if no class comes.
pub fn pick_ship<'a>(
    defs: &'a [ShipDef],
    tier: u8,
    rng: &mut fastrand::Rng,
) -> Option<&'a ShipDef> {
    pick_ship_for(defs, &TrafficRates { tier, ..default() }, rng)
}

/// How much more often passenger ships come to a port of this appeal: see
/// [`tuning::PASSENGER_APPEAL_MAX`].
pub fn passenger_draw(appeal: f64) -> f64 {
    let appeal = appeal.max(0.0);
    1.0 + tuning::PASSENGER_APPEAL_MAX * appeal / (appeal + tuning::PASSENGER_APPEAL_HALF)
}

/// Picks a ship class that comes at the port's traffic tier, weighted by
/// `frequency`, passenger classes by [`passenger_draw`] more. `None` if no
/// class comes.
pub fn pick_ship_for<'a>(
    defs: &'a [ShipDef],
    rates: &TrafficRates,
    rng: &mut fastrand::Rng,
) -> Option<&'a ShipDef> {
    let draw = passenger_draw(rates.appeal);
    let weight = |def: &ShipDef| {
        if !def.comes_at(rates.tier) {
            0.0
        } else if def.passengers.1 > 0 {
            def.frequency.max(0.0) as f64 * draw
        } else {
            def.frequency.max(0.0) as f64
        }
    };
    let total: f64 = defs.iter().map(weight).sum();
    if total <= 0.0 {
        return None;
    }
    let mut roll = rng.f64() * total;
    for def in defs {
        let weight = weight(def);
        if roll < weight {
            return Some(def);
        }
        roll -= weight;
    }
    defs.iter().rev().find(|d| weight(d) > 0.0)
}

/// The first pad in `pads` no ship holds.
pub fn free_pad(pads: &[Entity], bookings: &PadBookings) -> Option<Entity> {
    pads.iter().copied().find(|pad| !bookings.is_booked(*pad))
}

/// Every landing pad, in a stable order: by where it stands.
pub fn landing_pads(index: &ObjectIndex, data: &GameData) -> Vec<Entity> {
    index
        .iter_sorted()
        .into_iter()
        .filter(|(_, object)| {
            data.object(&object.def).map(|def| def.kind) == Some(ObjectKind::LandingPad)
        })
        .map(|(entity, _)| entity)
        .collect()
}

/// Whether `pump` stands close enough to the `fuel` socket of `pad`.
pub fn pump_reaches(pad: &PlacedObject, pump: &PlacedObject, metas: &ModelMetas) -> bool {
    let socket = metas
        .object_socket(pad, "fuel")
        .map_or(pad.center(), |pose| pose.pos);
    let offset = pump.center() - socket;
    pad.origin.level == pump.origin.level
        && Vec2::new(offset.x, offset.z).length() <= tuning::PUMP_REACH
}

/// Whether any pump fuels `pad`, working or not.
pub fn pad_has_pump(
    pad: &PlacedObject,
    index: &ObjectIndex,
    data: &GameData,
    metas: &ModelMetas,
) -> bool {
    !pumps_for(pad, index, data, metas).is_empty()
}

/// The pumps that reach `pad`'s fuel socket, nearest first.
pub fn pumps_for(
    pad: &PlacedObject,
    index: &ObjectIndex,
    data: &GameData,
    metas: &ModelMetas,
) -> Vec<(Entity, TilePos)> {
    let socket = metas
        .object_socket(pad, "fuel")
        .map_or(pad.center(), |pose| pose.pos);
    let mut pumps: Vec<(f32, ObjectKey, Entity, TilePos)> = index
        .iter()
        .filter(|(_, object)| {
            data.object(&object.def).map(|def| def.kind) == Some(ObjectKind::FuelPump)
                && pump_reaches(pad, object, metas)
        })
        .map(|(entity, object)| {
            let distance = object.center().distance(socket);
            (distance, ObjectKey::of(object), entity, object.origin)
        })
        .collect();
    pumps.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    pumps
        .into_iter()
        .map(|(_, _, entity, tile)| (entity, tile))
        .collect()
}

/// The tiles under a hull with `bounds` whose origin sits at `berth`
/// facing `yaw`: every tile whose centre is at least
/// [`tuning::HULL_TILE_MARGIN`] inside the footprint, less the tile of the
/// `ramp`, where the crew come and go.
pub fn hull_tiles(bounds: &ModelBounds, berth: Pose, ramp: Option<Vec3>) -> Vec<TilePos> {
    let level = (berth.pos.y / LEVEL_HEIGHT + 0.25)
        .floor()
        .clamp(0.0, Level::MAX as f32) as Level;
    let (min, max) = (bounds.min(), bounds.max());
    let margin = tuning::HULL_TILE_MARGIN;
    let turn = Quat::from_rotation_y(berth.yaw);
    let corners = [
        Vec3::new(min.x, 0.0, min.z),
        Vec3::new(max.x, 0.0, min.z),
        Vec3::new(min.x, 0.0, max.z),
        Vec3::new(max.x, 0.0, max.z),
    ]
    .map(|corner| berth.pos + turn * corner);
    let lo = corners.iter().fold(Vec3::MAX, |a, &b| a.min(b));
    let hi = corners.iter().fold(Vec3::MIN, |a, &b| a.max(b));
    let ramp_tile = ramp.map(|pos| TilePos::from_world(pos, level));
    let inverse = turn.inverse();
    let mut tiles = Vec::new();
    for z in lo.z.floor() as i32..=hi.z.floor() as i32 {
        for x in lo.x.floor() as i32..=hi.x.floor() as i32 {
            let tile = TilePos::new(x, z, level);
            let local = inverse * (tile.center() - berth.pos);
            let inside = local.x >= min.x + margin
                && local.x <= max.x - margin
                && local.z >= min.z + margin
                && local.z <= max.z - margin;
            if inside && Some(tile) != ramp_tile {
                tiles.push(tile);
            }
        }
    }
    tiles
}

/// What a docked ship does this tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockAction {
    Stay,
    /// The stay has run long: call the crew back.
    Recall,
    Depart,
}

/// Leave when fuelling and any layover are over and everyone is aboard;
/// recall the crew and passengers at the end of the layover, or after the
/// longest stay; leave regardless after the grace period.
pub fn dock_action(now: u64, ship: &Ship, visit: &Visit) -> DockAction {
    if now >= visit.leave_by {
        return DockAction::Depart;
    }
    let everyone_aboard = ship.crew_ashore == 0
        && visit.crew_aboard == 0
        && ship.passengers_ashore == 0
        && visit.passengers_aboard == 0;
    if !visit.fuelling && everyone_aboard && now >= visit.layover_until {
        return DockAction::Depart;
    }
    if !ship.recalled && now >= visit.recall_at {
        return DockAction::Recall;
    }
    DockAction::Stay
}

/// A new ship for `pad`, inbound from `now`. Its captain's fuel price limit
/// is drawn from the class's range and multiplied by research's
/// `Factor::PriceTolerance`, from `modifiers`.
pub fn new_ship(
    def: &ShipDef,
    pad: Entity,
    placed: &PlacedObject,
    metas: &ModelMetas,
    now: u64,
    rng: &mut fastrand::Rng,
    modifiers: Option<&Modifiers>,
) -> (Ship, Visit) {
    let berth = metas
        .object_socket(placed, "ship")
        .unwrap_or_else(|| Pose::of_object(placed));
    let ramp = metas
        .ship(def)
        .and_then(|meta| meta.socket("ramp"))
        .map(|socket| berth.socket(socket))
        .or_else(|| metas.object_socket(placed, "ramp"))
        .unwrap_or(berth);
    let prefixes: Vec<&str> = if def.callsigns.is_empty() {
        tuning::FALLBACK_CALLSIGNS.to_vec()
    } else {
        def.callsigns.iter().map(String::as_str).collect()
    };
    let prefix = rng.choice(prefixes.iter()).copied().unwrap_or("SHIP");
    let callsign = format!("{prefix}-{:03}", rng.u32(1..1000));
    let crew = rng.u8(def.crew.0..=def.crew.1.max(def.crew.0));
    let passengers = rng.u8(def.passengers.0..=def.passengers.1.max(def.passengers.0));
    let fuel_wanted = rng.u32(def.fuel_wanted.0..=def.fuel_wanted.1.max(def.fuel_wanted.0));
    let (low, high) = def.max_fuel_price;
    let tolerance = modifiers.map_or(1.0, |m| m.get(Factor::PriceTolerance) as f64);
    let fuel_limit = Money(rng.i64(low.0..=high.0.max(low.0))).scaled(tolerance);
    let ship = Ship {
        def: def.id.clone(),
        callsign,
        phase: ShipPhase::Inbound,
        phase_started: now,
        phase_ends: now + tuning::INBOUND_TICKS,
        pad,
        berth: berth.pos,
        yaw: berth.yaw,
        fuel_wanted,
        fuel_loaded: 0,
        crew_total: crew,
        crew_ashore: 0,
        passengers_total: passengers,
        passengers_ashore: 0,
        mood: ShipMood::Arriving,
        recalled: false,
        fee_paid: Money::ZERO,
    };
    let visit = Visit {
        fuel_limit,
        crew_aboard: crew,
        next_crew: 0,
        passengers_aboard: passengers,
        next_passengers: 0,
        docked_at: 0,
        recall_at: u64::MAX,
        leave_by: u64::MAX,
        fuelling: false,
        ramp,
        pump_broken_since: None,
        layover: def.layover_ticks(),
        layover_until: 0,
        fuel_carry: 0.0,
        fuelled_at: None,
        serial: 0,
    };
    (ship, visit)
}

/// Docks a landed ship: charges the fee, opens the ramp and starts
/// fuelling. A ship with a layover calls everyone back when it ends; one
/// without, after the longest stay.
pub fn dock(ship: &mut Ship, visit: &mut Visit, now: u64, fee: Money) {
    ship.phase = ShipPhase::Docked;
    ship.phase_started = now;
    visit.docked_at = now;
    visit.layover_until = now + visit.layover;
    visit.recall_at = now
        + if visit.layover > 0 {
            visit.layover
        } else {
            tuning::MAX_STAY_TICKS
        };
    visit.leave_by = visit.recall_at + tuning::RECALL_GRACE_TICKS;
    visit.next_crew = now;
    visit.next_passengers = now + tuning::CREW_INTERVAL_TICKS;
    ship.phase_ends = visit.leave_by;
    ship.fee_paid = fee;
    visit.fuelling = ship.fuel_wanted > 0;
    ship.mood = if visit.fuelling {
        ShipMood::Fuelling
    } else {
        ShipMood::JustVisiting
    };
}

/// Fuelling has ended at `now`. A ship on a refuelling stop calls its crew
/// back [`tuning::FUELLED_RECALL_TICKS`] later, if that is sooner than it
/// would have, and leaves regardless the grace period after that. A ship
/// with a layover keeps to it.
pub fn fuelled(ship: &mut Ship, visit: &mut Visit, now: u64) {
    if visit.layover > 0 || ship.recalled {
        return;
    }
    let recall = now + tuning::FUELLED_RECALL_TICKS;
    if recall < visit.recall_at {
        visit.recall_at = recall;
        visit.leave_by = visit.leave_by.min(recall + tuning::RECALL_GRACE_TICKS);
        ship.phase_ends = visit.leave_by;
    }
}

/// Litres a pump moves this tick at research's flow rate `flow`
/// (`Factor::FuelFlowRate`), and the fraction of a litre carried to the
/// next tick: [`tuning::FUEL_LITRES_PER_TICK`] times `flow`, plus what was
/// carried, in whole litres.
pub fn pump_litres(flow: f32, carry: f32) -> (u32, f32) {
    let total = tuning::FUEL_LITRES_PER_TICK as f32 * flow.max(0.0) + carry;
    let whole = total.floor();
    (whole as u32, total - whole)
}

/// Why fuel stopped flowing early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuelStop {
    NoPump,
    NoFuel,
    TooExpensive,
}

/// Ends fuelling early and sets the ship's mood.
pub fn stop_fuelling(ship: &mut Ship, visit: &mut Visit, why: FuelStop) {
    visit.fuelling = false;
    ship.mood = if ship.fuel_loaded > 0 {
        ShipMood::ShortOfFuel
    } else {
        match why {
            FuelStop::NoPump | FuelStop::NoFuel => ShipMood::NoFuel,
            FuelStop::TooExpensive => ShipMood::FuelTooExpensive,
        }
    };
}

// ---------------------------------------------------------------------------
// Systems

/// The port's traffic tier and rates, from the profile and research.
#[derive(bevy::ecs::system::SystemParam)]
struct Rates<'w> {
    profile: Option<Res<'w, PortProfile>>,
    modifiers: Option<Res<'w, Modifiers>>,
}

impl Rates<'_> {
    fn get(&self) -> TrafficRates {
        TrafficRates::of(self.profile.as_deref(), self.modifiers.as_deref())
    }
}

/// Spawns `def` inbound to `pad` and books the pad.
fn send_in(
    def: &ShipDef,
    pad: Entity,
    placed: &PlacedObject,
    metas: &ModelMetas,
    now: u64,
    rng: &mut fastrand::Rng,
    modifiers: Option<&Modifiers>,
    bookings: &mut PadBookings,
    serials: &mut ShipSerials,
    commands: &mut Commands,
) {
    let (ship, mut visit) = new_ship(def, pad, placed, metas, now, rng, modifiers);
    serials.0 += 1;
    visit.serial = serials.0;
    debug!("ship {} inbound to pad {pad}", ship.callsign);
    let entity = commands.spawn((ship, visit, Replicated)).id();
    bookings.0.insert(pad, entity);
}

fn schedule_arrivals(
    clock: Res<GameClock>,
    index: Res<ObjectIndex>,
    data: Res<GameData>,
    metas: Res<ModelMetas>,
    settings: Res<PortSettings>,
    rates: Rates,
    mut traffic: ResMut<Traffic>,
    mut bookings: ResMut<PadBookings>,
    mut holding: ResMut<Holding>,
    mut rng: ResMut<ShipRng>,
    mut serials: ResMut<ShipSerials>,
    mut commands: Commands,
) {
    let now = clock.tick;
    let pads = landing_pads(&index, &data);
    let rng = &mut rng.0;
    let modifiers = rates.modifiers.as_deref();
    let rates = rates.get();
    if pads.is_empty() || !settings.open {
        // Nowhere to land at all, or the sign says closed: nobody comes,
        // and a circling ship leaves without counting against the port.
        // Opening up again starts the first-arrival countdown afresh.
        if traffic.next_arrival.is_some() || traffic.circling > 0 {
            traffic.next_arrival = None;
            traffic.circling = 0;
        }
        holding.0 = None;
        return;
    }
    // A circling ship takes the first pad to come free, or gives up.
    if let Some(circling) = holding.0.clone() {
        let pad = free_pad(&pads, &bookings);
        let def = data.ship(&circling.def);
        if let (Some(pad), Some(def)) = (pad, def)
            && let Some(placed) = index.get(pad)
        {
            send_in(
                def,
                pad,
                placed,
                &metas,
                now,
                rng,
                modifiers,
                &mut bookings,
                &mut serials,
                &mut commands,
            );
            traffic.held += 1;
        } else if def.is_some() && now.saturating_sub(circling.since) < tuning::HOLD_TICKS {
            return;
        } else {
            traffic.turned_away += 1;
        }
        holding.0 = None;
        traffic.circling = 0;
        traffic.next_arrival = Some(now + arrival_interval(settings.landing_fee, &rates, rng));
        return;
    }
    let Some(due) = traffic.next_arrival else {
        traffic.next_arrival = Some(now + tuning::FIRST_ARRIVAL_TICKS);
        return;
    };
    if now < due {
        return;
    }
    let Some(def) = pick_ship_for(&data.ships, &rates, rng) else {
        traffic.next_arrival = Some(now + arrival_interval(settings.landing_fee, &rates, rng));
        return;
    };
    match free_pad(&pads, &bookings).and_then(|pad| Some((pad, index.get(pad)?))) {
        Some((pad, placed)) => {
            send_in(
                def,
                pad,
                placed,
                &metas,
                now,
                rng,
                modifiers,
                &mut bookings,
                &mut serials,
                &mut commands,
            );
            traffic.next_arrival = Some(now + arrival_interval(settings.landing_fee, &rates, rng));
        }
        None => {
            // Every pad is taken: circle, and hold the next arrival back.
            holding.0 = Some(Circling {
                def: def.id.clone(),
                since: now,
            });
            traffic.circling = 1;
            traffic.next_arrival = None;
        }
    }
}

fn fuel_ships(
    clock: Res<GameClock>,
    index: Res<ObjectIndex>,
    metas: Res<ModelMetas>,
    broken: Query<(), With<OutOfOrder>>,
    mut ships: Query<(Entity, &mut Ship, &mut Visit)>,
    mut stocks: Query<(Entity, &mut Stock)>,
    mut till: Till,
    mut traffic: ResMut<Traffic>,
) {
    let now = clock.tick;
    // Ships share the tanks: serve them in the order they came.
    let mut ordered: Vec<(u64, Entity)> = ships
        .iter()
        .map(|(entity, _, visit)| (visit.serial, entity))
        .collect();
    ordered.sort();
    for (_, entity) in ordered {
        let Ok((_, mut ship, mut visit)) = ships.get_mut(entity) else {
            continue;
        };
        if ship.phase != ShipPhase::Docked || !visit.fuelling {
            continue;
        }
        let pumps = index
            .get(ship.pad)
            .map(|pad| pumps_for(pad, &index, &till.data, &metas))
            .unwrap_or_default();
        if pumps.is_empty() {
            stop_fuelling(&mut ship, &mut visit, FuelStop::NoPump);
            continue;
        }
        let Some(&(pump, pump_tile)) = pumps.iter().find(|(pump, _)| !broken.contains(*pump))
        else {
            // Every pump in reach is out of order: wait a while for a repair.
            let since = *visit.pump_broken_since.get_or_insert(now);
            if now.saturating_sub(since) >= tuning::BROKEN_PUMP_PATIENCE_TICKS {
                stop_fuelling(&mut ship, &mut visit, FuelStop::NoPump);
            }
            continue;
        };
        visit.pump_broken_since = None;
        // The cheapest tank with fuel in it; between equals, by where
        // they stand.
        let mut best: Option<(Money, Option<ObjectKey>, usize, Entity)> = None;
        for (entity, stock) in &stocks {
            let key = index.key(entity);
            for (slot_index, slot) in stock.slots.iter().enumerate() {
                let is_fuel = till
                    .data
                    .good(&slot.good)
                    .is_some_and(|good| good.kind == GoodKind::Fuel);
                if is_fuel
                    && slot.units > 0
                    && best.is_none_or(|(price, k, i, _)| {
                        (slot.price, key, slot_index) < (price, k, i)
                    })
                {
                    best = Some((slot.price, key, slot_index, entity));
                }
            }
        }
        let Some((price, _, slot, tank)) = best else {
            stop_fuelling(&mut ship, &mut visit, FuelStop::NoFuel);
            continue;
        };
        let Ok((_, mut stock)) = stocks.get_mut(tank) else {
            continue;
        };
        if price > visit.fuel_limit {
            let good = stock.slots[slot].good.clone();
            till.record_refusal(&good);
            stop_fuelling(&mut ship, &mut visit, FuelStop::TooExpensive);
            continue;
        }
        let flow = till
            .modifiers()
            .map_or(1.0, |m| m.get(Factor::FuelFlowRate));
        let (pumped, carry) = pump_litres(flow, visit.fuel_carry);
        visit.fuel_carry = carry;
        let litres = pumped.min(ship.fuel_wanted - ship.fuel_loaded);
        let sale_at = SaleAt {
            buyer: None,
            object: pump,
            at: pump_tile,
        };
        if let Some(sale) = till.sell(&mut stock.slots[slot], litres, sale_at) {
            ship.fuel_loaded += sale.units;
            traffic.litres_sold += sale.units as u64;
        }
        if ship.fuel_loaded >= ship.fuel_wanted {
            visit.fuelling = false;
            ship.mood = ShipMood::Served;
        }
    }
}

fn advance_ships(
    clock: Res<GameClock>,
    settings: Res<PortSettings>,
    metas: Res<ModelMetas>,
    mut ships: Query<(Entity, &mut Ship, &mut Visit)>,
    mut till: Till,
    mut traffic: ResMut<Traffic>,
    mut bookings: ResMut<PadBookings>,
    mut blockers: Option<ResMut<NavBlockers>>,
    pads: Query<(), With<PlacedObject>>,
    mut rng: ResMut<ShipRng>,
    mut commands: Commands,
) {
    let now = clock.tick;
    // In the order they came, which does not depend on entity ids.
    let mut ordered: Vec<(u64, Entity)> = ships
        .iter()
        .map(|(entity, _, visit)| (visit.serial, entity))
        .collect();
    ordered.sort();
    for (_, entity) in ordered {
        let Ok((_, mut ship, mut visit)) = ships.get_mut(entity) else {
            continue;
        };
        let pad_gone = !pads.contains(ship.pad);
        if pad_gone && matches!(ship.phase, ShipPhase::Inbound | ShipPhase::Landing) {
            // The pad vanished before touchdown: go elsewhere.
            bookings.0.retain(|_, booked| *booked != entity);
            if let Some(blockers) = blockers.as_mut() {
                blockers.clear(entity);
            }
            commands.entity(entity).despawn();
            continue;
        }
        match ship.phase {
            ShipPhase::Inbound if now >= ship.phase_ends => {
                ship.phase = ShipPhase::Landing;
                ship.phase_started = now;
                ship.phase_ends = now + tuning::LANDING_TICKS;
            }
            ShipPhase::Landing if now >= ship.phase_ends => {
                let fee = settings.landing_fee;
                till.charge_landing_fee(fee);
                dock(&mut ship, &mut visit, now, fee);
                traffic.landed += 1;
                let bounds = till
                    .data
                    .ship(&ship.def)
                    .and_then(|def| metas.ship(def))
                    .map(|meta| meta.bounds)
                    .unwrap_or_default();
                let berth = Pose::new(ship.berth, ship.yaw);
                if let Some(blockers) = blockers.as_mut() {
                    blockers.set(entity, hull_tiles(&bounds, berth, Some(visit.ramp.pos)));
                }
            }
            ShipPhase::Docked => {
                if visit.crew_aboard > 0 && !ship.recalled && now >= visit.next_crew {
                    commands.trigger(SpawnCrew {
                        ship: entity,
                        ramp: visit.ramp,
                    });
                    visit.crew_aboard -= 1;
                    ship.crew_ashore += 1;
                    visit.next_crew = now + tuning::CREW_INTERVAL_TICKS;
                }
                if visit.passengers_aboard > 0 && !ship.recalled && now >= visit.next_passengers {
                    let count = passenger_group(&mut rng.0).min(visit.passengers_aboard);
                    commands.trigger(SpawnPassengers {
                        ship: entity,
                        ramp: visit.ramp,
                        count,
                        until: visit
                            .layover_until
                            .saturating_sub(tuning::PASSENGER_RETURN_TICKS)
                            .max(now),
                    });
                    visit.passengers_aboard -= count;
                    ship.passengers_ashore += count;
                    traffic.passengers += count as u32;
                    visit.next_passengers = now + tuning::PASSENGER_GROUP_INTERVAL_TICKS;
                }
                if !visit.fuelling && visit.fuelled_at.is_none() {
                    visit.fuelled_at = Some(now);
                    fuelled(&mut ship, &mut visit, now);
                }
                let action = if pad_gone {
                    DockAction::Depart
                } else {
                    dock_action(now, &ship, &visit)
                };
                match action {
                    DockAction::Stay => {}
                    DockAction::Recall => {
                        ship.recalled = true;
                        visit.crew_aboard = 0;
                        visit.passengers_aboard = 0;
                        // Calling everyone back at the end of a layover, or
                        // an hour after fuelling, is routine; only a crew
                        // still out at the longest stay had to be recalled.
                        let dawdled = visit.layover == 0
                            && visit.recall_at >= visit.docked_at + tuning::MAX_STAY_TICKS;
                        if dawdled {
                            traffic.recalled += 1;
                        }
                        commands.trigger(RecallCrew { ship: entity });
                    }
                    DockAction::Depart => {
                        if ship.crew_ashore > 0 || ship.passengers_ashore > 0 {
                            traffic.crew_left_behind += ship.crew_ashore as u32;
                            traffic.passengers_left_behind += ship.passengers_ashore as u32;
                            ship.crew_ashore = 0;
                            ship.passengers_ashore = 0;
                            commands.trigger(ShipLeaving { ship: entity });
                        }
                        visit.crew_aboard = 0;
                        visit.passengers_aboard = 0;
                        if visit.fuelling {
                            stop_fuelling(&mut ship, &mut visit, FuelStop::NoFuel);
                        }
                        match ship.mood {
                            ShipMood::Served => traffic.refuelled += 1,
                            ShipMood::ShortOfFuel => traffic.short_of_fuel += 1,
                            ShipMood::FuelTooExpensive => traffic.fuel_too_expensive += 1,
                            ShipMood::NoFuel => traffic.no_fuel += 1,
                            _ => {}
                        }
                        ship.phase = ShipPhase::Departing;
                        ship.phase_started = now;
                        ship.phase_ends = now + tuning::DEPARTING_TICKS;
                        if let Some(blockers) = blockers.as_mut() {
                            blockers.clear(entity);
                        }
                    }
                }
            }
            ShipPhase::Departing if now >= ship.phase_ends => {
                bookings.0.retain(|_, booked| *booked != entity);
                if let Some(blockers) = blockers.as_mut() {
                    blockers.clear(entity);
                }
                traffic.departed += 1;
                commands.entity(entity).despawn();
            }
            _ => {}
        }
    }
}

/// A landing pad a ship holds cannot be bulldozed.
fn protect_busy_pads(mut request: On<BuildRequest>, bookings: Res<PadBookings>) {
    let busy = request.plan.changes.iter().any(|change| {
        matches!(change, BuildChange::DespawnObject { entity, .. } if bookings.is_booked(*entity))
    });
    if busy {
        request
            .event_mut()
            .refuse("A ship is using this landing pad");
    }
}

/// How many passengers step off together: 1 to [`tuning::PASSENGER_GROUP_MAX`].
pub fn passenger_group(rng: &mut fastrand::Rng) -> u8 {
    rng.u8(1..=tuning::PASSENGER_GROUP_MAX.max(1))
}

fn passenger_boarded(boarded: On<PassengerBoarded>, mut ships: Query<&mut Ship>) {
    if let Ok(mut ship) = ships.get_mut(boarded.ship)
        && ship.passengers_ashore > 0
    {
        ship.passengers_ashore -= 1;
    }
}

fn crew_boarded(boarded: On<CrewBoarded>, mut ships: Query<&mut Ship>) {
    if let Ok(mut ship) = ships.get_mut(boarded.ship)
        && ship.crew_ashore > 0
    {
        ship.crew_ashore -= 1;
    }
}

#[cfg(test)]
mod tests;
