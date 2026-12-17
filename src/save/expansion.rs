//! Durable publication of an ordered, preflighted collection of append plans.
//!
//! Keep one writer [`Session`] throughout planning and publication. Resolve
//! previous work before creating a new request. The caller binds settings,
//! data and generator identity to the selection in a stable input digest.
//! Recovery reports the committed prefix without running generation.

mod checkpoint;
mod disk;
mod record;
#[cfg(test)]
mod tests;

use super::{
    append, journal, maintenance,
    session::{self, Session},
};
use crate::{action::Cancellation, profile::Dimension};
use crabgen_anvil::RegionPos;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

/// Admission, publication or recovery failed. Recover interrupted work
/// under the same session lock before any further publication.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// No preflighted regions.
    #[error("Expansion has no region plans")]
    Empty,
    /// Repeated region, incompatible dimension or plan from another world.
    #[error("Duplicate or incompatible region ({}, {})",.0.x(),.0.z())]
    Region(RegionPos),
    /// Caller cancelled during admission.
    #[error("Expansion admission cancelled")]
    Cancelled,
    /// Confirmation or the world profile changed after review.
    #[error("Expansion approval or world changed. Prepare a fresh plan")]
    Approval,
    /// Pending transactions need recovery by their owner.
    #[error("Resolve pending work at {} with its original operation",.0.display())]
    Conflict(PathBuf),
    /// Unexpected, damaged or changed private checkpoint.
    #[error("Invalid expansion checkpoint at {}",.0.display())]
    Invalid(PathBuf),
    /// World session or compatibility failure.
    #[error(transparent)]
    Session(#[from] session::Error),
    /// Single-group verification, publication or rollback failed.
    #[error(transparent)]
    Journal(#[from] journal::Error),
    /// A random transaction ID could not be allocated.
    #[error("Could not allocate a transaction ID: {0}")]
    Random(#[from] getrandom::Error),
    /// Filesystem operation failed.
    #[error("{}: {source}",path.display())]
    Io {
        /// Affected document or directory.
        path: PathBuf,
        /// Original error.
        source: io::Error,
    },
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> Error + '_ {
    |source| Error::Io {
        path: path.to_owned(),
        source,
    }
}

/// Counts include generated support records supplied in addition to
/// requested targets. Filter each group's masks for target-only counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Region coordinates in this request, including all-skipped groups.
    pub groups: u64,
    /// Missing terrain chunks.
    pub inserted: u64,
    /// Verified partials advancing to a later generation stage.
    pub promoted: u64,
    /// Existing full chunks preserved.
    pub skipped_full: u64,
    /// Identical partial chunks preserved.
    pub unchanged_partial: u64,
}

impl Summary {
    fn add(&mut self, value: append::Summary) {
        self.groups += 1;
        self.inserted += u64::from(value.inserted);
        self.promoted += u64::from(value.promoted);
        self.skipped_full += u64::from(value.skipped_full);
        self.unchanged_partial += u64::from(value.unchanged_partial);
    }
}

/// Completed prefix of the original ordered plans. Skipped groups count
/// towards completion. Only a group with physical writes has a receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// Caller-supplied identity of inputs and generation settings.
    pub input: [u8; 32],
    /// Approval token for the complete ordered request.
    pub token: [u8; 32],
    /// Native target dimension.
    pub dimension: Dimension,
    /// Number of completed region plans, including skips.
    pub completed: u64,
    /// Total region plans in caller order.
    pub total: u64,
    /// Missing chunks inserted so far.
    pub inserted: u64,
    /// Verified partials advanced so far.
    pub promoted: u64,
    /// Existing full chunks preserved so far.
    pub skipped_full: u64,
    /// Identical partials preserved so far.
    pub unchanged_partial: u64,
    /// Last durable write, including exact append masks. This remains
    /// unchanged when a subsequent group is entirely skipped.
    pub last: Option<journal::Receipt>,
}

/// Caller-ordered borrowed plans. Each region appears once.
#[derive(Debug)]
pub struct Plan<'a> {
    input: [u8; 32],
    token: [u8; 32],
    dimension: Dimension,
    world: [u8; 32],
    groups: Vec<append::Plan<'a>>,
    summary: Summary,
}

fn admit(session: &Session, stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        return Err(Error::Cancelled);
    }
    session.revalidate()?;
    let root = session.root();
    if maintenance::pending(root).map_err(|_| Error::Invalid(root.to_owned()))? {
        return Err(Error::Conflict(root.to_owned()));
    }
    Ok(())
}

impl<'a> Plan<'a> {
    /// Bind caller input identity, world and the exact order of preflighted
    /// groups. Retain the plan through confirmation and publication.
    ///
    /// # Errors
    /// Rejects mixed worlds or dimensions, duplicates, empty input, pending
    /// work and cancellation.
    pub fn new(
        session: &Session,
        dimension: Dimension,
        input: [u8; 32],
        groups: impl IntoIterator<Item = append::Plan<'a>>,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        admit(session, stop)?;
        let world = journal::world_id(session.root(), dimension)?;
        let mut hash = Sha256::new();
        hash.update(b"CrabGen expansion 1\0");
        hash.update(input);
        hash.update(world);
        hash.update(dimension.directory().as_bytes());
        let mut positions = BTreeSet::new();
        let mut plans = Vec::new();
        let mut summary = Summary::default();
        for plan in groups {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }
            let region = plan.region();
            if plan.dimension() != dimension
                || plan.original_world() != world
                || !positions.insert((region.x(), region.z()))
            {
                return Err(Error::Region(region));
            }
            hash.update(plan.token());
            summary.add(plan.summary());
            plans.push(plan);
        }
        if plans.is_empty() {
            return Err(Error::Empty);
        }
        Ok(Self {
            input,
            token: hash.finalize().into(),
            dimension,
            world,
            groups: plans,
            summary,
        })
    }

    /// Stable approval digest of the preflighted request.
    #[must_use]
    pub const fn token(&self) -> [u8; 32] {
        self.token
    }

    /// Submitted counts across all terrain and dependency groups.
    #[must_use]
    pub const fn summary(&self) -> Summary {
        self.summary
    }

    /// Original caller order for target filtering and checkpoint reporting.
    #[must_use]
    pub fn groups(&self) -> &[append::Plan<'a>] {
        &self.groups
    }

    /// Validate every original file again before any group is published.
    /// Report progress after each durable group or verified no-op. Once
    /// admitted, cancellation returns the committed prefix.
    ///
    /// # Errors
    /// Rejects stale approvals, cancellation during preflight, incompatible
    /// saves and storage failures. Call [`recover`] after interruption.
    pub fn apply(
        &self,
        session: &mut Session,
        approved: [u8; 32],
        stop: &Cancellation,
        on_progress: impl FnMut(&Progress),
    ) -> Result<Progress, Error> {
        if approved != self.token {
            return Err(Error::Approval);
        }
        admit(session, stop)?;
        if journal::world_id(session.root(), self.dimension)? != self.world {
            return Err(Error::Approval);
        }
        for group in &self.groups {
            if stop.cancelled() {
                return Err(Error::Cancelled);
            }
            group.revalidate(session, self.world)?;
        }
        checkpoint::apply(session, self, stop, on_progress)
    }
}

/// Check this expansion's workspace without creating files or taking a lock.
/// A standalone journal or maintenance checkpoint has a different owner.
///
/// # Errors
/// Rejects unknown, unsafe or unreadable expansion workspace entries.
pub fn pending(root: &Path) -> Result<bool, Error> {
    disk::pending(root)
}

/// Resolve only the last expansion decision. Return completed progress.
/// Prepare and approve a new collection before writing any remaining groups.
///
/// # Errors
/// Rejects changed worlds, unrelated pending operations, damaged records and
/// rollback or cleanup failures.
pub fn recover(session: &mut Session) -> Result<Option<Progress>, Error> {
    checkpoint::recover(session)
}
