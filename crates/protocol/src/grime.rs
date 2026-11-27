//! Shared types for the `grime` crate: cleanliness. Grime from foot traffic
//! and ship exhaust, litter, bins, crust, and the summary the HUD and ship
//! traffic read. Also the job board's priority scale, [`JobPriority`], which
//! every crate that posts work uses.
//!
//! Grime, litter and crust are tile fields ([`crate::fields::FieldKind::Grime`],
//! [`crate::fields::FieldKind::Litter`] and [`crate::fields::FieldKind::Crust`])
//! read through `fields::Fields` on server and client alike. The `grime`
//! crate registers these types with replicon and owns the rules.
//!
//! # Drawing a tile
//!
//! A tile's look is its [`GrimeStage`] (from its grime) and whether it is
//! encrusted ([`is_encrusted`], from its crust). Replication keeps a
//! client's values on the right side of every threshold here, so client and
//! server agree on both.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Grime at or above this shows as the first stage, a dusty film.
pub const GRIME_DUSTY: u8 = 40;
/// Grime at or above this shows as the second stage: plainly dirty.
pub const GRIME_GRIMY: u8 = 100;
/// Grime at or above this shows as the third stage: filthy.
pub const GRIME_FILTHY: u8 = 170;

/// Grime at or above this grows crust: every game hour it stays this dirty
/// without a clean adds one to the tile's crust.
pub const CRUST_GRIME: u8 = GRIME_GRIMY;

/// Crust at or above this, in game hours left grimy, makes a tile
/// encrusted: two game days. A port with a janitor cleans grimy tiles long
/// before.
pub const ENCRUSTED: u8 = 48;

/// What ordinary cleaning leaves on an encrusted tile: the loose dirt comes
/// off, the crust does not, so it still shows as grimy until a deep clean.
pub const ENCRUSTED_GRIME: u8 = GRIME_GRIMY;

/// Whether a tile with this much crust is encrusted.
pub const fn is_encrusted(crust: u8) -> bool {
    crust >= ENCRUSTED
}

/// The visible stage of a tile's grime. Client and server agree on it,
/// because replication never puts a client's value on the wrong side of a
/// threshold.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum GrimeStage {
    #[default]
    Clean,
    Dusty,
    Grimy,
    Filthy,
}

impl GrimeStage {
    pub const ALL: [GrimeStage; 4] = [
        GrimeStage::Clean,
        GrimeStage::Dusty,
        GrimeStage::Grimy,
        GrimeStage::Filthy,
    ];

    /// The stage of a grime value.
    pub const fn of(grime: u8) -> GrimeStage {
        if grime >= GRIME_FILTHY {
            GrimeStage::Filthy
        } else if grime >= GRIME_GRIMY {
            GrimeStage::Grimy
        } else if grime >= GRIME_DUSTY {
            GrimeStage::Dusty
        } else {
            GrimeStage::Clean
        }
    }

    /// The lowest grime value of this stage.
    pub const fn threshold(self) -> u8 {
        match self {
            GrimeStage::Clean => 0,
            GrimeStage::Dusty => GRIME_DUSTY,
            GrimeStage::Grimy => GRIME_GRIMY,
            GrimeStage::Filthy => GRIME_FILTHY,
        }
    }

    /// 0 for clean up to 3 for filthy, for shaders and overlays.
    pub const fn index(self) -> u8 {
        self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            GrimeStage::Clean => "Clean",
            GrimeStage::Dusty => "Dusty",
            GrimeStage::Grimy => "Grimy",
            GrimeStage::Filthy => "Filthy",
        }
    }
}

/// A rubbish bin. Replicated, on the same entity as the `PlacedObject` of
/// every object whose definition has `kind: bin`. `fill` counts pieces of
/// rubbish; a full bin takes nothing more until a janitor empties it.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bin {
    pub fill: u8,
    pub capacity: u8,
}

impl Bin {
    pub const fn new(capacity: u8) -> Self {
        Self { fill: 0, capacity }
    }

    pub const fn is_full(&self) -> bool {
        self.fill >= self.capacity
    }

    /// Pieces it can still take.
    pub const fn room(&self) -> u8 {
        self.capacity.saturating_sub(self.fill)
    }

    /// How full it is, 0 to 1.
    pub fn fraction(&self) -> f32 {
        if self.capacity == 0 {
            1.0
        } else {
            self.fill as f32 / self.capacity as f32
        }
    }
}

/// How clean the port is. A replicated resource owned by the server,
/// refreshed every few seconds of game time.
#[derive(Resource, Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cleanliness {
    /// 0 (a tip) to 100 (spotless).
    pub rating: u8,
    /// Hard-surface tiles that can hold grime: floors and landing pads.
    pub surface_tiles: u32,
    /// Tiles at [`GrimeStage::Dusty`] or worse.
    pub dusty_tiles: u32,
    /// Tiles at [`GrimeStage::Grimy`] or worse.
    pub dirty_tiles: u32,
    /// Tiles at [`GrimeStage::Filthy`].
    pub filthy_tiles: u32,
    /// Encrusted tiles ([`is_encrusted`]), which need a deep clean.
    #[serde(default)]
    pub encrusted_tiles: u32,
    /// Pieces of litter on the ground.
    pub litter: u32,
    /// Tiles with litter on them.
    pub littered_tiles: u32,
    pub bins: u32,
    /// Bins that take nothing more.
    pub full_bins: u32,
    /// Cleaning and bin-emptying jobs posted and not yet done.
    pub open_jobs: u32,
    /// Game tick of the last refresh.
    pub updated: u64,
}

impl Default for Cleanliness {
    fn default() -> Self {
        Self {
            rating: 100,
            surface_tiles: 0,
            dusty_tiles: 0,
            dirty_tiles: 0,
            filthy_tiles: 0,
            encrusted_tiles: 0,
            litter: 0,
            littered_tiles: 0,
            bins: 0,
            full_bins: 0,
            open_jobs: 0,
            updated: 0,
        }
    }
}

impl Cleanliness {
    /// A word for the rating, for the HUD.
    pub fn label(&self) -> &'static str {
        match self.rating {
            90..=u8::MAX => "Spotless",
            75..=89 => "Tidy",
            55..=74 => "Scruffy",
            35..=54 => "Grubby",
            15..=34 => "Squalid",
            _ => "A tip",
        }
    }
}

// ---------------------------------------------------------------------------
// Job priorities

/// The priority scale of the job board ([`crate::jobs::JobSpec::priority`]),
/// shared by every crate that posts work so their jobs compare fairly:
/// cleaning, deep cleans and bins in `grime`, maintenance and repairs in
/// `wear`, nests in `pests`. Higher is claimed first, and the board adds one
/// for every few game hours a job waits (`jobs::tuning::AGE_STEP_TICKS`).
///
/// Posters start from a named level and step up from it by at most a level
/// for how bad things are (more litter, more critters), never past
/// [`JobPriority::MAX`].
///
/// | Level | For |
/// |---|---|
/// | [`ROUTINE`](JobPriority::ROUTINE) | Preventive maintenance; a tile just dirty enough to clean |
/// | [`SOON`](JobPriority::SOON) | Filthy floors, a bin filling up, a deep clean, a fresh nest |
/// | [`URGENT`](JobPriority::URGENT) | A full bin, which sends rubbish onto the floor |
/// | [`CRITICAL`](JobPriority::CRITICAL) | Broken equipment; a nest grown big |
///
/// The scale lives here, with the crates that post most of the work; it
/// belongs beside [`crate::jobs`] should that module take it over.
#[derive(Clone, Copy, Debug)]
pub struct JobPriority;

impl JobPriority {
    /// Can wait: preventive maintenance, a dusty tile just over the
    /// cleaning threshold. Grimy tiles and litter step up from here.
    pub const ROUTINE: u8 = 2;
    /// Should be done today: filthy floors, a bin filling up, a deep clean,
    /// a fresh nest.
    pub const SOON: u8 = 4;
    /// Customers notice at once: a full bin, so rubbish lands on the floor.
    pub const URGENT: u8 = 6;
    /// Something is broken or overrun: a breakdown, a big nest.
    pub const CRITICAL: u8 = 8;
    /// The most any poster asks for. Waiting on the board adds to it.
    pub const MAX: u8 = 10;

    /// `level` raised by `steps`, at most [`JobPriority::MAX`].
    pub const fn raised(level: u8, steps: u8) -> u8 {
        let raised = level.saturating_add(steps);
        if raised > Self::MAX {
            Self::MAX
        } else {
            raised
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_follow_thresholds() {
        assert_eq!(GrimeStage::of(0), GrimeStage::Clean);
        assert_eq!(GrimeStage::of(GRIME_DUSTY - 1), GrimeStage::Clean);
        assert_eq!(GrimeStage::of(GRIME_DUSTY), GrimeStage::Dusty);
        assert_eq!(GrimeStage::of(GRIME_GRIMY), GrimeStage::Grimy);
        assert_eq!(GrimeStage::of(u8::MAX), GrimeStage::Filthy);
        for stage in GrimeStage::ALL {
            assert_eq!(GrimeStage::of(stage.threshold()), stage);
        }
    }

    #[test]
    fn crust_thresholds() {
        assert!(!is_encrusted(ENCRUSTED - 1));
        assert!(is_encrusted(ENCRUSTED));
        assert!(GrimeStage::of(ENCRUSTED_GRIME) >= GrimeStage::Grimy);
        assert!(GrimeStage::of(CRUST_GRIME) >= GrimeStage::Grimy);
    }

    #[test]
    fn priority_levels_rise() {
        let levels = [
            JobPriority::ROUTINE,
            JobPriority::SOON,
            JobPriority::URGENT,
            JobPriority::CRITICAL,
            JobPriority::MAX,
        ];
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(JobPriority::raised(JobPriority::SOON, 1), 5);
        assert_eq!(
            JobPriority::raised(JobPriority::CRITICAL, 200),
            JobPriority::MAX
        );
    }

    #[test]
    fn bins_fill_up() {
        let mut bin = Bin::new(4);
        assert_eq!(bin.room(), 4);
        bin.fill = 4;
        assert!(bin.is_full());
        assert_eq!(bin.room(), 0);
        assert_eq!(bin.fraction(), 1.0);
    }
}
