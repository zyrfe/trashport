//! The port panel, opened from the class chip in the HUD: the port's class,
//! reputation with each named term and what it adds, appeal and where it
//! comes from, ship traffic, and the next class's objectives as a
//! checklist with progress bars, with what reaching it gives.
//!
//! Rebuilt at most twice a second while open, when the profile changes.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::defs::GameData;
use protocol::profile::{ClassRank, Objective, ObjectiveProgress, PortProfile, ProfileDefs};
use protocol::research::Modifiers;

use crate::panels::PortPanelState;
use crate::style::*;

const WIDTH: f32 = 960.0;

#[derive(Component)]
pub(crate) struct PortPanel;
#[derive(Component)]
pub(crate) struct PortBody;
#[derive(Component)]
pub struct ClosePort;

/// An objective as a checklist line: "Serve 4 ships (2 so far)".
pub fn objective_text(progress: &ObjectiveProgress, data: &GameData) -> String {
    let have = progress.current;
    match &progress.objective {
        Objective::ShipsServed(n) => format!("Serve {n} ships in full ({have:.0} so far)"),
        Objective::Reputation(x) => format!("Reputation of {x:.0} ({have:.0} now)"),
        Objective::Appeal(x) => format!("Appeal of {x:.0} ({have:.1} now)"),
        Objective::LandingPads(n) => format!("{n} landing pads ({have:.0} built)"),
        Objective::Staff(n) => format!("{n} staff on the payroll ({have:.0} now)"),
        Objective::CashEarned(money) => format!(
            "Take {} in sales and fees ({:.0} so far)",
            money.whole(),
            have
        ),
        Objective::Installed { object, count } => format!(
            "{count} \u{00D7} {} built ({have:.0} so far)",
            data.object(object).map_or(object.as_str(), |d| d.name.as_str())
        ),
        Objective::Research(id) => format!("Research {}", data.research.name(id)),
        Objective::ResearchCount(n) => {
            format!("Complete {n} research projects ({have:.0} done)")
        }
        Objective::WorkingRooms { kind, count } => format!(
            "{count} working {} ({have:.0} now)",
            data.room_type(kind)
                .map_or(kind.clone(), |d| if *count == 1 {
                    d.name.clone()
                } else {
                    format!("{}s", d.name)
                })
        ),
    }
}

/// What reaching a class gives, in plain words.
pub fn reward_lines(class: ClassRank, data: &GameData) -> Vec<String> {
    let defs: &ProfileDefs = &data.profile;
    let Some(def) = defs.class(class) else {
        return Vec::new();
    };
    let rewards = &def.rewards;
    let mut lines = Vec::new();
    if rewards.grant.0 > 0 {
        lines.push(format!("A grant of {}", rewards.grant.whole()));
    }
    lines.push(format!(
        "Traffic tier {} \u{00B7} ships come {:.0}% as often",
        rewards.traffic_tier,
        rewards.traffic_multiplier * 100.0
    ));
    for room in &rewards.unlock_rooms {
        if let Some(room) = data.room_type(room) {
            lines.push(format!("Unlocks the {} room", room.name));
        }
    }
    for object in &rewards.unlock_objects {
        if let Some(object) = data.object(object) {
            lines.push(format!("Unlocks the {}", object.name));
        }
    }
    let projects: Vec<&str> = data
        .research
        .opened_by(class, defs)
        .filter(|p| !p.planned)
        .map(|p| p.name.as_str())
        .collect();
    if !projects.is_empty() {
        lines.push(format!("New research: {}", projects.join(", ")));
    }
    lines
}

pub(crate) fn port_panel() -> impl Bundle {
    (
        PortPanel,
        Node {
            position_type: PositionType::Absolute,
            left: px(12),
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
                    text_colored("\u{2B50} The port", TITLE + 2.0, 800, TEXT),
                    small_button("\u{00D7}", ClosePort),
                ],
            ),
            (
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(18),
                    align_items: AlignItems::FlexStart,
                    ..default()
                },
                PortBody,
                Pickable::IGNORE,
            ),
        ],
    )
}

pub(crate) fn on_port_activate(
    activate: On<Activate>,
    closes: Query<(), With<ClosePort>>,
    mut state: ResMut<PortPanelState>,
) {
    if closes.contains(activate.entity) {
        state.open = false;
    }
}

pub(crate) fn show_port_panel(
    state: Res<PortPanelState>,
    mut panels: Query<&mut Node, With<PortPanel>>,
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

fn section(parent: &mut ChildSpawnerCommands, title: &str) {
    parent.spawn((
        Node {
            margin: UiRect::top(px(6)),
            ..default()
        },
        Pickable::IGNORE,
        children![text_colored(title.to_uppercase(), 12.5, 800, MUTED)],
    ));
}

fn meter(parent: &mut ChildSpawnerCommands, fill: f32, color: Color, width: f32) {
    parent.spawn((
        Node {
            width: px(width),
            height: px(9),
            border_radius: BorderRadius::all(px(5)),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(BAR_BACK),
        Pickable::IGNORE,
        children![(
            Node {
                width: percent(fill.clamp(0.0, 1.0) * 100.0),
                height: percent(100),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            BackgroundColor(color),
            Pickable::IGNORE,
        )],
    ));
}

/// Rebuilds the panel's body from the profile while it is open.
pub(crate) fn refresh_port_panel(
    mut commands: Commands,
    time: Res<Time<Real>>,
    state: Res<PortPanelState>,
    data: Res<GameData>,
    profile: Option<Res<PortProfile>>,
    modifiers: Option<Res<Modifiers>>,
    traffic: Option<Res<protocol::ships::Traffic>>,
    memory: Res<crate::notices::TrafficMemory>,
    body: Query<Entity, With<PortBody>>,
    mut shown: Local<Option<(PortProfile, [u32; 3], f32)>>,
) {
    if !state.open {
        *shown = None;
        return;
    }
    let Some(profile) = profile else { return };
    let Ok(body) = body.single() else { return };
    let now = time.elapsed_secs();
    let traffic = traffic.as_deref().cloned().unwrap_or_default();
    let counts = [
        memory.turned_away_today(&traffic),
        traffic.turned_away,
        traffic.circling,
    ];
    if let Some((last, last_counts, at)) = shown.as_ref()
        && ((*last == *profile && *last_counts == counts) || now - at < 0.5)
    {
        return;
    }
    *shown = Some((profile.clone(), counts, now));
    commands.entity(body).despawn_related::<Children>();
    let defs = &data.profile;
    let class = defs.class(profile.class);
    let left = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                width: px(WIDTH * 0.5 - 20.0),
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(body),
        ))
        .id();
    let right = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                flex_grow: 1.0,
                ..default()
            },
            Pickable::IGNORE,
            ChildOf(body),
        ))
        .id();
    commands.entity(left).with_children(|parent| {
        // The class.
        parent.spawn((
            column(2.0),
            Pickable::IGNORE,
            children![
                text_colored(
                    format!(
                        "{} \u{00B7} class {} of {}",
                        class.map_or("?".to_owned(), |c| c.name.clone()),
                        profile.class.0 + 1,
                        defs.classes.len()
                    ),
                    TITLE,
                    800,
                    ACTIVE
                ),
                text_colored(
                    class.map_or(String::new(), |c| c.description.clone()),
                    SMALL,
                    500,
                    MUTED
                ),
            ],
        ));
        // Reputation.
        section(parent, "Reputation");
        let rising = profile.reputation_target - profile.reputation;
        let trend = if rising > 0.5 {
            format!("\u{2197} heading for {:.0}", profile.reputation_target)
        } else if rising < -0.5 {
            format!("\u{2198} sliding to {:.0}", profile.reputation_target)
        } else {
            "steady".into()
        };
        parent.spawn((
            row(10.0),
            Pickable::IGNORE,
            children![
                text_colored(
                    format!("{:.0} / 100", profile.reputation),
                    BODY + 3.0,
                    800,
                    TEXT
                ),
                text_colored(trend, SMALL, 600, if rising < -0.5 { BAD } else { MUTED }),
            ],
        ));
        parent
            .spawn((
                Node {
                    display: Display::Grid,
                    grid_template_columns: vec![
                        GridTrack::px(130.0),
                        GridTrack::fr(1.0),
                        GridTrack::px(56.0),
                    ],
                    column_gap: px(8),
                    row_gap: px(4),
                    padding: UiRect::all(px(10)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(INSET),
                Pickable::IGNORE,
            ))
            .with_children(|grid| {
                for term in &profile.reputation_terms {
                    let tone = if !term.present {
                        FAINT
                    } else if term.points > 0.05 {
                        GOOD
                    } else if term.points < -0.05 {
                        BAD
                    } else {
                        MUTED
                    };
                    grid.spawn(text_colored(term.signal.label(), BODY - 1.5, 700, if term.present { TEXT } else { FAINT }));
                    grid.spawn((
                        column(2.0),
                        Pickable::IGNORE,
                    ))
                    .with_children(|cell| {
                        let detail = if term.present {
                            term.detail.clone()
                        } else {
                            "Not part of this port yet".into()
                        };
                        cell.spawn(text_colored(detail, 12.5, 500, MUTED));
                        if term.present {
                            meter(cell, (term.score + 1.0) * 0.5, tone, 200.0);
                        }
                    });
                    // No "-0.0" for a term that adds nothing.
                    let points = if term.points.abs() < 0.05 { 0.0 } else { term.points };
                    grid.spawn(text_colored(
                        if term.present {
                            format!("{points:+.1}")
                        } else {
                            "-".into()
                        },
                        BODY - 1.5,
                        800,
                        tone,
                    ));
                }
            });
        // Appeal.
        section(parent, "Appeal");
        parent.spawn(text_colored(
            format!("{:.1} \u{00B7} how many ships notice the port", profile.appeal),
            BODY,
            700,
            TEXT,
        ));
        if profile.appeal_sources.is_empty() {
            parent.spawn(text_colored(
                "Nothing adds appeal yet: signs, lights and decor do.",
                SMALL,
                500,
                FAINT,
            ));
        }
        for source in &profile.appeal_sources {
            let name = data
                .object(&source.object)
                .map_or(source.object.clone(), |d| d.name.clone());
            parent.spawn(text_colored(
                format!("{name} \u{00D7} {}  \u{2192}  +{:.1}", source.count, source.appeal),
                SMALL,
                600,
                MUTED,
            ));
        }
        if let Some(modifiers) = modifiers.as_deref() {
            let factor = modifiers.get(protocol::research::Factor::Appeal);
            let bonus = modifiers.get(protocol::research::Bonus::Appeal);
            if (factor - 1.0).abs() > 0.001 || bonus.abs() > 0.001 {
                parent.spawn(text_colored(
                    format!(
                        "Research: \u{00D7}{factor:.2}, {bonus:+.1}"
                    ),
                    SMALL,
                    600,
                    GOOD,
                ));
            }
        }
        // Traffic.
        section(parent, "Traffic");
        let f = profile.traffic_factors;
        parent.spawn(text_colored(
            format!(
                "Tier {} \u{00B7} ships come {:.0}% as often as at the start",
                profile.traffic_tier,
                profile.traffic_multiplier * 100.0
            ),
            BODY - 1.0,
            700,
            TEXT,
        ));
        parent.spawn(text_colored(
            format!(
                "Class \u{00D7}{:.2} \u{00B7} appeal \u{00D7}{:.2} \u{00B7} reputation \u{00D7}{:.2} \u{00B7} research \u{00D7}{:.2}",
                f.class, f.appeal, f.reputation, f.research
            ),
            SMALL,
            500,
            MUTED,
        ));
        let [today, total, circling] = counts;
        let pads_full = today > 0 || circling > 0;
        parent.spawn(text_colored(
            format!(
                "\u{2708} Turned away today: {today} \u{00B7} since opening: {total}{}",
                if circling > 0 {
                    format!(" \u{00B7} {circling} circling now")
                } else {
                    String::new()
                }
            ),
            BODY - 1.0,
            700,
            if pads_full { WARN } else { MUTED },
        ));
        if pads_full {
            parent.spawn(text_colored(
                "Every pad was taken when they came. Another landing pad takes more ships.",
                SMALL,
                500,
                MUTED,
            ));
        }
    });
    commands.entity(right).with_children(|parent| {
        // The next class.
        match profile.next_class(defs) {
            Some(next) => {
                let next_def = defs.class(next);
                let (met, total) = profile.objectives_met();
                section(
                    parent,
                    &format!(
                        "Next: {} \u{00B7} {met} of {total} done",
                        next_def.map_or("?".to_owned(), |c| c.name.clone())
                    ),
                );
                if let Some(def) = next_def {
                    parent.spawn(text_colored(def.description.clone(), SMALL, 500, MUTED));
                }
                parent
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(5),
                            padding: UiRect::all(px(10)),
                            border_radius: BorderRadius::all(px(10)),
                            ..default()
                        },
                        BackgroundColor(INSET),
                        Pickable::IGNORE,
                    ))
                    .with_children(|list| {
                        for objective in &profile.objectives {
                            let (mark, tone) = if objective.met {
                                ("\u{2714}", GOOD)
                            } else {
                                ("\u{00D7}", WARN)
                            };
                            list.spawn((
                                Node {
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    column_gap: px(8),
                                    ..default()
                                },
                                Pickable::IGNORE,
                            ))
                            .with_children(|line| {
                                line.spawn((
                                    row(8.0),
                                    Pickable::IGNORE,
                                    children![
                                        text_colored(mark, BODY - 1.0, 800, tone),
                                        text_colored(
                                            objective_text(objective, &data),
                                            BODY - 2.0,
                                            600,
                                            if objective.met { MUTED } else { TEXT }
                                        ),
                                    ],
                                ));
                                meter(line, objective.fraction(), tone, 110.0);
                            });
                        }
                    });
                section(parent, "Reaching it gives");
                for line in reward_lines(next, &data) {
                    parent.spawn(text_colored(format!("\u{2022} {line}"), SMALL + 0.5, 600, TEXT));
                }
            }
            None => {
                section(parent, "Top class");
                parent.spawn(text_colored(
                    "The port is as grand as it gets. For now.",
                    BODY - 1.0,
                    600,
                    GOOD,
                ));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::economy::Money;

    #[test]
    fn objectives_and_rewards_read_well() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let line = objective_text(
            &ObjectiveProgress {
                objective: Objective::CashEarned(Money::credits(1500)),
                current: 420.0,
                target: 1500.0,
                met: false,
            },
            &data,
        );
        assert_eq!(line, "Take 1,500 cr in sales and fees (420 so far)");
        let rewards = reward_lines(ClassRank(1), &data);
        assert!(rewards.iter().any(|l| l.starts_with("A grant of")), "{rewards:?}");
        assert!(rewards.iter().any(|l| l.contains("Greasy Spoon")), "{rewards:?}");
    }
}
