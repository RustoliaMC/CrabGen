//! Envelope, supports, stepped wing roofs and entrance.

use super::{Bricks, Clear, Dark, Effect, Error, Gray, Lamp, OreWorld, Painter};
impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    pub(super) fn building(&mut self) -> Result<(), Error> {
        self.fill(Clear, [0, 0, 0, 58, 25, 58])?;
        self.wing_roof(0)?;
        self.wing_roof(33)?;
        self.arches()?;
        self.entrance_wall()?;
        self.roof()?;
        self.lower_walls()?;
        self.middle_walls()?;
        self.upper_walls()?;
        self.supports()?;
        for layer in 0..5 {
            let lo = -1 - layer;
            let hi = 58 + layer;
            for x in [lo, hi] {
                self.fill(Clear, [x, layer * 2, lo, x, 23, hi])?;
            }
            for z in [lo, hi] {
                self.fill(Clear, [lo + 1, layer * 2, z, hi - 1, 23, z])?;
            }
        }
        Ok(())
    }

    fn supports(&mut self) -> Result<(), Error> {
        for i in 0..=6 {
            for j in 0..=6 {
                if (i == 3 && j == 0) || (i != 0 && i != 6 && j != 0 && j != 6) {
                    continue;
                }
                for x in 9 * i..9 * i + 4 {
                    for z in 9 * j..9 * j + 4 {
                        if self.overlaps([x, z, x, z]) {
                            self.point(Bricks, x, 0, z)?;
                            let mut at = self.frame.world([x, -1, z]);
                            while at[1] > -63 && self.state(at)?.1.replaceable {
                                self.world
                                    .set_block(at, self.rules.palette[Bricks as usize])?;
                                at[1] -= 1;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn wing_roof(&mut self, x: i32) -> Result<(), Error> {
        if !self.overlaps([x, 0, x + 23, 20]) {
            return Ok(());
        }
        self.fill(Gray, [x, 0, 0, x + 24, 0, 20])?;
        self.fill(Clear, [x, 1, 0, x + 24, 10, 20])?;
        for i in 0..4 {
            for (column, y, start) in [
                (x + i, i + 1, i),
                (x + i + 7, i + 5, i + 7),
                (x + 17 - i, i + 5, i + 7),
                (x + 24 - i, i + 1, i),
            ] {
                self.fill(Bricks, [column, y, start, column, y, 20])?;
            }
            self.fill(Bricks, [x + i + 1, i + 1, i, x + 23 - i, i + 1, i])?;
            self.fill(Bricks, [x + i + 8, i + 5, i + 7, x + 16 - i, i + 5, i + 7])?;
        }
        for [left, right, y, front, back] in [
            [4, 6, 4, 4, 20],
            [7, 17, 4, 4, 6],
            [18, 20, 4, 4, 20],
            [11, 13, 8, 11, 20],
        ] {
            self.fill(Gray, [x + left, y, front, x + right, y, back])?;
        }
        for z in [12, 15, 18] {
            self.point(Bricks, x + 12, 9, z)?;
        }
        let outer = if x == 0 { x + 5 } else { x + 19 };
        let inner = if x == 0 { x + 19 } else { x + 5 };
        for z in [20, 17, 14, 11, 8, 5] {
            self.point(Bricks, outer, 5, z)?;
        }
        for z in [19, 16, 13, 10, 7] {
            self.point(Bricks, inner, 5, z)?;
        }
        for u in [17, 14, 11, 8] {
            self.point(Bricks, if x == 0 { x + u } else { x + 24 - u }, 5, 5)?;
        }
        self.point(Bricks, inner, 5, 5)?;
        self.fill(Gray, [x + 11, 1, 12, x + 13, 7, 12])?;
        self.fill(Gray, [x + 12, 1, 11, x + 12, 7, 13])
    }

    fn arches(&mut self) -> Result<(), Error> {
        if !self.overlaps([22, 5, 35, 17]) {
            return Ok(());
        }
        self.fill(Clear, [25, 0, 0, 32, 8, 20])?;
        for z in [5, 9, 13, 17] {
            for (column, left, step) in [(24, 22, 1), (33, 34, -1)] {
                self.fill(Bricks, [column, 2, z, column, 4, z])?;
                self.fill(Bricks, [left, 4, z, left + 1, 4, z])?;
                self.point(Bricks, column + step, 5, z)?;
                self.point(Bricks, column + 2 * step, 6, z)?;
                self.point(Lamp, column + 2 * step, 5, z)?;
            }
            self.fill(Gray, [27, 6, z, 30, 6, z])?;
        }
        Ok(())
    }

    fn entrance_wall(&mut self) -> Result<(), Error> {
        if !self.overlaps([15, 20, 42, 21]) {
            return Ok(());
        }
        self.fill(Gray, [15, 0, 21, 42, 0, 21])?;
        self.fill(Clear, [26, 1, 21, 31, 3, 21])?;
        for (lo, hi, left) in [
            (12, 12, 21),
            (11, 11, 17),
            (10, 10, 16),
            (7, 9, 15),
            (6, 6, 16),
            (5, 5, 17),
            (4, 4, 21),
        ] {
            self.fill(Gray, [left, lo, 21, 57 - left, hi, 21])?;
        }
        for (y, left, right) in [(3, 22, 26), (2, 23, 25)] {
            self.fill(Gray, [left, y, 21, right, y, 21])?;
            self.fill(Gray, [57 - right, y, 21, 57 - left, y, 21])?;
        }
        self.fill(Bricks, [28, 4, 20, 29, 4, 21])?;
        for i in 1..=3 {
            self.point(Bricks, 28 - i, 4 - i, 21)?;
            self.point(Bricks, 29 + i, 4 - i, 21)?;
        }
        for start in [6, 9, 12] {
            for y in start..=12 {
                self.point(Dark, 28 - (y - start), y, 21)?;
                self.point(Dark, 29 + (y - start), y, 21)?;
            }
        }
        for i in [0, 2, 4] {
            for x in [22 - i, 35 + i] {
                self.fill(Dark, [x, 8, 21, x, 9, 21])?;
            }
        }
        self.fill(Clear, [15, 13, 21, 42, 15, 21])?;
        for (left, right, top) in [
            (15, 15, 6),
            (16, 16, 5),
            (17, 20, 4),
            (21, 21, 3),
            (22, 22, 2),
            (23, 24, 1),
            (42, 42, 6),
            (41, 41, 5),
            (37, 40, 4),
            (36, 36, 3),
            (33, 34, 1),
            (35, 35, 2),
        ] {
            self.fill(Clear, [left, 1, 21, right, top, 21])?;
        }
        Ok(())
    }

    fn roof(&mut self) -> Result<(), Error> {
        if !self.overlaps([21, 21, 36, 36]) {
            return Ok(());
        }
        self.fill(Gray, [21, 0, 22, 36, 0, 36])?;
        self.fill(Clear, [21, 1, 22, 36, 23, 36])?;
        for i in 0..4 {
            let left = 21 + i;
            let right = 36 - i;
            let y = 13 + i;
            for z in [left, right] {
                self.fill(Bricks, [left, y, z, right, y, z])?;
            }
            for x in [left, right] {
                self.fill(Bricks, [x, y, left + 1, x, y, right - 1])?;
            }
        }
        self.fill(Gray, [25, 16, 25, 32, 16, 32])?;
        for z in [25, 32] {
            for x in [25, 32] {
                self.fill(Bricks, [x, 17, z, x, 19, z])?;
            }
        }
        for (x, z, dx, dz) in [
            (26, 26, 1, 1),
            (26, 31, 1, -1),
            (31, 31, -1, -1),
            (31, 26, -1, 1),
        ] {
            self.point(Bricks, x, 20, z)?;
            self.point(Bricks, x + dx, 21, z + dz)?;
            self.point(Lamp, x + dx, 20, z + dz)?;
        }
        for (x, z, dx, dz) in [
            (28, 27, 1, 0),
            (27, 28, 0, 1),
            (28, 30, 1, 0),
            (30, 28, 0, 1),
        ] {
            self.fill(Gray, [x, 21, z, x + dx, 21, z + dz])?;
        }
        Ok(())
    }
}
