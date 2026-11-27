//! The research panel, opened from the HUD: the three branches as columns,
//! one row per port class, each project with its name, description, cost,
//! effect in plain words and state (done, in progress with a bar,
//! available, needs a class, needs another project first, coming later).
//! Above them: funding with its daily cost and the points a day it makes,
//! the bench count, a warning when funding went unpaid, the queue with
//! buttons to reorder it, and a line listing the upgrades research has
//! granted so far.
//!
//! A click on an available project makes it active; "Queue" adds it to the
//! end of the queue. The grid is rebuilt only when a project's state, the
//! queue or the funding changes; progress bars move in place.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::defs::GameData;
use protocol::profile::PortProfile;
use protocol::research::{
    Branch, Effect, Funding, Modifiers, ProjectDef, ProjectStatus, ResearchCommand, ResearchState,
};

use crate::panels::ResearchPanelState;
use crate::style::*;

const WIDTH: f32 = 1120.0;

#[derive(Component)]
pub(crate) struct ResearchPanel;
#[derive(Component)]
pub(crate) struct ResearchGrid;
#[derive(Component)]
pub(crate) struct QueueList;
#[derive(Component)]
pub struct CloseResearch;
/// Sets research funding.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FundingButton(pub Funding);
/// Makes a project active.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct ProjectCard(pub String);
/// Adds a project to the end of the queue.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct QueueButton(pub String);
/// Takes a project out of the queue.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct DequeueButton(pub String);
/// Moves a queued project up (-1) or down (+1).
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct MoveButton(pub String, pub i32);
/// Stops the active project, keeping its progress.
#[derive(Component)]
pub struct PauseButton;
/// The fill of a project's progress bar.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProjectBar(pub String);

/// A text in the research panel refreshed every frame.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ResearchText {
    Points,
    Benches,
    Cost,
    Unpaid,
    Active,
    Upgrades,
}

/// A project's state as the panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum CardState {
    Done,
    /// Active, with its progress 0..1.
    Active(f32),
    /// Queued at this position (1 is next).
    Queued(usize),
    Available,
    NeedsClass(String),
    NeedsProjects(String),
    ComingLater,
}

impl CardState {
    pub fn label(&self) -> String {
        match self {
            CardState::Done => "\u{2714} Done".into(),
            CardState::Active(_) => "\u{1F52C} Researching".into(),
            CardState::Queued(n) => format!("#{n} in the queue"),
            CardState::Available => "Available".into(),
            CardState::NeedsClass(class) => format!("\u{1F512} Needs {class}"),
            CardState::NeedsProjects(names) => format!("\u{1F512} Needs {names} first"),
            CardState::ComingLater => "Coming later".into(),
        }
    }
}

/// The state of one project card.
pub fn card_state(def: &ProjectDef, state: &ResearchState, data: &GameData) -> CardState {
    if def.planned {
        return CardState::ComingLater;
    }
    if state.is_completed(&def.id) {
        return CardState::Done;
    }
    if state.active.as_deref() == Some(def.id.as_str()) {
        let progress = state.progress_of(&def.id) / def.cost.max(1) as f32;
        return CardState::Active(progress.clamp(0.0, 1.0));
    }
    if let Some(at) = state.queue.iter().position(|id| *id == def.id) {
        return CardState::Queued(at + 1);
    }
    match state.status_of(&def.id) {
        Some(ProjectStatus::NeedsClass(rank)) => {
            CardState::NeedsClass(data.profile.class_name(*rank))
        }
        Some(ProjectStatus::NeedsPrerequisites(ids)) => CardState::NeedsProjects(
            ids.iter()
                .map(|id| data.research.name(id).to_owned())
                .collect::<Vec<_>>()
                .join(" and "),
        ),
        Some(ProjectStatus::Planned) => CardState::ComingLater,
        Some(ProjectStatus::Completed) => CardState::Done,
        _ => CardState::Available,
    }
}

/// A project's effect in plain words: "Unlocks the Neon Sign", "Fuel pump
/// flow +25%".
pub fn effect_text(effect: &Effect, data: &GameData) -> String {
    match effect {
        Effect::Unlock(object) => format!(
            "Unlocks the {}",
            data.object(object).map_or(object.as_str(), |d| d.name.as_str())
        ),
        Effect::UnlockRoom(room) => format!(
            "Unlocks the {} room",
            data.room_type(room).map_or(room.as_str(), |d| d.name.as_str())
        ),
        Effect::Factor(factor, by) => format!("{} {}", factor.label(), percent_change(*by)),
        Effect::Bonus(bonus, add) => format!("{} {:+}", bonus.label(), add),
        Effect::RoomQuality(room, points) => format!(
            "{} quality {:+}",
            data.room_type(room).map_or(room.as_str(), |d| d.name.as_str()),
            points
        ),
        Effect::Capability(capability) => format!("Capability: {}", capability.label()),
    }
}

/// `1.25` as `+25%`, `0.8` as `-20%`.
pub fn percent_change(factor: f32) -> String {
    let percent = ((factor - 1.0) * 100.0).round() as i32;
    format!("{percent:+}%")
}

/// Every modifier research has granted, in plain words.
pub fn upgrades_text(modifiers: &Modifiers) -> String {
    let mut parts: Vec<String> = modifiers
        .factors
        .iter()
        .filter(|(_, v)| (**v - 1.0).abs() > 0.001)
        .map(|(factor, v)| format!("{} {}", factor.label(), percent_change(*v)))
        .collect();
    parts.extend(
        modifiers
            .bonuses
            .iter()
            .filter(|(_, v)| v.abs() > 0.001)
            .map(|(bonus, v)| format!("{} {:+}", bonus.label(), v)),
    );
    if parts.is_empty() {
        "None yet: finished projects that improve the port are listed here.".into()
    } else {
        parts.join("  \u{00B7}  ")
    }
}

fn field(text: ResearchText, size: f32, weight: u16, color: Color) -> impl Bundle {
    (
        Text::new(""),
        font(size, weight),
        TextColor(color),
        crate::inspector::FieldBase(color),
        text,
        Pickable::IGNORE,
    )
}

pub(crate) fn research_panel() -> impl Bundle {
    (
        ResearchPanel,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            margin: UiRect::left(px(-WIDTH * 0.5)),
            top: px(152),
            width: px(WIDTH),
            max_height: percent(78),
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
        GlobalZIndex(6),
        children![
            (
                Node {
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text_colored("\u{1F52C} Research", TITLE + 2.0, 800, TEXT),
                    (
                        row(6.0),
                        Pickable::IGNORE,
                        children![
                            text_colored("Funding", BODY, 600, MUTED),
                            button("Off", 15.0, FundingButton(Funding::Off)),
                            button("Low", 15.0, FundingButton(Funding::Low)),
                            button("Normal", 15.0, FundingButton(Funding::Normal)),
                            button("High", 15.0, FundingButton(Funding::High)),
                            small_button("\u{00D7}", CloseResearch),
                        ],
                    ),
                ],
            ),
            (
                Node {
                    column_gap: px(18),
                    align_items: AlignItems::Baseline,
                    flex_wrap: FlexWrap::Wrap,
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    field(ResearchText::Points, BODY, 700, ACTIVE),
                    field(ResearchText::Cost, BODY, 600, TEXT),
                    field(ResearchText::Benches, BODY, 600, TEXT),
                    field(ResearchText::Unpaid, BODY, 800, BAD),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(4),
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
                            field(ResearchText::Active, BODY + 1.0, 800, TEXT),
                            button("Pause", 14.0, PauseButton),
                        ],
                    ),
                    (column(4.0), QueueList, Pickable::IGNORE),
                ],
            ),
            (
                row(8.0),
                Pickable::IGNORE,
                children![
                    text_colored("UPGRADES", 12.5, 800, MUTED),
                    field(ResearchText::Upgrades, SMALL, 600, GOOD),
                ],
            ),
            (column(8.0), ResearchGrid, Pickable::IGNORE),
        ],
    )
}

pub(crate) fn on_research_activate(
    activate: On<Activate>,
    funding: Query<&FundingButton>,
    cards: Query<&ProjectCard>,
    queues: Query<&QueueButton>,
    dequeues: Query<&DequeueButton>,
    moves: Query<&MoveButton>,
    pauses: Query<(), With<PauseButton>>,
    closes: Query<(), With<CloseResearch>>,
    state: Option<Res<ResearchState>>,
    data: Res<GameData>,
    mut panel: ResMut<ResearchPanelState>,
    mut send: MessageWriter<ResearchCommand>,
) {
    let entity = activate.entity;
    if closes.contains(entity) {
        panel.open = false;
    }
    if let Ok(FundingButton(level)) = funding.get(entity) {
        send.write(ResearchCommand::SetFunding(*level));
    }
    let default_state = ResearchState::default();
    let state = state.as_deref().unwrap_or(&default_state);
    if let Ok(ProjectCard(id)) = cards.get(entity)
        && let Some(def) = data.research.project(id)
        && matches!(
            card_state(def, state, &data),
            CardState::Available | CardState::Queued(_)
        )
    {
        send.write(ResearchCommand::SetActive(Some(id.clone())));
    }
    if let Ok(QueueButton(id)) = queues.get(entity) {
        send.write(ResearchCommand::Enqueue(id.clone()));
    }
    if let Ok(DequeueButton(id)) = dequeues.get(entity) {
        send.write(ResearchCommand::Dequeue(id.clone()));
    }
    if let Ok(MoveButton(id, step)) = moves.get(entity)
        && let Some(at) = state.queue.iter().position(|q| q == id)
    {
        let index = (at as i32 + step).clamp(0, state.queue.len() as i32 - 1) as usize;
        if index != at {
            send.write(ResearchCommand::MoveInQueue {
                project: id.clone(),
                index,
            });
        }
    }
    if pauses.contains(entity) && state.active.is_some() {
        send.write(ResearchCommand::SetActive(None));
    }
}

pub(crate) fn show_research_panel(
    state: Res<ResearchPanelState>,
    mut panels: Query<&mut Node, With<ResearchPanel>>,
) {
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

/// What the grid and queue were last built from.
#[derive(Default, PartialEq)]
pub(crate) struct ShownResearch {
    cards: Vec<(String, String)>,
    queue: Vec<String>,
}

fn card(parent: &mut ChildSpawnerCommands, def: &ProjectDef, state: &CardState, data: &GameData) {
    let clickable = matches!(state, CardState::Available | CardState::Queued(_));
    let (edge, background) = match state {
        CardState::Done => (GOOD.with_alpha(0.5), Color::srgba(0.2, 0.45, 0.25, 0.25)),
        CardState::Active(_) => (ACTIVE, Color::srgba(0.6, 0.45, 0.1, 0.3)),
        CardState::Queued(_) => (ACTIVE.with_alpha(0.5), BUTTON),
        CardState::Available => (PANEL_EDGE, BUTTON),
        CardState::ComingLater => (Color::NONE, Color::srgba(1.0, 1.0, 1.0, 0.03)),
        _ => (Color::NONE, BUTTON_DISABLED),
    };
    let faint = matches!(
        state,
        CardState::ComingLater | CardState::NeedsClass(_) | CardState::NeedsProjects(_)
    );
    let mut card = parent.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(2),
            padding: UiRect::axes(px(10), px(6)),
            border: UiRect::all(px(1.5)),
            border_radius: BorderRadius::all(px(9)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(edge),
    ));
    if clickable {
        card.insert((
            bevy::ui_widgets::Button,
            bevy::picking::hover::Hovered::default(),
            ProjectCard(def.id.clone()),
        ));
    } else {
        card.insert(Pickable::IGNORE);
    }
    card.with_children(|card| {
        card.spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(6),
                ..default()
            },
            Pickable::IGNORE,
            children![
                text_colored(
                    def.name.clone(),
                    15.5,
                    800,
                    if faint { MUTED } else { TEXT }
                ),
                text_colored(format!("{} pts", def.cost), 13.0, 700, MUTED),
            ],
        ));
        // Projects out of reach for now keep to a line or two.
        if !def.description.is_empty() && !faint {
            card.spawn(text_colored(def.description.clone(), 12.5, 500, FAINT));
        }
        for effect in &def.effects {
            card.spawn(text_colored(
                format!("\u{2192} {}", effect_text(effect, data)),
                13.0,
                650,
                if faint { MUTED } else { GOOD },
            ));
        }
        let tone = match state {
            CardState::Done => GOOD,
            CardState::Active(_) | CardState::Queued(_) => ACTIVE,
            CardState::Available => TEXT,
            CardState::ComingLater => FAINT,
            _ => WARN,
        };
        card.spawn((
            Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: px(6),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|line| {
            line.spawn(text_colored(state.label(), 13.0, 700, tone));
            match state {
                CardState::Available => {
                    line.spawn(button("+ Queue", 12.5, QueueButton(def.id.clone())));
                }
                CardState::Queued(_) => {
                    line.spawn(button("\u{00D7}", 13.0, DequeueButton(def.id.clone())));
                }
                _ => {}
            }
        });
        if matches!(state, CardState::Active(_)) {
            card.spawn(bar(200.0, ACTIVE, ProjectBar(def.id.clone())));
        }
    });
}

/// Refreshes the panel's texts and bars, and rebuilds the grid and queue
/// when a project's state or the queue changes.
pub(crate) fn refresh_research_panel(
    mut commands: Commands,
    panel: Res<ResearchPanelState>,
    data: Res<GameData>,
    state: Option<Res<ResearchState>>,
    modifiers: Option<Res<Modifiers>>,
    profile: Option<Res<PortProfile>>,
    grid: Query<Entity, With<ResearchGrid>>,
    queue_list: Query<Entity, With<QueueList>>,
    mut texts: Query<(&ResearchText, &crate::inspector::FieldBase, &mut Text, &mut TextColor)>,
    mut bars: Query<(&ProjectBar, &mut Node)>,
    mut funding: Query<(&FundingButton, &mut Styled)>,
    mut shown: Local<ShownResearch>,
) {
    if !panel.open {
        *shown = ShownResearch::default();
        return;
    }
    let default_state = ResearchState::default();
    let state = state.as_deref().unwrap_or(&default_state);
    for (button, mut style) in &mut funding {
        let on = button.0 == state.funding;
        if style.active != on {
            style.active = on;
        }
    }
    for (text, base, mut value, mut color) in &mut texts {
        let mut tone = None;
        let line = match text {
            ResearchText::Points => format!("{:.0} points a day", state.points_per_day),
            ResearchText::Cost => format!("Costs {} a day", state.cost_per_day.whole()),
            ResearchText::Benches => match state.benches {
                0 => {
                    tone = Some(WARN);
                    "No research bench: build a Tinkering Bench".into()
                }
                1 => "1 bench".into(),
                n => format!("{n} benches"),
            },
            ResearchText::Unpaid => {
                if state.unpaid {
                    "\u{26A0} Funding unpaid: no points until it is".into()
                } else {
                    String::new()
                }
            }
            ResearchText::Active => match state.active_progress(&data.research) {
                Some((def, points)) => {
                    let left = (def.cost as f32 - points).max(0.0);
                    let days = if state.points_per_day > 0.0 {
                        format!(", about {:.1} days", left / state.points_per_day)
                    } else {
                        String::new()
                    };
                    format!(
                        "Researching {}: {:.0} of {} points{days}",
                        def.name, points, def.cost
                    )
                }
                None => {
                    tone = Some(MUTED);
                    if state.points > 0.5 {
                        format!(
                            "Nothing active. {:.0} points banked for the next project.",
                            state.points
                        )
                    } else {
                        "Nothing active. Click an available project to start it.".into()
                    }
                }
            },
            ResearchText::Upgrades => modifiers
                .as_deref()
                .map_or_else(|| upgrades_text(&Modifiers::default()), upgrades_text),
        };
        if value.0 != line {
            value.0 = line;
        }
        color.set_if_neq(TextColor(tone.unwrap_or(base.0)));
    }
    for (ProjectBar(id), mut node) in &mut bars {
        let fill = data
            .research
            .project(id)
            .map_or(0.0, |def| state.progress_of(id) / def.cost.max(1) as f32)
            .clamp(0.0, 1.0);
        let width = percent(fill * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
    // Rebuild what changed.
    let cards: Vec<(String, String)> = data
        .research
        .projects
        .iter()
        .map(|def| {
            let state = card_state(def, state, &data);
            let key = match state {
                CardState::Active(_) => "active".to_owned(),
                other => other.label(),
            };
            (def.id.clone(), key)
        })
        .collect();
    if shown.cards != cards
        && let Ok(grid) = grid.single()
    {
        commands.entity(grid).despawn_related::<Children>();
        let current = profile.map_or(protocol::profile::ClassRank::FIRST, |p| p.class);
        commands.entity(grid).with_children(|parent| {
            // Column headings.
            parent
                .spawn((
                    Node {
                        display: Display::Grid,
                        grid_template_columns: vec![
                            GridTrack::px(120.0),
                            GridTrack::fr(1.0),
                            GridTrack::fr(1.0),
                            GridTrack::fr(1.0),
                        ],
                        column_gap: px(8),
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|row| {
                    row.spawn(Node::default());
                    for branch in Branch::ALL {
                        let line = match branch {
                            Branch::Profile => "PROFILE \u{00B7} more and better ships",
                            Branch::Efficiency => "EFFICIENCY \u{00B7} faster, cheaper",
                            Branch::Capability => "CAPABILITY \u{00B7} new things to do",
                        };
                        row.spawn(text_colored(line, 12.5, 800, MUTED));
                    }
                });
            for (rank, class) in data.profile.classes.iter().enumerate() {
                let rank = protocol::profile::ClassRank(rank as u8);
                let reached = rank <= current;
                parent
                    .spawn((
                        Node {
                            display: Display::Grid,
                            grid_template_columns: vec![
                                GridTrack::px(120.0),
                                GridTrack::fr(1.0),
                                GridTrack::fr(1.0),
                                GridTrack::fr(1.0),
                            ],
                            column_gap: px(8),
                            padding: UiRect::vertical(px(6)),
                            border: UiRect::top(px(1)),
                            ..default()
                        },
                        BorderColor::all(PANEL_EDGE),
                        Pickable::IGNORE,
                    ))
                    .with_children(|row| {
                        row.spawn((
                            column(2.0),
                            Pickable::IGNORE,
                            children![
                                text_colored(
                                    class.name.clone(),
                                    15.0,
                                    800,
                                    if reached { TEXT } else { MUTED }
                                ),
                                text_colored(
                                    if reached {
                                        "\u{2714} reached"
                                    } else {
                                        "\u{1F512} not yet"
                                    },
                                    12.5,
                                    600,
                                    if reached { GOOD } else { FAINT }
                                ),
                            ],
                        ));
                        for branch in Branch::ALL {
                            row.spawn((column(6.0), Pickable::IGNORE))
                                .with_children(|cell| {
                                    for def in data.research.projects.iter().filter(|p| {
                                        p.branch == branch
                                            && data.profile.rank_of(&p.class) == Some(rank)
                                    }) {
                                        card(cell, def, &card_state(def, state, &data), &data);
                                    }
                                });
                        }
                    });
            }
        });
        shown.cards = cards;
    }
    if shown.queue != state.queue
        && let Ok(list) = queue_list.single()
    {
        commands.entity(list).despawn_related::<Children>();
        let queue = state.queue.clone();
        commands.entity(list).with_children(|parent| {
            if queue.is_empty() {
                parent.spawn(text_colored(
                    "The queue is empty. \"+ Queue\" on a project lines it up next.",
                    SMALL,
                    500,
                    FAINT,
                ));
            }
            for (i, id) in queue.iter().enumerate() {
                let name = data.research.name(id).to_owned();
                parent.spawn((
                    row(6.0),
                    Pickable::IGNORE,
                    children![
                        text_colored(format!("{}. {name}", i + 1), BODY - 1.0, 600, TEXT),
                        small_button("\u{25B2}", MoveButton(id.clone(), -1)),
                        small_button("\u{25BC}", MoveButton(id.clone(), 1)),
                        small_button("\u{00D7}", DequeueButton(id.clone())),
                    ],
                ));
            }
        });
        shown.queue = queue;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::research::{Bonus, Factor};

    #[test]
    fn effects_read_as_plain_words() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        assert_eq!(
            effect_text(&Effect::Factor(Factor::FuelFlowRate, 1.25), &data),
            "Fuel pump flow +25%"
        );
        assert_eq!(
            effect_text(&Effect::Factor(Factor::WholesaleCost, 0.9), &data),
            "Wholesale cost -10%"
        );
        assert_eq!(
            effect_text(&Effect::Bonus(Bonus::Reputation, 3.0), &data),
            "Reputation +3"
        );
        assert_eq!(
            effect_text(&Effect::UnlockRoom("diner".into()), &data),
            "Unlocks the Greasy Spoon room"
        );
        let mut modifiers = Modifiers::default();
        modifiers.apply(&Effect::Factor(Factor::ShelfCapacity, 1.5));
        assert_eq!(upgrades_text(&modifiers), "Shelf capacity +50%");
    }
}
