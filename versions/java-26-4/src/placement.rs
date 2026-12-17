//! Normal Overworld structure set placement for Java Edition 26.4.
//!
//! A set can nominate a chunk even when no structure will start there.
//! Entries, local biome and terrain checks, piece generation and saved
//! references are separate stages. Strongholds use [`Rings`] instead of a
//! random spread grid.

mod load;
pub(crate) use load::biomes;
mod rings;

#[cfg(test)]
mod tests;

use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use std::collections::BTreeSet;

/// A placement definition or query could not be evaluated.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Required generation data was unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A placement parameter was missing or unsupported.
    #[error("invalid 26.4 placement parameter {0}")]
    Field(&'static str),
    /// A chunk rectangle could not be represented by signed coordinates.
    #[error("structure placement overflows chunk coordinates at {0:?}")]
    Coordinate([i32; 2]),
    /// A draw requested an invalid exclusive upper bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Immutable dimension-wide settings, reusable across worlds and workers.
#[derive(Debug)]
pub struct Placements {
    spread: Vec<RandomSpread>,
    strongholds: Rings,
}

impl Placements {
    /// Random spread sets in ascending order of namespaced identifier.
    #[must_use]
    pub fn random_spread(&self) -> &[RandomSpread] {
        &self.spread
    }

    /// Look up a random spread set by its namespaced ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&RandomSpread> {
        self.spread.iter().find(|set| set.id == id)
    }

    /// Concentric ring settings. Locating strongholds also requires biome search.
    #[must_use]
    pub fn strongholds(&self) -> &Rings {
        &self.strongholds
    }
}

/// Stock stronghold parameters. These do not give final stronghold coordinates.
#[derive(Debug)]
pub struct Rings {
    /// Total number of positions across all rings.
    pub count: i32,
    /// Distance parameter in chunks.
    pub distance: i32,
    /// Initial number of positions per ring.
    pub spread: i32,
    /// Namespaced biomes preferred during relocation.
    pub preferred_biomes: BTreeSet<String>,
}

/// Result for one random spread cell, before local start conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// Absolute X and Z chunk coordinates selected in this cell.
    pub position: [i32; 2],
    /// Whether the set's frequency reducer allows this position.
    pub frequency_allowed: bool,
    /// Whether the position is clear of the set's exclusion zone.
    pub exclusion_allowed: bool,
}

impl Candidate {
    /// Whether the selected position passes both placement restrictions.
    #[must_use]
    pub const fn allowed(self) -> bool {
        self.frequency_allowed && self.exclusion_allowed
    }
}

/// A seeded placement grid and its optional frequency and exclusion rules.
#[derive(Debug)]
pub struct RandomSpread {
    id: String,
    grid: Grid,
    reducer: Reducer,
    exclusion: Option<Exclusion>,
}

impl RandomSpread {
    /// Namespaced structure set identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Grid interval in chunks along both horizontal axes.
    #[must_use]
    pub fn spacing(&self) -> i32 {
        self.grid.spacing
    }

    /// Select the position in the cell containing the supplied X and Z chunk.
    ///
    /// Both restrictions are reported independently even if frequency fails.
    /// For a query near the world border, the selected chunk can be outside
    /// the playable area. A world selection must still clip to its bounds.
    ///
    /// # Errors
    ///
    /// Returns an error for an unrepresentable coordinate or invalid draw.
    pub fn candidate(&self, seed: i64, chunk: [i32; 2]) -> Result<Candidate, Error> {
        let position = self.grid.position(seed, self.grid.cell(chunk))?;
        let frequency_allowed = self.reducer.allows(seed, position)?;
        let exclusion_allowed = self.clear(seed, position)?;
        Ok(Candidate {
            position,
            frequency_allowed,
            exclusion_allowed,
        })
    }

    /// Test this exact chunk, skipping restrictions outside the selected position.
    ///
    /// # Errors
    ///
    /// Returns an error for an unrepresentable coordinate or invalid draw.
    pub fn accepts(&self, seed: i64, chunk: [i32; 2]) -> Result<bool, Error> {
        Ok(self.grid.position(seed, self.grid.cell(chunk))? == chunk
            && self.reducer.allows(seed, chunk)?
            && self.clear(seed, chunk)?)
    }

    fn clear(&self, seed: i64, position: [i32; 2]) -> Result<bool, Error> {
        match self.exclusion {
            Some(exclusion) => exclusion.clear(seed, position),
            None => Ok(true),
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Spread {
    Linear,
    Triangular,
}

#[derive(Debug, Clone, Copy)]
struct Grid {
    salt: i32,
    spacing: i32,
    separation: i32,
    spread: Spread,
}

impl Grid {
    fn cell(self, chunk: [i32; 2]) -> [i32; 2] {
        chunk.map(|c| c.div_euclid(self.spacing))
    }

    fn position(self, seed: i64, cell: [i32; 2]) -> Result<[i32; 2], Error> {
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_with_salt(seed, cell[0], cell[1], self.salt);
        let range = self.spacing - self.separation;
        let mut position = [0; 2];
        for (axis, result) in cell.into_iter().zip(&mut position) {
            let first = random.next_int_bound(range)?;
            let offset = match self.spread {
                Spread::Linear => first,
                Spread::Triangular => first.midpoint(random.next_int_bound(range)?),
            };
            let absolute = i64::from(axis) * i64::from(self.spacing) + i64::from(offset);
            *result = i32::try_from(absolute).map_err(|_| Error::Coordinate(cell))?;
        }
        Ok(position)
    }
}

#[derive(Debug, Clone, Copy)]
enum Reducer {
    Always,
    Outposts(i32),
    Treasure(f32),
    Mineshafts(f32),
}

impl Reducer {
    fn allows(self, seed: i64, [x, z]: [i32; 2]) -> Result<bool, InvalidBound> {
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        match self {
            Self::Always => Ok(true),
            Self::Outposts(bound) => {
                let group = (x >> 4) ^ ((z >> 4) << 4);
                random.set_seed(seed ^ i64::from(group));
                // The historical reducer consumes one full int before the bounded draw.
                let _ = random.next_int();
                Ok(random.next_int_bound(bound)? == 0)
            }
            Self::Treasure(frequency) => {
                random.set_large_feature_with_salt(seed, x, z, 10_387_320);
                Ok(random.next_float() < frequency)
            }
            Self::Mineshafts(frequency) => {
                random.set_large_feature_seed(seed, x, z);
                Ok(random.next_double() < f64::from(frequency))
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Exclusion {
    grid: Grid,
    radius: i32,
}

impl Exclusion {
    fn clear(self, seed: i64, center: [i32; 2]) -> Result<bool, Error> {
        let shift = |axis: i32, delta| axis.checked_add(delta).ok_or(Error::Coordinate(center));
        let [x, z] = center;
        let lo = [shift(x, -self.radius)?, shift(z, -self.radius)?];
        let hi = [shift(x, self.radius)?, shift(z, self.radius)?];
        let [min_x, min_z] = self.grid.cell(lo);
        let [max_x, max_z] = self.grid.cell(hi);
        // Only one position per village cell can be relevant. Check the
        // inclusive square against those cells instead of all 441 chunks.
        for gx in min_x..=max_x {
            for gz in min_z..=max_z {
                let [vx, vz] = self.grid.position(seed, [gx, gz])?;
                if (lo[0]..=hi[0]).contains(&vx) && (lo[1]..=hi[1]).contains(&vz) {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
}
