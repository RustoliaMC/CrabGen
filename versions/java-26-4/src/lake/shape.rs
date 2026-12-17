//! Union of ellipsoids and its outside face neighbors. Each 16 × 16 × 8
//! cell is visited in X, Z, Y order with Y fastest.

use super::{InvalidBound, Pos, Random, RandomSource};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Cell {
    Outside,
    Wall,
    Interior,
}

pub(super) struct Shape {
    base: Pos,
    cells: [Cell; 2048],
}

impl Shape {
    pub(super) fn draw(base: Pos, random: &mut Random) -> Result<Self, InvalidBound> {
        let mut shape = Self {
            base,
            cells: [Cell::Outside; 2048],
        };
        for _ in 0..4 + random.next_int_bound(4)? {
            let width = random.next_double() * 6.0 + 3.0;
            let height = random.next_double() * 4.0 + 2.0;
            let depth = random.next_double() * 6.0 + 3.0;
            let center = [
                random.next_double() * (16.0 - width - 2.0) + 1.0 + width / 2.0,
                random.next_double() * (8.0 - height - 4.0) + 2.0 + height / 2.0,
                random.next_double() * (16.0 - depth - 2.0) + 1.0 + depth / 2.0,
            ];
            shape.include(center, [width / 2.0, height / 2.0, depth / 2.0]);
        }
        Ok(shape)
    }

    fn include(&mut self, center: [f64; 3], radius: [f64; 3]) {
        let distance = |axis: usize, v: u8| {
            let d = (f64::from(v) - center[axis]) / radius[axis];
            d * d
        };
        for x in 1..15 {
            let dx = distance(0, x);
            for z in 1..15 {
                let dz = distance(2, z);
                if dx + dz >= 1.0 {
                    continue;
                }
                for y in 1..7 {
                    if dx + distance(1, y) + dz < 1.0 {
                        let i = (usize::from(x) * 16 + usize::from(z)) * 8 + usize::from(y);
                        self.cells[i] = Cell::Interior;
                        // The interior excludes the outer layer on every
                        // face. All six neighbor indices remain in bounds.
                        for j in [i - 128, i + 128, i - 8, i + 8, i - 1, i + 1] {
                            if self.cells[j] == Cell::Outside {
                                self.cells[j] = Cell::Wall;
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn cells(&self, kind: Cell) -> impl Iterator<Item = Pos> {
        let [x, y, z] = self.base;
        (0_i32..).zip(&self.cells).filter_map(move |(i, &cell)| {
            (cell == kind).then_some([x + (i >> 7), y + (i & 7), z + ((i >> 3) & 15)])
        })
    }
}
