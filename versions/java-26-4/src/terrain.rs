//! Java 26.4 terrain from a verified cache, before decoration.

use crate::{biomes::Biomes, density::NoisePreset};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::terrain;
pub use terrain::{Chunk, Error, Worker};

/// Seeded terrain with Java 26.4 registry and generation data.
#[derive(Debug)]
pub struct Terrain(terrain::Terrain);

impl Terrain {
    /// Load the normal Overworld.
    ///
    /// # Errors
    /// Rejects missing reports, invalid resources and other releases.
    pub fn overworld(data: &DataPack, seed: i64) -> Result<Self, Error> {
        Self::with_preset(data, seed, NoisePreset::Normal)
    }

    /// Prepare a specific noise preset for this seed.
    ///
    /// # Errors
    /// Rejects missing reports, invalid resources and other releases.
    pub fn with_preset(data: &DataPack, seed: i64, preset: NoisePreset) -> Result<Self, Error> {
        if data.version() != "26.4" {
            return Err(Error::Version {
                expected: "26.4",
                actual: data.version(),
            });
        }
        terrain::Terrain::with_preset(data, seed, preset).map(Self)
    }

    /// Hand the verified terrain binding to the in-memory stage runner.
    #[must_use]
    pub fn into_terrain(self) -> terrain::Terrain {
        self.0
    }

    /// Signed world seed.
    #[must_use]
    pub const fn seed(&self) -> i64 {
        self.0.seed()
    }

    /// Registry bound to the input cache.
    #[must_use]
    pub fn blocks(&self) -> &BlockRegistry {
        self.0.blocks()
    }

    /// Biome and climate resolver for the preset.
    #[must_use]
    pub fn biomes(&self) -> &Biomes {
        self.0.biomes()
    }

    /// Allocate reusable scratch space for one caller.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        self.0.worker()
    }
}
