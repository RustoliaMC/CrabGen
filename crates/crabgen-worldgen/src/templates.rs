//! Stock Java Edition structure templates in the verified data cache.
//!
//! [`Template`] keeps raw file order and all palette alternatives. Resolve a
//! block using `template.palettes()[alternative][block.palette_index]`. Apply
//! [`Transform::state`] once per distinct palette slot before placing blocks.
//! Choosing a palette, placement order, processors and spawning are separate
//! operations.

mod read;
mod state;
mod transform;

use crabgen_data::{
    DataPack,
    blocks::{self, BlockRegistry, StateId},
};
use crabgen_nbt::{Compound, Limits, decode_gzip};
pub use transform::{Bounds, Mirror, Rotation, Transform};

/// Template loading or transformation failed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The requested resource could not be found or verified.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// The supplied registry and verified data cache have different identities.
    #[error("template block registry does not match the verified data pack")]
    Registry,
    /// The compressed NBT failed validation or exceeded the reader limits.
    #[error(transparent)]
    Nbt(#[from] crabgen_nbt::Error),
    /// A block or its properties are unknown to the supplied registry.
    #[error(transparent)]
    Block(#[from] blocks::Error),
    /// The raw state number did not belong to this registry.
    #[error("unknown template state {0:?}")]
    State(StateId),
    /// The named field is missing or inconsistent with the template schema.
    #[error("invalid structure template field {0}")]
    Field(&'static str),
    /// Blocks must lie inside the template and have unique positions.
    #[error("duplicate or out-of-range template block {0:?}")]
    Position([i32; 3]),
    /// The block refers to an absent palette entry.
    #[error("template palette index {index} outside 0..{width}")]
    PaletteIndex {
        /// Supplied local index.
        index: i32,
        /// Number of entries in each palette.
        width: usize,
    },
    /// The result cannot be represented as a signed block position.
    #[error("structure transform overflows block coordinates")]
    Overflow,
}

/// A local block shared across all of a template's palettes.
#[derive(Debug, PartialEq)]
pub struct Block {
    /// Local integer X, Y and Z inside the template volume.
    pub position: [i32; 3],
    /// Slot in each alternative palette, independent of the block registry.
    pub palette_index: usize,
    /// Raw block entity data, including structure markers and jigsaw fields.
    pub nbt: Option<Compound>,
}

/// An entity in the template's local coordinate system.
#[derive(Debug, PartialEq)]
pub struct Entity {
    /// Position in blocks, retaining fractional offsets.
    pub position: [f64; 3],
    /// Integer anchor stored separately from the precise position.
    pub block_position: [i32; 3],
    /// Entity data before any placement-time changes.
    pub nbt: Compound,
}

/// A validated, unplaced structure in the supplied registry's state ID space.
#[derive(Debug)]
pub struct Template {
    size: [i32; 3],
    palettes: Vec<Vec<StateId>>,
    blocks: Vec<Block>,
    entities: Vec<Entity>,
}

impl Template {
    /// Load a cached resource such as `minecraft:igloo/top`. The namespace
    /// may be omitted. Supply the block registry from the same game version.
    ///
    /// # Errors
    ///
    /// Rejects mismatched registries, invalid paths and any error from [`Self::decode`].
    pub fn load(data: &DataPack, registry: &BlockRegistry, id: &str) -> Result<Self, Error> {
        if !registry.is_for(data) {
            return Err(Error::Registry);
        }
        let path = id.strip_prefix("minecraft:").unwrap_or(id);
        let bytes = data.bytes(&format!("data/minecraft/structure/{path}.nbt"))?;
        Self::decode(&bytes, registry, data.data_version())
    }

    /// Decode one gzip-compressed structure file for a given data version.
    /// Supply its matching block registry. Input and expanded
    /// bytes are each bounded by the NBT codec's 16 MiB default. Large stock
    /// structures use more tags than an ordinary chunk.
    ///
    /// # Errors
    ///
    /// Rejects a registry bound to another release, invalid NBT, other data versions, unknown states, invalid
    /// coordinates, inconsistent palettes and malformed entity records.
    pub fn decode(
        bytes: &[u8],
        registry: &BlockRegistry,
        data_version: i32,
    ) -> Result<Self, Error> {
        if registry
            .data_version()
            .is_some_and(|bound| bound != data_version)
        {
            return Err(Error::Registry);
        }
        let limits = Limits {
            max_tags: 1_048_576,
            ..Limits::default()
        };
        let document = decode_gzip(bytes, limits)?;
        read::template(document.root, registry, data_version)
    }

    /// Positive dimensions in X, Y, Z order before rotation.
    #[must_use]
    pub fn size(&self) -> [i32; 3] {
        self.size
    }

    /// At least one palette, each with the same number of state IDs.
    #[must_use]
    pub fn palettes(&self) -> &[Vec<StateId>] {
        &self.palettes
    }

    /// Unique local block records in file order. The volume may be sparse.
    #[must_use]
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// Entity records in file order.
    #[must_use]
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }
}
