//! Add generated Java 26.4 records to one region of a stopped save.
//!
//! Acquire a [`Session`] and recover previous work before planning.
//! The caller is responsible for generating compatible data from that
//! world's settings and a consistent neighborhood. A baseline must be
//! the independently known previous generator output, never a copy made
//! from the destination to bypass protection.
//!
//! Existing full records are immutable. An existing partial must either
//! match the proposed bytes exactly or match an explicit prior baseline
//! and advance to a later supported stage. All comparisons cover optional
//! stores and distinguish absence from an empty record.

mod classify;
pub(super) mod publish;
pub(super) mod stage;
#[cfg(test)]
mod tests;

pub use super::Error;
use super::{
    Cancellation, ChunkPos, Dimension, Files, Key, Ledger, Receipt, RegionPos, STORES, Scope,
    Session, Store, disk, files, session,
};
use crate::decorated::Record;
use std::collections::BTreeMap;

/// Terrain slot classifications. Array index is local Z and bit zero
/// denotes local X zero. Each submitted slot occurs in exactly one row set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Masks {
    /// Previously absent chunks to insert.
    pub inserted: [u32; 32],
    /// Verified previous partials to advance.
    pub promoted: [u32; 32],
    /// Existing full chunks that remain unchanged.
    pub skipped_full: [u32; 32],
    /// Existing partials identical to the supplied bytes.
    pub unchanged_partial: [u32; 32],
}

impl Masks {
    /// Count only positions contained in the caller's local Z rows. This
    /// separates requested terrain from additional support chunks.
    #[must_use]
    pub fn within(&self, rows: &[u32; 32]) -> Summary {
        let [inserted, promoted, skipped_full, unchanged_partial] = self.rows().map(|mask| {
            mask.iter()
                .zip(rows)
                .map(|(a, b)| (a & b).count_ones())
                .sum()
        });
        Summary {
            inserted,
            promoted,
            skipped_full,
            unchanged_partial,
        }
    }

    pub(in crate::save) fn rows(&self) -> [&[u32; 32]; 4] {
        [
            &self.inserted,
            &self.promoted,
            &self.skipped_full,
            &self.unchanged_partial,
        ]
    }

    pub(super) fn changed(&self, slot: usize) -> bool {
        let row = slot / 32;
        (self.inserted[row] | self.promoted[row]) & (1 << (slot % 32)) != 0
    }

    pub(in crate::save) fn valid(&self) -> bool {
        let mut written = false;
        for index in 0..32 {
            let mut seen = 0;
            for rows in self.rows() {
                if seen & rows[index] != 0 {
                    return false;
                }
                seen |= rows[index];
            }
            written |= self.inserted[index] | self.promoted[index] != 0;
        }
        written
    }
}

/// Counts of terrain slots. Optional entity and POI records follow the
/// same group decision.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Previously absent chunks to insert.
    pub inserted: u32,
    /// Verified partial chunks to advance.
    pub promoted: u32,
    /// Existing full chunks left unchanged.
    pub skipped_full: u32,
    /// Byte-identical partial chunks left unchanged.
    pub unchanged_partial: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Addition {
    pub(super) token: [u8; 32],
    pub(super) masks: Box<Masks>,
}

/// Borrowed input plan with a bounded index. Live NBT is never retained.
/// The target world, region, original file set and input bytes are pinned.
#[derive(Debug)]
pub struct Plan<'a> {
    base: super::Plan,
    addition: Addition,
    records: BTreeMap<usize, &'a Record>,
    timestamp: u32,
}

impl<'a> Plan<'a> {
    /// Classify one to 1,024 generated records in a single region.
    /// No file, directory or marker is created during this call.
    ///
    /// # Errors
    /// Rejects duplicate or mixed-region positions, damaged or incompatible
    /// inputs, conflicting partials, pending journals and cancellation.
    pub fn new(
        session: &Session,
        dimension: Dimension,
        records: impl IntoIterator<Item = &'a Record>,
        timestamp: u32,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        Self::with_baselines(session, dimension, records, [], timestamp, stop)
    }

    /// Authorize advancement of exact previous partials. Supply original
    /// generated NBT for each changed partial across all three stores.
    /// Existing full chunks remain protected regardless of the baseline.
    ///
    /// # Errors
    /// Also rejects conflicting or duplicate baselines, downgrades, and
    /// changes within an existing generation stage.
    pub fn with_baselines<'b>(
        session: &Session,
        dimension: Dimension,
        records: impl IntoIterator<Item = &'a Record>,
        baselines: impl IntoIterator<Item = &'b Record>,
        timestamp: u32,
        stop: &Cancellation,
    ) -> Result<Self, Error> {
        classify::plan(session, dimension, records, baselines, timestamp, stop)
    }

    /// Native dimension of all proposed records.
    #[must_use]
    pub const fn dimension(&self) -> Dimension {
        self.base.scope.dimension
    }

    /// Region coordinate covered by this group.
    #[must_use]
    pub const fn region(&self) -> RegionPos {
        self.base.scope.region
    }

    /// SHA-256 identity of the input files and proposed changes.
    #[must_use]
    pub const fn token(&self) -> [u8; 32] {
        self.addition.token
    }

    /// Exact slot classifications for progress and checkpoints.
    #[must_use]
    pub fn masks(&self) -> &Masks {
        &self.addition.masks
    }

    /// Counts of selected and unchanged chunks.
    #[must_use]
    pub fn summary(&self) -> Summary {
        self.masks().within(&[u32::MAX; 32])
    }

    /// Publish under the same locked world. Returns `None` when every
    /// chunk was already full or identical. Persist the returned receipt
    /// in a durable checkpoint before [`Receipt::acknowledge`].
    ///
    /// # Errors
    /// Rejects changed inputs, cancellation and storage failures. After
    /// interruption call [`super::recover`] before allowing another write.
    pub fn apply(
        &self,
        session: &mut Session,
        stop: &Cancellation,
    ) -> Result<Option<Receipt>, Error> {
        publish::apply(self, session, stop)
    }
}

fn payload(record: &Record, store: Store) -> Option<&[u8]> {
    match store {
        Store::Terrain => Some(&record.terrain),
        Store::Entities => record.entities.as_deref(),
        Store::Poi => record.points.as_deref(),
    }
}

fn position(record: &Record) -> ChunkPos {
    let [x, z] = record.position;
    ChunkPos::new(x, z)
}
