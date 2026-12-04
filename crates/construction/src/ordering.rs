//! Server-owned queue edits; clients only request a change.
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use protocol::build::{Blueprint, BuildOrder, ReorderBuild};
use crate::BlueprintJob;

pub(super) fn install(app: &mut App) {
    app.replicate::<BuildOrder>()
        .add_client_message::<ReorderBuild>(Channel::Ordered)
        .add_systems(PostUpdate, reorder.run_if(net::is_server))
        .add_systems(FixedPreUpdate, sync.run_if(net::is_server));
}
fn reorder(
    mut commands: Commands,
    mut requests: MessageReader<FromClient<ReorderBuild>>,
    blueprints: Query<(Entity, &Blueprint, Option<&BuildOrder>)>,
) {
    let mut ranks: std::collections::HashMap<Entity, i64> = blueprints.iter()
        .map(|(e, _, rank)| (e, rank.copied().unwrap_or_default().0)).collect();
    for request in requests.read() {
        let Some((entity, _, _)) = blueprints.iter().find(|(_, blueprint, _)| {
            blueprint.work.planned_object() == Some(&request.message.object)
        }) else { continue };
        let rank = if request.message.first {
            ranks.values().copied().max().unwrap_or(0).max(0).saturating_add(1)
        } else {
            ranks.values().copied().min().unwrap_or(0).min(0).saturating_sub(1)
        };
        ranks.insert(entity, rank);
        commands.entity(entity).insert(BuildOrder(rank));
    }
}
fn sync(blueprints: Query<(&BlueprintJob, &BuildOrder)>, mut board: ResMut<jobs::JobBoard>) {
    board.set_build_order(blueprints.iter().map(|(job, rank)| (job.0, rank.0)));
}
