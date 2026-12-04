//! The inspector: a panel on the right for whatever the Select tool picked.
//!
//! - A selling object: every stock slot with stock, orders, wholesale cost,
//!   the price with steppers (hold to repeat) and a slider banded cheap,
//!   fair and pricey (see [`crate::price_slider`]), profit and margin, a
//!   warning when pricey, auto-restock and restock-now.
//! - A fuel pump: the fuel in every tank and the fuel price per litre.
//! - A landing pad: who holds it, and the landing fee.
//! - A ship: callsign, class, phase, fuel and crew, how the visit went.
//! - A peon: name, species, activity, needs and current thought; for staff,
//!   their state, job, wage and fatigue.
//! - Any object that wears: its condition as a bar, and when it is out of
//!   order, why. A bin: how full it is.
//! - A pest nest: the pest, how many live there, whether it has been seen.
//! - A room: see [`crate::room_panel`].
//!
//! The panel's layout is built once per selection; texts and bars are
//! refreshed in place every frame from the replicated data, so held buttons
//! keep their state while prices change underneath them.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::Activate;
use buildtools::Selection;
use protocol::build::{BuildCommand, PlacedObject};
use protocol::clock::{GameClock, TICKS_PER_SECOND};
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::{EconomyCommand, GoodKind, Money, PortSettings, Stock};
use protocol::grime::Bin;
use protocol::peons::{Need, Peon, PeonRole, PeonStatus, StaffMember};
use protocol::rooms::Room;
use protocol::pests::Nest;
use protocol::ships::{Ship, Traffic};
use protocol::wear::{Breakdown, Condition, OutOfOrder};

use crate::style::*;

/// Panel width in logical pixels.
const WIDTH: f32 = 440.0;
/// Hold a stepper this long before it repeats.
pub const REPEAT_DELAY: f32 = 0.4;
/// Time between repeats while held.
pub const REPEAT_EVERY: f32 = 0.08;
/// After holding this long, each repeat moves five steps.
pub const REPEAT_BOOST_AFTER: f32 = 2.0;
/// How long a price sent to the server is shown before the reply arrives.
const PENDING_SECONDS: f32 = 1.5;

pub struct InspectorPlugin;

impl Plugin for InspectorPlugin {
    fn build(&self, app: &mut App) {
        crate::cabinet::install(app);
        app.init_resource::<buildtools::ActiveTool>()
            .add_observer(begin_move)
            .init_resource::<PendingPrices>()
            .init_resource::<Holds>()
            .init_resource::<crate::panels::InlineConfirm>()
            .init_resource::<crate::panels::TextEntry>()
            .init_resource::<crate::restock_slider::RestockAmounts>()
            .add_message::<StepRequest>()
            .add_message::<crate::price_slider::PriceSet>()
            .add_message::<protocol::rooms::RoomCommand>()
            .add_message::<protocol::peons::StaffCommand>()
            .add_observer(on_inspector_activate)
            .add_observer(crate::price_slider::on_price_slider_change)
            .add_observer(crate::restock_slider::on_restock_slider_change)
            .add_observer(crate::room_panel::on_room_panel_activate)
            .add_systems(Startup, spawn_inspector)
            .add_systems(
                Update,
                (
                    rebuild_inspector,
                    repeat_steppers,
                    apply_steps,
                    refresh_fields,
                    crate::price_slider::refresh_price_sliders,
                    crate::restock_slider::refresh_restock_sliders,
                    crate::room_panel::refresh_room_panel,
                    show_demolish_confirm,
                    expire_pending,
                )
                    .chain(),
            );
    }
}

/// What the panel currently shows. Rebuilt when this changes.
#[derive(Clone, Debug, PartialEq)]
pub enum PanelShape {
    Empty,
    Stock { entity: Entity, slots: usize },
    Pump { entity: Entity },
    Pad { entity: Entity },
    Plain { entity: Entity },
    Ship { entity: Entity },
    Peon { entity: Entity },
    Nest { entity: Entity },
    Room { entity: Entity },
}

impl PanelShape {
    pub fn entity(&self) -> Option<Entity> {
        match self {
            PanelShape::Empty => None,
            PanelShape::Stock { entity, .. }
            | PanelShape::Pump { entity }
            | PanelShape::Pad { entity }
            | PanelShape::Plain { entity }
            | PanelShape::Ship { entity }
            | PanelShape::Peon { entity }
            | PanelShape::Nest { entity }
            | PanelShape::Room { entity } => Some(*entity),
        }
    }
}

#[derive(Component)]
pub struct InspectorPanel {
    pub shape: PanelShape,
    moving: bool,
}

/// A text refreshed from the selection every frame.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Title,
    Subtitle,
    SlotStock(usize),
    SlotOrders(usize),
    SlotName(usize),
    SlotPrice(usize),
    SlotProfit(usize),
    SlotFair(usize),
    SlotAuto(usize),
    PumpFuel,
    PumpPrice,
    PumpProfit,
    PumpFair,
    PadStatus,
    PadFee,
    PadNext,
    ShipPhase,
    ShipFuel,
    ShipCrew,
    ShipMood,
    /// Why the ship got no fuel, or not all it wanted.
    ShipWhy,
    ShipFee,
    PeonActivity,
    PeonNeed(Need),
    PeonThought,
    PeonRole,
    PeonSatisfaction,
    StaffRoom,
    Condition,
    Breakdown,
    BinFill,
    StaffState,
    StaffWage,
    StaffFatigue,
    NestPest,
    NestPopulation,
    NestStatus,
}

/// A block of the panel shown only when it applies.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowWhen {
    /// The object wears.
    Condition,
    /// The object is out of order.
    Broken,
    /// The object is a bin.
    Bin,
    /// The peon is staff.
    Staff,
    /// The peon is not staff.
    Patron,
    /// The peon is a clerk or cook, who work in a room.
    RoomStaff,
    /// Customers cannot reach the object.
    Unreachable,
    /// The ship has a reason to give for its fuel.
    ShipWhy,
}

/// The box round a slot's fair price, which turns red while the price is
/// pricey.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotWarnBox(pub usize);

/// The fill of a bar, refreshed like [`Field`].
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum BarFill {
    SlotStock(usize),
    PumpFuel,
    ShipFuel,
    PeonNeed(Need),
    PeonSatisfaction,
    Condition,
    BinFill,
    StaffFatigue,
}

/// What a stepper changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepTarget {
    /// A stock slot of the selected object.
    Slot(usize),
    /// The fuel price of every tank.
    Fuel,
    LandingFee,
}

/// A `-` or `+` button. Steps once on press, then repeats while held.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Stepper {
    pub target: StepTarget,
    /// -1 or +1.
    pub direction: i64,
}

#[derive(Component, Clone, Copy, Debug)]
pub struct AutoRestockToggle(pub usize);
#[derive(Component, Clone, Copy, Debug)]
pub struct RestockButton(pub usize);
#[derive(Component)]
pub struct CloseInspector;
#[derive(Component)]
pub struct DemolishButton;
#[derive(Component)]
pub struct DemolishConfirm;
#[derive(Component)]
pub struct DemolishYes;
#[derive(Component)]
pub struct DemolishNo;

/// One step of a stepper, from a click or a repeat.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct StepRequest {
    pub target: StepTarget,
    pub direction: i64,
    /// Steps to move at once.
    pub steps: i64,
}

/// Prices sent but not yet confirmed by the server, so held steppers keep
/// counting from what they last sent.
#[derive(Resource, Default, Debug)]
pub struct PendingPrices(HashMap<PendingKey, (Money, f32)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PendingKey {
    Slot(Entity, usize),
    LandingFee,
}

/// Steppers being held: when the press began and when it next repeats.
#[derive(Resource, Default)]
struct Holds(HashMap<Entity, (f32, f32)>);

/// A sensible price step for a price: smaller steps for cheap things, and
/// cents for fuel.
pub fn price_step(price: Money, kind: GoodKind) -> Money {
    let p = price.0;
    match kind {
        GoodKind::Fuel => Money::hundredths(if p < 100 {
            1
        } else if p < 500 {
            5
        } else {
            10
        }),
        _ => Money::hundredths(if p < 200 {
            5
        } else if p < 1000 {
            10
        } else if p < 5000 {
            50
        } else {
            100
        }),
    }
}

/// The landing fee step.
pub fn fee_step(fee: Money) -> Money {
    if fee.0 < 2000 {
        Money::credits(1)
    } else {
        Money::credits(5)
    }
}

/// `value` moved by `direction * steps` steps, snapped to the step and never negative.
pub fn stepped(value: Money, step: Money, direction: i64, steps: i64) -> Money {
    let step = step.0.max(1);
    let moved = value.0 + direction * steps * step;
    // Snap onto the step grid in the direction of travel.
    let snapped = if direction > 0 {
        moved.div_euclid(step) * step
    } else {
        (moved + step - 1).div_euclid(step) * step
    };
    Money(snapped.max(0))
}

fn spawn_inspector(mut commands: Commands) {
    commands.spawn((
        InspectorPanel {
            shape: PanelShape::Empty,
            moving: false,
        },
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            top: px(152),
            width: px(WIDTH),
            max_height: percent(70),
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(14)),
            overflow: Overflow::scroll_y(),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL_SOLID),
        BorderColor::all(PANEL_EDGE),
        GlobalZIndex(4),
    ));
}

/// The shape of the panel for the current selection.
fn shape_for(
    selection: &Selection,
    objects: &Query<(&PlacedObject, Option<&Stock>)>,
    ships: &Query<&Ship>,
    peons: &Query<(&Peon, Option<&PeonStatus>)>,
    nests: &Query<&Nest>,
    rooms: &Query<(), With<Room>>,
    data: &GameData,
) -> PanelShape {
    let Some(entity) = selection.entity else {
        return PanelShape::Empty;
    };
    if rooms.contains(entity) {
        return PanelShape::Room { entity };
    }
    if let Ok((object, stock)) = objects.get(entity) {
        if let Some(stock) = stock
            && !stock.slots.is_empty()
        {
            return PanelShape::Stock {
                entity,
                slots: stock.slots.len(),
            };
        }
        return match data.object(&object.def).map(|def| def.kind) {
            Some(ObjectKind::FuelPump) => PanelShape::Pump { entity },
            Some(ObjectKind::LandingPad) => PanelShape::Pad { entity },
            _ => PanelShape::Plain { entity },
        };
    }
    if ships.contains(entity) {
        return PanelShape::Ship { entity };
    }
    if peons.contains(entity) {
        return PanelShape::Peon { entity };
    }
    if nests.contains(entity) {
        return PanelShape::Nest { entity };
    }
    PanelShape::Empty
}

/// A field's colour when it has nothing to flag.
#[derive(Component, Clone, Copy)]
pub struct FieldBase(pub Color);

fn field(field: Field, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(""),
        font(size, weight),
        TextColor(color),
        FieldBase(color),
        field,
        Pickable::IGNORE,
    )
}

fn label_value(label: &str, value: Field) -> impl Bundle {
    (
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![
            text_colored(label, BODY, 500, MUTED),
            field(value, BODY, 700, TEXT),
        ],
    )
}

fn header() -> impl Bundle {
    (
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::FlexStart,
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                column(2.0),
                Pickable::IGNORE,
                children![
                    field(Field::Title, TITLE, 800, TEXT),
                    field(Field::Subtitle, SMALL, 600, MUTED),
                ],
            ),
            small_button("\u{00D7}", CloseInspector),
        ],
    )
}

fn price_row(target: StepTarget, value: Field) -> impl Bundle {
    let label = if target == StepTarget::LandingFee {
        ""
    } else {
        "Price"
    };
    (
        row(8.0),
        Pickable::IGNORE,
        children![
            text_colored(label, BODY, 500, MUTED),
            small_button(
                "\u{2212}",
                Stepper {
                    target,
                    direction: -1
                }
            ),
            (
                Node {
                    min_width: px(76),
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(6), px(3)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(INSET),
                Pickable::IGNORE,
                children![field(value, 19.0, 800, ACTIVE)],
            ),
            small_button(
                "+",
                Stepper {
                    target,
                    direction: 1
                }
            ),
        ],
    )
}

fn slot_block(index: usize) -> impl Bundle {
    (
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            padding: UiRect::all(px(10)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(INSET),
        Pickable::IGNORE,
        children![
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    field(Field::SlotName(index), BODY + 1.0, 800, TEXT),
                    field(Field::SlotStock(index), BODY, 700, TEXT),
                ],
            ),
            bar(WIDTH - 54.0, GOOD, BarFill::SlotStock(index)),
            field(Field::SlotOrders(index), SMALL, 600, MUTED),
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    price_row(StepTarget::Slot(index), Field::SlotPrice(index)),
                    field(Field::SlotProfit(index), SMALL, 700, GOOD),
                ],
            ),
            crate::price_slider::price_slider(StepTarget::Slot(index), WIDTH - 54.0),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(2),
                    padding: UiRect::axes(px(8), px(4)),
                    border: UiRect::all(px(1.5)),
                    border_radius: BorderRadius::all(px(7)),
                    ..default()
                },
                BackgroundColor(Color::NONE),
                BorderColor::all(Color::NONE),
                SlotWarnBox(index),
                Pickable::IGNORE,
                children![field(Field::SlotFair(index), 15.0, 700, MUTED)],
            ),
            crate::restock_slider::restock_slider(index, WIDTH - 54.0),
            (
                row(8.0),
                Pickable::IGNORE,
                children![
                    (
                        bevy::ui_widgets::Button,
                        bevy::picking::hover::Hovered::default(),
                        Styled::default(),
                        button_node(),
                        BackgroundColor(BUTTON),
                        AutoRestockToggle(index),
                        children![field(Field::SlotAuto(index), 15.0, 700, TEXT)],
                    ),
                    button("Restock now", 15.0, RestockButton(index)),
                ],
            ),
        ],
    )
}

/// Condition, breakdown and bin fill, each shown only when it applies.
fn status_block() -> impl Bundle {
    (
        column(6.0),
        Pickable::IGNORE,
        children![
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    padding: UiRect::all(px(10)),
                    border: UiRect::all(px(1.5)),
                    border_radius: BorderRadius::all(px(10)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.55, 0.1, 0.07, 0.55)),
                BorderColor::all(Color::srgba(1.0, 0.55, 0.45, 0.8)),
                ShowWhen::Broken,
                Pickable::IGNORE,
                children![
                    text_colored("\u{26A0} OUT OF ORDER", BODY, 800, TEXT),
                    field(Field::Breakdown, BODY, 600, TEXT),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    padding: UiRect::all(px(10)),
                    border: UiRect::all(px(1.5)),
                    border_radius: BorderRadius::all(px(10)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.36, 0.14, 0.52, 0.55)),
                BorderColor::all(Color::srgba(0.85, 0.7, 1.0, 0.8)),
                ShowWhen::Unreachable,
                Pickable::IGNORE,
                children![
                    text_colored("\u{1F6A7} CAN'T BE REACHED", BODY, 800, TEXT),
                    text_colored(
                        "Customers have no way to the front of it. Open a way in: take down a wall or fit a door.",
                        SMALL + 0.5,
                        600,
                        TEXT
                    ),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    display: Display::None,
                    ..default()
                },
                ShowWhen::Condition,
                Pickable::IGNORE,
                children![
                    label_value("Wear", Field::Condition),
                    bar(WIDTH - 34.0, WARN, BarFill::Condition),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
                    display: Display::None,
                    ..default()
                },
                ShowWhen::Bin,
                Pickable::IGNORE,
                children![
                    label_value("Rubbish", Field::BinFill),
                    bar(WIDTH - 34.0, GOOD, BarFill::BinFill),
                ],
            ),
        ],
    )
}

#[derive(Component)]
pub(crate) struct MoveEquipment;

fn begin_move(
    event: On<Activate>,
    buttons: Query<(), With<MoveEquipment>>,
    selection: Res<Selection>,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
    mut active: ResMut<buildtools::ActiveTool>,
    mut confirm: ResMut<crate::panels::InlineConfirm>,
) {
    if !buttons.contains(event.entity) {
        return;
    }
    if let Some(entity) = selection.entity
        && let Ok(object) = objects.get(entity)
        && data
            .object(&object.def)
            .is_some_and(|def| def.movable_equipment())
    {
        active.tool = buildtools::Tool::Move(entity);
        active.rotation = object.rotation;
        confirm.demolish = false;
    }
}

fn equipment_actions(parent: &mut ChildSpawnerCommands, movable: bool, moving: bool) {
    if moving {
        parent.spawn(divider());
        parent.spawn(text_colored(
            "Move queued for a technician",
            SMALL,
            500,
            MUTED,
        ));
        return;
    }
    parent
        .spawn((column(6.0), Pickable::IGNORE))
        .with_children(|actions| {
            actions.spawn(divider());
            actions
                .spawn((
                    Node {
                        justify_content: JustifyContent::FlexEnd,
                        column_gap: px(8),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    if movable {
                        row.spawn(equipment_button("Move", TEXT, MoveEquipment));
                    }
                    row.spawn(equipment_button("Demolish…", MUTED, DemolishButton));
                });
            actions.spawn((
                DemolishConfirm,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    padding: UiRect::all(px(8)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.6, 0.12, 0.08, 0.5)),
                Pickable::IGNORE,
                children![
                    text_colored("Demolish for a half refund?", 15.0, 700, TEXT),
                    button("Yes, demolish", 15.0, DemolishYes),
                    button("Keep it", 15.0, DemolishNo),
                ],
            ));
        });
}

fn equipment_button(label: &str, color: Color, marker: impl Bundle) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled::default(),
        marker,
        Node {
            padding: UiRect::axes(px(8), px(4)),
            ..button_node()
        },
        BackgroundColor(BUTTON),
        children![(
            Text::new(label),
            font(13.0, 500),
            TextColor(color),
            KeepColor,
            Pickable::IGNORE
        )],
    )
}

/// Builds the panel's layout when the selection changes what it should show.
fn rebuild_inspector(
    plans: Option<Res<build::Blueprints>>,
    mut commands: Commands,
    selection: Res<Selection>,
    objects: Query<(&PlacedObject, Option<&Stock>)>,
    ships: Query<&Ship>,
    peons: Query<(&Peon, Option<&PeonStatus>)>,
    nests: Query<&Nest>,
    rooms: Query<(), With<Room>>,
    data: Res<GameData>,
    mut confirm: ResMut<crate::panels::InlineConfirm>,
    panel: Single<(Entity, &mut InspectorPanel, &mut Node)>,
) {
    let shape = shape_for(&selection, &objects, &ships, &peons, &nests, &rooms, &data);
    let (entity, mut panel, mut node) = panel.into_inner();
    let object = shape.entity().and_then(|e| objects.get(e).ok()).map(|(object, _)| object);
    let moving = object.is_some_and(|o| plans.as_ref().is_some_and(|p| p.move_of(o).is_some()));
    if panel.shape == shape && panel.moving == moving {
        return;
    }
    panel.shape = shape.clone();
    panel.moving = moving;
    // A new selection starts with no confirmation open.
    if *confirm != crate::panels::InlineConfirm::default() {
        *confirm = crate::panels::InlineConfirm::default();
    }
    commands.entity(entity).despawn_related::<Children>();
    node.display = if shape == PanelShape::Empty {
        Display::None
    } else {
        Display::Flex
    };
    let movable = object.and_then(|o| data.object(&o.def)).is_some_and(|def| def.movable_equipment());
    let mut builder = commands.entity(entity);
    builder.with_children(|parent| match shape {
        PanelShape::Empty => {}
        PanelShape::Stock { entity: cabinet, slots } => {
            parent.spawn(header());
            parent.spawn(status_block());
            for index in 0..slots {
                parent.spawn(slot_block(index));
                if objects.get(cabinet).ok().and_then(|(o, _)| data.object(&o.def))
                    .and_then(|def| def.cabinet_kind()).is_some() {
                    crate::cabinet::shelf(parent, cabinet, index);
                }
            }
            equipment_actions(parent, movable, moving);
        }
        PanelShape::Pump { .. } => {
            parent.spawn(header());
            parent.spawn(status_block());
            parent.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    padding: UiRect::all(px(10)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(INSET),
                Pickable::IGNORE,
                children![
                    label_value("Fuel in tanks", Field::PumpFuel),
                    bar(WIDTH - 54.0, WARN, BarFill::PumpFuel),
                    (
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        Pickable::IGNORE,
                        children![
                            price_row(StepTarget::Fuel, Field::PumpPrice),
                            field(Field::PumpProfit, SMALL, 700, GOOD),
                        ],
                    ),
                    crate::price_slider::price_slider(StepTarget::Fuel, WIDTH - 54.0),
                    field(Field::PumpFair, SMALL, 600, MUTED),
                ],
            ));
            equipment_actions(parent, movable, moving);
        }
        PanelShape::Pad { .. } => {
            parent.spawn(header());
            parent.spawn(label_value("Status", Field::PadStatus));
            parent.spawn(label_value("Next arrival", Field::PadNext));
            parent.spawn((
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::all(px(10)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(INSET),
                Pickable::IGNORE,
                children![
                    text_colored("Landing fee", BODY, 600, TEXT),
                    price_row(StepTarget::LandingFee, Field::PadFee),
                ],
            ));
            parent.spawn(text_colored(
                "Higher fees earn more per ship, but ships come less often.",
                SMALL,
                500,
                MUTED,
            ));
            equipment_actions(parent, movable, moving);
        }
        PanelShape::Plain { .. } => {
            parent.spawn(header());
            parent.spawn(status_block());
            equipment_actions(parent, movable, moving);
        }
        PanelShape::Room { .. } => crate::room_panel::spawn_layout(parent),
        PanelShape::Nest { .. } => {
            parent.spawn(header());
            parent.spawn(label_value("Pest", Field::NestPest));
            parent.spawn(label_value("Living there", Field::NestPopulation));
            parent.spawn(field(Field::NestStatus, SMALL, 600, MUTED));
        }
        PanelShape::Ship { .. } => {
            parent.spawn(header());
            parent.spawn(label_value("Phase", Field::ShipPhase));
            parent.spawn(label_value("Fuel", Field::ShipFuel));
            parent.spawn(bar(WIDTH - 34.0, WARN, BarFill::ShipFuel));
            parent.spawn(label_value("Crew ashore", Field::ShipCrew));
            parent.spawn(label_value("Outcome", Field::ShipMood));
            parent.spawn((
                Node {
                    padding: UiRect::axes(px(10), px(6)),
                    border_radius: BorderRadius::all(px(8)),
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.55, 0.1, 0.07, 0.45)),
                ShowWhen::ShipWhy,
                Pickable::IGNORE,
                children![field(Field::ShipWhy, SMALL + 0.5, 650, TEXT)],
            ));
            parent.spawn(label_value("Landing fee paid", Field::ShipFee));
        }
        PanelShape::Peon { .. } => {
            parent.spawn(header());
            parent.spawn(label_value("Doing", Field::PeonActivity));
            parent.spawn(label_value("With", Field::PeonRole));
            parent.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(3),
                    display: Display::None,
                    ..default()
                },
                ShowWhen::Patron,
                Pickable::IGNORE,
                children![
                    label_value("Enjoying the visit", Field::PeonSatisfaction),
                    bar(WIDTH - 34.0, GOOD, BarFill::PeonSatisfaction),
                ],
            ));
            parent.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    display: Display::None,
                    ..default()
                },
                ShowWhen::RoomStaff,
                Pickable::IGNORE,
                children![label_value("Works in", Field::StaffRoom)],
            ));
            parent.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    display: Display::None,
                    ..default()
                },
                ShowWhen::Staff,
                Pickable::IGNORE,
                children![
                    label_value("Shift", Field::StaffState),
                    label_value("Wage", Field::StaffWage),
                    label_value("Fatigue", Field::StaffFatigue),
                    bar(WIDTH - 34.0, WARN, BarFill::StaffFatigue),
                    button("Pick up", 14.0, crate::staff::PickUpButton),
                ],
            ));
            for need in Need::ALL {
                parent.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(3),
                        ..default()
                    },
                    ShowWhen::Patron,
                    Pickable::IGNORE,
                    children![
                        label_value(need.label(), Field::PeonNeed(need)),
                        bar(WIDTH - 34.0, BAD, BarFill::PeonNeed(need)),
                    ],
                ));
            }
            parent.spawn(label_value("Thinking", Field::PeonThought));
        }
    });
}

/// Fuel tanks: every object with a stock slot of a fuel good, with the index
/// of that slot.
fn fuel_slots<'a>(
    stocks: impl Iterator<Item = (Entity, &'a PlacedObject, &'a Stock)>,
    data: &GameData,
) -> Vec<(Entity, PlacedObject, usize, Stock)> {
    let mut list = Vec::new();
    for (entity, object, stock) in stocks {
        for (index, slot) in stock.slots.iter().enumerate() {
            if data
                .good(&slot.good)
                .is_some_and(|good| good.kind == GoodKind::Fuel)
            {
                list.push((entity, object.clone(), index, stock.clone()));
            }
        }
    }
    list.sort_by_key(|(_, object, ..)| object.origin);
    list
}

/// Fills every field and bar from the replicated data.
fn refresh_fields(
    panel: Single<&InspectorPanel>,
    data: Res<GameData>,
    clock: Option<Res<GameClock>>,
    settings: Option<Res<PortSettings>>,
    traffic: Option<Res<Traffic>>,
    pending: Res<PendingPrices>,
    objects: Query<(&PlacedObject, Option<&Stock>)>,
    stocks: Query<(Entity, &PlacedObject, &Stock)>,
    ships: Query<(Entity, &Ship)>,
    peons: Query<(&Peon, Option<&PeonStatus>)>,
    status: Query<(
        Option<&Bin>,
        Option<&Condition>,
        Option<&Breakdown>,
        Has<OutOfOrder>,
        Option<&StaffMember>,
    )>,
    (nests, room_names, ledger, unreachable, modifiers): (
        Query<&Nest>,
        Query<&Room>,
        Option<Res<protocol::economy::Ledger>>,
        Option<Res<view::reach::Unreachable>>,
        Option<Res<protocol::research::Modifiers>>,
    ),
    mut fields: Query<(&Field, &FieldBase, &mut Text, &mut TextColor)>,
    (mut bars, mut warn_boxes): (
        Query<(&BarFill, &mut Node, &mut BackgroundColor), (Without<ShowWhen>, Without<SlotWarnBox>)>,
        Query<(&SlotWarnBox, &mut BackgroundColor, &mut BorderColor), (Without<ShowWhen>, Without<BarFill>)>,
    ),
    mut blocks: Query<(&ShowWhen, &mut Node), Without<BarFill>>,
    mut toggles: Query<(&AutoRestockToggle, &mut Styled)>,
) {
    let shape = &panel.shape;
    let Some(entity) = shape.entity() else { return };
    let (bin, condition, breakdown, broken, staff) =
        status.get(entity).unwrap_or((None, None, None, false, None));
    let nest = nests.get(entity).ok();
    let cut_off = unreachable.as_ref().is_some_and(|u| u.contains(entity));
    let ship_why = ships
        .get(entity)
        .ok()
        .map(|(_, ship)| ship_reason(ship, &stocks, &objects, &data))
        .unwrap_or_default();
    for (when, mut node) in &mut blocks {
        let shown = match when {
            ShowWhen::Condition => condition.is_some(),
            ShowWhen::Broken => broken,
            ShowWhen::Bin => bin.is_some(),
            ShowWhen::Staff => staff.is_some(),
            ShowWhen::Patron => staff.is_none(),
            ShowWhen::RoomStaff => staff.is_some_and(|m| !m.role.takes_jobs()),
            ShowWhen::Unreachable => cut_off,
            ShowWhen::ShipWhy => !ship_why.is_empty(),
        };
        let display = if shown { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let object = objects.get(entity).ok();
    let stock = object.and_then(|(_, stock)| stock);
    let ship = ships.get(entity).ok().map(|(_, ship)| ship);
    let peon = peons.get(entity).ok();
    let tick = clock.as_ref().map_or(0, |clock| clock.tick);
    let fuel = if matches!(shape, PanelShape::Pump { .. }) {
        fuel_slots(stocks.iter(), &data)
    } else {
        Vec::new()
    };
    let slot_price = |index: usize| slot_price_of(&pending, entity, stock?, index);
    let fuel_price = fuel.first().and_then(|(tank, _, index, stock)| {
        slot_price_of(&pending, *tank, stock, *index)
    });
    let fuel_good = fuel
        .first()
        .and_then(|(_, _, index, stock)| data.good(&stock.slots[*index].good));
    let factor = crate::price_slider::tolerance(modifiers.as_deref());

    for (field, base, mut text, mut color) in &mut fields {
        let mut tone = None;
        let value: String = match *field {
            Field::Title => match (object, ship, peon) {
                (Some((object, _)), _, _) => data
                    .object(&object.def)
                    .map_or(object.def.clone(), |def| def.name.clone()),
                (_, Some(ship), _) => format!("\u{1F680} {}", ship.callsign),
                (_, _, Some((peon, _))) => match staff {
                    Some(member) => format!(
                        "{} {}",
                        crate::staff::role_icon(member.role),
                        peon.name
                    ),
                    None => peon.name.clone(),
                },
                _ => match nest {
                    Some(nest) => format!(
                        "\u{1F400} {} nest",
                        data.pest(&nest.pest).map_or(nest.pest.as_str(), |p| p.name.as_str())
                    ),
                    None => String::new(),
                },
            },
            Field::Subtitle => match (object, ship, peon) {
                (Some((object, stock)), _, _) => {
                    let goods = stock.map_or(0, |s| s.slots.len());
                    let at = format!("at {}, {}", object.origin.x, object.origin.z);
                    match data.object(&object.def).map(|def| def.kind) {
                        Some(ObjectKind::FuelPump) => {
                            format!("Fuels ships on nearby pads \u{00B7} {at}")
                        }
                        Some(ObjectKind::LandingPad) => format!("Landing pad \u{00B7} {at}"),
                        _ if stock.is_some_and(|s| {
                            s.slots.iter().all(|slot| {
                                data.good(&slot.good)
                                    .is_some_and(|g| g.kind == GoodKind::Fuel)
                            })
                        }) =>
                        {
                            format!("Holds fuel for the pumps \u{00B7} {at}")
                        }
                        _ if goods == 1 => format!("Sells 1 good \u{00B7} {at}"),
                        _ if goods > 0 => format!("Sells {goods} goods \u{00B7} {at}"),
                        _ => at,
                    }
                }
                (_, Some(ship), _) => data
                    .ship(&ship.def)
                    .map_or(ship.def.clone(), |def| def.name.clone()),
                (_, _, Some((peon, _))) => data
                    .species(&peon.species)
                    .map_or(peon.species.clone(), |s| s.name.clone()),
                _ => nest.map_or(String::new(), |nest| {
                    format!("Pests \u{00B7} at {}, {}", nest.tile.x, nest.tile.z)
                }),
            },
            Field::SlotStock(i) => {
                stock
                    .and_then(|s| s.slots.get(i))
                    .map_or(String::new(), |slot| {
                        let good = data.good(&slot.good);
                        let unit =
                            good.map_or("units".to_owned(), |g| plural(&g.unit, slot.capacity));
                        if slot.units == 0 {
                            tone = Some(BAD);
                        }
                        format!("{} / {} {unit}", slot.units, slot.capacity)
                    })
            }
            Field::SlotOrders(i) => {
                stock
                    .and_then(|s| s.slots.get(i))
                    .map_or(String::new(), |slot| {
                        let wholesale = data.good(&slot.good).map(|g| g.wholesale);
                        let mut parts = Vec::new();
                        if let Some(wholesale) = wholesale {
                            parts.push(format!("Wholesale {}", wholesale.amount()));
                        }
                        if slot.incoming > 0 {
                            let eta = slot
                                .due
                                .map(|due| {
                                    let secs = due.saturating_sub(tick) as f64 / TICKS_PER_SECOND;
                                    format!(", due in {}", game_duration(secs))
                                })
                                .unwrap_or_default();
                            parts.push(format!("{} on order{eta}", slot.incoming));
                            tone = Some(TEXT);
                        }
                        if slot.cannot_afford {
                            parts.push("order failed: not enough money".into());
                            tone = Some(BAD);
                        }
                        parts.join("  \u{00B7}  ")
                    })
            }
            Field::SlotName(i) => {
                stock
                    .and_then(|s| s.slots.get(i))
                    .map_or(String::new(), |slot| {
                        let name = data.good(&slot.good).map_or(slot.good.as_str(), |g| g.name.as_str());
                        if let Some(next) = slot.next_good.as_ref().and_then(|id| data.good(id)) {
                            format!("{name} → {}", next.name)
                        } else { name.to_owned() }
                    })
            }
            Field::SlotPrice(i) => slot_price(i).map_or(String::new(), |p| p.amount()),
            Field::SlotProfit(i) => match (stock.and_then(|s| s.slots.get(i)), slot_price(i)) {
                (Some(slot), Some(price)) => match data.good(&slot.good) {
                    Some(good) => {
                        let (line, t) = profit_line(price, good.wholesale, &good.unit);
                        tone = Some(t);
                        line
                    }
                    None => String::new(),
                },
                _ => String::new(),
            },
            Field::SlotFair(i) => match (stock.and_then(|s| s.slots.get(i)), slot_price(i)) {
                (Some(slot), Some(price)) => match data.good(&slot.good) {
                    Some(good) => {
                        let (line, t) = fair_line(price, good.fair_price, factor);
                        tone = Some(t);
                        let refused = ledger
                            .as_ref()
                            .and_then(|l| l.today.good(&slot.good))
                            .map_or(0, |totals| totals.refused);
                        if refused > 0 {
                            format!(
                                "{line}\n\u{1F4B8} {refused} customer{} refused {} today",
                                if refused == 1 { "" } else { "s" },
                                good.name
                            )
                        } else {
                            line
                        }
                    }
                    None => String::new(),
                },
                _ => String::new(),
            },
            Field::SlotAuto(i) => {
                stock
                    .and_then(|s| s.slots.get(i))
                    .map_or(String::new(), |slot| {
                        if slot.auto_restock {
                            "\u{2714} Auto-restock on".into()
                        } else {
                            "Auto-restock off".into()
                        }
                    })
            }
            Field::PumpFuel => {
                let (units, capacity) = fuel.iter().fold((0, 0), |(u, c), (_, _, i, stock)| {
                    let slot = &stock.slots[*i];
                    (u + slot.units, c + slot.capacity)
                });
                if fuel.is_empty() {
                    tone = Some(BAD);
                    "No fuel tank built".into()
                } else {
                    let tanks = {
                        let mut list: Vec<Entity> = fuel.iter().map(|(e, ..)| *e).collect();
                        list.dedup();
                        list.len()
                    };
                    if units == 0 {
                        tone = Some(BAD);
                    }
                    format!(
                        "{units} / {capacity} L in {tanks} tank{}",
                        if tanks == 1 { "" } else { "s" }
                    )
                }
            }
            Field::PumpPrice => fuel_price.map_or("-".into(), |p| p.amount()),
            Field::PumpProfit => match (fuel_price, fuel_good) {
                (Some(price), Some(good)) => {
                    let (line, t) = profit_line(price, good.wholesale, &good.unit);
                    tone = Some(t);
                    line
                }
                _ => String::new(),
            },
            Field::PumpFair => match (fuel_price, fuel_good) {
                (Some(price), Some(good)) => {
                    let (line, t) = fair_line(price, good.fair_price, factor);
                    tone = Some(t);
                    format!("{line}  \u{00B7}  per litre, all tanks")
                }
                _ => "Build a fuel tank for the pump to draw from.".into(),
            },
            Field::PadStatus => {
                let holder = ships.iter().find(|(_, ship)| ship.pad == entity);
                match holder {
                    Some((_, ship)) => {
                        tone = Some(WARN);
                        format!("{} ({})", ship.callsign, ship.phase.label())
                    }
                    None => {
                        tone = Some(GOOD);
                        "Free".into()
                    }
                }
            }
            Field::PadNext => match traffic.as_ref().and_then(|t| t.next_arrival) {
                Some(due) if due > tick => {
                    let secs = (due - tick) as f64 / TICKS_PER_SECOND;
                    format!("in {}", game_duration(secs))
                }
                Some(_) => "any moment".into(),
                None => "none scheduled".into(),
            },
            Field::PadFee => {
                let fee = pending
                    .0
                    .get(&PendingKey::LandingFee)
                    .map(|(fee, _)| *fee)
                    .or(settings.as_ref().map(|s| s.landing_fee));
                fee.map_or("-".into(), |fee| fee.amount())
            }
            Field::ShipPhase => ship.map_or(String::new(), |ship| {
                let left = ship.phase_ends.saturating_sub(tick) as f64 / TICKS_PER_SECOND;
                if ship.recalled {
                    tone = Some(WARN);
                    format!("{} \u{00B7} crew recalled", ship.phase.label())
                } else if left > 0.0 {
                    format!(
                        "{} \u{00B7} {} left",
                        ship.phase.label(),
                        game_duration(left)
                    )
                } else {
                    ship.phase.label().to_owned()
                }
            }),
            Field::ShipFuel => ship.map_or(String::new(), |ship| {
                format!("{} / {} L", ship.fuel_loaded, ship.fuel_wanted)
            }),
            Field::ShipCrew => ship.map_or(String::new(), |ship| {
                format!("{} of {}", ship.crew_ashore, ship.crew_total)
            }),
            Field::ShipMood => ship.map_or(String::new(), |ship| {
                use protocol::ships::ShipMood::*;
                tone = Some(match ship.mood {
                    Served => GOOD,
                    ShortOfFuel | JustVisiting | Fuelling | Arriving => TEXT,
                    FuelTooExpensive | NoFuel => BAD,
                });
                ship.mood.label().to_owned()
            }),
            Field::ShipFee => ship.map_or(String::new(), |ship| ship.fee_paid.to_string()),
            Field::ShipWhy => ship_why.clone(),
            Field::PeonActivity => peon
                .and_then(|(_, status)| status)
                .map_or(String::new(), |status| status.activity.label().to_owned()),
            Field::PeonRole => peon.map_or(String::new(), |(peon, _)| match peon.role {
                PeonRole::Crew { ship } => ships
                    .get(ship)
                    .map_or("Crew (ship gone)".to_owned(), |(_, ship)| {
                        format!("Crew of {}", ship.callsign)
                    }),
                PeonRole::Passenger { ship } => ships
                    .get(ship)
                    .map_or("Passenger (ship gone)".to_owned(), |(_, ship)| {
                        format!("Passenger on {}", ship.callsign)
                    }),
                PeonRole::Staff { role } => format!("Port staff \u{00B7} {}", role.label()),
            }),
            Field::PeonSatisfaction => peon
                .and_then(|(_, status)| status)
                .map_or(String::new(), |status| {
                    let value = status.satisfaction;
                    tone = Some(satisfaction_tone(value));
                    format!("{value}% \u{00B7} {}", satisfaction_word(value))
                }),
            Field::StaffRoom => staff.map_or(String::new(), |m| match m.room {
                Some(id) => room_names
                    .iter()
                    .find(|room| room.id == id)
                    .map_or("a room".to_owned(), |room| room.name.clone()),
                None => {
                    tone = Some(WARN);
                    "Not assigned: give them a room".into()
                }
            }),
            Field::PeonNeed(need) => {
                peon.and_then(|(_, status)| status)
                    .map_or(String::new(), |status| {
                        let value = status.needs.get(need);
                        tone = Some(if value >= 70 {
                            BAD
                        } else if value >= 40 {
                            WARN
                        } else {
                            GOOD
                        });
                        format!("{value}%")
                    })
            }
            Field::Condition => condition.map_or(String::new(), |c| {
                tone = Some(if broken || c.is_risky() {
                    BAD
                } else if c.needs_service() {
                    WARN
                } else {
                    GOOD
                });
                let note = if broken {
                    "broken"
                } else if c.is_risky() {
                    "may break"
                } else if c.needs_service() {
                    "due for service"
                } else {
                    "good"
                };
                format!("{}% \u{00B7} {note}", c.wear)
            }),
            Field::Breakdown => {
                let name = object
                    .and_then(|(o, _)| data.object(&o.def))
                    .map_or("It", |d| d.name.as_str());
                match breakdown {
                    Some(b) => format!("{name} {}.", b.reason),
                    None => format!("{name} has stopped working."),
                }
            }
            Field::BinFill => bin.map_or(String::new(), |bin| {
                if bin.is_full() {
                    tone = Some(BAD);
                    format!("{} / {} \u{00B7} FULL", bin.fill, bin.capacity)
                } else {
                    format!("{} / {}", bin.fill, bin.capacity)
                }
            }),
            Field::StaffState => staff.map_or(String::new(), |m| {
                tone = Some(match m.state {
                    protocol::peons::StaffState::Working => GOOD,
                    protocol::peons::StaffState::Unpaid => BAD,
                    _ => TEXT,
                });
                match m.job {
                    Some(job) => format!("{} \u{00B7} {}", m.state.label(), job.label()),
                    None => m.state.label().to_owned(),
                }
            }),
            Field::StaffWage => staff.map_or(String::new(), |m| format!("{} a day", m.wage.whole())),
            Field::StaffFatigue => staff.map_or(String::new(), |m| format!("{}%", m.fatigue)),
            Field::NestPest => nest.map_or(String::new(), |n| {
                data.pest(&n.pest)
                    .map_or(n.pest.clone(), |p| p.name.clone())
            }),
            Field::NestPopulation => nest.map_or(String::new(), |n| {
                tone = Some(if n.population >= 20 { BAD } else { WARN });
                format!("{} critters", n.population)
            }),
            Field::NestStatus => nest.map_or(String::new(), |n| {
                if n.discovered {
                    "A janitor will clear it. Cleaning up around it starves it.".into()
                } else {
                    "Nobody has noticed it yet.".into()
                }
            }),
            Field::PeonThought => {
                peon.and_then(|(_, status)| status)
                    .map_or(String::new(), |status| match status.thought {
                        Some(thought) => {
                            tone = Some(if view::labels::thought_is_bad(thought) {
                                BAD
                            } else {
                                TEXT
                            });
                            format!(
                                "{} {}",
                                view::labels::thought_glyph(thought),
                                thought.label()
                            )
                        }
                        None => "Nothing much".into(),
                    })
            }
        };
        if text.0 != value {
            text.0 = value;
        }
        color.set_if_neq(TextColor(tone.unwrap_or(base.0)));
    }

    for (bar, mut node, mut background) in &mut bars {
        let (fill, tint) = match *bar {
            BarFill::Condition => condition.map_or((0.0, WARN), |c| {
                let f = c.fraction();
                (
                    f,
                    if broken || c.is_risky() {
                        BAD
                    } else if c.needs_service() {
                        WARN
                    } else {
                        GOOD
                    },
                )
            }),
            BarFill::BinFill => bin.map_or((0.0, GOOD), |b| {
                let f = b.fraction().clamp(0.0, 1.0);
                (
                    f,
                    if b.is_full() {
                        BAD
                    } else if f > 0.7 {
                        WARN
                    } else {
                        GOOD
                    },
                )
            }),
            BarFill::StaffFatigue => staff.map_or((0.0, WARN), |m| {
                let f = m.fatigue as f32 / 100.0;
                (f, if f > 0.7 { BAD } else { WARN })
            }),
            BarFill::SlotStock(i) => stock.and_then(|s| s.slots.get(i)).map_or((0.0, GOOD), |s| {
                let f = ratio(s.units, s.capacity);
                (f, if f < 0.25 { BAD } else { GOOD })
            }),
            BarFill::PumpFuel => {
                let (u, c) = fuel.iter().fold((0, 0), |(u, c), (_, _, i, stock)| {
                    (u + stock.slots[*i].units, c + stock.slots[*i].capacity)
                });
                (ratio(u, c), WARN)
            }
            BarFill::ShipFuel => ship.map_or((0.0, WARN), |ship| {
                (ratio(ship.fuel_loaded, ship.fuel_wanted), WARN)
            }),
            BarFill::PeonSatisfaction => peon
                .and_then(|(_, status)| status)
                .map_or((0.0, GOOD), |status| {
                    (
                        status.satisfaction as f32 / 100.0,
                        satisfaction_tone(status.satisfaction),
                    )
                }),
            BarFill::PeonNeed(need) => {
                peon.and_then(|(_, status)| status)
                    .map_or((0.0, BAD), |status| {
                        let v = status.needs.get(need) as f32 / 100.0;
                        (
                            v,
                            if v >= 0.7 {
                                BAD
                            } else if v >= 0.4 {
                                WARN
                            } else {
                                GOOD
                            },
                        )
                    })
            }
        };
        let width = percent(fill * 100.0);
        if node.width != width {
            node.width = width;
        }
        background.set_if_neq(BackgroundColor(tint));
    }

    for (warn, mut background, mut border) in &mut warn_boxes {
        let over = stock.and_then(|s| s.slots.get(warn.0)).is_some_and(|slot| {
            slot_price(warn.0).is_some_and(|price| {
                data.good(&slot.good).is_some_and(|g| {
                    crate::price_slider::price_zone(price, g.fair_price, factor)
                        >= crate::price_slider::PriceZone::Pricey
                })
            })
        });
        let (fill, rim) = if over {
            (Color::srgba(0.6, 0.12, 0.08, 0.35), Color::srgba(1.0, 0.5, 0.4, 0.7))
        } else {
            (Color::NONE, Color::NONE)
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(rim));
    }
    for (toggle, mut style) in &mut toggles {
        let on = stock
            .and_then(|s| s.slots.get(toggle.0))
            .is_some_and(|slot| slot.auto_restock);
        if style.active != on {
            style.active = on;
        }
    }
}

/// Why a ship got no fuel, or not all it wanted, from what the client can
/// see: empty when it has nothing to explain.
pub fn ship_reason(
    ship: &Ship,
    stocks: &Query<(Entity, &PlacedObject, &Stock)>,
    objects: &Query<(&PlacedObject, Option<&Stock>)>,
    data: &GameData,
) -> String {
    use protocol::ships::ShipMood;
    match ship.mood {
        ShipMood::NoFuel => {
            let tanks = crate::notices::fuel_tanks(stocks.iter().map(|(_, _, s)| s), data);
            let pumps = objects
                .iter()
                .filter(|(o, _)| {
                    data.object(&o.def)
                        .is_some_and(|d| d.kind == ObjectKind::FuelPump)
                })
                .count();
            format!(
                "\u{26FD} No fuel to sell: {}.",
                crate::notices::no_fuel_reason(&tanks, pumps)
            )
        }
        ShipMood::FuelTooExpensive => {
            let fair = data
                .goods
                .iter()
                .find(|g| g.kind == GoodKind::Fuel)
                .map(|g| g.fair_price.amount());
            match fair {
                Some(fair) => format!(
                    "\u{1F4B8} The captain would not pay the fuel price. Fair is about {fair} a litre."
                ),
                None => "\u{1F4B8} The captain would not pay the fuel price.".into(),
            }
        }
        ShipMood::ShortOfFuel => "\u{26FD} The tanks ran dry while fuelling.".into(),
        _ => String::new(),
    }
}

/// How a visit's satisfaction reads.
pub fn satisfaction_word(value: u8) -> &'static str {
    match value {
        80.. => "delighted",
        60..80 => "happy",
        40..60 => "so-so",
        20..40 => "fed up",
        _ => "furious",
    }
}

fn satisfaction_tone(value: u8) -> Color {
    if value >= 60 {
        GOOD
    } else if value >= 35 {
        WARN
    } else {
        BAD
    }
}

/// Shows the demolish confirmation while [`crate::panels::InlineConfirm`]
/// asks for it.
fn show_demolish_confirm(
    confirm: Res<crate::panels::InlineConfirm>,
    mut rows: Query<&mut Node, With<DemolishConfirm>>,
) {
    for mut node in &mut rows {
        let display = if confirm.demolish {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
}

fn ratio(units: u32, capacity: u32) -> f32 {
    if capacity == 0 {
        0.0
    } else {
        (units as f32 / capacity as f32).clamp(0.0, 1.0)
    }
}

pub(crate) fn plural(unit: &str, count: u32) -> String {
    if count == 1 || unit.ends_with('s') {
        unit.to_owned()
    } else {
        format!("{unit}s")
    }
}

/// `Profit 1.40 / can · 58%`, coloured by sign.
pub fn profit_line(price: Money, wholesale: Money, unit: &str) -> (String, Color) {
    let profit = price - wholesale;
    let margin = if price.0 > 0 {
        format!("{:.0}%", profit.0 as f64 / price.0 as f64 * 100.0)
    } else {
        "-".into()
    };
    let sign = if profit.0 >= 0 { "+" } else { "" };
    (
        format!("{sign}{} / {unit} \u{00B7} {margin}", profit.amount()),
        if profit.0 > 0 {
            GOOD
        } else if profit.0 == 0 {
            MUTED
        } else {
            BAD
        },
    )
}

/// How the price compares with what customers think is fair, by
/// [`crate::price_slider::PriceZone`]. `factor` is research's price
/// tolerance, 1.0 without research.
pub fn fair_line(price: Money, fair: Money, factor: f64) -> (String, Color) {
    use crate::price_slider::{PriceZone, price_zone};
    let fair_amount = fair.amount();
    match price_zone(price, fair, factor) {
        PriceZone::FarAbove => (
            format!("\u{26A0} Far above the fair price of {fair_amount} \u{2014} few will buy"),
            BAD,
        ),
        PriceZone::Pricey => (
            format!("\u{26A0} Above the fair price of {fair_amount} \u{2014} some will refuse"),
            WARN,
        ),
        PriceZone::Cheap => (
            format!("Cheap \u{2014} fair price is {fair_amount}, customers would pay more"),
            crate::price_slider::CHEAP,
        ),
        PriceZone::Fair => (format!("Fair price {fair_amount}"), MUTED),
    }
}

/// The price of a stock slot: the one last sent while the server has not
/// answered, otherwise the replicated one.
pub(crate) fn slot_price_of(
    pending: &PendingPrices,
    entity: Entity,
    stock: &Stock,
    index: usize,
) -> Option<Money> {
    let slot = stock.slots.get(index)?;
    Some(
        pending
            .0
            .get(&PendingKey::Slot(entity, index))
            .map_or(slot.price, |(price, _)| *price),
    )
}

/// The fuel price, as the first tank has it, and the fuel good.
pub(crate) fn fuel_price<'a, 'd>(
    stocks: impl Iterator<Item = (Entity, &'a PlacedObject, &'a Stock)>,
    data: &'d GameData,
    pending: &PendingPrices,
) -> Option<(Money, &'d protocol::economy::GoodDef)> {
    let tanks = fuel_slots(stocks, data);
    let (tank, _, index, stock) = tanks.first()?;
    let good = data.good(&stock.slots[*index].good)?;
    Some((slot_price_of(pending, *tank, stock, *index)?, good))
}

/// Game time as `3 min` or `40 s`, at one game minute per tick span.
fn game_duration(real_seconds_at_1x: f64) -> String {
    // A game day is TICKS_PER_DAY ticks for 24 game hours.
    let game_minutes =
        real_seconds_at_1x * TICKS_PER_SECOND * 24.0 * 60.0 / protocol::clock::TICKS_PER_DAY as f64;
    if game_minutes >= 90.0 {
        format!("{:.1} h", game_minutes / 60.0)
    } else {
        format!("{:.0} min", game_minutes.max(1.0))
    }
}

/// Clicks on the inspector's buttons.
fn on_inspector_activate(
    activate: On<Activate>,
    mut selection: ResMut<Selection>,
    objects: Query<(&PlacedObject, Option<&Stock>)>,
    toggles: Query<&AutoRestockToggle>,
    restocks: Query<&RestockButton>,
    closes: Query<(), With<CloseInspector>>,
    demolish: Query<(), With<DemolishButton>>,
    yes: Query<(), With<DemolishYes>>,
    no: Query<(), With<DemolishNo>>,
    mut confirm: ResMut<crate::panels::InlineConfirm>,
    mut economy: MessageWriter<EconomyCommand>,
    mut build: MessageWriter<BuildCommand>,
    (data, wallet, modifiers, stocks, mut amounts): (
        Res<GameData>,
        Option<Res<protocol::economy::Wallet>>,
        Option<Res<protocol::research::Modifiers>>,
        Query<&Stock>,
        ResMut<crate::restock_slider::RestockAmounts>,
    ),
) {
    let button = activate.entity;
    let selected = selection.entity.and_then(|e| objects.get(e).ok());
    if closes.contains(button) {
        selection.entity = None;
        return;
    }
    if let (Ok(AutoRestockToggle(slot)), Some((object, Some(stock)))) =
        (toggles.get(button), selected)
        && let Some(current) = stock.slots.get(*slot)
    {
        economy.write(EconomyCommand::SetAutoRestock {
            object: object.origin,
            slot: *slot,
            enabled: !current.auto_restock,
        });
    }
    if let (Ok(RestockButton(slot)), Some((object, Some(_)))) = (restocks.get(button), selected)
        && let Some((entity, room, chosen)) = crate::restock_slider::chosen_units(
            *slot,
            &selection,
            &stocks,
            &data,
            wallet.as_deref(),
            modifiers.as_deref(),
            &amounts,
        )
    {
        // The amount on the slider. With nothing affordable, ask for the
        // lot so the server says why it cannot; with the slider dragged
        // to nothing, there is nothing to send.
        let units = if chosen > 0 {
            Some(Some(chosen))
        } else if room.max == 0 && room.room > 0 {
            Some(None)
        } else {
            None
        };
        if let Some(units) = units {
            economy.write(EconomyCommand::RestockNow {
                object: object.origin,
                slot: *slot,
                units,
            });
            amounts.0.remove(&(entity, *slot));
        }
    }
    if demolish.contains(button) {
        confirm.demolish = true;
    }
    if no.contains(button) {
        confirm.demolish = false;
    }
    if yes.contains(button)
        && let Some((object, _)) = selected
    {
        build.write(BuildCommand::RemoveObject {
            tile: object.origin,
        });
        confirm.demolish = false;
        selection.entity = None;
    }
}

/// Fires steppers: once when pressed, then repeatedly while held.
fn repeat_steppers(
    time: Res<Time<Real>>,
    steppers: Query<(Entity, &Stepper, Has<Pressed>)>,
    mut holds: ResMut<Holds>,
    mut steps: MessageWriter<StepRequest>,
) {
    let now = time.elapsed_secs();
    holds
        .0
        .retain(|entity, _| steppers.get(*entity).is_ok_and(|(_, _, held)| held));
    for (entity, stepper, held) in &steppers {
        if !held {
            continue;
        }
        let fire = |steps: &mut MessageWriter<StepRequest>, count: i64| {
            steps.write(StepRequest {
                target: stepper.target,
                direction: stepper.direction,
                steps: count,
            });
        };
        match holds.0.get_mut(&entity) {
            None => {
                fire(&mut steps, 1);
                holds.0.insert(entity, (now, now + REPEAT_DELAY));
            }
            Some((started, next)) => {
                if now >= *next {
                    let count = if now - *started > REPEAT_BOOST_AFTER {
                        5
                    } else {
                        1
                    };
                    fire(&mut steps, count);
                    *next = now + REPEAT_EVERY;
                }
            }
        }
    }
}

/// A price change asked for by a stepper or a slider.
#[derive(Clone, Copy)]
enum PriceChange {
    Step { direction: i64, steps: i64 },
    To(Money),
}

impl PriceChange {
    /// The new price from `current`, stepping by `step`.
    fn apply(self, current: Money, step: Money) -> Money {
        match self {
            PriceChange::Step { direction, steps } => stepped(current, step, direction, steps),
            PriceChange::To(price) => Money(price.0.max(0)),
        }
    }
}

/// Turns steps and slider prices into economy commands, counting from the
/// last price sent.
fn apply_steps(
    time: Res<Time<Real>>,
    mut requests: MessageReader<StepRequest>,
    mut slider_prices: MessageReader<crate::price_slider::PriceSet>,
    selection: Res<Selection>,
    data: Res<GameData>,
    settings: Option<Res<PortSettings>>,
    objects: Query<(&PlacedObject, Option<&Stock>)>,
    stocks: Query<(Entity, &PlacedObject, &Stock)>,
    mut pending: ResMut<PendingPrices>,
    mut economy: MessageWriter<EconomyCommand>,
) {
    let now = time.elapsed_secs();
    let changes: Vec<(StepTarget, PriceChange)> = requests
        .read()
        .map(|r| {
            (
                r.target,
                PriceChange::Step {
                    direction: r.direction,
                    steps: r.steps,
                },
            )
        })
        .chain(
            slider_prices
                .read()
                .map(|p| (p.target, PriceChange::To(p.price))),
        )
        .collect();
    for (target, change) in changes {
        match target {
            StepTarget::Slot(index) => {
                let Some(entity) = selection.entity else {
                    continue;
                };
                let Ok((object, Some(stock))) = objects.get(entity) else {
                    continue;
                };
                let Some(slot) = stock.slots.get(index) else {
                    continue;
                };
                let kind = data.good(&slot.good).map_or(GoodKind::Drink, |g| g.kind);
                let key = PendingKey::Slot(entity, index);
                let current = pending.0.get(&key).map_or(slot.price, |(p, _)| *p);
                let price = change.apply(current, price_step(current, kind));
                if price == current {
                    continue;
                }
                economy.write(EconomyCommand::SetPrice {
                    object: object.origin,
                    slot: index,
                    price,
                });
                pending.0.insert(key, (price, now));
            }
            StepTarget::Fuel => {
                let tanks = fuel_slots(stocks.iter(), &data);
                let Some((first, _, first_index, first_stock)) = tanks.first() else {
                    continue;
                };
                let key = PendingKey::Slot(*first, *first_index);
                let current = pending
                    .0
                    .get(&key)
                    .map_or(first_stock.slots[*first_index].price, |(p, _)| *p);
                let price = change.apply(current, price_step(current, GoodKind::Fuel));
                if price == current {
                    continue;
                }
                for (tank, object, index, _) in &tanks {
                    economy.write(EconomyCommand::SetPrice {
                        object: object.origin,
                        slot: *index,
                        price,
                    });
                    pending
                        .0
                        .insert(PendingKey::Slot(*tank, *index), (price, now));
                }
            }
            StepTarget::LandingFee => {
                let Some(settings) = &settings else { continue };
                let current = pending
                    .0
                    .get(&PendingKey::LandingFee)
                    .map_or(settings.landing_fee, |(p, _)| *p);
                let fee = change.apply(current, fee_step(current));
                if fee == current {
                    continue;
                }
                economy.write(EconomyCommand::SetLandingFee { fee });
                pending.0.insert(PendingKey::LandingFee, (fee, now));
            }
        }
    }
}

/// Drops pending prices once the server agrees or after a while.
fn expire_pending(
    time: Res<Time<Real>>,
    settings: Option<Res<PortSettings>>,
    stocks: Query<&Stock>,
    mut pending: ResMut<PendingPrices>,
) {
    let now = time.elapsed_secs();
    pending.0.retain(|key, (price, sent)| {
        if now - *sent > PENDING_SECONDS {
            return false;
        }
        let confirmed = match key {
            PendingKey::Slot(entity, index) => stocks
                .get(*entity)
                .ok()
                .and_then(|stock| stock.slots.get(*index))
                .is_some_and(|slot| slot.price == *price),
            PendingKey::LandingFee => settings.as_ref().is_some_and(|s| s.landing_fee == *price),
        };
        // Keep it a moment after confirmation while the button is held, so
        // the next step counts from it; dropping it is harmless either way.
        !(confirmed && now - *sent > 0.3)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_snap_and_stop_at_zero() {
        let step = Money::hundredths(10);
        assert_eq!(
            stepped(Money::hundredths(240), step, 1, 1),
            Money::hundredths(250)
        );
        assert_eq!(
            stepped(Money::hundredths(243), step, 1, 1),
            Money::hundredths(250)
        );
        assert_eq!(
            stepped(Money::hundredths(243), step, -1, 1),
            Money::hundredths(240)
        );
        assert_eq!(
            stepped(Money::hundredths(240), step, -1, 5),
            Money::hundredths(190)
        );
        assert_eq!(stepped(Money::hundredths(5), step, -1, 1), Money::ZERO);
    }

    #[test]
    fn step_sizes_follow_price() {
        assert_eq!(
            price_step(Money::hundredths(150), GoodKind::Drink),
            Money::hundredths(5)
        );
        assert_eq!(
            price_step(Money::hundredths(450), GoodKind::Food),
            Money::hundredths(10)
        );
        assert_eq!(
            price_step(Money::hundredths(120), GoodKind::Fuel),
            Money::hundredths(5)
        );
        assert_eq!(
            price_step(Money::hundredths(80), GoodKind::Fuel),
            Money::hundredths(1)
        );
    }

    #[test]
    fn fair_price_warning() {
        assert_eq!(
            fair_line(Money::hundredths(250), Money::hundredths(250), 1.0).1,
            MUTED
        );
        assert_eq!(
            fair_line(Money::hundredths(320), Money::hundredths(250), 1.0).1,
            WARN
        );
        assert_eq!(
            fair_line(Money::hundredths(400), Money::hundredths(250), 1.0).1,
            BAD
        );
        assert_eq!(
            fair_line(Money::hundredths(150), Money::hundredths(250), 1.0).1,
            crate::price_slider::CHEAP
        );
    }
}
