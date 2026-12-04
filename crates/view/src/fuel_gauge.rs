//! The tank model's needle pivots about local +Z, starting at the red end of the dial.

use bevy::{prelude::*, world_serialization::WorldInstanceReady};
use protocol::{
    build::PlacedObject,
    defs::GameData,
    economy::{GoodKind, Stock},
};

#[derive(Component)]
pub(crate) struct FuelGaugeNeedle {
    tank: Entity,
}

pub(crate) fn bind_needle(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    objects: Query<(), With<PlacedObject>>,
    children: Query<&Children>,
    names: Query<&Name>,
) {
    let Ok(parent) = parents.get(ready.entity) else {
        return;
    };
    let tank = parent.parent();
    if objects.contains(tank) {
        for node in children.iter_descendants(ready.entity) {
            if names
                .get(node)
                .is_ok_and(|name| name.as_str() == "fuel_level_needle")
            {
                commands.entity(node).insert(FuelGaugeNeedle { tank });
            }
        }
    }
}

pub(crate) fn update_needles(
    data: Res<GameData>,
    stocks: Query<&Stock>,
    mut needles: Query<(&FuelGaugeNeedle, &mut Transform)>,
) {
    for (needle, mut transform) in &mut needles {
        let mut units = 0u64;
        let mut capacity = 0u64;
        if let Ok(stock) = stocks.get(needle.tank) {
            for slot in &stock.slots {
                if data
                    .good(&slot.good)
                    .is_some_and(|good| good.kind == GoodKind::Fuel)
                {
                    units += u64::from(slot.units.min(slot.capacity));
                    capacity += u64::from(slot.capacity);
                }
            }
        }
        let fraction = units as f32 / capacity.max(1) as f32;
        let rotation = Quat::from_rotation_z(-std::f32::consts::PI * fraction);
        if transform.rotation != rotation {
            transform.rotation = rotation;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::economy::{Money, StockSlot};

    #[test]
    fn dial_tracks_delivered_fuel_and_current_capacity() {
        let data = content::load_game_data(&content::find_assets_root().unwrap()).unwrap();
        let mut app = App::new();
        app.insert_resource(data)
            .add_systems(Update, update_needles);
        let tank = app.world_mut().spawn_empty().id();
        let pivot = Vec3::new(-0.5, 1.32, 0.872);
        let needle = app
            .world_mut()
            .spawn((FuelGaugeNeedle { tank }, Transform::from_translation(pivot)))
            .id();
        app.update(); // Stock can replicate after the model.
        assert_eq!(
            app.world().get::<Transform>(needle).unwrap().rotation,
            Quat::IDENTITY
        );
        app.world_mut().entity_mut(tank).insert(Stock {
            slots: vec![StockSlot {
                good: "hyperdiesel".into(),
                units: 0,
                capacity: 1500,
                incoming: 1500,
                price: Money::ZERO,
                due: Some(100),
                auto_restock: true,
                cannot_afford: false,
                next_good: None,
            }],
        });
        for (units, capacity, degrees) in [
            (0, 1500, 0.0_f32),
            (1500, 1500, -180.0),
            (750, 1500, -90.0),
            (750, 3000, -45.0),
            (0, 0, 0.0),
        ] {
            let mut stock = app.world_mut().get_mut::<Stock>(tank).unwrap();
            stock.slots[0].units = units;
            stock.slots[0].capacity = capacity;
            app.update();
            let pose = app.world().get::<Transform>(needle).unwrap();
            assert_eq!(pose.translation, pivot);
            assert!(
                pose.rotation
                    .abs_diff_eq(Quat::from_rotation_z(degrees.to_radians()), 1e-5)
            );
        }
    }
}
