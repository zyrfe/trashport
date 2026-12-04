//! The economy's save section: the wallet, the ledger, the port settings,
//! every object's stock (orders on their way included), every room's
//! books, who has been counted as a customer today, and room wages not yet
//! booked.

use ::save::content::counted;
use ::save::{SaveEntities, SavedContent, Section, get, put, replace};
use bevy::prelude::*;
use protocol::build::PlacedObject;
use protocol::defs::GameData;
use protocol::economy::{Ledger, PortSettings, RoomLedger, Stock, Wallet};
use protocol::research::Modifiers;
use protocol::rooms::RoomId;
use protocol::save::Ent;
use serde::{Deserialize, Serialize};

use crate::room_books::{Served, WagesOwed};

#[derive(Serialize, Deserialize)]
struct Saved<T> {
    #[serde(with = "protocol::entity_serde")]
    entity: Entity,
    value: T,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct EconomySection {
    wallet: Option<Wallet>,
    ledger: Option<Ledger>,
    settings: Option<PortSettings>,
    /// Objects with stock. Objects that had none have none after the load.
    stocks: Vec<Saved<Stock>>,
    room_ledgers: Vec<Saved<RoomLedger>>,
    served_day: u64,
    served: Vec<(RoomId, Ent)>,
    wages_owed: Vec<(RoomId, f64)>,
}

fn all<C: Component + Clone>(world: &mut World) -> Vec<Saved<C>> {
    ::save::entities_with::<C>(world)
        .into_iter()
        .filter_map(|entity| {
            Some(Saved {
                entity,
                value: get(world, entity)?,
            })
        })
        .collect()
}

impl Section for EconomySection {
    const NAME: &'static str = "economy";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let served = world.resource::<Served>();
        let served_day = served.day;
        let mut seen: Vec<(RoomId, Ent)> = served.seen.iter().map(|(r, e)| (*r, Ent(*e))).collect();
        seen.sort();
        let mut wages_owed: Vec<(RoomId, f64)> = world
            .resource::<WagesOwed>()
            .0
            .iter()
            .map(|(r, v)| (*r, *v))
            .collect();
        wages_owed.sort_by_key(|(r, _)| *r);
        Self {
            wallet: world.get_resource::<Wallet>().cloned(),
            ledger: world.get_resource::<Ledger>().cloned(),
            settings: world.get_resource::<PortSettings>().cloned(),
            stocks: all::<Stock>(world),
            room_ledgers: all::<RoomLedger>(world),
            served_day,
            served: seen,
            wages_owed,
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        if let Some(wallet) = self.wallet {
            replace(world, wallet)?;
        }
        if let Some(ledger) = self.ledger {
            replace(world, ledger)?;
        }
        if let Some(settings) = self.settings {
            replace(world, settings)?;
        }
        // Objects given default stock as they were restored and that had
        // none when saved lose it again.
        let stocked: std::collections::HashSet<Entity> =
            self.stocks.iter().map(|s| s.entity).collect();
        for entity in ::save::entities_with::<Stock>(world) {
            if !stocked.contains(&entity) {
                put::<Stock>(world, entity, None);
            }
        }
        for saved in self.stocks {
            put(world, saved.entity, Some(saved.value));
        }
        for saved in self.room_ledgers {
            put(world, saved.entity, Some(saved.value));
        }
        let mut served = world.resource_mut::<Served>();
        served.day = self.served_day;
        served.seen = self.served.into_iter().map(|(r, e)| (r, e.0)).collect();
        world.resource_mut::<WagesOwed>().0 = self.wages_owed.into_iter().collect();
        Ok(())
    }
    /// Stock of a good no longer in `goods.ron` is thrown out. A shelf that
    /// lost a good is then set out again the way its object's definition
    /// lists them, so a good that took the old one's place gets its slot,
    /// empty; what is left on the other slots stays as it was.
    fn reconcile(world: &mut World, _: &SavedContent) -> Vec<String> {
        if !world.contains_resource::<GameData>() {
            return Vec::new();
        }
        let mut thrown_out = Vec::new();
        let modifiers = world.get_resource::<Modifiers>().cloned();
        world.resource_scope(|world, data: Mut<GameData>| {
            for entity in ::save::entities_with::<Stock>(world) {
                let Some(mut stock) = get::<Stock>(world, entity) else {
                    continue;
                };
                // Customized shelves keep their positions, inventory and prices even
                // if another shelf's good was removed from the catalog.
                let cabinet = world
                    .get::<PlacedObject>(entity)
                    .and_then(|o| data.object(&o.def));
                if let Some((def, kind)) = cabinet.and_then(|d| d.cabinet_kind().map(|k| (d, k))) {
                    let mut changed = false;
                    for i in 0..stock.slots.len() {
                        let shelf = &mut stock.slots[i];
                        if shelf
                            .next_good
                            .as_ref()
                            .is_some_and(|id| data.good(id).is_none())
                        {
                            thrown_out.extend(shelf.next_good.take());
                            changed = true;
                        }
                        if data.good(&shelf.good).is_some() {
                            continue;
                        }
                        thrown_out.push(shelf.good.clone());
                        let replacement = shelf
                            .next_good
                            .take()
                            .or_else(|| def.stocks.get(i).map(|slot| slot.good.clone()));
                        let available = |good: &protocol::economy::GoodDef| {
                            good.kind == kind
                                && !stock.slots.iter().any(|s| {
                                    s.good == good.id || s.next_good.as_ref() == Some(&good.id)
                                })
                        };
                        let next = replacement
                            .as_ref()
                            .and_then(|id| data.good(id))
                            .filter(|good| available(good))
                            .or_else(|| data.goods.iter().find(|good| available(good)));
                        if let Some(next) = next {
                            let shelf = &mut stock.slots[i];
                            shelf.good.clone_from(&next.id);
                            shelf.price = next.default_price;
                            shelf.units = 0;
                            shelf.incoming = 0;
                            shelf.due = None;
                            shelf.cannot_afford = false;
                        }
                        changed = true;
                    }
                    if changed {
                        stock.slots.retain(|slot| data.good(&slot.good).is_some());
                        put(world, entity, Some(stock));
                    }
                    continue;
                }
                let before = stock.slots.len();
                stock.slots.retain(|slot| {
                    let known = data.good(&slot.good).is_some();
                    if !known {
                        thrown_out.push(slot.good.clone());
                    }
                    known
                });
                if stock.slots.len() == before {
                    continue;
                }
                let fresh = world
                    .get::<PlacedObject>(entity)
                    .and_then(|object| data.object(&object.def))
                    .and_then(|def| crate::new_stock(def, &data, modifiers.as_ref()));
                let set_out = fresh.map(|mut fresh| {
                    for slot in &mut fresh.slots {
                        if let Some(kept) = stock.slot(&slot.good) {
                            *slot = kept.clone();
                        }
                    }
                    fresh
                });
                put(world, entity, set_out);
            }
        });
        if thrown_out.is_empty() {
            return Vec::new();
        }
        vec![format!(
            "threw out stock of goods no longer in goods.ron: {}",
            counted(thrown_out)
        )]
    }
}
