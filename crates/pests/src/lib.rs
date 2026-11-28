//! Pests and infestations: nests that grow on grime and litter, what they damage, and how they are cleared.
//!
//! Headless. Shared types live in `protocol::pests`; this crate registers
//! them and owns the rules. Everything here runs on the server only, in
//! [`PestsSystems`] on the fixed tick, with a seeded random source.
//!
//! # Nests, not bugs
//!
//! A [`Nest`] is one entity holding a population number. The server keeps
//! the exact, fractional numbers in a [`Colony`] beside it; clients see the
//! whole number in [`Nest::population`] and draw a handful of critters from
//! it. What a pest eats, how it arrives and what it damages are behaviours
//! chosen by its [`PestDef`] in `assets/data/pests.ron`; each behaviour is a
//! `match` arm here, so new pest types add arms rather than systems.
//!
//! # A nest's life
//!
//! - **Food** ([`survey_food`], [`rules::food_in`]): the grime and litter on
//!   the tiles within the pest's food radius, bins filled past overfull, and
//!   a little of the edible stock on nearby shelves. What lies inside a
//!   room that holds food ([`Larder::food_rooms`]: a diner or snack bar, a
//!   shop with stock, or a room with shelves of what the pest eats) counts
//!   the pest's `food_room` times over.
//! - **Arrival** ([`PestArrival::Breeds`]): the site is scanned in
//!   overlapping windows once a game hour. Where a window has held enough
//!   food for long enough, a nest may appear on its most sheltered tile: a
//!   corner, beside a bin, behind an object, never in the open or in front
//!   of a counter ([`shelter`]), and best of all such a spot in a food room.
//!   Traps make it less likely.
//! - **Growth** ([`rules::grow`]): logistic towards what the food supports,
//!   starving down when it is gone. Traps slow it and catch critters.
//! - **Spread**: a big nest may seed another nearby.
//! - **Research**: `Factor::PestGrowth` multiplies growth and the chance of
//!   every new nest: arriving, spreading, survivors re-seeding. A missing
//!   `Modifiers` is neutral.
//! - **Damage**: eating stock off shelves (the units come straight out of
//!   the object's `Stock`), fouling the tiles around it with grime, and
//!   chewing nearby objects' cables, sent to `wear` as [`WearDamage`].
//! - **Discovery**: anyone walking close sees it, and a big nest is noticed
//!   anyway. Only seen nests post a `ClearNest` job, at a priority on the
//!   shared scale (`protocol::grime::JobPriority`) that is raised in place
//!   as the nest grows.
//! - **Clearing**: when the job is done the nest is gone. If the food is
//!   still there, survivors may start again nearby.
//! - **Building over** a nest moves it to the best shelter within
//!   [`tuning::MOVE_RADIUS`] tiles, and its job with it.
//!
//! # What clients see
//!
//! Until it is discovered a nest carries [`Undiscovered`], a replicon
//! visibility filter that hides the whole entity from every client: an
//! undiscovered nest is never sent, so no client can draw it. When it is
//! seen the marker goes and replicon spawns the nest on every client. The
//! nest's harm to a room's quality is counted by the `grime` crate, which
//! also counts only discovered nests.
//!
//! # Accounting for eaten stock
//!
//! Eaten units vanish from the shelf. The ledger is the economy's and is not
//! touched: the units were paid for at wholesale when they were ordered, so
//! the loss already shows there as restock spending that no sale matches,
//! and the shelf reorders sooner. [`PestReport`] counts the units and their
//! wholesale value per day and all time, and every bite raises a
//! [`StockEaten`] message for anything that wants to book or show it.
//!
//! Tuning that is the same for every pest is in [`tuning`].

pub mod rules;
mod save;
pub mod tuning;

use std::collections::{BTreeSet, HashMap};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::ObjectIndex;
use fields::Fields;
use grid::Grid;
use jobs::{JobBoard, JobsSystems};
use net::{Role, is_server};
use protocol::build::PlacedObject;
use protocol::clock::{GameClock, TICKS_PER_DAY};
use protocol::coords::{Level, TilePos, TileRect, level_floor_y};
use protocol::defs::{GameData, ObjectKind, ObjectLayer};
use protocol::economy::{GoodKind, Money, Stock};
use protocol::fields::FieldKind;
use protocol::grime::Bin;
use protocol::jobs::{JobFinished, JobId, JobKind, JobSpec, JobState};
use protocol::peons::PeonMotion;
use protocol::pests::{Nest, PestArrival, PestDamage, PestDef, PestReport, StockEaten};
use protocol::research::{Factor, Modifiers};
use protocol::rooms::{RoomId, RoomNeed};
use protocol::site::Site;
use protocol::wear::{Condition, WearCause, WearDamage};
use rooms::{RoomMap, Rooms};

pub use rules::{FoodSurvey, Mess};

pub struct PestsPlugin;

/// The pests' systems in [`clock::SimSet::Main`], after the job board's upkeep.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PestsSystems;

impl Plugin for PestsPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::PestsSection>(app);
        app.replicate::<Nest>()
            .replicate_resource::<PestReport>()
            .add_visibility_filter::<Undiscovered>()
            .add_message::<StockEaten>()
            // Also registered by `wear`; registering twice is harmless, and
            // pests work without the wear plugin.
            .add_message::<WearDamage>()
            .init_resource::<PestRng>()
            .init_resource::<Breeding>()
            .add_observer(hide_new_nest)
            .add_observer(cancel_clearing)
            .add_systems(Startup, open_report.run_if(is_server))
            .configure_sets(
                FixedUpdate,
                PestsSystems
                    .in_set(clock::UpkeepStep::Damage)
                    .after(JobsSystems),
            )
            .add_systems(
                FixedUpdate,
                (
                    clear_nests,
                    update_nests,
                    breed_and_spread,
                    post_clear_jobs,
                    refresh_report,
                )
                    .chain()
                    .in_set(PestsSystems),
            );
    }
}

fn open_report(mut commands: Commands) {
    commands.spawn((
        PestReport {
            day: 1,
            ..default()
        },
        Replicated,
    ));
}

// ---------------------------------------------------------------------------
// State

/// The pests' random source. Seeded, so runs repeat.
#[derive(Resource)]
pub struct PestRng(pub fastrand::Rng);

impl Default for PestRng {
    fn default() -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED))
    }
}

impl PestRng {
    /// The source seeded with `seed` mixed into the usual one, for runs of
    /// the same game with different luck.
    pub fn with_seed(seed: u64) -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED ^ seed))
    }
}

/// The server's side of a nest, beside its [`Nest`]. Not replicated.
#[derive(Component, Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Colony {
    /// Exact population; [`Nest::population`] is this rounded.
    pub population: f32,
    /// Food within reach at the last update.
    pub food: f32,
    /// Fractions of a unit of stock, a point of grime and a point of wear
    /// owed, carried between updates.
    pub eat_owed: f32,
    pub foul_owed: f32,
    /// The `ClearNest` job, once posted.
    pub job: Option<JobId>,
    /// Game tick the nest appeared.
    pub founded: u64,
}

/// How many game hours each arrival window has held enough food, by pest
/// and window centre. Server only.
#[derive(Resource, Default, Debug)]
pub struct Breeding {
    pub hours: HashMap<(String, TilePos), u32>,
}

/// Server only: a nest nobody has seen yet. A replicon visibility filter:
/// an entity carrying it is not replicated to any client at all, so an
/// undiscovered nest never reaches a client. Put on every new nest that is
/// not discovered, and taken off when it is.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(immutable)]
pub struct Undiscovered;

impl VisibilityFilter for Undiscovered {
    type ClientComponent = AuthorizedClient;
    type Scope = Entity;

    fn is_visible(&self, _client: Entity, _: Option<&AuthorizedClient>) -> bool {
        false
    }
}

/// Every nest spawned undiscovered, by this crate, a test or a save, starts
/// hidden from clients.
fn hide_new_nest(
    add: On<Add<Nest>>,
    nests: Query<&Nest>,
    role: Option<Res<Role>>,
    mut commands: Commands,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    if nests.get(add.entity).is_ok_and(|nest| !nest.discovered) {
        commands.entity(add.entity).insert(Undiscovered);
    }
}

/// The world the pests read, in one system parameter.
#[derive(SystemParam)]
pub struct Surroundings<'w> {
    pub clock: Res<'w, GameClock>,
    pub data: Res<'w, GameData>,
    pub index: Res<'w, ObjectIndex>,
    pub grid: Res<'w, Grid>,
    pub site: Option<Res<'w, Site>>,
    pub rooms: Option<Res<'w, Rooms>>,
    pub map: Option<Res<'w, RoomMap>>,
    pub modifiers: Option<Res<'w, Modifiers>>,
}

impl Surroundings<'_> {
    /// Research's pest growth factor, neutral without research.
    pub fn growth(&self) -> f32 {
        self.modifiers
            .as_deref()
            .map_or(1.0, |modifiers| modifiers.get(Factor::PestGrowth))
    }

    /// Where nests may sit, with the food rooms in `larder`.
    pub fn sites<'a>(&'a self, larder: &'a Larder) -> Option<SiteContext<'a>> {
        Some(SiteContext {
            grid: &self.grid,
            site: self.site.as_deref()?,
            index: &self.index,
            data: &self.data,
            food: larder.food(self.map.as_deref()),
        })
    }
}

// ---------------------------------------------------------------------------
// Reading the world

/// Chebyshev distance in tiles from `tile` to the nearest tile of `rect`,
/// or `None` on another level.
pub fn reach_to(tile: TilePos, rect: TileRect) -> Option<i32> {
    if tile.level != rect.level {
        return None;
    }
    let dx = (rect.min_x - tile.x).max(tile.x - rect.max_x).max(0);
    let dz = (rect.min_z - tile.z).max(tile.z - rect.max_z).max(0);
    Some(dx.max(dz))
}

/// The square of tiles within `radius` of `tile`.
pub fn around(tile: TilePos, radius: i32) -> TileRect {
    TileRect {
        level: tile.level,
        min_x: tile.x - radius,
        min_z: tile.z - radius,
        max_x: tile.x + radius,
        max_z: tile.z + radius,
    }
}

fn footprint(object: &PlacedObject) -> TileRect {
    protocol::build::footprint_rect(object.origin, object.size)
}

/// Everything food and damage read about objects, gathered once a pass.
#[derive(Default)]
pub struct Larder {
    /// Bins: entity, footprint, how full, whether in a food room.
    pub bins: Vec<(Entity, TileRect, f32, bool)>,
    /// Objects with stock: entity, footprint, whether in a food room.
    pub shelves: Vec<(Entity, TileRect, bool)>,
    /// Pest traps' footprints.
    pub traps: Vec<TileRect>,
    /// Objects that wear: entity, footprint.
    pub wearing: Vec<(Entity, TileRect)>,
    /// Rooms that hold food, or near enough: those whose type serves
    /// hunger or thirst (a diner, a snack bar), a shop with stock on its
    /// shelves (crumbs, boxes and packing to nest in), and any room with a
    /// shelf holding goods some pest eats.
    pub food_rooms: BTreeSet<RoomId>,
}

impl Larder {
    pub fn gather(
        index: &ObjectIndex,
        data: &GameData,
        rooms: Option<&Rooms>,
        bins: &Query<&Bin>,
        stocks: &Query<&Stock>,
        wearing: &Query<(), With<Condition>>,
    ) -> Self {
        let mut larder = Larder::default();
        let edible: Vec<GoodKind> = data
            .pests
            .iter()
            .flat_map(|def| def.eats().iter().copied())
            .collect();
        if let Some(rooms) = rooms {
            for room in rooms.iter() {
                let serves_food = room.serves(RoomNeed::Hunger) || room.serves(RoomNeed::Thirst);
                let shop = room.serves(RoomNeed::Shopping);
                let stocks_food = room.objects().iter().any(|&object| {
                    stocks.get(object).is_ok_and(|stock| {
                        stock.slots.iter().any(|slot| {
                            slot.units > 0
                                && (shop
                                    || data
                                        .good(&slot.good)
                                        .is_some_and(|good| edible.contains(&good.kind)))
                        })
                    })
                });
                if serves_food || stocks_food {
                    larder.food_rooms.insert(room.id());
                }
            }
        }
        let in_food_room = |entity: Entity| {
            rooms
                .and_then(|rooms| rooms.room_of_object(entity))
                .is_some_and(|room| larder.food_rooms.contains(&room))
        };
        let objects: Vec<(Entity, &PlacedObject)> = index.iter_sorted();
        let mut bins_found = Vec::new();
        let mut shelves_found = Vec::new();
        for (entity, object) in objects {
            let rect = footprint(object);
            if let Ok(bin) = bins.get(entity) {
                bins_found.push((entity, rect, bin.fraction(), in_food_room(entity)));
            }
            if stocks.contains(entity) {
                shelves_found.push((entity, rect, in_food_room(entity)));
            }
            if wearing.contains(entity) {
                larder.wearing.push((entity, rect));
            }
            if data
                .object(&object.def)
                .is_some_and(|def| def.kind == ObjectKind::PestTrap)
            {
                larder.traps.push(rect);
            }
        }
        larder.bins = bins_found;
        larder.shelves = shelves_found;
        larder
    }

    /// Which tiles are in a food room, read through `map`.
    pub fn food<'a>(&'a self, map: Option<&'a RoomMap>) -> FoodRooms<'a> {
        FoodRooms {
            map,
            rooms: &self.food_rooms,
        }
    }

    /// Traps within `radius` of `tile`.
    pub fn traps_near(&self, tile: TilePos, radius: i32) -> usize {
        self.traps
            .iter()
            .filter(|rect| reach_to(tile, **rect).is_some_and(|d| d <= radius))
            .count()
    }
}

/// The tiles of rooms that hold food, as [`Larder::food_rooms`] says.
#[derive(Clone, Copy)]
pub struct FoodRooms<'a> {
    map: Option<&'a RoomMap>,
    rooms: &'a BTreeSet<RoomId>,
}

static NO_ROOMS: BTreeSet<RoomId> = BTreeSet::new();

impl FoodRooms<'_> {
    /// No food rooms anywhere.
    pub fn none() -> FoodRooms<'static> {
        FoodRooms {
            map: None,
            rooms: &NO_ROOMS,
        }
    }

    /// Whether `tile` is in a room that holds food.
    pub fn holds(&self, tile: TilePos) -> bool {
        !self.rooms.is_empty()
            && self
                .map
                .and_then(|map| map.at(tile))
                .is_some_and(|room| self.rooms.contains(&room))
    }
}

/// Edible units on a shelf for a pest that eats `def.eats()`.
fn edible_units(stock: &Stock, def: &PestDef, data: &GameData) -> u32 {
    stock
        .slots
        .iter()
        .filter(|slot| is_edible(&slot.good, def, data))
        .map(|slot| slot.units)
        .sum()
}

fn is_edible(good: &str, def: &PestDef, data: &GameData) -> bool {
    data.good(good)
        .is_some_and(|good| def.eats().contains(&good.kind))
}

/// What a nest of `def` at `tile` would find to eat: outside food rooms,
/// and inside them (`food`).
pub fn survey_food(
    def: &PestDef,
    tile: TilePos,
    fields: &Fields,
    larder: &Larder,
    food: FoodRooms,
    stocks: &Query<&Stock>,
    data: &GameData,
) -> FoodSurvey {
    let radius = def.food_radius();
    let rect = around(tile, radius);
    let within = |other: TileRect| reach_to(tile, other).is_some_and(|d| d <= radius);
    let mut survey = FoodSurvey::default();
    for (at, grime) in fields.nonzero_in(FieldKind::Grime, rect) {
        mess_of(&mut survey, food.holds(at)).grime.push(grime);
    }
    for (at, litter) in fields.nonzero_in(FieldKind::Litter, rect) {
        mess_of(&mut survey, food.holds(at)).litter += litter as u32;
    }
    for &(_, bin, fill, rich) in &larder.bins {
        if within(bin) {
            mess_of(&mut survey, rich).bins.push(fill);
        }
    }
    for &(entity, shelf, rich) in &larder.shelves {
        if within(shelf)
            && let Ok(stock) = stocks.get(entity)
        {
            mess_of(&mut survey, rich)
                .shelves
                .push(edible_units(stock, def, data));
        }
    }
    survey
}

fn mess_of(survey: &mut FoodSurvey, rich: bool) -> &mut Mess {
    if rich {
        &mut survey.food_rooms
    } else {
        &mut survey.open
    }
}

// ---------------------------------------------------------------------------
// Where nests sit

/// What [`shelter`] reads.
pub struct SiteContext<'a> {
    pub grid: &'a Grid,
    pub site: &'a Site,
    pub index: &'a ObjectIndex,
    pub data: &'a GameData,
    /// Rooms that hold food, which nests prefer.
    pub food: FoodRooms<'a>,
}

/// How sheltered `tile` is as a nest site, or `None` if a nest cannot sit
/// there: outside the site, under an object, on an upper level with no
/// floor, or in front of something people use. Tiles scoring below
/// [`tuning::MIN_SHELTER`] are open ground and also `None`. A sheltered
/// tile in a room that holds food scores [`tuning::FOOD_ROOM_SHELTER`]
/// more.
pub fn shelter(ctx: &SiteContext, tile: TilePos) -> Option<i32> {
    if !ctx.site.contains(tile) || ctx.index.top_at(tile).is_some() {
        return None;
    }
    if tile.level > 0 && !ctx.grid.has_floor(tile) {
        return None;
    }
    let mut score = 0;
    score += tuning::WALL_SHELTER
        * tile
            .edges()
            .into_iter()
            .filter(|edge| ctx.grid.has_wall(*edge))
            .count() as i32;
    let orthogonal = [(0, -1), (1, 0), (0, 1), (-1, 0)];
    if orthogonal
        .iter()
        .any(|&(dx, dz)| !ctx.site.contains(tile.offset(dx, dz)))
    {
        score += tuning::EDGE_SHELTER;
    }
    let mut by_bin = false;
    let mut by_object = false;
    for dz in -1..=1 {
        for dx in -1..=1 {
            if (dx, dz) == (0, 0) {
                continue;
            }
            let Some(entity) = ctx.index.at(tile.offset(dx, dz), ObjectLayer::Standard) else {
                continue;
            };
            let Some(object) = ctx.index.get(entity) else {
                continue;
            };
            let Some(def) = ctx.data.object(&object.def) else {
                continue;
            };
            if def.kind == ObjectKind::Bin {
                by_bin = true;
            } else if def.blocks_movement {
                if in_front_of(tile, object) {
                    return None;
                }
                by_object = true;
            }
        }
    }
    if by_bin {
        score += tuning::BIN_SHELTER;
    }
    if by_object {
        score += tuning::OBJECT_SHELTER;
    }
    if score < tuning::MIN_SHELTER {
        return None;
    }
    if ctx.food.holds(tile) {
        score += tuning::FOOD_ROOM_SHELTER;
    }
    Some(score)
}

/// Whether `tile` is in the row of tiles just past `object`'s front, where
/// people stand to use it.
pub fn in_front_of(tile: TilePos, object: &PlacedObject) -> bool {
    let rect = footprint(object);
    if tile.level != rect.level {
        return false;
    }
    let facing = object.rotation.facing();
    let along_x = (rect.min_x..=rect.max_x).contains(&tile.x);
    let along_z = (rect.min_z..=rect.max_z).contains(&tile.z);
    match (facing.x, facing.y) {
        (0, 1) => along_x && tile.z == rect.max_z + 1,
        (0, -1) => along_x && tile.z == rect.min_z - 1,
        (1, 0) => along_z && tile.x == rect.max_x + 1,
        _ => along_z && tile.x == rect.min_x - 1,
    }
}

/// The best nest site in `area`: the most sheltered tile, then the one with
/// the most mess on it, then the nearest `centre`. Tiles closer than
/// `spacing` to any of `nests` are skipped.
pub fn best_site(
    ctx: &SiteContext,
    fields: &Fields,
    area: TileRect,
    centre: TilePos,
    nests: &[TilePos],
    spacing: i32,
) -> Option<TilePos> {
    let mut best: Option<((i32, u32, i32, i32, i32, Level), TilePos)> = None;
    for tile in area.tiles() {
        let crowded = nests.iter().any(|nest| {
            nest.level == tile.level
                && (nest.x - tile.x).abs().max((nest.z - tile.z).abs()) < spacing
        });
        if crowded {
            continue;
        }
        let Some(score) = shelter(ctx, tile) else {
            continue;
        };
        let mess =
            fields.get(FieldKind::Grime, tile) as u32 + fields.get(FieldKind::Litter, tile) as u32;
        let distance = (tile.x - centre.x).abs().max((tile.z - centre.z).abs());
        // Lower sorts first: most shelter, most mess, nearest, then position.
        let key = (
            -score,
            u32::MAX - mess,
            distance,
            tile.x,
            tile.z,
            tile.level,
        );
        if best.is_none_or(|(best_key, _)| key < best_key) {
            best = Some((key, tile));
        }
    }
    best.map(|(_, tile)| tile)
}

/// A new nest of `def` on `tile`, undiscovered.
pub fn new_nest(def: &PestDef, tile: TilePos, population: f32, now: u64) -> (Nest, Colony) {
    (
        Nest {
            pest: def.id.clone(),
            tile,
            population: population.round().max(1.0) as u16,
            discovered: false,
        },
        Colony {
            population: population.max(1.0),
            founded: now,
            ..default()
        },
    )
}

// ---------------------------------------------------------------------------
// Systems

/// Applies finished `ClearNest` jobs: the nest goes, and survivors may start
/// again nearby if the food that fed it is still there.
fn clear_nests(
    mut finished: MessageReader<JobFinished>,
    nests: Query<(&Nest, &Colony)>,
    world: Surroundings,
    fields: Res<Fields>,
    bins: Query<&Bin>,
    stocks: Query<&Stock>,
    wearing: Query<(), With<Condition>>,
    mut rng: ResMut<PestRng>,
    mut report: Option<ResMut<PestReport>>,
    mut commands: Commands,
) {
    let cleared: Vec<(Entity, JobId)> = finished
        .read()
        .filter(|done| done.spec.kind == JobKind::ClearNest)
        .filter_map(|done| done.spec.object.map(|nest| (nest, done.id)))
        .collect();
    if cleared.is_empty() {
        return;
    }
    let data = &world.data;
    let larder = Larder::gather(
        &world.index,
        data,
        world.rooms.as_deref(),
        &bins,
        &stocks,
        &wearing,
    );
    let Some(ctx) = world.sites(&larder) else {
        return;
    };
    let growth = world.growth();
    let mut tiles: Vec<TilePos> = nests.iter().map(|(nest, _)| nest.tile).collect();
    for (entity, id) in cleared {
        let Ok((nest, colony)) = nests.get(entity) else {
            continue;
        };
        if colony.job.is_some_and(|job| job != id) {
            continue;
        }
        tiles.retain(|tile| *tile != nest.tile);
        commands.entity(entity).despawn();
        if let Some(report) = report.as_mut() {
            report.nests_cleared += 1;
        }
        let Some(def) = data.pest(&nest.pest) else {
            continue;
        };
        let food = rules::food_in(
            &def.food,
            &survey_food(def, nest.tile, &fields, &larder, ctx.food, &stocks, data),
        );
        let PestArrival::Breeds { food: needed, .. } = def.arrival;
        let reseed = rules::scaled_chance(def.control.reseed_chance, growth);
        if food < needed || rng.0.f32() >= reseed {
            continue;
        }
        let survivors = (colony.population * def.control.survivors).max(tuning::MIN_SURVIVORS);
        let area = around(nest.tile, def.spread.radius);
        if let Some(tile) = best_site(&ctx, &fields, area, nest.tile, &tiles, def.spread.spacing) {
            debug!(
                "{} survivors of a cleared nest re-seed at {tile:?}",
                survivors
            );
            tiles.push(tile);
            commands.spawn((new_nest(def, tile, survivors, world.clock.tick), Replicated));
        }
    }
}

/// Every [`tuning::UPDATE_TICKS`]: food, growth, traps, damage, discovery.
fn update_nests(
    world: Surroundings,
    mut fields: ResMut<Fields>,
    mut nests: Query<(Entity, &mut Nest, &mut Colony)>,
    bins: Query<&Bin>,
    mut stocks: Query<&mut Stock>,
    wearing: Query<(), With<Condition>>,
    walkers: Query<&PeonMotion>,
    mut rng: ResMut<PestRng>,
    mut report: Option<ResMut<PestReport>>,
    mut eaten: MessageWriter<StockEaten>,
    mut chewed: MessageWriter<WearDamage>,
    mut commands: Commands,
) {
    if !world.clock.tick.is_multiple_of(tuning::UPDATE_TICKS) {
        return;
    }
    let (data, index) = (&world.data, &world.index);
    let days = tuning::UPDATE_TICKS as f32 / TICKS_PER_DAY as f32;
    let growth = world.growth();
    let larder = Larder::gather(
        index,
        data,
        world.rooms.as_deref(),
        &bins,
        &stocks.as_readonly(),
        &wearing,
    );
    let sites = world.sites(&larder);
    let food_rooms = larder.food(world.map.as_deref());
    // By where they sit, not by entity: entity ids differ between runs.
    let mut order: Vec<(TilePos, Entity)> = nests
        .iter()
        .map(|(entity, nest, _)| (nest.tile, entity))
        .collect();
    order.sort();
    let mut tiles: Vec<TilePos> = nests.iter().map(|(_, nest, _)| nest.tile).collect();
    for (_, entity) in order {
        let Ok((_, mut nest, mut colony)) = nests.get_mut(entity) else {
            continue;
        };
        let Some(def) = data.pest(&nest.pest) else {
            continue;
        };

        // Built over: the critters scuttle out to the nearest shelter, or
        // sit tight under it if there is none.
        if index.top_at(nest.tile).is_some()
            && let Some(ctx) = sites.as_ref()
        {
            let area = around(nest.tile, tuning::MOVE_RADIUS);
            if let Some(to) = best_site(ctx, &fields, area, nest.tile, &tiles, 1) {
                debug!("a nest moves out from under an object to {to:?}");
                tiles.retain(|tile| *tile != nest.tile);
                tiles.push(to);
                nest.tile = to;
            }
        }
        let tile = nest.tile;

        // Food and growth.
        let survey = survey_food(
            def,
            tile,
            &fields,
            &larder,
            food_rooms,
            &stocks.as_readonly(),
            data,
        );
        colony.food = rules::food_in(&def.food, &survey);
        let traps = larder.traps_near(tile, def.control.trap.radius);
        let factor = def.control.trap.growth.powi(traps as i32) * growth;
        let supported = rules::supported(colony.food, &def.growth);
        let mut population = rules::grow(colony.population, supported, &def.growth, factor, days);
        population -= def.control.trap.catch_per_day * traps as f32 * days;
        colony.population = population.max(0.0);
        if colony.population < tuning::DEAD_BELOW {
            debug!("nest at {tile:?} died out");
            commands.entity(entity).despawn();
            continue;
        }

        // Damage.
        let colony = &mut *colony;
        for damage in &def.damage {
            match damage {
                PestDamage::EatsStock {
                    reach,
                    per_critter_per_day,
                } => {
                    let bites = rules::take_whole(
                        &mut colony.eat_owed,
                        per_critter_per_day * colony.population,
                        days,
                    );
                    for _ in 0..bites {
                        let Some((object, good)) =
                            bite(tile, *reach, def, &larder, &mut stocks, data)
                        else {
                            // Nothing to eat in reach: no backlog builds up.
                            colony.eat_owed = 0.0;
                            break;
                        };
                        let value = data.good(&good).map_or(Money::ZERO, |g| g.wholesale);
                        if let Some(report) = report.as_mut() {
                            report.stock_eaten_today += 1;
                            report.stock_eaten_all_time += 1;
                            report.value_eaten_today += value;
                            report.value_eaten_all_time += value;
                        }
                        eaten.write(StockEaten {
                            nest: entity,
                            object,
                            good,
                            units: 1,
                        });
                    }
                }
                PestDamage::Fouls {
                    radius,
                    grime_per_critter_per_day,
                } => {
                    let points = rules::take_whole(
                        &mut colony.foul_owed,
                        grime_per_critter_per_day * colony.population,
                        days,
                    );
                    let area = around(tile, *radius);
                    for _ in 0..points {
                        let at = TilePos::new(
                            rng.0.i32(area.min_x..=area.max_x),
                            rng.0.i32(area.min_z..=area.max_z),
                            tile.level,
                        );
                        fields.add(FieldKind::Grime, at, 1);
                    }
                }
                PestDamage::Chews {
                    reach,
                    wear_per_critter_per_day,
                } => {
                    let victims: Vec<Entity> = larder
                        .wearing
                        .iter()
                        .filter(|(_, rect)| reach_to(tile, *rect).is_some_and(|d| d <= *reach))
                        .map(|(entity, _)| *entity)
                        .collect();
                    if victims.is_empty() {
                        continue;
                    }
                    let total = wear_per_critter_per_day * colony.population * days * 1000.0;
                    let milli = (total / victims.len() as f32).round() as u32;
                    if milli == 0 {
                        continue;
                    }
                    for object in victims {
                        chewed.write(WearDamage {
                            object,
                            milli,
                            cause: WearCause::Pests,
                        });
                    }
                }
            }
        }

        // Discovery.
        let mut discovered =
            nest.discovered || colony.population >= def.discovery.population as f32;
        if !discovered {
            let centre = tile.center();
            let floor = level_floor_y(tile.level);
            discovered = walkers.iter().any(|motion| {
                (motion.pos.y - floor).abs() < 1.5
                    && Vec2::new(motion.pos.x - centre.x, motion.pos.z - centre.z).length()
                        <= def.discovery.radius
            });
        }
        let shown = colony.population.round().clamp(1.0, u16::MAX as f32) as u16;
        if discovered && !nest.discovered {
            // Seen at last: now clients may have it.
            commands.entity(entity).remove::<Undiscovered>();
        }
        if nest.population != shown || nest.discovered != discovered {
            nest.population = shown;
            nest.discovered = discovered;
        }
    }
}

/// Takes one edible unit from the nearest stocked shelf within `reach`,
/// from its fullest edible slot. Returns the shelf and the good.
fn bite(
    tile: TilePos,
    reach: i32,
    def: &PestDef,
    larder: &Larder,
    stocks: &mut Query<&mut Stock>,
    data: &GameData,
) -> Option<(Entity, String)> {
    // Nearest first; between shelves as near, in the larder's order, which
    // is where they stand.
    let mut shelves: Vec<(i32, usize, Entity)> = larder
        .shelves
        .iter()
        .enumerate()
        .filter_map(|(i, (entity, rect, _))| {
            reach_to(tile, *rect)
                .filter(|d| *d <= reach)
                .map(|d| (d, i, *entity))
        })
        .collect();
    shelves.sort();
    for (_, _, entity) in shelves {
        let Ok(mut stock) = stocks.get_mut(entity) else {
            continue;
        };
        let fullest = stock
            .slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.units > 0 && is_edible(&slot.good, def, data))
            .max_by_key(|(index, slot)| (slot.units, std::cmp::Reverse(*index)))
            .map(|(index, _)| index);
        if let Some(index) = fullest {
            let slot = &mut stock.slots[index];
            slot.units -= 1;
            return Some((entity, slot.good.clone()));
        }
    }
    None
}

/// Once a game hour: new nests where the mess has fed them long enough,
/// and big nests seeding others.
fn breed_and_spread(
    world: Surroundings,
    fields: Res<Fields>,
    mut nests: Query<(Entity, &Nest, &mut Colony)>,
    bins: Query<&Bin>,
    stocks: Query<&Stock>,
    wearing: Query<(), With<Condition>>,
    mut breeding: ResMut<Breeding>,
    mut rng: ResMut<PestRng>,
    mut commands: Commands,
) {
    let clock = &world.clock;
    if clock.tick == 0 || !clock.tick.is_multiple_of(tuning::ARRIVAL_TICKS) {
        return;
    }
    let data = &world.data;
    let larder = Larder::gather(
        &world.index,
        data,
        world.rooms.as_deref(),
        &bins,
        &stocks,
        &wearing,
    );
    let Some(ctx) = world.sites(&larder) else {
        return;
    };
    let site = ctx.site;
    let growth = world.growth();
    let mut tiles: Vec<(String, TilePos)> = nests
        .iter()
        .map(|(_, nest, _)| (nest.pest.clone(), nest.tile))
        .collect();
    let all_tiles = |tiles: &[(String, TilePos)]| tiles.iter().map(|(_, t)| *t).collect::<Vec<_>>();

    // Spreading, oldest nests first.
    let mut parents: Vec<(u64, TilePos, Entity)> = nests
        .iter()
        .map(|(entity, nest, colony)| (colony.founded, nest.tile, entity))
        .collect();
    parents.sort();
    for (_, _, entity) in parents {
        let Ok((_, nest, mut colony)) = nests.get_mut(entity) else {
            continue;
        };
        let Some(def) = data.pest(&nest.pest) else {
            continue;
        };
        let spread = &def.spread;
        if colony.population < spread.population as f32
            || rng.0.f32() >= rules::scaled_chance(spread.chance_per_hour, growth)
        {
            continue;
        }
        let area = around(nest.tile, spread.radius);
        let taken = all_tiles(&tiles);
        let Some(tile) = best_site(&ctx, &fields, area, nest.tile, &taken, spread.spacing) else {
            continue;
        };
        let moving = colony.population * spread.share;
        colony.population -= moving;
        debug!("a nest at {:?} seeds another at {tile:?}", nest.tile);
        tiles.push((def.id.clone(), tile));
        commands.spawn((new_nest(def, tile, moving, clock.tick), Replicated));
    }

    // Arrival.
    for def in &data.pests {
        match &def.arrival {
            PestArrival::Breeds {
                food: needed,
                hours,
                chance_per_hour,
                population,
            } => {
                // Which windows have been fed long enough.
                let radius = def.food_radius().max(1);
                let mut ready: Vec<(f32, TilePos)> = Vec::new();
                for centre in windows(site, radius) {
                    let key = (def.id.clone(), centre);
                    let fed = tiles.iter().any(|(pest, tile)| {
                        *pest == def.id
                            && tile.level == centre.level
                            && (tile.x - centre.x).abs().max((tile.z - centre.z).abs()) <= radius
                    });
                    if fed {
                        breeding.hours.remove(&key);
                        continue;
                    }
                    let food = rules::food_in(
                        &def.food,
                        &survey_food(def, centre, &fields, &larder, ctx.food, &stocks, data),
                    );
                    if food < *needed {
                        breeding.hours.remove(&key);
                        continue;
                    }
                    let held = breeding.hours.entry(key).or_default();
                    *held += 1;
                    if *held as f32 >= *hours {
                        ready.push((food, centre));
                    }
                }
                // Windows overlap, so several may find the same spot. Each
                // spot is rolled for once an hour, richest windows first,
                // and traps near the spot make it less likely.
                ready.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
                let trap = &def.control.trap;
                let mut rolled: Vec<TilePos> = Vec::new();
                for (food, centre) in ready {
                    let taken = all_tiles(&tiles);
                    let area = around(centre, radius);
                    let Some(tile) =
                        best_site(&ctx, &fields, area, centre, &taken, def.spread.spacing)
                    else {
                        continue;
                    };
                    let near = |other: &TilePos| {
                        other.level == tile.level
                            && (other.x - tile.x).abs().max((other.z - tile.z).abs())
                                < def.spread.spacing
                    };
                    if rolled.iter().any(near) {
                        continue;
                    }
                    rolled.push(tile);
                    let traps = larder.traps_near(tile, trap.radius);
                    let chance = rules::scaled_chance(
                        chance_per_hour * trap.arrival.powi(traps as i32),
                        growth,
                    );
                    if rng.0.f32() >= chance {
                        continue;
                    }
                    breeding.hours.remove(&(def.id.clone(), centre));
                    debug!("{} arrive at {tile:?}, drawn by {food:.0} food", def.name);
                    tiles.push((def.id.clone(), tile));
                    commands.spawn((
                        new_nest(def, tile, *population as f32, clock.tick),
                        Replicated,
                    ));
                }
            }
        }
    }
}

/// Centres of the arrival windows: squares of `radius` around them, laid
/// `radius + 1` apart so they overlap, over every level of the site.
pub fn windows(site: &Site, radius: i32) -> impl Iterator<Item = TilePos> + use<> {
    let stride = (radius + 1).max(1) as usize;
    let first_x = radius.min(site.size_x / 2);
    let first_z = radius.min(site.size_z / 2);
    let (size_x, size_z) = (site.size_x, site.size_z);
    (0..site.levels).flat_map(move |level| {
        (first_z..size_z).step_by(stride).flat_map(move |z| {
            (first_x..size_x)
                .step_by(stride)
                .map(move |x| TilePos::new(x, z, level))
        })
    })
}

/// Discovered nests post a `ClearNest` job, once.
fn post_clear_jobs(
    clock: Res<GameClock>,
    data: Res<GameData>,
    mut board: ResMut<JobBoard>,
    mut nests: Query<(Entity, &Nest, &mut Colony)>,
) {
    if !clock.tick.is_multiple_of(tuning::UPDATE_TICKS) {
        return;
    }
    for (entity, nest, mut colony) in &mut nests {
        if !nest.discovered {
            continue;
        }
        // A done job is applied by `clear_nests` on the next tick; only a
        // cancelled or forgotten one is posted again.
        let live = colony.job.is_some_and(|id| {
            matches!(
                board.state(id),
                Some(JobState::Open | JobState::Claimed | JobState::Done)
            )
        });
        let moved = colony
            .job
            .and_then(|id| board.job(id))
            .is_some_and(|job| job.spec.tile != nest.tile);
        if moved && let Some(id) = colony.job {
            board.cancel(id);
        } else if live {
            // Raise the job as the nest grows, keeping its progress.
            let priority = rules::clear_priority(nest.population);
            if let Some(id) = colony.job
                && board
                    .job(id)
                    .is_some_and(|job| priority > job.spec.priority)
            {
                board.set_priority(id, priority);
            }
            continue;
        }
        let Some(def) = data.pest(&nest.pest) else {
            continue;
        };
        let id = board.post(JobSpec {
            kind: JobKind::ClearNest,
            tile: nest.tile,
            object: Some(entity),
            work: def.control.clear_work,
            priority: rules::clear_priority(nest.population),
        });
        colony.job = Some(id);
    }
}

/// A nest that goes for any reason other than its job takes its job with it.
fn cancel_clearing(
    remove: On<Remove<Colony>>,
    colonies: Query<&Colony>,
    board: Option<ResMut<JobBoard>>,
    role: Option<Res<Role>>,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    let (Ok(colony), Some(mut board)) = (colonies.get(remove.entity), board) else {
        return;
    };
    if let Some(id) = colony.job
        && matches!(board.state(id), Some(JobState::Open | JobState::Claimed))
    {
        board.cancel(id);
    }
}

/// Counts for the HUD, and a fresh page each game day.
fn refresh_report(clock: Res<GameClock>, nests: Query<&Nest>, report: Option<ResMut<PestReport>>) {
    let Some(mut report) = report else {
        return;
    };
    let day = clock.day();
    if report.day != day {
        report.day = day;
        report.stock_eaten_yesterday = std::mem::take(&mut report.stock_eaten_today);
        report.value_eaten_yesterday = std::mem::take(&mut report.value_eaten_today);
    }
    if !clock.tick.is_multiple_of(tuning::REPORT_TICKS) {
        return;
    }
    let mut next = report.clone();
    next.nests = 0;
    next.discovered = 0;
    next.population = 0;
    next.known_population = 0;
    for nest in &nests {
        next.nests += 1;
        next.population += nest.population as u32;
        if nest.discovered {
            next.discovered += 1;
            next.known_population += nest.population as u32;
        }
    }
    report.set_if_neq(next);
}

#[cfg(test)]
mod tests;
