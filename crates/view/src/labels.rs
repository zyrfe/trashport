//! Labels pinned above things in the world, drawn as UI so they always face
//! the camera and stay crisp: thought bubbles over peons and "sold out"
//! markers over empty shelves.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy::text::{FontSource, FontWeight};
use camera::OrbitCamera;
use protocol::defs::GameData;
use protocol::economy::Stock;
use protocol::peons::{Peon, PeonStatus, Thought};

use crate::clock::SmoothTick;
use crate::peons::PeonVisual;

/// The UI font: the system's UI sans-serif, falling back to whatever the
/// platform has. Emoji come from the system emoji font automatically.
pub fn ui_font_source() -> FontSource {
    FontSource::families("Avenir Next, Segoe UI, Helvetica Neue, Arial, sans-serif")
}

/// A text font of `size` logical pixels and `weight` (400 regular, 700 bold).
pub fn font(size: f32, weight: u16) -> TextFont {
    TextFont {
        font: ui_font_source(),
        font_size: FontSize::Px(size),
        weight: FontWeight(weight),
        ..default()
    }
}

/// A UI node held above a world entity, bottom-centred on the point
/// `height` metres above the entity's origin.
#[derive(Component, Clone, Copy, Debug)]
pub struct WorldAnchor {
    pub target: Entity,
    pub height: f32,
}

/// World-space base for a label attached to a specific part of its target.
#[derive(Component)]
pub(crate) struct AnchorPoint(pub Vec3);

/// Places on screen, in logical pixels, where world labels must not show:
/// under a toast or the guide's marker, which would otherwise sit on top of
/// them in a muddle. Set each frame by the interface; a label overlapping
/// one is hidden for the moment.
#[derive(Resource, Clone, Debug, Default)]
pub struct LabelShield(pub Vec<Rect>);

/// Moves an anchored label by this many logical pixels on screen, so labels
/// on the same thing (a staff badge and a thought bubble) sit side by side.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct AnchorOffset(pub Vec2);

/// How long a thought bubble stays up, in real seconds, and how long its fade takes.
pub const THOUGHT_SECONDS: f32 = 4.5;
const THOUGHT_FADE: f32 = 1.0;
/// Thoughts older than this in game seconds when first seen are not shown,
/// so a client that joins late does not see a burst of stale bubbles.
const THOUGHT_STALE_GAME_SECONDS: f32 = 8.0;

/// The glyph shown for a thought.
pub fn thought_glyph(thought: Thought) -> &'static str {
    match thought {
        Thought::Thirsty => "\u{1F964}",      // cup with straw
        Thought::Hungry => "\u{1F354}",       // burger
        Thought::TooExpensive => "\u{1F4B8}", // money with wings
        Thought::OutOfStock => "\u{1F6AB}",   // no entry sign
        Thought::Satisfied => "\u{1F60B}",    // yum face
        Thought::CannotReach => "\u{2753}",   // question mark
        Thought::Disgusted => "\u{1F922}",    // nauseated face
        Thought::Slipped => "\u{1F4AB}",      // dizzy
        Thought::Unpaid => "\u{1F624}",       // face with steam
        Thought::Tired => "\u{1F634}",        // sleeping face
        Thought::Broken => "\u{1F527}",       // wrench
        Thought::NeedsToilet => "\u{1F6BD}",  // toilet
        Thought::NowhereToSit => "\u{1FA91}", // chair
        Thought::NoStaff => "\u{1F6CE}",      // bellhop bell
        Thought::GreatMeal => "\u{1F35C}",    // steaming bowl
        Thought::Bored => "\u{1F971}",        // yawning face
        Thought::QueueTooLong => "\u{23F3}",  // hourglass
    }
}

/// Whether a thought is a complaint, for the bubble's rim colour.
pub fn thought_is_bad(thought: Thought) -> bool {
    thought.is_bad()
}

#[derive(Component)]
pub(crate) struct ThoughtBubble {
    thought: Thought,
    started: u64,
    shown_at: f32,
    parts: Vec<Entity>,
    glyph: Entity,
}

/// Which bubble belongs to which peon.
#[derive(Resource, Default)]
pub(crate) struct Bubbles(HashMap<Entity, Entity>);

const BUBBLE: Color = Color::srgb(0.98, 0.97, 0.94);

fn bubble_rim(thought: Thought) -> Color {
    if thought_is_bad(thought) {
        Color::srgb(0.85, 0.25, 0.2)
    } else if thought.is_good() {
        Color::srgb(0.25, 0.65, 0.3)
    } else {
        Color::srgb(0.25, 0.24, 0.22)
    }
}

/// Starts a bubble when a peon has a new thought, and retires old ones.
pub(crate) fn update_thought_bubbles(
    mut commands: Commands,
    time: Res<Time<crate::clock::AnimationTime>>,
    tick: Res<SmoothTick>,
    peons: Query<(Entity, Ref<PeonStatus>, &PeonVisual), With<Peon>>,
    mut bubbles: ResMut<Bubbles>,
    mut shown: Query<&mut ThoughtBubble>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut borders: Query<&mut BorderColor>,
    mut colors: Query<&mut TextColor>,
) {
    let now = time.elapsed_secs();
    for (peon, status, visual) in &peons {
        if !status.is_changed() {
            continue;
        }
        let Some(thought) = status.thought else {
            continue;
        };
        if let Some(&bubble) = bubbles.0.get(&peon)
            && let Ok(existing) = shown.get(bubble)
            && existing.thought == thought
            && existing.started == status.thought_started
        {
            continue;
        }
        if tick.seconds_since(status.thought_started) > THOUGHT_STALE_GAME_SECONDS {
            continue;
        }
        if let Some(old) = bubbles.0.remove(&peon) {
            commands.entity(old).despawn();
        }
        let rim = bubble_rim(thought);
        let glyph = commands
            .spawn((
                Text::new(thought_glyph(thought)),
                font(26.0, 400),
                TextColor(Color::WHITE),
                Pickable::IGNORE,
            ))
            .id();
        let head = commands
            .spawn((
                Node {
                    padding: UiRect::axes(px(9), px(4)),
                    border: UiRect::all(px(2.5)),
                    border_radius: BorderRadius::all(px(18)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    min_width: px(46),
                    ..default()
                },
                BackgroundColor(BUBBLE),
                BorderColor::all(rim),
                Pickable::IGNORE,
            ))
            .add_child(glyph)
            .id();
        let dot = |commands: &mut Commands, size: f32, shift: f32| {
            commands
                .spawn((
                    Node {
                        width: px(size),
                        height: px(size),
                        margin: UiRect {
                            top: px(2),
                            left: px(shift),
                            ..default()
                        },
                        border: UiRect::all(px(1.5)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(BUBBLE),
                    BorderColor::all(rim),
                    Pickable::IGNORE,
                ))
                .id()
        };
        let big = dot(&mut commands, 10.0, 10.0);
        let small = dot(&mut commands, 6.0, 18.0);
        let bubble = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    ..default()
                },
                WorldAnchor {
                    target: peon,
                    height: visual.head_height + 0.25,
                },
                GlobalZIndex(-10),
                Visibility::Hidden,
                Pickable::IGNORE,
            ))
            .add_children(&[head, big, small])
            .id();
        commands.entity(bubble).insert(ThoughtBubble {
            thought,
            started: status.thought_started,
            shown_at: now,
            parts: vec![head, big, small],
            glyph,
        });
        bubbles.0.insert(peon, bubble);
    }
    // Fade and retire.
    let mut retired = Vec::new();
    for (&peon, &bubble) in &bubbles.0 {
        let Ok(state) = shown.get_mut(bubble) else {
            continue;
        };
        let age = now - state.shown_at;
        let gone = !peons.contains(peon);
        if gone || age > THOUGHT_SECONDS {
            retired.push((peon, bubble));
            continue;
        }
        let alpha = ((THOUGHT_SECONDS - age) / THOUGHT_FADE).clamp(0.0, 1.0);
        // Pop in over the first moment.
        let alpha = alpha.min((age / 0.15).clamp(0.0, 1.0));
        for &part in &state.parts {
            if let Ok(mut background) = backgrounds.get_mut(part) {
                background.0.set_alpha(alpha * 0.97);
            }
            if let Ok(mut border) = borders.get_mut(part) {
                let rim = bubble_rim(state.thought).with_alpha(alpha);
                border.set_all(rim);
            }
        }
        if let Ok(mut color) = colors.get_mut(state.glyph) {
            color.0.set_alpha(alpha);
        }
    }
    for (peon, bubble) in retired {
        bubbles.0.remove(&peon);
        commands.entity(bubble).despawn();
    }
}

/// Marks an object whose shelves have run dry.
#[derive(Component)]
pub(crate) struct StockMarker {
    text: Entity,
}

#[derive(Resource, Default)]
pub(crate) struct StockMarkers(HashMap<Entity, Entity>);

/// What the marker above a stocked object says, if anything.
pub fn stock_marker_text(stock: &Stock, data: &GameData) -> Option<String> {
    if stock.slots.is_empty() {
        return None;
    }
    let empty: Vec<&str> = stock
        .slots
        .iter()
        .filter(|slot| slot.is_empty())
        .map(|slot| {
            data.good(&slot.good)
                .map_or(slot.good.as_str(), |g| g.name.as_str())
        })
        .collect();
    let fuel = stock.slots.iter().all(|slot| {
        data.good(&slot.good)
            .is_some_and(|good| good.kind == protocol::economy::GoodKind::Fuel)
    });
    if empty.is_empty() {
        None
    } else if fuel {
        Some("EMPTY".to_owned())
    } else if empty.len() == stock.slots.len() {
        Some("SOLD OUT".to_owned())
    } else {
        Some(format!("Out: {}", empty.join(", ")))
    }
}

pub(crate) fn update_stock_markers(
    mut commands: Commands,
    data: Res<GameData>,
    stocks: Query<(Entity, Ref<Stock>, Option<&crate::Pickable3d>)>,
    mut markers: ResMut<StockMarkers>,
    states: Query<&StockMarker>,
    mut texts: Query<&mut Text>,
) {
    for (object, stock, pickable) in &stocks {
        if !stock.is_changed() {
            continue;
        }
        let label = stock_marker_text(&stock, &data);
        match (label, markers.0.get(&object).copied()) {
            (None, Some(marker)) => {
                commands.entity(marker).despawn();
                markers.0.remove(&object);
            }
            (Some(label), Some(marker)) => {
                if let Ok(state) = states.get(marker)
                    && let Ok(mut text) = texts.get_mut(state.text)
                    && text.0 != label
                {
                    text.0 = label;
                }
            }
            (Some(label), None) => {
                let height = pickable.map_or(1.5, |p| p.max.y) + 0.35;
                let text = commands
                    .spawn((
                        Text::new(label),
                        font(15.0, 700),
                        TextColor(Color::WHITE),
                        Pickable::IGNORE,
                    ))
                    .id();
                let marker = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            padding: UiRect::axes(px(8), px(3)),
                            border: UiRect::all(px(2)),
                            border_radius: BorderRadius::all(px(6)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.78, 0.16, 0.12, 0.92)),
                        BorderColor::all(Color::srgb(1.0, 0.85, 0.75)),
                        WorldAnchor {
                            target: object,
                            height,
                        },
                        GlobalZIndex(-11),
                        Visibility::Hidden,
                        Pickable::IGNORE,
                    ))
                    .add_child(text)
                    .id();
                commands.entity(marker).insert(StockMarker { text });
                markers.0.insert(object, marker);
            }
            (None, None) => {}
        }
    }
    // Objects that went away.
    markers.0.retain(|object, marker| {
        if stocks.contains(*object) {
            return true;
        }
        commands.entity(*marker).despawn();
        false
    });
}

/// Moves every anchored label over its target, hiding it when the target is
/// hidden, behind the camera, or out of sight behind a wall, an upper floor,
/// an object or a ship.
pub(crate) fn place_anchors(
    ui_scale: Option<Res<UiScale>>,
    grid: Res<grid::Grid>,
    display: Res<crate::WallDisplay>,
    view: Option<Res<camera::ViewLevel>>,
    shield: Option<Res<LabelShield>>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    targets: Query<(&GlobalTransform, &InheritedVisibility)>,
    blockers: Query<(
        Entity,
        &GlobalTransform,
        &crate::Pickable3d,
        &InheritedVisibility,
    )>,
    mut anchors: Query<(
        &WorldAnchor,
        Option<&AnchorPoint>,
        Option<&AnchorOffset>,
        &mut Node,
        &mut Visibility,
        &ComputedNode,
    )>,
) {
    let Some((camera, camera_transform)) = cameras.iter().next() else {
        return;
    };
    let eye = camera_transform.translation();
    let top_level = view.map_or(0, |v| v.current);
    let wall_height = display.height();
    // Objects and ships that can hide a label, in world space.
    let boxes: Vec<(Entity, Transform, crate::Pickable3d)> = blockers
        .iter()
        .filter(|(_, _, pickable, shown)| {
            shown.get() && pickable.enabled && pickable.kind != crate::PickKind::Peon
        })
        .map(|(entity, global, pickable, _)| (entity, global.compute_transform(), *pickable))
        .collect();
    // Viewport positions are in logical pixels; UI positions are scaled.
    let scale = ui_scale.map_or(1.0, |s| s.0).max(0.01);
    for (anchor, base, offset, mut node, mut visibility, computed) in &mut anchors {
        let placed = targets.get(anchor.target).ok().and_then(|(target, shown)| {
            if !shown.get() {
                return None;
            }
            let point = base.map_or_else(|| target.translation(), |point| point.0) + Vec3::Y * anchor.height;
            if crate::occlusion::wall_between(&grid, eye, point, wall_height, top_level)
                || crate::occlusion::floor_between(&grid, eye, point, top_level)
                || crate::occlusion::box_between(
                    eye,
                    point,
                    boxes
                        .iter()
                        .filter(|(entity, ..)| *entity != anchor.target)
                        .map(|(_, transform, pickable)| (transform, pickable)),
                )
            {
                return None;
            }
            camera
                .world_to_viewport(camera_transform, point)
                .ok()
                .map(|p| p / scale)
        });
        let Some(screen) = placed else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let screen = screen + offset.map_or(Vec2::ZERO, |o| o.0);
        let size = computed.size() * computed.inverse_scale_factor();
        let rect = Rect::from_corners(
            Vec2::new(screen.x - size.x * 0.5, screen.y - size.y),
            Vec2::new(screen.x + size.x * 0.5, screen.y),
        );
        if shield
            .as_ref()
            .is_some_and(|s| s.0.iter().any(|r| !r.intersect(rect).is_empty()))
        {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        let left = px(screen.x - size.x * 0.5);
        let top = px(screen.y - size.y);
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
        // Wait one layout pass for the size before showing.
        let wanted = if size.x > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
    }
}
