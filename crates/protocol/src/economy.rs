//! Shared types for the `economy` crate: money, goods, stock, the wallet,
//! the ledger, port settings and the economy commands.
//!
//! The `economy` crate registers these with replicon and owns the rules.

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::coords::TilePos;

/// An amount of money in hundredths of a credit, so fuel can be priced per
/// litre.
///
/// In RON data files money is written in credits, with decimals:
/// `wholesale: 1.20`. On the wire it is the raw `i64` of hundredths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Money(pub i64);

impl Money {
    pub const ZERO: Money = Money(0);

    /// Whole credits.
    pub const fn credits(credits: i64) -> Self {
        Self(credits * 100)
    }

    /// Hundredths of a credit.
    pub const fn hundredths(hundredths: i64) -> Self {
        Self(hundredths)
    }

    /// Credits with decimals, rounded to the nearest hundredth.
    pub fn from_credits_f64(credits: f64) -> Self {
        Self((credits * 100.0).round() as i64)
    }

    /// The amount in credits, with decimals.
    pub fn as_credits_f64(self) -> f64 {
        self.0 as f64 / 100.0
    }

    /// The price of `units` units at this unit price.
    pub fn times(self, units: u32) -> Self {
        Self(self.0 * units as i64)
    }

    /// This amount scaled by a factor, rounded to the nearest hundredth.
    pub fn scaled(self, factor: f64) -> Self {
        Self((self.0 as f64 * factor).round() as i64)
    }

    pub fn is_negative(self) -> bool {
        self.0 < 0
    }

    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    pub fn min(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }

    /// The amount with thousands separators and two decimals, no unit:
    /// `-1,234.50`.
    pub fn amount(self) -> String {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        format!("{sign}{}.{:02}", group_thousands(abs / 100), abs % 100)
    }

    /// Rounded to whole credits with thousands separators and the unit:
    /// `1,235 cr`. For tight spaces such as the HUD.
    pub fn whole(self) -> String {
        let rounded = (self.0 as f64 / 100.0).round() as i64;
        let sign = if rounded < 0 { "-" } else { "" };
        format!("{sign}{} cr", group_thousands(rounded.unsigned_abs()))
    }
}

fn group_thousands(mut n: u64) -> String {
    let mut groups = Vec::new();
    loop {
        groups.push(n % 1000);
        n /= 1000;
        if n == 0 {
            break;
        }
    }
    let mut out = groups.pop().unwrap_or_default().to_string();
    while let Some(group) = groups.pop() {
        out.push_str(&format!(",{group:03}"));
    }
    out
}

/// `1,234.50 cr`.
impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} cr", self.amount())
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        Money(self.0 + rhs.0)
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        self.0 += rhs.0;
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        Money(self.0 - rhs.0)
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        self.0 -= rhs.0;
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(-self.0)
    }
}

impl Mul<i64> for Money {
    type Output = Money;
    fn mul(self, rhs: i64) -> Money {
        Money(self.0 * rhs)
    }
}

impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        Money(iter.map(|m| m.0).sum())
    }
}

/// Human-readable formats (RON) use credits with decimals; binary formats
/// (postcard, the wire) use hundredths as an `i64`.
impl Serialize for Money {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            serializer.serialize_f64(self.as_credits_f64())
        } else {
            serializer.serialize_i64(self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Money {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if deserializer.is_human_readable() {
            struct Credits;
            impl serde::de::Visitor<'_> for Credits {
                type Value = Money;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("an amount in credits, such as 12 or 1.25")
                }
                fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Money, E> {
                    Ok(Money::from_credits_f64(v))
                }
                fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Money, E> {
                    Ok(Money::credits(v))
                }
                fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Money, E> {
                    Ok(Money::credits(v as i64))
                }
            }
            deserializer.deserialize_any(Credits)
        } else {
            i64::deserialize(deserializer).map(Money)
        }
    }
}

/// What a good is for. Customers look for goods by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GoodKind {
    /// Quenches thirst.
    Drink,
    /// Stills hunger. Packaged snacks sold from cabinets.
    Food,
    /// Ship fuel, sold by the litre at a pump.
    Fuel,
    /// A hot meal cooked in a diner: stills hunger, costs more than cabinet
    /// food and earns a better margin. Stocked at cookers such as the grill
    /// and the noodle counter.
    Meal,
    /// Souvenirs, spare parts and novelty tat, for shopping. Stocked on shop
    /// shelves and racks and paid for at a counter.
    Retail,
}

impl GoodKind {
    pub const ALL: [GoodKind; 5] = [
        GoodKind::Drink,
        GoodKind::Food,
        GoodKind::Fuel,
        GoodKind::Meal,
        GoodKind::Retail,
    ];

    pub fn label(self) -> &'static str {
        match self {
            GoodKind::Drink => "Drink",
            GoodKind::Food => "Food",
            GoodKind::Fuel => "Fuel",
            GoodKind::Meal => "Meal",
            GoodKind::Retail => "Retail",
        }
    }
}

/// An entry in `goods.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GoodDef {
    /// Species that particularly enjoy this good.
    #[serde(default)]
    pub favorites: Vec<String>,
    /// Stable id, used in stock slots and save files.
    pub id: String,
    /// Display name.
    pub name: String,
    pub kind: GoodKind,
    /// What one unit is called: "can", "tub", "litre".
    pub unit: String,
    /// What the port pays per unit when restocking.
    pub wholesale: Money,
    /// What a typical customer considers a reasonable price per unit.
    /// Customers' price limits are spread around it.
    pub fair_price: Money,
    /// The retail price a new stock slot starts with.
    pub default_price: Money,
    /// Flavour text for the UI.
    #[serde(default)]
    pub description: String,
}

impl GoodDef {
    /// What one unit costs the port to order: wholesale times research's
    /// [`Factor::WholesaleCost`](crate::research::Factor::WholesaleCost),
    /// rounded to the hundredth. Orders are paid at it and sales book it as
    /// their cost of goods.
    pub fn order_cost(&self, modifiers: Option<&crate::research::Modifiers>) -> Money {
        let factor =
            modifiers.map_or(1.0, |m| m.get(crate::research::Factor::WholesaleCost) as f64);
        self.wholesale.scaled(factor)
    }
}

/// How many units at `unit_cost` each `balance` pays for. Nothing when the
/// balance is negative; as many as fit in a `u32` when units are free.
pub fn affordable_units(balance: Money, unit_cost: Money) -> u32 {
    if balance.is_negative() {
        return 0;
    }
    if unit_cost.0 <= 0 {
        return u32::MAX;
    }
    (balance.0 / unit_cost.0).min(u32::MAX as i64) as u32
}

/// One good an object stocks, in `objects.ron`: `(good: "fizz", capacity: 24)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StockDef {
    /// Good id in `goods.ron`.
    pub good: String,
    /// The most units the object holds.
    pub capacity: u32,
}

/// What a placed object has on sale. Replicated, on the same entity as the
/// object's `PlacedObject`, for every object whose definition lists `stocks`.
/// Slots are in the order of the definition's `stocks`.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Stock {
    pub slots: Vec<StockSlot>,
}

impl Stock {
    pub fn slot(&self, good: &str) -> Option<&StockSlot> {
        self.slots.iter().find(|slot| slot.good == good)
    }

    /// Index of the slot holding `good`.
    pub fn slot_index(&self, good: &str) -> Option<usize> {
        self.slots.iter().position(|slot| slot.good == good)
    }
}

/// One good on sale at one object.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StockSlot {
    /// Good id in `goods.ron`.
    pub good: String,
    /// Units on hand.
    pub units: u32,
    /// The most units the slot holds.
    pub capacity: u32,
    /// Retail price per unit, set by the player.
    pub price: Money,
    /// Reorder automatically when running low. On by default.
    pub auto_restock: bool,
    /// Units on order and not yet delivered.
    pub incoming: u32,
    /// Game tick the order on its way arrives, if there is one.
    pub due: Option<u64>,
    /// The last order failed because the wallet could not cover it. Cleared
    /// when an order goes through.
    pub cannot_afford: bool,
    /// Switch to this good when all paid stock has sold.
    #[serde(default)]
    pub next_good: Option<String>,
}

impl StockSlot {
    pub fn is_empty(&self) -> bool {
        self.units == 0
    }

    /// Units needed to fill the slot, counting what is on order.
    pub fn shortfall(&self) -> u32 {
        self.capacity.saturating_sub(self.units + self.incoming)
    }
}

/// The port's money. One shared wallet for now. A replicated resource owned
/// by the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Wallet {
    pub balance: Money,
}

/// Sales of one good in one period.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GoodTotals {
    /// Good id in `goods.ron`.
    pub good: String,
    pub units_sold: u32,
    pub revenue: Money,
    /// Cost of the goods sold, at wholesale.
    pub cost: Money,
    /// Customers who wanted it but found the price too high.
    pub refused: u32,
    /// Units eaten off the shelves by pests.
    #[serde(default)]
    pub spoiled: u32,
    /// What the eaten units cost at wholesale. Paid for when they were
    /// ordered, so it does not move the wallet again; it is a loss against
    /// operating profit. Meals paid for and never eaten once cooking had
    /// started count here too.
    #[serde(default)]
    pub spoilage: Money,
    /// Units sold and then refunded: meals the customer paid for and left
    /// before eating. They are already taken off `units_sold`, `revenue`
    /// and `cost`.
    #[serde(default)]
    pub refunded: u32,
}

impl GoodTotals {
    /// Revenue minus cost of goods sold.
    pub fn gross_profit(&self) -> Money {
        self.revenue - self.cost
    }

    /// Gross profit as a fraction of revenue, or `None` with no revenue.
    pub fn margin(&self) -> Option<f64> {
        (self.revenue.0 != 0).then(|| self.gross_profit().0 as f64 / self.revenue.0 as f64)
    }
}

/// Money in and out over one period.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LedgerPeriod {
    /// Per good, in the order goods were first sold or refused.
    pub goods: Vec<GoodTotals>,
    /// Landing fees charged.
    pub landing_fees: Money,
    /// Spent on restock orders, at wholesale.
    pub restock: Money,
    /// Spent on building.
    pub building: Money,
    /// Refunded from bulldozing.
    pub refunds: Money,
    /// Staff wages, paid at each day rollover.
    #[serde(default)]
    pub wages: Money,
    /// Hiring fees paid when taking on staff.
    #[serde(default)]
    pub hiring: Money,
    /// Research funding, paid hourly while a bench stands.
    #[serde(default)]
    pub research: Money,
    /// Cash grants for reaching a port class.
    #[serde(default)]
    pub grants: Money,
    /// Spent designating rooms: each room type's cost per tile.
    #[serde(default)]
    pub rooms: Money,
    /// Rewards for the guide's goals (`protocol::guide`).
    #[serde(default)]
    pub rewards: Money,
}

impl LedgerPeriod {
    pub fn good(&self, good: &str) -> Option<&GoodTotals> {
        self.goods.iter().find(|totals| totals.good == good)
    }

    /// The totals for `good`, added if missing.
    pub fn good_mut(&mut self, good: &str) -> &mut GoodTotals {
        let index = match self.goods.iter().position(|totals| totals.good == good) {
            Some(index) => index,
            None => {
                self.goods.push(GoodTotals {
                    good: good.to_owned(),
                    ..default()
                });
                self.goods.len() - 1
            }
        };
        &mut self.goods[index]
    }

    /// Sales revenue over all goods.
    pub fn revenue(&self) -> Money {
        self.goods.iter().map(|g| g.revenue).sum()
    }

    /// Cost of goods sold over all goods.
    pub fn cost_of_goods(&self) -> Money {
        self.goods.iter().map(|g| g.cost).sum()
    }

    pub fn units_sold(&self) -> u32 {
        self.goods.iter().map(|g| g.units_sold).sum()
    }

    /// Gross profit: sales revenue minus cost of goods sold.
    pub fn gross_profit(&self) -> Money {
        self.revenue() - self.cost_of_goods()
    }

    /// Wholesale value of stock eaten by pests, over all goods.
    pub fn spoilage(&self) -> Money {
        self.goods.iter().map(|g| g.spoilage).sum()
    }

    pub fn units_spoiled(&self) -> u32 {
        self.goods.iter().map(|g| g.spoiled).sum()
    }

    /// Trading profit: sales revenue minus cost of goods sold, plus landing
    /// fees, minus wages and stock lost to pests. Building, rooms, hiring
    /// fees, research, grants, guide rewards and stock still on the shelves
    /// are not counted.
    pub fn operating_profit(&self) -> Money {
        self.gross_profit() + self.landing_fees - self.wages - self.spoilage()
    }

    /// Everything that came into the wallet.
    pub fn income(&self) -> Money {
        self.revenue() + self.landing_fees + self.refunds + self.grants + self.rewards
    }

    /// Everything that left the wallet. Spoilage is not here: the stock was
    /// paid for in `restock`.
    pub fn spending(&self) -> Money {
        self.restock + self.building + self.wages + self.hiring + self.research + self.rooms
    }

    /// How much the wallet moved: income minus spending.
    pub fn net_cash(&self) -> Money {
        self.income() - self.spending()
    }
}

/// The books: totals for the current day, the day before, and all time. A
/// replicated resource owned by the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Ledger {
    /// The game day `today` covers, starting at 1.
    pub day: u64,
    pub today: LedgerPeriod,
    pub yesterday: LedgerPeriod,
    pub all_time: LedgerPeriod,
}

/// One room's takings and costs over one period. See [`RoomLedger`].
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomPeriod {
    /// Sales made at objects inside the room.
    pub revenue: Money,
    /// Wholesale cost of those sales.
    pub cost_of_goods: Money,
    /// Wages of the staff assigned to the room, accrued while assigned.
    pub wages: Money,
    /// Customers who bought something in the room, each counted once a day.
    pub customers: u32,
    /// Units sold in the room.
    pub units_sold: u32,
    /// Wholesale value of stock in the room eaten by pests.
    pub spoilage: Money,
}

impl RoomPeriod {
    /// Revenue minus cost of goods sold.
    pub fn gross_profit(&self) -> Money {
        self.revenue - self.cost_of_goods
    }

    /// What the room earned after its staff and its pests: gross profit
    /// minus wages and spoilage.
    pub fn profit(&self) -> Money {
        self.gross_profit() - self.wages - self.spoilage
    }

    /// Revenue per customer, or `None` with no customers.
    pub fn spend_per_customer(&self) -> Option<Money> {
        (self.customers > 0).then(|| Money(self.revenue.0 / self.customers as i64))
    }
}

/// A room's own accounts, so the player compares bays rather than single
/// fridges. Replicated, on the room's entity next to
/// [`crate::rooms::Room`]. Added by the `economy` crate when a room is
/// designated; the economy books every sale at an object inside the room
/// here as well as in the port's [`Ledger`].
///
/// A room's figures are a breakdown, not extra money: the port ledger and
/// the wallet already hold every sale.
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomLedger {
    /// The game day `today` covers, starting at 1.
    pub day: u64,
    pub today: RoomPeriod,
    pub yesterday: RoomPeriod,
    pub all_time: RoomPeriod,
}

/// A sale, raised on the server for every one, fuel included. Not sent to
/// clients; registered by the `economy` crate.
///
/// For shop sales `buyer` is the peon, `object` the shop and `at` the tile
/// the buyer stood on. For fuel `buyer` is `None`, `object` is the pump that
/// fuelled the ship and `at` its tile.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct Sold {
    pub buyer: Option<Entity>,
    pub object: Entity,
    /// Good id in `goods.ron`.
    pub good: String,
    pub units: u32,
    pub at: TilePos,
}

/// Live notification of a completed customer purchase at a shop or counter.
#[derive(Message, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShopSale {
    pub at: TilePos,
}

/// Port-wide settings the player controls. A replicated resource owned by
/// the server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PortSettings {
    /// Charged to each ship when it docks. Higher fees make ships come less
    /// often. Zero is allowed.
    pub landing_fee: Money,
    /// The sign on the door. While closed no new ship is sent in, and one
    /// circling leaves without counting against the port; ships already
    /// down finish their visit. Saves from before the sign are open.
    #[serde(default = "open")]
    pub open: bool,
}

impl Default for PortSettings {
    fn default() -> Self {
        Self {
            landing_fee: Money::ZERO,
            open: true,
        }
    }
}

fn open() -> bool {
    true
}

/// A client's request to change prices and orders. The server validates it
/// and applies it or answers with [`crate::feedback::CommandRejected`].
///
/// Objects are addressed like `BuildCommand::RemoveObject`: by any tile the
/// object covers. The server uses the object on that tile that has
/// [`Stock`], standing objects first. `slot` indexes [`Stock::slots`].
///
/// Registered as a replicon client message by the `economy` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum EconomyCommand {
    /// Set the retail price of one slot. Must not be negative.
    SetPrice {
        object: TilePos,
        slot: usize,
        price: Money,
    },
    /// Turn automatic reordering of one slot on or off.
    SetAutoRestock {
        object: TilePos,
        slot: usize,
        enabled: bool,
    },
    /// Order stock for one slot now, at wholesale: `units` of it, or enough
    /// to fill the slot when `None`. More than the slot has room for orders
    /// only what fits. Refused if an order is already on its way, the slot
    /// is full, `units` is zero, or the wallet cannot cover it.
    RestockNow {
        object: TilePos,
        slot: usize,
        units: Option<u32>,
    },
    /// Set the landing fee. Must not be negative.
    SetLandingFee { fee: Money },
    /// Turn the sign: open for business, or closed to new ships.
    SetOpen { open: bool },
    SetShelfGood { object: TilePos, slot: usize, good: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_formats() {
        assert_eq!(Money::credits(1234).to_string(), "1,234.00 cr");
        assert_eq!(Money::hundredths(-123_456_789).amount(), "-1,234,567.89");
        assert_eq!(Money::hundredths(5).amount(), "0.05");
        assert_eq!(Money::hundredths(123_450).whole(), "1,235 cr");
        assert_eq!(Money::credits(-1_000_000).whole(), "-1,000,000 cr");
        assert_eq!(Money::ZERO.to_string(), "0.00 cr");
    }

    #[test]
    fn affordable_units_round_down() {
        let cost = Money::hundredths(95);
        assert_eq!(affordable_units(Money::credits(10), cost), 10);
        assert_eq!(affordable_units(Money::hundredths(94), cost), 0);
        assert_eq!(affordable_units(Money::credits(-5), cost), 0);
        assert_eq!(affordable_units(Money::credits(5), Money::ZERO), u32::MAX);
    }

    #[test]
    fn money_arithmetic() {
        let price = Money::hundredths(125);
        assert_eq!(price.times(4), Money::credits(5));
        assert_eq!(price.scaled(2.0), Money::hundredths(250));
        assert_eq!(
            [Money::credits(1), Money::credits(2)]
                .into_iter()
                .sum::<Money>(),
            Money::credits(3)
        );
        assert_eq!(-price, Money::hundredths(-125));
    }
}
