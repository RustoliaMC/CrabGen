//! Initial bonus chest placement in a decorated Java 26.4 Overworld.
//!
//! Place once after final global spawn selection and before encoding lights.
//! [`crate::neighborhood::Features::place_bonus`] updates live maps, torches
//! in adjacent chunks and the chest's block entity in the center chunk.
//! Vanilla's level stream is initialized independently of the world seed.
//! Use [`random`] for reproducible runs or supply a captured stream.

mod support;
#[cfg(test)]
mod tests;

use crate::{
    decoration::{self, HeightSource},
    heightmaps::{self, Kind},
    neighborhood,
    ores::{self, OreWorld},
};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use crabgen_worldgen::random::{InvalidBound, LegacyRandom, PositionalRandom, RandomSource};

type Pos = [i32; 3];

/// Vanilla spawn bonus chest loot table. Inventory generation is deferred.
pub const LOOT: &str = "minecraft:chests/spawn_bonus_chest";

/// The input window, data cache or placement stream was invalid.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Registry input failed to load.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Inconsistent height or block predicates.
    #[error(transparent)]
    Heights(#[from] heightmaps::Error),
    /// Missing placement states.
    #[error(transparent)]
    State(#[from] decoration::Error),
    /// Incomplete, misordered or mixed-seed input.
    #[error(transparent)]
    Neighborhood(#[from] neighborhood::Error),
    /// A required write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
    /// A random bound was invalid.
    #[error(transparent)]
    Random(#[from] InvalidBound),
    /// Invalid registry or feature field.
    #[error("invalid bonus chest field {0}")]
    Field(&'static str),
    /// Spawn does not belong to the supplied center chunk.
    #[error("bonus chest window does not contain spawn {0:?} at its center")]
    Spawn(Pos),
    /// A required live state was unavailable.
    #[error("missing bonus chest input at {0:?}")]
    Read(Pos),
}

/// Ordered placement outcome. No inventory rolls occur during this operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Absolute chest block coordinates.
    pub at: Pos,
    /// Signed loot seed saved on the chest.
    pub loot_seed: i64,
    /// Absolute coordinates of surviving torch placements in write order.
    pub torches: Vec<Pos>,
}

/// Reproducible application substitute for the runtime-unique level stream.
/// The world seed and final global spawn fully determine this independent key.
#[must_use]
pub fn random(seed: i64, [x, y, z]: Pos) -> LegacyRandom {
    LegacyRandom::new(seed)
        .fork_positional()
        .by_name("crabgen:bonus_chest")
        .fork_positional()
        .at(x, y, z)
}

/// Prepared chest, torch and stationary collision predicates.
#[derive(Debug)]
pub struct BonusChest {
    chest: StateId,
    torch: StateId,
    states: Box<[support::Flags]>,
}

impl BonusChest {
    /// Prepare the stock spawn feature from the same registry as terrain.
    ///
    /// # Errors
    ///
    /// Rejects missing resources and malformed block or feature definitions.
    pub fn new(data: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let rule = data.worldgen("feature", "bonus_chest")?;
        if rule["type"] != "minecraft:bonus_chest" {
            return Err(Error::Field("type"));
        }
        let lookup = |name| blocks.default_state(name).ok_or(Error::Field(name));
        Ok(Self {
            chest: lookup("chest")?,
            torch: lookup("torch")?,
            states: support::load(data, blocks)?,
        })
    }

    fn flags(&self, world: &impl OreWorld, at: Pos) -> Result<support::Flags, Error> {
        let state = world.block(at).ok_or(Error::Read(at))?;
        self.states
            .get(usize::from(state.get()))
            .copied()
            .ok_or(Error::Field("state"))
    }

    pub(crate) fn place<W: OreWorld>(
        &self,
        world: &mut W,
        chunk: [i32; 2],
        stream: &mut impl RandomSource,
        set_loot: impl FnOnce(&mut W, Pos, i64),
    ) -> Result<Option<Placed>, Error> {
        let xs = shuffle(chunk[0], stream)?;
        let zs = shuffle(chunk[1], stream)?;
        let kind = HeightSource::Live(Kind::MotionBlockingNoLeaves);
        for x in xs {
            for z in zs {
                let y = world
                    .height(kind, [x, z])
                    .filter(|y| (-64..=320).contains(y))
                    .ok_or(Error::Field("height"))?;
                // At the exclusive ceiling the level refuses the write.
                // Vanilla stops on that column without assigning a loot seed.
                if y == 320 {
                    return Ok(None);
                }
                let at = [x, y, z];
                if !self.flags(world, at)?.available {
                    continue;
                }
                world.set_block(at, self.chest)?;
                let loot_seed = stream.next_long();
                set_loot(world, at, loot_seed);
                let mut torches = Vec::with_capacity(4);
                for [dx, dz] in [[0, -1], [1, 0], [0, 1], [-1, 0]] {
                    let below = [x + dx, y - 1, z + dz];
                    if y > -64 && self.flags(world, below)?.supports {
                        let position = [x + dx, y, z + dz];
                        world.set_block(position, self.torch)?;
                        torches.push(position);
                    }
                }
                return Ok(Some(Placed {
                    at,
                    loot_seed,
                    torches,
                }));
            }
        }
        Ok(None)
    }
}

fn shuffle(chunk: i32, stream: &mut impl RandomSource) -> Result<[i32; 16], Error> {
    if !(-1_875_000..1_875_000).contains(&chunk) {
        return Err(Error::Field("chunk"));
    }
    let mut values = [0; 16];
    for (offset, item) in (0..).zip(&mut values) {
        *item = chunk * 16 + offset;
    }
    for end in (1..16_u8).rev() {
        let j = usize::try_from(stream.next_int_bound(i32::from(end) + 1)?)
            .map_err(|_| Error::Field("shuffle"))?;
        if j > usize::from(end) {
            return Err(Error::Field("shuffle"));
        }
        values.swap(usize::from(end), j);
    }
    Ok(values)
}
