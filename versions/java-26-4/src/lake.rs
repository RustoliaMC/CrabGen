//! The normal 26.4 Overworld's configured `minecraft:lake_lava` feature.
//!
//! Surface and underground placement chains both dispatch here. The caller
//! owns one live neighborhood and the counted, already positioned stream.

mod config;
mod shape;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, states},
    deposits::{self, DepositWorld},
    ores,
};
use crabgen_data::blocks::StateId;
use crabgen_worldgen::random::{InvalidBound, RandomSource, WorldgenRandom, Xoroshiro};
use shape::{Cell, Shape};
use std::collections::BTreeSet;

type Pos = [i32; 3];
type Random = WorldgenRandom<Xoroshiro>;

/// Failure to compile a lake or apply its writes.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Required JSON could not be loaded.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Required state definitions did not resolve.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// The profile or placement chain could not be resolved.
    #[error(transparent)]
    Placement(#[from] decoration::Error),
    /// Missing or malformed protection tag.
    #[error(transparent)]
    Tags(#[from] crate::heightmaps::Error),
    /// Unsupported configuration.
    #[error("invalid 26.4 lava lake field {0}")]
    Field(&'static str),
    /// Invalid horizontal extent or origin above the normal world.
    #[error("invalid lava lake origin {0:?}")]
    Origin(Pos),
    /// A required block could not be read.
    #[error("missing lava lake block at {0:?}")]
    Read(Pos),
    /// The counted stream rejected a bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// A material write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// An explicit post-processing operation failed.
    #[error(transparent)]
    Mark(#[from] deposits::Error),
    /// A requested block tick could not be recorded.
    #[error("could not schedule lava lake block tick at {0:?}")]
    Tick(Pos),
}

/// A live feature neighborhood with deferred block ticks.
pub trait LakeWorld: DepositWorld {
    /// Request a normal priority tick for the block type of `state` at
    /// absolute X, Y, Z. Route by horizontal chunk even above the ceiling.
    /// A protochunk keeps the first tick per block type and position.
    ///
    /// # Errors
    ///
    /// Return [`Error::Tick`] when the destination is unavailable.
    fn schedule_block_tick(&mut self, at: Pos, state: StateId, delay: u32) -> Result<(), Error>;
}

/// Compiled material IDs, live-state predicates and protection tags.
#[derive(Debug)]
pub struct Lake {
    states: states::States,
    protected: BTreeSet<StateId>,
    unlined: BTreeSet<StateId>,
    lava: StateId,
    stone: StateId,
    cave_air: StateId,
    void_air: StateId,
}

impl Lake {
    /// Attempt the configured feature at an absolute block position.
    /// A rejected shape consumes its own draws but issues no writes.
    /// All writes use flags 2 and must be visible immediately.
    ///
    /// # Errors
    ///
    /// Aborts on an invalid footprint, missing block, unknown state or
    /// failed callback. Earlier successful effects remain visible.
    pub fn place(
        &self,
        world: &mut impl LakeWorld,
        at: Pos,
        random: &mut Random,
    ) -> Result<bool, Error> {
        let [x, y, z] = at;
        if y <= -60 {
            return Ok(false);
        }
        let extent = i32::MIN + 8..=i32::MAX - 7;
        if !extent.contains(&x) || !extent.contains(&z) || y > 320 {
            return Err(Error::Origin(at));
        }
        let shape = Shape::draw([x - 8, y - 4, z - 8], random)?;
        for pos in shape.cells(Cell::Wall) {
            let (id, state) = self.read(world, pos)?;
            let invalid = if pos[1] >= y {
                state.has(states::LIQUID)
            } else {
                !state.has(states::SOLID) && id != self.lava
            };
            if invalid {
                return Ok(false);
            }
        }
        for pos in shape.cells(Cell::Interior) {
            let (_, state) = self.read(world, pos)?;
            if self.protected.contains(&state.default) {
                continue;
            }
            if pos[1] < y {
                world.set_block(pos, self.lava)?;
            } else {
                // ProtoChunk discards writes beyond the build limit. The
                // feature still requests a tick after its attempted write.
                if pos[1] < 320 {
                    world.set_block(pos, self.cave_air)?;
                }
                world.schedule_block_tick(pos, self.cave_air, 0)?;
                deposits::mark_above(world, pos, &self.states)?;
            }
        }
        for pos in shape.cells(Cell::Wall) {
            // Draw before testing solidity or the barrier exclusion tag.
            if pos[1] >= y && random.next_int_bound(2)? == 0 {
                continue;
            }
            let (_, state) = self.read(world, pos)?;
            if state.has(states::SOLID) && !self.unlined.contains(&state.default) {
                world.set_block(pos, self.stone)?;
                deposits::mark_above(world, pos, &self.states)?;
            }
        }
        Ok(true)
    }

    fn read(&self, world: &impl LakeWorld, at: Pos) -> Result<(StateId, states::Info), Error> {
        let id = if at[1] >= 320 {
            self.void_air
        } else {
            world.block(at).ok_or(Error::Read(at))?
        };
        Ok((id, self.states.get(id)?))
    }
}
