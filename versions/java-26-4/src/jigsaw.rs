//! Java Edition 26.4 jigsaw layout before block placement.
//!
//! Use [`Jigsaws::in_chunk`] to generate pool pieces and junctions. Collect
//! the required neighborhood before computing [`beardifier`] or serializing
//! [`crate::pieces::structures`]. No template blocks or processors run here.

mod aliases;
mod catalog;
mod density;
mod layout;
mod rule;
#[cfg(test)]
mod tests;

use crate::{
    beardifier::InvalidBox,
    biomes::{BiomeId, Biomes},
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts::{self, choice::Choices},
    templates::{self, Bounds, Rotation, Transform},
};
use catalog::Catalog;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
pub use density::beardifier;
use rule::Rule;

/// Namespaced normal Overworld structure sets implemented here.
pub const SUPPORTED_SETS: [&str; 6] = [
    "minecraft:abandoned_camp",
    "minecraft:ancient_cities",
    "minecraft:pillager_outposts",
    "minecraft:trail_ruins",
    "minecraft:trial_chambers",
    "minecraft:villages",
];

/// Failure to load a stock jigsaw rule, place a piece or sample its terrain.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A registry resource was unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A template could not be decoded or transformed.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// Grid, frequency or exclusion test failed.
    #[error(transparent)]
    Placement(#[from] placement::Error),
    /// Weighted structure selection or terrain heights failed.
    #[error(transparent)]
    Start(#[from] starts::Error),
    /// An invalid draw was requested.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// An expected stock field is absent or unsupported.
    #[error("invalid jigsaw field {0}")]
    Field(&'static str),
    /// The referenced pool is missing from the prepared index.
    #[error("missing jigsaw pool {0}")]
    Pool(String),
    /// An invalid terrain influence box was supplied.
    #[error(transparent)]
    Box(#[from] InvalidBox),
    /// Requested position is outside the supported horizontal chunk range.
    #[error("jigsaw query outside the Overworld: {0:?}")]
    Chunk([i32; 2]),
}

type Random = WorldgenRandom<LegacyRandom>;
type Pos = [i32; 3];

#[derive(Debug)]
struct Set<'a> {
    placement: &'a RandomSpread,
    rules: Choices<Rule>,
}

/// Shared settings and template connectors for the six Overworld sets.
#[derive(Debug)]
pub struct Jigsaws<'a> {
    seed: i64,
    biomes: &'a Biomes,
    flat: Option<BiomeId>,
    sets: Vec<Set<'a>>,
    catalog: Catalog,
}

impl<'a> Jigsaws<'a> {
    /// Load stock templates and rules from the same cache used by the
    /// supplied block, biome and placement tables.
    ///
    /// # Errors
    ///
    /// Returns errors for missing resources and unsupported fields or rules.
    pub fn overworld(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
    ) -> Result<Self, Error> {
        Self::for_biomes(data, registry, seed, biomes, placements, None)
    }

    pub(crate) fn flat(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
        plains: BiomeId,
    ) -> Result<Self, Error> {
        Self::for_biomes(data, registry, seed, biomes, placements, Some(plains))
    }

    fn for_biomes(
        data: &DataPack,
        registry: &BlockRegistry,
        seed: i64,
        biomes: &'a Biomes,
        placements: &'a Placements,
        flat: Option<BiomeId>,
    ) -> Result<Self, Error> {
        let mut sets = Vec::new();
        for id in SUPPORTED_SETS {
            if flat.is_some() && id != "minecraft:villages" {
                continue;
            }
            let placement = placements.get(id).ok_or(Error::Field("structure_set"))?;
            let rules = Rule::load(data, biomes, id)?;
            sets.push(Set { placement, rules });
        }
        Ok(Self {
            seed,
            biomes,
            flat,
            sets,
            catalog: Catalog::load(data, registry)?,
        })
    }

    /// Generate accepted starts at an absolute X, Z chunk position in
    /// [`SUPPORTED_SETS`] order, including the saved pre-placement children.
    ///
    /// # Errors
    ///
    /// Returns errors for invalid coordinates, missing pools, failed terrain
    /// samples or an unrepresentable transform.
    pub fn in_chunk(&self, chunk: [i32; 2]) -> Result<Vec<Generated>, Error> {
        validate(chunk)?;
        let mut found = Vec::new();
        for set in &self.sets {
            if set.placement.accepts(self.seed, chunk)?
                && let Some((_, start)) = self.select(set, chunk)?
            {
                found.push(start);
            }
        }
        Ok(found)
    }

    fn select(&self, set: &Set<'_>, chunk: [i32; 2]) -> Result<Option<(Pos, Generated)>, Error> {
        if let Some(plains) = self.flat {
            return set.rules.try_select(self.seed, chunk, |rule| {
                layout::generate(self, rule, chunk, &mut |_| plains)
            });
        }
        let mut cursor = self.biomes.noise_cursor();
        set.rules.try_select(self.seed, chunk, |rule| {
            layout::generate(self, rule, chunk, &mut cursor)
        })
    }
}

/// A selected bastion uses a rigid template pool with Nether bounds.
#[derive(Debug)]
pub(crate) struct BastionLayout {
    seed: i64,
    rule: Rule,
    catalog: Catalog,
}

impl BastionLayout {
    pub(crate) fn new(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        Ok(Self {
            seed,
            rule: Rule::bastion(data)?,
            catalog: Catalog::bastion(data, registry)?,
        })
    }

    pub(crate) fn selected(&self, chunk: [i32; 2]) -> Result<Generated, Error> {
        validate(chunk)?;
        layout::bastion(self, chunk)
    }
}

fn validate(chunk: [i32; 2]) -> Result<(), Error> {
    if chunk
        .into_iter()
        .all(|v| (-1_875_000..1_875_000).contains(&v))
    {
        Ok(())
    } else {
        Err(Error::Chunk(chunk))
    }
}

fn draw(random: &mut impl RandomSource, len: usize) -> Result<usize, Error> {
    let bound = i32::try_from(len).map_err(|_| Error::Field("pool size"))?;
    usize::try_from(random.next_int_bound(bound)?).map_err(|_| Error::Field("index"))
}

fn shuffle<T>(random: &mut Random, values: &mut [T]) -> Result<(), Error> {
    for i in (1..values.len()).rev() {
        values.swap(i, draw(random, i + 1)?);
    }
    Ok(())
}

fn text<'a>(value: &'a serde_json::Value, field: &'static str) -> Result<&'a str, Error> {
    value[field].as_str().ok_or(Error::Field(field))
}

fn number(value: &serde_json::Value, field: &'static str) -> Result<i32, Error> {
    value[field]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(Error::Field(field))
}
