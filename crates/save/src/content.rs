//! The game data a save was made against, and how today's data reads it.
//!
//! Floors, walls and port classes are stored by position in their files;
//! everything else is stored by id. While the data files only grow, a save
//! reads as it was written. When an id is removed or renamed, or a
//! positional list is reordered, the save still loads: positions are
//! followed to where their ids are today, and whatever names an id that is
//! gone is dropped by the section that owns it, with a warning. A few lists
//! (maps, scenarios, guide steps) are only noted: a save does not depend on
//! them beyond its own map.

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
}

/// The kinds of data stored by position, as [`SavedContent`] names them.
pub const FLOORS: &str = "floors";
pub const WALLS: &str = "walls";
pub const PORT_CLASSES: &str = "port classes";

/// The data a save was made against, beside today's: what a load needs to
/// read a save whose data has since changed. Nothing here refuses a save;
/// each section drops what today's data no longer knows
/// ([`crate::Section::reconcile`]) and the load says what was dropped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedContent {
    saved: ContentIds,
    now: ContentIds,
}

impl SavedContent {
    pub fn new(saved: ContentIds, now: ContentIds) -> Self {
        Self { saved, now }
    }

    /// The ids of `kind` when the game was saved, in the order they had.
    pub fn saved(&self, kind: &str) -> &[String] {
        self.saved.0.get(kind).map_or(&[], |l| l.ids.as_slice())
    }

    /// The ids of `kind` today.
    pub fn now(&self, kind: &str) -> &[String] {
        self.now.0.get(kind).map_or(&[], |l| l.ids.as_slice())
    }

    /// The ids of `kind` the save knew that today's data does not.
    pub fn gone(&self, kind: &str) -> Vec<&str> {
        let now: HashSet<&String> = self.now(kind).iter().collect();
        self.saved(kind)
            .iter()
            .filter(|id| !now.contains(id))
            .map(String::as_str)
            .collect()
    }

    /// For a kind stored by position: where each saved position is today,
    /// `None` for an id that is gone. `None` when nothing moved, which is
    /// the usual case: the lists only grew at the end.
    pub fn moved(&self, kind: &str) -> Option<Vec<Option<usize>>> {
        let saved = self.saved(kind);
        let now = self.now(kind);
        if now.len() >= saved.len() && now[..saved.len()] == *saved {
            return None;
        }
        Some(
            saved
                .iter()
                .map(|id| now.iter().position(|current| current == id))
                .collect(),
        )
    }

    /// [`Self::moved`] for ids stored as one byte (`FloorId`, `WallId`: 0
    /// for none, otherwise one more than the position): today's byte for
    /// each saved byte. `None` for a byte whose id is gone, or that the
    /// save's data never had.
    pub fn moved_bytes(&self, kind: &str) -> Option<[Option<u8>; 256]> {
        let moved = self.moved(kind)?;
        let mut table = [None; 256];
        table[0] = Some(0);
        for (saved, now) in moved.into_iter().enumerate().take(255) {
            table[saved + 1] = now.and_then(|position| u8::try_from(position + 1).ok());
        }
        Some(table)
    }

    /// What changed in the data that the save depends on, one line per kind
    /// of data. Empty when the save reads as it was written.
    pub fn differences(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (kind, list) in &self.saved.0 {
            let gone = self.gone(kind);
            match list.check {
                Check::Note => {}
                Check::Positions => {
                    if self.moved(kind).is_none() {
                        continue;
                    }
                    lines.push(if gone.is_empty() {
                        format!("{kind} changed order")
                    } else {
                        format!("{kind} no longer in the data: {}", gone.join(", "))
                    });
                }
                Check::Ids => {
                    if !gone.is_empty() {
                        lines.push(format!("{kind} no longer in the data: {}", gone.join(", ")));
                    }
                }
            }
        }
        lines
    }
}

/// `ids` counted, as "`pump` x3, `bench`": for the lines a section reports
/// from [`crate::Section::reconcile`].
pub fn counted<I, S>(ids: I) -> String
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for id in ids {
        *counts.entry(id.as_ref().to_owned()).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(id, count)| match count {
            1 => format!("`{id}`"),
            n => format!("`{id}` x{n}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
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
        let grown = SavedContent::new(saved.clone(), grown);
        assert!(grown.differences().is_empty());
        assert_eq!(grown.moved(FLOORS), None);
        assert_eq!(grown.moved_bytes(FLOORS), None);

        let changed = ContentIds(BTreeMap::from([
            (
                "floors".to_owned(),
                list(Check::Positions, &["carpet", "concrete"]),
            ),
            ("objects".to_owned(), list(Check::Ids, &["bench"])),
        ]));
        let changed = SavedContent::new(saved, changed);
        assert_eq!(
            changed.differences(),
            vec![
                "floors no longer in the data: tile".to_owned(),
                "objects no longer in the data: pump".to_owned(),
            ]
        );
        assert_eq!(changed.gone("objects"), vec!["pump"]);
        assert_eq!(changed.moved(FLOORS), Some(vec![Some(1), None]));
        let bytes = changed.moved_bytes(FLOORS).unwrap();
        assert_eq!(bytes[0], Some(0), "no floor stays no floor");
        assert_eq!(bytes[1], Some(2), "concrete moved to second place");
        assert_eq!(bytes[2], None, "tile is gone");
        assert_eq!(bytes[3], None, "the save never had a third floor");
    }

    #[test]
    fn reordered_positions_are_a_difference_with_nothing_gone() {
        let saved = ContentIds(BTreeMap::from([(
            "walls".to_owned(),
            list(Check::Positions, &["brick", "glass"]),
        )]));
        let now = ContentIds(BTreeMap::from([(
            "walls".to_owned(),
            list(Check::Positions, &["glass", "brick", "door"]),
        )]));
        let reading = SavedContent::new(saved, now);
        assert_eq!(reading.differences(), vec!["walls changed order".to_owned()]);
        assert_eq!(reading.moved(WALLS), Some(vec![Some(1), Some(0)]));
    }

    #[test]
    fn ids_are_counted_for_the_report() {
        assert_eq!(counted(["pump", "bench", "pump"]), "`bench`, `pump` x2");
    }
}
