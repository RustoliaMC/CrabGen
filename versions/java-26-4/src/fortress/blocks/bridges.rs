//! Bridge decks, supports, junctions, stairs, ends and blaze thrones.

use super::{Build, Effect, Error, Key, OreWorld, Progress};
use crabgen_worldgen::random::LegacyRandom;
use crabgen_worldgen::random::RandomSource;

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Build<'_, W, F> {
    fn deck_supports(&mut self, x: i32) -> Result<(), Error> {
        for z in [0, 13] {
            self.bricks([x, 2, z], [x + 4, 2, z + 5])?;
        }
        for z in [0, 15] {
            self.bricks([x, 0, z], [x + 4, 1, z + 3])?;
        }
        for dx in x..=x + 4 {
            for z in 0..=2 {
                self.support(dx, z)?;
                self.support(dx, 18 - z)?;
            }
        }
        Ok(())
    }

    pub(super) fn crossing(&mut self) -> Result<(), Error> {
        self.bricks([7, 3, 0], [11, 4, 18])?;
        self.bricks([0, 3, 7], [18, 4, 11])?;
        self.clear([8, 5, 0], [10, 7, 18])?;
        self.clear([0, 5, 8], [18, 7, 10])?;
        for x in [7, 11] {
            for z in [0, 11] {
                self.bricks([x, 5, z], [x, 5, z + 7])?;
            }
        }
        for z in [7, 11] {
            for x in [0, 11] {
                self.bricks([x, 5, z], [x + 7, 5, z])?;
            }
        }
        self.deck_supports(7)?;
        for x in [0, 13] {
            self.bricks([x, 2, 7], [x + 5, 2, 11])?;
        }
        for x in [0, 15] {
            self.bricks([x, 0, 7], [x + 3, 1, 11])?;
        }
        for x in 0..=2 {
            for z in 7..=11 {
                self.support(x, z)?;
                self.support(18 - x, z)?;
            }
        }
        Ok(())
    }

    pub(super) fn bridge(&mut self) -> Result<(), Error> {
        self.bricks([0, 3, 0], [4, 4, 18])?;
        self.clear([1, 5, 0], [3, 7, 18])?;
        for x in [0, 4] {
            self.bricks([x, 5, 0], [x, 5, 18])?;
        }
        self.deck_supports(0)?;
        for (x, fence) in [(0, self.p.nse), (4, self.p.nsw)] {
            for (z, y) in [(1, 1), (4, 3), (14, 3), (17, 1)] {
                self.fill([x, y, z], [x, 4, z], fence)?;
            }
        }
        Ok(())
    }

    pub(super) fn end(&mut self, seed: i32) -> Result<(), Error> {
        let mut random = LegacyRandom::new(i64::from(seed));
        for x in 0..=4 {
            for y in [3, 4] {
                self.bricks([x, y, 0], [x, y, random.next_int_bound(8)?])?;
            }
        }
        for x in [0, 4] {
            self.bricks([x, 5, 0], [x, 5, random.next_int_bound(8)?])?;
        }
        for x in 0..=4 {
            self.bricks([x, 2, 0], [x, 2, random.next_int_bound(5)?])?;
        }
        for x in 0..=4 {
            for y in [0, 1] {
                self.bricks([x, y, 0], [x, y, random.next_int_bound(3)?])?;
            }
        }
        Ok(())
    }

    pub(super) fn junction(&mut self) -> Result<(), Error> {
        self.bricks([0, 0, 0], [6, 1, 6])?;
        self.clear([0, 2, 0], [6, 7, 6])?;
        for x in [0, 5] {
            for z in [0, 6] {
                self.bricks([x, 2, z], [x + 1, 6, z])?;
            }
        }
        for x in [0, 6] {
            for z in [0, 5] {
                self.bricks([x, 2, z], [x, 6, z + 1])?;
            }
        }
        for z in [0, 6] {
            self.bricks([2, 6, z], [4, 6, z])?;
            self.fill([2, 5, z], [4, 5, z], self.p.ew)?;
        }
        for x in [0, 6] {
            self.bricks([x, 6, 2], [x, 6, 4])?;
            self.fill([x, 5, 2], [x, 5, 4], self.p.ns)?;
        }
        self.footings(6)
    }

    pub(super) fn stairs(&mut self) -> Result<(), Error> {
        self.bricks([0, 0, 0], [6, 1, 6])?;
        self.clear([0, 2, 0], [6, 10, 6])?;
        for x in [0, 5] {
            self.bricks([x, 2, 0], [x + 1, 8, 0])?;
        }
        for x in [0, 6] {
            self.bricks([x, 2, 1], [x, 8, 6])?;
        }
        self.bricks([1, 2, 6], [5, 8, 6])?;
        self.fill([0, 3, 2], [0, 5, 4], self.p.ns)?;
        for z in [2, 4] {
            self.fill([6, 3, z], [6, 5, z], self.p.ns)?;
        }
        for x in (1..=5).rev() {
            self.bricks([x, 2, 5], [x, 7 - x, 5])?;
        }
        self.bricks([1, 7, 1], [5, 7, 4])?;
        self.clear([6, 8, 2], [6, 8, 4])?;
        self.bricks([2, 6, 0], [4, 8, 0])?;
        self.fill([2, 5, 0], [4, 5, 0], self.p.ew)?;
        self.footings(6)
    }

    pub(super) fn throne(
        &mut self,
        placed: bool,
        progress: &mut Progress,
        key: Key,
    ) -> Result<(), Error> {
        let p = self.p;
        self.clear([0, 2, 0], [6, 7, 7])?;
        self.bricks([1, 0, 0], [5, 1, 7])?;
        for y in 2..=4 {
            self.bricks([1, y, y - 1], [5, y, 7])?;
        }
        for x in [1, 5] {
            self.bricks([x, 2, 0], [x, 4, 2])?;
        }
        for x in [1, 5] {
            self.bricks([x, 5, 2], [x, 5, 3])?;
        }
        for x in [0, 6] {
            self.bricks([x, 5, 3], [x, 5, 8])?;
        }
        self.bricks([1, 5, 8], [5, 5, 8])?;
        for (x, id) in [(1, p.w), (5, p.e), (0, p.ne), (6, p.nw)] {
            self.put([x, 6, 3], id)?;
        }
        for x in [0, 6] {
            self.fill([x, 6, 4], [x, 6, 7], p.ns)?;
        }
        self.put([0, 6, 8], p.se)?;
        self.put([6, 6, 8], p.sw)?;
        self.fill([1, 6, 8], [5, 6, 8], p.ew)?;
        for y in [7, 8] {
            let x = y - 6;
            self.put([x, y, 8], p.e)?;
            self.fill([x + 1, y, 8], [5 - x, y, 8], p.ew)?;
            self.put([6 - x, y, 8], p.w)?;
        }
        let at = self.frame.at([3, 5, 5]);
        if !placed && self.inside(at) && progress.visited.insert(key) {
            self.world.set_block(at, p.spawner)?;
            (self.sink)(self.world, Effect::BlazeSpawner(at))?;
        }
        self.footings(6)
    }
}
