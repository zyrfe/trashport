//! Shared types for the `wear` crate. Object wear, breakdowns and the repair jobs they create.
//!
//! The `wear` crate registers these with replicon and owns the rules. Every
//! placed object that sells or pumps (anything with a
//! [`crate::economy::Stock`], and fuel pumps) carries a [`Condition`], and so
//! does every object with reasons of its own in `breakdowns.ron`
//! ([`BreakdownDefs::wears`]): the grill, the toilet, the jukebox. A broken
//! object carries [`OutOfOrder`] and a [`Breakdown`] saying why.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// The most wear an object can have. [`Condition::wear`] runs from 0 to this.
pub const MAX_WEAR: u8 = 100;

/// At or above this wear an object is due for preventive maintenance: a
/// low-priority repair job is posted for it.
pub const SERVICE_WEAR: u8 = 40;

/// At or above this wear every use carries a chance of breaking, growing
/// with wear. At [`MAX_WEAR`] the object breaks whether it is used or not.
pub const RISKY_WEAR: u8 = 60;

/// How worn an object is. Replicated, on the same entity as the object's
/// `PlacedObject`. 0 is new, [`MAX_WEAR`] is about to fall apart.
///
/// Only touched when the whole number changes, so it replicates rarely.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Condition {
    pub wear: u8,
}

impl Condition {
    /// Wear as a fraction of [`MAX_WEAR`], 0 to 1, for bars in the UI.
    pub fn fraction(&self) -> f32 {
        self.wear.min(MAX_WEAR) as f32 / MAX_WEAR as f32
    }

    /// Whether the object is due for preventive maintenance.
    pub fn needs_service(&self) -> bool {
        self.wear >= SERVICE_WEAR
    }

    /// Whether using the object risks breaking it.
    pub fn is_risky(&self) -> bool {
        self.wear >= RISKY_WEAR
    }
}

/// Marker: the object is broken. Replicated. Peons and fuelling skip
/// objects that carry it. Removed when the repair job is done.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutOfOrder;

/// Why a broken object broke, for the inspector. Replicated, present
/// exactly while [`OutOfOrder`] is.
///
/// `reason` is a predicate to follow the object's name: "Drink Cabinet" +
/// " " + "is dispensing only foam".
#[derive(Component, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Breakdown {
    pub reason: String,
    /// Game tick it broke.
    pub since: u64,
}

/// Wear done to an object from outside the wear crate, such as pests
/// chewing its cables. Written on the server; the `wear` crate adds it to
/// the object's wear on the next wear update.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WearDamage {
    pub object: Entity,
    /// Thousandths of a point of [`Condition::wear`].
    pub milli: u32,
    pub cause: WearCause,
}

/// Where outside wear came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WearCause {
    /// Pests chewing cables and hinges.
    Pests,
}

/// Wear across the port, for the HUD. A replicated resource owned by the
/// server.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WearReport {
    /// Objects out of order now.
    pub broken: u32,
    /// Working objects due for preventive maintenance now.
    pub needs_service: u32,
    /// Objects that wear, in total.
    pub objects: u32,
    /// The game day `*_today` counts cover, starting at 1.
    pub day: u64,
    /// Breakdowns since the day began.
    pub breakdowns_today: u32,
    /// Repairs and services finished since the day began.
    pub repairs_today: u32,
    pub breakdowns_all_time: u32,
    pub repairs_all_time: u32,
}

/// `assets/data/breakdowns.ron`: which objects wear, and what an object
/// says when it breaks.
///
/// Each breakdown draws one reason from the object's own list, by object id,
/// or from `fallback` when it has none. An object with a list of its own
/// wears and can break even if it sells nothing (see [`BreakdownDefs::wears`]),
/// so adding a machine with moving parts is a matter of giving it reasons.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BreakdownDefs {
    /// Reasons for objects with no list of their own.
    #[serde(default)]
    pub fallback: Vec<String>,
    /// Reasons by object id in `objects.ron`.
    #[serde(default)]
    pub objects: BTreeMap<String, Vec<String>>,
}

impl BreakdownDefs {
    /// The reasons an object of this definition can break for: its own
    /// list, or `fallback` if it has none. Empty only if both are.
    pub fn reasons(&self, object_id: &str) -> &[String] {
        match self.objects.get(object_id) {
            Some(own) if !own.is_empty() => own,
            _ => &self.fallback,
        }
    }

    /// Whether objects of this definition wear because they are listed
    /// here. Objects that sell or pump wear whether listed or not.
    pub fn wears(&self, object_id: &str) -> bool {
        self.objects
            .get(object_id)
            .is_some_and(|own| !own.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_fall_back() {
        let defs = BreakdownDefs {
            fallback: vec!["has given up".into()],
            objects: BTreeMap::from([
                (
                    "drink_cabinet".into(),
                    vec!["is dispensing only foam".into()],
                ),
                ("bare".into(), vec![]),
            ]),
        };
        assert_eq!(defs.reasons("drink_cabinet"), ["is dispensing only foam"]);
        assert_eq!(defs.reasons("bare"), ["has given up"]);
        assert!(defs.wears("drink_cabinet"));
        assert!(!defs.wears("bare") && !defs.wears("unknown"));
        assert_eq!(defs.reasons("unknown"), ["has given up"]);
        assert!(BreakdownDefs::default().reasons("x").is_empty());
    }

    #[test]
    fn condition_thresholds() {
        let worn = |wear| Condition { wear };
        assert!(!worn(SERVICE_WEAR - 1).needs_service());
        assert!(worn(SERVICE_WEAR).needs_service());
        assert!(!worn(RISKY_WEAR - 1).is_risky());
        assert!(worn(RISKY_WEAR).is_risky());
        assert_eq!(worn(MAX_WEAR).fraction(), 1.0);
    }
}
