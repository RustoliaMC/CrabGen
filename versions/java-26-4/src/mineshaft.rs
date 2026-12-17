//! Normal and mesa mineshaft starts before block placement.
//!
//! [`Mineshafts::in_chunk`] returns the same [`Generated`] representation as
//! the other piece builders. Pass successful starts to [`crate::pieces::structures`]
//! together with the other families in the target's eight-chunk halo.

#[cfg(test)]
mod tests;

pub use crate::starts::Error;
use crate::{
    biomes::Biomes,
    pieces::Generated,
    placement::{Placements, RandomSpread},
};
use crabgen_data::DataPack;
use crabgen_worldgen::mineshaft::{self, Candidates, SET};

impl From<mineshaft::Error> for Error {
    fn from(value: mineshaft::Error) -> Self {
        match value {
            mineshaft::Error::Data(e) => Self::Data(e),
            mineshaft::Error::Field(key) => Self::Field(key),
            mineshaft::Error::Random(e) => Self::Random(e),
            mineshaft::Error::Aquifer(e) => Self::Aquifer(e),
            mineshaft::Error::Bounds(at) => Self::Bounds(at),
        }
    }
}

/// Immutable, seeded rules for the normal Overworld's two mineshaft variants.
#[derive(Debug)]
pub struct Mineshafts<'a> {
    seed: i64,
    placement: &'a RandomSpread,
    candidates: Candidates<'a>,
}

impl<'a> Mineshafts<'a> {
    /// Prepare from a verified normal Overworld cache, the corresponding
    /// placement rules and a biome table initialized with this seed.
    ///
    /// # Errors
    ///
    /// Rejects missing entries, unknown types, invalid weights and
    /// unresolved biome or placement data.
    pub fn overworld(
        data: &DataPack,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        if data.version() != "26.4" || data.data_version() != crabgen_data::DATA_VERSION {
            return Err(Error::Field("DataVersion"));
        }
        Ok(Self {
            seed,
            placement: placements.get(SET).ok_or(Error::Field("mineshafts"))?,
            candidates: Candidates::new(data, seed, biomes)?,
        })
    }

    /// Test an absolute chunk position and build the accepted start if any.
    /// A successful placement can still fail both biome checks.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-world chunks, invalid placement or random
    /// draws and failed surface queries at the center of a mesa network.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        Ok(self.select(chunk)?.map(|(_, start)| start))
    }

    fn select(&self, chunk: [i32; 2]) -> Result<Option<([i32; 3], Generated)>, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::Bounds(chunk));
        }
        if !self.placement.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        Ok(self.candidates.select(chunk)?.map(|start| {
            let generated =
                Generated::new(chunk, start.id().into(), start.bounds(), start.children());
            (start.point(), generated)
        }))
    }
}
