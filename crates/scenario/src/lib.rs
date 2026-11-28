//! Starting scenarios: what a new game begins with (an empty lot, or an inherited station with problems), built from data when the world is created.
//!
//! Headless. Shared types live in `protocol::scenario`; this crate
//! registers them and applies the chosen scenario on the server.
//!
//! - **Choosing.** [`StartingScenario`] names the scenario and says whether
//!   the game has a guide. Insert it into the server app before its first
//!   update. A bare `SimPlugins` app gets the default: the `empty` lot and
//!   no guide, which is exactly what a new game was before scenarios.
//! - **Applying.** Once, on the server, in `PostStartup` (after every
//!   area's `Startup` has made the site, the wallet and the rest, and
//!   before the first tick): every [`ScenarioBuild`] goes through
//!   `build::plan`, the validation a player's command gets, and is applied
//!   with `build::apply_plan`. The server issues it, so nothing is charged
//!   and no research lock applies. Anything the rules refuse, or a tile or
//!   edge of a floor or wall step that cannot change, stops the server with
//!   a message naming the scenario and the step. Then each
//!   [`StartCondition`] is set through the real resources and components:
//!   stock slots, the grime and litter fields, bins, wear and breakdowns,
//!   nests, research points and the landing fee. Staff are hired through
//!   the real `StaffCommand` in the first frame, and their hiring fees are
//!   taken out of the books again ([`settle_hiring`]): inherited staff come
//!   free. Last, the wallet is set.
//! - **Never again.** The replicated [`ScenarioInfo`] is spawned with
//!   `applied` set. A world that already has one (a loaded save) is left as
//!   it is, and clients joining later receive the world, not the set-up.
//! - **Determinism.** Everything is applied in data order from data alone,
//!   and the scatter of grime and litter is a hash of the tile, so two
//!   servers with the same scenario start identical.
//!
//! [`ScenarioBuild`]: protocol::scenario::ScenarioBuild
//! [`StartCondition`]: protocol::scenario::StartCondition

pub mod apply;
mod save;

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use net::is_server;
use protocol::scenario::{EMPTY, INHERITED_STATION, ScenarioInfo};

pub use apply::{ScenarioError, apply_scenario, building_cost};

/// Which scenario a new game starts with, and whether it has a guide.
///
/// Insert it into the server app before the first `app.update()`:
///
/// ```ignore
/// app.insert_resource(StartingScenario::new_game("inherited_station"));
/// ```
///
/// Clients need not insert it; only the server applies scenarios.
#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct StartingScenario {
    /// Scenario id in `assets/data/scenarios.ron`.
    pub id: String,
    /// Whether the game runs the guide (`protocol::guide`).
    pub guide: bool,
}

impl Default for StartingScenario {
    /// The empty lot with no guide: a bare simulation app, as every test
    /// and tool had before scenarios.
    fn default() -> Self {
        Self {
            id: EMPTY.to_owned(),
            guide: false,
        }
    }
}

impl StartingScenario {
    /// A new game a player starts: the scenario `id`, with the guide.
    pub fn new_game(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            guide: true,
        }
    }

    /// A normal new game: the inherited gas station, with the guide.
    pub fn inherited_station() -> Self {
        Self::new_game(INHERITED_STATION)
    }

    /// The empty lot, with the guide.
    pub fn empty_lot() -> Self {
        Self::new_game(EMPTY)
    }

    /// The same scenario, with or without the guide.
    pub fn with_guide(mut self, guide: bool) -> Self {
        self.guide = guide;
        self
    }
}

pub struct ScenarioPlugin;

/// The scenario's set-up in `PostStartup`. The guide opens after it.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScenarioSystems;

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        // An app may insert its own choice before or after adding the plugin.
        if !app.world().contains_resource::<StartingScenario>() {
            app.init_resource::<StartingScenario>();
        }
        ::save::SaveAppExt::add_save_section::<save::ScenarioSection>(app);
        app.replicate_resource::<ScenarioInfo>()
            .add_systems(
                PostStartup,
                open_scenario
                    .in_set(ScenarioSystems)
                    .after(::save::LoadSystems)
                    .run_if(is_server),
            )
            .add_systems(
                Update,
                settle_hiring
                    .after(clock::CommandStep::Staff)
                    .before(clock::CommandStep::Research)
                    .run_if(resource_exists::<apply::PendingHires>)
                    .run_if(is_server),
            );
    }
}

/// Applies the chosen scenario, once. Stops the server if it cannot be.
fn open_scenario(world: &mut World) {
    if world
        .get_resource::<ScenarioInfo>()
        .is_some_and(|info| info.applied)
    {
        info!("scenario already applied; the world is left as it is");
        return;
    }
    let choice = world
        .get_resource::<StartingScenario>()
        .cloned()
        .unwrap_or_default();
    if let Err(err) = apply_scenario(world, &choice.id) {
        panic!("{err}");
    }
}

/// Takes the hiring fees of a scenario's staff back out of the books, once
/// they are hired in the first frame: inherited staff come free, and the
/// wallet starts at the scenario's balance with nothing in the ledger.
pub fn settle_hiring(
    pending: Res<apply::PendingHires>,
    mut wallet: ResMut<protocol::economy::Wallet>,
    mut ledger: ResMut<protocol::economy::Ledger>,
    mut commands: Commands,
) {
    let fees = ledger.all_time.hiring;
    ledger.all_time.hiring = protocol::economy::Money::ZERO;
    ledger.today.hiring = protocol::economy::Money::ZERO;
    wallet.balance = pending.balance;
    info!(
        "scenario: {} inherited staff hired, {} in fees taken back out of the books",
        pending.staff, fees
    );
    commands.remove_resource::<apply::PendingHires>();
}
