//! Lava lakes and sulfur pools in the normal Java 26.4 Overworld.
//!
//! The two lava placements and the sulfur pool sequence use this shape. The caller
//! owns one live neighborhood and the counted, already positioned stream.

mod config;
mod shape;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, states},
    deposits::{self, DepositWorld},
    freeze::{self, Freeze, FreezeWorld},
    ores,
};
use crabgen_data::blocks::{BlockRegistry, StateId};
use crabgen_nbt::{Compound, Tag};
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
    /// A sulfur pool's final ice check failed.
    #[error(transparent)]
    Freeze(#[from] freeze::Error),
    /// Unsupported configuration.
    #[error("invalid 26.4 lake field {0}")]
    Field(&'static str),
    /// Invalid horizontal extent or origin above the normal world.
    #[error("invalid lake origin {0:?}")]
    Origin(Pos),
    /// A required block could not be read.
    #[error("missing lake block at {0:?}")]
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
    #[error("could not schedule lake block tick at {0:?}")]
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

#[derive(Debug, Clone, Copy)]
struct Materials {
    fluid: StateId,
    barrier: StateId,
    forbidden_wall: Option<StateId>,
}

/// Fresh block entity for a potent sulfur state, including its initial
/// waiting countdown. Other states have no potent sulfur entity.
pub(crate) fn potent_sulfur(blocks: &BlockRegistry, at: Pos, state: StateId) -> Option<Compound> {
    if blocks.state(state)?.name() != "minecraft:potent_sulfur" {
        return None;
    }
    let mut tag = crate::rooms::block_entity(at, "minecraft:potent_sulfur");
    tag.insert("countdown".into(), Tag::Int(-1));
    Some(tag)
}

/// Compiled material IDs, live-state predicates and protection tags.
#[derive(Debug)]
pub struct Lake {
    states: states::States,
    protected: BTreeSet<StateId>,
    unlined: BTreeSet<StateId>,
    lava: Materials,
    sulfur: Materials,
    cave_air: StateId,
    void_air: StateId,
}

impl Lake {
    /// Attempt the configured lava lake at an absolute block position.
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
        self.fill(world, at, random, self.lava)
    }

    /// Attempt the water lake at the start of the sulfur pool sequence.
    /// Use the live neighborhood biome and light after lining the pool.
    /// The later potent sulfur scan is a separate child of the sequence.
    ///
    /// # Errors
    ///
    /// Fails on invalid coordinates, unavailable blocks or biomes, or
    /// a rejected world operation. Discard partial changes on error.
    pub fn place_sulfur(
        &self,
        world: &mut (impl LakeWorld + FreezeWorld),
        at: Pos,
        random: &mut Random,
        freeze: &Freeze,
    ) -> Result<bool, Error> {
        if !self.fill(world, at, random, self.sulfur)? {
            return Ok(false);
        }
        let [x, y, z] = at;
        // Check the entire square at origin Y, including existing water
        // beyond the ellipsoids. The newly placed water is one layer lower.
        for dx in -8..8 {
            for dz in -8..8 {
                let pos = [x + dx, y, z + dz];
                if let Some(ice) = freeze.lake_ice(world, pos)?
                    && !self.protected.contains(&self.sulfur.fluid)
                {
                    world.set_block(pos, ice)?;
                }
            }
        }
        Ok(true)
    }

    fn fill(
        &self,
        world: &mut impl LakeWorld,
        at: Pos,
        random: &mut Random,
        materials: Materials,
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
                !state.has(states::SOLID) && id != materials.fluid
            };
            if invalid || materials.forbidden_wall == Some(state.default) {
                return Ok(false);
            }
        }
        for pos in shape.cells(Cell::Interior) {
            let (_, state) = self.read(world, pos)?;
            if self.protected.contains(&state.default) {
                continue;
            }
            if pos[1] < y {
                world.set_block(pos, materials.fluid)?;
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
                world.set_block(pos, materials.barrier)?;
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
