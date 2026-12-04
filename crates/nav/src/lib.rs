//! Pathfinding over the tile grid: which tiles can be walked, routes between
//! them, and shared flow fields for busy destinations. Headless.
//!
//! # Rules
//!
//! - Level 0 is open ground: every tile inside the site is walkable unless a
//!   movement-blocking object covers it, floor or no floor. On upper levels a
//!   tile is walkable only if it has floor.
//! - A wall on the edge between two tiles blocks stepping across that edge.
//!   A doorway (a wall type with `passable` in `walls.ron`) does not: the
//!   orthogonal step through it is open. Its posts stand at both ends of its
//!   edge, so no diagonal step passes either end, and walkers go through the
//!   opening rather than clipping the frame.
//! - An object whose definition has `blocks_movement` blocks every tile of its
//!   rotated footprint. Others (the landing pad) leave their tiles walkable.
//! - Steps go to the 8 neighbours. A diagonal step is allowed only if both
//!   orthogonal routes around the corner are open, so it never cuts the
//!   corner of a blocked tile or slips past the end of a wall.
//! - Tiles kept clear by [`NavBlockers`] (a docked ship's hull) are not
//!   walkable either, exactly as if a blocking object stood there.
//! - Levels are joined only by links. Each column of a stairs object makes
//!   one (standard stairs one, wide stairs two side by side), from its entry
//!   tile on its own level to its landing tile on the level above, costing
//!   the real walking distance (six metres: [`STAIRS_COST`]). The stair tiles
//!   block walking on the lower level like any object; the walk over them is
//!   the link. [`NavGrid::link_step`] describes a link step in world space
//!   for walkers and the client.
//! - Walkers arrive at the port on the ground at the site's edge or on a
//!   landing pad. [`NavGrid::reaches_outdoors`] says whether a tile is joined
//!   to either.
//!
//! Costs are integers: [`STEP_COST`] for an orthogonal step, [`DIAGONAL_COST`]
//! for a diagonal one.
//!
//! # Use
//!
//! Read [`NavGrid`] with `Res<NavGrid>`: [`NavGrid::find_path`] and
//! [`NavGrid::find_path_to_any`] for individual routes, [`NavGrid::reachable`]
//! before committing to a destination, [`NavGrid::waypoints`] to turn a route
//! into straight walking segments. For destinations many agents share, take
//! `ResMut<FlowFields>` and call [`FlowFields::get`]. Remember
//! [`NavGrid::revision`] with a route and replan when it changes;
//! [`NavGrid::path_cost`] tells whether a stored route is still walkable.
//! All of these work across levels through stairs. For verdicts about what
//! can be reached at all, such as parked jobs, watch the much coarser
//! [`NavGrid::regions_revision`], or read [`RegionsChanged`].
//!
//! # Walking a link
//!
//! A route crosses stairs as one step between two consecutive tiles on
//! different levels, and [`NavGrid::waypoints`] keeps both, one after the
//! other. Walk from the centre of the first to the centre of the second in a
//! straight line, taking the height from [`LinkStep::height_at`]: flat for
//! the first half tile from the entry, rising evenly over the four stair
//! tiles, flat for the last half tile to the landing (going down, the same
//! in reverse). [`protocol::build::StairsLayout`] gives the same geometry
//! from the placed object alone, for clients, which have no map.
//!
//! # Searches
//!
//! Routes are exact: A* with the octile heuristic over precomputed step
//! masks, with a bucket queue as the open list. A query whose ends are in
//! different connected components returns `None` straight from the region
//! labels, without searching. When the goal is on another level, the
//! heuristic is the cost of the cheapest way through links on a coarse map
//! where each part of a level is open floor, so the search heads for the
//! right stairs. A flow field is a Dijkstra over the goal's component,
//! stored per chunk; [`FlowFields`] shares one per goal. A change the field
//! does not reach leaves it as it is, and one it does is repaired in
//! proportion to what changed (see [`FlowField`]).
//!
//! # Keeping current
//!
//! The server builds the map from the grid and the object index once the
//! site exists, then updates it incrementally: grid chunks named by
//! [`grid::ChunkChanged`] are re-read, and the footprints of placed objects
//! that were added or removed are re-checked. Only those tiles, one tile
//! around them, their chunks' regions and the small region graph are
//! recomputed, never the whole map.
//!
//! Updates run in [`NavSystems`], which is scheduled twice:
//!
//! - in `PostUpdate`, right after the grid flushes its changes and emits
//!   `ChunkChanged`. Build commands are applied in `Update`, so the map is
//!   current at the end of every frame, before the next frame's ticks run;
//! - in `FixedUpdate`, after the clock and before [`clock::SimSet::Main`], to
//!   pick up grid edits and object changes from the previous simulation tick.
//!
//! So agents planning in `SimSet::Main` never see a map older than the last
//! applied build command, even when several ticks run in one frame.

use bevy::ecs::entity::Entities;
use bevy::prelude::*;
use build::ObjectIndex;
use clock::SimSet;
use grid::{ChunkChanged, Grid};
use net::{Role, is_server};
use protocol::build::{PlacedObject, footprint_rect};
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::site::Site;

mod blockers;
mod flow;
mod links;
mod map;
mod query;
mod regions;
mod save;
mod search;
mod waypoints;

pub use blockers::NavBlockers;
pub use flow::{DEFAULT_FLOW_FIELD_CAPACITY, FlowField, FlowFields};
pub use links::{LinkKind, LinkStep};
pub use map::{Connectivity, NavChanges, NavGrid, NavSources};
pub use search::last_search_expanded;
pub use waypoints::WAYPOINT_CLEARANCE;

/// Cost of an orthogonal step.
pub const STEP_COST: u32 = 10;
/// Cost of a diagonal step, about `STEP_COST * sqrt(2)`.
pub const DIAGONAL_COST: u32 = 14;
/// Cost of climbing or descending standard stairs, entry to landing: their
/// walking length of six metres.
pub const STAIRS_COST: u32 = 6 * STEP_COST;

/// A route over tiles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavPath {
    /// Both ends included. Consecutive tiles are neighbours, or the two ends
    /// of a link.
    pub tiles: Vec<TilePos>,
}

impl NavPath {
    pub fn start(&self) -> Option<TilePos> {
        self.tiles.first().copied()
    }

    pub fn end(&self) -> Option<TilePos> {
        self.tiles.last().copied()
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }
}

/// The systems that keep [`NavGrid`] current. Server only. Order systems
/// that must see the latest map after this set; in `FixedUpdate` it already
/// runs before [`SimSet::Main`].
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NavSystems;

/// Server: what can reach what changed in this map update (see
/// [`NavGrid::regions_revision`]). Written in [`NavSystems`], so systems
/// after it read it in the same frame or tick. At most one per update.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionsChanged {
    /// [`NavGrid::regions_revision`] after the change.
    pub regions_revision: u64,
    /// [`NavGrid::revision`] after the change.
    pub revision: u64,
    /// Two tiles that could reach each other no longer can: re-check
    /// anything believed reachable.
    pub split: bool,
    /// Two tiles that could not reach each other now can: re-check anything
    /// believed unreachable.
    pub joined: bool,
    /// Which tiles reach outdoors may have changed beyond any split or join.
    pub outdoors: bool,
}

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::NavSection>(app);
        app.init_resource::<NavGrid>()
            .init_resource::<FlowFields>()
            .init_resource::<NavBlockers>()
            .init_resource::<PendingNavChanges>()
            .add_message::<RegionsChanged>()
            .add_observer(queue_inserted_object)
            .add_observer(queue_discarded_object)
            .configure_sets(
                FixedUpdate,
                NavSystems
                    .after(SimSet::Clock)
                    .before(SimSet::Main)
                    .run_if(is_server),
            )
            .configure_sets(
                PostUpdate,
                NavSystems.after(grid::flush_changes).run_if(is_server),
            )
            .add_systems(
                FixedUpdate,
                (collect_unflushed_chunks, sync_nav).chain().in_set(NavSystems),
            )
            .add_systems(
                PostUpdate,
                (collect_chunk_changes, sync_nav, save::take_saved_counters)
                    .chain()
                    .in_set(NavSystems),
            );
    }
}

/// Changes seen since the map was last updated.
#[derive(Resource, Default)]
struct PendingNavChanges(NavChanges);

fn is_server_role(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Server)
}

fn queue_inserted_object(
    insert: On<Insert<PlacedObject>>,
    objects: Query<&PlacedObject>,
    role: Option<Res<Role>>,
    mut pending: ResMut<PendingNavChanges>,
) {
    if !is_server_role(role) {
        return;
    }
    if let Ok(object) = objects.get(insert.entity) {
        pending.0.tiles(footprint_rect(object.origin, object.size));
    }
}

/// Runs before an object is removed or replaced, while its old footprint can
/// still be read.
fn queue_discarded_object(
    discard: On<Discard<PlacedObject>>,
    objects: Query<&PlacedObject>,
    role: Option<Res<Role>>,
    mut pending: ResMut<PendingNavChanges>,
) {
    if !is_server_role(role) {
        return;
    }
    if let Ok(object) = objects.get(discard.entity) {
        pending.0.tiles(footprint_rect(object.origin, object.size));
    }
}

/// A technician can finish a wall or door between two ticks of the same frame.
fn collect_unflushed_chunks(grid: Option<Res<Grid>>, mut pending: ResMut<PendingNavChanges>) {
    if let Some(grid) = grid && grid.is_changed() {
        for key in grid.pending_chunks() {
            pending.0.chunk(key);
        }
    }
}

fn collect_chunk_changes(
    mut changed: MessageReader<ChunkChanged>,
    mut pending: ResMut<PendingNavChanges>,
) {
    for ChunkChanged(key) in changed.read() {
        pending.0.chunk(*key);
    }
}

/// Builds the map once the site exists, then applies pending changes.
fn sync_nav(
    mut nav: ResMut<NavGrid>,
    mut pending: ResMut<PendingNavChanges>,
    mut fields: ResMut<FlowFields>,
    mut blockers: ResMut<NavBlockers>,
    entities: &Entities,
    site: Option<Res<Site>>,
    grid: Option<Res<Grid>>,
    objects: Option<Res<ObjectIndex>>,
    data: Option<Res<GameData>>,
    mut regions: MessageWriter<RegionsChanged>,
) {
    let before = nav.connectivity();
    sync_map(
        &mut nav,
        &mut pending,
        &mut fields,
        &mut blockers,
        entities,
        site,
        grid,
        objects,
        data,
    );
    let after = nav.connectivity();
    if after != before {
        regions.write(RegionsChanged {
            regions_revision: after.any,
            revision: nav.revision(),
            split: after.split != before.split,
            joined: after.joined != before.joined,
            outdoors: after.outdoors != before.outdoors,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_map(
    nav: &mut ResMut<NavGrid>,
    pending: &mut ResMut<PendingNavChanges>,
    fields: &mut ResMut<FlowFields>,
    blockers: &mut ResMut<NavBlockers>,
    entities: &Entities,
    site: Option<Res<Site>>,
    grid: Option<Res<Grid>>,
    objects: Option<Res<ObjectIndex>>,
    data: Option<Res<GameData>>,
) {
    // Keys whose entity is gone are cleared, so a despawned ship does not
    // leave its hull behind.
    let dead: Vec<Entity> = blockers
        .keys()
        .filter(|&key| !entities.contains(key))
        .collect();
    for key in dead {
        blockers.clear(key);
    }
    if blockers.has_changes() {
        blockers.take_changes(&mut pending.0);
    }
    let (Some(site), Some(grid)) = (site, grid) else {
        return;
    };
    let ready = nav.matches_site(&site);
    if ready && pending.0.is_empty() {
        return;
    }
    let no_objects = ObjectIndex::default();
    let no_data = GameData::default();
    let src = NavSources {
        site: &site,
        grid: &grid,
        objects: objects.as_deref().unwrap_or(&no_objects),
        data: data.as_deref().unwrap_or(&no_data),
    };
    if !ready {
        nav.remember_blocked(&pending.0);
        nav.rebuild(&src);
        pending.0.clear();
        fields.prune(nav);
        debug!(
            "nav: built {}x{} tiles on {} levels, {} regions",
            site.size_x,
            site.size_z,
            site.levels,
            nav.regions.total()
        );
        return;
    }
    let changes = std::mem::take(&mut pending.0);
    if nav.update(&src, &changes) {
        fields.prune_unrepairable(nav);
    }
}

#[cfg(test)]
mod tests;
