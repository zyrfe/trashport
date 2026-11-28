//! Where to look, for the guide's focused step: its [`Pointer`] turned into
//! something visible, one highlight at a time.
//!
//! - A placed object, or the nearest object of a kind that still needs the
//!   fix (a drink cabinet priced above fair, a tank with restocking off):
//!   a gently bouncing marker over it, drawn whatever stands in front so it
//!   can be found, with "Level 1" when it is on a level not shown; when it
//!   is off screen, an arrow at the edge of the screen pointing its way.
//!   "Show me" on the step takes the camera there and selects it.
//! - A HUD panel or a build tool: a soft pulsing outline on its button,
//!   and once the tool is open, on the entry to choose in it.
//! - An inspector control: with the right object's inspector open, the
//!   outline goes on the control (the price stepper, auto-restock,
//!   restock now, the landing fee); otherwise the marker points at the
//!   object.
//!
//! Nothing here takes clicks.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use buildtools::{ActiveTool, RoomTool, Selection, Tool};
use camera::{FocusCamera, OrbitCamera, ViewLevel};
use protocol::build::PlacedObject;
use protocol::coords::Level;
use protocol::defs::{GameData, ObjectKind};
use protocol::economy::Stock;
use protocol::grime::Bin;
use protocol::wear::OutOfOrder;

use crate::guide::{ControlTarget, GuideFocus, HudTarget, Pointer, ToolTarget};
use crate::inspector::{
    AutoRestockToggle, InspectorPanel, PanelShape, RestockButton, StepTarget, Stepper,
};
use crate::panels::PanelFlags;
use crate::style::*;

/// The colour of guide highlights.
pub const HIGHLIGHT: Color = Color::srgb(0.38, 0.86, 0.96);

/// What the focused step points at, worked out this frame.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct ResolvedPointer {
    /// The object to mark in the world.
    pub object: Option<Entity>,
    /// Where its marker floats, in the world.
    pub anchor: Option<Vec3>,
    /// The object's level.
    pub level: Level,
    /// What it is called, for the marker.
    pub label: String,
    /// The button or control to outline.
    pub outline: Option<Entity>,
}

/// "Show me": the camera goes to the focused step's object and selects it.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct ShowMe;

/// An object the pointer could choose.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub entity: Entity,
    pub object: &'a PlacedObject,
    pub stock: Option<&'a Stock>,
    pub broken: bool,
    pub bin: Option<&'a Bin>,
    pub unreachable: bool,
}

/// The first stock slot that needs `control`'s fix, if any.
pub fn slot_needing(control: ControlTarget, stock: &Stock, data: &GameData) -> Option<usize> {
    stock.slots.iter().position(|slot| match control {
        ControlTarget::Price => data
            .good(&slot.good)
            .is_some_and(|good| slot.price > good.fair_price),
        ControlTarget::AutoRestock => !slot.auto_restock,
        ControlTarget::RestockNow => slot.units == 0 && slot.incoming == 0,
        ControlTarget::LandingFee => false,
    })
}

/// Whether a candidate still needs what the step asks for, as far as the
/// client can tell.
pub fn needs_fix(candidate: &Candidate, control: Option<ControlTarget>, data: &GameData) -> bool {
    match control {
        Some(ControlTarget::LandingFee) => true,
        Some(control) => candidate
            .stock
            .is_some_and(|stock| slot_needing(control, stock, data).is_some()),
        None => {
            candidate.broken
                || candidate.unreachable
                || candidate.bin.is_some_and(|bin| bin.is_full())
                || candidate.stock.is_some_and(|stock| {
                    stock
                        .slots
                        .iter()
                        .any(|slot| slot.units == 0 && slot.incoming == 0 && !slot.auto_restock)
                        || slot_needing(ControlTarget::Price, stock, data).is_some()
                })
        }
    }
}

/// Whether a candidate is one a pointer means: the object on its tile, an
/// object of its kind, or for a bare control, an object the control is on.
pub fn matches(pointer: &Pointer, candidate: &Candidate, data: &GameData) -> bool {
    match pointer {
        Pointer::Object(tile) => candidate.object.covers(*tile),
        Pointer::Kind(kind) => candidate.object.def == *kind,
        Pointer::Control {
            object: Some(object),
            ..
        } => matches(object, candidate, data),
        Pointer::Control {
            control: ControlTarget::LandingFee,
            object: None,
        } => data
            .object(&candidate.object.def)
            .is_some_and(|def| def.kind == ObjectKind::LandingPad),
        Pointer::Control { object: None, .. } => {
            candidate.stock.is_some_and(|stock| !stock.slots.is_empty())
        }
        _ => false,
    }
}

/// Whether `candidate` is another object of the same kind as the one a
/// control's pointer names, and needs the same fix: its inspector is just
/// as good a place to show the control.
pub fn same_kind_needing(
    pointer: &Pointer,
    candidate: &Candidate,
    candidates: &[Candidate],
    data: &GameData,
) -> bool {
    let Pointer::Control {
        control,
        object: Some(object),
    } = pointer
    else {
        return false;
    };
    let Pointer::Object(tile) = object.as_ref() else {
        return false;
    };
    candidates
        .iter()
        .find(|c| c.object.covers(*tile))
        .is_some_and(|named| {
            named.object.def == candidate.object.def && needs_fix(candidate, Some(*control), data)
        })
}

/// The object a pointer means among `candidates`: one that still needs the
/// fix, nearest to `focus` (the camera's, in tiles `x, z`), or failing
/// that the nearest.
pub fn choose(
    pointer: &Pointer,
    candidates: &[Candidate],
    focus: Vec2,
    data: &GameData,
) -> Option<Entity> {
    let control = match pointer {
        Pointer::Control { control, .. } => Some(*control),
        _ => None,
    };
    candidates
        .iter()
        .filter(|c| matches(pointer, c, data))
        .min_by(|a, b| {
            let key = |c: &Candidate| {
                let at = c.object.center();
                (
                    !needs_fix(c, control, data),
                    Vec2::new(at.x, at.z).distance_squared(focus),
                )
            };
            let (a, b) = (key(a), key(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .map(|c| c.entity)
}

/// The buttons a pointer can outline.
#[derive(SystemParam)]
pub(crate) struct Targets<'w, 's> {
    hud: Query<
        'w,
        's,
        (
            Entity,
            Has<crate::hud::StaffButton>,
            Has<crate::hud::ResearchButton>,
            Has<crate::hud::LedgerButton>,
            Has<crate::hud::RoomsButton>,
            Has<crate::hud::ClassChip>,
            Has<crate::hud::OverlayButton>,
            Has<crate::sign::SignBoard>,
        ),
    >,
    tools: Query<'w, 's, (Entity, &'static crate::toolbar::ToolButton)>,
    choices: Query<'w, 's, (Entity, &'static crate::toolbar::Choice)>,
    steppers: Query<'w, 's, (&'static Stepper, &'static ChildOf)>,
    toggles: Query<'w, 's, (Entity, &'static AutoRestockToggle)>,
    restocks: Query<'w, 's, (Entity, &'static RestockButton)>,
    inspector: Query<'w, 's, &'static InspectorPanel>,
}

impl Targets<'_, '_> {
    fn hud(&self, target: HudTarget) -> Option<Entity> {
        self.hud
            .iter()
            .find(|(_, staff, research, ledger, rooms, port, overlay, sign)| match target {
                HudTarget::Staff => *staff,
                HudTarget::Research => *research,
                HudTarget::Ledger => *ledger,
                HudTarget::Rooms => *rooms,
                HudTarget::Port => *port,
                HudTarget::Overlay => *overlay,
                HudTarget::Sign => *sign,
            })
            .map(|(entity, ..)| entity)
    }

    fn tool(&self, tool: Tool) -> Option<Entity> {
        self.tools
            .iter()
            .find(|(_, button)| button.0 == tool)
            .map(|(entity, _)| entity)
    }

    fn choice(&self, wanted: &crate::toolbar::Choice) -> Option<Entity> {
        self.choices
            .iter()
            .find(|(_, choice)| *choice == wanted)
            .map(|(entity, _)| entity)
    }

    /// The row holding a stepper's buttons and value.
    fn stepper_row(&self, target: StepTarget) -> Option<Entity> {
        self.steppers
            .iter()
            .find(|(stepper, _)| stepper.target == target)
            .map(|(_, parent)| parent.parent())
    }

    fn shown(&self) -> PanelShape {
        self.inspector
            .iter()
            .next()
            .map_or(PanelShape::Empty, |panel| panel.shape.clone())
    }
}

/// Works out what the focused step points at.
pub(crate) fn resolve_pointer(
    focus: Res<GuideFocus>,
    data: Res<GameData>,
    selection: Res<Selection>,
    unreachable: Option<Res<view::reach::Unreachable>>,
    active: Res<ActiveTool>,
    room_tool: Res<RoomTool>,
    panels: PanelFlags,
    overlay: Res<view::surface::TileOverlay>,
    settings: Option<Res<protocol::economy::PortSettings>>,
    view: Res<ViewLevel>,
    cameras: Query<&OrbitCamera>,
    objects: Query<(
        Entity,
        &PlacedObject,
        Option<&Stock>,
        Has<OutOfOrder>,
        Option<&Bin>,
        Option<&view::Pickable3d>,
    )>,
    targets: Targets,
    mut resolved: ResMut<ResolvedPointer>,
) {
    let mut next = ResolvedPointer::default();
    let pointer = &focus.pointer;
    match pointer {
        Pointer::None => {}
        Pointer::Hud(target) => {
            let open = match target {
                HudTarget::Staff => panels.staff.open,
                HudTarget::Research => panels.research.open,
                HudTarget::Ledger => panels.ledger.0,
                HudTarget::Rooms => panels.rooms.open,
                HudTarget::Port => panels.port.open,
                HudTarget::Overlay => overlay.channel.is_some(),
                // Pointed at while it still says closed.
                HudTarget::Sign => settings.is_none_or(|s| s.open),
            };
            if !open {
                next.outline = targets.hud(*target);
            }
        }
        Pointer::Tool(target) => {
            let tool = match target {
                ToolTarget::Floor => Tool::Floor,
                ToolTarget::Wall => Tool::Wall,
                ToolTarget::Objects(_) => Tool::Object,
                ToolTarget::Rooms(_) => Tool::Rooms,
                ToolTarget::Bulldoze => Tool::Bulldoze,
            };
            next.outline = if active.tool != tool {
                targets.tool(tool)
            } else {
                match target {
                    ToolTarget::Objects(Some(id)) if active.object.as_deref() != Some(id) => {
                        targets.choice(&crate::toolbar::Choice::Object(id.clone()))
                    }
                    ToolTarget::Rooms(Some(id)) if room_tool.kind.as_deref() != Some(id) => {
                        targets.choice(&crate::toolbar::Choice::Room(id.clone()))
                    }
                    _ => None,
                }
            };
        }
        Pointer::Object(_) | Pointer::Kind(_) | Pointer::Control { .. } => {
            let candidates: Vec<Candidate> = objects
                .iter()
                .map(|(entity, object, stock, broken, bin, _)| Candidate {
                    entity,
                    object,
                    stock,
                    broken,
                    bin,
                    unreachable: unreachable.as_ref().is_some_and(|u| u.contains(entity)),
                })
                .collect();
            let control = match pointer {
                Pointer::Control { control, .. } => Some(*control),
                _ => None,
            };
            // With the right object's inspector open, outline the control.
            let selected = selection
                .entity
                .and_then(|entity| candidates.iter().find(|c| c.entity == entity))
                .filter(|c| {
                    matches(pointer, c, &data)
                        || same_kind_needing(pointer, c, &candidates, &data)
                });
            let control_row = match (control, selected) {
                (Some(control), Some(candidate)) => {
                    control_entity(control, candidate, &targets, &data)
                }
                _ => None,
            };
            if control_row.is_some() {
                next.outline = control_row;
            } else {
                let camera_focus = cameras
                    .iter()
                    .next()
                    .map_or(Vec2::ZERO, |c| Vec2::new(c.target.focus.x, c.target.focus.z));
                if let Some(entity) = choose(pointer, &candidates, camera_focus, &data)
                    && let Ok((_, object, stock, broken, bin, pickable)) = objects.get(entity)
                {
                    let mut top = pickable.map_or(1.6, |p| p.max.y);
                    // Above the object's own marks: sold out or empty, out
                    // of order, a full bin.
                    let marked = broken
                        || bin.is_some_and(|b| b.is_full())
                        || stock.is_some_and(|s| s.slots.iter().any(|slot| slot.units == 0));
                    if marked {
                        top += if broken { 1.4 } else { 0.8 };
                    }
                    // Above its "can't be reached" mark, which floats over
                    // the walls round it.
                    if unreachable.as_ref().is_some_and(|u| u.contains(entity)) {
                        top = top.max(protocol::coords::WALL_HEIGHT + 0.9);
                    }
                    next.object = Some(entity);
                    next.level = object.origin.level;
                    next.anchor = Some(object.center() + Vec3::Y * (top + 0.35));
                    let name = data
                        .object(&object.def)
                        .map_or(object.def.clone(), |d| d.name.clone());
                    next.label = if object.origin.level > view.current {
                        format!("{name} \u{00B7} Level {}", object.origin.level)
                    } else {
                        name
                    };
                }
            }
        }
    }
    resolved.set_if_neq(next);
}

/// The control to outline in an open inspector showing `candidate`.
fn control_entity(
    control: ControlTarget,
    candidate: &Candidate,
    targets: &Targets,
    data: &GameData,
) -> Option<Entity> {
    let shape = targets.shown();
    if shape.entity() != Some(candidate.entity) {
        return None;
    }
    let slot = candidate
        .stock
        .map(|stock| slot_needing(control, stock, data).unwrap_or(0))
        .unwrap_or(0);
    match (control, shape) {
        (ControlTarget::Price, PanelShape::Pump { .. }) => targets.stepper_row(StepTarget::Fuel),
        (ControlTarget::Price, PanelShape::Stock { .. }) => {
            targets.stepper_row(StepTarget::Slot(slot))
        }
        (ControlTarget::LandingFee, PanelShape::Pad { .. }) => {
            targets.stepper_row(StepTarget::LandingFee)
        }
        (ControlTarget::AutoRestock, PanelShape::Stock { .. }) => targets
            .toggles
            .iter()
            .find(|(_, toggle)| toggle.0 == slot)
            .map(|(entity, _)| entity),
        (ControlTarget::RestockNow, PanelShape::Stock { .. }) => targets
            .restocks
            .iter()
            .find(|(_, button)| button.0 == slot)
            .map(|(entity, _)| entity),
        _ => None,
    }
}

/// "Show me": aims the camera at the object and selects it.
pub(crate) fn apply_show_me(
    mut requests: MessageReader<ShowMe>,
    resolved: Res<ResolvedPointer>,
    cameras: Query<&OrbitCamera>,
    mut selection: ResMut<Selection>,
    mut focus: MessageWriter<FocusCamera>,
) {
    if requests.read().count() == 0 {
        return;
    }
    let (Some(entity), Some(anchor)) = (resolved.object, resolved.anchor) else {
        return;
    };
    let distance = cameras
        .iter()
        .next()
        .map_or(30.0, |c| c.target.distance.min(30.0));
    focus.write(FocusCamera {
        focus: Some(Vec2::new(anchor.x, anchor.z)),
        level: Some(resolved.level),
        distance: Some(distance),
        ..default()
    });
    selection.entity = Some(entity);
}

/// The marker over the object and the arrow at the screen's edge.
#[derive(Component)]
pub(crate) struct PointerMarker {
    label: Entity,
}
#[derive(Component)]
pub(crate) struct EdgeArrow {
    glyph: Entity,
    label: Entity,
}

pub(crate) fn spawn_pointer(mut commands: Commands) {
    let label = commands
        .spawn((
            Text::new(""),
            font(13.5, 800),
            TextColor(TEXT_DARK),
            Pickable::IGNORE,
        ))
        .id();
    let pill = commands
        .spawn((
            Node {
                padding: UiRect::axes(px(8), px(2)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(HIGHLIGHT),
            BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.4), px(0), px(2), px(0), px(6)),
            Pickable::IGNORE,
        ))
        .add_child(label)
        .id();
    let arrow = commands
        .spawn((
            Text::new("\u{25BC}"),
            symbol_font(26.0),
            TextColor(HIGHLIGHT),
            TextShadow {
                offset: Vec2::new(0.0, 2.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.6),
            },
            Pickable::IGNORE,
        ))
        .id();
    commands
        .spawn((
            PointerMarker { label },
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(0),
                ..default()
            },
            GlobalZIndex(2),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .add_children(&[pill, arrow]);
    let glyph = commands
        .spawn((
            Text::new("\u{2192}"),
            symbol_font(38.0),
            TextColor(TEXT_DARK),
            UiTransform::IDENTITY,
            Pickable::IGNORE,
        ))
        .id();
    let disc = commands
        .spawn((
            Node {
                width: px(52),
                height: px(52),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(HIGHLIGHT),
            BorderColor::all(Color::WHITE),
            BoxShadow::new(Color::srgba(0.0, 0.0, 0.0, 0.4), px(0), px(2), px(0), px(8)),
            Pickable::IGNORE,
        ))
        .add_child(glyph)
        .id();
    let edge_label = commands
        .spawn((
            Text::new(""),
            font(12.5, 800),
            TextColor(TEXT),
            TextShadow {
                offset: Vec2::new(0.0, 1.5),
                color: Color::srgba(0.0, 0.0, 0.0, 0.8),
            },
            Pickable::IGNORE,
        ))
        .id();
    commands
        .spawn((
            EdgeArrow {
                glyph,
                label: edge_label,
            },
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(2),
                ..default()
            },
            GlobalZIndex(2),
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .add_children(&[disc, edge_label]);
}

/// Keeps clear of the HUD at the top and the toolbar at the bottom, in
/// logical pixels.
const EDGE_MARGIN: (f32, f32, f32, f32) = (24.0, 24.0, 160.0, 160.0);

/// Where the edge arrow sits for a target in direction `dir` from the
/// middle of a screen `size` logical pixels big, and the arrow's angle.
pub fn edge_position(size: Vec2, dir: Vec2) -> (Vec2, f32) {
    let (left, right, top, bottom) = EDGE_MARGIN;
    let min = Vec2::new(left, top.min(size.y * 0.3));
    let max = Vec2::new(size.x - right, size.y - bottom.min(size.y * 0.3));
    let center = (min + max) * 0.5;
    let half = (max - min) * 0.5;
    let dir = if dir.length_squared() < 1e-6 {
        Vec2::Y
    } else {
        dir.normalize()
    };
    let tx = if dir.x.abs() > 1e-6 {
        half.x / dir.x.abs()
    } else {
        f32::MAX
    };
    let ty = if dir.y.abs() > 1e-6 {
        half.y / dir.y.abs()
    } else {
        f32::MAX
    };
    (center + dir * tx.min(ty), dir.y.atan2(dir.x))
}

/// Places the marker over the object, or the arrow at the screen's edge
/// when the object is off screen; and pulses the outline.
pub(crate) fn draw_pointer(
    mut commands: Commands,
    time: Res<Time<Real>>,
    ui_scale: Res<UiScale>,
    resolved: Res<ResolvedPointer>,
    cameras: Query<(&Camera, &GlobalTransform), With<OrbitCamera>>,
    mut markers: Query<
        (&PointerMarker, &mut Node, &mut Visibility, &ComputedNode),
        Without<EdgeArrow>,
    >,
    mut arrows: Query<
        (&EdgeArrow, &mut Node, &mut Visibility, &ComputedNode),
        Without<PointerMarker>,
    >,
    mut texts: Query<&mut Text>,
    mut transforms: Query<&mut UiTransform>,
    mut outlines: Query<&mut Outline>,
    mut outlined: Local<Option<Entity>>,
) {
    let t = time.elapsed_secs();
    // The outline: on the new target, off the old one.
    if *outlined != resolved.outline {
        if let Some(old) = outlined.take()
            && let Ok(mut entity) = commands.get_entity(old)
        {
            entity.try_remove::<Outline>();
        }
        if let Some(new) = resolved.outline {
            commands
                .entity(new)
                .insert(Outline::new(px(3), px(2), HIGHLIGHT));
        }
        *outlined = resolved.outline;
    }
    if let Some(target) = resolved.outline
        && let Ok(mut outline) = outlines.get_mut(target)
    {
        let pulse = 0.55 + 0.45 * (t * 3.2).sin();
        outline.color = HIGHLIGHT.with_alpha(pulse);
        outline.width = px(2.0 + pulse * 1.5);
    }

    let scale = ui_scale.0.max(0.01);
    let camera = cameras.iter().next();
    let mut on_screen: Option<Vec2> = None;
    let mut edge: Option<(Vec2, f32)> = None;
    if let (Some(anchor), Some((camera, transform))) = (resolved.anchor, camera) {
        let size = camera
            .logical_viewport_size()
            .unwrap_or(Vec2::new(1600.0, 900.0))
            / scale;
        let projected = camera
            .world_to_viewport(transform, anchor)
            .ok()
            .map(|p| p / scale);
        let (left, right, top, bottom) = EDGE_MARGIN;
        let inside = projected.filter(|p| {
            p.x >= left * 0.5
                && p.x <= size.x - right * 0.5
                && p.y >= top * 0.45
                && p.y <= size.y - bottom * 0.45
        });
        match inside {
            Some(p) => on_screen = Some(p),
            None => {
                let dir = match projected {
                    Some(p) => p - size * 0.5,
                    None => {
                        let local = transform.affine().inverse().transform_point3(anchor);
                        Vec2::new(local.x, -local.y)
                    }
                };
                edge = Some(edge_position(size, dir));
            }
        }
    }
    for (marker, mut node, mut visibility, computed) in &mut markers {
        let Some(at) = on_screen else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if let Ok(mut text) = texts.get_mut(marker.label)
            && text.0 != resolved.label
        {
            text.0 = resolved.label.clone();
        }
        let size = computed.size() * computed.inverse_scale_factor();
        // A gentle bob.
        let bob = 5.0 * (0.5 + 0.5 * (t * 3.0).sin());
        let left = px(at.x - size.x * 0.5);
        let top = px(at.y - size.y - bob);
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
        visibility.set_if_neq(if size.x > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (arrow, mut node, mut visibility, computed) in &mut arrows {
        let Some((at, angle)) = edge else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        if let Ok(mut text) = texts.get_mut(arrow.label)
            && text.0 != resolved.label
        {
            text.0 = resolved.label.clone();
        }
        if let Ok(mut transform) = transforms.get_mut(arrow.glyph) {
            let rotation = Rot2::radians(angle);
            if transform.rotation != rotation {
                transform.rotation = rotation;
            }
        }
        let size = computed.size() * computed.inverse_scale_factor();
        // Nudged towards the target and back.
        let nudge = Vec2::from_angle(angle) * 4.0 * (0.5 + 0.5 * (t * 3.0).sin());
        let at = at + nudge;
        // Keep the whole arrow and its label on screen.
        let screen = camera
            .and_then(|(camera, _)| camera.logical_viewport_size())
            .unwrap_or(Vec2::new(1600.0, 900.0))
            / scale;
        let x = (at.x - size.x * 0.5).clamp(8.0, (screen.x - size.x - 8.0).max(8.0));
        let left = px(x);
        let top = px(at.y - 26.0);
        if node.left != left {
            node.left = left;
        }
        if node.top != top {
            node.top = top;
        }
        visibility.set_if_neq(if size.x > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_arrow_sits_on_the_side_the_target_is() {
        let size = Vec2::new(1200.0, 750.0);
        let (at, angle) = edge_position(size, Vec2::new(1.0, 0.0));
        assert!((at.x - (size.x - 24.0)).abs() < 0.5, "{at}");
        assert!(angle.abs() < 1e-4);
        let (at, _) = edge_position(size, Vec2::new(0.0, -1.0));
        assert!(at.y < 200.0, "{at}");
        let (at, _) = edge_position(size, Vec2::new(-3.0, 1.0));
        assert!(at.x < 30.0, "{at}");
    }
}
