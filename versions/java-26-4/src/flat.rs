//! Default Java Edition 26.4 Superflat Overworld.
//!
//! The `minecraft:flat` world preset has fixed plains terrain. Its structure
//! policy differs from the similarly named `classic_flat` layer preset.
//! Skip carvers, density adjustments, biome features and initial population.

mod metadata;
mod structures;
#[cfg(test)]
mod tests;

use crate::{
    biomes::{BiomeId, Biomes},
    heightmaps::VOLUME,
    terrain::Chunk,
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
pub use metadata::{generator, matches_generator};
pub use structures::Structures;

/// First free Y of unmodified flat terrain. Also the default spawn height.
pub const SURFACE: i32 = -60;
/// Sea level reported by the flat chunk generator.
pub const SEA_LEVEL: i32 = -63;
/// The generator's lower reference height for structure placement.
/// The Overworld dimension itself still starts at Y −64.
pub const GENERATOR_MIN_Y: i32 = 0;
/// The fixed biome used for both quart and block queries.
pub const BIOME: &str = "minecraft:plains";
/// The only enabled structure sets, in the generator's recorded order.
pub const STRUCTURE_SETS: [&str; 2] = ["minecraft:strongholds", "minecraft:villages"];

const BEDROCK: &str = "minecraft:bedrock";
const DIRT: &str = "minecraft:dirt";
const GRASS: &str = "minecraft:grass_block";
const LAYERS: [(&str, i32); 3] = [(BEDROCK, 1), (DIRT, 2), (GRASS, 1)];

/// Invalid or unavailable default Superflat inputs.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The pinned cache could not supply a preset.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The preset contains settings outside the default profile.
    #[error("unsupported Java 26.4 Superflat settings")]
    Settings,
    /// A required block or biome could not be resolved.
    #[error("missing Superflat registry entry {0}")]
    Missing(&'static str),
    /// Absolute chunk coordinates outside the Overworld.
    #[error("Superflat chunk outside the Overworld {0:?}")]
    Chunk([i32; 2]),
    /// Stronghold eligibility or layout failed.
    #[error(transparent)]
    Stronghold(#[from] crate::stronghold::Error),
    /// Village placement or layout failed.
    #[error(transparent)]
    Village(#[from] crate::jigsaw::Error),
}

/// Pre-resolved default terrain, reusable across chunk workers.
#[derive(Clone, Copy, Debug)]
pub struct Flat {
    layers: [StateId; 4],
    air: StateId,
    plains: BiomeId,
}

impl Flat {
    /// Validate the stock preset and bind the supplied registry identifiers.
    /// Only the plains ID is used from the normal Overworld biome table.
    ///
    /// # Errors
    ///
    /// Returns an error for a missing registry entry or a different preset.
    pub fn overworld(
        data: &DataPack,
        blocks: &BlockRegistry,
        biomes: &Biomes,
    ) -> Result<Self, Error> {
        metadata::check_preset(data)?;
        let block = |id| blocks.default_state(id).ok_or(Error::Missing(id));
        let dirt = block(DIRT)?;
        Ok(Self {
            layers: [block(BEDROCK)?, dirt, dirt, block(GRASS)?],
            air: block("minecraft:air")?,
            plains: biomes.id(BIOME).ok_or(Error::Missing(BIOME))?,
        })
    }

    /// The constant biome identifier for all block and quart coordinates.
    #[must_use]
    pub const fn biome(&self) -> BiomeId {
        self.plains
    }

    /// State in the pre-structure column at absolute block Y.
    /// Returns `None` outside the dimension's build height.
    #[must_use]
    pub fn block(&self, y: i32) -> Option<StateId> {
        match y {
            -64..=-61 => self.layers.get(usize::try_from(y + 64).ok()?).copied(),
            -60..=319 => Some(self.air),
            _ => None,
        }
    }

    /// Produce a complete pre-decoration chunk without noise sampling.
    /// The registry indices and array order match [`crate::terrain::Chunk`].
    ///
    /// # Errors
    ///
    /// Returns an error for absolute chunk coordinates outside the Overworld.
    pub fn generate_terrain(&self, position: [i32; 2]) -> Result<Chunk, Error> {
        validate(position)?;
        let mut blocks = vec![self.air; VOLUME];
        for (plane, state) in blocks.as_chunks_mut::<256>().0.iter_mut().zip(self.layers) {
            plane.fill(state);
        }
        Ok(Chunk {
            position,
            blocks,
            biomes: vec![self.plains; VOLUME],
            updates: vec![false; VOLUME],
        })
    }
}

fn validate(position: [i32; 2]) -> Result<(), Error> {
    if position
        .into_iter()
        .all(|v| (-1_875_000..1_875_000).contains(&v))
    {
        Ok(())
    } else {
        Err(Error::Chunk(position))
    }
}
