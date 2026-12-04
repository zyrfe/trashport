//! The orbit camera and the level view, in the style of the Two Point games.
//!
//! The camera circles a focus point on the floor of the selected level.
//! WASD, the screen edges or a right-button drag pan the focus; Q/E or a
//! middle-button drag orbit. Vertical scroll zooms, Shift-scroll or Shift + Up/Down
//! tilts, and horizontal scroll on macOS orbits. Page Up and Page Down change
//! the selected level. Everything moves smoothly towards its target.
//!
//! Entities drawn on a level carry [`LevelMember`]; levels above the
//! selected one are hidden.
//!
//! A client joining a game in progress starts framed on what has been built
//! ([`Framing`]), not on the site's empty default.

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::picking::pointer::{PointerAction, PointerButton, PointerId, PointerInput};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use protocol::coords::{Level, level_floor_y};
use protocol::site::Site;

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CameraSettings>()
            .init_resource::<ViewLevel>()
            .init_resource::<PointerOverUi>()
            .init_resource::<KeyboardCaptured>()
            .init_resource::<CursorOnPlane>()
            .add_message::<FocusCamera>()
            .add_message::<WorldRightClick>()
            .add_systems(Startup, spawn_camera)
            .init_resource::<Framing>()
            .add_systems(
                Update,
                (
                    follow_site,
                    frame_built_area,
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
    /// When framing what has been built, how far right of the middle of
    /// the screen to put it, as a share of half the screen's width: the
    /// guide card sits on the left.
    pub frame_shift: f32,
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
            frame_shift: 0.2,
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

/// A secondary click that began and ended over the world without panning.
#[derive(Message)]
pub struct WorldRightClick;

/// Set by the UI while a text field has the keyboard, so typing a name does
/// not pan the camera or pick tools.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyboardCaptured(pub bool);

/// Where the cursor meets the floor plane of the selected level.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct CursorOnPlane {
    pub point: Option<Vec3>,
    pub level: Level,
    /// The ray from the camera through the cursor, for picking things that
    /// stand above the floor.
    pub ray: Option<Ray3d>,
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

/// How long after the site arrives the camera keeps framing what has been
/// built, while the world streams in to a joining client.
pub const FRAMING_WINDOW: f32 = 6.0;

/// Framing the built area for a client that joins a game in progress.
#[derive(Resource, Default, Debug)]
pub struct Framing {
    site_seen_at: Option<f32>,
    framed: bool,
    done: bool,
}

/// The tiles and objects built so far, as a rectangle in tiles `(min, max)`.
pub fn built_bounds<'a>(
    grid: &grid::Grid,
    objects: impl IntoIterator<Item = &'a protocol::build::PlacedObject>,
) -> Option<(Vec2, Vec2)> {
    let mut min = Vec2::splat(f32::MAX);
    let mut max = Vec2::splat(f32::MIN);
    let mut any = false;
    for (key, chunk) in grid.chunks() {
        for (index, &floor) in chunk.layer(grid::Layer::Floor).iter().enumerate() {
            if floor == 0 {
                continue;
            }
            let tile = key.tile(index);
            let at = Vec2::new(tile.x as f32, tile.z as f32);
            min = min.min(at);
            max = max.max(at + Vec2::ONE);
            any = true;
        }
    }
    for object in objects {
        let rect = protocol::build::footprint_rect(object.origin, object.size);
        min = min.min(Vec2::new(rect.min_x as f32, rect.min_z as f32));
        max = max.max(Vec2::new(rect.max_x as f32 + 1.0, rect.max_z as f32 + 1.0));
        any = true;
    }
    any.then_some((min, max))
}

/// The camera distance that fits a rectangle `size` metres across.
pub fn framing_distance(size: Vec2, settings: &CameraSettings) -> f32 {
    let half_fov = (settings.fov_degrees.to_radians() * 0.5).tan();
    (size.max_element() * 0.5 / half_fov * 0.6 + 10.0)
        .clamp(settings.min_distance.max(24.0), settings.max_distance * 0.8)
}

/// A client that joins a game in progress, or a new game that starts with a
/// station already built, starts looking at what has been built rather
/// than the empty site default, a little right of the middle of the
/// screen ([`CameraSettings::frame_shift`]) to clear the guide on the left. While the world streams in,
/// the frame follows it; the first time the player moves the camera, or
/// once [`FRAMING_WINDOW`] has passed, it stops.
fn frame_built_area(
    time: Res<Time<Real>>,
    site: Option<Res<Site>>,
    grid: Res<grid::Grid>,
    objects: Query<&protocol::build::PlacedObject>,
    added: Query<(), Added<protocol::build::PlacedObject>>,
    settings: Res<CameraSettings>,
    view: Res<ViewLevel>,
    mut framing: ResMut<Framing>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    if framing.done || site.is_none() {
        return;
    }
    let now = time.elapsed_secs();
    let seen = *framing.site_seen_at.get_or_insert(now);
    if now - seen > FRAMING_WINDOW || cameras.iter().any(|camera| camera.aimed) {
        framing.done = true;
        return;
    }
    if !grid.is_changed() && added.is_empty() {
        return;
    }
    let Some((min, max)) = built_bounds(&grid, objects.iter()) else {
        return;
    };
    let center = (min + max) * 0.5;
    // A little further out, to leave room for the shift.
    let distance = framing_distance(max - min, &settings) * (1.0 + settings.frame_shift * 0.5);
    // About the screen's half width at the focus, for a wide window.
    let half_width = distance * (settings.fov_degrees.to_radians() * 0.5).tan() * 1.7;
    for mut camera in &mut cameras {
        let yaw = camera.target.yaw;
        let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        camera.target.focus = Vec3::new(center.x, level_floor_y(view.current), center.y)
            - right * half_width * settings.frame_shift;
        camera.target.distance = distance;
        if !framing.framed {
            camera.current = camera.target;
        }
    }
    framing.framed = true;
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
    captured: Res<KeyboardCaptured>,
    mut view: ResMut<ViewLevel>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    if !captured.0 && keys.just_pressed(KeyCode::PageUp) && view.current < view.max {
        view.current += 1;
    }
    if !captured.0 && keys.just_pressed(KeyCode::PageDown) && view.current > 0 {
        view.current -= 1;
    }
    if view.is_changed() {
        for mut camera in &mut cameras {
            camera.target.focus.y = level_floor_y(view.current);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum CameraDrag {
    #[default]
    Idle,
    PendingPan(Vec2),
    Pan,
    Orbit,
}

fn orbit_input(
    time: Res<Time<Real>>,
    keys: Res<ButtonInput<KeyCode>>,
    captured: Res<KeyboardCaptured>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut pointer: MessageReader<PointerInput>,
    mut clicks: MessageWriter<WorldRightClick>,
    window: Single<&Window, With<PrimaryWindow>>,
    over_ui: Res<PointerOverUi>,
    settings: Res<CameraSettings>,
    site: Option<Res<Site>>,
    mut cameras: Query<&mut OrbitCamera>,
    mut drag: Local<CameraDrag>,
    mut cursor_seen: Local<bool>,
) {
    let dt = time.delta_secs().min(0.1);
    // Typing into a text field: no keyboard camera moves.
    let empty = ButtonInput::<KeyCode>::default();
    let keys = if captured.0 { &empty } else { &*keys };
    let tilt = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    // A Magic Mouse swipe can report movement on both axes. Use the dominant
    // axis so a sideways swipe orbits at a steady distance.
    let sideways = cfg!(target_os = "macos") && scroll.delta.x.abs() > scroll.delta.y.abs();
    let delta = if sideways {
        scroll.delta.x
    } else {
        scroll.delta.y
    };
    let wheel_lines = if over_ui.0 {
        0.0
    } else {
        match scroll.unit {
            MouseScrollUnit::Line => delta,
            MouseScrollUnit::Pixel => delta / 40.0,
        }
        .clamp(-5.0, 5.0)
    };
    // Defer panning through the first few logical pixels so a click is steady.
    // Read moves in order: a drag can return to its starting point before release.
    let mut pan_delta = Vec2::ZERO;
    if !window.focused {
        *drag = CameraDrag::Idle;
    }
    for event in pointer.read().filter(|e| e.pointer_id == PointerId::Mouse) {
        let position = event.location.position;
        match event.action {
            PointerAction::Press(PointerButton::Secondary) if window.focused && !over_ui.0 => {
                *drag = CameraDrag::PendingPan(position);
            }
            PointerAction::Press(PointerButton::Middle) if window.focused && !over_ui.0 => {
                *drag = CameraDrag::Orbit;
            }
            PointerAction::Move { delta } => {
                *cursor_seen = true;
                match *drag {
                    CameraDrag::PendingPan(start) if start.distance(position) >= 4.0 => {
                        pan_delta += position - start;
                        *drag = CameraDrag::Pan;
                    }
                    CameraDrag::Pan => pan_delta += delta,
                    _ => {}
                }
            }
            PointerAction::Release(PointerButton::Secondary) if *drag != CameraDrag::Orbit => {
                if let CameraDrag::PendingPan(_) = *drag
                    && !over_ui.0
                {
                    clicks.write(WorldRightClick);
                }
                *drag = CameraDrag::Idle;
            }
            PointerAction::Release(PointerButton::Middle) if *drag == CameraDrag::Orbit => {
                *drag = CameraDrag::Idle;
            }
            PointerAction::Cancel => *drag = CameraDrag::Idle,
            _ => {}
        }
    }

    for mut camera in &mut cameras {
        let target = &mut camera.target;
        let forward = -Vec3::new(target.yaw.sin(), 0.0, target.yaw.cos());
        let right = Vec3::new(target.yaw.cos(), 0.0, -target.yaw.sin());

        // Keyboard and edge pan.
        let mut pan = Vec2::ZERO;
        let vertical_arrow =
            i8::from(keys.pressed(KeyCode::ArrowUp)) - i8::from(keys.pressed(KeyCode::ArrowDown));
        if keys.pressed(KeyCode::KeyW) || (!tilt && keys.pressed(KeyCode::ArrowUp)) {
            pan.y += 1.0;
        }
        if keys.pressed(KeyCode::KeyS) || (!tilt && keys.pressed(KeyCode::ArrowDown)) {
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
            && *drag == CameraDrag::Idle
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

        // Any input of the player's own stops automatic framing.
        if keys.any_pressed([KeyCode::KeyQ, KeyCode::KeyE])
            || (tilt && vertical_arrow != 0)
            || *drag == CameraDrag::Orbit
            || pan_delta != Vec2::ZERO
            || wheel_lines != 0.0
        {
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

        if tilt {
            target.pitch += f32::from(vertical_arrow) * settings.orbit_speed * dt;
        }

        // Mouse drags.
        if *drag == CameraDrag::Orbit {
            target.yaw -= motion.delta.x * 0.006;
            target.pitch += motion.delta.y * 0.004;
        }
        if pan_delta != Vec2::ZERO {
            // Move the focus so the floor under the cursor follows it.
            let metres_per_pixel =
                2.0 * target.distance * (settings.fov_degrees.to_radians() * 0.5).tan()
                    / window.height().max(1.0);
            let step = pan_delta * metres_per_pixel;
            target.focus += -right * step.x + forward * step.y / target.pitch.sin().max(0.3);
        }

        if wheel_lines != 0.0 {
            // macOS can deliver a Shift-wheel notch on the horizontal axis.
            if tilt {
                target.pitch += wheel_lines * 5f32.to_radians();
            } else if sideways {
                target.yaw -= wheel_lines * 8f32.to_radians();
            } else {
                target.distance *= (1.0 - 0.12 * wheel_lines).max(0.2);
            }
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
    let ray = window.cursor_position().and_then(|position| {
        let (camera, transform) = cameras.iter().next()?;
        camera
            .viewport_to_world(&GlobalTransform::from(*transform), position)
            .ok()
    });
    let point = ray.and_then(|ray| {
        let plane = Vec3::Y * level_floor_y(view.current);
        ray.plane_intersection_point(plane, InfinitePlane3d::new(Vec3::Y))
    });
    *cursor = CursorOnPlane {
        point,
        level: view.current,
        ray,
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::RenderTarget;
    use bevy::picking::pointer::Location;

    fn input_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<KeyboardCaptured>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<PointerOverUi>()
            .init_resource::<CameraSettings>()
            .add_message::<PointerInput>()
            .add_message::<WorldRightClick>()
            .add_systems(Update, orbit_input);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let camera = app.world_mut().spawn(OrbitCamera::default()).id();
        (app, window, camera)
    }

    #[test]
    fn shift_arrows_tilt_without_panning_and_respect_the_pitch_limits() {
        let (mut app, _, camera) = input_app();
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(std::time::Duration::from_millis(100));
        let pose = |app: &App| app.world().get::<OrbitCamera>(camera).unwrap().target;
        let start = pose(&app);
        let settings = app.world().resource::<CameraSettings>().clone();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::ShiftLeft);
        keys.press(KeyCode::ArrowUp);
        app.world_mut().resource_mut::<KeyboardCaptured>().0 = true;
        app.update();
        assert_eq!(pose(&app), start);

        app.world_mut().resource_mut::<KeyboardCaptured>().0 = false;
        for _ in 0..12 {
            app.update();
        }
        assert_eq!(
            pose(&app),
            OrbitPose {
                pitch: settings.max_pitch,
                ..start
            }
        );
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::ArrowUp);
        keys.press(KeyCode::ArrowDown);
        for _ in 0..12 {
            app.update();
        }
        assert_eq!(
            pose(&app),
            OrbitPose {
                pitch: settings.min_pitch,
                ..start
            }
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ShiftLeft);
        app.update();
        assert_ne!(pose(&app).focus, start.focus);
        assert_eq!(pose(&app).pitch, settings.min_pitch);
    }

    #[test]
    fn wheel_zooms_and_shift_wheel_tilts_for_both_scroll_units() {
        for (unit, step) in [(MouseScrollUnit::Line, 1.0), (MouseScrollUnit::Pixel, 40.0)] {
            let (mut app, _, camera) = input_app();
            let pose = |app: &App| app.world().get::<OrbitCamera>(camera).unwrap().target;
            let start = pose(&app);
            app.world_mut().insert_resource(AccumulatedMouseScroll {
                unit,
                delta: Vec2::new(0.0, step),
            });
            app.world_mut().resource_mut::<PointerOverUi>().0 = true;
            app.update();
            assert_eq!(pose(&app), start);
            assert!(!app.world().get::<OrbitCamera>(camera).unwrap().aimed);
            app.world_mut().resource_mut::<PointerOverUi>().0 = false;
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::ShiftRight);
            app.update();
            let tilted = pose(&app);
            assert_eq!(
                tilted,
                OrbitPose {
                    pitch: start.pitch + 5f32.to_radians(),
                    ..start
                }
            );
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::ShiftRight);
            app.update();
            assert_eq!(
                pose(&app),
                OrbitPose {
                    distance: start.distance * 0.88,
                    ..tilted
                }
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sideways_swipe_orbits_and_shifted_horizontal_wheel_tilts() {
        let (mut app, _, camera) = input_app();
        let pose = |app: &App| app.world().get::<OrbitCamera>(camera).unwrap().target;
        let start = pose(&app);
        app.world_mut().insert_resource(AccumulatedMouseScroll {
            unit: MouseScrollUnit::Pixel,
            delta: Vec2::new(40.0, 2.0),
        });
        app.update();
        let turned = pose(&app);
        assert_eq!(
            turned,
            OrbitPose {
                yaw: start.yaw - 8f32.to_radians(),
                ..start
            }
        );
        assert!(app.world().get::<OrbitCamera>(camera).unwrap().aimed);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.world_mut().insert_resource(AccumulatedMouseScroll {
            unit: MouseScrollUnit::Line,
            delta: Vec2::new(-1.0, 0.0),
        });
        app.update();
        assert_eq!(
            pose(&app),
            OrbitPose {
                pitch: turned.pitch - 5f32.to_radians(),
                ..turned
            }
        );
    }

    #[test]
    fn right_click_and_pan_are_mutually_exclusive() {
        let (mut app, window, camera) = input_app();
        let input = |app: &mut App, action, x| {
            app.world_mut().write_message(PointerInput::new(
                PointerId::Mouse,
                Location {
                    target: RenderTarget::default().normalize(Some(window)).unwrap(),
                    position: Vec2::new(x, 100.0),
                },
                action,
            ));
        };
        let focus = |app: &App| app.world().get::<OrbitCamera>(camera).unwrap().target.focus;
        let clicks = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<WorldRightClick>>()
                .drain()
                .count()
        };
        let press = PointerAction::Press(PointerButton::Secondary);
        let release = PointerAction::Release(PointerButton::Secondary);
        let movement = |dx| PointerAction::Move {
            delta: Vec2::new(dx, 0.0),
        };
        let start = focus(&app);

        input(&mut app, press, 100.0);
        input(&mut app, movement(1.0), 101.0);
        input(&mut app, release, 101.0);
        app.update();
        assert_eq!(focus(&app), start);
        assert_eq!(clicks(&mut app), 1);

        input(&mut app, press, 100.0);
        input(&mut app, movement(12.0), 112.0);
        app.update();
        assert_ne!(focus(&app), start);
        input(&mut app, movement(-12.0), 100.0);
        input(&mut app, release, 100.0);
        app.update();
        assert_eq!(clicks(&mut app), 0);

        app.world_mut().resource_mut::<PointerOverUi>().0 = true;
        input(&mut app, press, 100.0);
        app.update();
        app.world_mut().resource_mut::<PointerOverUi>().0 = false;
        input(&mut app, release, 100.0);
        app.update();
        assert_eq!(clicks(&mut app), 0);
    }
}
