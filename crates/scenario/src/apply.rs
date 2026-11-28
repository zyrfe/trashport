//! Applying a scenario to a new world: its builds through the build rules,
//! then its starting conditions, then the wallet.

use std::fmt;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{BuildContext, BuildPlan, ObjectIndex};
use fields::Fields;
use protocol::build::BuildCommand;
use protocol::clock::GameClock;
use protocol::coords::{Level, Rotation, TilePos, TileRect, Vertex, WallRun};
use protocol::defs::{GameData, ObjectLayer};
use protocol::rooms::RoomCommand;
use rooms::RoomContext;
use protocol::economy::{Money, PortSettings, Stock, Wallet};
use protocol::fields::FieldKind;
use protocol::grime::Bin;
use protocol::peons::StaffCommand;
use protocol::scenario::{Offset, ScenarioBuild, ScenarioDef, ScenarioInfo, StartCondition};
use protocol::site::Site;
use protocol::wear::{Breakdown, Condition, MAX_WEAR, OutOfOrder};

/// A scenario that cannot be applied, naming the scenario and the step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioError {
    /// Scenario id.
    pub scenario: String,
    /// Which entry: "build step 3, Object `fuel_pump` at (17, -7)".
    pub entry: String,
    pub reason: String,
}

impl fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.entry.is_empty() {
            write!(
                f,
                "scenarios.ron: scenario `{}`: {}",
                self.scenario, self.reason
            )
        } else {
            write!(
                f,
                "scenarios.ron: scenario `{}`, {}: {}",
                self.scenario, self.entry, self.reason
            )
        }
    }
}

impl std::error::Error for ScenarioError {}

/// Staff a scenario hires in the first frame, and the balance the wallet is
/// left at once their fees are taken back out of the books.
#[derive(Resource, Clone, Debug)]
pub struct PendingHires {
    pub balance: Money,
    pub staff: u32,
}

/// Applies scenario `id` to the world and spawns its [`ScenarioInfo`].
/// Server only, before the first tick, on a world whose `Startup` has run.
pub fn apply_scenario(world: &mut World, id: &str) -> Result<(), ScenarioError> {
    let data = world.resource::<GameData>().clone();
    let Some(def) = data.scenario(id) else {
        let known: Vec<&str> = data
            .scenarios
            .scenarios
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        return Err(ScenarioError {
            scenario: id.to_owned(),
            entry: String::new(),
            reason: format!("no such scenario; scenarios.ron has {known:?}"),
        });
    };
    let error = |entry: String, reason: String| ScenarioError {
        scenario: def.id.clone(),
        entry,
        reason,
    };
    let anchor =
        anchor(world).ok_or_else(|| error(String::new(), "the site is not ready".into()))?;
    for (i, step) in def.build.iter().enumerate() {
        let entry = || format!("build step {}, {}", i + 1, describe_build(step));
        if let Some(command) = room_command(anchor, step) {
            designate(world, &command).map_err(|reason| error(entry(), reason))?;
            world.flush();
            continue;
        }
        let command =
            build_command(&data, anchor, step).map_err(|reason| error(entry(), reason))?;
        let plan = plan(world, &command).map_err(|reason| error(entry(), reason))?;
        build::apply_plan(world, &plan);
        // The economy gives stock and the wear crate condition to new
        // objects through deferred commands: apply them before the next step.
        world.flush();
    }
    let mut hires = 0;
    let mut fees = Money::ZERO;
    for (i, condition) in def.conditions.iter().enumerate() {
        let entry = || format!("condition {}, {}", i + 1, describe_condition(condition));
        match apply_condition(world, &data, anchor, condition) {
            Ok(Applied::Done) => {}
            Ok(Applied::Hire { count, fee }) => {
                hires += count;
                fees += fee;
            }
            Err(reason) => return Err(error(entry(), reason)),
        }
        world.flush();
    }
    let balance = def.wallet.unwrap_or_else(|| {
        world
            .get_resource::<Wallet>()
            .map_or(Money::ZERO, |w| w.balance)
    });
    if let Some(mut wallet) = world.get_resource_mut::<Wallet>() {
        // Enough for the hiring fees, which come back out of the books once
        // the staff are hired.
        wallet.balance = balance + fees;
    }
    if hires > 0 {
        world.insert_resource(PendingHires {
            balance,
            staff: hires,
        });
    }
    world.spawn((
        ScenarioInfo {
            id: def.id.clone(),
            name: def.name.clone(),
            intro: def.intro.clone(),
            applied: true,
        },
        Replicated,
    ));
    info!(
        "scenario `{}`: {} build steps, {} conditions, wallet {}",
        def.id,
        def.build.len(),
        def.conditions.len(),
        balance
    );
    Ok(())
}

/// The scenario's anchor: the site's start focus, rounded down.
pub fn anchor(world: &World) -> Option<TilePos> {
    let site = world.get_resource::<Site>()?;
    Some(anchor_of(site))
}

/// The anchor of a site: its start focus, rounded down, on the ground.
pub fn anchor_of(site: &Site) -> TilePos {
    TilePos::new(
        site.start_focus.0.floor() as i32,
        site.start_focus.1.floor() as i32,
        0,
    )
}

/// A tile relative to the anchor, on `level`.
pub fn tile_at(anchor: TilePos, offset: Offset, level: Level) -> TilePos {
    TilePos::new(anchor.x + offset.0, anchor.z + offset.1, level)
}

/// What the scenario's build steps would cost a player, in credits.
pub fn building_cost(data: &GameData, def: &ScenarioDef) -> Money {
    let mut total = 0;
    for step in &def.build {
        total += match step {
            ScenarioBuild::Floor {
                floor, from, to, ..
            } => {
                let tiles = ((from.0 - to.0).abs() + 1) * ((from.1 - to.1).abs() + 1);
                data.floor_id(floor)
                    .and_then(|id| data.floor(id))
                    .map_or(0, |d| d.cost * tiles as i64)
            }
            ScenarioBuild::Walls { wall, from, to, .. } => {
                let len = (from.0 - to.0).abs().max((from.1 - to.1).abs());
                data.wall_id(wall)
                    .and_then(|id| data.wall(id))
                    .map_or(0, |d| d.cost * len as i64)
            }
            ScenarioBuild::Object { object, .. } => data.object(object).map_or(0, |d| d.cost),
            ScenarioBuild::Room { room, from, to, .. } => {
                let tiles = ((from.0 - to.0).abs() + 1) * ((from.1 - to.1).abs() + 1);
                data.room_type(room)
                    .map_or(0, |d| d.cost_per_tile * tiles as i64)
            }
        };
    }
    Money::credits(total)
}

fn describe_build(step: &ScenarioBuild) -> String {
    match step {
        ScenarioBuild::Floor {
            floor, from, to, ..
        } => {
            format!("Floor `{floor}` from {from:?} to {to:?}")
        }
        ScenarioBuild::Walls { wall, from, to, .. } => {
            format!("Walls `{wall}` from {from:?} to {to:?}")
        }
        ScenarioBuild::Object { object, at, .. } => format!("Object `{object}` at {at:?}"),
        ScenarioBuild::Room { room, from, to, .. } => {
            format!("Room `{room}` from {from:?} to {to:?}")
        }
    }
}

fn describe_condition(condition: &StartCondition) -> String {
    match condition {
        StartCondition::Stock { at, good, .. } => format!("Stock of `{good}` at {at:?}"),
        StartCondition::Grime { from, to, .. } | StartCondition::Litter { from, to, .. } => {
            format!("{} from {from:?} to {to:?}", condition.label())
        }
        StartCondition::BinFill { at, .. }
        | StartCondition::Wear { at, .. }
        | StartCondition::Broken { at, .. } => format!("{} at {at:?}", condition.label()),
        StartCondition::Nest { at, pest, .. } => format!("Nest of `{pest}` at {at:?}"),
        StartCondition::Staff { role, count } => format!("Staff {count} {role:?}"),
        StartCondition::ResearchPoints(_)
        | StartCondition::LandingFee(_)
        | StartCondition::Open(_) => condition.label().to_owned(),
    }
}

/// The build command a step stands for, with its ids looked up.
pub fn build_command(
    data: &GameData,
    anchor: TilePos,
    step: &ScenarioBuild,
) -> Result<BuildCommand, String> {
    Ok(match step {
        ScenarioBuild::Floor {
            floor,
            from,
            to,
            level,
        } => {
            let floor = data
                .floor_id(floor)
                .ok_or_else(|| format!("no floor `{floor}` in floors.ron"))?;
            BuildCommand::PlaceFloor {
                rect: TileRect::from_corners(
                    tile_at(anchor, *from, *level),
                    tile_at(anchor, *to, *level),
                ),
                floor,
            }
        }
        ScenarioBuild::Walls {
            wall,
            from,
            to,
            level,
        } => {
            let wall = data
                .wall_id(wall)
                .ok_or_else(|| format!("no wall `{wall}` in walls.ron"))?;
            if from.0 != to.0 && from.1 != to.1 {
                return Err("a wall run must be straight, along x or along z".into());
            }
            if from == to {
                return Err("a wall run needs two different corners".into());
            }
            let a = tile_at(anchor, *from, *level);
            let b = tile_at(anchor, *to, *level);
            BuildCommand::PlaceWalls {
                run: WallRun::between(
                    Vertex::new(a.x, a.z, a.level),
                    Vertex::new(b.x, b.z, b.level),
                ),
                wall,
            }
        }
        ScenarioBuild::Object {
            object,
            at,
            turns,
            level,
        } => {
            if data.object(object).is_none() {
                return Err(format!("no object `{object}` in objects.ron"));
            }
            BuildCommand::PlaceObject {
                def: object.clone(),
                origin: tile_at(anchor, *at, *level),
                rotation: Rotation::quarter_turns(*turns),
            }
        }
        ScenarioBuild::Room { .. } => {
            return Err("a room is designated, not built: see `room_command`".into());
        }
    })
}

/// The room command a `Room` step stands for; `None` for any other step.
pub fn room_command(anchor: TilePos, step: &ScenarioBuild) -> Option<RoomCommand> {
    let ScenarioBuild::Room {
        room,
        from,
        to,
        level,
        name,
    } = step
    else {
        return None;
    };
    Some(RoomCommand::Designate {
        rect: TileRect::from_corners(tile_at(anchor, *from, *level), tile_at(anchor, *to, *level)),
        kind: room.clone(),
        name: name.clone(),
    })
}

/// Designates a room with the room rules, as the server would for a
/// player but with no owner and nothing charged.
fn designate(world: &mut World, command: &RoomCommand) -> Result<(), String> {
    let plan = {
        let ctx = RoomContext::from_world(world).ok_or("there are no rooms in this game")?;
        rooms::plan(&ctx, command).map_err(|reason| reason.to_string())?
    };
    rooms::apply_plan(world, &plan, None).ok_or("the room has no tiles")?;
    Ok(())
}

/// Validates a command with the build rules. Every tile or edge must
/// change: a scenario that only half builds a step is wrong.
fn plan(world: &World, command: &BuildCommand) -> Result<BuildPlan, String> {
    let ctx = BuildContext::from_world(world).ok_or("the site is not ready")?;
    let plan = build::plan(&ctx, command, None).map_err(|reason| reason.to_string())?;
    if let Some((target, reason)) = plan.skipped.first() {
        return Err(format!("{reason} at {target:?}"));
    }
    Ok(plan)
}

/// What applying a condition left to do.
enum Applied {
    Done,
    /// Staff to hire in the first frame, and what their fees come to.
    Hire {
        count: u32,
        fee: Money,
    },
}

/// The object covering a tile, standing objects first.
fn object_at(world: &World, tile: TilePos) -> Result<Entity, String> {
    let index = world.resource::<ObjectIndex>();
    index
        .at(tile, ObjectLayer::Standard)
        .or_else(|| index.at(tile, ObjectLayer::Ground))
        .ok_or_else(|| format!("nothing stands on tile ({}, {})", tile.x, tile.z))
}

/// The object covering `tile` that has a component `C`.
fn object_with<C: Component>(world: &World, tile: TilePos, what: &str) -> Result<Entity, String> {
    let index = world.resource::<ObjectIndex>();
    [ObjectLayer::Standard, ObjectLayer::Ground]
        .into_iter()
        .filter_map(|layer| index.at(tile, layer))
        .find(|&entity| world.get::<C>(entity).is_some())
        .ok_or_else(|| {
            let name = object_at(world, tile)
                .ok()
                .and_then(|e| index.get(e))
                .map_or_else(|| "nothing".to_owned(), |o| format!("`{}`", o.def));
            format!("{name} on tile ({}, {}) {what}", tile.x, tile.z)
        })
}

fn apply_condition(
    world: &mut World,
    data: &GameData,
    anchor: TilePos,
    condition: &StartCondition,
) -> Result<Applied, String> {
    match condition {
        StartCondition::Stock {
            at,
            level,
            good,
            units,
            price,
            auto_restock,
        } => {
            let entity =
                object_with::<Stock>(world, tile_at(anchor, *at, *level), "sells nothing")?;
            let def = data
                .good(good)
                .ok_or_else(|| format!("no good `{good}` in goods.ron"))?;
            let mut stock = world.get_mut::<Stock>(entity).expect("checked above");
            let slot = stock
                .slots
                .iter_mut()
                .find(|slot| slot.good == *good)
                .ok_or_else(|| format!("the object there does not stock `{good}`"))?;
            if let Some(units) = units {
                if *units > slot.capacity {
                    return Err(format!(
                        "{units} units is more than the slot holds ({})",
                        slot.capacity
                    ));
                }
                slot.units = *units;
            }
            if let Some(factor) = price {
                if !(factor.is_finite() && *factor >= 0.0) {
                    return Err(format!("price factor {factor} is not a price"));
                }
                slot.price = def.fair_price.scaled(*factor as f64);
            }
            if let Some(on) = auto_restock {
                slot.auto_restock = *on;
            }
        }
        StartCondition::Grime {
            from,
            to,
            level,
            amount,
            vary,
        } => {
            let rect = rect(world, anchor, *from, *to, *level)?;
            let mut fields = world
                .get_resource_mut::<Fields>()
                .ok_or("there are no grime fields in this game")?;
            for tile in rect.tiles() {
                let wobble = if *vary == 0 {
                    0
                } else {
                    (scatter(tile) % (2 * *vary as u32 + 1)) as i32 - *vary as i32
                };
                let value = (*amount as i32 + wobble).clamp(0, u8::MAX as i32) as u8;
                fields.set(FieldKind::Grime, tile, value);
            }
        }
        StartCondition::Litter {
            from,
            to,
            level,
            pieces,
            every,
        } => {
            if *every == 0 {
                return Err("`every` must be at least 1".into());
            }
            let rect = rect(world, anchor, *from, *to, *level)?;
            let mut fields = world
                .get_resource_mut::<Fields>()
                .ok_or("there are no litter fields in this game")?;
            for tile in rect.tiles() {
                if scatter(tile).is_multiple_of(*every as u32) {
                    fields.set(FieldKind::Litter, tile, *pieces);
                }
            }
        }
        StartCondition::BinFill { at, level, fill } => {
            let entity = object_with::<Bin>(world, tile_at(anchor, *at, *level), "is not a bin")?;
            let mut bin = world.get_mut::<Bin>(entity).expect("checked above");
            if *fill > bin.capacity {
                return Err(format!(
                    "{fill} pieces is more than the bin holds ({})",
                    bin.capacity
                ));
            }
            bin.fill = *fill;
        }
        StartCondition::Wear { at, level, wear } => {
            if *wear > MAX_WEAR {
                return Err(format!("wear {wear} is above the most, {MAX_WEAR}"));
            }
            let entity =
                object_with::<wear::Upkeep>(world, tile_at(anchor, *at, *level), "does not wear")?;
            let mut upkeep = world
                .get_mut::<wear::Upkeep>(entity)
                .expect("checked above");
            upkeep.wear = *wear as f32;
            let shown = wear::rules::shown(upkeep.wear);
            if let Some(mut condition) = world.get_mut::<Condition>(entity) {
                condition.wear = shown;
            }
        }
        StartCondition::Broken { at, level, reason } => {
            if reason.trim().is_empty() {
                return Err("a breakdown needs a reason".into());
            }
            let entity = object_with::<wear::Upkeep>(
                world,
                tile_at(anchor, *at, *level),
                "does not wear, so cannot break",
            )?;
            let now = world.get_resource::<GameClock>().map_or(0, |c| c.tick);
            world
                .get_mut::<wear::Upkeep>(entity)
                .expect("checked above")
                .broken = true;
            world.entity_mut(entity).insert((
                OutOfOrder,
                Breakdown {
                    reason: reason.clone(),
                    since: now,
                },
            ));
        }
        StartCondition::Nest {
            at,
            level,
            pest,
            population,
            discovered,
        } => {
            let def = data
                .pest(pest)
                .ok_or_else(|| format!("no pest `{pest}` in pests.ron"))?;
            let tile = tile_at(anchor, *at, *level);
            if !world.resource::<Site>().contains(tile) {
                return Err(format!("tile ({}, {}) is outside the site", tile.x, tile.z));
            }
            if *population == 0 {
                return Err("a nest needs a population".into());
            }
            let now = world.get_resource::<GameClock>().map_or(0, |c| c.tick);
            let (mut nest, colony) = pests::new_nest(def, tile, *population as f32, now);
            nest.discovered = *discovered;
            world.spawn((nest, colony, Replicated));
        }
        StartCondition::Staff { role, count } => {
            let def = data
                .staff(*role)
                .ok_or_else(|| format!("nobody to hire as {role:?} in staff.ron"))?;
            let fee = def.hire_fee.times(*count);
            let mut messages = world
                .get_resource_mut::<Messages<FromClient<StaffCommand>>>()
                .ok_or("there are no staff in this game")?;
            for _ in 0..*count {
                messages.write(FromClient {
                    client_id: ClientId::Server,
                    message: StaffCommand::Hire { role: *role },
                });
            }
            return Ok(Applied::Hire { count: *count, fee });
        }
        StartCondition::ResearchPoints(points) => {
            if !(points.is_finite() && *points >= 0.0) {
                return Err(format!("{points} research points"));
            }
            let mut lab = world
                .get_resource_mut::<research::Lab>()
                .ok_or("there is no research in this game")?;
            lab.points += *points as f64;
            lab.dirty = true;
        }
        StartCondition::LandingFee(fee) => {
            if fee.is_negative() {
                return Err("the landing fee cannot be negative".into());
            }
            world
                .get_resource_mut::<PortSettings>()
                .ok_or("there is no landing fee in this game")?
                .landing_fee = *fee;
        }
        StartCondition::Open(open) => {
            world
                .get_resource_mut::<PortSettings>()
                .ok_or("there is no sign in this game")?
                .open = *open;
        }
    }
    Ok(Applied::Done)
}

/// The rectangle between two offsets, which must be inside the site.
fn rect(
    world: &World,
    anchor: TilePos,
    from: Offset,
    to: Offset,
    level: Level,
) -> Result<TileRect, String> {
    let a = tile_at(anchor, from, level);
    let b = tile_at(anchor, to, level);
    let site = world.resource::<Site>();
    if !site.contains(a) || !site.contains(b) {
        return Err("the rectangle runs outside the site".into());
    }
    Ok(TileRect::from_corners(a, b))
}

/// A number for a tile that looks random and is the same every run.
pub fn scatter(tile: TilePos) -> u32 {
    let mut h = (tile.x as u32).wrapping_mul(0x9E37_79B1)
        ^ (tile.z as u32).wrapping_mul(0x85EB_CA77)
        ^ (tile.level as u32).wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scatter_is_stable_and_spread() {
        let a = scatter(TilePos::new(3, 4, 0));
        assert_eq!(a, scatter(TilePos::new(3, 4, 0)));
        assert_ne!(a, scatter(TilePos::new(4, 3, 0)));
        // About a third of tiles are picked by `every: 3`.
        let rect = TileRect::from_corners(TilePos::new(0, 0, 0), TilePos::new(29, 29, 0));
        let picked = rect
            .tiles()
            .filter(|&t| scatter(t).is_multiple_of(3))
            .count();
        assert!((240..360).contains(&picked), "{picked} of 900");
    }

    #[test]
    fn offsets_are_from_the_anchor() {
        let site = Site {
            map: "x".into(),
            size_x: 100,
            size_z: 100,
            levels: 1,
            start_focus: (40.7, 30.2),
        };
        let anchor = anchor_of(&site);
        assert_eq!(anchor, TilePos::new(40, 30, 0));
        assert_eq!(tile_at(anchor, (-3, 5), 0), TilePos::new(37, 35, 0));
    }
}
