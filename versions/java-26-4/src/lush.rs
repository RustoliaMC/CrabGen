//! Vegetation patches and root systems in the normal Java 26.4 Overworld.
//!
//! Supply the same placement graph and random stream as the calling feature.
//! Each nested placement sees changes from its parent and earlier children.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_java_26_4::{branches::Branches, decoration::Modifiers, lush::Lush};
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let modifiers = Modifiers::with_blocks(&data, &blocks)?;
//! let graph = Branches::load(&data, &blocks, &modifiers)?;
//! let lush = Lush::load(&data, &blocks, &graph)?;
//! assert!(lush.supports("minecraft:rooted_azalea_tree"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod config;
mod order;
mod patch;
mod roots;
mod states;
#[cfg(test)]
mod tests;

use crate::{
    branches::Branches,
    decoration, heightmaps,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use patch::Patch;
use roots::Root;
use states::{Cell, Palette};
use std::collections::BTreeMap;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// A malformed profile, invalid origin or failed live world operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A block or required property was unavailable.
    #[error(transparent)]
    State(#[from] crabgen_data::blocks::Error),
    /// A block predicate could not be constructed.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A block tag was unavailable.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// A profile included an unsupported or malformed field.
    #[error("invalid patch or root field {0}")]
    Field(&'static str),
    /// No supported configured terminal has the given ID.
    #[error("unknown patch or root {0}")]
    Unknown(String),
    /// A position was too close to the integer limits for offsets.
    #[error("invalid patch or root origin {0:?}")]
    Origin(Pos),
    /// A block read failed.
    #[error("unavailable block at {0:?}")]
    Read(Pos),
    /// A root required a current world surface height.
    #[error("unavailable surface height at {0:?}")]
    Height([i32; 2]),
    /// An invalid random draw was requested.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A write failed.
    #[error(transparent)]
    World(#[from] ores::Error),
}

#[derive(Debug)]
enum Algorithm {
    Patch(Patch),
    Root(Root),
}

#[derive(Debug)]
struct Profile {
    algorithm: Algorithm,
    child: String,
}

/// Immutable patch and root profiles shared across generation workers.
#[derive(Debug)]
pub struct Lush {
    profiles: BTreeMap<String, Profile>,
    palette: Palette,
}

impl Lush {
    /// Resolve the five patches and two root systems in the 26.4 Overworld.
    ///
    /// # Errors
    ///
    /// Rejects invalid definitions, states, tags or missing nested placements.
    pub fn load(
        data: &DataPack,
        blocks: &BlockRegistry,
        branches: &Branches,
    ) -> Result<Self, Error> {
        Ok(Self {
            profiles: config::profiles(blocks, branches)?,
            palette: Palette::load(data, blocks)?,
        })
    }

    /// Whether the configured terminal is a supported patch or root system.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.profiles.contains_key(id)
    }

    /// Attempt a patch or root system at absolute block coordinates X, Y, Z.
    /// Pass the nested placed ID to [`Branches::visit_placed`] from the
    /// callback. Keep the same stream and world throughout recursive calls.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and unsafe coordinate ranges. Propagates the
    /// first world or callback error, leaving earlier changes in the world.
    pub fn place<W: OreWorld, E: From<Error>>(
        &self,
        world: &mut W,
        id: &str,
        at: Pos,
        random: &mut Random,
        child: impl FnMut(&mut W, &str, Pos, &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E> {
        let feature = self
            .profiles
            .get(id)
            .ok_or_else(|| Error::Unknown(id.into()))?;
        if at
            .iter()
            .any(|n| !(i32::MIN + 320..=i32::MAX - 320).contains(n))
        {
            return Err(Error::Origin(at).into());
        }
        let mut attempt = Attempt {
            world,
            random,
            palette: &self.palette,
            name: &feature.child,
            child,
        };
        match &feature.algorithm {
            Algorithm::Patch(profile) => attempt.patch(profile, at),
            Algorithm::Root(profile) => attempt.roots(profile, at),
        }
    }
}

struct Attempt<'a, W, F> {
    world: &'a mut W,
    random: &'a mut Random,
    palette: &'a Palette,
    name: &'a str,
    child: F,
}

fn up([x, y, z]: Pos, n: i32) -> Pos {
    [x, y + n, z]
}

impl<W: OreWorld, F> Attempt<'_, W, F> {
    fn read(&self, at: Pos) -> Result<Cell, Error> {
        let id = self.world.block(at).ok_or(Error::Read(at))?;
        self.palette.get(id)
    }

    fn write(&mut self, at: Pos, state: StateId) -> Result<(), Error> {
        Ok(self.world.set_block(at, state)?)
    }

    fn place_child<E>(&mut self, at: Pos) -> Result<bool, E>
    where
        F: FnMut(&mut W, &str, Pos, &mut Random) -> Result<bool, E>,
    {
        (self.child)(self.world, self.name, at, self.random)
    }
}
