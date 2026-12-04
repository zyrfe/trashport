//! The room inspector, shown when a room is selected (a click on its floor
//! with the Select or Rooms tool): its name with a rename box, its type
//! with a way to change it, the checklist as ticked and unticked lines in
//! the server's wording, entrances, statistics, the quality breakdown as a
//! small bar chart, the staff assigned with buttons to assign or take them
//! off, today's takings and costs, and undesignating with an inline
//! confirmation.
//!
//! The layout is built once per selection. Texts are refreshed in place;
//! the checklist, quality bars, staff rows and type list are rebuilt only
//! when what they show changes.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use buildtools::Selection;
use protocol::defs::GameData;
use protocol::economy::{Money, RoomLedger, Wallet};
use protocol::jobs::StaffRole;
use protocol::peons::{StaffCommand, StaffId, StaffRoster};
use protocol::research::RoomUnlocks;
use protocol::rooms::{
    Enclosure, Room, RoomCommand, RoomEntrances, RoomId, RoomProblem, RoomShape, RoomStats,
    RoomStatus, RoomTypeDef,
};

use crate::inspector::{InspectorPanel, PanelShape};
use crate::panels::{EntryTarget, InlineConfirm, TextEntry};
use crate::style::*;

/// Width of the inspector's content, in logical pixels.
const INNER: f32 = 406.0;

/// A text in the room panel refreshed every frame.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoomText {
    Name,
    Kind,
    Status,
    Entrances,
    Area,
    Places,
    Capacity,
    Quality,
    Takings,
    Costs,
    Profit,
    Customers,
    StaffHint,
    DeleteQuestion,
}

/// Containers rebuilt when their content changes.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoomList {
    Checklist,
    QualityBars,
    Staff,
    Types,
}

#[derive(Component)]
pub struct RenameButton;
#[derive(Component)]
pub struct ChangeTypeButton;
/// Changes the selected room to this type.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct SetTypeButton(pub String);
/// Assigns a staff member to the selected room.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignButton(pub StaffId);
/// Takes a staff member off the selected room.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnassignButton(pub StaffId);
#[derive(Component)]
pub struct DeleteRoomButton;
#[derive(Component)]
pub struct DeleteRoomConfirm;
#[derive(Component)]
pub struct DeleteRoomYes;
#[derive(Component)]
pub struct DeleteRoomNo;
#[derive(Component)]
pub(crate) struct TypeListBox;

fn text_field(field: RoomText, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(""),
        font(size, weight),
        TextColor(color),
        crate::inspector::FieldBase(color),
        field,
        Pickable::IGNORE,
    )
}

fn label_row(label: &str, field: RoomText) -> impl Bundle {
    (
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Baseline,
            column_gap: px(10),
            ..default()
        },
        Pickable::IGNORE,
        children![
            text_colored(label, BODY - 1.0, 500, MUTED),
            text_field(field, BODY - 1.0, 700, TEXT),
        ],
    )
}

fn section(title: &str) -> impl Bundle {
    (
        Node {
            margin: UiRect::top(px(4)),
            ..default()
        },
        Pickable::IGNORE,
        children![text_colored(title.to_uppercase(), 12.5, 800, MUTED)],
    )
}

fn inset() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        padding: UiRect::all(px(10)),
        border_radius: BorderRadius::all(px(10)),
        ..default()
    }
}

/// Spawns the room panel's layout into the inspector.
pub(crate) fn spawn_layout(parent: &mut ChildSpawnerCommands) {
    parent.spawn((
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
                    (
                        row(6.0),
                        Pickable::IGNORE,
                        children![
                            text_field(RoomText::Name, TITLE, 800, TEXT),
                            button("Rename", 13.0, RenameButton),
                        ],
                    ),
                    text_field(RoomText::Kind, SMALL, 600, MUTED),
                ],
            ),
            small_button("\u{00D7}", crate::inspector::CloseInspector),
        ],
    ));
    parent.spawn(text_field(RoomText::Status, BODY, 800, GOOD));
    parent.spawn((row(8.0), Pickable::IGNORE)).with_children(|actions| {
        crate::toolbar::option_button(actions, "🚪 Place Door",
            crate::toolbar::RoomOption::Mode(buildtools::RoomMode::ChooseDoor));
        actions.spawn(button("Change type", 14.5, ChangeTypeButton));
    });
    parent.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            display: Display::None,
            ..default()
        },
        TypeListBox,
        RoomList::Types,
        Pickable::IGNORE,
    ));
    parent.spawn(section("Checklist"));
    parent.spawn((inset(), BackgroundColor(INSET), RoomList::Checklist, Pickable::IGNORE));
    parent.spawn(section("Statistics"));
    parent.spawn((
        inset(),
        BackgroundColor(INSET),
        Pickable::IGNORE,
        children![
            label_row("Area", RoomText::Area),
            label_row("Seats and service", RoomText::Places),
            label_row("Serves at once", RoomText::Capacity),
            label_row("Entrances", RoomText::Entrances),
        ],
    ));
    parent.spawn(section("Quality"));
    parent.spawn((
        inset(),
        BackgroundColor(INSET),
        Pickable::IGNORE,
        children![
            label_row("Quality", RoomText::Quality),
            (column(3.0), RoomList::QualityBars, Pickable::IGNORE),
        ],
    ));
    parent.spawn(section("Staff"));
    parent.spawn((
        inset(),
        BackgroundColor(INSET),
        Pickable::IGNORE,
        children![
            text_field(RoomText::StaffHint, SMALL, 600, MUTED),
            (column(4.0), RoomList::Staff, Pickable::IGNORE),
        ],
    ));
    parent.spawn(section("Today"));
    parent.spawn((
        inset(),
        BackgroundColor(INSET),
        Pickable::IGNORE,
        children![
            label_row("Takings", RoomText::Takings),
            label_row("Costs", RoomText::Costs),
            label_row("Profit", RoomText::Profit),
            label_row("Customers", RoomText::Customers),
        ],
    ));
    parent.spawn((
        column(6.0),
        Pickable::IGNORE,
        children![
            divider(),
            button("\u{1F5D1} Undesignate room", 15.0, DeleteRoomButton),
            (
                DeleteRoomConfirm,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    padding: UiRect::all(px(8)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.6, 0.12, 0.08, 0.5)),
                Pickable::IGNORE,
                children![
                    text_field(RoomText::DeleteQuestion, 15.0, 700, TEXT),
                    (
                        row(8.0),
                        Pickable::IGNORE,
                        children![
                            button("Yes, undesignate", 15.0, DeleteRoomYes),
                            button("Keep it", 15.0, DeleteRoomNo),
                        ],
                    ),
                ],
            ),
        ],
    ));
}

/// The checklist: every rule of the room's type, ticked when met, with the
/// server's own wording for what is wrong. Problems the client has no rule
/// for (a type it does not know, anything new) are listed unticked too.
/// The rooms a room is linked to through a back kitchen, by name, for the
/// checklist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KitchenLinks {
    /// The kitchen next door that cooks for this room, and whether it works.
    pub kitchen: Option<(String, bool)>,
    /// For a kitchen: the rooms next door it cooks for.
    pub cooks_for: Vec<String>,
    /// For a kitchen: the names of the room types it is a kitchen for.
    pub cooks_for_kinds: Vec<String>,
}

pub fn checklist(
    def: Option<&RoomTypeDef>,
    stats: &RoomStats,
    status: &RoomStatus,
    links: &KitchenLinks,
) -> Vec<(bool, String)> {
    let mut lines = Vec::new();
    let mut used = vec![false; status.problems.len()];
    let mut take = |pick: &dyn Fn(&RoomProblem) -> bool| -> Vec<String> {
        let mut found = Vec::new();
        for (i, problem) in status.problems.iter().enumerate() {
            if !used[i] && pick(problem) {
                used[i] = true;
                found.push(problem.message());
            }
        }
        found
    };
    let rule = |lines: &mut Vec<(bool, String)>, problems: Vec<String>, met: String| {
        if problems.is_empty() {
            lines.push((true, met));
        } else {
            lines.extend(problems.into_iter().map(|p| (false, p)));
        }
    };
    if let Some(def) = def {
        let small = take(&|p| matches!(p, RoomProblem::TooSmall { .. }));
        rule(
            &mut lines,
            small,
            format!("At least {} tiles ({} here)", def.min_tiles, stats.area),
        );
        if def.min_width > 1 {
            let narrow = take(&|p| matches!(p, RoomProblem::TooNarrow { .. }));
            rule(
                &mut lines,
                narrow,
                format!("A {} by {} space", def.min_width, def.min_width),
            );
        }
        for need in &def.required {
            let mut missing =
                take(&|p| matches!(p, RoomProblem::MissingObjects { tag, .. } if *tag == need.tag));
            let have = stats.count(&need.tag);
            let what = if need.count == 1 {
                need.label()
            } else {
                format!("{} {}", need.count, need.plural())
            };
            let mut met = format!("{} ({have} here)", capitalise(&what));
            if need.from_kitchen {
                missing.extend(take(&|p| matches!(p, RoomProblem::KitchenNotWorking)));
                match &links.kitchen {
                    Some((name, true)) => met = format!("Cooking done in {name} next door"),
                    Some(_) => {}
                    None => {
                        for line in &mut missing {
                            line.push_str(", or a kitchen next door");
                        }
                    }
                }
            }
            rule(&mut lines, missing, met);
        }
        if def.is_kitchen() {
            if links.cooks_for.is_empty() {
                let kinds = if links.cooks_for_kinds.is_empty() {
                    def.kitchen_for.iter().map(|k| k.replace('_', " ")).collect()
                } else {
                    links.cooks_for_kinds.clone()
                };
                lines.push((
                    false,
                    format!("Nothing to cook for: build it next to a {}", kinds.join(" or ")),
                ));
            } else {
                lines.push((true, format!("Cooks for {} next door", links.cooks_for.join(", "))));
            }
        }
        if def.enclosure == Enclosure::Enclosed {
            let walls = take(&|p| {
                matches!(
                    p,
                    RoomProblem::NeedsWall { .. } | RoomProblem::EntranceTooWide { .. }
                )
            });
            rule(&mut lines, walls, "Walled in, with a doorway".into());
        }
        let entrance = take(&|p| matches!(p, RoomProblem::NoEntrance));
        rule(&mut lines, entrance, "A way in".into());
        if let Some(staff) = &def.staff {
            let no_staff = take(&|p| matches!(p, RoomProblem::NoStaff { .. }));
            let role = staff.role.replace('_', " ");
            let need = stats.staff_needed.max(staff.count);
            let met = if need == 1 {
                format!("A {role} assigned")
            } else {
                format!("{need} {role}s assigned")
            };
            let met = match &links.kitchen {
                Some((name, true)) if stats.staff < need => {
                    format!("{}s in {name} next door", capitalise(&role))
                }
                _ => met,
            };
            rule(&mut lines, no_staff, met);
        }
    }
    for (i, problem) in status.problems.iter().enumerate() {
        if !used[i] {
            lines.push((false, problem.message()));
        }
    }
    lines
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The quality terms, in the order the chart shows them.
pub fn quality_terms(stats: &RoomStats) -> [(&'static str, i16); 5] {
    let q = stats.quality;
    [
        ("Base", q.base),
        ("Furnishing", q.furnishing),
        ("Space", q.space),
        ("Cleanliness", q.cleanliness),
        ("Research", q.research),
    ]
}

/// The staff role a room type needs, if any.
pub fn needed_role(def: Option<&RoomTypeDef>) -> Option<StaffRole> {
    def?.staff
        .as_ref()
        .and_then(|staff| StaffRole::from_id(&staff.role))
}

type RoomData<'a> = (
    &'a Room,
    &'a RoomShape,
    Option<&'a RoomStatus>,
    Option<&'a RoomStats>,
    Option<&'a RoomEntrances>,
    Option<&'a RoomLedger>,
);

/// What the rebuilt parts of the panel last showed.
#[derive(Default, PartialEq)]
pub(crate) struct ShownLists {
    room: Option<Entity>,
    checklist: Vec<(bool, String)>,
    quality: Vec<(&'static str, i16)>,
    staff: Vec<(StaffId, String, bool)>,
    types: Vec<(String, String, bool)>,
}

/// Refreshes every text of the room panel and rebuilds its lists when what
/// they show changes.
pub(crate) fn refresh_room_panel(
    mut commands: Commands,
    panel: Single<&InspectorPanel>,
    data: Res<GameData>,
    roster: Option<Res<StaffRoster>>,
    unlocks: Option<Res<RoomUnlocks>>,
    wallet: Option<Res<Wallet>>,
    entry: Res<TextEntry>,
    confirm: Res<InlineConfirm>,
    rooms: Query<RoomData>,
    all_rooms: Query<&Room>,
    mut texts: Query<(&RoomText, &crate::inspector::FieldBase, &mut Text, &mut TextColor)>,
    lists: Query<(Entity, &RoomList)>,
    mut boxes: Query<&mut Node, With<TypeListBox>>,
    mut confirms: Query<&mut Node, (With<DeleteRoomConfirm>, Without<TypeListBox>)>,
    mut shown: Local<ShownLists>,
) {
    let PanelShape::Room { entity } = panel.shape else {
        if shown.room.is_some() {
            *shown = ShownLists::default();
        }
        return;
    };
    let Ok((room, shape, status, stats, entrances, ledger)) = rooms.get(entity) else {
        return;
    };
    if shown.room != Some(entity) {
        *shown = ShownLists {
            room: Some(entity),
            ..default()
        };
    }
    let default_status = RoomStatus::default();
    let status = status.unwrap_or(&default_status);
    let default_stats = RoomStats::default();
    let stats = stats.unwrap_or(&default_stats);
    let def = data.room_type(&room.kind);
    // A back kitchen next door, or the rooms a kitchen cooks for.
    let links = KitchenLinks {
        kitchen: stats.kitchen.and_then(|kitchen| {
            rooms
                .iter()
                .find(|(other, ..)| other.id == kitchen)
                .map(|(other, _, status, ..)| {
                    (other.name.clone(), status.is_some_and(|s| s.working))
                })
        }),
        cooks_for: if def.is_some_and(|d| d.is_kitchen()) {
            let mut names: Vec<(RoomId, String)> = rooms
                .iter()
                .filter(|(_, _, _, other, ..)| other.is_some_and(|o| o.kitchen == Some(room.id)))
                .map(|(other, ..)| (other.id, other.name.clone()))
                .collect();
            names.sort();
            names.into_iter().map(|(_, name)| name).collect()
        } else {
            Vec::new()
        },
        cooks_for_kinds: def.map_or_else(Vec::new, |d| {
            d.kitchen_for
                .iter()
                .map(|k| data.room_type(k).map_or_else(|| k.clone(), |t| t.name.clone()))
                .collect()
        }),
    };
    // A diner whose cooks work in the kitchen next door wants a clerk on
    // its counter instead.
    let front_of_house = links.kitchen.is_some() && needed_role(def) == Some(StaffRole::Cook);
    let role = if front_of_house {
        Some(StaffRole::Clerk)
    } else {
        needed_role(def)
    };
    let default_roster = StaffRoster::default();
    let roster = roster.as_deref().unwrap_or(&default_roster);
    let today = ledger.map(|l| l.today.clone()).unwrap_or_default();
    let renaming = entry.target == Some(EntryTarget::RenameRoom(room.id));
    for mut node in &mut boxes {
        let display = if confirm.change_type {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for mut node in &mut confirms {
        let display = if confirm.delete_room {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (field, base, mut text, mut color) in &mut texts {
        let mut tone = None;
        let value = match *field {
            RoomText::Name => {
                if renaming {
                    tone = Some(ACTIVE);
                    format!("{}\u{258F}", entry.text)
                } else {
                    room.name.clone()
                }
            }
            RoomText::Kind => {
                if renaming {
                    "Type a name: Enter saves, Esc cancels".into()
                } else {
                    let kind = def.map_or(room.kind.clone(), |d| d.name.clone());
                    format!("{kind} \u{00B7} level {}", room.level)
                }
            }
            RoomText::Status => {
                if status.working {
                    tone = Some(GOOD);
                    "\u{2714} Working".into()
                } else {
                    tone = Some(WARN);
                    let n = status.problems.len();
                    format!(
                        "\u{26A0} Not working: {n} thing{} to fix",
                        if n == 1 { "" } else { "s" }
                    )
                }
            }
            RoomText::Entrances => match entrances.map(|e| e.0.as_slice()).unwrap_or(&[]) {
                [] => {
                    tone = Some(BAD);
                    "None".into()
                }
                list => list
                    .iter()
                    .map(|e| format!("{} ({} wide)", e.side.label(), e.width()))
                    .collect::<Vec<_>>()
                    .join(", "),
            },
            RoomText::Area => format!(
                "{} tiles \u{00B7} widest {} by {}",
                shape.tiles, stats.widest, stats.widest
            ),
            RoomText::Places => format!(
                "{} seat{} \u{00B7} {} service point{}",
                stats.seats,
                if stats.seats == 1 { "" } else { "s" },
                stats.service_points,
                if stats.service_points == 1 { "" } else { "s" }
            ),
            RoomText::Capacity => {
                if stats.capacity.is_empty() {
                    "-".into()
                } else {
                    stats
                        .capacity
                        .iter()
                        .map(|c| format!("{} {}", c.need.label(), c.places))
                        .collect::<Vec<_>>()
                        .join(" \u{00B7} ")
                }
            }
            RoomText::Quality => {
                let total = stats.quality.total;
                tone = Some(if total >= 60 {
                    GOOD
                } else if total >= 35 {
                    WARN
                } else {
                    BAD
                });
                format!("{total} / 100")
            }
            RoomText::Takings => today.revenue.to_string(),
            RoomText::Costs => {
                let costs = today.cost_of_goods + today.wages + today.spoilage;
                format!("-{}", costs.amount())
            }
            RoomText::Profit => {
                let profit = today.profit();
                tone = Some(if profit.is_negative() {
                    BAD
                } else if profit == Money::ZERO {
                    MUTED
                } else {
                    GOOD
                });
                crate::hud::signed_amount(profit)
            }
            RoomText::Customers => match today.spend_per_customer() {
                Some(each) => format!("{} \u{00B7} {} each", today.customers, each.amount()),
                None => today.customers.to_string(),
            },
            RoomText::StaffHint => match role {
                Some(role) if front_of_house => {
                    let have = roster.assigned_to(room.id).count();
                    tone = Some(if have > 0 { GOOD } else { MUTED });
                    let kitchen = links.kitchen.as_ref().map_or("the kitchen", |(name, _)| name);
                    format!(
                        "The cooks work in {kitchen} next door; a {} here takes orders \u{00B7} {have} assigned",
                        role.label().to_lowercase()
                    )
                }
                Some(role) => {
                    let need = def
                        .and_then(|d| d.staff.as_ref())
                        .map_or(1, |s| s.count.max(stats.staff_needed));
                    let have = roster.assigned_to(room.id).count();
                    if have >= need as usize {
                        tone = Some(GOOD);
                    } else {
                        tone = Some(WARN);
                    }
                    format!(
                        "Needs {} {}{} \u{00B7} {have} assigned",
                        need,
                        role.label().to_lowercase(),
                        if need == 1 { "" } else { "s" }
                    )
                }
                None => "This room needs no staff of its own.".into(),
            },
            RoomText::DeleteQuestion => format!(
                "Undesignate {}? Its floor, walls and objects stay.",
                room.name
            ),
        };
        if text.0 != value {
            text.0 = value;
        }
        color.set_if_neq(TextColor(tone.unwrap_or(base.0)));
    }

    // The lists.
    let checks = checklist(def, stats, status, &links);
    let quality = quality_terms(stats).to_vec();
    let staff: Vec<(StaffId, String, bool)> = match role {
        Some(role) => {
            let mut rows: Vec<(StaffId, String, bool)> = roster
                .assigned_to(room.id)
                .map(|m| (m.id, format!("{} \u{00B7} {}", m.name, m.state.label()), true))
                .collect();
            rows.extend(
                roster
                    .staff
                    .iter()
                    .filter(|m| m.role == role && m.room != Some(room.id))
                    .take(5)
                    .map(|m| {
                        let at = m
                            .room
                            .and_then(|id| all_rooms.iter().find(|r| r.id == id))
                            .map_or("free".to_owned(), |r| format!("at {}", r.name));
                        (m.id, format!("{} ({at})", m.name), false)
                    }),
            );
            rows
        }
        None => Vec::new(),
    };
    let types: Vec<(String, String, bool)> = data
        .rooms
        .iter()
        .filter(|d| d.id != room.kind)
        .map(|d| {
            let lock = unlocks
                .as_deref()
                .and_then(|u| u.lock(&d.id))
                .map(|l| l.reason(&data.research, &data.profile));
            let cost = Money::credits(d.cost_per_tile * shape.tiles as i64);
            let afford = wallet.as_ref().is_none_or(|w| w.balance >= cost);
            let line = match &lock {
                Some(reason) => format!("\u{1F512} {} \u{00B7} {reason}", d.name),
                None => format!("{} \u{00B7} {}", d.name, cost.whole()),
            };
            (d.id.clone(), line, lock.is_none() && afford)
        })
        .collect();
    for (list_entity, list) in &lists {
        match list {
            RoomList::Checklist if shown.checklist != checks => {
                commands.entity(list_entity).despawn_related::<Children>();
                commands.entity(list_entity).with_children(|parent| {
                    for (ok, line) in &checks {
                        let (mark, color) = if *ok {
                            ("\u{2714}", GOOD)
                        } else {
                            ("\u{00D7}", BAD)
                        };
                        parent.spawn((
                            row(8.0),
                            Pickable::IGNORE,
                            children![
                                text_colored(mark, BODY - 1.0, 800, color),
                                text_colored(
                                    line.clone(),
                                    BODY - 1.5,
                                    if *ok { 500 } else { 700 },
                                    if *ok { MUTED } else { TEXT }
                                ),
                            ],
                        ));
                    }
                });
            }
            RoomList::QualityBars if shown.quality != quality => {
                commands.entity(list_entity).despawn_related::<Children>();
                let scale = quality
                    .iter()
                    .map(|(_, v)| v.unsigned_abs())
                    .max()
                    .unwrap_or(1)
                    .max(25) as f32;
                commands.entity(list_entity).with_children(|parent| {
                    for (name, points) in &quality {
                        let fill = (points.unsigned_abs() as f32 / scale).clamp(0.0, 1.0);
                        let color = if *points < 0 { BAD } else { GOOD };
                        parent.spawn((
                            row(8.0),
                            Pickable::IGNORE,
                            children![
                                (
                                    Node {
                                        width: px(100),
                                        ..default()
                                    },
                                    Pickable::IGNORE,
                                    children![text_colored(*name, SMALL, 600, MUTED)],
                                ),
                                (
                                    Node {
                                        width: px(INNER - 190.0),
                                        height: px(10),
                                        border_radius: BorderRadius::all(px(5)),
                                        overflow: Overflow::clip(),
                                        ..default()
                                    },
                                    BackgroundColor(BAR_BACK),
                                    Pickable::IGNORE,
                                    children![(
                                        Node {
                                            width: percent(fill * 100.0),
                                            height: percent(100),
                                            border_radius: BorderRadius::all(px(5)),
                                            ..default()
                                        },
                                        BackgroundColor(color),
                                        Pickable::IGNORE,
                                    )],
                                ),
                                text_colored(
                                    if *points > 0 {
                                        format!("+{points}")
                                    } else {
                                        points.to_string()
                                    },
                                    SMALL,
                                    700,
                                    if *points < 0 { BAD } else { TEXT }
                                ),
                            ],
                        ));
                    }
                });
            }
            RoomList::Staff if shown.staff != staff => {
                commands.entity(list_entity).despawn_related::<Children>();
                commands.entity(list_entity).with_children(|parent| {
                    if staff.is_empty() && role.is_some() {
                        parent.spawn(text_colored(
                            "Nobody to assign. Hire one in the Staff panel.",
                            SMALL,
                            500,
                            FAINT,
                        ));
                    }
                    for (id, line, assigned) in &staff {
                        let color = if *assigned { TEXT } else { MUTED };
                        parent
                            .spawn((
                                Node {
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    column_gap: px(8),
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ))
                            .with_children(|row| {
                                row.spawn(text_colored(
                                    format!(
                                        "{} {line}",
                                        if *assigned { "\u{1F464}" } else { "\u{00B7}" }
                                    ),
                                    BODY - 1.5,
                                    600,
                                    color,
                                ));
                                if *assigned {
                                    row.spawn(button("Take off", 13.5, UnassignButton(*id)));
                                } else {
                                    row.spawn(button("Assign here", 13.5, AssignButton(*id)));
                                }
                            });
                    }
                });
            }
            RoomList::Types if shown.types != types => {
                commands.entity(list_entity).despawn_related::<Children>();
                commands.entity(list_entity).with_children(|parent| {
                    parent.spawn(text_colored(
                        "Changing type costs the new type's price for every tile.",
                        SMALL - 1.0,
                        500,
                        FAINT,
                    ));
                    for (id, line, enabled) in &types {
                        parent.spawn((
                            bevy::ui_widgets::Button,
                            bevy::picking::hover::Hovered::default(),
                            Styled {
                                active: false,
                                disabled: !enabled,
                            },
                            Node {
                                justify_content: JustifyContent::FlexStart,
                                ..button_node()
                            },
                            BackgroundColor(BUTTON),
                            SetTypeButton(id.clone()),
                            children![(
                                Text::new(line.clone()),
                                font(14.0, 600),
                                TextColor(TEXT),
                                Pickable::IGNORE,
                            )],
                        ));
                    }
                });
            }
            _ => {}
        }
    }
    shown.checklist = checks;
    shown.quality = quality;
    shown.staff = staff;
    shown.types = types;
}

/// Clicks on the room panel's buttons.
pub(crate) fn on_room_panel_activate(
    activate: On<Activate>,
    mut selection: ResMut<Selection>,
    rooms: Query<&Room>,
    renames: Query<(), With<RenameButton>>,
    change: Query<(), With<ChangeTypeButton>>,
    set_types: Query<(&SetTypeButton, &Styled)>,
    assigns: Query<&AssignButton>,
    unassigns: Query<&UnassignButton>,
    deletes: Query<(), With<DeleteRoomButton>>,
    yes: Query<(), With<DeleteRoomYes>>,
    no: Query<(), With<DeleteRoomNo>>,
    mut entry: ResMut<TextEntry>,
    mut confirm: ResMut<InlineConfirm>,
    mut send_room: MessageWriter<RoomCommand>,
    mut send_staff: MessageWriter<StaffCommand>,
) {
    let button = activate.entity;
    let Some(room) = selection.entity.and_then(|e| rooms.get(e).ok()) else {
        return;
    };
    let id = room.id;
    if renames.contains(button) {
        entry.start(EntryTarget::RenameRoom(id), room.name.clone());
    }
    if change.contains(button) {
        confirm.change_type = !confirm.change_type;
    }
    if let Ok((SetTypeButton(kind), style)) = set_types.get(button)
        && !style.disabled
    {
        send_room.write(RoomCommand::SetType {
            room: id,
            kind: kind.clone(),
        });
        confirm.change_type = false;
    }
    if let Ok(AssignButton(staff)) = assigns.get(button) {
        send_staff.write(StaffCommand::Assign {
            staff: *staff,
            room: id,
        });
    }
    if let Ok(UnassignButton(staff)) = unassigns.get(button) {
        send_staff.write(StaffCommand::Unassign { staff: *staff });
    }
    if deletes.contains(button) {
        confirm.delete_room = true;
    }
    if no.contains(button) {
        confirm.delete_room = false;
    }
    if yes.contains(button) {
        send_room.write(RoomCommand::Delete { room: id });
        confirm.delete_room = false;
        selection.entity = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::rooms::TagCount;

    #[test]
    fn the_checklist_ticks_what_is_met_in_the_servers_words() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let diner = data.room_type("diner").unwrap();
        let stats = RoomStats {
            area: 20,
            widest: 4,
            tags: vec![TagCount {
                tag: "counter".into(),
                objects: 1,
                places: 1,
            }],
            ..default()
        };
        let status = RoomStatus {
            working: false,
            problems: vec![
                RoomProblem::MissingObjects {
                    tag: "cooker".into(),
                    label: "cooker".into(),
                    plural: "cookers".into(),
                    have: 0,
                    need: 1,
                },
                RoomProblem::MissingObjects {
                    tag: "table".into(),
                    label: "table".into(),
                    plural: "tables".into(),
                    have: 0,
                    need: 2,
                },
                RoomProblem::NoStaff {
                    role: "cook".into(),
                    have: 0,
                    need: 1,
                },
            ],
        };
        let lines = checklist(Some(diner), &stats, &status, &KitchenLinks::default());
        assert!(lines.contains(&(true, "At least 16 tiles (20 here)".into())));
        assert!(lines.contains(&(true, "Counter (1 here)".into())));
        assert!(lines.contains(&(false, "Missing a cooker, or a kitchen next door".into())));
        assert!(lines.contains(&(false, "Missing two tables".into())));
        assert!(lines.contains(&(true, "A way in".into())));
        assert!(lines.contains(&(false, "No cook assigned".into())));
        assert_eq!(lines.iter().filter(|(ok, _)| !ok).count(), 3);
    }

    #[test]
    fn the_checklist_names_the_kitchen_next_door() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let diner = data.room_type("diner").unwrap();
        let kitchen = data.room_type("kitchen").unwrap();
        let stats = RoomStats {
            area: 20,
            widest: 4,
            kitchen: Some(RoomId(2)),
            ..default()
        };
        let working = RoomStatus {
            working: true,
            problems: Vec::new(),
        };
        let links = KitchenLinks {
            kitchen: Some(("Grease Central".into(), true)),
            ..default()
        };
        let lines = checklist(Some(diner), &stats, &working, &links);
        assert!(lines.contains(&(true, "Cooking done in Grease Central next door".into())));
        assert!(lines.contains(&(true, "Cooks in Grease Central next door".into())));

        let closed = RoomStatus {
            working: false,
            problems: vec![RoomProblem::KitchenNotWorking],
        };
        let links = KitchenLinks {
            kitchen: Some(("Grease Central".into(), false)),
            ..default()
        };
        let lines = checklist(Some(diner), &stats, &closed, &links);
        assert!(lines.contains(&(false, "The kitchen next door is not working".into())));
        assert_eq!(lines.iter().filter(|(ok, _)| !ok).count(), 1);

        let lines = checklist(Some(kitchen), &RoomStats::default(), &working, &KitchenLinks::default());
        assert!(lines.contains(&(false, "Nothing to cook for: build it next to a diner".into())));
        let links = KitchenLinks {
            cooks_for: vec!["Greasy Joe's".into()],
            ..default()
        };
        let lines = checklist(Some(kitchen), &RoomStats::default(), &working, &links);
        assert!(lines.contains(&(true, "Cooks for Greasy Joe's next door".into())));
    }
}
