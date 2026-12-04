//! Rooms' own accounts: every designated room carries a [`RoomLedger`], so
//! the player compares bays rather than single fridges.
//!
//! - **Sales**: [`Till::sell`](crate::Till::sell) writes a [`SaleBooked`]
//!   next to every `Sold`, with the money `Sold` does not carry. In
//!   [`crate::EconomyBooks`], each one at an object that counts for a room
//!   (`rooms::Rooms::room_of_object`: its whole footprint is inside) is
//!   credited to that room: revenue, cost of goods, units, and the buyer as a
//!   customer served, once per room per day. A meal from a back kitchen's
//!   cooker is credited to the diner it was sold in
//!   (`rooms::Rooms::books_for`), and so is its refund.
//! - **Wages**: staff assigned to a room in the replicated
//!   `protocol::peons::StaffRoster` have their daily wage attributed to it as
//!   it accrues, booked each game hour.
//! - **Spoilage**: stock pests eat off a shelf in a room.
//!
//! A room's figures are a breakdown of the port's ledger: no money moves
//! here.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use net::Role;
use protocol::clock::{GameClock, TICKS_PER_DAY};
use protocol::coords::TilePos;
use protocol::economy::{Money, RoomLedger, RoomPeriod};
use protocol::peons::{StaffRoster, StaffState};
use protocol::rooms::{Room, RoomId};
use rooms::Rooms;

use crate::Sale;

/// Game ticks between bookings of attributed wages: one game hour.
pub const WAGE_BOOKING_TICKS: u64 = TICKS_PER_DAY / 24;

/// Server only: a sale and its money. Written by [`crate::Till::sell`] next
/// to every `protocol::economy::Sold`, for the books.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaleBooked {
    pub buyer: Option<Entity>,
    /// The object the sale was made at.
    pub object: Entity,
    /// Where the buyer stood.
    pub at: TilePos,
    pub sale: Sale,
}

/// Server only: a sale taken back by [`crate::Till::refund`], for the
/// books: a meal paid for and never eaten. `wasted` is the spoilage booked
/// with it, zero if the units went back on the shelf.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaleRefunded {
    pub object: Entity,
    /// The room the sale was made in, when the caller knows it: a meal
    /// from a back kitchen is booked to the diner it was sold in.
    pub room: Option<RoomId>,
    pub sale: Sale,
    pub wasted: Money,
}

/// Who has been counted as a customer of which room today. Server only.
#[derive(Resource, Debug, Default)]
pub struct Served {
    pub day: u64,
    pub(crate) seen: HashSet<(RoomId, Entity)>,
}

impl Served {
    pub(crate) fn reset(&mut self, day: u64) {
        self.day = day;
        self.seen.clear();
    }

    /// Counts `buyer` as a customer of `room`; true the first time today.
    pub fn first_visit(&mut self, room: RoomId, buyer: Entity) -> bool {
        self.seen.insert((room, buyer))
    }
}

/// Applies `entry` to a room's today and all-time periods.
pub fn book(ledger: &mut RoomLedger, entry: impl Fn(&mut RoomPeriod)) {
    entry(&mut ledger.today);
    entry(&mut ledger.all_time);
}

/// Starts a new day's page.
pub fn turn_page(ledger: &mut RoomLedger, day: u64) {
    ledger.yesterday = std::mem::take(&mut ledger.today);
    ledger.day = day;
}

/// Books one sale in a room: money, units, and the customer if new today.
pub fn book_sale(ledger: &mut RoomLedger, sale: &Sale, new_customer: bool) {
    book(ledger, |period| {
        period.revenue += sale.revenue;
        period.cost_of_goods += sale.cost;
        period.units_sold += sale.units;
        if new_customer {
            period.customers += 1;
        }
    });
}

/// The entity carrying the ledger of the room `object` counts for.
pub fn room_ledger_entity(rooms: &Rooms, object: Entity) -> Option<Entity> {
    rooms
        .room_of_object(object)
        .and_then(|room| rooms.entity(room))
}

/// Gives a newly designated room its empty ledger.
pub(crate) fn open_room_books(
    add: On<Add<Room>>,
    role: Option<Res<Role>>,
    clock: Option<Res<GameClock>>,
    mut commands: Commands,
) {
    if role.is_none_or(|role| *role != Role::Server) {
        return;
    }
    commands.entity(add.entity).insert(RoomLedger {
        day: clock.map_or(1, |clock| clock.day()),
        ..default()
    });
}

/// Credits each sale made inside a room to that room, and takes refunds
/// back off it.
pub(crate) fn book_room_sales(
    mut booked: MessageReader<SaleBooked>,
    mut refunded: MessageReader<SaleRefunded>,
    rooms: Option<Res<Rooms>>,
    mut ledgers: Query<&mut RoomLedger>,
    mut served: ResMut<Served>,
) {
    let Some(rooms) = rooms else {
        booked.clear();
        refunded.clear();
        return;
    };
    for refund in refunded.read() {
        let Some(mut ledger) = refund
            .room
            .filter(|room| rooms.get(*room).is_some())
            .or_else(|| rooms.books_for(refund.object, None))
            .and_then(|room| rooms.entity(room))
            .and_then(|entity| ledgers.get_mut(entity).ok())
        else {
            continue;
        };
        let (sale, wasted) = (refund.sale, refund.wasted);
        book(&mut ledger, |period| {
            period.revenue -= sale.revenue;
            period.cost_of_goods -= sale.cost;
            period.units_sold = period.units_sold.saturating_sub(sale.units);
            period.spoilage += wasted;
        });
    }
    for booked in booked.read() {
        let Some(room) = rooms.books_for(booked.object, Some(booked.at)) else {
            continue;
        };
        let Some(mut ledger) = rooms
            .entity(room)
            .and_then(|entity| ledgers.get_mut(entity).ok())
        else {
            continue;
        };
        let new_customer = booked
            .buyer
            .is_some_and(|buyer| served.first_visit(room, buyer));
        book_sale(&mut ledger, &booked.sale, new_customer);
    }
}

/// Wages run up per room since they were last booked, in hundredths.
/// Server only; a resource so a save keeps it.
#[derive(Resource, Default, Debug)]
pub(crate) struct WagesOwed(pub(crate) HashMap<RoomId, f64>);

/// Wage per tick, in hundredths, of every room's assigned staff.
pub fn assigned_wages(roster: &StaffRoster) -> HashMap<RoomId, f64> {
    let mut per_room: HashMap<RoomId, f64> = HashMap::new();
    for entry in &roster.staff {
        let Some(room) = entry.room else {
            continue;
        };
        if entry.state == StaffState::Leaving {
            continue;
        }
        *per_room.entry(room).or_default() += entry.wage.0 as f64 / TICKS_PER_DAY as f64;
    }
    per_room
}

/// Runs up the wages of staff assigned to rooms, and books them in each
/// room's ledger once a game hour.
pub(crate) fn accrue_room_wages(
    clock: Res<GameClock>,
    roster: Option<Res<StaffRoster>>,
    rooms: Option<Res<Rooms>>,
    mut ledgers: Query<&mut RoomLedger>,
    mut owed: ResMut<WagesOwed>,
) {
    if let Some(roster) = roster.as_deref() {
        for (room, per_tick) in assigned_wages(roster) {
            *owed.0.entry(room).or_default() += per_tick;
        }
    }
    if !clock.tick.is_multiple_of(WAGE_BOOKING_TICKS) || owed.0.is_empty() {
        return;
    }
    let Some(rooms) = rooms else {
        owed.0.clear();
        return;
    };
    for (room, hundredths) in owed.0.iter_mut() {
        let whole = hundredths.floor();
        if whole < 1.0 {
            continue;
        }
        *hundredths -= whole;
        if let Some(mut ledger) = rooms
            .entity(*room)
            .and_then(|entity| ledgers.get_mut(entity).ok())
        {
            let wages = Money(whole as i64);
            book(&mut ledger, |period| period.wages += wages);
        }
    }
    owed.0.retain(|room, _| rooms.get(*room).is_some());
}
