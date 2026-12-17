//! Fixed spaces outside the regular room fitting process.

use super::{Bricks, Cap, Clear, Dark, Effect, Error, Gold, Gray, Lamp, OreWorld, Painter};
impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    pub(super) fn vault(&mut self) -> Result<(), Error> {
        self.fill(Cap, [1, 8, 0, 14, 8, 14])?;
        self.rim(Bricks, 7, 15, 15, true)?;
        for y in 1..=6 {
            let paint = if matches!(y, 2 | 6) { Gray } else { Bricks };
            for x in [0, 15] {
                for (lo, hi) in [(0, 1), (6, 9), (14, 15)] {
                    self.fill(paint, [x, y, lo, x, y, hi])?;
                }
            }
            for (left, right) in [(1, 1), (6, 9), (14, 14)] {
                self.fill(paint, [left, y, 0, right, y, 0])?;
            }
            self.fill(paint, [1, y, 15, 14, y, 15])?;
        }
        self.fill(Dark, [6, 3, 6, 9, 6, 9])?;
        self.fill(Gold, [7, 4, 7, 8, 5, 8])?;
        for y in [3, 6] {
            for x in [6, 9] {
                for z in [6, 9] {
                    self.point(Lamp, x, y, z)?;
                }
            }
        }
        for (x, z) in [
            (5, 6),
            (5, 9),
            (10, 6),
            (10, 9),
            (6, 5),
            (9, 5),
            (6, 10),
            (9, 10),
        ] {
            self.fill(Bricks, [x, 1, z, x, 2, z])?;
        }
        for x in [5, 10] {
            for z in [5, 10] {
                self.fill(Bricks, [x, 2, z, x, 6, z])?;
            }
        }
        for z in [1, 9] {
            for x in [5, 10] {
                self.fill(Bricks, [x, 7, z, x, 7, z + 5])?;
            }
        }
        for x in [1, 9] {
            for z in [5, 10] {
                self.fill(Bricks, [x, 7, z, x + 5, 7, z])?;
            }
        }
        for (z, t) in [(2, 2), (12, 13)] {
            for (x, u) in [(2, 3), (13, 12)] {
                self.fill(Bricks, [x, 1, z, x, 1, z + 1])?;
                self.point(Bricks, u, 1, t)?;
            }
        }
        Ok(())
    }

    pub(super) fn penthouse(&mut self) -> Result<(), Error> {
        self.fill(Bricks, [2, -1, 2, 11, -1, 11])?;
        for x in [0, 12] {
            self.fill(Gray, [x, -1, 0, x + 1, -1, 11])?;
        }
        for z in [0, 12] {
            self.fill(Gray, [2, -1, z, 11, -1, z + 1])?;
        }
        self.rim(Bricks, 0, 13, 13, false)?;
        for i in [2, 5, 8, 11] {
            self.point(Lamp, 0, 0, i)?;
            self.point(Lamp, 13, 0, i)?;
            self.point(Lamp, i, 0, 0)?;
        }
        for x in [2, 9] {
            self.fill(Bricks, [x, 0, 3, x + 2, 0, 9])?;
        }
        self.fill(Bricks, [4, 0, 9, 9, 0, 11])?;
        for (x, z) in [(5, 8), (8, 8), (10, 10), (3, 10)] {
            self.point(Bricks, x, 0, z)?;
        }
        for x in [3, 10] {
            self.fill(Dark, [x, 0, 3, x, 0, 7])?;
        }
        self.fill(Dark, [6, 0, 10, 7, 0, 10])?;
        for x in [3, 10] {
            for z in [2, 5, 8] {
                self.fill(Bricks, [x, 0, z, x, 2, z])?;
            }
        }
        for x in [5, 8] {
            self.fill(Bricks, [x, 0, 10, x, 2, 10])?;
        }
        self.fill(Dark, [6, -1, 7, 7, -1, 8])?;
        self.fill(Clear, [6, -1, 3, 7, -1, 4])?;
        self.elder(6, 1, 6)
    }

    fn beacon(&mut self, x: i32, y: i32, z: i32) -> Result<(), Error> {
        self.point(Bricks, x, y + 1, z)?;
        self.point(Lamp, x, y, z)?;
        self.point(Bricks, x, y - 1, z)
    }

    pub(super) fn raised_wing(&mut self) -> Result<(), Error> {
        self.fill(Bricks, [9, 3, 18, 13, 3, 20])?;
        for x in [9, 13] {
            self.fill(Bricks, [x, 0, 18, x, 2, 18])?;
        }
        for x in [9, 13] {
            self.beacon(x, 5, 20)?;
        }
        self.fill(Bricks, [7, 3, 7, 15, 3, 14])?;
        for x in [10, 12] {
            for z in [10, 12] {
                self.fill(Bricks, [x, 0, z, x, 6, z])?;
            }
            for y in [0, 4] {
                for z in [10, 12] {
                    self.point(Lamp, x, y, z)?;
                }
            }
        }
        for x in [8, 14] {
            for z in [7, 14] {
                self.fill(Bricks, [x, 0, z, x, 2, z])?;
            }
        }
        for x in [8, 14] {
            self.fill(Dark, [x, 3, 8, x, 3, 13])?;
        }
        self.elder(11, 5, 13)
    }

    pub(super) fn low_wing(&mut self) -> Result<(), Error> {
        for i in 0..4 {
            self.fill(Bricks, [10 - i, 3 - i, 20 - i, 12 + i, 3 - i, 20])?;
        }
        self.fill(Bricks, [7, 0, 6, 15, 0, 16])?;
        for x in [6, 16] {
            self.fill(Bricks, [x, 0, 6, x, 3, 20])?;
        }
        for x in [7, 15] {
            self.fill(Bricks, [x, 1, 7, x, 1, 20])?;
        }
        for x in [7, 13] {
            self.fill(Bricks, [x, 1, 6, x + 2, 3, 6])?;
        }
        for x in [8, 13] {
            self.fill(Bricks, [x, 1, 7, x + 1, 1, 7])?;
        }
        self.fill(Bricks, [9, 0, 5, 13, 0, 5])?;
        self.fill(Dark, [10, 0, 7, 12, 0, 7])?;
        for x in [8, 14] {
            self.fill(Dark, [x, 0, 10, x, 0, 12])?;
        }
        for z in [18, 15, 12, 9] {
            for x in [6, 16] {
                self.point(Lamp, x, 3, z)?;
            }
        }
        for z in [10, 12] {
            for x in [10, 12] {
                self.point(Lamp, x, 0, z)?;
            }
        }
        for x in [8, 14] {
            self.point(Lamp, x, 3, 6)?;
        }
        for z in [4, 18] {
            for x in [4, 18] {
                self.beacon(x, 1, z)?;
            }
        }
        for x in [9, 13] {
            self.point(Bricks, x, 7, 20)?;
        }
        for x in [6, 15] {
            self.fill(Bricks, [x, 0, 21, x + 1, 4, 21])?;
        }
        self.elder(11, 2, 16)
    }
}
