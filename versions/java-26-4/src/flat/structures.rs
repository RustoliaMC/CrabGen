//! Generator-specific structure set policy.

use super::{Biomes, BlockRegistry, DataPack, Error, Flat, validate};
use crate::{jigsaw::Jigsaws, pieces::Generated, placement::Placements, stronghold};

/// Eligible default Superflat structure starts for a single world.
/// Build only when world-level structure generation is enabled.
#[derive(Debug)]
pub struct Structures<'a> {
    seed: i64,
    positions: Vec<[i32; 2]>,
    villages: Jigsaws<'a>,
}

impl<'a> Structures<'a> {
    /// Bind village templates and compute the fixed-biome stronghold ring.
    ///
    /// # Errors
    ///
    /// Fails for unsupported generator settings, missing structures or
    /// an invalid placement configuration.
    pub fn overworld(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        let plains = Flat::overworld(data, registry, biomes)?.biome();
        Ok(Self {
            seed,
            positions: stronghold::flat_positions(data, placements)?,
            villages: Jigsaws::flat(data, registry, seed, biomes, placements, plains)?,
        })
    }

    /// Accepted stronghold chunks in ring order, independent of the world seed.
    #[must_use]
    pub fn positions(&self) -> &[[i32; 2]] {
        &self.positions
    }

    /// Generate pre-placement starts for this owner in structure override order.
    /// Structures do not alter base terrain in the default Superflat preset.
    ///
    /// # Errors
    ///
    /// Fails for invalid chunk coordinates, layout or random draws.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        validate(chunk)?;
        let mut starts = Vec::new();
        if self.positions.contains(&chunk) {
            starts.push(stronghold::flat_start(self.seed, chunk)?);
        }
        starts.extend(self.villages.in_chunk(chunk)?);
        Ok(starts)
    }
}
