//! Ordered structure and placed feature slots for 26.4 Overworld decoration.
//!
//! This module only schedules work. A slot does not guarantee that a
//! structure intersects the target chunk or that a feature will place blocks.

mod modifiers;
mod order;

pub use modifiers::{HeightSource, Modifiers, PlacementContext};
pub(crate) use modifiers::{Nested, states};

#[cfg(test)]
mod tests;

use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

/// Vanilla decoration steps in seed ordinal order.
pub const STEPS: [&str; 11] = [
    "raw_generation",
    "lakes",
    "local_modifications",
    "underground_structures",
    "surface_structures",
    "strongholds",
    "underground_ores",
    "underground_decoration",
    "fluid_springs",
    "vegetal_decoration",
    "top_layer_modification",
];

/// A decoration table or query could not be resolved.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required resource was missing or invalid.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A definition was malformed or unsupported by the pinned profile.
    #[error("invalid 26.4 decoration field {0}")]
    Field(&'static str),
    /// The contributing biome is absent from the biome registry.
    #[error("unknown decoration biome {0}")]
    Biome(String),
    /// A biome names an unregistered placed feature.
    #[error("unknown placed feature {0}")]
    Feature(String),
    /// Biome feature sequences impose conflicting ordering constraints.
    #[error("cycle in placed feature order at {0}")]
    Cycle(String),
    /// A chunk origin lies outside the normal world's horizontal limits.
    #[error("invalid decoration chunk {0:?}")]
    Chunk([i32; 2]),
    /// One of the placed feature's modifiers is still unsupported.
    #[error("unsupported placement modifier {0} for {1}")]
    Unsupported(String, String),
    /// A placement query could not resolve a block biome.
    #[error("missing block biome at {0:?}")]
    MissingBiome([i32; 3]),
    /// A placement query could not resolve a column height.
    #[error("missing or invalid {0:?} height at {1:?}")]
    MissingHeight(HeightSource, [i32; 2]),
    /// An invalid random integer range was encountered.
    #[error(transparent)]
    Bound(#[from] crabgen_worldgen::random::InvalidBound),
    /// The block or heightmap tags could not be resolved.
    #[error(transparent)]
    BlockTags(#[from] crate::heightmaps::Error),
    /// A position required a block but the world view omitted it.
    #[error("no block state for placement at {0:?}")]
    MissingBlock([i32; 3]),
    /// A live block read supplied an ID absent from this registry.
    #[error("unknown placement block state {0:?}")]
    UnknownState(crabgen_data::blocks::StateId),
}

/// The two independently indexed parts of a decoration step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Visit all starts for the structure intersecting this chunk.
    Structure,
    /// Run the biome-checked placed feature.
    Feature,
}

/// A single seeded slot in the order used by the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry<'a> {
    /// Whether the ID identifies a structure or a placed feature.
    pub kind: Kind,
    /// Zero-based ordinal into [`STEPS`].
    pub step: u8,
    /// Full registry or feature-table index within this step and kind.
    pub index: u16,
    /// Namespaced registry identifier.
    pub id: &'a str,
    /// Signed seed assigned immediately before the call.
    pub seed: i64,
}

impl Entry<'_> {
    /// Start this slot's counted xoroshiro stream for isolated checks.
    /// Use one stream across all slots for [modifier traversal](Modifiers::visit)
    /// so the spare Gaussian from the previous slot survives reseeding.
    #[must_use]
    pub fn random(self) -> WorldgenRandom<Xoroshiro> {
        WorldgenRandom::new(Xoroshiro::new(self.seed))
    }
}

#[derive(Debug)]
struct Slot {
    kind: Kind,
    step: u8,
    index: u16,
    id: String,
    biomes: u64,
}

/// Compiled decoration order shared across all normal Overworld seeds.
#[derive(Debug)]
pub struct Decoration {
    masks: BTreeMap<String, u64>,
    slots: Vec<Slot>,
}

impl Decoration {
    /// Schedule a target chunk from the union of its 3 × 3 neighborhood's
    /// block biome palettes. Input order and duplicate names are immaterial.
    /// Registered biomes outside the Overworld are ignored.
    ///
    /// Supply absolute chunk X and Z and namespaced biome identifiers. The
    /// `structures` switch leaves all placed feature indices unchanged.
    ///
    /// # Errors
    ///
    /// Rejects an out-of-range chunk or an unregistered biome.
    pub fn plan<'a, 'b>(
        &'a self,
        seed: i64,
        chunk: [i32; 2],
        names: impl IntoIterator<Item = &'b str>,
        structures: bool,
    ) -> Result<Plan<'a>, Error> {
        if chunk.iter().any(|c| !(-1_875_000..1_875_000).contains(c)) {
            return Err(Error::Chunk(chunk));
        }
        let mut selected = 0;
        for name in names {
            selected |= self
                .masks
                .get(name)
                .ok_or_else(|| Error::Biome(name.to_owned()))?;
        }
        let [x, z] = chunk.map(|c| c * 16);
        let mut random = WorldgenRandom::new(Xoroshiro::new(seed));
        let decoration_seed = random.set_decoration_seed(seed, x, z);
        Ok(Plan {
            decoration_seed,
            slots: &self.slots,
            selected,
            structures,
        })
    }
}

/// A chunk's selection, borrowing the immutable catalog without allocating.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// Vanilla decoration seed for the chunk's minimum X and Z block.
    pub decoration_seed: i64,
    slots: &'a [Slot],
    selected: u64,
    structures: bool,
}

impl<'a> Plan<'a> {
    /// Visit each structure slot before the selected features of the same
    /// step. Filtering never renumbers a slot.
    pub fn entries(self) -> impl Iterator<Item = Entry<'a>> + 'a {
        self.slots.iter().filter_map(move |slot| {
            let include = match slot.kind {
                Kind::Structure => self.structures,
                Kind::Feature => self.selected & slot.biomes != 0,
            };
            include.then(|| Entry {
                kind: slot.kind,
                id: &slot.id,
                step: slot.step,
                index: slot.index,
                seed: self
                    .decoration_seed
                    .wrapping_add(i64::from(slot.index))
                    .wrapping_add(10_000 * i64::from(slot.step)),
            })
        })
    }
}
