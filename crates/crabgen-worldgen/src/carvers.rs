//! Raw cave and canyon masks for fresh terrain.
//!
//! A target chunk receives contributions from starts within eight chunks
//! on each horizontal axis. No neighboring terrain or mutable shared RNG is
//! needed. The terrain stage resolves materials and fluids separately.

mod config;
mod geometry;
mod paths;
#[cfg(test)]
mod tests;

use crate::random::{InvalidBound, LegacyRandom, RandomSource, WorldgenRandom};
use crabgen_data::DataPack;

use config::Entry;
pub use geometry::{cos, sin};

/// Invalid dimension input or a failed positional draw.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The verified snapshot is missing a required definition.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A carver provider is unsupported or outside the expected range.
    #[error("invalid carver parameter {0}")]
    Parameter(&'static str),
    /// The requested target chunk is outside the normal world bounds.
    #[error("chunk outside the supported carver bounds: {0:?}")]
    Bounds([i32; 2]),
    /// The underlying stream rejected a random integer bound.
    #[error(transparent)]
    Random(#[from] InvalidBound),
}

/// Immutable carver settings. The public constructor selects the stock Overworld.
///
/// ```no_run
/// use crabgen_data::DataPack;
/// use crabgen_worldgen::carvers::Carvers;
///
/// let data = DataPack::open("test/runs/data-dev/26.4")?;
/// let carvers = Carvers::new(12345, &data)?;
/// let mask = carvers.mask([-1, 0])?;
/// let carved = mask.contains([-1, 24, 3]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug)]
pub struct Carvers {
    angles: geometry::Angles,
    seed: i64,
    entries: Box<[Entry]>,
    limits: [i32; 2],
}

impl Carvers {
    /// Load the ordered start rules. Every normal Overworld biome
    /// uses the same ordered list, verified by the Java reference probe.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] for missing data or unsupported providers.
    pub fn new(seed: i64, data: &DataPack) -> Result<Self, Error> {
        Ok(Self {
            angles: geometry::Angles::for_data(data),
            seed,
            entries: Box::new(config::load(data)?),
            limits: [-62, 312],
        })
    }

    /// Load the Nether cave settings with their own vertical limits.
    ///
    /// # Errors
    /// Rejects missing or invalid Nether carver settings.
    pub fn nether(seed: i64, data: &DataPack) -> Result<Self, Error> {
        Ok(Self {
            angles: geometry::Angles::for_data(data),
            seed,
            entries: Box::new([config::nether(data)?]),
            limits: [2, 120],
        })
    }

    /// Compute a fresh mask at absolute chunk coordinates `[x, z]`.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] for an out-of-range chunk or an invalid random bound.
    pub fn mask(&self, [cx, cz]: [i32; 2]) -> Result<CarvingMask, Error> {
        let limit = -1_874_999..=1_874_998;
        if !limit.contains(&cx) || !limit.contains(&cz) {
            return Err(Error::Bounds([cx, cz]));
        }
        let mut mask = CarvingMask::new([cx * 16, cz * 16]);
        mask.limits = self.limits;
        mask.angles = self.angles;
        let mut rng = WorldgenRandom::new(LegacyRandom::new(0));
        for x in cx - 8..=cx + 8 {
            for z in cz - 8..=cz + 8 {
                for (index, entry) in (0_i64..).zip(&self.entries) {
                    rng.set_large_feature_seed(self.seed.wrapping_add(index), x, z);
                    if rng.next_float() <= entry.probability {
                        entry.carve(&mut rng, [x * 16, z * 16], &mut mask)?;
                    }
                }
            }
        }
        Ok(mask)
    }
}

/// A single 16 × 384 × 16 target chunk. Each vertical column has six
/// 64-bit words, with the lowest bit at Y = −64.
#[derive(Debug)]
pub struct CarvingMask {
    angles: geometry::Angles,
    origin: [i32; 2],
    limits: [i32; 2],
    columns: Box<[[u64; 6]]>,
    empty: bool,
}

impl CarvingMask {
    fn new(origin: [i32; 2]) -> Self {
        Self {
            origin,
            angles: geometry::Angles::Nearest,
            limits: [-62, 312],
            columns: vec![[0; 6]; 256].into_boxed_slice(),
            empty: true,
        }
    }

    /// True when no cave or canyon touched this chunk.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.empty
    }

    /// Test absolute block coordinates `[x, y, z]`. Returns false for
    /// any block outside this chunk or outside the normal height range.
    #[must_use]
    pub fn contains(&self, [x, y, z]: [i32; 3]) -> bool {
        let [x0, z0] = self.origin;
        if self.empty
            || !(x0..x0 + 16).contains(&x)
            || !(z0..z0 + 16).contains(&z)
            || !(-64..320).contains(&y)
        {
            return false;
        }
        let column = ((x - x0) * 16 + z - z0).cast_unsigned() as usize;
        let bit = (y + 64).cast_unsigned() as usize;
        self.columns[column][bit >> 6] & (1_u64 << (bit & 63)) != 0
    }
}
