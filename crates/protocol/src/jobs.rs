//! Shared types for the `jobs` crate. The job board: units of work posted by
//! world state and claimed by staff by role, zone and priority.
//!
//! The `jobs` crate owns the board and registers these with replicon. Other
//! crates post work (grime posts dirty tiles, wear posts repairs, pests post
//! nests) and apply its effect when they receive [`JobFinished`]. Staff in
//! `peons` claim it, walk there and count the work.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coords::TilePos;

/// Identifies one posted job. Ids are never reused.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct JobId(pub u64);

/// What kind of work a job is. Each kind belongs to one [`StaffRole`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum JobKind {
    /// Scrub grime and pick up litter on one tile.
    CleanTile,
    /// Empty a full bin.
    EmptyBin,
    /// Fix a worn or broken object.
    Repair,
    /// Clear out a pest nest.
    ClearNest,
    /// Carry out a blueprint: lay a floor, raise a wall, put an object
    /// together, or take one apart. See the `construction` crate.
    Build,
}

impl JobKind {
    /// How many kinds there are, for per-kind arrays.
    pub const COUNT: usize = 5;

    pub const ALL: [JobKind; JobKind::COUNT] = [
        JobKind::CleanTile,
        JobKind::EmptyBin,
        JobKind::Repair,
        JobKind::ClearNest,
        JobKind::Build,
    ];

    /// The staff role that does this work. Repairs and building are the
    /// technician's; everything else is the janitor's.
    pub fn role(self) -> StaffRole {
        match self {
            JobKind::Repair | JobKind::Build => StaffRole::Technician,
            JobKind::CleanTile | JobKind::EmptyBin | JobKind::ClearNest => StaffRole::Janitor,
        }
    }

    /// Position in [`JobKind::ALL`], for per-kind arrays.
    pub fn index(self) -> usize {
        match self {
            JobKind::CleanTile => 0,
            JobKind::EmptyBin => 1,
            JobKind::Repair => 2,
            JobKind::ClearNest => 3,
            JobKind::Build => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            JobKind::CleanTile => "Cleaning",
            JobKind::EmptyBin => "Emptying bin",
            JobKind::Repair => "Repairing",
            JobKind::ClearNest => "Clearing nest",
            JobKind::Build => "Building",
        }
    }
}

/// A kind of staff member.
///
/// Janitors and technicians take work from the job board. Clerks, cooks and
/// researchers are room staff: each is assigned to one room (a shop, snack
/// bar, diner or tinker shed) and works at a post there. See [`StaffRole::from_id`] for the ids room
/// types use in `rooms.ron`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StaffRole {
    /// Cleans grime and litter, empties bins, clears nests.
    Janitor,
    /// Repairs wear and breakdowns, and builds what the player lays out.
    Technician,
    /// Serves customers at a counter: shops, snack bars, diners.
    Clerk,
    /// Cooks meals at a grill or noodle counter. Takes orders too, more
    /// slowly, in a diner with no clerk.
    Cook,
    /// Works a Tinkering Bench in a tinker shed, which makes the bench's
    /// research faster.
    Researcher,
}

impl StaffRole {
    /// How many roles there are, for per-role arrays.
    pub const COUNT: usize = 5;

    pub const ALL: [StaffRole; StaffRole::COUNT] = [
        StaffRole::Janitor,
        StaffRole::Technician,
        StaffRole::Clerk,
        StaffRole::Cook,
        StaffRole::Researcher,
    ];

    /// Position in [`StaffRole::ALL`], for per-role arrays.
    pub fn index(self) -> usize {
        match self {
            StaffRole::Janitor => 0,
            StaffRole::Technician => 1,
            StaffRole::Clerk => 2,
            StaffRole::Cook => 3,
            StaffRole::Researcher => 4,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StaffRole::Janitor => "Janitor",
            StaffRole::Technician => "Technician",
            StaffRole::Clerk => "Clerk",
            StaffRole::Cook => "Cook",
            StaffRole::Researcher => "Researcher",
        }
    }

    /// The role's id in data files: `"janitor"`, `"technician"`, `"clerk"`,
    /// `"cook"`, `"researcher"`. Room types name the staff they need by it
    /// (`protocol::rooms::StaffNeed::role`).
    pub fn id(self) -> &'static str {
        match self {
            StaffRole::Janitor => "janitor",
            StaffRole::Technician => "technician",
            StaffRole::Clerk => "clerk",
            StaffRole::Cook => "cook",
            StaffRole::Researcher => "researcher",
        }
    }

    /// The role with the data-file id `id`, as [`StaffRole::id`] gives it.
    /// Case does not matter. `None` for an id no role has.
    pub fn from_id(id: &str) -> Option<StaffRole> {
        StaffRole::ALL
            .into_iter()
            .find(|role| role.id().eq_ignore_ascii_case(id))
    }

    /// Whether this role does jobs of `kind`.
    pub fn does(self, kind: JobKind) -> bool {
        kind.role() == self
    }

    /// Whether this role takes work from the job board.
    pub fn takes_jobs(self) -> bool {
        JobKind::ALL.iter().any(|&kind| self.does(kind))
    }

    /// Whether this role is assigned to a room and works at a post there.
    pub fn works_in_rooms(self) -> bool {
        matches!(self, StaffRole::Clerk | StaffRole::Cook | StaffRole::Researcher)
    }
}

/// A unit of work as posted.
///
/// `tile` is where the work is; the worker stands on it, or on a reachable
/// neighbouring tile when it cannot be walked (a bin, a broken cabinet).
/// `work` is ticks of work at that spot. Higher `priority` is claimed first;
/// a job's effective priority also rises the longer it waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JobSpec {
    pub kind: JobKind,
    pub tile: TilePos,
    /// The object the work is on, if any: the bin, the broken cabinet, the nest.
    #[serde(with = "crate::save::entity_opt")]
    pub object: Option<Entity>,
    pub work: u32,
    pub priority: u8,
}

/// Where a job is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobState {
    /// Waiting for a worker.
    Open,
    /// A worker has it.
    Claimed,
    /// The work is done. [`JobFinished`] was sent.
    Done,
    /// Withdrawn by its poster before it was done.
    Cancelled,
}

/// A job's work is done. The poster applies the effect: the tile gets clean,
/// the bin empty, the object fixed. Server only; registered by the `jobs`
/// plugin. `worker` is `None` when the job was completed without one.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct JobFinished {
    pub id: JobId,
    pub spec: JobSpec,
    pub worker: Option<Entity>,
}

/// Counts for one kind of job, in [`JobSummary`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobKindSummary {
    /// Waiting for a worker, parked ones included.
    pub open: u32,
    /// Being done now.
    pub claimed: u32,
    /// Open but out of every worker's reach, waiting for the map to change.
    pub unreachable: u32,
    /// Game tick the longest-waiting open job of this kind was posted.
    pub oldest_since: Option<u64>,
}

/// The job board at a glance, for the UI. A replicated resource owned by the
/// server; individual jobs are not replicated.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JobSummary {
    /// Indexed like [`JobKind::ALL`]. A list rather than an array so a save
    /// written before a kind was added still loads; read it with
    /// [`JobSummary::kind`], which treats a missing kind as empty.
    pub kinds: Vec<JobKindSummary>,
    /// Jobs finished since the game started.
    pub done: u64,
}

impl Default for JobSummary {
    fn default() -> Self {
        Self {
            kinds: vec![JobKindSummary::default(); JobKind::COUNT],
            done: 0,
        }
    }
}

impl JobSummary {
    pub fn kind(&self, kind: JobKind) -> JobKindSummary {
        self.kinds.get(kind.index()).copied().unwrap_or_default()
    }

    pub fn open(&self) -> u32 {
        self.kinds.iter().map(|k| k.open).sum()
    }

    pub fn claimed(&self) -> u32 {
        self.kinds.iter().map(|k| k.claimed).sum()
    }

    /// Game tick the longest-waiting open job of any kind was posted.
    pub fn oldest_since(&self) -> Option<u64> {
        self.kinds.iter().filter_map(|k| k.oldest_since).min()
    }

    /// How long the longest-waiting open job has waited at `now`, in ticks.
    pub fn oldest_wait(&self, now: u64) -> Option<u64> {
        self.oldest_since().map(|since| now.saturating_sub(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_ids_round_trip() {
        for role in StaffRole::ALL {
            assert_eq!(StaffRole::from_id(role.id()), Some(role));
            assert_eq!(StaffRole::ALL[role.index()], role);
        }
        assert_eq!(StaffRole::from_id("Clerk"), Some(StaffRole::Clerk));
        assert_eq!(StaffRole::from_id("cook"), Some(StaffRole::Cook));
        assert_eq!(StaffRole::from_id("chef"), None);
        assert!(StaffRole::Janitor.takes_jobs() && StaffRole::Technician.takes_jobs());
        assert!(!StaffRole::Clerk.takes_jobs() && !StaffRole::Cook.takes_jobs());
        assert!(StaffRole::Cook.works_in_rooms() && !StaffRole::Janitor.works_in_rooms());
        assert!(StaffRole::Researcher.works_in_rooms() && !StaffRole::Researcher.takes_jobs());
    }
}
