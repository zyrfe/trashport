//! Economy tuning: every number a designer may want to change, in one place.
//! Per-good prices live in `assets/data/goods.ron`, stock capacities and
//! build costs in `assets/data/objects.ron`.

use protocol::economy::Money;

/// Money in the wallet when a new game starts.
pub const STARTING_BALANCE: Money = Money::credits(15_000);

/// The landing fee a new game starts with.
pub const DEFAULT_LANDING_FEE: Money = Money::credits(20);

/// Percentage of the build cost paid back when something is bulldozed.
pub const REFUND_PERCENT: i64 = 50;

/// A retail slot with auto-restock reorders when its units fall to this percentage
/// of capacity or below, and nothing is on order.
pub const REORDER_PERCENT: u32 = 25;

/// Fuel demand comes in ship-sized bursts. Order while there is still a
/// reserve to serve the next shuttle during the delivery lead time.
pub const FUEL_REORDER_PERCENT: u32 = 90;

/// Ticks from placing a restock order to its delivery. 120 ticks is 12
/// seconds at 1x, 48 game minutes.
pub const DELIVERY_TICKS: u64 = 120;

/// Customers pay up to `fair_price` times a personal tolerance, drawn once
/// per customer from a normal distribution with this mean and spread,
/// clamped to the range below.
///
/// With mean 1.25 and spread 0.2, about 93% of customers accept a price of
/// 0.95 x fair (the defaults), 50% accept 1.25 x fair, 7% accept 1.55 x fair
/// and almost nobody 2 x fair. Gross profit per customer peaks a little
/// above the fair price and falls off steeply beyond about 1.3 x fair.
pub const PRICE_TOLERANCE_MEAN: f64 = 1.25;
pub const PRICE_TOLERANCE_SPREAD: f64 = 0.2;
pub const PRICE_TOLERANCE_MIN: f64 = 0.6;
pub const PRICE_TOLERANCE_MAX: f64 = 2.0;

/// The highest retail price or landing fee a player may set.
pub const MAX_PRICE: Money = Money::credits(100_000);
