//! Noise-based Overworld blocks and biomes before feature placement.
//!
//! This stage accepts structure density inputs and omits old terrain blending. The output
//! carries pending fluid updates, which are left for the game to process.

mod fill;
mod updates;

use crate::{
    aquifer::{self, Aquifer, Substance},
    beardifier::Beardifier,
    biomes::{self, BiomeId, BiomeSampler, Biomes},
    carvers::{self, Carvers, CarvingMask},
    density::Sampler,
    extensions::{self, Extensions},
    heightmaps::VOLUME,
    material::{self, Materials},
};
use crabgen_data::{
    DataPack,
    blocks::{self, BlockRegistry, StateId},
};
use std::cell::Cell;

const HEIGHT: usize = 384;
const AREA: usize = 256;

/// A failed stage must never be published as complete terrain.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The zoomed biome volume must cover exactly one full chunk.
    #[error("Expected {VOLUME} biome samples, got {0}")]
    BiomeCount(usize),
    /// An external sample is outside the loaded biome table.
    #[error("Unknown terrain biome ID {0}")]
    UnknownBiome(u16),
    /// The supplied inputs do not match the selected provider.
    #[error("Expected terrain inputs for Java {expected}, got {actual}")]
    Version {
        /// Required release.
        expected: &'static str,
        /// Actual release.
        actual: &'static str,
    },
    /// The stock block registry is unavailable.
    #[error(transparent)]
    Blocks(#[from] blocks::Error),
    /// The stock registry lacked a required default state.
    #[error("Missing terrain block {0}")]
    Missing(&'static str),
    /// Climate sampling failed or the chunk was out of bounds.
    #[error(transparent)]
    Biomes(#[from] biomes::Error),
    /// The terrain profile or rule tree is unsupported.
    #[error(transparent)]
    Material(#[from] material::Error),
    /// The local fluid picker could not resolve this block.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// An eroded badlands or frozen ocean rule failed.
    #[error(transparent)]
    Extensions(#[from] extensions::Error),
    /// A cave or canyon could not be generated.
    #[error(transparent)]
    Carvers(#[from] carvers::Error),
}

/// Immutable world inputs shared between workers.
#[derive(Debug)]
pub struct Terrain {
    version: &'static str,
    seed: i64,
    blocks: BlockRegistry,
    biomes: Biomes,
    materials: Materials,
    extensions: Extensions,
    carvers: Carvers,
    bedrock: StateId,
    dirt: StateId,
    eroded: BiomeId,
    frozen: BiomeId,
    deep_frozen: BiomeId,
    air: StateId,
    water: StateId,
    lava: StateId,
}

/// Pre-decoration states in section palette order, X fastest, Z next,
/// then absolute block Y from -64 through 319.
#[derive(Debug)]
pub struct Chunk {
    /// The X and Z chunk coordinates.
    pub position: [i32; 2],
    /// One registry state ID per block.
    pub blocks: Vec<StateId>,
    /// Biome IDs corresponding to the same indices as the block states.
    pub biomes: Vec<BiomeId>,
    /// Parallel flags requesting vanilla postprocessing on load.
    pub updates: Vec<bool>,
}

/// Bounded worker-local scratch. Reuse across multiple chunks.
#[derive(Debug)]
pub struct Worker<'a> {
    source: &'a Terrain,
    density: Sampler<'a>,
    biomes: BiomeSampler<'a>,
    scratch: Scratch,
}

#[derive(Debug)]
struct Scratch {
    cache: Vec<Cell<Option<f64>>>,
    columns: Vec<[Substance; HEIGHT]>,
    tops: [i32; AREA],
}

impl Terrain {
    /// Build the normal Overworld from a cache including reports.
    ///
    /// # Errors
    ///
    /// Returns an error when required registry or generation data is missing.
    pub fn overworld(data: &DataPack, seed: i64) -> Result<Self, Error> {
        Self::with_preset(data, seed, crate::density::NoisePreset::Normal)
    }

    /// Load an Overworld noise preset from a verified cache with reports.
    ///
    /// # Errors
    ///
    /// Fails on missing or incompatible terrain, biome or registry definitions.
    pub fn with_preset(
        data: &DataPack,
        seed: i64,
        preset: crate::density::NoisePreset,
    ) -> Result<Self, Error> {
        let blocks = BlockRegistry::load(data)?;
        let biomes = Biomes::with_preset(data, seed, preset)?;
        let materials = Materials::new(seed, &biomes, data, &blocks)?;
        let extensions = Extensions::new(seed, biomes.router(), data, &blocks)?;
        let biome = |name| biomes.id(name).ok_or(Error::Missing(name));
        let state = |name| blocks.default_state(name).ok_or(Error::Missing(name));
        Ok(Self {
            version: data.version(),
            seed,
            carvers: Carvers::new(seed, data)?,
            bedrock: state("bedrock")?,
            dirt: state("dirt")?,
            extensions,
            eroded: biome("minecraft:eroded_badlands")?,
            frozen: biome("minecraft:frozen_ocean")?,
            deep_frozen: biome("minecraft:deep_frozen_ocean")?,
            air: state("air")?,
            water: state("water")?,
            lava: state("lava")?,
            blocks,
            biomes,
            materials,
        })
    }

    /// Signed world seed for subsequent feature and structure placement.
    #[must_use]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Block registry used by every chunk in this world.
    #[must_use]
    pub fn blocks(&self) -> &BlockRegistry {
        &self.blocks
    }

    /// Seeded biome source and mapping for this world.
    #[must_use]
    pub fn biomes(&self) -> &Biomes {
        &self.biomes
    }

    /// Allocate reusable buffers and independent sampling state.
    #[must_use]
    pub fn worker(&self) -> Worker<'_> {
        Worker {
            source: self,
            density: self.biomes.router().volume_sampler(),
            biomes: self.biomes.sampler(),
            scratch: Scratch {
                cache: self.materials.cache(),
                columns: vec![[Substance::Air; HEIGHT]; AREA],
                tops: [-1; AREA],
            },
        }
    }
}

impl Worker<'_> {
    /// Generate the terrain pass with no carving mask or structures.
    /// Coordinates are in chunks. Does not read or write a world directory.
    ///
    /// # Errors
    ///
    /// Rejects chunks outside the Overworld or invalid generation data.
    pub fn uncarved(&mut self, position: [i32; 2]) -> Result<Chunk, Error> {
        self.generate(position, None, None)
    }

    /// Generate fresh terrain with cave and canyon carving, without structures,
    /// decorations or light. Coordinates are in chunks.
    ///
    /// # Errors
    ///
    /// Rejects out-of-range coordinates or invalid generation data.
    pub fn generate_terrain(&mut self, position: [i32; 2]) -> Result<Chunk, Error> {
        let mask = self.source.carvers.mask(position)?;
        self.generate(position, Some(&mask), None)
    }

    /// Generate carved terrain with the ordered influence of already selected
    /// pieces. The caller supplies only pieces relevant to this target chunk.
    /// This affects terrain shape and does not place the structure blocks.
    ///
    /// # Errors
    ///
    /// Rejects out-of-range coordinates or invalid generation data.
    pub fn with_structures(
        &mut self,
        position: [i32; 2],
        influences: &Beardifier,
    ) -> Result<Chunk, Error> {
        let mask = self.source.carvers.mask(position)?;
        self.generate(position, Some(&mask), Some(influences))
    }

    fn generate(
        &mut self,
        position: [i32; 2],
        mask: Option<&CarvingMask>,
        influences: Option<&Beardifier>,
    ) -> Result<Chunk, Error> {
        let biomes = self.sample_biomes(position)?;
        self.build(position, biomes, influences, mask, None)
    }

    fn sample_biomes(&mut self, [x, z]: [i32; 2]) -> Result<Vec<BiomeId>, Error> {
        let mut biomes = Vec::with_capacity(VOLUME);
        for y in -4..20 {
            biomes.extend(self.biomes.section([x, y, z])?);
        }
        Ok(biomes)
    }

    fn build(
        &mut self,
        position: [i32; 2],
        biomes: Vec<BiomeId>,
        influences: Option<&Beardifier>,
        mask: Option<&CarvingMask>,
        offsets: Option<&mut [Vec<u16>; 24]>,
    ) -> Result<Chunk, Error> {
        let mut chunk = Chunk {
            position,
            blocks: vec![self.source.air; VOLUME],
            updates: vec![false; VOLUME],
            biomes,
        };
        let adjusted = influences
            .filter(|input| !input.is_empty())
            .map(|input| self.source.biomes.router().volume_with_structures(input));
        let density = adjusted.as_ref().unwrap_or(&self.density);
        let mut fluids = Aquifer::new(self.source.seed, chunk.position, density)?;
        self.scratch.substances(&mut chunk, density, &mut fluids)?;
        if self.source.version == "26.3" {
            self.scratch
                .staged(self.source, density, &mut chunk, &mut fluids, mask, offsets)?;
        } else {
            self.scratch
                .fill(self.source, density, &mut chunk, &mut fluids, mask)?;
        }
        Ok(chunk)
    }
}

impl Scratch {
    fn substances(
        &mut self,
        chunk: &mut Chunk,
        density: &Sampler<'_>,
        fluids: &mut Aquifer<'_>,
    ) -> Result<(), Error> {
        for (index, column) in self.columns.iter_mut().enumerate() {
            let [x, z] = world_position(chunk.position, index);
            let mut top = -1;
            for (level, cell) in column.iter_mut().enumerate() {
                let at = [x, y_at(level), z];
                let (value, update) = fluids.sample(at, density.density(at))?;
                *cell = value;
                chunk.updates[level * AREA + index] = update;
                if value != Substance::Air {
                    top = at[1] + 64;
                }
            }
            self.tops[index] = top;
        }
        Ok(())
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Level is always a 0..384 column offset"
)]
fn y_at(level: usize) -> i32 {
    level as i32 - 64
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "Column offsets are in 0..16"
)]
fn world_position([x, z]: [i32; 2], index: usize) -> [i32; 2] {
    [x * 16 + (index % 16) as i32, z * 16 + (index / 16) as i32]
}
