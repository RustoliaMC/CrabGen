//! Explicit approval and recovery of stopped-world maintenance.
//!
//! Preview is read-only. Applying a token recomputes the current plan
//! before acquiring a session, and again while holding exclusive ownership.
//! An interrupted run never resumes on its own.

mod display;
mod expansion;
pub use expansion::{Expansion, ExpansionPreview};

use super::{
    Cancellation, Error, Progress,
    selection::{self, Adjustment, Anchor},
};
use crate::{
    profile::Dimension,
    save::{
        maintenance::{self as engine, Operation, Plan, Side},
        session::{self, Session},
    },
};
use std::{
    fmt,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

/// Exact digest returned by a reviewed preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token([u8; 32]);

/// Invalid CLI or desktop token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Copy all 64 hexadecimal digits from the current maintenance preview")]
pub struct InvalidToken;

impl FromStr for Token {
    type Err = InvalidToken;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() != 64 || !value.as_bytes().iter().all(u8::is_ascii_hexdigit) {
            return Err(InvalidToken);
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(value.as_bytes().as_chunks::<2>().0) {
            let digits = std::str::from_utf8(pair).map_err(|_| InvalidToken)?;
            *byte = u8::from_str_radix(digits, 16).map_err(|_| InvalidToken)?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Requested change in one native dimension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Repack all stores without deleting chunks.
    Compact,
    /// Remove eligible full chunks and their associated records.
    Trim {
        /// Selection geometry or a saved anchor.
        anchor: Anchor,
        /// Optional size adjustment before classification.
        adjustment: Adjustment,
        /// Side eligible for removal.
        side: Side,
        /// Inclusive threshold in ticks. Unknown times are preserved with a filter.
        max_inhabited_time: Option<u64>,
    },
}

/// Explicit state of the two-step workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Read only, displaying one region group per page. Pages start at 1.
    Preview(NonZeroUsize),
    /// Require a fresh match for a separately supplied digest.
    Apply(Token),
}

/// A world-scoped maintenance request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Preview or explicitly confirm a change.
    Edit {
        /// Stopped world directory.
        world: PathBuf,
        /// Only this dimension may be targeted.
        dimension: Dimension,
        /// Operation requested by the caller.
        change: Change,
        /// Inspection or explicit mutation.
        mode: Mode,
    },
    /// Inspect an expansion or apply a separately reviewed token.
    Expand {
        /// Shape, stopped save and generation resources.
        request: Expansion,
        /// Absence always selects a read-only preview.
        confirm: Option<Token>,
    },
    /// Read-only query for interrupted work.
    Pending(PathBuf),
    /// Resolve only the interrupted transaction in this world.
    Recover(PathBuf),
}

/// Bounded immutable preview with exact per-region affected rows.
#[derive(Debug, Clone)]
pub struct Preview {
    /// Stopped world.
    pub world: PathBuf,
    /// Only this dimension is affected.
    pub dimension: Dimension,
    /// Original settings shown in the confirmation form.
    pub change: Change,
    /// Operation with the selection resolved in native coordinates.
    pub operation: Operation,
    /// Exact projected membership and logical sizes.
    pub plan: Arc<Plan>,
    /// Region group to display, starting at one.
    pub page: NonZeroUsize,
}

impl Preview {
    /// Approval applies to all affected groups, independent of the current page.
    #[must_use]
    pub fn token(&self) -> Token {
        Token(self.plan.token())
    }
}

/// Outcome of inspection, publication or explicit recovery.
#[derive(Debug, Clone)]
pub enum Report {
    /// Dry run with no session or writes.
    Preview(Preview),
    /// Resolved geometry, settings and current coverage for expansion.
    ExpansionPreview(Box<ExpansionPreview>),
    /// Expansion publication result, possibly interrupted.
    Expanded(crate::expand::Report),
    /// World with an interrupted expansion checkpoint.
    ExpansionPending(PathBuf),
    /// Expansion recovery resolved or discarded its active group.
    ExpansionRecovered(Option<Box<crate::save::expansion::Progress>>),
    /// Committed progress after publication or a cancellation.
    Applied(engine::Progress),
    /// Whether the save has a transaction or maintenance marker.
    Pending {
        /// Checked world.
        world: PathBuf,
        /// A transaction or checkpoint is present.
        pending: bool,
    },
    /// Recovered a pending request or found no committed progress.
    Recovered(Option<engine::Progress>),
}

impl Report {
    /// True only when a requested publication ended before every group was saved.
    #[must_use]
    pub const fn interrupted(&self) -> bool {
        match self {
            Self::Applied(progress) => progress.completed < progress.total,
            Self::Expanded(report) => !report.completed(),
            _ => false,
        }
    }
}

/// Phases for the CLI and desktop. Only committed groups increment progress.
#[derive(Debug, Clone, Copy)]
pub enum Stage {
    /// Read-only plan construction.
    Preview,
    /// Validate the reviewed plan against an exclusive session.
    Revalidate,
    /// Durable publication of one more group.
    Committed(engine::Progress),
    /// Current status of the expansion worker.
    Expanding(crate::expand::Progress),
    /// Resolve an interrupted operation.
    Recovery,
}

impl Stage {
    /// Completed and total work within this phase, for a progress bar.
    /// Only committed region groups represent durable progress.
    #[must_use]
    pub const fn counts(self) -> Option<(u64, u64)> {
        use crate::{decorated::Phase::Decoration, expand::Progress as ExpansionProgress};
        match self {
            Self::Expanding(
                ExpansionProgress::Generating(Decoration { done, total })
                | ExpansionProgress::Replaying(Decoration { done, total }),
            ) => Some((done as u64, total as u64)),
            Self::Expanding(ExpansionProgress::Committed(done, total)) => Some((done, total)),
            Self::Committed(p) => Some((p.completed, p.total)),
            _ => None,
        }
    }
}

impl Change {
    fn resolve(self, root: &Path, dimension: Dimension) -> Result<Operation, Error> {
        let Self::Trim {
            anchor,
            adjustment,
            side,
            max_inhabited_time,
        } = self
        else {
            return Ok(Operation::Compact);
        };
        let area = match anchor {
            Anchor::Area(area) => area,
            _ => selection::resolve(root, dimension, anchor)?.0,
        };
        Ok(Operation::Trim {
            selection: adjustment.apply(area)?,
            side,
            max_inhabited_time,
        })
    }
}

fn stopped(stop: &Cancellation) -> Result<(), Error> {
    if stop.cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

impl Request {
    pub(super) fn run(
        self,
        stop: &Cancellation,
        publish: impl FnMut(Progress),
    ) -> Result<super::Report, Error> {
        match self.execute(stop, publish) {
            Err(
                Error::Maintenance(engine::Error::Cancelled)
                | Error::Expansion(crate::expand::Error::Cancelled),
            ) => Err(Error::Cancelled),
            other => other.map(|r| super::Report::Maintenance(Box::new(r))),
        }
    }

    fn execute(
        self,
        stop: &Cancellation,
        mut publish: impl FnMut(Progress),
    ) -> Result<Report, Error> {
        let mut progress = |stage| publish(Progress::Maintenance(stage));
        match self {
            Self::Expand { request, confirm } => request.execute(confirm, stop, publish),
            Self::Pending(root) => pending(root, stop),
            Self::Recover(root) => recover(&root, stop, progress),
            Self::Edit {
                world,
                dimension,
                change,
                mode,
            } => {
                progress(Stage::Preview);
                // Reject unsafe layouts before reading a saved anchor.
                session::inspect(&world).map_err(engine::Error::from)?;
                let operation = change.resolve(&world, dimension)?;
                let plan = Plan::preview(&world, dimension, operation, stop)?;
                stopped(stop)?;
                match mode {
                    Mode::Preview(page) => {
                        let pages = plan.groups().len().max(1);
                        if page.get() > pages {
                            return Err(Error::Page { pages });
                        }
                        Ok(Report::Preview(Preview {
                            world,
                            dimension,
                            change,
                            operation,
                            plan: Arc::new(plan),
                            page,
                        }))
                    }
                    Mode::Apply(token) => {
                        // Even a missing lock file stays absent on stale approval.
                        if token.0 != plan.token() {
                            return Err(engine::Error::Approval.into());
                        }
                        if plan.groups().is_empty() {
                            return Ok(Report::Applied(engine::Progress {
                                token: token.0,
                                completed: 0,
                                total: 0,
                                removed_chunks: 0,
                                reclaimed_bytes: 0,
                            }));
                        }
                        progress(Stage::Revalidate);
                        stopped(stop)?;
                        let mut session = Session::acquire(&world).map_err(engine::Error::from)?;
                        if change.resolve(session.root(), dimension)? != operation {
                            return Err(engine::Error::Approval.into());
                        }
                        let saved = plan.apply(&mut session, token.0, stop, |p| {
                            progress(Stage::Committed(p));
                        })?;
                        Ok(Report::Applied(saved))
                    }
                }
            }
        }
    }
}

fn pending(root: PathBuf, stop: &Cancellation) -> Result<Report, Error> {
    session::inspect(&root).map_err(engine::Error::from)?;
    if crate::save::expansion::pending(&root)? {
        stopped(stop)?;
        return Ok(Report::ExpansionPending(root));
    }
    let pending = engine::pending(&root)?;
    stopped(stop)?;
    Ok(Report::Pending {
        world: root,
        pending,
    })
}

fn recover(
    root: &Path,
    stop: &Cancellation,
    mut publish: impl FnMut(Stage),
) -> Result<Report, Error> {
    use crate::save::expansion as checkpoint;
    session::inspect(root).map_err(engine::Error::from)?;
    let expanding = checkpoint::pending(root)?;
    if !expanding && !engine::pending(root)? {
        return Ok(Report::Recovered(None));
    }
    publish(Stage::Recovery);
    stopped(stop)?;
    let mut session = Session::acquire(root).map_err(engine::Error::from)?;
    stopped(stop)?;
    if expanding {
        Ok(Report::ExpansionRecovered(
            checkpoint::recover(&mut session)?.map(Box::new),
        ))
    } else {
        Ok(Report::Recovered(engine::recover(&mut session)?))
    }
}
