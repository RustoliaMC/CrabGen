//! Pre-placement piece layout for the eight [`crate::starts::SUPPORTED_SETS`].
//!
//! [`Pieces::generate`] consumes an accepted generation point. Collect all
//! neighboring starts before calling [`structures`] to build the target chunk's
//! structure NBT. No block placement or piece postprocessing occurs here.

mod references;
mod ruins;
#[cfg(test)]
mod tests;

use crate::{
    starts::Start,
    templates::{self, Bounds, Template},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::{
    monument,
    random::{InvalidBound, LegacyRandom, WorldgenRandom},
    scattered,
};
pub(crate) use references::linked;
pub use references::structures;
use ruins::Ruin;
use std::collections::BTreeMap;

/// Failure to resolve a piece layout or assemble chunk structure data.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required registry entry was missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A template was malformed or a transform failed.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A random draw had an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A sampled cluster index could not be represented.
    #[error("invalid ocean ruin cluster index")]
    Index(#[from] std::num::TryFromIntError),
    /// The start names an unsupported structure.
    #[error("unsupported structure {0}")]
    Unsupported(String),
    /// The pinned cache has an invalid field or lacks a required template.
    #[error("invalid structure piece input {0}")]
    Config(String),
    /// A generation point is outside the world or is not a chunk center.
    #[error("invalid generation point {0:?}")]
    Point([i32; 3]),
    /// The target chunk is outside the normal Overworld.
    #[error("invalid structure reference target {0:?}")]
    Chunk([i32; 2]),
    /// A target chunk has more than one start for the same structure.
    #[error("duplicate start {0}")]
    Duplicate(String),
}

impl From<scattered::Error> for Error {
    fn from(value: scattered::Error) -> Self {
        match value {
            scattered::Error::Template(e) => Self::Template(e),
            scattered::Error::Config(id) => Self::Config(id),
            scattered::Error::Random(e) => Self::Random(e),
            scattered::Error::Chunk(at) => Self::Chunk(at),
        }
    }
}

/// Reusable size index and seeded piece settings. Full template blocks are
/// released immediately after validating each resource.
#[derive(Debug)]
pub struct Pieces {
    seed: i64,
    sizes: BTreeMap<String, [i32; 3]>,
    cold: Ruin,
    warm: Ruin,
}

impl Pieces {
    /// Prepare geometry from the local 26.4 cache and its block registry.
    ///
    /// # Errors
    ///
    /// Returns errors for invalid templates or ocean ruin parameters.
    pub fn overworld(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        if data.version() != "26.4" || data.data_version() != crabgen_data::DATA_VERSION {
            return Err(Error::Config("DataVersion".into()));
        }
        let mut sizes = scattered::sizes(data, registry)?;
        for path in data.paths() {
            let Some(id) = path
                .strip_prefix("data/minecraft/structure/")
                .and_then(|p| p.strip_suffix(".nbt"))
            else {
                continue;
            };
            if !id.starts_with("underwater_ruin/") {
                continue;
            }
            let size = Template::load(data, registry, id)?.size();
            sizes.insert(id.to_owned(), size);
        }
        Ok(Self {
            seed,
            sizes,
            cold: Ruin::load(data, "cold")?,
            warm: Ruin::load(data, "warm")?,
        })
    }

    /// Generate ordered children for an accepted start from [`crate::starts`].
    /// Each call draws from its own large-feature stream. The generation
    /// point's Y was used for biome eligibility and is not the piece height.
    ///
    /// # Errors
    ///
    /// Rejects unsupported structures, non-center or out-of-world positions,
    /// unavailable templates and invalid geometry or draws.
    pub fn generate(&self, start: &Start) -> Result<Generated, Error> {
        let [x, _, z] = start.position;
        if [x, z]
            .into_iter()
            .any(|v| !(-30_000_000..30_000_000).contains(&v) || v.rem_euclid(16) != 8)
        {
            return Err(Error::Point(start.position));
        }
        let chunk = [x >> 4, z >> 4];
        let fresh = || {
            let mut random = WorldgenRandom::new(LegacyRandom::new(0));
            random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
            random
        };
        let (bounds, children) = match start.structure.as_str() {
            "minecraft:monument" => {
                let building = monument::Site::new(chunk)
                    .ok_or(Error::Chunk(chunk))?
                    .building(&mut fresh())?;
                (building.bounds(), vec![building.child()])
            }
            "minecraft:ocean_ruin_cold" | "minecraft:ocean_ruin_warm" => {
                let rule = if start.structure == "minecraft:ocean_ruin_cold" {
                    &self.cold
                } else {
                    &self.warm
                };
                let layout =
                    rule.generate(&mut fresh(), chunk, |id| self.sizes.get(id).copied())?;
                (layout.bounds(), layout.children())
            }
            id => {
                let kind =
                    scattered::Kind::from_id(id).ok_or_else(|| Error::Unsupported(id.into()))?;
                let layout = kind.generate(self.seed, chunk, &self.sizes)?;
                (layout.bounds(), layout.into_children())
            }
        };
        Ok(Generated::new(
            chunk,
            start.structure.clone(),
            bounds,
            children,
        ))
    }
}

/// The start and complete ordered child list before terrain placement.
#[derive(Debug, Clone, PartialEq)]
pub struct Generated {
    chunk: [i32; 2],
    structure: String,
    bounds: Bounds,
    children: Vec<Compound>,
}

impl Generated {
    pub(crate) fn new(
        chunk: [i32; 2],
        structure: String,
        bounds: Bounds,
        children: Vec<Compound>,
    ) -> Self {
        Self {
            chunk,
            structure,
            bounds,
            children,
        }
    }

    /// Chunk owning this start, in X, Z order.
    #[must_use]
    pub fn chunk(&self) -> [i32; 2] {
        self.chunk
    }

    /// Namespaced structure identifier.
    #[must_use]
    pub fn structure(&self) -> &str {
        &self.structure
    }

    /// Inclusive union of child boxes used by structure references.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Ordered piece tags as they appear in `Children`.
    #[must_use]
    pub fn children(&self) -> &[Compound] {
        &self.children
    }

    /// Build one 26.4 start compound, keyed externally by [`Self::structure`].
    /// New, unexplored starts have a reference counter of zero.
    #[must_use]
    pub fn tag(&self) -> Compound {
        let children = self.children.iter().cloned().map(Tag::Compound).collect();
        Compound::from([
            ("ChunkX".into(), Tag::Int(self.chunk[0])),
            ("ChunkZ".into(), Tag::Int(self.chunk[1])),
            ("references".into(), Tag::Int(0)),
            ("Children".into(), Tag::List(TagType::Compound, children)),
        ])
    }
}
