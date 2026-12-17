//! Pre-placement geometry for single scattered buildings, treasure,
//! igloo stacks and shipwrecks. Providers supply eligible owner chunks.

mod layout;

use crate::{
    random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom},
    templates::{self, Bounds, Rotation, Template, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use std::collections::BTreeMap;

/// Invalid geometry or draw for a supported scattered structure.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The selected owner lies outside the normal Overworld.
    #[error("scattered structure owner outside world {0:?}")]
    Chunk([i32; 2]),
    /// A required template or geometry was unavailable.
    #[error("invalid scattered structure data {0}")]
    Config(String),
    /// Unsupported or invalid template.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// A random draw requested an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Index the dimensions of the active release's igloo and ship templates.
///
/// # Errors
/// Returns an error for incompatible palettes, malformed templates or
/// shipwreck dimensions requiring an additional terrain adjustment.
pub fn sizes(
    data: &DataPack,
    registry: &BlockRegistry,
) -> Result<BTreeMap<String, [i32; 3]>, Error> {
    let mut sizes = BTreeMap::new();
    for path in data.paths() {
        let Some(id) = path
            .strip_prefix("data/minecraft/structure/")
            .and_then(|p| p.strip_suffix(".nbt"))
        else {
            continue;
        };
        if !["igloo/", "shipwreck/"]
            .iter()
            .any(|prefix| id.starts_with(prefix))
        {
            continue;
        }
        let size = Template::load(data, registry, id)?.size();
        // Larger ships need a separate early terrain adjustment. No
        // supported ship exceeds this X or Y threshold.
        if id.starts_with("shipwreck/") && (size[0] > 32 || size[1] > 32) {
            return Err(Error::Config(id.into()));
        }
        sizes.insert(id.to_owned(), size);
    }

    Ok(sizes)
}

/// A supported pre-placement geometry rule.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Kind {
    /// `minecraft:buried_treasure`.
    Treasure,
    /// `minecraft:desert_pyramid`.
    Desert,
    /// `minecraft:igloo`.
    Igloo,
    /// `minecraft:jungle_pyramid`.
    Jungle,
    /// `minecraft:swamp_hut`.
    Hut,
    /// `minecraft:shipwreck`.
    Ship,
    /// `minecraft:shipwreck_beached`.
    Beached,
}

impl Kind {
    /// Resolve a namespaced stock structure ID.
    #[must_use]
    pub fn from_id(name: &str) -> Option<Self> {
        Some(match name {
            "minecraft:buried_treasure" => Self::Treasure,
            "minecraft:desert_pyramid" => Self::Desert,
            "minecraft:igloo" => Self::Igloo,
            "minecraft:jungle_pyramid" => Self::Jungle,
            "minecraft:swamp_hut" => Self::Hut,
            "minecraft:shipwreck" => Self::Ship,
            "minecraft:shipwreck_beached" => Self::Beached,
            _ => return None,
        })
    }

    /// Structure name used in owner tags.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Treasure => "minecraft:buried_treasure",
            Self::Desert => "minecraft:desert_pyramid",
            Self::Igloo => "minecraft:igloo",
            Self::Jungle => "minecraft:jungle_pyramid",
            Self::Hut => "minecraft:swamp_hut",
            Self::Ship => "minecraft:shipwreck",
            Self::Beached => "minecraft:shipwreck_beached",
        }
    }

    /// Generate all children from a fresh large-feature stream.
    ///
    /// # Errors
    /// Rejects out-of-range coordinates, unavailable templates and
    /// invalid geometry or random draws.
    pub fn generate(
        self,
        seed: i64,
        chunk: [i32; 2],
        sizes: &BTreeMap<String, [i32; 3]>,
    ) -> Result<Start, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(Error::Chunk(chunk));
        }
        let [x, z] = chunk;
        let mut random = WorldgenRandom::new(LegacyRandom::new(0));
        random.set_large_feature_seed(seed, x, z);
        let mut layout = Layout {
            sizes,
            random,
            origin: [x * 16, 90, z * 16],
            children: Vec::new(),
            bounds: None,
        };
        match self {
            Self::Treasure => layout.treasure(),
            Self::Desert => layout.desert()?,
            Self::Igloo => layout.igloo()?,
            Self::Jungle => layout.jungle()?,
            Self::Hut => layout.hut()?,
            Self::Ship => layout.ship(false)?,
            Self::Beached => layout.ship(true)?,
        }
        Ok(Start {
            kind: self,
            bounds: layout
                .bounds
                .ok_or_else(|| Error::Config(self.id().into()))?,
            children: layout.children,
        })
    }
}

/// The reference geometry and pre-placement piece list for one start.
#[derive(Debug)]
pub struct Start {
    kind: Kind,
    bounds: Bounds,
    children: Vec<Compound>,
}

impl Start {
    /// Winning variant's namespaced structure ID.
    #[must_use]
    pub fn id(&self) -> &'static str {
        self.kind.id()
    }

    /// Inclusive union of the children before placement.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Child tags in creation order.
    #[must_use]
    pub fn children(&self) -> &[Compound] {
        &self.children
    }

    /// Transfer ownership of the ordered child tags.
    #[must_use]
    pub fn into_children(self) -> Vec<Compound> {
        self.children
    }
}

struct Layout<'a> {
    sizes: &'a BTreeMap<String, [i32; 3]>,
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
        let size = self.sizes.get(id).ok_or_else(|| Error::Config(id.into()))?;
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

/// Reject a pyramid if any full-dimension corner lies below sea level.
/// Invalid chunks or unsupported dimensions cannot start a pyramid.
///
/// # Errors
/// Propagates the first failed base surface lookup.
pub fn high_enough<E>(
    [cx, cz]: [i32; 2],
    width: i32,
    depth: i32,
    mut surface: impl FnMut([i32; 2]) -> Result<i32, E>,
) -> Result<bool, E> {
    if [cx, cz]
        .into_iter()
        .any(|n| !(-1_875_000..1_875_000).contains(&n))
        || !matches!((width, depth), (12, 15) | (21, 21))
    {
        return Ok(false);
    }
    for dx in [0, width] {
        for dz in [0, depth] {
            if surface([cx * 16 + dx, cz * 16 + dz])? < 63 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
