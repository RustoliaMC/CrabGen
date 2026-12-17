//! Shared castle shell, lava well and Nether wart garden.

use super::{Build, Effect, Error, OreWorld};

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Build<'_, W, F> {
    pub(super) fn castle(&mut self, garden: bool) -> Result<(), Error> {
        let p = self.p;
        self.bricks([0, 3, 0], [12, 4, 12])?;
        self.clear([0, 5, 0], [12, 13, 12])?;
        for x in [0, 11] {
            self.bricks([x, 5, 0], [x + 1, 12, 12])?;
        }
        for z in [11, 0] {
            for x in [2, 8] {
                self.bricks([x, 5, z], [x + 2, 12, z + 1])?;
            }
            self.bricks([5, 9, z], [7, 12, z + 1])?;
        }
        self.bricks([2, 11, 2], [10, 12, 10])?;
        if !garden {
            self.fill([5, 8, 0], [7, 8, 0], p.fence)?;
        }
        self.parapet()?;
        if garden {
            self.garden()?;
        }
        self.foundation()?;
        if !garden {
            self.bricks([5, 5, 5], [7, 5, 7])?;
            self.clear([6, 1, 6], [6, 4, 6])?;
            self.put([6, 0, 6], p.brick)?;
            self.put([6, 5, 6], p.lava)?;
            // The entrance requests a second tick after the state write.
            let at = self.frame.at([6, 5, 6]);
            if self.inside(at) {
                (self.sink)(self.world, Effect::Lava(at))?;
            }
        }
        Ok(())
    }

    fn parapet(&mut self) -> Result<(), Error> {
        let p = self.p;
        for i in (1..=11).step_by(2) {
            for z in [0, 12] {
                self.fill([i, 10, z], [i, 11, z], p.ew)?;
            }
            for x in [0, 12] {
                self.fill([x, 10, i], [x, 11, i], p.ns)?;
            }
            for at in [[i, 13, 0], [i, 13, 12], [0, 13, i], [12, 13, i]] {
                self.put(at, p.brick)?;
            }
            if i < 11 {
                for z in [0, 12] {
                    self.put([i + 1, 13, z], p.ew)?;
                }
                for x in [0, 12] {
                    self.put([x, 13, i + 1], p.ns)?;
                }
            }
        }
        for (x, z, id) in [(0, 0, p.ne), (0, 12, p.se), (12, 12, p.sw), (12, 0, p.nw)] {
            self.put([x, 13, z], id)?;
        }
        for z in (3..=9).step_by(2) {
            self.fill([1, 7, z], [1, 8, z], p.nsw)?;
            self.fill([11, 7, z], [11, 8, z], p.nse)?;
        }
        Ok(())
    }

    fn foundation(&mut self) -> Result<(), Error> {
        self.bricks([4, 2, 0], [8, 2, 12])?;
        self.bricks([0, 2, 4], [12, 2, 8])?;
        for z in [0, 9] {
            self.bricks([4, 0, z], [8, 1, z + 3])?;
        }
        for x in [0, 9] {
            self.bricks([x, 0, 4], [x + 3, 1, 8])?;
        }
        for x in 4..=8 {
            for z in 0..=2 {
                self.support(x, z)?;
                self.support(x, 12 - z)?;
            }
        }
        for x in 0..=2 {
            for z in 4..=8 {
                self.support(x, z)?;
                self.support(12 - x, z)?;
            }
        }
        Ok(())
    }

    fn garden(&mut self) -> Result<(), Error> {
        let p = self.p;
        for z in 4..=10 {
            self.fill([5, z + 1, z], [7, z + 1, z], p.step_n)?;
            if z >= 5 {
                self.bricks([5, if z >= 9 { 8 } else { 5 }, z], [7, z, z])?;
                self.clear([5, z + 2, z], [7, z + 5, z])?;
            }
        }
        self.fill([5, 12, 11], [7, 12, 11], p.step_n)?;
        self.fill([5, 6, 7], [5, 7, 7], p.nse)?;
        self.fill([7, 6, 7], [7, 7, 7], p.nsw)?;
        self.clear([5, 13, 12], [7, 13, 12])?;
        for (x, edge) in [(2, 2), (9, 10)] {
            for z in [2, 9] {
                self.bricks([x, 5, z], [x + 1, 5, z + 1])?;
            }
            self.bricks([edge, 5, 4], [edge, 5, 8])?;
        }
        for (x, id) in [(4, p.step_w), (8, p.step_e)] {
            for z in [2, 3, 9, 10] {
                self.put([x, 5, z], id)?;
            }
        }
        for (y, id) in [(4, p.sand), (5, p.wart)] {
            for x in [3, 8] {
                self.fill([x, y, 4], [x + 1, y, 8], id)?;
            }
        }
        Ok(())
    }
}
