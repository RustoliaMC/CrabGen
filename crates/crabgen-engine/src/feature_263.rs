//! Ordered, overlapping Java 26.3 feature sources for a structure-free host.
//!
//! A source reads and writes a 3 × 3 neighborhood. The caller supplies its
//! observed order. A batch can be processed in parallel because its windows
//! share no columns. Conflicting sources keep their original order, including
//! indirect dependencies through a third source.
//!
//! This is an in-memory plan. The host owns the feature implementation,
//! immutable inputs, cancellation, worker limit and final publication.
//! Structure progress and other shared resources need additional coordination.

mod history;
mod recovery;

pub use history::{FeatureStep, HistoryError, Update, Writers};
pub use recovery::{RecoveryError, RecoveryLimit, RecoveryLimits, RecoveryPlan};

use crate::ChunkPos;
use std::collections::{HashMap, HashSet};

// Each receiver needs a full fresh terrain window. A complete destination
// in turn needs nine admissible sources, including its diagonal neighbors.
const SOURCE_RADIUS: i32 = ChunkPos::TERRAIN_RADIUS + 1;
const TARGET_RADIUS: i32 = SOURCE_RADIUS + 1;

/// A source order or requested destination cannot form a complete plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    /// At least one source must be supplied.
    #[error("no feature sources")]
    Empty,
    /// A source may execute only once in the supplied history.
    #[error("repeated feature source {0:?}")]
    Duplicate(ChunkPos),
    /// There is insufficient room for fresh terrain dependencies.
    #[error("feature window outside generation bounds at {0:?}")]
    Bounds(ChunkPos),
    /// One of the nine possible writers was absent.
    #[error("missing feature source {writer:?} for target {target:?}")]
    Incomplete {
        /// Destination to be finalized.
        target: ChunkPos,
        /// Missing source in the surrounding 3 × 3 square.
        writer: ChunkPos,
    },
}

/// A failed execution discards the private columns of the entire plan.
#[derive(Debug, thiserror::Error)]
pub enum RunError<E> {
    /// A required input could not be staged.
    #[error("cannot stage feature input {position:?}: {source}")]
    Load {
        /// Absolute column coordinates.
        position: ChunkPos,
        /// Host loader failure.
        #[source]
        source: E,
    },
    /// Host feature placement failed or the request was canceled.
    #[error("feature placement failed: {0}")]
    Placement(#[source] E),
    /// An internal ownership conflict prevented complete output.
    #[error("inconsistent feature column ownership")]
    Ownership,
}

#[derive(Debug)]
struct Visit {
    source: ChunkPos,
    slots: [usize; 9],
}

/// A single source and the nine private columns it can inspect or change.
#[derive(Debug)]
pub struct FeatureWindow<'a, T> {
    source: ChunkPos,
    columns: &'a mut [T; 9],
}

impl<T> FeatureWindow<'_, T> {
    /// The source whose feature seed and biome eligibility apply.
    #[must_use]
    pub const fn source(&self) -> ChunkPos {
        self.source
    }

    /// Northwest to southeast, X first. The center is at index four.
    pub fn columns(&mut self) -> [&mut T; 9] {
        self.columns.each_mut()
    }
}

/// Immutable coordinates and conflict order. There is no cached terrain or
/// world identity in a plan. Use one binding for all inputs of each execution.
#[derive(Debug)]
pub struct FeaturePlan {
    sources: HashSet<ChunkPos>,
    inputs: Vec<ChunkPos>,
    batches: Vec<Vec<Visit>>,
}

impl FeaturePlan {
    /// Plan one visit per source, in the order provided by the host.
    /// Only disjoint windows may be moved past each other. Include the
    /// earlier sources whose effects must be visible to these placements.
    /// Leave a ten-chunk margin for each source and eleven for a full target.
    ///
    /// # Errors
    /// Rejects an empty list, duplicate source or out-of-bounds dependency.
    pub fn new(sources: &[ChunkPos]) -> Result<Self, PlanError> {
        if sources.is_empty() {
            return Err(PlanError::Empty);
        }
        let mut plan = Self {
            sources: HashSet::new(),
            inputs: Vec::new(),
            batches: Vec::new(),
        };
        let mut indices = HashMap::new();
        let mut available = Vec::new();
        for &source in sources {
            if !plan.sources.insert(source) {
                return Err(PlanError::Duplicate(source));
            }
            let window = source
                .window(SOURCE_RADIUS)
                .map_err(|_| PlanError::Bounds(source))?;
            let slots = window.map(|position| {
                *indices.entry(position).or_insert_with(|| {
                    let index = plan.inputs.len();
                    plan.inputs.push(position);
                    available.push(0);
                    index
                })
            });
            // The last batch touching a column is a barrier for every
            // later reader, even if no block actually changed there.
            let batch = slots.iter().fold(0, |n, &i| n.max(available[i]));
            if batch == plan.batches.len() {
                plan.batches.push(Vec::new());
            }
            plan.batches[batch].push(Visit { source, slots });
            for i in slots {
                available[i] = batch + 1;
            }
        }
        Ok(plan)
    }

    /// Unique columns in first-use order. The host can budget storage and
    /// reserve all inputs before the first placement.
    #[must_use]
    pub fn inputs(&self) -> &[ChunkPos] {
        &self.inputs
    }

    /// Check direct writer coverage for a requested destination.
    /// The caller still supplies prior feature history and decides which
    /// output revisions can be committed.
    ///
    /// # Errors
    /// Fails if a source is absent or the target is outside the world.
    pub fn check_target(&self, target: ChunkPos) -> Result<(), PlanError> {
        for writer in target
            .window(TARGET_RADIUS)
            .map_err(|_| PlanError::Bounds(target))?
        {
            if !self.sources.contains(&writer) {
                return Err(PlanError::Incomplete { target, writer });
            }
        }
        Ok(())
    }

    /// Load one private column per input, then dispatch disjoint windows.
    /// Finish the entire batch before returning from `place`. Keep writes,
    /// ordered ticks and other effects inside the staged columns. No callback
    /// may publish partial work. The host can return an error to cancel.
    ///
    /// Results include the partially decorated border in [input order](Self::inputs).
    /// Use [writer coverage](Self::check_target) before finalizing a destination.
    ///
    /// # Errors
    /// Propagates staging and placement errors. Incomplete ownership of a
    /// column fails the whole operation.
    pub fn execute<T, E>(
        &self,
        mut load: impl FnMut(ChunkPos) -> Result<T, E>,
        mut place: impl FnMut(&mut [FeatureWindow<'_, T>]) -> Result<(), E>,
    ) -> Result<Vec<(ChunkPos, T)>, RunError<E>> {
        let mut columns = Vec::with_capacity(self.inputs.len());
        for &position in &self.inputs {
            let column = load(position).map_err(|source| RunError::Load { position, source })?;
            columns.push(Some(column));
        }
        let mut active = Vec::new();
        for batch in &self.batches {
            for visit in batch {
                let values = visit.slots.map(|i| columns[i].take());
                active.push(complete(values).ok_or(RunError::Ownership)?);
            }
            let mut windows = batch
                .iter()
                .zip(&mut active)
                .map(|(visit, columns)| FeatureWindow {
                    source: visit.source,
                    columns,
                })
                .collect::<Vec<_>>();
            place(&mut windows).map_err(RunError::Placement)?;
            for (visit, values) in batch.iter().zip(active.drain(..)) {
                for (i, value) in visit.slots.into_iter().zip(values) {
                    columns[i] = Some(value);
                }
            }
        }
        self.inputs
            .iter()
            .copied()
            .zip(columns)
            .map(|(pos, value)| value.map(|column| (pos, column)).ok_or(RunError::Ownership))
            .collect()
    }
}

fn complete<T>(values: [Option<T>; 9]) -> Option<[T; 9]> {
    let [nw, north, ne, west, center, east, sw, south, se] = values;
    Some([nw?, north?, ne?, west?, center?, east?, sw?, south?, se?])
}
