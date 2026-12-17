//! Stronghold ring origins, relocation and pre-placement geometry.
//!
//! The release adapter owns biome tags, eligibility and caching policy.

mod geometry;
mod layout;
mod nbt;
mod rings;
#[cfg(test)]
mod tests;

pub use rings::{Origin, origins};

use crate::{
    beardifier::{Adjustment, Inputs, InvalidBox},
    random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom},
    templates::Bounds,
};
use crabgen_nbt::Compound;

type Random = WorldgenRandom<LegacyRandom>;

/// Invalid stock settings, coordinates or random draws.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Unsupported settings or invalid layout indices.
    #[error("invalid stronghold field {0}")]
    Field(&'static str),
    /// A random draw failed.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// A complete stronghold with a portal room and a common height offset.
#[derive(Debug, PartialEq, Eq)]
pub struct Generated {
    bounds: Bounds,
    pieces: Vec<geometry::Piece>,
    shift: i32,
}

impl Generated {
    /// Expand the entrance, retrying layouts without a portal room.
    /// The caller has already checked the ring and eligible biome.
    ///
    /// # Errors
    /// Rejects out-of-world chunks, unsupported vertical settings and
    /// invalid choice or layout indices. Accepts the normal Overworld
    /// and default superflat generator heights.
    pub fn generate(seed: i64, chunk: [i32; 2], min_y: i32, sea_level: i32) -> Result<Self, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::Field("chunk"));
        }
        if !matches!((min_y, sea_level), (-64, 63) | (0, -63)) {
            return Err(Error::Field("heights"));
        }
        layout::generate(seed, chunk, min_y, sea_level)
    }

    /// Inclusive union inflated by 12 blocks for reference discovery.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Ordered pre-placement child tags, including the vertical shift.
    #[must_use]
    pub fn children(&self) -> Vec<Compound> {
        self.pieces
            .iter()
            .map(|piece| piece.tag(self.shift))
            .collect()
    }

    /// Append shifted piece boxes in creation order. Strongholds have
    /// zero ground delta and no jigsaw junctions.
    ///
    /// # Errors
    /// Returns an error if a piece has inverted bounds.
    pub fn contribute(&self, inputs: &mut Inputs) -> Result<(), InvalidBox> {
        for piece in &self.pieces {
            let bounds = piece.shifted(self.shift);
            if let Some(mut selected) = inputs.piece(bounds.min, bounds.max)? {
                selected.rigid(Adjustment::Bury, 0);
            }
        }
        Ok(())
    }
}
