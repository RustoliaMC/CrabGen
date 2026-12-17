//! Five-block corridors, enclosed stairs, bridge balconies and chests.

use super::{Build, Effect, Error, Key, OreWorld, Progress};
use crabgen_worldgen::random::RandomSource;

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Build<'_, W, F> {
    fn small_base(&mut self) -> Result<(), Error> {
        self.bricks([0, 0, 0], [4, 1, 4])?;
        self.clear([0, 2, 0], [4, 5, 4])
    }

    fn small_roof(&mut self) -> Result<(), Error> {
        self.bricks([0, 6, 0], [4, 6, 4])?;
        self.footings(4)
    }

    fn windows(&mut self, x: i32) -> Result<(), Error> {
        for z in [1, 3] {
            self.fill([x, 3, z], [x, 4, z], self.p.ns)?;
        }
        Ok(())
    }

    pub(super) fn corridor(&mut self, crossing: bool) -> Result<(), Error> {
        self.small_base()?;
        if crossing {
            for z in [0, 4] {
                for x in [0, 4] {
                    self.bricks([x, 2, z], [x, 5, z])?;
                }
            }
        } else {
            for x in [0, 4] {
                self.bricks([x, 2, 0], [x, 5, 4])?;
            }
            for x in [0, 4] {
                self.windows(x)?;
            }
        }
        self.small_roof()
    }

    pub(super) fn turn(
        &mut self,
        left: bool,
        needs_chest: bool,
        progress: &mut Progress,
        key: Key,
    ) -> Result<(), Error> {
        self.small_base()?;
        let wall = if left { 4 } else { 0 };
        self.bricks([wall, 2, 0], [wall, 5, 4])?;
        self.windows(wall)?;
        self.bricks([4 - wall, 2, 0], [4 - wall, 5, 0])?;
        let start = i32::from(!left);
        self.bricks([start, 2, 4], [start + 3, 5, 4])?;
        for x in [1, 3] {
            self.fill([x, 3, 4], [x, 4, 4], self.p.ew)?;
        }
        let at = self.frame.at([if left { 3 } else { 1 }, 2, 3]);
        if needs_chest && self.inside(at) && progress.visited.insert(key) && !self.read(at)?.chest()
        {
            let id = self.chest_orientation(at)?;
            self.world.set_block(at, id)?;
            let loot_seed = self.random.next_long();
            (self.sink)(self.world, Effect::Chest { at, loot_seed })?;
        }
        self.small_roof()
    }

    pub(super) fn descent(&mut self) -> Result<(), Error> {
        for z in 0..=9 {
            let floor = 1.max(7 - z);
            let roof = 13.min((floor + 5).max(14 - z));
            self.bricks([0, 0, z], [4, floor, z])?;
            self.clear([1, floor + 1, z], [3, roof - 1, z])?;
            if z <= 6 {
                self.fill([1, floor + 1, z], [3, floor + 1, z], self.p.step_s)?;
            }
            self.bricks([0, roof, z], [4, roof, z])?;
            for x in [0, 4] {
                self.bricks([x, floor + 1, z], [x, roof - 1, z])?;
            }
            if z % 2 == 0 {
                for x in [0, 4] {
                    self.fill([x, floor + 2, z], [x, floor + 3, z], self.p.ns)?;
                }
            }
            for x in 0..=4 {
                self.support(x, z)?;
            }
        }
        Ok(())
    }

    pub(super) fn balcony(&mut self) -> Result<(), Error> {
        let p = self.p;
        self.bricks([0, 0, 0], [8, 1, 8])?;
        self.clear([0, 2, 0], [8, 5, 8])?;
        self.bricks([0, 6, 0], [8, 6, 5])?;
        for x in [0, 6] {
            self.bricks([x, 2, 0], [x + 2, 5, 0])?;
        }
        for x in [1, 7] {
            self.fill([x, 3, 0], [x, 4, 0], p.ew)?;
        }
        self.bricks([0, 2, 4], [8, 2, 8])?;
        for x in [1, 6] {
            self.clear([x, 1, 4], [x + 1, 2, 4])?;
        }
        self.fill([1, 3, 8], [7, 3, 8], p.ew)?;
        self.put([0, 3, 8], p.se)?;
        self.put([8, 3, 8], p.sw)?;
        for x in [0, 8] {
            self.fill([x, 3, 6], [x, 3, 7], p.ns)?;
        }
        for x in [0, 8] {
            self.bricks([x, 3, 4], [x, 5, 5])?;
        }
        for x in [1, 6] {
            self.bricks([x, 3, 5], [x + 1, 5, 5])?;
        }
        for x in [1, 7] {
            self.fill([x, 4, 5], [x, 5, 5], p.ew)?;
        }
        for z in 0..=5 {
            for x in 0..=8 {
                self.support(x, z)?;
            }
        }
        Ok(())
    }
}
