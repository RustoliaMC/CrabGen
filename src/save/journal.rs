//! Recoverable publication of one region across all three native stores.
//!
//! Preview with [`Plan::compact`] or [`Plan::trim`] without taking a lock.
//! Before admitting new writes, acquire a [`Session`] and call [`recover`].
//! Save receipts durably by transaction ID before [`Receipt::acknowledge`].
//! Keep other writers, including standalone Anvil editors, stopped throughout.

pub mod append;
mod disk;
mod files;
mod ledger;
#[cfg(test)]
mod tests;
mod transaction;

use super::{
    Store,
    session::{self, Session},
};
use crate::{action::Cancellation, profile::Dimension};
use crabgen_anvil::{ChunkPos, RegionPos};
pub(super) use files::source_identity;
use files::{Files, Key};
use ledger::Ledger;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub(super) fn world_id(root: &Path, dimension: Dimension) -> Result<[u8; 32], Error> {
    files::world(root, dimension)
}

const DIRECTORY: &str = ".crabgen-journal";
const STORES: [Store; 3] = [Store::Terrain, Store::Entities, Store::Poi];

/// Preflight, publication and recovery errors. After an interrupted apply,
/// recover under the same world lock before allowing further mutations.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Invalid world, ownership, metadata, file type or record.
    #[error(transparent)]
    Session(#[from] session::Error),
    /// A physical region failed verification, staging or publication.
    #[error(transparent)]
    Region(#[from] crabgen_anvil::Error),
    /// Filesystem failure affecting a world transaction.
    #[error("{}: {source}",path.display())]
    Io {
        /// Affected file or directory.
        path: PathBuf,
        /// Operating-system failure.
        source: io::Error,
    },
    /// Random transaction ID could not be generated.
    #[error("Could not allocate a transaction ID: {0}")]
    Random(#[from] getrandom::Error),
    /// The deletion set is empty or there are no region files to compact.
    #[error("The operation has no targets")]
    Empty,
    /// A duplicate, missing, incomplete, orphaned or out-of-region chunk.
    #[error("Invalid transaction target at chunk ({}, {})",.0.x,.0.z)]
    Target(ChunkPos),
    /// A partial destination does not match an explicitly supplied prior generation.
    #[error("No matching partial baseline at chunk ({}, {})",.0.x,.0.z)]
    Baseline(ChunkPos),
    /// Generated input has an unsupported stage or would overwrite the same or a later stage.
    #[error("Unsupported generation stage transition at chunk ({}, {})",.0.x,.0.z)]
    Stage(ChunkPos),
    /// An approved input or required rollback file has changed.
    #[error("Save transaction identity changed at {}",.0.display())]
    Changed(PathBuf),
    /// An unrecognized journal or private workspace. No automatic repair.
    #[error("Unrecognized or invalid transaction data at {}",.0.display())]
    Invalid(PathBuf),
    /// The caller has not confirmed this exact input.
    #[error("Approval does not match the current preview")]
    Approval,
    /// The previous transaction must be resolved first.
    #[error("Resolve unfinished save transaction at {} before continuing",.0.display())]
    Pending(PathBuf),
    /// Cancelled before publication. Recover any staged work before retrying.
    #[error("Save transaction cancelled before publication")]
    Cancelled,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Operation requested for this bounded group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    /// Compact all present stores without deleting records.
    Compact,
    /// Remove explicitly selected full chunks and compact all present stores.
    Trim,
    /// Insert absent chunks and advance verified generator-owned partials.
    Append,
}

/// Aggregate logical sizes and counts across the three stores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Region files inspected, including empty files.
    pub regions: u32,
    /// Referenced external files before editing.
    pub sidecars: u32,
    /// Occupied terrain slots, including retained partials.
    pub chunks: u32,
    /// Occupied records across all stores before editing.
    pub records: u32,
    /// Full chunks selected for deletion.
    pub removed_chunks: u32,
    /// Records selected for deletion, including entities and POI.
    pub deletions: u32,
    /// Logical size of the existing regions and referenced sidecars.
    pub before_bytes: u64,
    /// Exact compact file sizes, including surviving sidecars.
    pub after_bytes: u64,
}

impl Summary {
    /// Logical space recovered, excluding scratch and filesystem overhead.
    #[must_use]
    pub const fn reclaimed_bytes(self) -> u64 {
        self.before_bytes.saturating_sub(self.after_bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scope {
    dimension: Dimension,
    region: RegionPos,
    removed: [u32; 32],
}

impl Scope {
    fn removes(&self, slot: usize) -> bool {
        self.removed[slot / 32] & (1 << (slot % 32)) != 0
    }

    fn operation(&self) -> Operation {
        if self.removed == [0; 32] {
            Operation::Compact
        } else {
            Operation::Trim
        }
    }
}

/// Read-only preview bound to a specific world, input files and deletion set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    scope: Scope,
    summary: Summary,
    world: [u8; 32],
    before: Files,
}

impl Plan {
    /// Preview compaction without creating a lock, marker or scratch file.
    ///
    /// # Errors
    /// Rejects incompatible saves, pending work, missing groups, corrupt
    /// records and ambiguous paths.
    pub fn compact(root: &Path, dimension: Dimension, region: RegionPos) -> Result<Self, Error> {
        Self::preview(
            root,
            Scope {
                dimension,
                region,
                removed: [0; 32],
            },
            None,
        )
    }

    /// Preview deletion of exactly these full terrain chunks and their
    /// optional entity and POI records. Caller owns selection and filters.
    ///
    /// # Errors
    /// Also rejects empty, duplicate, absent, partial and out-of-region targets.
    pub fn trim(
        root: &Path,
        dimension: Dimension,
        region: RegionPos,
        removed: &[ChunkPos],
    ) -> Result<Self, Error> {
        if removed.is_empty() {
            return Err(Error::Empty);
        }
        let mut scope = Scope {
            dimension,
            region,
            removed: [0; 32],
        };
        for &pos in removed {
            let slot = pos.slot();
            if pos.region() != region || scope.removes(slot) {
                return Err(Error::Target(pos));
            }
            scope.removed[slot / 32] |= 1 << (slot % 32);
        }
        Self::preview(root, scope, None)
    }

    /// Approval digest including the canonical root, file identities, raw
    /// metadata and record bytes, operation, region and normalized mask.
    #[must_use]
    pub fn token(&self) -> [u8; 32] {
        ledger::token(self)
    }

    /// Counts and sizes from the verified preview.
    #[must_use]
    pub const fn summary(&self) -> Summary {
        self.summary
    }

    /// Publish only if the locked inputs still match the approved preview.
    /// Once publication begins, cancellation waits for a stable group boundary.
    ///
    /// # Errors
    /// Rejects stale approvals, cancellation, ownership loss and failures
    /// at any publication boundary. Always [`recover`] after an I/O error.
    pub fn apply(
        &self,
        session: &mut Session,
        approved: [u8; 32],
        stop: &Cancellation,
    ) -> Result<Receipt, Error> {
        if approved != self.token() {
            return Err(Error::Approval);
        }
        apply_mask(
            session,
            self.scope.dimension,
            self.scope.region,
            self.scope.removed,
            approved,
            stop,
        )
    }
}

// A multi-region preview keeps a digest and mask per group. Build the
// locked inventory once and publish that same verified plan.
pub(super) fn apply_mask(
    session: &mut Session,
    dimension: Dimension,
    region: RegionPos,
    removed: [u32; 32],
    approved: [u8; 32],
    stop: &Cancellation,
) -> Result<Receipt, Error> {
    session.revalidate()?;
    let plan = Plan::preview(
        session.root(),
        Scope {
            dimension,
            region,
            removed,
        },
        Some(stop),
    )?;
    if plan.token() != approved {
        return Err(Error::Changed(session.root().to_owned()));
    }
    transaction::apply(session, &plan, stop)
}

pub(super) fn pending_token(root: &Path) -> Result<Option<[u8; 32]>, Error> {
    Ok(disk::Workspace::read(&root.join(DIRECTORY))?
        .marker
        .map(|(_, ledger)| ledger.receipt().token))
}

/// Durable result to deduplicate by [`Self::id`] in a job checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "record this transaction in a durable checkpoint before acknowledging it"]
pub struct Receipt {
    /// Random transaction ID retained across process restarts.
    pub id: [u8; 16],
    /// Digest of the exact approved input.
    pub token: [u8; 32],
    /// Affected dimension.
    pub dimension: Dimension,
    /// Region coordinate shared by all stores.
    pub region: RegionPos,
    /// Committed operation.
    pub operation: Operation,
    /// Exact deleted slots in local Z rows, low bit at local X zero.
    pub removed: Box<[u32; 32]>,
    /// Terrain classifications for an additive generation request.
    pub appended: Option<Box<append::Masks>>,
    /// Committed logical counts and sizes.
    pub summary: Summary,
}

impl Receipt {
    /// Retire only this committed transaction after checkpoint persistence.
    ///
    /// # Errors
    /// Rejects a missing, different or damaged receipt, changed destination,
    /// ownership loss and cleanup errors. Recovery can retry interrupted cleanup.
    pub fn acknowledge(&self, session: &mut Session) -> Result<(), Error> {
        reject_expansion(session.root())?;
        transaction::acknowledge(session, self)
    }
}

/// Result of resolving the previous world transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use = "persist and acknowledge a committed receipt before admitting new work"]
pub enum Recovery {
    /// No outstanding transaction.
    Clean,
    /// Removed abandoned staging before publication.
    Discarded,
    /// The complete original group has been restored.
    Restored,
    /// Already committed. Replay this receipt until checkpointed.
    Committed(Receipt),
}

/// Read-only admission check for world transactions.
///
/// # Errors
/// Rejects an unsafe path or unreadable workspace.
pub fn pending(root: &Path) -> Result<bool, Error> {
    let dir = root.join(DIRECTORY);
    Ok(session::present(&dir, true)?
        && fs::read_dir(&dir)
            .map_err(io_error(&dir))?
            .next()
            .transpose()
            .map_err(io_error(&dir))?
            .is_some())
}

/// Resolve pending work under the world's exclusive session lock.
/// Never starts a fresh destructive request.
///
/// # Errors
/// Stops on ownership loss, conflicting file identities, missing rollback
/// material, unknown transaction data and I/O failures.
pub fn recover(session: &mut Session) -> Result<Recovery, Error> {
    reject_expansion(session.root())?;
    transaction::recover(session)
}

fn reject_expansion(root: &Path) -> Result<(), Error> {
    if super::expansion::pending(root).map_err(|_| Error::Invalid(root.to_owned()))? {
        return Err(Error::Pending(root.to_owned()));
    }
    Ok(())
}

pub(super) fn recover_expansion(
    session: &mut Session,
    id: [u8; 16],
    token: [u8; 32],
    region: RegionPos,
) -> Result<Recovery, Error> {
    let dir = session.root().join(DIRECTORY);
    if let Some((_, ledger)) = disk::Workspace::read(&dir)?.marker {
        let receipt = ledger.receipt();
        if receipt.id != id
            || receipt.token != token
            || receipt.region != region
            || receipt.operation != Operation::Append
        {
            return Err(Error::Pending(dir));
        }
    }
    transaction::recover(session)
}

pub(super) fn acknowledge_expansion(session: &mut Session, receipt: &Receipt) -> Result<(), Error> {
    transaction::acknowledge(session, receipt)
}
