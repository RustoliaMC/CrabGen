//! Read-only confirmation and checkpointed multi-region save maintenance.
//!
//! [`Plan::preview`] scans existing files in one dimension without writing.
//! Present the summary and exact groups for review before passing a confirmed
//! token to [`Plan::apply`]. Always advise making an independent backup first.
//! An interrupted run requires [`recover`] and a new preview for any remainder.

mod checkpoint;
mod scan;
#[cfg(test)]
mod tests;

use super::{
    Store, journal,
    session::{self, Session},
};
use crate::{action::Cancellation, profile::Dimension, selection::Selection};
use crabgen_anvil::{ChunkPos, RegionPos};
use std::{
    io,
    path::{Path, PathBuf},
};

/// Selection side for trimming. Outside is the default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// Remove eligible chunks beyond the selected area.
    #[default]
    Outside,
    /// Remove eligible chunks inside the selected area.
    Inside,
}

/// A dimension-wide request with resolved block coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Reclaim unused sectors in all existing stores.
    Compact,
    /// Delete eligible full chunks and compact the affected stores.
    Trim {
        /// Exact chunk membership, including partial block intersections.
        selection: Selection,
        /// Which side of the selection to delete.
        side: Side,
        /// Inclusive tick ceiling. Missing or invalid times are preserved
        /// whenever a ceiling is supplied.
        max_inhabited_time: Option<u64>,
    },
}

/// Aggregated across all affected region groups in one dimension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Number of region coordinates to transact.
    pub groups: u64,
    /// Count of participating MCA and referenced MCC files.
    pub files: u64,
    /// Occupied terrain records across participating groups.
    pub chunks: u64,
    /// All occupied records across participating stores.
    pub records: u64,
    /// Full terrain chunks explicitly selected for removal.
    pub removed_chunks: u64,
    /// All deletions including optional stores.
    pub deletions: u64,
    /// Logical size in bytes of the participating physical files.
    pub before_bytes: u64,
    /// Verified layout size after compaction and trimming.
    pub after_bytes: u64,
    /// Full candidates retained because the inhabited-time filter was unknown.
    pub unknown_time: u64,
    /// Known earlier terrain stages encountered and retained on the chosen side.
    pub partial: u64,
}

impl Summary {
    /// Logical space reclaimed. Temporary staging and allocation rounding
    /// are excluded.
    #[must_use]
    pub const fn reclaimed_bytes(self) -> u64 {
        self.before_bytes.saturating_sub(self.after_bytes)
    }
}

/// A bounded publication unit with enough information to display exact scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// Region shared by all existing stores at this coordinate.
    pub region: RegionPos,
    /// Existing stores in terrain, entities, POI order.
    pub stores: Vec<Store>,
    /// Local Z rows, bit zero at local X zero. Trim contains only victims.
    /// Compact contains all occupied terrain chunks.
    pub rows: [u32; 32],
    /// Counts and sizes including optional stores and external files.
    pub summary: journal::Summary,
    token: [u8; 32],
}

impl Group {
    /// Enumerate exact selected chunk coordinates in local X-fast order.
    pub fn chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        let west = self.region.x() * 32;
        let north = self.region.z() * 32;
        self.rows
            .iter()
            .zip(north..=north + 31)
            .flat_map(move |(&row, z)| {
                (0..32)
                    .filter(move |&x| row & (1 << x) != 0)
                    .map(move |x| ChunkPos::new(west + x, z))
            })
    }
}

/// Immutable preview. Only the digest and row masks survive the scan.
/// Full file inventories are scoped to a single region.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    dimension: Dimension,
    operation: Operation,
    world: [u8; 32],
    token: [u8; 32],
    summary: Summary,
    groups: Vec<Group>,
}

/// Committed progress at a group boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Approval token for the whole reviewed plan.
    pub token: [u8; 32],
    /// Number of groups durably committed.
    pub completed: u64,
    /// Number of groups in the original request.
    pub total: u64,
    /// Full chunks removed so far.
    pub removed_chunks: u64,
    /// Logical space recovered so far.
    pub reclaimed_bytes: u64,
}

/// Preview, ownership, publication or checkpoint failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The caller stopped a scan before starting a run.
    #[error("Maintenance preview cancelled")]
    Cancelled,
    /// The plan changed or approval is for another operation.
    #[error("The save or proposed operation changed. Review a fresh preview")]
    Approval,
    /// Occupied files require recovery before a fresh request.
    #[error("Recover pending maintenance at {}",.0.display())]
    Pending(PathBuf),
    /// The region journal is owned by another operation.
    #[error("Resolve the separate world transaction at {} with its original writer",.0.display())]
    Unowned(PathBuf),
    /// Unexpected transaction data, file or directory.
    #[error("Invalid maintenance data at {}",.0.display())]
    Invalid(PathBuf),
    /// Enumeration exceeded the documented resource bounds.
    #[error("Dimension exceeds the bounded maintenance catalog")]
    Capacity,
    /// Failed or unsafe profile, path or record check.
    #[error(transparent)]
    Session(#[from] session::Error),
    /// Single-group validation or publication error.
    #[error(transparent)]
    Journal(#[from] journal::Error),
    /// Invalid region filename.
    #[error(transparent)]
    Region(#[from] crabgen_anvil::Error),
    /// Filesystem failure.
    #[error("{}: {source}",path.display())]
    Io {
        /// Affected document or directory.
        path: PathBuf,
        /// Original operating-system error.
        source: io::Error,
    },
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

impl Plan {
    /// Preview every existing region in the dimension without locking it.
    /// An uninitialized dimension returns an empty plan.
    ///
    /// # Errors
    /// Rejects cancellation, incompatible saves, pending work, unsafe files,
    /// invalid records and excessive input counts.
    pub fn preview(
        root: &Path,
        dimension: Dimension,
        operation: Operation,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        scan::preview(root, dimension, operation, stop)
    }

    /// SHA-256 approval token bound to the request and exact world inputs.
    #[must_use]
    pub const fn token(&self) -> [u8; 32] {
        self.token
    }

    /// Counts and logical size estimates presented for approval.
    #[must_use]
    pub const fn summary(&self) -> Summary {
        self.summary
    }

    /// Ordered region coordinates, stores, masks and per-group totals.
    #[must_use]
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Revalidate the entire request under lock and publish in bounded groups.
    /// The callback receives only checkpointed progress. A cancellation after
    /// admission returns the committed prefix with `completed < total`.
    ///
    /// # Errors
    /// Rejects stale or missing confirmation, unsafe inputs and failed I/O.
    /// Call [`recover`] after interruption before requesting more work.
    pub fn apply(
        &self,
        session: &mut Session,
        approved: [u8; 32],
        stop: &Cancellation,
        on_progress: impl FnMut(Progress),
    ) -> Result<Progress, Error> {
        if self.token != approved {
            return Err(Error::Approval);
        }
        session.revalidate()?;
        let current = Self::preview(session.root(), self.dimension, self.operation, stop)?;
        if current.token != approved {
            return Err(Error::Approval);
        }
        drop(current);
        checkpoint::apply(session, self, stop, on_progress)
    }
}

/// Read-only check for either a world journal or maintenance checkpoint.
///
/// # Errors
/// Rejects unknown, unsafe or unreadable transaction directories.
pub fn pending(root: &Path) -> Result<bool, Error> {
    Ok(checkpoint_pending(root)?
        || journal::pending(root)?
        || super::expansion::pending(root).map_err(|_| Error::Invalid(root.to_owned()))?)
}

pub(super) fn checkpoint_pending(root: &Path) -> Result<bool, Error> {
    checkpoint::pending(root)
}

/// Resolve the active group and retire the interrupted request.
/// This never resumes destructive operations. Review a new preview first.
///
/// # Errors
/// Rejects conflicting worlds, damaged checkpoints, unrelated transactions
/// and any failure to recover, record or retire committed work.
pub fn recover(session: &mut Session) -> Result<Option<Progress>, Error> {
    if super::expansion::pending(session.root())
        .map_err(|_| Error::Invalid(session.root().to_owned()))?
    {
        return Err(Error::Unowned(session.root().to_owned()));
    }
    checkpoint::recover(session)
}
