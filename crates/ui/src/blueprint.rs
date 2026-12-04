//! Inspect and reorder planned equipment.
use bevy::{prelude::*, ui_widgets::Activate};
use buildtools::Selection;
use protocol::build::{Blueprint, BuildOrder, ReorderBuild};
use protocol::defs::GameData;
use crate::style::*;

#[derive(Component)]
struct BlueprintPanel;
#[derive(Component)]
struct MoveBuild(bool);
#[derive(Component)]
struct CloseBlueprint;

pub(crate) fn install(app: &mut App) {
    app.add_message::<ReorderBuild>().add_systems(Update, show).add_observer(activate);
}
fn show(
    mut commands: Commands,
    selection: Res<Selection>,
    blueprints: Query<(&Blueprint, Option<&BuildOrder>)>,
    data: Res<GameData>,
    panels: Query<Entity, With<BlueprintPanel>>,
    mut last: Local<Option<(Entity, i64)>>,
) {
    let selected = selection.entity.and_then(|entity| {
        let (blueprint, order) = blueprints.get(entity).ok()?;
        let object = blueprint.work.planned_object()?;
        Some((entity, order.copied().unwrap_or_default().0, object, matches!(blueprint.work, protocol::build::BlueprintWork::MoveObject { .. })))
    });
    let key = selected.map(|(entity, rank, _, _)| (entity, rank));
    if *last == key { return; }
    *last = key;
    for panel in &panels { commands.entity(panel).despawn(); }
    let Some((_, rank, object, moving)) = selected else { return };
    let kind = if moving { "Planned move" } else { "Planned" };
    let name = data.object(&object.def).map_or(object.def.as_str(), |d| d.name.as_str());
    let status = if rank > 0 { "Build order: moved toward the front" }
        else if rank < 0 { "Build order: moved toward the back" }
        else { "Build order: normal" };
    commands.spawn((
        BlueprintPanel,
        Node { position_type: PositionType::Absolute, right: px(12), top: px(152),
            width: px(440), padding: UiRect::all(px(16)), row_gap: px(12),
            flex_direction: FlexDirection::Column, border_radius: BorderRadius::all(px(14)), ..default() },
        BackgroundColor(PANEL_SOLID), GlobalZIndex(7),
        children![
            (Node { justify_content: JustifyContent::SpaceBetween, ..default() }, children![
                text_colored(format!("{name} · {kind}"), TITLE, 700, TEXT),
                small_button("×", CloseBlueprint),
            ]),
            text_colored(status, BODY, 400, MUTED),
            text_colored("Applies to the next available build. Required floors and access must be ready first.", SMALL, 400, MUTED),
            (Node { column_gap: px(8), ..default() }, children![
                button("Build first", BODY, MoveBuild(true)),
                button("Build last", BODY, MoveBuild(false)),
            ]),
        ],
    ));
}
fn activate(
    event: On<Activate>,
    moves: Query<&MoveBuild>,
    closes: Query<(), With<CloseBlueprint>>,
    mut selection: ResMut<Selection>,
    blueprints: Query<&Blueprint>,
    mut send: MessageWriter<ReorderBuild>,
) {
    if closes.contains(event.entity) { selection.entity = None; return; }
    let Ok(action) = moves.get(event.entity) else { return };
    let Some(entity) = selection.entity else { return };
    let Ok(blueprint) = blueprints.get(entity) else { return };
    if let Some(object) = blueprint.work.planned_object() {
        send.write(ReorderBuild { object: object.clone(), first: action.0 });
    }
}
