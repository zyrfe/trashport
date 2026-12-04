//! The rooms list, opened from the HUD: every room with its type, whether
//! it works, quality, staff, and today's takings and profit, sortable, to
//! compare bays. A click on a row selects the room and moves the camera
//! there.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use buildtools::Selection;
use camera::FocusCamera;
use protocol::defs::GameData;
use protocol::economy::{Money, RoomLedger};
use protocol::peons::StaffRoster;
use protocol::rooms::{Room, RoomShape, RoomStats, RoomStatus};

use crate::panels::{RoomSort, RoomsListState};
use crate::style::*;

const WIDTH: f32 = 760.0;

#[derive(Component)]
pub(crate) struct RoomsListPanel;
#[derive(Component)]
pub(crate) struct RoomsTable;
#[derive(Component)]
pub(crate) struct RoomsSummary;
#[derive(Component)]
pub struct CloseRoomsList;
/// Sorts the list.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortButton(pub RoomSort);
/// One row: selects its room and looks at it.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomRow(pub Entity);

/// One room's line in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomLine {
    pub entity: Entity,
    pub name: String,
    pub kind: String,
    pub color: [u8; 3],
    pub working: bool,
    pub problems: usize,
    pub quality: u8,
    pub staff: String,
    pub takings: Money,
    pub profit: Money,
    pub customers: u32,
}

/// Sorts lines: by takings (then profit), quality or name.
pub fn sort_lines(lines: &mut [RoomLine], sort: RoomSort) {
    match sort {
        RoomSort::Takings => lines.sort_by(|a, b| {
            b.takings
                .cmp(&a.takings)
                .then(b.profit.cmp(&a.profit))
                .then(a.name.cmp(&b.name))
        }),
        RoomSort::Quality => {
            lines.sort_by(|a, b| b.quality.cmp(&a.quality).then(a.name.cmp(&b.name)))
        }
        RoomSort::Name => lines.sort_by(|a, b| a.name.cmp(&b.name)),
    }
}

pub(crate) fn rooms_list_panel() -> impl Bundle {
    (
        RoomsListPanel,
        Node {
            position_type: PositionType::Absolute,
            right: px(12),
            top: px(152),
            width: px(WIDTH),
            max_height: percent(66),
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
        GlobalZIndex(5),
        children![
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text_colored("\u{1F3EA} Rooms", TITLE + 2.0, 800, TEXT),
                    (
                        row(6.0),
                        Pickable::IGNORE,
                        children![
                            text_colored("Sort by", SMALL, 600, MUTED),
                            button("Takings", 14.5, SortButton(RoomSort::Takings)),
                            button("Quality", 14.5, SortButton(RoomSort::Quality)),
                            button("Name", 14.5, SortButton(RoomSort::Name)),
                            small_button("\u{00D7}", CloseRoomsList),
                        ],
                    ),
                ],
            ),
            (text_colored("", SMALL, 600, MUTED), RoomsSummary),
            (
                Node {
                    display: Display::Grid,
                    grid_template_columns: columns(),
                    grid_auto_rows: vec![GridTrack::min_content()],
                    flex_shrink: 0.0,
                    row_gap: px(4),
                    column_gap: px(8),
                    ..default()
                },
                RoomsTable,
                Pickable::IGNORE,
            ),
        ],
    )
}

fn columns() -> Vec<RepeatedGridTrack> {
    vec![
        GridTrack::fr(2.4),
        GridTrack::fr(1.6),
        GridTrack::fr(1.0),
        GridTrack::fr(0.8),
        GridTrack::fr(0.8),
        GridTrack::fr(1.1),
        GridTrack::fr(1.1),
    ]
}

pub(crate) fn on_rooms_list_activate(
    activate: On<Activate>,
    sorts: Query<&SortButton>,
    rows: Query<&RoomRow>,
    closes: Query<(), With<CloseRoomsList>>,
    rooms: Query<(&Room, &RoomShape)>,
    mut state: ResMut<RoomsListState>,
    mut selection: ResMut<Selection>,
    mut focus: MessageWriter<FocusCamera>,
) {
    let entity = activate.entity;
    if closes.contains(entity) {
        state.open = false;
    }
    if let Ok(SortButton(sort)) = sorts.get(entity) {
        state.sort = *sort;
    }
    if let Ok(RoomRow(room)) = rows.get(entity)
        && let Ok((info, shape)) = rooms.get(*room)
    {
        selection.entity = Some(*room);
        let b = shape.bounds;
        focus.write(FocusCamera {
            focus: Some(Vec2::new(
                (b.min_x + b.max_x + 1) as f32 * 0.5,
                (b.min_z + b.max_z + 1) as f32 * 0.5,
            )),
            level: Some(info.level),
            ..default()
        });
    }
}

pub(crate) fn show_rooms_list(
    state: Res<RoomsListState>,
    mut panels: Query<&mut Node, With<RoomsListPanel>>,
    mut sorts: Query<(&SortButton, &mut Styled)>,
) {
    for (button, mut style) in &mut sorts {
        let on = button.0 == state.sort;
        if style.active != on {
            style.active = on;
        }
    }
    if !state.is_changed() {
        return;
    }
    for mut node in &mut panels {
        node.display = if state.open {
            Display::Flex
        } else {
            Display::None
        };
    }
}

fn cell(text: String, color: Color, weight: u16, right: bool) -> impl Bundle {
    (
        Node {
            justify_content: if right {
                JustifyContent::FlexEnd
            } else {
                JustifyContent::FlexStart
            },
            align_items: AlignItems::Center,
            align_self: AlignSelf::Center,
            ..default()
        },
        Pickable::IGNORE,
        children![text_colored(text, BODY - 1.5, weight, color)],
    )
}

/// Refills the table while the list is open, at most twice a second.
pub(crate) fn update_rooms_list(
    mut commands: Commands,
    time: Res<Time<Real>>,
    state: Res<RoomsListState>,
    data: Res<GameData>,
    roster: Option<Res<StaffRoster>>,
    rooms: Query<(
        Entity,
        &Room,
        Option<&RoomStatus>,
        Option<&RoomStats>,
        Option<&RoomLedger>,
    )>,
    table: Query<Entity, With<RoomsTable>>,
    mut summaries: Query<&mut Text, With<RoomsSummary>>,
    mut shown: Local<Option<(Vec<RoomLine>, f32)>>,
) {
    if !state.open {
        *shown = None;
        return;
    }
    let now = time.elapsed_secs();
    if shown.as_ref().is_some_and(|(_, at)| now - at < 0.5) {
        return;
    }
    let default_roster = StaffRoster::default();
    let roster = roster.as_deref().unwrap_or(&default_roster);
    let mut lines: Vec<RoomLine> = rooms
        .iter()
        .map(|(entity, room, status, stats, ledger)| {
            let def = data.room_type(&room.kind);
            let today = ledger.map(|l| l.today.clone()).unwrap_or_default();
            let need = def.and_then(|d| d.staff.as_ref()).map_or(0, |s| s.count);
            let have = roster.assigned_to(room.id).count();
            RoomLine {
                entity,
                name: room.name.clone(),
                kind: def.map_or(room.kind.clone(), |d| d.name.clone()),
                color: def.map_or([200, 200, 200], |d| d.color_array()),
                working: status.is_none_or(|s| s.working),
                problems: status.map_or(0, |s| s.problems.len()),
                quality: stats.map_or(0, |s| s.quality.total),
                staff: if need == 0 {
                    "-".into()
                } else {
                    format!("{have} / {need}")
                },
                takings: today.revenue,
                profit: today.profit(),
                customers: today.customers,
            }
        })
        .collect();
    sort_lines(&mut lines, state.sort);
    if shown.as_ref().is_some_and(|(last, _)| *last == lines) {
        if let Some((_, at)) = shown.as_mut() {
            *at = now;
        }
        return;
    }
    let working = lines.iter().filter(|l| l.working).count();
    let takings: Money = lines.iter().map(|l| l.takings).sum();
    for mut text in &mut summaries {
        text.0 = format!(
            "{} room{} \u{00B7} {working} working \u{00B7} {} taken today",
            lines.len(),
            if lines.len() == 1 { "" } else { "s" },
            takings.whole()
        );
    }
    let Ok(table) = table.single() else { return };
    commands.entity(table).despawn_related::<Children>();
    commands.entity(table).with_children(|parent| {
        for (i, title) in [
            "Room", "Type", "Status", "Quality", "Staff", "Takings", "Profit",
        ]
        .into_iter()
        .enumerate()
        {
            parent.spawn(cell(title.into(), MUTED, 700, i >= 3));
        }
        if lines.is_empty() {
            parent.spawn((
                Node {
                    grid_column: GridPlacement::span(7),
                    ..default()
                },
                Pickable::IGNORE,
                children![text_colored(
                    "No rooms yet. Pick the Rooms tool and drag out a bay over some floor.",
                    SMALL,
                    500,
                    FAINT
                )],
            ));
        }
        for line in &lines {
            let [r, g, b] = line.color;
            // The name cell is the row's button.
            parent.spawn((
                bevy::ui_widgets::Button,
                bevy::picking::hover::Hovered::default(),
                Styled::default(),
                Node {
                    // Measure wrapped names within their column so the grid
                    // row grows to contain every line, including its padding.
                    display: Display::Grid,
                    grid_template_columns: vec![GridTrack::px(12.0), GridTrack::flex(1.0)],
                    min_width: px(0),
                    align_items: AlignItems::Center,
                    column_gap: px(8),
                    padding: UiRect::axes(px(6), px(3)),
                    border_radius: BorderRadius::all(px(6)),
                    ..default()
                },
                BackgroundColor(BUTTON),
                RoomRow(line.entity),
                children![
                    (
                        Node {
                            width: px(12),
                            height: px(12),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb_u8(r, g, b)),
                        Pickable::IGNORE,
                    ),
                    (
                        Node {
                            min_width: px(0),
                            ..default()
                        },
                        Text::new(line.name.clone()),
                        font(BODY - 1.5, 700),
                        TextColor(TEXT),
                        Pickable::IGNORE,
                    ),
                ],
            ));
            parent.spawn(cell(line.kind.clone(), MUTED, 600, false));
            let (status, tone) = if line.working {
                // No tick: its fallback glyph is taller than the line and
                // wraps onto a line of its own.
                ("Working".to_owned(), GOOD)
            } else {
                (
                    format!(
                        "\u{26A0} {} issue{}",
                        line.problems,
                        if line.problems == 1 { "" } else { "s" }
                    ),
                    WARN,
                )
            };
            parent.spawn(cell(status, tone, 700, false));
            parent.spawn(cell(line.quality.to_string(), TEXT, 600, true));
            parent.spawn(cell(line.staff.clone(), TEXT, 600, true));
            parent.spawn(cell(line.takings.whole(), TEXT, 700, true));
            let profit_tone = if line.profit.is_negative() {
                BAD
            } else if line.profit == Money::ZERO {
                MUTED
            } else {
                GOOD
            };
            parent.spawn(cell(
                crate::hud::signed_whole(line.profit),
                profit_tone,
                700,
                true,
            ));
        }
    });
    *shown = Some((lines, now));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, takings: i64, quality: u8) -> RoomLine {
        RoomLine {
            entity: Entity::PLACEHOLDER,
            name: name.into(),
            kind: "Diner".into(),
            color: [1, 2, 3],
            working: true,
            problems: 0,
            quality,
            staff: "-".into(),
            takings: Money::credits(takings),
            profit: Money::ZERO,
            customers: 0,
        }
    }

    #[test]
    fn sorting_compares_bays() {
        let mut lines = vec![line("B", 10, 90), line("A", 50, 20), line("C", 30, 50)];
        sort_lines(&mut lines, RoomSort::Takings);
        assert_eq!(lines[0].name, "A");
        sort_lines(&mut lines, RoomSort::Quality);
        assert_eq!(lines[0].name, "B");
        sort_lines(&mut lines, RoomSort::Name);
        assert_eq!(lines[2].name, "C");
    }
}
