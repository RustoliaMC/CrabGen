//! Pre-placement piece layout for the eight [`crate::starts::SUPPORTED_SETS`].
//!
//! [`Pieces::generate`] consumes an accepted generation point. Collect all
//! neighboring starts before calling [`structures`] to build the target chunk's
//! structure NBT. No block placement or piece postprocessing occurs here.

mod layout;
mod references;
mod ruins;
#[cfg(test)]
mod tests;

use crate::{
    starts::Start,
    templates::{self, Bounds, Rotation, Template, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag, TagType};
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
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
        let mut sizes = BTreeMap::new();
        for path in data.paths() {
            let Some(id) = path
                .strip_prefix("data/minecraft/structure/")
                .and_then(|p| p.strip_suffix(".nbt"))
            else {
                continue;
            };
            if !["igloo/", "shipwreck/", "underwater_ruin/"]
                .iter()
                .any(|prefix| id.starts_with(prefix))
            {
                continue;
            }
            let size = Template::load(data, registry, id)?.size();
            // Larger ships need a separate early terrain adjustment. No
            // stock 26.4 ship exceeds this X or Y threshold.
            if id.starts_with("shipwreck/") && (size[0] > 32 || size[1] > 32) {
                return Err(Error::Config(id.into()));
            }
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
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
        let mut layout = Layout {
            source: self,
            random,
            origin: [x - 8, 90, z - 8],
            children: Vec::new(),
            bounds: None,
        };
        match start.structure.as_str() {
            "minecraft:buried_treasure" => layout.treasure(),
            "minecraft:desert_pyramid" => layout.desert()?,
            "minecraft:jungle_pyramid" => layout.jungle()?,
            "minecraft:swamp_hut" => layout.hut()?,
            "minecraft:monument" => layout.monument()?,
            "minecraft:igloo" => layout.igloo()?,
            "minecraft:shipwreck" => layout.ship(false)?,
            "minecraft:shipwreck_beached" => layout.ship(true)?,
            "minecraft:ocean_ruin_cold" => layout.ruins(&self.cold)?,
            "minecraft:ocean_ruin_warm" => layout.ruins(&self.warm)?,
            _ => return Err(Error::Unsupported(start.structure.clone())),
        }
        let bounds = layout
            .bounds
            .ok_or_else(|| Error::Config(start.structure.clone()))?;
        Ok(Generated::new(
            chunk,
            start.structure.clone(),
            bounds,
            layout.children,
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

struct Layout<'a> {
    source: &'a Pieces,
    random: WorldgenRandom<LegacyRandom>,
    origin: [i32; 3],
    children: Vec<Compound>,
    bounds: Option<Bounds>,
}

impl Layout<'_> {
    fn rotation(&mut self) -> Result<Rotation, Error> {
        Ok(match self.random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        })
    }

    fn add(&mut self, piece: &str, orientation: i32, bounds: Bounds, mut fields: Compound) {
        self.bounds = Some(self.bounds.map_or(bounds, |old| Bounds {
            min: std::array::from_fn(|i| old.min[i].min(bounds.min[i])),
            max: std::array::from_fn(|i| old.max[i].max(bounds.max[i])),
        }));
        fields.extend([
            ("id".into(), Tag::String(format!("minecraft:{piece}"))),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(orientation)),
            (
                "BB".into(),
                Tag::IntArray([bounds.min, bounds.max].concat()),
            ),
        ]);
        self.children.push(fields);
    }

    fn template(
        &mut self,
        piece: &str,
        id: &str,
        transform: Transform,
        mut fields: Compound,
    ) -> Result<(), Error> {
        let size = self
            .source
            .sizes
            .get(id)
            .ok_or_else(|| Error::Config(id.into()))?;
        let bounds = transform.bounds(*size)?;
        let [x, y, z] = transform.origin;
        let rotation = match transform.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        fields.extend([
            ("TPX".into(), Tag::Int(x)),
            ("TPY".into(), Tag::Int(y)),
            ("TPZ".into(), Tag::Int(z)),
            ("Template".into(), Tag::String(format!("minecraft:{id}"))),
            ("Rot".into(), Tag::String(rotation.to_owned())),
        ]);
        self.add(piece, 2, bounds, fields);
        Ok(())
    }
}
