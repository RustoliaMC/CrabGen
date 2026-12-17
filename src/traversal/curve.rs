//! A depth-first Hilbert walk clipped to a local rectangle.
//!
//! The full Anvil domain has at most 2^27 regions per axis. Local offsets
//! and the padded side fit u32, and every clipped area fits u64.

use crabgen_anvil::RegionPos;

fn dimensions(first: RegionPos, last: RegionPos) -> [u32; 2] {
    let span = |a: i32, b: i32| if a > b { 0 } else { a.abs_diff(b) + 1 };
    [span(first.x(), last.x()), span(first.z(), last.z())]
}

pub(super) fn area(first: RegionPos, last: RegionPos) -> u64 {
    let [width, depth] = dimensions(first, last);
    u64::from(width) * u64::from(depth)
}

#[derive(Clone, Debug)]
pub(super) struct Curve {
    origin: RegionPos,
    bounds: [u32; 2],
    pending: Vec<Tile>,
    remaining: u64,
}

impl Curve {
    pub(super) fn new(first: RegionPos, last: RegionPos) -> Self {
        let bounds = dimensions(first, last);
        let remaining = area(first, last);
        let mut pending = Vec::new();
        if remaining != 0 {
            let side = bounds[0].max(bounds[1]).next_power_of_two();
            // Each descent can leave three siblings pending.
            pending.reserve_exact(1 + 3 * side.ilog2() as usize);
            pending.push(Tile {
                x: 0,
                z: 0,
                side,
                swap: false,
                reverse: false,
            });
        }
        Self {
            origin: first,
            bounds,
            pending,
            remaining,
        }
    }

    pub(super) fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Skip a number of in-bounds regions and consume the following one.
    pub(super) fn advance(&mut self, skip: u64) -> Option<RegionPos> {
        self.advance_where(skip, |_, _| true)
    }

    /// Skip empty Hilbert subtrees before descending to individual
    /// regions. The predicate receives clipped, inclusive region bounds.
    pub(super) fn advance_where(
        &mut self,
        mut skip: u64,
        mut intersects: impl FnMut(RegionPos, RegionPos) -> bool,
    ) -> Option<RegionPos> {
        if skip >= self.remaining {
            self.pending.clear();
            self.remaining = 0;
            return None;
        }
        while let Some(tile) = self.pending.pop() {
            let area = tile.area(self.bounds);
            if area <= skip {
                // This also prunes tiles wholly outside the padded domain's
                // occupied rectangle, without visiting their descendants.
                self.remaining -= area;
                skip -= area;
            } else if tile.side == 1 {
                self.remaining -= 1;
                // Only leaves inside the original RegionPos bounds reach here.
                let x = self.origin.x().checked_add_unsigned(tile.x)?;
                let z = self.origin.z().checked_add_unsigned(tile.z)?;
                return RegionPos::new(x, z);
            } else {
                let at = |x, z| {
                    RegionPos::new(
                        self.origin.x().checked_add_unsigned(x)?,
                        self.origin.z().checked_add_unsigned(z)?,
                    )
                };
                let first = at(tile.x, tile.z)?;
                let last = at(
                    (tile.x + tile.side).min(self.bounds[0]) - 1,
                    (tile.z + tile.side).min(self.bounds[1]) - 1,
                )?;
                if intersects(first, last) {
                    self.pending.extend(tile.children().into_iter().rev());
                } else {
                    self.remaining -= area;
                }
            }
        }
        None
    }
}

/// One aligned square. The four orientations are the combinations of
/// swapping X and Z and reflecting both axes through the square's center.
#[derive(Debug, Clone, Copy)]
struct Tile {
    x: u32,
    z: u32,
    side: u32,
    swap: bool,
    reverse: bool,
}

impl Tile {
    fn area(self, [width, depth]: [u32; 2]) -> u64 {
        let dx = width.saturating_sub(self.x).min(self.side);
        let dz = depth.saturating_sub(self.z).min(self.side);
        u64::from(dx) * u64::from(dz)
    }

    fn children(self) -> [Self; 4] {
        let side = self.side / 2;
        // The first child swaps axes. The last swaps and reflects both.
        // Middle children retain the parent orientation.
        [
            ([0, 0], true, false),
            ([0, 1], false, false),
            ([1, 1], false, false),
            ([1, 0], true, true),
        ]
        .map(|([x, z], swap, reverse)| {
            let (x, z) = if self.swap { (z, x) } else { (x, z) };
            let (x, z) = if self.reverse { (1 - x, 1 - z) } else { (x, z) };
            Self {
                x: self.x + x * side,
                z: self.z + z * side,
                side,
                swap: self.swap ^ swap,
                reverse: self.reverse ^ reverse,
            }
        })
    }
}
