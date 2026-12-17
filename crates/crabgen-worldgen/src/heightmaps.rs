//! Saved heightmaps for full Java Edition chunks.
//!
//! Load predicates once per block registry, then share them across workers.
//! A height is the first available Y above the highest matching block.
//! Packed NBT values are relative to the bottom of the dimension.
//!
//! ```no_run
//! use crabgen_data::{DataPack, blocks::BlockRegistry};
//! use crabgen_worldgen::heightmaps::{Kind, Rules, VOLUME};
//!
//! let pack = DataPack::open("test/runs/data-dev/26.4")?;
//! let blocks = BlockRegistry::load(&pack)?;
//! let rules = Rules::load(&pack, &blocks)?;
//! let air = blocks.default_state("air").ok_or("missing air")?;
//! let maps = rules.compute(&vec![air; VOLUME])?;
//! let surface = maps.get(Kind::WorldSurface);
//! assert_eq!(surface.first_available(0, 0), Some(-64));
//! assert_eq!(surface.packed(), [0; 37]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod predicates;

use crabgen_data::blocks::StateId;
pub use predicates::Predicates;
pub use predicates::tag;

const BOTTOM: i32 = -64;
const HEIGHT: u16 = 384;
const COLUMNS: usize = 16 * 16;
const BITS: usize = 9;
const PER_WORD: usize = 64 / BITS;
const WORDS: usize = COLUMNS.div_ceil(PER_WORD);

/// Block count in a full 16 × 384 × 16 Overworld chunk.
pub const VOLUME: usize = COLUMNS * HEIGHT as usize;

/// A heightmap stored in a full terrain record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Highest non-air block. Also the predicate for `WORLD_SURFACE_WG`.
    WorldSurface,
    /// Highest member of the motion tag. Also used for `OCEAN_FLOOR_WG`.
    OceanFloor,
    /// Highest motion-tagged block or nonempty fluid.
    MotionBlocking,
    /// Highest member of the no-leaves motion tag or nonempty fluid.
    MotionBlockingNoLeaves,
}

impl Kind {
    /// All four saved maps in predicate bit order.
    pub const ALL: [Self; 4] = [
        Self::WorldSurface,
        Self::OceanFloor,
        Self::MotionBlocking,
        Self::MotionBlockingNoLeaves,
    ];

    /// Field inside the saved `Heightmaps` compound.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::WorldSurface => "WORLD_SURFACE",
            Self::OceanFloor => "OCEAN_FLOOR",
            Self::MotionBlocking => "MOTION_BLOCKING",
            Self::MotionBlockingNoLeaves => "MOTION_BLOCKING_NO_LEAVES",
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Unsupported registry data, malformed chunk input or invalid saved values.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required tag resource could not be read.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// A referenced block tag was malformed or named an unknown block.
    #[error("invalid vanilla block tag {0}")]
    Tag(String),
    /// A block state ID is absent from the registry.
    #[error("unknown block state ID {0:?}")]
    UnknownState(StateId),
    /// The input must include every block, even empty sections.
    #[error("expected {VOLUME} Overworld states, got {0}")]
    Volume(usize),
    /// The Nether and End store sixteen sections.
    #[error("expected 65536 Nether or End states, got {0}")]
    Volume256(usize),
    /// Wrong number of non-straddling packed longs.
    #[error("expected {WORDS} packed heightmap longs, got {0}")]
    WordCount(usize),
    /// A saved column exceeded the selected build height.
    #[error("heightmap column {column} has invalid relative height {height}")]
    Height {
        /// Local column index, X + 16 × Z.
        column: usize,
        /// Relative height read from the packed long.
        height: u16,
    },
}

/// One 16 × 16 map of first available block heights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heightmap {
    bottom: i32,
    relative: [u16; COLUMNS],
}

impl Heightmap {
    /// Heights relative to the build minimum, stored with X fastest.
    #[must_use]
    pub const fn relative(&self) -> &[u16; 256] {
        &self.relative
    }

    /// Read a saved array of 37 longs. Unused high bits are ignored.
    ///
    /// # Errors
    ///
    /// Rejects incorrect array length and heights outside `0..=384`.
    pub fn decode(words: &[i64]) -> Result<Self, Error> {
        Self::read(words, BOTTOM, HEIGHT)
    }

    /// Decode a saved Nether or End map with Y from 0 through 256 inclusive.
    ///
    /// # Errors
    ///
    /// Rejects incorrect array length and heights outside `0..=256`.
    pub fn decode_256(words: &[i64]) -> Result<Self, Error> {
        Self::read(words, 0, 256)
    }

    fn read(words: &[i64], bottom: i32, limit: u16) -> Result<Self, Error> {
        if words.len() != WORDS {
            return Err(Error::WordCount(words.len()));
        }
        let mut relative = [0; COLUMNS];
        for (column, slot) in relative.iter_mut().enumerate() {
            let word = words[column / PER_WORD].cast_unsigned();
            let shift = (column % PER_WORD) * BITS;
            let height = ((word >> shift) & 0x1ff) as u16;
            if height > limit {
                return Err(Error::Height { column, height });
            }
            *slot = height;
        }
        Ok(Self { bottom, relative })
    }

    /// Encode 256 nine-bit heights, seven per long, with zero padding.
    #[must_use]
    pub fn packed(&self) -> [i64; WORDS] {
        let mut words = [0; WORDS];
        for (column, &value) in self.relative.iter().enumerate() {
            words[column / PER_WORD] |= i64::from(value) << ((column % PER_WORD) * BITS);
        }
        words
    }

    /// Return absolute first free Y for local X and Z in `0..16`.
    /// An empty column returns the build floor. Coordinates outside the chunk return `None`.
    #[must_use]
    pub fn first_available(&self, x: u8, z: u8) -> Option<i32> {
        if x >= 16 || z >= 16 {
            return None;
        }
        let column = usize::from(x) + 16 * usize::from(z);
        Some(self.bottom + i32::from(self.relative[column]))
    }
}

/// Four maps computed during a single top-down pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heightmaps([Heightmap; Kind::ALL.len()]);

impl Heightmaps {
    /// Borrow a completed map.
    #[must_use]
    pub fn get(&self, kind: Kind) -> &Heightmap {
        &self.0[kind as usize]
    }
}

/// Immutable, precomputed height predicates indexed by registry state ID.
#[derive(Debug)]
pub struct Rules {
    entries: Box<[Predicates]>,
}

impl Rules {
    /// Look up all predicates for a single state from the same registry.
    #[must_use]
    pub fn predicates(&self, id: StateId) -> Option<Predicates> {
        self.entries.get(usize::from(id.get())).copied()
    }

    // The caller owns a complete validated chunk. Only removing the top
    // contributing state can require a downward scan. The WG maps are
    // separate snapshots, fixed before the first decoration write.
    /// Update live heightmaps and return the replaced state. The maps and
    /// states must refer to the same validated volume and registry. Return
    /// `None` for an invalid cell or an unknown replacement.
    pub fn replace(
        &self,
        maps: &mut Heightmaps,
        states: &mut [StateId],
        cell: usize,
        new: StateId,
    ) -> Option<StateId> {
        let next = self.predicates(new)?;
        let old = *states.get(cell)?;
        if old == new {
            return Some(old);
        }
        let before = self.predicates(old)?;
        let column = cell % COLUMNS;
        let height = u16::try_from(cell / COLUMNS + 1)
            .ok()
            .filter(|n| *n <= HEIGHT)?;
        for kind in Kind::ALL {
            if next.matches(kind) == before.matches(kind) {
                continue;
            }
            let top = &mut maps.0[kind as usize].relative[column];
            if next.matches(kind) {
                *top = (*top).max(height);
            } else if *top == height {
                *top = (1..height)
                    .rev()
                    .find(|&h| {
                        let below = states[column + COLUMNS * usize::from(h - 1)];
                        self.predicates(below)
                            .is_some_and(|state| state.matches(kind))
                    })
                    .unwrap_or(0);
            }
        }
        states[cell] = new;
        Some(old)
    }

    /// Compute all four maps from a contiguous chunk of registry IDs.
    ///
    /// Start at Y = −64. Within each layer X varies fastest, then Z.
    /// Section palette indices must be resolved to absolute state IDs first.
    ///
    /// # Errors
    ///
    /// Rejects sizes other than [`VOLUME`] and unknown state IDs, including
    /// those below the highest matching blocks.
    pub fn compute(&self, states: &[StateId]) -> Result<Heightmaps, Error> {
        if states.len() != VOLUME {
            return Err(Error::Volume(states.len()));
        }
        self.scan(states, BOTTOM, HEIGHT)
    }

    /// Compute all four heightmaps for a complete Nether or End chunk.
    /// Use X fastest, then Z, then Y ascending from 0 through 255.
    ///
    /// # Errors
    ///
    /// Rejects lengths other than 65,536 or unknown block registry IDs.
    pub fn compute_256(&self, states: &[StateId]) -> Result<Heightmaps, Error> {
        if states.len() != 256 * COLUMNS {
            return Err(Error::Volume256(states.len()));
        }
        self.scan(states, 0, 256)
    }

    fn scan(&self, states: &[StateId], bottom: i32, limit: u16) -> Result<Heightmaps, Error> {
        // Validate the dense ID range once, even if every column finishes early.
        if let Some(&largest) = states.iter().max()
            && self.predicates(largest).is_none()
        {
            return Err(Error::UnknownState(largest));
        }
        let mut maps = Heightmaps(std::array::from_fn(|_| Heightmap {
            bottom,
            relative: [0; COLUMNS],
        }));
        let all = (1 << Kind::ALL.len()) - 1;
        let mut pending = [all; COLUMNS];
        let mut unfinished = COLUMNS;
        // Relative first available height is the current layer's index plus one.
        for (height, layer) in (1..=limit).rev().zip(states.rchunks_exact(COLUMNS)) {
            for (column, id) in layer.iter().enumerate() {
                let flags = self.entries[usize::from(id.get())];
                let matched = pending[column] & flags.mask();
                if matched == 0 {
                    continue;
                }
                for kind in Kind::ALL {
                    if matched & kind.bit() != 0 {
                        maps.0[kind as usize].relative[column] = height;
                    }
                }
                pending[column] &= !matched;
                if pending[column] == 0 {
                    unfinished -= 1;
                }
            }
            if unfinished == 0 {
                break;
            }
        }
        Ok(maps)
    }
}

#[cfg(test)]
mod tests;
