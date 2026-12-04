//! Carrying staff on the cursor, RollerCoaster Tycoon style: hire someone
//! onto the cursor and drop them where they are needed, or pick up someone
//! already working and put them down somewhere else.
//!
//! - **Hiring.** The staff panel's Hire card puts a new hire of that role on
//!   the cursor ([`Carry::hire`]) and closes the panel. A left click on the
//!   floor sets them down there with [`StaffCommand::HireAt`]; the fee is
//!   paid then, on the server.
//! - **Moving.** With the Select tool, press on a staff member and drag: once
//!   the cursor has moved [`GRAB_DISTANCE`] they are picked up, and letting
//!   go sets them down with [`StaffCommand::Move`]. A plain click still just
//!   selects them. The selected-staff panel's "Pick up" button picks them up
//!   too ([`Carry::pick_up`]); then a left click sets them down.
//! - **Cancelling.** Esc or a right click puts them back: nothing is sent and
//!   nothing paid. Letting go of a drag over the interface or on a tile they
//!   cannot stand on cancels too; a click on such a tile does nothing, so the
//!   player can try again.
//!
//! The tile under the cursor is checked on the client's walkability map
//! ([`view::carried::drop_verdict`]) and drawn green or red; the server
//! checks it again and refuses with a reason if it disagrees. While someone
//! is carried the Select tool is active, and the click that sets them down
//! selects and builds nothing. What is carried is handed to
//! [`view::carried`] to draw.

use bevy::ecs::message::{MessageCursor, Messages};
use bevy::prelude::*;
use camera::{
    CameraSystems, CursorOnPlane, KeyboardCaptured, LevelMember, PointerOverUi, ViewLevel,
    WorldRightClick,
};
use protocol::coords::{TilePos, level_floor_y};
use protocol::defs::GameData;
use protocol::economy::Wallet;
use protocol::jobs::StaffRole;
use protocol::peons::{Peon, PeonMotion, StaffCommand, StaffId, StaffMember, StaffState};
use protocol::site::Site;
use view::Pickable3d;
use view::carried::{Carried, CarriedFigure, Landing, drop_verdict};
use view::mess::role_glyph;
use view::reach::ClientNav;

use crate::{ActiveTool, BuildToolSystems, Tool, selection};

/// How far the cursor must move on the floor, in metres, with the button
/// held on a staff member before they are picked up rather than selected.
pub const GRAB_DISTANCE: f32 = 0.35;

/// Hiring onto the cursor and moving staff by dragging.
pub struct CarryPlugin;

impl Plugin for CarryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Carry>()
            .init_resource::<PendingGrab>()
            .init_resource::<CarriedFigure>()
            .add_message::<StaffCommand>()
            .add_systems(
                PreUpdate,
                cancel_on_escape.after(bevy::input::InputSystems),
            )
            .add_systems(
                Update,
                (grab_staff, carry_staff)
                    .chain()
                    .after(CameraSystems)
                    .before(BuildToolSystems),
            );
    }
}

/// Who is on the cursor.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Carry {
    pub held: Option<Held>,
    /// Picked up by pressing and dragging: set down on release rather than
    /// with the next click.
    pub dragging: bool,
}

/// Someone on the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// A new hire, paid for when set down.
    Hire(StaffRole),
    /// A staff member already working, by their peon entity and staff id.
    Staff { peon: Entity, id: StaffId },
}

impl Carry {
    /// Puts a new hire of `role` on the cursor, to be set down with a click.
    pub fn hire(&mut self, role: StaffRole) {
        self.held = Some(Held::Hire(role));
        self.dragging = false;
    }

    /// Picks up staff member `id`, whose peon is `peon`. `dragging` when the
    /// button is held, to set them down on release.
    pub fn pick_up(&mut self, peon: Entity, id: StaffId, dragging: bool) {
        self.held = Some(Held::Staff { peon, id });
        self.dragging = dragging;
    }

    /// Puts them back: nothing is sent.
    pub fn cancel(&mut self) {
        self.held = None;
        self.dragging = false;
    }

    pub fn is_carrying(&self) -> bool {
        self.held.is_some()
    }
}

/// A press on a staff member, with where the cursor met the floor: a pick-up
/// if the cursor moves far enough before release.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct PendingGrab(pub Option<(Entity, StaffId, Vec3)>);

/// Esc puts back whoever is carried, before anything else sees the key.
fn cancel_on_escape(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    captured: Option<Res<KeyboardCaptured>>,
    mut carry: ResMut<Carry>,
) {
    let Some(mut keys) = keys else { return };
    if !carry.is_carrying() || captured.is_some_and(|c| c.0) {
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        carry.cancel();
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

/// With the Select tool, a press on a staff member followed by a drag picks
/// them up.
fn grab_staff(
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    buttons: Res<ButtonInput<MouseButton>>,
    active: Res<ActiveTool>,
    view: Option<Res<ViewLevel>>,
    pickables: Query<(
        Entity,
        &Transform,
        &Pickable3d,
        Option<&LevelMember>,
        Option<&Visibility>,
    )>,
    members: Query<&StaffMember>,
    mut pending: ResMut<PendingGrab>,
    mut carry: ResMut<Carry>,
) {
    if carry.is_carrying() {
        pending.0 = None;
        return;
    }
    if buttons.just_pressed(MouseButton::Left) {
        pending.0 = None;
        if !over_ui.0
            && active.can_inspect()
            && let (Some(ray), Some(point)) = (cursor.ray, cursor.point)
        {
            let level = view.map_or(cursor.level, |view| view.current);
            let hit = selection::pick(
                ray,
                level,
                pickables
                    .iter()
                    .map(|(entity, transform, pickable, member, visibility)| {
                        (
                            entity,
                            *transform,
                            *pickable,
                            member.map(|m| m.0),
                            visibility != Some(&Visibility::Hidden),
                        )
                    }),
            );
            if let Some(peon) = hit
                && let Ok(member) = members.get(peon)
                && member.state != StaffState::Leaving
            {
                pending.0 = Some((peon, member.id, point));
            }
        }
    }
    if !buttons.pressed(MouseButton::Left) {
        pending.0 = None;
        return;
    }
    if let Some((peon, id, start)) = pending.0
        && cursor
            .point
            .is_some_and(|point| point.distance(start) > GRAB_DISTANCE)
    {
        carry.pick_up(peon, id, true);
        pending.0 = None;
    }
}

/// Follows the cursor with whoever is carried, sets them down or puts them
/// back, and tells the view what to draw.
fn carry_staff(
    cursor: Res<CursorOnPlane>,
    over_ui: Res<PointerOverUi>,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    site: Option<Res<Site>>,
    nav: Option<Res<ClientNav>>,
    wallet: Option<Res<Wallet>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    (mut right_clicks, mut seen_clicks): (
        ResMut<Messages<WorldRightClick>>,
        Local<MessageCursor<WorldRightClick>>,
    ),
    peons: Query<(&Peon, &PeonMotion, Option<&StaffMember>)>,
    mut active: ResMut<ActiveTool>,
    mut carry: ResMut<Carry>,
    mut figure: ResMut<CarriedFigure>,
    mut send: MessageWriter<StaffCommand>,
) {
    let right_click = seen_clicks.read(&right_clicks).count() > 0;
    let mut next = CarriedFigure {
        landing: figure.landing,
        ..default()
    };
    if let Some(Held::Staff { peon, .. }) = carry.held {
        // Gone, or let go and on the way out: nothing to carry.
        let here = peons
            .get(peon)
            .is_ok_and(|(_, _, member)| member.is_some_and(|m| m.state != StaffState::Leaving));
        if !here {
            carry.cancel();
        }
    }
    if carry.is_carrying() && right_click {
        carry.cancel();
        // The right click put them back; it does not also close the
        // selection or put the tool away.
        right_clicks.clear();
    }
    let Some(held) = carry.held else {
        if *figure != next {
            *figure = next;
        }
        return;
    };
    if active.tool != Tool::Select {
        active.tool = Tool::Select;
    }

    let tile = cursor
        .point
        .map(|point| TilePos::from_world(point, cursor.level));
    let verdict = match tile {
        Some(tile) => drop_verdict(nav.as_deref(), site.as_deref(), tile),
        None => Err("Point at the floor"),
    };

    let set_down = if carry.dragging {
        buttons.just_released(MouseButton::Left)
    } else {
        buttons.just_pressed(MouseButton::Left) && !over_ui.0
    };
    if set_down {
        if !carry.dragging {
            // The click sets them down; it selects and builds nothing.
            buttons.clear_just_pressed(MouseButton::Left);
        }
        match (tile, verdict) {
            (Some(tile), Ok(())) if !(carry.dragging && over_ui.0) => {
                match held {
                    Held::Hire(role) => {
                        send.write(StaffCommand::HireAt { role, tile });
                    }
                    Held::Staff { peon, id } => {
                        send.write(StaffCommand::Move { staff: id, tile });
                        if let Ok((_, motion, _)) = peons.get(peon) {
                            let centre = tile.center();
                            next.landing = Some(Landing {
                                peon,
                                at: Vec3::new(centre.x, level_floor_y(tile.level), centre.z),
                                from: motion.pos,
                                since: time.elapsed_secs(),
                            });
                        }
                    }
                }
                carry.cancel();
            }
            // Let go of a drag where they cannot go: back where they were.
            _ if carry.dragging => carry.cancel(),
            // A click where they cannot go: keep hold, to try again.
            _ => {}
        }
        if !carry.is_carrying() {
            if *figure != next {
                *figure = next;
            }
            return;
        }
    }

    let mut label = Vec::new();
    let carried = match held {
        Held::Hire(role) => {
            label.push(format!("{} New {}", role_glyph(role), role.label()));
            if let Some(def) = data.staff(role) {
                let short = wallet.is_some_and(|w| w.balance < def.hire_fee);
                label.push(format!(
                    "Fee {}  \u{00B7}  {} a day{}",
                    def.hire_fee.whole(),
                    def.wage.whole(),
                    if short { "  \u{00B7}  can't afford" } else { "" }
                ));
            }
            Carried::Hire(role)
        }
        Held::Staff { peon, .. } => {
            let name = peons.get(peon).map_or(String::new(), |(p, _, member)| {
                let glyph = member.map_or("", |m| role_glyph(m.role));
                format!("{glyph} {}", p.name)
            });
            label.push(name);
            Carried::Peon(peon)
        }
    };
    label.push(match verdict {
        Ok(()) if carry.dragging => "Let go to set down".to_owned(),
        Ok(()) => "Click to set down  \u{00B7}  Esc to cancel".to_owned(),
        Err(reason) => reason.to_owned(),
    });
    next.held = Some(carried);
    next.at = cursor.point;
    next.tile = tile;
    next.valid = verdict.is_ok();
    next.label = label;
    if *figure != next {
        *figure = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::economy::Money;
    use protocol::peons::PeonRole;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        app.insert_resource(Site::from_map(&data.maps[0]))
            .insert_resource(data)
            .insert_resource(Wallet {
                balance: Money::credits(5_000),
            })
            .init_resource::<CursorOnPlane>()
            .init_resource::<PointerOverUi>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ActiveTool>()
            .init_resource::<crate::Selection>()
            .add_message::<WorldRightClick>()
            .add_plugins(CarryPlugin)
            .add_systems(Update, selection::click_to_select.after(carry_staff));
        app.update();
        app
    }

    enum Mouse {
        Press,
        Hold,
        Release,
    }

    /// One frame with the cursor at `(x, z)`; returns the staff commands sent.
    fn frame(app: &mut App, x: f32, z: f32, mouse: Mouse) -> Vec<StaffCommand> {
        let point = Vec3::new(x, 0.0, z);
        let eye = point + Vec3::new(20.0, 30.0, 20.0);
        {
            let mut cursor = app.world_mut().resource_mut::<CursorOnPlane>();
            cursor.point = Some(point);
            cursor.ray = Some(Ray3d::new(eye, Dir3::new(point - eye).unwrap()));
        }
        {
            let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            match mouse {
                Mouse::Press => buttons.press(MouseButton::Left),
                Mouse::Hold => {}
                Mouse::Release => buttons.release(MouseButton::Left),
            }
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<Messages<StaffCommand>>()
            .drain()
            .collect()
    }

    fn carry(app: &App) -> Carry {
        *app.world().resource::<Carry>()
    }

    fn spawn_janitor(app: &mut App, x: f32, z: f32, state: StaffState) -> Entity {
        let pos = Vec3::new(x, 0.0, z);
        app.world_mut()
            .spawn((
                Peon {
                    species: "axolotl".into(),
                    name: "Mopsy".into(),
                    role: PeonRole::Staff {
                        role: StaffRole::Janitor,
                    },
                },
                PeonMotion {
                    pos,
                    ..default()
                },
                StaffMember {
                    id: StaffId(7),
                    role: StaffRole::Janitor,
                    state,
                    job: None,
                    wage: Money::credits(120),
                    fatigue: 0,
                    hired_day: 1,
                    room: None,
                },
                Transform::from_translation(pos),
                Visibility::default(),
                Pickable3d::new(
                    Vec3::new(-0.4, 0.0, -0.4),
                    Vec3::new(0.4, 1.6, 0.4),
                    view::PickKind::Peon,
                ),
            ))
            .id()
    }

    #[test]
    fn a_hire_on_the_cursor_is_set_down_with_a_click() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<ActiveTool>()
            .tool = Tool::Floor;
        app.world_mut()
            .resource_mut::<Carry>()
            .hire(StaffRole::Technician);
        // Following the cursor: nothing sent, the figure drawn, the tool
        // back to Select so nothing gets built.
        assert!(frame(&mut app, 12.5, 14.5, Mouse::Hold).is_empty());
        assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Select);
        let figure = app.world().resource::<CarriedFigure>().clone();
        assert_eq!(figure.held, Some(Carried::Hire(StaffRole::Technician)));
        assert_eq!(figure.tile, Some(TilePos::new(12, 14, 0)));
        assert!(figure.valid);
        assert!(figure.label.iter().any(|line| line.contains("Fee")));
        // A click sets them down there.
        assert_eq!(
            frame(&mut app, 12.5, 14.5, Mouse::Press),
            [StaffCommand::HireAt {
                role: StaffRole::Technician,
                tile: TilePos::new(12, 14, 0),
            }]
        );
        assert!(!carry(&app).is_carrying());
        assert_eq!(app.world().resource::<CarriedFigure>().held, None);
        // The click selected nothing.
        assert_eq!(app.world().resource::<crate::Selection>().entity, None);
    }

    #[test]
    fn a_click_off_the_site_keeps_hold() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<Carry>()
            .hire(StaffRole::Janitor);
        assert!(frame(&mut app, -3.5, 4.5, Mouse::Press).is_empty());
        assert!(carry(&app).is_carrying());
        assert!(!app.world().resource::<CarriedFigure>().valid);
    }

    #[test]
    fn escape_and_right_click_put_a_hire_back_with_nothing_sent() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<Carry>()
            .hire(StaffRole::Janitor);
        frame(&mut app, 10.5, 10.5, Mouse::Hold);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        assert!(frame(&mut app, 10.5, 10.5, Mouse::Hold).is_empty());
        assert!(!carry(&app).is_carrying());
        assert!(frame(&mut app, 10.5, 10.5, Mouse::Press).is_empty());

        app.world_mut()
            .resource_mut::<Carry>()
            .hire(StaffRole::Janitor);
        frame(&mut app, 10.5, 10.5, Mouse::Hold);
        app.world_mut().write_message(WorldRightClick);
        assert!(frame(&mut app, 10.5, 10.5, Mouse::Hold).is_empty());
        assert!(!carry(&app).is_carrying());
        assert_eq!(app.world().resource::<CarriedFigure>().held, None);
    }

    #[test]
    fn dragging_a_staff_member_moves_them_and_a_click_only_selects() {
        let mut app = app();
        let janitor = spawn_janitor(&mut app, 20.5, 20.5, StaffState::Working);
        // A plain click selects.
        frame(&mut app, 20.5, 20.5, Mouse::Press);
        assert!(frame(&mut app, 20.5, 20.5, Mouse::Release).is_empty());
        assert!(!carry(&app).is_carrying());
        assert_eq!(
            app.world().resource::<crate::Selection>().entity,
            Some(janitor)
        );
        // Press and drag picks them up, and the figure is them.
        frame(&mut app, 20.5, 20.5, Mouse::Press);
        assert!(frame(&mut app, 22.5, 21.5, Mouse::Hold).is_empty());
        assert_eq!(
            carry(&app),
            Carry {
                held: Some(Held::Staff {
                    peon: janitor,
                    id: StaffId(7)
                }),
                dragging: true,
            }
        );
        assert_eq!(
            app.world().resource::<CarriedFigure>().held,
            Some(Carried::Peon(janitor))
        );
        // Letting go sets them down.
        assert_eq!(
            frame(&mut app, 25.5, 21.5, Mouse::Release),
            [StaffCommand::Move {
                staff: StaffId(7),
                tile: TilePos::new(25, 21, 0)
            }]
        );
        assert!(!carry(&app).is_carrying());
        let landing = app.world().resource::<CarriedFigure>().landing.unwrap();
        assert_eq!(landing.peon, janitor);
        assert_eq!(landing.from, Vec3::new(20.5, 0.0, 20.5));
    }

    #[test]
    fn a_drag_let_go_off_the_site_or_cancelled_sends_nothing() {
        let mut app = app();
        spawn_janitor(&mut app, 20.5, 20.5, StaffState::Idle);
        frame(&mut app, 20.5, 20.5, Mouse::Press);
        frame(&mut app, 22.5, 21.5, Mouse::Hold);
        assert!(carry(&app).is_carrying());
        assert!(frame(&mut app, -5.5, 21.5, Mouse::Release).is_empty());
        assert!(!carry(&app).is_carrying());

        frame(&mut app, 20.5, 20.5, Mouse::Press);
        frame(&mut app, 22.5, 21.5, Mouse::Hold);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        frame(&mut app, 22.5, 21.5, Mouse::Hold);
        assert!(!carry(&app).is_carrying());
        assert!(frame(&mut app, 22.5, 21.5, Mouse::Release).is_empty());
    }

    #[test]
    fn staff_on_their_way_out_cannot_be_picked_up() {
        let mut app = app();
        spawn_janitor(&mut app, 20.5, 20.5, StaffState::Leaving);
        frame(&mut app, 20.5, 20.5, Mouse::Press);
        frame(&mut app, 22.5, 21.5, Mouse::Hold);
        assert!(!carry(&app).is_carrying());
        assert!(frame(&mut app, 22.5, 21.5, Mouse::Release).is_empty());
    }
}
