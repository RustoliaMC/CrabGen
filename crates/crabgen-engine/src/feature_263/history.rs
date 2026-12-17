//! Continue decoration using the host's committed, private feature columns.
//!
//! A source writes its bit in all nine touched columns, even if placement
//! changes no blocks. A complete column cannot be visited by a new source.

use super::{ChunkPos, FeaturePlan, FeatureWindow, PlanError, RunError};
use std::collections::HashMap;

/// Which of the column's nine neighbors (including itself) have already
/// decorated. Use the default only for a known pristine input. A missing
/// record for previously decorated terrain is a load failure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Writers(u16);

impl Writers {
    const ALL: u16 = 0x1ff;

    /// Decode the writer mask. Bits outside the 3 × 3 neighborhood are invalid.
    #[must_use]
    pub const fn from_bits(bits: u16) -> Option<Self> {
        if bits <= Self::ALL {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Bit zero denotes the northwest source, bit one north, through
    /// bit eight southeast. Coordinates are relative to the receiver.
    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// All direct sources ran. Publication still requires host validation.
    #[must_use]
    pub const fn is_complete(self) -> bool {
        self.0 == Self::ALL
    }
}

/// A request cannot be reconciled with the supplied decoration history.
#[derive(Debug, thiserror::Error)]
pub enum HistoryError<E> {
    /// The source order or coordinates were invalid.
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// No reliable history is available for this column.
    #[error("cannot read feature history at {position:?}: {source}")]
    Read {
        /// Absolute receiver coordinates.
        position: ChunkPos,
        /// Host reader failure.
        #[source]
        source: E,
    },
    /// Two observed receivers disagree about whether a source ran.
    #[error("inconsistent feature history for source {writer:?}")]
    Conflict {
        /// Affected source in absolute chunk coordinates.
        writer: ChunkPos,
    },
}

/// A privately staged receiver. Install all updates together with their
/// ordered effects, including those for partially decorated columns.
#[derive(Debug)]
pub struct Update<T> {
    /// Absolute destination.
    pub position: ChunkPos,
    /// Coverage after this step.
    pub writers: Writers,
    /// Updated feature data and any pending effects.
    pub value: T,
}

#[derive(Debug)]
struct Progress {
    before: Writers,
    after: Writers,
}

/// One extension of a single world's structure-free decoration history.
///
/// The host supplies a snapshot for one generation binding. Validate every
/// observed input revision, the request and ownership again before committing.
/// The writer mask is coverage information, not a revision or a copy of the
/// blocks. Preserve partial values across requests until they can be finished.
#[derive(Debug)]
pub struct FeatureStep {
    observed: Vec<(ChunkPos, Writers)>,
    progress: HashMap<ChunkPos, Progress>,
    pending: Option<FeaturePlan>,
    accepted: Vec<ChunkPos>,
}

impl FeatureStep {
    /// Read the metadata for the union of the requested source windows.
    /// Retain the caller's order among new sources. All receivers of an
    /// already completed source must reflect it, including border receivers.
    ///
    /// # Errors
    /// Rejects invalid orders, failed reads or conflicting observations of
    /// any writer visible in the read set. No placement runs at admission.
    pub fn new<E>(
        sources: &[ChunkPos],
        mut read: impl FnMut(ChunkPos) -> Result<Writers, E>,
    ) -> Result<Self, HistoryError<E>> {
        let all = FeaturePlan::new(sources)?;
        let mut observed = Vec::with_capacity(all.inputs.len());
        let mut progress = HashMap::with_capacity(all.inputs.len());
        let mut completed = HashMap::new();
        for &position in all.inputs() {
            let before =
                read(position).map_err(|source| HistoryError::Read { position, source })?;
            observed.push((position, before));
            progress.insert(
                position,
                Progress {
                    before,
                    after: before,
                },
            );
            // A receiver can be one column outside the admissible source
            // range. The parent plan already checked the coordinate margin.
            for bit in 0..9 {
                let writer = ChunkPos(position.0 + bit % 3 - 1, position.1 + bit / 3 - 1);
                let ran = before.bits() & (1 << bit) != 0;
                if ran && writer.check(super::SOURCE_RADIUS).is_err() {
                    return Err(HistoryError::Plan(PlanError::Bounds(writer)));
                }
                if completed.insert(writer, ran).is_some_and(|old| old != ran) {
                    return Err(HistoryError::Conflict { writer });
                }
            }
        }
        let mut fresh = Vec::new();
        for &writer in sources {
            if completed.get(&writer) == Some(&true) {
                continue;
            }
            fresh.push(writer);
            let window = writer
                .window(super::SOURCE_RADIUS)
                .map_err(|_| PlanError::Bounds(writer))?;
            for (index, receiver) in window.into_iter().enumerate() {
                // The writer lies in the opposite direction from the receiver.
                let entry = progress
                    .get_mut(&receiver)
                    .ok_or(HistoryError::Conflict { writer })?;
                entry.after.0 |= 1 << (8 - index);
            }
        }
        let pending = if fresh.is_empty() {
            None
        } else if fresh.len() == sources.len() {
            Some(all)
        } else {
            Some(FeaturePlan::new(&fresh)?)
        };
        Ok(Self {
            observed,
            progress,
            pending,
            accepted: fresh,
        })
    }

    /// Every observed receiver and prior mask, including unchanged columns.
    #[must_use]
    pub fn read_set(&self) -> &[(ChunkPos, Writers)] {
        &self.observed
    }

    /// Positions needing private working copies, each loaded exactly once
    /// during a successful execution. Empty for a repeated request.
    #[must_use]
    pub fn inputs(&self) -> &[ChunkPos] {
        self.pending.as_ref().map_or(&[], FeaturePlan::inputs)
    }

    /// New visits in the original logical order, including no-op placements.
    /// Append this slice to the host history only when all updates commit.
    /// Never derive this order from the scheduling of disjoint batches.
    #[must_use]
    pub fn accepted_sources(&self) -> &[ChunkPos] {
        &self.accepted
    }

    /// Number of new source visits.
    #[must_use]
    pub fn source_count(&self) -> usize {
        self.accepted.len()
    }

    /// Check coverage after a successful step, including earlier writes.
    ///
    /// # Errors
    /// Rejects invalid positions and targets without all nine known writers.
    pub fn check_target(&self, target: ChunkPos) -> Result<(), PlanError> {
        let writers = target
            .window(super::TARGET_RADIUS)
            .map_err(|_| PlanError::Bounds(target))?;
        let coverage = self.progress.get(&target).map_or(0, |p| p.after.bits());
        for (bit, writer) in writers.into_iter().enumerate() {
            if coverage & (1 << bit) == 0 {
                return Err(PlanError::Incomplete { target, writer });
            }
        }
        Ok(())
    }

    /// Load private values from the same snapshot as the masks. The loader
    /// receives the previous writer mask. Start from fresh terrain only for
    /// pristine values. Run placements as for [`FeaturePlan::execute`].
    /// Repeating an already covered request returns no updates.
    ///
    /// # Errors
    /// A failed load, cancellation, failed batch or ownership conflict
    /// discards all working values and returns no installable updates.
    pub fn execute<T, E>(
        &self,
        mut load: impl FnMut(ChunkPos, Writers) -> Result<T, E>,
        place: impl FnMut(&mut [FeatureWindow<'_, T>]) -> Result<(), E>,
    ) -> Result<Vec<Update<T>>, RunError<E>> {
        let Some(plan) = &self.pending else {
            return Ok(Vec::new());
        };
        let columns = plan.execute(|pos| load(pos, self.progress[&pos].before), place)?;
        Ok(columns
            .into_iter()
            .map(|(position, value)| Update {
                position,
                writers: self.progress[&position].after,
                value,
            })
            .collect())
    }
}
