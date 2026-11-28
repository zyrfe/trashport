//! The guide: an ordered list of goals that introduces the game's mechanics, each with a typed condition, a hint and a reward.
//!
//! Headless. Shared types live in `protocol::guide`; this crate registers
//! them and owns the rules. Everything here runs on the server only.
//!
//! - **Opt-in.** A game has a guide when its `scenario::StartingScenario`
//!   says so; a bare simulation app has none, so the other areas' tests see
//!   no rewards. With a guide, `guide.ron` is checked when the game opens
//!   ([`rules::validate`]) and the replicated [`GuideState`] is spawned.
//! - **Which steps.** A step tagged for other scenarios is skipped
//!   automatically and left out of the game's guide entirely; a
//!   prerequisite left out counts as skipped.
//! - **Opening.** A chapter's steps open when every step of the chapters
//!   before it is done or skipped, each once its prerequisites are done or
//!   skipped and its `when` (if any) holds. A step whose condition already
//!   holds when it opens is done at once, and so on down the chain in the
//!   same update.
//! - **Checking.** Every [`tuning::UPDATE_TICKS`], in `SimSet::Late` after
//!   reputation and research, the conditions of the active steps are judged
//!   from simulation state ([`rules::judge`]): replicated resources and
//!   components, the nav map for what customers can reach, and the port
//!   profile's own judgement of class objectives. Done is permanent.
//! - **Rewards** are paid through `MoneyRequest` with
//!   `MoneyReason::GuideReward`, which the economy books under `rewards`;
//!   one nobody books is held and offered again each update. Every client
//!   hears a [`GuideStepCompleted`].
//! - **Skipping.** [`GuideCommand`]s from any player, applied in the frame
//!   between staff and research commands and published at once. A skipped step pays
//!   nothing, even if reopened and done later.
//! - **Retiring.** Once every step is done or skipped the guide is
//!   `finished` and stops checking; the port's class objectives take over.

pub mod rules;
mod save;
pub mod tuning;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::ObjectIndex;
use content::ModelMetas;
use nav::NavGrid;
use net::is_server;
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::defs::GameData;
use protocol::economy::{Ledger, Money, PortSettings, Stock};
use protocol::feedback::CommandRejected;
use protocol::grime::Cleanliness;
use protocol::guide::{
    GuideChapter, GuideCommand, GuidePointer, GuideState, GuideStep, GuideStepCompleted,
    StepProgress, StepState,
};
use protocol::peons::StaffRoster;
use protocol::profile::PortProfile;
use protocol::research::{MoneyOutcome, MoneyReason, MoneyRequest, ResearchState};
use protocol::scenario::ScenarioInfo;
use protocol::ships::Traffic;
use protocol::wear::OutOfOrder;
use research::ResearchSystems;
use rules::{Facts, ObjectFact};

pub struct GuidePlugin;

/// The guide's update in [`clock::SimSet::Late`], after research.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GuideSystems;

impl Plugin for GuidePlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::GuideSection>(app);
        app.replicate_resource::<GuideState>()
            .add_client_message::<GuideCommand>(Channel::Ordered)
            .add_server_message::<GuideStepCompleted>(Channel::Ordered)
            .init_resource::<Guide>()
            .add_systems(
                PostStartup,
                open_guide
                    .after(scenario::ScenarioSystems)
                    .after(::save::LoadSystems)
                    .run_if(is_server),
            )
            .add_systems(
                Update,
                // Between staff and research commands: every command step
                // that can refuse a command writes the same rejections.
                receive_guide_commands
                    .after(clock::CommandStep::Staff)
                    .before(clock::CommandStep::Research)
                    .run_if(is_server),
            )
            .configure_sets(
                FixedUpdate,
                GuideSystems
                    .in_set(clock::SimStep::Standing)
                    .after(ResearchSystems),
            )
            .add_systems(FixedUpdate, update_guide.in_set(GuideSystems));
    }
}

// ---------------------------------------------------------------------------
// State

/// One step of this game's guide, server side.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StepRecord {
    pub id: String,
    /// Index in `guide.ron`'s steps.
    pub def: usize,
    /// Index of its chapter in `guide.ron`'s chapters.
    pub chapter: usize,
    pub state: StepState,
    /// Tick it became active, the last time it did.
    pub activated: Option<u64>,
    /// It has been skipped, so it pays nothing.
    pub forfeit: bool,
    pub progress: Option<StepProgress>,
    pub pointer: GuidePointer,
}

/// The authoritative guide, server only. Published to [`GuideState`].
#[derive(Resource, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    /// The game has a guide.
    pub enabled: bool,
    /// The scenario it was opened for.
    pub scenario: String,
    /// This game's steps, in `guide.ron` order.
    pub steps: Vec<StepRecord>,
    pub dismissed: bool,
    last_update: Option<u64>,
    /// Rewards not yet booked, by step.
    pub unpaid: Vec<(String, Money)>,
    announce: Vec<GuideStepCompleted>,
}

impl Guide {
    /// A guide for `scenario`: every step of `data` offered in it, locked.
    pub fn new(data: &GameData, scenario: &str) -> Self {
        let defs = &data.guide;
        let steps = defs
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| step.offered_in(scenario))
            .map(|(i, step)| StepRecord {
                id: step.id.clone(),
                def: i,
                chapter: defs.chapter_index(&step.chapter).unwrap_or(usize::MAX),
                state: StepState::Locked,
                activated: None,
                forfeit: false,
                progress: None,
                pointer: GuidePointer::Nothing,
            })
            .collect();
        Self {
            enabled: true,
            scenario: scenario.to_owned(),
            steps,
            ..default()
        }
    }

    pub fn step(&self, id: &str) -> Option<&StepRecord> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// Every step is done or skipped.
    pub fn finished(&self) -> bool {
        self.steps
            .iter()
            .all(|s| matches!(s.state, StepState::Done | StepState::Skipped))
    }

    /// Whether a step may open: its chapter is next, its prerequisites are
    /// done or skipped (or not in this game).
    fn may_open(&self, data: &GameData, index: usize) -> bool {
        let record = &self.steps[index];
        let settled = |s: &StepRecord| matches!(s.state, StepState::Done | StepState::Skipped);
        let earlier_done = self
            .steps
            .iter()
            .filter(|s| s.chapter < record.chapter)
            .all(settled);
        earlier_done
            && data.guide.steps[record.def]
                .requires
                .iter()
                .all(|req| self.step(req).is_none_or(settled))
    }

    /// Opens what may open and judges what is active, until nothing more
    /// changes. Returns whether anything did.
    pub fn advance(&mut self, data: &GameData, facts: &Facts) -> bool {
        if !self.enabled || self.dismissed {
            return false;
        }
        let mut changed = false;
        // Each pass settles at least one step, or stops.
        for _ in 0..=self.steps.len() {
            let mut moved = false;
            for i in 0..self.steps.len() {
                let def = &data.guide.steps[self.steps[i].def];
                if self.steps[i].state == StepState::Locked
                    && self.may_open(data, i)
                    && def
                        .when
                        .as_ref()
                        .is_none_or(|when| rules::judge(when, facts, None).met)
                {
                    let record = &mut self.steps[i];
                    record.state = StepState::Active;
                    record.activated = Some(facts.now);
                    moved = true;
                }
                if self.steps[i].state != StepState::Active {
                    continue;
                }
                let record = &mut self.steps[i];
                let judgement = rules::judge(&def.condition, facts, record.activated);
                record.progress = judgement.progress;
                record.pointer = rules::resolve(&def.pointer, facts);
                if judgement.met {
                    record.state = StepState::Done;
                    record.pointer = GuidePointer::Nothing;
                    if let Some(progress) = record.progress.as_mut() {
                        progress.current = progress.target;
                    }
                    let reward = if record.forfeit {
                        Money::ZERO
                    } else {
                        def.reward
                    };
                    if reward > Money::ZERO {
                        self.unpaid.push((record.id.clone(), reward));
                    }
                    info!("guide: `{}` done at tick {}", record.id, facts.now);
                    self.announce.push(GuideStepCompleted {
                        step: record.id.clone(),
                        title: def.title.clone(),
                        reward,
                    });
                    moved = true;
                }
            }
            changed |= moved;
            if !moved {
                break;
            }
        }
        changed
    }

    /// Applies a player's command.
    pub fn apply(&mut self, command: &GuideCommand) -> Result<(), String> {
        if !self.enabled {
            return Err("This game has no guide".into());
        }
        match command {
            GuideCommand::SkipStep(id) => {
                let record = self
                    .steps
                    .iter_mut()
                    .find(|s| &s.id == id)
                    .ok_or_else(|| format!("No guide step `{id}`"))?;
                match record.state {
                    StepState::Done => return Err("That goal is already done".into()),
                    StepState::Skipped => {}
                    StepState::Locked | StepState::Active => skip(record),
                }
            }
            GuideCommand::SkipGuide => {
                for record in &mut self.steps {
                    if matches!(record.state, StepState::Locked | StepState::Active) {
                        skip(record);
                    }
                }
                self.dismissed = true;
            }
            GuideCommand::Reopen => {
                self.dismissed = false;
                for record in &mut self.steps {
                    if record.state == StepState::Skipped {
                        record.state = StepState::Locked;
                        record.activated = None;
                    }
                }
            }
        }
        Ok(())
    }

    /// The replicated view.
    pub fn snapshot(&self, data: &GameData) -> GuideState {
        let defs = &data.guide;
        let steps: Vec<GuideStep> = self
            .steps
            .iter()
            .map(|record| {
                let def = &defs.steps[record.def];
                GuideStep {
                    id: record.id.clone(),
                    chapter: def.chapter.clone(),
                    title: def.title.clone(),
                    hint: def.hint.clone(),
                    state: record.state,
                    progress: record.progress,
                    reward: if record.forfeit {
                        Money::ZERO
                    } else {
                        def.reward
                    },
                    pointer: if record.state == StepState::Active {
                        record.pointer.clone()
                    } else {
                        GuidePointer::Nothing
                    },
                }
            })
            .collect();
        let chapters = defs
            .chapters
            .iter()
            .filter(|c| steps.iter().any(|s| s.chapter == c.id))
            .map(|c| GuideChapter {
                id: c.id.clone(),
                title: c.title.clone(),
            })
            .collect();
        GuideState {
            chapters,
            steps,
            dismissed: self.dismissed,
            finished: self.finished(),
        }
    }
}

fn skip(record: &mut StepRecord) {
    record.state = StepState::Skipped;
    record.forfeit = true;
    record.pointer = GuidePointer::Nothing;
}

// ---------------------------------------------------------------------------
// Systems

/// Opens the guide once the scenario is applied, if the game has one.
fn open_guide(world: &mut World) {
    // A loaded game has its guide already, or had none.
    if world.contains_resource::<::save::Loaded>()
        || world
            .get_resource::<Guide>()
            .is_some_and(|guide| guide.enabled)
    {
        return;
    }
    let choice = world
        .get_resource::<scenario::StartingScenario>()
        .cloned()
        .unwrap_or_default();
    if !choice.guide {
        return;
    }
    let data = world.resource::<GameData>().clone();
    if let Err(err) = rules::validate(&data) {
        panic!("guide.ron: {err}");
    }
    let scenario = world
        .get_resource::<ScenarioInfo>()
        .map_or(choice.id.clone(), |info| info.id.clone());
    let guide = Guide::new(&data, &scenario);
    info!(
        "guide: {} steps for scenario `{scenario}`",
        guide.steps.len()
    );
    let state = guide.snapshot(&data);
    world.insert_resource(guide);
    world.spawn((state, Replicated));
}

/// Where customers stand to use an object: its `use` socket, or the tile
/// in front of it, as the peons find it.
fn use_spot(metas: Option<&ModelMetas>, object: &PlacedObject) -> Vec3 {
    if let Some(pose) = metas.and_then(|m| m.object_socket(object, "use")) {
        return pose.pos;
    }
    let facing = object.rotation.facing();
    let reach = if object.rotation.is_sideways() {
        object.size.w as f32
    } else {
        object.size.d as f32
    } * 0.5
        + 0.5;
    object.center() + Vec3::new(facing.x as f32, 0.0, facing.y as f32) * reach
}

/// Whether customers, who arrive on a pad or at the site's edge, can walk to
/// where an object is used.
pub fn reachable(nav: &NavGrid, metas: Option<&ModelMetas>, object: &PlacedObject) -> bool {
    let spot = use_spot(metas, object);
    let tile = TilePos::from_world(spot, object.origin.level);
    nav.nearest_walkable(tile, tuning::USE_TILE_RADIUS)
        .is_some_and(|goal| nav.reaches_outdoors(goal))
}

/// Every placed object as conditions see it, by where it stands.
pub fn object_facts(world: &World) -> Vec<ObjectFact> {
    let Some(index) = world.get_resource::<ObjectIndex>() else {
        return Vec::new();
    };
    let nav = world.get_resource::<NavGrid>();
    let metas = world.get_resource::<ModelMetas>();
    index
        .iter_sorted()
        .into_iter()
        .map(|(entity, object)| ObjectFact {
            def: object.def.clone(),
            origin: object.origin,
            stock: world.get::<Stock>(entity).cloned(),
            broken: world.get::<OutOfOrder>(entity).is_some(),
            reachable: nav.is_some_and(|nav| reachable(nav, metas, object)),
        })
        .collect()
}

/// Checks the active steps, pays rewards and publishes the guide.
fn update_guide(world: &mut World) {
    let Some(guide) = world.get_resource::<Guide>() else {
        return;
    };
    if !guide.enabled {
        return;
    }
    let now = world.resource::<GameClock>().tick;
    let due = guide
        .last_update
        .is_none_or(|last| now >= last + tuning::UPDATE_TICKS);
    let idle = guide.dismissed || guide.finished();
    if !due || idle {
        // Rewards nobody has booked yet are offered again.
        if !guide.unpaid.is_empty() {
            pay_and_announce(world);
        }
        return;
    }
    {
        let objects = object_facts(world);
        world.resource_scope(|world, mut guide: Mut<Guide>| {
            let data = world.resource::<GameData>();
            let facts = Facts {
                data,
                now,
                profile: world.get_resource::<PortProfile>(),
                research: world.get_resource::<ResearchState>(),
                ledger: world.get_resource::<Ledger>(),
                traffic: world.get_resource::<Traffic>(),
                cleanliness: world.get_resource::<Cleanliness>(),
                roster: world.get_resource::<StaffRoster>(),
                settings: world.get_resource::<PortSettings>(),
                objects: &objects,
            };
            guide.advance(data, &facts);
            guide.last_update = Some(now);
            if guide.finished() {
                info!("guide: every goal done or skipped; the guide retires");
            }
        });
    }
    pay_and_announce(world);
    publish(world);
}

/// Pays the rewards owed and tells the clients about finished steps.
fn pay_and_announce(world: &mut World) {
    let mut guide = world.resource_mut::<Guide>();
    let announce = std::mem::take(&mut guide.announce);
    let unpaid = std::mem::take(&mut guide.unpaid);
    for message in announce {
        world.write_message(ToClients {
            targets: SendTargets::All,
            message,
        });
    }
    let mut still_unpaid = Vec::new();
    for (step, reward) in unpaid {
        let outcome =
            research::money::request(world, MoneyRequest::grant(reward, MoneyReason::GuideReward));
        if outcome != MoneyOutcome::Paid {
            still_unpaid.push((step, reward));
        }
    }
    world.resource_mut::<Guide>().unpaid = still_unpaid;
}

/// Publishes the guide if it changed.
fn publish(world: &mut World) {
    let Some(guide) = world.get_resource::<Guide>() else {
        return;
    };
    if !guide.enabled {
        return;
    }
    let state = guide.snapshot(world.resource::<GameData>());
    if let Some(mut current) = world.get_resource_mut::<GuideState>() {
        current.set_if_neq(state);
    }
}

fn receive_guide_commands(
    mut received: MessageReader<FromClient<GuideCommand>>,
    data: Res<GameData>,
    mut guide: ResMut<Guide>,
    state: Option<ResMut<GuideState>>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
) {
    let mut changed = false;
    for FromClient { client_id, message } in received.read() {
        match guide.apply(message) {
            Ok(()) => changed = true,
            Err(reason) => {
                debug!("rejected {message:?}: {reason}");
                net::reject(&mut rejections, *client_id, reason);
            }
        }
    }
    if changed && let Some(mut state) = state {
        // Shown at once, even while paused; the next update opens what the
        // change let open.
        state.set_if_neq(guide.snapshot(&data));
    }
}

#[cfg(test)]
mod tests;
