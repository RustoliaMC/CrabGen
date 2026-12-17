//! Vertical block columns for the Java 26.4 Overworld.
//!
//! Stock tests the next position before writing the current one. An
//! obstruction immediately after the origin can yield a successful attempt
//! with no writes. See the direct comparisons in `ColumnVectors.java`.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_java_26_4::{
//!     branches::Branches, columns::Columns, decoration::Modifiers,
//! };
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let modifiers = Modifiers::with_blocks(&data, &blocks)?;
//! let graph = Branches::load(&data, &blocks, &modifiers)?;
//! let columns = Columns::load(&data, &blocks, &graph)?;
//! assert!(columns.supports("minecraft:kelp"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod config;
mod provider;
#[cfg(test)]
mod tests;

use crate::{
    branches::Branches,
    decoration::{self, states},
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use provider::{Height, Provider};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Failure to load or place a vertical column.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required resource is unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A required block or state was missing.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// A block predicate or placement failed.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A random draw rejected its bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A block write failed.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// A field was malformed or outside the pinned profile.
    #[error("invalid column field {0}")]
    Field(&'static str),
    /// No matching configured feature was found.
    #[error("unknown block column {0}")]
    Unknown(String),
    /// Probing beyond this origin could overflow a coordinate.
    #[error("invalid column origin {0:?}")]
    Origin(Pos),
    /// A block read was unavailable.
    #[error("missing column block {0:?}")]
    Read(Pos),
}

#[derive(Debug, Clone, Copy)]
enum Allowed {
    Air,
    AirOrWater(StateId),
    WaterPair(StateId),
}

impl Allowed {
    fn test(self, world: &impl OreWorld, states: &states::States, at: Pos) -> Result<bool, Error> {
        let read = |pos| {
            let id = world.block(pos).ok_or(Error::Read(pos))?;
            Ok::<_, Error>(states.get(id)?)
        };
        let block = read(at)?;
        Ok(match self {
            Self::Air => block.has(states::AIR),
            Self::AirOrWater(water) => block.has(states::AIR) || block.default == water,
            Self::WaterPair(water) => {
                let [x, y, z] = at;
                block.default == water && read([x, y + 1, z])?.default == water
            }
        })
    }
}

#[derive(Debug)]
struct Layer {
    height: Height,
    provider: Provider,
}

#[derive(Debug)]
struct Column {
    layers: Vec<Layer>,
    step: i32,
    allowed: Allowed,
    tip: bool,
}

impl Column {
    fn place(
        &self,
        world: &mut impl OreWorld,
        states: &states::States,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let mut samples = [0; 2];
        let mut total = 0;
        for (height, layer) in samples.iter_mut().zip(&self.layers) {
            *height = layer.height.sample(random)?;
            total += *height;
        }
        if total == 0 {
            return Ok(false);
        }
        let [x, y, z] = at;
        for distance in 1..=total {
            let ahead = [x, y + distance * self.step, z];
            if !self.allowed.test(world, states, ahead)? {
                trim(&mut samples, total - distance + 1, self.tip);
                break;
            }
        }
        let mut current = at;
        for (height, layer) in samples.into_iter().zip(&self.layers) {
            for _ in 0..height {
                let state = layer.provider.sample(random)?;
                world.set_block(current, state)?;
                current[1] += self.step;
            }
        }
        Ok(true)
    }
}

// All stock columns have one or two layers. A one-layer profile has
// a zero-length tip, so either trim order gives the same answer.
fn trim(heights: &mut [i32; 2], mut excess: i32, prioritize_tip: bool) {
    let order = if prioritize_tip { [0, 1] } else { [1, 0] };
    for i in order {
        let cut = heights[i].min(excess);
        heights[i] -= cut;
        excess -= cut;
    }
}

/// Compiled configured block columns and their live state predicates.
#[derive(Debug)]
pub struct Columns {
    features: BTreeMap<String, Column>,
    states: states::States,
}

impl Columns {
    /// Resolve registered and inline columns from the same verified cache,
    /// block registry and branch graph.
    ///
    /// # Errors
    ///
    /// Rejects missing resources, unsupported placement predicates or
    /// malformed layers. Supports one or two layers of at most 32 blocks each.
    pub fn load(data: &DataPack, blocks: &BlockRegistry, graph: &Branches) -> Result<Self, Error> {
        let mut features = BTreeMap::new();
        for leaf in graph
            .terminals()
            .filter(|leaf| leaf.kind == "minecraft:block_column")
        {
            let column = Column::parse(data, blocks, leaf.definition)?;
            features.insert(leaf.id.to_owned(), column);
        }
        Ok(Self {
            features,
            states: states::States::load(data, blocks)?,
        })
    }

    /// Whether the supplied configured ID names a supported block column.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.features.contains_key(id)
    }

    /// Place one configured column at an absolute X, Y, Z position using the
    /// current counted stream. The return value reports whether the sampled
    /// height was positive, before truncation against the neighborhood.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs, near-overflow Y positions, unavailable neighbors
    /// or failed writes. Earlier writes and draws remain on failure.
    pub fn place(
        &self,
        world: &mut impl OreWorld,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let column = self
            .features
            .get(id)
            .ok_or_else(|| Error::Unknown(id.into()))?;
        // Two layers, each capped at 32, plus the kelp water lookahead.
        if !(i32::MIN + 65..=i32::MAX - 65).contains(&at[1]) {
            return Err(Error::Origin(at));
        }
        column.place(world, &self.states, at, random)
    }
}
