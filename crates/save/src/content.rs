//! The game data a save was made against, and whether today's data can
//! still read it.
//!
//! Floors, walls and port classes are stored by position in their files, so
//! the saved list must still be the start of today's. Everything else is
//! stored by id, so every id the save knew must still exist; new ones are
//! fine. A few lists (maps, scenarios, guide steps) are only noted: a save
//! does not depend on them beyond its own map.

use std::collections::{BTreeMap, HashSet};

use protocol::defs::GameData;
use serde::{Deserialize, Serialize};

/// How a list of ids is checked on load.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Check {
    /// Stored by position: the saved list must be the start of today's.
    Positions,
    /// Stored by id: each saved id must still exist.
    #[default]
    Ids,
    /// Not needed to read the save.
    Note,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentList {
    pub check: Check,
    pub ids: Vec<String>,
}

/// The ordered ids of every kind of data, by kind ("floors", "objects"...).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentIds(pub BTreeMap<String, ContentList>);

impl ContentIds {
    pub fn of(data: &GameData) -> Self {
        fn ids<'a>(iter: impl IntoIterator<Item = &'a String>) -> Vec<String> {
            iter.into_iter().cloned().collect()
        }
        let mut lists = BTreeMap::new();
        let mut add = |kind: &str, check: Check, ids: Vec<String>| {
            lists.insert(kind.to_owned(), ContentList { check, ids });
        };
        add(
            "floors",
            Check::Positions,
            ids(data.floors.iter().map(|d| &d.id)),
        );
        add(
            "walls",
            Check::Positions,
            ids(data.walls.iter().map(|d| &d.id)),
        );
        add(
            "port classes",
            Check::Positions,
            ids(data.profile.classes.iter().map(|d| &d.id)),
        );
        add(
            "objects",
            Check::Ids,
            ids(data.objects.iter().map(|d| &d.id)),
        );
        add(
            "room types",
            Check::Ids,
            ids(data.rooms.iter().map(|d| &d.id)),
        );
        add("goods", Check::Ids, ids(data.goods.iter().map(|d| &d.id)));
        add("ships", Check::Ids, ids(data.ships.iter().map(|d| &d.id)));
        add(
            "species",
            Check::Ids,
            ids(data.species.iter().map(|d| &d.id)),
        );
        add("pests", Check::Ids, ids(data.pests.iter().map(|d| &d.id)));
        add(
            "research projects",
            Check::Ids,
            ids(data.research.projects.iter().map(|d| &d.id)),
        );
        add("maps", Check::Note, ids(data.maps.iter().map(|d| &d.id)));
        add(
            "scenarios",
            Check::Note,
            ids(data.scenarios.scenarios.iter().map(|d| &d.id)),
        );
        add(
            "guide steps",
            Check::Note,
            ids(data.guide.steps.iter().map(|d| &d.id)),
        );
        Self(lists)
    }

    /// What in today's data (`self`) no longer matches what a save was made
    /// against (`saved`), one line per problem. Empty when the save reads.
    pub fn problems_reading(&self, saved: &ContentIds) -> Vec<String> {
        let mut problems = Vec::new();
        for (kind, list) in &saved.0 {
            let now = self.0.get(kind).map_or(&[][..], |l| l.ids.as_slice());
            match list.check {
                Check::Note => {}
                Check::Positions => {
                    for (i, id) in list.ids.iter().enumerate() {
                        match now.get(i) {
                            Some(current) if current == id => {}
                            Some(current) => {
                                problems.push(format!(
                                    "{kind} number {} was `{id}` and is now `{current}`",
                                    i + 1
                                ));
                                break;
                            }
                            None => {
                                problems.push(format!("{kind} number {} (`{id}`) is gone", i + 1));
                                break;
                            }
                        }
                    }
                }
                Check::Ids => {
                    let current: HashSet<&String> = now.iter().collect();
                    let missing: Vec<&str> = list
                        .ids
                        .iter()
                        .filter(|id| !current.contains(id))
                        .map(String::as_str)
                        .collect();
                    if !missing.is_empty() {
                        problems.push(format!(
                            "{kind} no longer in the data: {}",
                            missing.join(", ")
                        ));
                    }
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(check: Check, ids: &[&str]) -> ContentList {
        ContentList {
            check,
            ids: ids.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn growing_data_reads_and_changed_data_is_explained() {
        let saved = ContentIds(BTreeMap::from([
            (
                "floors".to_owned(),
                list(Check::Positions, &["concrete", "tile"]),
            ),
            ("objects".to_owned(), list(Check::Ids, &["pump", "bench"])),
            ("maps".to_owned(), list(Check::Note, &["old_map"])),
        ]));
        let grown = ContentIds(BTreeMap::from([
            (
                "floors".to_owned(),
                list(Check::Positions, &["concrete", "tile", "carpet"]),
            ),
            (
                "objects".to_owned(),
                list(Check::Ids, &["bench", "sofa", "pump"]),
            ),
        ]));
        assert!(grown.problems_reading(&saved).is_empty());

        let changed = ContentIds(BTreeMap::from([
            (
                "floors".to_owned(),
                list(Check::Positions, &["concrete", "carpet"]),
            ),
            ("objects".to_owned(), list(Check::Ids, &["bench"])),
        ]));
        let problems = changed.problems_reading(&saved);
        assert_eq!(
            problems,
            vec![
                "floors number 2 was `tile` and is now `carpet`".to_owned(),
                "objects no longer in the data: pump".to_owned(),
            ]
        );
    }
}
