//! Stock Java Edition 26.4 structure templates in the verified data cache.
//!
//! [`Template`] keeps raw file order and all palette alternatives. Resolve a
//! block using `template.palettes()[alternative][block.palette_index]`. Apply
//! [`Transform::state`] once per distinct palette slot before placing blocks.
//! Choosing a palette, placement order, processors and spawning are separate
//! operations.

#[cfg(test)]
mod tests;

use crabgen_data::{
    DATA_VERSION, DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::templates;
pub use templates::{Block, Bounds, Entity, Error, Mirror, Rotation, Transform};

/// An unplaced structure verified against Java Edition 26.4.
#[derive(Debug)]
pub struct Template(templates::Template);

impl Template {
    /// Load a cached resource such as `minecraft:igloo/top`. The namespace
    /// may be omitted. Supply the block registry from the same game version.
    ///
    /// # Errors
    ///
    /// Rejects absent or invalid paths and any error from [`Self::decode`].
    pub fn load(data: &DataPack, registry: &BlockRegistry, id: &str) -> Result<Self, Error> {
        if data.version() != "26.4" || data.data_version() != DATA_VERSION {
            return Err(Error::Field("DataVersion"));
        }
        templates::Template::load(data, registry, id).map(Self)
    }

    /// Decode one gzip-compressed 26.4 structure file. Input and expanded
    /// bytes are each bounded by the NBT codec's 16 MiB default. Large stock
    /// structures use more tags than an ordinary chunk.
    ///
    /// # Errors
    ///
    /// Rejects invalid NBT, other data versions, unknown states, invalid
    /// coordinates, inconsistent palettes and malformed entity records.
    pub fn decode(bytes: &[u8], registry: &BlockRegistry) -> Result<Self, Error> {
        templates::Template::decode(bytes, registry, DATA_VERSION).map(Self)
    }

    /// Positive dimensions in X, Y, Z order before rotation.
    #[must_use]
    pub fn size(&self) -> [i32; 3] {
        self.0.size()
    }

    /// At least one palette, each with the same number of state IDs.
    #[must_use]
    pub fn palettes(&self) -> &[Vec<StateId>] {
        self.0.palettes()
    }

    /// Unique local block records in file order. The volume may be sparse.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        self.0.blocks()
    }

    /// Entity records in file order.
    #[must_use]
    pub fn entities(&self) -> &[Entity] {
        self.0.entities()
    }
}
