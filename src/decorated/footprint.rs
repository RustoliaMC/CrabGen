//! Direct FULL requests on the 26.4 generation pyramid.
//!
//! See docs/project/chunk-dependencies.md for the measured radii. Each
//! growing row mask represents a union of Chebyshev neighborhoods. A
//! cell joins the strongest layer it reaches, including concave corners.

use super::{Cancellation, ChunkPlan, Error, Grid, LIMIT, Phase, check};
use crabgen_java_26_4::light::Status;

const RANGE: i32 = 11;
const _: () = assert!(LIMIT + RANGE * 2 <= 64);
type Position = [i32; 2];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dependency {
    InitializeLight,
    Terrain,
    NoiseBiomes,
    StructureStarts,
}

pub(super) struct Footprint {
    support: Vec<(Position, Dependency)>,
    centers: Vec<Position>,
}

impl Footprint {
    // Checked by Grid::new before constructing this bounded footprint.
    pub(super) fn new(plan: &ChunkPlan) -> Result<Self, Error> {
        let left = *plan.x().start() - RANGE;
        let top = *plan.z().start() - RANGE;
        let height =
            usize::try_from(*plan.z().end() + RANGE - top + 1).map_err(|_| Error::Bounds)?;
        let mut rows = vec![0_u64; height];
        for pos in plan.regions().flat_map(|mask| mask.chunks()) {
            let z = usize::try_from(pos.z - top).map_err(|_| Error::Bounds)?;
            rows[z] |= 1 << (pos.x - left);
        }
        let mut support = Vec::new();
        let mut centers = Vec::new();
        let mut next = rows.clone();
        for distance in 1..=RANGE {
            let stage = match distance {
                1 => Dependency::InitializeLight,
                2 => Dependency::Terrain,
                3 => Dependency::NoiseBiomes,
                _ => Dependency::StructureStarts,
            };
            for (z, &current) in rows.iter().enumerate() {
                let vertical = current
                    | rows[z.saturating_sub(1)]
                    | rows.get(z + 1).copied().unwrap_or_default();
                next[z] = vertical | vertical << 1 | vertical >> 1;
                let mut added = next[z] & !current;
                let coordinate = top + i32::try_from(z).map_err(|_| Error::Bounds)?;
                while added != 0 {
                    let x = left + added.trailing_zeros().cast_signed();
                    support.push(([x, coordinate], stage));
                    added &= added - 1;
                }
                if distance == 1 {
                    let mut mask = next[z];
                    while mask != 0 {
                        centers.push([left + mask.trailing_zeros().cast_signed(), coordinate]);
                        mask &= mask - 1;
                    }
                }
            }
            std::mem::swap(&mut rows, &mut next);
        }
        // Preserve the direct generation task's outer X and inner Z loop.
        centers.sort_unstable();
        Ok(Self { support, centers })
    }
}

impl Grid {
    pub(super) fn light_window(&self, [x, z]: Position) -> [Status; 9] {
        [0, 1, 2, 3, 4, 5, 6, 7, 8].map(|index| {
            let pos = [x + index % 3 - 1, z + index / 3 - 1];
            if self.is_target(pos) {
                Status::Full
            } else if self.footprint.centers.binary_search(&pos).is_ok() {
                Status::InitializeLight
            } else {
                Status::Terrain
            }
        })
    }

    pub(super) fn support(&self) -> &[(Position, Dependency)] {
        &self.footprint.support
    }

    pub(super) fn chunk<'a, T>(&self, chunks: &'a [T], at: Position) -> Result<&'a T, Error> {
        let index = self.indices(chunks.len(), at)?[4];
        chunks.get(index).ok_or(Error::Bounds)
    }

    pub(super) fn decorate_windows<T>(
        &self,
        chunks: &mut [T],
        stop: &Cancellation,
        notify: &mut impl FnMut(Phase),
        mut place: impl FnMut([&mut T; 9]) -> Result<usize, Error>,
    ) -> Result<usize, Error> {
        let columns = self.footprint.centers.chunk_by(|a, b| a[0] == b[0]);
        let total = columns.clone().count();
        let mut slots = 0;
        for (done, column) in columns.enumerate() {
            notify(Phase::Decoration { done, total });
            for &at in column {
                check(stop)?;
                let indices = self.indices(chunks.len(), at)?;
                let window = chunks
                    .get_disjoint_mut(indices)
                    .map_err(|_| Error::Bounds)?;
                slots += place(window)?;
            }
        }
        Ok(slots)
    }
}
