//! Fitted two-cell rooms and their two-storey variants.

use super::{Bricks, Clear, Dark, Effect, Error, Gray, Lamp, OreWorld, Painter};
use super::{
    Cap, Room,
    graph::{EAST, NORTH, SOUTH, WEST, has_ceiling},
};
impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    pub(super) fn double(&mut self, room: Room, doors: &[u8; 75]) -> Result<(), Error> {
        let [width, height, length] = room.size;
        let wide = width == 16;
        let tall = height == 8;
        let first = room.cell;
        let second = first + if wide { 1 } else { 5 };
        if first >= 25 {
            self.floor(width - 8, length - 8, doors[second])?;
            self.floor(0, 0, doors[first])?;
        }
        let above = if tall { 25 } else { 0 };
        if has_ceiling(first + above) {
            self.fill(
                Cap,
                [
                    1,
                    height,
                    1,
                    if wide { 7 } else { 6 },
                    height,
                    if wide { 6 } else { 7 },
                ],
            )?;
        }
        if has_ceiling(second + above) {
            self.fill(
                Cap,
                [
                    if wide { 8 } else { 1 },
                    height,
                    if wide { 1 } else { 8 },
                    width - 2,
                    height,
                    length - 2,
                ],
            )?;
        }
        if tall {
            for y in 1..=7 {
                let paint = if matches!(y, 2 | 6) { Gray } else { Bricks };
                self.rim(paint, y, width - 1, length - 1, wide)?;
            }
            if wide {
                self.gallery()?;
            } else {
                for y in 1..=7 {
                    let paint = if matches!(y, 2 | 6) { Lamp } else { Dark };
                    self.fill(paint, [3, y, 7, 4, y, 8])?;
                }
            }
        } else {
            for (y, paint) in [(3, Bricks), (2, Gray), (1, Bricks)] {
                self.rim(paint, y, width - 1, length - 1, true)?;
            }
            if wide {
                self.fill(Bricks, [5, 1, 0, 10, 1, 4])?;
                self.fill(Gray, [6, 2, 0, 9, 2, 3])?;
                self.fill(Bricks, [5, 3, 0, 10, 3, 4])?;
                for x in [6, 9] {
                    self.point(Lamp, x, 2, 3)?;
                }
            } else {
                self.long_hall()?;
            }
        }
        for offset in (0..=above).step_by(25) {
            let y = if offset == 0 { 1 } else { 5 };
            if wide {
                self.wide_doors(doors[first + offset], doors[second + offset], y)?;
            } else {
                self.long_doors(doors[first + offset], doors[second + offset], y)?;
            }
        }
        Ok(())
    }

    fn wide_doors(&mut self, left: u8, right: u8, y: i32) -> Result<(), Error> {
        for (doors, x, side, column) in [(left, 3, WEST, 0), (right, 11, EAST, 15)] {
            for (bit, z) in [(SOUTH, 0), (NORTH, 7)] {
                if doors & bit != 0 {
                    self.fill(Clear, [x, y, z, x + 1, y + 1, z])?;
                }
            }
            if doors & side != 0 {
                self.fill(Clear, [column, y, 3, column, y + 1, 4])?;
            }
        }
        Ok(())
    }

    fn long_doors(&mut self, front: u8, back: u8, y: i32) -> Result<(), Error> {
        for (doors, side, z, mid, sides) in [
            (front, SOUTH, 0, 3, [EAST, WEST]),
            (back, NORTH, 15, 11, [WEST, EAST]),
        ] {
            if doors & side != 0 {
                self.fill(Clear, [3, y, z, 4, y + 1, z])?;
            }
            for bit in sides {
                if doors & bit == 0 {
                    continue;
                }
                let (x, step, post) = if bit == WEST { (0, 1, 1) } else { (7, 5, 6) };
                self.fill(Clear, [x, y, mid, x, y + 1, mid + 1])?;
                if y == 5 {
                    self.fill(Bricks, [step, 4, mid - 1, step + 1, 4, mid + 2])?;
                    for col in [mid - 1, mid + 2] {
                        self.fill(Bricks, [post, 1, col, post, 3, col])?;
                    }
                }
            }
        }
        Ok(())
    }

    fn long_hall(&mut self) -> Result<(), Error> {
        for z in [1, 13] {
            for y in [1, 3] {
                for x in [1, 6] {
                    self.fill(Bricks, [x, y, z, x, y, z + 1])?;
                }
            }
        }
        for z in [6, 9] {
            for x in [2, 5] {
                self.fill(Bricks, [x, 1, z, x, 3, z])?;
            }
        }
        for z in [6, 9] {
            self.fill(Bricks, [3, 2, z, 4, 2, z])?;
        }
        for x in [2, 5] {
            self.fill(Bricks, [x, 2, 7, x, 2, 8])?;
        }
        for (y, paint) in [(2, Lamp), (3, Bricks)] {
            for z in [5, 10] {
                for x in [2, 5] {
                    self.point(paint, x, y, z)?;
                }
            }
        }
        Ok(())
    }

    fn gallery(&mut self) -> Result<(), Error> {
        for (post, beam) in [(2, 3), (13, 11)] {
            self.fill(Bricks, [post, 1, 3, post, 7, 4])?;
            for z in [2, 5] {
                self.fill(Bricks, [beam, 1, z, beam + 1, 7, z])?;
            }
        }
        for x in [5, 10] {
            self.fill(Bricks, [x, 1, 3, x, 3, 4])?;
        }
        self.fill(Bricks, [5, 7, 2, 10, 7, 5])?;
        for z in [2, 5] {
            for x in [5, 10] {
                self.fill(Bricks, [x, 5, z, x, 7, z])?;
            }
        }
        for z in [2, 5] {
            for x in [6, 9] {
                self.point(Bricks, x, 6, z)?;
            }
        }
        for x in [5, 9] {
            self.fill(Bricks, [x, 4, 3, x + 1, 4, 4])?;
        }
        for x in [5, 10] {
            for z in [2, 5] {
                self.point(Lamp, x, 4, z)?;
            }
        }
        Ok(())
    }
}
