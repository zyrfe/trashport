//! Stairs: where they may stand, and what they protect while they do.
//!
//! Stairs stand on level `L` and climb to `L + 1` (see
//! [`protocol::build::StairsLayout`]). Their tiles block walking on `L`;
//! walkers use the entry tile in front and the landing tile behind, on
//! `L + 1`. A wide flight is two columns side by side, each with its own
//! entry and landing, and every rule below holds for each column.
//!
//! **The stairwell is cut automatically.** Placing stairs removes the floor
//! from the four tiles above them on `L + 1`, in the same command, so the
//! player can lay a whole upper floor first and drop stairs in anywhere.
//! The cut is validated like any removal: it is refused if something stands
//! there, if a floor on `L + 2` rests on it, or if it would cut away the end
//! of other stairs. Bulldozing the stairs leaves the hole; the player can
//! floor it again.
//!
//! While stairs stand: no floor in the stairwell, the landing (and on upper
//! levels the entry) keeps its floor, and nothing that blocks movement may
//! stand on the entry or landing, nor a solid wall across the front edge (on
//! `L`) or the back edge (on `L + 1`), nor anything across the stairwell. A
//! doorway across the front or back edge is fine: the walk up goes through
//! it. Walls on `L + 1` may run along the sides of the stairwell, which
//! holds them up like floor; bulldozing the stairs is refused while such a
//! wall has nothing else under it. A doorway may not open onto the
//! stairwell from the side.

use std::fmt;

use bevy::prelude::*;
use protocol::build::{PlacedObject, StairsLayout, footprint_rect};
use protocol::coords::{Edge, TilePos, TileRect};
use protocol::defs::{ObjectKind, ObjectLayer};

use crate::{BuildContext, BuildRejection};

/// Why stairs cannot go somewhere, or why something else cannot go where
/// stairs need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StairsRejection {
    /// The site has no level above the stairs.
    NoLevelAbove,
    /// The tile in front of the stairs is outside the site.
    FootOutside,
    /// The tile in front of the stairs, on an upper level, has no floor.
    FootNoFloor,
    /// Something that blocks movement stands in front of the stairs.
    FootBlocked(String),
    /// A wall runs across the front edge of the stairs.
    FootWall,
    /// The landing tile behind the stairs is outside the site.
    TopOutside,
    /// The landing tile behind the stairs, on the level above, has no floor.
    TopNoFloor,
    /// Something that blocks movement stands on the landing.
    TopBlocked(String),
    /// A wall runs across the back edge of the stairs on the level above.
    TopWall,
    /// Something stands in the stairwell, the tiles above the stairs.
    StairwellObject(String),
    /// The stairwell's floor holds up a floor two levels up.
    StairwellHoldsFloor,
    /// A wall on the level above runs across the stairwell.
    StairwellWall,
    /// The stairwell would cut away the end of other stairs.
    StairwellCutsStairs,
    /// Floor cannot go in a stairwell while the stairs stand.
    Stairwell,
    /// The tile is the entry or landing of stairs and must keep its floor.
    ServesStairs,
    /// The wall or object would block the entry or landing of stairs.
    BlocksStairs,
    /// A doorway upstairs would open onto the stairwell from the side.
    StairwellDoorway,
}

impl fmt::Display for StairsRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StairsRejection::NoLevelAbove => write!(f, "Stairs need a level above"),
            StairsRejection::FootOutside => {
                write!(f, "The foot of the stairs is outside the site")
            }
            StairsRejection::FootNoFloor => write!(f, "Needs floor at the foot of the stairs"),
            StairsRejection::FootBlocked(name) => {
                write!(f, "{name} blocks the foot of the stairs")
            }
            StairsRejection::FootWall => write!(f, "A wall blocks the foot of the stairs"),
            StairsRejection::TopOutside => write!(f, "The top of the stairs is outside the site"),
            StairsRejection::TopNoFloor => write!(f, "Needs floor at the top of the stairs"),
            StairsRejection::TopBlocked(name) => write!(f, "{name} blocks the top of the stairs"),
            StairsRejection::TopWall => write!(f, "A wall blocks the top of the stairs"),
            StairsRejection::StairwellObject(name) => {
                write!(f, "{name} is in the way above the stairs")
            }
            StairsRejection::StairwellHoldsFloor => {
                write!(f, "The floor above the stairs holds up the level above it")
            }
            StairsRejection::StairwellWall => {
                write!(f, "A wall upstairs runs across the stairwell")
            }
            StairsRejection::StairwellCutsStairs => {
                write!(f, "The stairwell would cut off other stairs")
            }
            StairsRejection::Stairwell => write!(f, "Stairs climb through here"),
            StairsRejection::ServesStairs => write!(f, "Stairs lead here"),
            StairsRejection::BlocksStairs => write!(f, "Would block the stairs"),
            StairsRejection::StairwellDoorway => {
                write!(f, "A doorway upstairs would open onto the stairwell")
            }
        }
    }
}

impl From<StairsRejection> for BuildRejection {
    fn from(reason: StairsRejection) -> Self {
        BuildRejection::Stairs(reason)
    }
}

/// Stairs found near a tile or edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StairsRef {
    pub entity: Entity,
    pub layout: StairsLayout,
}

impl BuildContext<'_> {
    /// Whether a placed object is stairs.
    pub fn is_stairs(&self, object: &PlacedObject) -> bool {
        self.data
            .object(&object.def)
            .is_some_and(|def| def.kind == ObjectKind::Stairs)
    }

    /// Whether a placed object keeps walkers off its tiles. Unknown
    /// definitions block, as the map does.
    pub fn blocks_movement(&self, object: &PlacedObject) -> bool {
        self.data
            .object(&object.def)
            .is_none_or(|def| def.blocks_movement)
    }

    /// The stairs standing on `tile`, if any.
    pub fn stairs_on(&self, tile: TilePos) -> Option<StairsRef> {
        [ObjectLayer::Standard, ObjectLayer::Ground]
            .into_iter()
            .filter_map(|layer| self.objects.at(tile, layer))
            .find_map(|entity| {
                let object = self.objects.get(entity)?;
                self.is_stairs(object).then(|| StairsRef {
                    entity,
                    layout: StairsLayout::of(object),
                })
            })
    }

    /// The stairs whose stairwell `tile` is: stairs on the level below,
    /// directly underneath.
    pub fn stairs_below(&self, tile: TilePos) -> Option<StairsRef> {
        let below = tile.level.checked_sub(1)?;
        self.stairs_on(tile.with_level(below))
            .filter(|stairs| stairs.layout.stairwell().any(|t| t == tile))
    }

    /// Every stairs with a column whose entry or landing is `tile`.
    pub fn stairs_ending_at(&self, tile: TilePos) -> Vec<StairsRef> {
        let mut found = Vec::new();
        let levels = [Some(tile.level), tile.level.checked_sub(1)];
        for level in levels.into_iter().flatten() {
            for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let Some(stairs) = self.stairs_on(tile.with_level(level).offset(dx, dz)) else {
                    continue;
                };
                let layout = stairs.layout;
                let ends = layout.columns().any(|c| c.entry == tile || c.landing == tile);
                if ends && !found.contains(&stairs) {
                    found.push(stairs);
                }
            }
        }
        found
    }

    /// Whether `edge` is where a column of stairs is walked onto or off:
    /// its front edge on the stairs' level, or its back edge at the top.
    pub fn is_stairs_end(&self, edge: Edge) -> bool {
        edge.tiles().into_iter().any(|tile| {
            self.stairs_ending_at(tile).iter().any(|s| {
                s.layout.front_edges().any(|e| e == edge) || s.layout.back_edges().any(|e| e == edge)
            })
        })
    }

    /// Whether `edge` runs across a stairwell, between two of its tiles.
    pub fn crosses_stairwell(&self, edge: Edge) -> bool {
        let [a, b] = edge.tiles();
        matches!(
            (self.stairs_below(a), self.stairs_below(b)),
            (Some(x), Some(y)) if x == y
        )
    }

    /// Whether a solid wall on `edge` would cut stairs off: across the
    /// front edge of a column, across a back edge at the top, or across a
    /// stairwell.
    pub fn edge_blocks_stairs(&self, edge: Edge) -> bool {
        self.is_stairs_end(edge) || self.crosses_stairwell(edge)
    }

    /// Whether a wall of type `wall` on `edge` would cut stairs off. A
    /// doorway across the foot or the top is a way through, not a block.
    pub fn wall_blocks_stairs(&self, edge: Edge, wall: protocol::build::WallId) -> bool {
        self.crosses_stairwell(edge) || (!self.data.wall_passable(wall) && self.is_stairs_end(edge))
    }

    /// Whether a wall on an upper level has something under one side:
    /// floor, or a stairwell, whose stairs hold up the walls along it.
    pub fn wall_supported(&self, edge: Edge) -> bool {
        edge.level == 0
            || edge
                .tiles()
                .into_iter()
                .any(|tile| self.grid.has_floor(tile) || self.stairs_below(tile).is_some())
    }
}

/// Checks stairs about to be placed, beyond the checks every object gets.
/// Returns the stairwell tiles whose floor must be cut away.
pub fn check_stairs_placement(
    ctx: &BuildContext,
    object: &PlacedObject,
) -> Result<Vec<TilePos>, BuildRejection> {
    let layout = StairsLayout::of(object);
    let footprint = footprint_rect(object.origin, object.size);
    if !ctx.site.has_level(layout.top_level()) {
        return Err(StairsRejection::NoLevelAbove.into());
    }

    for column in layout.columns() {
        // The foot. A doorway across it is fine; a wall is not.
        let entry = column.entry;
        if !ctx.site.contains(entry) {
            return Err(StairsRejection::FootOutside.into());
        }
        if entry.level > 0 && !ctx.grid.has_floor(entry) {
            return Err(StairsRejection::FootNoFloor.into());
        }
        if let Some(name) = blocker_at(ctx, entry) {
            return Err(StairsRejection::FootBlocked(name).into());
        }
        if ctx.has_solid_wall(column.front_edge()) {
            return Err(StairsRejection::FootWall.into());
        }

        // The top.
        let landing = column.landing;
        if !ctx.site.contains(landing) {
            return Err(StairsRejection::TopOutside.into());
        }
        if !ctx.grid.has_floor(landing) {
            return Err(StairsRejection::TopNoFloor.into());
        }
        if let Some(name) = blocker_at(ctx, landing) {
            return Err(StairsRejection::TopBlocked(name).into());
        }
        if ctx.has_solid_wall(column.back_edge()) {
            return Err(StairsRejection::TopWall.into());
        }
    }

    // The stairwell above.
    let mut cuts = Vec::new();
    for tile in layout.stairwell() {
        if !ctx.site.contains(tile) {
            return Err(BuildRejection::OutOfBounds);
        }
        if let Some(entity) = ctx.objects.top_at(tile) {
            return Err(StairsRejection::StairwellObject(ctx.object_name(entity)).into());
        }
        if !ctx.grid.has_floor(tile) {
            continue;
        }
        if ctx.site.has_level(tile.level + 1) && ctx.grid.has_floor(tile.with_level(tile.level + 1))
        {
            return Err(StairsRejection::StairwellHoldsFloor.into());
        }
        if !ctx.stairs_ending_at(tile).is_empty() {
            return Err(StairsRejection::StairwellCutsStairs.into());
        }
        cuts.push(tile);
    }
    let top = layout.top_level();
    let above = TileRect {
        level: top,
        ..footprint
    };
    if above.interior_edges().any(|edge| ctx.grid.has_wall(edge)) {
        return Err(StairsRejection::StairwellWall.into());
    }
    // A doorway upstairs may stand across the top, but not open onto the
    // hole anywhere else round the stairwell.
    let backs: Vec<Edge> = layout.back_edges().collect();
    for tile in layout.stairwell() {
        for edge in tile.edges() {
            let [a, b] = edge.tiles();
            let boundary = above.contains(a) != above.contains(b);
            if boundary && !backs.contains(&edge) && ctx.is_doorway(edge) {
                return Err(StairsRejection::StairwellDoorway.into());
            }
        }
    }
    Ok(cuts)
}

/// Checks that stairs can be bulldozed: no wall upstairs is held up only by
/// their stairwell.
pub fn check_stairs_removal(ctx: &BuildContext, stairs: StairsRef) -> Result<(), BuildRejection> {
    for tile in stairs.layout.stairwell() {
        for edge in tile.edges() {
            if !ctx.grid.has_wall(edge) {
                continue;
            }
            let held = edge.tiles().into_iter().any(|side| {
                ctx.grid.has_floor(side)
                    || ctx
                        .stairs_below(side)
                        .is_some_and(|other| other.entity != stairs.entity)
            });
            if !held {
                return Err(BuildRejection::SupportsWall);
            }
        }
    }
    Ok(())
}

/// The name of a movement-blocking object on `tile`, if one stands there.
pub(crate) fn blocker_at(ctx: &BuildContext, tile: TilePos) -> Option<String> {
    [ObjectLayer::Standard, ObjectLayer::Ground]
        .into_iter()
        .filter_map(|layer| ctx.objects.at(tile, layer))
        .find(|&entity| {
            ctx.objects
                .get(entity)
                .is_some_and(|object| ctx.blocks_movement(object))
        })
        .map(|entity| ctx.object_name(entity))
}

/// Whether a movement-blocking object at `object` would stand on the entry
/// or landing of stairs.
pub(crate) fn object_blocks_stairs(ctx: &BuildContext, object: &PlacedObject) -> bool {
    ctx.blocks_movement(object)
        && object
            .tiles()
            .any(|tile| !ctx.stairs_ending_at(tile).is_empty())
}
