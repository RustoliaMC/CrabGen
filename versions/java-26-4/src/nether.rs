//! Pre-decoration Java 26.4 Nether terrain, cave masks and zoomed biomes.
//!
//! The stock dimension has sixteen sections of biome data but only eight
//! sections of active density and surface generation.
//!
//! ```no_run
//! use crabgen_data::DataPack;
//! use crabgen_java_26_4::nether::Terrain;
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let terrain = Terrain::new(&data, 12345)?;
//! let chunk = terrain.worker().generate_terrain([-1, 0])?;
//! assert_eq!(chunk.blocks.len(), 65_536);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod climate;
mod profile;
mod surface;
#[cfg(test)]
mod tests;
mod volume;

use crate::{
    beardifier::Beardifier,
    carvers::{self, Carvers},
};
pub use climate::{BiomeId, Biomes};
use crabgen_data::blocks::{self, BlockRegistry, StateId};
use crabgen_worldgen::{
    noise::{BlendedNoise, NoiseError},
    upscale::{Grid, InvalidCellSize},
};

/// Lowest block layer.
pub const MIN_Y: i32 = 0;
/// Height of a complete Nether chunk including the air above the roof.
pub const HEIGHT: usize = 256;
/// Number of blocks and zoomed biomes in a full chunk.
pub const VOLUME: usize = HEIGHT * 256;
const NOISE_HEIGHT: usize = 128;
const SEA_LEVEL: i32 = 32;

/// The profile, coordinates or sampler could not be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A resource could not be read from the verified cache.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The state registry could not be loaded.
    #[error(transparent)]
    Blocks(#[from] blocks::Error),
    /// Missing or unsupported input to the stock Nether profile.
    #[error("unsupported Nether profile field {0}")]
    Profile(&'static str),
    /// Invalid noise parameters.
    #[error(transparent)]
    Noise(#[from] NoiseError),
    /// Invalid climate parameters.
    #[error(transparent)]
    Climate(#[from] crabgen_worldgen::climate::Error),
    /// Invalid density lattice.
    #[error(transparent)]
    Grid(#[from] InvalidCellSize),
    /// The cave settings or mask could not be prepared.
    #[error(transparent)]
    Carvers(#[from] carvers::Error),
    /// An incomplete rule tree failed to resolve a solid block.
    #[error("no Nether material at {0:?}")]
    Material([i32; 3]),
    /// Invalid X and Z in chunks.
    #[error("chunk outside Nether bounds {0:?}")]
    Chunk([i32; 2]),
    /// Invalid section Y.
    #[error("section outside Nether bounds {0}")]
    Section(i32),
}

/// Seeded, immutable Nether profile shared by independent workers.
#[derive(Debug)]
pub struct Terrain {
    seed: i64,
    min_y: i32,
    air: StateId,
    lava: StateId,
    bedrock: StateId,
    solid: StateId,
    blocks: BlockRegistry,
    biomes: Biomes,
    base: BlendedNoise,
    grid: Grid,
    materials: surface::Materials,
    carvers: Carvers,
}

impl Terrain {
    /// Signed Java world seed.
    #[must_use]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Lowest block Y of this profile.
    #[must_use]
    pub const fn min_y(&self) -> i32 {
        self.min_y
    }

    /// State registry used for all generated blocks.
    #[must_use]
    pub fn blocks(&self) -> &BlockRegistry {
        &self.blocks
    }

    /// Biome names and their local identifiers.
    #[must_use]
    pub fn biomes(&self) -> &Biomes {
        &self.biomes
    }

    /// Start an independent worker, reusing scratch memory across chunks.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            source: self,
            cache: climate::Cache::new(),
            density: vec![0.0; NOISE_HEIGHT * 256],
        }
    }
}

/// Full Nether chunk before structure block placement, features and lighting.
#[derive(Debug)]
pub struct Chunk {
    /// Absolute X and Z in chunks.
    pub position: [i32; 2],
    /// State IDs in local X, Z, Y order with X varying fastest.
    pub blocks: Vec<StateId>,
    /// Block-resolution biomes in the same order as the blocks.
    pub biomes: Vec<BiomeId>,
    /// Post-processing flags in the same order as the blocks.
    pub updates: Vec<bool>,
}

/// Bounded biome cache and density scratch owned by one worker.
#[derive(Debug)]
pub struct Worker<'a> {
    source: &'a Terrain,
    cache: climate::Cache,
    density: Vec<f32>,
}

impl Worker<'_> {
    /// Generate fresh terrain with the default cave mask and no structure density.
    ///
    /// # Errors
    ///
    /// Rejects invalid chunk coordinates or a failed cave or material lookup.
    pub fn generate_terrain(&mut self, position: [i32; 2]) -> Result<Chunk, Error> {
        self.generate(position, None)
    }

    /// Include the supplied density influences. This does not place structures.
    ///
    /// # Errors
    ///
    /// Rejects invalid chunk coordinates or a failed cave or material lookup.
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
        let mask = self.source.carvers.mask(position)?;
        self.source
            .densities(position, influences, &mut self.density);
        let mut chunk = Chunk {
            position,
            blocks: vec![self.source.air; VOLUME],
            biomes: self.cache.zoom(&self.source.biomes, position),
            updates: vec![false; VOLUME],
        };
        self.source.fill(&mut chunk, &self.density, &mask)?;
        Ok(chunk)
    }

    /// Unzoomed biome grid for an absolute section in X, Z, Y order.
    ///
    /// # Errors
    ///
    /// Rejects invalid horizontal coordinates or section Y outside 0 through 15.
    pub fn noise_section(&mut self, [x, y, z]: [i32; 3]) -> Result<[BiomeId; 64], Error> {
        validate([x, z])?;
        if !(0..16).contains(&y) {
            return Err(Error::Section(y));
        }
        Ok(self.cache.section(&self.source.biomes, [x, y, z]))
    }
}

fn validate(position: [i32; 2]) -> Result<(), Error> {
    if position
        .into_iter()
        .any(|v| !(-1_874_999..=1_874_998).contains(&v))
    {
        return Err(Error::Chunk(position));
    }
    Ok(())
}
