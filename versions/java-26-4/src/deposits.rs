//! Normal Overworld disks and fluid springs for Java 26.4.
//!
//! These configured features use live neighborhood state. Their postprocessing
//! and pending fluid ticks belong to the world being generated. They must
//! not advance gameplay time.

mod config;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, states},
    ores::{self, OreWorld},
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use std::collections::BTreeMap;

type Pos = [i32; 3];

/// Source fluid scheduled by a spring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fluid {
    /// `minecraft:water`.
    Water,
    /// `minecraft:lava`.
    Lava,
}

/// Failure to load, resolve or write a disk or spring.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Required cache data could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// An exact block state was not found in the pinned registry.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// A modifier, tag or block predicate failed.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// A block could not be written.
    #[error(transparent)]
    World(#[from] ores::Error),
    /// A bounded random draw failed.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A required field was absent, unsupported or out of range.
    #[error("invalid deposit field {0}")]
    Field(&'static str),
    /// No supported configured feature has this ID.
    #[error("unknown disk or spring {0}")]
    Unknown(String),
    /// A neighborhood offset would overflow integer coordinates.
    #[error("invalid disk or spring origin {0:?}")]
    Origin(Pos),
    /// A live state was unavailable.
    #[error("missing block during disk or spring placement at {0:?}")]
    Read(Pos),
    /// A postprocessing marker could not be recorded.
    #[error("could not mark block for postprocessing at {0:?}")]
    Postprocessing(Pos),
    /// A pending fluid tick could not be recorded.
    #[error("could not schedule fluid tick at {0:?}")]
    Tick(Pos),
}

/// A writable block view with callbacks for deferred processing.
/// All coordinates are absolute block X, Y, Z.
pub trait DepositWorld: OreWorld {
    /// Flag an existing block for postprocessing after generation.
    ///
    /// # Errors
    ///
    /// Return [`Error::Postprocessing`] if the destination is unavailable.
    fn mark_postprocessing(&mut self, at: [i32; 3]) -> Result<(), Error>;

    /// Persist a pending fluid update with a delay in game ticks.
    /// The stock springs here use a delay of zero and normal priority.
    ///
    /// # Errors
    ///
    /// Return [`Error::Tick`] if the pending update cannot be recorded.
    fn schedule_fluid_tick(&mut self, at: [i32; 3], fluid: Fluid, delay: u32) -> Result<(), Error>;
}

#[derive(Debug)]
enum Provider {
    Constant(StateId),
    Surface {
        covered: StateId,
        open: StateId,
    },
    Support {
        air: StateId,
        stable: StateId,
        falling: StateId,
    },
}

#[derive(Debug)]
struct Disk {
    radius: [i32; 2],
    half_height: i32,
    targets: Vec<StateId>,
    provider: Provider,
}

#[derive(Debug)]
struct Spring {
    fluid: Fluid,
    block: StateId,
    valid: Vec<StateId>,
}

#[derive(Debug)]
enum Feature {
    Disk(Disk),
    Spring(Spring),
}

/// Immutable configured features and block predicates for a verified cache.
#[derive(Debug)]
pub struct Deposits {
    features: BTreeMap<String, Feature>,
    states: states::States,
    void_air: StateId,
}

impl Deposits {
    /// Whether this namespaced configured feature ID is handled here.
    #[must_use]
    pub fn supports(&self, configured_id: &str) -> bool {
        self.features.contains_key(configured_id)
    }

    /// Apply one configured feature without reseeding the supplied stream.
    /// Returns true if the feature requested any writes, including writing
    /// clay over existing clay.
    ///
    /// ```no_run
    /// use crabgen_java_26_4::{
    ///     decoration::{Entry, Modifiers},
    ///     deposits::{DepositWorld, Deposits, Error},
    /// };
    /// use crabgen_worldgen::random::{WorldgenRandom, Xoroshiro};
    ///
    /// fn run_slot(
    ///     features: &Deposits, modifiers: &Modifiers, entry: Entry<'_>,
    ///     chunk: [i32; 2], world: &mut impl DepositWorld,
    ///     stream: &mut WorldgenRandom<Xoroshiro>,
    /// ) -> Result<bool, Error> {
    ///     modifiers.visit(entry, chunk, stream, world, |world, id, at, random| {
    ///         features.place(world, id, at, random)
    ///     })
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Rejects unknown IDs and invalid origins before drawing. A failed
    /// read or callback stops placement. Earlier effects remain visible.
    pub fn place(
        &self,
        world: &mut impl DepositWorld,
        configured_id: &str,
        at: [i32; 3],
        random: &mut WorldgenRandom<Xoroshiro>,
    ) -> Result<bool, Error> {
        let feature = self
            .features
            .get(configured_id)
            .ok_or_else(|| Error::Unknown(configured_id.to_owned()))?;
        if at
            .iter()
            .any(|v| !(i32::MIN + 8..=i32::MAX - 8).contains(v))
        {
            return Err(Error::Origin(at));
        }
        match feature {
            Feature::Spring(spec) => self.spring(world, at, spec),
            Feature::Disk(spec) => {
                let [min, max] = spec.radius;
                let radius = min + random.next_int_bound(max - min + 1)?;
                self.disk(world, at, spec, radius)
            }
        }
    }

    fn read(&self, world: &impl DepositWorld, at: Pos) -> Result<states::Info, Error> {
        let id = if (-64..=319).contains(&at[1]) {
            world.block(at).ok_or(Error::Read(at))?
        } else {
            self.void_air
        };
        Ok(self.states.get(id)?)
    }

    fn output(
        &self,
        world: &impl DepositWorld,
        [x, y, z]: Pos,
        provider: &Provider,
    ) -> Result<StateId, Error> {
        Ok(match *provider {
            Provider::Constant(state) => state,
            Provider::Surface { covered, open } => {
                if self
                    .read(world, [x, y + 1, z])?
                    .has(states::SOLID | states::WATER_SOURCE)
                {
                    covered
                } else {
                    open
                }
            }
            Provider::Support {
                air,
                stable,
                falling,
            } => {
                // Sandstone checks only the air block, not cave or void air.
                if self.read(world, [x, y - 1, z])?.default == air {
                    stable
                } else {
                    falling
                }
            }
        })
    }

    fn disk(
        &self,
        world: &mut impl DepositWorld,
        [x, y, z]: Pos,
        spec: &Disk,
        radius: i32,
    ) -> Result<bool, Error> {
        let mut wrote = false;
        // BlockPos.betweenClosed varies X fastest, then each column is
        // searched downwards from the upper inclusive endpoint.
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let mut previous = false;
                for by in (y - spec.half_height..=y + spec.half_height).rev() {
                    let at = [x + dx, by, z + dz];
                    if !spec.targets.contains(&self.read(world, at)?.default) {
                        previous = false;
                        continue;
                    }
                    let output = self.output(world, at, &spec.provider)?;
                    world.set_block(at, output)?;
                    if !previous {
                        mark_above(world, at, &self.states)?;
                    }
                    previous = true;
                    wrote = true;
                }
            }
        }
        Ok(wrote)
    }

    fn spring(&self, world: &mut impl DepositWorld, at: Pos, spec: &Spring) -> Result<bool, Error> {
        let [x, y, z] = at;
        let valid = |state: states::Info| spec.valid.contains(&state.default);
        if !valid(self.read(world, [x, y + 1, z])?) || !valid(self.read(world, [x, y - 1, z])?) {
            return Ok(false);
        }
        let current = self.read(world, at)?;
        if !current.has(states::AIR) && !valid(current) {
            return Ok(false);
        }
        let mut rocks = 0;
        let mut holes = 0;
        for pos in [
            [x - 1, y, z],
            [x + 1, y, z],
            [x, y, z - 1],
            [x, y, z + 1],
            [x, y - 1, z],
        ] {
            let state = self.read(world, pos)?;
            rocks += i32::from(valid(state));
            holes += i32::from(state.has(states::AIR));
        }
        if rocks != 4 || holes != 1 {
            return Ok(false);
        }
        world.set_block(at, spec.block)?;
        world.schedule_fluid_tick(at, spec.fluid, 0)?;
        Ok(true)
    }
}

/// Explicit post-processing used by both disk and lake features. Stop
/// at the first air block, including void air beyond the build limit.
pub(crate) fn mark_above(
    world: &mut impl DepositWorld,
    [x, y, z]: Pos,
    states: &states::States,
) -> Result<(), Error> {
    for at in [[x, y + 1, z], [x, y + 2, z]] {
        if !(-64..320).contains(&at[1]) {
            break;
        }
        let id = world.block(at).ok_or(Error::Read(at))?;
        if states.get(id)?.has(states::AIR) {
            break;
        }
        world.mark_postprocessing(at)?;
    }
    Ok(())
}
