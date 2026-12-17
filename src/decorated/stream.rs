//! Plan a column sweep with bounded live terrain for larger fresh worlds.
//!
//! One sweep owns conflicting placements in X then Z order. Each output
//! column waits until all centers that can update its structure owners
//! have finished. The spawn search and bonus chest add a local barrier.

use super::{ChunkPlan, Dependency, Error, Grid, footprint::RANGE};
use std::ops::RangeInclusive;

/// Current upper bound while start geometry is prepared for the whole sweep.
pub const MAX_AXIS: i32 = 128;
/// Number of placement columns between completion checks.
const BATCH: i32 = 4;
/// A structure can mutate saved piece state when participating eight chunks away.
const OWNER: i32 = 8;
/// The climate-origin spiral can read five chunks either side of its origin.
const SEARCH: i32 = 5;

/// Counts for the exact union of direct 26.4 dependencies.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    /// Requested full targets.
    pub full: u64,
    /// Decorated neighbors that can receive light.
    pub initialized: u64,
    /// Additional terrain that can receive feature writes.
    pub terrain: u64,
    /// Additional unzoomed biome records.
    pub noise_biomes: u64,
    /// Additional structure owners, without references.
    pub starts: u64,
}

impl Counts {
    /// Number of terrain-store records outside the actual selection.
    #[must_use]
    pub const fn support(&self) -> u64 {
        self.initialized + self.terrain + self.noise_biomes + self.starts
    }
}

/// One interval in the ordered sweep, using inclusive chunk X coordinates.
/// An empty interval requires no work. The live interval includes previously
/// generated columns still needed for lighting or the spawn search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Band {
    /// Materialize these columns in increasing X, Z order.
    pub load: RangeInclusive<i32>,
    /// Retain these terrain columns until this band finishes.
    pub live: RangeInclusive<i32>,
    /// Decorate only centers within one chunk of a target.
    pub centers: RangeInclusive<i32>,
    /// Resolve the global spawn and optional bonus chest after placement.
    pub resolve_spawn: bool,
    /// Finalize owned records in these columns, including earlier statuses.
    pub finish: RangeInclusive<i32>,
}

/// Read-only resource and ordering plan for one dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// Counts by final status, excluding scratch terrain.
    pub counts: Counts,
    /// Terrain extent in Z, including the three inner rings.
    pub depth: RangeInclusive<i32>,
    /// Largest simultaneous working set of terrain chunks. Does not include
    /// start geometry, lighting scratch or encoded output.
    pub peak_chunks: usize,
    /// Ordered steps. Work within a terrain or encoding phase can run in parallel.
    pub bands: Vec<Band>,
}

impl Schedule {
    /// Plan a bounded sweep. Supply the chunk X containing the initial spawn
    /// search origin, or `None` for a dimension without spawn work.
    ///
    /// # Errors
    /// Fails outside the current 128-chunk axis bound, at the world boundary
    /// or with a spawn origin outside the selected X range.
    pub fn plan(targets: &ChunkPlan, spawn_x: Option<i32>) -> Result<Self, Error> {
        let grid = Grid::bounded(targets, MAX_AXIS).map_err(|_| Error::StreamBounds)?;
        Self::new(&grid, spawn_x, BATCH)
    }

    fn new(grid: &Grid, spawn: Option<i32>, batch: i32) -> Result<Self, Error> {
        let x = grid.targets.x();
        if spawn.is_some_and(|at| !x.contains(&at)) || !(1..=BATCH).contains(&batch) {
            return Err(Error::StreamBounds);
        }
        let mut counts = Counts {
            full: grid.targets.chunk_count(),
            ..Counts::default()
        };
        for &(_, stage) in grid.support() {
            match stage {
                Dependency::InitializeLight => counts.initialized += 1,
                Dependency::Terrain => counts.terrain += 1,
                Dependency::NoiseBiomes => counts.noise_biomes += 1,
                Dependency::StructureStarts => counts.starts += 1,
            }
        }
        let mut bands = vec![];
        let mut peak_chunks = 0;
        let mut loaded = grid.first[0] - 1;
        let mut finished = *x.start() - RANGE - 1;
        let mut column = *x.start() - 1;
        let last = *x.end() + 1;
        let mut pending = spawn;
        while column <= last {
            let end = (column + batch - 1).min(last);
            let final_band = end == last;
            let west = (finished.max(grid.first[0])).min(column - 1);
            let east = if final_band { grid.last[0] } else { end + 1 };
            // Spawn selection reads through X+5. Torches may cross one
            // chunk edge, and their lighting reaches the following chunk.
            let resolve_spawn = pending.is_some_and(|at| final_band || end >= at + SEARCH + 2);
            if resolve_spawn {
                pending = None;
            }
            let mut ready = if final_band {
                *x.end() + RANGE
            } else {
                end - OWNER
            };
            if let Some(at) = pending {
                ready = ready.min(at - SEARCH - 3);
            }
            let width = usize::try_from(east - west + 1).map_err(|_| Error::Bounds)?;
            peak_chunks = peak_chunks.max(width * grid.depth);
            bands.push(Band {
                load: loaded + 1..=east,
                live: west..=east,
                centers: column..=end,
                resolve_spawn,
                finish: finished + 1..=ready,
            });
            loaded = east;
            finished = ready;
            column = end + 1;
        }
        Ok(Self {
            counts,
            depth: grid.first[1]..=grid.last[1],
            peak_chunks,
            bands,
        })
    }
}

#[cfg(test)]
mod tests;
