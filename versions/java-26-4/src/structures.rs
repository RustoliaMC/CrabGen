//! Seed-derived initial geometry shared by the Overworld terrain workers.
//!
//! This index prepares the 18 normal sets or the two default Superflat sets. No structure
//! blocks are placed here. Do not publish these starts as a complete save.

use crate::{
    beardifier::Beardifier,
    flat,
    jigsaw::{self, Jigsaws},
    mansions::{self, Mansions},
    mineshaft::Mineshafts,
    pieces::{self, Generated, Pieces},
    placement::Placements,
    portals::{self, Portals},
    starts::{self, Starts},
    stronghold::{self, Strongholds},
    terrain::Terrain,
};
use crabgen_data::DataPack;
use crabgen_nbt::Compound;

/// Maximum number of targets per axis in a single bounded working set.
/// Generate adjacent tiles independently or share their common starts.
pub const MAX_SIDE: i32 = 64;
const RADIUS: i32 = 8;

/// Failure to build or query fresh structure geometry.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The target rectangle is empty, exceeds the tile limit or lacks
    /// room for the eight-chunk dependency border inside the world.
    #[error("invalid structure tile from {min:?} through {max:?}")]
    Bounds {
        /// Inclusive northwest target chunk.
        min: [i32; 2],
        /// Inclusive southeast target chunk.
        max: [i32; 2],
    },
    /// A dependency chunk was requested as an output.
    #[error("chunk {0:?} outside the prepared structure tile")]
    Outside([i32; 2]),
    /// Invalid selection data or terrain sample.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// Geometry or reference creation failed.
    #[error(transparent)]
    Pieces(#[from] pieces::Error),
    /// Invalid mansion settings or layout.
    #[error(transparent)]
    Mansion(#[from] mansions::Error),
    /// Invalid portal settings or geometry.
    #[error(transparent)]
    Portal(#[from] portals::Error),
    /// Invalid ring or stronghold layout.
    #[error(transparent)]
    Stronghold(#[from] stronghold::Error),
    /// Invalid pool data or density inputs.
    #[error(transparent)]
    Jigsaw(#[from] jigsaw::Error),
    /// Unsupported Superflat preset or structure layout.
    #[error(transparent)]
    Flat(#[from] flat::Error),
}

/// Reusable layout providers for one Overworld seed and preset.
#[derive(Debug)]
pub struct Structures<'a> {
    seed: i64,
    profile: Profile<'a>,
}

#[derive(Debug)]
enum Profile<'a> {
    Noise(Box<Noise<'a>>),
    Flat(flat::Structures<'a>),
}

#[derive(Debug)]
struct Noise<'a> {
    starts: Starts<'a>,
    pieces: Pieces,
    mines: Mineshafts<'a>,
    pools: Jigsaws<'a>,
    strongholds: Strongholds,
    portals: Portals<'a>,
    mansions: Mansions<'a>,
}

impl<'a> Structures<'a> {
    /// Use the same verified cache to build both the terrain and placements.
    ///
    /// # Errors
    ///
    /// Rejects invalid structure placement, rules, templates and registries.
    pub fn overworld(
        data: &DataPack,
        terrain: &'a Terrain,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        let seed = terrain.seed();
        let biomes = terrain.biomes();
        let registry = terrain.blocks();
        let source = Noise {
            starts: Starts::overworld(data, seed, biomes, placements)?,
            pieces: Pieces::overworld(data, registry, seed)?,
            mines: Mineshafts::overworld(data, seed, biomes, placements)?,
            pools: Jigsaws::overworld(data, registry, seed, biomes, placements)?,
            mansions: Mansions::overworld(data, registry, seed, biomes, placements)?,
            portals: Portals::overworld(data, registry, seed, biomes, placements)?,
            strongholds: Strongholds::overworld(data, seed, biomes, placements)?,
        };
        Ok(Self {
            seed,
            profile: Profile::Noise(Box::new(source)),
        })
    }

    /// Prepare default Superflat villages and strongholds. The terrain
    /// supplies the registry tables and seed. Generate the actual blocks
    /// with [`crate::flat::Flat`].
    ///
    /// # Errors
    ///
    /// Rejects unsupported presets or invalid layout rules and templates.
    pub fn superflat(
        data: &DataPack,
        terrain: &'a Terrain,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        let seed = terrain.seed();
        let source = flat::Structures::overworld(
            data,
            terrain.blocks(),
            seed,
            terrain.biomes(),
            placements,
        )?;
        Ok(Self {
            seed,
            profile: Profile::Flat(source),
        })
    }

    /// Compute initial geometry owned by one chunk. Calls are independent.
    ///
    /// # Errors
    ///
    /// Rejects invalid chunk coordinates, terrain queries and layout failures.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        let source = match &self.profile {
            Profile::Flat(source) => return Ok(source.in_chunk(chunk)?),
            Profile::Noise(source) => source,
        };
        let mut found = source.pools.in_chunk(chunk)?;
        found.extend(source.mines.in_chunk(chunk)?);
        found.extend(source.strongholds.in_chunk(chunk)?);
        found.extend(source.portals.in_chunk(chunk)?);
        found.extend(source.mansions.in_chunk(chunk)?);
        for start in source.starts.in_chunk(chunk)? {
            found.push(source.pieces.generate(&start)?);
        }
        Ok(found)
    }

    /// Build a bounded rectangular working set with a complete start halo.
    /// Both target corners are inclusive chunk X and Z. Keep one tile alive
    /// until all workers depending on its geometry have finished.
    ///
    /// # Errors
    ///
    /// Rejects invalid bounds before scanning and propagates layout failures.
    pub fn tile(&self, min: [i32; 2], max: [i32; 2]) -> Result<Tile, Error> {
        validate(min, max)?;
        let mut starts = Vec::new();
        for z in min[1] - RADIUS..=max[1] + RADIUS {
            for x in min[0] - RADIUS..=max[0] + RADIUS {
                starts.extend(self.in_chunk([x, z])?);
            }
        }
        Ok(Tile {
            min,
            max,
            seed: self.seed,
            superflat: matches!(self.profile, Profile::Flat(_)),
            starts,
        })
    }
}

fn validate(min: [i32; 2], max: [i32; 2]) -> Result<(), Error> {
    if min.into_iter().zip(max).any(|(lo, hi)| {
        lo > hi || lo < -1_875_000 + RADIUS || hi >= 1_875_000 - RADIUS || hi - lo >= MAX_SIDE
    }) {
        return Err(Error::Bounds { min, max });
    }
    Ok(())
}

/// Immutable pre-placement geometry for one target rectangle, including its halo.
#[derive(Debug)]
pub struct Tile {
    min: [i32; 2],
    max: [i32; 2],
    seed: i64,
    superflat: bool,
    starts: Vec<Generated>,
}

impl Tile {
    pub(crate) const fn is_superflat(&self) -> bool {
        self.superflat
    }

    /// Seed used to create every start on this tile.
    #[must_use]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Starts owned by target and dependency chunks.
    #[must_use]
    pub fn starts(&self) -> &[Generated] {
        &self.starts
    }

    /// Owned starts need no neighboring reference scan. The builder appends
    /// complete owner groups in ascending Z and then X, including the halo.
    pub(crate) fn owned(&self, at: [i32; 2]) -> Result<&[Generated], Error> {
        if (0..2).any(|i| at[i] < self.min[i] - RADIUS || at[i] > self.max[i] + RADIUS) {
            return Err(Error::Outside(at));
        }
        let key = |[x, z]: [i32; 2]| (z, x);
        let first = self.starts.partition_point(|s| key(s.chunk()) < key(at));
        let end = self.starts.partition_point(|s| key(s.chunk()) <= key(at));
        self.starts.get(first..end).ok_or(Error::Outside(at))
    }

    fn check(&self, at: [i32; 2]) -> Result<(), Error> {
        if (0..2).any(|i| at[i] < self.min[i] || at[i] > self.max[i]) {
            return Err(Error::Outside(at));
        }
        Ok(())
    }

    /// Starts for one structure slot at a target, in packed reference order.
    /// Each returned start belongs to this same tile and seed.
    ///
    /// # Errors
    ///
    /// Rejects targets outside the prepared tile.
    pub fn linked(&self, at: [i32; 2], id: &str) -> Result<Vec<&Generated>, Error> {
        self.check(at)?;
        Ok(pieces::linked(at, &self.starts, id))
    }

    /// Initial local starts and ordered references, before structure placement.
    ///
    /// # Errors
    ///
    /// Rejects targets outside the tile and inconsistent starts.
    pub fn tag(&self, at: [i32; 2]) -> Result<Compound, Error> {
        self.check(at)?;
        Ok(pieces::structures(at, &self.starts)?)
    }

    /// Ordered structure density inputs for [`crate::terrain::Worker::with_structures`].
    /// Superflat tiles always return an empty density contribution.
    ///
    /// # Errors
    ///
    /// Rejects targets outside the tile and malformed density inputs.
    pub fn density(&self, at: [i32; 2]) -> Result<Beardifier, Error> {
        self.check(at)?;
        let starts = if self.superflat {
            &[][..]
        } else {
            &self.starts
        };
        Ok(jigsaw::beardifier(at, starts)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_include_the_dependency_border_and_reject_overflow() {
        let edge = [-1_875_000 + 8, 1_875_000 - 9];
        validate(edge, edge).unwrap();
        validate([-32; 2], [31; 2]).unwrap();
        for (min, max) in [
            ([-32; 2], [32; 2]),
            ([1, 0], [0, 1]),
            ([i32::MIN; 2], [i32::MAX; 2]),
            ([-1_874_993, 0], [-1_874_993, 0]),
            ([0, 1_874_992], [0, 1_874_992]),
        ] {
            assert!(matches!(validate(min, max), Err(Error::Bounds { .. })));
        }
    }

    #[test]
    fn halo_is_read_only_input_even_if_it_has_no_starts() {
        let tile = Tile {
            min: [-1; 2],
            max: [0; 2],
            seed: 0,
            superflat: false,
            starts: vec![],
        };
        assert!(tile.density([-1, 0]).unwrap().is_empty());
        assert!(matches!(tile.density([1, 0]), Err(Error::Outside(_))));
        assert!(matches!(tile.tag([0, -2]), Err(Error::Outside(_))));
        assert_eq!(tile.owned([-9, 8]).unwrap(), []);
        assert!(matches!(tile.owned([-10, 8]), Err(Error::Outside(_))));
        assert!(matches!(tile.owned([0, 9]), Err(Error::Outside(_))));
    }
}
