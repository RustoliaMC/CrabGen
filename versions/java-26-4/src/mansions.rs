//! Woodland mansion start selection and pre-placement piece geometry for
//! the normal Java Edition 26.4 Overworld.

#[cfg(test)]
mod tests;

use crate::{
    biomes::Biomes,
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts, templates,
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::{mansions, random::InvalidBound};
pub use mansions::SET;

/// An invalid descriptor, placement or mansion layout.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required data entry could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A transformed template or its data was invalid.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// The biome tag or grid could not be resolved.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// A required base height could not be sampled.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// A random draw requested an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A stock field or planned room was invalid.
    #[error("invalid 26.4 mansion field {0}")]
    Field(&'static str),
    /// A required mansion template is missing.
    #[error("missing 26.4 mansion template {0}")]
    Missing(String),
}

impl From<mansions::Error> for Error {
    fn from(value: mansions::Error) -> Self {
        match value {
            mansions::Error::Data(e) => Self::Data(e),
            mansions::Error::Template(e) => Self::Template(e),
            mansions::Error::Start(e) => Self::Start(match e {
                crabgen_worldgen::starts::Error::Data(data) => starts::Error::Data(data),
                crabgen_worldgen::starts::Error::Field(k) => starts::Error::Field(k),
            }),
            mansions::Error::Height(e) => Self::Start(starts::Error::Aquifer(e)),
            mansions::Error::Random(e) => Self::Random(e),
            mansions::Error::Field(k) => Self::Field(k),
            mansions::Error::Missing(s) => Self::Missing(s),
        }
    }
}

/// Mansion dimensions and start rules for a seeded world.
#[derive(Debug)]
pub struct Mansions<'a> {
    seed: i64,
    placement: &'a RandomSpread,
    layouts: mansions::Mansions<'a>,
}

impl<'a> Mansions<'a> {
    /// Prepare the stock biome filter and a compact template size index.
    ///
    /// # Errors
    ///
    /// Rejects missing or invalid descriptors, biome names and templates.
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
            layouts: mansions::Mansions::new(data, registry, seed, biomes)?,
        })
    }

    /// Select the start at an absolute X, Z chunk position and generate its
    /// ordered children before block placement, foundations and marker processing.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-range chunks, terrain queries, invalid
    /// template transformations or inconsistent room layouts.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        if chunk
            .into_iter()
            .any(|n| !(-1_875_000..1_875_000).contains(&n))
        {
            return Err(starts::Error::Bounds(chunk).into());
        }
        if !self.placement.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        Ok(self.layouts.at_candidate(chunk)?.map(|start| {
            Generated::new(
                chunk,
                mansions::ID.into(),
                start.bounds(),
                start.into_children(),
            )
        }))
    }
}
