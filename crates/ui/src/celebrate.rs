//! Brief moments for good news: a card in the middle of the screen when the
//! port reaches a new class (its name, the grant, and what it unlocked), a
//! smaller toast when a research project completes (what is now
//! available), and one when a step of the guide is done (its title and
//! reward). None blocks input or waits for a click; all fade. Guide steps
//! that finish together queue and show one after another.

use std::collections::VecDeque;

use bevy::prelude::*;
use protocol::defs::GameData;
use protocol::profile::ClassReached;
use protocol::research::ResearchCompleted;

use crate::research::effect_text;
use crate::style::*;

/// How long the class card stays, in seconds.
pub const CLASS_SECONDS: f32 = 7.0;
/// How long a research toast stays, in seconds.
pub const RESEARCH_SECONDS: f32 = 5.5;

/// How long a guide step's toast stays, in seconds.
pub const STEP_SECONDS: f32 = 3.4;

/// Guide steps done and waiting for their toast, and the one showing.
#[derive(Resource, Default, Debug)]
pub struct StepToasts {
    pub queue: VecDeque<crate::guide::StepDone>,
    showing: Option<Entity>,
}

/// A guide step's toast.
#[derive(Component)]
pub struct StepToast;

/// The newest celebration, for tests and tools.
#[derive(Resource, Default, Debug)]
pub struct LastCelebration(pub Option<String>);

#[derive(Component)]
pub(crate) struct Celebration {
    born: f32,
    lasts: f32,
    card: Entity,
}

/// What a class card says: the class, then one line per reward.
pub fn class_lines(reached: &ClassReached, data: &GameData) -> Vec<String> {
    let mut lines = vec![format!("The port is now a {}", reached.name)];
    let mut gains = Vec::new();
    if reached.grant.0 > 0 {
        gains.push(format!("Grant +{}", reached.grant.whole()));
    }
    gains.push(format!("Traffic tier {}", reached.traffic_tier));
    lines.push(gains.join("  \u{00B7}  "));
    let mut unlocked: Vec<String> = Vec::new();
    if let Some(class) = data.profile.class(reached.class) {
        unlocked.extend(
            class
                .rewards
                .unlock_rooms
                .iter()
                .filter_map(|id| data.room_type(id))
                .map(|room| format!("{} room", room.name)),
        );
        unlocked.extend(
            class
                .rewards
                .unlock_objects
                .iter()
                .filter_map(|id| data.object(id))
                .map(|object| object.name.clone()),
        );
    }
    if !unlocked.is_empty() {
        lines.push(format!("Unlocked: {}", unlocked.join(", ")));
    }
    let projects: Vec<&str> = data
        .research
        .opened_by(reached.class, &data.profile)
        .filter(|p| !p.planned)
        .map(|p| p.name.as_str())
        .collect();
    match projects.len() {
        0 => {}
        1..=4 => lines.push(format!("New research: {}", projects.join(", "))),
        n => lines.push(format!(
            "New research: {} and {} more",
            projects[..3].join(", "),
            n - 3
        )),
    }
    lines
}

/// What a research toast says.
pub fn research_lines(done: &ResearchCompleted, data: &GameData) -> Vec<String> {
    let mut lines = vec![format!("\u{1F52C} Research complete: {}", done.name)];
    if let Some(def) = data.research.project(&done.project) {
        let effects: Vec<String> = def.effects.iter().map(|e| effect_text(e, data)).collect();
        if !effects.is_empty() {
            lines.push(format!("Now: {}", effects.join(" \u{00B7} ")));
        }
    }
    lines
}

pub(crate) fn celebrate(
    mut commands: Commands,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    mut classes: MessageReader<ClassReached>,
    mut research: MessageReader<ResearchCompleted>,
    mut last: ResMut<LastCelebration>,
) {
    let now = time.elapsed_secs();
    for reached in classes.read() {
        let lines = class_lines(reached, &data);
        last.0 = Some(format!("{}: {}", reached.name, lines.join(" / ")));
        info!("class reached: {}", reached.name);
        let card = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(6),
                    padding: UiRect::axes(px(34), px(18)),
                    border: UiRect::all(px(2.5)),
                    border_radius: BorderRadius::all(px(18)),
                    max_width: px(760),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.12, 0.09, 0.03, 0.94)),
                BorderColor::all(ACTIVE),
                BoxShadow::new(Color::srgba(1.0, 0.75, 0.2, 0.35), px(0), px(0), px(6), px(26)),
                UiTransform::from_scale(Vec2::splat(0.6)),
                Pickable::IGNORE,
            ))
            .with_children(|card| {
                card.spawn(text_colored(
                    "\u{2728} NEW PORT CLASS \u{2728}",
                    16.0,
                    800,
                    ACTIVE,
                ));
                card.spawn(text_colored(
                    format!("\u{2B50} {} \u{2B50}", reached.name),
                    40.0,
                    900,
                    TEXT,
                ));
                for (i, line) in lines.iter().enumerate() {
                    card.spawn((
                        Text::new(line.clone()),
                        font(if i == 0 { 19.0 } else { 16.5 }, if i == 0 { 700 } else { 600 }),
                        TextColor(if i == 0 { TEXT } else { MUTED }),
                        TextLayout::justify(Justify::Center),
                        Pickable::IGNORE,
                    ));
                }
            })
            .id();
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: percent(22),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                GlobalZIndex(30),
                Pickable::IGNORE,
                Celebration {
                    born: now,
                    lasts: CLASS_SECONDS,
                    card,
                },
            ))
            .add_child(card);
    }
    for done in research.read() {
        let lines = research_lines(done, &data);
        last.0 = Some(lines.join(" / "));
        let card = commands
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(2),
                    padding: UiRect::axes(px(18), px(8)),
                    border: UiRect::all(px(1.5)),
                    border_radius: BorderRadius::all(px(12)),
                    max_width: px(640),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.07, 0.2, 0.16, 0.94)),
                BorderColor::all(GOOD),
                UiTransform::from_scale(Vec2::splat(0.8)),
                Pickable::IGNORE,
            ))
            .with_children(|card| {
                for (i, line) in lines.iter().enumerate() {
                    card.spawn(text_colored(
                        line.clone(),
                        if i == 0 { 18.0 } else { 15.0 },
                        if i == 0 { 800 } else { 600 },
                        if i == 0 { TEXT } else { GOOD },
                    ));
                }
            })
            .id();
        commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    top: px(132),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                GlobalZIndex(29),
                Pickable::IGNORE,
                Celebration {
                    born: now,
                    lasts: RESEARCH_SECONDS,
                    card,
                },
            ))
            .add_child(card);
    }
}

/// Shows a toast for each finished guide step, one at a time.
pub(crate) fn celebrate_steps(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut done: MessageReader<crate::guide::StepDone>,
    mut toasts: ResMut<StepToasts>,
    alive: Query<(), With<StepToast>>,
    mut last: ResMut<LastCelebration>,
) {
    toasts.queue.extend(done.read().cloned());
    if toasts.showing.is_some_and(|toast| alive.contains(toast)) {
        return;
    }
    toasts.showing = None;
    let Some(step) = toasts.queue.pop_front() else {
        return;
    };
    let reward = if step.reward.0 > 0 {
        format!("+{}", step.reward.whole())
    } else {
        String::new()
    };
    last.0 = Some(format!("Step done: {} {reward}", step.title).trim_end().to_owned());
    info!("guide: step done: {} {reward}", step.title);
    let card = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: px(14),
                padding: UiRect::axes(px(18), px(8)),
                border: UiRect::all(px(1.5)),
                border_radius: BorderRadius::all(px(12)),
                max_width: px(640),
                ..default()
            },
            BackgroundColor(Color::srgba(0.13, 0.11, 0.05, 0.94)),
            BorderColor::all(ACTIVE),
            BoxShadow::new(Color::srgba(1.0, 0.75, 0.2, 0.25), px(0), px(0), px(3), px(16)),
            UiTransform::from_scale(Vec2::splat(0.8)),
            Pickable::IGNORE,
        ))
        .with_children(|card| {
            card.spawn(text_colored("\u{2714}", 26.0, 800, GOOD));
            card.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(1),
                    ..default()
                },
                Pickable::IGNORE,
                children![
                    text_colored("GUIDE STEP DONE", 11.5, 800, ACTIVE),
                    text_colored(step.title.clone(), 18.0, 800, TEXT),
                ],
            ));
            if !reward.is_empty() {
                card.spawn(text_colored(reward, 22.0, 900, GOOD));
            }
        })
        .id();
    let toast = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(0),
                top: px(180),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(28),
            Pickable::IGNORE,
            StepToast,
            Celebration {
                born: time.elapsed_secs(),
                lasts: STEP_SECONDS,
                card,
            },
        ))
        .add_child(card)
        .id();
    toasts.showing = Some(toast);
}

/// Keeps world labels out from under the toasts, the guide's marker and
/// its edge arrow.
pub(crate) fn shield_labels(
    moments: Query<&Celebration>,
    cards: Query<(&ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    pointers: Query<
        (&ComputedNode, &UiGlobalTransform, &InheritedVisibility),
        Or<(With<crate::pointer::PointerMarker>, With<crate::pointer::EdgeArrow>)>,
    >,
    mut shield: ResMut<view::LabelShield>,
) {
    let rect = |computed: &ComputedNode, transform: &UiGlobalTransform| {
        // Physical pixels to the interface's own, which labels are placed in.
        let to_logical = computed.inverse_scale_factor();
        let size = computed.size() * computed.inverse_scale_factor();
        let center = transform.translation * to_logical;
        Rect::from_center_size(center, size + Vec2::splat(8.0))
    };
    let mut rects: Vec<Rect> = moments
        .iter()
        .filter_map(|m| cards.get(m.card).ok())
        .filter(|(_, _, shown)| shown.get())
        .map(|(c, t, _)| rect(c, t))
        .collect();
    rects.extend(
        pointers
            .iter()
            .filter(|(c, _, shown)| shown.get() && c.size().x > 0.0)
            .map(|(c, t, _)| rect(c, t)),
    );
    if shield.0 != rects {
        shield.0 = rects;
    }
}

/// Pops the cards in, then fades and removes them.
pub(crate) fn fade_celebrations(
    mut commands: Commands,
    time: Res<Time<Real>>,
    moments: Query<(Entity, &Celebration)>,
    mut cards: Query<(&mut UiTransform, &mut BackgroundColor, &mut BorderColor)>,
    tree: Query<&Children>,
    mut texts: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs();
    for (entity, moment) in &moments {
        let age = now - moment.born;
        if age > moment.lasts {
            commands.entity(entity).despawn();
            continue;
        }
        let pop = (age / 0.25).clamp(0.0, 1.0);
        // A little overshoot as it lands.
        let scale = 0.6 + 0.4 * pop + 0.06 * (pop * std::f32::consts::PI).sin();
        let alpha = ((moment.lasts - age) / 1.2).clamp(0.0, 1.0).min(pop.max(0.2));
        let Ok((mut transform, mut background, mut border)) = cards.get_mut(moment.card) else {
            continue;
        };
        transform.scale = Vec2::splat(scale);
        background.0.set_alpha(0.94 * alpha);
        let mut rim = border.top;
        rim.set_alpha(alpha);
        border.set_all(rim);
        for child in tree.iter_descendants(moment.card) {
            if let Ok(mut color) = texts.get_mut(child) {
                color.0.set_alpha(alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::economy::Money;
    use protocol::profile::ClassRank;

    #[test]
    fn a_class_card_says_what_it_unlocked() {
        let root = content::find_assets_root().expect("assets folder");
        let data = content::load_game_data(&root).expect("data");
        let lines = class_lines(
            &ClassReached {
                class: ClassRank(1),
                name: "Truck Stop".into(),
                grant: Money::credits(1500),
                traffic_tier: 2,
            },
            &data,
        );
        assert_eq!(lines[0], "The port is now a Truck Stop");
        assert!(lines[1].contains("Grant +1,500 cr"), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("Greasy Spoon room")), "{lines:?}");
    }
}
