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
            ..default()
        })
        .init_resource::<Selection>()
        .add_message::<EconomyCommand>()
        .add_message::<BuildCommand>()
        .add_plugins(InspectorPlugin);
    app.update();
    app
}

const ORIGIN: TilePos = TilePos::new(30, 40, 0);

#[test]
fn room_inspector_opens_the_door_picker_and_arms_the_chosen_door() {
    use buildtools::{ActiveTool, RoomMode, RoomTool, Tool};
    use toolbar::{Choice, RoomOption};

    let (mut app, room) = room_app();
    app.insert_resource(ActiveTool { tool: Tool::Select, ..default() })
        .init_resource::<RoomTool>()
        .add_message::<notices::Explain>()
        .add_observer(toolbar::on_toolbar_activate)
        .add_systems(Update, toolbar::rebuild_choices);
    app.world_mut().spawn(toolbar::ChoiceRow);
    app.world_mut().spawn(toolbar::OptionRow);
    app.update();

    assert_eq!(app.world().resource::<Selection>().entity, Some(room));
    click::<RoomOption>(&mut app, |o| *o == RoomOption::Mode(RoomMode::ChooseDoor));
    assert_eq!(app.world().resource::<ActiveTool>().tool, Tool::Rooms);
    assert_eq!(app.world().resource::<RoomTool>().mode, RoomMode::ChooseDoor);
    let data = app.world().resource::<GameData>();
    let frame = data.wall_ids().find(|&id| data.wall(id).unwrap().id == "open_doorframe").unwrap();
    assert_eq!(app.world().resource::<ActiveTool>().doorway(app.world().resource::<RoomTool>(), data), None);
    click::<Choice>(&mut app, |c| *c == Choice::Door(frame));
    assert_eq!(app.world().resource::<ActiveTool>().doorway(
        app.world().resource::<RoomTool>(), app.world().resource::<GameData>()), Some(frame));
    click::<RoomOption>(&mut app, |o| *o == RoomOption::Mode(RoomMode::Designate));
    click::<Choice>(&mut app, |c| matches!(c, Choice::Room(id) if id == "restroom"));
    let rooms = app.world().resource::<RoomTool>();
    assert_eq!(rooms.mode, RoomMode::Designate);
    assert_eq!(rooms.kind.as_deref(), Some("restroom"));
}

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
        next_good: None,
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
fn dragging_the_price_slider_sends_a_snapped_price() {
    use bevy::ui_widgets::{SliderRange, SliderValue, ValueChange};
    use crate::price_slider::PriceSlider;

    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    app.update();
    let slider = find::<PriceSlider>(&mut app, |s| s.0 == StepTarget::Slot(0));
    // The track runs to twice the fair price and the thumb sits at the price.
    let fair = app
        .world()
        .resource::<GameData>()
        .good("sludge_fizz")
        .unwrap()
        .fair_price;
    let range = *app.world().get::<SliderRange>(slider).unwrap();
    assert_eq!(range.end(), (fair.0 * 2) as f32);
    assert_eq!(app.world().get::<SliderValue>(slider).unwrap().0, 240.0);

    app.world_mut().trigger(ValueChange {
        source: slider,
        value: 318.4_f32,
        is_final: false,
    });
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::SetPrice {
            object: ORIGIN,
            slot: 0,
            price: Money::hundredths(320),
        }]
    );
    // The slider follows the price just sent, before the server answers.
    app.update();
    assert_eq!(app.world().get::<SliderValue>(slider).unwrap().0, 320.0);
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
            slot: 0,
            units: None,
        }]
    );
}

#[test]
fn restock_now_orders_the_amount_on_the_slider() {
    use crate::restock_slider::{RestockLabel, RestockSlider};
    use bevy::ui_widgets::ValueChange;

    let mut app = app();
    // 6 of 12 cans on the shelf, room for 6 at 1.00 each, money for 4.
    app.insert_resource(protocol::economy::Wallet {
        balance: Money::credits(4),
    });
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    app.update();
    let label = find::<RestockLabel>(&mut app, |l| l.0 == 0);
    assert_eq!(
        app.world().get::<Text>(label).unwrap().0,
        "Order 4 cans \u{00B7} 4.00 cr  \u{00B7}  can afford 4"
    );
    let restock = find::<inspector::RestockButton>(&mut app, |r| r.0 == 0);
    app.world_mut().trigger(Activate { entity: restock });
    app.update();
    assert_eq!(
        sent(&mut app),
        [EconomyCommand::RestockNow {
            object: ORIGIN,
            slot: 0,
            units: Some(4),
        }],
        "the slider starts at what the wallet covers"
    );
    // Dragging to a level of 8 orders 2; past what the wallet covers stops there.
    let slider = find::<RestockSlider>(&mut app, |s| s.0 == 0);
    for (level, units) in [(8.0_f32, 2), (12.0, 4)] {
        app.world_mut().trigger(ValueChange {
            source: slider,
            value: level,
            is_final: true,
        });
        app.update();
        app.world_mut().trigger(Activate { entity: restock });
        app.update();
        assert_eq!(
            sent(&mut app),
            [EconomyCommand::RestockNow {
                object: ORIGIN,
                slot: 0,
                units: Some(units),
            }]
        );
    }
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
        .init_resource::<buildtools::Carry>()
        .init_resource::<Selection>()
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
fn a_hire_card_puts_the_new_hire_on_the_cursor_and_closes_the_panel() {
    use buildtools::{Carry, Held};
    let mut app = staff_app(Money::credits(5_000));
    click::<HireButton>(&mut app, |b| b.0 == StaffRole::Technician);
    // Nothing sent and nothing paid until they are set down in the world.
    assert!(staff_sent(&mut app).is_empty());
    assert_eq!(
        app.world().resource::<Carry>().held,
        Some(Held::Hire(StaffRole::Technician))
    );
    assert!(!app.world().resource::<StaffPanelState>().open);
    assert!(!staff_panel_shown(&mut app));
    // Another card swaps who is carried.
    app.world_mut().resource_mut::<StaffPanelState>().open = true;
    app.update();
    click::<HireButton>(&mut app, |b| b.0 == StaffRole::Janitor);
    assert_eq!(
        app.world().resource::<Carry>().held,
        Some(Held::Hire(StaffRole::Janitor))
    );
    assert!(staff_sent(&mut app).is_empty());
}

#[test]
fn pick_up_carries_the_selected_staff_member() {
    use buildtools::{Carry, Held};
    use protocol::peons::StaffMember;
    let mut app = staff_app(Money::credits(5_000));
    let member = |state| StaffMember {
        id: StaffId(7),
        role: StaffRole::Janitor,
        state,
        job: None,
        wage: Money::credits(120),
        fatigue: 10,
        hired_day: 1,
        room: None,
    };
    let peon = app.world_mut().spawn(member(StaffState::Working)).id();
    let button = app.world_mut().spawn(staff::PickUpButton).id();
    // Nothing selected: nothing to pick up.
    app.world_mut().trigger(Activate { entity: button });
    assert_eq!(app.world().resource::<Carry>().held, None);
    app.world_mut().resource_mut::<Selection>().entity = Some(peon);
    app.world_mut().trigger(Activate { entity: button });
    assert_eq!(
        *app.world().resource::<Carry>(),
        Carry {
            held: Some(Held::Staff {
                peon,
                id: StaffId(7)
            }),
            dragging: false,
        }
    );
    assert!(staff_sent(&mut app).is_empty());
    // Someone on their way out cannot be.
    app.world_mut().resource_mut::<Carry>().cancel();
    app.world_mut()
        .entity_mut(peon)
        .insert(member(StaffState::Leaving));
    app.world_mut().trigger(Activate { entity: button });
    assert_eq!(app.world().resource::<Carry>().held, None);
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
    assert_eq!(app.world().resource::<buildtools::Carry>().held, None);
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

// ---------------------------------------------------------------------------
// The guide, its pointer and the introduction.

use protocol::guide::{
    GuideChapter, GuideCommand, GuidePointer, GuideState, GuideStep, GuideStepCompleted,
    HudPanel, InspectorControl, StepProgress, StepState,
};
use protocol::scenario::ScenarioInfo;

fn guide_step(id: &str, state: StepState, pointer: GuidePointer) -> GuideStep {
    GuideStep {
        id: id.into(),
        chapter: "lights_on".into(),
        title: format!("Title of {id}"),
        hint: format!("Hint for {id}."),
        state,
        progress: None,
        reward: Money::credits(100),
        pointer,
    }
}

/// A server guide: two active steps and one locked.
fn guide_state() -> GuideState {
    GuideState {
        chapters: vec![GuideChapter {
            id: "lights_on".into(),
            title: "Keep the lights on".into(),
        }],
        steps: vec![
            guide_step(
                "fair_drinks",
                StepState::Active,
                GuidePointer::Inspector {
                    control: InspectorControl::Price,
                    object: Some(ORIGIN),
                },
            ),
            GuideStep {
                progress: Some(StepProgress {
                    current: 2.0,
                    target: 3.0,
                }),
                ..guide_step("hire_janitor", StepState::Active, GuidePointer::Panel(HudPanel::Staff))
            },
            guide_step("first_ship", StepState::Locked, GuidePointer::Nothing),
        ],
        dismissed: false,
        finished: false,
    }
}

fn guide_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data: GameData = content::load_game_data(&root).expect("data");
    app.insert_resource(data)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Selection>()
        .init_resource::<buildtools::ActiveTool>()
        .init_resource::<buildtools::RoomTool>()
        .init_resource::<view::surface::TileOverlay>()
        .init_resource::<camera::ViewLevel>()
        .init_resource::<guide::GuideUi>()
        .init_resource::<guide::GuideFocus>()
        .init_resource::<pointer::ResolvedPointer>()
        .init_resource::<intro::IntroState>()
        .add_message::<protocol::clock::SetSpeed>()
        .add_message::<guide::GuideAction>()
        .add_message::<guide::StepDone>()
        .add_message::<pointer::ShowMe>()
        .add_message::<GuideCommand>()
        .add_message::<GuideStepCompleted>()
        .add_message::<camera::FocusCamera>()
        .add_message::<EconomyCommand>()
        .add_message::<BuildCommand>()
        .insert_resource(PortSettings::default())
        .add_plugins((InspectorPlugin, guide_sync::GuideSyncPlugin))
        .add_observer(guide::on_guide_activate)
        .add_observer(intro::on_intro_activate)
        .add_systems(
            Update,
            (
                (
                    intro::intro_keys,
                    guide::guide_escape,
                    panels::keep_one_panel,
                    panels::handle_escape,
                )
                    .chain(),
                (
                    guide::guide_hotkey,
                    guide::track_guide,
                    guide::refresh_guide_card,
                    pointer::resolve_pointer,
                    pointer::apply_show_me,
                )
                    .chain(),
                (intro::open_intro, intro::pause_for_intro, intro::show_intro).chain(),
            )
                .chain(),
        );
    init_panels(&mut app);
    app.world_mut().spawn(guide::guide_card());
    app.world_mut().spawn(intro::intro_card());
    app.world_mut().spawn(camera::OrbitCamera::default());
    app.update();
    app
}

fn with_guide(app: &mut App, state: GuideState) {
    app.insert_resource(state);
    app.update();
    // The view arrives, then the card is built from it.
    app.update();
}

fn guide_sent(app: &mut App) -> Vec<GuideCommand> {
    app.world_mut()
        .resource_mut::<Messages<GuideCommand>>()
        .drain()
        .collect()
}

fn card_shown(app: &mut App) -> bool {
    let mut query = app
        .world_mut()
        .query_filtered::<&Node, With<guide::GuideCard>>();
    query.single(app.world()).unwrap().display != Display::None
}

fn exists<C: Component>(app: &mut App) -> bool {
    let mut query = app.world_mut().query_filtered::<(), With<C>>();
    query.iter(app.world()).next().is_some()
}

#[test]
fn the_guide_card_lists_active_steps_and_collapses_to_one_line() {
    let mut app = guide_app();
    assert!(!card_shown(&mut app), "no guide, no card");
    with_guide(&mut app, guide_state());
    assert!(card_shown(&mut app));
    let shown = texts(&mut app);
    assert!(shown.iter().any(|t| t.contains("KEEP THE LIGHTS ON")), "{shown:?}");
    assert!(shown.contains(&"Title of fair_drinks".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Title of hire_janitor".to_owned()), "{shown:?}");
    assert!(shown.contains(&"2/3".to_owned()), "{shown:?}");
    assert!(shown.contains(&"+100 cr".to_owned()), "{shown:?}");
    // The focused step, the first active one, shows its hint; the locked
    // one is only counted.
    assert!(shown.contains(&"Hint for fair_drinks.".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"Hint for hire_janitor.".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"Title of first_ship".to_owned()), "{shown:?}");
    assert!(shown.iter().any(|t| t.contains("and 1 more")), "{shown:?}");

    // Clicking another step moves the focus to it.
    click::<guide::GuideStepButton>(&mut app, |b| b.0 == "hire_janitor");
    app.update();
    let shown = texts(&mut app);
    assert!(shown.contains(&"Hint for hire_janitor.".to_owned()), "{shown:?}");

    // Collapse: one line naming the focused step and its progress.
    click::<guide::GuideCollapse>(&mut app, |_| true);
    app.update();
    assert!(app.world().resource::<guide::GuideUi>().collapsed);
    let shown = texts(&mut app);
    assert!(
        shown.iter().any(|t| t.ends_with("Guide: Title of hire_janitor \u{00B7} 2/3")),
        "{shown:?}"
    );
    assert!(!shown.contains(&"Title of fair_drinks".to_owned()), "{shown:?}");
    // And back.
    click::<guide::GuideCollapse>(&mut app, |_| true);
    app.update();
    assert!(!app.world().resource::<guide::GuideUi>().collapsed);
    assert!(texts(&mut app).contains(&"Title of fair_drinks".to_owned()));

    // A panel opening on the left folds the card out of its way.
    app.world_mut().resource_mut::<StaffPanelState>().open = true;
    app.update();
    let shown = texts(&mut app);
    assert!(!shown.contains(&"Title of fair_drinks".to_owned()), "{shown:?}");
    assert!(shown.iter().any(|t| t.contains("Guide: ")), "{shown:?}");
}

#[test]
fn skipping_a_step_and_the_guide_send_guide_commands() {
    let mut app = guide_app();
    with_guide(&mut app, guide_state());
    click::<guide::GuideSkipStep>(&mut app, |s| s.0 == "fair_drinks");
    assert_eq!(
        guide_sent(&mut app),
        [GuideCommand::SkipStep("fair_drinks".into())]
    );

    // Skipping the guide asks inline first.
    click::<guide::GuideSkipAll>(&mut app, |_| true);
    app.update();
    assert!(guide_sent(&mut app).is_empty());
    assert!(exists::<guide::GuideSkipYes>(&mut app));
    // "Keep it" backs out without sending.
    click::<guide::GuideSkipNo>(&mut app, |_| true);
    app.update();
    assert!(!exists::<guide::GuideSkipYes>(&mut app));
    assert!(guide_sent(&mut app).is_empty());
    // Esc backs out too.
    click::<guide::GuideSkipAll>(&mut app, |_| true);
    app.update();
    tap(&mut app, KeyCode::Escape);
    app.update();
    assert!(!app.world().resource::<guide::GuideUi>().confirm_skip);
    assert!(guide_sent(&mut app).is_empty());
    // "Skip it" sends.
    click::<guide::GuideSkipAll>(&mut app, |_| true);
    app.update();
    click::<guide::GuideSkipYes>(&mut app, |_| true);
    assert_eq!(guide_sent(&mut app), [GuideCommand::SkipGuide]);

    // Once the server has it dismissed, the card goes and the HUD's Guide
    // button brings it back.
    with_guide(
        &mut app,
        GuideState {
            dismissed: true,
            ..guide_state()
        },
    );
    assert!(!card_shown(&mut app));
    let button = app.world_mut().spawn(guide::GuideHudButton).id();
    app.world_mut().trigger(Activate { entity: button });
    app.update();
    assert_eq!(guide_sent(&mut app), [GuideCommand::Reopen]);
}

#[test]
fn g_hides_and_shows_the_guide_and_reopens_a_skipped_one() {
    let mut app = guide_app();
    with_guide(&mut app, guide_state());
    assert!(card_shown(&mut app));
    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert!(!card_shown(&mut app));
    // Hidden, it points at nothing.
    assert_eq!(app.world().resource::<guide::GuideFocus>().pointer, guide::Pointer::None);
    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert!(card_shown(&mut app));
    assert!(guide_sent(&mut app).is_empty(), "showing and hiding is local");
    // Typing a name: G is a letter, not a shortcut.
    app.world_mut().resource_mut::<camera::KeyboardCaptured>().0 = true;
    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert!(card_shown(&mut app));
    app.world_mut().resource_mut::<camera::KeyboardCaptured>().0 = false;
    // A skipped guide comes back with G.
    with_guide(
        &mut app,
        GuideState {
            dismissed: true,
            ..guide_state()
        },
    );
    tap(&mut app, KeyCode::KeyG);
    app.update();
    assert_eq!(guide_sent(&mut app), [GuideCommand::Reopen]);
}

#[test]
fn show_me_aims_the_camera_and_selects_the_object() {
    let mut app = guide_app();
    let cabinet = spawn_cabinet(&mut app);
    with_guide(&mut app, guide_state());
    let resolved = app.world().resource::<pointer::ResolvedPointer>().clone();
    assert_eq!(resolved.object, Some(cabinet));
    assert_eq!(resolved.label, "Drink Cabinet");
    app.world_mut()
        .resource_mut::<Messages<camera::FocusCamera>>()
        .clear();
    click::<guide::GuideShowMe>(&mut app, |_| true);
    assert_eq!(app.world().resource::<Selection>().entity, Some(cabinet));
    let focus: Vec<camera::FocusCamera> = app
        .world_mut()
        .resource_mut::<Messages<camera::FocusCamera>>()
        .drain()
        .collect();
    let [aim] = focus.as_slice() else {
        panic!("one camera move, got {focus:?}");
    };
    let at = aim.focus.expect("a focus");
    assert!((at.x - (ORIGIN.x as f32 + 0.5)).abs() < 0.01, "{at}");
    assert!((at.y - (ORIGIN.z as f32 + 0.5)).abs() < 0.01, "{at}");
    assert_eq!(aim.level, Some(0));
}

#[test]
fn the_pointer_picks_the_object_that_needs_the_fix_nearest_the_camera() {
    let mut app = guide_app();
    let cabinet = |app: &mut App, x: i32, sludge_price: i64| {
        app.world_mut()
            .spawn((
                PlacedObject {
                    def: "drink_cabinet".into(),
                    origin: TilePos::new(x, 40, 0),
                    rotation: Rotation::default(),
                    size: Footprint::new(1, 1),
                    layer: ObjectLayer::Standard,
                    owner: None,
                },
                Stock {
                    slots: vec![slot("sludge_fizz", sludge_price)],
                },
            ))
            .id()
    };
    let fair = app
        .world()
        .resource::<GameData>()
        .good("sludge_fizz")
        .unwrap()
        .fair_price
        .0;
    // The camera looks at x = 10. The nearest cabinet is fairly priced; of
    // the two overpriced ones, the nearer wins. A food cabinet right at the
    // focus is not a drink cabinet at all.
    let near_fair = cabinet(&mut app, 11, fair);
    let mid_dear = cabinet(&mut app, 20, fair * 3);
    let far_dear = cabinet(&mut app, 40, fair * 3);
    app.world_mut().spawn((
        PlacedObject {
            def: "food_cabinet".into(),
            origin: TilePos::new(10, 40, 0),
            rotation: Rotation::default(),
            size: Footprint::new(2, 1),
            layer: ObjectLayer::Standard,
            owner: None,
        },
        Stock {
            slots: vec![slot("grub_roll", 900)],
        },
    ));
    {
        let mut query = app.world_mut().query::<&mut camera::OrbitCamera>();
        let mut camera = query.single_mut(app.world_mut()).unwrap();
        camera.target.focus = Vec3::new(10.0, 0.0, 40.0);
    }
    let pointed = |pointer| GuideState {
        steps: vec![guide_step("drinks", StepState::Active, pointer)],
        ..guide_state()
    };
    // Any drink cabinet: the nearest one priced above fair, not the nearer
    // fair one nor the food cabinet.
    with_guide(
        &mut app,
        pointed(GuidePointer::ObjectKind {
            object: "drink_cabinet".into(),
        }),
    );
    assert_eq!(
        app.world().resource::<pointer::ResolvedPointer>().object,
        Some(mid_dear)
    );
    // The server named one: that one, so every player sees the same.
    with_guide(
        &mut app,
        pointed(GuidePointer::Inspector {
            control: InspectorControl::Price,
            object: Some(TilePos::new(40, 40, 0)),
        }),
    );
    assert_eq!(
        app.world().resource::<pointer::ResolvedPointer>().object,
        Some(far_dear)
    );
    // With the inspector open on another overpriced drink cabinet, its
    // price stepper is outlined instead of anything being marked.
    select(&mut app, Some(mid_dear));
    app.update();
    let resolved = app.world().resource::<pointer::ResolvedPointer>().clone();
    assert_eq!(resolved.object, None);
    let outlined = resolved.outline.expect("an outline");
    let mut steppers = app.world_mut().query::<(&Stepper, &ChildOf)>();
    assert!(
        steppers
            .iter(app.world())
            .any(|(s, parent)| s.target == StepTarget::Slot(0) && parent.parent() == outlined),
        "the outline is on the first slot's price row"
    );
    // A fairly priced one is not what the step is about: the marker comes
    // back.
    select(&mut app, Some(near_fair));
    app.update();
    let resolved = app.world().resource::<pointer::ResolvedPointer>().clone();
    assert_eq!(resolved.object, Some(far_dear));
    assert_eq!(resolved.outline, None);
}

#[test]
fn the_introduction_shows_once_and_enter_or_esc_closes_it() {
    let mut app = guide_app();
    let intro_shown = |app: &mut App| {
        let mut query = app
            .world_mut()
            .query_filtered::<&Node, With<intro::IntroCard>>();
        query.single(app.world()).unwrap().display != Display::None
    };
    assert!(!intro_shown(&mut app));
    app.init_resource::<protocol::clock::GameClock>();
    app.insert_resource(ScenarioInfo {
        id: "inherited_station".into(),
        name: "The Inheritance".into(),
        intro: "You own a gas station now.".into(),
        applied: true,
    });
    app.update();
    app.update();
    assert!(intro_shown(&mut app));
    let shown = texts(&mut app);
    assert!(shown.contains(&"The Inheritance".to_owned()), "{shown:?}");
    assert!(shown.contains(&"You own a gas station now.".to_owned()), "{shown:?}");
    // The game waits for the player while the card is open.
    let speeds = |app: &mut App| -> Vec<protocol::clock::GameSpeed> {
        app.world_mut()
            .resource_mut::<Messages<protocol::clock::SetSpeed>>()
            .drain()
            .map(|m| m.0)
            .collect()
    };
    assert_eq!(speeds(&mut app), vec![protocol::clock::GameSpeed::Paused]);
    tap(&mut app, KeyCode::Enter);
    app.update();
    assert!(!intro_shown(&mut app));
    assert_eq!(speeds(&mut app), vec![protocol::clock::GameSpeed::Normal]);
    // Once only: the same scenario does not bring it back.
    app.world_mut().resource_mut::<ScenarioInfo>().set_changed();
    app.update();
    assert!(!intro_shown(&mut app));

    // Esc closes it, and only it: an open panel stays open.
    app.world_mut().resource_mut::<intro::IntroState>().open = true;
    app.world_mut().resource_mut::<StaffPanelState>().open = true;
    app.update();
    assert!(intro_shown(&mut app));
    tap(&mut app, KeyCode::Escape);
    app.update();
    assert!(!intro_shown(&mut app));
    assert!(app.world().resource::<StaffPanelState>().open);

    // "Let's go" closes it too.
    app.world_mut().resource_mut::<intro::IntroState>().open = true;
    app.update();
    click::<intro::IntroGo>(&mut app, |_| true);
    app.update();
    assert!(!intro_shown(&mut app));
}

#[test]
fn a_finished_step_queues_its_toast_behind_the_one_showing() {
    let mut app = guide_app();
    app.init_resource::<LastCelebration>()
        .init_resource::<celebrate::StepToasts>()
        .add_systems(
            Update,
            (celebrate::celebrate_steps, celebrate::fade_celebrations).chain(),
        );
    with_guide(&mut app, guide_state());
    for (step, title) in [("a", "First"), ("b", "Second")] {
        app.world_mut().write_message(GuideStepCompleted {
            step: step.into(),
            title: title.into(),
            reward: Money::credits(250),
        });
    }
    app.update();
    app.update();
    let toasts = |app: &mut App| {
        let mut query = app
            .world_mut()
            .query_filtered::<(), With<celebrate::StepToast>>();
        query.iter(app.world()).count()
    };
    assert_eq!(toasts(&mut app), 1, "one at a time");
    let shown = texts(&mut app);
    assert!(shown.contains(&"First".to_owned()), "{shown:?}");
    assert!(shown.contains(&"+250 cr".to_owned()), "{shown:?}");
    assert!(!shown.contains(&"Second".to_owned()), "{shown:?}");
    // Once it has faded, the next.
    for _ in 0..((celebrate::STEP_SECONDS / 0.1) as usize + 3) {
        app.update();
    }
    assert_eq!(toasts(&mut app), 1);
    assert!(texts(&mut app).contains(&"Second".to_owned()));
}

// ---------------------------------------------------------------------------
// The menus.

use bevy::input_focus::InputFocus;
use net::{ClientConnection, ConnectionStatus};
use protocol::save::{SaveCommand, SaveFinished, SaveStatus};
use save::slots::{self as save_slots, TempDir};

use crate::menu::{MenuButton, MenuContext, MenuRequest, MenuState, Screen};

fn menu_app(dir: &TempDir) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let root = content::find_assets_root().expect("assets folder");
    let data: GameData = content::load_game_data(&root).expect("data");
    let saves = dir.root();
    let mut state = MenuState::default();
    state.go(Screen::Main, &saves);
    app.insert_resource(data)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .insert_resource(MenuContext {
            saves,
            enabled: true,
        })
        .insert_resource(state)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<InputFocus>()
        .init_resource::<ConnectionStatus>()
        .init_resource::<Selection>()
        .add_message::<MenuRequest>()
        .add_message::<menu::MenuFeedback>()
        .add_message::<ClientConnection>()
        .add_message::<SaveCommand>()
        .add_message::<SaveFinished>()
        .add_message::<notices::Explain>()
        .add_observer(menu::on_menu_activate)
        .add_systems(Startup, menu::spawn_menu)
        .add_systems(
            Update,
            (
                menu::menu_capture,
                menu::menu_keys,
                menu::hear_feedback,
                menu::follow_connection,
                menu::read_menu_text,
                menu::refresh_menu,
                menu::show_menu_focus,
            )
                .chain(),
        );
    init_panels(&mut app);
    app.update();
    app.update();
    app
}

fn requests(app: &mut App) -> Vec<MenuRequest> {
    app.world_mut()
        .resource_mut::<Messages<MenuRequest>>()
        .drain()
        .collect()
}

fn screen(app: &App) -> Screen {
    app.world().resource::<MenuState>().screen
}

fn press(app: &mut App, button: MenuButton) {
    click::<MenuButton>(app, |b| *b == button);
    app.update();
}

/// A slot with a save in it, written as a game would.
fn saved_slot(dir: &TempDir, name: &str) -> save_slots::SlotEntry {
    let root = dir.root();
    let entry = save_slots::create_slot(
        &root,
        &save::NewSlot {
            name: name.into(),
            ..Default::default()
        },
    )
    .unwrap();
    // A slot whose current save will not read is listed as unusable.
    std::fs::write(entry.dir.join(save::SaveKind::Current.file_name()), b"not a save").unwrap();
    save_slots::find_slot(&root, &entry.id).unwrap()
}

#[test]
fn the_main_menu_starts_a_new_game_with_the_suggested_name() {
    let dir = TempDir::new("menu-new");
    let mut app = menu_app(&dir);
    assert_eq!(screen(&app), Screen::Main);
    assert!(app.world().resource::<camera::KeyboardCaptured>().0, "the menu has the keyboard");
    let shown = texts(&mut app);
    assert!(shown.contains(&"TRASHPORT".to_owned()), "{shown:?}");
    // No slots: nothing to continue, New game has the focus.
    assert!(!exists_button(&mut app, &MenuButton::Continue));
    press(&mut app, MenuButton::NewGame);
    assert_eq!(screen(&app), Screen::New);
    let name = app.world().resource::<MenuState>().name.clone();
    assert!(!name.is_empty());
    click::<MenuButton>(&mut app, |b| *b == MenuButton::Start);
    assert_eq!(screen(&app), Screen::Starting);
    assert_eq!(
        requests(&mut app),
        [MenuRequest::New {
            name,
            scenario: None,
            map: None,
            guide: true,
            host: false,
        }]
    );
    // The server refused the name: back to the form, saying why.
    app.world_mut().write_message(menu::MenuFeedback::StartFailed {
        request: MenuRequest::New {
            name: "Taken".into(),
            scenario: None,
            map: None,
            guide: true,
            host: false,
        },
        reason: "A slot named “Taken” already exists".into(),
    });
    app.update();
    app.update();
    assert_eq!(screen(&app), Screen::New);
    assert!(texts(&mut app).iter().any(|t| t.contains("already exists")));
    // Esc goes back to the main menu.
    tap(&mut app, KeyCode::Escape);
    assert_eq!(screen(&app), Screen::Main);
}

fn exists_button(app: &mut App, button: &MenuButton) -> bool {
    let mut query = app.world_mut().query::<&MenuButton>();
    query.iter(app.world()).any(|b| b == button)
}

#[test]
fn continue_loads_the_last_slot_and_the_list_shows_unusable_ones() {
    let dir = TempDir::new("menu-load");
    let broken = saved_slot(&dir, "Broken port");
    let mut app = menu_app(&dir);
    // The only slot cannot load: no Continue.
    assert!(!exists_button(&mut app, &MenuButton::Continue));
    press(&mut app, MenuButton::LoadGame);
    assert_eq!(screen(&app), Screen::Load);
    let shown = texts(&mut app);
    assert!(shown.contains(&"Broken port".to_owned()), "{shown:?}");
    assert!(shown.iter().any(|t| t.starts_with("\u{26D4}")), "the reason shows: {shown:?}");

    // Delete asks inline first, naming the slot; "Keep it" keeps it.
    press(&mut app, MenuButton::Delete(broken.id.clone()));
    assert!(texts(&mut app).iter().any(|t| t.contains("Delete “Broken port”")));
    press(&mut app, MenuButton::DeleteNo);
    assert!(broken.dir.exists());
    press(&mut app, MenuButton::Delete(broken.id.clone()));
    press(&mut app, MenuButton::DeleteYes(broken.id.clone()));
    assert!(!broken.dir.exists(), "deleted");
    assert!(app.world().resource::<MenuState>().slots.is_empty());
}

#[test]
fn renaming_a_slot_happens_in_its_row() {
    let dir = TempDir::new("menu-rename");
    let slot = saved_slot(&dir, "Old name");
    let mut app = menu_app(&dir);
    press(&mut app, MenuButton::LoadGame);
    press(&mut app, MenuButton::Rename(slot.id.clone()));
    assert_eq!(app.world().resource::<MenuState>().edit_text, "Old name");
    app.world_mut().resource_mut::<MenuState>().edit_text = "New name".into();
    press(&mut app, MenuButton::EditOk);
    let names: Vec<String> = app
        .world()
        .resource::<MenuState>()
        .slots
        .iter()
        .map(|s| s.meta.name.clone())
        .collect();
    assert_eq!(names, ["New name"]);
}

#[test]
fn join_checks_the_code_and_back_cancels_at_any_stage() {
    let dir = TempDir::new("menu-join");
    let mut app = menu_app(&dir);
    press(&mut app, MenuButton::JoinGame);
    assert_eq!(screen(&app), Screen::Join);
    app.world_mut().resource_mut::<MenuState>().code = "hello".into();
    press(&mut app, MenuButton::Join);
    assert!(
        app.world_mut()
            .resource_mut::<Messages<ClientConnection>>()
            .drain()
            .next()
            .is_none(),
        "a bad code sends nothing"
    );
    let code = net::JoinCode::udp(
        "127.0.0.1:7777".parse().unwrap(),
        net::SessionSecret::random(),
    )
    .encode();
    app.world_mut().resource_mut::<MenuState>().code = code;
    click::<MenuButton>(&mut app, |b| *b == MenuButton::Join);
    let sent: Vec<ClientConnection> = app
        .world_mut()
        .resource_mut::<Messages<ClientConnection>>()
        .drain()
        .collect();
    assert!(matches!(sent.as_slice(), [ClientConnection::Start(net::NetMode::Connect(_))]));
    *app.world_mut().resource_mut::<ConnectionStatus>() = ConnectionStatus::Connecting;
    app.update();
    app.update();
    assert!(exists_button(&mut app, &MenuButton::CancelJoin));
    click::<MenuButton>(&mut app, |b| *b == MenuButton::CancelJoin);
    let sent: Vec<ClientConnection> = app
        .world_mut()
        .resource_mut::<Messages<ClientConnection>>()
        .drain()
        .collect();
    assert!(matches!(sent.as_slice(), [ClientConnection::End]));
    // A failure says why.
    *app.world_mut().resource_mut::<ConnectionStatus>() =
        ConnectionStatus::Failed(net::JoinFailure::NoAnswer);
    app.update();
    app.update();
    assert!(texts(&mut app).iter().any(|t| t.contains("did not answer")));
}

#[test]
fn esc_opens_the_game_menu_only_when_nothing_else_wants_it() {
    let dir = TempDir::new("menu-pause");
    let mut app = menu_app(&dir);
    app.world_mut().resource_mut::<MenuState>().screen = Screen::Off;
    *app.world_mut().resource_mut::<ConnectionStatus>() = ConnectionStatus::Connected;
    app.insert_resource(SaveStatus {
        slot: Some("Port".into()),
        slot_id: Some("port".into()),
        ..default()
    });
    app.update();
    // Something selected: Esc is the tools', to clear it.
    let thing = app.world_mut().spawn_empty().id();
    app.world_mut().resource_mut::<Selection>().entity = Some(thing);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(screen(&app), Screen::Off);
    app.world_mut().resource_mut::<Selection>().entity = None;
    tap(&mut app, KeyCode::Escape);
    assert_eq!(screen(&app), Screen::Pause);
    app.update();
    // A joiner (no host link) sees no save buttons.
    assert!(!exists_button(&mut app, &MenuButton::SaveNow));
    assert!(exists_button(&mut app, &MenuButton::ToMenu));
    tap(&mut app, KeyCode::Escape);
    assert_eq!(screen(&app), Screen::Off);
}

#[test]
fn arrows_move_the_keyboard_between_buttons() {
    let dir = TempDir::new("menu-keys");
    let mut app = menu_app(&dir);
    let focused = |app: &mut App| {
        let focus = app.world().resource::<InputFocus>().get();
        focus.and_then(|e| app.world().get::<MenuButton>(e).cloned())
    };
    // Nothing focused yet in a test (no AutoFocus hook runs focus here
    // without the plugin): Down goes to the first button.
    app.world_mut().resource_mut::<InputFocus>().clear();
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(focused(&mut app), Some(MenuButton::NewGame));
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(focused(&mut app), Some(MenuButton::LoadGame));
    tap(&mut app, KeyCode::ArrowUp);
    assert_eq!(focused(&mut app), Some(MenuButton::NewGame));
    tap(&mut app, KeyCode::ArrowUp);
    assert_eq!(focused(&mut app), Some(MenuButton::Quit), "wraps round");
}

#[test]
fn cabinet_picker_lists_species_appeal_and_requests_the_selected_good() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    let button_with_label = |app: &mut App, label: &str| {
        let world = app.world_mut();
        world.query::<(&Text, &ChildOf)>().iter(world)
            .find(|(text, _)| text.0 == label).map(|(_, parent)| parent.parent()).unwrap()
    };
    let open = button_with_label(&mut app, "Choose shelf item…");
    app.world_mut().trigger(Activate { entity: open });
    app.update();
    let pick = button_with_label(&mut app, "Gill Tea · liked by Axolotl");
    app.world_mut().trigger(Activate { entity: pick });
    app.update();
    assert!(matches!(sent(&mut app).as_slice(),
        [EconomyCommand::SetShelfGood {object, good, ..}] if *object == ORIGIN && good == "gill_tea"));
}

#[test]
fn move_in_the_equipment_inspector_picks_up_the_selected_cabinet() {
    let mut app = app();
    let cabinet = spawn_cabinet(&mut app);
    select(&mut app, Some(cabinet));
    click::<inspector::MoveEquipment>(&mut app, |_| true);
    let active = app.world().resource::<buildtools::ActiveTool>();
    assert_eq!(active.tool, buildtools::Tool::Move(cabinet));
    assert_eq!(
        active.rotation,
        app.world().get::<PlacedObject>(cabinet).unwrap().rotation
    );
}
