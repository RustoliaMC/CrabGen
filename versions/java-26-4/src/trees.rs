//! Configured tree growth in the normal Java 26.4 Overworld.
//!
//! Each attempt shares the placement stream. Build the trunk and canopy
//! before running decorators, propagating distances and updating shape edges.
//! All positions and callbacks use absolute block X, Y, Z.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_java_26_4::{branches::Branches, decoration::Modifiers, trees::Trees};
//!
//! let data = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&data)?;
//! let modifiers = Modifiers::with_blocks(&data, &blocks)?;
//! let graph = Branches::load(&data, &blocks, &modifiers)?;
//! let trees = Trees::load(&data, &blocks, &graph)?;
//! assert!(trees.supports("minecraft:spruce"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bamboo;
mod cherry;
mod config;
mod dark_oak;
mod decorators;
mod fallen;
mod foliage;
mod giant;
mod mangrove;
mod moss;
mod mushroom;
mod pale;
mod poplar;
mod shape;
mod shelves;
mod states;
#[cfg(test)]
mod tests;
mod trunk;
mod vines;

use crate::feature_values::Weighted;
use crate::{
    branches::Branches,
    decoration,
    deposits::{self, DepositWorld},
    heightmaps, ores,
    simple_blocks::{self, SimpleWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use decorators::Decorator;
use fallen::Fallen;
use foliage::Crown;
use states::{Cell, Rules};
use std::collections::BTreeMap;
use trunk::{Logs, Trunk};

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// A malformed definition, missing dependency or failed tree operation.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required resource is missing.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A block state was missing or invalid.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// An associated block tag failed to load.
    #[error(transparent)]
    Tag(#[from] heightmaps::Error),
    /// A block predicate failed to load.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A draw rejected its bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A block update failed.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// A liquid or postprocessing request failed.
    #[error(transparent)]
    Deferred(#[from] deposits::Error),
    /// A block tick could not be recorded.
    #[error(transparent)]
    Tick(#[from] simple_blocks::Error),
    /// A field was malformed or outside the supported profiles.
    #[error("invalid tree field {0}")]
    Field(&'static str),
    /// No supported configured tree has this ID.
    #[error("unknown configured tree {0}")]
    Unknown(String),
    /// A position was too near the integer limits for offsets.
    #[error("invalid tree origin {0:?}")]
    Origin(Pos),
    /// A block read failed.
    #[error("missing tree neighbor {0:?}")]
    Read(Pos),
    /// A block write failed.
    #[error("could not place tree state at {0:?}")]
    Write(Pos),
    /// A bee nest could not store its occupants.
    #[error("could not store generated bees at {0:?}")]
    BeeNest(Pos),
    /// The host could not run the pale moss patch from a tree decorator.
    #[error("could not place pale moss patch at {0:?}")]
    PalePatch(Pos),
}

/// Live block writes, pending updates and block entities needed during growth.
pub trait TreeWorld: SimpleWorld + DepositWorld {
    /// Write one state with its original flags. Known-shape writes use 19,
    /// fallen logs and giant mushrooms use 3 and edge updates use 2.
    ///
    /// # Errors
    ///
    /// Return [`Error::Write`] when the write cannot be applied.
    fn set_tree_block(&mut self, at: Pos, state: StateId, flags: u8) -> Result<(), Error>;

    /// Store the generated bees in a nest at this position. Each entry
    /// records ticks already spent in the nest, with a minimum stay of 600.
    ///
    /// # Errors
    ///
    /// Return [`Error::BeeNest`] if the block entity cannot be created.
    fn bee_nest(&mut self, at: Pos, ticks_in_hive: &[u16]) -> Result<(), Error>;

    /// Run the configured `minecraft:pale_moss_patch` on this same world
    /// and stream. A patch that places nothing is a successful callback.
    ///
    /// # Errors
    ///
    /// Return [`Error::PalePatch`] when the nested feature is unavailable.
    fn pale_patch(&mut self, at: Pos, _random: &mut Random) -> Result<(), Error> {
        Err(Error::PalePatch(at))
    }
}

#[derive(Debug, Clone, Copy)]
enum Size {
    Fixed(i32),
    Uniform(i32, i32),
}

impl Size {
    fn sample(self, rng: &mut Random) -> Result<i32, Error> {
        Ok(match self {
            Self::Fixed(n) => n,
            Self::Uniform(min, max) => min + rng.next_int_bound(max - min + 1)?,
        })
    }
}

#[derive(Debug)]
struct Clearance {
    ignore_vines: bool,
    limit: i32,
    lower: i32,
    middle: Option<(i32, i32)>,
    upper: i32,
    clip: Option<i32>,
}

#[derive(Debug)]
enum Leaves {
    Fixed([StateId; 2]),
    Weighted(Weighted<[StateId; 2]>),
}

#[derive(Debug)]
struct Tree {
    height: [i32; 3],
    clearance: Clearance,
    trunk: Trunk,
    logs: Logs,
    ground: Option<StateId>,
    leaves: Leaves,
    crown: Crown,
    decorators: Vec<Decorator>,
}

#[derive(Debug)]
enum Profile {
    Bamboo(f32),
    Standing(Tree),
    Fallen(Fallen),
    Mushroom(mushroom::Mushroom),
}

/// Compiled configured tree terminals and block rules shared across workers.
#[derive(Debug)]
pub struct Trees {
    features: BTreeMap<String, Profile>,
    rules: Rules,
}

impl Trees {
    /// Compile supported tree profiles from the same verified registry and
    /// nested feature graph. Use [`Self::supports`] before dispatch.
    ///
    /// # Errors
    ///
    /// Rejects malformed configurations, tags or invalid output states.
    pub fn load(data: &DataPack, blocks: &BlockRegistry, graph: &Branches) -> Result<Self, Error> {
        Ok(Self {
            features: config::profiles(data, blocks, graph)?,
            rules: Rules::load(data, blocks)?,
        })
    }

    /// Whether this configured terminal has an implemented profile.
    #[must_use]
    pub fn supports(&self, id: &str) -> bool {
        self.features.contains_key(id)
    }

    /// Attempt one configured tree at the supplied block coordinates.
    /// Uses the current counted feature stream without reseeding.
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and near-overflow positions. Live operations
    /// propagate the first error. Discard partial writes before retrying.
    pub fn place(
        &self,
        world: &mut impl TreeWorld,
        id: &str,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let profile = self
            .features
            .get(id)
            .ok_or_else(|| Error::Unknown(id.into()))?;
        if at
            .iter()
            .any(|p| !(i32::MIN + 128..=i32::MAX - 128).contains(p))
        {
            return Err(Error::Origin(at));
        }
        let mut attempt = Attempt {
            world,
            random,
            rules: &self.rules,
            logs: Vec::new(),
            foliage: Vec::new(),
            extras: Vec::new(),
        };
        match profile {
            Profile::Bamboo(chance) => attempt.bamboo(at, *chance),
            Profile::Standing(tree) => attempt.grow(tree, at),
            Profile::Fallen(tree) => attempt.fallen(tree, at),
            Profile::Mushroom(mushroom) => attempt.mushroom(mushroom, at),
        }
    }
}

struct Attempt<'a, W> {
    world: &'a mut W,
    random: &'a mut Random,
    rules: &'a Rules,
    logs: Vec<Pos>,
    foliage: Vec<Pos>,
    extras: Vec<Pos>,
}

fn up([x, y, z]: Pos, n: i32) -> Pos {
    [x, y + n, z]
}

impl<W: TreeWorld> Attempt<'_, W> {
    fn read(&self, at: Pos) -> Result<Cell, Error> {
        let id = self.world.block(at).ok_or(Error::Read(at))?;
        self.rules.get(id)
    }

    fn clearance(&self, tree: &Tree, [x, y, z]: Pos, height: i32) -> Result<i32, Error> {
        let space = &tree.clearance;
        for dy in 0..=height + 1 {
            let radius = if dy < space.limit {
                space.lower
            } else if let Some((upper_limit, middle)) = space.middle
                && dy < height - upper_limit
            {
                middle
            } else {
                space.upper
            };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let block = self.read([x + dx, y + dy, z + dz])?;
                    let open = block.free()
                        || (matches!(tree.trunk, Trunk::Mangrove(_)) && block.mangrove_space());
                    if !open || (!space.ignore_vines && block.vine()) {
                        return Ok(dy - 2);
                    }
                }
            }
        }
        Ok(height)
    }

    fn trunk_block(&mut self, at: Pos, id: StateId) -> Result<(), Error> {
        if !self.logs.contains(&at) {
            self.logs.push(at);
        }
        self.world.set_tree_block(at, id, 19)
    }

    fn log(&mut self, at: Pos, id: StateId) -> Result<bool, Error> {
        if !self.read(at)?.valid() {
            return Ok(false);
        }
        self.trunk_block(at, id)?;
        Ok(true)
    }

    fn grow(&mut self, tree: &Tree, origin: Pos) -> Result<bool, Error> {
        let [base, a, b] = tree.height;
        let wanted =
            base + self.random.next_int_bound(a + 1)? + self.random.next_int_bound(b + 1)?;
        let canopy = tree.crown.dimensions(wanted, self.random)?;
        let at = match tree.trunk {
            Trunk::Mangrove(profile) => up(origin, profile.offset.sample(self.random)?),
            _ => origin,
        };
        if origin[1] < -63 || at[1] + wanted + 1 > 320 {
            return Ok(false);
        }
        let height = self.clearance(tree, at, wanted)?;
        if height < wanted && tree.clearance.clip.is_none_or(|min| height < min) {
            return Ok(false);
        }
        let below = dark_oak::square(up(at, -1));
        let count = match tree.trunk {
            Trunk::Mangrove(profile) => {
                if !self.roots(origin, at, profile)? {
                    return Ok(false);
                }
                0
            }
            Trunk::DarkOak | Trunk::Giant { .. } => 4,
            _ => 1,
        };
        for pos in below.into_iter().take(count) {
            if let Some(ground) = tree.ground {
                self.trunk_block(pos, ground)?;
            } else if !self.read(pos)?.protect_soil() {
                self.trunk_block(pos, self.rules.dirt)?;
            }
        }
        for crown in self.trunk(tree, at, height)? {
            self.canopy(tree, crown, canopy)?;
        }
        if self.logs.is_empty() && self.foliage.is_empty() {
            return Ok(false);
        }
        self.decorate(&tree.decorators)?;
        self.finish()?;
        Ok(true)
    }
}
