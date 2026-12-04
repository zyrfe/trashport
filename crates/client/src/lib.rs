//! The client, as one plugin group of the rendering and input area crates.
//! Add it after `sim::SimPlugins` and Bevy's `DefaultPlugins`.

use bevy::app::{PluginGroup, PluginGroupBuilder};

pub use buildtools;
pub use camera;
pub use sound;
pub use ui;
pub use view;

pub struct ClientPlugins;

impl PluginGroup for ClientPlugins {
    fn build(self) -> PluginGroupBuilder {
        PluginGroupBuilder::start::<Self>()
            .add(camera::CameraPlugin)
            .add(view::ViewPlugin)
            .add(sound::SoundPlugin)
            .add(buildtools::BuildToolsPlugin)
            .add(ui::UiPlugin)
    }
}
