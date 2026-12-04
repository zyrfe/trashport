//! Goods, stock, prices, the wallet and the ledger.
//!
//! Shared types live in `protocol::economy`; this crate registers them and
//! owns the rules. Everything here runs on the server only.
//!
//! - **Money** goes through the functions in this crate, which keep the
//!   [`Wallet`] and the [`Ledger`] in step: the wallet always moves by
//!   exactly [`LedgerPeriod::net_cash`] of the all-time ledger.
//! - **Building** is charged through the `build` crate's hooks: a
//!   [`BuildRequest`] the wallet cannot cover is refused, and a
//!   [`BuildApplied`] is charged. Bulldozing refunds [`tuning::REFUND_PERCENT`].
//!   With staffed construction money moves when the work is ordered, not
//!   when a technician finishes it; calling off a blueprint before it is
//!   built refunds all it cost.
//! - **Rooms** are charged the same way through the `rooms` crate's hooks:
//!   a [`RoomRequest`] whose designation cost the wallet cannot cover is
//!   refused, and a [`RoomApplied`] is charged, booked under `rooms`.
//! - **Other crates' money**: research funding, class grants and guide
//!   rewards arrive as a [`MoneyRequest`], which this crate answers, booking
//!   research funding under `research`, grants under `grants` and rewards
//!   under `rewards`.
//! - **Stock**: every placed object whose definition lists `stocks` gets a
//!   [`Stock`]. Slots start empty with auto-restock on, so a new cabinet
//!   orders its first delivery at once. Research's `TankCapacity` and
//!   `ShelfCapacity` set slot capacities, on new objects and on standing ones
//!   when they change ([`slot_capacity`]).
//! - **Restocking** is paid at wholesale (times `WholesaleCost`) when
//!   ordered and arrives [`delivery_ticks`] later. An order the wallet cannot
//!   cover does not happen and sets [`StockSlot::cannot_afford`].
//! - **Selling**: other crates call [`choose_purchase`] to see what a
//!   customer with a given price tolerance would buy, then [`Till::sell`],
//!   which also raises [`Sold`] for every sale, fuel included.
//! - **Spoilage**: stock eaten by pests (`protocol::pests::StockEaten`) is
//!   booked per good at its wholesale cost. The stock was paid for when it
//!   was ordered, so the wallet does not move; operating profit falls.
//! - **Rooms' own accounts**: every room carries a [`RoomLedger`]; each sale
//!   at an object inside a room is credited to it, and staff assigned to a
//!   room have their wages attributed to it. See [`room_books`].
//! - **Staff** are paid through [`Till::pay_wages`] and
//!   [`Till::charge_hiring_fee`], which never take the wallet below zero.
//!
//! Tuning values are in [`tuning`].

pub mod room_books;
mod save;
pub mod tuning;

use std::ops::Deref;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_replicon::prelude::*;
use build::{BuildApplied, BuildChange, BuildRequest, ObjectIndex};
use grid::Grid;
use net::{Role, is_server};
use protocol::build::PlacedObject;
use protocol::clock::GameClock;
use protocol::coords::TilePos;
use protocol::defs::{GameData, ObjectDef, ObjectLayer};
use protocol::economy::{
    EconomyCommand, GoodDef, GoodKind, Ledger, LedgerPeriod, Money, PortSettings, RoomLedger, ShopSale, Sold,
    Stock, StockSlot, Wallet,
};
use protocol::feedback::CommandRejected;
use protocol::pests::StockEaten;
use protocol::research::{Factor, Modifiers, MoneyDirection, MoneyReason, MoneyRequest};
use rooms::{RoomApplied, RoomRequest, Rooms};

pub use room_books::{SaleBooked, SaleRefunded};

pub struct EconomyPlugin;

/// The economy's systems in [`clock::SimSet::Main`]. Runs before ships and peons.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EconomySystems;

/// The economy's bookkeeping in [`clock::SimSet::Late`], after every sale and
/// every pest of the tick.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EconomyBooks;

impl Plugin for EconomyPlugin {
    fn build(&self, app: &mut App) {
        ::save::SaveAppExt::add_save_section::<save::EconomySection>(app);
        app.replicate::<Stock>()
            .replicate::<RoomLedger>()
            .replicate_resource::<Wallet>()
            .replicate_resource::<Ledger>()
            .replicate_resource::<PortSettings>()
            .add_client_message::<EconomyCommand>(Channel::Ordered)
            .add_server_message::<ShopSale>(Channel::Unreliable)
            .make_message_independent::<ShopSale>()
            .add_message::<Sold>()
            .add_message::<SaleBooked>()
            .add_message::<room_books::SaleRefunded>()
            // Registered by the pests crate too; either may come first.
            .add_message::<StockEaten>()
            .init_resource::<PendingRefund>()
            .init_resource::<room_books::Served>()
            .init_resource::<room_books::WagesOwed>()
            .add_observer(check_build_funds)
            .add_observer(charge_build)
            .add_observer(stock_placed_object)
            .add_observer(check_room_funds)
            .add_observer(charge_room)
            .add_observer(answer_money_request)
            .add_observer(room_books::open_room_books)
            .add_systems(Startup, open_books.run_if(is_server))
            .add_systems(
                Update,
                receive_economy_commands
                    .in_set(clock::CommandStep::Economy)
                    .run_if(is_server),
            )
            .configure_sets(
                FixedUpdate,
                EconomySystems
                    .in_set(clock::SimStep::Trade),
            )
            .configure_sets(
                FixedUpdate,
                EconomyBooks
                    .in_set(clock::SimStep::Books),
            )
            .add_systems(
                FixedUpdate,
                (
                    turn_ledger_page,
                    resize_stock.run_if(resource_exists_and_changed::<Modifiers>),
                    deliver_orders,
                    auto_restock,
                )
                    .chain()
                    .in_set(EconomySystems),
            )
            .add_systems(
                FixedUpdate,
                (
                    book_spoilage,
                    room_books::book_room_sales,
                    room_books::accrue_room_wages,
                )
                    .chain()
                    .in_set(EconomyBooks),
            );
    }
}

/// Spawns the wallet, ledger and port settings for a new game.
fn open_books(mut commands: Commands) {
    commands.spawn((
        Wallet {
            balance: tuning::STARTING_BALANCE,
        },
        Replicated,
    ));
    commands.spawn((
        Ledger {
            day: 1,
            ..default()
        },
        Replicated,
    ));
    commands.spawn((
        PortSettings {
            landing_fee: tuning::DEFAULT_LANDING_FEE,
            open: true,
        },
        Replicated,
    ));
}

// ---------------------------------------------------------------------------
// Research

/// A research factor, 1 when there are no modifiers.
pub fn factor(modifiers: Option<&Modifiers>, key: Factor) -> f64 {
    modifiers.map_or(1.0, |m| m.get(key) as f64)
}

/// What one unit of `good` costs the port: wholesale times research's
/// [`Factor::WholesaleCost`], rounded to the hundredth. Orders are paid at
/// it and sales book it as their cost of goods.
pub fn unit_cost(good: &GoodDef, modifiers: Option<&Modifiers>) -> Money {
    good.order_cost(modifiers)
}

/// Ticks from ordering to delivery: [`tuning::DELIVERY_TICKS`] times
/// research's [`Factor::RestockDeliveryTime`], rounded, at least 1.
pub fn delivery_ticks(modifiers: Option<&Modifiers>) -> u64 {
    let ticks = tuning::DELIVERY_TICKS as f64 * factor(modifiers, Factor::RestockDeliveryTime);
    ticks.round().max(1.0) as u64
}

/// The capacity of a slot whose definition says `base`: times research's
/// [`Factor::TankCapacity`] for fuel and [`Factor::ShelfCapacity`] for
/// anything else, rounded, at least 1.
pub fn slot_capacity(base: u32, good: Option<&GoodDef>, modifiers: Option<&Modifiers>) -> u32 {
    let key = if good.is_some_and(|good| good.kind == GoodKind::Fuel) {
        Factor::TankCapacity
    } else {
        Factor::ShelfCapacity
    };
    (base as f64 * factor(modifiers, key)).round().max(1.0) as u32
}

// ---------------------------------------------------------------------------
// Books

/// Applies `entry` to today's and the all-time ledger.
pub fn book(ledger: &mut Ledger, entry: impl Fn(&mut LedgerPeriod)) {
    entry(&mut ledger.today);
    entry(&mut ledger.all_time);
}

/// A completed sale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Sale {
    pub units: u32,
    /// Paid by the customer.
    pub revenue: Money,
    /// What the units sold cost the port: [`unit_cost`] each.
    pub cost: Money,
}

/// Sells up to `units` from `slot` at its price: stock down, wallet up, and
/// revenue and cost of goods booked. `None` if the slot is empty.
pub fn sell(
    slot: &mut StockSlot,
    good: &GoodDef,
    units: u32,
    wallet: &mut Wallet,
    ledger: &mut Ledger,
    modifiers: Option<&Modifiers>,
) -> Option<Sale> {
    let units = units.min(slot.units);
    if units == 0 {
        return None;
    }
    slot.units -= units;
    let sale = Sale {
        units,
        revenue: slot.price.times(units),
        cost: unit_cost(good, modifiers).times(units),
    };
    wallet.balance += sale.revenue;
    book(ledger, |period| {
        let totals = period.good_mut(&good.id);
        totals.units_sold += units;
        totals.revenue += sale.revenue;
        totals.cost += sale.cost;
    });
    Some(sale)
}

/// Takes back a sale: a meal paid for and never eaten. The buyer gets the
/// sale's revenue back and the sale comes off the books (units, revenue and
/// cost of goods), counted as refunded. With `restock` its units go back on
/// `slot`, if it is still there (cooking never started); without, they
/// were wasted, and their cost is booked as spoilage. Returns the spoilage
/// booked.
///
/// The wallet moves by exactly the revenue, as the books say, even if that
/// takes it below zero for a moment.
pub fn refund(
    slot: Option<&mut StockSlot>,
    good: &GoodDef,
    sale: Sale,
    restock: bool,
    wallet: &mut Wallet,
    ledger: &mut Ledger,
) -> Money {
    wallet.balance -= sale.revenue;
    let wasted = if restock { Money::ZERO } else { sale.cost };
    book(ledger, |period| {
        let totals = period.good_mut(&good.id);
        totals.units_sold = totals.units_sold.saturating_sub(sale.units);
        totals.revenue -= sale.revenue;
        totals.cost -= sale.cost;
        totals.refunded += sale.units;
        if !restock {
            totals.spoiled += sale.units;
            totals.spoilage += wasted;
        }
    });
    if restock && let Some(slot) = slot {
        slot.units = (slot.units + sale.units).min(slot.capacity);
    }
    wasted
}

/// Records a customer who wanted `good` but would not pay the price.
pub fn record_refusal(good: &str, ledger: &mut Ledger) {
    book(ledger, |period| period.good_mut(good).refused += 1);
}

/// Books `units` of `good` eaten by pests, at their [`unit_cost`]. The
/// wallet does not move: the stock was paid for when it was ordered.
/// Returns the value lost.
pub fn book_spoiled(
    good: &GoodDef,
    units: u32,
    ledger: &mut Ledger,
    modifiers: Option<&Modifiers>,
) -> Money {
    let value = unit_cost(good, modifiers).times(units);
    book(ledger, |period| {
        let totals = period.good_mut(&good.id);
        totals.spoiled += units;
        totals.spoilage += value;
    });
    value
}

/// Charges a docking ship the landing fee.
pub fn charge_landing_fee(fee: Money, wallet: &mut Wallet, ledger: &mut Ledger) {
    wallet.balance += fee;
    book(ledger, |period| period.landing_fees += fee);
}

/// Pays `amount` of wages if the wallet covers it, booking it as wages.
/// Returns whether it was paid. Never takes the wallet below zero.
pub fn pay_wages(amount: Money, wallet: &mut Wallet, ledger: &mut Ledger) -> bool {
    if amount.is_negative() || wallet.balance < amount {
        return false;
    }
    wallet.balance -= amount;
    book(ledger, |period| period.wages += amount);
    true
}

/// Charges a hiring fee if the wallet covers it. Returns whether it was
/// charged. Never takes the wallet below zero.
pub fn charge_hiring_fee(fee: Money, wallet: &mut Wallet, ledger: &mut Ledger) -> bool {
    if fee.is_negative() || wallet.balance < fee {
        return false;
    }
    wallet.balance -= fee;
    book(ledger, |period| period.hiring += fee);
    true
}

/// Why money moved, for [`move_money`]: which ledger line it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoneyLine {
    /// Research funding: spending under `research`.
    Research,
    /// A class grant: income under `grants`.
    Grant,
    /// Designating rooms: spending under `rooms`.
    Rooms,
    /// A guide step's reward: income under `rewards`.
    Reward,
}

impl From<MoneyReason> for MoneyLine {
    fn from(reason: MoneyReason) -> Self {
        match reason {
            MoneyReason::ResearchFunding => MoneyLine::Research,
            MoneyReason::ClassGrant(_) => MoneyLine::Grant,
            MoneyReason::GuideReward => MoneyLine::Reward,
        }
    }
}

/// Moves `delta` into the wallet (negative: out of it) and books it on
/// `line`, keeping the wallet and the ledger in step. A charge the wallet
/// cannot cover does not happen: returns false. Money into a spending line
/// is booked as negative spending, and money out of an income line as
/// negative income, so a refund or a claw-back still balances.
pub fn move_money(delta: Money, line: MoneyLine, wallet: &mut Wallet, ledger: &mut Ledger) -> bool {
    if delta.is_negative() && wallet.balance < -delta {
        return false;
    }
    wallet.balance += delta;
    book(ledger, |period| match line {
        MoneyLine::Research => period.research -= delta,
        MoneyLine::Rooms => period.rooms -= delta,
        MoneyLine::Grant => period.grants += delta,
        MoneyLine::Reward => period.rewards += delta,
    });
    true
}

/// Why a restock order did not happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderError {
    /// An order is already on its way.
    AlreadyOrdered,
    /// The slot is full.
    Full,
    /// The order was for nothing.
    Nothing,
    /// The wallet cannot cover the order's cost.
    CannotAfford(Money),
}

impl std::fmt::Display for OrderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OrderError::AlreadyOrdered => write!(f, "An order is already on its way"),
            OrderError::Full => write!(f, "Already full"),
            OrderError::Nothing => write!(f, "Nothing to order"),
            OrderError::CannotAfford(cost) => write!(f, "Not enough money: the order costs {cost}"),
        }
    }
}

/// Orders enough to fill `slot`, paid now at [`unit_cost`] each, arriving
/// [`delivery_ticks`] after `now`. Never takes the wallet below zero: an
/// order it cannot cover does not happen and sets
/// [`StockSlot::cannot_afford`].
pub fn place_order(
    slot: &mut StockSlot,
    good: &GoodDef,
    now: u64,
    wallet: &mut Wallet,
    ledger: &mut Ledger,
    modifiers: Option<&Modifiers>,
) -> Result<Money, OrderError> {
    place_order_of(slot, good, u32::MAX, now, wallet, ledger, modifiers)
}

/// Like [`place_order`], for at most `units`: an order larger than the room
/// left in the slot orders only what fits.
pub fn place_order_of(
    slot: &mut StockSlot,
    good: &GoodDef,
    units: u32,
    now: u64,
    wallet: &mut Wallet,
    ledger: &mut Ledger,
    modifiers: Option<&Modifiers>,
) -> Result<Money, OrderError> {
    if slot.incoming > 0 {
        return Err(OrderError::AlreadyOrdered);
    }
    if units == 0 {
        return Err(OrderError::Nothing);
    }
    let units = slot.shortfall().min(units);
    if units == 0 {
        return Err(OrderError::Full);
    }
    let cost = unit_cost(good, modifiers).times(units);
    if wallet.balance < cost {
        if !slot.cannot_afford {
            slot.cannot_afford = true;
        }
        return Err(OrderError::CannotAfford(cost));
    }
    wallet.balance -= cost;
    book(ledger, |period| period.restock += cost);
    slot.incoming = units;
    slot.due = Some(now + delivery_ticks(modifiers));
    slot.cannot_afford = false;
    Ok(cost)
}

/// Puts a due order on the shelf. Returns whether anything arrived.
pub fn deliver(slot: &mut StockSlot, now: u64) -> bool {
    match slot.due {
        Some(due) if due <= now => {
            slot.units = (slot.units + slot.incoming).min(slot.capacity);
            slot.incoming = 0;
            slot.due = None;
            true
        }
        _ => false,
    }
}

/// Whether auto-restock should order for this slot now.
pub fn wants_reorder(slot: &StockSlot, kind: GoodKind) -> bool {
    let percent = if kind == GoodKind::Fuel {
        tuning::FUEL_REORDER_PERCENT
    } else {
        tuning::REORDER_PERCENT
    };
    slot.auto_restock
        && slot.incoming == 0
        && slot.shortfall() > 0
        && u64::from(slot.units) * 100 <= u64::from(slot.capacity) * u64::from(percent)
}

/// A new, empty stock for an object definition, or `None` if it sells
/// nothing. Capacities follow research, see [`slot_capacity`].
pub fn new_stock(def: &ObjectDef, data: &GameData, modifiers: Option<&Modifiers>) -> Option<Stock> {
    if def.stocks.is_empty() {
        return None;
    }
    let slots = def
        .stocks
        .iter()
        .map(|stock| {
            let good = data.good(&stock.good);
            StockSlot {
                good: stock.good.clone(),
                units: 0,
                capacity: slot_capacity(stock.capacity, good, modifiers),
                price: good.map_or(Money::ZERO, |good| good.default_price),
                auto_restock: true,
                incoming: 0,
                due: None,
                cannot_afford: false,
                next_good: None,
            }
        })
        .collect();
    Some(Stock { slots })
}

/// Sets every slot of a standing object's `stock` to the capacity its
/// definition and research give it now. Units above a smaller capacity are
/// lost. Returns whether anything changed.
pub fn resize(
    stock: &mut Stock,
    def: &ObjectDef,
    data: &GameData,
    modifiers: Option<&Modifiers>,
) -> bool {
    let mut changed = false;
    for (slot, stock_def) in stock.slots.iter_mut().zip(&def.stocks) {
        if slot.good != stock_def.good && def.cabinet_kind().is_none() {
            continue;
        }
        let capacity = slot_capacity(stock_def.capacity, data.good(&slot.good), modifiers);
        if slot.capacity != capacity {
            slot.capacity = capacity;
            slot.units = slot.units.min(capacity);
            changed = true;
        }
    }
    changed
}

/// The refund for bulldozing something that cost `cost` credits.
pub fn refund_for(cost: i64) -> Money {
    Money(cost * 100 * tuning::REFUND_PERCENT / 100)
}

// ---------------------------------------------------------------------------
// Customers

/// Draws a customer's price tolerance: they pay up to `fair_price` times it.
/// Research's [`Factor::PriceTolerance`] is applied on top when they decide,
/// in [`choose_purchase`].
pub fn price_tolerance(rng: &mut fastrand::Rng) -> f64 {
    // Box-Muller.
    let u1 = rng.f64().max(f64::MIN_POSITIVE);
    let u2 = rng.f64();
    let normal = (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos();
    (tuning::PRICE_TOLERANCE_MEAN + tuning::PRICE_TOLERANCE_SPREAD * normal)
        .clamp(tuning::PRICE_TOLERANCE_MIN, tuning::PRICE_TOLERANCE_MAX)
}

/// The most a customer with `tolerance` pays for a good with `fair_price`.
pub fn price_limit(fair_price: Money, tolerance: f64) -> Money {
    fair_price.scaled(tolerance)
}

/// What a customer decides at an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Buy one unit from this slot.
    Buy(usize),
    /// Everything of the kind in stock costs more than they will pay. The
    /// slot is the one that came closest, to record the refusal against.
    TooExpensive(usize),
    /// The object sells the kind but has none left.
    OutOfStock,
    /// The object does not sell the kind.
    NotSold,
}

/// What a purchase decision reads: the goods, and research's modifiers if
/// the caller has them. [`Till`]'s `data` ([`Catalog`]) has both, so
/// passing `&till.data` to [`choose_purchase`] applies research's price
/// tolerance; plain [`GameData`] applies none.
pub trait Pricing {
    fn game_data(&self) -> &GameData;

    /// Research's modifiers, if known.
    fn modifiers(&self) -> Option<&Modifiers> {
        None
    }
}

impl Pricing for GameData {
    fn game_data(&self) -> &GameData {
        self
    }
}

impl Pricing for Res<'_, GameData> {
    fn game_data(&self) -> &GameData {
        self
    }
}

/// The goods and research's modifiers, for systems that sell. Derefs to
/// [`GameData`], so it reads like it.
#[derive(SystemParam)]
pub struct Catalog<'w> {
    data: Res<'w, GameData>,
    modifiers: Option<Res<'w, Modifiers>>,
}

impl Catalog<'_> {
    /// Research's modifiers, if research is in the game.
    pub fn modifiers(&self) -> Option<&Modifiers> {
        self.modifiers.as_deref()
    }
}

impl Deref for Catalog<'_> {
    type Target = GameData;
    fn deref(&self) -> &GameData {
        &self.data
    }
}

impl AsRef<GameData> for Catalog<'_> {
    fn as_ref(&self) -> &GameData {
        &self.data
    }
}

impl Pricing for Catalog<'_> {
    fn game_data(&self) -> &GameData {
        &self.data
    }

    fn modifiers(&self) -> Option<&Modifiers> {
        self.modifiers.as_deref()
    }
}

/// Decides what a customer looking for `kind` buys at an object with
/// `stock`. They accept any good of the kind whose price is within their
/// limit and pick one of those at random, using `pick` in `0..1`.
///
/// Their limit is the good's fair price times `tolerance` times research's
/// [`Factor::PriceTolerance`], when `data` carries modifiers (see
/// [`Pricing`]).
pub fn choose_purchase(
    stock: &Stock,
    data: &impl Pricing,
    kind: GoodKind,
    tolerance: f64,
    pick: f64,
) -> Choice {
    choose_for_species(stock, data, kind, tolerance, pick, "")
}

pub fn choose_for_species(
    stock: &Stock, data: &impl Pricing, kind: GoodKind,
    tolerance: f64, pick: f64, species: &str,
) -> Choice {
    let tolerance = tolerance * factor(data.modifiers(), Factor::PriceTolerance);
    let data = data.game_data();
    let mut sold_here = false;
    let mut acceptable = Vec::new();
    let mut closest: Option<(usize, f64)> = None;
    for (index, slot) in stock.slots.iter().enumerate() {
        let Some(good) = data.good(&slot.good).filter(|good| good.kind == kind) else {
            continue;
        };
        sold_here = true;
        if slot.units == 0 {
            continue;
        }
        if slot.price <= price_limit(good.fair_price, tolerance) {
            acceptable.push(index);
            if good.favorites.iter().any(|id| id == species) {
                acceptable.extend([index, index]);
            }
        } else {
            let ratio = slot.price.0 as f64 / good.fair_price.0.max(1) as f64;
            if closest.is_none_or(|(_, best)| ratio < best) {
                closest = Some((index, ratio));
            }
        }
    }
    if !acceptable.is_empty() {
        let at = ((pick.clamp(0.0, 0.999_999)) * acceptable.len() as f64) as usize;
        return Choice::Buy(acceptable[at.min(acceptable.len() - 1)]);
    }
    match (closest, sold_here) {
        (Some((index, _)), _) => Choice::TooExpensive(index),
        (None, true) => Choice::OutOfStock,
        (None, false) => Choice::NotSold,
    }
}

/// Whether `stock` sells goods of `kind` at all.
pub fn sells_kind(stock: &Stock, data: &GameData, kind: GoodKind) -> bool {
    stock
        .slots
        .iter()
        .any(|slot| data.good(&slot.good).is_some_and(|good| good.kind == kind))
}

/// Whether `stock` has any goods of `kind` on the shelf.
pub fn has_kind_in_stock(stock: &Stock, data: &GameData, kind: GoodKind) -> bool {
    stock
        .slots
        .iter()
        .any(|slot| slot.units > 0 && data.good(&slot.good).is_some_and(|good| good.kind == kind))
}

/// The wallet and ledger, for systems that take money. Server only.
#[derive(SystemParam)]
pub struct Till<'w> {
    pub wallet: ResMut<'w, Wallet>,
    pub ledger: ResMut<'w, Ledger>,
    /// The goods, with research's modifiers. Derefs to [`GameData`].
    pub data: Catalog<'w>,
    pub sold: MessageWriter<'w, Sold>,
    shop_sales: MessageWriter<'w, ToClients<ShopSale>>,
    pub booked: MessageWriter<'w, SaleBooked>,
    pub refunded: MessageWriter<'w, room_books::SaleRefunded>,
}

/// Who bought, from what, and where, for [`Sold`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaleAt {
    /// The peon paying, or `None` for fuel.
    pub buyer: Option<Entity>,
    /// The shop, or the pump for fuel.
    pub object: Entity,
    /// Where the buyer stood, or the pump's tile for fuel.
    pub at: TilePos,
}

impl Till<'_> {
    /// Sells up to `units` from `slot` and raises [`Sold`]. See [`sell`].
    pub fn sell(&mut self, slot: &mut StockSlot, units: u32, sale_at: SaleAt) -> Option<Sale> {
        let good = self.data.good(&slot.good)?.clone();
        let sale = sell(
            slot,
            &good,
            units,
            &mut self.wallet,
            &mut self.ledger,
            self.data.modifiers(),
        )?;
        self.booked.write(SaleBooked {
            buyer: sale_at.buyer,
            object: sale_at.object,
            at: sale_at.at,
            sale,
        });
        if sale_at.buyer.is_some() {
            self.shop_sales.write(ToClients {
                targets: SendTargets::All,
                message: ShopSale { at: sale_at.at },
            });
        }
        self.sold.write(Sold {
            buyer: sale_at.buyer,
            object: sale_at.object,
            good: good.id,
            units: sale.units,
            at: sale_at.at,
        });
        Some(sale)
    }

    /// See [`pay_wages`].
    pub fn pay_wages(&mut self, amount: Money) -> bool {
        pay_wages(amount, &mut self.wallet, &mut self.ledger)
    }

    /// See [`charge_hiring_fee`].
    pub fn charge_hiring_fee(&mut self, fee: Money) -> bool {
        charge_hiring_fee(fee, &mut self.wallet, &mut self.ledger)
    }

    /// Takes back a sale made at `object` from `slot`, and tells the room
    /// books, against `room` if given (the diner a back kitchen's meal was
    /// sold in) or else the room `object` counts for. See [`refund`].
    /// Returns the spoilage booked.
    pub fn refund(
        &mut self,
        slot: Option<&mut StockSlot>,
        good: &str,
        object: Entity,
        sale: Sale,
        restock: bool,
        room: Option<protocol::rooms::RoomId>,
    ) -> Money {
        let Some(good) = self.data.good(good).cloned() else {
            return Money::ZERO;
        };
        let wasted = refund(
            slot,
            &good,
            sale,
            restock,
            &mut self.wallet,
            &mut self.ledger,
        );
        self.refunded.write(room_books::SaleRefunded {
            object,
            room,
            sale,
            wasted,
        });
        wasted
    }

    /// Records a customer refusing the price of `good`.
    pub fn record_refusal(&mut self, good: &str) {
        record_refusal(good, &mut self.ledger);
    }

    pub fn charge_landing_fee(&mut self, fee: Money) {
        charge_landing_fee(fee, &mut self.wallet, &mut self.ledger);
    }

    /// Research's modifiers, if research is in the game.
    pub fn modifiers(&self) -> Option<&Modifiers> {
        self.data.modifiers()
    }
}

// ---------------------------------------------------------------------------
// Money for other crates

/// Answers a [`MoneyRequest`] from research or the profile: moves the money
/// and books it, or refuses a charge the wallet cannot cover. With no
/// wallet in the app it is left unanswered.
fn answer_money_request(
    mut request: On<MoneyRequest>,
    wallet: Option<ResMut<Wallet>>,
    ledger: Option<ResMut<Ledger>>,
) {
    let (Some(mut wallet), Some(mut ledger)) = (wallet, ledger) else {
        return;
    };
    let request = request.event_mut();
    let amount = request.amount.max(Money::ZERO);
    let delta = match request.direction {
        MoneyDirection::Charge => -amount,
        MoneyDirection::Grant => amount,
    };
    if move_money(delta, request.reason.into(), &mut wallet, &mut ledger) {
        request.pay();
    } else {
        request.refuse();
    }
}

// ---------------------------------------------------------------------------
// Building

/// The refund worked out when a removal is requested, paid if it is applied.
/// Build commands are processed one at a time, so one slot is enough.
#[derive(Resource, Default)]
struct PendingRefund(Option<Money>);

/// "Not enough money" with the cost and the balance.
fn not_enough(cost: Money, wallet: &Wallet) -> String {
    format!(
        "Not enough money: costs {}, the wallet has {}",
        cost.whole(),
        wallet.balance.whole()
    )
}

/// Refuses builds the wallet cannot cover, and works out bulldozing refunds
/// while the grid still shows what is being removed.
fn check_build_funds(
    mut request: On<BuildRequest>,
    wallet: Option<Res<Wallet>>,
    grid: Res<Grid>,
    data: Res<GameData>,
    mut pending: ResMut<PendingRefund>,
) {
    let cost = Money::credits(request.cost());
    let credit = Money::credits(request.plan.blueprint_refund());
    let due = cost - credit;
    if let Some(wallet) = wallet
        && due > Money::ZERO && wallet.balance < due
    {
        request.event_mut().refuse(not_enough(due, &wallet));
        return;
    }
    let refund: Money = request
        .plan
        .changes
        .iter()
        .map(|change| match change {
            BuildChange::DespawnObject { object, .. } => data
                .object(&object.def)
                .map_or(Money::ZERO, |def| refund_for(def.cost)),
            BuildChange::Floor { tile, floor } if floor.is_none() => data
                .floor(grid.floor(*tile))
                .map_or(Money::ZERO, |def| refund_for(def.cost)),
            BuildChange::Wall { edge, wall } if wall.is_none() && !matches!(request.command, protocol::build::BuildCommand::MoveDoor { .. }) => data
                .wall(grid.wall(*edge))
                .map_or(Money::ZERO, |def| refund_for(def.cost)),
            _ => Money::ZERO,
        })
        .sum();
    pending.0 = Some(refund + credit);
}

/// Charges an applied build and pays its refund.
fn charge_build(
    applied: On<BuildApplied>,
    wallet: Option<ResMut<Wallet>>,
    ledger: Option<ResMut<Ledger>>,
    mut pending: ResMut<PendingRefund>,
) {
    let refund = pending.0.take().unwrap_or_default();
    let (Some(mut wallet), Some(mut ledger)) = (wallet, ledger) else {
        return;
    };
    let cost = Money::credits(applied.cost);
    wallet.balance -= cost;
    wallet.balance += refund;
    book(&mut ledger, |period| {
        period.building += cost;
        period.refunds += refund;
    });
}

/// Refuses room commands whose designation cost the wallet cannot cover.
fn check_room_funds(mut request: On<RoomRequest>, wallet: Option<Res<Wallet>>) {
    let cost = Money::credits(request.cost());
    if let Some(wallet) = wallet
        && cost > Money::ZERO
        && wallet.balance < cost
    {
        request.event_mut().refuse(not_enough(cost, &wallet));
    }
}

/// Charges an applied room command its designation cost, and pays back
/// [`tuning::REFUND_PERCENT`] of the designation cost of the tiles it took
/// out of a room (shrinking or deleting it), like bulldozing.
fn charge_room(
    applied: On<RoomApplied>,
    data: Res<GameData>,
    wallet: Option<ResMut<Wallet>>,
    ledger: Option<ResMut<Ledger>>,
) {
    let (Some(mut wallet), Some(mut ledger)) = (wallet, ledger) else {
        return;
    };
    let cost = Money::credits(applied.cost);
    if cost > Money::ZERO {
        // Checked in the request, and nothing else moves money between the
        // two, so this always goes through.
        let charged = move_money(-cost, MoneyLine::Rooms, &mut wallet, &mut ledger);
        debug_assert!(charged, "room charge checked in the request");
    }
    let refund = room_refund(&data, &applied.plan);
    if refund > Money::ZERO {
        wallet.balance += refund;
        book(&mut ledger, |period| period.refunds += refund);
    }
}

/// What undesignating the tiles a room command takes out of a room pays
/// back: [`tuning::REFUND_PERCENT`] of what designating them cost.
pub fn room_refund(data: &GameData, plan: &rooms::RoomPlan) -> Money {
    if plan.remove.is_empty() {
        return Money::ZERO;
    }
    let per_tile = data
        .room_type(&plan.kind)
        .map_or(0, |def| def.cost_per_tile.max(0));
    refund_for(per_tile.saturating_mul(plan.remove.len() as i64))
}

/// Gives a newly placed object that sells things its empty [`Stock`].
fn stock_placed_object(
    add: On<Add<PlacedObject>>,
    role: Option<Res<Role>>,
    objects: Query<&PlacedObject>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    mut commands: Commands,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    let Ok(object) = objects.get(add.entity) else {
        return;
    };
    if let Some(stock) = data
        .object(&object.def)
        .and_then(|def| new_stock(def, &data, modifiers.as_deref()))
    {
        commands.entity(add.entity).insert(stock);
    }
}

// ---------------------------------------------------------------------------
// Tick systems

/// Starts a new day's page in the ledger, and in every room's, when the
/// game day changes.
fn turn_ledger_page(
    clock: Res<GameClock>,
    mut ledger: ResMut<Ledger>,
    mut rooms: Query<&mut RoomLedger>,
    mut served: ResMut<room_books::Served>,
) {
    let day = clock.day();
    if ledger.day != day {
        let ledger = &mut *ledger;
        ledger.yesterday = std::mem::take(&mut ledger.today);
        ledger.day = day;
    }
    for mut books in &mut rooms {
        if books.day != day {
            room_books::turn_page(&mut books, day);
        }
    }
    if served.day != day {
        served.reset(day);
    }
}

/// Gives standing stock the capacities research gives it now.
fn resize_stock(
    data: Res<GameData>,
    modifiers: Res<Modifiers>,
    mut stocks: Query<(&PlacedObject, &mut Stock)>,
) {
    for (object, mut stock) in &mut stocks {
        let Some(def) = data.object(&object.def) else {
            continue;
        };
        // Only touch stock that changes, so replication sends nothing else.
        let mut copy = stock.bypass_change_detection().clone();
        if resize(&mut copy, def, &data, Some(&modifiers)) {
            *stock = copy;
        }
    }
}

fn deliver_orders(clock: Res<GameClock>, mut stocks: Query<&mut Stock>) {
    for mut stock in &mut stocks {
        let due = stock
            .slots
            .iter()
            .any(|slot| slot.due.is_some_and(|due| due <= clock.tick));
        if due {
            for slot in &mut stock.slots {
                deliver(slot, clock.tick);
            }
        }
    }
}

fn auto_restock(
    clock: Res<GameClock>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    mut stocks: Query<&mut Stock>,
    mut wallet: ResMut<Wallet>,
    mut ledger: ResMut<Ledger>,
) {
    for mut stock in &mut stocks {
        for index in 0..stock.slots.len() {
            if let Some(id) = &stock.slots[index].next_good {
                if let Some(next) = data.good(id) {
                    if stock.slots[index].units != 0 || stock.slots[index].incoming != 0 {
                        continue;
                    }
                    let slot = &mut stock.slots[index];
                    slot.good.clone_from(&next.id);
                    slot.price = next.default_price;
                    slot.cannot_afford = false;
                }
                stock.slots[index].next_good = None;
            }
            let slot = &stock.slots[index];
            let Some(good) = data.good(&slot.good) else {
                continue;
            };
            if !wants_reorder(slot, good.kind) {
                continue;
            }
            // A failed order leaves `cannot_afford` set for the UI and is
            // retried next tick.
            let _ = place_order(
                &mut stock.slots[index],
                good,
                clock.tick,
                &mut wallet,
                &mut ledger,
                modifiers.as_deref(),
            );
        }
    }
}

/// Books stock eaten by pests as spoilage, in the port's ledger and in the
/// ledger of the room the shelf stands in.
fn book_spoilage(
    mut eaten: MessageReader<StockEaten>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    mut ledger: ResMut<Ledger>,
    rooms: Option<Res<Rooms>>,
    mut room_ledgers: Query<&mut RoomLedger>,
) {
    for meal in eaten.read() {
        let Some(good) = data.good(&meal.good) else {
            continue;
        };
        let value = book_spoiled(good, meal.units, &mut ledger, modifiers.as_deref());
        if let Some(mut books) = rooms
            .as_deref()
            .and_then(|rooms| room_books::room_ledger_entity(rooms, meal.object))
            .and_then(|entity| room_ledgers.get_mut(entity).ok())
        {
            room_books::book(&mut books, |period| period.spoilage += value);
        }
    }
}

// ---------------------------------------------------------------------------
// Commands

/// The object at `tile` that has a [`Stock`], standing objects first.
pub fn stocked_object_at(
    index: &ObjectIndex,
    tile: TilePos,
    has_stock: impl Fn(Entity) -> bool,
) -> Option<Entity> {
    [ObjectLayer::Standard, ObjectLayer::Ground]
        .into_iter()
        .filter_map(|layer| index.at(tile, layer))
        .find(|&entity| has_stock(entity))
}

fn receive_economy_commands(
    mut received: MessageReader<FromClient<EconomyCommand>>,
    index: Res<ObjectIndex>,
    mut stocks: Query<&mut Stock>,
    mut settings: ResMut<PortSettings>,
    mut wallet: ResMut<Wallet>,
    mut ledger: ResMut<Ledger>,
    data: Res<GameData>,
    modifiers: Option<Res<Modifiers>>,
    clock: Res<GameClock>,
    mut rejections: MessageWriter<ToClients<CommandRejected>>,
) {
    for FromClient { client_id, message } in received.read() {
        let result = (|| -> Result<(), String> {
            let slot_of = |object: TilePos, slot: usize| {
                let entity = stocked_object_at(&index, object, |e| stocks.contains(e))
                    .ok_or_else(|| "Nothing there sells anything".to_owned())?;
                let len = stocks.get(entity).map_or(0, |stock| stock.slots.len());
                if slot >= len {
                    return Err("No such shelf".to_owned());
                }
                Ok(entity)
            };
            match message {
                EconomyCommand::SetShelfGood { object, slot, good } => {
                    let entity = slot_of(*object, *slot)?;
                    let kind = index.get(entity).and_then(|o| data.object(&o.def))
                        .and_then(ObjectDef::cabinet_kind).ok_or("Select a food or drink cabinet")?;
                    let selected = data.good(good).filter(|g| g.kind == kind)
                        .ok_or("That item does not belong in this cabinet")?;
                    let mut stock = stocks.get_mut(entity).map_err(|e| e.to_string())?;
                    if stock.slots.iter().enumerate().any(|(i, s)| i != *slot &&
                        (s.good == *good || s.next_good.as_ref() == Some(good))) {
                        return Err("Another shelf already carries that item".into());
                    }
                    let shelf = &mut stock.slots[*slot];
                    shelf.next_good = (shelf.good != selected.id).then(|| selected.id.clone());
                }
                EconomyCommand::SetPrice {
                    object,
                    slot,
                    price,
                } => {
                    if price.is_negative() || *price > tuning::MAX_PRICE {
                        return Err(format!("Prices go from 0 to {}", tuning::MAX_PRICE.whole()));
                    }
                    let entity = slot_of(*object, *slot)?;
                    let mut stock = stocks.get_mut(entity).map_err(|e| e.to_string())?;
                    if stock.slots[*slot].price != *price {
                        stock.slots[*slot].price = *price;
                    }
                }
                EconomyCommand::SetAutoRestock {
                    object,
                    slot,
                    enabled,
                } => {
                    let entity = slot_of(*object, *slot)?;
                    let mut stock = stocks.get_mut(entity).map_err(|e| e.to_string())?;
                    if stock.slots[*slot].auto_restock != *enabled {
                        stock.slots[*slot].auto_restock = *enabled;
                    }
                }
                EconomyCommand::RestockNow {
                    object,
                    slot,
                    units,
                } => {
                    let entity = slot_of(*object, *slot)?;
                    let mut stock = stocks.get_mut(entity).map_err(|e| e.to_string())?;
                    let slot = &mut stock.slots[*slot];
                    if slot.next_good.is_some() {
                        return Err("This shelf is selling through before switching items".into());
                    }
                    let good = data
                        .good(&slot.good)
                        .ok_or_else(|| format!("Unknown good `{}`", slot.good))?;
                    place_order_of(
                        slot,
                        good,
                        units.unwrap_or(u32::MAX),
                        clock.tick,
                        &mut wallet,
                        &mut ledger,
                        modifiers.as_deref(),
                    )
                    .map_err(|err| err.to_string())?;
                }
                EconomyCommand::SetLandingFee { fee } => {
                    if fee.is_negative() || *fee > tuning::MAX_PRICE {
                        return Err(format!(
                            "Landing fees go from 0 to {}",
                            tuning::MAX_PRICE.whole()
                        ));
                    }
                    if settings.landing_fee != *fee {
                        settings.landing_fee = *fee;
                    }
                }
                EconomyCommand::SetOpen { open } => {
                    if settings.open != *open {
                        settings.open = *open;
                        info!("the port is {}", if *open { "open" } else { "closed" });
                    }
                }
            }
            Ok(())
        })();
        if let Err(reason) = result {
            debug!("rejected {message:?}: {reason}");
            net::reject(&mut rejections, *client_id, reason);
        }
    }
}

#[cfg(test)]
mod tests;
