//! Java Edition 26.4 simple block placements and their state providers.
//!
//! The feature stream picks the output before testing survival. Pale moss
//! carpet uses a separate stream owned by the world generation region.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_java_26_4::{
//!     branches::Branches, decoration::Modifiers, simple_blocks::SimpleBlocks,
//! };
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let modifiers = Modifiers::with_blocks(&data, &blocks)?;
//! let graph = Branches::load(&data, &blocks, &modifiers)?;
//! let simple = SimpleBlocks::load(&data, &blocks, &graph)?;
//! assert!(simple.supports("minecraft:flower_meadow"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod moss;
mod provider;
pub(crate) mod support;
mod target;
#[cfg(test)]
mod tests;

use crate::{
    branches::Branches,
    decoration::{self, states},
    heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::{
    noise::NoiseError,
    random::{InvalidBound, PositionalRandom, RandomSource, WorldgenRandom, Xoroshiro},
};
use moss::Carpet;
use provider::Provider;
use std::collections::BTreeMap;
use support::{Support, Surface};
use target::Target;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// An unavailable resource, unsupported definition or failed live operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Required version data is missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Required state or properties are missing.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// A block tag failed to load.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// A predicate could not be compiled.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A noise provider rejected its configuration.
    #[error(transparent)]
    Noise(#[from] NoiseError),
    /// A random draw rejected its bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A block write failed.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// A field was missing or outside the supported 26.4 profile.
    #[error("invalid simple block field {0}")]
    Field(&'static str),
    /// A block lacks the placement or survival rules required by the catalog.
    #[error("unsupported simple block kind {0}")]
    Kind(String),
    /// The configured ID is absent from this catalog.
    #[error("unknown simple block {0}")]
    Unknown(String),
    /// Neighbor coordinates would overflow.
    #[error("invalid simple block origin {0:?}")]
    Origin(Pos),
    /// A neighboring state could not be read.
    #[error("missing simple block neighbor {0:?}")]
    Read(Pos),
    /// A scheduled block tick could not be saved.
    #[error("could not schedule block tick at {0:?}")]
    Tick(Pos),
    /// The required region-scoped stream was unavailable.
    #[error("missing world generation region stream")]
    RegionRandom,
}

/// Writable neighborhood including deferred block ticks and region randomness.
pub trait SimpleWorld: OreWorld {
    /// Persist a normal-priority block update at absolute X, Y, Z. The ID
    /// denotes the block's default state. Delay is in game ticks.
    ///
    /// # Errors
    ///
    /// Return [`Error::Tick`] if the target chunk cannot record the request.
    fn schedule_block_tick(&mut self, at: Pos, state: StateId, delay: u32) -> Result<(), Error>;

    /// Take the next boolean from the shared [`region_random`] stream.
    ///
    /// # Errors
    ///
    /// Return [`Error::RegionRandom`] if this stream is unavailable.
    fn region_bool(&mut self) -> Result<bool, Error>;
}

/// Initialize the normal Overworld's region random stream once for a
/// decoration pass centered on chunk X, Z. Offsets into neighboring chunks
/// continue this same stream. The chunk-to-block conversion wraps as in Java.
#[must_use]
pub fn region_random(seed: i64, [x, z]: [i32; 2]) -> Xoroshiro {
    Xoroshiro::new(seed)
        .fork_positional()
        .by_name("minecraft:worldgen_region_random")
        .fork_positional()
        .at(x.wrapping_mul(16), 0, z.wrapping_mul(16))
}

#[derive(Debug)]
struct Feature {
    provider: Provider,
    tick: bool,
}

/// Immutable catalog of normal Overworld simple block terminals.
#[derive(Debug)]
pub struct SimpleBlocks {
    features: BTreeMap<String, Feature>,
    support: Support,
    carpet: Carpet,
}

impl SimpleBlocks {
    /// Compile the named and inline simple blocks from the same verified
    /// cache, block registry and nested placement graph.
    ///
    /// # Errors
    ///
    /// Rejects malformed or unsupported providers, states and tags.
    pub fn load(data: &DataPack, blocks: &BlockRegistry, graph: &Branches) -> Result<Self, Error> {
        let mut features = BTreeMap::new();
        for leaf in graph
            .terminals()
            .filter(|leaf| leaf.kind == "minecraft:simple_block")
        {
            let raw = leaf.definition;
            let provider = Provider::parse(data, blocks, &raw["to_place"])?;
            let tick = raw
                .get("schedule_tick")
                .map(|v| v.as_bool().ok_or(Error::Field("schedule_tick")))
                .transpose()?
                .unwrap_or(false);
            features.insert(leaf.id.to_owned(), Feature { provider, tick });
        }
        Ok(Self {
            features,
            support: Support::load(data, blocks)?,
            carpet: Carpet::load(blocks)?,
        })
    }

    /// Whether this configured terminal ID is a supported simple block.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.features.contains_key(id)
    }

    /// Attempt one placement at absolute block X, Y, Z, continuing the
    /// caller's counted feature stream. Returns false on failed survival.
    /// A successful attempt can replace an equal state.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs, near-overflow positions and unavailable reads,
    /// writes, region randomness or pending tick storage. Discard a partially
    /// mutated neighborhood before retrying.
    pub fn place(
        &self,
        world: &mut impl SimpleWorld,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let feature = self
            .features
            .get(id)
            .ok_or_else(|| Error::Unknown(id.to_owned()))?;
        if at
            .iter()
            .any(|v| !(i32::MIN + 2..=i32::MAX - 2).contains(v))
        {
            return Err(Error::Origin(at));
        }
        let target = feature.provider.sample(at, random)?;
        if !target.place(world, at, &self.support, &self.carpet)? {
            return Ok(false);
        }
        if feature.tick {
            let current = self.support.read(world, at)?;
            world.schedule_block_tick(at, current.info.default, 1)?;
        }
        Ok(true)
    }
}

fn state_id(blocks: &BlockRegistry, name: &str) -> Result<StateId, Error> {
    blocks
        .default_state(name)
        .ok_or_else(|| crabgen_data::blocks::Error::UnknownBlock(name.to_owned()).into())
}

const SIDES: [&str; 4] = ["north", "east", "south", "west"];
fn neighboring([x, y, z]: Pos, face: usize) -> Pos {
    match face % 4 {
        0 => [x, y, z - 1],
        1 => [x + 1, y, z],
        2 => [x, y, z + 1],
        _ => [x - 1, y, z],
    }
}
