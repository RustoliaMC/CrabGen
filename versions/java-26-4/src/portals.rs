//! Ruined portal eligibility, height selection and pre-placement geometry for
//! the normal Java Edition 26.4 Overworld.

mod height;
mod rule;
#[cfg(test)]
mod tests;

use crate::{
    aquifer,
    biomes::{BiomeId, Biomes},
    extensions::Temperature,
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts::{self, choice::Choices},
    templates::{self, Bounds, Mirror, Rotation, Template, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use rule::Rule;
pub(crate) use rule::Setup;

/// Namespaced structure set shared by the six Overworld variants and the
/// nonmatching Nether entry.
pub const SET: &str = "minecraft:ruined_portals";

/// Invalid ruined portal inputs or a failed terrain query.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A stock world generation descriptor could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A template is missing or its transformation is invalid.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// Placement or biome tag lookup failed.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Weighted selection or a base height query failed.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// A support column could not be sampled.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// A random draw received an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Unsupported or absent stock field.
    #[error("invalid 26.4 ruined portal field {0}")]
    Field(&'static str),
}

type Random = WorldgenRandom<LegacyRandom>;

#[derive(Debug)]
pub(crate) struct Shape {
    id: String,
    pub(crate) size: [i32; 3],
}

impl Shape {
    fn load(
        data: &DataPack,
        registry: &BlockRegistry,
        prefix: &str,
        count: i32,
    ) -> Result<Vec<Self>, Error> {
        (1..=count)
            .map(|index| {
                let id = format!("minecraft:ruined_portal/{prefix}portal_{index}");
                let size = Template::load(data, registry, &id)?.size();
                Ok(Self { id, size })
            })
            .collect()
    }
}

/// Geometry shared by all ruined portal variants, drawn after the setup.
#[derive(Debug)]
pub(crate) struct Geometry {
    normal: Vec<Shape>,
    giant: Vec<Shape>,
}

impl Geometry {
    pub(crate) fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            normal: Shape::load(data, registry, "", 10)?,
            giant: Shape::load(data, registry, "giant_", 3)?,
        })
    }

    pub(crate) fn draw(
        &self,
        chunk: [i32; 2],
        random: &mut Random,
    ) -> Result<(&Shape, Transform), Error> {
        let pool = if random.next_float() < 0.05 {
            &self.giant
        } else {
            &self.normal
        };
        let count = i32::try_from(pool.len()).map_err(|_| Error::Field("templates"))?;
        let index =
            usize::try_from(random.next_int_bound(count)?).map_err(|_| Error::Field("template"))?;
        let shape = &pool[index];
        let rotation = match random.next_int_bound(4)? {
            0 => Rotation::None,
            1 => Rotation::Clockwise90,
            2 => Rotation::Clockwise180,
            _ => Rotation::Counterclockwise90,
        };
        let mirror = if random.next_float() < 0.5 {
            Mirror::None
        } else {
            Mirror::FrontBack
        };
        let [x, z] = chunk.map(|n| n * 16);
        let transform = Transform {
            origin: [x, 0, z],
            pivot: [shape.size[0] / 2, 0, shape.size[2] / 2],
            rotation,
            mirror,
        };
        Ok((shape, transform))
    }
}

/// Prepared template geometry, biome rules and placement for one seed.
#[derive(Debug)]
pub struct Portals<'a> {
    seed: i64,
    biomes: &'a Biomes,
    placement: &'a RandomSpread,
    rules: Choices<Rule>,
    geometry: Geometry,
    temperature: Temperature,
}

impl<'a> Portals<'a> {
    /// Resolve the stock portal set and all thirteen templates once.
    ///
    /// # Errors
    ///
    /// Rejects invalid placement, biome, climate and template data.
    pub fn overworld(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        Ok(Self {
            seed,
            biomes,
            placement: placements.get(SET).ok_or(Error::Field("structure_set"))?,
            rules: Rule::load(data, biomes)?,
            geometry: Geometry::load(data, registry)?,
            temperature: Temperature::new()?,
        })
    }

    /// Select the start owned by this absolute X, Z chunk, if any. No
    /// processor, block placement or surrounding netherrack pass runs here.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-range chunks, terrain queries, invalid
    /// random bounds or geometry overflow.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        if chunk
            .into_iter()
            .any(|v| !(-1_875_000..1_875_000).contains(&v))
        {
            return Err(starts::Error::Bounds(chunk).into());
        }
        if !self.placement.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        // The generation point always uses the chunk's minimum X and Z.
        // Rule out variants absent from the entire origin column before
        // paying for their center and four corner terrain queries.
        let [x, z] = chunk.map(|c| c * 16);
        let mut resolve = self.biomes.noise_cursor();
        let column: std::collections::BTreeSet<_> =
            (-16..80).map(|quart| resolve([x, quart * 4, z])).collect();
        self.rules.try_select(self.seed, chunk, |rule| {
            if column.iter().all(|id| !rule.climate.contains_key(id)) {
                return Ok(None);
            }
            self.attempt(chunk, rule)
        })
    }

    fn attempt(&self, chunk: [i32; 2], rule: &Rule) -> Result<Option<Generated>, Error> {
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, chunk[0], chunk[1]);
        let setup = rule.select(&mut random)?;
        // Stock air-pocket probabilities are exactly zero or one. Neither
        // endpoint advances the layout stream.
        let (shape, mut transform) = self.geometry.draw(chunk, &mut random)?;
        let base = transform.bounds(shape.size)?;
        let y = self.height(&mut random, setup.placement, base)?;
        transform.origin[1] = y;
        let mut resolve = self.biomes.noise_cursor();
        let [x, _, z] = transform.origin;
        let id = resolve([x, y.div_euclid(4) * 4, z]);
        let Some(climate) = rule.climate.get(&id) else {
            return Ok(None);
        };
        let cold = setup.can_be_cold
            && self
                .temperature
                .at(transform.origin, climate.base, climate.frozen)
                < 0.15;
        let bounds = transform.bounds(shape.size)?;
        let child = setup.tag(cold, shape, transform, bounds);
        Ok(Some(Generated::new(
            chunk,
            rule.name.clone(),
            bounds,
            vec![child],
        )))
    }
}

impl Setup {
    pub(crate) fn tag(
        &self,
        cold: bool,
        shape: &Shape,
        transform: Transform,
        bounds: Bounds,
    ) -> Compound {
        let [x, y, z] = transform.origin;
        let rotation = match transform.rotation {
            Rotation::None => "NONE",
            Rotation::Clockwise90 => "CLOCKWISE_90",
            Rotation::Clockwise180 => "CLOCKWISE_180",
            Rotation::Counterclockwise90 => "COUNTERCLOCKWISE_90",
        };
        let mirror = match transform.mirror {
            Mirror::None => "NONE",
            Mirror::FrontBack => "FRONT_BACK",
            Mirror::LeftRight => "LEFT_RIGHT",
        };
        let mut properties = self.properties.clone();
        properties.insert("cold".into(), Tag::Byte(i8::from(cold)));
        Compound::from([
            ("id".into(), Tag::String("minecraft:rupo".into())),
            ("GD".into(), Tag::Int(0)),
            ("O".into(), Tag::Int(2)),
            (
                "BB".into(),
                Tag::IntArray([bounds.min, bounds.max].concat()),
            ),
            ("TPX".into(), Tag::Int(x)),
            ("TPY".into(), Tag::Int(y)),
            ("TPZ".into(), Tag::Int(z)),
            ("Template".into(), Tag::String(shape.id.clone())),
            (
                "VerticalPlacement".into(),
                Tag::String(self.placement.name().into()),
            ),
            ("Rotation".into(), Tag::String(rotation.into())),
            ("Mirror".into(), Tag::String(mirror.into())),
            ("Properties".into(), Tag::Compound(properties)),
        ])
    }
}
