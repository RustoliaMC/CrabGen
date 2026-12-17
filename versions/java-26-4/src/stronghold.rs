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

/// Flat worlds use the same ring distribution with seed zero. A fixed
/// preferred biome chooses one uniform block offset per horizontal axis.
pub(crate) fn flat_positions(
    data: &DataPack,
    placements: &Placements,
) -> Result<Vec<[i32; 2]>, Error> {
    let rule = data.worldgen("structure", "minecraft:stronghold")?;
    let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
    let settings = placements.strongholds();
    if !placement::biomes(data, tag)?.contains(crate::flat::BIOME)
        || !settings.preferred_biomes.contains(crate::flat::BIOME)
    {
        return Err(Error::Field("flat stronghold biome"));
    }
    rings::generate(0, settings, |[x, z], random| {
        let mut offset = |chunk: i32| -> Result<i32, Error> {
            Ok((chunk * 16 + 8 - 112 + random.next_int_bound(225)?).div_euclid(16))
        };
        Ok([offset(x)?, offset(z)?])
    })
}

pub(crate) fn flat_start(seed: i64, chunk: [i32; 2]) -> Result<Generated, Error> {
    layout::generate_at(
        seed,
        chunk,
        crate::flat::GENERATOR_MIN_Y,
        crate::flat::SEA_LEVEL,
    )
}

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
