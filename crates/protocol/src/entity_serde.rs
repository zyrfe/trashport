//! Serde for `Entity` fields in replicated components.
//!
//! Bevy's `serialize` feature is off in this workspace, so `Entity` has no
//! serde impls. Mark the field `#[serde(with = "crate::entity_serde")]` and
//! `#[entities]`: the entity travels as its bits and replicon maps it to the
//! client's entity on arrival.

use bevy::prelude::Entity;
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub fn serialize<S: Serializer>(entity: &Entity, serializer: S) -> Result<S::Ok, S::Error> {
    entity.to_bits().serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Entity, D::Error> {
    let bits = u64::deserialize(deserializer)?;
    Entity::try_from_bits(bits).ok_or_else(|| D::Error::custom("invalid entity bits"))
}
