//! Ruined portal eligibility, height selection and pre-placement geometry for
//! the normal Java Edition 26.4 Overworld.

#[cfg(test)]
mod tests;

use crate::{
    aquifer,
    biomes::Biomes,
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts, templates,
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::{portals, random::InvalidBound};
pub use portals::SET;

/// Invalid ruined portal inputs or a failed terrain query.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A stock world generation descriptor could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A template is missing or its transformation is invalid.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// Placement or biome tag lookup failed.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Weighted selection or a base height query failed.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// A support column could not be sampled.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// A random draw received an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Unsupported or absent stock field.
    #[error("invalid 26.4 ruined portal field {0}")]
    Field(&'static str),
}

impl From<portals::Error> for Error {
    fn from(value: portals::Error) -> Self {
        match value {
            portals::Error::Data(error) => Self::Data(error),
            portals::Error::Template(error) => Self::Template(error),
            portals::Error::Start(error) => Self::Start(match error {
                crabgen_worldgen::starts::Error::Data(e) => starts::Error::Data(e),
                crabgen_worldgen::starts::Error::Field(k) => starts::Error::Field(k),
            }),
            portals::Error::Aquifer(error) => Self::Aquifer(error),
            portals::Error::Random(error) => Self::Random(error),
            portals::Error::Field(k) => Self::Field(k),
        }
    }
}

/// Prepared template geometry, biome rules and placement for one seed.
#[derive(Debug)]
pub struct Portals<'a> {
    seed: i64,
    placement: &'a RandomSpread,
    layouts: portals::Portals<'a>,
}

impl<'a> Portals<'a> {
    /// Resolve the stock portal set and all thirteen templates once.
    ///
    /// # Errors
    ///
    /// Rejects invalid placement, biome, climate and template data.
    pub fn overworld(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        if data.version() != "26.4" || data.data_version() != crabgen_data::DATA_VERSION {
            return Err(Error::Field("DataVersion"));
        }
        Ok(Self {
            seed,
            placement: placements.get(SET).ok_or(Error::Field("structure_set"))?,
            layouts: portals::Portals::new(data, registry, seed, biomes)?,
        })
    }

    /// Select the start owned by this absolute X, Z chunk, if any. No
    /// processor, block placement or surrounding netherrack pass runs here.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-range chunks, terrain queries, invalid
    /// random bounds or geometry overflow.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(starts::Error::Bounds(chunk).into());
        }
        if !self.placement.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        Ok(self.layouts.at_candidate(chunk)?.map(|start| {
            Generated::new(
                chunk,
                start.id().into(),
                start.bounds(),
                vec![start.child()],
            )
        }))
    }
}
