//! Restore private structure-free columns by replaying their earlier writers.
//! No cache or log I/O is performed here.

use super::{ChunkPos, FeaturePlan, FeatureWindow, PlanError, RunError, Update, Writers};
use crate::ErrorClass;
use std::collections::{HashMap, HashSet};

/// Host budgets for one in-memory reconstruction. Includes pristine targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryLimits {
    /// Maximum number of accepted source coordinates to inspect.
    pub max_history: usize,
    /// Maximum number of source callbacks to replay.
    pub max_sources: usize,
    /// Maximum number of distinct private columns to stage.
    pub max_inputs: usize,
}

/// A resource whose supplied budget was too small.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryLimit {
    /// Length of the committed prefix.
    History,
    /// Required source visits.
    Sources,
    /// Requested receivers and their transitive inputs.
    Inputs,
}

/// Recovery admission failed before placement. No values are installable.
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum RecoveryError<E> {
    /// No receiver was requested.
    #[error("feature recovery requires at least one receiver")]
    Empty,
    /// A destination was requested more than once.
    #[error("repeated recovery receiver {0:?}")]
    Duplicate(ChunkPos),
    /// Coordinates or source visits cannot form a fresh plan.
    #[error(transparent)]
    Plan(#[from] PlanError),
    /// A host limit would be exceeded. Do not truncate the history.
    #[error("feature recovery exceeds the {0:?} budget")]
    Limit(RecoveryLimit),
    /// A receiver's independent metadata was unavailable.
    #[error("cannot read recovery metadata at {position:?}: {source}")]
    Read {
        /// Absolute receiver coordinates.
        position: ChunkPos,
        /// Host failure while obtaining an authoritative mask.
        #[source]
        source: E,
    },
    /// A receiver disagrees with the committed source list.
    #[error("inconsistent recovery coverage at {position:?}")]
    Conflict {
        /// Absolute receiver coordinates.
        position: ChunkPos,
        /// Mask implied by the entire supplied history.
        expected: Writers,
        /// Mask reported by the host.
        observed: Writers,
    },
}

impl<E> RecoveryError<E> {
    /// A budget failure requires a new budget or a new recovery strategy.
    #[must_use]
    pub const fn class(&self) -> ErrorClass {
        match self {
            Self::Empty | Self::Duplicate(_) | Self::Limit(_) => ErrorClass::InvalidInput,
            Self::Plan(error) => error.class(),
            Self::Read { .. } => ErrorClass::GenerationFailure,
            Self::Conflict { .. } => ErrorClass::StaleDependencies,
        }
    }
}

/// A bounded replay of a committed source order, for a single world binding.
///
/// Only use deterministic callbacks whose complete inputs and effects are
/// confined to their nine columns and immutable generation data. The host
/// must verify the complete ordered history and placement version. Coverage
/// masks alone cannot detect reordered visits.
#[derive(Debug)]
pub struct RecoveryPlan {
    observed: Vec<(ChunkPos, Writers)>,
    targets: usize,
    sources: Vec<ChunkPos>,
    plan: Option<FeaturePlan>,
}

impl RecoveryPlan {
    /// Reconstruct the dependencies of private, pre-activation receivers.
    /// Supply every accepted visit from pristine terrain, in logical order.
    /// Read each independent coverage mask from the same committed snapshot.
    /// The requested positions are unique and may include pristine terrain.
    ///
    /// # Errors
    /// Rejects invalid coordinates, duplicates and exceeded limits before
    /// reading any masks. Rejects failed reads and conflicting coverage
    /// before loading private column values or invoking placement.
    pub fn new<E>(
        history: &[ChunkPos],
        requested: &[ChunkPos],
        limits: RecoveryLimits,
        mut read: impl FnMut(ChunkPos) -> Result<Writers, E>,
    ) -> Result<Self, RecoveryError<E>> {
        let selection = Selection::new(history, requested, limits)?;
        let plan = (!selection.sources.is_empty())
            .then(|| FeaturePlan::new(&selection.sources))
            .transpose()?;
        let mut observed = Vec::with_capacity(selection.inputs.len());
        let mut remaining = selection.inputs;
        let staged = plan.as_ref().map_or(&[][..], FeaturePlan::inputs);
        for &position in requested.iter().chain(staged) {
            if !remaining.remove(&position) {
                continue;
            }
            let expected = coverage(position, &selection.history)?;
            let mask = read(position).map_err(|source| RecoveryError::Read { position, source })?;
            if expected != mask {
                return Err(RecoveryError::Conflict {
                    position,
                    expected,
                    observed: mask,
                });
            }
            observed.push((position, mask));
        }
        Ok(Self {
            observed,
            targets: requested.len(),
            sources: selection.sources,
            plan,
        })
    }

    /// Required visits in logical order. Never append these to the host log.
    #[must_use]
    pub fn sources(&self) -> &[ChunkPos] {
        &self.sources
    }

    /// Revalidate these original revisions, the ordered history and demand
    /// before installing recovered private values. Requested receivers come first.
    #[must_use]
    pub fn read_set(&self) -> &[(ChunkPos, Writers)] {
        &self.observed
    }

    /// Load pristine terrain once per input. Apply each supplied visit once,
    /// following the batch rules of [`FeaturePlan::execute`]. Keep all effects
    /// private, including marks, flags, queued requests and block entities.
    /// Only requested values are returned, in request order. Other scratch
    /// columns may omit later writes and must not be installed.
    ///
    /// # Errors
    /// Failed loads, ownership errors and canceled placements discard all
    /// staged results. Recovery never schedules ticks or publishes chunks.
    pub fn execute<T, E>(
        &self,
        mut load: impl FnMut(ChunkPos) -> Result<T, E>,
        place: impl FnMut(&mut [FeatureWindow<'_, T>]) -> Result<(), E>,
    ) -> Result<Vec<Update<T>>, RunError<E>> {
        let requested = &self.observed[..self.targets];
        let mut restored = HashMap::with_capacity(self.targets);
        for &(position, writers) in requested {
            let value = if writers.bits() == 0 {
                Some(load(position).map_err(|source| RunError::Load { position, source })?)
            } else {
                None
            };
            restored.insert(position, value);
        }
        if let Some(plan) = &self.plan {
            for (at, value) in plan.execute(load, place)? {
                if let Some(slot) = restored.get_mut(&at) {
                    *slot = Some(value);
                }
            }
        }
        requested
            .iter()
            .map(|&(position, writers)| {
                let value = restored
                    .remove(&position)
                    .flatten()
                    .ok_or(RunError::Ownership)?;
                Ok(Update {
                    position,
                    writers,
                    value,
                })
            })
            .collect()
    }
}

struct Selection {
    inputs: HashSet<ChunkPos>,
    history: HashSet<ChunkPos>,
    sources: Vec<ChunkPos>,
}

impl Selection {
    fn new<E>(
        history: &[ChunkPos],
        requested: &[ChunkPos],
        limits: RecoveryLimits,
    ) -> Result<Self, RecoveryError<E>> {
        if requested.is_empty() {
            return Err(RecoveryError::Empty);
        }
        if history.len() > limits.max_history {
            return Err(RecoveryError::Limit(RecoveryLimit::History));
        }
        if requested.len() > limits.max_inputs {
            return Err(RecoveryError::Limit(RecoveryLimit::Inputs));
        }
        let mut inputs = HashSet::with_capacity(requested.len());
        for &position in requested {
            position
                .check(ChunkPos::TERRAIN_RADIUS)
                .map_err(|_| PlanError::Bounds(position))?;
            if !inputs.insert(position) {
                return Err(RecoveryError::Duplicate(position));
            }
        }
        let mut visited = HashSet::with_capacity(history.len());
        let mut sources = Vec::new();
        // Scan backwards. Later visits cannot affect earlier reads. Any
        // selected visit makes its entire prior window a possible dependency.
        for &source in history.iter().rev() {
            let window = source
                .window(super::SOURCE_RADIUS)
                .map_err(|_| PlanError::Bounds(source))?;
            if !visited.insert(source) {
                return Err(PlanError::Duplicate(source).into());
            }
            if window.iter().any(|p| inputs.contains(p)) {
                if sources.len() == limits.max_sources {
                    return Err(RecoveryError::Limit(RecoveryLimit::Sources));
                }
                for p in window {
                    if inputs.len() == limits.max_inputs && !inputs.contains(&p) {
                        return Err(RecoveryError::Limit(RecoveryLimit::Inputs));
                    }
                    inputs.insert(p);
                }
                sources.push(source);
            }
        }
        sources.reverse();
        Ok(Self {
            inputs,
            history: visited,
            sources,
        })
    }
}

fn coverage(position: ChunkPos, history: &HashSet<ChunkPos>) -> Result<Writers, PlanError> {
    let window = position
        .biome_window()
        .map_err(|_| PlanError::Bounds(position))?;
    let mut mask = 0;
    for (index, writer) in window.into_iter().enumerate() {
        if history.contains(&writer) {
            mask |= 1 << index;
        }
    }
    Writers::from_bits(mask).ok_or(PlanError::Bounds(position))
}
