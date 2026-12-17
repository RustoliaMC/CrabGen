//! Region priorities for generation. Membership and priority are independent.
//!
//! Use [`ChunkPlan::regions`] to walk a selection and [`hilbert`] for a custom
//! membership mask. Neither path reads a save or schedules generation.

mod curve;
#[cfg(test)]
mod tests;

use crate::ChunkPlan;
use crabgen_anvil::{ChunkPos, RegionPos};
use curve::Curve;
use std::iter::FusedIterator;

/// Stable orientation and clipping order used by this traversal.
pub const REVISION: u32 = 1;

impl ChunkPlan {
    /// Number of distinct regions containing at least one requested chunk.
    #[must_use]
    pub fn region_count(&self) -> u64 {
        let (first, last) = self.corners();
        self.mask.map_or_else(
            || curve::area(first.region(), last.region()),
            |area| area.region_count(),
        )
    }

    /// Visit intersecting regions in revision 1 Hilbert order.
    ///
    /// The iterator owns its bounds. It never materializes all region keys.
    /// Rectangular plans seek by clipped subtree areas. For shaped plans,
    /// `nth` visits nonempty masks in sequence and prunes empty subtrees.
    ///
    /// ```
    /// use crabgen_app::ChunkPlan;
    ///
    /// let plan = ChunkPlan::square(512, 0, 0)?;
    /// assert_eq!(plan.region_count(), 4);
    /// let chunks = plan.regions().flat_map(|region| region.chunks());
    /// assert_eq!(chunks.count(), 1024);
    /// # Ok::<(), crabgen_app::PlanError>(())
    /// ```
    pub fn regions(&self) -> Regions {
        let (first, last) = self.corners();
        let curve = Curve::new(first.region(), last.region());
        let remaining = self
            .mask
            .map_or_else(|| curve.remaining(), |area| area.region_count());
        Regions {
            curve,
            mask: self.mask,
            remaining,
            first,
            last,
        }
    }

    fn corners(&self) -> (ChunkPos, ChunkPos) {
        (
            ChunkPos::new(*self.x.start(), *self.z.start()),
            ChunkPos::new(*self.x.end(), *self.z.end()),
        )
    }
}

/// A selection's remaining nonempty regions. Cloning copies only the current
/// search path and bounds. The iterator is exact-sized on 64-bit targets.
#[derive(Debug, Clone)]
#[must_use = "traversal is lazy"]
pub struct Regions {
    curve: Curve,
    mask: Option<crate::selection::Selection>,
    remaining: u64,
    first: ChunkPos,
    last: ChunkPos,
}

impl Regions {
    fn advance(&mut self, skip: u64) -> Option<RegionMask> {
        if skip >= self.remaining {
            self.remaining = 0;
            return None;
        }
        self.remaining -= skip + 1;
        let Some(area) = self.mask else {
            let position = self.curve.advance(skip)?;
            return Some(RegionMask::clipped(position, self.first, self.last));
        };
        let mut left = skip;
        loop {
            let position = self
                .curve
                .advance_where(0, |lo, hi| area.intersects_regions(lo, hi))?;
            if let Some(mask) = RegionMask::from_rows(position, area.rows(position)) {
                if left == 0 {
                    return Some(mask);
                }
                left -= 1;
            }
        }
    }
}

impl Iterator for Regions {
    type Item = RegionMask;

    fn next(&mut self) -> Option<Self::Item> {
        self.advance(0)
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.advance(n as u64)
    }

    fn last(mut self) -> Option<Self::Item> {
        self.advance(self.remaining.checked_sub(1)?)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match usize::try_from(self.remaining) {
            Ok(n) => (n, Some(n)),
            Err(_) => (usize::MAX, None),
        }
    }

    #[cfg(target_pointer_width = "64")]
    fn count(self) -> usize {
        self.len()
    }
}

impl FusedIterator for Regions {}

#[cfg(target_pointer_width = "64")]
impl ExactSizeIterator for Regions {}

/// Visit an inclusive rectangle of regions with caller-defined membership.
///
/// For each in-bounds region, `membership` supplies 32 rows ordered by local
/// Z. Bit `x` in each row selects local X = `x`. The callback runs lazily
/// once per candidate region. Empty masks are skipped. Reversed bounds
/// produce an empty iterator without calling the callback.
///
/// ```
/// use crabgen_app::traversal::hilbert;
/// use crabgen_anvil::ChunkPos;
///
/// let key = ChunkPos::new(-1, 0).region();
/// let mut selected = hilbert(key, key, |_| {
///     let mut rows = [0; 32];
///     rows[0] = 1 << 31;
///     rows
/// });
/// let region = selected.next().unwrap();
/// assert_eq!(region.chunks().next(), Some(ChunkPos::new(-1, 0)));
/// ```
pub fn hilbert(
    first: RegionPos,
    last: RegionPos,
    membership: impl FnMut(RegionPos) -> [u32; 32],
) -> impl FusedIterator<Item = RegionMask> {
    clipped_hilbert(first, last, |_, _| true, membership)
}

/// A false intersection lets the traversal skip an entire subtree.
/// Leaves still use the same row masks as the public custom traversal.
pub(crate) fn clipped_hilbert(
    first: RegionPos,
    last: RegionPos,
    mut intersects: impl FnMut(RegionPos, RegionPos) -> bool,
    mut membership: impl FnMut(RegionPos) -> [u32; 32],
) -> impl FusedIterator<Item = RegionMask> {
    let mut curve = Curve::new(first, last);
    std::iter::from_fn(move || curve.advance_where(0, &mut intersects))
        .filter_map(move |position| RegionMask::from_rows(position, membership(position)))
        .fuse()
}

/// Nonempty selection of up to 1,024 chunk slots in a single region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionMask {
    position: RegionPos,
    rows: [u32; 32],
    count: u16,
}

impl RegionMask {
    pub(crate) fn from_rows(position: RegionPos, rows: [u32; 32]) -> Option<Self> {
        let total = rows.iter().map(|row| row.count_ones()).sum::<u32>();
        let count = u16::try_from(total).ok()?;
        (count != 0).then_some(Self {
            position,
            rows,
            count,
        })
    }

    fn clipped(position: RegionPos, first: ChunkPos, last: ChunkPos) -> Self {
        // RegionPos guarantees that the whole 32×32 region fits i32.
        // Intersect before subtracting so local coordinates are in 0..32.
        let axis = |region: i32, low: i32, high: i32| {
            let start = region * 32;
            let from = low.max(start) - start;
            let to = high.min(start + 31) - start;
            (from.cast_unsigned(), to.cast_unsigned())
        };
        let (x0, x1) = axis(position.x(), first.x, last.x);
        let (z0, z1) = axis(position.z(), first.z, last.z);
        let flags = (u32::MAX << x0) & (u32::MAX >> (31 - x1));
        let mut rows = [0; 32];
        rows[z0 as usize..=z1 as usize].fill(flags);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "each side is at most 32 chunks"
        )]
        let count = ((x1 - x0 + 1) * (z1 - z0 + 1)) as u16;
        Self {
            position,
            rows,
            count,
        }
    }

    /// Absolute region coordinates.
    #[must_use]
    pub const fn position(&self) -> RegionPos {
        self.position
    }

    /// Selected chunk count in `1..=1024`.
    #[must_use]
    pub const fn chunk_count(&self) -> u16 {
        self.count
    }

    /// Local Z rows. Bit zero corresponds to the westernmost chunk.
    #[must_use]
    pub const fn rows(&self) -> &[u32; 32] {
        &self.rows
    }

    /// Check an absolute chunk position, rejecting other regions.
    #[must_use]
    pub fn contains(&self, chunk: ChunkPos) -> bool {
        let slot = chunk.slot();
        chunk.region() == self.position && self.rows[slot / 32] & (1 << (slot % 32)) != 0
    }

    /// Iterate absolute chunk positions in ascending Anvil slot order,
    /// X increasing fastest. The iterator can outlive this mask.
    pub fn chunks(&self) -> Chunks {
        Chunks {
            rows: self.rows,
            x0: self.position.x() * 32,
            z0: self.position.z() * 32,
            row: 0,
            remaining: usize::from(self.count),
        }
    }
}

/// Selected chunks in a region, ordered by local Z and then local X.
#[derive(Clone, Debug)]
#[must_use = "traversal is lazy"]
pub struct Chunks {
    rows: [u32; 32],
    x0: i32,
    z0: i32,
    row: u8,
    remaining: usize,
}

impl Iterator for Chunks {
    type Item = ChunkPos;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(bits) = self.rows.get_mut(usize::from(self.row)) {
            if *bits == 0 {
                self.row += 1;
                continue;
            }
            let x = bits.trailing_zeros().cast_signed();
            *bits &= *bits - 1;
            self.remaining -= 1;
            return Some(ChunkPos::new(self.x0 + x, self.z0 + i32::from(self.row)));
        }
        None
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }

    fn count(self) -> usize {
        self.remaining
    }
}

impl ExactSizeIterator for Chunks {}
impl FusedIterator for Chunks {}
