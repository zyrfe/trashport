//! A shelf's inline catalog. Choices refer to the cabinet that opened it.
use crate::style::*;
use bevy::prelude::*;
use bevy::ui_widgets::Activate;
use protocol::build::PlacedObject;
use protocol::defs::GameData;
use protocol::economy::{EconomyCommand, Stock};

#[derive(Component)]
struct Catalog;
#[derive(Component)]
struct Open {
    cabinet: Entity,
    slot: usize,
    catalog: Entity,
}
#[derive(Component)]
struct Pick {
    cabinet: Entity,
    slot: usize,
    catalog: Entity,
    good: String,
}

pub(crate) fn shelf(parent: &mut ChildSpawnerCommands, cabinet: Entity, slot: usize) {
    parent
        .spawn((column(4.0), Pickable::IGNORE))
        .with_children(|row| {
            let catalog = row.spawn((Catalog, column(3.0), Pickable::IGNORE)).id();
            row.spawn(button(
                "Choose shelf item…",
                SMALL,
                Open {
                    cabinet,
                    slot,
                    catalog,
                },
            ));
        });
}

pub(crate) fn install(app: &mut App) {
    app.add_observer(activate);
}
fn activate(
    event: On<Activate>,
    mut commands: Commands,
    opens: Query<&Open>,
    picks: Query<&Pick>,
    catalogs: Query<Option<&Children>, With<Catalog>>,
    stocks: Query<(&PlacedObject, &Stock)>,
    data: Res<GameData>,
    mut send: MessageWriter<EconomyCommand>,
) {
    if let Ok(pick) = picks.get(event.entity) {
        if let Ok((object, _)) = stocks.get(pick.cabinet) {
            send.write(EconomyCommand::SetShelfGood {
                object: object.origin,
                slot: pick.slot,
                good: pick.good.clone(),
            });
        }
        commands.entity(pick.catalog).despawn_related::<Children>();
        return;
    }
    let Ok(open) = opens.get(event.entity) else {
        return;
    };
    if catalogs
        .get(open.catalog)
        .is_ok_and(|children| children.is_some())
    {
        commands.entity(open.catalog).despawn_related::<Children>();
        return;
    }
    let Ok((object, stock)) = stocks.get(open.cabinet) else {
        return;
    };
    let Some(kind) = data.object(&object.def).and_then(|d| d.cabinet_kind()) else {
        return;
    };
    commands.entity(open.catalog).with_children(|list| {
        list.spawn(text_colored(
            "Switches after current stock sells out.",
            SMALL,
            500,
            MUTED,
        ));
        for good in data.goods.iter().filter(|g| g.kind == kind) {
            if stock.slots.iter().enumerate().any(|(i, s)| {
                i != open.slot && (s.good == good.id || s.next_good.as_ref() == Some(&good.id))
            }) {
                continue;
            }
            let favorites: Vec<_> = good
                .favorites
                .iter()
                .filter_map(|id| {
                    data.species
                        .iter()
                        .find(|s| &s.id == id)
                        .map(|s| s.name.as_str())
                })
                .collect();
            let mut label = good.name.clone();
            if !favorites.is_empty() {
                label.push_str(&format!(" · liked by {}", favorites.join(", ")));
            }
            if stock
                .slots
                .get(open.slot)
                .is_some_and(|s| s.good == good.id)
            {
                label.push_str(" · current");
            }
            list.spawn(button(
                label,
                SMALL,
                Pick {
                    cabinet: open.cabinet,
                    slot: open.slot,
                    catalog: open.catalog,
                    good: good.id.clone(),
                },
            ));
        }
    });
}
