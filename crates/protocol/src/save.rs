//! Shared types for the `save` crate: the save status every client sees,
//! the command players send about saving, the message when a save is done,
//! and the entity mapping a save file uses.
//!
//! Slots on disk, the file format and the sections are in the `save` crate;
//! the types here are only what travels between server and clients, and the
//! hook [`crate::entity_serde`] uses to write entities as save ids.

use std::cell::RefCell;
use std::collections::HashMap;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// How the game is being saved. A replicated resource owned by the server;
/// a game that saves into no slot (tests, a quick game) has the default.
///
/// Registered by the `save` crate.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SaveStatus {
    /// The slot's name as the player typed it, when the game has a slot.
    pub slot: Option<String>,
    /// The slot's folder name, derived from its name.
    pub slot_id: Option<String>,
    /// When the last save finished, in seconds since the Unix epoch.
    pub last_saved_at: Option<u64>,
    /// The game tick the last save captured.
    pub last_saved_tick: Option<u64>,
    /// A save is being written now.
    pub saving: bool,
    /// Why the last save failed, until one succeeds.
    pub last_error: Option<String>,
    /// Real seconds between autosaves. 0 turns autosave off; the game still
    /// saves at each new game day and when the server stops.
    pub autosave_secs: u32,
}

impl SaveStatus {
    /// Whether the game saves into a slot at all.
    pub fn has_slot(&self) -> bool {
        self.slot_id.is_some()
    }
}

/// Command: a player asks about saving. Honoured only from the host (player
/// 1); anyone else gets a [`crate::feedback::CommandRejected`].
///
/// Registered as a replicon client message by the `save` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum SaveCommand {
    /// Save into the game's slot now.
    SaveNow,
    /// Autosave every `seconds` of real time; 0 turns it off.
    SetAutosave { seconds: u32 },
}

/// Why a save was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SaveReason {
    /// A player asked for it.
    Manual,
    /// The real-time autosave interval passed.
    Autosave,
    /// A new game day began.
    NewDay,
    /// The server is stopping.
    Shutdown,
}

impl SaveReason {
    pub fn label(self) -> &'static str {
        match self {
            SaveReason::Manual => "Saved",
            SaveReason::Autosave => "Autosaved",
            SaveReason::NewDay => "Saved at the new day",
            SaveReason::Shutdown => "Saved on exit",
        }
    }
}

/// Sent to every client when a save has been written or has failed.
///
/// Registered as a replicon server message by the `save` crate.
#[derive(Message, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SaveFinished {
    pub reason: SaveReason,
    /// The game tick the save captured.
    pub tick: u64,
    /// The file's size in bytes, or why it could not be written.
    pub result: Result<u64, String>,
}

// ---------------------------------------------------------------------------
// Entities as save ids

/// The save id written for `Entity::PLACEHOLDER`.
pub const PLACEHOLDER_ID: u64 = 0;

/// How entities and save ids map while a save is written or read. The `save`
/// crate makes one and makes it current with [`EntityIds::scope`]; while it
/// is current, every `Entity` serialized through [`crate::entity_serde`] (or
/// the helpers below) is written as its save id, and read back as the
/// entity the loaded world gave that id. With none current, entities travel
/// as their bits, as replication wants.
///
/// Save ids are 1, 2, 3 and so on, in the order the saving world's entities
/// sort in, so a loaded world whose entities are spawned in id order sorts
/// them the same way. 0 is `Entity::PLACEHOLDER`.
#[derive(Debug, Default)]
pub struct EntityIds {
    restoring: bool,
    to_id: HashMap<Entity, u64>,
    /// Indexed by save id - 1.
    entities: Vec<Entity>,
    /// While saving: how many of `entities` were declared up front; the rest
    /// were met only as references (an entity gone from the world).
    declared: usize,
}

impl EntityIds {
    /// Ids for saving: `entities`, already in order, get 1, 2, 3...; any
    /// other entity met while writing gets the next free id.
    pub fn for_capture(entities: Vec<Entity>) -> Self {
        let to_id = entities
            .iter()
            .enumerate()
            .map(|(i, entity)| (*entity, i as u64 + 1))
            .collect();
        Self {
            restoring: false,
            to_id,
            declared: entities.len(),
            entities,
        }
    }

    /// Ids for loading: save id `n` is `entities[n - 1]`.
    pub fn for_restore(entities: Vec<Entity>) -> Self {
        Self {
            restoring: true,
            to_id: HashMap::new(),
            declared: entities.len(),
            entities,
        }
    }

    /// How many ids are in use.
    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Every entity with an id, in id order.
    pub fn all(&self) -> &[Entity] {
        &self.entities
    }

    /// While saving: how many ids were given to entities declared up front.
    pub fn declared(&self) -> usize {
        self.declared
    }

    /// The entity with save id `id`, while loading.
    pub fn entity(&self, id: u64) -> Option<Entity> {
        match id {
            PLACEHOLDER_ID => Some(Entity::PLACEHOLDER),
            id => self.entities.get(id as usize - 1).copied(),
        }
    }

    /// The save id of `entity`, while saving, giving it one if it has none.
    pub fn id(&mut self, entity: Entity) -> u64 {
        if entity == Entity::PLACEHOLDER {
            return PLACEHOLDER_ID;
        }
        if let Some(id) = self.to_id.get(&entity) {
            return *id;
        }
        self.entities.push(entity);
        let id = self.entities.len() as u64;
        self.to_id.insert(entity, id);
        id
    }

    /// Makes these ids current on this thread while `f` runs.
    pub fn scope<R>(&mut self, f: impl FnOnce() -> R) -> R {
        struct Restore<'a>(&'a mut EntityIds);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                if let Some(ids) = CURRENT.with(|current| current.borrow_mut().take()) {
                    *self.0 = ids;
                }
            }
        }
        let ids = std::mem::take(self);
        CURRENT.with(|current| *current.borrow_mut() = Some(ids));
        let _restore = Restore(self);
        f()
    }
}

thread_local! {
    static CURRENT: RefCell<Option<EntityIds>> = const { RefCell::new(None) };
}

/// The save id to write for `entity`, when a save is being written on this
/// thread. Used by [`crate::entity_serde`].
pub fn entity_to_id(entity: Entity) -> Option<u64> {
    CURRENT.with(|current| {
        current
            .borrow_mut()
            .as_mut()
            .filter(|ids| !ids.restoring)
            .map(|ids| ids.id(entity))
    })
}

/// The entity to read for save id `id`, when a save is being loaded on this
/// thread: `Some(Err)` for an id the file never gave out. Used by
/// [`crate::entity_serde`].
pub fn id_to_entity(id: u64) -> Option<Result<Entity, String>> {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .filter(|ids| ids.restoring)
            .map(|ids| {
                ids.entity(id)
                    .ok_or_else(|| format!("save id {id} names no entity in the file"))
            })
    })
}

/// Serde for `Option<Entity>`, like [`crate::entity_serde`]:
/// `#[serde(with = "protocol::save::entity_opt")]`.
pub mod entity_opt {
    use bevy::prelude::Entity;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Wrap(#[serde(with = "crate::entity_serde")] Entity);

    pub fn serialize<S: Serializer>(entity: &Option<Entity>, s: S) -> Result<S::Ok, S::Error> {
        entity.map(Wrap).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Entity>, D::Error> {
        Ok(Option::<Wrap>::deserialize(d)?.map(|w| w.0))
    }
}

/// Serde for `Vec<Entity>`: `#[serde(with = "protocol::save::entity_seq")]`.
pub mod entity_seq {
    use bevy::prelude::Entity;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Wrap(#[serde(with = "crate::entity_serde")] Entity);

    pub fn serialize<S: Serializer>(entities: &[Entity], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(entities.iter().map(|e| Wrap(*e)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Entity>, D::Error> {
        Ok(Vec::<Wrap>::deserialize(d)?
            .into_iter()
            .map(|w| w.0)
            .collect())
    }
}

/// Serde for a `HashMap<Entity, V>`, written as a list of pairs in entity
/// order: `#[serde(with = "protocol::save::entity_keys")]`.
pub mod entity_keys {
    use std::collections::HashMap;
    use std::hash::BuildHasher;

    use bevy::prelude::Entity;
    use serde::de::DeserializeOwned;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize)]
    struct Pair<'a, V>(#[serde(with = "crate::entity_serde")] Entity, &'a V);

    #[derive(Deserialize)]
    struct Owned<V>(#[serde(with = "crate::entity_serde")] Entity, V);

    pub fn serialize<S, V, H>(map: &HashMap<Entity, V, H>, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        V: Serialize,
    {
        let mut pairs: Vec<(&Entity, &V)> = map.iter().collect();
        pairs.sort_by_key(|(e, _)| **e);
        s.collect_seq(pairs.into_iter().map(|(e, v)| Pair(*e, v)))
    }

    pub fn deserialize<'de, D, V, H>(d: D) -> Result<HashMap<Entity, V, H>, D::Error>
    where
        D: Deserializer<'de>,
        V: DeserializeOwned,
        H: BuildHasher + Default,
    {
        Ok(Vec::<Owned<V>>::deserialize(d)?
            .into_iter()
            .map(|Owned(e, v)| (e, v))
            .collect())
    }
}

/// An entity as a value that serializes like [`crate::entity_serde`], for
/// save records whose entities sit inside tuples, maps and the like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Ent(#[serde(with = "crate::entity_serde")] pub Entity);

/// Serde for byte arrays as one binary blob rather than a list of numbers:
/// `#[serde(with = "protocol::save::bytes")]` on a `Vec<u8>`.
pub mod bytes {
    use serde::de::{SeqAccess, Visitor};
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        struct Bytes;
        impl<'de> Visitor<'de> for Bytes {
            type Value = Vec<u8>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bytes")
            }
            fn visit_bytes<E>(self, v: &[u8]) -> Result<Vec<u8>, E> {
                Ok(v.to_vec())
            }
            fn visit_byte_buf<E>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
                Ok(v)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
                let mut out = Vec::new();
                while let Some(b) = seq.next_element()? {
                    out.push(b);
                }
                Ok(out)
            }
        }
        d.deserialize_byte_buf(Bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_declared_order_and_map_back() {
        let a = Entity::from_raw_u32(7).unwrap();
        let b = Entity::from_raw_u32(3).unwrap();
        let gone = Entity::from_raw_u32(9).unwrap();
        let mut ids = EntityIds::for_capture(vec![b, a]);
        let written =
            ids.scope(|| [b, a, gone, Entity::PLACEHOLDER, gone].map(|e| entity_to_id(e).unwrap()));
        assert_eq!(written, [1, 2, 3, PLACEHOLDER_ID, 3]);
        assert_eq!(ids.len(), 3);
        assert_eq!(ids.declared(), 2);
        assert_eq!(
            entity_to_id(a),
            None,
            "no ids are current outside the scope"
        );

        let x = Entity::from_raw_u32(100).unwrap();
        let y = Entity::from_raw_u32(101).unwrap();
        let z = Entity::from_raw_u32(102).unwrap();
        let mut loaded = EntityIds::for_restore(vec![x, y, z]);
        let read =
            loaded.scope(|| [1, 2, 3, PLACEHOLDER_ID].map(|id| id_to_entity(id).unwrap().unwrap()));
        assert_eq!(read, [x, y, z, Entity::PLACEHOLDER]);
        assert!(loaded.scope(|| id_to_entity(4).unwrap().is_err()));
    }
}
