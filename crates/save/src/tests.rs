//! The save crate with a small app: sections round-trip with entities,
//! unknown sections are skipped, missing ones start new, newer ones are
//! refused with a reason, an older section migrates, and a save made with
//! data that has since changed loads without what is gone.

use protocol::defs::{FloorDef, GameData};
use serde::{Deserialize, Serialize};

use super::*;
use crate::format::{RawSection, read_file, write_file};

#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Thing {
    name: String,
    #[serde(with = "protocol::entity_serde")]
    friend: Entity,
}

/// Every [`Thing`], version 2: version 1 had no `size` and called `name` `label`.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct ThingsV2 {
    things: Vec<(protocol::save::Ent, Thing, u8)>,
}

#[derive(Deserialize)]
struct ThingV1 {
    label: String,
    #[serde(with = "protocol::entity_serde")]
    friend: Entity,
}

#[derive(Deserialize)]
struct ThingsV1 {
    things: Vec<(protocol::save::Ent, ThingV1)>,
}

impl Section for ThingsV2 {
    const NAME: &'static str = "things";
    const VERSION: u32 = 2;

    fn capture(world: &mut World, entities: &mut SaveEntities) -> Self {
        let things = entities_with::<Thing>(world)
            .into_iter()
            .map(|e| (protocol::save::Ent(e), get::<Thing>(world, e).unwrap(), 7))
            .collect::<Vec<_>>();
        entities.extend(things.iter().map(|t| t.0.0));
        Self { things }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for (entity, thing, _) in self.things {
            put(world, entity.0, Some(thing));
        }
        Ok(())
    }

    fn migrate(version: u32, data: &[u8]) -> Result<Self, String> {
        match version {
            1 => {
                let old: ThingsV1 = format::decode(data)?;
                Ok(Self {
                    things: old
                        .things
                        .into_iter()
                        .map(|(e, t)| {
                            (
                                e,
                                Thing {
                                    name: t.label,
                                    friend: t.friend,
                                },
                                1,
                            )
                        })
                        .collect(),
                })
            }
            _ => Err(format!("no migration from version {version}")),
        }
    }

    /// For the test, a thing is named after a floor: one whose floor is
    /// gone goes too.
    fn reconcile(world: &mut World, saved: &SavedContent) -> Vec<String> {
        let gone = saved.gone(content::FLOORS);
        let dropped: Vec<(Entity, String)> = entities_with::<Thing>(world)
            .into_iter()
            .filter_map(|e| Some((e, get::<Thing>(world, e)?.name)))
            .filter(|(_, name)| gone.contains(&name.as_str()))
            .collect();
        for (entity, _) in &dropped {
            world.despawn(*entity);
        }
        if dropped.is_empty() {
            return Vec::new();
        }
        vec![format!(
            "removed things: {}",
            content::counted(dropped.iter().map(|(_, name)| name))
        )]
    }
}

/// Version 1 of the same section, as an older game wrote it.
#[derive(Serialize)]
struct WriteV1 {
    things: Vec<(protocol::save::Ent, WriteThingV1)>,
}

#[derive(Serialize)]
struct WriteThingV1 {
    label: String,
    #[serde(with = "protocol::entity_serde")]
    friend: Entity,
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        net::NetPlugin::default(),
        clock::ClockPlugin,
        SavePlugin,
    ))
    .add_save_section::<ThingsV2>();
    app.finish();
    app.cleanup();
    app.update();
    app
}

fn things(world: &mut World) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = world
        .query::<&Thing>()
        .iter(world)
        .map(|t| {
            let friend = world
                .get::<Thing>(t.friend)
                .map_or_else(|| "nobody".to_owned(), |f| f.name.clone());
            (t.name.clone(), friend)
        })
        .collect();
    out.sort();
    out
}

fn populate(world: &mut World) {
    // Some entities first, so the saved ones are not 0, 1, 2.
    for _ in 0..5 {
        world.spawn_empty();
    }
    let a = world.spawn_empty().id();
    let b = world.spawn_empty().id();
    let gone = world.spawn_empty().id();
    world.entity_mut(a).insert(Thing {
        name: "a".into(),
        friend: b,
    });
    world.entity_mut(b).insert(Thing {
        name: "b".into(),
        friend: gone,
    });
    world.despawn(gone);
    world.resource_mut::<GameClock>().tick = 1234;
}

#[test]
fn sections_round_trip_with_their_entities() {
    let mut saving = app();
    populate(saving.world_mut());
    let bytes = save_bytes(saving.world_mut()).unwrap();
    let file = read_file(&bytes).unwrap();
    assert_eq!(file.header.entities, 3, "two things and the one gone");
    assert_eq!(
        file.header.sections,
        vec![
            ("game".into(), 1),
            ("clock".into(), 1),
            ("things".into(), 2)
        ]
    );
    let mut loading = app();
    let report = restore(loading.world_mut(), &file).unwrap();
    assert_eq!(report, RestoreReport::default());
    assert_eq!(loading.world().resource::<GameClock>().tick, 1234);
    assert_eq!(
        things(loading.world_mut()),
        vec![("a".into(), "b".into()), ("b".into(), "nobody".into())]
    );
    // The entity that was gone is gone again, not an empty leftover.
    let world = loading.world_mut();
    let empties = world
        .query::<EntityRef>()
        .iter(world)
        .filter(|e| e.archetype().component_count() == 0)
        .count();
    assert_eq!(empties, 0);
}

#[test]
fn unknown_sections_are_skipped_and_missing_ones_start_new() {
    let mut saving = app();
    populate(saving.world_mut());
    let mut file = read_file(&save_bytes(saving.world_mut()).unwrap()).unwrap();
    file.sections.retain(|s| s.name != "clock");
    file.sections.push(RawSection {
        name: "from-a-mod".into(),
        version: 9,
        data: vec![1, 2, 3],
    });
    let bytes = write_file(&file.header, &file.sections).unwrap();
    let mut loading = app();
    let report = restore(loading.world_mut(), &read_file(&bytes).unwrap()).unwrap();
    assert_eq!(report.skipped, vec!["from-a-mod".to_owned()]);
    assert_eq!(report.missing, vec!["clock".to_owned()]);
    assert_eq!(loading.world().resource::<GameClock>().tick, 0);
    assert_eq!(things(loading.world_mut()).len(), 2);
}

#[test]
fn an_older_section_migrates() {
    let mut saving = app();
    populate(saving.world_mut());
    let mut file = read_file(&save_bytes(saving.world_mut()).unwrap()).unwrap();
    // Rewrite `things` as version 1 wrote it.
    let current: ThingsV2 = format::decode(&file.section("things").unwrap().data).unwrap();
    let old = WriteV1 {
        things: current
            .things
            .into_iter()
            .map(|(e, t, _)| {
                (
                    e,
                    WriteThingV1 {
                        label: t.name,
                        friend: t.friend,
                    },
                )
            })
            .collect(),
    };
    let section = file
        .sections
        .iter_mut()
        .find(|s| s.name == "things")
        .unwrap();
    section.version = 1;
    section.data = format::encode(&old).unwrap();
    let mut loading = app();
    let report = restore(loading.world_mut(), &file).unwrap();
    assert_eq!(report.migrated, vec![("things".to_owned(), 1)]);
    assert_eq!(
        things(loading.world_mut()),
        vec![("a".into(), "b".into()), ("b".into(), "nobody".into())]
    );
}

#[test]
fn newer_sections_are_refused_and_changed_data_is_not() {
    let mut saving = app();
    populate(saving.world_mut());
    let file = read_file(&save_bytes(saving.world_mut()).unwrap()).unwrap();

    let mut newer = file.clone();
    newer
        .sections
        .iter_mut()
        .find(|s| s.name == "things")
        .unwrap()
        .version = 3;
    let err = restore(app().world_mut(), &newer).unwrap_err();
    assert!(
        matches!(err, SaveError::NewerSection { ref name, found: 3, supported: 2 } if name == "things")
    );
    assert!(err.to_string().contains("newer version"), "{err}");

    // Saved against floors `concrete, a`; the game now has `concrete,
    // carpet`. The save loads, says so, and the thing named `a` is gone.
    let floor = |id: &str| FloorDef {
        id: id.into(),
        name: id.into(),
        color: (0, 0, 0),
        cost: 0,
    };
    let mut changed = file.clone();
    changed.header.content = content::ContentIds::of(&GameData {
        floors: vec![floor("concrete"), floor("a")],
        ..Default::default()
    });
    let mut loading = app();
    loading.world_mut().insert_resource(GameData {
        floors: vec![floor("concrete"), floor("carpet")],
        ..Default::default()
    });
    let report = restore(loading.world_mut(), &changed).unwrap();
    assert_eq!(
        report.data_changed,
        vec!["floors no longer in the data: a".to_owned()]
    );
    assert_eq!(report.dropped, vec!["removed things: `a`".to_owned()]);
    let left = things(loading.world_mut());
    assert!(left.iter().all(|(name, _)| name != "a"), "{left:?}");
    assert!(!left.is_empty(), "the rest is still there");

    // With the data it was saved against, nothing is dropped.
    let report = restore(app().world_mut(), &file).unwrap();
    assert_eq!(report.data_changed, Vec::<String>::new());
    assert_eq!(report.dropped, Vec::<String>::new());

    // A section that will not read names itself.
    let mut broken = file.clone();
    broken
        .sections
        .iter_mut()
        .find(|s| s.name == "things")
        .unwrap()
        .data = vec![0xc1];
    let err = restore(app().world_mut(), &broken).unwrap_err();
    assert!(
        matches!(err, SaveError::Section { ref name, .. } if name == "things"),
        "{err}"
    );
}
