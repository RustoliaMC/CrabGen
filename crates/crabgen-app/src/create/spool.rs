//! Bounded storage for the last generated version of each chunk in a fresh stage.
//!
//! The caller owns a private parent directory and the job's input fingerprint.
//! Each successful append durably pins a prefix. Reopening checks the entire
//! prefix before discarding an uncommitted tail. Packing writes a separate,
//! previously absent directory. This API never publishes a world.
//!
//! ```
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use crabgen_app::{create::spool::Spool, profile::Dimension};
//! let stage = tempfile::tempdir()?;
//! let path = stage.path().join("nether-spool");
//! let job = [42; 32]; // In production, hash every generator and traversal input.
//! let spool = Spool::create(&path, Dimension::Nether, job)?;
//! let prefix = spool.prefix();
//! drop(spool);
//! let resumed = Spool::open(&path, Dimension::Nether, job)?;
//! assert!(resumed.is_empty());
//! assert_eq!(resumed.prefix(), prefix);
//! # Ok(()) }
//! ```

mod disk;
mod packing;
mod stream;
#[cfg(test)]
mod tests;

use crate::{
    decorated::Record,
    profile::Dimension,
    save::{Store, session},
};
use crabgen_anvil::{ChunkPos, RegionPos};
use crabgen_scheduler::Cancellation;
use disk::Disk;
pub use packing::Output;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};
pub use stream::Prefix;
use stream::{Head, Index, Progress, key};

/// Hard cap on distinct region coordinates per dimension spool.
pub const MAX_REGIONS: usize = 131_072;
/// Hard cap on external files in a packed output.
pub const MAX_SIDECARS: usize = 131_072;
/// Maximum number of final chunks in one checkpoint.
pub const MAX_BATCH: usize = 1024;
const STORES: [Store; 3] = [Store::Terrain, Store::Entities, Store::Poi];
type Hash = [u8; 32];

/// A failed append after the first write requires dropping and reopening the spool.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Filesystem or codec failure.
    #[error("{}: {source}",path.display())]
    Io {
        /// Affected file.
        path: PathBuf,
        /// Original operating system or compression error.
        source: io::Error,
    },
    /// A second writer is active.
    #[error("Spool is locked at {}",.0.display())]
    Busy(PathBuf),
    /// A directory, file or prefix does not match the original.
    #[error("Invalid, stale or changed spool data at {}",.0.display())]
    Changed(PathBuf),
    /// An append may have partially succeeded.
    #[error("Reopen the spool to recover the last durable prefix")]
    Reopen,
    /// A record has an unsupported stage, size or coordinate.
    #[error("Unsupported final record for {0:?}")]
    Invalid(ChunkPos),
    /// Already staged, or appears twice in the current batch.
    #[error("Duplicate final record for {0:?}")]
    Duplicate(ChunkPos),
    /// The caller's masks differ, are duplicated or include an empty group.
    #[error("Expected exactly one nonempty mask for each staged region, matching all staged slots")]
    Coverage,
    /// Batch size, distinct coordinate count or output inventory is out of bounds.
    #[error("Spool limit exceeded for {0}")]
    Limit(&'static str),
    /// Unsafe path, invalid NBT, or incompatible three-store payload.
    #[error(transparent)]
    Validation(#[from] session::Error),
    /// Writing or reading a fresh region failed.
    #[error(transparent)]
    Anvil(#[from] crabgen_anvil::Error),
    /// Caller stopped before completing the operation.
    #[error("Staging cancelled")]
    Cancelled,
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Exclusive resumable stream. Keeps a mask and a reverse link per region.
/// Do not edit the private staging directory while a spool is open.
#[derive(Debug)]
pub struct Spool {
    dimension: Dimension,
    disk: Disk,
    progress: Progress,
    index: Index,
    dirty: bool,
}

impl Spool {
    /// Reserve a new spool directory below an existing private stage and
    /// flush an empty checkpoint. The opaque input must pin the generation
    /// version, settings, dependency selection and traversal policy.
    ///
    /// # Errors
    /// Fails for existing targets, ambiguous paths, lock and I/O failures.
    pub fn create(path: &Path, dimension: Dimension, input: Hash) -> Result<Self, Error> {
        let progress = Progress::new(dimension, input);
        let disk = Disk::create(path, progress)?;
        Ok(Self {
            dimension,
            disk,
            progress,
            index: Index::new(),
            dirty: false,
        })
    }

    /// Replay a committed stream without cancellation.
    ///
    /// # Errors
    /// Same as [`Self::open_with`].
    pub fn open(path: &Path, dimension: Dimension, input: Hash) -> Result<Self, Error> {
        Self::open_with(path, dimension, input, &Cancellation::default())
    }

    /// Replay all frames in the checkpoint under the original lock protocol.
    /// Truncate an incomplete suffix only after the committed prefix verifies.
    ///
    /// # Errors
    /// Fails on cancellation, file changes, wrong inputs, corruption, contention
    /// or I/O. No guessed checkpoint or older prefix is ever accepted.
    pub fn open_with(
        path: &Path,
        dimension: Dimension,
        input: Hash,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        check(stop)?;
        let initial = Progress::new(dimension, input);
        let (mut disk, progress) = Disk::open(path, initial)?;
        let index = stream::replay(&mut disk, initial, progress, stop)?;
        check(stop)?;
        disk.recover(progress)?;
        Ok(Self {
            dimension,
            disk,
            progress,
            index,
            dirty: false,
        })
    }

    /// Total number of staged chunks, including partial support stages.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.progress.count
    }

    /// Whether the durable sequence is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Deterministic prefix pin over dimension, input, and ordered coordinates
    /// and uncompressed terrain, entity and POI bytes. Independent of paths,
    /// batch boundaries, compression and diagnostic counters.
    #[must_use]
    pub fn prefix(&self) -> Hash {
        self.progress.prefix
    }

    /// Per-region Z rows with X bits. An unknown region has no bits set.
    #[must_use]
    pub fn rows(&self, region: RegionPos) -> [u32; 32] {
        self.index
            .get(&key(region))
            .map_or([0; 32], |group| group.rows)
    }

    /// Has this exact final slot already been durably staged?
    #[must_use]
    pub fn contains(&self, pos: ChunkPos) -> bool {
        let slot = pos.slot();
        self.rows(pos.region())[slot / 32] & (1 << (slot % 32)) != 0
    }

    fn verify(&self) -> Result<(), Error> {
        if self.dirty {
            return Err(Error::Reopen);
        }
        self.disk.verify(self.progress)
    }

    /// Append 1 to 1,024 unique records as a single checkpoint. Records may
    /// span regions and need not be in physical slot order.
    ///
    /// # Errors
    /// Rejects invalid, duplicate, unsupported or excessive inputs. After
    /// interruption or an I/O failure, reopen to determine the committed
    /// prefix before retrying. A failed late sync may have committed.
    pub fn append(&mut self, records: &[Record], stop: &Cancellation) -> Result<(), Error> {
        check(stop)?;
        self.verify()?;
        let mut touched = self.preflight(records, stop)?;
        check(stop)?;
        self.disk.seek(self.progress.end)?;
        self.dirty = true;
        let mut next = self.progress;
        for record in records {
            check(stop)?;
            let pos = stream::position(record);
            let head = touched
                .get_mut(&key(pos.region()))
                .ok_or(Error::Invalid(pos))?;
            stream::append(&mut self.disk, head, &mut next, record)?;
        }
        check(stop)?;
        self.disk.commit(self.progress, next)?;
        self.progress = next;
        self.index.extend(touched);
        self.dirty = false;
        Ok(())
    }

    fn preflight(&self, records: &[Record], stop: &Cancellation) -> Result<Index, Error> {
        if !(1..=MAX_BATCH).contains(&records.len()) {
            return Err(Error::Limit("batch size"));
        }
        let mut touched = BTreeMap::new();
        let mut groups = self.index.len();
        for record in records {
            check(stop)?;
            let pos = stream::position(record);
            let group = key(pos.region());
            let head = touched.entry(group).or_insert_with(|| {
                self.index.get(&group).copied().unwrap_or_else(|| {
                    groups += 1;
                    Head::default()
                })
            });
            if groups > MAX_REGIONS {
                return Err(Error::Limit("distinct regions"));
            }
            head.mark(pos)?;
            stream::validate(record, self.dimension, &self.disk.path)?;
        }
        Ok(touched)
    }

    /// Verify exact coverage before creating any output, then pack a new,
    /// caller-private tree. Each region must appear once with a nonempty
    /// mask of Z rows, X bits. Repeated calls use distinct output roots.
    ///
    /// # Errors
    /// Rejects missing, extra or duplicate groups, mismatched masks, changed
    /// files, invalid bytes, output limits, cancellation and I/O failures.
    /// Incomplete output remains private. The spool can be packed again.
    pub fn finish(
        &mut self,
        expected: impl IntoIterator<Item = (RegionPos, [u32; 32])>,
        stop: &Cancellation,
    ) -> Result<Output, Error> {
        check(stop)?;
        self.verify()?;
        let mut seen = BTreeSet::new();
        for (region, rows) in expected {
            check(stop)?;
            if rows == [0; 32] || rows != self.rows(region) || !seen.insert(key(region)) {
                return Err(Error::Coverage);
            }
        }
        if seen.is_empty() || seen.len() != self.index.len() {
            return Err(Error::Coverage);
        }
        drop(seen);
        let output = packing::pack(&mut self.disk, self.dimension, &self.index, stop)?;
        self.verify()?;
        Ok(output)
    }
}
