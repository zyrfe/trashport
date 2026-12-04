//! A staff member on the cursor, picked up to be set down somewhere else
//! (RollerCoaster Tycoon style), and the new hire carried from the staff
//! panel before they are dropped into the world.
//!
//! What is carried, and where, is in [`CarriedFigure`], written each frame
//! by `buildtools`' carry tool; this module only draws it:
//!
//! - A picked-up staff member is their own model, lifted off the floor under
//!   the cursor and dangling: swinging side to side with their legs going.
//!   Their replicated position is untouched (the server keeps simulating
//!   them), so the model is moved after the frame's motion and put back
//!   before the next. When set down they are held on the drop spot until the
//!   server's new position arrives, so they do not flick back first.
//! - A new hire's species is not known until the server picks it, so they
//!   are a see-through stand-in: a capsule in the role's colour wearing the
//!   role's hat, if it has one ([`crate::hats`]).
//! - A tile marker under the cursor, green where they can be set down and
//!   red where they cannot, like the build ghost, with a line down to it.
//! - A label by the cursor: who or what is carried, the fee, and why not.
//!
//! [`drop_verdict`] is the client's check of a drop tile, made on its own
//! walkability map ([`crate::reach::ClientNav`]) with the same rules the
//! server applies; the server has the last word.

use std::f32::consts::FRAC_PI_4;

use bevy::gltf::GltfAssetLabel;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::world_serialization::WorldAssetRoot;
use camera::OrbitCamera;
use protocol::coords::{TilePos, level_floor_y};
use protocol::jobs::StaffRole;
use protocol::peons::PeonMotion;
use protocol::site::Site;

use crate::hats::{hat_model, hat_transform};
use crate::labels::font;
use crate::mess::role_color;
use crate::reach::ClientNav;

/// How high a carried figure dangles above the floor, in metres.
pub const LIFT: f32 = 0.6;
/// How long a staff member just set down is held on the drop spot waiting
/// for the server, in seconds. Past this the drop was refused, and they are
/// shown where they really are.
pub const LANDING_SECONDS: f32 = 1.5;
/// Which way a carried figure faces: out of the screen at the default
/// camera, as the server sets them down.
const FACING: f32 = FRAC_PI_4;

/// What is on the cursor. Written by the carry tool in `buildtools`.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct CarriedFigure {
    pub held: Option<Carried>,
    /// Where the cursor meets the floor of the selected level.
    pub at: Option<Vec3>,
    /// The tile they would be set down on, if the cursor is over the floor.
    pub tile: Option<TilePos>,
    /// Whether they can be set down on `tile`.
    pub valid: bool,
    /// Lines for the label by the cursor.
    pub label: Vec<String>,
    /// A staff member just set down, held on the drop spot until the server
    /// moves them.
    pub landing: Option<Landing>,
}

/// Who is carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carried {
    /// A staff member already at the port, by their peon entity.
    Peon(Entity),
    /// A new hire of a role, not yet paid for.
    Hire(StaffRole),
}

/// A staff member set down and waiting for the server to move them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub peon: Entity,
    /// The spot they were set down on, feet on the floor.
    pub at: Vec3,
    /// Their replicated position when set down: once it changes, the server
    /// has moved them.
    pub from: Vec3,
    /// When they were set down, in real seconds.
    pub since: f32,
}

/// Why a staff member cannot be set down on `tile`, as far as the client
/// can tell: off the site, not walkable, or shut off from the outdoors on
/// the client's walkability map. Before that map is built, only the site's
/// bounds are checked.
pub fn drop_verdict(
    nav: Option<&ClientNav>,
    site: Option<&Site>,
    tile: TilePos,
) -> Result<(), &'static str> {
    let Some(site) = site else {
        return Err("That spot is off the site");
    };
    if !site.contains(tile) {
        return Err("That spot is off the site");
    }
    let Some(nav) = nav.filter(|nav| nav.map.matches_site(site)) else {
        return Ok(());
    };
    if !nav.map.is_walkable(tile) {
        return Err("Staff can't stand there");
    }
    if !nav.map.reaches_outdoors(tile) {
        return Err("That spot is shut off from the rest of the port");
    }
    Ok(())
}

/// How a dangling figure swings at `time` seconds: its offset from straight
/// above the cursor and its rotation.
pub fn dangle(time: f32) -> (Vec3, Quat) {
    let swing = (time * 5.5).sin() * 0.22;
    let twist = (time * 2.3).sin() * 0.35;
    let bob = (time * 7.0).sin().abs() * 0.05;
    let rotation = Quat::from_rotation_y(FACING + twist) * Quat::from_rotation_z(swing);
    (Vec3::Y * (LIFT + bob), rotation)
}

/// The carried peon's real transform, put back before the next frame's
/// motion so smoothing carries on from where they really are.
#[derive(Resource, Default)]
pub(crate) struct CarryRestore(Option<(Entity, Transform)>);

/// The stand-in for a new hire.
#[derive(Component)]
pub(crate) struct HireFigure {
    /// The role shown, and whether it is tinted valid.
    shown: Option<(StaffRole, bool)>,
}

/// The tile marker under the cursor.
#[derive(Component)]
pub(crate) struct DropMarker;

/// The label by the cursor.
#[derive(Component)]
pub(crate) struct CarryLabel;

/// Materials for the marker and stand-in.
#[derive(Resource)]
pub(crate) struct CarryMaterials {
    marker_ok: Handle<StandardMaterial>,
    marker_bad: Handle<StandardMaterial>,
    capsule: Handle<Mesh>,
}

const OK: Color = Color::srgb(0.35, 1.0, 0.45);
const BAD: Color = Color::srgb(1.0, 0.25, 0.2);

pub(crate) fn spawn_carry_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let marker_material = |color: Color| StandardMaterial {
        base_color: color.with_alpha(0.5),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    };
    let marker_ok = materials.add(marker_material(OK));
    let marker_bad = materials.add(marker_material(BAD));
    commands.spawn((
        DropMarker,
        Mesh3d(meshes.add(Cuboid::new(0.92, 0.05, 0.92))),
        MeshMaterial3d(marker_ok.clone()),
        Transform::IDENTITY,
        Visibility::Hidden,
        NotShadowCaster,
    ));
    commands.spawn((
        HireFigure { shown: None },
        Transform::IDENTITY,
        Visibility::Hidden,
    ));
    commands.spawn((
        CarryLabel,
        Text::new(""),
        font(15.0, 750),
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::axes(px(9), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(8)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.09, 0.10, 0.12, 0.92)),
        BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.1)),
        GlobalZIndex(20),
        Pickable::IGNORE,
    ));
    commands.insert_resource(CarryMaterials {
        marker_ok,
        marker_bad,
        capsule: meshes.add(Capsule3d::new(0.24, 0.75)),
    });
}

/// Puts a carried peon back where the frame's motion left them, before
/// this frame's motion runs. A peon just set down is left on the drop spot,
/// so when the server's new position comes they glide from there.
pub(crate) fn restore_carried_peon(
    carried: Res<CarriedFigure>,
    mut restore: ResMut<CarryRestore>,
    mut transforms: Query<&mut Transform>,
) {
    let Some((peon, real)) = restore.0.take() else {
        return;
    };
    if carried.landing.is_some_and(|landing| landing.peon == peon) {
        return;
    }
    if let Ok(mut transform) = transforms.get_mut(peon) {
        *transform = real;
    }
}

/// Lifts a carried peon onto the cursor, dangling, after everything else
/// has moved them this frame; holds one just set down on the drop spot.
pub(crate) fn hold_carried_peon(
    time: Res<Time<Real>>,
    animation_time: Res<Time<crate::clock::AnimationTime>>,
    mut carried: ResMut<CarriedFigure>,
    mut restore: ResMut<CarryRestore>,
    motions: Query<&PeonMotion>,
    mut transforms: Query<&mut Transform>,
) {
    let now = time.elapsed_secs();
    if let (Some(Carried::Peon(peon)), Some(at)) = (carried.held, carried.at)
        && let Ok(mut transform) = transforms.get_mut(peon)
    {
        restore.0 = Some((peon, *transform));
        let (offset, rotation) = dangle(animation_time.elapsed_secs());
        transform.translation = at + offset;
        transform.rotation = rotation;
        return;
    }
    let Some(landing) = carried.landing else {
        return;
    };
    let moved = motions
        .get(landing.peon)
        .map_or(true, |motion| motion.pos.distance(landing.from) > 0.01);
    if moved || now - landing.since > LANDING_SECONDS {
        carried.landing = None;
        return;
    }
    if let Ok(mut transform) = transforms.get_mut(landing.peon) {
        transform.translation = landing.at;
        transform.rotation = Quat::from_rotation_y(FACING);
    }
}

/// Draws the new hire's stand-in, the tile marker and the label.
pub(crate) fn draw_carried(
    mut commands: Commands,
    animation_time: Res<Time<crate::clock::AnimationTime>>,
    carried: Res<CarriedFigure>,
    asset_server: Res<AssetServer>,
    looks: Option<Res<CarryMaterials>>,
    ui_scale: Option<Res<UiScale>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    mut figure: Query<
        (Entity, &mut HireFigure, &mut Transform, &mut Visibility),
        (Without<DropMarker>, Without<CarryLabel>),
    >,
    mut marker: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        (With<DropMarker>, Without<HireFigure>, Without<CarryLabel>),
    >,
    mut label: Query<(&mut Text, &mut Node, &mut BorderColor), With<CarryLabel>>,
    mut gizmos: Gizmos,
) {
    let Some(looks) = looks else { return };
    let tint = if carried.valid { OK } else { BAD };
    let carrying = carried.held.is_some();

    // The tile marker, and a line down to it from the figure.
    if let Ok((mut transform, mut visibility, mut material)) = marker.single_mut() {
        match (carrying, carried.tile) {
            (true, Some(tile)) => {
                let centre = tile.center();
                let next = Transform::from_xyz(centre.x, level_floor_y(tile.level) + 0.06, centre.z);
                transform.set_if_neq(next);
                visibility.set_if_neq(Visibility::Visible);
                let wanted = if carried.valid {
                    &looks.marker_ok
                } else {
                    &looks.marker_bad
                };
                if material.0 != *wanted {
                    material.0 = wanted.clone();
                }
                if let Some(at) = carried.at {
                    gizmos.line(at + Vec3::Y * LIFT, centre + Vec3::Y * 0.08, tint);
                }
            }
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }

    // The new hire's stand-in.
    if let Ok((entity, mut hire, mut transform, mut visibility)) = figure.single_mut() {
        match (carried.held, carried.at) {
            (Some(Carried::Hire(role)), Some(at)) => {
                let (offset, rotation) = dangle(animation_time.elapsed_secs());
                transform.translation = at + offset;
                transform.rotation = rotation;
                visibility.set_if_neq(Visibility::Visible);
                let key = Some((role, carried.valid));
                if hire.shown != key {
                    hire.shown = key;
                    commands.entity(entity).despawn_related::<Children>();
                    let body = role_color(role).to_linear().mix(&tint.to_linear(), 0.35);
                    let material = materials.add(StandardMaterial {
                        base_color: Color::from(body).with_alpha(0.7),
                        emissive: tint.to_linear() * 0.25,
                        alpha_mode: AlphaMode::Blend,
                        perceptual_roughness: 0.7,
                        ..default()
                    });
                    // The capsule's feet at the origin, its head on top.
                    let radius = 0.24;
                    let height = 0.75 + radius * 2.0;
                    commands.spawn((
                        Mesh3d(looks.capsule.clone()),
                        MeshMaterial3d(material),
                        Transform::from_xyz(0.0, height * 0.5, 0.0),
                        ChildOf(entity),
                        NotShadowCaster,
                    ));
                    if let Some(path) = hat_model(role) {
                        let head = Vec3::Y * (height - radius);
                        let scene = asset_server.load(GltfAssetLabel::Scene(0).from_asset(path));
                        commands.spawn((
                            WorldAssetRoot(scene),
                            hat_transform(head, Vec3::splat(radius)),
                            ChildOf(entity),
                        ));
                    }
                }
            }
            _ => {
                visibility.set_if_neq(Visibility::Hidden);
            }
        }
    }

    // The label by the cursor.
    if let Ok((mut text, mut node, mut border)) = label.single_mut() {
        let screen = carried.at.filter(|_| carrying).and_then(|at| {
            let (camera, transform) = cameras.iter().next()?;
            camera
                .world_to_viewport(transform, at + Vec3::Y * LIFT)
                .ok()
        });
        match screen {
            Some(screen) if !carried.label.is_empty() => {
                let scale = ui_scale.map_or(1.0, |s| s.0).max(0.01);
                let at = screen / scale + Vec2::new(26.0, -8.0);
                node.display = Display::Flex;
                node.left = px(at.x);
                node.top = px(at.y);
                let line = carried.label.join("\n");
                if text.0 != line {
                    text.0 = line;
                }
                border.set_if_neq(BorderColor::all(if carried.valid {
                    Color::srgba(1.0, 1.0, 1.0, 0.1)
                } else {
                    Color::srgba(1.0, 0.5, 0.4, 0.9)
                }));
            }
            _ => {
                if node.display != Display::None {
                    node.display = Display::None;
                }
            }
        }
    }
}

/// Registers the carried figure's drawing.
pub(crate) fn register(app: &mut App) {
    app.init_resource::<CarriedFigure>()
        .init_resource::<CarryRestore>()
        .add_systems(Startup, spawn_carry_visuals)
        .add_systems(
            Update,
            (
                restore_carried_peon.before(crate::ViewSystems::Motion),
                draw_carried.after(camera::CameraSystems),
            ),
        )
        .add_systems(
            PostUpdate,
            hold_carried_peon.before(TransformSystems::Propagate),
        );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dangling_figure_hangs_above_the_cursor_and_swings() {
        let (a, ra) = dangle(0.0);
        let (b, rb) = dangle(0.3);
        assert!(a.y >= LIFT && b.y >= LIFT && b.y < LIFT + 0.1);
        assert_eq!((a.x, a.z), (0.0, 0.0));
        assert_ne!(ra, rb, "it swings");
    }

    #[test]
    fn drops_off_the_site_are_refused_on_the_client() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let site = Site::from_map(&data.maps[0]);
        assert!(drop_verdict(None, Some(&site), TilePos::new(5, 5, 0)).is_ok());
        assert!(drop_verdict(None, Some(&site), TilePos::new(-1, 5, 0)).is_err());
        assert!(drop_verdict(None, None, TilePos::new(5, 5, 0)).is_err());
        let mut nav = ClientNav::default();
        nav.map = nav::NavGrid::build(&nav::NavSources {
            site: &site,
            grid: &grid::Grid::default(),
            objects: &build::ObjectIndex::default(),
            data: &data,
        });
        assert!(drop_verdict(Some(&nav), Some(&site), TilePos::new(5, 5, 0)).is_ok());
    }
}
