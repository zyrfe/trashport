//! The build toolbar at the bottom: the tools, a row of choices for the
//! active tool (objects show their cost and grey out when the wallet cannot
//! cover them), a hint, and refusals from the server.
//!
//! - Locked objects and room types show a lock and what unlocks them;
//!   choosing one says so instead of doing nothing.
//! - With a room selected, objects that would meet one of its unmet
//!   requirements are marked "Needed".
//! - The Rooms tool lists the room types with their description and cost
//!   per tile, with controls for designation, shrinking, doors and bays.

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use buildtools::{ActiveTool, RoomMode, RoomTool, Selection, Tool};
use protocol::build::{FloorId, WallId};
use protocol::defs::GameData;
use protocol::economy::{Money, Wallet};
use protocol::research::{ObjectUnlocks, RoomUnlocks};
use protocol::rooms::{Enclosure, Room, RoomProblem, RoomStatus, Side};

use crate::notices::Explain;
use crate::style::*;

#[derive(Component)]
pub(crate) struct ToolButton(pub Tool);
#[derive(Component)]
pub(crate) struct ChoiceRow;
#[derive(Component)]
pub(crate) struct OptionRow;
#[derive(Component)]
pub(crate) struct HintText;
#[derive(Component, Clone, PartialEq, Debug)]
pub enum Choice {
    Floor(FloorId),
    Wall(WallId),
    Door(WallId),
    Object(String),
    Room(String),
}
/// The room tool's options.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum RoomOption {
    Mode(RoomMode),
    Bay,
    Front(Side),
}
/// The price line of a choice, recoloured when it cannot be afforded.
#[derive(Component)]
pub(crate) struct ChoiceCost(pub Money);
/// The line under a choice saying it is locked, or needed by a room.
#[derive(Component)]
pub(crate) struct ChoiceNote;

fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Move(_) => "↔",
        Tool::Select => "\u{1F446}",
        Tool::Floor => "\u{1F7EB}",
        Tool::Wall => "\u{1F9F1}",
        Tool::Object => "\u{1FA91}",
        Tool::Rooms => "\u{1F3EA}",
        Tool::Queue => "\u{1F463}",
        Tool::Bulldoze => "\u{1F69C}",
    }
}

fn tool_hint(active: &ActiveTool) -> String {
    match active.tool {
        Tool::Move(_) => "Click the destination to queue a technician move. R rotates. Right-click cancels.",
        Tool::Floor => "Drag to lay floor. Hold Ctrl/Alt/Cmd to remove.",
        Tool::Wall => "Drag along grid lines. Hold Ctrl/Alt/Cmd to remove.",
        Tool::Object if active.object.is_none() => {
            "Choose an item to place, or click something in the port to inspect it."
        }
        Tool::Object => "Left-click to place. R rotates. Right-click puts the item down and keeps this list open. Esc backs out.",
        Tool::Rooms => {
            "Drag over floor to designate. Drag from inside a room to extend it; hold Ctrl/Alt/Cmd to shrink. Click a room to inspect it."
        }
        Tool::Queue => "Drag from a gold marker to the back of the line. Drag from a mark to edit. Ctrl/Alt/Cmd-click to erase.",
        Tool::Bulldoze => {
            "Click to demolish or cancel planned equipment. Drag along walls or across floor tiles. Built items: half refunded. Unbuilt items: full refund."
        }
        Tool::Select => {
            let orbit = if cfg!(target_os = "macos") { "Q/E or scroll sideways" } else { "Q/E" };
            return format!("Click to inspect · WASD pan · {orbit} to orbit · Shift+wheel tilt · Wheel zoom · PgUp/PgDn level · V low walls · O overlay · G guide");
        }
    }
    .to_owned()
}

pub(crate) fn bottom_bar() -> impl Bundle {
    (
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(6),
            padding: UiRect::all(px(12)),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    column_gap: px(6),
                    row_gap: px(6),
                    max_width: percent(80),
                    ..default()
                },
                OptionRow,
                Pickable::IGNORE,
            ),
            (
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    column_gap: px(6),
                    row_gap: px(6),
                    max_width: percent(58),
                    ..default()
                },
                ChoiceRow,
                Pickable::IGNORE,
            ),
            (
                Node {
                    padding: UiRect::axes(px(12), px(4)),
                    border_radius: BorderRadius::all(px(8)),
                    max_width: percent(80),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
                Pickable::IGNORE,
                children![(text_colored("", SMALL, 500, TEXT), HintText)],
            ),
            (
                panel(),
                children![
                    tool_button(Tool::Select),
                    tool_button(Tool::Floor),
                    tool_button(Tool::Wall),
                    tool_button(Tool::Object),
                    tool_button(Tool::Rooms),
                    tool_button(Tool::Queue),
                    tool_button(Tool::Bulldoze),
                ],
            ),
        ],
    )
}

fn tool_button(tool: Tool) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        bevy::picking::hover::Hovered::default(),
        Styled::default(),
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            padding: UiRect::axes(px(14), px(4)),
            min_width: px(86),
            border_radius: BorderRadius::all(px(9)),
            ..default()
        },
        BackgroundColor(BUTTON),
        ToolButton(tool),
        children![
            (
                Text::new(tool_icon(tool)),
                font(22.0, 400),
                TextColor(TEXT),
                Pickable::IGNORE,
            ),
            (
                Text::new(format!("{} {}", tool.key_label(), tool.label())),
                font(15.0, 700),
                TextColor(TEXT),
                Pickable::IGNORE,
            ),
        ],
    )
}

/// The first sentence of `text`, cut to `max` characters with an ellipsis.
pub fn one_line(text: &str, max: usize) -> String {
    let first = text
        .split_inclusive(['.', '!', '?'])
        .next()
        .unwrap_or(text)
        .trim();
    if first.chars().count() <= max {
        first.to_owned()
    } else {
        let cut: String = first.chars().take(max.saturating_sub(1)).collect();
        format!("{}\u{2026}", cut.trim_end().trim_end_matches(','))
    }
}

/// What unlocks a locked choice, in a few words for its card: the class
/// or the research project.
pub fn choice_lock_short(
    choice: &Choice,
    data: &GameData,
    objects: Option<&ObjectUnlocks>,
    rooms: Option<&RoomUnlocks>,
) -> Option<String> {
    let lock = match choice {
        Choice::Object(id) => objects?.lock(id)?,
        Choice::Room(id) => rooms?.lock(id)?,
        _ => return None,
    };
    let projects: Vec<&str> = lock
        .projects
        .iter()
        .map(|id| data.research.name(id))
        .collect();
    Some(match (projects.first(), lock.class) {
        (Some(project), _) => format!("Research {project}"),
        (None, Some(class)) => data.profile.class_name(class),
        (None, None) => "Locked".into(),
    })
}

/// Why a choice is locked, if it is.
pub fn choice_lock(
    choice: &Choice,
    data: &GameData,
    objects: Option<&ObjectUnlocks>,
    rooms: Option<&RoomUnlocks>,
) -> Option<String> {
    let lock = match choice {
        Choice::Object(id) => objects?.lock(id)?,
        Choice::Room(id) => rooms?.lock(id)?,
        _ => return None,
    };
    Some(lock.reason(&data.research, &data.profile))
}

pub(crate) fn on_toolbar_activate(
    activate: On<Activate>,
    tools: Query<&ToolButton>,
    choices: Query<(&Choice, &Styled)>,
    options: Query<&RoomOption>,
    data: Res<GameData>,
    object_unlocks: Option<Res<ObjectUnlocks>>,
    room_unlocks: Option<Res<RoomUnlocks>>,
    mut selection: ResMut<Selection>,
    mut active: ResMut<ActiveTool>,
    mut room_tool: ResMut<RoomTool>,
    mut explain: MessageWriter<Explain>,
) {
    let entity = activate.entity;
    if let Ok(ToolButton(tool)) = tools.get(entity) {
        active.tool = *tool;
    }
    if let Ok((choice, style)) = choices.get(entity) {
        if let Some(reason) = choice_lock(
            choice,
            &data,
            object_unlocks.as_deref(),
            room_unlocks.as_deref(),
        ) {
            let name = match choice {
                Choice::Object(id) => data.object(id).map(|d| d.name.clone()),
                Choice::Room(id) => data.room_type(id).map(|d| d.name.clone()),
                _ => None,
            }
            .unwrap_or_default();
            explain.write(Explain(format!("\u{1F512} {name} is locked. {reason}.")));
            return;
        }
        if style.disabled {
            if let Choice::Object(id) = choice {
                let name = data.object(id).map_or(id.as_str(), |d| d.name.as_str());
                explain.write(Explain(format!("Not enough money for a {name}.")));
            }
            return;
        }
        match choice {
            Choice::Floor(id) => active.floor = *id,
            Choice::Wall(id) => active.wall = *id,
            Choice::Door(id) => {
                room_tool.door = *id;
                room_tool.mode = RoomMode::Door;
            }
            Choice::Object(id) => active.object = Some(id.clone()),
            Choice::Room(id) => {
                room_tool.kind = Some(id.clone());
                if room_tool.mode == RoomMode::Door {
                    room_tool.mode = RoomMode::Designate;
                }
            }
        }
    }
    if let Ok(option) = options.get(entity) {
        match *option {
            RoomOption::Mode(RoomMode::ChooseDoor) => {
                active.tool = Tool::Rooms;
                room_tool.mode = RoomMode::ChooseDoor;
                selection.entity = None;
            }
            RoomOption::Mode(mode) => room_tool.mode = mode,
            RoomOption::Bay => room_tool.bay = !room_tool.bay,
            RoomOption::Front(side) => {
                room_tool.front = side;
                room_tool.bay = true;
            }
        }
        if !matches!(option, RoomOption::Mode(_)) {
            room_tool.mode = RoomMode::Designate;
        }
    }
}

/// The hint follows the held item or the room type being designated.
pub(crate) fn update_tool_hint(
    active: Res<ActiveTool>,
    room_tool: Res<RoomTool>,
    data: Res<GameData>,
    mut hints: Query<&mut Text, With<HintText>>,
) {
    if !active.is_changed() && !room_tool.is_changed() {
        return;
    }
    let line = if active.tool == Tool::Rooms && room_tool.mode == RoomMode::ChooseDoor {
        "Choose a door type.".to_owned()
    } else if let Some(door) = active.doorway(&room_tool, &data).and_then(|id| data.wall(id)) {
        format!("{} · Click an edge to place. Drag a door to move it. Ctrl/Alt/Cmd-click to remove.", door.name)
    } else if active.tool == Tool::Rooms
        && room_tool.mode == RoomMode::Designate
        && let Some(def) = room_tool.kind.as_deref().and_then(|id| data.room_type(id))
    {
        format!(
            "{}: {}  Drag over floor to designate; from inside one to extend it; Ctrl/Alt/Cmd shrinks.",
            def.name, def.description
        )
    } else {
        tool_hint(&active)
    };
    for mut hint in &mut hints {
        if hint.0 != line {
            hint.0 = line.clone();
        }
    }
}

pub(crate) fn update_tool_buttons(
    active: Res<ActiveTool>,
    mut buttons: Query<(&ToolButton, &mut Styled)>,
) {
    for (button, mut style) in &mut buttons {
        let is = active.tool == button.0;
        if style.active != is {
            style.active = is;
        }
    }
}

fn choice_button(
    parent: &mut ChildSpawnerCommands,
    name: String,
    detail: String,
    cost: Money,
    choice: Choice,
    description: Option<String>,
) {
    parent
        .spawn((
            bevy::ui_widgets::Button,
            bevy::picking::hover::Hovered::default(),
            Styled::default(),
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(10), px(4)),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(9)),
                max_width: px(if description.is_some() { 186 } else { 200 }),
                ..default()
            },
            BackgroundColor(BUTTON),
            BorderColor::all(Color::NONE),
            choice,
        ))
        .with_children(|button| {
            button.spawn((
                Text::new(name),
                font(16.0, 700),
                TextColor(TEXT),
                Pickable::IGNORE,
            ));
            if let Some(description) = description {
                button.spawn((
                    Text::new(one_line(&description, 26)),
                    font(11.0, 500),
                    TextColor(MUTED),
                    TextLayout::justify(Justify::Center),
                    KeepColor,
                    Pickable::IGNORE,
                ));
            }
            button.spawn((
                Text::new(detail),
                font(13.5, 600),
                TextColor(MUTED),
                KeepColor,
                ChoiceCost(cost),
                Pickable::IGNORE,
            ));
            button.spawn((
                Text::new(""),
                font(12.5, 700),
                TextColor(WARN),
                Node {
                    display: Display::None,
                    ..default()
                },
                KeepColor,
                ChoiceNote,
                Pickable::IGNORE,
            ));
        });
}

pub(crate) fn option_button(parent: &mut ChildSpawnerCommands, label: &str, option: RoomOption) {
    parent.spawn(button(label, BODY, option)).insert((
        Node {
            min_height: px(40),
            min_width: px(40),
            padding: UiRect::axes(px(12), px(6)),
            border: UiRect::all(px(1)),
            ..button_node()
        },
        BorderColor::all(Color::srgba(1.0, 0.85, 0.56, 0.55)),
    ));
}

/// The choice row lists what the active tool can build, with costs. With
/// a room selected, the objects it still needs come first.
pub(crate) fn rebuild_choices(
    mut commands: Commands,
    active: Res<ActiveTool>,
    data: Res<GameData>,
    selection: Res<Selection>,
    rooms: Query<&RoomStatus>,
    row: Single<Entity, With<ChoiceRow>>,
    options: Single<Entity, With<OptionRow>>,
    room_tool: Res<RoomTool>,
    mut shown: Local<Option<(Tool, bool, BTreeSet<String>)>>,
) {
    let needed = if active.tool == Tool::Object {
        needed_tags(selection.entity.and_then(|e| rooms.get(e).ok()))
    } else {
        BTreeSet::new()
    };
    let door_palette = active.tool == Tool::Rooms && matches!(room_tool.mode, RoomMode::ChooseDoor | RoomMode::Door);
    let key = (active.tool, door_palette, needed.clone());
    if shown.as_ref() == Some(&key) {
        return;
    }
    *shown = Some(key);
    commands.entity(*row).despawn_related::<Children>();
    commands.entity(*options).despawn_related::<Children>();
    if active.tool == Tool::Rooms {
        commands.entity(*options).with_children(|outer| {
            outer.spawn((
                Node {
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    row_gap: px(6),
                    padding: UiRect::all(px(8)),
                    border_radius: BorderRadius::all(px(12)),
                    ..default()
                },
                BackgroundColor(PANEL_SOLID),
            )).with_children(|parent| {
                option_button(parent, "Designate", RoomOption::Mode(RoomMode::Designate));
                if buildtools::room_tool::doorway_wall(&data).is_some() {
                    option_button(
                        parent,
                        "🚪 Place Door",
                        RoomOption::Mode(RoomMode::ChooseDoor),
                    );
                }
                option_button(parent, "\u{2702} Shrink", RoomOption::Mode(RoomMode::Shrink));
                parent.spawn((
                    Node {
                        width: px(1),
                        height: px(24),
                        margin: UiRect::horizontal(px(4)),
                        ..default()
                    },
                    BackgroundColor(PANEL_EDGE),
                    Pickable::IGNORE,
                ));
                option_button(parent, "\u{1F3D7} Bay: floor + walls", RoomOption::Bay);
                parent.spawn(text_colored("Front", SMALL, 600, TEXT));
                for (side, label) in [
                    (Side::North, "N"),
                    (Side::East, "E"),
                    (Side::South, "S"),
                    (Side::West, "W"),
                ] {
                    option_button(parent, label, RoomOption::Front(side));
                }
            });
        });
    }
    type Entry = (String, String, Money, Choice, Option<String>);
    let choices: Vec<Entry> = match active.tool {
        Tool::Floor => data
            .floor_ids()
            .filter_map(|id| {
                let def = data.floor(id)?;
                let cost = Money::credits(def.cost);
                Some((
                    def.name.clone(),
                    format!("{} / tile", cost.whole()),
                    cost,
                    Choice::Floor(id),
                    None,
                ))
            })
            .collect(),
        Tool::Rooms if !door_palette => data
            .rooms
            .iter()
            .map(|def| {
                let cost = Money::credits(def.cost_per_tile);
                let walls = if def.enclosure == Enclosure::Enclosed {
                    " \u{00B7} walled"
                } else {
                    ""
                };
                (
                    def.name.clone(),
                    format!(
                        "{} / tile \u{00B7} {}+ tiles{walls}",
                        cost.whole(),
                        def.min_tiles
                    ),
                    Money::ZERO,
                    Choice::Room(def.id.clone()),
                    Some(def.description.clone()),
                )
            })
            .collect(),
        Tool::Wall | Tool::Rooms => data
            .wall_ids()
            .filter(|&id| !door_palette || data.wall_passable(id))
            .filter_map(|id| {
                let def = data.wall(id)?;
                let cost = Money::credits(def.cost);
                let name = if def.passable {
                    format!("\u{1F6AA} {}", def.name)
                } else {
                    def.name.clone()
                };
                Some((
                    name,
                    format!("{} / edge", cost.whole()),
                    cost,
                    if door_palette { Choice::Door(id) } else { Choice::Wall(id) },
                    None,
                ))
            })
            .collect(),
        Tool::Object => {
            // Scenery such as rubble is only ever cleared, never placed.
            let mut defs: Vec<&protocol::defs::ObjectDef> =
                data.objects.iter().filter(|def| def.buildable).collect();
            // What the selected room still needs, first.
            defs.sort_by_key(|def| !def.tags.iter().any(|tag| needed.contains(tag)));
            defs.into_iter()
            .map(|def| {
                let (w, d) = def.footprint;
                let cost = Money::credits(def.cost);
                (
                    def.name.clone(),
                    format!("{}  \u{00B7}  {w}x{d}", cost.whole()),
                    cost,
                    Choice::Object(def.id.clone()),
                    None,
                )
            })
            .collect()
        }
        Tool::Select | Tool::Queue | Tool::Bulldoze | Tool::Move(_) => Vec::new(),
    };
    commands.entity(*row).with_children(|parent| {
        for (name, detail, cost, choice, description) in choices {
            choice_button(parent, name, detail, cost, choice, description);
        }
    });
}

/// Tags the selected room still needs objects for.
fn needed_tags(selected: Option<&RoomStatus>) -> BTreeSet<String> {
    selected
        .map(|status| {
            status
                .problems
                .iter()
                .filter_map(|problem| match problem {
                    RoomProblem::MissingObjects { tag, .. } => Some(tag.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Highlights the chosen item, greys out what the wallet cannot cover,
/// locks what research or class has not unlocked, and marks what the
/// selected room still needs.
pub(crate) fn update_choice_buttons(
    active: Res<ActiveTool>,
    room_tool: Res<RoomTool>,
    data: Res<GameData>,
    wallet: Option<Res<Wallet>>,
    object_unlocks: Option<Res<ObjectUnlocks>>,
    room_unlocks: Option<Res<RoomUnlocks>>,
    selection: Res<Selection>,
    rooms: Query<(&Room, &RoomStatus)>,
    mut buttons: Query<(&Choice, &mut Styled, &mut BorderColor, &Children)>,
    mut options: Query<(&RoomOption, &mut Styled), Without<Choice>>,
    mut costs: Query<(&ChoiceCost, &mut TextColor), Without<ChoiceNote>>,
    mut notes: Query<(&mut Text, &mut TextColor, &mut Node), With<ChoiceNote>>,
) {
    let balance = wallet.map(|wallet| wallet.balance);
    let selected = selection.entity.and_then(|e| rooms.get(e).ok());
    let needed = needed_tags(selected.map(|(_, status)| status));
    for (choice, mut style, mut border, children) in &mut buttons {
        let selected_choice = match choice {
            Choice::Floor(id) => active.floor == *id,
            Choice::Wall(id) => active.wall == *id,
            Choice::Door(id) => room_tool.mode == RoomMode::Door && room_tool.door == *id,
            Choice::Object(id) => active.object.as_deref() == Some(id),
            Choice::Room(id) => room_tool.kind.as_deref() == Some(id),
        };
        let lock = choice_lock_short(
            choice,
            &data,
            object_unlocks.as_deref(),
            room_unlocks.as_deref(),
        );
        let need = match (choice, selected) {
            (Choice::Object(id), Some((room, _))) => data
                .object(id)
                .filter(|def| def.tags.iter().any(|tag| needed.contains(tag)))
                .map(|_| format!("+ Needed for {}", room.name)),
            _ => None,
        };
        let mut affordable = true;
        for child in children {
            if let Ok((cost, mut color)) = costs.get_mut(*child) {
                affordable = balance.is_none_or(|balance| balance >= cost.0);
                let wanted = match (affordable && lock.is_none(), selected_choice) {
                    (false, _) => BAD,
                    (true, true) => TEXT_DARK,
                    (true, false) => MUTED,
                };
                color.set_if_neq(TextColor(wanted));
            }
            if let Ok((mut text, mut color, mut node)) = notes.get_mut(*child) {
                let (line, tone) = match (&lock, &need) {
                    (Some(what), _) => (format!("\u{1F512} Needs {what}"), BAD),
                    (None, Some(need)) => (need.clone(), GOOD),
                    (None, None) => (String::new(), MUTED),
                };
                let display = if line.is_empty() {
                    Display::None
                } else {
                    Display::Flex
                };
                if node.display != display {
                    node.display = display;
                }
                if text.0 != line {
                    text.0 = line;
                }
                let tone = if selected_choice && lock.is_none() {
                    TEXT_DARK
                } else {
                    tone
                };
                color.set_if_neq(TextColor(tone));
            }
        }
        // Only whole objects are greyed out: floors and walls cost per tile.
        let disabled = lock.is_some() || (!affordable && matches!(choice, Choice::Object(_)));
        let next = Styled {
            active: selected_choice && !disabled,
            disabled,
        };
        if *style != next {
            *style = next;
        }
        let edge = if need.is_some() && lock.is_none() {
            GOOD
        } else {
            Color::NONE
        };
        border.set_if_neq(BorderColor::all(edge));
    }
    for (option, mut style) in &mut options {
        let on = match *option {
            RoomOption::Mode(RoomMode::ChooseDoor) => matches!(room_tool.mode, RoomMode::ChooseDoor | RoomMode::Door),
            RoomOption::Mode(mode) => room_tool.mode == mode,
            RoomOption::Bay => room_tool.bay,
            RoomOption::Front(side) => room_tool.bay && room_tool.front == side,
        };
        if style.active != on {
            style.active = on;
        }
    }
}
