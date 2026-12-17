//! Top-layer placement of snow and ice on live, decorated Overworld blocks.
//!
//! The 26.4 configured `minecraft:freeze_top_layer` feature draws no random
//! numbers. Run it only when selected by the decoration and modifier passes.

mod config;
#[cfg(test)]
mod tests;

use crate::{
    decoration::HeightSource,
    extensions::Temperature,
    heightmaps::{self, Kind},
    ores::{self, OreWorld},
};
use crabgen_data::blocks::StateId;
use std::collections::BTreeMap;

type Pos = [i32; 3];

/// Failure to prepare or place snow and ice.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required cache entry could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A material definition did not resolve.
    #[error(transparent)]
    Block(#[from] crabgen_data::blocks::Error),
    /// The block tags were invalid.
    #[error(transparent)]
    Tags(#[from] heightmaps::Error),
    /// A fixed temperature permutation could not be initialized.
    #[error(transparent)]
    Random(#[from] crabgen_worldgen::random::InvalidBound),
    /// Biome climate settings could not be decoded.
    #[error("invalid temperature or precipitation settings for {0}")]
    Climate(String),
    /// The requested origin leaves no room for the 16 × 16 footprint.
    #[error("invalid freeze origin {0:?}")]
    Origin(Pos),
    /// The live motion-blocking height was invalid or unavailable.
    #[error("invalid or missing MOTION_BLOCKING height at {0:?}")]
    Height([i32; 2]),
    /// The block biome was unavailable or did not resolve.
    #[error("missing or unknown freeze biome at {0:?}")]
    Biome(Pos),
    /// The supplied light level was invalid.
    #[error("invalid or missing freeze block light at {0:?}")]
    Light(Pos),
    /// A requested block state was unavailable or invalid.
    #[error("missing or unknown freeze state at {0:?}")]
    Read(Pos),
    /// A block write failed.
    #[error(transparent)]
    Write(#[from] ores::Error),
}

/// A live placement view that exposes the current block light.
pub trait FreezeWorld: OreWorld {
    /// Block light at absolute X, Y, Z in the range 0 through 15.
    /// Fresh chunks before initial lighting have no propagated block light.
    /// Override this for already lit inputs. Return `None` on missing data.
    fn block_light(&self, _at: [i32; 3]) -> Option<u8> {
        Some(0)
    }
}

#[derive(Debug, Clone, Copy)]
struct Climate {
    base: f32,
    frozen: bool,
    precipitation: bool,
}

#[derive(Debug, Clone, Copy)]
struct State {
    replaceable: bool,
    supports_snow: bool,
    snowy: Option<StateId>,
}

/// Immutable rules for a normal 26.4 Overworld. Reuse across workers.
#[derive(Debug)]
pub struct Freeze {
    temperature: Temperature,
    climates: BTreeMap<String, Climate>,
    states: Box<[State]>,
    water: StateId,
    ice: StateId,
    snow: StateId,
}

impl Freeze {
    /// Place the configured feature across 16 × 16 columns starting at the
    /// supplied block X and Z. Origin Y is ignored. All writes use update
    /// flags 2 and must be visible immediately. Returns true even if no
    /// block changed.
    ///
    /// # Errors
    ///
    /// Fails on missing or invalid live data or writes. Earlier successful
    /// writes remain in the caller's working set.
    pub fn place(&self, world: &mut impl FreezeWorld, origin: Pos) -> Result<bool, Error> {
        let [x, _, z] = origin;
        let east = x.checked_add(15).ok_or(Error::Origin(origin))?;
        let south = z.checked_add(15).ok_or(Error::Origin(origin))?;
        for x in x..=east {
            for z in z..=south {
                self.column(world, x, z)?;
            }
        }
        Ok(true)
    }

    fn column(&self, world: &mut impl FreezeWorld, x: i32, z: i32) -> Result<(), Error> {
        let y = world
            .height(HeightSource::Live(Kind::MotionBlocking), [x, z])
            .filter(|v| (-64..=320).contains(v))
            .ok_or(Error::Height([x, z]))?;
        let top = [x, y, z];
        let below = [x, y - 1, z];
        // Only one biome is sampled, but the two positions can differ in
        // temperature. Snow support sees the preceding water replacement.
        let climate = self.climate(world, top)?;
        if let Some(ice) = self.freezing_water(world, below, climate)? {
            world.set_block(below, ice)?;
        }
        if climate.precipitation
            && self.cold_and_dim(world, top, climate)?
            && self.read(world, top)?.1.replaceable
            && self.read(world, below)?.1.supports_snow
        {
            world.set_block(top, self.snow)?;
            if let Some(state) = self.read(world, below)?.1.snowy {
                world.set_block(below, state)?;
            }
        }
        Ok(())
    }

    fn climate(&self, world: &impl FreezeWorld, at: Pos) -> Result<Climate, Error> {
        world
            .biome(at)
            .and_then(|name| self.climates.get(name))
            .copied()
            .ok_or(Error::Biome(at))
    }

    // LakeFeature checks water at the origin level and samples the biome
    // at that same position. Both features disable the exposed-shore test.
    pub(crate) fn lake_ice(
        &self,
        world: &impl FreezeWorld,
        at: Pos,
    ) -> Result<Option<StateId>, Error> {
        self.freezing_water(world, at, self.climate(world, at)?)
    }

    fn freezing_water(
        &self,
        world: &impl FreezeWorld,
        at: Pos,
        climate: Climate,
    ) -> Result<Option<StateId>, Error> {
        let freezes =
            self.cold_and_dim(world, at, climate)? && self.read(world, at)?.0 == self.water;
        Ok(freezes.then_some(self.ice))
    }

    fn cold_and_dim(
        &self,
        world: &impl FreezeWorld,
        at: Pos,
        climate: Climate,
    ) -> Result<bool, Error> {
        if !(-64..320).contains(&at[1])
            || self.temperature.at(at, climate.base, climate.frozen) >= 0.15
        {
            return Ok(false);
        }
        match world.block_light(at) {
            Some(value @ 0..=15) => Ok(value < 10),
            _ => Err(Error::Light(at)),
        }
    }

    fn read(&self, world: &impl FreezeWorld, at: Pos) -> Result<(StateId, State), Error> {
        let id = world.block(at).ok_or(Error::Read(at))?;
        let state = self
            .states
            .get(usize::from(id.get()))
            .ok_or(Error::Read(at))?;
        Ok((id, *state))
    }
}
