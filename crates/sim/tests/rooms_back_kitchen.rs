//! A back kitchen, end to end on the full simulation: the promenade with
//! its diner's cooking moved into a kitchen behind it (`back-kitchen` in
//! the `slots` tool), played for two days, the first being quiet. The kitchen and the diner both
//! work, the diner sells meals from every cooker in the kitchen and books
//! the takings, and the kitchen's cooks do the cooking.

mod support;

use std::collections::BTreeSet;

use sim::build::ObjectIndex;
use sim::peons::life::RoomLife;
use sim::protocol::economy::{RoomLedger, Sold};
use sim::protocol::peons::StaffRoster;
use sim::rooms::Rooms;
use support::*;

#[test]
fn a_promenade_diner_runs_on_its_back_kitchen() {
    let mut app = BACK_KITCHEN.build_new(0);
    let diner = room_at(&app, 17, 38);
    let kitchen = room_at(&app, 17, 34);
    let kitchen_objects: BTreeSet<_> = app
        .world()
        .resource::<Rooms>()
        .objects(kitchen)
        .iter()
        .copied()
        .collect();
    let mut sold_from_kitchen = BTreeSet::new();
    let mut cursor = app
        .world()
        .resource::<bevy::ecs::message::Messages<Sold>>()
        .get_cursor();
    play(&mut app, BACK_KITCHEN, 2, |app, _| {
        let sold = app.world().resource::<bevy::ecs::message::Messages<Sold>>();
        for sale in cursor.read(sold) {
            if kitchen_objects.contains(&sale.object) {
                sold_from_kitchen.insert(sale.object);
            }
        }
    });

    let rooms = app.world().resource::<Rooms>();
    assert!(rooms.get(kitchen).unwrap().is_working(), "{:?}", rooms.status(kitchen));
    assert!(rooms.get(diner).unwrap().is_working(), "{:?}", rooms.status(diner));
    assert_eq!(rooms.get(diner).unwrap().kitchen(), Some(kitchen));
    assert!(
        rooms.objects_tagged(diner, "cooker").is_empty(),
        "the diner has no cooker of its own"
    );
    let roster = app.world().resource::<StaffRoster>();
    assert_eq!(roster.assigned_to(kitchen).count(), 2, "two cooks in the kitchen");

    let stats = app.world().resource::<RoomLife>().stats.clone();
    println!(
        "back kitchen, two days: ordered {}, cooked {}, served {}, eaten seated {}, from {} cookers",
        stats.meals_ordered,
        stats.meals_cooked,
        stats.meals_served,
        stats.meals_eaten_seated,
        sold_from_kitchen.len()
    );
    assert!(stats.meals_cooked >= 10, "{stats:?}");
    assert!(stats.meals_eaten_seated > 0);
    let index = app.world().resource::<ObjectIndex>();
    let names: BTreeSet<&str> = sold_from_kitchen
        .iter()
        .filter_map(|&object| index.get(object))
        .map(|object| object.def.as_str())
        .collect();
    assert!(names.len() >= 2, "meals from more than one cooker: {names:?}");

    let ledger_of = |room| {
        let entity = app.world().resource::<Rooms>().entity(room).unwrap();
        app.world().get::<RoomLedger>(entity).unwrap().all_time.clone()
    };
    let (diner_books, kitchen_books) = (ledger_of(diner), ledger_of(kitchen));
    assert!(diner_books.units_sold > 0 && diner_books.revenue.0 > 0);
    assert_eq!(kitchen_books.units_sold, 0, "the kitchen's meals are the diner's sales");
    assert!(kitchen_books.wages.0 > 0, "the kitchen pays its cooks");
}
