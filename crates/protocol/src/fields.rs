//! Shared types for the `fields` crate: per-tile byte fields (grime, litter,
//! crust, later wear and contamination).
//!
//! The values themselves live in `fields::Fields`, on the server and, as a
//! replicated mirror, on every client. This module only names the channels
//! and says how closely a client's mirror follows the server.
//!
//! # Adding a field
//!
//! Add a variant to [`FieldKind`], list it in [`FieldKind::ALL`], bump
//! [`FieldKind::COUNT`] and give it a label, a quantum and its breakpoints.
//! Storage, replication and change messages work for it at once.

use serde::{Deserialize, Serialize};

use crate::grime::{ENCRUSTED, GRIME_DUSTY, GRIME_FILTHY, GRIME_GRIMY};

/// One byte per tile, in its own sparse chunked channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum FieldKind {
    /// Dirt on hard surfaces, 0 (spotless) to 255. Stages are in
    /// [`crate::grime::GrimeStage`].
    Grime = 0,
    /// Pieces of rubbish lying on the tile.
    Litter = 1,
    /// How long the tile's grime has been left at [`crate::grime::GRIME_GRIMY`]
    /// or worse without a clean, in game hours, 0 to 255. At
    /// [`crate::grime::ENCRUSTED`] or more the tile is encrusted: ordinary
    /// cleaning no longer gets it below grimy, and only a deep clean does.
    /// Read it with [`crate::grime::is_encrusted`].
    Crust = 2,
}

impl FieldKind {
    pub const COUNT: usize = 3;
    pub const ALL: [FieldKind; FieldKind::COUNT] =
        [FieldKind::Grime, FieldKind::Litter, FieldKind::Crust];

    /// Position in [`FieldKind::ALL`], for per-kind arrays.
    pub const fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(index: usize) -> Option<FieldKind> {
        FieldKind::ALL.get(index).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            FieldKind::Grime => "Grime",
            FieldKind::Litter => "Litter",
            FieldKind::Crust => "Crust",
        }
    }

    /// How far a tile's value may drift from what clients were last sent
    /// before it is sent again. 1 replicates every change.
    ///
    /// A client's mirror is always within `quantum - 1` of the server, is
    /// zero wherever the server's is, and is on the same side of every one
    /// of [`FieldKind::breakpoints`]. A value still under the quantum may
    /// read zero on a client.
    pub const fn quantum(self) -> u8 {
        match self {
            FieldKind::Grime => 6,
            FieldKind::Litter => 1,
            // Only whether a tile is encrusted is drawn, and that is a
            // breakpoint; the hours before it need not be close.
            FieldKind::Crust => 12,
        }
    }

    /// Values a client must never be on the wrong side of, such as the
    /// thresholds of visible stages. A tile crossing one is sent at once.
    pub const fn breakpoints(self) -> &'static [u8] {
        match self {
            FieldKind::Grime => &[GRIME_DUSTY, GRIME_GRIMY, GRIME_FILTHY],
            FieldKind::Litter => &[],
            FieldKind::Crust => &[ENCRUSTED],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_index_themselves() {
        for (i, kind) in FieldKind::ALL.into_iter().enumerate() {
            assert_eq!(kind.index(), i);
            assert_eq!(FieldKind::from_index(i), Some(kind));
            assert!(kind.quantum() >= 1);
        }
        assert_eq!(FieldKind::from_index(FieldKind::COUNT), None);
    }
}
