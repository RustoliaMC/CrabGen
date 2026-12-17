//! Woodland mansion start selection and pre-placement piece geometry for
//! the normal Overworld after grid selection.

mod exterior;
mod grid;
mod interior;
mod rooms;
#[cfg(test)]
mod tests;

use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use crate::{
    aquifer,
    biomes::{BiomeId, Biomes},
    starts,
    templates::{self, Bounds, Mirror, Rotation, Template, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use grid::{Cell, Floor};
use std::collections::{BTreeMap, BTreeSet};

/// Namespaced woodland mansion structure set.
pub const SET: &str = "minecraft:woodland_mansions";
/// Namespaced structure ID stored on accepted owners.
pub const ID: &str = "minecraft:mansion";

/// An invalid descriptor, placement or mansion layout.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A required data entry could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A transformed template or its data was invalid.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// The biome tag could not be resolved.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// A required base height could not be sampled.
    #[error(transparent)]
    Height(#[from] aquifer::Error),
    /// A random draw requested an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A stock field or planned room was invalid.
    #[error("invalid mansion field {0}")]
    Field(&'static str),
    /// A required mansion template is missing.
    #[error("missing mansion template {0}")]
    Missing(String),
}

type Random = WorldgenRandom<LegacyRandom>;
type Pos = [i32; 3];

/// Mansion dimensions and start rules for a seeded world.
#[derive(Debug)]
pub struct Mansions<'a> {
    seed: i64,
    biomes: &'a Biomes,
    allowed: BTreeSet<BiomeId>,
    sizes: BTreeMap<String, Pos>,
}

impl<'a> Mansions<'a> {
    /// Prepare the stock biome filter and a compact template size index.
    ///
    /// # Errors
    ///
    /// Rejects missing or invalid descriptors, biome names and templates.
    pub fn new(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
    ) -> Result<Self, Error> {
        let rule = data.worldgen("structure", ID)?;
        if rule["type"] != "minecraft:woodland_mansion" || rule.get("terrain_adaptation").is_some()
        {
            return Err(Error::Field("mansion"));
        }
        let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
        let allowed = starts::biomes(data, tag)?
            .iter()
            .map(|name| biomes.id(name).ok_or(Error::Field("biomes")))
            .collect::<Result<_, _>>()?;
        let mut sizes = BTreeMap::new();
        for path in data.paths() {
            let Some(name) = path
                .strip_prefix("data/minecraft/structure/woodland_mansion/")
                .and_then(|p| p.strip_suffix(".nbt"))
            else {
                continue;
            };
            let id = format!("minecraft:woodland_mansion/{name}");
            sizes.insert(name.into(), Template::load(data, registry, &id)?.size());
        }
        Ok(Self {
            seed,
            biomes,
            allowed,
            sizes,
        })
    }

    /// Select the start at an absolute X, Z chunk position and generate its
    /// ordered children before block placement, foundations and marker processing.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-range chunks, terrain queries, invalid
    /// template transformations or inconsistent room layouts.
    pub fn at_candidate(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        if chunk
            .into_iter()
            .any(|n| !(-1_875_000..1_875_000).contains(&n))
        {
            return Err(Error::Field("chunk"));
        }
        let [x, z] = chunk.map(|c| c * 16 + 7);
        let mut cursor = self.biomes.noise_cursor();
        let mut allowed = |y: i32| {
            self.allowed
                .contains(&cursor([x - 3, y.div_euclid(4) * 4, z - 3]))
        };
        if !(-16..80).any(|q| allowed(q * 4)) {
            return Ok(None);
        }
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
        let turn = random.next_int_bound(4)?;
        let [dx, _, dz] = rotate([5, 0, 5], turn);
        let mut y = 319;
        for at in [[x, z], [x, z + dz], [x + dx, z], [x + dx, z + dz]] {
            y = y.min(starts::base_heights(self.seed, self.biomes, at)?.surface);
        }
        if y < 60 || !allowed(y) {
            return Ok(None);
        }
        let floors = Floor::build(&mut random)?;
        let mut layout = Layout {
            sizes: &self.sizes,
            random,
            origin: [x, y, z],
            turn,
            bounds: None,
            children: Vec::new(),
        };
        layout.exterior(&floors)?;
        for (level, floor) in floors.iter().enumerate() {
            layout.interior(level, floor)?;
        }
        let area = layout.bounds.ok_or(Error::Field("pieces"))?;
        Ok(Some(Start {
            bounds: area,
            children: layout.children,
        }))
    }
}

/// An accepted woodland mansion before placement or foundation work.
#[derive(Debug)]
pub struct Start {
    bounds: Bounds,
    children: Vec<Compound>,
}

impl Start {
    /// Uninflated union of the transformed template boxes.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Child tags in assembly order.
    #[must_use]
    pub fn children(&self) -> &[Compound] {
        &self.children
    }

    /// Transfer the ordered tags to the owning provider.
    #[must_use]
    pub fn into_children(self) -> Vec<Compound> {
        self.children
    }
}

fn draw(random: &mut Random, size: usize) -> Result<usize, Error> {
    let bound = i32::try_from(size).map_err(|_| Error::Field("size"))?;
    usize::try_from(random.next_int_bound(bound)?).map_err(|_| Error::Field("index"))
}

fn rotate([x, y, z]: Pos, turn: i32) -> Pos {
    match turn.rem_euclid(4) {
        0 => [x, y, z],
        1 => [-z, y, x],
        2 => [-x, y, -z],
        _ => [z, y, -x],
    }
}

fn add(a: Pos, b: Pos) -> Pos {
    std::array::from_fn(|i| a[i] + b[i])
}

fn cell_origin([x, z]: Cell, level: i32) -> Pos {
    [(x - 8) * 8, level, (z - 4) * 8]
}

// Keep all placement offsets in the mansion's unrotated frame. Rotate
// once at the end and apply the composed rotation to each template.
struct Layout<'a> {
    sizes: &'a BTreeMap<String, Pos>,
    random: Random,
    origin: Pos,
    turn: i32,
    bounds: Option<Bounds>,
    children: Vec<Compound>,
}

impl Layout<'_> {
    fn place(&mut self, name: &str, offset: Pos, turn: i32) -> Result<(), Error> {
        self.emit(name, offset, turn, Mirror::None)
    }

    fn emit(&mut self, name: &str, offset: Pos, turn: i32, mirror: Mirror) -> Result<(), Error> {
        let size = *self
            .sizes
            .get(name)
            .ok_or_else(|| Error::Missing(name.into()))?;
        let (rotation, rot) = match (self.turn + turn).rem_euclid(4) {
            0 => (Rotation::None, "NONE"),
            1 => (Rotation::Clockwise90, "CLOCKWISE_90"),
            2 => (Rotation::Clockwise180, "CLOCKWISE_180"),
            _ => (Rotation::Counterclockwise90, "COUNTERCLOCKWISE_90"),
        };
        let mi = match mirror {
            Mirror::None => "NONE",
            Mirror::LeftRight => "LEFT_RIGHT",
            Mirror::FrontBack => "FRONT_BACK",
        };
        let origin = add(self.origin, rotate(offset, self.turn));
        let bounds = Transform {
            origin,
            mirror,
            rotation,
            ..Transform::default()
        }
        .bounds(size)?;
        let area = self.bounds.get_or_insert(bounds);
        for i in 0..3 {
            area.min[i] = area.min[i].min(bounds.min[i]);
            area.max[i] = area.max[i].max(bounds.max[i]);
        }
        self.children.push(Compound::from([
            ("id".into(), Tag::String("minecraft:wmp".into())),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(2)),
            (
                "BB".into(),
                Tag::IntArray([bounds.min, bounds.max].concat()),
            ),
            ("TPX".into(), Tag::Int(origin[0])),
            ("TPY".into(), Tag::Int(origin[1])),
            ("TPZ".into(), Tag::Int(origin[2])),
            ("Rot".into(), Tag::String(rot.into())),
            ("Mi".into(), Tag::String(mi.into())),
            ("Template".into(), Tag::String(name.into())),
        ]));
        Ok(())
    }
}
