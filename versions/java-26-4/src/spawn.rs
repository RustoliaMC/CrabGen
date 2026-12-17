//! Global spawn selection for a fresh 26.4 normal Overworld.
//!
//! The climate origin is independent of chunk generation. Resolving the
//! actual spawn needs live decorated block states in a specific read order.
//! Player-specific respawn, collision correction and spawn radius are separate.

mod climate;
mod support;
#[cfg(test)]
mod tests;

use crate::heightmaps::{self, Kind};
use crabgen_data::{
    DataPack,
    blocks::{BlockRegistry, StateId},
};
use support::Floor;
pub(crate) use support::full_top;

/// Failure to resolve climate inputs, block predicates or a live volume.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The requested origin leaves no room for the candidate spiral.
    #[error("spawn search origin {0:?} is too close to the world limit")]
    Bounds([i32; 2]),
    /// Required noise settings were unavailable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Missing target axes, invalid range or unsupported density name.
    #[error("invalid normal 26.4 spawn target")]
    Target,
    /// Missing block or tag data during setup.
    #[error(transparent)]
    Heightmaps(#[from] heightmaps::Error),
    /// Invalid volume supplied by the reader.
    #[error("invalid spawn chunk {position:?}: {source}")]
    Chunk {
        /// Chunk X and Z.
        position: [i32; 2],
        /// Volume or registry failure.
        source: heightmaps::Error,
    },
}

/// A generator's climate-selected horizontal origin, before reading terrain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    block: [i32; 2],
}

impl Origin {
    /// Start the usual spiral in the chunk containing a requested block.
    /// The stock default instead uses [`Self::find`] to choose the origin.
    ///
    /// # Errors
    ///
    /// Rejects coordinates whose 11×11 candidate grid crosses the world limit.
    pub fn near(block: [i32; 2]) -> Result<Self, Error> {
        if block
            .into_iter()
            .any(|v| !(-29_999_904..29_999_904).contains(&v))
        {
            return Err(Error::Bounds(block));
        }
        Ok(Self { block })
    }

    /// Winning block X and Z, before converting to chunk coordinates.
    #[must_use]
    pub const fn block(self) -> [i32; 2] {
        self.block
    }

    /// First chunk to inspect, also the generator's structure origin.
    #[must_use]
    pub fn chunk(self) -> [i32; 2] {
        self.block.map(|v| v.div_euclid(16))
    }

    /// At most 121 chunks are needed. Stop at the first suitable column.
    pub fn candidates(self) -> impl ExactSizeIterator<Item = [i32; 2]> {
        let [x, z] = self.chunk();
        let (mut dx, mut dz) = (0, 0);
        let (mut vx, mut vz) = (0, -1);
        (0..121).map(move |_| {
            let point = [x + dx, z + dz];
            if dx == dz || (dx < 0 && dx == -dz) || (dx > 0 && dx == 1 - dz) {
                (vx, vz) = (-vz, vx);
            }
            dx += vx;
            dz += vz;
            point
        })
    }

    fn first<E>(
        self,
        mut candidate: impl FnMut([i32; 2]) -> Result<Option<[i32; 3]>, E>,
    ) -> Result<Spawn, E> {
        for (index, position) in self.candidates().enumerate() {
            if let Some(block) = candidate(position)? {
                return Ok(Spawn {
                    block,
                    inspected: index + 1,
                    fallback: false,
                });
            }
        }
        let [x, z] = self.chunk();
        Ok(Spawn {
            block: [x * 16 + 8, 64, z * 16 + 8],
            inspected: 121,
            fallback: true,
        })
    }
}

/// Global spawn for the level metadata. Stock uses zero pitch and yaw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spawn {
    /// Absolute X, Y and Z.
    pub block: [i32; 3],
    /// Number of candidate chunks requested from the reader.
    pub inspected: usize,
    /// True when no column passed and vanilla retained the origin fallback.
    pub fallback: bool,
}

/// Block predicates for initial spawn on fresh, stationary terrain.
#[derive(Debug)]
pub struct Rules {
    heights: heightmaps::Rules,
    floors: Box<[Floor]>,
}

impl Rules {
    /// Prepare the 26.4 height, fluid and upward collision predicates.
    ///
    /// # Errors
    ///
    /// Requires the verified cache, block registry and matching motion tags.
    pub fn load(pack: &DataPack, blocks: &BlockRegistry) -> Result<Self, Error> {
        let heights = heightmaps::Rules::load(pack, blocks)?;
        let floors = support::load(blocks, &heights)?;
        Ok(Self { heights, floors })
    }

    /// Search live chunks in the server's order. The callback receives
    /// chunk X and Z and supplies the 98,304 decorated states of that chunk,
    /// X fastest, Z next, then Y ascending from −64 to 319. A callback can
    /// supply a borrowed slice from an existing cache or an owned buffer.
    ///
    /// # Errors
    ///
    /// Propagates the first reader failure. An incomplete or unrecognized
    /// chunk is an error even if a later candidate might pass.
    pub fn search<C: AsRef<[StateId]>, E: From<Error>>(
        &self,
        origin: Origin,
        mut read: impl FnMut([i32; 2]) -> Result<C, E>,
    ) -> Result<Spawn, E> {
        origin.first(|position| {
            let states = read(position)?;
            Ok(self.in_chunk(position, states.as_ref())?)
        })
    }

    fn in_chunk(&self, position: [i32; 2], states: &[StateId]) -> Result<Option<[i32; 3]>, Error> {
        let maps = self
            .heights
            .compute(states)
            .map_err(|source| Error::Chunk { position, source })?;
        for x in 0..16_u8 {
            for z in 0..16_u8 {
                let height = |kind| maps.get(kind).first_available(x, z).unwrap_or(-64);
                let column = usize::from(x) + 16 * usize::from(z);
                let found = support::scan(
                    height(Kind::MotionBlocking),
                    height(Kind::WorldSurface),
                    height(Kind::OceanFloor),
                    |y| {
                        let index = column + 256 * (y + 64).cast_unsigned() as usize;
                        self.floors[usize::from(states[index].get())]
                    },
                );
                if let Some(y) = found {
                    return Ok(Some([
                        position[0] * 16 + i32::from(x),
                        y,
                        position[1] * 16 + i32::from(z),
                    ]));
                }
            }
        }
        Ok(None)
    }
}
