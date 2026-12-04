use super::*;
use bevy::ecs::system::RunSystemOnce;
use protocol::coords::Rotation;
use protocol::defs::{AssetCategory, FloorDef, MapDef};
use protocol::economy::{RoomLedger, StockDef};
use protocol::pests::StockEaten;
use protocol::research::{MoneyOutcome, MoneyReason};
use protocol::site::Site;

fn good(id: &str, kind: GoodKind, wholesale: i64, fair: i64, price: i64) -> GoodDef {
    GoodDef {
        favorites: vec![],
        id: id.into(),
        name: id.into(),
        kind,
        unit: "unit".into(),
        wholesale: Money::hundredths(wholesale),
        fair_price: Money::hundredths(fair),
        default_price: Money::hundredths(price),
        description: String::new(),
    }
}

fn data() -> GameData {
    let object = |id: &str, cost: i64, stocks: Vec<StockDef>| ObjectDef {
        id: id.into(),
        name: id.into(),
        category: AssetCategory::Props,
        model: None,
        footprint: (1, 1),
        blocks_movement: true,
        cost,
        layer: ObjectLayer::Standard,
        kind: default(),
        stocks,
        tags: Vec::new(),
        operated: false,
        buildable: true,
    };
    let stock = |good: &str, capacity: u32| StockDef {
        good: good.into(),
        capacity,
    };
    GameData {
        objects: vec![
            object(
                "fridge",
                300,
                vec![stock("fizz", 10), stock("pop", 10), stock("roll", 4)],
            ),
            object("bench", 150, vec![]),
            object("tank", 900, vec![stock("diesel", 1000)]),
        ],
        floors: vec![FloorDef {
            id: "concrete".into(),
            name: "Concrete".into(),
            color: (0, 0, 0),
            cost: 10,
        }],
        maps: vec![MapDef {
            id: "test".into(),
            name: "Test".into(),
            size: (32, 32),
            levels: 1,
            start_focus: (0.0, 0.0),
        }],
        goods: vec![
            good("fizz", GoodKind::Drink, 100, 250, 240),
            good("pop", GoodKind::Drink, 80, 200, 190),
            good("roll", GoodKind::Food, 180, 450, 430),
            good("diesel", GoodKind::Fuel, 95, 150, 135),
        ],
        rooms: vec![
            ron::from_str(
                r#"(id: "stall", name: "Stall", description: "", color: (0, 0, 0), cost_per_tile: 5)"#,
            )
            .unwrap(),
        ],
        ..default()
    }
}

/// Modifiers with one factor set.
fn with(factor: Factor, by: f32) -> Modifiers {
    let mut modifiers = Modifiers::default();
    modifiers.apply(&protocol::research::Effect::Factor(factor, by));
    modifiers
}

fn slot(units: u32, capacity: u32, price: i64) -> StockSlot {
    StockSlot {
        good: "fizz".into(),
        units,
        capacity,
        price: Money::hundredths(price),
        auto_restock: true,
        incoming: 0,
        due: None,
        cannot_afford: false,
        next_good: None,
    }
}

fn books(balance: i64) -> (Wallet, Ledger) {
    (
        Wallet {
            balance: Money::credits(balance),
        },
        Ledger::default(),
    )
}

#[test]
fn a_sale_moves_stock_wallet_and_ledger() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let (mut wallet, mut ledger) = books(10);
    let mut shelf = slot(3, 10, 240);
    let sale = sell(&mut shelf, fizz, 2, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!(sale.units, 2);
    assert_eq!(sale.revenue, Money::hundredths(480));
    assert_eq!(sale.cost, Money::hundredths(200));
    assert_eq!(shelf.units, 1);
    assert_eq!(wallet.balance, Money::hundredths(1480));
    for period in [&ledger.today, &ledger.all_time] {
        let totals = period.good("fizz").unwrap();
        assert_eq!(totals.units_sold, 2);
        assert_eq!(totals.revenue, Money::hundredths(480));
        assert_eq!(totals.cost, Money::hundredths(200));
        assert_eq!(totals.gross_profit(), Money::hundredths(280));
        assert!((totals.margin().unwrap() - 280.0 / 480.0).abs() < 1e-9);
    }
    // Asking for more than is left sells what there is, then nothing.
    assert_eq!(
        sell(&mut shelf, fizz, 5, &mut wallet, &mut ledger, None)
            .unwrap()
            .units,
        1
    );
    assert_eq!(
        sell(&mut shelf, fizz, 1, &mut wallet, &mut ledger, None),
        None
    );
    assert_eq!(ledger.all_time.units_sold(), 3);
}

#[test]
fn ledger_arithmetic_matches_the_wallet() {
    let data = data();
    let (mut wallet, mut ledger) = books(100);
    let start = wallet.balance;
    let mut fizz = slot(0, 10, 240);
    place_order(
        &mut fizz,
        data.good("fizz").unwrap(),
        0,
        &mut wallet,
        &mut ledger,
        None,
    )
    .unwrap();
    assert!(deliver(&mut fizz, tuning::DELIVERY_TICKS));
    sell(
        &mut fizz,
        data.good("fizz").unwrap(),
        4,
        &mut wallet,
        &mut ledger,
        None,
    )
    .unwrap();
    charge_landing_fee(Money::credits(20), &mut wallet, &mut ledger);
    record_refusal("pop", &mut ledger);
    book(&mut ledger, |p| p.building += Money::credits(30));
    wallet.balance -= Money::credits(30);
    book(&mut ledger, |p| p.refunds += Money::credits(15));
    wallet.balance += Money::credits(15);

    let all = &ledger.all_time;
    assert_eq!(all.restock, Money::credits(10));
    assert_eq!(all.revenue(), Money::hundredths(960));
    assert_eq!(all.cost_of_goods(), Money::credits(4));
    assert_eq!(all.landing_fees, Money::credits(20));
    assert_eq!(all.good("pop").unwrap().refused, 1);
    assert_eq!(all.income(), Money::hundredths(960 + 2000 + 1500));
    assert_eq!(all.spending(), Money::credits(40));
    assert_eq!(wallet.balance - start, all.net_cash());
    assert_eq!(
        all.operating_profit(),
        Money::hundredths(960 - 400 + 2000),
        "revenue minus cost of goods plus fees"
    );
    assert_eq!(ledger.today, ledger.all_time);
}

#[test]
fn restock_orders_are_paid_up_front_and_arrive_later() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let (mut wallet, mut ledger) = books(100);
    let mut shelf = slot(2, 10, 240);
    assert!(wants_reorder(&shelf, fizz.kind), "2 of 10 is at or below 25%");
    let cost = place_order(&mut shelf, fizz, 50, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!(cost, Money::credits(8), "8 units at 1.00");
    assert_eq!(wallet.balance, Money::credits(92));
    assert_eq!((shelf.units, shelf.incoming), (2, 8));
    assert_eq!(shelf.due, Some(50 + tuning::DELIVERY_TICKS));
    assert!(!wants_reorder(&shelf, fizz.kind), "one order at a time");
    assert_eq!(
        place_order(&mut shelf, fizz, 51, &mut wallet, &mut ledger, None),
        Err(OrderError::AlreadyOrdered)
    );
    assert!(!deliver(&mut shelf, 50 + tuning::DELIVERY_TICKS - 1));
    assert!(deliver(&mut shelf, 50 + tuning::DELIVERY_TICKS));
    assert_eq!((shelf.units, shelf.incoming, shelf.due), (10, 0, None));
    assert_eq!(
        place_order(&mut shelf, fizz, 200, &mut wallet, &mut ledger, None),
        Err(OrderError::Full)
    );
    // Above the threshold, or with auto-restock off, nothing is ordered.
    assert!(!wants_reorder(&slot(3, 10, 240), fizz.kind));
    let mut manual = slot(0, 10, 240);
    manual.auto_restock = false;
    assert!(!wants_reorder(&manual, fizz.kind));
}

#[test]
fn orders_never_take_the_wallet_below_zero() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let (mut wallet, mut ledger) = books(5);
    let mut shelf = slot(0, 10, 240);
    assert_eq!(
        place_order(&mut shelf, fizz, 0, &mut wallet, &mut ledger, None),
        Err(OrderError::CannotAfford(Money::credits(10)))
    );
    assert!(shelf.cannot_afford, "the UI can tell");
    assert_eq!(wallet.balance, Money::credits(5), "nothing happened");
    assert_eq!((shelf.incoming, ledger.all_time.restock), (0, Money::ZERO));
    // Exactly enough works and leaves zero; the flag clears.
    wallet.balance = Money::credits(10);
    place_order(&mut shelf, fizz, 0, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!(wallet.balance, Money::ZERO);
    assert!(!shelf.cannot_afford);
}

#[test]
fn orders_can_be_for_part_of_the_room_left() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let (mut wallet, mut ledger) = books(100);
    let mut shelf = slot(2, 10, 240);
    assert_eq!(
        place_order_of(&mut shelf, fizz, 0, 0, &mut wallet, &mut ledger, None),
        Err(OrderError::Nothing)
    );
    let cost = place_order_of(&mut shelf, fizz, 3, 0, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!(cost, Money::credits(3));
    assert_eq!((shelf.units, shelf.incoming), (2, 3));
    assert!(deliver(&mut shelf, tuning::DELIVERY_TICKS));
    // More than fits orders only what fits.
    let cost = place_order_of(&mut shelf, fizz, 50, 0, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!(cost, Money::credits(5));
    assert_eq!((shelf.units, shelf.incoming), (5, 5));
    // A part the wallet covers goes through where the whole would not.
    let (mut wallet, mut ledger) = books(4);
    let mut tank = slot(0, 10, 240);
    assert!(place_order(&mut tank, fizz, 0, &mut wallet, &mut ledger, None).is_err());
    assert!(tank.cannot_afford);
    place_order_of(&mut tank, fizz, 4, 0, &mut wallet, &mut ledger, None).unwrap();
    assert_eq!((tank.incoming, wallet.balance), (4, Money::ZERO));
    assert!(!tank.cannot_afford);
}

#[test]
fn customers_refuse_prices_above_their_limit() {
    let data = data();
    let mut stock = new_stock(data.object("fridge").unwrap(), &data, None).unwrap();
    assert_eq!(stock.slots.len(), 3);
    assert_eq!(
        stock.slots[0].price,
        Money::hundredths(240),
        "default price"
    );
    assert!(stock.slots.iter().all(|s| s.units == 0 && s.auto_restock));
    let choose =
        |stock: &Stock, kind, tolerance| choose_purchase(stock, &data, kind, tolerance, 0.0);

    assert_eq!(choose(&stock, GoodKind::Drink, 1.0), Choice::OutOfStock);
    assert_eq!(choose(&stock, GoodKind::Fuel, 1.0), Choice::NotSold);
    stock.slots[0].units = 5;
    stock.slots[1].units = 5;
    // At tolerance 1.0 a customer pays up to the fair price.
    assert_eq!(choose(&stock, GoodKind::Drink, 1.0), Choice::Buy(0));
    stock.slots[0].price = Money::hundredths(251);
    assert_eq!(
        choose(&stock, GoodKind::Drink, 1.0),
        Choice::Buy(1),
        "the other drink is fine"
    );
    stock.slots[1].price = Money::hundredths(400);
    // Both too dear: fizz is 1.004 x fair, pop 2 x fair; fizz came closest.
    assert_eq!(
        choose(&stock, GoodKind::Drink, 1.0),
        Choice::TooExpensive(0)
    );
    assert_eq!(
        choose(&stock, GoodKind::Drink, 1.1),
        Choice::Buy(0),
        "a more tolerant customer buys"
    );
    assert_eq!(
        price_limit(Money::hundredths(250), 1.1),
        Money::hundredths(275)
    );
    // A random pick spreads over everything acceptable.
    stock.slots[1].price = Money::hundredths(190);
    stock.slots[0].price = Money::hundredths(240);
    assert_eq!(
        choose_purchase(&stock, &data, GoodKind::Drink, 1.0, 0.99),
        Choice::Buy(1)
    );
}

/// The demand curve is a real trade-off: most customers buy at the default
/// price, and well above fair price profit per customer collapses.
#[test]
fn demand_falls_off_faster_than_margin_grows() {
    let mut rng = fastrand::Rng::with_seed(7);
    let tolerances: Vec<f64> = (0..20_000).map(|_| price_tolerance(&mut rng)).collect();
    let fair = Money::hundredths(250);
    let wholesale = Money::hundredths(100);
    let share_buying = |price: Money| {
        tolerances
            .iter()
            .filter(|&&t| price <= price_limit(fair, t))
            .count() as f64
            / tolerances.len() as f64
    };
    let profit_per_customer =
        |price: Money| share_buying(price) * (price - wholesale).as_credits_f64();
    let default_price = Money::hundredths(240);
    assert!(
        share_buying(default_price) > 0.85,
        "most buy at the default price"
    );
    assert!(
        share_buying(fair.scaled(2.0)) < 0.01,
        "almost nobody at twice fair"
    );
    let at_default = profit_per_customer(default_price);
    for factor in [1.6, 2.0, 3.0] {
        let price = fair.scaled(factor);
        assert!(
            profit_per_customer(price) < at_default * 0.5,
            "at {factor} x fair profit per customer drops by more than half"
        );
    }
    let mean = tolerances.iter().sum::<f64>() / tolerances.len() as f64;
    assert!((mean - tuning::PRICE_TOLERANCE_MEAN).abs() < 0.01);
}

#[test]
fn refunds_are_half_the_cost() {
    assert_eq!(refund_for(350), Money::credits(175));
    assert_eq!(refund_for(15), Money::hundredths(750));
}

// ---------------------------------------------------------------------------
// With an app

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        net::NetPlugin::default(),
        clock::ClockPlugin,
        build::BuildPlugin,
        EconomyPlugin,
    ));
    let data = data();
    app.insert_resource(Site::from_map(&data.maps[0]))
        .insert_resource(data)
        .init_resource::<Grid>();
    app.update();
    app
}

fn send<M: Message>(app: &mut App, message: M) {
    app.world_mut().write_message(FromClient {
        client_id: ClientId::Server,
        message,
    });
}

fn place(app: &mut App, def: &str, x: i32, z: i32) {
    send(
        app,
        protocol::build::BuildCommand::PlaceObject {
            def: def.into(),
            origin: TilePos::new(x, z, 0),
            rotation: Rotation::default(),
        },
    );
    app.update();
}

/// Rejections sent to the server's own commands: still queued, or already
/// handed back as local messages.
fn rejections(app: &mut App) -> Vec<String> {
    let mut reasons: Vec<String> = app
        .world_mut()
        .resource_mut::<Messages<ToClients<CommandRejected>>>()
        .drain()
        .map(|m| m.message.reason)
        .collect();
    reasons.extend(
        app.world_mut()
            .resource_mut::<Messages<CommandRejected>>()
            .drain()
            .map(|m| m.reason),
    );
    reasons
}

fn tick(app: &mut App, ticks: u64) {
    for _ in 0..ticks {
        app.world_mut().run_schedule(FixedUpdate);
    }
}

fn balance(app: &App) -> Money {
    app.world().resource::<Wallet>().balance
}

fn fridge_stock(app: &mut App) -> Stock {
    let mut q = app.world_mut().query::<&Stock>();
    q.single(app.world()).unwrap().clone()
}

#[test]
fn building_is_charged_refused_and_refunded() {
    let mut app = app();
    assert_eq!(balance(&app), tuning::STARTING_BALANCE);
    assert_eq!(
        app.world().resource::<PortSettings>().landing_fee,
        tuning::DEFAULT_LANDING_FEE
    );
    place(&mut app, "bench", 1, 1);
    assert_eq!(
        balance(&app),
        tuning::STARTING_BALANCE - Money::credits(150)
    );
    // Bulldozing refunds half.
    send(
        &mut app,
        protocol::build::BuildCommand::RemoveObject {
            tile: TilePos::new(1, 1, 0),
        },
    );
    app.update();
    assert_eq!(balance(&app), tuning::STARTING_BALANCE - Money::credits(75));
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.all_time.building, Money::credits(150));
    assert_eq!(ledger.all_time.refunds, Money::credits(75));
    // A build the wallet cannot cover is refused with a reason.
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(100);
    rejections(&mut app);
    place(&mut app, "bench", 2, 2);
    assert_eq!(balance(&app), Money::credits(100));
    let reasons = rejections(&mut app);
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].starts_with("Not enough money"), "{reasons:?}");
    assert!(app.world().resource::<ObjectIndex>().is_empty());
    // Floor refunds use the floor's cost.
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(100);
    let rect =
        protocol::coords::TileRect::from_corners(TilePos::new(0, 0, 0), TilePos::new(1, 1, 0));
    send(
        &mut app,
        protocol::build::BuildCommand::PlaceFloor {
            rect,
            floor: protocol::build::FloorId(1),
        },
    );
    app.update();
    assert_eq!(balance(&app), Money::credits(60));
    send(
        &mut app,
        protocol::build::BuildCommand::RemoveFloor { rect },
    );
    app.update();
    assert_eq!(balance(&app), Money::credits(80));
}

#[test]
fn a_planned_wall_pays_toward_its_replacement_door() {
    use protocol::build::{BuildCommand, WallId};
    use protocol::coords::WallRun;

    let mut app = app();
    let root = content::find_assets_root().unwrap();
    let data = content::load_game_data(&root).unwrap();
    let panel = data.wall_id("corrugated").unwrap();
    let panel_cost = data.wall(panel).unwrap().cost;
    let door_cost = data.wall(WallId::DOORWAY).unwrap().cost;
    app.world_mut().resource_mut::<GameData>().walls = data.walls;
    app.insert_resource(build::Construction::Staffed);
    let edge = TilePos::new(4, 5, 0).east_edge();
    let run = WallRun::between(edge.start(), edge.end());
    let place = |wall| BuildCommand::PlaceWalls { run, wall };
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(door_cost - 1);
    send(&mut app, place(panel));
    app.update();
    send(&mut app, place(WallId::DOORWAY));
    app.update();
    assert_eq!(app.world().resource::<build::Blueprints>().wall(edge).unwrap().0, panel);
    assert_eq!(balance(&app), Money::credits(door_cost - 1 - panel_cost));

    app.world_mut().resource_mut::<Wallet>().balance += Money::credits(1);
    send(&mut app, place(WallId::DOORWAY));
    app.update();
    assert_eq!(app.world().resource::<build::Blueprints>().wall(edge).unwrap().0, WallId::DOORWAY);
    assert_eq!(balance(&app), Money::ZERO);
    send(&mut app, BuildCommand::RemoveWalls { run });
    app.update();
    assert_eq!(balance(&app), Money::credits(door_cost));
}

#[test]
fn new_shops_order_their_first_stock_and_receive_it() {
    let mut app = app();
    place(&mut app, "fridge", 3, 3);
    let before = balance(&app);
    assert!(fridge_stock(&mut app).slots.iter().all(|s| s.units == 0));
    tick(&mut app, 1);
    let stock = fridge_stock(&mut app);
    assert!(stock.slots.iter().all(|s| s.incoming == s.capacity));
    // 10 fizz at 1.00, 10 pop at 0.80, 4 rolls at 1.80.
    assert_eq!(before - balance(&app), Money::hundredths(1000 + 800 + 720));
    tick(&mut app, tuning::DELIVERY_TICKS);
    let stock = fridge_stock(&mut app);
    assert!(
        stock
            .slots
            .iter()
            .all(|s| s.units == s.capacity && s.incoming == 0)
    );
}

#[test]
fn fuel_auto_restock_orders_at_ninety_percent_and_catches_up_after_delivery() {
    let mut app = app();
    let tank = app.world_mut().spawn(Stock {
        slots: vec![StockSlot { good: "diesel".into(), ..slot(1351, 1500, 135) }],
    }).id();
    tick(&mut app, 1);
    assert_eq!(fridge_stock(&mut app).slots[0].incoming, 0);
    app.world_mut().get_mut::<Stock>(tank).unwrap().slots[0].units = 1350;
    tick(&mut app, 1);
    assert_eq!(fridge_stock(&mut app).slots[0].incoming, 150);

    // Another shuttle draws fuel while the first order is in transit.
    app.world_mut().get_mut::<Stock>(tank).unwrap().slots[0].units -= 200;
    tick(&mut app, tuning::DELIVERY_TICKS);
    let stock = fridge_stock(&mut app);
    assert_eq!((stock.slots[0].units, stock.slots[0].incoming), (1300, 200));
}

#[test]
fn commands_set_prices_fees_and_orders() {
    let mut app = app();
    place(&mut app, "fridge", 3, 3);
    let tile = TilePos::new(3, 3, 0);
    send(
        &mut app,
        EconomyCommand::SetPrice {
            object: tile,
            slot: 1,
            price: Money::credits(9),
        },
    );
    send(
        &mut app,
        EconomyCommand::SetAutoRestock {
            object: tile,
            slot: 2,
            enabled: false,
        },
    );
    send(
        &mut app,
        EconomyCommand::SetLandingFee {
            fee: Money::credits(55),
        },
    );
    app.update();
    let stock = fridge_stock(&mut app);
    assert_eq!(stock.slots[1].price, Money::credits(9));
    assert!(!stock.slots[2].auto_restock);
    assert_eq!(
        app.world().resource::<PortSettings>().landing_fee,
        Money::credits(55)
    );
    tick(&mut app, 1);
    assert_eq!(
        fridge_stock(&mut app).slots[2].incoming,
        0,
        "auto-restock is off"
    );
    let before = balance(&app);
    send(
        &mut app,
        EconomyCommand::RestockNow {
            object: tile,
            slot: 2,
            units: None,
        },
    );
    app.update();
    assert_eq!(fridge_stock(&mut app).slots[2].incoming, 4);
    assert_eq!(before - balance(&app), Money::hundredths(720));
    assert!(rejections(&mut app).is_empty());

    // Bad commands are refused with a reason.
    send(
        &mut app,
        EconomyCommand::RestockNow {
            object: tile,
            slot: 2,
            units: None,
        },
    );
    send(
        &mut app,
        EconomyCommand::SetPrice {
            object: TilePos::new(9, 9, 0),
            slot: 0,
            price: Money::credits(1),
        },
    );
    send(
        &mut app,
        EconomyCommand::SetPrice {
            object: tile,
            slot: 7,
            price: Money::credits(1),
        },
    );
    send(
        &mut app,
        EconomyCommand::SetLandingFee {
            fee: Money::credits(-1),
        },
    );
    app.update();
    let reasons = rejections(&mut app);
    assert_eq!(reasons.len(), 4, "{reasons:?}");
    assert_eq!(reasons[0], "An order is already on its way");
}

#[test]
fn the_ledger_turns_a_page_each_day() {
    let mut app = app();
    {
        let mut ledger = app.world_mut().resource_mut::<Ledger>();
        book(&mut ledger, |p| p.landing_fees += Money::credits(5));
    }
    tick(&mut app, protocol::clock::TICKS_PER_DAY);
    let ledger = app.world().resource::<Ledger>();
    assert_eq!(ledger.day, 2);
    assert_eq!(ledger.today, LedgerPeriod::default());
    assert_eq!(ledger.yesterday.landing_fees, Money::credits(5));
    assert_eq!(ledger.all_time.landing_fees, Money::credits(5));
}

#[test]
fn wages_and_hiring_fees_are_booked_and_never_overdraw() {
    let (mut wallet, mut ledger) = books(100);
    let start = wallet.balance;
    assert!(charge_hiring_fee(
        Money::credits(60),
        &mut wallet,
        &mut ledger
    ));
    assert!(pay_wages(Money::credits(30), &mut wallet, &mut ledger));
    // 10 credits left: neither a fee nor wages above that go through.
    assert!(!pay_wages(Money::credits(11), &mut wallet, &mut ledger));
    assert!(!charge_hiring_fee(
        Money::credits(11),
        &mut wallet,
        &mut ledger
    ));
    assert!(!pay_wages(Money::credits(-5), &mut wallet, &mut ledger));
    assert_eq!(wallet.balance, Money::credits(10));
    for period in [&ledger.today, &ledger.all_time] {
        assert_eq!(period.hiring, Money::credits(60));
        assert_eq!(period.wages, Money::credits(30));
        assert_eq!(period.spending(), Money::credits(90));
        // Wages are an operating cost; the hiring fee is not.
        assert_eq!(period.operating_profit(), Money::credits(-30));
    }
    assert_eq!(wallet.balance - start, ledger.all_time.net_cash());
}

// ---------------------------------------------------------------------------
// Research modifiers, each where it is applied

#[test]
fn shelf_and_tank_capacity_follow_research_on_new_stock() {
    let data = data();
    let fridge = data.object("fridge").unwrap();
    let tank = data.object("tank").unwrap();
    let capacities = |modifiers: &Modifiers, def| -> Vec<u32> {
        new_stock(def, &data, Some(modifiers))
            .unwrap()
            .slots
            .iter()
            .map(|s| s.capacity)
            .collect()
    };
    let shelves = with(Factor::ShelfCapacity, 1.4);
    // 10 * 1.4 = 14, 4 * 1.4 = 5.6 rounds to 6. Fuel is not a shelf.
    assert_eq!(capacities(&shelves, fridge), [14, 14, 6]);
    assert_eq!(capacities(&shelves, tank), [1000]);
    let tanks = with(Factor::TankCapacity, 1.5);
    assert_eq!(capacities(&tanks, tank), [1500]);
    assert_eq!(capacities(&tanks, fridge), [10, 10, 4]);
    assert_eq!(capacities(&Modifiers::default(), fridge), [10, 10, 4]);
    // Never below one.
    assert_eq!(
        slot_capacity(1, None, Some(&with(Factor::ShelfCapacity, 0.1))),
        1
    );
}

#[test]
fn wholesale_cost_scales_orders_and_the_cost_of_goods() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let cheaper = with(Factor::WholesaleCost, 0.9);
    let (mut wallet, mut ledger) = books(100);
    let mut shelf = slot(0, 10, 240);
    // 10 units at 1.00 * 0.9.
    let cost = place_order(
        &mut shelf,
        fizz,
        0,
        &mut wallet,
        &mut ledger,
        Some(&cheaper),
    )
    .unwrap();
    assert_eq!(cost, Money::credits(9));
    assert_eq!(ledger.all_time.restock, Money::credits(9));
    assert!(deliver(&mut shelf, delivery_ticks(None)));
    let sale = sell(
        &mut shelf,
        fizz,
        3,
        &mut wallet,
        &mut ledger,
        Some(&cheaper),
    )
    .unwrap();
    assert_eq!(
        sale.cost,
        Money::hundredths(270),
        "the cost of goods is what was paid"
    );
    assert_eq!(
        ledger.all_time.good("fizz").unwrap().cost,
        Money::hundredths(270)
    );
    assert_eq!(unit_cost(fizz, None), fizz.wholesale);
}

#[test]
fn delivery_time_follows_research() {
    let data = data();
    let fizz = data.good("fizz").unwrap();
    let faster = with(Factor::RestockDeliveryTime, 0.7);
    assert_eq!(delivery_ticks(None), tuning::DELIVERY_TICKS);
    assert_eq!(delivery_ticks(Some(&faster)), 84);
    let (mut wallet, mut ledger) = books(100);
    let mut shelf = slot(0, 10, 240);
    place_order(
        &mut shelf,
        fizz,
        50,
        &mut wallet,
        &mut ledger,
        Some(&faster),
    )
    .unwrap();
    assert_eq!(shelf.due, Some(50 + 84));
}

/// A stand-in for the till's catalog: goods and modifiers.
struct Priced(GameData, Modifiers);

impl Pricing for Priced {
    fn game_data(&self) -> &GameData {
        &self.0
    }
    fn modifiers(&self) -> Option<&Modifiers> {
        Some(&self.1)
    }
}

#[test]
fn price_tolerance_applies_when_the_customer_decides() {
    let data = data();
    let mut stock = new_stock(data.object("fridge").unwrap(), &data, None).unwrap();
    stock.slots[0].units = 5;
    // 2.70 is 1.08 times fizz's fair 2.50.
    stock.slots[0].price = Money::hundredths(270);
    assert_eq!(
        choose_purchase(&stock, &data, GoodKind::Drink, 1.0, 0.0),
        Choice::TooExpensive(0)
    );
    let tolerant = Priced(data.clone(), with(Factor::PriceTolerance, 1.1));
    assert_eq!(
        choose_purchase(&stock, &tolerant, GoodKind::Drink, 1.0, 0.0),
        Choice::Buy(0),
        "research's tolerance lets the same customer pay"
    );
    // The till's catalog carries the modifiers to the decision.
    let mut app = app();
    app.insert_resource(with(Factor::PriceTolerance, 1.1));
    let choice = app
        .world_mut()
        .run_system_once(move |till: Till| {
            choose_purchase(&stock, &till.data, GoodKind::Drink, 1.0, 0.0)
        })
        .unwrap();
    assert_eq!(choice, Choice::Buy(0));
}

#[test]
fn capacity_research_reaches_standing_stock() {
    let mut app = app();
    place(&mut app, "fridge", 3, 3);
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    assert!(
        fridge_stock(&mut app)
            .slots
            .iter()
            .all(|s| s.units == s.capacity)
    );
    assert_eq!(fridge_stock(&mut app).slots[0].capacity, 10);
    // A project completes: the fridge standing there holds more.
    app.insert_resource(with(Factor::ShelfCapacity, 1.5));
    tick(&mut app, 1);
    let stock = fridge_stock(&mut app);
    assert_eq!(
        stock.slots.iter().map(|s| s.capacity).collect::<Vec<_>>(),
        [15, 15, 6]
    );
    assert_eq!(stock.slots[0].units, 10, "the stock on it stays");
    // A new fridge starts at the new capacity.
    place(&mut app, "fridge", 6, 6);
    let mut q = app.world_mut().query::<(&PlacedObject, &Stock)>();
    let capacities: Vec<u32> = q
        .iter(app.world())
        .map(|(_, stock)| stock.slots[0].capacity)
        .collect();
    assert_eq!(capacities, [15, 15]);
    // Smaller again: what does not fit is gone.
    app.insert_resource(with(Factor::ShelfCapacity, 0.5));
    tick(&mut app, 1);
    let mut q = app.world_mut().query::<&Stock>();
    for stock in q.iter(app.world()) {
        assert_eq!(stock.slots[0].capacity, 5);
        assert!(stock.slots[0].units <= 5);
    }
}

// ---------------------------------------------------------------------------
// Money for other crates, spoilage, and the books balancing

fn request(app: &mut App, request: MoneyRequest) -> MoneyOutcome {
    let mut request = request;
    app.world_mut().trigger_ref(&mut request);
    request.outcome()
}

#[test]
fn money_requests_move_the_wallet_and_book_it() {
    let mut app = app();
    let start = balance(&app);
    let funding = MoneyRequest::charge(Money::credits(25), MoneyReason::ResearchFunding);
    assert_eq!(request(&mut app, funding), MoneyOutcome::Paid);
    let grant = MoneyRequest::grant(
        Money::credits(1500),
        MoneyReason::ClassGrant(protocol::profile::ClassRank(1)),
    );
    assert_eq!(request(&mut app, grant), MoneyOutcome::Paid);
    let ledger = app.world().resource::<Ledger>().clone();
    for period in [&ledger.today, &ledger.all_time] {
        assert_eq!(period.research, Money::credits(25));
        assert_eq!(period.grants, Money::credits(1500));
    }
    assert_eq!(balance(&app) - start, Money::credits(1475));
    assert_eq!(balance(&app) - start, ledger.all_time.net_cash());
    // A charge the wallet cannot cover is refused, and nothing moves.
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(10);
    let dear = MoneyRequest::charge(Money::credits(11), MoneyReason::ResearchFunding);
    assert_eq!(request(&mut app, dear), MoneyOutcome::CannotAfford);
    assert_eq!(balance(&app), Money::credits(10));
    assert_eq!(
        app.world().resource::<Ledger>().all_time.research,
        Money::credits(25)
    );
    // Neither grants nor research count as trading profit.
    assert_eq!(ledger.all_time.operating_profit(), Money::ZERO);
}

#[test]
fn stock_eaten_by_pests_is_booked_as_spoilage() {
    let mut app = app();
    place(&mut app, "fridge", 3, 3);
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    let fridge = app
        .world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(3, 3, 0))
        .unwrap();
    let before = balance(&app);
    app.world_mut().write_message(StockEaten {
        nest: Entity::PLACEHOLDER,
        object: fridge,
        good: "roll".into(),
        units: 2,
    });
    tick(&mut app, 1);
    let ledger = app.world().resource::<Ledger>().clone();
    let roll = ledger.all_time.good("roll").unwrap();
    assert_eq!((roll.spoiled, roll.spoilage), (2, Money::hundredths(360)));
    assert_eq!(ledger.today.spoilage(), Money::hundredths(360));
    assert_eq!(ledger.all_time.units_spoiled(), 2);
    assert_eq!(
        balance(&app),
        before,
        "paid for when ordered; nothing moves now"
    );
    assert_eq!(
        ledger.all_time.operating_profit(),
        Money::hundredths(-360),
        "a loss against trading profit"
    );
}

/// Every kind of money movement at once: the wallet moves by exactly what
/// the all-time ledger says, line by line.
#[test]
fn the_wallet_moves_by_exactly_what_the_ledger_says() {
    let mut app = rooms_app();
    let start = balance(&app);
    floor(&mut app, 0, 0, 4, 4);
    place(&mut app, "fridge", 1, 1);
    designate(&mut app, 0, 0, 2, 2).unwrap();
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    sell_from_fridge(&mut app, TilePos::new(1, 1, 0), Some(Entity::PLACEHOLDER));
    request(
        &mut app,
        MoneyRequest::charge(Money::credits(30), MoneyReason::ResearchFunding),
    );
    request(
        &mut app,
        MoneyRequest::grant(
            Money::credits(400),
            MoneyReason::ClassGrant(protocol::profile::ClassRank(1)),
        ),
    );
    let fridge = app
        .world()
        .resource::<ObjectIndex>()
        .top_at(TilePos::new(1, 1, 0))
        .unwrap();
    app.world_mut().write_message(StockEaten {
        nest: Entity::PLACEHOLDER,
        object: fridge,
        good: "pop".into(),
        units: 1,
    });
    app.world_mut()
        .run_system_once(|mut till: Till| {
            till.charge_landing_fee(Money::credits(20));
            till.pay_wages(Money::credits(12));
            till.charge_hiring_fee(Money::credits(7));
        })
        .unwrap();
    send(
        &mut app,
        protocol::build::BuildCommand::RemoveObject {
            tile: TilePos::new(1, 1, 0),
        },
    );
    app.update();
    tick(&mut app, 1);
    let all = app.world().resource::<Ledger>().all_time.clone();
    for (line, amount) in [
        ("building", all.building),
        ("refunds", all.refunds),
        ("rooms", all.rooms),
        ("restock", all.restock),
        ("research", all.research),
        ("grants", all.grants),
        ("fees", all.landing_fees),
        ("wages", all.wages),
        ("hiring", all.hiring),
        ("revenue", all.revenue()),
        ("spoilage", all.spoilage()),
    ] {
        assert!(amount > Money::ZERO, "{line} was booked");
    }
    assert_eq!(balance(&app) - start, all.net_cash());
}

// ---------------------------------------------------------------------------
// Rooms: charges, refusals and their own accounts

fn rooms_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        net::NetPlugin::default(),
        clock::ClockPlugin,
        grid::GridPlugin {
            map: Some("test".into()),
        },
        build::BuildPlugin,
        rooms::RoomsPlugin,
        EconomyPlugin,
    ));
    app.insert_resource(data());
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn floor(app: &mut App, x0: i32, z0: i32, x1: i32, z1: i32) {
    send(
        app,
        protocol::build::BuildCommand::PlaceFloor {
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(x0, z0, 0),
                TilePos::new(x1, z1, 0),
            ),
            floor: protocol::build::FloorId(1),
        },
    );
    app.update();
}

fn designate(
    app: &mut App,
    x0: i32,
    z0: i32,
    x1: i32,
    z1: i32,
) -> Result<protocol::rooms::RoomId, String> {
    rejections(app);
    send(
        app,
        protocol::rooms::RoomCommand::Designate {
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(x0, z0, 0),
                TilePos::new(x1, z1, 0),
            ),
            kind: "stall".into(),
            name: None,
        },
    );
    app.update();
    if let Some(reason) = rejections(app).into_iter().next() {
        return Err(reason);
    }
    Ok(app
        .world()
        .resource::<rooms::RoomMap>()
        .at(TilePos::new(x0, z0, 0))
        .expect("the room"))
}

fn room_ledger(app: &App, room: protocol::rooms::RoomId) -> RoomLedger {
    let entity = app.world().resource::<Rooms>().entity(room).unwrap();
    app.world().get::<RoomLedger>(entity).unwrap().clone()
}

/// Sells one of the first good on the shelf at `tile` through the till, as
/// peons do.
fn sell_from_fridge(app: &mut App, tile: TilePos, buyer: Option<Entity>) {
    app.world_mut()
        .run_system_once(
            move |index: Res<ObjectIndex>, mut stocks: Query<&mut Stock>, mut till: Till| {
                let object = index.top_at(tile).unwrap();
                let mut stock = stocks.get_mut(object).unwrap();
                let sale = till.sell(
                    &mut stock.slots[0],
                    1,
                    SaleAt {
                        buyer,
                        object,
                        at: tile,
                    },
                );
                assert!(sale.is_some(), "something to sell");
            },
        )
        .unwrap();
}

#[test]
fn only_a_completed_customer_purchase_announces_a_shop_sale() {
    let mut app = rooms_app();
    place(&mut app, "fridge", 1, 1);
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    let tile = TilePos::new(1, 1, 0);
    sell_from_fridge(&mut app, tile, None);
    sell_from_fridge(&mut app, tile, Some(Entity::PLACEHOLDER));
    app.update();
    let receipts: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<ShopSale>>()
        .drain()
        .collect();
    assert_eq!(receipts, [ShopSale { at: tile }]);
}

#[test]
fn designating_rooms_is_charged_and_refused_when_unaffordable() {
    let mut app = rooms_app();
    floor(&mut app, 0, 0, 9, 9);
    let before = balance(&app);
    // 3 by 3 at 5 a tile.
    let room = designate(&mut app, 0, 0, 2, 2).unwrap();
    assert_eq!(before - balance(&app), Money::credits(45));
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.all_time.rooms, Money::credits(45));
    assert_eq!(ledger.today.rooms, Money::credits(45));
    // Extending charges the new tiles only.
    send(
        &mut app,
        protocol::rooms::RoomCommand::Extend {
            room,
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(3, 0, 0),
                TilePos::new(3, 2, 0),
            ),
        },
    );
    app.update();
    assert_eq!(before - balance(&app), Money::credits(60));
    // Not enough for the next one: refused with the reason, nothing moves.
    app.world_mut().resource_mut::<Wallet>().balance = Money::credits(44);
    let refused = designate(&mut app, 5, 5, 7, 7).unwrap_err();
    assert_eq!(
        refused,
        "Not enough money: costs 45 cr, the wallet has 44 cr"
    );
    assert_eq!(balance(&app), Money::credits(44));
    assert_eq!(app.world().resource::<Rooms>().len(), 1);
    assert_eq!(
        app.world().resource::<Ledger>().all_time.rooms,
        Money::credits(60)
    );
    // Shrinking pays back half of what the tiles taken out cost, like
    // bulldozing: three tiles at 5 is 7.50.
    send(
        &mut app,
        protocol::rooms::RoomCommand::Shrink {
            room,
            rect: protocol::coords::TileRect::from_corners(
                TilePos::new(3, 0, 0),
                TilePos::new(3, 2, 0),
            ),
        },
    );
    app.update();
    assert_eq!(balance(&app), Money::credits(44) + Money::hundredths(750));
    // So does deleting, for the nine tiles left: 22.50.
    send(&mut app, protocol::rooms::RoomCommand::Delete { room });
    app.update();
    assert_eq!(balance(&app), Money::credits(74));
    let ledger = app.world().resource::<Ledger>().clone();
    assert_eq!(ledger.all_time.refunds, Money::credits(30));
    assert_eq!(ledger.all_time.rooms, Money::credits(60));
}

#[test]
fn sales_inside_a_room_go_in_its_ledger() {
    let mut app = rooms_app();
    floor(&mut app, 0, 0, 9, 9);
    place(&mut app, "fridge", 1, 1);
    place(&mut app, "fridge", 8, 8);
    let room = designate(&mut app, 0, 0, 3, 3).unwrap();
    let books = room_ledger(&app, room);
    assert_eq!(books.day, 1);
    assert_eq!(books.all_time, protocol::economy::RoomPeriod::default());
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    let alice = app.world_mut().spawn_empty().id();
    let bob = app.world_mut().spawn_empty().id();
    sell_from_fridge(&mut app, TilePos::new(1, 1, 0), Some(alice));
    sell_from_fridge(&mut app, TilePos::new(1, 1, 0), Some(alice));
    sell_from_fridge(&mut app, TilePos::new(1, 1, 0), Some(bob));
    // Outside the room: the port's ledger only.
    sell_from_fridge(&mut app, TilePos::new(8, 8, 0), Some(bob));
    tick(&mut app, 1);
    let books = room_ledger(&app, room);
    for period in [&books.today, &books.all_time] {
        assert_eq!(period.units_sold, 3);
        assert_eq!(period.revenue, Money::hundredths(3 * 240));
        assert_eq!(period.cost_of_goods, Money::credits(3));
        assert_eq!(period.customers, 2, "each customer once");
        assert_eq!(period.gross_profit(), Money::hundredths(3 * 140));
    }
    assert_eq!(app.world().resource::<Ledger>().all_time.units_sold(), 4);
    // A new day: the page turns, and a returning customer counts again.
    tick(&mut app, protocol::clock::TICKS_PER_DAY);
    sell_from_fridge(&mut app, TilePos::new(1, 1, 0), Some(alice));
    tick(&mut app, 1);
    let books = room_ledger(&app, room);
    assert_eq!(books.day, 2);
    assert_eq!(books.yesterday.units_sold, 3);
    assert_eq!((books.today.units_sold, books.today.customers), (1, 1));
    assert_eq!(
        (books.all_time.units_sold, books.all_time.customers),
        (4, 3)
    );
}

#[test]
fn staff_assigned_to_a_room_have_their_wages_attributed() {
    use protocol::peons::{RosterEntry, StaffId, StaffRoster, StaffState};
    let mut app = rooms_app();
    floor(&mut app, 0, 0, 9, 9);
    let room = designate(&mut app, 0, 0, 2, 2).unwrap();
    let other = designate(&mut app, 5, 5, 7, 7).unwrap();
    let entry = |id: u32, room, wage: i64| RosterEntry {
        id: StaffId(id),
        name: "Pat".into(),
        species: "x".into(),
        role: protocol::jobs::StaffRole::Janitor,
        state: StaffState::Working,
        job: None,
        wage: Money::credits(wage),
        fatigue: 0,
        room,
    };
    app.insert_resource(StaffRoster {
        staff: vec![
            entry(1, Some(room), 120),
            entry(2, Some(room), 60),
            entry(3, None, 500),
        ],
        ..default()
    });
    tick(&mut app, protocol::clock::TICKS_PER_DAY / 2);
    let books = room_ledger(&app, room);
    // Half a day of 180 a day, booked by the hour.
    let wages = books.today.wages + books.yesterday.wages;
    assert!(
        (Money::credits(89)..=Money::credits(90)).contains(&books.all_time.wages),
        "{}",
        books.all_time.wages
    );
    assert_eq!(wages, books.all_time.wages);
    assert_eq!(room_ledger(&app, other).all_time.wages, Money::ZERO);
    assert!(books.all_time.profit() < Money::ZERO, "staff and no sales");
}

#[test]
fn changing_a_shelf_sells_through_paid_stock_then_orders_the_new_good() {
    let mut app = app();
    {
        let mut data = app.world_mut().resource_mut::<GameData>();
        data.objects[0].id = "drink_cabinet".into();
        data.goods.push(good("tonic", GoodKind::Drink, 80, 220, 200));
    }
    place(&mut app, "drink_cabinet", 3, 3);
    tick(&mut app, 1);
    let object = TilePos::new(3, 3, 0);
    assert!(fridge_stock(&mut app).slots[0].incoming > 0);
    send(&mut app, EconomyCommand::SetShelfGood { object, slot: 0, good: "tonic".into() });
    app.update();
    tick(&mut app, tuning::DELIVERY_TICKS + 1);
    let stock = fridge_stock(&mut app);
    assert_eq!(stock.slots[0].good, "fizz");
    assert_eq!(stock.slots[0].units, stock.slots[0].capacity);
    assert_eq!(stock.slots[0].next_good.as_deref(), Some("tonic"));
    let entity = app.world().resource::<ObjectIndex>().top_at(object).unwrap();
    app.world_mut().get_mut::<Stock>(entity).unwrap().slots[0].units = 0;
    tick(&mut app, 1);
    let stock = fridge_stock(&mut app);
    assert_eq!(stock.slots[0].good, "tonic");
    assert_eq!(stock.slots[0].price, Money::hundredths(200));
    assert_eq!(stock.slots[0].incoming, stock.slots[0].capacity);
}

#[test]
fn favorite_goods_are_chosen_more_often_among_affordable_items() {
    let mut data = data();
    let mut stock = new_stock(&data.objects[0], &data, None).unwrap();
    stock.slots.iter_mut().for_each(|s| { s.units = 1; s.price = Money::ZERO; });
    data.goods.iter_mut().find(|g| g.id == "pop").unwrap().favorites.push("toad".into());
    let picks = |species| (0..100).filter(|&i| choose_for_species(
        &stock, &data, GoodKind::Drink, 1.0, i as f64 / 100.0, species,
    ) == Choice::Buy(1)).count();
    assert_eq!(picks("toad"), 75);
    assert_eq!(picks("bruiser"), 50);
}
