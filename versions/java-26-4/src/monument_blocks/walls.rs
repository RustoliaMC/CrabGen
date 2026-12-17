//! Three stepped perimeter terraces.

use super::{Bricks, Clear, Effect, Error, Gray, OreWorld, Painter};
impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    pub(super) fn lower_walls(&mut self) -> Result<(), Error> {
        for (x, center, edge, step) in [(0, 5, 0, 1), (51, 52, 57, -1)] {
            self.fill(Gray, [x, 0, 21, x + 6, 0, 57])?;
            self.fill(Clear, [x, 1, 21, x + 6, 7, 57])?;
            self.fill(Gray, [center - 1, 4, 21, center + 1, 4, 53])?;
            self.terrace(edge, step, 1, 57)?;
            for z in (23..53).step_by(3).chain([52]) {
                self.point(Bricks, center, 5, z)?;
            }
            // The western terrace is written a second time after the dots.
            if x == 0 {
                self.terrace(edge, step, 1, 57)?;
            }
            self.fill(Gray, [center - 1, 1, 52, center + 1, 3, 52])?;
            self.fill(Gray, [center, 1, 51, center, 3, 53])?;
        }
        self.fill(Gray, [7, 0, 51, 50, 0, 57])?;
        self.fill(Clear, [7, 1, 51, 50, 10, 57])?;
        self.back_steps(1, 1, 57)
    }

    fn terrace(&mut self, edge: i32, step: i32, base: i32, back: i32) -> Result<(), Error> {
        for i in 0..4 {
            let x = edge + i * step;
            self.fill(Bricks, [x, base + i, 21, x, base + i, back - i])?;
        }
        Ok(())
    }

    fn back_steps(&mut self, edge: i32, base: i32, back: i32) -> Result<(), Error> {
        for i in 0..4 {
            self.fill(
                Bricks,
                [
                    edge + i,
                    base + i,
                    back - i,
                    57 - edge - i,
                    base + i,
                    back - i,
                ],
            )?;
        }
        Ok(())
    }

    pub(super) fn middle_walls(&mut self) -> Result<(), Error> {
        for (x, center, edge, step) in [(7, 12, 7, 1), (44, 45, 50, -1)] {
            if !self.overlaps([x, 21, x + 6, if x == 7 { 50 } else { 54 }]) {
                continue;
            }
            self.fill(Gray, [x, 0, 21, x + 6, 0, 50])?;
            self.fill(Clear, [x, 1, 21, x + 6, 10, 50])?;
            self.fill(Gray, [center - 1, 8, 21, center + 1, 8, 53])?;
            for i in 0..4 {
                let col = edge + i * step;
                self.fill(Bricks, [col, 5 + i, 21, col, 5 + i, 54])?;
            }
            for z in (21..=45).step_by(3) {
                self.point(Bricks, center, 9, z)?;
            }
        }
        self.fill(Gray, [14, 0, 44, 43, 0, 50])?;
        self.fill(Clear, [14, 1, 44, 43, 10, 50])?;
        for x in (12..=45).step_by(3) {
            self.point(Bricks, x, 9, 45)?;
            self.point(Bricks, x, 9, 52)?;
            if matches!(x, 12 | 18 | 24 | 33 | 39 | 45) {
                for (y, z) in [
                    (9, 47),
                    (9, 50),
                    (10, 45),
                    (10, 46),
                    (10, 51),
                    (10, 52),
                    (11, 47),
                    (11, 50),
                    (12, 48),
                    (12, 49),
                ] {
                    self.point(Bricks, x, y, z)?;
                }
            }
        }
        for i in 0..3 {
            self.fill(Gray, [8 + i, 5 + i, 54, 49 - i, 5 + i, 54])?;
        }
        self.fill(Bricks, [11, 8, 54, 46, 8, 54])?;
        self.fill(Gray, [14, 8, 44, 43, 8, 53])
    }

    pub(super) fn upper_walls(&mut self) -> Result<(), Error> {
        for (x, center, edge, step) in [(14, 19, 14, 1), (37, 38, 43, -1)] {
            self.fill(Gray, [x, 0, 21, x + 6, 0, 43])?;
            self.fill(Clear, [x, 1, 22, x + 6, 14, 43])?;
            self.fill(Gray, [center - 1, 12, 22, center + 1, 12, 39])?;
            self.fill(Bricks, [center - 1, 12, 21, center + 1, 12, 21])?;
            self.terrace(edge, step, 9, 43)?;
            for z in (23..=39).step_by(3) {
                self.point(Bricks, center, 13, z)?;
            }
        }
        self.fill(Gray, [21, 0, 37, 36, 0, 43])?;
        self.fill(Clear, [21, 1, 37, 36, 14, 43])?;
        self.fill(Gray, [21, 12, 37, 36, 12, 39])?;
        self.back_steps(15, 9, 43)?;
        for x in (21..=36).step_by(3) {
            self.point(Bricks, x, 13, 38)?;
        }
        Ok(())
    }
}
