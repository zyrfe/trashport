//! Sections: each area crate's part of a save, registered with the app in
//! plugin order, captured on the tick and restored in the same order on a
//! fresh world before its first tick.

use std::any::type_name;

use bevy::prelude::*;
use protocol::defs::GameData;
use protocol::save::EntityIds;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::content::{ContentIds, SavedContent};
use crate::format::{self, GAME_VERSION, Header, RawSection, SaveError, SaveFile, SaveInfo};

/// One crate's saved state.
///
/// The value is MessagePack with named fields: a field added later with
/// `#[serde(default)]` reads from older saves as its default, so a section
/// only needs a new [`Section::VERSION`] (and a [`Section::migrate`]) when
/// its meaning changes.
///
/// Entities are written as save ids: mark `Entity` fields
/// `#[serde(with = "protocol::entity_serde")]` (or the helpers in
/// `protocol::save`). Every entity a section saves the components of must
/// be declared in [`Section::capture`]; on load it exists, empty, before
/// any section is restored, and its owner fills it in. References to other
/// sections' entities need nothing more.
pub trait Section: Serialize + DeserializeOwned + Send + Sync + 'static {
    /// Unique, stable name: the crate's, such as "grid".
    const NAME: &'static str;
    /// Bump when the meaning of the data changes, with a migration.
    const VERSION: u32 = 1;

    /// Reads the state from the world. Declare every entity it owns.
    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self;

    /// Puts the state into a freshly built world whose `Startup` has run,
    /// before its first tick. Derived state is left to the ordinary systems.
    fn restore(self, world: &mut World) -> Result<(), String>;

    /// Reads data saved at an older `version` of this section. Decode the
    /// old shape with [`format::decode`] and convert it.
    fn migrate(version: u32, data: &[u8]) -> Result<Self, String> {
        let _ = data;
        Err(format!(
            "no migration from version {version} to {}",
            Self::VERSION
        ))
    }

    /// Brings what was restored in line with today's data. Called once
    /// every section has been restored, in the same order, on every load:
    /// drop whatever names an id the data no longer has (an object of a
    /// removed kind, stock of a removed good), the way the game removes
    /// such a thing while it runs, and follow ids stored by position to
    /// where `saved` says they are now. Return one line per kind of thing
    /// dropped or changed; a save that matches today's data returns none.
    fn reconcile(world: &mut World, saved: &SavedContent) -> Vec<String> {
        let _ = (world, saved);
        Vec::new()
    }
}

/// The entities a capture saves, declared by the sections that own them.
#[derive(Debug, Default)]
pub struct SaveEntities {
    declared: Vec<Entity>,
}

impl SaveEntities {
    /// This section saves `entity`'s components and restores it on load.
    pub fn declare(&mut self, entity: Entity) {
        self.declared.push(entity);
    }

    pub fn extend(&mut self, entities: impl IntoIterator<Item = Entity>) {
        self.declared.extend(entities);
    }
}

trait Captured: Send + Sync {
    fn encode(&self) -> Result<Vec<u8>, String>;
}

impl<S: Section> Captured for S {
    fn encode(&self) -> Result<Vec<u8>, String> {
        format::encode(self)
    }
}

type CaptureFn = fn(&mut World, &mut SaveEntities) -> Box<dyn Captured>;
type RestoreFn = fn(&mut World, &RawSection, &mut EntityIds) -> Result<(), String>;
type ReconcileFn = fn(&mut World, &SavedContent) -> Vec<String>;

/// A registered section.
#[derive(Clone)]
pub struct SectionEntry {
    pub name: &'static str,
    pub version: u32,
    pub type_name: &'static str,
    capture: CaptureFn,
    restore: RestoreFn,
    reconcile: ReconcileFn,
}

/// Every registered section, in registration (plugin) order.
#[derive(Resource, Default, Clone)]
pub struct SaveRegistry {
    sections: Vec<SectionEntry>,
}

impl SaveRegistry {
    pub fn sections(&self) -> &[SectionEntry] {
        &self.sections
    }

    pub fn get(&self, name: &str) -> Option<&SectionEntry> {
        self.sections.iter().find(|s| s.name == name)
    }

    /// Adds a section. Panics on a name used twice.
    pub fn add<S: Section>(&mut self) {
        if let Some(other) = self.get(S::NAME) {
            panic!(
                "save section `{}` registered twice ({} and {})",
                S::NAME,
                other.type_name,
                type_name::<S>()
            );
        }
        self.sections.push(SectionEntry {
            name: S::NAME,
            version: S::VERSION,
            type_name: type_name::<S>(),
            capture: |world, entities| Box::new(S::capture(world, entities)),
            restore: restore_section::<S>,
            reconcile: S::reconcile,
        });
    }
}

fn restore_section<S: Section>(
    world: &mut World,
    raw: &RawSection,
    ids: &mut EntityIds,
) -> Result<(), String> {
    let value: S = ids.scope(|| {
        if raw.version == S::VERSION {
            format::decode(&raw.data)
        } else {
            S::migrate(raw.version, &raw.data)
        }
    })?;
    value.restore(world)
}

/// Registering sections with an app.
pub trait SaveAppExt {
    /// Adds a section to the save. Sections restore in the order they are
    /// added, which is plugin order: add it in the plugin's `build`.
    fn add_save_section<S: Section>(&mut self) -> &mut Self;
}

impl SaveAppExt for App {
    fn add_save_section<S: Section>(&mut self) -> &mut Self {
        self.world_mut()
            .get_resource_or_init::<SaveRegistry>()
            .add::<S>();
        self
    }
}

/// The world's state, captured on the tick and not yet encoded. Encoding,
/// compressing and writing can happen on any thread.
pub struct Snapshot {
    pub info: SaveInfo,
    content: ContentIds,
    ids: EntityIds,
    sections: Vec<(&'static str, u32, Box<dyn Captured>)>,
}

impl Snapshot {
    /// Encodes the snapshot as a whole save file.
    pub fn encode(self) -> Result<Vec<u8>, SaveError> {
        let Snapshot {
            info,
            content,
            mut ids,
            sections,
        } = self;
        let encode_all = |ids: &mut EntityIds| -> Result<Vec<RawSection>, SaveError> {
            let mut raw = Vec::with_capacity(sections.len());
            for (name, version, captured) in &sections {
                let data =
                    ids.scope(|| captured.encode())
                        .map_err(|reason| SaveError::Section {
                            name: (*name).to_owned(),
                            reason,
                        })?;
                raw.push(RawSection {
                    name: (*name).to_owned(),
                    version: *version,
                    data,
                });
            }
            Ok(raw)
        };
        let mut raw = encode_all(&mut ids)?;
        if ids.len() > ids.declared() {
            // References to entities already gone got ids as they were met.
            // Number everything again in entity order and write it again, so
            // even those sort as they did.
            let mut all = ids.all().to_vec();
            all.sort();
            ids = EntityIds::for_capture(all);
            raw = encode_all(&mut ids)?;
        }
        let header = Header {
            game_version: GAME_VERSION.to_owned(),
            info,
            content,
            entities: ids.len() as u64,
            sections: raw.iter().map(|s| (s.name.clone(), s.version)).collect(),
        };
        format::write_file(&header, &raw)
    }
}

/// Captures every registered section from the world. Fast: it copies state,
/// and leaves encoding to [`Snapshot::encode`].
pub fn capture(world: &mut World, info: SaveInfo) -> Snapshot {
    let registry = world
        .get_resource::<SaveRegistry>()
        .cloned()
        .unwrap_or_default();
    let content = world
        .get_resource::<GameData>()
        .map(ContentIds::of)
        .unwrap_or_default();
    let mut entities = SaveEntities::default();
    let mut sections = Vec::with_capacity(registry.sections.len());
    for entry in &registry.sections {
        let captured = (entry.capture)(world, &mut entities);
        sections.push((entry.name, entry.version, captured));
    }
    // In the order the saving world's entities sort, so the loaded world,
    // which spawns them in id order, sorts them the same way.
    let mut declared = entities.declared;
    declared.sort();
    declared.dedup();
    Snapshot {
        info,
        content,
        ids: EntityIds::for_capture(declared),
        sections,
    }
}

/// What a load did besides restoring.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RestoreReport {
    /// Sections in the file this game does not know, skipped.
    pub skipped: Vec<String>,
    /// Registered sections the file does not have: their state is new.
    pub missing: Vec<String>,
    /// Sections read through a migration: (name, from version).
    pub migrated: Vec<(String, u32)>,
    /// How the data the save depends on has changed since it was made, one
    /// line per kind of data.
    pub data_changed: Vec<String>,
    /// What was dropped or changed because today's data no longer knows
    /// it, one line per kind of thing.
    pub dropped: Vec<String>,
}

/// The data `file` was made against, beside the world's.
pub fn saved_content(world: &World, file: &SaveFile) -> SavedContent {
    let now = world
        .get_resource::<GameData>()
        .map(ContentIds::of)
        .unwrap_or_default();
    SavedContent::new(file.header.content.clone(), now)
}

/// Checks a save file against the app's registry without changing the
/// world: sections newer than this game knows are refused. Data that has
/// changed since the save was made is not a reason to refuse it; see
/// [`saved_content`] for what changed.
pub fn check(world: &World, file: &SaveFile) -> Result<(), SaveError> {
    let registry = world
        .get_resource::<SaveRegistry>()
        .cloned()
        .unwrap_or_default();
    for raw in &file.sections {
        if let Some(entry) = registry.get(&raw.name)
            && raw.version > entry.version
        {
            return Err(SaveError::NewerSection {
                name: raw.name.clone(),
                found: raw.version,
                supported: entry.version,
            });
        }
    }
    Ok(())
}

/// Restores a save file into a world whose `Startup` has run and that has
/// not ticked: every registered section in order, then each section's
/// [`Section::reconcile`] with today's data, then empty entities left over
/// (ids of entities that were gone when the game was saved) despawned.
/// A section that fails names itself; the world is then half loaded and
/// should be dropped.
pub fn restore(world: &mut World, file: &SaveFile) -> Result<RestoreReport, SaveError> {
    check(world, file)?;
    let registry = world
        .get_resource::<SaveRegistry>()
        .cloned()
        .unwrap_or_default();
    let mut report = RestoreReport::default();
    for raw in &file.sections {
        if registry.get(&raw.name).is_none() {
            warn!(
                "save: skipping section `{}`, which this game does not know",
                raw.name
            );
            report.skipped.push(raw.name.clone());
        }
    }
    let count = usize::try_from(file.header.entities)
        .ok()
        .filter(|n| *n <= 50_000_000)
        .ok_or_else(|| SaveError::Corrupt(format!("{} entities", file.header.entities)))?;
    // Ids were given in the order the saving world's entities sort; give
    // them out in the order these sort (a reused index sorts after new
    // ones), so the loaded world sorts its entities the same way.
    let mut entities: Vec<Entity> = (0..count).map(|_| world.spawn_empty().id()).collect();
    entities.sort();
    let mut ids = EntityIds::for_restore(entities.clone());
    for entry in &registry.sections {
        let Some(raw) = file.section(entry.name) else {
            warn!(
                "save: no section `{}` in the file; it starts new",
                entry.name
            );
            report.missing.push(entry.name.to_owned());
            continue;
        };
        if raw.version < entry.version {
            report.migrated.push((entry.name.to_owned(), raw.version));
        }
        (entry.restore)(world, raw, &mut ids).map_err(|reason| SaveError::Section {
            name: entry.name.to_owned(),
            reason,
        })?;
        world.flush();
    }
    let saved = saved_content(world, file);
    report.data_changed = saved.differences();
    for line in &report.data_changed {
        warn!("save: the game data has changed since this was saved: {line}");
    }
    for entry in &registry.sections {
        for line in (entry.reconcile)(world, &saved) {
            warn!("save: {line}");
            report.dropped.push(line);
        }
        world.flush();
    }
    for entity in entities {
        if world
            .get_entity(entity)
            .is_ok_and(|e| e.archetype().component_count() == 0)
        {
            world.despawn(entity);
        }
    }
    world.flush();
    Ok(report)
}
