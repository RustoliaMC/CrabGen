//! Shared spread, weighted retry and the bastion's first-piece biome check.

use super::{
    DataPack, Error, Generated, Kind, LegacyRandom, Random, RandomSource, layout, nether,
    placement, validate,
};
use crate::{
    starts::choice::Choices,
    templates::{Rotation, Template, Transform},
};
use std::collections::BTreeSet;

const ID: &str = "minecraft:nether_complexes";
const TURNS: [Rotation; 4] = [
    Rotation::None,
    Rotation::Clockwise90,
    Rotation::Clockwise180,
    Rotation::Counterclockwise90,
];

/// Nether structure set rules bound to a single seed and climate table.
#[derive(Debug)]
pub struct Complexes<'a> {
    seed: i64,
    biomes: &'a nether::Biomes,
    spread: placement::RandomSpread,
    choices: Choices<Kind>,
    allowed: BTreeSet<String>,
    sizes: Vec<[i32; 3]>,
}

impl<'a> Complexes<'a> {
    /// Bind the shared structure set and the four bastion starting templates.
    ///
    /// # Errors
    ///
    /// Rejects missing resources, unknown members and unsupported settings.
    pub fn new(data: &DataPack, terrain: &'a nether::Terrain) -> Result<Self, Error> {
        let set = data.worldgen("structure_set", ID)?;
        let spread = placement::RandomSpread::load(data, ID, &set["placement"])?;
        let entries = set["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?;
        let mut weights = Vec::new();
        for entry in entries {
            let kind = match entry["structure"].as_str() {
                Some("minecraft:fortress") => Kind::Fortress,
                Some("minecraft:bastion_remnant") => Kind::Bastion,
                _ => return Err(Error::Field("structure")),
            };
            let weight = entry["weight"]
                .as_i64()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or(Error::Field("weight"))?;
            weights.push((weight, kind));
        }
        if weights != [(2, Kind::Fortress), (3, Kind::Bastion)] {
            return Err(Error::Field("nether_complexes"));
        }
        let fortress = data.worldgen("structure", "fortress")?;
        let names = |rule: &serde_json::Value| -> Result<_, Error> {
            let tag = rule["biomes"].as_str().ok_or(Error::Field("biomes"))?;
            Ok(placement::biomes(data, tag)?)
        };
        if names(&fortress)? != placement::biomes(data, "#minecraft:is_nether")? {
            return Err(Error::Field("fortress biomes"));
        }
        let bastion = data.worldgen("structure", "bastion_remnant")?;
        if bastion["start_height"]["absolute"] != 33
            || bastion["start_pool"] != "minecraft:bastion/starts"
        {
            return Err(Error::Field("bastion start"));
        }
        let pool = data.worldgen("template_pool", "bastion/starts")?;
        let entries = pool["elements"]
            .as_array()
            .filter(|list| list.len() == 4)
            .ok_or(Error::Field("bastion pool"))?;
        let mut sizes = Vec::new();
        for entry in entries {
            if entry["weight"] != 1 || entry["element"]["projection"] != "rigid" {
                return Err(Error::Field("bastion start element"));
            }
            let id = entry["element"]["location"]
                .as_str()
                .ok_or(Error::Field("location"))?;
            sizes.push(Template::load(data, terrain.blocks(), id)?.size());
        }
        Ok(Self {
            seed: terrain.seed(),
            biomes: terrain.biomes(),
            spread,
            choices: Choices::new(weights)?,
            allowed: names(&bastion)?,
            sizes,
        })
    }

    /// Shared seeded placement grid. A candidate still needs [`Self::select`].
    #[must_use]
    pub fn spread(&self) -> &placement::RandomSpread {
        &self.spread
    }

    /// Determine the winner, including fallback after a biome rejection.
    ///
    /// # Errors
    ///
    /// Rejects invalid coordinates, templates and random bounds.
    pub fn select(&self, chunk: [i32; 2]) -> Result<Option<Kind>, Error> {
        validate(chunk, 0)?;
        if !self.spread.accepts(self.seed, chunk)? {
            return Ok(None);
        }
        self.choices.try_select(self.seed, chunk, |&kind| {
            Ok((kind == Kind::Fortress || self.accepts_bastion(chunk)?).then_some(kind))
        })
    }

    fn accepts_bastion(&self, [x, z]: [i32; 2]) -> Result<bool, Error> {
        let mut random = Random::new(LegacyRandom::new(0));
        random.set_large_feature_seed(self.seed, x, z);
        let mut index =
            || usize::try_from(random.next_int_bound(4)?).map_err(|_| Error::Field("pool index"));
        let rotation = *TURNS.get(index()?).ok_or(Error::Field("rotation"))?;
        let size = *self.sizes.get(index()?).ok_or(Error::Field("pool index"))?;
        let bounds = Transform {
            origin: [x * 16, 33, z * 16],
            rotation,
            ..Transform::default()
        }
        .bounds(size)?;
        let center = |i: usize| i32::midpoint(bounds.min[i], bounds.max[i]).div_euclid(4) * 4;
        let biome = self.biomes.noise([center(0), 32, center(2)]);
        let id = self.biomes.name(biome).ok_or(Error::Field("biome"))?;
        Ok(self.allowed.contains(id))
    }

    /// Generate the immutable start only if this chunk owns a fortress.
    ///
    /// # Errors
    ///
    /// Propagates selection errors and invalid layout draws.
    pub fn generate(&self, chunk: [i32; 2]) -> Result<Option<Generated>, Error> {
        (self.select(chunk)? == Some(Kind::Fortress))
            .then(|| layout::generate(self.seed, chunk))
            .transpose()
    }

    /// Collect fortress owners in the eight-chunk square reference halo.
    /// For larger jobs cache [`Self::generate`] across overlapping targets.
    ///
    /// # Errors
    ///
    /// Rejects a halo crossing world bounds or a failed start.
    pub fn nearby(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        validate(chunk, 8)?;
        let [x, z] = chunk;
        let mut starts = Vec::new();
        for cx in x - 8..=x + 8 {
            for cz in z - 8..=z + 8 {
                starts.extend(self.generate([cx, cz])?);
            }
        }
        Ok(starts)
    }
}
