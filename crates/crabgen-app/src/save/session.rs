//! Exclusive ownership and compatibility checks for stopped Java 26.4 worlds.
//!
//! This is the explicit writer session boundary. For read-only browsing
//! use [`super::inspect`](fn@super::inspect) or [`super::verify`],
//! which never claim ownership.
//! Acquisition can create a missing `session.lock` in a validated world.
//! This module never writes world metadata or chunk data.

mod lock;
mod neighborhood;
mod profile;
mod records;
pub use neighborhood::Neighborhood;
pub(crate) use records::{parse_sidecar, read as read_slot, record_info, slot_info};

pub(crate) use lock::{Identity, check_file, identify as identify_file, present};

use super::{Metadata, SaveError};
use crate::{profile::WorldSettings, save::RecordError};
use crabgen_anvil::ChunkPos;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Failure to establish or retain safe ownership.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Another process or session owns the vanilla lock.
    #[error("{} is locked. Stop the game or server and close other writers before retrying",.0.display())]
    Busy(PathBuf),
    /// Missing files, unavailable locking or other operating-system failures.
    #[error("{} at {}: {source}",operation,path.display())]
    Io {
        /// Failed operation.
        operation: &'static str,
        /// Affected path.
        path: PathBuf,
        /// Original operating-system error.
        source: io::Error,
    },
    /// Ambiguous files, incompatible settings or an unsafe path.
    #[error("{}: {reason}",path.display())]
    Unsupported {
        /// Offending path.
        path: PathBuf,
        /// Field or layout problem.
        reason: String,
    },
    /// Invalid metadata or Anvil data.
    #[error("Cannot prepare {}: {source}",path.display())]
    Save {
        /// Affected world or document.
        path: PathBuf,
        /// Original reader failure.
        source: Box<SaveError>,
    },
    /// A different session, file or definition was observed.
    #[error("{} changed during the session. Stop writing and inspect the world again",.0.display())]
    Changed(PathBuf),
    /// A valid earlier stage cannot safely be continued by this writer.
    #[error("{} chunk ({}, {}) has status {status}. Finish generation in vanilla before expanding this area",path.display(),pos.x,pos.z)]
    Partial {
        /// Affected terrain region.
        path: PathBuf,
        /// Absolute chunk position.
        pos: ChunkPos,
        /// Stock generation stage.
        status: String,
    },
    /// Invalid selected chunk or related data.
    #[error("{} chunk ({}, {}): {source}",path.display(),pos.x,pos.z)]
    Record {
        /// Affected region.
        path: PathBuf,
        /// Absolute chunk position.
        pos: ChunkPos,
        /// Validation error.
        source: RecordError,
    },
    /// The caller stopped a compatibility scan.
    #[error("World preflight cancelled")]
    Cancelled,
}

impl Error {
    fn io(operation: &'static str, path: &Path, source: io::Error) -> Self {
        Self::Io {
            operation,
            path: path.to_owned(),
            source,
        }
    }
    fn unsupported(path: &Path, reason: impl Into<String>) -> Self {
        Self::Unsupported {
            path: path.to_owned(),
            reason: reason.into(),
        }
    }
    fn save(path: &Path, source: impl Into<SaveError>) -> Self {
        Self::Save {
            path: path.to_owned(),
            source: Box::new(source.into()),
        }
    }
}

/// A selected location after checking all three stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// No data in any store.
    Absent,
    /// Full terrain, with independently checked optional entity and POI data.
    Full,
    /// Earlier stock stage. No automatic promotion or replacement is allowed.
    Partial(String),
}

/// Selected terrain counts. Returned only after every relevant record passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    /// All requested chunks, without adding support neighbors.
    pub requested: u64,
    /// Existing full chunks to preserve.
    pub full: u64,
    /// Absent chunks across all stores.
    pub missing: u64,
}

/// Holds a nonblocking exclusive byte-range lock until the last owner
/// drops the session. Keep it alive throughout preflight and mutation.
/// Hold a single session per world across all its dimensions.
#[derive(Debug)]
#[must_use = "dropping the session releases the world lock"]
pub struct Session {
    root: PathBuf,
    lock: lock::Guard,
    snapshot: profile::Snapshot,
}

fn canonical(path: &Path) -> Result<PathBuf, Error> {
    let absolute = std::path::absolute(path).map_err(|e| Error::io("Resolve world", path, e))?;
    for component in absolute.ancestors() {
        lock::directory(component)?;
    }
    fs::canonicalize(&absolute).map_err(|e| Error::io("Resolve world", &absolute, e))
}

/// Validate the writer profile of a stopped save without taking a lock.
/// A successful check is a preview. Acquire a [`Session`] before editing.
///
/// # Errors
/// Rejects metadata or layout incompatible with a fresh writer session.
pub fn inspect(root: &Path) -> Result<Metadata, Error> {
    let root = canonical(root)?;
    Ok(profile::Snapshot::read(&root)?.metadata)
}

impl Session {
    /// Validate a stopped save, claim the vanilla `session.lock` and
    /// revalidate the world identity and metadata while locked. A missing
    /// lock file may be created. Existing contents are never truncated.
    ///
    /// # Errors
    /// Rejects an active owner, unsafe paths, unsupported layouts or
    /// profiles, missing metadata, concurrent changes and I/O failures.
    pub fn acquire(root: impl AsRef<Path>) -> Result<Self, Error> {
        let root = canonical(root.as_ref())?;
        let snapshot = profile::Snapshot::read(&root)?;
        let lock = lock::Guard::acquire(&root)?;
        let session = Self {
            root,
            lock,
            snapshot,
        };
        session.revalidate()?;
        Ok(session)
    }

    /// Canonical save root shared by all dimensions.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Inherited settings from the validated world definition.
    #[must_use]
    pub fn settings(&self) -> WorldSettings {
        self.metadata().settings
    }

    /// Original validated documents, including unrelated saved fields.
    #[must_use]
    pub fn metadata(&self) -> &Metadata {
        &self.snapshot.metadata
    }

    /// Confirm that the root, lock, layout and saved definition are unchanged.
    /// Call again before publication, in addition to the per-file transaction
    /// checks for the target regions.
    ///
    /// # Errors
    /// Rejects lost ownership, changed metadata, unsupported layout or I/O failure.
    pub fn revalidate(&self) -> Result<(), Error> {
        self.lock.verify(&self.root)?;
        self.snapshot.verify(&self.root)?;
        self.lock.verify(&self.root)
    }
}
