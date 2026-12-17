//! Extend one selection in an offline Java 26.4 world.
//!
//! Preview is read-only. A confirmed edit must still match both the files
//! and the effective settings after taking exclusive ownership. Existing
//! full records are never candidates for replacement. The storage layer
//! independently verifies each partial before allowing it to advance.

mod generate;
mod publish;

use crate::{
    ChunkPlan, benchmark, decorated,
    profile::{Dimension, WorldSettings},
    save::{
        expansion,
        inherit::Settings,
        session::{self, Neighborhood, Session, Status},
    },
    selection::Selection,
};
use crabgen_anvil::ChunkPos;
use crabgen_scheduler::Cancellation;
use sha2::{Digest, Sha256};
use std::{fmt, num::NonZeroUsize, path::PathBuf};

/// One bounded operation. The world supplies all generation settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Existing, stopped save.
    pub world: PathBuf,
    /// Verified 26.4 data cache with reports, required for generation.
    pub data: PathBuf,
    /// Native dimension with no coordinate scaling.
    pub dimension: Dimension,
    /// At most 32 intersected chunks on each axis.
    pub area: Selection,
    /// Maximum number of CPU workers.
    pub threads: NonZeroUsize,
}

/// Inventory before generation. Partial is a status, not approval to overwrite.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Protected complete records.
    pub full: u64,
    /// Incomplete records needing an independent check.
    pub partial: u64,
    /// Slots absent from every store.
    pub missing: u64,
}

impl Counts {
    fn add(&mut self, status: &Status) {
        match status {
            Status::Absent => self.missing += 1,
            Status::Full => self.full += 1,
            Status::Partial(_) => self.partial += 1,
        }
    }
}

impl fmt::Display for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} full    {} partial    {} missing",
            self.full, self.partial, self.missing
        )
    }
}

/// Read-only classification of the requested footprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Native generation profile from the stopped save.
    pub settings: WorldSettings,
    /// Dimension selected by the caller.
    pub dimension: Dimension,
    /// Full target slots only.
    pub targets: Counts,
    /// Neighboring work, separate from the requested full count.
    pub support: Counts,
    /// Digest of the request, saved settings and current inventory.
    pub token: [u8; 32],
}

impl Preview {
    /// Whether at least one target lacks a full record.
    #[must_use]
    pub const fn needs_work(&self) -> bool {
        self.targets.missing > 0 || self.targets.partial > 0
    }
}

impl fmt::Display for Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{} · {}", self.dimension.label(), self.settings)?;
        writeln!(f, "Targets    {}", self.targets)?;
        writeln!(f, "Support    {}", self.support)?;
        if !self.needs_work() {
            return write!(f, "Every target is full. Nothing to change.");
        }
        writeln!(
            f,
            "Experimental generation. Back up the world and keep it stopped."
        )?;
        writeln!(
            f,
            "Full chunks stay unchanged. Unsupported partial records block generation."
        )?;
        write!(f, "Approval token ")?;
        for b in self.token {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Progress after confirmation. Only committed groups count as saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Recheck the inventory under the world lock.
    Checking,
    /// Calculate the requested records.
    Generating(decorated::Phase),
    /// Reconstruct independent baselines where applicable.
    Replaying(decorated::Phase),
    /// Verify all candidate changes before any publication.
    Preflight,
    /// Number of region groups made durable, and total.
    Committed(u64, u64),
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Checking => f.write_str("Checking the stopped world and its approval"),
            Self::Generating(phase) | Self::Replaying(phase) => {
                if matches!(self, Self::Replaying(_)) {
                    f.write_str("Checking previous generation · ")?;
                }
                match phase {
                    decorated::Phase::Prepare => {
                        f.write_str("Preparing inherited settings and structures")
                    }
                    decorated::Phase::Terrain => f.write_str("Generating terrain"),
                    decorated::Phase::Decoration { done, total } => {
                        write!(f, "Decorating column {} of {total}", done + 1)
                    }
                    decorated::Phase::Lighting => f.write_str("Lighting and encoding targets"),
                    decorated::Phase::Neighbors => f.write_str("Encoding neighboring chunks"),
                }
            }
            Self::Preflight => f.write_str("Validating all proposed changes"),
            Self::Committed(done, total) => write!(f, "Committed {done} of {total} region groups"),
        }
    }
}

/// Durable results. Cancellation between groups preserves the completed prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Report {
    /// Number of region groups finished including all-skipped groups.
    pub groups: u64,
    /// Total planned groups.
    pub total: u64,
    /// New or promoted full targets made durable.
    pub saved: u64,
    /// Existing full targets left intact.
    pub skipped: u64,
    /// Newly written or promoted neighboring records.
    pub support: u64,
}
impl Report {
    /// True for a fully satisfied selection, including an all-skipped request.
    #[must_use]
    pub const fn completed(&self) -> bool {
        self.groups == self.total
    }
}
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = if self.completed() {
            "complete"
        } else {
            "interrupted"
        };
        write!(
            f,
            "Expansion {status} · {} of {} groups · {} full targets saved · {} skipped · {} neighbors written",
            self.groups, self.total, self.saved, self.skipped, self.support
        )
    }
}

/// A compatibility, preparation or publication failure. Check for a pending
/// expansion receipt after a publication error before retrying.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Cancelled before the first group.
    #[error("Expansion cancelled")]
    Cancelled,
    /// The reviewed selection, settings or records no longer match.
    #[error("The save or expansion request changed. Review a fresh preview")]
    Approval,
    /// Ownership or input validation failed.
    #[error(transparent)]
    Session(#[from] session::Error),
    /// Incompatible generation settings or world clocks.
    #[error(transparent)]
    Settings(#[from] crate::save::inherit::Error),
    /// The data cache is unusable.
    #[error(transparent)]
    Data(#[from] crabgen_data::Error),
    /// Worker allocation or scheduling failed.
    #[error(transparent)]
    Pool(#[from] crabgen_scheduler::Error),
    /// Stopped-world difficulty could not be reproduced.
    #[error(transparent)]
    Difficulty(#[from] crabgen_java_26_4::spawn_traits::InvalidMultiplier),
    /// Failed to compute the complete neighborhood.
    #[error(transparent)]
    Generation(#[from] decorated::Error),
    /// A proposed target or partial was unsafe to publish.
    #[error(transparent)]
    Journal(#[from] crate::save::journal::Error),
    /// Failed to publish or acknowledge a group.
    #[error(transparent)]
    Commit(#[from] expansion::Error),
    /// The inventory did not cover every generated position.
    #[error("The generation footprint changed during expansion")]
    Footprint,
}

fn check(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        return Err(Error::Cancelled);
    }
    Ok(())
}

struct Inputs {
    settings: Settings,
    slots: Neighborhood,
    preview: Preview,
}

impl Request {
    fn inputs(&self, owner: Option<&Session>, stop: &Cancellation) -> Result<Inputs, Error> {
        check(stop)?;
        let plan = ChunkPlan::from(self.area);
        let neighbors = decorated::dependencies(&plan)?;
        let targets = || plan.regions().flat_map(|mask| mask.chunks());
        let positions = targets().chain(neighbors.iter().copied());
        let dim = self.dimension;
        let (settings, slots) = if let Some(session) = owner {
            (
                Settings::read(session, dim)?,
                Neighborhood::read(session, dim, positions, stop)?,
            )
        } else {
            (
                Settings::preview(&self.world, dim)?,
                Neighborhood::preview(&self.world, dim, positions, stop)?,
            )
        };
        let mut hash = Sha256::new();
        hash.update(b"CrabGen 26.4 direct expansion 1\0");
        hash.update(settings.fingerprint());
        hash.update(slots.identity());
        hash.update(self.area.shape().name().as_bytes());
        for x in self.area.center() {
            hash.update(x.to_be_bytes());
        }
        for n in self.area.dimensions() {
            hash.update(n.to_be_bytes());
        }
        hash.update(self.threads.get().to_be_bytes());
        hash.update(self.data.as_os_str().as_encoded_bytes());
        let count = |positions: &mut dyn Iterator<Item = ChunkPos>| {
            let mut n = Counts::default();
            for p in positions {
                n.add(slots.status(p).ok_or(Error::Footprint)?);
            }
            Ok::<_, Error>(n)
        };
        let preview = Preview {
            settings: settings.world(),
            dimension: dim,
            targets: count(&mut targets())?,
            support: count(&mut neighbors.into_iter())?,
            token: hash.finalize().into(),
        };
        check(stop)?;
        Ok(Inputs {
            settings,
            slots,
            preview,
        })
    }

    /// Read settings and classify the footprint without creating a lock or
    /// opening a generator. Partial compatibility is checked during apply.
    ///
    /// # Errors
    /// Rejects invalid bounds, unsafe saves, incompatible settings and cancellation.
    pub fn preview(&self, stop: &Cancellation) -> Result<Preview, Error> {
        Ok(self.inputs(None, stop)?.preview)
    }

    /// Revalidate approval before acquiring a writer and under its lock.
    /// Only publish after every proposed region group passes preflight.
    ///
    /// # Errors
    /// Rejects stale approvals, incompatible inputs, partial conflicts,
    /// failed generation, cancellation during admission or publication errors.
    pub fn apply(
        &self,
        approved: [u8; 32],
        stop: &Cancellation,
        mut notify: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        notify(Progress::Checking);
        let review = self.preview(stop)?;
        if review.token != approved {
            return Err(Error::Approval);
        }
        if !review.needs_work() {
            return Ok(Report {
                skipped: review.targets.full,
                ..Report::default()
            });
        }
        let mut owner = Session::acquire(&self.world)?;
        let inputs = self.inputs(Some(&owner), stop)?;
        if review != inputs.preview {
            return Err(Error::Approval);
        }
        let generated = self.compute(&inputs, stop, &mut notify)?;
        check(stop)?;
        notify(Progress::Preflight);
        inputs.settings.revalidate(&owner)?;
        inputs.slots.revalidate(&owner, stop)?;
        self.publish(&mut owner, &inputs, &generated, stop, notify)
    }
}
