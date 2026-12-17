//! Java Edition 26.4 jigsaw layout before block placement.
//!
//! Use [`Jigsaws::in_chunk`] to generate pool pieces and junctions. Collect
//! the required neighborhood before computing [`beardifier`] or serializing
//! [`crate::pieces::structures`]. No template blocks or processors run here.

mod density;
mod rule;
#[cfg(test)]
mod tests;

use crate::{
    beardifier::InvalidBox,
    biomes::{BiomeId, Biomes},
    pieces::Generated,
    placement::{self, Placements, RandomSpread},
    starts::{self, choice::Choices},
    templates,
};
use crabgen_data::{DataPack, blocks::BlockRegistry};
use crabgen_worldgen::{
    jigsaw::{self as shared, Catalog, Pools},
    random::InvalidBound,
};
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
    /// The verified catalog and rule have incompatible identities.
    #[error("jigsaw rule and catalog fingerprints differ")]
    Profile,
    /// The provider could not sample a projected terrain column.
    #[error("cannot resolve the projected jigsaw height")]
    Surface(#[source] Box<dyn std::error::Error + Send + Sync>),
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

impl From<shared::Error> for Error {
    fn from(error: shared::Error) -> Self {
        match error {
            shared::Error::Data(e) => Self::Data(e),
            shared::Error::Template(e) => Self::Template(e),
            shared::Error::Field(field) => Self::Field(field),
            shared::Error::Pool(name) => Self::Pool(name),
            shared::Error::Chunk(chunk) => Self::Chunk(chunk),
            shared::Error::Random(e) => Self::Random(e),
            shared::Error::Profile => Self::Profile,
            shared::Error::Surface(e) => Self::Surface(e),
        }
    }
}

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
        check_release(data)?;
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
            catalog: Catalog::load(data, registry, Pools::Overworld)?,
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
        let mut cursor = self.biomes.noise_cursor();
        set.rules.try_select(self.seed, chunk, |rule| {
            let allowed = |at| {
                rule.biomes
                    .contains(&self.flat.unwrap_or_else(|| cursor(at)))
            };
            let start = self
                .catalog
                .generate(self.seed, &rule.layout, chunk, allowed, |at| {
                    if self.flat.is_some() {
                        return Ok(crate::flat::SURFACE);
                    }
                    starts::base_heights(self.seed, self.biomes, at)
                        .map(|h| h.surface + 1)
                        .map_err(|e| shared::Error::Surface(Box::new(e)))
                })?;
            Ok(start.map(|layout| (layout.point(), generated(chunk, &rule.layout, &layout))))
        })
    }
}

/// A selected bastion uses a rigid template pool with Nether bounds.
#[derive(Debug)]
pub(crate) struct BastionLayout {
    seed: i64,
    rule: shared::Rule,
    catalog: Catalog,
}

impl BastionLayout {
    pub(crate) fn new(data: &DataPack, registry: &BlockRegistry, seed: i64) -> Result<Self, Error> {
        check_release(data)?;
        Ok(Self {
            seed,
            rule: shared::Rule::load(data, "minecraft:bastion_remnant")?,
            catalog: Catalog::load(data, registry, Pools::Bastion)?,
        })
    }

    pub(crate) fn selected(&self, chunk: [i32; 2]) -> Result<Generated, Error> {
        validate(chunk)?;
        let layout = self
            .catalog
            .generate(
                self.seed,
                &self.rule,
                chunk,
                |_| true,
                |_| Err(shared::Error::Field("surface projection")),
            )?
            .ok_or(Error::Field("bastion start"))?;
        Ok(generated(chunk, &self.rule, &layout))
    }
}

fn check_release(data: &DataPack) -> Result<(), Error> {
    if data.version() != "26.4" || data.data_version() != crabgen_data::DATA_VERSION {
        return Err(Error::Field("DataVersion"));
    }
    Ok(())
}

fn generated(chunk: [i32; 2], rule: &shared::Rule, layout: &shared::Layout) -> Generated {
    Generated::new(
        chunk,
        rule.name().to_owned(),
        layout.bounds(),
        layout.children(),
    )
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

fn text<'a>(value: &'a serde_json::Value, field: &'static str) -> Result<&'a str, Error> {
    value[field].as_str().ok_or(Error::Field(field))
}

fn number(value: &serde_json::Value, field: &'static str) -> Result<i32, Error> {
    value[field]
        .as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or(Error::Field(field))
}
