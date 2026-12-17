//! Leaf-distance propagation and ordered exposed-face traversal.

use super::{Attempt, Cell, Error, Pos, TreeWorld};
use crate::deposits::Fluid;
use crate::feature_values::order_positions;

// Direction.values() order matters when two logs can claim the same leaf.
pub(super) const DIRECTIONS: [Pos; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

fn offset([x, y, z]: Pos, [dx, dy, dz]: Pos) -> Pos {
    [x + dx, y + dy, z + dz]
}

struct Shape {
    lo: Pos,
    hi: Pos,
    stride: [usize; 2],
    mask: Vec<bool>,
}

impl Shape {
    fn new<'a>(points: impl Iterator<Item = &'a Pos>) -> Result<Self, Error> {
        let mut lo = [i32::MAX; 3];
        let mut hi = [i32::MIN; 3];
        for p in points {
            for axis in 0..3 {
                lo[axis] = lo[axis].min(p[axis]);
                hi[axis] = hi[axis].max(p[axis]);
            }
        }
        let mut spans = [0; 3];
        for i in 0..3 {
            spans[i] = hi[i]
                .checked_sub(lo[i])
                .filter(|n| (0..128).contains(n))
                .ok_or(Error::Field("tree shape"))?
                .cast_unsigned() as usize
                + 1;
        }
        let [x, y, z] = spans;
        Ok(Self {
            lo,
            hi,
            stride: [y * z, z],
            mask: vec![false; x * y * z],
        })
    }

    fn contains(&self, p: Pos) -> bool {
        (0..3).all(|i| (self.lo[i]..=self.hi[i]).contains(&p[i]))
    }

    fn index(&self, [x, y, z]: Pos) -> usize {
        let [ox, oy, oz] = self.lo;
        (x - ox).cast_unsigned() as usize * self.stride[0]
            + (y - oy).cast_unsigned() as usize * self.stride[1]
            + (z - oz).cast_unsigned() as usize
    }

    fn mark(&mut self, p: Pos) {
        let i = self.index(p);
        self.mask[i] = true;
    }

    fn full(&self, p: Pos) -> bool {
        self.mask[self.index(p)]
    }

    fn faces(&self, mut f: impl FnMut(Pos, Pos) -> Result<(), Error>) -> Result<(), Error> {
        for [a, b, c] in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
            let mut p = self.lo;
            for u in self.lo[a]..=self.hi[a] {
                p[a] = u;
                for v in self.lo[b]..=self.hi[b] {
                    p[b] = v;
                    let mut last = false;
                    for w in self.lo[c]..=self.hi[c] + 1 {
                        p[c] = w;
                        let present = w <= self.hi[c] && self.full(p);
                        if present != last {
                            let mut previous = p;
                            previous[c] -= 1;
                            if present {
                                f(p, previous)?;
                            } else {
                                f(previous, p)?;
                            }
                        }
                        last = present;
                    }
                }
            }
        }
        Ok(())
    }
}

impl<W: TreeWorld> Attempt<'_, W> {
    pub(super) fn finish(&mut self) -> Result<(), Error> {
        let mut shape = Shape::new(self.logs.iter().chain(&self.foliage).chain(&self.extras))?;
        for &pos in self.logs.iter().chain(&self.extras) {
            shape.mark(pos);
        }
        order_positions(&mut self.logs);
        // Each frontier behaves as a stack. Only the distance 1 through 6
        // states are written, including repeated writes of the same state.
        let mut pending = std::mem::take(&mut self.logs);
        let mut next = Vec::new();
        for distance in 1_u8..=6 {
            while let Some(at) = pending.pop() {
                for delta in DIRECTIONS {
                    let neighbor = offset(at, delta);
                    if !shape.contains(neighbor) || shape.full(neighbor) {
                        continue;
                    }
                    let cell = self.read(neighbor)?;
                    if !cell.leaf() || cell.distance < distance {
                        continue;
                    }
                    self.world.set_tree_block(
                        neighbor,
                        cell.variants[usize::from(distance - 1)],
                        19,
                    )?;
                    shape.mark(neighbor);
                    next.push(neighbor);
                }
            }
            std::mem::swap(&mut pending, &mut next);
            if pending.is_empty() {
                break;
            }
        }
        for &pos in &self.foliage {
            shape.mark(pos);
        }
        shape.faces(|pos, other| {
            let a = self.read(pos)?;
            let b = self.read(other)?;
            let dy = other[1] - pos[1];
            self.edge(pos, a, b, dy)?;
            self.edge(other, b, a, -dy)
        })
    }

    fn edge(&mut self, at: Pos, state: Cell, neighbor: Cell, dy: i32) -> Result<(), Error> {
        if state.leaf() {
            if state.source() {
                self.world.schedule_fluid_tick(at, Fluid::Water, 5)?;
            }
            if state.distance != neighbor.distance + 1 {
                self.world.schedule_block_tick(at, state.info.default, 1)?;
            }
        } else if state.vine() && dy != -1 {
            self.update_vine(at, state)?;
        } else if state.info.default == self.rules.moss.carpet {
            self.moss_edge(at, false)?;
        } else if state.info.default == self.rules.moss.hanging {
            self.moss_edge(at, true)?;
        } else if state.info.default == self.rules.heart {
            self.world.schedule_block_tick(at, self.rules.heart, 1)?;
        } else if state.info.default == self.rules.propagule
            || state.info.default == self.rules.roots
        {
            if state.source() {
                self.world.schedule_fluid_tick(at, Fluid::Water, 5)?;
            }
            if state.info.default == self.rules.propagule
                && state.hanging
                && !self.read(super::up(at, 1))?.supports_propagule()
            {
                self.world.set_tree_block(at, self.rules.air, 2)?;
            }
        } else if state.info.default == self.rules.carpet && self.read(super::up(at, -1))?.air() {
            self.world.set_tree_block(at, self.rules.air, 2)?;
        } else if state.partner_y != 0 && dy == i32::from(state.partner_y) {
            // A tree can replace just the top of an existing two-block
            // flower. The exposed half then loses its counterpart.
            if state.info.default != neighbor.info.default || state.partner_y == neighbor.partner_y
            {
                self.world.set_tree_block(at, self.rules.air, 2)?;
            }
        } else if state.falling_sediment() {
            // FallingBlock.updateShape queues a two-tick check even for
            // supported sand beside a tree. No gravity simulation runs here.
            self.world.schedule_block_tick(at, state.info.default, 2)?;
        } else if state.info.default == self.rules.water && (state.source() || neighbor.source()) {
            self.world.schedule_fluid_tick(at, Fluid::Water, 5)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_spruce_logs_iterate_by_java_bucket_before_popping() {
        let mut logs: [Pos; 8] = [63, 64, 65, 66, 67, 68, 69, 70].map(|y| [-17, y, 29_999_967]);
        order_positions(&mut logs);
        assert_eq!(logs.map(|p| p[1]), [64, 63, 66, 65, 68, 67, 70, 69]);
    }

    #[test]
    fn shape_visits_only_exterior_faces_in_axis_order() {
        let one = [-17, 64, -1];
        let two = [-16, 64, -1];
        let mut shape = Shape::new([&one, &two].into_iter()).unwrap();
        shape.mark(one);
        shape.mark(two);
        let mut faces = Vec::new();
        shape
            .faces(|at, neighbor| {
                faces.push((at, neighbor));
                Ok(())
            })
            .unwrap();
        assert_eq!(faces.len(), 10);
        assert_eq!(faces[0], (one, [-17, 64, -2]));
        assert_eq!(faces[1], (one, [-17, 64, 0]));
        assert_eq!(faces[4], (one, [-17, 63, -1]));
        assert_eq!(faces[8], (one, [-18, 64, -1]));
        assert_eq!(faces[9], (two, [-15, 64, -1]));
        assert!(!faces.contains(&(one, two)));
        assert!(!faces.contains(&(two, one)));
    }

    #[test]
    fn shape_rejects_empty_or_oversized_bounds() {
        assert!(Shape::new(std::iter::empty()).is_err());
        assert!(Shape::new([&[0, 0, 0], &[128, 0, 0]].into_iter()).is_err());
    }
}
