//! Drives the inspector with synthetic input, no window needed.

use std::time::Duration;

use bevy::ecs::message::Messages;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::Pressed;
use bevy::ui_widgets::Activate;
use buildtools::Selection;
use protocol::build::{BuildCommand, PlacedObject};
use protocol::coords::{Rotation, TilePos};
use protocol::defs::{Footprint, GameData, ObjectLayer};
use protocol::economy::{EconomyCommand, Money, PortSettings, Stock, StockSlot};

use super::*;
use crate::inspector::{
    AutoRestockToggle, CloseInspector, DemolishButton, DemolishConfirm, DemolishYes, StepTarget,
    Stepper,
};

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data: GameData = content::load_game_data(&root).expect("data");
    app.insert_resource(data)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .insert_resource(PortSettings {
            landing_fee: Money::credits(20),
        })
        .init_resource::<Selection>()
        .add_message::<EconomyCommand>()
        .add_message::<BuildCommand>()
        .add_plugins(InspectorPlugin);
    app.update();
    app
}

const ORIGIN: TilePos = TilePos::new(30, 40, 0);

fn slot(good: &str, price: i64) -> StockSlot {
    StockSlot {
        good: good.into(),
        units: 6,
        capacity: 12,
        price: Money::hundredths(price),
        auto_restock: true,
        incoming: 0,
        due: None,
        cannot_afford: false,
    }
}

fn spawn_cabinet(app: &mut App) -> Entity {
    app.world_mut()
        .spawn((
            PlacedObject {
                def: "drink_cabinet".into(),
                origin: ORIGIN,
                rotation: Rotation::default(),
                size: Footprint::new(1, 1),
                layer: ObjectLayer::Standard,
                owner: None,
            },
            Stock {
                slots: vec![slot("sludge_fizz", 240), slot("nebula_nectar", 330)],
            },
        ))
        .id()
}

fn select(app: &mut App, entity: Option<Entity>) {
    app.world_mut().resource_mut::<Selection>().entity = entity;
    app.update();
}

fn sent(app: &mut App) -> Vec<EconomyCommand> {
    app.world_mut()
        .resource_mut::<Messages<EconomyCommand>>()
        .drain()
        .collect()
}

fn find<C: Component>(app: &mut App, pick: impl Fn(&C) -> bool) -> Entity {
    let mut query = app.world_mut().query::<(Entity, &C)>();
    query
        .iter(app.world())
        .find(|(_, c)| pick(c))
        .map(|(entity, _)| entity)
        .expect("component on screen")
}

fn panel_shown(app: &mut App) -> bool {
    let mut query = app.world_mut().query::<(&InspectorPanel, &Node)>();
    let (_, node) = query.single(app.world()).unwrap();
    node.display != Display::None
}

#[test]
fn selecting_a_cabinet_opens_its_panel_and_clearing_closes_it() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    assert!(!panel_shown(&mut app));
    select(&mut app, Some(cabinet));
    assert!(panel_shown(&mut app));
    let mut query = app.world_mut().query::<&InspectorPanel>();
    assert_eq!(
        query.single(app.world()).unwrap().shape,
        PanelShape::Stock {
            entity: cabinet,
            slots: 2
        }
    );
    select(&mut app, None);
    assert!(!panel_shown(&mut app));
}

#[test]
fn price_buttons_send_set_price_and_repeat_while_held() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let plus = find::<Stepper>(&mut app, |s| {
        s.target == StepTarget::Slot(0) && s.direction == 1
    });
    app.world_mut().entity_mut(plus).insert(Pressed);
    app.update();
    // A step of 0.10 at 2.40.
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::SetPrice {
            object: ORIGIN,
            slot: 0,
            price: Money::hundredths(250),
        }]
    );
    // Held: after the delay it repeats, counting from what it last sent
    // even though the server has not answered.
    for _ in 0..6 {
        app.update();
    }
    let repeats = sent(&mut app);
    assert!(repeats.len() >= 2, "repeats: {repeats:?}");
    let prices: Vec<i64> = repeats
        .iter()
        .map(|command| match command {
            EconomyCommand::SetPrice { price, slot: 0, .. } => price.0,
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert!(prices.windows(2).all(|w| w[1] > w[0]), "{prices:?}");
    assert!(prices[0] > 250);
    // Released: no more.
    app.world_mut().entity_mut(plus).remove::<Pressed>();
    app.update();
    app.update();
    assert!(sent(&mut app).is_empty());
}

#[test]
fn minus_lowers_the_second_slot() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let minus = find::<Stepper>(&mut app, |s| {
        s.target == StepTarget::Slot(1) && s.direction == -1
    });
    app.world_mut().entity_mut(minus).insert(Pressed);
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::SetPrice {
            object: ORIGIN,
            slot: 1,
            price: Money::hundredths(320),
        }]
    );
}

#[test]
fn auto_restock_toggle_and_restock_now() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let toggle = find::<AutoRestockToggle>(&mut app, |t| t.0 == 1);
    app.world_mut().trigger(Activate { entity: toggle });
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::SetAutoRestock {
            object: ORIGIN,
            slot: 1,
            enabled: false,
        }]
    );
    let restock = find::<inspector::RestockButton>(&mut app, |r| r.0 == 0);
    app.world_mut().trigger(Activate { entity: restock });
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::RestockNow {
            object: ORIGIN,
            slot: 0
        }]
    );
}

#[test]
fn close_button_clears_the_selection() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let close = find::<CloseInspector>(&mut app, |_| true);
    app.world_mut().trigger(Activate { entity: close });
    app.update();
    assert_eq!(app.world().resource::<Selection>().entity, None);
    assert!(!panel_shown(&mut app));
}

#[test]
fn demolish_asks_inline_before_sending() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let demolish = find::<DemolishButton>(&mut app, |_| true);
    app.world_mut().trigger(Activate { entity: demolish });
    app.update();
    // Nothing is sent yet; the confirmation row is showing.
    assert!(
        app.world_mut()
            .resource_mut::<Messages<BuildCommand>>()
            .drain()
            .next()
            .is_none()
    );
    let mut rows = app
        .world_mut()
        .query_filtered::<&Node, With<DemolishConfirm>>();
    assert_eq!(rows.single(app.world()).unwrap().display, Display::Flex);
    let yes = find::<DemolishYes>(&mut app, |_| true);
    app.world_mut().trigger(Activate { entity: yes });
    app.update();
    let built: Vec<BuildCommand> = app
        .world_mut()
        .resource_mut::<Messages<BuildCommand>>()
        .drain()
        .collect();
    assert_eq!(built, [BuildCommand::RemoveObject { tile: ORIGIN }]);
}

#[test]
fn landing_fee_stepper_on_a_pad() {
    let mut app = app();
    let pad = app
        .world_mut()
        .spawn(PlacedObject {
            def: "landing_pad".into(),
            origin: TilePos::new(90, 70, 0),
            rotation: Rotation::default(),
            size: Footprint::new(12, 12),
            layer: ObjectLayer::Ground,
            owner: None,
        })
        .id();
    select(&mut app, Some(pad));
    let plus = find::<Stepper>(&mut app, |s| {
        s.target == StepTarget::LandingFee && s.direction == 1
    });
    app.world_mut().entity_mut(plus).insert(Pressed);
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::SetLandingFee {
            fee: Money::credits(25)
        }]
    );
}

#[test]
fn refusals_show_a_notice_that_fades() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            500,
        )))
        .init_resource::<UiScale>()
        .init_resource::<LastNotice>()
        .add_message::<protocol::feedback::CommandRejected>()
        .add_message::<Explain>()
        .add_systems(
            Update,
            (notices::show_rejections, notices::fade_notices).chain(),
        );
    app.update();
    app.world_mut()
        .write_message(protocol::feedback::CommandRejected {
            reason: "Not enough money".into(),
        });
    app.update();
    assert_eq!(
        app.world().resource::<LastNotice>().0.as_deref(),
        Some("Not enough money")
    );
    let mut notices = app.world_mut().query::<&notices::Notice>();
    assert_eq!(notices.iter(app.world()).count(), 1);
    let mut texts = app.world_mut().query::<&Text>();
    assert!(
        texts
            .iter(app.world())
            .any(|text| text.0.contains("Not enough money"))
    );
    // Gone after a few seconds.
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(notices.iter(app.world()).count(), 0);
}

// ---------------------------------------------------------------------------
// Staff panel, overlay and Esc.

use protocol::jobs::StaffRole;
use protocol::peons::{RosterEntry, StaffCommand, StaffId, StaffRoster, StaffState};

use crate::staff::{FireButton, FireNo, FireYes, HireButton, StaffPanelState};
use crate::style::Styled;

fn staff_app(balance: Money) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data: GameData = content::load_game_data(&root).expect("data");
    app.insert_resource(data)
        .insert_resource(protocol::economy::Wallet { balance })
        .insert_resource(StaffRoster {
            staff: vec![RosterEntry {
                id: StaffId(7),
                name: "Mopsy".into(),
                species: "axolotl".into(),
                role: StaffRole::Janitor,
                state: StaffState::Working,
                job: Some(protocol::jobs::JobKind::CleanTile),
                wage: Money::credits(120),
                fatigue: 10,
                room: None,
            }],
            wages_due: Money::credits(120),
            unpaid: false,
        })
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<StaffCommand>()
        .add_observer(staff::on_staff_activate)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(staff::staff_panel());
        })
        .add_systems(
            Update,
            (
                panels::keep_one_panel,
                panels::handle_escape,
                staff::show_staff_panel,
                staff::rebuild_roster,
                staff::refresh_staff_panel,
            )
                .chain(),
        );
    init_panels(&mut app);
    app.world_mut().resource_mut::<StaffPanelState>().open = true;
    app.update();
    app.update();
    app
}

fn staff_sent(app: &mut App) -> Vec<StaffCommand> {
    app.world_mut()
        .resource_mut::<Messages<StaffCommand>>()
        .drain()
        .collect()
}

fn click<C: Component>(app: &mut App, pick: impl Fn(&C) -> bool) {
    let entity = find::<C>(app, pick);
    app.world_mut().trigger(Activate { entity });
    app.update();
}

fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(key);
    keys.clear();
}

fn staff_panel_shown(app: &mut App) -> bool {
    let mut query = app
        .world_mut()
        .query_filtered::<&Node, With<staff::StaffPanel>>();
    query.single(app.world()).unwrap().display != Display::None
}

#[test]
fn hire_buttons_send_hire_for_their_role() {
    let mut app = staff_app(Money::credits(5_000));
    click::<HireButton>(&mut app, |b| b.0 == StaffRole::Technician);
    assert_eq!(
        staff_sent(&mut app),
        [StaffCommand::Hire {
            role: StaffRole::Technician
        }]
    );
    click::<HireButton>(&mut app, |b| b.0 == StaffRole::Janitor);
    assert_eq!(
        staff_sent(&mut app),
        [StaffCommand::Hire {
            role: StaffRole::Janitor
        }]
    );
}

#[test]
fn hiring_is_greyed_out_when_the_fee_is_too_much() {
    // A janitor's fee is 150, a technician's 250.
    let mut app = staff_app(Money::credits(200));
    let mut query = app.world_mut().query::<(&HireButton, &Styled)>();
    let disabled: Vec<(StaffRole, bool)> = query
        .iter(app.world())
        .map(|(button, style)| (button.0, style.disabled))
        .collect();
    assert!(disabled.contains(&(StaffRole::Janitor, false)));
    assert!(disabled.contains(&(StaffRole::Technician, true)));
    click::<HireButton>(&mut app, |b| b.0 == StaffRole::Technician);
    assert!(staff_sent(&mut app).is_empty());
}

#[test]
fn firing_asks_inline_before_sending() {
    let mut app = staff_app(Money::credits(5_000));
    click::<FireButton>(&mut app, |b| b.0 == StaffId(7));
    // Nothing sent; the confirmation is up.
    assert!(staff_sent(&mut app).is_empty());
    assert_eq!(
        app.world().resource::<StaffPanelState>().confirm_fire,
        Some(StaffId(7))
    );
    // "Keep" backs out without sending.
    click::<FireNo>(&mut app, |_| true);
    assert!(staff_sent(&mut app).is_empty());
    assert_eq!(app.world().resource::<StaffPanelState>().confirm_fire, None);
    // Ask again and confirm.
    click::<FireButton>(&mut app, |b| b.0 == StaffId(7));
    click::<FireYes>(&mut app, |b| b.0 == StaffId(7));
    assert_eq!(
        staff_sent(&mut app),
        [StaffCommand::Fire { staff: StaffId(7) }]
    );
    assert_eq!(app.world().resource::<StaffPanelState>().confirm_fire, None);
}

#[test]
fn escape_backs_out_of_the_staff_panel_a_step_at_a_time() {
    let mut app = staff_app(Money::credits(5_000));
    assert!(staff_panel_shown(&mut app));
    click::<FireButton>(&mut app, |b| b.0 == StaffId(7));
    // First Esc cancels the pending firing, and sends nothing.
    tap(&mut app, KeyCode::Escape);
    let state = *app.world().resource::<StaffPanelState>();
    assert_eq!(state.confirm_fire, None);
    assert!(state.open);
    assert!(staff_panel_shown(&mut app));
    // The second closes the panel.
    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().resource::<StaffPanelState>().open);
    assert!(!staff_panel_shown(&mut app));
    assert!(staff_sent(&mut app).is_empty());
}

/// The panels' shared state: which are open, inline confirmations, typing.
fn init_panels(app: &mut App) {
    app.init_resource::<StaffPanelState>()
        .init_resource::<LedgerOpen>()
        .init_resource::<RoomsListState>()
        .init_resource::<ResearchPanelState>()
        .init_resource::<PortPanelState>()
        .init_resource::<panels::PanelStack>()
        .init_resource::<InlineConfirm>()
        .init_resource::<TextEntry>()
        .init_resource::<camera::KeyboardCaptured>();
}

fn hud_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<view::surface::TileOverlay>()
        .init_resource::<camera::ViewLevel>()
        .add_message::<protocol::clock::SetSpeed>()
        .add_message::<camera::FocusCamera>()
        .add_observer(hud::on_hud_activate)
        .add_systems(
            Update,
            (
                panels::keep_one_panel,
                panels::handle_escape,
                hud::overlay_hotkey,
            )
                .chain(),
        );
    init_panels(&mut app);
    app.update();
    app
}

#[test]
fn o_and_the_hud_button_toggle_the_overlay() {
    let mut app = hud_app();
    let channel = |app: &App| app.world().resource::<view::surface::TileOverlay>().channel;
    assert_eq!(channel(&app), None);
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(
        channel(&app),
        Some(view::surface::OverlayChannel::Cleanliness)
    );
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(channel(&app), None);
    let button = app.world_mut().spawn(hud::OverlayButton).id();
    app.world_mut().trigger(Activate { entity: button });
    app.update();
    assert_eq!(
        channel(&app),
        Some(view::surface::OverlayChannel::Cleanliness)
    );
}

#[test]
fn the_staff_and_ledger_buttons_take_turns_and_escape_closes_them() {
    let mut app = hud_app();
    let staff_button = app.world_mut().spawn(hud::StaffButton).id();
    app.world_mut().trigger(Activate {
        entity: staff_button,
    });
    app.update();
    assert!(app.world().resource::<StaffPanelState>().open);
    // Opening the ledger closes the staff panel: they share the left side.
    let ledger_button = app.world_mut().spawn(hud::LedgerButton).id();
    app.world_mut().trigger(Activate {
        entity: ledger_button,
    });
    app.update();
    assert!(app.world().resource::<LedgerOpen>().0);
    assert!(!app.world().resource::<StaffPanelState>().open);
    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().resource::<LedgerOpen>().0);
    // Esc with the overlay on leaves it on: it is not a panel.
    tap(&mut app, KeyCode::KeyO);
    tap(&mut app, KeyCode::Escape);
    assert!(
        app.world()
            .resource::<view::surface::TileOverlay>()
            .channel
            .is_some()
    );
}

// ---------------------------------------------------------------------------
// The room inspector.

use protocol::coords::TileRect;
use protocol::rooms::{
    Room, RoomCommand, RoomEntrances, RoomId, RoomProblem, RoomShape, RoomStats, RoomStatus,
};

use crate::room_panel::{
    AssignButton, ChangeTypeButton, DeleteRoomButton, DeleteRoomConfirm, DeleteRoomNo,
    DeleteRoomYes, RenameButton, SetTypeButton, UnassignButton,
};

fn room_app() -> (App, Entity) {
    let mut app = app();
    init_panels(&mut app);
    app.init_resource::<ButtonInput<KeyCode>>().add_systems(
        Update,
        (panels::type_into_entry, panels::keep_one_panel, panels::handle_escape).chain(),
    )
    .add_message::<bevy::input::keyboard::KeyboardInput>();
    app.insert_resource(StaffRoster {
        staff: vec![
            RosterEntry {
                id: StaffId(3),
                name: "Gristle".into(),
                species: "toad".into(),
                role: StaffRole::Cook,
                state: StaffState::Idle,
                job: None,
                wage: Money::credits(140),
                fatigue: 0,
                room: None,
            },
            RosterEntry {
                id: StaffId(4),
                name: "Mopsy".into(),
                species: "axolotl".into(),
                role: StaffRole::Janitor,
                state: StaffState::Idle,
                job: None,
                wage: Money::credits(120),
                fatigue: 0,
                room: None,
            },
        ],
        wages_due: Money::ZERO,
        unpaid: false,
    });
    let bounds = TileRect::from_corners(TilePos::new(10, 10, 0), TilePos::new(14, 13, 0));
    let room = app
        .world_mut()
        .spawn((
            Room {
                id: RoomId(9),
                kind: "diner".into(),
                name: "Greasy Joe's".into(),
                owner: None,
                level: 0,
            },
            RoomShape { tiles: 20, bounds },
            RoomStatus {
                working: false,
                problems: vec![RoomProblem::NoStaff {
                    role: "cook".into(),
                    have: 0,
                    need: 1,
                }],
            },
            RoomStats {
                area: 20,
                widest: 4,
                ..default()
            },
            RoomEntrances::default(),
        ))
        .id();
    select(&mut app, Some(room));
    app.update();
    (app, room)
}

fn rooms_sent(app: &mut App) -> Vec<RoomCommand> {
    app.world_mut()
        .resource_mut::<Messages<RoomCommand>>()
        .drain()
        .collect()
}

fn texts(app: &mut App) -> Vec<String> {
    let mut query = app.world_mut().query::<&Text>();
    query.iter(app.world()).map(|t| t.0.clone()).collect()
}

#[test]
fn selecting_a_room_shows_its_checklist() {
    let (mut app, room) = room_app();
    let mut query = app.world_mut().query::<&InspectorPanel>();
    assert_eq!(
        query.single(app.world()).unwrap().shape,
        PanelShape::Room { entity: room }
    );
    let shown = texts(&mut app);
    assert!(shown.contains(&"Greasy Joe's".to_owned()), "{shown:?}");
    assert!(shown.contains(&"No cook assigned".to_owned()), "{shown:?}");
    assert!(shown.iter().any(|t| t.starts_with("At least 16 tiles")), "{shown:?}");
}

#[test]
fn deleting_a_room_asks_inline_and_esc_backs_out() {
    let (mut app, _) = room_app();
    click::<DeleteRoomButton>(&mut app, |_| true);
    assert!(rooms_sent(&mut app).is_empty());
    let mut rows = app
        .world_mut()
        .query_filtered::<&Node, With<DeleteRoomConfirm>>();
    assert_eq!(rows.single(app.world()).unwrap().display, Display::Flex);
    // Esc dismisses the question, and keeps the room selected.
    tap(&mut app, KeyCode::Escape);
    assert_eq!(rows.single(app.world()).unwrap().display, Display::None);
    assert!(app.world().resource::<Selection>().entity.is_some());
    // "Keep it" backs out too.
    click::<DeleteRoomButton>(&mut app, |_| true);
    click::<DeleteRoomNo>(&mut app, |_| true);
    assert!(rooms_sent(&mut app).is_empty());
    click::<DeleteRoomButton>(&mut app, |_| true);
    click::<DeleteRoomYes>(&mut app, |_| true);
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::Delete { room: RoomId(9) }]
    );
    assert_eq!(app.world().resource::<Selection>().entity, None);
}

#[test]
fn the_room_inspector_assigns_and_takes_off_staff() {
    let (mut app, _) = room_app();
    // Only the cook is offered: a diner needs a cook.
    let offered: Vec<StaffId> = {
        let mut query = app.world_mut().query::<&AssignButton>();
        query.iter(app.world()).map(|b| b.0).collect()
    };
    assert_eq!(offered, [StaffId(3)]);
    click::<AssignButton>(&mut app, |b| b.0 == StaffId(3));
    let sent: Vec<StaffCommand> = app
        .world_mut()
        .resource_mut::<Messages<StaffCommand>>()
        .drain()
        .collect();
    assert_eq!(
        sent,
        [StaffCommand::Assign {
            staff: StaffId(3),
            room: RoomId(9)
        }]
    );
    // Once the roster says so, the cook is listed with a button to take them off.
    app.world_mut().resource_mut::<StaffRoster>().staff[0].room = Some(RoomId(9));
    app.update();
    click::<UnassignButton>(&mut app, |b| b.0 == StaffId(3));
    let sent: Vec<StaffCommand> = app
        .world_mut()
        .resource_mut::<Messages<StaffCommand>>()
        .drain()
        .collect();
    assert_eq!(sent, [StaffCommand::Unassign { staff: StaffId(3) }]);
}

#[test]
fn renaming_and_retyping_a_room_send_room_commands() {
    let (mut app, _) = room_app();
    click::<RenameButton>(&mut app, |_| true);
    assert!(app.world().resource::<TextEntry>().is_active());
    let type_key = |app: &mut App, key: bevy::input::keyboard::Key| {
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code: KeyCode::KeyA,
                logical_key: key,
                state: bevy::input::ButtonState::Pressed,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        app.update();
    };
    for _ in 0.."Greasy Joe's".len() {
        type_key(&mut app, bevy::input::keyboard::Key::Backspace);
    }
    type_key(&mut app, bevy::input::keyboard::Key::Character("Mo's".into()));
    // Typing captures the keyboard: Esc and tool keys are the entry's.
    assert!(app.world().resource::<camera::KeyboardCaptured>().0);
    type_key(&mut app, bevy::input::keyboard::Key::Enter);
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::Rename {
            room: RoomId(9),
            name: "Mo's".into()
        }]
    );
    assert!(!app.world().resource::<TextEntry>().is_active());
    click::<ChangeTypeButton>(&mut app, |_| true);
    click::<SetTypeButton>(&mut app, |b| b.0 == "snack_bar");
    assert_eq!(
        rooms_sent(&mut app),
        [RoomCommand::SetType {
            room: RoomId(9),
            kind: "snack_bar".into()
        }]
    );
}

// ---------------------------------------------------------------------------
// Research, the rooms list and Esc across panels.

use protocol::research::{Funding, ResearchCommand, ResearchState};

use crate::research::{DequeueButton, FundingButton, MoveButton, ProjectCard, QueueButton};

fn research_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data: GameData = content::load_game_data(&root).expect("data");
    let mut state = ResearchState::default();
    for def in &data.research.projects {
        let status = if def.planned {
            protocol::research::ProjectStatus::Planned
        } else if data.profile.rank_of(&def.class) == Some(protocol::profile::ClassRank(0))
            && def.requires.is_empty()
        {
            protocol::research::ProjectStatus::Available
        } else {
            protocol::research::ProjectStatus::NeedsClass(protocol::profile::ClassRank(1))
        };
        state.status.insert(def.id.clone(), status);
    }
    app.insert_resource(data)
        .insert_resource(state)
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<ResearchCommand>()
        .add_observer(research::on_research_activate)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(research::research_panel());
        })
        .add_systems(
            Update,
            (
                panels::keep_one_panel,
                panels::handle_escape,
                research::show_research_panel,
                research::refresh_research_panel,
            )
                .chain(),
        );
    init_panels(&mut app);
    app.world_mut().resource_mut::<ResearchPanelState>().open = true;
    app.update();
    app.update();
    app
}

fn research_sent(app: &mut App) -> Vec<ResearchCommand> {
    app.world_mut()
        .resource_mut::<Messages<ResearchCommand>>()
        .drain()
        .collect()
}

#[test]
fn research_projects_can_be_chosen_queued_and_reordered() {
    let mut app = research_app();
    let available: Vec<String> = {
        let mut query = app.world_mut().query::<&ProjectCard>();
        query.iter(app.world()).map(|c| c.0.clone()).collect()
    };
    assert!(available.len() >= 2, "available: {available:?}");
    let (first, second) = (available[0].clone(), available[1].clone());
    click::<ProjectCard>(&mut app, |c| c.0 == first);
    assert_eq!(
        research_sent(&mut app),
        [ResearchCommand::SetActive(Some(first.clone()))]
    );
    click::<QueueButton>(&mut app, |b| b.0 == second);
    assert_eq!(
        research_sent(&mut app),
        [ResearchCommand::Enqueue(second.clone())]
    );
    // The server's answer: the first active, two queued.
    let third = available[2.min(available.len() - 1)].clone();
    {
        let mut state = app.world_mut().resource_mut::<ResearchState>();
        state.active = Some(first.clone());
        state.queue = vec![second.clone(), third.clone()];
    }
    app.update();
    click::<MoveButton>(&mut app, |b| b.0 == third && b.1 == -1);
    assert_eq!(
        research_sent(&mut app),
        [ResearchCommand::MoveInQueue {
            project: third.clone(),
            index: 0
        }]
    );
    click::<DequeueButton>(&mut app, |b| b.0 == second);
    assert_eq!(research_sent(&mut app), [ResearchCommand::Dequeue(second)]);
    click::<FundingButton>(&mut app, |b| b.0 == Funding::High);
    assert_eq!(
        research_sent(&mut app),
        [ResearchCommand::SetFunding(Funding::High)]
    );
    // Planned projects are shown but cannot be chosen.
    let shown = texts(&mut app);
    assert!(shown.iter().any(|t| t == "Coming later"), "no placeholder shown");
}

#[test]
fn escape_closes_the_newest_panel_then_leaves_esc_to_the_tools() {
    let mut app = research_app();
    assert!(app.world().resource::<ResearchPanelState>().open);
    // Opening the rooms list closes research: one panel at a time.
    app.world_mut().resource_mut::<RoomsListState>().open = true;
    app.update();
    assert!(!app.world().resource::<ResearchPanelState>().open);
    tap(&mut app, KeyCode::Escape);
    assert!(!app.world().resource::<RoomsListState>().open);
    // With nothing open, Esc is left for the build tools.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert!(
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Escape)
    );
    // A panel's Esc is consumed: the tools never see it.
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.release(KeyCode::Escape);
    keys.clear();
    app.world_mut().resource_mut::<PortPanelState>().open = true;
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    assert!(!app.world().resource::<PortPanelState>().open);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Escape)
    );
}
