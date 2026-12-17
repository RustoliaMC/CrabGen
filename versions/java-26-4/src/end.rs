//! Pre-decoration terrain and biomes for the Java 26.4 End.
//!
//! One immutable [`Terrain`] can serve multiple workers. Reuse a worker
//! across nearby chunks to keep its bounded island-location cache warm.

mod islands;
mod profile;
#[cfg(test)]
mod tests;
mod volume;

use crate::{beardifier::Beardifier, extensions::Simplex};
use crabgen_data::blocks::{self, BlockRegistry, StateId};
use crabgen_worldgen::{
    biome::BiomeZoom,
    noise::{BlendedNoise, NoiseError},
    random::InvalidBound,
    upscale::{Grid, InvalidCellSize},
};

/// Lowest block coordinate in the End.
pub const MIN_Y: i32 = 0;
/// Full build height. Only the lower half is filled by the terrain sampler.
pub const HEIGHT: usize = 256;
/// Number of block and biome entries in a complete End chunk.
pub const VOLUME: usize = HEIGHT * 256;

/// Missing profile data, invalid inputs or seed initialization errors.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// An input in the verified cache could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Block registry loading failed.
    #[error(transparent)]
    Blocks(#[from] blocks::Error),
    /// The input does not match the stock End generation profile.
    #[error("unsupported End profile field {0}")]
    Profile(&'static str),
    /// The octave stacks could not be assembled.
    #[error(transparent)]
    Noise(#[from] NoiseError),
    /// Invalid simplex permutation bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The requested grid is invalid.
    #[error(transparent)]
    Grid(#[from] InvalidCellSize),
    /// X and Z are absolute chunk coordinates.
    #[error("chunk outside End bounds {0:?}")]
    Chunk([i32; 2]),
    /// Y is an absolute section coordinate.
    #[error("section outside End bounds {0}")]
    Section(i32),
}

/// Compact End-specific identifier. Persist the namespaced key from [`Biomes::name`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum BiomeId {
    /// Central area, including its void ring.
    End,
    /// High outer terrain.
    Highlands,
    /// Mid-level outer terrain.
    Midlands,
    /// Low island density and scattered small islands.
    Islands,
    /// Edges of larger outer islands.
    Barrens,
}

impl BiomeId {
    /// Dense local index within the five-entry End biome palette.
    #[must_use]
    pub const fn index(self) -> u16 {
        self as u16
    }
}

const PALETTE: [(BiomeId, &str); 5] = [
    (BiomeId::End, "minecraft:the_end"),
    (BiomeId::Highlands, "minecraft:end_highlands"),
    (BiomeId::Midlands, "minecraft:end_midlands"),
    (BiomeId::Islands, "minecraft:small_end_islands"),
    (BiomeId::Barrens, "minecraft:end_barrens"),
];

/// Seeded island sampler and block-resolution zoom.
#[derive(Debug)]
pub struct Biomes {
    islands: Simplex,
    zoom: BiomeZoom,
}

impl Biomes {
    /// Resolve the local ID to a persistent registry key.
    #[must_use]
    pub fn name(&self, id: BiomeId) -> Option<&'static str> {
        PALETTE.get(usize::from(id.index())).map(|entry| entry.1)
    }

    /// Resolve an End biome registry key to its local ID.
    #[must_use]
    pub fn id(&self, name: &str) -> Option<BiomeId> {
        PALETTE
            .iter()
            .find_map(|&(id, key)| (name == key).then_some(id))
    }
}

/// Immutable seed, registry, octave stacks and biome source.
#[derive(Debug)]
pub struct Terrain {
    seed: i64,
    min_y: i32,
    blocks: BlockRegistry,
    biomes: Biomes,
    air: StateId,
    stone: StateId,
    base: BlendedNoise,
    grid: Grid,
}

impl Terrain {
    /// Signed Java world seed.
    #[must_use]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Absolute Y coordinate of the first block layer.
    #[must_use]
    pub const fn min_y(&self) -> i32 {
        self.min_y
    }

    /// The same registry used to resolve the emitted states.
    #[must_use]
    pub fn blocks(&self) -> &BlockRegistry {
        &self.blocks
    }

    /// Local End biome table.
    #[must_use]
    pub fn biomes(&self) -> &Biomes {
        &self.biomes
    }

    /// Independent mutable scratch for a worker.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            source: self,
            cache: islands::Cache::new(),
        }
    }
}

/// Complete pre-decoration block and biome arrays in X, Z, Y order.
#[derive(Debug)]
pub struct Chunk {
    /// X and Z in chunks.
    pub position: [i32; 2],
    /// Block states indexed by `(y * 16 + z) * 16 + x` with local X and Z.
    pub blocks: Vec<StateId>,
    /// Zoomed biome IDs, including the entire air volume.
    pub biomes: Vec<BiomeId>,
    /// Post-processing flags. Fresh End terrain has no pending updates.
    pub updates: Vec<bool>,
}

/// Bounded worker-local cache for End noise and biome sampling.
#[derive(Debug)]
pub struct Worker<'a> {
    source: &'a Terrain,
    cache: islands::Cache,
}

impl Worker<'_> {
    pub(crate) fn seed(&self) -> i64 {
        self.source.seed
    }
    /// Generate a fresh End chunk before features, structures and lighting.
    ///
    /// # Errors
    ///
    /// Rejects chunks outside the world border.
    pub fn generate_terrain(&mut self, position: [i32; 2]) -> Result<Chunk, Error> {
        self.generate(position, None)
    }

    /// Include structure density contributions selected for this chunk.
    /// This does not place any structure blocks.
    ///
    /// # Errors
    ///
    /// Rejects chunks outside the world border.
    pub fn with_structures(
        &mut self,
        position: [i32; 2],
        influences: &Beardifier,
    ) -> Result<Chunk, Error> {
        self.generate(position, (!influences.is_empty()).then_some(influences))
    }

    fn generate(
        &mut self,
        position: [i32; 2],
        influences: Option<&Beardifier>,
    ) -> Result<Chunk, Error> {
        validate(position)?;
        let field = self.cache.field(&self.source.biomes.islands, position);
        let mut blocks = vec![self.source.air; VOLUME];
        self.source
            .densities(position, &field, influences, |i, value| {
                if value > 0.0 {
                    blocks[i] = self.source.stone;
                }
            });
        Ok(Chunk {
            position,
            blocks,
            biomes: field.zoom(self.source.biomes.zoom, position),
            updates: vec![false; VOLUME],
        })
    }

    /// Unzoomed 4³ biome grid for a section in X, Z, Y order.
    /// The End source selects one biome for the entire chunk.
    ///
    /// # Errors
    ///
    /// Rejects invalid horizontal coordinates and sections outside 0 to 15.
    pub fn noise_section(&mut self, [x, y, z]: [i32; 3]) -> Result<[BiomeId; 64], Error> {
        validate([x, z])?;
        if !(0..16).contains(&y) {
            return Err(Error::Section(y));
        }
        let field = self.cache.field(&self.source.biomes.islands, [x, z]);
        Ok([field.center(); 64])
    }
}

fn validate(position: [i32; 2]) -> Result<(), Error> {
    if position
        .into_iter()
        .any(|n| !(-1_874_999..=1_874_998).contains(&n))
    {
        return Err(Error::Chunk(position));
    }
    Ok(())
}
