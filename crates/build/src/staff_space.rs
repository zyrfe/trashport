//! Clearance for the worker at a counter or cooker, including the edges
//! between their standing position and the equipment they operate.
use super::*;
use protocol::coords::TileRect;
use protocol::rooms::Side;

fn standing_tiles(ctx: &BuildContext, station: &PlacedObject) -> Option<TileRect> {
    let def = ctx.data.object(&station.def)?;
    let pose = ctx.metas.staff_pose(station, def)?;
    // A worker centred on a tile seam needs room on both sides of it.
    let radius = Vec3::new(0.24, 0.0, 0.24);
    let tile = |pos| TilePos::from_world(pos, station.origin.level);
    Some(TileRect::from_corners(
        tile(pose.pos - radius),
        tile(pose.pos + radius),
    ))
}

fn crosses_workspace(edge: Edge, standing: TileRect, station: &PlacedObject) -> bool {
    let [a, b] = edge.tiles();
    (standing.contains(a) && (standing.contains(b) || station.covers(b)))
        || (standing.contains(b) && station.covers(a))
}

// Staff operate these stations from immediately beside their footprint.
// Use the build context's planned occupancy for the reverse checks too.
fn nearby_stations<'a>(
    ctx: &'a BuildContext,
    tile: TilePos,
) -> impl Iterator<Item = (&'a PlacedObject, TileRect)> {
    Side::ALL
        .into_iter()
        .map(move |side| side.neighbour(tile))
        .filter_map(|near| ctx.object_at(near, ObjectLayer::Standard))
        .filter_map(|entity| ctx.object(entity))
        .filter_map(|station| Some((station, standing_tiles(ctx, station)?)))
}

pub(super) fn station_needs_tile(ctx: &BuildContext, tile: TilePos) -> bool {
    nearby_stations(ctx, tile).any(|(_, standing)| standing.contains(tile))
}

pub(super) fn wall_blocks_station(ctx: &BuildContext, edge: Edge) -> bool {
    edge.tiles().into_iter().any(|tile| {
        nearby_stations(ctx, tile)
            .any(|(station, standing)| crosses_workspace(edge, standing, station))
    })
}

pub(super) fn check_station(
    ctx: &BuildContext,
    object: &PlacedObject,
) -> Result<(), BuildRejection> {
    if ctx.blocks_movement(object) && object.tiles().any(|tile| station_needs_tile(ctx, tile)) {
        return Err(BuildRejection::StaffSpaceBlocked);
    }
    if let Some(standing) = standing_tiles(ctx, object) {
        for tile in standing.tiles() {
            if !ctx.site.contains(tile) || (tile.level > 0 && !ctx.has_floor(tile)) {
                return Err(BuildRejection::StaffPositionNeedsFloor);
            }
            if stairs::blocker_at(ctx, tile).is_some() {
                return Err(BuildRejection::StaffSpaceBlocked);
            }
            if tile
                .edges()
                .into_iter()
                .any(|edge| crosses_workspace(edge, standing, object) && ctx.has_wall(edge))
            {
                return Err(BuildRejection::WallBlocksStaffPosition);
            }
        }
    }
    Ok(())
}
