//! The headless simulation, as one plugin group of the headless area crates.
//!
//! Every app adds this group: the dedicated server, the game's in-process
//! server, and every client. That keeps replicon's registrations identical on
//! both ends. [`net::Role`] decides whether the authoritative systems run.
//!
//! Configure it by replacing plugins:
//!
//! ```ignore
//! app.add_plugins(SimPlugins.set(NetPlugin { mode: NetMode::Host { port: 7777 } }));
//! ```

use bevy::app::{PluginGroup, PluginGroupBuilder};

pub use build;
pub use clock;
pub use construction;
pub use content;
pub use economy;
pub use fields;
pub use grid;
pub use grime;
pub use jobs;
pub use nav;
pub use net;
pub use peons;
pub use pests;
pub use profile;
pub use research;
pub use rooms;
pub use save;
pub use scenario;
pub use guide;
pub use protocol;
pub use ships;
pub use wear;

/// The headless area plugins, in registration order. `ContentPlugin` comes
/// first because others read [`protocol::defs::GameData`] while building, and
/// `NetPlugin` second because it adds replicon, which the rest register with.
pub struct SimPlugins;

impl PluginGroup for SimPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(content::ContentPlugin::default())
            .add(net::NetPlugin::default())
            .add(clock::ClockPlugin)
            .add(save::SavePlugin)
            .add(grid::GridPlugin::default())
            .add(build::BuildPlugin)
            .add(rooms::RoomsPlugin)
            .add(nav::NavPlugin)
            .add(fields::FieldsPlugin)
            .add(jobs::JobsPlugin)
            .add(construction::ConstructionPlugin)
            .add(peons::PeonsPlugin)
            .add(ships::ShipsPlugin)
            .add(economy::EconomyPlugin)
            .add(grime::GrimePlugin)
            .add(wear::WearPlugin)
            .add(pests::PestsPlugin)
            .add(profile::ProfilePlugin)
            .add(research::ResearchPlugin)
            .add(scenario::ScenarioPlugin)
            .add(guide::GuidePlugin)
    }
}
