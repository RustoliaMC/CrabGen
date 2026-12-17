//! Ruined portal eligibility, height selection and pre-placement geometry for
//! the normal Overworld. Providers apply their own placement grid.

mod height;
mod rule;

use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use crate::{
    aquifer,
    biomes::{BiomeId, Biomes},
    extensions::Temperature,
    starts::{self, Choices},
    templates::{self, Bounds, Mirror, Rotation, Template, Transform},
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_nbt::{Compound, Tag};
use rule::Rule;
pub use rule::Setup;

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
    /// Weighted selection or biome tag lookup failed.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// A support column could not be sampled.
    #[error(transparent)]
    Aquifer(#[from] aquifer::Error),
    /// A random draw received an invalid bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Unsupported or absent stock field.
    #[error("invalid ruined portal field {0}")]
    Field(&'static str),
}

type Random = WorldgenRandom<LegacyRandom>;

/// Unrotated dimensions of a portal template.
#[derive(Debug, Clone)]
pub struct Shape {
    id: String,
    /// Dimensions in X, Y, Z order.
    pub size: [i32; 3],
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
pub struct Geometry {
    normal: Vec<Shape>,
    giant: Vec<Shape>,
}

impl Geometry {
    /// Read all thirteen portal templates from the supplied release.
    ///
    /// # Errors
    /// Rejects inconsistent registries or unsupported template data.
    pub fn load(data: &DataPack, registry: &BlockRegistry) -> Result<Self, Error> {
        Ok(Self {
            normal: Shape::load(data, registry, "", 10)?,
            giant: Shape::load(data, registry, "giant_", 3)?,
        })
    }

    /// Draw template, rotation and mirror after selecting the setup.
    ///
    /// # Errors
    /// Rejects out-of-range chunk coordinates or invalid draw bounds.
    pub fn draw(&self, chunk: [i32; 2], random: &mut Random) -> Result<(&Shape, Transform), Error> {
        validate(chunk)?;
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

fn validate(chunk: [i32; 2]) -> Result<(), Error> {
    if chunk
        .into_iter()
        .any(|v| !(-1_875_000..1_875_000).contains(&v))
    {
        return Err(Error::Field("chunk"));
    }
    Ok(())
}

/// Prepared template geometry and biome rules for one normal Overworld seed.
#[derive(Debug)]
pub struct Portals<'a> {
    seed: i64,
    biomes: &'a Biomes,
    rules: Choices<Rule>,
    geometry: Geometry,
    temperature: Temperature,
}

impl<'a> Portals<'a> {
    /// Resolve the stock portal set and all thirteen templates once.
    ///
    /// # Errors
    ///
    /// Rejects invalid biome, climate and template data.
    pub fn new(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
    ) -> Result<Self, Error> {
        Ok(Self {
            seed,
            biomes,
            rules: Rule::load(data, biomes)?,
            geometry: Geometry::load(data, registry)?,
            temperature: Temperature::new()?,
        })
    }

    /// Attempt the layout for a grid candidate at absolute chunk X, Z. No
    /// processor, block placement or surrounding netherrack pass runs here.
    ///
    /// # Errors
    ///
    /// Returns errors for out-of-range chunks, terrain queries, invalid
    /// random bounds or geometry overflow.
    pub fn at_candidate(&self, chunk: [i32; 2]) -> Result<Option<Start>, Error> {
        validate(chunk)?;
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

    fn attempt(&self, chunk: [i32; 2], rule: &Rule) -> Result<Option<Start>, Error> {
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
        Ok(Some(Start {
            id: rule.name.clone(),
            shape: shape.clone(),
            setup: setup.clone(),
            transform,
            bounds,
            cold,
        }))
    }
}

/// The accepted unplaced portal with its resolved climate and transform.
#[derive(Debug)]
pub struct Start {
    id: String,
    shape: Shape,
    setup: Setup,
    transform: Transform,
    bounds: Bounds,
    cold: bool,
}

impl Start {
    /// Namespaced winning variant.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Inclusive transformed bounds. There is no terrain inflation.
    #[must_use]
    pub fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Materialize the single pre-placement structure child.
    #[must_use]
    pub fn child(&self) -> Compound {
        self.setup
            .tag(self.cold, &self.shape, self.transform, self.bounds)
    }
}

impl Setup {
    /// Serialize an accepted template, including its cold flag and setup.
    /// The provider resolves dimension-specific height before calling this.
    #[must_use]
    pub fn tag(&self, cold: bool, shape: &Shape, transform: Transform, bounds: Bounds) -> Compound {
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
