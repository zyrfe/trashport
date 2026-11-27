//! The orbit camera and the level view, in the style of the Two Point games.
//!
//! The camera circles a focus point on the floor of the selected level.
//! WASD, the screen edges or a right-button drag pan the focus; Q/E or a
//! middle-button drag orbit; the wheel zooms. Page Up and Page Down change
//! the selected level. Everything moves smoothly towards its target.
//!
//! Entities drawn on a level carry [`LevelMember`]; levels above the
//! selected one are hidden.

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorMoved, PrimaryWindow};
use protocol::coords::{Level, level_floor_y};
use protocol::site::Site;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraSettings>()
            .init_resource::<ViewLevel>()
            .init_resource::<PointerOverUi>()
            .init_resource::<CursorOnPlane>()
            .add_message::<FocusCamera>()
            .add_systems(Startup, spawn_camera)
            .add_systems(
                Update,
                (
                    follow_site,
                    apply_focus_requests,
                    change_level,
                    orbit_input,
                    smooth_orbit,
                    project_cursor,
                )
                    .chain()
                    .in_set(CameraSystems),
            )
            .add_systems(Update, apply_level_visibility.after(CameraSystems));
    }
}

/// The camera's systems in `Update`. Input that depends on the cursor
/// position should run after this.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct CameraSystems;

/// Tunable camera behaviour.
#[derive(Resource, Clone, Debug)]
pub struct CameraSettings {
    /// Vertical field of view in degrees. Narrow for the gentle look.
    pub fov_degrees: f32,
    pub min_pitch: f32,
    pub max_pitch: f32,
    pub min_distance: f32,
    pub max_distance: f32,
    /// Keyboard and edge pan speed, in focus distances per second.
    pub pan_speed: f32,
    /// Q/E orbit speed in radians per second.
    pub orbit_speed: f32,
    /// Higher is snappier.
    pub smoothing: f32,
    /// Pan when the cursor touches a window edge.
    pub edge_pan: bool,
    pub edge_margin: f32,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            fov_degrees: 30.0,
            min_pitch: 10f32.to_radians(),
            max_pitch: 80f32.to_radians(),
            min_distance: 6.0,
            max_distance: 180.0,
            pan_speed: 0.9,
            orbit_speed: 1.8,
            smoothing: 12.0,
            edge_pan: true,
            edge_margin: 6.0,
        }
    }
}

/// The selected level. It and everything below it are shown.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewLevel {
    pub current: Level,
    /// The highest level of the site.
    pub max: Level,
}

/// Marks an entity as drawn on a level, for hiding levels above the selected one.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelMember(pub Level);

/// Set by the UI when the pointer is over it, so world input ignores it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerOverUi(pub bool);

/// Where the cursor meets the floor plane of the selected level.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct CursorOnPlane {
    pub point: Option<Vec3>,
    pub level: Level,
}

/// Moves the camera. Fields left `None` keep their current target.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct FocusCamera {
    /// Focus on the floor, in tiles `(x, z)`.
    pub focus: Option<Vec2>,
    pub level: Option<Level>,
    pub distance: Option<f32>,
    /// Radians about +Y; 0 looks towards -Z.
    pub yaw: Option<f32>,
    /// Radians above the horizon.
    pub pitch: Option<f32>,
    /// Jump instead of gliding.
    pub instant: bool,
}

/// One orbit pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitPose {
    pub focus: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl OrbitPose {
    pub fn transform(&self) -> Transform {
        let offset = Vec3::new(
            self.pitch.cos() * self.yaw.sin(),
            self.pitch.sin(),
            self.pitch.cos() * self.yaw.cos(),
        ) * self.distance;
        Transform::from_translation(self.focus + offset).looking_at(self.focus, Vec3::Y)
    }
}

/// The orbit camera: where it is now and where it is heading.
#[derive(Component, Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub current: OrbitPose,
    pub target: OrbitPose,
    /// Whether something has aimed the camera, so the site's default focus
    /// does not override it.
    pub aimed: bool,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        let pose = OrbitPose {
            focus: Vec3::ZERO,
            yaw: FRAC_PI_4,
            pitch: 30f32.to_radians(),
            distance: 62.0,
        };
        Self {
            current: pose,
            target: pose,
            aimed: false,
        }
    }
}

fn spawn_camera(mut commands: Commands, settings: Res<CameraSettings>) {
    let orbit = OrbitCamera::default();
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.to_radians(),
            near: 0.5,
            far: 3000.0,
            ..default()
        }),
        orbit.current.transform(),
        orbit,
    ));
}

/// Picks up the site's levels and default focus when it arrives.
fn follow_site(
    site: Option<Res<Site>>,
    mut view: ResMut<ViewLevel>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    let Some(site) = site else { return };
    if !site.is_changed() {
        return;
    }
    view.max = site.max_level();
    view.current = view.current.min(view.max);
    for mut camera in &mut cameras {
        if !camera.aimed {
            let focus = Vec3::new(
                site.start_focus.0,
                level_floor_y(view.current),
                site.start_focus.1,
            );
            camera.target.focus = focus;
            camera.current.focus = focus;
        }
    }
}

fn apply_focus_requests(
    mut requests: MessageReader<FocusCamera>,
    mut view: ResMut<ViewLevel>,
    mut cameras: Query<&mut OrbitCamera>,
    settings: Res<CameraSettings>,
) {
    for request in requests.read() {
        if let Some(level) = request.level {
            view.current = level.min(view.max);
        }
        for mut camera in &mut cameras {
            let target = &mut camera.target;
            if let Some(focus) = request.focus {
                target.focus.x = focus.x;
                target.focus.z = focus.y;
            }
            target.focus.y = level_floor_y(view.current);
            if let Some(distance) = request.distance {
                target.distance = distance.clamp(settings.min_distance, settings.max_distance);
            }
            if let Some(yaw) = request.yaw {
                target.yaw = yaw;
            }
            if let Some(pitch) = request.pitch {
                target.pitch = pitch.clamp(settings.min_pitch, settings.max_pitch);
            }
            if request.instant {
                camera.current = camera.target;
            }
            camera.aimed = true;
        }
    }
}

fn change_level(
    keys: Res<ButtonInput<KeyCode>>,
    mut view: ResMut<ViewLevel>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    if keys.just_pressed(KeyCode::PageUp) && view.current < view.max {
        view.current += 1;
    }
    if keys.just_pressed(KeyCode::PageDown) && view.current > 0 {
        view.current -= 1;
    }
    if view.is_changed() {
        for mut camera in &mut cameras {
            camera.target.focus.y = level_floor_y(view.current);
        }
    }
}

fn orbit_input(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut cursor_moved: MessageReader<CursorMoved>,
    window: Single<&Window, With<PrimaryWindow>>,
    over_ui: Res<PointerOverUi>,
    settings: Res<CameraSettings>,
    site: Option<Res<Site>>,
    mut cameras: Query<&mut OrbitCamera>,
    mut drag: Local<Option<MouseButton>>,
    mut cursor_seen: Local<bool>,
) {
    let dt = time.delta_secs().min(0.1);
    if cursor_moved.read().count() > 0 {
        *cursor_seen = true;
    }
    // Drags start only outside the UI, then continue anywhere.
    for button in [MouseButton::Right, MouseButton::Middle] {
        if buttons.just_pressed(button) && !over_ui.0 {
            *drag = Some(button);
        }
    }
    if drag.is_some_and(|button| !buttons.pressed(button)) {
        *drag = None;
    }

    for mut camera in &mut cameras {
        let target = &mut camera.target;
        let forward = -Vec3::new(target.yaw.sin(), 0.0, target.yaw.cos());
        let right = Vec3::new(target.yaw.cos(), 0.0, -target.yaw.sin());

        // Keyboard and edge pan.
        let mut pan = Vec2::ZERO;
        if keys.any_pressed([KeyCode::KeyW, KeyCode::ArrowUp]) {
            pan.y += 1.0;
        }
        if keys.any_pressed([KeyCode::KeyS, KeyCode::ArrowDown]) {
            pan.y -= 1.0;
        }
        if keys.any_pressed([KeyCode::KeyD, KeyCode::ArrowRight]) {
            pan.x += 1.0;
        }
        if keys.any_pressed([KeyCode::KeyA, KeyCode::ArrowLeft]) {
            pan.x -= 1.0;
        }
        if settings.edge_pan
            && *cursor_seen
            && window.focused
            && drag.is_none()
            && let Some(cursor) = window.cursor_position()
        {
            let size = window.size();
            let margin = settings.edge_margin;
            if cursor.x <= margin {
                pan.x -= 1.0;
            } else if cursor.x >= size.x - margin {
                pan.x += 1.0;
            }
            if cursor.y <= margin {
                pan.y += 1.0;
            } else if cursor.y >= size.y - margin {
                pan.y -= 1.0;
            }
        }
        if pan != Vec2::ZERO {
            let step = pan.normalize() * settings.pan_speed * target.distance * dt;
            target.focus += right * step.x + forward * step.y;
            camera.aimed = true;
        }

        let target = &mut camera.target;
        // Q/E orbit.
        if keys.pressed(KeyCode::KeyQ) {
            target.yaw -= settings.orbit_speed * dt;
        }
        if keys.pressed(KeyCode::KeyE) {
            target.yaw += settings.orbit_speed * dt;
        }

        // Mouse drags.
        let delta = motion.delta;
        match *drag {
            Some(MouseButton::Middle) => {
                target.yaw -= delta.x * 0.006;
                target.pitch += delta.y * 0.004;
            }
            Some(MouseButton::Right) => {
                // Move the focus so the floor under the cursor follows it.
                let metres_per_pixel =
                    2.0 * target.distance * (settings.fov_degrees.to_radians() * 0.5).tan()
                        / window.height().max(1.0);
                let step = delta * metres_per_pixel;
                target.focus += -right * step.x + forward * step.y / target.pitch.sin().max(0.3);
            }
            _ => {}
        }

        // Wheel zoom, not over the UI.
        if !over_ui.0 && scroll.delta.y != 0.0 {
            let lines = match scroll.unit {
                MouseScrollUnit::Line => scroll.delta.y,
                MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
            };
            target.distance *= (1.0 - 0.12 * lines.clamp(-5.0, 5.0)).max(0.2);
        }

        target.pitch = target.pitch.clamp(settings.min_pitch, settings.max_pitch);
        target.distance = target
            .distance
            .clamp(settings.min_distance, settings.max_distance);
        target.yaw = target.yaw.rem_euclid(2.0 * PI);
        if let Some(site) = &site {
            target.focus.x = target.focus.x.clamp(-20.0, site.size_x as f32 + 20.0);
            target.focus.z = target.focus.z.clamp(-20.0, site.size_z as f32 + 20.0);
        }
    }
}

fn smooth_orbit(
    time: Res<Time<Real>>,
    settings: Res<CameraSettings>,
    mut cameras: Query<(&mut OrbitCamera, &mut Transform)>,
) {
    let t = 1.0 - (-settings.smoothing * time.delta_secs().min(0.1)).exp();
    for (mut camera, mut transform) in &mut cameras {
        let target = camera.target;
        let current = &mut camera.current;
        current.focus = current.focus.lerp(target.focus, t);
        current.distance += (target.distance - current.distance) * t;
        current.pitch += (target.pitch - current.pitch) * t;
        // Take the short way round.
        let mut dyaw = (target.yaw - current.yaw).rem_euclid(2.0 * PI);
        if dyaw > PI {
            dyaw -= 2.0 * PI;
        }
        current.yaw = (current.yaw + dyaw * t).rem_euclid(2.0 * PI);
        let next = current.transform();
        if *transform != next {
            *transform = next;
        }
    }
}

fn project_cursor(
    window: Single<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &Transform), With<OrbitCamera>>,
    view: Res<ViewLevel>,
    mut cursor: ResMut<CursorOnPlane>,
) {
    let point = window.cursor_position().and_then(|position| {
        let (camera, transform) = cameras.iter().next()?;
        let ray = camera
            .viewport_to_world(&GlobalTransform::from(*transform), position)
            .ok()?;
        let plane = Vec3::Y * level_floor_y(view.current);
        ray.plane_intersection_point(plane, InfinitePlane3d::new(Vec3::Y))
    });
    *cursor = CursorOnPlane {
        point,
        level: view.current,
    };
}

fn apply_level_visibility(
    view: Res<ViewLevel>,
    mut members: Query<(Ref<LevelMember>, &mut Visibility)>,
) {
    for (member, mut visibility) in &mut members {
        if !view.is_changed() && !member.is_changed() {
            continue;
        }
        let wanted = if member.0 > view.current {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        visibility.set_if_neq(wanted);
    }
}
