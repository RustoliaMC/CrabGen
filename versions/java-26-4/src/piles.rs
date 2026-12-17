//! Village block piles in normal Java Edition 26.4 structure pools.
//!
//! All five placed features have empty modifier chains. Pass the current
//! structure placement stream without reseeding it. Each write is visible
//! to the next candidate, even in a neighboring chunk.
//!
//! ```no_run
//! use crabgen_data::{DataPack,blocks::BlockRegistry};
//! use crabgen_java_26_4::piles::Piles;
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let piles = Piles::load(&data, &blocks)?;
//! assert!(piles.supports("minecraft:pile_ice"));
//! # Ok::<(),Box<dyn std::error::Error>>(())
//! ```

#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, states},
    feature_values::{self, Weighted},
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use serde_json::Value;
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

const IDS: [&str; 5] = [
    "minecraft:pile_hay",
    "minecraft:pile_ice",
    "minecraft:pile_melon",
    "minecraft:pile_pumpkin",
    "minecraft:pile_snow",
];

/// Failure to resolve or place a pile.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The cache lacked required feature data.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A block or property could not be resolved.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// A block predicate was unavailable.
    #[error(transparent)]
    State(#[from] decoration::Error),
    /// The state provider or placement differed from the supported profile.
    #[error("invalid pile field {0}")]
    Field(&'static str),
    /// A random bound was rejected.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// The caller could not apply a write.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// Unknown placed feature.
    #[error("unknown pile {0}")]
    Unknown(String),
    /// The pile's offsets could overflow the origin coordinates.
    #[error("invalid pile origin {0:?}")]
    Origin(Pos),
    /// A required live read failed.
    #[error("missing pile block {0:?}")]
    Read(Pos),
}

#[derive(Debug)]
enum Provider {
    Constant(StateId),
    Weighted(Weighted<StateId>),
    Axis { x: StateId, y: StateId, z: StateId },
}

impl Provider {
    fn parse(blocks: &BlockRegistry, raw: &Value) -> Result<Self, Error> {
        match raw.get("type") {
            None => Ok(Self::Constant(feature_values::state(blocks, raw)?)),
            Some(t) if t == "minecraft:weighted" => {
                let choices = Weighted::parse(&raw["entries"], Error::Field, |value| {
                    Ok(feature_values::state(blocks, value)?)
                })?;
                Ok(Self::Weighted(choices))
            }
            Some(t) if t == "minecraft:rotated" && raw.get("direction").is_none() => {
                let id = feature_values::state(blocks, &raw["state"])?;
                let axis = |value| feature_values::replace(blocks, id, "axis", value);
                Ok(Self::Axis {
                    x: axis("x")?,
                    y: axis("y")?,
                    z: axis("z")?,
                })
            }
            _ => Err(Error::Field("state_provider")),
        }
    }

    fn sample(&self, random: &mut Random) -> Result<StateId, Error> {
        Ok(match self {
            Self::Constant(id) => *id,
            Self::Weighted(choices) => *choices.sample(random)?,
            // Direction order is down, up, north, south, west, east.
            Self::Axis { x, y, z } => match random.next_int_bound(6)? {
                0 | 1 => *y,
                2 | 3 => *z,
                _ => *x,
            },
        })
    }
}

/// Compiled block-pile definitions and support tests.
#[derive(Debug)]
pub struct Piles {
    providers: BTreeMap<&'static str, Provider>,
    states: states::States,
    path: StateId,
}

impl Piles {
    /// Resolve the five stock village piles against the terrain registry.
    ///
    /// # Errors
    ///
    /// Rejects missing features, nonempty placement chains and invalid providers.
    pub fn load(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let mut providers = BTreeMap::new();
        for id in IDS {
            let placed = data.worldgen("placed_feature", id)?;
            if placed["feature"] != id || !placed["placement"].as_array().is_some_and(Vec::is_empty)
            {
                return Err(Error::Field("placed_feature"));
            }
            let feature = data.worldgen("feature", id)?;
            if feature["type"] != "minecraft:block_pile" {
                return Err(Error::Field("type"));
            }
            providers.insert(id, Provider::parse(blocks, &feature["state_provider"])?);
        }
        Ok(Self {
            providers,
            states: states::States::load(data, blocks)?,
            path: blocks
                .default_state("minecraft:dirt_path")
                .ok_or(Error::Field("dirt_path"))?,
        })
    }

    /// Whether a namespaced placed feature is a known pile.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.providers.contains_key(id)
    }

    /// Place a pile at absolute X, Y, Z. Reads may span three blocks in each
    /// horizontal direction and one block above or below the origin. Return
    /// false only when the origin is below Y = -59. Empty attempts above
    /// that threshold still return true.
    ///
    /// # Errors
    ///
    /// Fails on unknown IDs, coordinate overflow, missing reads or rejected
    /// writes. Earlier writes remain visible to the caller.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        id: &str,
        origin: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let provider = self
            .providers
            .get(id)
            .ok_or_else(|| Error::Unknown(id.to_owned()))?;
        let [x, y, z] = origin;
        if y < -59 {
            return Ok(false);
        }
        if y == i32::MAX
            || [x, z]
                .into_iter()
                .any(|v| !(i32::MIN + 3..=i32::MAX - 3).contains(&v))
        {
            return Err(Error::Origin(origin));
        }
        let rx = 2 + random.next_int_bound(2)?;
        let rz = 2 + random.next_int_bound(2)?;
        // BlockPos.betweenClosed iterates X first, Y next, Z last.
        for dz in -rz..=rz {
            for height in y..=y + 1 {
                for dx in -rx..=rx {
                    let threshold = random.next_float() * 10.0 - random.next_float() * 6.0;
                    let inside = f64::from(dx * dx + dz * dz) <= f64::from(threshold);
                    // Only the fallback comparison promotes a float draw to double.
                    if inside || f64::from(random.next_float()) < 0.031 {
                        self.attempt(world, provider, [x + dx, height, z + dz], random)?;
                    }
                }
            }
        }
        Ok(true)
    }

    fn attempt(
        &self,
        world: &mut impl OreWorld,
        provider: &Provider,
        at: Pos,
        random: &mut Random,
    ) -> Result<(), Error> {
        let read = |pos| {
            let state = world.block(pos).ok_or(Error::Read(pos))?;
            Ok::<_, Error>(self.states.get(state)?)
        };
        if !read(at)?.has(states::AIR) {
            return Ok(());
        }
        let [x, y, z] = at;
        let floor = read([x, y - 1, z])?;
        let allowed = if floor.default == self.path {
            random.next_bool()
        } else {
            floor.has(states::UP)
        };
        if allowed {
            let state = provider.sample(random)?;
            // The region ignores out-of-height writes after provider draws.
            if (-64..320).contains(&y) {
                world.set_block(at, state)?;
            }
        }
        Ok(())
    }
}
