//! Grid room foundations, doors and single cell variations.

use super::{
    Area, Cap, Paint, RandomSource, Room, Sponge,
    graph::{DOWN, EAST, Kind, NORTH, SOUTH, UP, WEST, has_ceiling},
};
use super::{Bricks, Clear, Dark, Effect, Error, Gray, Lamp, OreWorld, Painter};
impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Painter<'_, W, F> {
    pub(super) fn room(&mut self, room: Room, doors: &[u8; 75]) -> Result<(), Error> {
        let i = room.cell;
        match room.kind {
            Kind::Entry => self.entry(doors[i]),
            Kind::Core => self.vault(),
            Kind::Wing(true) => self.raised_wing(),
            Kind::Wing(false) => self.low_wing(),
            Kind::Penthouse => self.penthouse(),
            Kind::Wide | Kind::WideTall | Kind::Deep | Kind::DeepTall => self.double(room, doors),
            Kind::Tall => {
                self.base(i, doors[i], 8)?;
                self.tall([doors[i], doors[i + 25]])
            }
            Kind::Simple(design) => {
                self.base(i, doors[i], 4)?;
                self.simple(design, doors[i])
            }
            Kind::Sponge => {
                self.base(i, doors[i], 4)?;
                for x in 1..=6 {
                    for z in 1..=6 {
                        if self.random.next_int_bound(3)? != 0 {
                            let bottom = 2 + i32::from(self.random.next_int_bound(4)? != 0);
                            self.fill(Sponge, [x, bottom, z, x, 3, z])?;
                        }
                    }
                }
                self.dark_rim(doors[i])
            }
        }
    }

    fn base(&mut self, i: usize, doors: u8, height: i32) -> Result<(), Error> {
        if i >= 25 {
            self.floor(0, 0, doors)?;
        }
        if has_ceiling(i + if height == 8 { 25 } else { 0 }) {
            self.fill(Cap, [1, height, 1, 6, height, 6])?;
        }
        Ok(())
    }

    pub(super) fn floor(&mut self, x: i32, z: i32, doors: u8) -> Result<(), Error> {
        if doors & DOWN == 0 {
            return self.fill(Gray, [x, 0, z, x + 7, 0, z + 7]);
        }
        for (left, front, right, back) in [(0, 0, 2, 7), (5, 0, 7, 7), (3, 0, 4, 2), (3, 5, 4, 7)] {
            self.fill(Gray, [x + left, 0, z + front, x + right, 0, z + back])?;
        }
        for i in [2, 5] {
            self.fill(Bricks, [x + 3, 0, z + i, x + 4, 0, z + i])?;
        }
        for i in [2, 5] {
            self.fill(Bricks, [x + i, 0, z + 3, x + i, 0, z + 4])?;
        }
        Ok(())
    }

    pub(super) fn rim(
        &mut self,
        paint: Paint,
        y: i32,
        right: i32,
        back: i32,
        repeat_corner: bool,
    ) -> Result<(), Error> {
        for x in [0, right] {
            self.fill(paint, [x, y, 0, x, y, back])?;
        }
        self.fill(paint, [1, y, 0, right - i32::from(!repeat_corner), y, 0])?;
        self.fill(paint, [1, y, back, right - 1, y, back])
    }

    fn entry(&mut self, doors: u8) -> Result<(), Error> {
        for y in [3, 2, 1] {
            self.fill(Bricks, [0, y, 0, y - 1, y, 7])?;
            self.fill(Bricks, [8 - y, y, 0, 7, y, 7])?;
        }
        self.fill(Bricks, [0, 1, 7, 7, 3, 7])?;
        self.fill(Bricks, [1, 1, 0, 2, 3, 0])?;
        self.fill(Bricks, [5, 1, 0, 6, 3, 0])?;
        for (bit, area) in [
            (NORTH, [3, 1, 7, 4, 2, 7]),
            (WEST, [0, 1, 3, 1, 2, 4]),
            (EAST, [6, 1, 3, 7, 2, 4]),
        ] {
            if doors & bit != 0 {
                self.fill(Clear, area)?;
            }
        }
        Ok(())
    }

    fn simple(&mut self, design: i32, doors: u8) -> Result<(), Error> {
        // A vertical opening suppresses the pillar but still costs the coin toss.
        let column = design != 0
            && self.random.next_bool()
            && doors & (UP | DOWN) == 0
            && doors.count_ones() > 1;
        match design {
            0 => self.corner_lamps(doors)?,
            1 => self.lamp_posts(doors)?,
            _ => self.dark_rim(doors)?,
        }
        if column {
            for (y, paint) in [(1, Bricks), (2, Gray), (3, Bricks)] {
                self.fill(paint, [3, y, 3, 4, y, 4])?;
            }
        }
        Ok(())
    }

    fn corner_lamps(&mut self, doors: u8) -> Result<(), Error> {
        for (z, w) in [(0, 0), (5, 7)] {
            for (x, u, left) in [(0, 0, 1), (5, 7, 5)] {
                for y in [1, 3] {
                    self.fill(Bricks, [x, y, z, x + 2, y, z + 2])?;
                }
                self.fill(Gray, [u, 2, z, u, 2, z + 2])?;
                self.fill(Gray, [left, 2, w, left + 1, 2, w])?;
                self.point(Lamp, x + 1, 2, z + 1)?;
            }
        }
        for side in [SOUTH, NORTH, WEST, EAST] {
            if doors & side != 0 {
                self.fill(Bricks, wall(side, 3, 3, 4, 3))?;
            } else {
                let [x, _, z, x1, _, z1] = match side {
                    SOUTH => [3, 0, 0, 4, 0, 1],
                    NORTH => [3, 0, 6, 4, 0, 7],
                    WEST => [0, 0, 3, 1, 0, 4],
                    _ => [6, 0, 3, 7, 0, 4],
                };
                self.fill(Bricks, [x, 3, z, x1, 3, z1])?;
                self.fill(Gray, wall(side, 3, 2, 4, 2))?;
                self.fill(Bricks, [x, 1, z, x1, 1, z1])?;
            }
        }
        Ok(())
    }

    fn lamp_posts(&mut self, doors: u8) -> Result<(), Error> {
        let posts = [(2, 2), (2, 5), (5, 5), (5, 2)];
        for (x, z) in posts {
            self.fill(Bricks, [x, 1, z, x, 3, z])?;
        }
        for (x, z) in posts {
            self.point(Lamp, x, 2, z)?;
        }
        let corners = [(0, 0, 1, 1), (0, 7, 1, 6), (7, 7, 6, 6), (7, 0, 6, 1)];
        for (x, z, u, w) in corners {
            self.fill(Bricks, [i32::min(x, u), 1, z, i32::max(x, u), 3, z])?;
            self.fill(Bricks, [x, 1, w, x, 3, w])?;
        }
        for (x, z, u, w) in corners {
            self.point(Gray, u, 2, z)?;
            self.point(Gray, x, 2, w)?;
        }
        for side in [SOUTH, NORTH, WEST, EAST] {
            if doors & side == 0 {
                for (y, paint) in [(3, Bricks), (2, Gray), (1, Bricks)] {
                    self.fill(paint, wall(side, 1, y, 6, y))?;
                }
            }
        }
        Ok(())
    }

    fn dark_rim(&mut self, doors: u8) -> Result<(), Error> {
        for (y, paint) in [(1, Bricks), (2, Dark), (3, Bricks)] {
            self.rim(paint, y, 7, 7, false)?;
        }
        for side in [WEST, EAST, SOUTH, NORTH] {
            self.fill(Dark, wall(side, 3, 1, 4, 2))?;
        }
        for side in [SOUTH, NORTH, WEST, EAST] {
            if doors & side != 0 {
                self.fill(Clear, wall(side, 3, 1, 4, 2))?;
            }
        }
        Ok(())
    }

    fn tall(&mut self, levels: [u8; 2]) -> Result<(), Error> {
        self.rim(Bricks, 4, 7, 7, false)?;
        for (z, w) in [(1, 2), (5, 5)] {
            for (x, u) in [(2, 1), (5, 6)] {
                self.fill(Bricks, [x, 4, z, x, 4, z + 1])?;
                self.point(Bricks, u, 4, w)?;
            }
        }
        for (y, doors) in [(1, levels[0]), (5, levels[1])] {
            for side in [SOUTH, NORTH, WEST, EAST] {
                if doors & side != 0 {
                    for i in [2, 5] {
                        self.fill(Bricks, wall(side, i, y, i, y + 2))?;
                    }
                    self.fill(Bricks, wall(side, 3, y + 2, 4, y + 2))?;
                } else {
                    self.fill(Bricks, wall(side, 0, y, 7, y + 2))?;
                    self.fill(Gray, wall(side, 0, y + 1, 7, y + 1))?;
                }
            }
        }
        Ok(())
    }
}

fn wall(side: u8, lo: i32, bottom: i32, hi: i32, top: i32) -> Area {
    match side {
        SOUTH => [lo, bottom, 0, hi, top, 0],
        NORTH => [lo, bottom, 7, hi, top, 7],
        WEST => [0, bottom, lo, 0, top, hi],
        _ => [7, bottom, lo, 7, top, hi],
    }
}
