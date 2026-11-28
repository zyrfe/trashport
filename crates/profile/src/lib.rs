//! The port's profile: reputation, class (gas station up to full-service spaceport), and the objectives that raise it.
//!
//! Shared types live in `protocol::profile`; this crate registers them and
//! owns the rules. Everything here runs on the server only, in
//! [`ProfileSystems`] on the fixed tick, before research.
//!
//! - **Reputation** drifts toward a target ([`rules::approach`]): a base
//!   plus one weighted term per signal ([`ReputationSignal`]). Ship service
//!   and customer mood are judged on recent events that fade over about a
//!   game day; cleanliness, breakdowns and pests on the port as it is now.
//!   Customer mood counts only complaints about service ([`outcome`]):
//!   filth and broken machines are judged by their own terms, not twice.
//!   A signal whose system is not in the game is absent and counts nothing.
//! - **Appeal** is what built objects add, per `port_classes.ron`, with
//!   diminishing returns per kind, times `Factor::Appeal`, plus
//!   `Bonus::Appeal`.
//! - **Class.** When every objective of the next class holds at once the
//!   port is promoted, its rewards are granted (once: a class is never lost,
//!   so it is never reached twice) and clients hear a [`ClassReached`]. One
//!   class per update at most.
//! - **Traffic.** [`PortProfile::traffic_tier`] is the class's tier, and
//!   [`PortProfile::traffic_multiplier`] the product of the class's
//!   multiplier, appeal, reputation and `Factor::ShipArrivalRate`. This
//!   crate only publishes them; ship arrivals apply them.
//!
//! The profile is worked out every [`tuning::UPDATE_TICKS`]. Tuning values
//! are in [`tuning`].

pub mod rules;
mod save;
pub mod tuning;

use std::collections::{BTreeMap, HashMap};

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::is_server;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{Ledger, Money};
use protocol::grime::Cleanliness;
use protocol::peons::{Peon, PeonRole, PeonStatus, Thought};
use protocol::pests::{Nest, PestReport};
use protocol::profile::{
    ClassRank, ClassReached, ClassRecord, PortProfile, PortStats, ReputationTerm,
};
use protocol::rooms::{Room, RoomStatus};
use protocol::research::{
    Bonus, Factor, Modifiers, MoneyOutcome, MoneyReason, MoneyRequest, ResearchState,
};
use protocol::ships::Traffic;
use protocol::wear::{OutOfOrder, WearReport};
use research::ResearchSystems;
use rules::{Judged, Tally};

pub struct ProfilePlugin;

/// The profile's systems in [`clock::SimSet::Late`], before research.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProfileSystems;

impl Plugin for ProfilePlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::ProfileSection>(app);
        app.replicate_resource::<PortProfile>()
            .add_server_message::<ClassReached>(Channel::Ordered)
            .init_resource::<Tracker>()
            .add_systems(Startup, open_profile.run_if(is_server))
            .configure_sets(
                FixedUpdate,
                ProfileSystems
                    .in_set(clock::SimStep::Standing)
                    .before(ResearchSystems),
            )
            .add_systems(
                FixedUpdate,
                (count_customers, count_ships, update_profile, pay_promotions)
                    .chain()
                    .in_set(ProfileSystems),
            );
    }
}

/// What the profile remembers between updates. Server only.
#[derive(Resource, Debug, serde::Serialize, serde::Deserialize)]
pub struct Tracker {
    pub reputation: f32,
    pub class: ClassRank,
    pub history: Vec<ClassRecord>,
    /// Recent ship visits, good and bad.
    pub ships: Tally,
    /// Recent customer outcomes: satisfied, and complaints.
    pub customers: Tally,
    /// `Traffic` at the last count, to see what changed.
    seen_traffic: Option<Traffic>,
    /// The thought last counted per customer, by when it started.
    #[serde(with = "protocol::save::entity_keys")]
    counted: HashMap<Entity, u64>,
    last_update: Option<u64>,
    /// Promotions decided and not yet announced.
    pending: Vec<ClassRank>,
    /// Class grants not yet paid, because nothing has booked them yet.
    pub unpaid_grants: Vec<(ClassRank, Money)>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            reputation: tuning::START_REPUTATION,
            class: ClassRank::FIRST,
            history: Vec::new(),
            ships: Tally::default(),
            customers: Tally::default(),
            seen_traffic: None,
            counted: HashMap::new(),
            last_update: None,
            pending: Vec::new(),
            unpaid_grants: Vec::new(),
        }
    }
}

/// A customer's thought that says how the service went: good, bad, or
/// neither.
///
/// Complaints about the state of the port (filth, slipping, a broken
/// machine) are neither: the `Cleanliness` and `Breakdowns` terms already
/// judge the port on exactly those, so counting them here too would punish
/// one dirty floor twice.
pub fn outcome(thought: Thought) -> Option<bool> {
    if thought.is_good() {
        Some(true)
    } else if thought.is_bad() && !judged_elsewhere(thought) {
        Some(false)
    } else {
        None
    }
}

/// Complaints another reputation term already covers.
pub fn judged_elsewhere(thought: Thought) -> bool {
    matches!(
        thought,
        Thought::Disgusted | Thought::Slipped | Thought::Broken
    )
}

/// Whether a peon is a paying visitor (crew or passenger) rather than staff.
fn is_customer(peon: &Peon) -> bool {
    peon.role.is_customer()
}

// ---------------------------------------------------------------------------
// Systems

fn open_profile(mut commands: Commands, data: Res<GameData>, mut tracker: ResMut<Tracker>) {
    if let Err(err) = rules::validate(&data) {
        panic!("port_classes.ron: {err}");
    }
    tracker.history = vec![ClassRecord {
        class: ClassRank::FIRST,
        day: 1,
        tick: 0,
    }];
    // Every term from the start, absent or neutral until the first update.
    let terms = vec![
        rules::ship_service(None),
        rules::customer_mood(&Tally::default()),
        rules::cleanliness(None),
        rules::breakdowns(None, 0),
        rules::pests(false, 0),
        rules::research(0.0),
    ];
    let profile = compose(
        &data,
        &tracker,
        terms,
        PortStats::default(),
        &Modifiers::default(),
        &[],
    );
    commands.spawn((profile, Replicated));
}

/// Counts each new satisfied thought or complaint of a customer.
fn count_customers(
    peons: Query<(Entity, &Peon, &PeonStatus), Changed<PeonStatus>>,
    all: Query<(), With<PeonStatus>>,
    mut tracker: ResMut<Tracker>,
) {
    let tracker = &mut *tracker;
    for (entity, peon, status) in &peons {
        let Some(thought) = status.thought else {
            continue;
        };
        if !is_customer(peon) || tracker.counted.get(&entity) == Some(&status.thought_started) {
            continue;
        }
        match outcome(thought) {
            Some(true) => tracker.customers.good += 1.0,
            Some(false) => tracker.customers.bad += 1.0,
            None => continue,
        }
        tracker.counted.insert(entity, status.thought_started);
    }
    if tracker.counted.len() > 256 {
        tracker.counted.retain(|entity, _| all.contains(*entity));
    }
}

/// Counts ship outcomes since the last tick.
fn count_ships(traffic: Option<Res<Traffic>>, mut tracker: ResMut<Tracker>) {
    let Some(traffic) = traffic else {
        return;
    };
    let tracker = &mut *tracker;
    if let Some(seen) = &tracker.seen_traffic {
        if seen == &*traffic {
            return;
        }
        rules::tally_traffic(&mut tracker.ships, seen, &traffic);
    } else {
        rules::tally_traffic(&mut tracker.ships, &Traffic::default(), &traffic);
    }
    tracker.seen_traffic = Some(traffic.clone());
}

/// Everything the profile reads from other areas. Any of it may be absent.
#[derive(SystemParam)]
struct Signals<'w, 's> {
    traffic: Option<Res<'w, Traffic>>,
    ledger: Option<Res<'w, Ledger>>,
    cleanliness: Option<Res<'w, Cleanliness>>,
    wear: Option<Res<'w, WearReport>>,
    pest_report: Option<Res<'w, PestReport>>,
    research: Option<Res<'w, ResearchState>>,
    modifiers: Option<Res<'w, Modifiers>>,
    objects: Query<'w, 's, &'static PlacedObject>,
    broken: Query<'w, 's, (), (With<OutOfOrder>, With<PlacedObject>)>,
    nests: Query<'w, 's, &'static Nest>,
    peons: Query<'w, 's, &'static Peon>,
    rooms: Query<'w, 's, (&'static Room, &'static RoomStatus)>,
}

impl Signals<'_, '_> {
    fn stats(&self, data: &GameData) -> PortStats {
        let mut objects = BTreeMap::new();
        let mut landing_pads = 0;
        for object in &self.objects {
            *objects.entry(object.def.clone()).or_insert(0) += 1;
            if data.object(&object.def).map(|def| def.kind) == Some(ObjectKind::LandingPad) {
                landing_pads += 1;
            }
        }
        PortStats {
            ships_served: self.traffic.as_ref().map_or(0, |t| t.refuelled),
            cash_earned: self.ledger.as_ref().map_or(Money::ZERO, |ledger| {
                ledger.all_time.revenue() + ledger.all_time.landing_fees
            }),
            landing_pads,
            staff: self
                .peons
                .iter()
                .filter(|peon| matches!(peon.role, PeonRole::Staff { .. }))
                .count() as u32,
            research_completed: self
                .research
                .as_ref()
                .map_or(0, |r| r.completed.len() as u32),
            objects,
            working_rooms: self.working_rooms(),
        }
    }

    /// Working rooms by type, from the replicated room components.
    fn working_rooms(&self) -> BTreeMap<String, u32> {
        let mut working = BTreeMap::new();
        for (room, status) in &self.rooms {
            if status.working {
                *working.entry(room.kind.clone()).or_insert(0) += 1;
            }
        }
        working
    }

    fn terms(&self, tracker: &Tracker, modifiers: &Modifiers) -> Vec<ReputationTerm> {
        let pests_present = self.pest_report.is_some() || !self.nests.is_empty();
        let nests_found = self.nests.iter().filter(|nest| nest.discovered).count() as u32;
        vec![
            rules::ship_service(self.traffic.as_ref().map(|_| &tracker.ships)),
            rules::customer_mood(&tracker.customers),
            rules::cleanliness(self.cleanliness.as_deref()),
            rules::breakdowns(self.wear.as_deref(), self.broken.iter().count() as u32),
            rules::pests(pests_present, nests_found),
            rules::research(modifiers.get(Bonus::Reputation)),
        ]
    }
}

/// The published profile from the tracker and this update's readings.
fn compose(
    data: &GameData,
    tracker: &Tracker,
    terms: Vec<ReputationTerm>,
    stats: PortStats,
    modifiers: &Modifiers,
    completed: &[String],
) -> PortProfile {
    let defs = &data.profile;
    let (appeal, appeal_sources) = rules::appeal(defs, &stats.objects, modifiers);
    let rewards = defs.class(tracker.class).map(|class| &class.rewards);
    let traffic_factors = rules::traffic(
        rewards.map_or(1.0, |r| r.traffic_multiplier),
        appeal,
        tracker.reputation,
        modifiers.get(Factor::ShipArrivalRate),
    );
    let objectives = rules::objectives_toward(
        defs,
        tracker.class.next(),
        &Judged {
            stats: &stats,
            reputation: tracker.reputation,
            appeal,
            completed,
        },
    );
    let reputation_target = rules::reputation_target(&terms);
    PortProfile {
        reputation: tracker.reputation,
        reputation_target,
        reputation_terms: terms,
        appeal,
        appeal_sources,
        class: tracker.class,
        objectives,
        traffic_tier: rewards.map_or(1, |r| r.traffic_tier),
        traffic_multiplier: traffic_factors.product(),
        traffic_factors,
        stats,
        history: tracker.history.clone(),
    }
}

/// Works out the profile, and promotes the port if the next class's
/// objectives all hold.
fn update_profile(
    clock: Res<GameClock>,
    data: Res<GameData>,
    signals: Signals,
    mut tracker: ResMut<Tracker>,
    profile: Option<ResMut<PortProfile>>,
) {
    let now = clock.tick;
    let elapsed = match tracker.last_update {
        Some(last) if now < last + tuning::UPDATE_TICKS => return,
        Some(last) => now - last,
        None => 0,
    };
    tracker.last_update = Some(now);
    let tracker = &mut *tracker;
    tracker.ships.decay(elapsed, tuning::MEMORY_TAU_TICKS);
    tracker.customers.decay(elapsed, tuning::MEMORY_TAU_TICKS);

    let modifiers = signals.modifiers.as_deref().cloned().unwrap_or_default();
    let completed = signals
        .research
        .as_ref()
        .map(|r| r.completed.clone())
        .unwrap_or_default();
    let terms = signals.terms(tracker, &modifiers);
    let target = rules::reputation_target(&terms);
    tracker.reputation = rules::approach(tracker.reputation, target, elapsed);
    let stats = signals.stats(&data);

    let mut next = compose(&data, tracker, terms, stats, &modifiers, &completed);
    let promoted = !next.objectives.is_empty() && next.objectives.iter().all(|o| o.met);
    if promoted {
        let class = tracker.class.next();
        info!(
            "port promoted to {} on day {}",
            data.profile.class_name(class),
            clock.day()
        );
        tracker.class = class;
        tracker.history.push(ClassRecord {
            class,
            day: clock.day(),
            tick: now,
        });
        tracker.pending.push(class);
        next = compose(
            &data,
            tracker,
            next.reputation_terms,
            next.stats,
            &modifiers,
            &completed,
        );
    }
    if let Some(mut profile) = profile {
        profile.set_if_neq(next);
    }
}

/// Tells the clients about each promotion and pays its grant. A grant
/// nobody books is held and offered again each tick until it is.
fn pay_promotions(world: &mut World) {
    let pending = std::mem::take(&mut world.resource_mut::<Tracker>().pending);
    for class in pending {
        let Some(def) = world.resource::<GameData>().profile.class(class).cloned() else {
            continue;
        };
        let grant = def.rewards.grant;
        if grant > Money::ZERO {
            world
                .resource_mut::<Tracker>()
                .unpaid_grants
                .push((class, grant));
        }
        world.write_message(ToClients {
            targets: SendTargets::All,
            message: ClassReached {
                class,
                name: def.name.clone(),
                grant,
                traffic_tier: def.rewards.traffic_tier,
            },
        });
    }
    let unpaid = std::mem::take(&mut world.resource_mut::<Tracker>().unpaid_grants);
    let mut still_unpaid = Vec::new();
    for (class, grant) in unpaid {
        let outcome = research::money::request(
            world,
            MoneyRequest::grant(grant, MoneyReason::ClassGrant(class)),
        );
        if outcome != MoneyOutcome::Paid {
            still_unpaid.push((class, grant));
        }
    }
    world.resource_mut::<Tracker>().unpaid_grants = still_unpaid;
}

#[cfg(test)]
mod tests;
