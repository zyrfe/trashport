//! Local window placement, independent of game saves.
use bevy::{prelude::*, window::PrimaryWindow, winit::WINIT_WINDOWS};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub struct WindowPreferencesPlugin;
impl Plugin for WindowPreferencesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Preferences>()
            .add_systems(Update, remember);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}
impl Placement {
    fn valid(&self) -> bool {
        (200..=16384).contains(&self.width) && (150..=16384).contains(&self.height)
    }
}
#[derive(Resource, Default)]
struct Preferences {
    initialized: bool,
    last: Option<Placement>,
    elapsed: f32,
}
fn path() -> Option<PathBuf> {
    dirs_next::data_dir().map(|p| p.join("Trashport/window.ron"))
}
fn remember(
    _main_thread: bevy::ecs::system::NonSendMarker,
    window: Single<Entity, With<PrimaryWindow>>,
    time: Res<Time>,
    mut state: ResMut<Preferences>,
) {
    WINIT_WINDOWS.with_borrow(|windows| {
        let Some(window) = windows.get_window(*window) else {
            return;
        };
        if !state.initialized {
            let saved = path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|s| ron::from_str::<Placement>(&s).ok())
                .filter(Placement::valid);
            if let Some(saved) = saved {
                // Require the title bar to remain accessible after a display is removed.
                let visible = window.available_monitors().any(|monitor| {
                    let p = monitor.position();
                    let s = monitor.size();
                    i64::from(saved.x) >= i64::from(p.x)
                        && i64::from(saved.y) >= i64::from(p.y)
                        && i64::from(saved.x) + 100 <= i64::from(p.x) + i64::from(s.width)
                        && i64::from(saved.y) + 40 <= i64::from(p.y) + i64::from(s.height)
                });
                if visible {
                    if let Ok(mut position) = window.outer_position() {
                        position.x = saved.x;
                        position.y = saved.y;
                        window.set_outer_position(position);
                    }
                }
                let mut size = window.inner_size();
                size.width = saved.width;
                size.height = saved.height;
                let _ = window.request_inner_size(size);
                window.set_maximized(saved.maximized);
                state.last = Some(saved);
            } else {
                window.set_maximized(true);
            }
            state.initialized = true;
            return;
        }
        state.elapsed += time.delta_secs();
        if state.elapsed < 0.5 {
            return;
        }
        state.elapsed = 0.0;
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            return;
        }
        let Ok(pos) = window.outer_position() else {
            return;
        };
        let size = window.inner_size();
        let placement = Placement {
            x: pos.x,
            y: pos.y,
            width: size.width,
            height: size.height,
            maximized: window.is_maximized(),
        };
        if !placement.valid() || state.last.as_ref() == Some(&placement) {
            return;
        }
        if let Some(path) = path() {
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                std::fs::create_dir_all(path.parent().unwrap())?;
                let temporary = path.with_extension("ron.tmp");
                std::fs::write(&temporary, ron::ser::to_string(&placement)?)?;
                std::fs::rename(temporary, path)?;
                Ok(())
            })();
            if let Err(error) = result {
                warn!("Could not save window placement: {error}");
            }
        }
        state.last = Some(placement);
    });
}
