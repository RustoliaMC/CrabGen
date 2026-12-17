//! Concentric stronghold placement and piece layout in the 26.4 Overworld.
//!
//! The normal generator relocates each planned position to a preferred
//! biome on a quart grid, then tests the start biome at the chunk origin.
//! The preferred and eligible biome sets are separate.

mod geometry;
mod layout;
mod nbt;
mod rings;
#[cfg(test)]
mod tests;

use crate::{
    biomes::{BiomeId, Biomes},
    pieces::Generated,
    placement::{self, Placements},
    templates::Bounds,
};
use crabgen_data::DataPack;
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use std::collections::BTreeSet;

type Random = WorldgenRandom<LegacyRandom>;

/// A failure while resolving stronghold locations or building a layout.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A registry descriptor is unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A placement biome tag could not be resolved.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// A draw requested a nonpositive bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// An unexpected or unsupported stock setting was found.
    #[error("invalid 26.4 stronghold field {0}")]
    Field(&'static str),
}

/// Resolved ring positions and eligible start chunks for a single world.
#[derive(Debug)]
pub struct Strongholds {
    seed: i64,
    positions: Vec<[i32; 2]>,
    accepted: BTreeSet<[i32; 2]>,
}

impl Strongholds {
    /// Resolve the normal Overworld's placement table in ring order.
    ///
    /// # Errors
    ///
    /// Returns errors for invalid settings, missing biome tags or failed draws.
    pub fn overworld(
        data: &DataPack,
        seed: i64,
        biomes: &Biomes,
        placements: &Placements,
    ) -> Result<Self, Error> {
        let rule = data.worldgen("structure", "minecraft:stronghold")?;
        let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
        let allowed = placement::biomes(data, tag)?;
        let rings = placements.strongholds();
        let ids = |names: &BTreeSet<String>| {
            names
                .iter()
                .map(|id| biomes.id(id).ok_or(Error::Field("biome")))
                .collect::<Result<BTreeSet<BiomeId>, Error>>()
        };
        let preferred = ids(&rings.preferred_biomes)?;
        let eligible = ids(&allowed)?;
        let positions = rings::generate(seed, rings, |at, random| {
            let mut resolve = biomes.noise_cursor();
            rings::relocate(at, random, |pos| preferred.contains(&resolve(pos)))
        })?;
        let accepted = positions
            .iter()
            .copied()
            .filter(|&[x, z]| {
                let mut resolve = biomes.noise_cursor();
                eligible.contains(&resolve([x * 16, 0, z * 16]))
            })
            .collect();
        Ok(Self {
            seed,
            positions,
            accepted,
        })
    }

    /// Relocated X, Z chunk positions in generation order, before eligibility.
    #[must_use]
    pub fn positions(&self) -> &[[i32; 2]] {
        &self.positions
    }

    /// Return the pre-placement start owned by the requested chunk.
    ///
    /// # Errors
    ///
    /// Returns an error if a layout index or random bound is invalid.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        self.accepted
            .contains(&chunk)
            .then(|| layout::generate(self.seed, chunk))
            .transpose()
    }
}
