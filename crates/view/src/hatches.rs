//! Sliding room hatches. Their frames are part of the wall batch. The three
//! moving panels stay on the edge across remeshes and telescope into the header.

use std::collections::{HashMap, HashSet};

use bevy::{gltf::GltfAssetLabel, prelude::*};
use camera::LevelMember;
use grid::Grid;
use protocol::build::WallId;
use protocol::clock::GameClock;
use protocol::coords::{Edge, LEVEL_HEIGHT, TilePos};
use protocol::defs::GameData;

use crate::{ModelScene, PeonVisual, mesh::panel_transform};

const OPENING: f32 = 2.20;
const PANELS: usize = 3;

#[derive(Default)]
pub(super) struct ChunkHatches(HashMap<Edge, (WallId, Entity)>);

impl ChunkHatches {
    pub(super) fn sync(
        &mut self,
        commands: &mut Commands,
        assets: &AssetServer,
        data: &GameData,
        grid: &Grid,
        edges: &[(Edge, WallId)],
        height: f32,
    ) {
        self.0.retain(|&edge, (wall, entity)| {
            if grid.wall(edge) == *wall {
                true
            } else {
                commands.entity(*entity).despawn();
                false
            }
        });
        for &(edge, wall) in edges {
            let pose = panel_transform(edge, height);
            if let Some(&(_, root)) = self.0.get(&edge) {
                commands.entity(root).insert(pose);
                continue;
            }
            let Some(panel) = data.wall(wall).and_then(|def| def.hatch_panel.as_deref()) else {
                continue;
            };
            let path = format!("models/structures/{panel}.glb");
            let model = assets.load(GltfAssetLabel::Scene(0).from_asset(path));
            let root = commands
                .spawn((pose, Visibility::Inherited, LevelMember(edge.level)))
                .id();
            let panels = std::array::from_fn(|index| {
                commands
                    .spawn((
                        ChildOf(root),
                        ModelScene(model.clone()),
                        WorldAssetRoot(model.clone()),
                        HatchPanel,
                        Transform::from_xyz(0.0, panel_y(index, 0.0), (index as f32 - 1.0) * 0.048),
                    ))
                    .id()
            });
            commands.entity(root).insert(Hatch {
                edge,
                panels,
                open: 0.0,
                hold: 0.0,
            });
            self.0.insert(edge, (wall, root));
        }
    }
}

#[derive(Component)]
pub(super) struct Hatch {
    edge: Edge,
    panels: [Entity; PANELS],
    open: f32,
    hold: f32,
}

#[derive(Component)]
pub(super) struct HatchPanel;

fn panel_y(index: usize, open: f32) -> f32 {
    let closed = index as f32 * OPENING / PANELS as f32;
    closed + (OPENING - closed) * open
}

pub(super) fn move_hatches(
    time: Res<Time<Real>>,
    clock: Option<Res<GameClock>>,
    people: Query<&Transform, With<PeonVisual>>,
    mut hatches: Query<&mut Hatch>,
    mut panels: Query<&mut Transform, (With<HatchPanel>, Without<PeonVisual>)>,
    mut occupied: Local<HashSet<TilePos>>,
) {
    if hatches.is_empty() {
        return;
    }
    occupied.clear();
    for person in &people {
        let feet = person.translation;
        // On stairs, operate the hatch at the nearer landing.
        let level = (feet.y / LEVEL_HEIGHT).round() as u8;
        occupied.insert(TilePos::from_world(feet, level));
    }
    let dt = time.delta_secs() * clock.map_or(1.0, |c| c.speed.multiplier() as f32);
    for mut hatch in &mut hatches {
        let near = hatch
            .edge
            .tiles()
            .iter()
            .any(|tile| occupied.contains(tile));
        if near {
            hatch.hold = 0.35;
        } else {
            hatch.hold = (hatch.hold - dt).max(0.0);
        }
        let open = if near || hatch.hold > 0.0 {
            (hatch.open + dt / 0.23).min(1.0)
        } else {
            (hatch.open - dt / 0.45).max(0.0)
        };
        if open == hatch.open {
            continue;
        }
        if hatch.open == 0.0 {
            debug!("hatch on {:?} opens", hatch.edge);
        }
        hatch.open = open;
        for (index, &entity) in hatch.panels.iter().enumerate() {
            if let Ok(mut panel) = panels.get_mut(entity) {
                panel.translation.y = panel_y(index, open);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    #[test]
    fn panels_clear_the_opening_from_either_side_and_close_when_the_landing_is_empty() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .add_systems(Update, move_hatches);
        let edge = TilePos::new(13, 17, 1).west_edge();
        let panels = std::array::from_fn(|i| {
            app.world_mut()
                .spawn((HatchPanel, Transform::from_xyz(0.0, panel_y(i, 0.0), 0.0)))
                .id()
        });
        app.world_mut().spawn(Hatch {
            edge,
            panels,
            open: 0.0,
            hold: 0.0,
        });
        let person = app
            .world_mut()
            .spawn((PeonVisual::default(), Transform::default()))
            .id();
        for tile in edge.tiles() {
            app.world_mut()
                .get_mut::<Transform>(person)
                .unwrap()
                .translation = tile.center();
            for _ in 0..4 {
                app.update();
            }
            for panel in panels {
                assert_eq!(
                    app.world().get::<Transform>(panel).unwrap().translation.y,
                    OPENING
                );
            }
            // A passenger directly below the hatch should not keep it open.
            app.world_mut()
                .get_mut::<Transform>(person)
                .unwrap()
                .translation = tile.with_level(0).center();
            app.update();
            assert_eq!(
                app.world()
                    .get::<Transform>(panels[0])
                    .unwrap()
                    .translation
                    .y,
                OPENING
            );
            for _ in 0..9 {
                app.update();
            }
            for (i, panel) in panels.into_iter().enumerate() {
                assert_eq!(
                    app.world().get::<Transform>(panel).unwrap().translation.y,
                    panel_y(i, 0.0)
                );
            }
        }
    }
}
