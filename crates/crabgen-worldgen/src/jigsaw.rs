//! Seeded jigsaw assembly for Java Edition providers.
//!
//! A provider chooses the grid, structure-set order, biome predicate and
//! pre-structure height source. Accepted pieces retain typed density inputs
//! in layout order. Saved child tags can be materialized independently.

mod aliases;
mod catalog;
mod layout;
mod rule;

use crate::{
    random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom},
    templates::{self, Bounds, Rotation, Transform},
};
pub use catalog::Catalog;
use crabgen_data::{DataPack, blocks::BlockRegistry};
pub use layout::Layout;
pub use rule::Rule;

/// Failure to load a stock jigsaw rule, place a piece or sample its terrain.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A registry resource was unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A template could not be decoded or transformed.
    #[error(transparent)]
    Template(#[from] templates::Error),
    /// An invalid draw was requested.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// An expected stock field is absent or unsupported.
    #[error("invalid jigsaw field {0}")]
    Field(&'static str),
    /// The referenced pool is missing from the prepared index.
    #[error("missing jigsaw pool {0}")]
    Pool(String),
    /// The structures and pools came from different verified caches.
    #[error("jigsaw rule and catalog fingerprints differ")]
    Profile,
    /// The provider failed to sample a projected column.
    #[error("cannot resolve the projected jigsaw height")]
    Surface(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// Requested position is outside the supported horizontal chunk range.
    #[error("jigsaw query outside the world: {0:?}")]
    Chunk([i32; 2]),
}

type Random = WorldgenRandom<LegacyRandom>;
type Pos = [i32; 3];

/// Restrict pool decoding to the families used in one provider call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pools {
    /// Standard Overworld, including terrain-matching village connectors.
    Overworld,
    /// Rigid trial chamber pools only.
    TrialChambers,
    /// Rigid Nether bastions.
    Bastion,
}

impl Pools {
    fn contains(self, id: &str) -> bool {
        id == "empty"
            || match self {
                Self::Overworld => !id.starts_with("bastion/"),
                Self::TrialChambers => id.starts_with("trial_chambers/"),
                Self::Bastion => id.starts_with("bastion/"),
            }
    }

    fn dimensions(self) -> [i32; 2] {
        match self {
            Self::Overworld | Self::TrialChambers => [-64, 319],
            Self::Bastion => [0, 255],
        }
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
