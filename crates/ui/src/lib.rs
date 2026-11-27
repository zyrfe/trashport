//! The HUD and build toolbar, in Bevy's own UI.
//!
//! Top left: day, time and speed buttons. Top right: players, level and
//! connection state. Bottom: the toolbar, a row of choices for the active
//! tool, and the last refusal from the server.

use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerId;
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};
use bevy_replicon::prelude::ClientState;
use buildtools::{ActiveTool, Tool};
use camera::{FocusCamera, PointerOverUi, ViewLevel};
use net::LocalPlayer;
use protocol::build::{FloorId, WallId};
use protocol::clock::{GameClock, GameSpeed, SetSpeed};
use protocol::defs::GameData;
use protocol::feedback::CommandRejected;
use protocol::players::{MAX_PLAYERS, Player};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toast>()
            .add_systems(Startup, spawn_hud)
            .add_observer(on_activate)
            .add_systems(
                PreUpdate,
                track_pointer_over_ui.after(bevy::picking::PickingSystems::Hover),
            )
            .add_systems(
                Update,
                (
                    update_clock_text,
                    update_speed_buttons,
                    update_players,
                    update_level_text,
                    update_connection_text,
                    update_tool_buttons,
                    rebuild_choices,
                    update_choice_buttons,
                    show_rejections,
                ),
            );
    }
}

const PANEL: Color = Color::srgba(0.11, 0.10, 0.09, 0.86);
const BUTTON: Color = Color::srgb(0.22, 0.20, 0.18);
const BUTTON_HOVER: Color = Color::srgb(0.32, 0.29, 0.25);
const ACTIVE: Color = Color::srgb(0.96, 0.74, 0.22);
const TEXT: Color = Color::srgb(0.96, 0.93, 0.86);
const TEXT_DARK: Color = Color::srgb(0.12, 0.10, 0.08);
const WARN: Color = Color::srgb(1.0, 0.55, 0.35);

#[derive(Component)]
struct ClockText;
#[derive(Component)]
struct SpeedButton(GameSpeed);
#[derive(Component)]
struct PlayerList;
#[derive(Component)]
struct LevelText;
#[derive(Component)]
struct LevelButton(i8);
#[derive(Component)]
struct ConnectionText;
#[derive(Component)]
struct ToolButton(Tool);
#[derive(Component)]
struct ChoiceRow;
#[derive(Component, Clone, PartialEq)]
enum Choice {
    Floor(FloorId),
    Wall(WallId),
    Object(String),
}
#[derive(Component)]
struct ToastText;

/// The last message to flash above the toolbar.
#[derive(Resource, Default)]
struct Toast {
    text: String,
    until: f32,
}

fn text(value: impl Into<String>, size: f32) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(TEXT),
        Pickable::IGNORE,
    )
}

fn panel() -> (Node, BackgroundColor) {
    (
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: px(8),
            padding: UiRect::axes(px(12), px(6)),
            border_radius: BorderRadius::all(px(10)),
            ..default()
        },
        BackgroundColor(PANEL),
    )
}

fn button(label: impl Into<String>, marker: impl Bundle) -> impl Bundle {
    (
        Button,
        bevy::picking::hover::Hovered::default(),
        Node {
            padding: UiRect::axes(px(12), px(6)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(BUTTON),
        marker,
        children![text(label, 18.0)],
    )
}

fn spawn_hud(mut commands: Commands) {
    let top = (
        Node {
            width: percent(100),
            justify_content: JustifyContent::SpaceBetween,
            padding: UiRect::all(px(10)),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                panel(),
                children![
                    (text("Day 1  06:00", 24.0), ClockText),
                    button("||", SpeedButton(GameSpeed::Paused)),
                    button(">", SpeedButton(GameSpeed::Normal)),
                    button(">>", SpeedButton(GameSpeed::Fast)),
                    button(">>>", SpeedButton(GameSpeed::Fastest)),
                ],
            ),
            (
                panel(),
                children![
                    (text("", 18.0), ConnectionText),
                    (
                        Node {
                            column_gap: px(6),
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        PlayerList,
                        Pickable::IGNORE,
                    ),
                    (text("Level 0", 20.0), LevelText),
                    button("Down", LevelButton(-1)),
                    button("Up", LevelButton(1)),
                ],
            ),
        ],
    );
    let bottom = (
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8),
            padding: UiRect::all(px(12)),
            ..default()
        },
        Pickable::IGNORE,
        children![
            (
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(22.0),
                    ..default()
                },
                TextColor(WARN),
                TextShadow::default(),
                ToastText,
                Pickable::IGNORE,
            ),
            (
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::Center,
                    column_gap: px(6),
                    row_gap: px(6),
                    max_width: percent(80),
                    ..default()
                },
                ChoiceRow,
                Pickable::IGNORE,
            ),
            (
                panel(),
                children![
                    button("1 Select", ToolButton(Tool::Select)),
                    button("2 Floor", ToolButton(Tool::Floor)),
                    button("3 Wall", ToolButton(Tool::Wall)),
                    button("4 Objects", ToolButton(Tool::Object)),
                    button("5 Bulldoze", ToolButton(Tool::Bulldoze)),
                ],
            ),
        ],
    );
    commands.spawn((
        Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        Pickable::IGNORE,
        children![top, bottom],
    ));
}

/// World input ignores the pointer while it is over a panel or button.
fn track_pointer_over_ui(
    hover: Option<Res<HoverMap>>,
    nodes: Query<(), With<Node>>,
    mut over: ResMut<PointerOverUi>,
) {
    let value = hover
        .as_ref()
        .and_then(|map| map.get(&PointerId::Mouse))
        .is_some_and(|hits| hits.keys().any(|entity| nodes.contains(*entity)));
    over.set_if_neq(PointerOverUi(value));
}

fn on_activate(
    activate: On<Activate>,
    speeds: Query<&SpeedButton>,
    tools: Query<&ToolButton>,
    choices: Query<&Choice>,
    levels: Query<&LevelButton>,
    view: Res<ViewLevel>,
    mut active: ResMut<ActiveTool>,
    mut set_speed: MessageWriter<SetSpeed>,
    mut focus: MessageWriter<FocusCamera>,
) {
    let entity = activate.entity;
    if let Ok(SpeedButton(speed)) = speeds.get(entity) {
        set_speed.write(SetSpeed(*speed));
    }
    if let Ok(ToolButton(tool)) = tools.get(entity) {
        active.tool = *tool;
    }
    if let Ok(choice) = choices.get(entity) {
        match choice {
            Choice::Floor(id) => active.floor = *id,
            Choice::Wall(id) => active.wall = *id,
            Choice::Object(id) => active.object = Some(id.clone()),
        }
    }
    if let Ok(LevelButton(step)) = levels.get(entity) {
        let level = (view.current as i16 + *step as i16).clamp(0, view.max as i16) as u8;
        focus.write(FocusCamera {
            level: Some(level),
            ..default()
        });
    }
}

fn button_color(active: bool, hovered: bool) -> Color {
    match (active, hovered) {
        (true, _) => ACTIVE,
        (false, true) => BUTTON_HOVER,
        (false, false) => BUTTON,
    }
}

fn restyle(
    is_active: bool,
    hovered: &bevy::picking::hover::Hovered,
    mut background: Mut<BackgroundColor>,
    children: &Children,
    colors: &mut Query<&mut TextColor>,
) {
    background.set_if_neq(BackgroundColor(button_color(is_active, hovered.get())));
    for child in children {
        if let Ok(mut color) = colors.get_mut(*child) {
            color.set_if_neq(TextColor(if is_active { TEXT_DARK } else { TEXT }));
        }
    }
}

fn update_clock_text(clock: Option<Res<GameClock>>, mut texts: Query<&mut Text, With<ClockText>>) {
    let Some(clock) = clock else { return };
    if !clock.is_changed() {
        return;
    }
    let label = format!(
        "Day {}  {:02}:{:02}",
        clock.day(),
        clock.hour(),
        clock.minute()
    );
    for mut text in &mut texts {
        if text.0 != label {
            text.0 = label.clone();
        }
    }
}

fn update_speed_buttons(
    clock: Option<Res<GameClock>>,
    mut buttons: Query<(
        &SpeedButton,
        &bevy::picking::hover::Hovered,
        &mut BackgroundColor,
        &Children,
    )>,
    mut colors: Query<&mut TextColor>,
) {
    let speed = clock.map(|clock| clock.speed);
    for (button, hovered, background, children) in &mut buttons {
        restyle(
            speed == Some(button.0),
            hovered,
            background,
            children,
            &mut colors,
        );
    }
}

fn update_players(
    mut commands: Commands,
    players: Query<(Entity, &Player)>,
    changed: Query<(), Changed<Player>>,
    mut removed: RemovedComponents<Player>,
    local: Res<LocalPlayer>,
    list: Single<Entity, With<PlayerList>>,
) {
    if changed.is_empty() && removed.read().count() == 0 && !local.is_changed() {
        return;
    }
    let mut players: Vec<_> = players.iter().collect();
    players.sort_by_key(|(_, player)| player.id);
    commands.entity(*list).despawn_related::<Children>();
    commands.entity(*list).with_children(|parent| {
        parent.spawn(text(
            format!("Players {}/{}", players.len(), MAX_PLAYERS),
            18.0,
        ));
        for (entity, player) in players {
            let [r, g, b] = player.color;
            let is_local = local.entity == Some(entity);
            parent.spawn((
                Node {
                    padding: UiRect::axes(px(6), px(2)),
                    border: UiRect::all(px(if is_local { 2 } else { 0 })),
                    border_radius: BorderRadius::all(px(4)),
                    ..default()
                },
                BackgroundColor(Color::srgb_u8(r, g, b)),
                BorderColor::all(Color::WHITE),
                Pickable::IGNORE,
                children![(
                    Text::new(format!("P{}", player.id.0)),
                    TextFont {
                        font_size: FontSize::Px(16.0),
                        ..default()
                    },
                    TextColor(TEXT_DARK),
                    Pickable::IGNORE,
                )],
            ));
        }
    });
}

fn update_level_text(view: Res<ViewLevel>, mut texts: Query<&mut Text, With<LevelText>>) {
    if !view.is_changed() {
        return;
    }
    for mut text in &mut texts {
        text.0 = format!("Level {} of {}", view.current, view.max);
    }
}

fn update_connection_text(
    state: Option<Res<State<ClientState>>>,
    mut texts: Query<(&mut Text, &mut TextColor), With<ConnectionText>>,
) {
    let label = match state.as_deref().map(|s| s.get()) {
        Some(ClientState::Connecting) => "Connecting...",
        Some(ClientState::Disconnected) => "Disconnected",
        _ => "",
    };
    for (mut text, mut color) in &mut texts {
        if text.0 != label {
            text.0 = label.into();
            color.0 = WARN;
        }
    }
}

fn update_tool_buttons(
    active: Res<ActiveTool>,
    mut buttons: Query<(
        &ToolButton,
        &bevy::picking::hover::Hovered,
        &mut BackgroundColor,
        &Children,
    )>,
    mut colors: Query<&mut TextColor>,
) {
    for (button, hovered, background, children) in &mut buttons {
        restyle(
            active.tool == button.0,
            hovered,
            background,
            children,
            &mut colors,
        );
    }
}

/// The choice row lists what the active tool can build.
fn rebuild_choices(
    mut commands: Commands,
    active: Res<ActiveTool>,
    data: Res<GameData>,
    row: Single<Entity, With<ChoiceRow>>,
    mut shown: Local<Option<Tool>>,
) {
    if *shown == Some(active.tool) {
        return;
    }
    *shown = Some(active.tool);
    commands.entity(*row).despawn_related::<Children>();
    let choices: Vec<(String, Choice)> = match active.tool {
        Tool::Floor => data
            .floor_ids()
            .filter_map(|id| Some((data.floor(id)?.name.clone(), Choice::Floor(id))))
            .collect(),
        Tool::Wall => data
            .wall_ids()
            .filter_map(|id| Some((data.wall(id)?.name.clone(), Choice::Wall(id))))
            .collect(),
        Tool::Object => data
            .objects
            .iter()
            .map(|def| {
                let (w, d) = def.footprint;
                (
                    format!("{} {w}x{d}", def.name),
                    Choice::Object(def.id.clone()),
                )
            })
            .collect(),
        Tool::Select | Tool::Bulldoze => Vec::new(),
    };
    let hint = match active.tool {
        Tool::Floor => "Drag to lay floor. Hold Ctrl/Alt/Cmd to remove.",
        Tool::Wall => "Drag along grid lines. Hold Ctrl/Alt/Cmd to remove.",
        Tool::Object => "Click to place. R rotates.",
        Tool::Bulldoze => "Click an object to remove it, or drag to remove floor.",
        Tool::Select => "WASD pan, Q/E orbit, wheel zoom, PgUp/PgDn level, V low walls.",
    };
    commands.entity(*row).with_children(|parent| {
        for (label, choice) in choices {
            parent.spawn(button(label, choice));
        }
        parent.spawn((panel(), Pickable::IGNORE, children![text(hint, 16.0)]));
    });
}

fn update_choice_buttons(
    active: Res<ActiveTool>,
    mut buttons: Query<(
        &Choice,
        &bevy::picking::hover::Hovered,
        &mut BackgroundColor,
        &Children,
    )>,
    mut colors: Query<&mut TextColor>,
) {
    for (choice, hovered, background, children) in &mut buttons {
        let selected = match choice {
            Choice::Floor(id) => active.floor == *id,
            Choice::Wall(id) => active.wall == *id,
            Choice::Object(id) => active.object.as_deref() == Some(id),
        };
        restyle(selected, hovered, background, children, &mut colors);
    }
}

fn show_rejections(
    time: Res<Time<Real>>,
    mut rejections: MessageReader<CommandRejected>,
    mut toast: ResMut<Toast>,
    mut texts: Query<&mut Text, With<ToastText>>,
) {
    let now = time.elapsed_secs();
    if let Some(rejection) = rejections.read().last() {
        toast.text = format!("Can't do that: {}", rejection.reason);
        toast.until = now + 3.0;
    }
    let label = if now < toast.until {
        toast.text.as_str()
    } else {
        ""
    };
    for mut text in &mut texts {
        if text.0 != label {
            text.0 = label.into();
        }
    }
}
