//! Java Edition 26.4 Nether complex selection and fortress layout.
//!
//! [`Complexes::select`] resolves the shared fortress and bastion set before
//! generation. [`Complexes::generate`] returns fortress winners only. Keep the
//! eight-chunk halo for references in [`crate::pieces::structures`].

mod blocks;
pub use blocks::{Effect, FortressBlocks, Progress};
mod geometry;
mod layout;
mod linked;
mod select;
#[cfg(test)]
mod tests;

use crate::{
    nether,
    pieces::Generated,
    placement, starts,
    templates::{self, Bounds},
};
use crabgen_data::DataPack;
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use geometry::{Direction, Door, Piece, Room};
pub use select::Complexes;

type Pos = [i32; 3];
type Random = WorldgenRandom<LegacyRandom>;

/// Winning member of the shared structure set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A Nether fortress.
    Fortress,
    /// A bastion in a compatible biome.
    Bastion,
}

/// Failure while selecting a Nether complex or generating its fortress.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Reference serialization failed.
    #[error(transparent)]
    References(#[from] crate::pieces::Error),
    /// A Nether neighborhood pass failed.
    #[error(transparent)]
    Neighborhood(#[from] crate::nether_features::Error),
    /// Invalid block properties.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// The live block view is unavailable.
    #[error(transparent)]
    Input(#[from] crate::decoration::Error),
    /// The destination rejected a block write.
    #[error(transparent)]
    Write(#[from] crate::ores::Error),
    /// The consumer rejected a placement callback.
    #[error("fortress effect failed at {0:?}")]
    Effect(Pos),
    /// A required stock registry or resource is missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Invalid structure rule.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Invalid weighted structure selection.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// An invalid range was requested.
    #[error(transparent)]
    Draw(#[from] InvalidBound),
    /// Invalid template or transformed bounds.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A profile or piece field is unsupported.
    #[error("invalid Nether complex field {0}")]
    Field(&'static str),
    /// The chunk or its requested halo cannot fit in the world.
    #[error("fortress query outside the Nether at {0:?}")]
    Chunk([i32; 2]),
}

fn validate(chunk: [i32; 2], radius: i32) -> Result<(), Error> {
    if chunk
        .into_iter()
        .all(|c| (-1_875_000 + radius..1_875_000 - radius).contains(&c))
    {
        Ok(())
    } else {
        Err(Error::Chunk(chunk))
    }
}
