//! Refusals from the server, shown briefly next to the cursor (or above the
//! toolbar when the cursor is outside the window), rising and fading.
//! Explanations from the interface itself (why a locked item cannot be
//! chosen) appear the same way, in amber.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use protocol::feedback::CommandRejected;

use crate::style::*;

/// Something the interface explains next to the cursor, such as why a
/// locked item cannot be chosen.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct Explain(pub String);

/// How long a notice stays up, in seconds.
pub const NOTICE_SECONDS: f32 = 3.0;

#[derive(Component)]
pub(crate) struct Notice {
    born: f32,
    anchor: Vec2,
    text: Entity,
}

/// The newest refusal, for tests and tools.
#[derive(Resource, Default, Debug)]
pub struct LastNotice(pub Option<String>);

pub(crate) fn show_rejections(
    mut commands: Commands,
    ui_scale: Res<UiScale>,
    time: Res<Time<Real>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    mut rejections: MessageReader<CommandRejected>,
    mut explanations: MessageReader<Explain>,
    old: Query<Entity, With<Notice>>,
    mut last: ResMut<LastNotice>,
) {
    let refused = rejections.read().last().map(|r| (format!("\u{26D4} {}", r.reason), true));
    let explained = explanations.read().last().map(|e| (e.0.clone(), false));
    let Some((line, is_refusal)) = refused.or(explained) else {
        return;
    };
    last.0 = Some(line.trim_start_matches("\u{26D4} ").to_owned());
    // One at a time: a new refusal replaces the last.
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let scale = ui_scale.0.max(0.01);
    let (anchor, size) = match window.as_deref() {
        Some(window) => {
            let size = window.size() / scale;
            (
                window
                    .cursor_position()
                    .map(|cursor| cursor / scale + Vec2::new(18.0, -12.0))
                    .unwrap_or(Vec2::new(size.x * 0.5 - 160.0, size.y - 190.0)),
                size,
            )
        }
        None => (Vec2::new(400.0, 400.0), Vec2::new(1600.0, 900.0)),
    };
    // Keep it on screen.
    let anchor = Vec2::new(
        anchor.x.min(size.x - 380.0).max(8.0),
        anchor.y.clamp(70.0, size.y - 60.0),
    );
    let text = commands
        .spawn((
            Text::new(line),
            font(17.0, 700),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ))
        .id();
    let background = if is_refusal {
        Color::srgba(0.55, 0.10, 0.08, 0.94)
    } else {
        Color::srgba(0.45, 0.30, 0.05, 0.94)
    };
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(anchor.x),
                top: px(anchor.y),
                max_width: px(420),
                padding: UiRect::axes(px(12), px(6)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(9)),
                ..default()
            },
            BackgroundColor(background),
            BorderColor::all(Color::srgba(1.0, 0.7, 0.6, 0.9)),
            GlobalZIndex(20),
            Pickable::IGNORE,
            Notice {
                born: time.elapsed_secs(),
                anchor,
                text,
            },
        ))
        .add_child(text);
}

pub(crate) fn fade_notices(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut notices: Query<(
        Entity,
        &Notice,
        &mut Node,
        &mut BackgroundColor,
        &mut BorderColor,
    )>,
    mut texts: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs();
    for (entity, notice, mut node, mut background, mut border) in &mut notices {
        let age = now - notice.born;
        if age > NOTICE_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        let alpha = ((NOTICE_SECONDS - age) / 0.8).clamp(0.0, 1.0);
        node.top = px(notice.anchor.y - age * 10.0);
        background.0.set_alpha(0.94 * alpha);
        border.set_all(Color::srgba(1.0, 0.7, 0.6, 0.9 * alpha));
        if let Ok(mut color) = texts.get_mut(notice.text) {
            color.0.set_alpha(alpha);
        }
    }
}

/// How long an alert banner stays up, in seconds.
pub const ALERT_SECONDS: f32 = 7.0;

/// The newest alert, for tests and tools.
#[derive(Resource, Default, Debug)]
pub struct LastAlert(pub Option<String>);

/// What the alerts have already reported.
#[derive(Resource, Default, Debug)]
pub(crate) struct AlertMemory {
    nests: Option<u32>,
    broken: Option<u32>,
    unpaid: Option<bool>,
}

#[derive(Component)]
pub(crate) struct AlertBanner {
    born: f32,
    text: Entity,
}

/// Raises a banner at the top of the screen when something new goes wrong:
/// the first pest nest is found, more nests are found, something breaks,
/// staff go unpaid. Values a client sees on joining are taken as known.
pub(crate) fn raise_alerts(
    mut commands: Commands,
    time: Res<Time<Real>>,
    pests: Option<Res<protocol::pests::PestReport>>,
    wear: Option<Res<protocol::wear::WearReport>>,
    roster: Option<Res<protocol::peons::StaffRoster>>,
    data: Res<protocol::defs::GameData>,
    mut memory: ResMut<AlertMemory>,
    mut last: ResMut<LastAlert>,
    old: Query<Entity, With<AlertBanner>>,
) {
    let mut message: Option<(String, Color)> = None;
    if let Some(pests) = &pests {
        let seen = memory.nests.replace(pests.discovered);
        if let Some(before) = seen
            && pests.discovered > before
        {
            let name = data.pests.first().map_or("pests".to_owned(), |p| {
                let name = p.name.to_lowercase();
                if name.ends_with('s') {
                    name
                } else {
                    format!("{name}s")
                }
            });
            let line = if before == 0 {
                format!("\u{1F400} Pests! A nest of {name} has been found. Clean up and hire a janitor to clear it.")
            } else {
                format!("\u{1F400} Another nest of {name} has been found.")
            };
            message = Some((line, Color::srgba(0.45, 0.16, 0.06, 0.95)));
        }
    }
    if let Some(wear) = &wear {
        let seen = memory.broken.replace(wear.broken);
        if let Some(before) = seen
            && wear.broken > before
            && message.is_none()
        {
            message = Some((
                "\u{1F527} Something broke down. A technician can fix it.".into(),
                Color::srgba(0.42, 0.3, 0.06, 0.95),
            ));
        }
    }
    if let Some(roster) = &roster {
        let seen = memory.unpaid.replace(roster.unpaid);
        if seen == Some(false) && roster.unpaid {
            message = Some((
                "\u{1F624} Payday failed: staff are unpaid and have stopped working.".into(),
                Color::srgba(0.55, 0.1, 0.08, 0.95),
            ));
        }
    }
    let Some((line, background)) = message else {
        return;
    };
    last.0 = Some(line.clone());
    for entity in &old {
        commands.entity(entity).despawn();
    }
    let text = commands
        .spawn((
            Text::new(line),
            font(18.0, 700),
            TextColor(Color::WHITE),
            Pickable::IGNORE,
        ))
        .id();
    let banner = commands
        .spawn((
            Node {
                padding: UiRect::axes(px(16), px(8)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(10)),
                max_width: px(760),
                ..default()
            },
            BackgroundColor(background),
            BorderColor::all(Color::srgba(1.0, 0.85, 0.6, 0.8)),
            Pickable::IGNORE,
        ))
        .add_child(text)
        .id();
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(80),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(18),
            Pickable::IGNORE,
            AlertBanner {
                born: time.elapsed_secs(),
                text,
            },
        ))
        .add_child(banner);
}

pub(crate) fn fade_alerts(
    mut commands: Commands,
    time: Res<Time<Real>>,
    alerts: Query<(Entity, &AlertBanner, &Children)>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut texts: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs();
    for (entity, alert, children) in &alerts {
        let age = now - alert.born;
        if age > ALERT_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        let alpha = ((ALERT_SECONDS - age) / 1.0).clamp(0.0, 1.0);
        for child in children {
            if let Ok(mut background) = backgrounds.get_mut(*child) {
                background.0.set_alpha(0.95 * alpha);
            }
        }
        if let Ok(mut color) = texts.get_mut(alert.text) {
            color.0.set_alpha(alpha);
        }
    }
}

#[derive(Component)]
pub(crate) struct OverlayLegend;
#[derive(Component)]
pub(crate) struct OverlayLegendTitle;

/// The key to the tile field overlay, bottom left, shown while it is on.
pub(crate) fn overlay_legend() -> impl Bundle {
    let swatch = |color: Color, label: &'static str| {
        (
            row(5.0),
            Pickable::IGNORE,
            children![
                (
                    Node {
                        width: px(16),
                        height: px(12),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(color),
                    Pickable::IGNORE,
                ),
                text_colored(label, SMALL, 600, TEXT),
            ],
        )
    };
    (
        OverlayLegend,
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
            bottom: px(130),
            flex_direction: FlexDirection::Column,
            row_gap: px(5),
            padding: UiRect::all(px(12)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(12)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL),
        BorderColor::all(PANEL_EDGE),
        GlobalZIndex(3),
        Pickable::IGNORE,
        children![
            (
                text_colored("\u{1F321} Cleanliness overlay", BODY, 800, TEXT),
                OverlayLegendTitle
            ),
            text_colored("Grime plus litter, this level. O to hide.", SMALL - 1.0, 500, MUTED),
            swatch(Color::srgb(0.1, 0.6, 0.2), "Clean"),
            swatch(Color::srgb(0.95, 0.75, 0.1), "Dirty"),
            swatch(Color::srgb(0.9, 0.1, 0.05), "Filthy or littered"),
        ],
    )
}

pub(crate) fn show_overlay_legend(
    overlay: Res<view::surface::TileOverlay>,
    mut legends: Query<&mut Node, With<OverlayLegend>>,
    mut titles: Query<&mut Text, With<OverlayLegendTitle>>,
) {
    if !overlay.is_changed() {
        return;
    }
    for mut node in &mut legends {
        node.display = if overlay.channel.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Some(channel) = overlay.channel {
        for mut title in &mut titles {
            title.0 = format!("\u{1F321} {} overlay", channel.label());
        }
    }
}

/// The label beside the cursor while building: why the ghost is red, the
/// size and cost of a room being dragged out (with what a bay's floor and
/// walls add), its warnings, and for an object, the room it would stand in
/// and whether it counts there.
#[derive(Component, Default)]
pub(crate) struct CursorLabel {
    shown: Vec<(String, Color)>,
}

pub(crate) fn cursor_label() -> impl Bundle {
    (
        CursorLabel::default(),
        Node {
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            padding: UiRect::axes(px(10), px(5)),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(8)),
            max_width: px(420),
            display: Display::None,
            ..default()
        },
        BackgroundColor(Color::srgba(0.07, 0.08, 0.1, 0.92)),
        BorderColor::all(PANEL_EDGE),
        GlobalZIndex(19),
        Pickable::IGNORE,
    )
}

/// The lines of the cursor label, and whether something is refused.
pub fn cursor_lines(
    active: &buildtools::ActiveTool,
    preview: &buildtools::Preview,
    rooms: &buildtools::RoomPreview,
    room_name: &dyn Fn(protocol::rooms::RoomId) -> Option<String>,
    balance: Option<protocol::economy::Money>,
) -> (Vec<(String, Color)>, bool) {
    let mut lines = Vec::new();
    let mut refused = false;
    match active.tool {
        buildtools::Tool::Select => {}
        buildtools::Tool::Rooms => {
            let Some(rect) = rooms.rect.filter(|_| rooms.dragging || rooms.error.is_some())
            else {
                return (lines, false);
            };
            if rooms.action.is_none() {
                return (lines, false);
            }
            let size = format!("{} \u{00D7} {}", rect.width(), rect.depth());
            let head = match &rooms.action {
                Some(buildtools::RoomAction::Shrink { .. }) => format!(
                    "Shrink {} \u{00B7} {} tile{} out",
                    rooms.label,
                    rooms.changed,
                    if rooms.changed == 1 { "" } else { "s" }
                ),
                Some(buildtools::RoomAction::Extend { .. }) => format!(
                    "Extend {} \u{00B7} +{} tile{}",
                    rooms.label,
                    rooms.changed,
                    if rooms.changed == 1 { "" } else { "s" }
                ),
                Some(buildtools::RoomAction::Bay { .. }) => {
                    format!("{} bay \u{00B7} {size} \u{00B7} {} tiles", rooms.label, rooms.changed)
                }
                _ => format!("{} \u{00B7} {size} \u{00B7} {} tiles", rooms.label, rooms.changed),
            };
            lines.push((head, TEXT));
            if rooms.cost > 0 || !rooms.parts.is_empty() {
                let mut cost = format!(
                    "Cost {}",
                    protocol::economy::Money::credits(rooms.cost).whole()
                );
                if !rooms.parts.is_empty() {
                    let parts: Vec<String> = rooms
                        .parts
                        .iter()
                        .map(|(name, credits)| format!("{name} {credits}"))
                        .collect();
                    cost = format!("{cost}  =  {}", parts.join(" + "));
                }
                let afford = balance
                    .is_none_or(|b| b >= protocol::economy::Money::credits(rooms.cost));
                lines.push((cost, if afford { ACTIVE } else { BAD }));
                if !afford {
                    lines.push(("Not enough money".into(), BAD));
                }
            }
            for warning in &rooms.warnings {
                lines.push((format!("\u{26A0} {warning}"), WARN));
            }
            if let Some(error) = &rooms.error {
                lines.push((format!("\u{26D4} {error}"), BAD));
                refused = true;
            }
        }
        _ => {
            if let Some(Err(rejection)) = &preview.result {
                lines.push((format!("\u{26D4} {rejection}"), BAD));
                refused = true;
            }
            if let Some(note) = &preview.room
                && let Some(name) = room_name(note.room)
            {
                if note.inside {
                    lines.push((format!("\u{2714} Counts for {name}"), GOOD));
                } else {
                    lines.push((
                        format!("\u{26A0} Only partly in {name}: it will not count"),
                        WARN,
                    ));
                }
            }
        }
    }
    (lines, refused)
}

/// Keeps the cursor label beside the cursor.
pub(crate) fn show_cursor_label(
    mut commands: Commands,
    preview: Res<buildtools::Preview>,
    room_preview: Res<buildtools::RoomPreview>,
    active: Res<buildtools::ActiveTool>,
    cursor: Res<camera::CursorOnPlane>,
    over_ui: Res<camera::PointerOverUi>,
    ui_scale: Res<UiScale>,
    wallet: Option<Res<protocol::economy::Wallet>>,
    rooms: Query<&protocol::rooms::Room>,
    cameras: Query<(&Camera, &GlobalTransform), With<camera::OrbitCamera>>,
    mut labels: Query<(Entity, &mut CursorLabel, &mut Node, &mut BorderColor)>,
) {
    let name = |id: protocol::rooms::RoomId| {
        rooms.iter().find(|r| r.id == id).map(|r| r.name.clone())
    };
    let (lines, refused) = cursor_lines(
        &active,
        &preview,
        &room_preview,
        &name,
        wallet.map(|w| w.balance),
    );
    let screen = cursor.point.and_then(|point| {
        let (camera, transform) = cameras.iter().next()?;
        camera.world_to_viewport(transform, point).ok()
    });
    for (entity, mut label, mut node, mut border) in &mut labels {
        let (Some(screen), false, false) = (screen, over_ui.0, lines.is_empty()) else {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        let at = screen / ui_scale.0.max(0.01) + Vec2::new(22.0, 14.0);
        node.display = Display::Flex;
        node.left = px(at.x);
        node.top = px(at.y);
        border.set_if_neq(BorderColor::all(if refused {
            Color::srgba(1.0, 0.5, 0.4, 0.9)
        } else {
            PANEL_EDGE
        }));
        if label.shown != lines {
            label.shown = lines.clone();
            commands.entity(entity).despawn_related::<Children>();
            commands.entity(entity).with_children(|parent| {
                for (i, (line, color)) in lines.iter().enumerate() {
                    parent.spawn(text_colored(
                        line.clone(),
                        if i == 0 { 15.5 } else { 14.0 },
                        if i == 0 { 800 } else { 650 },
                        *color,
                    ));
                }
            });
        }
    }
}
