//! The grime crate's save section: every bin, the rubbish still in hand,
//! the fractions of grime and litter owed, what it knows of each walker's
//! feet, the phase each ship was last seen in (or exhaust would fire again
//! for every docked ship), the cleaning jobs it has posted, and the
//! published cleanliness. Each room's cleanliness is counted again.

use ::save::{SaveEntities, Section, get, put, replace};
use bevy::prelude::*;
use protocol::coords::TilePos;
use protocol::grime::{Bin, Cleanliness};
use protocol::jobs::JobId;
use protocol::save::Ent;
use protocol::ships::ShipPhase;
use serde::{Deserialize, Serialize};

use crate::cleaning::CleaningJobs;
use crate::litter::{LitterCarry, PendingLitter, Rubbish};
use crate::traffic::{Feet, ShipPhases, UseCarry, Walkers};

#[derive(Serialize, Deserialize)]
pub(crate) struct GrimeSection {
    bins: Vec<(Ent, Bin)>,
    pending_litter: Vec<Rubbish>,
    litter_carry: f32,
    use_carry: f32,
    walkers: Vec<(Ent, Feet)>,
    ship_phases: Vec<(Ent, ShipPhase)>,
    clean_tiles: Vec<(TilePos, JobId)>,
    deep: Vec<JobId>,
    clean_bins: Vec<(Ent, JobId)>,
    cleanliness: Option<Cleanliness>,
}

impl Section for GrimeSection {
    const NAME: &'static str = "grime";

    fn capture(world: &mut World, _: &mut SaveEntities) -> Self {
        let bins = ::save::entities_with::<Bin>(world)
            .into_iter()
            .filter_map(|e| Some((Ent(e), get::<Bin>(world, e)?)))
            .collect();
        let mut walkers: Vec<(Ent, Feet)> = world
            .resource::<Walkers>()
            .0
            .iter()
            .map(|(e, f)| (Ent(*e), *f))
            .collect();
        walkers.sort_by_key(|(e, _)| *e);
        let mut ship_phases: Vec<(Ent, ShipPhase)> = world
            .resource::<ShipPhases>()
            .0
            .iter()
            .map(|(e, p)| (Ent(*e), *p))
            .collect();
        ship_phases.sort_by_key(|(e, _)| *e);
        let jobs = world.resource::<CleaningJobs>();
        Self {
            bins,
            pending_litter: world.resource::<PendingLitter>().0.clone(),
            litter_carry: world.resource::<LitterCarry>().0,
            use_carry: world.resource::<UseCarry>().0,
            walkers,
            ship_phases,
            clean_tiles: jobs.tiles.iter().map(|(t, j)| (*t, *j)).collect(),
            deep: jobs.deep.iter().copied().collect(),
            clean_bins: jobs.bins.iter().map(|(e, j)| (Ent(*e), *j)).collect(),
            cleanliness: world.get_resource::<Cleanliness>().cloned(),
        }
    }

    fn restore(self, world: &mut World) -> Result<(), String> {
        for (entity, bin) in self.bins {
            put(world, entity.0, Some(bin));
        }
        world.insert_resource(PendingLitter(self.pending_litter));
        world.insert_resource(LitterCarry(self.litter_carry));
        world.insert_resource(UseCarry(self.use_carry));
        world.insert_resource(Walkers(
            self.walkers.into_iter().map(|(e, f)| (e.0, f)).collect(),
        ));
        world.insert_resource(ShipPhases(
            self.ship_phases
                .into_iter()
                .map(|(e, p)| (e.0, p))
                .collect(),
        ));
        world.insert_resource(CleaningJobs {
            tiles: self.clean_tiles.into_iter().collect(),
            deep: self.deep.into_iter().collect(),
            bins: self.clean_bins.into_iter().map(|(e, j)| (e.0, j)).collect(),
        });
        if let Some(cleanliness) = self.cleanliness {
            replace(world, cleanliness)?;
        }
        Ok(())
    }
}
