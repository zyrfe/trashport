//! Object wear, breakdowns and the repair jobs they create.
//!
//! Headless. Shared types live in `protocol::wear`; this crate registers
//! them and owns the rules. Everything here runs on the server only, in
//! [`WearSystems`] on the fixed tick, with a seeded random source.
//!
//! - **Condition**: every placed object that sells or pumps (anything with a
//!   `Stock`, and fuel pumps), and every object with reasons of its own in
//!   `assets/data/breakdowns.ron` (the grill, the toilet, the jukebox: see
//!   `BreakdownDefs::wears`), gets a [`Condition`] and a server-only
//!   [`Upkeep`] holding the exact wear.
//! - **Wear** rises with use, slowly with age, faster when the tiles under
//!   and around the object are grimy ([`rules::grime_factor`]), and from
//!   outside damage such as pests chewing cables ([`WearDamage`]). A use is
//!   a sale (`Sold`) at the object, or a peon using it without buying
//!   anything (`ObjectUsed`: a toilet is used, not sold from). Fuel tanks
//!   wear with the fuel drawn out of them ([`tuning::TANK_LITRES_PER_USE`]),
//!   since fuel sales name the pump.
//! - **Research**: `Factor::WearRate` multiplies the wear from use, draws
//!   and age, not outside damage. A missing `Modifiers` is neutral.
//! - **Breakdown**: at or above [`RISKY_WEAR`] every use carries a growing
//!   chance of breaking ([`rules::break_chance`]); at [`MAX_WEAR`] the
//!   object breaks by itself. A broken object gets [`OutOfOrder`] and a
//!   [`Breakdown`] whose reason comes from `assets/data/breakdowns.ron`,
//!   and a `Repair` job at [`tuning::REPAIR_PRIORITY`].
//! - **Maintenance**: at or above [`SERVICE_WEAR`] a `Repair` job is posted
//!   at [`tuning::SERVICE_PRIORITY`]. A technician who gets there first
//!   saves the breakdown. There is never more than one job per object: when
//!   a serviced object breaks while its job is still unfinished, the job's
//!   priority is raised to repair priority in place, keeping any progress
//!   and the technician on it.
//! - **Repair**: when the job is done the object is fixed and its wear set
//!   low again ([`tuning::SERVICED_WEAR`], [`tuning::REPAIRED_WEAR`]).
//!
//! Priorities are from the shared scale, `protocol::grime::JobPriority`.
//! Tuning values are in [`tuning`].

pub mod rules;
mod save;
pub mod tuning;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use fields::Fields;
use jobs::{JobBoard, JobsSystems};
use net::{Role, is_server};
use protocol::build::{PlacedObject, footprint_rect};
use protocol::clock::GameClock;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{GoodKind, Sold, Stock};
use protocol::fields::FieldKind;
use protocol::jobs::{JobFinished, JobId, JobKind, JobSpec, JobState};
use protocol::peons::ObjectUsed;
use protocol::research::{Factor, Modifiers};
use protocol::wear::{
    Breakdown, Condition, MAX_WEAR, OutOfOrder, SERVICE_WEAR, WearDamage, WearReport,
};

pub struct WearPlugin;

/// The wear systems in [`clock::SimSet::Main`], after the job board's upkeep.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WearSystems;

impl Plugin for WearPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::WearSection>(app);
        app.replicate::<Condition>()
            .replicate::<OutOfOrder>()
            .replicate::<Breakdown>()
            .replicate_resource::<WearReport>()
            .add_message::<WearDamage>()
            // Registered by `economy`, `peons` and `jobs` too; registering
            // twice is harmless, and wear works without them.
            .add_message::<Sold>()
            .add_message::<ObjectUsed>()
            .add_message::<JobFinished>()
            .init_resource::<WearRng>()
            .add_observer(wear_stocked_object)
            .add_observer(wear_listed_object)
            .add_observer(cancel_repair)
            .add_systems(Startup, open_report.run_if(is_server))
            .configure_sets(
                FixedUpdate,
                WearSystems
                    .in_set(clock::UpkeepStep::Wear)
                    .after(JobsSystems),
            )
            .add_systems(
                FixedUpdate,
                (
                    apply_repairs,
                    wear_from_use,
                    wear_from_draws,
                    wear_from_damage,
                    wear_over_time,
                    post_repair_jobs,
                    refresh_report,
                )
                    .chain()
                    .in_set(WearSystems),
            );
    }
}

fn open_report(mut commands: Commands) {
    commands.spawn((
        WearReport {
            day: 1,
            ..default()
        },
        Replicated,
    ));
}

// ---------------------------------------------------------------------------
// State

/// The wear random source. Seeded, so runs repeat.
#[derive(Resource)]
pub struct WearRng(pub fastrand::Rng);

impl Default for WearRng {
    fn default() -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED))
    }
}

impl WearRng {
    /// The source seeded with `seed` mixed into the usual one, for runs of
    /// the same game with different luck.
    pub fn with_seed(seed: u64) -> Self {
        Self(fastrand::Rng::with_seed(tuning::SEED ^ seed))
    }
}

/// The server's side of an object's wear, beside its [`Condition`]. Not
/// replicated.
#[derive(Component, Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Upkeep {
    /// Exact wear, 0 to [`MAX_WEAR`]. [`Condition::wear`] is its whole part.
    pub wear: f32,
    /// How much faster it wears for the grime around it, at the last update.
    pub grime_factor: f32,
    pub broken: bool,
    /// The repair job, once posted, and whether it is urgent: posted for a
    /// breakdown, or a maintenance job raised when the object broke.
    pub job: Option<(JobId, bool)>,
    /// Litres in its fuel stock when last seen, for a tank; `None` until
    /// first seen and for objects that hold no fuel.
    pub fuel: Option<u32>,
}

impl Default for Upkeep {
    fn default() -> Self {
        Self {
            wear: 0.0,
            grime_factor: 1.0,
            broken: false,
            job: None,
            fuel: None,
        }
    }
}

/// Research's wear rate, neutral without research.
pub fn wear_rate(modifiers: Option<&Modifiers>) -> f32 {
    modifiers.map_or(1.0, |modifiers| modifiers.get(Factor::WearRate))
}

impl Upkeep {
    fn add(&mut self, wear: f32) {
        self.wear = (self.wear + wear).clamp(0.0, MAX_WEAR as f32);
    }
}

fn show(condition: &mut Mut<Condition>, upkeep: &Upkeep) {
    condition.set_if_neq(Condition {
        wear: rules::shown(upkeep.wear),
    });
}

/// Everything a breakdown touches.
struct Breaking<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    data: &'a GameData,
    rng: &'a mut fastrand::Rng,
    report: Option<&'a mut WearReport>,
    now: u64,
}

impl Breaking<'_, '_, '_> {
    fn break_down(&mut self, entity: Entity, object: &PlacedObject, upkeep: &mut Upkeep) {
        upkeep.broken = true;
        let reasons = self.data.breakdowns.reasons(&object.def);
        let reason = if reasons.is_empty() {
            tuning::FALLBACK_REASON.to_owned()
        } else {
            reasons[self.rng.usize(..reasons.len())].clone()
        };
        debug!("{} at {:?} {reason}", object.def, object.origin);
        self.commands.entity(entity).insert((
            OutOfOrder,
            Breakdown {
                reason,
                since: self.now,
            },
        ));
        if let Some(report) = self.report.as_deref_mut() {
            report.breakdowns_today += 1;
            report.breakdowns_all_time += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// Which objects wear

fn give_condition(entity: Entity, commands: &mut Commands) {
    commands
        .entity(entity)
        .insert_if_new((Condition::default(), Upkeep::default()));
}

/// Anything that sells wears.
fn wear_stocked_object(add: On<Add<Stock>>, role: Option<Res<Role>>, mut commands: Commands) {
    if role.is_some_and(|role| *role == Role::Server) {
        give_condition(add.entity, &mut commands);
    }
}

/// So do fuel pumps, which pump from tanks and hold no stock of their own,
/// and anything with breakdown reasons of its own: machines with moving
/// parts or heat that sell nothing, such as toilets and jukeboxes.
fn wear_listed_object(
    add: On<Add<PlacedObject>>,
    role: Option<Res<Role>>,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
    mut commands: Commands,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    let wears = objects
        .get(add.entity)
        .ok()
        .and_then(|object| data.object(&object.def))
        .is_some_and(|def| def.kind == ObjectKind::FuelPump || data.breakdowns.wears(&def.id));
    if wears {
        give_condition(add.entity, &mut commands);
    }
}

/// A bulldozed object takes its repair job with it.
fn cancel_repair(
    remove: On<Remove<Upkeep>>,
    upkeeps: Query<&Upkeep>,
    board: Option<ResMut<JobBoard>>,
    role: Option<Res<Role>>,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    let (Ok(upkeep), Some(mut board)) = (upkeeps.get(remove.entity), board) else {
        return;
    };
    if let Some((id, _)) = upkeep.job
        && matches!(board.state(id), Some(JobState::Open | JobState::Claimed))
    {
        board.cancel(id);
    }
}

// ---------------------------------------------------------------------------
// Systems

/// Finished `Repair` jobs fix their object and set its wear low again.
fn apply_repairs(
    mut finished: MessageReader<JobFinished>,
    mut objects: Query<(&mut Upkeep, &mut Condition)>,
    mut report: Option<ResMut<WearReport>>,
    mut commands: Commands,
) {
    for done in finished.read() {
        if done.spec.kind != JobKind::Repair {
            continue;
        }
        let Some(entity) = done.spec.object else {
            continue;
        };
        let Ok((mut upkeep, mut condition)) = objects.get_mut(entity) else {
            continue;
        };
        if upkeep.job.is_none_or(|(id, _)| id != done.id) {
            continue;
        }
        upkeep.wear = if upkeep.broken {
            tuning::REPAIRED_WEAR
        } else {
            tuning::SERVICED_WEAR
        };
        upkeep.broken = false;
        upkeep.job = None;
        show(&mut condition, &upkeep);
        commands.entity(entity).remove::<(OutOfOrder, Breakdown)>();
        if let Some(report) = report.as_mut() {
            report.repairs_today += 1;
            report.repairs_all_time += 1;
        }
    }
}

impl Breaking<'_, '_, '_> {
    /// `uses` uses of an object: wear at `factor`, and the chance of a
    /// breakdown.
    fn use_up(
        &mut self,
        entity: Entity,
        object: &PlacedObject,
        upkeep: &mut Upkeep,
        condition: &mut Mut<Condition>,
        uses: f32,
        rate: f32,
    ) {
        if upkeep.broken || uses <= 0.0 {
            return;
        }
        upkeep.add(rules::use_wear(uses, upkeep.grime_factor * rate));
        if self.rng.f64() < rules::break_chance_for(upkeep.wear, uses) {
            self.break_down(entity, object, upkeep);
        }
        show(condition, upkeep);
    }
}

/// Each sale wears the object it was made at and may break it, and so does
/// each use of an object that sells nothing.
fn wear_from_use(
    mut sold: MessageReader<Sold>,
    mut used: MessageReader<ObjectUsed>,
    mut objects: Query<(&PlacedObject, &mut Upkeep, &mut Condition)>,
    clock: Res<GameClock>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    mut rng: ResMut<WearRng>,
    mut report: Option<ResMut<WearReport>>,
    mut commands: Commands,
) {
    let rate = wear_rate(modifiers.as_deref());
    let mut breaking = Breaking {
        commands: &mut commands,
        data: &data,
        rng: &mut rng.0,
        report: report.as_deref_mut(),
        now: clock.tick,
    };
    for sale in sold.read() {
        let Ok((object, mut upkeep, mut condition)) = objects.get_mut(sale.object) else {
            continue;
        };
        let Some(good) = breaking.data.good(&sale.good) else {
            continue;
        };
        let uses = rules::uses(good.kind, sale.units);
        breaking.use_up(sale.object, object, &mut upkeep, &mut condition, uses, rate);
    }
    for use_ in used.read() {
        let Ok((object, mut upkeep, mut condition)) = objects.get_mut(use_.object) else {
            continue;
        };
        breaking.use_up(use_.object, object, &mut upkeep, &mut condition, 1.0, rate);
    }
}

/// Fuel drawn out of a tank wears it, as pumping wears the pump. Deliveries
/// add fuel and do not count.
fn wear_from_draws(
    mut tanks: Query<(Entity, &PlacedObject, &Stock, &mut Upkeep, &mut Condition), Changed<Stock>>,
    clock: Res<GameClock>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    mut rng: ResMut<WearRng>,
    mut report: Option<ResMut<WearReport>>,
    mut commands: Commands,
) {
    let rate = wear_rate(modifiers.as_deref());
    let mut breaking = Breaking {
        commands: &mut commands,
        data: &data,
        rng: &mut rng.0,
        report: report.as_deref_mut(),
        now: clock.tick,
    };
    // By where they stand, not by entity: entity ids differ between runs.
    let mut order: Vec<(build::ObjectKey, Entity)> = tanks
        .iter()
        .map(|(entity, object, ..)| (build::ObjectKey::of(object), entity))
        .collect();
    order.sort();
    for (_, entity) in order {
        let Ok((_, object, stock, mut upkeep, mut condition)) = tanks.get_mut(entity) else {
            continue;
        };
        let fuel_slots = stock.slots.iter().filter(|slot| {
            breaking
                .data
                .good(&slot.good)
                .is_some_and(|good| good.kind == GoodKind::Fuel)
        });
        let (litres, count) = fuel_slots.fold((0u32, 0usize), |(litres, count), slot| {
            (litres + slot.units, count + 1)
        });
        if count == 0 {
            continue;
        }
        let before = upkeep.fuel.replace(litres);
        if let Some(before) = before
            && litres < before
        {
            let uses = rules::tank_uses(before - litres);
            breaking.use_up(entity, object, &mut upkeep, &mut condition, uses, rate);
        }
    }
}

/// Outside damage, such as pests chewing cables.
fn wear_from_damage(
    mut damage: MessageReader<WearDamage>,
    mut objects: Query<(&mut Upkeep, &mut Condition)>,
) {
    for hit in damage.read() {
        if let Ok((mut upkeep, mut condition)) = objects.get_mut(hit.object) {
            upkeep.add(hit.milli as f32 / 1000.0);
            show(&mut condition, &upkeep);
        }
    }
}

/// Every [`tuning::UPDATE_TICKS`]: age, the grime around each object, and
/// breaking at the end of its life.
fn wear_over_time(
    clock: Res<GameClock>,
    data: Res<GameData>,
    fields: Res<Fields>,
    modifiers: Option<Res<Modifiers>>,
    mut objects: Query<(Entity, &PlacedObject, &mut Upkeep, &mut Condition)>,
    mut rng: ResMut<WearRng>,
    mut report: Option<ResMut<WearReport>>,
    mut commands: Commands,
) {
    if !clock.tick.is_multiple_of(tuning::UPDATE_TICKS) {
        return;
    }
    let rate = wear_rate(modifiers.as_deref());
    let mut breaking = Breaking {
        commands: &mut commands,
        data: &data,
        rng: &mut rng.0,
        report: report.as_deref_mut(),
        now: clock.tick,
    };
    let mut order: Vec<(build::ObjectKey, Entity)> = objects
        .iter()
        .map(|(entity, object, ..)| (build::ObjectKey::of(object), entity))
        .collect();
    order.sort();
    for (_, entity) in order {
        let Ok((_, object, mut upkeep, mut condition)) = objects.get_mut(entity) else {
            continue;
        };
        upkeep.grime_factor = rules::grime_factor(mean_grime_around(&fields, object));
        let factor = upkeep.grime_factor * rate;
        upkeep.add(rules::age_wear(tuning::UPDATE_TICKS, factor));
        if !upkeep.broken && upkeep.wear >= MAX_WEAR as f32 {
            breaking.break_down(entity, object, &mut upkeep);
        }
        show(&mut condition, &upkeep);
    }
}

/// Mean grime on the tiles under an object and the ring of tiles around it.
pub fn mean_grime_around(fields: &Fields, object: &PlacedObject) -> f32 {
    let mut rect = footprint_rect(object.origin, object.size);
    rect.min_x -= 1;
    rect.min_z -= 1;
    rect.max_x += 1;
    rect.max_z += 1;
    fields.sum_in(FieldKind::Grime, rect) as f32 / rect.area().max(1) as f32
}

/// Posts maintenance and repair jobs, one per object, and raises a
/// maintenance job to repair priority in place when its object breaks
/// before it was done.
fn post_repair_jobs(
    mut board: ResMut<JobBoard>,
    mut objects: Query<(Entity, &PlacedObject, &mut Upkeep)>,
) {
    // Posted in the order objects stand, so job ids come out the same way
    // every run.
    let mut order: Vec<(build::ObjectKey, Entity)> = objects
        .iter()
        .map(|(entity, object, _)| (build::ObjectKey::of(object), entity))
        .collect();
    order.sort();
    for (_, entity) in order {
        let Ok((entity, object, mut upkeep)) = objects.get_mut(entity) else {
            continue;
        };
        // Forget jobs withdrawn by someone else, or long gone.
        if let Some((id, _)) = upkeep.job
            && !matches!(
                board.state(id),
                Some(JobState::Open | JobState::Claimed | JobState::Done)
            )
        {
            upkeep.job = None;
        }
        let spec = |urgent: bool| JobSpec {
            kind: JobKind::Repair,
            tile: object.origin,
            object: Some(entity),
            work: if urgent {
                tuning::REPAIR_WORK
            } else {
                tuning::SERVICE_WORK
            },
            priority: if urgent {
                tuning::REPAIR_PRIORITY
            } else {
                tuning::SERVICE_PRIORITY
            },
        };
        match upkeep.job {
            None if upkeep.broken => {
                upkeep.job = Some((board.post(spec(true)), true));
            }
            None if upkeep.wear >= SERVICE_WEAR as f32 => {
                upkeep.job = Some((board.post(spec(false)), false));
            }
            Some((id, false))
                if upkeep.broken
                    && matches!(board.state(id), Some(JobState::Open | JobState::Claimed)) =>
            {
                board.set_priority(id, tuning::REPAIR_PRIORITY);
                upkeep.job = Some((id, true));
            }
            _ => {}
        }
    }
}

/// Counts for the HUD, and a fresh page each game day.
fn refresh_report(
    clock: Res<GameClock>,
    objects: Query<&Upkeep>,
    report: Option<ResMut<WearReport>>,
) {
    let Some(mut report) = report else {
        return;
    };
    let day = clock.day();
    if report.day != day {
        report.day = day;
        report.breakdowns_today = 0;
        report.repairs_today = 0;
    }
    if !clock.tick.is_multiple_of(tuning::UPDATE_TICKS) {
        return;
    }
    let mut next = report.clone();
    next.objects = 0;
    next.broken = 0;
    next.needs_service = 0;
    for upkeep in &objects {
        next.objects += 1;
        if upkeep.broken {
            next.broken += 1;
        } else if upkeep.wear >= SERVICE_WEAR as f32 {
            next.needs_service += 1;
        }
    }
    report.set_if_neq(next);
}

#[cfg(test)]
mod tests;
