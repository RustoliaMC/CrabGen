//! Java Edition 26.4 Nether bastion layouts and references.
//!
//! Selection is shared with [Nether fortresses](crate::fortress).
//! Only the winning bastions expand their template pool.

mod blocks;
mod resident;
mod rules;
pub use blocks::BastionBlocks;
pub use resident::{Profile, Resident, region_random};
#[cfg(test)]
mod tests;

use crate::{
    fortress::{self, Complexes, Kind},
    jigsaw::{self, BastionLayout},
    nether,
    pieces::Generated,
};
use crabgen_data::DataPack;

/// Failure while selecting a Nether complex or assembling its templates.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Nether decoration callback failed.
    #[error(transparent)]
    Decoration(#[from] crate::nether_features::Error),
    /// A placement, effect or registry binding failed.
    #[error(transparent)]
    Placement(#[from] crate::template_blocks::Error),
    /// A data resource is missing.
    #[error(transparent)]
    Resource(#[from] crabgen_data::Error),
    /// The shared Nether complex set could not be resolved.
    #[error(transparent)]
    Selection(#[from] fortress::Error),
    /// A pool, template or generated joint is invalid.
    #[error(transparent)]
    Layout(#[from] jigsaw::Error),
}

/// Bastion pools and structure selection for a single seeded Nether.
#[derive(Debug)]
pub struct Bastions<'a> {
    complexes: Complexes<'a>,
    layout: BastionLayout,
}

impl<'a> Bastions<'a> {
    /// Load Nether complex rules and the bastion template pool.
    ///
    /// # Errors
    ///
    /// Rejects missing resources or unsupported settings.
    pub fn new(data: &DataPack, terrain: &'a nether::Terrain) -> Result<Self, Error> {
        Ok(Self {
            complexes: Complexes::new(data, terrain)?,
            layout: BastionLayout::new(data, terrain.blocks(), terrain.seed())?,
        })
    }

    /// Access the shared placement grid and fortress generator.
    #[must_use]
    pub fn complexes(&self) -> &Complexes<'a> {
        &self.complexes
    }

    /// Return the bastion at this owner, if any.
    ///
    /// # Errors
    ///
    /// Rejects invalid chunk coordinates and malformed template pools.
    pub fn generate(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        if self.complexes.select(chunk)? == Some(Kind::Bastion) {
            Ok(Some(self.layout.selected(chunk)?))
        } else {
            Ok(None)
        }
    }

    /// Gather bastion starts within the eight-chunk owner halo. Cache
    /// [`Self::generate`] results for overlapping targets in larger jobs.
    ///
    /// # Errors
    ///
    /// Rejects invalid owner coordinates and propagates layout failures.
    pub fn nearby(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        if !chunk
            .into_iter()
            .all(|v| (-1_874_992..1_874_992).contains(&v))
        {
            return Err(fortress::Error::Chunk(chunk).into());
        }
        let [x, z] = chunk;
        let mut result = Vec::new();
        for cx in x - 8..=x + 8 {
            for cz in z - 8..=z + 8 {
                result.extend(self.generate([cx, cz])?);
            }
        }
        Ok(result)
    }
}
