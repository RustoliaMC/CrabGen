//! Direct FULL requests on the 26.4 generation pyramid.
//!
//! See docs/project/chunk-dependencies.md for the measured radii. Each
//! growing row mask represents a union of Chebyshev neighborhoods. A
//! cell joins the strongest layer it reaches, including concave corners.

use super::{Cancellation, ChunkPlan, Error, Grid, Phase, check};
use crabgen_java_26_4::light::Status;

pub(super) const RANGE: i32 = 11;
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

fn row_positions(mut mask: u64, left: i32, z: i32) -> impl Iterator<Item = Position> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let x = left + mask.trailing_zeros().cast_signed();
        mask &= mask - 1;
        Some([x, z])
    })
}

impl Footprint {
    // Checked by Grid::new before constructing this bounded footprint.
    pub(super) fn new(plan: &ChunkPlan) -> Result<Self, Error> {
        let left = *plan.x().start() - RANGE;
        let top = *plan.z().start() - RANGE;
        let height =
            usize::try_from(*plan.z().end() + RANGE - top + 1).map_err(|_| Error::Bounds)?;
        let width =
            usize::try_from(*plan.x().end() + RANGE - left + 1).map_err(|_| Error::Bounds)?;
        // One zero word on each side and one zero row above and below.
        // Nothing reaches the padding in the eleven expansion steps.
        let stride = width.div_ceil(64) + 2;
        let mut rows = vec![0_u64; stride * (height + 2)];
        for pos in plan.regions().flat_map(|mask| mask.chunks()) {
            let x = usize::try_from(pos.x - left).map_err(|_| Error::Bounds)?;
            let z = usize::try_from(pos.z - top).map_err(|_| Error::Bounds)?;
            rows[(z + 1) * stride + 1 + x / 64] |= 1 << (x % 64);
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
            for z in 0..height {
                let coordinate = top + i32::try_from(z).map_err(|_| Error::Bounds)?;
                for word in 0..stride - 2 {
                    let i = (z + 1) * stride + word + 1;
                    let vertical =
                        |index: usize| rows[index - stride] | rows[index] | rows[index + stride];
                    let bits = vertical(i);
                    next[i] = bits
                        | bits << 1
                        | bits >> 1
                        | vertical(i - 1) >> 63
                        | vertical(i + 1) << 63;
                    let x = left + i32::try_from(word * 64).map_err(|_| Error::Bounds)?;
                    let positions = |mask| row_positions(mask, x, coordinate);
                    support.extend(positions(next[i] & !rows[i]).map(|at| (at, stage)));
                    if distance == 1 {
                        centers.extend(positions(next[i]));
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
