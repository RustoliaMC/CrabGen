//! Read, create and edit Minecraft Anvil regions without interpreting their NBT payloads.
//!
//! Paths must use the canonical `r.<x>.<z>.mca` name. Coordinates are absolute chunk
//! coordinates. Keep files and their directories unchanged during reads and use a private
//! staging directory during creation. [`RegionEdit`] coordinates one region and its
//! external payloads. Stop the world before editing. The caller coordinates other
//! stores, nonparticipating readers and the overall world transaction.
//!
//! ```
//! use crabgen_anvil::{ChunkPos, Compression, Limits, Region, RegionWriter};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let dir = tempfile::tempdir()?;
//! let pos = ChunkPos::new(-1, 32);
//! let path = dir.path().join(pos.region().file_name());
//! let mut writer = RegionWriter::create(&path)?;
//! writer.write(pos, 0, Compression::Zlib, b"payload")?;
//! writer.finish()?;
//!
//! let mut region = Region::open(path)?;
//! assert_eq!(region.read(pos, Limits::default())?, Some(b"payload".to_vec()));
//! # Ok(()) }
//! ```

mod codec;
mod edit;
mod error;
mod fsops;
mod reader;
#[cfg(test)]
mod tests;
mod writer;

use std::path::{Path, PathBuf};

pub use codec::Compression;
pub use edit::{EditReport, PreparedEdit, Recovery, RegionEdit};
pub use error::{Error, ErrorKind};
pub use reader::{Entry, Region};
pub use writer::RegionWriter;

const SIDE: i32 = 32;
const SLOTS: u16 = 1024;
const SECTOR: u32 = 4096;
const HEADER: usize = 8192;
const EXTERNAL: u8 = 0x80;

/// Read limits in bytes per record. These exclude codec workspace and overhead.
/// Defaults allow 16 MiB stored and 32 MiB decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Maximum payload bytes in the region file or external file before inflation.
    pub max_stored: usize,
    /// Maximum bytes after decompression.
    pub max_decoded: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_stored: 16 * 1024 * 1024,
            max_decoded: 32 * 1024 * 1024,
        }
    }
}

/// An absolute chunk coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkPos {
    /// East-west coordinate in chunks.
    pub x: i32,
    /// North-south coordinate in chunks.
    pub z: i32,
}

impl ChunkPos {
    /// Construct an absolute position in chunks.
    #[must_use]
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Region containing this chunk.
    #[must_use]
    pub const fn region(self) -> RegionPos {
        RegionPos {
            x: self.x.div_euclid(SIDE),
            z: self.z.div_euclid(SIDE),
        }
    }

    /// Index in the region's location and timestamp tables, from 0 through 1023.
    #[must_use]
    pub fn slot(self) -> usize {
        self.x.rem_euclid(SIDE) as usize + 32 * self.z.rem_euclid(SIDE) as usize
    }

    fn sidecar(self, path: &Path) -> PathBuf {
        path.with_file_name(format!("c.{}.{}.mcc", self.x, self.z))
    }
}

/// A region position whose 1,024 chunks all fit signed 32-bit chunk coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RegionPos {
    x: i32,
    z: i32,
}

impl RegionPos {
    /// Returns `None` if either coordinate times 32 overflows.
    #[must_use]
    pub fn new(x: i32, z: i32) -> Option<Self> {
        x.checked_mul(SIDE)?;
        z.checked_mul(SIDE)?;
        Some(Self { x, z })
    }

    /// East-west coordinate in regions.
    #[must_use]
    pub const fn x(self) -> i32 {
        self.x
    }

    /// North-south coordinate in regions.
    #[must_use]
    pub const fn z(self) -> i32 {
        self.z
    }

    /// Canonical region file name.
    #[must_use]
    pub fn file_name(self) -> String {
        format!("r.{}.{}.mca", self.x, self.z)
    }

    /// Parse the canonical `r.<x>.<z>.mca` file name without opening a file.
    /// Parent directories are ignored.
    ///
    /// # Errors
    /// Rejects noncanonical names and coordinates beyond the Anvil domain.
    ///
    /// ```
    /// use crabgen_anvil::RegionPos;
    /// use std::path::Path;
    /// let pos = RegionPos::parse(Path::new("region/r.-2.0.mca"))?;
    /// assert_eq!((pos.x(), pos.z()), (-2, 0));
    /// # Ok::<(),crabgen_anvil::Error>(())
    /// ```
    pub fn parse(path: &Path) -> Result<Self, Error> {
        let invalid = || Error::new(path, None, ErrorKind::InvalidName);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(invalid)?;
        let (x, z) = name
            .strip_prefix("r.")
            .and_then(|s| s.strip_suffix(".mca"))
            .and_then(|s| s.split_once('.'))
            .ok_or_else(invalid)?;
        let region = Self::new(
            x.parse().map_err(|_| invalid())?,
            z.parse().map_err(|_| invalid())?,
        )
        .ok_or_else(invalid)?;
        if name != region.file_name() {
            return Err(invalid());
        }
        Ok(region)
    }

    fn chunk(self, slot: u16) -> ChunkPos {
        let slot = i32::from(slot);
        ChunkPos::new(self.x * SIDE + slot % SIDE, self.z * SIDE + slot / SIDE)
    }
}
